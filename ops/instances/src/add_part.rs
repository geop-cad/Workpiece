//! [`AddPart`]: another part, built and placed at a pose.

use workpiece_core::math::Point3;
use workpiece_core::widgets::{Choice, FileInput, VBox};
use workpiece_core::{Builder, EditVisualization, Operation};

/// The extension of part files.
pub const PART_EXTENSION: &str = "wpc";

/// Which part to place, and where.
#[derive(
    Debug,
    Clone,
    Default,
    PartialEq,
    serde::Serialize,
    serde::Deserialize,
    workpiece_core::Arguments,
)]
pub struct AddPartArgs {
    /// The placed part's path in the workspace.
    #[arg(with = "fields_of")]
    pub part: String,
    /// Which variant of the part to place (a row of its table); `None`
    /// for the part as it is by default.
    #[serde(default)]
    #[arg(hidden)]
    pub variant: Option<String>,
    /// How it is held: fixed or not, and by its mates, each between a
    /// reference on what is in the assembly already and one of its own.
    #[serde(default)]
    #[arg(hidden)]
    pub hold: crate::placing::Hold,
    /// Which of the part's bodies come along, by name; none named, all
    /// of them. (One part's bodies are made parts of their own so: a
    /// part that places it and takes one.)
    #[serde(default)]
    #[arg(hidden)]
    pub bodies: Vec<String>,
    /// From where its step is shown in assembly instructions, in this
    /// part's frame: the 3D view as it was when it was taken. Where none
    /// is, from where what it puts in shows best.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[arg(hidden)]
    pub view: Option<workpiece_core::world::Viewpoint>,
    /// What is said of how it is put in, under its step's caption in
    /// assembly instructions.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[arg(hidden)]
    pub text: String,
}

impl AddPartArgs {
    /// `world`, the part built, with only the bodies that come along.
    pub fn taken(
        &self,
        world: std::sync::Arc<workpiece_core::World>,
    ) -> anyhow::Result<std::sync::Arc<workpiece_core::World>> {
        if self.bodies.is_empty() {
            return Ok(world);
        }
        let topo = &world.topo;
        let named = |id| topo.name_of(id).map(str::to_owned);
        let all: Vec<_> = topo
            .bodies()
            .iter()
            .map(|(id, _)| (id, named(id)))
            .collect();
        if let Some(missing) = self
            .bodies
            .iter()
            .find(|b| !all.iter().any(|(_, n)| n.as_ref() == Some(*b)))
        {
            anyhow::bail!("the part {} has no body {missing:?}", self.part);
        }
        let mut only = (*world).clone();
        let mut gone = Vec::new();
        for (id, name) in all {
            if !name.as_ref().is_some_and(|n| self.bodies.contains(n)) {
                workpiece_boolean::remove(&mut only.topo, id);
                gone.extend(name);
            }
        }
        // What is said of what is gone goes with it: looks and threads
        // of its faces and of it, its mass, and what is noted on it.
        let topo = &only.topo;
        only.looks.retain(|name, _| topo.lookup(name).is_some());
        only.threads.retain(|_, t| topo.lookup(&t.face).is_some());
        for mass in only.masses.values_mut() {
            mass.bodies.retain(|body, _| !gone.contains(body));
        }
        only.masses.retain(|_, m| !m.bodies.is_empty());
        let reach = reach(topo);
        only.annotations
            .retain(|_, a| feature_points(&a.note).iter().all(|p| within(reach, *p)));
        // It is another world than the part's whole: what is kept of
        // a world by its stamp (how it is drawn, picked) is not this.
        if only.stamp != 0 {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (only.stamp, &self.bodies).hash(&mut h);
            only.stamp = h.finish().max(1);
        }
        Ok(std::sync::Arc::new(only))
    }
}

/// The box around the bodies of `topo` (around their faces' control
/// points and their vertices), if it has any.
fn reach(topo: &workpiece_core::world::topo::Topo) -> Option<(Point3, Point3)> {
    let mut points: Vec<Point3> = topo.vertices().iter().map(|(_, v)| v.point).collect();
    for (_, face) in topo.faces().iter() {
        if let Some(surface) = topo.surface(face.surface) {
            points.extend(surface.control_points().iter().copied());
        }
    }
    let first = *points.first()?;
    Some(
        points
            .iter()
            .fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p))),
    )
}

/// Whether `p` is in the box `reach` (give or take a little).
fn within(reach: Option<(Point3, Point3)>, p: Point3) -> bool {
    reach.is_some_and(|(lo, hi)| {
        let slack = 1e-6 * (1.0 + (hi - lo).length());
        p.cmpge(lo - Point3::splat(slack)).all() && p.cmple(hi + Point3::splat(slack)).all()
    })
}

