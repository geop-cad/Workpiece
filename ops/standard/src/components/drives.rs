//! What moves: motors, servos, pumps and fans, linear actuators, and the
//! speed controllers that drive them.

use std::f64::consts::TAU;

use anyhow::Context;
use workpiece_core::math::{Point3, from_angle};

use super::kit::{
    ALUMINIUM, ANODISED, BLACK, BLUE, BRASS, COPPER, GREEN, GREY, Kit, Ring, STEEL, Stuff, WHITE,
    YELLOW, frame,
};

/// Holes evenly around a circle of the diameter `across`.
fn around(count: usize, across: f64, start: f64) -> Vec<[f64; 2]> {
    (0..count)
        .map(|k| (from_angle(start + TAU * k as f64 / count as f64) * across / 2.0).to_array())
        .collect()
}

fn circles(at: &[[f64; 2]], across: f64) -> Vec<Ring> {
    at.iter().map(|c| Ring::Circle(*c, across / 2.0)).collect()
}

/// An outrunner: its size, the bell's diameter, the height of its body,
/// the shaft's diameter and how far it stands out, the two diameters its
/// holes are on (alike for one circle), and the holes' width.
pub struct Outrunner {
    /// Its size, by its stator: 22 across, 07 high.
    pub size: &'static str,
    bell: f64,
    high: f64,
    shaft: (f64, f64),
    holes: ([f64; 2], f64),
}

const fn outrunner(
    size: &'static str,
    bell: f64,
    high: f64,
    shaft: (f64, f64),
    holes: ([f64; 2], f64),
) -> Outrunner {
    Outrunner {
        size,
        bell,
        high,
        shaft,
        holes,
    }
}

/// Outrunners. The name gives the stator; the bells, the shafts and the
/// holes are those most makers have for that size, so typical ones.
pub const OUTRUNNERS: &[Outrunner] = &[
    outrunner("1103", 13.6, 9.0, (1.5, 5.0), ([6.6, 6.6], 1.5)),
    outrunner("1404", 18.0, 11.0, (1.5, 5.0), ([9.0, 9.0], 2.0)),
    outrunner("1806", 23.0, 16.0, (5.0, 11.0), ([12.0, 16.0], 2.0)),
    outrunner("2004", 24.5, 13.0, (5.0, 11.0), ([12.0, 12.0], 2.0)),
    outrunner("2205", 27.9, 18.0, (5.0, 13.5), ([16.0, 19.0], 3.0)),
    outrunner("2207", 27.9, 19.5, (5.0, 13.5), ([16.0, 16.0], 3.0)),
    outrunner("2212", 27.8, 24.0, (3.175, 14.0), ([16.0, 19.0], 3.0)),
    outrunner("2306", 28.5, 18.5, (5.0, 13.5), ([16.0, 16.0], 3.0)),
    outrunner("2806.5", 34.0, 20.0, (5.0, 14.0), ([19.0, 19.0], 3.0)),
    outrunner("2814", 35.0, 36.0, (4.0, 18.0), ([19.0, 25.0], 3.0)),
    outrunner("3508", 42.0, 26.0, (4.0, 14.0), ([25.0, 25.0], 3.0)),
    outrunner("3536", 35.0, 36.0, (5.0, 18.0), ([19.0, 25.0], 3.0)),
    outrunner("3542", 35.0, 42.0, (5.0, 18.0), ([19.0, 25.0], 3.0)),
    outrunner("4010", 46.0, 25.0, (4.0, 12.0), ([25.0, 25.0], 3.0)),
    outrunner("5010", 59.0, 27.0, (6.0, 12.0), ([25.0, 25.0], 3.0)),
];

