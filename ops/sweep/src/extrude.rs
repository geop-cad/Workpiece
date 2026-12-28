//! Extrude: areas of a sketch swept along its plane's normal.

use std::collections::BTreeMap;

use anyhow::Context;
use workpiece_boolean::read;
use workpiece_core::handles::LinearHandle;
use workpiece_core::math::{Point2, Point3};
use workpiece_core::widgets::{HBox, Label, Mood, NumericInput, ReferenceInput, VBox};
use workpiece_core::world::AreaPick;
use workpiece_core::world::topo::{Curve3, FaceId};
use workpiece_core::{
    Anything, Builder, Edit, EditContext, EditVisualization, Measure, Operation, Reference, Source,
    Widget,
};

use workpiece_shape::bodies::{self, Combine};
use workpiece_shape::sweep::{self, Frame, Make};
use workpiece_shape::ui;

/// Where an extrusion ends.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Extent {
    /// A distance from the sketch.
    #[default]
    Distance,
    /// A distance, half of it to either side of the sketch.
    Symmetric,
    /// Beyond every body there is.
    ThroughAll,
    /// Through everything, both ways from the sketch.
    ThroughBoth,
    /// Where it first runs into a body (or, cutting, first leaves one).
    ToNext,
    /// At a picked face.
    ToFace,
}

impl Extent {
    /// The extents of one that goes one way only, as a bore does.
    pub const ONE_WAY: [Extent; 4] = [
        Extent::Distance,
        Extent::ThroughAll,
        Extent::ToNext,
        Extent::ToFace,
    ];

    const ALL: [Extent; 6] = [
        Extent::Distance,
        Extent::Symmetric,
        Extent::ThroughAll,
        Extent::ThroughBoth,
        Extent::ToNext,
        Extent::ToFace,
    ];

    /// Whether it goes from where it starts one way only.
    fn goes_one_way(self) -> bool {
        Self::ONE_WAY.contains(&self)
    }

    fn label(self) -> &'static str {
        match self {
            Extent::Distance => "Distance",
            Extent::Symmetric => "Symmetric",
            Extent::ThroughAll => "Through all",
            Extent::ThroughBoth => "Through all, both ways",
            Extent::ToNext => "To next",
            Extent::ToFace => "To face",
        }
    }
}

/// What to extrude, how far, and what it becomes.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct ExtrudeArgs {
    /// The sketch.
    // (A surface is made of curves picked one by one: sketch curves,
    // edges, curves in space. One made of a whole sketch before keeps
    // its sketch.)
    #[arg(
        with = "sketch_fields",
        when = "self.curves.is_empty() && (!self.surface || self.sketch.is_some())"
    )]
    pub sketch: Option<workpiece_core::Reference<workpiece_core::Sketched>>,
    /// The areas of it to extrude, each by a point inside it or by its
    /// boundary; none for the whole sketch (areas inside others are
    /// holes).
    #[serde(default)]
    pub areas: Vec<AreaPick>,
    /// Instead of a sketch, curves of the model: edges of bodies and
    /// surfaces, curve bodies (all their edges) — in space, any shape.
    /// A surface of them is their curves swept; a solid only of curves
    /// that close around an area in one plane. A face is the edges round
    /// it, and goes the way it looks: a flat one is pulled out or pushed
    /// in.
    #[serde(default)]
    #[arg(with = "curves_field", when = "self.sketch.is_none()")]
    pub curves: Vec<Reference<Anything>>,
    /// The way curves are swept: along an axis, a straight edge, or a
    /// plane's or flat face's normal; none for the normal of the plane
    /// the curves lie in (of a face, out of its body).
    #[serde(default)]
    #[arg(with = "direction_field", when = "!self.curves.is_empty()")]
    pub direction: Option<Reference<Anything>>,
    /// Where it ends.
    #[serde(default)]
    #[arg(among = "Extent::ALL[..if self.surface { 2 } else { Extent::ALL.len() }]")]
    pub extent: Extent,
    /// The distance, for the extents that have one.
    #[arg(with = "how_far")]
    pub distance: Measure,
    /// How far from the sketch it starts, the way it goes: less than
    /// nothing for behind it. (With a distance, that is counted from
    /// there: from -5 a distance of 15 goes 5 one way and 10 the other.)
    #[serde(default = "at_the_sketch", skip_serializing_if = "is_at_the_sketch")]
    #[arg(label = "Start", when = "self.extent.goes_one_way()")]
    pub start: Measure,
    /// Whether it goes against the sketch plane's normal.
    #[serde(default)]
    #[arg(hidden)]
    pub flip: bool,
    /// The face it ends at, for [`Extent::ToFace`].
    #[serde(default)]
    #[arg(hidden, placed, when = "self.extent == Extent::ToFace")]
    pub up_to: Option<Reference<FaceId>>,
    /// What the solid does to the bodies there are.
    #[serde(default)]
    #[arg(choice, label = "Result", when = "!self.surface")]
    pub combine: Combine,
    /// The body it is combined with; `None` for every solid body.
    #[serde(default)]
    #[arg(
        label = "With",
        empty = "All bodies",
        when = "!self.surface && self.combine != Combine::NewBody"
    )]
    pub target: workpiece_core::Targets,
    /// Whether it makes a surface (a sheet) instead of a solid: the
    /// sketch's curves swept, closed areas or not.
    #[serde(default)]
    #[arg(hidden)]
    pub surface: bool,
    /// Whether a surface's ends are closed with flat faces.
    #[serde(default)]
    #[arg(
        label = "Ends",
        options = "Open|Closed",
        icons = "ends-open|ends-closed",
        when = "self.surface && self.sketch.is_some()"
    )]
    pub caps: bool,
}