/// The points of the model an annotation is of (not where its text
/// stands): what it is noted on lies there.
fn feature_points(note: &workpiece_core::world::Note) -> Vec<Point3> {
    use workpiece_core::world::{Measured, Note};
    let of = |m: &Measured| match *m {
        Measured::Length { from, to, .. } => vec![from, to],
        Measured::Radial { centre, .. }
        | Measured::Diameter { centre, .. }
        | Measured::Radius { centre, .. } => vec![centre],
        Measured::Angle { at, .. } => vec![at],
    };
    match note {
        Note::Dimension { measured, .. } => of(measured),
        Note::Datum { on, .. } | Note::Geometric { on, .. } | Note::Texture { on, .. } => vec![*on],
        Note::Hole { centre, .. } => vec![*centre],
    }
}

/// Builds another part of the workspace and places it, as an instance
/// named after the operation's id, at a pose.
pub type AddPart = workpiece_core::Step<AddPartArgs>;

impl Operation for AddPartArgs {
    const KIND: &'static str = "AddPart";
    /// How many times its going in was asked to be shown: each time it
    /// is, it is played again.
    type EditState = u32;

    fn settles(&self) -> bool {
        true
    }

    fn placed(&self) -> Option<(&str, Option<&str>)> {
        Some((&self.part, self.variant.as_deref()))
    }

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        // (Nothing is changed here: what it makes is put in by the
        // builder.)
        let mut out = workpiece_boolean::Out::default();
        let world = builder.build(&self.part, self.variant.as_deref())?;
        let world = self.taken(world)?;
        crate::placing::place(&mut out.made, builder, id, world, &self.hold)?;
        // How its step is shown: from where, and what is said of it.
        for (_, placed) in &mut out.made.instances {
            if let Some(placed) = placed {
                placed.assembling.view = self.view;
                placed.assembling.text = self.text.clone();
            }
        }
        Ok(out.made)
    }

    fn visualize_edit(
        &self,
        context: &workpiece_core::EditContext<'_>,
        runs: &u32,
    ) -> EditVisualization<workpiece_core::Edit<AddPartArgs, u32>> {
        // The dialog chooses the part's file, its variant, its bodies
        // and how it is held: by its mates (dragged in the view as far
        // as they let it), or fixed (its pose typed, or the gizmo
        // dragged).
        let args = self.clone();
        // The fields the arguments give; where it is is the cache's.
        let fields = workpiece_core::Arguments::fields(&args, context);
        let (pose, gizmo) = crate::placing::placement(context.step, context, &self.hold);
        let mut all: Vec<workpiece_core::Widget<workpiece_core::Edit<AddPartArgs, u32>>> = fields
            .into_iter()
            .map(|field| field.map(workpiece_core::Edit::args))
            .collect();
        all.extend(pose);
        all.extend(shown_fields(self, context, *runs));
        let mut shown = EditVisualization::new(VBox::new(all), gizmo);
        // Its going in, played in the view as often as it is asked.
        if *runs > 0 {
            shown.playback = Some(workpiece_core::playback::Playback::Inserting {
                instance: context.step.to_owned(),
                run: *runs,
            });
        }
        shown
    }

    fn summary(&self) -> String {
        let op = self;
        let fixed = op.hold.said();
        let taken = match op.bodies.len() {
            0 => String::new(),
            _ => format!(" ({})", op.bodies.join(", ")),
        };
        match &op.variant {
            Some(variant) => format!("places {} [{variant}]{taken}{fixed}", op.part),
            None => format!("places {}{taken}{fixed}", op.part),
        }
    }
}

