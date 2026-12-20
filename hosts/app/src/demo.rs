//! A small assembly to start from: a bracket (a plate, a pin and a ball on
//! a frame) placed twice.

use std::collections::BTreeMap;
use workpiece_ops_datum::AddFrameArgs;
use workpiece_ops_sketch::SketchArgs;
use workpiece_ops_sweep::ExtrudeArgs;
use workpiece_ops_sweep::RevolveArgs;

use anyhow::Context;

use workpiece_core::math::Point3;
use workpiece_core::math::{Axis, Point2};
use workpiece_core::world::ORIGIN;
use workpiece_core::{Measure, Pose, Reference};
use workpiece_ops_instances::{AddPart, AddPartArgs};
use workpiece_ops_sketch::{Shape, Sketch};
use workpiece_ops_sweep::Extent;
use workpiece_part::{AnyOperation, Part, Workspace};
use workpiece_shape::Combine;
use workpiece_ui::{Message, Model};

/// The demo, with the assembly open and its left bracket expanded;
/// `editing` also edits that step of the right bracket from inside the
/// assembly.
pub fn model(editing: Option<&str>) -> anyhow::Result<Model> {
    let bracket = Part {
        program: [
            block("plate", ORIGIN, [2.0, 1.2, 0.3]).to_vec(),
            vec![
                AddFrameArgs::at("top", Pose::from_translation(Point3::new(0.5, 0.0, 0.15))).into(),
            ],
            rod("pin", "top", 0.25, 1.0).to_vec(),
            ball("ball", ORIGIN, 0.35).to_vec(),
        ]
        .concat(),
        ..Default::default()
    };
    let place = |id: &str| -> AnyOperation {
        AddPart {
            id: id.into(),
            args: AddPartArgs {
                part: "bracket.wpc".into(),
                variant: None,
                hold: Default::default(),
                bodies: Vec::new(),
                ..Default::default()
            },
        }
        .into()
    };
    let beside = |y: f64| Pose::from_translation(Point3::new(0.0, y, 0.0));
    let assembly = Part::new(vec![place("left"), place("right")])
        .placing("left", &beside(-1.0))
        .placing("right", &beside(1.0));
    let mut model = Model::new(Workspace::new(BTreeMap::from([
        ("assembly.wpc".into(), assembly),
        ("bracket.wpc".into(), bracket),
    ])));
    model.update(Message::Open("assembly.wpc".into()))?;
    // One placed part open in the timeline.
    model.update(Message::Toggle(vec!["left".into()]))?;
    if editing == Some("plane") {
        // A new plane in the right bracket, from its plate's top face.
        model.update(Message::Focus(vec!["right".into()]))?;
        let world = model.viewport.shown.world.clone();
        let top = vec![workpiece_core::Source::Topology("plate/end".into())];
        let op = workpiece_ops_datum::AddPlaneArgs::from_selection("plane1".into(), &world, &top);
        model.update(Message::AddOperation {
            part: "bracket.wpc".into(),
            op: op.into(),
        })?;
        return Ok(model);
    }
    if let Some(step) = editing {
        model.update(Message::Edit(vec!["right".into(), step.into()]))?;
    }
    Ok(model)
}

