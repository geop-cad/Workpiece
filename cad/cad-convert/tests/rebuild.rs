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
                reach: (0.0, 10.0),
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
fn corner() -> Vec<EdgeAt> {
    vec![EdgeAt {
        start: [40.0, 20.0, 0.0],
        end: [40.0, 20.0, 10.0],
        between: [40.0, 20.0, 5.0],
    }]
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
    edges[0].end[2] = 11.0;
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
        *reach = (5.0, 15.0);
    }
    let made = map::part(&history).unwrap();
    assert!(made.stopped.unwrap().contains("starts off its sketch"));
}
