//! Histories made here, in code, made into parts: what they build to,
//! and that they follow when they are changed.

use std::f64::consts::PI;

use workpiece_convert::check::sizes;
use workpiece_convert::history::*;
use workpiece_convert::map::{self, Fate, Mapped};
use workpiece_ops_sketch::Sketch as Drawn;

fn line(id: &str, a: V2, b: V2) -> Entity {
    Entity {
        id: id.into(),
        construction: false,
        shape: Shape::Line(a, b),
        ends: vec![],
        alone: false,
    }
}

fn holds(says: Says, value: Option<f64>) -> Constraint {
    Constraint {
        says: Ok(says),
        driving: true,
        value,
    }
}

fn joined(a: &str, b: &str) -> Constraint {
    let ends = vec![Locus::End(a.into()), Locus::Start(b.into())];
    holds(Says::Coincident(ends), None)
}

/// A rectangle from the origin, dimensioned.
fn rectangle(w: f64, h: f64) -> Sketch {
    Sketch {
        origin: [0.0; 3],
        x: [1.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        entities: vec![
            line("a", [0.0, 0.0], [w, 0.0]),
            line("b", [w, 0.0], [w, h]),
            line("c", [w, h], [0.0, h]),
            line("d", [0.0, h], [0.0, 0.0]),
        ],
        drilled: false,
        constraints: vec![
            joined("a", "b"),
            joined("b", "c"),
            joined("c", "d"),
            joined("d", "a"),
            holds(
                Says::Coincident(vec![Locus::Origin, Locus::Start("a".into())]),
                None,
            ),
            holds(Says::Horizontal("a".into()), None),
            holds(Says::Vertical("b".into()), None),
            holds(Says::Horizontal("c".into()), None),
            holds(Says::Vertical("d".into()), None),
            holds(
                Says::Across(Locus::Start("a".into()), Locus::End("a".into())),
                Some(w),
            ),
            holds(
                Says::Up(Locus::Start("b".into()), Locus::End("b".into())),
                Some(h),
            ),
        ],
    }
}

fn feature(name: &str, what: What) -> Feature {
    Feature {
        id: format!("source:{name}"),
        name: name.into(),
        kind: "test".into(),
        suppressed: false,
        what: Ok(what),
    }
}

fn whole(sketch: &str) -> Areas {
    Areas {
        sketch: sketch.into(),
        picks: vec![],
    }
}

fn plate(more: Vec<Feature>) -> History {
    let mut features = vec![
        feature("Sketch1", What::Sketch("s".into())),
        feature(
            "Extrude1",
            What::Extrude {
                profile: whole("s"),
                reach: Reach::Between(0.0, 10.0),
                op: Op::New,
            },
        ),
    ];
    features.extend(more);
    History {
        features,
        sketches: [("s".to_owned(), rectangle(40.0, 20.0))].into(),
    }
}

fn made(history: &History) -> Mapped {
    let made = map::part(history).unwrap();
    assert_eq!(made.stopped, None, "{:?}", made.outcomes);
    made
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6 * b.abs(), "{a}, not {b}");
}

/// The upright edge at the far corner.
fn corner() -> Vec<EdgePick> {
    let at = EdgeAt {
        start: [40.0, 20.0, 0.0],
        end: [40.0, 20.0, 10.0],
        between: [40.0, 20.0, 5.0],
    };
    vec![at.into()]
}

#[test]
fn a_plate_is_built_and_fully_defined() {
    let made = made(&plate(vec![]));
    near(sizes(&made.world).unwrap().volume, 8000.0);
    let sketch = made.part.program[0].downcast_ref::<Drawn>().unwrap();
    assert!(sketch.args.diagnose().is_fully_constrained());
}

#[test]
fn a_dimension_changed_changes_the_part_and_the_round_follows() {
    let round = What::Fillet {
        edges: corner(),
        radius: 3.0,
    };
    let mut made = made(&plate(vec![feature("Fillet1", round)]));
    let gone = (9.0 - PI * 9.0 / 4.0) * 10.0;
    near(sizes(&made.world).unwrap().volume, 8000.0 - gone);
    let sketch = made.part.program[0].downcast_mut::<Drawn>().unwrap();
    let wide = sketch.args.constraints.iter().find_map(|(id, c)| {
        let d = c.dimension.as_ref()?;
        (d.value == 40.0).then_some(*id)
    });
    assert!(sketch.args.set_value(wide.unwrap(), 50.0));
    let world = map::build(&made.part).unwrap();
    near(sizes(&world).unwrap().volume, 10000.0 - gone);
}

#[test]
fn a_part_is_the_same_read_back() {
    let made = made(&plate(vec![]));
    let text = made.part.to_text().unwrap();
    let read = workpiece_part::Part::from_text(&text).unwrap();
    let world = map::build(&read).unwrap();
    near(sizes(&world).unwrap().volume, 8000.0);
}