/// A plate with a sketch on its top, open for editing: a rounded outline
/// offset from the plate's projected edges, a toleranced hole and a slot.
pub fn sketch() -> anyhow::Result<Model> {
    use workpiece_ops_sketch::{DimTolerance, Kind, SketchAxis};

    let mut part = Part::new(block("plate", ORIGIN, [3.0, 2.0, 0.3]).to_vec());
    part.parameters.push(workpiece_part::Parameter {
        name: "hole".into(),
        value: workpiece_core::Measure::new(0.6),
    });
    part.variants.push(workpiece_part::Variant {
        name: "wide".into(),
        values: BTreeMap::from([("hole".to_owned(), workpiece_core::Measure::new(0.9))]),
    });
    let mut model = Model::new(Workspace::new(BTreeMap::from([("plate.wpc".into(), part)])));
    model.update(Message::Open("plate.wpc".into()))?;
    let world = model.viewport.shown.world.clone();
    let top = workpiece_core::Source::Topology("plate/end".into());
    let mut sketch = SketchArgs::from_selection("sketch1", &world, &[top]);
    let a = &mut sketch.args;
    // The top face's plane is about the plate's middle: the plate
    // spans 3 × 2, from (−1.5, −1) to (1.5, 1).
    let corners = [(-1.1, -0.7), (1.1, -0.7), (1.1, 0.7), (-1.1, 0.7)]
        .map(|(x, y)| a.add_point(Point2::new(x, y)));
    let mut lines = Vec::new();
    for k in 0..4 {
        let (p, q) = (corners[k], corners[(k + 1) % 4]);
        lines.push(a.add_line(p, q));
        let axis = if k % 2 == 0 {
            SketchAxis::U
        } else {
            SketchAxis::V
        };
        a.constrain(Kind::Along { a: p, b: q, axis });
    }
    a.dimension(
        Kind::Distance(corners[0], corners[1]),
        2.2,
        Point2::new(0.0, -1.25),
    );
    let height = a.dimension(
        Kind::Distance(corners[1], corners[2]),
        1.4,
        Point2::new(1.75, 0.0),
    );
    // (From the plate's corner there, as projected.)
    let corner = a
        .points
        .iter()
        .find(|(_, p)| p.at.distance(Point2::new(-1.5, -1.0)) < 1e-9)
        .map(|(id, _)| *id)
        .context("the plate's corner is in the sketch")?;
    a.dimension(
        Kind::DistanceAlong {
            a: corner,
            b: corners[0],
            axis: SketchAxis::U,
        },
        0.4,
        Point2::new(-1.3, -1.55),
    );
    let center = a.add_point(Point2::new(-0.5, 0.0));
    let hole = a.add(Shape::Circle {
        center,
        radius: 0.3,
    });
    let diameter = a.dimension_of(Kind::Size(hole), 0.6, Point2::new(-0.05, 0.5), true);
    let c2 = a.add_point(Point2::new(0.5, 0.0));
    let small = a.add(Shape::Circle {
        center: c2,
        radius: 0.2,
    });
    a.constrain(Kind::Along {
        a: center,
        b: c2,
        axis: SketchAxis::U,
    });
    a.dimension(Kind::Size(small), 0.2, Point2::new(0.85, -0.35));
    let fit = |a: &mut workpiece_ops_sketch::SketchArgs, id, tolerance| {
        if let Some(d) = a
            .constraints
            .get_mut(&id)
            .and_then(|c| c.dimension.as_mut())
        {
            d.tolerance = tolerance;
        }
    };
    fit(a, diameter, DimTolerance::Fit("H7".into()));
    if let Some(d) = a
        .constraints
        .get_mut(&diameter)
        .and_then(|c| c.dimension.as_mut())
    {
        d.formula = Some("hole".into());
    }
    fit(
        a,
        height,
        DimTolerance::Deviations {
            upper: 0.05,
            lower: -0.02,
        },
    );
    anyhow::ensure!(a.solve(), "the demo sketch does not solve");
    model.update(Message::AddOperation {
        part: "plate.wpc".into(),
        op: sketch.into(),
    })?;
    Ok(model)
}