/// An outrunner on its base, the shaft up.
pub fn build_outrunner(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let m = OUTRUNNERS
        .iter()
        .find(|m| m.size == size)
        .with_context(|| format!("there is no outrunner {size:?}"))?;
    let (r, h) = (m.bell / 2.0, m.high);
    let ([a, b], hole) = m.holes;
    let mut holes = around(2, a, 0.0);
    holes.extend(around(2, b, TAU / 4.0));
    let foot = (0.12 * h).max(1.5);
    let base = (a.max(b) + hole + 3.0).min(m.bell);
    kit.plate(
        "base",
        Ring::Circle([0.0; 2], base / 2.0),
        &circles(&holes, hole),
        (0.0, foot),
        ANODISED,
    )?;
    for (k, [x, y]) in holes.iter().enumerate() {
        kit.frame(&format!("hole/{}", k + 1), [*x, *y, 0.0], -Point3::Z);
    }
    // The windings, seen between base and bell, and the bell over them.
    kit.round("windings", (m.bell * 0.8, 0.0), (foot, h * 0.75), COPPER)?;
    let lip = foot + 0.08 * h;
    kit.turn_on(
        "bell",
        frame(Point3::ZERO, Point3::Z, Point3::X),
        &[
            [r - 0.07 * m.bell, lip],
            [r, lip],
            [r, h * 0.88],
            [r - 0.12 * h, h],
            [0.0, h],
            [0.0, h * 0.8],
            [r - 0.07 * m.bell, h * 0.8],
        ],
        ALUMINIUM,
    )?;
    let (d, out) = m.shaft;
    kit.round("shaft", (d, 0.0), (h, h + out), STEEL)?;
    kit.frame("shaft end", [0.0, 0.0, h + out], Point3::Z);
    // (Where the propeller goes on: the bell's top.)
    kit.frame("propeller", [0.0, 0.0, h], Point3::Z);
    let (plug, long) = if m.bell < 30.0 {
        ("Wire end 3-pin".to_owned(), 150.0)
    } else {
        ("Bullet 3.5 mm 3-pin male".to_owned(), 60.0)
    };
    kit.lead(
        "phases",
        [base / 2.0, 0.0, foot / 2.0],
        Point3::X,
        &plug,
        "phase A, phase B, phase C",
        long,
    );
    Ok(())
}

/// A motor as a can: its size, how wide and long the can is, the width
/// left between its flats (its width where it has none), the shaft (how
/// wide, how far out), the boss about it, its holes (how many, on what
/// circle, how wide) and what plugs into it.
pub struct Can {
    /// Its size.
    pub size: &'static str,
    can: (f64, f64),
    flats: f64,
    shaft: (f64, f64),
    boss: (f64, f64),
    holes: (usize, f64, f64),
    /// Whether it is brushless: three wires, not two.
    three: bool,
}

/// Can motors. The brushed 130 to 550 and their holes are the common
/// ones of these sizes; 540 cans have their screws 25 apart; 3650 is an
/// inrunner of the 540's size. The coreless ones are the toy drones'.
pub const CANS: &[Can] = &[
    can(
        "130 brushed",
        (20.1, 25.0),
        15.1,
        (2.0, 9.0),
        (6.0, 1.6),
        (0, 0.0, 0.0),
        false,
    ),
    can(
        "180 brushed",
        (20.4, 32.0),
        15.4,
        (2.0, 9.5),
        (6.1, 1.5),
        (2, 10.0, 2.0),
        false,
    ),
    can(
        "260 brushed",
        (23.8, 26.9),
        18.4,
        (2.0, 10.0),
        (8.0, 1.6),
        (2, 10.0, 2.0),
        false,
    ),
    can(
        "370 brushed",
        (24.4, 30.8),
        24.4,
        (2.0, 10.0),
        (6.35, 1.7),
        (2, 17.0, 2.5),
        false,
    ),
    can(
        "380 brushed",
        (27.7, 37.8),
        27.7,
        (2.3, 12.0),
        (10.0, 2.2),
        (2, 16.0, 3.0),
        false,
    ),
    can(
        "540 brushed",
        (35.8, 50.0),
        35.8,
        (3.175, 14.0),
        (13.0, 4.0),
        (2, 25.0, 3.0),
        false,
    ),
    can(
        "550 brushed",
        (37.7, 57.0),
        37.7,
        (3.175, 14.0),
        (13.0, 4.0),
        (2, 25.0, 3.0),
        false,
    ),
    can(
        "775 brushed",
        (42.0, 66.7),
        42.0,
        (5.0, 17.0),
        (17.5, 5.0),
        (2, 29.0, 4.0),
        false,
    ),
    can(
        "3650 brushless inrunner",
        (36.0, 50.0),
        36.0,
        (3.175, 15.0),
        (13.0, 2.0),
        (2, 25.0, 3.0),
        true,
    ),
    can(
        "3660 brushless inrunner",
        (36.0, 60.0),
        36.0,
        (3.175, 15.0),
        (13.0, 2.0),
        (2, 25.0, 3.0),
        true,
    ),
    can(
        "4074 brushless inrunner",
        (40.0, 74.0),
        40.0,
        (5.0, 16.0),
        (16.0, 2.0),
        (4, 25.0, 3.0),
        true,
    ),
    can(
        "716 coreless",
        (7.0, 16.0),
        7.0,
        (0.8, 3.5),
        (2.5, 0.5),
        (0, 0.0, 0.0),
        false,
    ),
    can(
        "8520 coreless",
        (8.5, 20.0),
        8.5,
        (1.0, 5.0),
        (3.0, 0.5),
        (0, 0.0, 0.0),
        false,
    ),
];

#[allow(clippy::too_many_arguments)]
const fn can(
    size: &'static str,
    can: (f64, f64),
    flats: f64,
    shaft: (f64, f64),
    boss: (f64, f64),
    holes: (usize, f64, f64),
    three: bool,
) -> Can {
    Can {
        size,
        can,
        flats,
        shaft,
        boss,
        holes,
        three,
    }
}