fn at_the_sketch() -> Measure {
    Measure::new(0.0)
}

fn is_at_the_sketch(start: &Measure) -> bool {
    *start == at_the_sketch()
}

impl Default for ExtrudeArgs {
    fn default() -> Self {
        Self {
            sketch: None,
            areas: Vec::new(),
            curves: Vec::new(),
            direction: None,
            extent: Extent::Distance,
            distance: Measure::new(10.0),
            start: at_the_sketch(),
            flip: false,
            up_to: None,
            combine: Combine::Join,
            target: Default::default(),
            surface: false,
            caps: false,
        }
    }
}

/// Sweeps areas of a sketch along its plane's normal into a body named
/// after the operation's id: `{id}/start` and `{id}/end` are its flat
/// ends, `{id}/side/{edge}` the face each edge of the sketch sweeps.
pub type Extrude = workpiece_core::Step<ExtrudeArgs>;

impl ExtrudeArgs {
    /// An extrusion of `sketch` (a sketch's id), as a solid or a surface.
    pub fn of(id: impl Into<String>, sketch: Option<String>, surface: bool) -> Extrude {
        Extrude {
            id: id.into(),
            args: ExtrudeArgs {
                sketch: sketch.map(|s| Source::Profile(s).into()),
                surface,
                ..ExtrudeArgs::default()
            },
        }
    }
}