/// A bracket with blended edges: a block whose upright edges are
/// rounded, a boss on it whose root runs into the block in a round and
/// whose rim is cut off flat. The chamfer is open for editing.
pub fn blends() -> anyhow::Result<Model> {
    use workpiece_core::Source;
    use workpiece_ops_blend::{Chamfer, ChamferArgs, Fillet, FilletArgs};
    use workpiece_ops_bodies::{CombineArgs, CombineBodies};

    const PART: &str = "bracket.wpc";
    let body = |name: &str| Some(Source::Topology(name.into()));
    let part = Part::new(block("block", ORIGIN, [3.0, 2.0, 0.6]).to_vec());
    let mut model = Model::new(Workspace::new(BTreeMap::from([(PART.into(), part)])));
    model.update(Message::Open(PART.into()))?;
    let add = |model: &mut Model, op: workpiece_part::AnyOperation| {
        model.update(Message::AddOperation {
            part: PART.into(),
            op,
        })
    };
    // The edges of what is shown that `take` takes by their ends.
    let edges = |model: &Model, take: &dyn Fn(Point3, Point3) -> bool| -> Vec<Source> {
        let topo = &model.viewport.shown.world.topo;
        topo.edges()
            .iter()
            .filter_map(|(id, edge)| {
                let a = topo.vertex(edge.start)?.point;
                let b = topo.vertex(edge.end)?.point;
                take(a, b)
                    .then(|| topo.name_of(id).map(|n| Source::Topology(n.to_owned())))
                    .flatten()
            })
            .collect()
    };
    let rounds = Fillet {
        id: "rounds".into(),
        args: FilletArgs {
            edges: workpiece_core::Reference::each(edges(&model, &|a, b| (a.z - b.z).abs() > 0.1)),
            size: Measure::new(0.4),
            ..Default::default()
        },
    };
    add(&mut model, rounds.into())?;
    model.update(Message::FinishEdit)?;
    for step in rod("boss", ORIGIN, 0.5, 1.0) {
        add(&mut model, step)?;
        model.update(Message::FinishEdit)?;
    }
    let join = CombineBodies {
        id: "join".into(),
        args: CombineArgs {
            target: body("block").map(Into::into),
            tool: body("boss").map(Into::into),
            how: Combine::Join,
        },
    };
    add(&mut model, join.into())?;
    model.update(Message::FinishEdit)?;
    // The boss's two circles: where it leaves the block, and its rim.
    let circle = |top: bool| {
        move |a: Point3, b: Point3| {
            a.distance(b) < 1e-9 && (a.truncate().length() - 0.5).abs() < 1e-6 && (a.z > 0.9) == top
        }
    };
    let root = Fillet {
        id: "root".into(),
        args: FilletArgs {
            edges: workpiece_core::Reference::each(edges(&model, &circle(false))),
            size: Measure::new(0.2),
            ..Default::default()
        },
    };
    add(&mut model, root.into())?;
    model.update(Message::FinishEdit)?;
    let rim = Chamfer {
        id: "rim".into(),
        args: ChamferArgs {
            edges: workpiece_core::Reference::each(edges(&model, &circle(true))),
            distance: Measure::new(0.1),
            ..Default::default()
        },
    };
    add(&mut model, rim.into())?;
    Ok(model)
}

