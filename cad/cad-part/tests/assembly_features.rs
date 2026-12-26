//! Assembly features: steps of an assembly that edit placed parts, built
//! in stages, kept, and refused where they go round in a circle.

use std::collections::BTreeMap;
use std::sync::Arc;

use workpiece_boolean::{measure, read};
use workpiece_core::math::Point3;
use workpiece_core::world::ORIGIN;
use workpiece_core::world::topo::BodyId;
use workpiece_core::{Axis, Pose, Reference, Source, Targets, World};
use workpiece_ops_bodies::{CombineArgs, CombineBodies};
use workpiece_ops_instances::{
    AddPart, AddPartArgs, AssemblyFeature, AssemblyFeatureArgs, Hold, MirrorPart, MirrorPartArgs,
    PatternPart, PatternPartArgs,
};
use workpiece_ops_sweep::{Extent, Extrude, ExtrudeArgs, RevolveArgs};
use workpiece_ops_testing::{PI, block_face, block_steps, close, cylinder_steps, sketch_step, xy};
use workpiece_part::features::stands_for;
use workpiece_part::{
    AnyOperation, Built, Cancel, Engine, Part, StepFailed, Workspace, WorkspaceError,
};
use workpiece_shape::bodies::Combine;

/// A part of one block `body`, centred on its origin.
fn plate(size: [f64; 3]) -> Part {
    let (sketch, extrude) = block_steps("body", ORIGIN, size);
    Part::new(vec![sketch.into(), extrude.into()])
}

/// A part placed as `id`, fixed where it is.
fn place(id: &str, part: &str) -> AnyOperation {
    let hold = Hold {
        fixed: true,
        ..Hold::default()
    };
    AddPart {
        id: id.into(),
        args: AddPartArgs {
            part: part.into(),
            hold,
            ..AddPartArgs::default()
        },
    }
    .into()
}

/// What `name` names of what is placed as `instance`.
fn of(instance: &str, name: &str) -> Source {
    Source::placed(&[instance.to_owned()], Source::Topology(name.to_owned()))
}

fn bodies(all: &[(&str, &str)]) -> Targets {
    Targets(all.iter().map(|(i, b)| Reference::new(of(i, b))).collect())
}

/// A round hole `id` of `radius` at (`x`, `y`), cut through `target`.
fn bore(id: &str, [x, y]: [f64; 2], radius: f64, target: Targets) -> Vec<AnyOperation> {
    let sketched = format!("{id}-sketch");
    let sketch = sketch_step(&sketched, xy(), None, &[([x, y], radius)]);
    let mut extrude = ExtrudeArgs::of(id, Some(sketched), false);
    extrude.args.extent = Extent::ThroughBoth;
    extrude.args.combine = Combine::Cut;
    extrude.args.target = target;
    vec![sketch.into(), extrude.into()]
}

/// Two plates, one on the other, and a hole through both.
fn plates() -> Workspace {
    let mut steps = vec![place("base", "p/base.wpc"), place("cover", "p/cover.wpc")];
    let both = bodies(&[("base", "body"), ("cover", "body")]);
    steps.extend(bore("bore", [5.0, 0.0], 2.0, both));
    let top = Pose::from_translation(Point3::new(0.0, 0.0, 3.0));
    let asm = Part::new(steps).placing("cover", &top);
    let mut ws = Workspace::new(BTreeMap::from([
        ("p/asm.wpc".to_owned(), asm),
        ("p/base.wpc".to_owned(), plate([20.0, 20.0, 4.0])),
        ("p/cover.wpc".to_owned(), plate([20.0, 20.0, 2.0])),
    ]));
    ws.follow("p/asm.wpc", None);
    ws
}

fn build(engine: &Engine, ws: &Workspace, path: &str) -> anyhow::Result<Built> {
    engine.build(&Arc::new(ws.clone()), path, None, &|_| true, &Cancel::new())
}

fn volume(world: &World, body: &str) -> f64 {
    let id: BodyId = world.topo.resolve(body).expect("the body");
    assert_eq!(world.topo.validate(), Ok(()));
    measure(&read(&world.topo, id).expect("a solid")).volume
}

fn said(result: anyhow::Result<Built>) -> String {
    format!(
        "{:#}",
        result
            .map(|b| format!("{:?}", b.world.warnings))
            .expect_err("it is refused")
    )
}

fn step_ids(ws: &Workspace, path: &str) -> Vec<String> {
    let program = &ws.parts[path].program;
    program.iter().map(|op| op.id().to_owned()).collect()
}

const HOLE: f64 = PI * 4.0;

#[test]
fn a_hole_made_in_an_assembly_is_in_the_parts_it_goes_through() -> anyhow::Result<()> {
    let ws = plates();
    // Each part has a step for it, after its own.
    let steps = ["body-sketch", "body", "bore"];
    assert_eq!(step_ids(&ws, "p/base.wpc"), steps);
    let engine = Engine::inline();
    // The assembly shows the parts with it, and they are so by themselves.
    let asm = build(&engine, &ws, "p/asm.wpc")?.world;
    for (id, path, height) in [("base", "p/base.wpc", 4.0), ("cover", "p/cover.wpc", 2.0)] {
        let full = 400.0 * height;
        close(
            volume(&asm.instances[id].world, "body"),
            full - HOLE * height,
            1e-6,
        );
        let part = build(&engine, &ws, path)?.world;
        close(volume(&part, "body"), full - HOLE * height, 1e-6);
        // What is new is named after the part's step, the rest as it was.
        let names: Vec<&str> = part.topo.names().iter().map(|n| n.0).collect();
        assert!(
            names.iter().any(|n| n.starts_with("bore/side/")),
            "{names:?}"
        );
        assert!(names.contains(&"body/end"), "{names:?}");
        assert!(names.iter().all(|n| !n.contains(':')), "{names:?}");
    }
    assert!(asm.warnings.is_empty(), "{:?}", asm.warnings);
    // (The part opened by itself, by an engine that built nothing yet.)
    let part = build(&Engine::inline(), &ws, "p/cover.wpc")?.world;
    close(volume(&part, "body"), 800.0 - HOLE * 2.0, 1e-6);
    // Where it is in the part: where the assembly has the part.
    let wall = part.topo.names().with_prefix("bore/side/").next();
    assert!(wall.is_some());
    Ok(())
}

