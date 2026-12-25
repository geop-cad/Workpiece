//! The [`Cable`] step: a cable from one port to another, routed over the
//! parts of an assembly.

use std::rc::Rc;
use std::sync::Arc;

use anyhow::Context;
use workpiece_core::handles::{CanvasEventKind, Handle, Space, SpaceShape, Tone};
use workpiece_core::math::Point3;
use workpiece_core::widgets::{
    Button, Choice, ColourInput, HBox, Label, Mood, NumericInput, TextInput, VBox, Widget,
};
use workpiece_core::world::cable::world_at;
use workpiece_core::world::{CablePoint, Plug, Through, World};
use workpiece_core::{Builder, Edit, EditContext, EditVisualization, Made, Operation, Source};
use workpiece_ops_instances::connector::{self, EdgeAt, Snap};

use crate::port::ports_in;

/// A port, by the placed parts it is on and its name.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct PortRef {
    /// The placed parts it is on, from the assembly down.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instance: Vec<String>,
    /// The port's name, in the world of the last of them.
    pub port: String,
}

impl PortRef {
    fn describe(&self) -> String {
        let mut all = self.instance.clone();
        all.push(self.port.clone());
        all.join(" › ")
    }
}

/// A point a cable is routed by.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Via {
    /// The placed parts it is on, from the assembly down.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub instance: Vec<String>,
    /// The face it was picked on (what it is told by, in words).
    #[serde(default)]
    pub face: String,
    /// Where, in that part's coordinates: on the surface, or the centre
    /// of the hole.
    pub at: [f64; 3],
    /// Through a hole's centre (along `axis`), not on a surface (off it
    /// along `normal`).
    #[serde(default)]
    pub centre: bool,
    /// The surface's normal, or the hole's axis.
    pub axis: [f64; 3],
}

/// The arguments of [`Cable`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CableArgs {
    /// The port it starts at.
    #[serde(default)]
    pub from: Option<PortRef>,
    /// The port it ends at.
    #[serde(default)]
    pub to: Option<PortRef>,
    /// The points it is routed by, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub via: Vec<Via>,
    /// How thick it is.
    pub diameter: f64,
    /// How tight it may bend.
    pub bend_radius: f64,
    /// How much longer than the shortest smooth way it is cut, in percent.
    pub slack: f64,
    /// Its colour.
    pub colour: [u8; 3],
    /// What it is: its type and conductors.
    #[serde(default)]
    pub kind: String,
    /// What a parts list and its label call it.
    #[serde(default)]
    pub label: String,
    /// The connectors at its start and its end.
    #[serde(default)]
    pub plugs: [String; 2],
    /// How thick the connectors are.
    pub plug_diameter: f64,
    /// How long the connectors are.
    pub plug_length: f64,
}

impl Default for CableArgs {
    fn default() -> Self {
        Self {
            from: None,
            to: None,
            via: Vec::new(),
            diameter: 6.0,
            bend_radius: 30.0,
            slack: 5.0,
            colour: [30, 30, 32],
            kind: String::new(),
            label: String::new(),
            plugs: [String::new(), String::new()],
            plug_diameter: 14.0,
            plug_length: 30.0,
        }
    }
}

/// A cable from one port to another, routed by points: see the crate's
/// documentation.
pub type Cable = workpiece_core::Step<CableArgs>;

/// What a cable being edited has picked: the segment the next point
/// goes in (after the point it starts at: 0 from the first port).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CableState {
    /// The segment picked, if one is.
    pub segment: Option<usize>,
    /// The point of the route being dragged (its place in `via`), if one
    /// is.
    pub dragging: Option<usize>,
}

impl workpiece_core::Arguments for CableArgs {
    fn references(&self) -> Vec<Source> {
        Vec::new()
    }

    fn references_mut(&mut self) -> Vec<&mut Source> {
        Vec::new()
    }

    fn fields(&self, _: &EditContext<'_>) -> Vec<Widget<Self>> {
        Vec::new()
    }
}

fn v3(a: [f64; 3]) -> Point3 {
    Point3::from_array(a)
}