/// A can lying on nothing: its front on the xy plane, its body below it
/// and its shaft up, as it is screwed behind a plate.
pub fn build_can(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let m = CANS
        .iter()
        .find(|m| m.size == size)
        .with_context(|| format!("there is no motor {size:?}"))?;
    let (d, long) = m.can;
    let stuff = if m.three { ANODISED } else { STEEL };
    let outline = if m.flats < d {
        // Two arcs of the can and two flats.
        let half = m.flats / 2.0;
        let reach = (d * d / 4.0 - half * half).sqrt();
        let lean = libm::atan2(half, reach);
        let mut corners = Vec::new();
        for (from, turn) in [(-lean, 1.0), (std::f64::consts::PI - lean, 1.0)] {
            for k in 0..=8 {
                let a = from + turn * 2.0 * lean * f64::from(k) / 8.0;
                corners.push((from_angle(a) * d / 2.0).to_array());
            }
        }
        Ring::Polygon(corners)
    } else {
        Ring::Circle([0.0; 2], d / 2.0)
    };
    let holes = around(m.holes.0, m.holes.1, 0.0);
    // (Its screws go in a few millimetres: past the front there is room.)
    let deep = if holes.is_empty() {
        1.0
    } else {
        (long / 5.0).min(6.0)
    };
    kit.plate("can", outline.clone(), &[], (-long, -deep), stuff)?;
    kit.plate(
        "front",
        outline,
        &circles(&holes, m.holes.2),
        (-deep, 0.0),
        stuff,
    )?;
    kit.holes(&holes, 0.0);
    kit.round("boss", (m.boss.0, m.shaft.0), (0.0, m.boss.1), BRASS)?;
    kit.round("shaft", (m.shaft.0, 0.0), (0.0, m.shaft.1), STEEL)?;
    kit.frame("shaft end", [0.0, 0.0, m.shaft.1], Point3::Z);
    let back = [0.0, 0.0, -long];
    if m.three {
        kit.lead(
            "phases",
            back,
            -Point3::Z,
            "Bullet 4 mm 3-pin male",
            "phase A, phase B, phase C",
            60.0,
        );
    } else if d < 10.0 {
        kit.lead(
            "motor",
            back,
            -Point3::Z,
            "JST-SH 2-pin female",
            "MOTOR +, MOTOR -",
            60.0,
        );
    } else {
        kit.port(
            "motor",
            back,
            -Point3::Z,
            Point3::X,
            "Solder pad 2-pin",
            "MOTOR +, MOTOR -",
            1,
        );
    }
    Ok(())
}

/// Gear motors, by how they are sold.
pub const GEARMOTORS: &[&str] = &["N20", "TT yellow", "25D", "37D"];