#[test]
fn parts_and_assembly_go_on_after_it_with_what_it_made() -> anyhow::Result<()> {
    let mut ws = plates();
    // The part: a slot cut after the hole, by its own steps.
    let own = bore("slot", [-5.0, 0.0], 1.0, Targets::default());
    ws.parts
        .get_mut("p/base.wpc")
        .expect("base")
        .program
        .extend(own);
    // The assembly: a second hole through the base, over the slot.
    let more = bore("second", [-5.0, 0.0], 3.0, bodies(&[("base", "body")]));
    let before = ws.parts["p/asm.wpc"].clone();
    ws.parts
        .get_mut("p/asm.wpc")
        .expect("asm")
        .program
        .extend(more);
    ws.follow("p/asm.wpc", Some(&before));
    let steps = [
        "body-sketch",
        "body",
        "bore",
        "slot-sketch",
        "slot",
        "second",
    ];
    assert_eq!(step_ids(&ws, "p/base.wpc"), steps);
    let asm = build(&Engine::inline(), &ws, "p/asm.wpc")?.world;
    let base = &asm.instances["base"].world;
    close(volume(base, "body"), 1600.0 - 4.0 * (HOLE + PI * 9.0), 1e-6);
    // As the assembly is between the two: with the slot, as the second
    // hole finds the part.
    let ws = Arc::new(ws);
    let engine = Engine::inline();
    let between = engine.build(&ws, "p/asm.wpc", None, &|i| i < 4, &Cancel::new())?;
    let base = &between.world.instances["base"].world;
    close(volume(base, "body"), 1600.0 - 4.0 * (HOLE + PI), 1e-6);
    // And before the first: without either.
    let before = engine.build(&ws, "p/asm.wpc", None, &|i| i < 3, &Cancel::new())?;
    close(
        volume(&before.world.instances["base"].world, "body"),
        1600.0,
        1e-6,
    );
    Ok(())
}

#[test]
fn only_what_a_change_reaches_is_built_again() -> anyhow::Result<()> {
    let mut ws = plates();
    let own = bore("slot", [-5.0, 0.0], 1.0, Targets::default());
    ws.parts
        .get_mut("p/base.wpc")
        .expect("base")
        .program
        .extend(own);
    let engine = Engine::inline();
    build(&engine, &ws, "p/asm.wpc")?;
    let (applied, edited) = (engine.applied(), engine.edited());
    // Each part is edited once, whoever asks.
    assert_eq!(edited, 2);
    build(&engine, &ws, "p/base.wpc")?;
    build(&engine, &ws, "p/cover.wpc")?;
    build(&engine, &ws, "p/asm.wpc")?;
    assert_eq!((engine.applied(), engine.edited()), (applied, edited));
    // A later step of the part: that step, and nothing of the assembly.
    let slot = |ws: &mut Workspace, depth: f64| {
        let part = ws.parts.get_mut("p/base.wpc").expect("base");
        let op = part.operation_mut("slot").expect("slot");
        let op = op.downcast_mut::<Extrude>().expect("an extrusion");
        op.args.extent = Extent::Distance;
        op.args.distance = depth.into();
    };
    slot(&mut ws, 1.0);
    build(&engine, &ws, "p/base.wpc")?;
    assert_eq!((engine.applied(), engine.edited()), (applied + 1, edited));
    // (In the assembly the feature has the part go on as it is now.)
    build(&engine, &ws, "p/asm.wpc")?;
    assert_eq!((engine.applied(), engine.edited()), (applied + 2, edited));
    let applied = applied + 1;
    // A step of the assembly after the feature: the parts stay.
    let asm = ws.parts.get_mut("p/asm.wpc").expect("asm");
    let (sketch, block) = block_steps("jig", ORIGIN, [1.0; 3]);
    asm.program.extend([sketch.into(), block.into()]);
    build(&engine, &ws, "p/base.wpc")?;
    assert_eq!((engine.applied(), engine.edited()), (applied + 1, edited));
    build(&engine, &ws, "p/asm.wpc")?;
    assert_eq!((engine.applied(), engine.edited()), (applied + 3, edited));
    // The part before the feature: it and what is made of it, not the
    // other part's.
    let base = ws.parts.get_mut("p/base.wpc").expect("base");
    let block = base.operation_mut("body").expect("body");
    let block = block.downcast_mut::<Extrude>().expect("an extrusion");
    block.args.distance = 3.0.into();
    build(&engine, &ws, "p/asm.wpc")?;
    assert_eq!(engine.edited(), edited + 1);
    // A part that has nothing to do with it moved: it is found that the
    // feature does not see it.
    let asm = ws.parts.get_mut("p/asm.wpc").expect("asm");
    asm.program.insert(2, place("far", "p/far.wpc"));
    ws.parts.insert("p/far.wpc".into(), plate([1.0; 3]));
    build(&engine, &ws, "p/asm.wpc")?;
    let moved = Pose::from_translation(Point3::new(50.0, 0.0, 0.0));
    let asm = ws.parts["p/asm.wpc"].clone().placing("far", &moved);
    ws.parts.insert("p/asm.wpc".into(), asm);
    let edited = engine.edited();
    build(&engine, &ws, "p/asm.wpc")?;
    assert_eq!(engine.edited(), edited);
    Ok(())
}

