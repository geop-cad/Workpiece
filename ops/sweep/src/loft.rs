//! Loft: a solid or a surface through sections, along guide rails,
//! its sections lined up by points that go to each other.

use std::collections::BTreeMap;

use workpiece_core::math::Point3;
use workpiece_core::widgets::{Check, HBox, Label, Mood, ToolButton};
use workpiece_core::world::topo::Curve3;
use workpiece_core::{Anything, Builder, EditContext, Hotkey, Operation, Reference, Widget};
use workpiece_shape::bodies::{Combine, Joined};

use crate::swept_loft::{
    Curves, Rail, Role, Section, SweptLoftArgs, at_share, curves_of, lengths_along, plane_normal,
};

/// What a loft goes through, along what, and how.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
pub struct LoftArgs {
    /// The sections, in order: sketches (their areas; for a surface their
    /// curves, open too), faces (their outlines), edges or curves — each
    /// one or several curves one after the other; how it leaves the
    /// first and arrives at the last.
    #[arg(nested, with = "sections_field")]
    pub sections: Vec<Section>,
    /// Guide rails it runs along, from the first section to the last
    /// (each touching every section).
    #[serde(default)]
    #[arg(with = "guides_field")]
    pub guides: Vec<Reference<Anything>>,
    /// Points that go to each other across the sections: of each point,
    /// its share of the way around each section from where the section
    /// starts (along the part that counts, where only a part does).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[arg(with = "points_field", group = "Lined up")]
    pub points: Vec<Vec<f64>>,
    /// Of a surface: the part of each section that counts, from a share
    /// of the way around it to another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[arg(hidden)]
    pub part: Option<[Vec<f64>; 2]>,
    /// Whether it makes a surface, not a solid.
    #[serde(default)]
    #[arg(hidden)]
    pub surface: bool,
    /// What the solid does to the bodies there are.
    #[serde(default)]
    #[arg(choice, label = "Result", group = "Result", when = "!self.surface")]
    pub combine: Combine,
    /// The body it is combined with; `None` for every solid body.
    #[serde(default)]
    #[arg(
        label = "With",
        empty = "All bodies",
        group = "Result",
        when = "!self.surface && self.combine != Combine::NewBody"
    )]
    pub target: Option<Reference<workpiece_core::world::topo::BodyId>>,
    /// Whether the surface is sewn to the surfaces it runs along, or is
    /// one of its own.
    #[serde(default)]
    #[arg(choice, label = "Result", group = "Result", when = "self.surface")]
    pub joined: Joined,
}

impl Default for LoftArgs {
    fn default() -> Self {
        Self {
            sections: Vec::new(),
            guides: Vec::new(),
            points: Vec::new(),
            part: None,
            surface: false,
            combine: Combine::Join,
            target: None,
            joined: Joined::Join,
        }
    }
}

/// Lofts through sections: a solid (`{id}/…`, combined as asked) or a
/// surface, along the guide rails, leaving its first and arriving at its
/// last section as asked; its sections cut at the points that line them
/// up, each piece lofted into the like piece of the next.
pub type Loft = workpiece_core::Step<LoftArgs>;

impl LoftArgs {
    /// The same loft, as the sweep and loft step has it.
    pub fn as_swept(&self) -> SweptLoftArgs {
        SweptLoftArgs {
            sections: self.sections.clone(),
            rails: self
                .guides
                .iter()
                .map(|g| Rail {
                    of: g.clone(),
                    also: Vec::new(),
                    role: Role::Guide,
                })
                .collect(),
            surface: self.surface,
            combine: self.combine,
            target: self.target.clone(),
            joined: self.joined,
            align: self.points.clone(),
            part: self.part.clone(),
            ..SweptLoftArgs::default()
        }
    }
}