/// The fields that say how its step is shown in assembly instructions:
/// what is said of it, from where it is seen (the 3D view as it is,
/// taken), and the button that plays its going in, in the view.
fn shown_fields(
    args: &AddPartArgs,
    context: &workpiece_core::EditContext<'_>,
    runs: u32,
) -> Vec<workpiece_core::Widget<workpiece_core::Edit<AddPartArgs, u32>>> {
    use workpiece_core::Edit;
    use workpiece_core::hotkey::Hotkey;
    use workpiece_core::widgets::{HBox, Label, Mood, TextInput, ToolButton};
    let text = {
        let args = args.clone();
        move |text: String| {
            Edit::args(AddPartArgs {
                text: text.trim_end().to_owned(),
                ..args.clone()
            })
        }
    };
    let camera = context.parts.camera();
    let take = {
        let (args, camera) = (args.clone(), camera.clone());
        move || {
            let view = camera.as_ref().and_then(|c| c()).or(args.view);
            Edit::args(AddPartArgs {
                view,
                ..args.clone()
            })
        }
    };
    let clear = {
        let args = args.clone();
        move || {
            Edit::args(AddPartArgs {
                view: None,
                ..args.clone()
            })
        }
    };
    let said = match args.view {
        Some(_) => "Its own, taken",
        None => "Where what it puts in shows best",
    };
    vec![
        TextInput::new("Instructions", args.text.clone(), text)
            .multiline()
            .into(),
        HBox::new(vec![
            Label::new("View", said, Mood::Plain).into(),
            ToolButton::new("view-take", "Use this view", Hotkey::shift('V'), take)
                .with_hint("Show its step in assembly instructions as the 3D view is now")
                .disabled(camera.is_none().then(|| "There is no 3D view".to_owned()))
                .into(),
            ToolButton::new("view-go", "Clear the view", Hotkey::shift('K'), clear)
                .with_hint("Show its step from where what it puts in shows best")
                .disabled(
                    args.view
                        .is_none()
                        .then(|| "It has no view of its own".to_owned()),
                )
                .into(),
        ])
        .into(),
        ToolButton::new(
            "preview-assembly",
            "Preview assembly",
            Hotkey::shift('P'),
            move || Edit::state(runs + 1),
        )
        .with_hint("Play how it goes in: along its way, stretched where it gives way, then let go")
        .into(),
    ]
}