#[test]
fn threads_build_what_one_thread_does() -> anyhow::Result<()> {
    // Many parts, all edited by the same features, in one assembly that
    // is placed in another with the parts themselves.
    let mut parts = BTreeMap::new();
    let mut steps = Vec::new();
    let mut top = Vec::new();
    let mut all = Vec::new();
    for k in 0..12 {
        let path = format!("p{k}.wpc");
        parts.insert(path.clone(), plate([20.0, 20.0, 1.0 + f64::from(k)]));
        steps.push(place(&format!("i{k}"), &path));
        top.push(place(&format!("i{k}"), &path));
        all.push(format!("i{k}"));
    }
    let on = |from: usize| {
        let some: Vec<(&str, &str)> = all[from..].iter().map(|i| (i.as_str(), "body")).collect();
        bodies(&some)
    };
    for k in 0..4 {
        steps.extend(bore(
            &format!("b{k}"),
            [4.0 * f64::from(k) - 6.0, 0.0],
            1.0,
            on(k as usize),
        ));
    }
    top.push(place("asm", "asm.wpc"));
    parts.insert("asm.wpc".into(), Part::new(steps));
    parts.insert("top.wpc".into(), Part::new(top));
    let mut ws = Workspace::new(parts);
    ws.follow("asm.wpc", None);
    let engine = Engine::inline();
    let one = build(&engine, &ws, "top.wpc")?.world;
    assert_eq!(engine.edited(), 12 + 11 + 10 + 9);
    for threads in [1, 2, 8] {
        for _ in 0..8 {
            let engine = Engine::threaded(threads);
            let many = build(&engine, &ws, "top.wpc")?.world;
            for (id, instance) in &one.instances {
                if id == "asm" {
                    continue;
                }
                let height = 1.0 + id[1..].parse::<f64>()?;
                let k: f64 = id[1..].parse()?;
                let holes = (k + 1.0).min(4.0);
                let got = volume(&many.instances[id].world, "body");
                close(got, height * (400.0 - PI * holes), 1e-6);
                close(volume(&instance.world, "body"), got, 1e-9);
            }
        }
    }
    Ok(())
}

/// Two assemblies of the same two parts, each with a hole through both;
/// `b.wpc` has the steps for them the other way round if `crossed`.
fn two_assemblies(crossed: bool) -> Workspace {
    let mut parts = BTreeMap::from([
        ("a.wpc".to_owned(), plate([20.0, 20.0, 4.0])),
        ("b.wpc".to_owned(), plate([20.0, 20.0, 4.0])),
    ]);
    for (asm, id, x) in [("one.wpc", "first", 5.0), ("two.wpc", "second", -5.0)] {
        let mut steps = vec![place("a", "a.wpc"), place("b", "b.wpc")];
        let both = bodies(&[("a", "body"), ("b", "body")]);
        steps.extend(bore(id, [x, 0.0], 1.0, both));
        parts.insert(asm.into(), Part::new(steps));
    }
    let mut ws = Workspace::new(parts);
    ws.follow("one.wpc", None);
    ws.follow("two.wpc", None);
    if crossed {
        // (As a merge of two files leaves them.)
        let b = ws.parts.get_mut("b.wpc").expect("b");
        let n = b.program.len();
        b.program.swap(n - 1, n - 2);
    }
    ws
}

#[test]
fn features_of_several_assemblies_are_made_in_the_parts_order() -> anyhow::Result<()> {
    let ws = two_assemblies(false);
    for path in ["a.wpc", "b.wpc"] {
        let world = build(&Engine::threaded(4), &ws, path)?.world;
        close(volume(&world, "body"), 4.0 * (400.0 - 2.0 * PI), 1e-6);
    }
    for path in ["one.wpc", "two.wpc"] {
        let world = build(&Engine::threaded(4), &ws, path)?.world;
        close(
            volume(&world.instances["a"].world, "body"),
            4.0 * (400.0 - 2.0 * PI),
            1e-6,
        );
    }
    Ok(())
}

#[test]
fn features_that_wait_for_each_other_are_refused_by_name() {
    let ws = two_assemblies(true);
    for path in ["a.wpc", "b.wpc", "one.wpc", "two.wpc"] {
        let why = said(build(&Engine::threaded(2), &ws, path));
        for name in [
            "first of one.wpc",
            "second of two.wpc",
            "a.wpc",
            "b.wpc",
            "circle",
        ] {
            assert!(why.contains(name), "{path}: {why}");
        }
    }
    assert!(matches!(
        workpiece_part::features::check(&ws, "a.wpc", None),
        Err(WorkspaceError::Deadlock(_))
    ));
    // As far as before the first of them each part still builds.
    let upto = |n| {
        let ws = Arc::new(ws.clone());
        Engine::inline().build(&ws, "a.wpc", None, &|i| i < n, &Cancel::new())
    };
    assert!(upto(2).is_ok());
    assert!(upto(3).is_err());
    // Within one assembly too: the steps the other way round than its own.
    let mut ws = plates();
    let before = ws.parts["p/asm.wpc"].clone();
    let more = bore("second", [-5.0, 0.0], 3.0, bodies(&[("base", "body")]));
    ws.parts
        .get_mut("p/asm.wpc")
        .expect("asm")
        .program
        .extend(more);
    ws.follow("p/asm.wpc", Some(&before));
    ws.parts
        .get_mut("p/base.wpc")
        .expect("base")
        .program
        .swap(2, 3);
    let why = said(build(&Engine::inline(), &ws, "p/asm.wpc"));
    assert!(why.contains("bore of asm.wpc needs base.wpc"), "{why}");
}

#[test]
fn a_part_edited_beside_an_assembly_that_has_it_is_a_circle() {
    // `top` places the assembly `sub`, which has `a`, and `a` again: a
    // feature of it on `a` would change `sub` as well, which was placed
    // before.
    let mut ws = Workspace::new(BTreeMap::from([
        ("a.wpc".to_owned(), plate([4.0; 3])),
        (
            "sub.wpc".to_owned(),
            Part::new(vec![place("inner", "a.wpc")]),
        ),
        ("top.wpc".to_owned(), {
            let mut steps = vec![place("s", "sub.wpc"), place("a", "a.wpc")];
            steps.extend(bore("bore", [0.0; 2], 1.0, bodies(&[("a", "body")])));
            Part::new(steps)
        }),
    ]));
    ws.follow("top.wpc", None);
    let why = said(build(&Engine::inline(), &ws, "top.wpc"));
    assert!(
        why.contains("bore of top.wpc needs a.wpc (which it places in sub.wpc)"),
        "{why}"
    );
}