impl Operation for LoftArgs {
    const KIND: &'static str = "Loft";
    type EditState = ();

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        anyhow::ensure!(
            self.sections.len() >= 2,
            "a loft goes through two sections or more"
        );
        let swept = self.as_swept();
        crate::swept_loft::or_attempt(swept.made(id, builder), || swept.made(id, builder))
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        (): &(),
    ) -> workpiece_core::EditVisualization<workpiece_core::Edit<LoftArgs, ()>> {
        let fields = workpiece_core::Arguments::fields(self, context);
        let mut handles = BTreeMap::new();
        // How far it keeps to the way it leaves its first section and
        // arrives at its last (as the sweep and loft step drags them).
        let swept = self.as_swept();
        let n = self.sections.len();
        if n >= 2 {
            for (k, other) in [(0, n - 1), (n - 1, 0)] {
                if let Some(handle) =
                    crate::swept_loft::leaving_handle(context.world, &swept, k, other)
                {
                    let was = self.clone();
                    let handle = handle.map(move |s: SweptLoftArgs| LoftArgs {
                        sections: s.sections,
                        ..was.clone()
                    });
                    handles.insert(format!("section{k}"), handle);
                }
            }
        }
        // Each point on each section, dragged around it (snapping to its
        // corners and the middles of its sides); the start and end too.
        for (j, section) in self.sections.iter().enumerate() {
            let Some(curves) = section_curves(context.world, section, self.surface) else {
                continue;
            };
            let normal = plane_normal(&curves);
            let mut knob = |name: String, share: f64, put: Put| {
                let at = point_at(&curves, share);
                let was = self.clone();
                let around = curves.clone();
                let handle = workpiece_core::handles::PlanarHandle::new(at, normal, move |p| {
                    let mut new = was.clone();
                    put(&mut new, snapped(&around, share_of(&around, p)));
                    new
                });
                if let Some(handle) = handle {
                    handles.insert(name, handle.into());
                }
            };
            for (k, point) in self.points.iter().enumerate() {
                let share = point.get(j).copied().unwrap_or(0.0);
                knob(
                    format!("point{k}/{j}"),
                    share,
                    Box::new(move |a: &mut LoftArgs, x: f64| {
                        if let Some(p) = a.points.get_mut(k) {
                            p.resize(p.len().max(j + 1), 0.0);
                            p[j] = x;
                        }
                    }),
                );
            }
            if let Some([from, to]) = &self.part {
                for (end, list) in [(0usize, from), (1usize, to)] {
                    let share = list.get(j).copied().unwrap_or(end as f64);
                    knob(
                        format!("part{end}/{j}"),
                        share,
                        Box::new(move |a: &mut LoftArgs, x: f64| {
                            if let Some(part) = &mut a.part {
                                let list = &mut part[end];
                                list.resize(list.len().max(j + 1), end as f64);
                                list[j] = x;
                            }
                        }),
                    );
                }
            }
        }
        let mut shown = workpiece_core::EditVisualization::new(
            workpiece_core::widgets::VBox::new(fields),
            handles,
        );
        // How it leaves its first section and arrives at its last, chosen
        // where the section is (as a boundary's sides are).
        if n >= 2 {
            for (k, said) in [(0, "Start"), (n - 1, "End")] {
                let Some(curves) = section_curves(context.world, &self.sections[k], self.surface)
                else {
                    continue;
                };
                shown = shown.pinning(point_at(&curves, 0.5), end_choice(self, k, said));
            }
        }
        shown.map(workpiece_core::Edit::args)
    }

    fn summary(&self) -> String {
        let names: Vec<&str> = self.sections.iter().map(|s| s.of.name()).collect();
        let along = match self.guides.len() {
            0 => String::new(),
            1 => ", 1 guide".to_owned(),
            n => format!(", {n} guides"),
        };
        format!("through {}{along}", names.join(", "))
    }
}

/// How the loft leaves section `k` (its first or last), to choose from a
/// list labelled `label`.
fn end_choice(args: &LoftArgs, k: usize, label: &str) -> workpiece_core::widgets::Choice<LoftArgs> {
    use crate::swept_loft::SectionEnd;
    use workpiece_core::arguments::Choices;
    let (now, all) = (args.clone(), SectionEnd::ALL);
    workpiece_core::widgets::Choice::new(
        label.to_owned(),
        all.iter().map(|c| c.label().to_owned()).collect(),
        all.iter()
            .position(|c| *c == args.sections[k].end)
            .unwrap_or(0),
        move |i| {
            let mut new = now.clone();
            new.sections[k].end = all[i.min(all.len() - 1)];
            new
        },
    )
    .with_icons(all.iter().map(|c| c.icon()).collect())
    .with_icon("f-extent")
    .drop_down()
}

/// The box of the guide rails, as the sections' is: a row each, named,
/// with a ✕ that takes it out, dragged up or down by its handle.
fn guides_field(args: &LoftArgs, context: &EditContext<'_>) -> Vec<Widget<LoftArgs>> {
    use workpiece_core::Source;
    use workpiece_core::widgets::ReferenceList;
    let picked: Vec<Source> = args.guides.iter().map(|g| g.source.clone()).collect();
    let captions = picked
        .iter()
        .map(|g| crate::swept_loft::caption(context.world, std::slice::from_ref(g)))
        .collect();
    let (was, gone, moved) = (args.clone(), args.clone(), args.clone());
    let set = move |picked: Vec<Source>| LoftArgs {
        guides: picked.into_iter().map(Reference::new).collect(),
        ..was.clone()
    };
    let kinds = vec![
        workpiece_core::ReferenceKind::Profile,
        workpiece_core::ReferenceKind::SketchCurve,
        workpiece_core::ReferenceKind::Edge,
    ];
    vec![
        ReferenceList::new("Guide rails", kinds, picked, set)
            .with_icon("f-sketch")
            .shown_as_sets(
                captions,
                move |i| {
                    let mut new = gone.clone();
                    if i < new.guides.len() {
                        new.guides.remove(i);
                    }
                    new
                },
                move |from, to| {
                    let mut new = moved.clone();
                    crate::swept_loft::reorder(&mut new.guides, from, to);
                    new
                },
            )
            .into(),
    ]
}