impl Operation for ExtrudeArgs {
    const KIND: &'static str = "Extrude";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        // (Nothing is changed here: the bodies it makes are written by
        // the builder.)
        let mut out = workpiece_shape::bodies::Out::default();
        let distance = (*builder).measure(&self.distance, "the distance")?;
        let start = match self.extent.goes_one_way() {
            true => (*builder).measure(&self.start, "the start")?,
            false => 0.0,
        };
        anyhow::ensure!(start.is_finite(), "the start is no number");
        let world = builder.tracked();
        // Of curves: a surface, their curves swept; or a solid of those
        // that close around an area in a plane, as of a sketch.
        let curves: Vec<&str> = self.curves.iter().map(|c| c.name()).collect();
        let mut args = self.clone();
        let profile = if curves.is_empty() {
            let sketch = args
                .sketch
                .as_ref()
                .context("pick a sketch or curves")?
                .name();
            world
                .profiles
                .get(sketch)
                .with_context(|| format!("there is no sketch {sketch:?}"))?
                .clone()
        } else {
            anyhow::ensure!(
                args.sketch.is_none(),
                "extrude a sketch or curves, not both"
            );
            if args.surface {
                anyhow::ensure!(!args.caps, "a surface of curves has no ends to close");
                return self.of_curves(id, builder, &curves, (start, distance));
            }
            let profile = workpiece_shape::outline::solid_profile(&world.topo, &curves)?;
            if let Some(way) = args.toward(world) {
                let way = workpiece_shape::outline::direction_of(world, way)?.normalize_or_zero();
                let along = way.dot(Frame::of(&profile).normal());
                anyhow::ensure!(
                    along.abs() > 1.0 - 1e-6,
                    "a solid of curves goes square to their plane: leave the direction out, or pick one square to it"
                );
                // (The profile's normal is the way the curves turn.)
                args.flip ^= along < 0.0;
            }
            profile
        };
        let args = &args;
        // What is swept: the outline of the areas, or, for a surface of
        // a sketch without areas, every curve.
        let regions = sweep::regions(&profile, &args.areas)?;
        anyhow::ensure!(
            args.surface || !regions.is_empty(),
            "the sketch has no closed area: only a surface can be made of it{}",
            profile.open_note()
        );
        let frame = Frame::of(&profile);
        let topo = &world.topo;
        // A cut goes into what there is: one whose areas would meet no
        // material the way it is said to go (from a sketch on a body's
        // outside), and would the other way, goes the other way. (One
        // from inside the material goes the way it is said: through
        // both ways is an extent of its own; and one that starts off the
        // sketch starts on the side that is said.)
        let turning = args.combine == Combine::Cut
            && start == 0.0
            && matches!(
                args.extent,
                Extent::Distance | Extent::ThroughAll | Extent::ToNext
            );
        let said = frame.normal() * if args.flip { -1.0 } else { 1.0 };
        let (ahead, behind) = match turning {
            true => {
                let meets = meeting(topo, &profile, &regions, &frame);
                (meets(said), meets(-said))
            }
            false => (true, false),
        };
        let turned = turning && !ahead && behind;
        let flipped = args.flip != turned;
        let direction = frame.normal() * if flipped { -1.0 } else { 1.0 };
        let started = direction * start;
        // The bodies it is combined with, or ends at: none for a surface,
        // nor for a new body swept a distance — which then reads no
        // other body, and is made again only when what it is made of
        // changes.
        let alone = args.surface
            || (args.combine == Combine::NewBody
                && !matches!(args.extent, Extent::ToNext | Extent::ToFace));
        let targets = if alone {
            Vec::new()
        } else {
            bodies::targets(topo, id, &args.target)?
        };