#[test]
fn files_that_do_not_belong_together_are_said_on_the_step() {
    let engine = Engine::inline();
    // The assembly gone.
    let mut ws = plates();
    ws.parts.remove("p/asm.wpc");
    let why = said(build(&engine, &ws, "p/base.wpc"));
    assert!(
        why.contains("operation \"bore\"") && why.contains("asm.wpc"),
        "{why}"
    );
    assert!(why.contains("missing"), "{why}");
    // Its step gone, as from an older version of the file.
    let mut ws = plates();
    ws.parts.get_mut("p/asm.wpc").expect("asm").program.pop();
    let why = said(build(&engine, &ws, "p/base.wpc"));
    assert!(why.contains("has no step bore"), "{why}");
    // (In the assembly, on the step that places the part.)
    let world = build(&engine, &ws, "p/asm.wpc").expect("the rest").world;
    let why = &world.warnings["base"][0];
    assert!(
        why.contains("base.wpc has a step bore for the feature bore"),
        "{why}"
    );
    // The part's step gone: said by the assembly's, and it is put in again.
    let mut ws = plates();
    ws.parts.get_mut("p/base.wpc").expect("base").program.pop();
    let why = said(build(&engine, &ws, "p/asm.wpc"));
    assert!(
        why.contains("operation \"bore\"") && why.contains("base.wpc has no step"),
        "{why}"
    );
    ws.put_in_missing("p/asm.wpc", "bore");
    assert!(build(&engine, &ws, "p/asm.wpc").is_ok());
    // The step there twice.
    let base = ws.parts.get_mut("p/base.wpc").expect("base");
    let mut again = base.program[2].clone();
    again.set_id("again");
    base.program.push(again);
    let why = said(build(&engine, &ws, "p/asm.wpc"));
    assert!(why.contains("2 steps for it"), "{why}");
    // The feature edits another part now, by hand.
    let mut ws = plates();
    let asm = ws.parts.get_mut("p/asm.wpc").expect("asm");
    let op = asm.operation_mut("bore").expect("bore");
    op.downcast_mut::<Extrude>().expect("it").args.target = bodies(&[("base", "body")]);
    let why = said(build(&engine, &ws, "p/cover.wpc"));
    assert!(why.contains("does not edit this part"), "{why}");
}

#[test]
fn where_parts_are_depends_on_what_they_are_before() -> anyhow::Result<()> {
    use workpiece_core::world::JointKind;
    use workpiece_ops_instances::{Anchor, Mating, connector::Snap};
    // A pin mated, after the feature, to the plate's top: that is as it
    // was, and the same face.
    let mated = |face: &str| {
        let mut ws = plates();
        ws.parts.insert("p/pin.wpc".into(), plate([1.0; 3]));
        let on = |instance: &[&str], name: &str| Anchor {
            instance: instance.iter().map(|i| (*i).to_owned()).collect(),
            source: Source::Topology(name.to_owned()),
            snap: Snap::FaceCentre,
        };
        let foot = block_face("body", "bottom");
        let mate = Mating::new(JointKind::Fastened, on(&["cover"], face), on(&[], &foot));
        let add = AddPart {
            id: "pin".into(),
            args: AddPartArgs {
                part: "p/pin.wpc".into(),
                hold: Hold {
                    mates: vec![mate],
                    ..Hold::default()
                },
                ..AddPartArgs::default()
            },
        };
        let asm = ws.parts.get_mut("p/asm.wpc").expect("asm");
        asm.program.push(add.into());
        build(&Engine::inline(), &ws, "p/asm.wpc")
    };
    let world = mated(&block_face("body", "top"))?.world;
    assert!(world.warnings.is_empty(), "{:?}", world.warnings);
    let cover = &world.instances["cover"].world;
    close(volume(cover, "body"), 800.0 - HOLE * 2.0, 1e-6);
    // To what the feature made: refused, saying why.
    let wall = cover.topo.names().with_prefix("bore/side/").next();
    let wall = wall.expect("the hole's wall").0.to_owned();
    let world = mated(&wall)?.world;
    let why = &world.warnings["pin"][0];
    assert!(why.contains("made by the step bore of cover.wpc"), "{why}");
    assert!(why.contains("where parts are depends only on"), "{why}");
    Ok(())
}

#[test]
fn a_part_placed_twice_is_edited_where_each_named_placement_is() -> anyhow::Result<()> {
    let mut steps = vec![place("left", "p.wpc"), place("right", "p.wpc")];
    let both = bodies(&[("left", "body"), ("right", "body")]);
    steps.extend(bore("bore", [3.0, 0.0], 1.0, both));
    // (Turned half around: the hole is on its other side.)
    let turned = Pose::from_axes(Point3::ZERO, -Point3::X, -Point3::Y);
    let mut ws = Workspace::new(BTreeMap::from([
        (
            "asm.wpc".to_owned(),
            Part::new(steps).placing("right", &turned),
        ),
        ("p.wpc".to_owned(), plate([20.0, 20.0, 1.0])),
    ]));
    ws.follow("asm.wpc", None);
    assert_eq!(step_ids(&ws, "p.wpc"), ["body-sketch", "body", "bore"]);
    let part = build(&Engine::inline(), &ws, "p.wpc")?.world;
    close(volume(&part, "body"), 400.0 - 2.0 * PI, 1e-6);
    let walls = |start: &str| part.topo.names().with_prefix(start).count();
    assert!(walls("bore/side/") > 0 && walls("bore/at2/side/") > 0);
    // Naming one: the part has it once, wherever it is placed.
    let asm = ws.parts.get_mut("asm.wpc").expect("asm");
    let op = asm.operation_mut("bore").expect("bore");
    op.downcast_mut::<Extrude>().expect("it").args.target = bodies(&[("left", "body")]);
    let asm = build(&Engine::inline(), &ws, "asm.wpc")?.world;
    for id in ["left", "right"] {
        close(volume(&asm.instances[id].world, "body"), 400.0 - PI, 1e-6);
    }
    Ok(())
}

