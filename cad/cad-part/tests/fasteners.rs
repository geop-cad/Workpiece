//! Fasteners through placed parts: the holes in each, and what is put in.

use std::collections::BTreeMap;
use std::sync::Arc;

use workpiece_boolean::{measure, read};
use workpiece_core::math::Point3;
use workpiece_core::world::ORIGIN;
use workpiece_core::world::topo::BodyId;
use workpiece_core::{Measure, Pose, Reference, Source, Targets, World};
use workpiece_ops_fasten::{End, Fasten, FastenArgs, Screw, Washers};
use workpiece_ops_features::norm;
use workpiece_ops_instances::{AddPart, AddPartArgs, Hold};
use workpiece_ops_testing::{PI, block_steps, close};
use workpiece_part::{AnyOperation, Built, Cancel, Engine, Part, Workspace};

/// A part of one block `body`, 40 × 40 and `height` high, on its origin.
fn plate(height: f64) -> Part {
    let (sketch, mut extrude) = block_steps("body", ORIGIN, [40.0, 40.0, height]);
    extrude.args.extent = workpiece_ops_sweep::Extent::Distance;
    extrude.args.distance = Measure::new(height);
    Part::new(vec![sketch.into(), extrude.into()])
}

fn of(instance: &str, name: &str) -> Source {
    Source::placed(&[instance.to_owned()], Source::Topology(name.to_owned()))
}

fn bodies(all: &[&str]) -> Targets {
    Targets(all.iter().map(|i| Reference::new(of(i, "body"))).collect())
}

/// Plates on one another from the bottom, each a part `p{k}`, and `args`
/// from the top of the last at (5, 3).
fn stack(heights: &[f64], args: FastenArgs) -> Workspace {
    let mut parts = BTreeMap::new();
    let mut steps: Vec<AnyOperation> = Vec::new();
    let mut poses = Vec::new();
    let mut z = 0.0;
    for (k, height) in heights.iter().enumerate() {
        let id = format!("p{k}");
        let hold = Hold {
            fixed: true,
            ..Hold::default()
        };
        let part = AddPartArgs {
            part: format!("{id}.wpc"),
            hold,
            ..AddPartArgs::default()
        };
        steps.push(
            AddPart {
                id: id.clone(),
                args: part,
            }
            .into(),
        );
        poses.push((id.clone(), Pose::from_translation(Point3::Z * z)));
        parts.insert(format!("{id}.wpc"), plate(*height));
        z += height;
    }
    let top = format!("p{}", heights.len() - 1);
    let args = FastenArgs {
        face: args
            .holes
            .is_empty()
            .then(|| Reference::new(of(&top, "body/end"))),
        ..args
    };
    steps.push(
        Fasten {
            id: "screws".into(),
            args,
        }
        .into(),
    );
    let mut asm = Part::new(steps);
    for (id, pose) in &poses {
        asm = asm.placing(id, pose);
    }
    parts.insert("asm.wpc".into(), asm);
    let mut ws = Workspace::new(parts);
    ws.follow("asm.wpc", None);
    ws
}

fn build(ws: &Workspace, path: &str) -> anyhow::Result<Built> {
    Engine::inline().build(&Arc::new(ws.clone()), path, None, &|_| true, &Cancel::new())
}

fn world(ws: &Workspace, path: &str) -> anyhow::Result<Arc<World>> {
    Ok(build(ws, path)?.world)
}

/// How much is gone of `body` of a plate `height` high.
fn gone(world: &World, height: f64) -> f64 {
    let id: BodyId = world.topo.resolve("body").expect("the body");
    assert_eq!(world.topo.validate(), Ok(()));
    1600.0 * height - measure(&read(&world.topo, id).expect("a solid")).volume
}

fn said(ws: &Workspace) -> String {
    format!(
        "{:#}",
        build(ws, "asm.wpc").map(|_| ()).expect_err("refused")
    )
}

fn round(d: f64, height: f64) -> f64 {
    PI * d * d / 4.0 * height
}