impl CableArgs {
    /// Its points in `world`, the cable's: the ports and what it is
    /// routed by.
    fn points(&self, world: &World) -> anyhow::Result<Vec<CablePoint>> {
        let port = |p: &Option<PortRef>, which: &str| -> anyhow::Result<CablePoint> {
            let p = p
                .as_ref()
                .with_context(|| format!("pick the port it {which}"))?;
            let within = world_at(world, &p.instance)
                .with_context(|| format!("no placed part {}", p.instance.join(" › ")))?;
            let found = within
                .ports
                .get(&p.port)
                .with_context(|| format!("no port {}", p.describe()))?;
            Ok(CablePoint {
                instance: p.instance.clone(),
                at: found.frame.translation(),
                through: Through::Port(p.port.clone()),
                pins: Vec::new(),
            })
        };
        let mut points = vec![port(&self.from, "starts at")?];
        for via in &self.via {
            anyhow::ensure!(
                world_at(world, &via.instance).is_some(),
                "no placed part {}",
                via.instance.join(" › ")
            );
            points.push(CablePoint {
                instance: via.instance.clone(),
                at: v3(via.at),
                through: if via.centre {
                    Through::Centre { axis: v3(via.axis) }
                } else {
                    Through::Surface {
                        normal: v3(via.axis),
                    }
                },
                pins: Vec::new(),
            });
        }
        points.push(port(&self.to, "ends at")?);
        Ok(points)
    }

    /// The cable it makes in `world`, its lengths still to cut (see
    /// [`workpiece_ops_instances::assembly::settle`]).
    pub fn cable(&self, world: &World) -> anyhow::Result<workpiece_core::world::Cable> {
        anyhow::ensure!(self.diameter > 0.0, "a cable is thicker than nothing");
        // A connector there is a hull of is as large as that; another as
        // the fields say.
        let plug = |name: &str| match workpiece_core::world::cable::connector_hull(name) {
            Some(hull) => Plug {
                name: name.to_owned(),
                diameter: 2.0 * hull.iter().map(|p| p.reach()).fold(0.0, f64::max),
                length: hull.iter().map(|p| p.end()).fold(0.0, f64::max),
            },
            None => Plug {
                name: name.to_owned(),
                diameter: self.plug_diameter.max(self.diameter),
                length: self.plug_length.max(0.0),
            },
        };
        Ok(workpiece_core::world::Cable {
            points: self.points(world)?,
            lengths: Vec::new(),
            diameter: self.diameter,
            bend_radius: self.bend_radius.max(0.0),
            slack: self.slack.max(0.0) / 100.0,
            colour: self.colour,
            kind: self.kind.clone(),
            label: self.label.clone(),
            plugs: [plug(&self.plugs[0]), plug(&self.plugs[1])],
            wired: None,
        })
    }
}

impl Operation for CableArgs {
    const KIND: &'static str = "Cable";
    type EditState = CableState;