#[test]
fn copies_and_images_follow_and_are_not_edited_themselves() -> anyhow::Result<()> {
    let build_with = |target: &str| {
        let mut steps = vec![
            place("one", "p.wpc"),
            PatternPart {
                id: "row".into(),
                args: PatternPartArgs {
                    of: Some("one".into()),
                    count: 2,
                    step: Pose::from_translation(Point3::X * 30.0),
                },
            }
            .into(),
            MirrorPart {
                id: "image".into(),
                args: MirrorPartArgs {
                    of: Some("one".into()),
                    plane: Some(Reference::frame_axis(ORIGIN, Axis::Z)),
                },
            }
            .into(),
        ];
        steps.extend(bore("bore", [3.0, 0.0], 1.0, bodies(&[(target, "body")])));
        let mut ws = Workspace::new(BTreeMap::from([
            ("asm.wpc".to_owned(), Part::new(steps)),
            ("p.wpc".to_owned(), plate([20.0, 20.0, 1.0])),
        ]));
        ws.follow("asm.wpc", None);
        // (An image is called after the part it is of.)
        let names = ws.placed_names("asm.wpc");
        assert_eq!(names["image"], format!("{}, mirrored", names["one"]));
        build(&Engine::inline(), &ws, "asm.wpc")
    };
    let world = build_with("one")?.world;
    for id in ["one", "row/2", "image"] {
        close(volume(&world.instances[id].world, "body"), 400.0 - PI, 1e-6);
    }
    let why = said(build_with("row/2"));
    assert!(why.contains("is a copy row made"), "{why}");
    let why = said(build_with("image"));
    assert!(why.contains("is a mirror image"), "{why}");
    Ok(())
}

#[test]
fn a_part_of_a_sub_assembly_is_edited_there() {
    let mut ws = plates();
    let inner = Source::placed(
        &["sub".to_owned(), "base".to_owned()],
        Source::Topology("body".into()),
    );
    let mut steps = vec![place("sub", "p/asm.wpc")];
    steps.extend(bore("more", [0.0; 2], 1.0, inner.into()));
    ws.parts.insert("p/top.wpc".into(), Part::new(steps));
    let why = said(build(&Engine::inline(), &ws, "p/top.wpc"));
    assert!(why.contains("base is placed in sub"), "{why}");
    // (What is only looked at may be of one.)
    let mut ws = plates();
    let (sketch, own) = block_steps("own", ORIGIN, [30.0, 30.0, 1.0]);
    let cut = CombineBodies {
        id: "cut".into(),
        args: CombineArgs {
            target: Some(Reference::topology("own")),
            how: Combine::Cut,
            tool: Some(Reference::new(Source::placed(
                &["sub".to_owned(), "base".to_owned()],
                Source::Topology("body".into()),
            ))),
        },
    };
    let steps = vec![
        place("sub", "p/asm.wpc"),
        sketch.into(),
        own.into(),
        cut.into(),
    ];
    ws.parts.insert("p/top.wpc".into(), Part::new(steps));
    let world = build(&Engine::inline(), &ws, "p/top.wpc")
        .expect("it builds")
        .world;
    close(volume(&world, "own"), 900.0 - 400.0 + HOLE, 1e-6);
}

#[test]
fn revolutions_and_booleans_edit_placed_parts() -> anyhow::Result<()> {
    // A groove turned into a plate, by the assembly.
    let mut groove = RevolveArgs::of("groove", Some("ring".into()), false);
    groove.args.axis = Some(Reference::frame_axis(ORIGIN, Axis::Z));
    groove.args.combine = Combine::Cut;
    groove.args.target = bodies(&[("base", "body")]);
    let zx = Reference::frame_axis(ORIGIN, Axis::X);
    let ring = sketch_step("ring", zx, None, &[([5.0, 0.0], 1.0)]);
    // A body of the assembly cut out of the other, and gone with it.
    let (sketch, pin) = cylinder_steps("pin", ORIGIN, 2.0, 40.0);
    let cut = |how, tool: Source| CombineBodies {
        id: "cut".into(),
        args: CombineArgs {
            target: Some(Reference::new(of("cover", "body"))),
            how,
            tool: Some(Reference::new(tool)),
        },
    };
    let steps = |tool: Source, how| {
        let mut steps = vec![place("base", "base.wpc"), place("cover", "cover.wpc")];
        steps.extend([ring.clone().into(), groove.clone().into()]);
        steps.extend([
            sketch.clone().into(),
            pin.clone().into(),
            cut(how, tool).into(),
        ]);
        let top = Pose::from_translation(Point3::new(0.0, 0.0, 20.0));
        let mut ws = Workspace::new(BTreeMap::from([
            (
                "asm.wpc".to_owned(),
                Part::new(steps).placing("cover", &top),
            ),
            ("base.wpc".to_owned(), plate([20.0, 20.0, 4.0])),
            ("cover.wpc".to_owned(), plate([20.0, 20.0, 2.0])),
        ]));
        ws.follow("asm.wpc", None);
        ws
    };
    let ws = steps(Source::Topology("pin".into()), Combine::Cut);
    let world = build(&Engine::inline(), &ws, "asm.wpc")?.world;
    let base = volume(&world.instances["base"].world, "body");
    close(base, 1600.0 - 2.0 * PI * PI * 5.0, 1e-3);
    close(
        volume(&world.instances["cover"].world, "body"),
        800.0 - HOLE * 2.0,
        1e-6,
    );
    assert!(world.topo.resolve::<BodyId>("pin").is_none());
    // One part joined into another: that one stays as it is.
    let ws = steps(of("base", "body"), Combine::Join);
    let world = build(&Engine::inline(), &ws, "asm.wpc")?.world;
    let cover = &world.instances["cover"].world;
    close(volume(cover, "body"), 800.0 + base, 1e-3);
    close(volume(&world.instances["base"].world, "body"), base, 1e-9);
    assert!(cover.topo.names().with_prefix("cut/base/").next().is_some());
    assert!(world.topo.resolve::<BodyId>("pin").is_some());
    Ok(())
}