/// A gear motor, its output shaft up through the xy plane, its body
/// below. The N20 (12 × 10, a 3 mm shaft with a flat), the 25D and the
/// 37D are drawn by the sizes common to these; the TT by its usual
/// plastic case.
pub fn build_gearmotor(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let dee = |across: f64, flat: f64| {
        // A shaft with a flat: `flat` left from the flat to the far side.
        let r = across / 2.0;
        let cut = flat - r;
        let lean = libm::acos((cut / r).clamp(-1.0, 1.0));
        let corners = (0..=16)
            .map(|k| {
                let a = lean + (TAU - 2.0 * lean) * f64::from(k) / 16.0;
                (from_angle(a) * r).to_array()
            })
            .collect();
        Ring::Polygon(corners)
    };
    let pins = "MOTOR +, MOTOR -";
    match size {
        "N20" => {
            kit.block("gearbox", [0.0, 0.0, -9.0], [12.0, 10.0, 9.0], BRASS)?;
            kit.plate(
                "motor",
                Ring::Rect([0.0; 2], [12.0, 10.0], 4.5),
                &[],
                (-24.0, -9.0),
                STEEL,
            )?;
            kit.round("boss", (4.0, 3.0), (0.0, 0.8), BRASS)?;
            kit.plate("shaft", dee(3.0, 2.5), &[], (0.0, 10.0), STEEL)?;
            kit.frame("shaft end", [0.0, 0.0, 10.0], Point3::Z);
            kit.port(
                "motor",
                [0.0, 0.0, -24.0],
                -Point3::Z,
                Point3::X,
                "Solder pad 2-pin",
                pins,
                1,
            );
        }
        "TT yellow" => {
            // The case, 70 long with its motor, the shaft 11 from its end.
            let holes = [[-20.5, 8.75], [-20.5, -8.75]];
            kit.plate(
                "gearbox",
                Ring::Rect([-13.0, 0.0], [48.0, 22.5], 2.0),
                &circles(&holes, 3.0),
                (-18.8, 0.0),
                YELLOW,
            )?;
            kit.holes(&holes, 0.0);
            kit.plate_on(
                "motor",
                frame(Point3::new(-37.0, 0.0, -9.4), -Point3::X, Point3::Y),
                &[Ring::Rect([0.0; 2], [20.0, 15.0], 7.0)],
                &[],
                (0.0, 22.0),
                STEEL,
            )?;
            kit.plate("shaft", dee(5.4, 4.6), &[], (0.0, 9.0), WHITE)?;
            kit.plate("shaft behind", dee(5.4, 4.6), &[], (-27.8, -18.8), WHITE)?;
            kit.frame("shaft end", [0.0, 0.0, 9.0], Point3::Z);
            kit.port(
                "motor",
                [-59.0, 0.0, -9.4],
                -Point3::X,
                Point3::Y,
                "Solder pad 2-pin",
                pins,
                1,
            );
        }
        "25D" | "37D" => {
            let ((gear, box_long), (body, long), shaft, off, holes) = if size == "25D" {
                (
                    (25.0, 21.0),
                    (24.2, 31.0),
                    (4.0, 12.5, 3.5),
                    0.0,
                    around(2, 17.0, 0.0),
                )
            } else {
                (
                    (37.0, 22.0),
                    (33.5, 31.0),
                    (6.0, 15.5, 5.5),
                    7.0,
                    around(6, 31.0, TAU / 12.0),
                )
            };
            // (The 37D's shaft is 7 off its middle: the shaft is on z.)
            let holes: Vec<[f64; 2]> = holes.iter().map(|[x, y]| [x - off, *y]).collect();
            kit.plate(
                "gearbox",
                Ring::Circle([-off, 0.0], gear / 2.0),
                &circles(&holes, 3.0),
                (-box_long, 0.0),
                STEEL,
            )?;
            kit.holes(&holes, 0.0);
            kit.plate(
                "motor",
                Ring::Circle([-off, 0.0], body / 2.0),
                &[],
                (-box_long - long, -box_long),
                STEEL,
            )?;
            kit.plate("shaft", dee(shaft.0, shaft.2), &[], (0.0, shaft.1), STEEL)?;
            kit.frame("shaft end", [0.0, 0.0, shaft.1], Point3::Z);
            kit.lead(
                "motor",
                [-off, 0.0, -box_long - long],
                -Point3::Z,
                "Dupont 6-pin female",
                "MOTOR +, MOTOR -, GND, VCC 3.5-20V in, ENC A, ENC B",
                200.0,
            );
        }
        _ => anyhow::bail!("there is no gear motor {size:?}"),
    }
    Ok(())
}