#[test]
fn a_bolt_and_nut_go_through_clearance_holes() -> anyhow::Result<()> {
    let ws = stack(
        &[4.0, 3.0, 2.0],
        FastenArgs {
            through: bodies(&["p2", "p1", "p0"]),
            washers: Washers::Both,
            ..FastenArgs::default()
        },
    );
    let asm = world(&ws, "asm.wpc")?;
    assert!(asm.warnings.is_empty(), "{:?}", asm.warnings);
    // ISO 273: an M5 goes through 5.5, in each part, opened alone too.
    for (id, height) in [("p0", 4.0), ("p1", 3.0), ("p2", 2.0)] {
        close(
            gone(&asm.instances[id].world, height),
            round(5.5, height),
            1e-6,
        );
        let part = world(&ws, &format!("{id}.wpc"))?;
        close(gone(&part, height), round(5.5, height), 1e-6);
        assert!(part.instances.is_empty(), "the screws are the assembly's");
        assert!(part.warnings.is_empty(), "{:?}", part.warnings);
    }
    // Grip 9, two washers of 1, the nut 4.7 and two threads: 17.3, so 20.
    let put: Vec<(&str, &str)> = asm
        .instances
        .iter()
        .filter_map(|(n, i)| Some((n.as_str(), i.world.designation.as_deref()?)))
        .collect();
    let names: Vec<&str> = put.iter().map(|p| p.0).collect();
    assert_eq!(
        names,
        [
            "screws/1/nut",
            "screws/1/nut-washer",
            "screws/1/screw",
            "screws/1/washer"
        ]
    );
    assert!(
        put[2].1.contains("M5") && put[2].1.contains("20"),
        "{put:?}"
    );
    // The screw's head is on the washer on top, its shank down; the nut
    // under the washer below.
    let screw = asm.instances["screws/1/screw"].pose;
    let at = screw.transform_point(Point3::ZERO);
    assert!((at - Point3::new(at.x, at.y, 10.0)).length() < 1e-6, "{at}");
    assert!((screw.transform_vector(Point3::Z) - Point3::Z).length() < 1e-9);
    let nut = asm.instances["screws/1/nut"].pose;
    close(nut.transform_point(Point3::ZERO).z, -1.0, 1e-6);
    assert!((nut.transform_vector(Point3::Z) + Point3::Z).length() < 1e-9);
    Ok(())
}

#[test]
fn a_sunk_screw_goes_into_a_blind_tapped_hole() -> anyhow::Result<()> {
    let ws = stack(
        &[25.0, 10.0],
        FastenArgs {
            through: bodies(&["p1", "p0"]),
            sunk: true,
            end: End::Tapped,
            ..FastenArgs::default()
        },
    );
    let asm = world(&ws, "asm.wpc")?;
    assert!(asm.warnings.is_empty(), "{:?}", asm.warnings);
    let m5 = norm::sized("M5").expect("M5");
    let deep = 5.0 + norm::head_allowance(5.0);
    let bore = m5.cap.expect("a counterbore");
    let cover = &asm.instances["p1"].world;
    let wanted = round(bore, deep) + round(5.5, 10.0 - deep);
    close(gone(cover, 10.0), wanted, 1e-6);
    let base = &asm.instances["p0"].world;
    let thread = base.threads.values().next().expect("a thread");
    assert!(thread.internal && thread.designation.starts_with("M5"));
    // Drilled 4.2 wide, not through, its point at the bottom.
    let drill = norm::tap_drill(5.0, 0.8);
    let least = round(drill, thread.length);
    let is = gone(base, 25.0);
    assert!(is > least && is < round(drill, 25.0), "{is}");
    // The screw ends within the thread, and clear of its bottom.
    let screw = &asm.instances["screws/1/screw"];
    let (lo, _) = screw.reach().expect("a screw");
    assert!(
        lo.z < 25.0 - 0.8 * 5.0 && lo.z > 25.0 - thread.length,
        "{lo}"
    );
    Ok(())
}