        // How far: a distance, or beyond what it should run into.
        let positive = || {
            anyhow::ensure!(
                distance.is_finite() && distance > 0.0,
                "distance {distance} is not positive"
            );
            Ok(distance)
        };
        // (Of where it starts, on the sketch's normal.)
        let sign = if flipped { -1.0 } else { 1.0 };
        let near = start * sign;
        let beyond = |topo: &workpiece_core::world::Topo, bodies: Vec<_>| {
            let far = bodies::reach(topo, &bodies, frame.origin + started, direction)
                .filter(|far| *far > 1e-9)
                .context("no body lies that way")?;
            anyhow::Ok(far * 1.1 + 1.0)
        };
        // Up to a flat face: to its plane, on past the face's own rim
        // and whichever way from the sketch that is. Where it ends, and
        // how far and which way it is swept to get past there.
        let to_plane = match args.extent {
            Extent::ToFace => args.up_to.as_ref().and_then(|face| {
                let plane =
                    Reference::<workpiece_core::world::DatumPlane>::new(face.source.clone());
                world.resolve(&plane).ok()
            }),
            _ => None,
        };
        let to_plane = match to_plane {
            Some(plane) => {
                // (From a point of the outline: its extension lines start
                // on the edges of the ends, not in the air.)
                let from = frame.place(ui::on_outline(&profile, &args.areas)) + started;
                let across = frame.normal().dot(plane.normal());
                anyhow::ensure!(
                    across.abs() > 1e-9,
                    "the face stands along the way the sketch is swept: it ends nowhere on it"
                );
                let along = (plane.origin() - from).dot(plane.normal()) / across;
                anyhow::ensure!(
                    along.abs() > 1e-9,
                    "the face is where it starts: nothing to sweep"
                );
                let size = world.extent().map_or(1.0, |(lo, hi)| (hi - lo).length());
                Some((
                    plane,
                    from,
                    (along.abs() * 2.0 + size + 1.0) * along.signum(),
                ))
            }
            None => None,
        };
        let stop = match args.extent {
            Extent::ToFace if to_plane.is_some() => None,
            Extent::ToFace => {
                let face = args.up_to.as_ref().context("pick the face to end at")?;
                let face = world_face(topo, face)?;
                Some(bodies::body_of(topo, face).context("the face is not of a solid body")?)
            }
            _ => None,
        };
        let all_solids = || bodies::solids(topo).into_iter().map(|b| b.0).collect();
        let range = match args.extent {
            Extent::Distance => (near, near + positive()? * sign),
            Extent::Symmetric => (-positive()? / 2.0, positive()? / 2.0),
            Extent::ThroughAll | Extent::ToNext => {
                (near, near + beyond(topo, all_solids())? * sign)
            }
            Extent::ThroughBoth => {
                // As far as the bodies reach, each way from the sketch.
                let all: Vec<_> = all_solids();
                let far = |way: f64| {
                    bodies::reach(topo, &all, frame.origin, frame.normal() * way)
                        .filter(|far| *far > 1e-9)
                        .map_or(0.0, |far| far * 1.1 + 1.0)
                };
                let (back, on) = (far(-1.0), far(1.0));
                anyhow::ensure!(back + on > 0.0, "no body lies either way");
                (-back, on)
            }
            Extent::ToFace => match &to_plane {
                Some((.., far)) => (near, near + *far),
                None => (
                    near,
                    near + beyond(topo, stop.into_iter().collect())? * sign,
                ),
            },
        };
        // How far it is swept is a size of the model.
        if matches!(args.extent, Extent::Distance | Extent::Symmetric) {
            use workpiece_core::world::{Annotation, Measured};
            // (From a point of the outline: its extension lines start
            // on the edges of the ends, not in the air.)
            let from = frame.place(ui::on_outline(&profile, &args.areas));
            let measured = Measured::Length {
                from: from + frame.normal() * range.0,
                to: from + frame.normal() * range.1,
                along: None,
            };
            let held = Annotation::held(measured, distance, &args.distance, 0.0);
            out.made
                .annotations
                .push((format!("{}/distance", id), held));
        }
        let make = if args.surface {
            Make::Sheet { caps: args.caps }
        } else {
            Make::Solid
        };
        let trimmed = matches!(args.extent, Extent::ToNext | Extent::ToFace);
        if args.surface {
            // Every curve of the sketch, closed or left open.
            anyhow::ensure!(!trimmed, "a surface ends at a distance: trim it afterwards");
            let sheet = sweep::sheet_of(&profile, &args.areas, &|scratch, walks, closed| {
                sweep::extrude(scratch, id, &profile, walks, closed, range, make)
            })?;
            out.write_sheet(&sheet, id);
            return Ok(out.made);
        }
        // (Swept in a place of its own, then put with the bodies there are.)
        let walks = sweep::outline(&profile, &regions)?;
        let mut scratch = workpiece_core::world::topo::Topo::new();
        let body = sweep::extrude(&mut scratch, id, &profile, &walks, true, range, make)?;
        if args.combine == Combine::NewBody && !trimmed {
            out.take(&scratch, body)?;
            return Ok(out.made);
        }
        // As a solid for booleans: cut to where it ends, then combined.
        let mut tool = read(&scratch, body)?;
        match (args.extent, stop) {
            (Extent::ToFace, _) if to_plane.is_some() => {
                // What of it is on the side of the plane it starts on.
                let (plane, from, _) = to_plane.as_ref().expect("just asked");
                let [front, behind] =
                    workpiece_shape::halves(&tool, plane.origin(), plane.normal())?;
                let ahead = (*from - plane.origin()).dot(plane.normal()) > 0.0;
                tool = if ahead { front } else { behind };
            }
            (Extent::ToFace, Some(stop)) => tool = bodies::up_to(topo, id, &tool, &[stop])?,
            (Extent::ToNext, _) if args.combine == Combine::Cut => {
                tool =
                    bodies::first_common(topo, &tool, &targets, frame.origin + started, direction)?;
            }
            (Extent::ToNext, _) => {
                let stops: Vec<_> = targets.iter().map(|t| t.0).collect();
                anyhow::ensure!(!stops.is_empty(), "there is no body to extrude up to");
                tool = bodies::up_to(topo, id, &tool, &stops)?;
            }
            _ => {}
        }
        bodies::settle_into(topo, &mut out, id, tool, args.combine, &targets)?;
        Ok(out.made)
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        (): &(),
    ) -> EditVisualization<Edit<ExtrudeArgs, ()>> {
        let (world, args) = (context.world, self);
        // The fields the arguments give; the handles are its own.
        let fields = workpiece_core::Arguments::fields(args, context);
        let mut handles = BTreeMap::new();
        let start = match args.extent.goes_one_way() {
            true => args.start.resolve(context.parameters),
            false => Ok(0.0),
        };
        let start = start.unwrap_or(args.start.value);
        // Of curves: an arrow from their middle along the way they go.
        let names: Vec<&str> = args.curves.iter().map(|c| c.name()).collect();
        let pieces = (!names.is_empty())
            .then(|| workpiece_shape::outline::curve_pieces(world, &names).ok())
            .flatten();
        if let Some(pieces) = pieces {
            let value = args
                .distance
                .resolve(context.parameters)
                .unwrap_or(args.distance.value);
            let mut unflipped = args.clone();
            unflipped.flip = false;
            if let Ok((way, _)) = curves_way(world, &unflipped, &pieces, value.abs().max(1e-9)) {
                let from = middle_of(&pieces);
                let arrow = match args.extent {
                    Extent::Distance => {
                        let sign = if args.flip { -1.0 } else { 1.0 };
                        let drag = ui::set(args, |a, x: f64| {
                            if x < 0.0 {
                                a.flip = !a.flip;
                            }
                            a.distance = Measure::new(x.abs());
                        });
                        LinearHandle::new(from + way * (sign * start), way * sign, value, drag)
                    }
                    Extent::Symmetric => {
                        let drag =
                            ui::set(args, |a, x: f64| a.distance = Measure::new(2.0 * x.abs()));
                        LinearHandle::new(from, way, value / 2.0, drag)
                    }
                    _ => None,
                };
                if let Some(arrow) = arrow {
                    handles.insert("distance".to_owned(), arrow.into());
                }
            }
        }
        if let Some(profile) = ui::profile(world, &args.sketch) {
            let picker = ui::area_picker(
                profile,
                &args.areas,
                ui::set(args, |a, areas| a.areas = areas),
            );
            handles.insert("areas".to_owned(), picker);
            // An arrow from the middle of what is swept: dragging it sets
            // the distance, and through the sketch turns it around.
            let frame = Frame::of(profile);
            let from = frame.place(ui::middle(profile, &args.areas));
            let value = args
                .distance
                .resolve(context.parameters)
                .unwrap_or(args.distance.value);
            let arrow = match args.extent {
                Extent::Distance => {
                    let sign = if args.flip { -1.0 } else { 1.0 };
                    let drag = ui::set(args, |a, x: f64| {
                        // Dragged through the sketch, it goes the other
                        // way: what was joined on is cut out.
                        if x < 0.0 {
                            a.flip = !a.flip;
                            a.combine = a.combine.turned();
                        }
                        a.distance = Measure::new(x.abs());
                    });
                    let way = frame.normal() * sign;
                    LinearHandle::new(from + way * start, way, value, drag)
                }
                Extent::Symmetric => {
                    let drag = ui::set(args, |a, x: f64| a.distance = Measure::new(2.0 * x.abs()));
                    LinearHandle::new(from, frame.normal(), value / 2.0, drag)
                }
                _ => None,
            };
            if let Some(arrow) = arrow {
                handles.insert("distance".to_owned(), arrow.into());
            }
        }
        EditVisualization::new(VBox::new(fields), handles).map(Edit::args)
    }

    fn summary(&self) -> String {
        let op = self;
        let a = &op;
        let curves = format!("{} curves", a.curves.len());
        let of = match &a.sketch {
            Some(s) => s.name(),
            None if !a.curves.is_empty() => &curves,
            None => "(no sketch)",
        };
        let how = match a.extent {
            crate::Extent::Distance => format!("{}", a.distance),
            crate::Extent::Symmetric => format!("{} both ways", a.distance),
            crate::Extent::ThroughAll => "through all".to_owned(),
            crate::Extent::ThroughBoth => "through all, both ways".to_owned(),
            crate::Extent::ToNext => "to next".to_owned(),
            crate::Extent::ToFace => "to a face".to_owned(),
        };
        let what = if a.surface {
            "surface"
        } else {
            a.combine.label()
        };
        let from = match a.extent.goes_one_way() && !is_at_the_sketch(&a.start) {
            true => format!(" from {}", a.start),
            false => String::new(),
        };
        format!("{of}, {how}{from}, {}", what.to_lowercase())
    }
}