/// The curves of the section `source` (of the first outline, of one that
/// closes), one after the other.
fn section_curves(
    world: &workpiece_core::World,
    section: &Section,
    surface: bool,
) -> Option<Vec<Curve3>> {
    match curves_of(world, section, surface).ok()? {
        Curves::Closed(mut loops) => (!loops.is_empty()).then(|| loops.remove(0).0),
        Curves::Open(curves, _) => Some(curves),
    }
}

/// The point `share` of the way along `curves`.
fn point_at(curves: &[Curve3], share: f64) -> Point3 {
    let (k, t) = at_share(curves, share);
    curves[k].point_at(t)
}

/// How far along `curves` (one after the other) the point of them
/// nearest `p` is, as a share of their length.
fn share_of(curves: &[Curve3], p: Point3) -> f64 {
    const STEPS: usize = 256;
    let mut before = 0.0;
    let mut best = (f64::INFINITY, 0.0);
    let mut whole = 0.0;
    for curve in curves {
        let lengths = lengths_along(curve, STEPS);
        let (a, b) = curve.domain();
        for (i, l) in lengths.iter().enumerate() {
            let q = curve.point_at(a + (b - a) * i as f64 / STEPS as f64);
            let d = q.distance(p);
            if d < best.0 {
                best = (d, before + l);
            }
        }
        before += lengths[STEPS];
        whole += lengths[STEPS];
    }
    if whole > 0.0 { best.1 / whole } else { 0.0 }
}

/// `share` snapped to a corner of `curves` or the middle of one of them,
/// where it is within a thirtieth of the way around of one.
fn snapped(curves: &[Curve3], share: f64) -> f64 {
    const STEPS: usize = 64;
    let lengths: Vec<f64> = curves
        .iter()
        .map(|c| lengths_along(c, STEPS)[STEPS])
        .collect();
    let whole: f64 = lengths.iter().sum();
    if whole <= 0.0 {
        return share;
    }
    let mut marks = vec![0.0];
    let mut at = 0.0;
    for l in &lengths {
        marks.push((at + l / 2.0) / whole);
        at += l;
        marks.push(at / whole);
    }
    marks
        .into_iter()
        .filter(|m| (m - share).abs() <= 1.0 / 30.0)
        .min_by(|a, b| (a - share).abs().total_cmp(&(b - share).abs()))
        .unwrap_or(share)
}

/// The box of the sections (as the sweep and loft step has it: sets of
/// curves, the ends held as asked), for the loft.
fn sections_field(args: &LoftArgs, context: &EditContext<'_>) -> Vec<Widget<LoftArgs>> {
    let swept = args.as_swept();
    crate::swept_loft::sections_field(&swept, context)
        .into_iter()
        .map(|widget| {
            let was = args.clone();
            widget.map(move |s: SweptLoftArgs| LoftArgs {
                sections: s.sections,
                ..was.clone()
            })
        })
        .collect()
}

/// Puts a dragged share into the right place of the step.
type Put = Box<dyn Fn(&mut LoftArgs, f64)>;

/// The rows that line the sections up: a button that adds a point to
/// every section, a row of each point with a button that takes it away,
/// and whether only a part of each section counts.
fn points_field(args: &LoftArgs, _: &EditContext<'_>) -> Vec<Widget<LoftArgs>> {
    let n = args.sections.len();
    let mut out: Vec<Widget<LoftArgs>> = Vec::new();
    let was = args.clone();
    let add = ToolButton::new("point-add", "Add point", Hotkey::key('A'), move || {
        let mut new = was.clone();
        // Halfway between the last point and the one after it around
        // (at the start, the first).
        let point: Vec<f64> = (0..n)
            .map(|j| match new.points.last() {
                None => 0.0,
                Some(last) => {
                    let at = last.get(j).copied().unwrap_or(0.0);
                    (at + 1.0) / 2.0
                }
            })
            .collect();
        new.points.push(point);
        new
    })
    .with_hint("Add a point to every section, at the same place on each; drag it on each section where it is to go");
    out.push(add.into());
    for k in 0..args.points.len() {
        let was = args.clone();
        let remove = ToolButton::new(
            "point-remove",
            "Remove",
            Hotkey::named(workpiece_core::Key::Delete),
            move || {
                let mut new = was.clone();
                new.points.remove(k);
                new
            },
        );
        out.push(
            HBox::new(vec![
                Label::new("", format!("Point {}", k + 1), Mood::Plain).into(),
                remove.into(),
            ])
            .into(),
        );
    }
    if args.surface {
        let was = args.clone();
        out.push(
            Check::new(
                "Only a part of each section",
                args.part.is_some(),
                move |on| {
                    let mut new = was.clone();
                    new.part = on.then(|| [vec![0.0; n], vec![0.5; n]]);
                    new
                },
            )
            .into(),
        );
    }
    out
}