/// A stepper: its size, its flange's side, how long its body is, how far
/// apart its screws are and how wide, its pilot (how wide, how high) and
/// its shaft (how wide, how long).
type Stepper = (&'static str, f64, f64, (f64, f64), (f64, f64), (f64, f64));

/// Steppers: flange, screws and pilot of NEMA ICS 16's 8, 11, 14, 17 and
/// 23; the bodies' lengths are common ones.
pub const STEPPERS: &[Stepper] = &[
    (
        "NEMA 8 x 30",
        20.3,
        30.0,
        (15.4, 2.0),
        (15.0, 1.5),
        (4.0, 15.0),
    ),
    (
        "NEMA 11 x 45",
        28.2,
        45.0,
        (23.0, 2.5),
        (22.0, 2.0),
        (5.0, 20.0),
    ),
    (
        "NEMA 14 x 34",
        35.2,
        34.0,
        (26.0, 3.0),
        (22.0, 2.0),
        (5.0, 24.0),
    ),
    (
        "NEMA 17 x 34",
        42.3,
        34.0,
        (31.0, 3.0),
        (22.0, 2.0),
        (5.0, 24.0),
    ),
    (
        "NEMA 17 x 40",
        42.3,
        40.0,
        (31.0, 3.0),
        (22.0, 2.0),
        (5.0, 24.0),
    ),
    (
        "NEMA 17 x 48",
        42.3,
        48.0,
        (31.0, 3.0),
        (22.0, 2.0),
        (5.0, 24.0),
    ),
    (
        "NEMA 23 x 56",
        56.4,
        56.0,
        (47.14, 5.1),
        (38.1, 1.6),
        (6.35, 21.0),
    ),
    (
        "NEMA 23 x 76",
        56.4,
        76.0,
        (47.14, 5.1),
        (38.1, 1.6),
        (6.35, 21.0),
    ),
    ("28BYJ-48", 28.0, 19.0, (35.0, 4.2), (9.0, 1.5), (5.0, 10.0)),
];

/// A stepper, its flange's front on the xy plane and its shaft up.
pub fn build_stepper(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let &(_, side, long, (apart, hole), pilot, shaft) = STEPPERS
        .iter()
        .find(|m| m.0 == size)
        .with_context(|| format!("there is no stepper {size:?}"))?;
    if size == "28BYJ-48" {
        // A round can, two ears 35 apart, its shaft 8 off the middle.
        let ears = [[-17.5, -8.0], [17.5, -8.0]];
        kit.plate(
            "can",
            Ring::Circle([0.0, -8.0], side / 2.0),
            &[],
            (-long, -0.8),
            STEEL,
        )?;
        kit.plate(
            "ears",
            Ring::Arm(ears[0], 3.5, ears[1], 3.5),
            &circles(&ears, hole),
            (-0.8, 0.0),
            STEEL,
        )?;
        kit.holes(&ears, 0.0);
        kit.block("cover", [0.0, -23.4, -17.0], [14.6, 3.2, 15.0], BLUE)?;
        kit.round("boss", (pilot.0, shaft.0), (0.0, pilot.1), STEEL)?;
        kit.round("shaft", (shaft.0, 0.0), (0.0, shaft.1), BRASS)?;
        kit.frame("shaft end", [0.0, 0.0, shaft.1], Point3::Z);
        kit.lead(
            "coils",
            [0.0, -25.0, -9.5],
            -Point3::Y,
            "JST-XH 5-pin female",
            "MOTOR A, MOTOR B, MOTOR C, MOTOR D, VM 5V in",
            240.0,
        );
        return Ok(());
    }
    let h = apart / 2.0;
    let holes = [[-h, -h], [h, -h], [h, h], [-h, h]];
    let corner = side * 0.1;
    kit.plate(
        "laminations",
        Ring::Rect([0.0; 2], [side * 0.995, side * 0.995], corner * 1.6),
        &[],
        (-long + 8.0, -8.0),
        ANODISED,
    )?;
    kit.plate(
        "back",
        Ring::Rect([0.0; 2], [side, side], corner),
        &[],
        (-long, -long + 8.0),
        ALUMINIUM,
    )?;
    kit.plate(
        "flange",
        Ring::Rect([0.0; 2], [side, side], corner),
        &circles(&holes, hole),
        (-8.0, 0.0),
        ALUMINIUM,
    )?;
    kit.holes(&holes, 0.0);
    kit.round("pilot", (pilot.0, shaft.0), (0.0, pilot.1), ALUMINIUM)?;
    kit.round("shaft", (shaft.0, 0.0), (0.0, shaft.1), STEEL)?;
    kit.frame("shaft end", [0.0, 0.0, shaft.1], Point3::Z);
    let pins = "MOTOR A+, MOTOR A-, MOTOR B+, MOTOR B-";
    if side < 50.0 && side > 30.0 {
        kit.socket(
            "coils",
            [0.0, -side / 2.0 - 5.0],
            -long + 1.0,
            -Point3::Y,
            [16.0, 5.0, 6.0],
            WHITE,
            "JST-PH 4-pin male",
            pins,
        )?;
    } else {
        kit.lead(
            "coils",
            [0.0, -side / 2.0, -long + 4.0],
            -Point3::Y,
            "Wire end 4-pin",
            pins,
            300.0,
        );
    }
    Ok(())
}

/// A servo: its size, its case (long, wide, high to the top of the case),
/// how high its ears' underside is, the ears' length over all and
/// thickness, how far apart its screws are along and across (none across
/// for one a side) and how wide, how far the output is from the case's
/// middle, and the output's width and height.
pub struct Servo {
    /// Its size.
    pub size: &'static str,
    case: [f64; 3],
    ears: (f64, f64, f64),
    holes: (f64, f64, f64),
    output: (f64, f64, f64),
    stuff: Stuff,
}

#[allow(clippy::too_many_arguments)]
const fn servo(
    size: &'static str,
    case: [f64; 3],
    ears: (f64, f64, f64),
    holes: (f64, f64, f64),
    output: (f64, f64, f64),
    stuff: Stuff,
) -> Servo {
    Servo {
        size,
        case,
        ears,
        holes,
        output,
        stuff,
    }
}

/// Servos. Cases as their makers give them for the classes; where the
/// ears and the screws are is typical, and differs by a few tenths from
/// maker to maker.
pub const SERVOS: &[Servo] = &[
    servo(
        "3.7 g sub-micro",
        [20.0, 8.7, 20.2],
        (13.8, 27.6, 1.2),
        (23.8, 0.0, 1.6),
        (5.2, 4.0, 3.0),
        BLUE,
    ),
    servo(
        "9 g micro SG90",
        [22.7, 11.8, 22.7],
        (15.9, 32.2, 2.5),
        (27.7, 0.0, 2.0),
        (5.4, 4.8, 3.2),
        BLUE,
    ),
    servo(
        "9 g micro metal gear MG90S",
        [22.8, 12.2, 24.5],
        (18.5, 32.5, 2.5),
        (28.0, 0.0, 2.0),
        (5.4, 4.8, 3.2),
        BLACK,
    ),
    servo(
        "17 g mini",
        [29.0, 13.0, 27.0],
        (18.0, 40.0, 2.0),
        (34.5, 0.0, 3.0),
        (7.5, 5.9, 3.8),
        BLACK,
    ),
    servo(
        "Low profile",
        [40.8, 20.2, 25.5],
        (16.0, 54.0, 2.5),
        (49.5, 10.0, 4.4),
        (10.0, 5.9, 4.0),
        BLACK,
    ),
    servo(
        "Standard 40x20",
        [40.7, 19.7, 37.0],
        (26.6, 54.5, 2.5),
        (49.5, 10.0, 4.4),
        (10.0, 5.9, 4.0),
        BLACK,
    ),
    servo(
        "Large 1/5 scale",
        [66.0, 30.0, 57.0],
        (40.0, 83.0, 4.0),
        (75.0, 17.5, 5.5),
        (17.0, 14.7, 7.0),
        BLACK,
    ),
];

/// A servo standing on its case, the output up; its seat is under its
/// ears, where it is screwed on.
pub fn build_servo(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let s = SERVOS
        .iter()
        .find(|s| s.size == size)
        .with_context(|| format!("there is no servo {size:?}"))?;
    let [long, wide, high] = s.case;
    let (under, over, thick) = s.ears;
    let (along, across, hole) = s.holes;
    // (The output's axis is z, the ears' underside the xy plane: the
    // case reaches down through the hole it is screwed into.)
    let x = -s.output.0;
    let base = -under;
    kit.plate(
        "case",
        Ring::Rect([x, 0.0], [long, wide], 1.0),
        &[],
        (base, base + high),
        s.stuff,
    )?;
    let mut holes = Vec::new();
    for side in [-1.0, 1.0] {
        let mut here = Vec::new();
        for up in if across > 0.0 {
            vec![-1.0, 1.0]
        } else {
            vec![0.0]
        } {
            here.push([x + side * along / 2.0, up * across / 2.0]);
        }
        let ear = (over - long) / 2.0;
        kit.plate(
            "ear",
            Ring::Rect([x + side * (long + ear) / 2.0, 0.0], [ear, wide], 0.0),
            &circles(&here, hole),
            (0.0, thick),
            s.stuff,
        )?;
        holes.extend(here);
    }
    kit.holes(&holes, thick);
    let top = base + high;
    let (_, d, out) = s.output;
    kit.round("boss", (wide * 0.9, 0.0), (top, top + out * 0.5), s.stuff)?;
    kit.round(
        "output",
        (d, 0.0),
        (top + out * 0.5, top + out * 1.5),
        BRASS,
    )?;
    kit.frame("output", [0.0, 0.0, top + out * 1.5], Point3::Z);
    kit.lead(
        "servo",
        [x + long / 2.0, 0.0, base + 4.0],
        Point3::X,
        "Servo female",
        "GND, V+ 4.8-6V in, PWM",
        if long < 25.0 { 250.0 } else { 300.0 },
    );
    Ok(())
}

/// Speed controllers: the size, its board or case, whether its case is
/// one with a heat sink (a car's), and the battery's plug.
type Esc = (&'static str, [f64; 3], &'static str);

/// Speed controllers: typical outlines of their current.
pub const ESCS: &[Esc] = &[
    ("20 A drone", [24.0, 12.0, 4.5], "Solder pad"),
    ("30 A drone", [27.0, 14.0, 5.0], "Solder pad"),
    ("30 A plane with BEC", [45.0, 24.0, 9.0], "XT60"),
    ("60 A plane with BEC", [66.0, 32.0, 15.0], "XT60"),
    ("60 A car brushless", [46.0, 36.0, 26.0], "T-plug"),
    ("Brushed 20 A car", [35.0, 27.0, 12.0], "T-plug"),
    ("40 A underwater two-way", [32.0, 17.0, 7.0], "Wire end"),
    ("4-in-1 45 A 30.5x30.5", [44.0, 41.0, 6.0], "Solder pad"),
    ("4-in-1 35 A 20x20", [33.0, 31.0, 5.0], "Solder pad"),
];

/// A speed controller lying flat, the battery to the left and the motor
/// to the right.
pub fn build_esc(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let &(_, [x, y, z], plug) = ESCS
        .iter()
        .find(|e| e.0 == size)
        .with_context(|| format!("there is no speed controller {size:?}"))?;
    let power = "GND, VBAT 7-26V in";
    if size.starts_with("4-in-1") {
        // A board under a flight controller, with four motors' pads.
        let apart = if size.ends_with("20x20") { 20.0 } else { 30.5 };
        let h = apart / 2.0;
        let holes = [[-h, -h], [h, -h], [h, h], [-h, h]];
        kit.plate(
            "board",
            Ring::Rect([0.0; 2], [x, y], 3.0),
            &circles(&holes, if apart > 25.0 { 4.0 } else { 3.2 }),
            (0.0, 1.6),
            BLACK,
        )?;
        kit.holes(&holes, 1.6);
        kit.block(
            "transistors",
            [0.0, 0.0, 1.6],
            [apart * 0.62, apart * 0.62, z - 1.6],
            GREY,
        )?;
        for (k, (sx, sy)) in [(1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (-1.0, 1.0)]
            .into_iter()
            .enumerate()
        {
            kit.pads(
                &format!("motor {}", k + 1),
                [sx * (x / 2.0 - 1.6), sy * y * 0.16],
                1.6,
                (Point3::Y, 2.6),
                Point3::X * sx,
                "phase A, phase B, phase C",
            )?;
        }
        kit.pads(
            "battery",
            [0.0, -y / 2.0 + 1.7],
            1.6,
            (Point3::X, 6.0),
            -Point3::Y,
            power,
        )?;
        kit.socket(
            "signal",
            [0.0, y / 2.0],
            1.6,
            Point3::Y,
            [10.5, 4.3, 2.9],
            WHITE,
            "JST-SH 8-pin male",
            "VBAT 7-26V out, GND, CUR, TLM, M1, M2, M3, M4",
        )?;
        return Ok(());
    }
    let shell = if size.contains("car") {
        ANODISED
    } else {
        GREEN
    };
    let (left, right) = (-x / 2.0, x / 2.0);
    if plug == "Solder pad" {
        kit.block("board", [0.0, 0.0, 0.0], [x, y, 1.2], BLACK)?;
        kit.block(
            "transistors",
            [0.0, 0.0, 1.2],
            [x * 0.6, y * 0.85, z - 1.2],
            GREY,
        )?;
        kit.pads(
            "battery",
            [left + 1.5, 0.0],
            1.2,
            (Point3::Y, y * 0.45),
            -Point3::X,
            power,
        )?;
        kit.pads(
            "motor",
            [right - 1.5, 0.0],
            1.2,
            (Point3::Y, y * 0.3),
            Point3::X,
            "phase A, phase B, phase C",
        )?;
        kit.lead(
            "signal",
            [left, y / 2.0 - 1.0, 0.6],
            -Point3::X,
            "Wire end 2-pin",
            "GND, PWM",
            150.0,
        );
        return Ok(());
    }
    kit.plate(
        "case",
        Ring::Rect([0.0; 2], [x, y], 1.5),
        &[],
        (0.0, z),
        shell,
    )?;
    if size.contains("car") {
        // The fins of its heat sink.
        let fins: Vec<Ring> = (0..6)
            .map(|k| {
                Ring::Rect(
                    [(f64::from(k) - 2.5) * x * 0.14, 0.0],
                    [x * 0.05, y * 0.8],
                    0.0,
                )
            })
            .collect();
        kit.plate_on(
            "fins",
            frame(Point3::ZERO, Point3::Z, Point3::X),
            &fins,
            &[],
            (z, z + 5.0),
            ALUMINIUM,
        )?;
    }
    let battery = match plug {
        "Wire end" => "Wire end 2-pin".to_owned(),
        plug => format!("{plug} male"),
    };
    kit.lead(
        "battery",
        [left, -y / 4.0, z / 2.0],
        -Point3::X,
        &battery,
        power,
        100.0,
    );
    // (Sockets for the motor's plugs; bare wires under water.)
    let (motor, pins) = match size {
        s if s.starts_with("Brushed") => ("Bullet 4 mm 2-pin female", "MOTOR +, MOTOR -"),
        s if s.contains("underwater") => ("Wire end 3-pin", "phase A, phase B, phase C"),
        s if s.contains("car") => ("Bullet 4 mm 3-pin female", "phase A, phase B, phase C"),
        _ => ("Bullet 3.5 mm 3-pin female", "phase A, phase B, phase C"),
    };
    kit.lead("motor", [right, 0.0, z / 2.0], Point3::X, motor, pins, 60.0);
    // Its plug into the receiver, which it feeds.
    kit.lead(
        "receiver",
        [left, y / 4.0, z / 2.0],
        -Point3::X,
        "Servo female",
        if size.contains("underwater") {
            "GND, NC, PWM"
        } else {
            "GND, 5V out, PWM"
        },
        200.0,
    );
    Ok(())
}

/// Actuators of other kinds.
pub const ACTUATORS: &[&str] = &[
    "Solenoid 5 V push-pull",
    "Linear actuator 50 mm",
    "Linear actuator 100 mm",
    "Water pump 3-6 V",
    "Fan 30x30x10",
    "Fan 40x40x10",
    "Vibration motor 10 mm",
];

/// An actuator: the sizes common to these as they are sold.
pub fn build_actuator(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    match size {
        "Solenoid 5 V push-pull" => {
            kit.block("frame", [0.0; 3], [21.0, 11.0, 12.0], STEEL)?;
            kit.round_on(
                "plunger",
                frame(Point3::new(10.5, 0.0, 6.0), Point3::X, Point3::Y),
                (4.0, 0.0),
                (0.0, 8.0),
                STEEL,
            )?;
            kit.frame("plunger", [18.5, 0.0, 6.0], Point3::X);
            kit.lead(
                "coil",
                [-10.5, 0.0, 6.0],
                -Point3::X,
                "Wire end 2-pin",
                "VCC 5V in, GND",
                200.0,
            );
        }
        "Linear actuator 50 mm" | "Linear actuator 100 mm" => {
            let stroke = if size.contains("100") { 100.0 } else { 50.0 };
            let long = stroke + 62.0;
            let on = |x: f64| frame(Point3::new(x, 0.0, 9.0), Point3::X, Point3::Y);
            kit.plate_on(
                "body",
                on(0.0),
                &[Ring::Rect([0.0; 2], [15.0, 18.0], 1.5)],
                &[],
                (0.0, long),
                BLACK,
            )?;
            kit.round_on("rod", on(long), (8.0, 0.0), (0.0, 12.0), STEEL)?;
            for (name, x) in [("eye", long + 16.0), ("eye behind", -4.0)] {
                kit.plate_on(
                    name,
                    frame(Point3::new(x, 0.0, 9.0), Point3::Y, Point3::X),
                    &[Ring::Circle([0.0; 2], 4.0)],
                    &[Ring::Circle([0.0; 2], 2.0)],
                    (-4.0, 4.0),
                    STEEL,
                )?;
                kit.frame(name, [x, 0.0, 9.0], Point3::Y);
            }
            kit.lead(
                "motor",
                [0.0, 5.0, 3.0],
                -Point3::X,
                "Wire end 2-pin",
                "MOTOR +, MOTOR -",
                300.0,
            );
        }
        "Water pump 3-6 V" => {
            kit.round("body", (24.0, 0.0), (0.0, 33.0), WHITE)?;
            kit.round("inlet", (7.5, 5.0), (33.0, 39.0), WHITE)?;
            kit.round_on(
                "outlet",
                frame(Point3::new(12.0, 0.0, 27.0), Point3::X, Point3::Y),
                (7.5, 5.0),
                (0.0, 12.0),
                WHITE,
            )?;
            kit.frame("outlet", [24.0, 0.0, 27.0], Point3::X);
            kit.lead(
                "motor",
                [-12.0, 0.0, 4.0],
                -Point3::X,
                "Wire end 2-pin",
                "VCC 3-6V in, GND",
                200.0,
            );
        }
        "Fan 30x30x10" | "Fan 40x40x10" => {
            // (Screws 24 and 32 apart, as fans of these sizes have.)
            let (side, apart) = if size.contains("30") {
                (30.0, 24.0)
            } else {
                (40.0, 32.0)
            };
            let h: f64 = apart / 2.0;
            let holes = [[-h, -h], [h, -h], [h, h], [-h, h]];
            let mut rings = circles(&holes, 3.4);
            rings.push(Ring::Circle([0.0; 2], side / 2.0 - 1.0));
            kit.plate(
                "frame",
                Ring::Rect([0.0; 2], [side, side], 2.0),
                &rings,
                (0.0, 10.0),
                BLACK,
            )?;
            kit.holes(&holes, 10.0);
            kit.round("rotor", (side * 0.45, 0.0), (1.0, 9.5), GREY)?;
            kit.blades(
                7,
                (side * 0.215, side / 2.0 - 1.8),
                5.0,
                side,
                (&|_| side * 0.2, 0.12),
            )?;
            kit.lead(
                "power",
                [side / 2.0, -side / 2.0 + 5.0, 2.0],
                Point3::X,
                "JST-XH 2-pin female",
                "GND, VCC 5V in",
                200.0,
            );
        }
        "Vibration motor 10 mm" => {
            kit.round("can", (10.0, 0.0), (0.0, 2.7), STEEL)?;
            kit.lead(
                "motor",
                [5.0, 0.0, 1.0],
                Point3::X,
                "Wire end 2-pin",
                "MOTOR +, MOTOR -",
                20.0,
            );
        }
        _ => anyhow::bail!("there is no actuator {size:?}"),
    }
    Ok(())
}