/// The face `face` refers to in `topo`.
fn world_face(
    topo: &workpiece_core::world::Topo,
    face: &Reference<FaceId>,
) -> anyhow::Result<FaceId> {
    let name = face.source.name();
    topo.resolve::<FaceId>(name)
        .with_context(|| format!("there is no face {name:?}"))
}

impl ExtrudeArgs {
    /// What says the way curves are swept: the direction, or a face that
    /// is swept itself.
    fn toward(&self, world: &workpiece_core::World) -> Option<&Reference<Anything>> {
        let face = |c: &&Reference<Anything>| world.topo.resolve::<FaceId>(c.name()).is_some();
        self.direction
            .as_ref()
            .or_else(|| self.curves.iter().find(face))
    }

    /// A surface of the curves `curves`: each swept along the direction,
    /// the distance; sewn where they meet.
    fn of_curves<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
        curves: &[&str],
        (from, distance): (f64, f64),
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        let args = self;
        let world = builder.tracked();
        let pieces = workpiece_shape::outline::curve_pieces(world, curves)?;
        let (direction, range) = curves_way(world, args, &pieces, distance)?;
        let range = (range.0 + from, range.1 + from);
        let sheet = workpiece_shape::outline::swept_curves(&pieces, id, |curve, t, name| {
            let start = direction * range.0;
            let moved = Curve3::new(
                curve.degree(),
                curve.knots().to_vec(),
                curve.control_points().iter().map(|p| *p + start).collect(),
                Some(curve.weights().to_vec()),
            )?;
            workpiece_shape::ruled(&moved, t, direction * (range.1 - range.0), name)
        })?;
        let mut out = workpiece_shape::bodies::Out::default();
        {
            use workpiece_core::world::{Annotation, Measured};
            let from = middle_of(&pieces);
            let measured = Measured::Length {
                from: from + direction * range.0,
                to: from + direction * range.1,
                along: None,
            };
            let held = Annotation::held(measured, distance, &args.distance, 0.0);
            out.made
                .annotations
                .push((format!("{}/distance", id), held));
        }
        out.write_sheet(&sheet, id);
        Ok(out.made)
    }
}