#[test]
fn edges_and_faces_of_placed_parts_are_worked_on() -> anyhow::Result<()> {
    use workpiece_ops_blend::{Chamfer, ChamferArgs, Fillet, FilletArgs};
    use workpiece_ops_faces::{Draft, DraftArgs, MoveFace, MoveFaceArgs, Shell, ShellArgs};
    use workpiece_ops_features::{Hole, HoleArgs, Thread, ThreadArgs};
    let top = of("base", &block_face("body", "top"));
    let id = || "it".to_owned();
    let all: Vec<(&str, AnyOperation, f64)> = vec![
        (
            "fillet",
            Fillet {
                id: id(),
                args: FilletArgs {
                    edges: vec![Reference::new(top.clone())],
                    size: 1.0.into(),
                    ..FilletArgs::default()
                },
            }
            .into(),
            // Four edges' quarter rounds, mitred at the corners.
            1600.0 - (1.0 - PI / 4.0) * 80.0 + 4.0 * (5.0 / 3.0 - PI / 2.0),
        ),
        (
            "chamfer",
            Chamfer {
                id: id(),
                args: ChamferArgs {
                    edges: vec![Reference::new(top.clone())],
                    distance: 1.0.into(),
                    ..ChamferArgs::default()
                },
            }
            .into(),
            1200.0 + (400.0 + 324.0 + 360.0) / 3.0,
        ),
        (
            "shell",
            Shell {
                id: id(),
                args: ShellArgs {
                    faces: vec![Reference::new(top.clone())],
                    thickness: 1.0.into(),
                },
            }
            .into(),
            1600.0 - 18.0 * 18.0 * 3.0,
        ),
        (
            "move",
            MoveFace {
                id: id(),
                args: MoveFaceArgs {
                    faces: vec![Reference::new(top.clone())],
                    distance: 1.0.into(),
                    ..MoveFaceArgs::default()
                },
            }
            .into(),
            2000.0,
        ),
        (
            "draft",
            Draft {
                id: id(),
                args: DraftArgs {
                    faces: vec![Reference::new(of("base", &block_face("body", "right")))],
                    neutral: Some(Reference::new(top.clone())),
                    angle: 10.0.into(),
                    ..DraftArgs::default()
                },
            }
            .into(),
            f64::NAN,
        ),
        (
            "hole",
            Hole {
                id: id(),
                args: HoleArgs {
                    face: Some(Reference::new(top)),
                    target: bodies(&[("base", "body")]),
                    diameter: 4.0.into(),
                    extent: Extent::ThroughAll,
                    ..HoleArgs::default()
                },
            }
            .into(),
            1600.0 - HOLE * 4.0,
        ),
    ];
    for (what, op, wanted) in all {
        let steps = vec![place("base", "base.wpc"), op];
        let at = Pose::from_axes(Point3::new(7.0, 3.0, 1.0), Point3::Y, Point3::Z);
        let mut ws = Workspace::new(BTreeMap::from([
            ("asm.wpc".to_owned(), Part::new(steps).placing("base", &at)),
            ("base.wpc".to_owned(), plate([20.0, 20.0, 4.0])),
        ]));
        ws.follow("asm.wpc", None);
        let world = build(&Engine::inline(), &ws, "base.wpc")
            .map_err(|e| e.context(what))?
            .world;
        let got = volume(&world, "body");
        if wanted.is_nan() {
            assert!((got - 1600.0).abs() > 1.0, "{what}: {got}");
        } else {
            close(got, wanted, 1e-3);
        }
        let names = world.topo.names();
        assert!(names.iter().all(|(n, _)| !n.contains(':')), "{what}");
        // The callout, where it has one, is on the part.
        for note in world.annotations.values() {
            assert!(format!("{note:?}").find("base:").is_none(), "{what}");
        }
    }
    // A thread said of the wall of a hole the assembly drilled.
    let mut ws = plates();
    let wall = build(&Engine::inline(), &ws, "p/base.wpc")?.world;
    let wall = wall.topo.names().with_prefix("bore/side/").next();
    let wall = wall.expect("the wall").0.to_owned();
    let thread = Thread {
        id: "thread".into(),
        args: ThreadArgs {
            face: Some(Reference::new(of("base", &wall))),
            ..ThreadArgs::default()
        },
    };
    let before = ws.parts["p/asm.wpc"].clone();
    ws.parts
        .get_mut("p/asm.wpc")
        .expect("asm")
        .program
        .push(thread.into());
    ws.follow("p/asm.wpc", Some(&before));
    let world = build(&Engine::inline(), &ws, "p/base.wpc")?.world;
    let thread = world.threads.values().next().expect("a thread");
    assert_eq!(thread.face, wall);
    Ok(())
}

#[test]
fn variants_are_edited_as_they_are() -> anyhow::Result<()> {
    use workpiece_part::{Parameter, Variant};
    let mut ws = plates();
    let base = ws.parts.get_mut("p/base.wpc").expect("base");
    base.parameters.push(Parameter {
        name: "h".into(),
        value: 4.0.into(),
    });
    base.variants.push(Variant {
        name: "thick".into(),
        values: BTreeMap::from([("h".to_owned(), 8.0.into())]),
    });
    let block = base.operation_mut("body").expect("body");
    block.downcast_mut::<Extrude>().expect("it").args.distance =
        workpiece_core::Measure::formula("h", &BTreeMap::from([("h".to_owned(), 4.0)]));
    let ws = Arc::new(ws);
    let engine = Engine::inline();
    for (variant, height) in [(None, 4.0), (Some("thick"), 8.0)] {
        let built = engine.build(&ws, "p/base.wpc", variant, &|_| true, &Cancel::new())?;
        close(volume(&built.world, "body"), height * (400.0 - HOLE), 1e-6);
    }
    Ok(())
}