    fn make<'a>(&'a self, id: &'a str, builder: &dyn Builder) -> anyhow::Result<Made<'a>> {
        let world = builder.world();
        let cable = self.cable(world)?;
        let mut made = Made::default();
        // Where it bends tighter than it may, as it lies: said.
        if let Some(laid) = cable.laid(world)
            && !laid.too_tight.is_empty()
        {
            made.warnings.push((
                id.to_owned(),
                format!(
                    "it bends to a radius of {:.1} where it may bend no tighter than {:.1}: route it wider (too tight at {})",
                    laid.tightest,
                    cable.bend_radius,
                    laid.too_tight
                        .iter()
                        .filter_map(|range| laid.line.get((range.start + range.end) / 2))
                        .map(|p| format!("[{:.0}, {:.0}, {:.0}]", p.x, p.y, p.z))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
        made.cables.push((id.to_owned(), cable));
        Ok(made)
    }

    fn summary(&self) -> String {
        let ends = match (&self.from, &self.to) {
            (Some(a), Some(b)) => format!("{} to {}", a.describe(), b.describe()),
            _ => "its ends to pick".to_owned(),
        };
        format!("Ø{}, {ends}", self.diameter)
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        state: &CableState,
    ) -> EditVisualization<Edit<Self, CableState>> {
        let world = context.world.clone();
        let args = self.clone();
        let ports = ports_in(&world);
        let names: Vec<String> = ports
            .iter()
            .map(|(path, name, port)| {
                let mut all = path.clone();
                all.push(name.clone());
                if port.connector.is_empty() {
                    all.join(" › ")
                } else {
                    format!("{} ({})", all.join(" › "), port.connector)
                }
            })
            .collect();
        let refs: Rc<Vec<PortRef>> = Rc::new(
            ports
                .iter()
                .map(|(path, name, _)| PortRef {
                    instance: path.clone(),
                    port: name.clone(),
                })
                .collect(),
        );
        let end = |which: usize| {
            let (args, refs) = (args.clone(), refs.clone());
            let picked = if which == 0 { &args.from } else { &args.to };
            let at = picked
                .as_ref()
                .and_then(|p| refs.iter().position(|r| r == p))
                .unwrap_or(usize::MAX);
            let label = if which == 0 { "From" } else { "To" };
            let mut options = names.clone();
            let mut selected = at;
            if at == usize::MAX {
                options.insert(0, "(pick a port)".to_owned());
                selected = 0;
            }
            let shift = usize::from(at == usize::MAX);
            Choice::new(label, options, selected, move |k| {
                let mut new = args.clone();
                if let Some(port) = k.checked_sub(shift).and_then(|k| refs.get(k)) {
                    if which == 0 {
                        new.from = Some(port.clone());
                    } else {
                        new.to = Some(port.clone());
                    }
                }
                Edit::args(new)
            })
        };
        let num = |label: &str,
                   value: f64,
                   set: fn(&mut CableArgs, f64)|
         -> Widget<Edit<Self, CableState>> {
            let args = args.clone();
            NumericInput::new(label, value, move |v| {
                let mut new = args.clone();
                set(&mut new, v);
                Edit::args(new)
            })
            .into()
        };
        let text = |label: &str,
                    value: &str,
                    set: fn(&mut CableArgs, String)|
         -> Widget<Edit<Self, CableState>> {
            let args = args.clone();
            TextInput::new(label, value, move |v| {
                let mut new = args.clone();
                set(&mut new, v);
                Edit::args(new)
            })
            .into()
        };
        let mut fields: Vec<Widget<Edit<Self, CableState>>> = vec![
            end(0).into(),
            end(1).into(),
            num("Diameter", self.diameter, |a, v| a.diameter = v.max(0.1)),
            num("Bend radius", self.bend_radius, |a, v| {
                a.bend_radius = v.max(0.0)
            }),
            num("Slack, %", self.slack, |a, v| a.slack = v.max(0.0)),
            {
                let args = args.clone();
                ColourInput::new("Colour", Some(self.colour), move |c| {
                    let mut new = args.clone();
                    if let Some(c) = c {
                        new.colour = c;
                    }
                    Edit::args(new)
                })
                .into()
            },
            text("Type", &self.kind, |a, v| a.kind = v),
            text("Label", &self.label, |a, v| a.label = v),
            text("Connector at the start", &self.plugs[0], |a, v| {
                a.plugs[0] = v
            }),
            text("Connector at the end", &self.plugs[1], |a, v| {
                a.plugs[1] = v
            }),
            num("Connector diameter", self.plug_diameter, |a, v| {
                a.plug_diameter = v.max(0.0)
            }),
            num("Connector length", self.plug_length, |a, v| {
                a.plug_length = v.max(0.0)
            }),
        ];
        // The route: each point, to take out again.
        let hint = match state.segment {
            None => {
                "Click a segment of the cable, then a point on a surface to route it there (on a hole's rim: through its centre); drag a point of the route to move it"
            }
            Some(_) => {
                "Click a point on a surface to route the picked segment there; click another segment to pick it"
            }
        };
        fields.push(Widget::Label(Label::new("Route", hint, Mood::Plain)));
        for (k, via) in self.via.iter().enumerate() {
            let args = args.clone();
            let what = if via.centre {
                "through the centre of"
            } else {
                "on"
            };
            let mut on = via.instance.clone();
            on.push(via.face.clone());
            fields.push(
                HBox::new(vec![
                    Widget::Label(Label::new(
                        format!("{}", k + 1),
                        format!("{what} {}", on.join(" › ")),
                        Mood::Plain,
                    )),
                    Button::new("Remove", move || {
                        let mut new = args.clone();
                        new.via.remove(k);
                        Edit::both(
                            new,
                            CableState {
                                segment: None,
                                dragging: None,
                            },
                        )
                    })
                    .into(),
                ])
                .into(),
            );
        }
        let mut shown = EditVisualization::new(VBox::new(fields), Default::default());
        // The cable as it lies, each segment to pick; the one picked
        // marked.
        let Ok(cable) = self.cable(&world) else {
            return shown;
        };
        let Some(points) = cable.points_in(&world) else {
            return shown;
        };
        let spans: Vec<Vec<Point3>> = (0..points.len().saturating_sub(1))
            .map(|k| cable.laid_through(&points[k..k + 2]).line)
            .collect();
        let anchor = points[0].at;
        let picked = state.segment;
        let drawn = spans.clone();
        let vias: Vec<Point3> = points.iter().map(|p| p.at).collect();
        let draw = move |_: &workpiece_core::handles::SpaceView| {
            let mut shapes = Vec::new();
            for (k, line) in drawn.iter().enumerate() {
                let tone = if picked == Some(k) {
                    Tone::Selected
                } else {
                    Tone::Free
                };
                for w in line.windows(2) {
                    shapes.push(SpaceShape::Line {
                        ends: [w[0], w[1]],
                        tone,
                        width: if picked == Some(k) { 4.0 } else { 2.0 },
                        opacity: 0.9,
                        dashed: false,
                    });
                }
            }
            for &at in &vias {
                shapes.push(SpaceShape::Dot {
                    at,
                    tone: Tone::Constrained,
                    size: 8.0,
                    opacity: 1.0,
                });
            }
            shapes
        };
        let diameter = self.diameter;
        let dragging = state.dragging;
        let points_at: Vec<Point3> = points.iter().map(|p| p.at).collect();
        let on_event = move |event: workpiece_core::handles::SpaceEvent| {
            let ray = event.ray;
            // A point of the route, pressed and dragged onto another place
            // on a surface (or a hole's rim: its centre).
            match event.kind {
                CanvasEventKind::Press => {
                    let reach = 8.0 * event.view.pixel;
                    let k = (1..points_at.len().saturating_sub(1))
                        .filter(|&k| {
                            let p = points_at[k];
                            let t = (p - ray.start()).dot(ray.direction());
                            t > 0.0 && ray.at(t).distance(p) <= reach
                        })
                        .min_by(|&a, &b| {
                            let d = |k: usize| (points_at[k] - ray.start()).length();
                            d(a).total_cmp(&d(b))
                        })?;
                    return Some(Edit::state(CableState {
                        segment: picked,
                        dragging: Some(k - 1),
                    }));
                }
                CanvasEventKind::Drag => {
                    let k = dragging?;
                    let hit = crate::hit::hit(&world, &ray)?;
                    let via = via_at(&world, &hit, ray.radius_at(hit.t) * 2.0, diameter)?;
                    let mut new = args.clone();
                    *new.via.get_mut(k)? = via;
                    return Some(Edit::args(new));
                }
                CanvasEventKind::Release => {
                    return dragging.map(|_| {
                        Edit::state(CableState {
                            segment: picked,
                            dragging: None,
                        })
                    });
                }
                CanvasEventKind::Click => {}
                _ => return None,
            }
            // A segment under the pointer: picked.
            let near = spans
                .iter()
                .enumerate()
                .flat_map(|(k, line)| {
                    line.windows(2)
                        .filter_map(move |w| ray.hit_segment(w[0], w[1]).map(|t| (k, t)))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let on_model = crate::hit::hit(&world, &ray);
            match (near, picked) {
                // (The segment, unless a face is in front of it.)
                (Some((k, t)), _) if on_model.as_ref().is_none_or(|h| h.t >= t - diameter) => {
                    Some(Edit::state(CableState {
                        segment: Some(k),
                        dragging: None,
                    }))
                }
                (_, Some(k)) => {
                    let hit = on_model?;
                    let via = via_at(&world, &hit, ray.radius_at(hit.t) * 2.0, diameter)?;
                    let mut new = args.clone();
                    new.via.insert(k.min(new.via.len()), via);
                    // The segment after the new point, to go on along.
                    Some(Edit::both(
                        new,
                        CableState {
                            segment: Some(k + 1),
                            dragging: None,
                        },
                    ))
                }
                _ => None,
            }
        };
        shown.handles.insert(
            "cable".into(),
            Handle::Space(Space::new(anchor, draw, on_event)),
        );
        shown
    }
}

/// The point a cable is routed by where the pointer hit `hit`: the
/// centre of a hole, on its rim (within `near`); else on the surface, off
/// it by half the cable's thickness.
fn via_at(world: &Arc<World>, hit: &crate::Hit, near: f64, _diameter: f64) -> Option<Via> {
    let within = world_at(world, &hit.instance)?;
    let source = Source::Topology(hit.face.clone());
    let snap = connector::infer(within, &source, hit.at, near);
    let centre = matches!(
        snap,
        Some(
            Snap::ArcCentre
                | Snap::FaceEdge {
                    at: EdgeAt::Centre,
                    ..
                }
        )
    );
    if centre && let Some(frame) = snap.and_then(|s| connector::frame(within, &source, &s).ok()) {
        return Some(Via {
            instance: hit.instance.clone(),
            face: hit.face.clone(),
            at: frame.translation().to_array(),
            centre: true,
            axis: (frame.rotation() * Point3::Z).to_array(),
        });
    }
    Some(Via {
        instance: hit.instance.clone(),
        face: hit.face.clone(),
        // (On the surface: the cable lies off it by its radius.)
        at: hit.at.to_array(),
        centre: false,
        axis: hit.normal.to_array(),
    })
}