/// The way curves are extruded (a unit direction, flipped as asked) and
/// from where to where along it.
fn curves_way(
    world: &workpiece_core::World,
    args: &ExtrudeArgs,
    pieces: &[(Curve3, f64, f64)],
    distance: f64,
) -> anyhow::Result<(Point3, (f64, f64))> {
    // Curves of one sketch go along its normal, as the sketch would.
    let sketch = || {
        let mut planes = args.curves.iter().map(|c| match &c.source {
            Source::Profile(name) => world.profile_named(name).map(|(p, _)| &p.plane),
            _ => None,
        });
        let first = planes.next()??;
        planes
            .all(|p| p.is_some_and(|p| p.normal().cross(first.normal()).length() < 1e-9))
            .then(|| first.normal())
    };
    let way = match args.toward(world) {
        Some(way) => workpiece_shape::outline::direction_of(world, way)?,
        None if sketch().is_some() => sketch().unwrap_or_default(),
        None => {
            workpiece_shape::outline::plane_of(pieces)
                .context("the curves lie in no plane: pick the direction to extrude them along")?
                .1
        }
    };
    let way = way.try_normalize().context("the direction has no length")?;
    let way = if args.flip { -way } else { way };
    anyhow::ensure!(
        distance.is_finite() && distance > 0.0,
        "distance {distance} is not positive"
    );
    let range = match args.extent {
        Extent::Distance => (0.0, distance),
        Extent::Symmetric => (-distance / 2.0, distance / 2.0),
        _ => anyhow::bail!("curves are extruded by a distance, or symmetric"),
    };
    Ok((way, range))
}