/// The fields that say what part it is, which of its variants, and
/// how it is held: fixed or not, and its mates.
fn fields_of(
    args: &AddPartArgs,
    context: &workpiece_core::EditContext<'_>,
) -> Vec<workpiece_core::Widget<AddPartArgs>> {
    let args = args.clone();
    let with_part = {
        let args = args.clone();
        // Another part has other variants.
        move |part| AddPartArgs {
            part,
            variant: None,
            bodies: Vec::new(),
            ..args.clone()
        }
    };
    let mut fields: Vec<workpiece_core::Widget<AddPartArgs>> =
        vec![FileInput::new("Part", args.part.clone(), PART_EXTENSION, with_part).into()];
    // The part as it is by default, or one of its variants.
    let variants = context.parts.variants(&args.part);
    if !variants.is_empty() || args.variant.is_some() {
        let mut options = vec!["Default".to_owned()];
        options.extend(variants.iter().cloned());
        let known = args
            .variant
            .as_ref()
            .map(|v| variants.iter().position(|o| o == v));
        let selected = match known {
            None => 0,
            Some(Some(i)) => i + 1,
            // A variant the part no longer has still shows.
            Some(None) => {
                options.push(args.variant.clone().unwrap_or_default());
                options.len() - 1
            }
        };
        let with_variant = {
            let (args, options) = (args.clone(), options.clone());
            move |i: usize| AddPartArgs {
                variant: (i > 0).then(|| options[i].clone()),
                ..args.clone()
            }
        };
        fields.push(Choice::new("Variant", options, selected, with_variant).into());
    }
    // Which of its bodies come along (where it has more than one).
    let bodies = context.parts.bodies(&args.part, args.variant.as_deref());
    if bodies.len() > 1 {
        let with = {
            let args = args.clone();
            move |bodies| AddPartArgs {
                bodies,
                ..args.clone()
            }
        };
        fields.extend(crate::placing::bodies_fields(
            context.step,
            &bodies,
            &args.bodies,
            with,
        ));
    }
    // How it is held: fixed or not, and its mates, each a reference on
    // what is there, one of its own and the constraint between them.
    for field in crate::placing::hold_fields(&args.hold, context.step, None) {
        let args = args.clone();
        fields.push(field.map(move |hold| AddPartArgs {
            hold,
            ..args.clone()
        }));
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use workpiece_core::math::Point3;
    use workpiece_core::{Pose, World};

    /// A builder that knows one part, `bolt`, with an empty world.
    struct OneBolt(World, workpiece_core::Cache);

    impl Builder for OneBolt {
        fn world(&self) -> &World {
            &self.0
        }

        fn put(&mut self, made: workpiece_core::Made<'_>) -> anyhow::Result<()> {
            made.put(&mut self.0, &mut self.1)
        }

        fn cache(&self) -> &workpiece_core::Cache {
            &self.1
        }

        fn parameters(&self) -> &workpiece_core::Parameters {
            &workpiece_core::measure::NO_PARAMETERS
        }

        fn build(&self, path: &str, _: Option<&str>) -> anyhow::Result<Arc<World>> {
            anyhow::ensure!(path == "bolt", "no part {path:?}");
            Ok(Arc::new(World::new()))
        }
    }

    fn add(id: &str, part: &str) -> AddPart {
        AddPart {
            id: id.into(),
            args: AddPartArgs {
                part: part.into(),
                ..Default::default()
            },
        }
    }

    #[test]
    fn parts_are_placed_where_the_cache_has_them() -> anyhow::Result<()> {
        let mut b = OneBolt(World::new(), Default::default());
        let right = Pose::from_translation(Point3::X);
        b.1.replace("right", crate::assembly::kept(&right));
        add("left", "bolt").apply(&mut b)?;
        add("right", "bolt").apply(&mut b)?;
        assert_eq!(b.0.instances.len(), 2);
        assert_eq!(b.0.instances["left"].pose, Pose::IDENTITY);
        let placed = &b.0.instances["right"];
        assert!(placed.pose.translation().abs_diff_eq(Point3::X, 1e-12));

        assert!(add("right", "bolt").apply(&mut b).is_err());
        assert!(add("other", "nope").apply(&mut b).is_err());
        assert_eq!(b.0.instances.len(), 2);
        Ok(())
    }

    #[test]
    fn what_is_said_of_the_bodies_left_out_stays_behind() -> anyhow::Result<()> {
        let mut b = OneBolt(World::new(), Default::default());
        for (id, size) in [("a", 1.0), ("b", 2.0)] {
            let (sketch, extrude) = workpiece_ops_testing::block_steps(id, "origin", [size; 3]);
            sketch.apply(&mut b)?;
            extrude.apply(&mut b)?;
        }
        let look = workpiece_core::world::Look {
            colour: Some([255, 0, 0]),
            ..Default::default()
        };
        b.0.looks.insert("a".into(), look.clone());
        b.0.looks.insert("b".into(), look);
        let args = AddPartArgs {
            part: "pair".into(),
            bodies: vec!["a".into()],
            ..Default::default()
        };
        let only = args.taken(Arc::new(b.0.clone()))?;
        assert_eq!(only.topo.bodies().len(), 1);
        assert_eq!(only.looks.keys().collect::<Vec<_>>(), ["a"]);
        // A body it does not have is said so.
        let wrong = AddPartArgs {
            bodies: vec!["c".into()],
            ..args
        };
        assert!(wrong.taken(Arc::new(b.0)).is_err());
        Ok(())
    }

    #[test]
    fn its_pose_is_typed_into_the_cache_while_it_is_fixed() -> anyhow::Result<()> {
        let mut op = add("b", "bolt");
        op.args.hold = crate::Hold::fixed();
        let world = Arc::new(World::new());
        let cache = workpiece_core::Cache::default();
        let context = workpiece_core::EditContext::standalone(&world, &cache);
        let edit = op.args.visualize_edit(&context, &0);
        // Fixed: its pose, typed or moved by the gizmo.
        assert!(matches!(
            edit.handles.get("pose"),
            Some(workpiece_core::handles::Handle::Gizmo(_))
        ));
        let mut pose = None;
        edit.dialog.visit(&mut |w| {
            if let workpiece_core::Widget::PoseInput(input) = w {
                pose = input.set_position(workpiece_core::math::Axis::Y, 1.0);
            }
        });
        let edit = pose.expect("the pose field");
        // The arguments stay; what the step keeps is where the part is.
        assert!(edit.args.is_none());
        let mut cache = workpiece_core::Cache::default();
        cache.replace("b", edit.kept.expect("where the part is"));
        let moved = Pose::from_translation(Point3::Y);
        assert_eq!(crate::assembly::placed(&cache, "b"), moved);
        // Held by its mates, it has no pose of its own to type, nor a
        // gizmo: it is dragged in the view.
        let origin = crate::Anchor {
            instance: vec!["base".into()],
            source: workpiece_core::Source::Datum("origin".into()),
            snap: crate::connector::Snap::Datum,
        };
        op.args.hold = crate::Hold::joint(
            workpiece_core::world::JointKind::Fastened,
            origin.clone(),
            crate::Anchor {
                instance: Vec::new(),
                ..origin
            },
        );
        let edit = op.args.visualize_edit(&context, &0);
        let mut any = false;
        edit.dialog.visit(&mut |w| {
            any |= matches!(w, workpiece_core::Widget::PoseInput(_));
        });
        assert!(!any && edit.handles.is_empty());
        Ok(())
    }
}