#[test]
fn an_edge_that_is_not_there_stops_the_history_by_name() {
    let mut edges = corner();
    edges[0].at.as_mut().unwrap().end[2] = 11.0;
    let round = What::Fillet { edges, radius: 3.0 };
    let made = map::part(&plate(vec![feature("Fillet1", round)])).unwrap();
    assert!(made.stopped.unwrap().contains("Fillet1"));
    assert_eq!(made.outcomes[1].fate, Fate::Mapped);
    assert_eq!(made.outcomes[2].fate, Fate::Frozen);
}

#[test]
fn a_suppressed_feature_is_left_out() {
    let mut round = feature(
        "Fillet1",
        What::Fillet {
            edges: corner(),
            radius: 3.0,
        },
    );
    round.suppressed = true;
    let made = made(&plate(vec![round]));
    assert_eq!(made.outcomes[2].fate, Fate::LeftOut);
    near(sizes(&made.world).unwrap().volume, 8000.0);
}

#[test]
fn a_constraint_that_does_not_hold_is_left_out_and_said() {
    let mut history = plate(vec![]);
    let sketch = history.sketches.get_mut("s").unwrap();
    let wrong = holds(Says::Parallel("a".into(), "b".into()), None);
    sketch.constraints.push(wrong);
    let made = made(&history);
    near(sizes(&made.world).unwrap().volume, 8000.0);
    assert!(made.outcomes[0].notes[0].contains("left out"));
}

#[test]
fn a_ring_is_turned_about_an_axis() {
    let mut history = plate(vec![]);
    history.features[1] = feature(
        "Revolve1",
        What::Revolve {
            profile: whole("s"),
            origin: [-10.0, 0.0, 0.0],
            direction: [0.0, 1.0, 0.0],
            angle: 2.0 * PI,
            symmetric: false,
            op: Op::New,
        },
    );
    let made = made(&history);
    near(
        sizes(&made.world).unwrap().volume,
        PI * (50.0f64.powi(2) - 100.0) * 20.0,
    );
}

#[test]
fn an_extrusion_off_its_sketch_is_refused_not_moved() {
    let mut history = plate(vec![]);
    if let Ok(What::Extrude { reach, .. }) = &mut history.features[1].what {
        *reach = Reach::Between(5.0, 15.0);
    }
    let made = map::part(&history).unwrap();
    assert!(made.stopped.unwrap().contains("starts off its sketch"));
}

/// The 40 × 20 × 10 plate, and the volume it has after `more`, with
/// these sketches besides its own.
fn left(more: Vec<Feature>, sketches: Vec<(&str, Sketch)>) -> f64 {
    let mut history = plate(more);
    let more = sketches.into_iter().map(|(id, s)| (id.to_owned(), s));
    history.sketches.extend(more);
    sizes(&made(&history).world).unwrap().volume
}