/// The middle of the pieces of curve: where their handle stands.
fn middle_of(pieces: &[(Curve3, f64, f64)]) -> Point3 {
    let points: Vec<Point3> = pieces
        .iter()
        .flat_map(|(c, t0, t1)| c.polyline(*t0, *t1))
        .collect();
    points.iter().copied().sum::<Point3>() / points.len().max(1) as f64
}

/// The box of the curves to extrude instead of a sketch.
fn curves_field(args: &ExtrudeArgs, _: &EditContext<'_>) -> Vec<Widget<ExtrudeArgs>> {
    let set = ui::set(args, |a, picked: Vec<Source>| {
        a.curves = Reference::each(picked);
    });
    let list = ui::curves_list(&args.curves, set)
        .with_sketch_curves()
        .with_faces();
    // (A surface is made of curves: they are picked first.)
    let list = if args.surface && args.sketch.is_none() {
        list.required()
    } else {
        list
    };
    vec![list.into()]
}

/// The field that picks the way curves are extruded.
fn direction_field(args: &ExtrudeArgs, _: &EditContext<'_>) -> Vec<Widget<ExtrudeArgs>> {
    let (set, clear) = (args.clone(), args.clone());
    vec![ui::direction_input(
        &args.direction,
        move |way| {
            let mut new = set.clone();
            new.direction = Some(way.into());
            new
        },
        move || {
            let mut new = clear.clone();
            new.direction = None;
            new
        },
    )]
}

/// The field that picks the sketch (what was picked of another sketch
/// goes with it), and what of it is taken.
fn sketch_fields(args: &ExtrudeArgs, _: &EditContext<'_>) -> Vec<Widget<ExtrudeArgs>> {
    let set = ui::set(args, |a, sketch| {
        a.sketch = sketch;
        a.areas.clear();
    });
    ui::sketch_fields(&args.sketch, args.areas.len(), set)
}

/// How far it goes, by its extent, with the button that turns it
/// around beside it.
fn how_far(args: &ExtrudeArgs, context: &EditContext<'_>) -> Vec<Widget<ExtrudeArgs>> {
    // How far, with the button that turns it around beside it.
    let flip = || {
        ui::flip(args, |a| {
            a.flip = !a.flip;
            a.combine = a.combine.turned();
        })
    };
    let distance = || -> Widget<ExtrudeArgs> {
        NumericInput::measure(
            "Distance",
            &args.distance,
            context.parameters,
            ui::set(args, |a, d| a.distance = d),
        )
        .into()
    };
    let row: Widget<ExtrudeArgs> = match args.extent {
        Extent::Distance => HBox::new(vec![distance(), flip()]).into(),
        Extent::Symmetric => distance(),
        Extent::ThroughBoth => Label::new("Direction", "both ways", Mood::Plain).into(),
        Extent::ToFace => HBox::new(vec![
            ReferenceInput::new(
                "Up to",
                args.up_to.clone(),
                ui::set(args, |a, face| a.up_to = Some(face)),
            )
            .of_placed(true)
            .into(),
            flip(),
        ])
        .into(),
        Extent::ThroughAll | Extent::ToNext => {
            let way = if args.flip {
                "against the normal"
            } else {
                "along the normal"
            };
            HBox::new(vec![
                Label::new("Direction", way, Mood::Plain).into(),
                flip(),
            ])
            .into()
        }
    };
    vec![row]
}