/// An assembly with joints: a base that is fixed, an arm hinged to it
/// that turns between two stops, a slide on the arm that travels along
/// it, and a wheel beside the arm that a gear mechanism turns twice as
/// fast the other way. Drag the arm, the slide or the wheel.
pub fn joints() -> anyhow::Result<Model> {
    use workpiece_core::world::{CouplingKind, JointKind};
    use workpiece_ops_instances::connector::Snap;
    use workpiece_ops_instances::{Anchor, Hold, MateArgs, Mating, Mechanism, MechanismArgs};

    let block = |size: [f64; 3], frames: &[(&str, Pose)]| {
        let mut program = block("body", ORIGIN, size).to_vec();
        for (name, pose) in frames {
            program.push(AddFrameArgs::at(*name, *pose).into());
        }
        Part::new(program)
    };
    let at = |x: f64, y: f64, z: f64| Pose::from_translation(Point3::new(x, y, z));
    // Along x: a frame whose z is the part's x.
    let along_x = |x: f64, z: f64| Pose::from_axes(Point3::new(x, 0.0, z), Point3::Y, Point3::Z);
    let frame = |instance: Option<&str>, name: &str| {
        Some(Anchor {
            instance: instance.into_iter().map(str::to_owned).collect(),
            source: workpiece_core::Source::Datum(name.into()),
            snap: Snap::Datum,
        })
    };
    // A part added with its joint: onto a frame of a part there
    // already, with a frame of its own.
    let place = |id: &str, part: &str, joint: Option<MateArgs>| -> AnyOperation {
        AddPart {
            id: id.into(),
            args: AddPartArgs {
                part: part.into(),
                variant: None,
                hold: match joint {
                    Some(joint) => Hold {
                        fixed: false,
                        mates: vec![Mating {
                            onto: joint.a,
                            with: joint.b,
                            kind: joint.kind,
                            flip_with: joint.flip,
                            angle: joint.angle,
                            distance: joint.distance,
                            ..Mating::default()
                        }],
                        ..Hold::default()
                    },
                    None => Hold::fixed(),
                },
                bodies: Vec::new(),
                ..Default::default()
            },
        }
        .into()
    };
    let hinge = MateArgs {
        kind: JointKind::Revolute,
        a: frame(Some("base"), "pivot"),
        b: frame(None, "pivot"),
        angle: Some([-60.0, 60.0]),
        ..MateArgs::default()
    };
    let slider = MateArgs {
        kind: JointKind::Slider,
        a: frame(Some("arm"), "rail"),
        b: frame(None, "rail"),
        distance: Some([0.0, 2.6]),
        ..MateArgs::default()
    };
    let axle = MateArgs {
        kind: JointKind::Revolute,
        a: frame(Some("base"), "axle"),
        b: frame(None, "hub"),
        ..MateArgs::default()
    };
    let gears = Mechanism {
        id: "gears".into(),
        args: MechanismArgs {
            kind: CouplingKind::Gear { ratio: -2.0 },
            a: Some("arm".into()),
            b: Some("wheel".into()),
        },
    };

    let mut model = Model::new(Workspace::new(BTreeMap::from([
        (
            "base.wpc".into(),
            block(
                [2.4, 4.4, 0.4],
                &[("pivot", at(0.0, -1.0, 0.2)), ("axle", at(0.0, 1.4, 0.2))],
            ),
        ),
        (
            "arm.wpc".into(),
            block(
                [4.0, 0.6, 0.3],
                &[
                    ("pivot", at(-1.6, 0.0, -0.15)),
                    ("rail", along_x(-1.0, 0.15)),
                ],
            ),
        ),
        (
            "slide.wpc".into(),
            block([0.8, 1.0, 0.4], &[("rail", along_x(0.0, -0.2))]),
        ),
        (
            "wheel.wpc".into(),
            block([1.2, 1.2, 0.3], &[("hub", at(0.0, 0.0, -0.15))]),
        ),
        (
            "joints.wpc".into(),
            Part::new(vec![
                place("base", "base.wpc", None),
                place("arm", "arm.wpc", Some(hinge)),
                place("slide", "slide.wpc", Some(slider)),
                place("wheel", "wheel.wpc", Some(axle)),
                gears.into(),
            ]),
        ),
    ])));
    model.update(Message::Open("joints.wpc".into()))?;
    Ok(model)
}

/// A sketch `{id}-sketch` on `plane`, holding what `draw` adds.
fn sketched(
    id: &str,
    plane: Reference<workpiece_core::world::DatumPlane>,
    draw: impl FnOnce(&mut workpiece_ops_sketch::SketchArgs),
) -> Sketch {
    let mut sketch = SketchArgs::new(format!("{id}-sketch"));
    sketch.args.plane = Some(plane);
    draw(&mut sketch.args);
    sketch
}

/// A box `id` centred on `frame`, `size` along its axes: a rectangle
/// sketched on its xy plane and extruded half each way, a body of its
/// own. Its top is `{id}/end`.
fn block(id: &str, frame: &str, size: [f64; 3]) -> [AnyOperation; 2] {
    let [x, y, _] = size.map(|s| s / 2.0);
    let sketch = sketched(id, Reference::frame_axis(frame, Axis::Z), |a| {
        let corners =
            [[-x, -y], [x, -y], [x, y], [-x, y]].map(|p| a.add_point(Point2::from_array(p)));
        for k in 0..4 {
            a.add_line(corners[k], corners[(k + 1) % 4]);
        }
    });
    let mut extrude = ExtrudeArgs::of(id, Some(sketch.id.clone()), false);
    extrude.args.extent = Extent::Symmetric;
    extrude.args.distance = Measure::new(size[2]);
    extrude.args.combine = Combine::NewBody;
    [sketch.into(), extrude.into()]
}