/// A sketch of these things alone, at a height above the origin.
fn drawn(z: f64, entities: Vec<Entity>) -> Sketch {
    Sketch {
        origin: [0.0, 0.0, z],
        x: [1.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        entities,
        drilled: false,
        constraints: vec![],
    }
}

fn thing(id: &str, shape: Shape) -> Entity {
    Entity {
        shape,
        ..line(id, [0.0; 2], [0.0; 2])
    }
}

fn round(id: &str, centre: V2, radius: f64) -> Entity {
    thing(id, Shape::Circle(centre, radius))
}

/// A round pocket 2 deep and 2 wide at (5, 5), as a sketch and a cut.
fn pocket() -> (Vec<Feature>, Sketch) {
    let cut = What::Extrude {
        profile: whole("round"),
        reach: Reach::Between(-2.0, 0.0),
        op: Op::Cut,
    };
    let steps = vec![
        feature("Sketch2", What::Sketch("round".into())),
        feature("Cut1", cut),
    ];
    (steps, drawn(10.0, vec![round("o", [5.0, 5.0], 1.0)]))
}

#[test]
fn a_chamfer_at_45_degrees_is_an_equal_one_where_the_faces_are_square() {
    let cut = Bevel::Angled(2.0, PI / 4.0);
    let chamfer = What::Chamfer {
        edges: corner(),
        cut,
    };
    near(
        left(vec![feature("Chamfer1", chamfer)], vec![]),
        8000.0 - 20.0,
    );
}

#[test]
fn a_chamfer_at_another_angle_needs_the_side_it_is_measured_on() {
    let cut = Bevel::Angled(2.0, PI / 6.0);
    let chamfer = |edges| {
        let what = What::Chamfer { edges, cut };
        plate(vec![feature("Chamfer1", what)])
    };
    let refused = map::part(&chamfer(corner())).unwrap();
    assert!(refused.stopped.is_some());

    // On the side at x = 40: 2 along it, and 2 tan 30° into the other.
    let edge = |a: V3, b: V3| EdgeAt {
        start: a,
        end: b,
        between: [0, 1, 2].map(|k| (a[k] + b[k]) / 2.0),
    };
    let mut edges = corner();
    let (a, b) = ([40.0, 0.0, 0.0], [40.0, 20.0, 0.0]);
    let (c, d) = ([40.0, 20.0, 10.0], [40.0, 0.0, 10.0]);
    edges[0].first = vec![edge(a, b), edge(b, c), edge(c, d), edge(d, a)];
    let made = made(&chamfer(edges));
    let wedge = 2.0 * 2.0 * libm::tan(PI / 6.0) / 2.0 * 10.0;
    near(sizes(&made.world).unwrap().volume, 8000.0 - wedge);
    // The file does not say it outright: only sure once compared.
    assert!(made.doubt.is_some());
}

#[test]
fn a_cut_goes_through_everything_or_to_a_face() {
    let bore = |end, against| {
        let cut = What::Extrude {
            profile: whole("round"),
            reach: Reach::To { end, against },
            op: Op::Cut,
        };
        let steps = vec![
            feature("Sketch2", What::Sketch("round".into())),
            feature("Cut1", cut),
        ];
        left(steps, vec![("round", pocket().1)])
    };
    near(bore(End::Through, true), 8000.0 - 10.0 * PI);
    let bottom = FacePick {
        edges: vec![],
        name: Some(FaceName {
            feature: "source:Extrude1".into(),
            part: FacePart::Start,
        }),
    };
    near(bore(End::Face(bottom), true), 8000.0 - 10.0 * PI);
}

#[test]
fn what_is_repeated_is_there_again_at_each_place() {
    let repeated = |places| {
        let (mut steps, sketch) = pocket();
        let features = vec!["source:Cut1".into()];
        steps.push(feature("Pattern1", What::Repeat { features, places }));
        left(steps, vec![("round", sketch)])
    };
    let pockets = |n: f64| 8000.0 - n * 2.0 * PI;
    let row = |direction, count, apart| Row {
        direction,
        count,
        apart,
    };
    let rows = |only_first| Places::Rows {
        first: row([1.0, 0.0, 0.0], 3, 10.0),
        second: Some(row([0.0, 1.0, 0.0], 2, 8.0)),
        only_first,
    };
    near(repeated(rows(false)), pockets(6.0));
    near(repeated(rows(true)), pockets(4.0));
    let circle = Places::Circle {
        origin: [20.0, 10.0, 0.0],
        direction: [0.0, 0.0, 1.0],
        count: 2,
        apart: None,
    };
    near(repeated(circle), pockets(2.0));
    let mirror = Places::Mirror {
        origin: [20.0, 0.0, 0.0],
        normal: [1.0, 0.0, 0.0],
    };
    near(repeated(mirror), pockets(2.0));
}

#[test]
fn a_hole_is_drilled_into_the_face_its_points_are_on() {
    let mut points = drawn(10.0, vec![thing("p", Shape::Point([20.0, 10.0]))]);
    points.entities[0].alone = true;
    points.drilled = true;
    let drill = Drill {
        diameter: 5.0,
        end: Deep::To(End::Through),
        point: None,
        head: Head::Plain,
        thread: Some(Thread {
            name: "M6x1.0".into(),
            depth: None,
        }),
    };
    let hole = What::Hole {
        sketch: "points".into(),
        face: None,
        drill,
    };
    let steps = vec![
        feature("Sketch2", What::Sketch("points".into())),
        feature("Hole1", hole),
    ];
    let volume = left(steps, vec![("points", points)]);
    near(volume, 8000.0 - 6.25 * PI * 10.0);
}

#[test]
fn an_edge_is_found_by_the_faces_it_is_between() {
    let side = |curve: &str| FaceName {
        feature: "source:Extrude1".into(),
        part: FacePart::Side(Some(curve.into())),
    };
    let edge = EdgePick {
        beside: vec![side("b"), side("c")],
        ..EdgePick::default()
    };
    let fillet = What::Fillet {
        edges: vec![edge],
        radius: 3.0,
    };
    let volume = left(vec![feature("Fillet1", fillet)], vec![]);
    near(volume, 8000.0 - (9.0 - 9.0 * PI / 4.0) * 10.0);
}

#[test]
fn what_is_no_shape_is_said_and_left_out() {
    let thread = What::Says("a cosmetic thread".into());
    near(left(vec![feature("Thread1", thread)], vec![]), 8000.0);
}

#[test]
fn a_curve_that_could_not_be_read_leaves_a_doubt() {
    let mut history = plate(vec![]);
    assert_eq!(made(&history).doubt, None);
    let sketch = history.sketches.get_mut("s").unwrap();
    sketch.entities.push(thing("lost", Shape::Unread));
    assert!(made(&history).doubt.is_some());
}