impl workpiece_core::Choices for Extent {
    const ALL: &'static [Self] = &Self::ALL;

    fn label(self) -> &'static str {
        Self::label(self)
    }

    fn icon(self) -> Option<&'static str> {
        Some(match self {
            Extent::Distance => "extent-distance",
            Extent::Symmetric => "extent-symmetric",
            Extent::ThroughAll => "extent-through",
            Extent::ThroughBoth => "extent-through-both",
            Extent::ToNext => "extent-next",
            Extent::ToFace => "extent-face",
        })
    }
}

/// Whether the areas `regions` of `profile` (in `frame`), swept the way
/// asked, meet the material of the solid bodies of `topo`: looked for
/// from points spread over the areas, along the way out as far as the
/// bodies reach, more closely near the sketch.
fn meeting<'a>(
    topo: &'a workpiece_core::world::Topo,
    profile: &'a workpiece_core::world::Profile,
    regions: &[usize],
    frame: &'a Frame,
) -> impl Fn(Point3) -> bool + 'a {
    let all: Vec<_> = bodies::solids(topo).into_iter().map(|b| b.0).collect();
    let solids: Vec<_> = all.iter().filter_map(|b| read(topo, *b).ok()).collect();
    // Points inside the areas: of a grid over each, those its outline
    // holds and no hole of it does.
    let inside = |p: Point2, outline: &[Point2]| {
        let mut odd = false;
        for (k, a) in outline.iter().enumerate() {
            let b = outline[(k + 1) % outline.len()];
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                odd = !odd;
            }
        }
        odd
    };
    let mut points: Vec<Point3> = Vec::new();
    for &r in regions {
        let region = &profile.regions[r];
        let outer = sweep::outline_points(profile, &region.outer);
        let holes: Vec<Vec<Point2>> = region
            .holes
            .iter()
            .map(|h| sweep::outline_points(profile, h))
            .collect();
        let (Some(lo), Some(hi)) = (
            outer.iter().copied().reduce(Point2::min),
            outer.iter().copied().reduce(Point2::max),
        ) else {
            continue;
        };
        let inside_area = |p: Point2| inside(p, &outer) && !holes.iter().any(|h| inside(p, h));
        for i in 0..5 {
            for j in 0..5 {
                let p = lo + (hi - lo) * Point2::new(0.1 + 0.2 * i as f64, 0.1 + 0.2 * j as f64);
                if inside_area(p) {
                    points.push(frame.place(p));
                }
            }
        }
        // (And just inside its outline: an area that reaches into a wall
        // only at its edges — a groove — meets it there.)
        let nudge = (hi - lo).length() * 1e-3;
        for w in outer.windows(2) {
            let (a, b) = (w[0], w[1]);
            let Some(along) = (b - a).try_normalize() else {
                continue;
            };
            let middle = (a + b) / 2.0;
            for p in [a + along * nudge, middle, b - along * nudge] {
                for side in [-1.0, 1.0] {
                    let q = p + along.perp() * (nudge * side);
                    if inside_area(q) {
                        points.push(frame.place(q));
                    }
                }
            }
        }
    }
    move |way: Point3| {
        let holders: Vec<_> = solids.iter().map(workpiece_boolean::Holder::new).collect();
        points.iter().any(|&p| {
            let Some(far) = bodies::reach(topo, &all, p, way).filter(|far| *far > 1e-9) else {
                return false;
            };
            (1..=32).any(|k| {
                let t = (f64::from(k) / 32.0).powi(2);
                let q = p + way * (far * t);
                holders.iter().any(|h| h.holds(q) == Some(true))
            })
        })
    }
}