#[test]
fn a_countersunk_screw_is_flush() -> anyhow::Result<()> {
    let ws = stack(
        &[4.0, 6.0],
        FastenArgs {
            through: bodies(&["p1", "p0"]),
            screw: Screw::Countersunk,
            ..FastenArgs::default()
        },
    );
    let asm = world(&ws, "asm.wpc")?;
    assert!(asm.warnings.is_empty(), "{:?}", asm.warnings);
    let sink = norm::sized("M5")
        .and_then(|m| m.socket_sink)
        .expect("a sink");
    let (r, s) = (2.75, sink / 2.0);
    let cone = PI * (s - r) / 3.0 * (s * s + s * r + r * r);
    let wanted = cone + round(5.5, 6.0 - (s - r));
    close(gone(&asm.instances["p1"].world, 6.0), wanted, 1e-5);
    let (_, hi) = asm.instances["screws/1/screw"].reach().expect("a screw");
    assert!(hi.z <= 10.0 + 1e-9, "{hi}");
    Ok(())
}

#[test]
fn what_it_goes_through_is_found_and_said() -> anyhow::Result<()> {
    // Nothing said: refused, naming what is there, first to last.
    let ws = stack(&[4.0, 3.0], FastenArgs::default());
    let message = said(&ws);
    assert!(
        message.contains("p1") && message.contains("p0"),
        "{message}"
    );
    // Found from the world, as the dialog fills it in.
    let before = Workspace::new({
        let mut parts = ws.parts.clone();
        parts.get_mut("asm.wpc").expect("it").program.pop();
        parts
    });
    let there = world(&before, "asm.wpc")?;
    let args = FastenArgs {
        face: Some(Reference::new(of("p1", "body/end"))),
        ..FastenArgs::default()
    };
    assert_eq!(args.found(&there), bodies(&["p1", "p0"]));
    // One in between that is not said is warned of.
    let ws = stack(
        &[4.0, 3.0, 2.0],
        FastenArgs {
            through: bodies(&["p2", "p0"]),
            ..FastenArgs::default()
        },
    );
    let asm = world(&ws, "asm.wpc")?;
    let warned = format!("{:?}", asm.warnings);
    assert!(warned.contains("p1 is in the way"), "{warned}");
    Ok(())
}

#[test]
fn what_cannot_be_is_refused_with_a_reason() {
    let one = FastenArgs {
        through: bodies(&["p0"]),
        end: End::Tapped,
        ..FastenArgs::default()
    };
    let message = said(&stack(&[10.0], one.clone()));
    assert!(message.contains("only one part"), "{message}");
    let sunk = FastenArgs {
        end: End::Nut,
        sunk: true,
        ..one.clone()
    };
    let message = said(&stack(&[3.0], sunk));
    assert!(message.contains("only 3 thick"), "{message}");
    let odd = FastenArgs {
        size: "M5.5".into(),
        end: End::Nut,
        ..one.clone()
    };
    let message = said(&stack(&[3.0], odd));
    assert!(message.contains("no thread size"), "{message}");
    let edge = FastenArgs {
        at: [Measure::new(100.0), Measure::new(0.0)],
        end: End::Nut,
        ..one
    };
    let message = said(&stack(&[3.0], edge));
    assert!(message.contains("for the head"), "{message}");
}