#[test]
fn a_cut_of_a_placed_part_only_does_not_come_before() {
    use workpiece_ops_instances::{CutParts, CutPartsArgs};
    let (sketch, pin) = cylinder_steps("pin", ORIGIN, 1.0, 40.0);
    let cut = CutParts {
        id: "cut".into(),
        args: CutPartsArgs {
            tools: vec![Reference::topology("pin")],
        },
    };
    let with = |at: usize| {
        let mut ws = plates();
        let asm = ws.parts.get_mut("p/asm.wpc").expect("asm");
        let more: [AnyOperation; 3] = [
            sketch.clone().into(),
            pin.clone().into(),
            cut.clone().into(),
        ];
        asm.program.splice(at..at, more);
        build(&Engine::inline(), &ws, "p/asm.wpc")
    };
    let why = said(with(2));
    assert!(why.contains("Cut parts") && why.contains("base"), "{why}");
    let world = with(4).expect("after the feature it is fine").world;
    let base = &world.instances["base"].world;
    close(volume(base, "body"), 1600.0 - 4.0 * HOLE - 2.0 * PI, 1e-6);
}

#[test]
fn steps_follow_the_assemblys_when_it_is_edited() -> anyhow::Result<()> {
    let mut ws = plates();
    // Renamed: the parts' steps stand for the same one.
    ws.rename_step("p/asm.wpc", "bore", "drill")?;
    let step = ws.parts["p/base.wpc"]
        .operation("bore")
        .and_then(stands_for);
    assert_eq!(step.map(|s| s.feature.as_str()), Some("drill"));
    build(&Engine::inline(), &ws, "p/asm.wpc")?;
    // The part's own is renamed by itself.
    ws.rename_step("p/base.wpc", "bore", "through")?;
    build(&Engine::inline(), &ws, "p/asm.wpc")?;
    // It cannot be removed there while the assembly makes it.
    let why = ws
        .remove_step("p/base.wpc", "through")
        .expect_err("refused");
    assert!(format!("{why}").contains("remove it there"), "{why}");
    // A feature put in before another has its steps before that one's.
    let before = ws.parts["p/asm.wpc"].clone();
    let asm = ws.parts.get_mut("p/asm.wpc").expect("asm");
    let first = bore("first", [0.0, 5.0], 1.0, bodies(&[("base", "body")]));
    asm.program.splice(2..2, first);
    ws.follow("p/asm.wpc", Some(&before));
    let steps = ["body-sketch", "body", "first", "through"];
    assert_eq!(step_ids(&ws, "p/base.wpc"), steps);
    assert_eq!(
        step_ids(&ws, "p/cover.wpc"),
        ["body-sketch", "body", "bore"]
    );
    build(&Engine::inline(), &ws, "p/asm.wpc")?;
    // Taken to another part, and away.
    let before = ws.parts["p/asm.wpc"].clone();
    let asm = ws.parts.get_mut("p/asm.wpc").expect("asm");
    let op = asm.operation_mut("first").expect("first");
    op.downcast_mut::<Extrude>().expect("it").args.target = bodies(&[("cover", "body")]);
    ws.follow("p/asm.wpc", Some(&before));
    assert_eq!(
        step_ids(&ws, "p/base.wpc"),
        ["body-sketch", "body", "through"]
    );
    assert_eq!(
        step_ids(&ws, "p/cover.wpc"),
        ["body-sketch", "body", "first", "bore"]
    );
    ws.remove_step("p/asm.wpc", "drill")?;
    assert_eq!(step_ids(&ws, "p/base.wpc"), ["body-sketch", "body"]);
    assert_eq!(
        step_ids(&ws, "p/cover.wpc"),
        ["body-sketch", "body", "first"]
    );
    build(&Engine::inline(), &ws, "p/asm.wpc")?;
    Ok(())
}