/// A cylinder `id` standing on `frame`, along its z: a circle sketched
/// and extruded, a body of its own.
fn rod(id: &str, frame: &str, radius: f64, height: f64) -> [AnyOperation; 2] {
    let sketch = sketched(id, Reference::frame_axis(frame, Axis::Z), |a| {
        let center = a.add_point(Point2::ZERO);
        a.add(Shape::Circle { center, radius });
    });
    let mut extrude = ExtrudeArgs::of(id, Some(sketch.id.clone()), false);
    extrude.args.distance = Measure::new(height);
    extrude.args.combine = Combine::NewBody;
    [sketch.into(), extrude.into()]
}

/// A ball `id` centred on `frame`: a half disk sketched in its zx plane
/// and turned about its z axis, a body of its own.
fn ball(id: &str, frame: &str, radius: f64) -> [AnyOperation; 2] {
    // (The plane square to y has z for its u and x for its v.)
    let sketch = sketched(id, Reference::frame_axis(frame, Axis::Y), |a| {
        let center = a.add_point(Point2::ZERO);
        let north = a.add_point(Point2::new(radius, 0.0));
        let south = a.add_point(Point2::new(-radius, 0.0));
        a.add_line(south, north);
        a.add(Shape::Arc {
            center,
            start: north,
            end: south,
        });
    });
    let mut revolve = RevolveArgs::of(id, Some(sketch.id.clone()), false);
    revolve.args.axis = Some(Reference::frame_axis(frame, Axis::Z));
    revolve.args.combine = Combine::NewBody;
    [sketch.into(), revolve.into()]
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_blends_demo_builds() -> anyhow::Result<()> {
        let model = super::blends()?;
        assert_eq!(model.viewport.shown.error, None);
        let topo = &model.viewport.shown.world.topo;
        let blended = |step: &str| {
            topo.faces()
                .iter()
                .filter(|(id, _)| topo.name_of(*id).is_some_and(|n| n.starts_with(step)))
                .count()
        };
        assert_eq!((blended("root/"), blended("rim/")), (1, 1));
        assert_eq!(blended("rounds/"), 4);
        Ok(())
    }

    #[test]
    fn the_joints_demo_closes_its_joints() -> anyhow::Result<()> {
        let model = super::joints()?;
        assert_eq!(model.error(), None);
        let world = &model.viewport.shown.world;
        assert_eq!(world.joints.len(), 3);
        assert_eq!(world.couplings.len(), 1);
        // The arm's pivot is on the base's, the slide on the arm's rail.
        let arm = world.instances["arm"].pose;
        let pivot = arm.transform_point(workpiece_core::math::Point3::new(-1.6, 0.0, -0.15));
        assert!(
            pivot.abs_diff_eq(workpiece_core::math::Point3::new(0.0, -1.0, 0.2), 1e-6),
            "{pivot}"
        );
        let slide = world.instances["slide"].pose;
        let rail = arm.inverse() * slide;
        let off = rail.transform_point(workpiece_core::math::Point3::new(0.0, 0.0, -0.2));
        assert!((off.y).abs() < 1e-6 && (off.z - 0.15).abs() < 1e-6, "{off}");
        Ok(())
    }
}

#[cfg(test)]
mod sketched {
    /// The sketch demo's outline is on the plate, inside its rim.
    #[test]
    fn the_sketch_demo_is_drawn_on_its_plate() -> anyhow::Result<()> {
        let model = super::sketch()?;
        assert_eq!(model.viewport.shown.error, None);
        let profile = &model.viewport.shown.world.profiles["sketch1"];
        for v in &profile.vertices {
            let p = v.point;
            assert!(
                p.x.abs() <= 1.5 + 1e-9 && p.y.abs() <= 1.0 + 1e-9,
                "{} at {p}",
                v.name
            );
        }
        Ok(())
    }
}