#[test]
fn a_hole_that_is_there_is_used_and_the_other_part_drilled() -> anyhow::Result<()> {
    // The first fastener's holes, and a second step on the hole of the
    // top part: its axis, its size, nothing more cut there.
    let mut ws = stack(
        &[4.0, 3.0],
        FastenArgs {
            through: bodies(&["p1"]),
            ..FastenArgs::default()
        },
    );
    let before = world(&ws, "asm.wpc")?;
    let wall = before.instances["p1"]
        .world
        .topo
        .names()
        .with_prefix("screws/h1/side/")
        .next()
        .map(|n| n.0.to_owned())
        .expect("a wall");
    let args = FastenArgs {
        holes: vec![Reference::new(of("p1", &wall))],
        ..FastenArgs::default()
    };
    let found = args.found(&before);
    assert_eq!(found.0.len(), 2, "{found:?}");
    let asm = ws.parts.get_mut("asm.wpc").expect("it");
    asm.program.push(
        Fasten {
            id: "more".into(),
            args: FastenArgs {
                through: found,
                ..args
            },
        }
        .into(),
    );
    ws.follow("asm.wpc", None);
    let after = world(&ws, "asm.wpc")?;
    close(
        gone(&after.instances["p1"].world, 3.0),
        round(5.5, 3.0),
        1e-6,
    );
    close(
        gone(&after.instances["p0"].world, 4.0),
        round(5.5, 4.0),
        1e-6,
    );
    Ok(())
}

#[test]
fn a_fastener_that_cannot_be_put_in_leaves_no_holes_in_the_parts() {
    // The screw does not come that long: the assembly's to say, and the
    // parts opened alone say it too.
    let args = FastenArgs {
        through: bodies(&["p1", "p0"]),
        length: Some(17.3),
        ..FastenArgs::default()
    };
    let ws = stack(&[4.0, 3.0], args);
    for path in ["asm.wpc", "p0.wpc", "p1.wpc"] {
        let why = build(&ws, path).map(|_| ()).expect_err("refused");
        let why = format!("{why:#}");
        assert!(why.contains("operation \"screws\""), "{path}: {why}");
        assert!(why.contains("does not come 17.3 long"), "{path}: {why}");
    }
}

#[test]
fn screws_in_several_holes_all_go_one_way_and_turn_round_together() -> anyhow::Result<()> {
    // Two fasteners' holes, both picked for one step: flipped, both screws
    // go in from the other side.
    let through = FastenArgs {
        through: bodies(&["p0", "p1"]),
        ..FastenArgs::default()
    };
    let mut ws = stack(&[4.0, 3.0], through.clone());
    let asm = ws.parts.get_mut("asm.wpc").expect("it");
    let second = FastenArgs {
        face: Some(Reference::new(of("p1", "body/end"))),
        at: [Measure::new(-9.0), Measure::new(-6.0)],
        ..through
    };
    asm.program.push(
        Fasten {
            id: "second".into(),
            args: second,
        }
        .into(),
    );
    ws.follow("asm.wpc", None);
    let before = world(&ws, "asm.wpc")?;
    let names = before.instances["p1"].world.topo.names();
    let holes: Vec<_> = ["screws/h1/side/", "second/h1/side/"]
        .iter()
        .map(|p| names.with_prefix(p).next().expect("a wall").0)
        .map(|wall| Reference::new(of("p1", wall)))
        .collect();
    let mut both = Vec::new();
    for flip in [false, true] {
        let args = FastenArgs {
            holes: holes.clone(),
            flip,
            ..FastenArgs::default()
        };
        let args = FastenArgs {
            through: args.found(&before),
            ..args
        };
        let mut ws = ws.clone();
        ws.parts.get_mut("asm.wpc").expect("it").program.push(
            Fasten {
                id: "more".into(),
                args,
            }
            .into(),
        );
        ws.follow("asm.wpc", None);
        let after = world(&ws, "asm.wpc")?;
        let ways_of = |step: &str| -> Vec<f64> {
            let screws = after.instances.iter().filter(|(name, placed)| {
                name.starts_with(step) && placed.world.topo.body_called("screw").is_some()
                    || name.starts_with(step) && name.ends_with("screw")
            });
            screws
                .map(|(_, placed)| placed.pose.transform_vector(Point3::Z).z)
                .collect()
        };
        let ways = ways_of("more");
        assert_eq!(ways.len(), 2, "{:?}", after.instances.keys());
        assert!(ways[0] * ways[1] > 0.99, "{ways:?}");
        both.push(ways[0]);
    }
    assert!(both[0] * both[1] < -0.99, "{both:?}");
    Ok(())
}