#[test]
fn files_name_the_assembly_beside_the_part_and_bring_it_with_them() -> anyhow::Result<()> {
    let folder = std::env::temp_dir().join(format!("workpiece-features-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("p"))?;
    let at = |path: &str| folder.join(path).to_string_lossy().into_owned();
    // (The parts by whole paths, as a host has them.)
    let mut ws = plates();
    ws.parts = std::mem::take(&mut ws.parts)
        .into_iter()
        .map(|(path, part)| {
            let part = ["p/asm.wpc", "p/base.wpc", "p/cover.wpc"]
                .into_iter()
                .fold(part, |part, p| part.placing_moved(p, &at(p)));
            (at(&path), part)
        })
        .collect();
    for (path, part) in &ws.parts {
        std::fs::write(path, part.to_file(path)?)?;
    }
    let text = std::fs::read_to_string(at("p/base.wpc"))?;
    assert!(text.contains("\"assembly\": \"asm.wpc\""), "{text}");
    // The part read alone brings the assembly, and that its parts.
    let read = workpiece_part::file_set::read(&at("p/base.wpc"), &|_| false)?;
    assert_eq!(read.len(), 3, "{:?}", read.keys());
    let read = Workspace::new(read);
    assert_eq!(read, ws);
    let world = build(&Engine::inline(), &read, &at("p/base.wpc"))?.world;
    close(volume(&world, "body"), 4.0 * (400.0 - HOLE), 1e-6);
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

#[test]
fn a_step_for_a_feature_is_written_and_read() -> anyhow::Result<()> {
    let step: AnyOperation = AssemblyFeature {
        id: "bore".into(),
        args: AssemblyFeatureArgs {
            assembly: "asm.wpc".into(),
            feature: "bore".into(),
        },
    }
    .into();
    let part = Part::new(vec![step]);
    assert_eq!(Part::from_text(&part.to_text()?)?, part);
    // One body picked is written as it was before a step took several,
    // none as nothing.
    let one = Targets::from(Source::Topology("a".into()));
    let text = serde_json::to_string(&one)?;
    assert_eq!(text, serde_json::to_string(&one.0[0])?);
    assert_eq!(serde_json::to_string(&Targets::default())?, "null");
    for all in [Targets::default(), one, bodies(&[("a", "b"), ("c", "d")])] {
        assert_eq!(
            serde_json::from_str::<Targets>(&serde_json::to_string(&all)?)?,
            all
        );
    }
    Ok(())
}

/// Which step the build of `path` stops at, and why.
fn stuck(engine: &Engine, ws: &Workspace, path: &str) -> (String, String) {
    let e = build(engine, ws, path).expect_err("it is refused");
    let step = e.downcast_ref::<StepFailed>().expect("a step").0.clone();
    (step, format!("{e:#}"))
}

/// The plates in a folder of a whole path, with `bore` and then `second`,
/// a feature `second` of the assembly that `edit` says.
fn two_features(second: Vec<AnyOperation>) -> Workspace {
    let ws = plates();
    let name = |p: &str| p.replace("p/", "/home/someone/p/");
    let mut parts = BTreeMap::new();
    for (path, part) in ws.parts {
        let mut part = part;
        for old in ["p/asm.wpc", "p/base.wpc", "p/cover.wpc"] {
            part = part.placing_moved(old, &name(old));
        }
        parts.insert(name(&path), part);
    }
    let mut ws = Workspace::new(parts);
    let before = ws.parts[ASM].clone();
    let asm = ws.parts.get_mut(ASM).expect("the assembly");
    asm.program.extend(second);
    ws.follow(ASM, Some(&before));
    ws
}

const ASM: &str = "/home/someone/p/asm.wpc";
const BASE: &str = "/home/someone/p/base.wpc";
const COVER: &str = "/home/someone/p/cover.wpc";

#[test]
fn a_circle_is_said_on_the_steps_of_every_part_in_it() -> anyhow::Result<()> {
    let both = bodies(&[("base", "body"), ("cover", "body")]);
    let ws = two_features(bore("second", [-5.0, 0.0], 3.0, both));
    for path in [ASM, BASE, COVER] {
        build(&Engine::inline(), &ws, path)?;
    }
    // The steps swapped in one of the parts, whichever.
    for swapped in [BASE, COVER] {
        let mut ws = ws.clone();
        let part = ws.parts.get_mut(swapped).expect("the part");
        part.program.swap(2, 3);
        for (path, first) in [
            (ASM, "bore"),
            (BASE, if swapped == BASE { "second" } else { "bore" }),
            (COVER, if swapped == COVER { "second" } else { "bore" }),
        ] {
            for engine in [Engine::inline(), Engine::threaded(3)] {
                let (step, why) = stuck(&engine, &ws, path);
                assert_eq!(step, first, "{path}: {why}");
                let of = ws.called(swapped);
                let needs = format!("bore of asm.wpc needs {of} as it is after second of asm.wpc");
                assert!(why.contains("in a circle") && why.contains(&needs), "{why}");
                assert!(!why.contains("someone"), "{why}");
            }
            // What comes before is built still.
            let at = ws.parts[path].program.iter().position(|o| o.id() == first);
            let at = at.expect("the step");
            let engine = Engine::inline();
            let ws = Arc::new(ws.clone());
            engine.build(&ws, path, None, &|i| i < at, &Cancel::new())?;
        }
    }
    Ok(())
}

#[test]
fn a_feature_that_fails_in_one_part_fails_in_all_and_in_the_assembly() -> anyhow::Result<()> {
    let edge = |id: &str| Reference::new(of(id, &block_face("body", "top")));
    let fillet = |size: f64| -> Vec<AnyOperation> {
        vec![
            workpiece_ops_blend::Fillet {
                id: "round".into(),
                args: workpiece_ops_blend::FilletArgs {
                    edges: vec![edge("base"), edge("cover")],
                    size: size.into(),
                    ..Default::default()
                },
            }
            .into(),
        ]
    };
    let fine = two_features(fillet(0.5));
    for path in [ASM, BASE, COVER] {
        build(&Engine::inline(), &fine, path)?;
    }
    // Too large for the cover, once that is thinner, but not for the base;
    // and a cut by a sketch that is not there.
    let mut thin = two_features(fillet(1.2));
    build(&Engine::inline(), &thin, ASM)?;
    let cover = thin.parts.get_mut(COVER).expect("the cover");
    let block = cover.operation_mut("body").expect("body");
    let block = block.downcast_mut::<Extrude>().expect("an extrusion");
    block.args.distance = 1.0.into();
    let mut lost = bore(
        "round",
        [-5.0, 0.0],
        3.0,
        bodies(&[("base", "body"), ("cover", "body")]),
    );
    lost.remove(0);
    for (ws, reason) in [
        (thin, "it cannot be made in cover.wpc"),
        (two_features(lost), "round-sketch"),
    ] {
        for engine in [Engine::inline(), Engine::threaded(3)] {
            // (Whichever is asked for first.)
            for path in [COVER, BASE, ASM] {
                let (step, why) = stuck(&engine, &ws, path);
                assert_eq!(step, "round", "{path}: {why}");
                assert!(why.contains(reason), "{path}: {why}");
                assert!(why.contains("round of the assembly asm.wpc"), "{why}");
                assert!(!why.contains("someone"), "{path}: {why}");
            }
        }
        // As far as before it, all is well.
        let ws = Arc::new(ws);
        let upto = |i: usize| i < 3;
        Engine::inline().build(&ws, BASE, None, &upto, &Cancel::new())?;
    }
    Ok(())
}

#[test]
fn what_one_part_lacks_for_a_feature_fails_it_in_the_others() {
    let engine = Engine::inline();
    let ws = two_features(Vec::new());
    assert!(build(&engine, &ws, BASE).is_ok());
    // The cover lost its step, or cannot be placed at all: the base does
    // not have a hole that ends at the cover.
    let mut without = ws.clone();
    let cover = without.parts.get_mut(COVER).expect("the cover");
    cover.program.pop();
    let (step, why) = stuck(&engine, &without, BASE);
    assert_eq!(step, "bore");
    assert!(why.contains("cover.wpc has no step for it"), "{why}");
    let mut gone = ws.clone();
    gone.parts.remove(COVER);
    let (step, why) = stuck(&engine, &gone, BASE);
    assert_eq!(step, "bore");
    assert!(why.contains("cover is not placed"), "{why}");
    // Put back, it is made again.
    assert!(build(&engine, &ws, BASE).is_ok());
}
