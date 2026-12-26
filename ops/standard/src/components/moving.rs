//! What a model runs, flies and swims on, and what joins it: propellers,
//! wheels, linkages, couplings and pulleys, a boat's shaft and rudder,
//! standoffs and shock absorbers.

use std::f64::consts::TAU;

use anyhow::Context;
use workpiece_core::Pose;
use workpiece_core::math::{Point3, from_angle};

use super::kit::{
    ALUMINIUM, ANODISED, BLACK, BLUE, BRASS, CARBON, GREY, Kit, ORANGE, RED, RUBBER, Ring, STEEL,
    Stuff, WHITE, YELLOW, frame,
};

/// An inch.
const INCH: f64 = 25.4;

/// A propeller: its size, its diameter and pitch in inches, its blades,
/// its bore, its hub (how wide, how high) and whether it is one for
/// water.
pub struct Propeller {
    /// Its size: diameter x pitch, x blades where there are more than
    /// two.
    pub size: &'static str,
    across: f64,
    pitch: f64,
    blades: usize,
    bore: f64,
    hub: (f64, f64),
    stuff: Stuff,
    /// Whether it turns to the right (clockwise, seen from above): the
    /// mirror image of one that turns to the left, as most do.
    right: bool,
}

impl Propeller {
    /// The one of the size `size` that turns the other way.
    const fn right(self, size: &'static str) -> Propeller {
        Propeller {
            size,
            right: true,
            ..self
        }
    }
}

const fn propeller(
    size: &'static str,
    (across, pitch): (f64, f64),
    blades: usize,
    bore: f64,
    hub: (f64, f64),
    stuff: Stuff,
) -> Propeller {
    Propeller {
        size,
        across,
        pitch,
        blades,
        bore,
        hub,
        stuff,
        right: false,
    }
}

/// Propellers in air: diameter and pitch are what they are named by, and
/// an R says one that turns to the right, for the motors that do; the
/// bores are those of the shafts they go on (5 mm on a drone's motor);
/// blades and hubs are typical shapes, not any maker's.
pub const PROPELLERS: &[Propeller] = &[
    propeller("31 mm toy x2", (1.22, 0.8), 2, 1.0, (4.0, 4.0), RED),
    propeller("65 mm toy x2", (2.56, 1.2), 2, 1.0, (5.0, 5.0), RED),
    propeller("3x3x3", (3.0, 3.0), 3, 5.0, (10.0, 5.5), ORANGE),
    propeller("3x3x3", (3.0, 3.0), 3, 5.0, (10.0, 5.5), ORANGE).right("3x3x3 R"),
    propeller("5x4.3x2", (5.0, 4.3), 2, 5.0, (12.0, 6.0), GREY),
    propeller("5x4.3x2", (5.0, 4.3), 2, 5.0, (12.0, 6.0), GREY).right("5x4.3x2 R"),
    propeller("5x4.3x3", (5.1, 4.3), 3, 5.0, (13.0, 6.5), BLUE),
    propeller("5x4.3x3", (5.1, 4.3), 3, 5.0, (13.0, 6.5), BLUE).right("5x4.3x3 R"),
    propeller("6x4.5x2", (6.0, 4.5), 2, 5.0, (12.0, 6.5), BLACK),
    propeller("6x4.5x2", (6.0, 4.5), 2, 5.0, (12.0, 6.5), BLACK).right("6x4.5x2 R"),
    propeller("7x4x2", (7.0, 4.0), 2, 5.0, (13.0, 7.0), BLACK),
    propeller("7x4x2", (7.0, 4.0), 2, 5.0, (13.0, 7.0), BLACK).right("7x4x2 R"),
    propeller("8x4.5x2", (8.0, 4.5), 2, 6.0, (14.0, 8.0), BLACK),
    propeller("8x4.5x2", (8.0, 4.5), 2, 6.0, (14.0, 8.0), BLACK).right("8x4.5x2 R"),
    propeller("9x6x2", (9.0, 6.0), 2, 6.0, (16.0, 9.0), BLACK),
    propeller("9x6x2", (9.0, 6.0), 2, 6.0, (16.0, 9.0), BLACK).right("9x6x2 R"),
    propeller("10x4.5x2", (10.0, 4.5), 2, 6.0, (16.0, 9.0), BLACK),
    propeller("10x4.5x2", (10.0, 4.5), 2, 6.0, (16.0, 9.0), BLACK).right("10x4.5x2 R"),
    propeller("11x5.5x2", (11.0, 5.5), 2, 6.0, (17.0, 10.0), BLACK),
    propeller("11x5.5x2", (11.0, 5.5), 2, 6.0, (17.0, 10.0), BLACK).right("11x5.5x2 R"),
    propeller("13x6.5x2", (13.0, 6.5), 2, 8.0, (20.0, 11.0), BLACK),
    propeller("13x6.5x2", (13.0, 6.5), 2, 8.0, (20.0, 11.0), BLACK).right("13x6.5x2 R"),
    propeller("15x5.5x2 carbon", (15.0, 5.5), 2, 4.0, (22.0, 6.0), CARBON),
];

/// Propellers for boats, by their diameter in millimetres.
pub const SCREWS: &[Propeller] = &[
    propeller(
        "30 mm x3",
        (30.0 / INCH, 28.0 / INCH),
        3,
        4.0,
        (7.0, 9.0),
        BRASS,
    ),
    propeller(
        "40 mm x3",
        (40.0 / INCH, 38.0 / INCH),
        3,
        4.0,
        (9.0, 12.0),
        BRASS,
    ),
    propeller(
        "50 mm x4",
        (50.0 / INCH, 46.0 / INCH),
        4,
        5.0,
        (11.0, 14.0),
        BRASS,
    ),
    propeller(
        "70 mm x4",
        (70.0 / INCH, 60.0 / INCH),
        4,
        6.0,
        (14.0, 18.0),
        BRASS,
    ),
];

/// A propeller lying on its hub, blowing down.
pub fn build_propeller(kit: &mut Kit, table: &[Propeller], size: &str) -> anyhow::Result<()> {
    let p = table
        .iter()
        .find(|p| p.size == size)
        .with_context(|| format!("there is no propeller {size:?}"))?;
    let (r, (hub, high)) = (p.across * INCH / 2.0, p.hub);
    kit.round("propeller", (hub, p.bore), (0.0, high), p.stuff)?;
    let water = p.stuff == BRASS;
    let wide = move |share: f64| {
        if water {
            // Broad ears, widest past the middle.
            r * (0.5 + 1.5 * share * (1.0 - share) * 1.6) * (1.0 - 0.55 * share * share)
        } else {
            r * 0.24 * (0.75 + 1.3 * share - 1.75 * share * share)
        }
    };
    // (Rooted in the hub: where its wall is thickest across a blade; and
    // no broader there than the hub.)
    let root = move |share: f64| {
        let grown = 1.0 - (1.0 - share).powi(8);
        let least = (hub * 0.55).min(high);
        wide(share) * grown + least * (1.0 - grown)
    };
    kit.blades(
        p.blades,
        ((p.bore / 2.0 + hub / 2.0) / 2.0, r),
        high * 0.5,
        p.pitch * INCH,
        (&root, if water { 0.08 } else { 0.11 }),
    )?;
    if p.right {
        kit.mirror_last()?;
    }
    kit.frame("shaft", [0.0, 0.0, 0.0], Point3::Z);
    kit.frame("top", [0.0, 0.0, high], Point3::Z);
    Ok(())
}

/// A wheel: its size, how wide across and along its axle, how much of
/// its radius is tyre, what its hub takes, and its rim's stuff.
pub struct Wheel {
    /// Its size.
    pub size: &'static str,
    across: f64,
    wide: f64,
    tyre: f64,
    hub: Hub,
    stuff: Stuff,
}

/// What a wheel's hub goes on.
#[derive(Clone, Copy)]
enum Hub {
    /// A round shaft.
    Round(f64),
    /// A shaft with two flats: how wide, how wide between the flats.
    Flats(f64, f64),
    /// A 12 mm hexagon on a 5 mm axle, as 1/10 cars have.
    Hexagon,
}

const fn wheel(
    size: &'static str,
    (across, wide): (f64, f64),
    tyre: f64,
    hub: Hub,
    stuff: Stuff,
) -> Wheel {
    Wheel {
        size,
        across,
        wide,
        tyre,
        hub,
        stuff,
    }
}

/// Wheels: of cars, planes and robots, as these are commonly sold.
pub const WHEELS: &[Wheel] = &[
    wheel(
        "34 mm robot, 3 mm D shaft",
        (34.0, 7.0),
        0.18,
        Hub::Round(3.0),
        WHITE,
    ),
    wheel(
        "43 mm robot, 3 mm D shaft",
        (43.0, 19.0),
        0.2,
        Hub::Round(3.0),
        WHITE,
    ),
    wheel(
        "65 mm robot, TT gear motor",
        (65.0, 26.0),
        0.16,
        Hub::Flats(5.4, 3.7),
        YELLOW,
    ),
    wheel(
        "65 mm car 1/10 touring, 12 mm hex",
        (65.0, 26.0),
        0.2,
        Hub::Hexagon,
        WHITE,
    ),
    wheel(
        "88 mm car 1/10 buggy, 12 mm hex",
        (88.0, 40.0),
        0.32,
        Hub::Hexagon,
        WHITE,
    ),
    wheel(
        "110 mm car 1/10 short course, 12 mm hex",
        (110.0, 44.0),
        0.28,
        Hub::Hexagon,
        BLACK,
    ),
    wheel(
        "130 mm crawler, 12 mm hex",
        (130.0, 58.0),
        0.4,
        Hub::Hexagon,
        GREY,
    ),
    wheel(
        "30 mm plane tail wheel",
        (30.0, 10.0),
        0.3,
        Hub::Round(2.0),
        WHITE,
    ),
    wheel(
        "51 mm plane foam wheel",
        (51.0, 18.0),
        0.45,
        Hub::Round(3.0),
        WHITE,
    ),
    wheel(
        "70 mm plane foam wheel",
        (70.0, 24.0),
        0.45,
        Hub::Round(4.0),
        WHITE,
    ),
];

/// Wheels that swivel or go every way.
pub const CASTERS: &[&str] = &["Ball caster 16 mm", "Omni wheel 58 mm"];

/// A wheel about z, its inner side on the xy plane.
pub fn build_wheel(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    if CASTERS.contains(&size) {
        return build_caster(kit, size);
    }
    let w = WHEELS
        .iter()
        .find(|w| w.size == size)
        .with_context(|| format!("there is no wheel {size:?}"))?;
    let (r, wide) = (w.across / 2.0, w.wide);
    let rim = r * (1.0 - w.tyre);
    // The web in the middle, with its hub and round windows; the rim
    // about it; the tyre about that.
    let (bore, hub) = match w.hub {
        Hub::Round(d) => (Ring::Circle([0.0; 2], d / 2.0), d * 1.5 + 2.0),
        Hub::Flats(d, flats) => (Ring::Rect([0.0; 2], [d, flats], 0.0), d + 2.5),
        Hub::Hexagon => (Ring::Circle([0.0; 2], 2.5), 9.0),
    };
    let wall = (rim * 0.09).max(1.2);
    let inside = rim - wall;
    let mut holes = vec![bore.clone()];
    let window = (inside - hub) * 0.36;
    if window > 1.5 {
        let on = (inside + hub) / 2.0;
        for k in 0..5 {
            let at = from_angle(TAU * f64::from(k) / 5.0) * on;
            holes.push(Ring::Circle(at.to_array(), window));
        }
    }
    let web = (wide * 0.42, wide * 0.58);
    kit.plate("web", Ring::Circle([0.0; 2], inside), &holes, web, w.stuff)?;
    kit.round(
        "rim",
        (2.0 * rim, 2.0 * inside),
        (wide * 0.04, wide * 0.96),
        w.stuff,
    )?;
    let hub_from = match w.hub {
        Hub::Hexagon => {
            // Its hexagon, 12 across, 5 deep in the hub from inside.
            let hexagon = Ring::Polygon(
                (0..6)
                    .map(|k| {
                        (from_angle(TAU * f64::from(k) / 6.0) * 6.0 / libm::cos(TAU / 12.0))
                            .to_array()
                    })
                    .collect(),
            );
            kit.plate(
                "hub",
                Ring::Circle([0.0; 2], hub),
                &[hexagon],
                (web.0 - 5.0, web.0),
                w.stuff,
            )?;
            web.0
        }
        _ => {
            kit.plate(
                "hub",
                Ring::Circle([0.0; 2], hub),
                &[bore],
                (0.0, web.0),
                w.stuff,
            )?;
            0.0
        }
    };
    let soft = (wide * 0.12).min((r - rim) * 0.6);
    kit.turn_on(
        "tyre",
        Pose::IDENTITY,
        &[
            [rim, 0.0],
            [r - soft, 0.0],
            [r, soft],
            [r, wide - soft],
            [r - soft, wide],
            [rim, wide],
        ],
        RUBBER,
    )?;
    kit.frame("axle", [0.0, 0.0, hub_from], -Point3::Z);
    kit.frame("axle outside", [0.0, 0.0, web.1], Point3::Z);
    Ok(())
}

fn build_caster(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    if size.starts_with("Omni") {
        kit.round("side", (48.0, 6.0), (0.0, 25.0), GREY)?;
        for k in 0..10 {
            let a = TAU * f64::from(k) / 10.0;
            let out = from_angle(a).extend(0.0);
            let across = Point3::Z.cross(out);
            let up = if k % 2 == 0 { 6.5 } else { 18.5 };
            let at = out * 24.0 + Point3::Z * up;
            // (Barrels on the rim, turning about its tangent.)
            kit.turn_on(
                "roller",
                frame(at + out * 0.1, across, out),
                &[[0.0, -6.5], [3.0, -6.5], [4.9, 0.0], [3.0, 6.5], [0.0, 6.5]],
                RUBBER,
            )?;
        }
        kit.frame("axle", [0.0; 3], -Point3::Z);
        return Ok(());
    }
    // The ball in its cup, screwed on by two ears 38 apart; its seat on
    // top.
    let holes = [[-19.0, 0.0], [19.0, 0.0]];
    kit.plate(
        "ears",
        Ring::Arm(holes[0], 5.0, holes[1], 5.0),
        &holes.map(|h| Ring::Circle(h, 1.6)),
        (-2.0, 0.0),
        BLACK,
    )?;
    kit.holes(&holes, 0.0);
    let p = workpiece_core::math::Point2::new;
    kit.round("cup", (22.0, 17.0), (-12.0, -2.0), BLACK)?;
    kit.turn_arcs(
        "ball",
        Pose::IDENTITY,
        &[
            (p(0.0, -19.0), Some((p(0.0, -11.0), true))),
            (p(0.0, -3.0), None),
        ],
        STEEL,
    )?;
    kit.frame("ground", [0.0, 0.0, -19.0], -Point3::Z);
    Ok(())
}

/// Linkages: from a servo's horn to what it moves.
pub const LINKAGES: &[&str] = &[
    "Servo horn micro one arm",
    "Servo horn micro two arms",
    "Servo horn 25T one arm",
    "Servo horn 25T disc",
    "Clevis M2",
    "Ball link M3",
    "Control horn nylon",
    "Pushrod 2 mm x 100",
    "Pushrod 2 mm x 200",
    "Turnbuckle M3 x 50",
    "Shaft collar 5 mm",
];

/// One of the [`LINKAGES`], of typical size; a horn's spline is drawn
/// round, at its outside diameter (4.8 for 21 teeth, 5.9 for 25).
pub fn build_linkage(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let along = |x: f64, z: f64| frame(Point3::new(x, 0.0, z), Point3::X, Point3::Y);
    match size {
        "Servo horn micro one arm" | "Servo horn micro two arms" | "Servo horn 25T one arm" => {
            let micro = size.contains("micro");
            let (spline, hub, reach, first, step, small) = if micro {
                (4.8, 3.5, 14.0, 6.0, 2.0, 1.0)
            } else {
                (5.9, 5.5, 24.0, 12.0, 4.0, 3.0)
            };
            let stuff = if micro { WHITE } else { ANODISED };
            let high = if micro { 1.6 } else { 3.0 };
            let mut holes = Vec::new();
            for side in if size.contains("two") {
                vec![1.0, -1.0]
            } else {
                vec![1.0]
            } {
                let mut x = first;
                while x <= reach + 1e-9 {
                    holes.push([side * x, 0.0]);
                    x += step;
                }
            }
            let mut rings: Vec<Ring> = holes
                .iter()
                .map(|h| Ring::Circle(*h, small / 2.0))
                .collect();
            rings.push(Ring::Circle([0.0; 2], if micro { 1.0 } else { 1.5 }));
            let tip = small / 2.0 + if micro { 1.0 } else { 2.0 };
            let arm = if size.contains("two") {
                Ring::Arm([-reach, 0.0], tip, [reach, 0.0], tip)
            } else {
                Ring::Arm([0.0; 2], hub, [reach, 0.0], tip)
            };
            // (Its socket below, on the spline; the arm above.)
            let deep = if micro { 2.4 } else { 4.0 };
            kit.plate("arm", arm, &rings, (deep, deep + high), stuff)?;
            kit.round("socket", (2.0 * hub, spline), (0.0, deep), stuff)?;
            kit.holes(&holes, deep + high);
        }
        "Servo horn 25T disc" => {
            let holes: Vec<[f64; 2]> = (0..4)
                .map(|k| (from_angle(TAU * f64::from(k) / 4.0) * 7.0).to_array())
                .collect();
            let mut rings: Vec<Ring> = holes.iter().map(|h| Ring::Circle(*h, 1.5)).collect();
            rings.push(Ring::Circle([0.0; 2], 1.5));
            kit.plate(
                "disc",
                Ring::Circle([0.0; 2], 10.0),
                &rings,
                (4.0, 6.5),
                ANODISED,
            )?;
            kit.round("socket", (9.0, 5.9), (0.0, 4.0), ANODISED)?;
            kit.holes(&holes, 6.5);
        }
        "Clevis M2" => {
            kit.round_on("shank", along(0.0, 0.0), (4.0, 1.6), (0.0, 9.0), STEEL)?;
            kit.block("bridge", [10.0, 0.0, -2.5], [2.0, 5.0, 5.0], STEEL)?;
            for z in [-2.5, 1.5] {
                kit.plate(
                    "leaf",
                    Ring::Rect([16.5, 0.0], [11.0, 5.0], 1.0),
                    &[Ring::Circle([19.0, 0.0], 0.8)],
                    (z, z + 1.0),
                    STEEL,
                )?;
            }
            kit.plate(
                "pin",
                Ring::Circle([19.0, 0.0], 0.79),
                &[],
                (-3.0, 3.0),
                STEEL,
            )?;
            kit.frame("pin", [19.0, 0.0, 0.0], Point3::Z);
            kit.frame("rod", [0.0; 3], -Point3::X);
        }
        "Ball link M3" => {
            let p = workpiece_core::math::Point2::new;
            kit.round_on("shank", along(6.0, 0.0), (5.5, 2.6), (0.0, 14.0), BLACK)?;
            kit.plate(
                "eye",
                Ring::Circle([0.0; 2], 4.6),
                &[Ring::Circle([0.0; 2], 2.95)],
                (-2.0, 2.0),
                BLACK,
            )?;
            kit.block("neck", [5.2, 0.0, -2.0], [1.6, 4.0, 4.0], BLACK)?;
            // (The ball, 5.8, bored 3.)
            let (r, bore) = (2.9_f64, 1.5_f64);
            let h = (r * r - bore * bore).sqrt();
            kit.turn_arcs(
                "ball",
                Pose::IDENTITY,
                &[(p(bore, -h), Some((p(0.0, 0.0), true))), (p(bore, h), None)],
                STEEL,
            )?;
            kit.frame("ball", [0.0, 0.0, 0.0], Point3::Z);
            kit.frame("rod", [20.0, 0.0, 0.0], Point3::X);
        }
        "Control horn nylon" => {
            let holes = [[-6.0, -4.0], [6.0, -4.0], [0.0, 5.0]];
            kit.plate(
                "foot",
                Ring::Rect([0.0; 2], [18.0, 14.0], 2.0),
                &holes.map(|h| Ring::Circle(h, 1.0)),
                (0.0, 1.5),
                WHITE,
            )?;
            kit.holes(&holes, 1.5);
            let arm = [6.0, 9.0, 12.0, 15.0];
            kit.plate_on(
                "arm",
                frame(Point3::new(0.0, 0.0, 1.5), Point3::X, Point3::Y),
                &[Ring::Polygon(vec![
                    [-6.0, 0.0],
                    [2.0, 0.0],
                    [2.5, 17.0],
                    [-1.0, 17.0],
                ])],
                &arm.map(|z| Ring::Circle([0.75, z], 0.8)),
                (-0.8, 0.8),
                WHITE,
            )?;
            for (k, z) in arm.into_iter().enumerate() {
                kit.frame(
                    &format!("pushrod/{}", k + 1),
                    [0.0, 0.75, 1.5 + z],
                    Point3::X,
                );
            }
        }
        "Pushrod 2 mm x 100" | "Pushrod 2 mm x 200" => {
            let long = if size.ends_with("100") { 100.0 } else { 200.0 };
            kit.round_on("rod", along(0.0, 0.0), (2.0, 0.0), (0.0, long), STEEL)?;
            kit.frame("start", [0.0; 3], -Point3::X);
            kit.frame("end", [long, 0.0, 0.0], Point3::X);
        }
        "Turnbuckle M3 x 50" => {
            kit.round_on("rod", along(0.0, 0.0), (3.0, 0.0), (0.0, 20.0), STEEL)?;
            let hexagon = (0..6)
                .map(|k| {
                    (from_angle(TAU * f64::from(k) / 6.0) * 2.0 / libm::cos(TAU / 12.0)).to_array()
                })
                .collect();
            kit.plate_on(
                "hexagon",
                along(20.0, 0.0),
                &[Ring::Polygon(hexagon)],
                &[],
                (0.0, 10.0),
                STEEL,
            )?;
            kit.round_on(
                "other rod",
                along(30.0, 0.0),
                (3.0, 0.0),
                (0.0, 20.0),
                STEEL,
            )?;
            kit.frame("start", [0.0; 3], -Point3::X);
            kit.frame("end", [50.0, 0.0, 0.0], Point3::X);
        }
        "Shaft collar 5 mm" => {
            kit.round("collar", (10.0, 5.0), (0.0, 6.0), STEEL)?;
            kit.frame("shaft", [0.0, 0.0, 6.0], Point3::Z);
        }
        _ => anyhow::bail!("there is no linkage {size:?}"),
    }
    Ok(())
}

/// What passes a turn on.
pub const DRIVETRAIN: &[&str] = &[
    "Rigid coupling 5-5 mm",
    "Flexible coupling 5-8 mm",
    "Hub 5 mm with flange",
    "GT2 pulley 16T 5 mm bore",
    "GT2 pulley 20T 5 mm bore",
    "GT2 idler 20T 5 mm bore",
    "Pinion module 0.5 12T 2 mm bore",
    "Pinion 48 DP 20T 3.175 mm bore",
    "Spur module 0.5 60T 5 mm bore",
    "Wheel hex 12 mm, 5 mm axle",
];

/// One of the [`DRIVETRAIN`]: teeth are drawn as they are counted, their
/// flanks straight.
pub fn build_drivetrain(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    // A gear's outline: `teeth` of module `m`.
    let gear = |teeth: usize, m: f64| {
        let (root, tip) = (
            m * (teeth as f64 - 2.5) / 2.0,
            m * (teeth as f64 + 2.0) / 2.0,
        );
        let mut corners = Vec::new();
        for k in 0..teeth {
            for (share, r) in [(-0.34, root), (-0.13, tip), (0.13, tip), (0.34, root)] {
                corners.push((from_angle(TAU * (k as f64 + share) / teeth as f64) * r).to_array());
            }
        }
        Ring::Polygon(corners)
    };
    let bore = |d: f64| [Ring::Circle([0.0; 2], d / 2.0)];
    match size {
        "Rigid coupling 5-5 mm" => {
            kit.round("coupling", (14.0, 5.0), (0.0, 25.0), ALUMINIUM)?;
            kit.frame("other end", [0.0, 0.0, 25.0], Point3::Z);
        }
        "Flexible coupling 5-8 mm" => {
            kit.round("half", (19.0, 5.0), (0.0, 11.0), ALUMINIUM)?;
            kit.round("spring", (18.0, 8.0), (11.0, 14.0), GREY)?;
            kit.round("other half", (19.0, 8.0), (14.0, 25.0), ALUMINIUM)?;
            kit.frame("other end", [0.0, 0.0, 25.0], Point3::Z);
        }
        "Hub 5 mm with flange" => {
            let holes: Vec<[f64; 2]> = (0..4)
                .map(|k| (from_angle(TAU * (f64::from(k) + 0.5) / 4.0) * 8.0).to_array())
                .collect();
            let mut rings: Vec<Ring> = holes.iter().map(|h| Ring::Circle(*h, 1.5)).collect();
            rings.extend(bore(5.0));
            kit.plate(
                "flange",
                Ring::Circle([0.0; 2], 11.0),
                &rings,
                (0.0, 2.0),
                ALUMINIUM,
            )?;
            kit.round("neck", (10.0, 5.0), (2.0, 12.0), ALUMINIUM)?;
            kit.holes(&holes, 0.0);
        }
        "GT2 pulley 16T 5 mm bore" | "GT2 pulley 20T 5 mm bore" | "GT2 idler 20T 5 mm bore" => {
            // (The belt's pitch 2: its pitch circle teeth × 2 / π, the
            // pulley's outside 0.508 less.)
            let teeth: usize = if size.contains("16T") { 16 } else { 20 };
            let outside = teeth as f64 * 2.0 / std::f64::consts::PI - 0.508;
            let mut corners = Vec::new();
            for k in 0..teeth {
                for (share, r) in [
                    (-0.3, outside / 2.0),
                    (0.12, outside / 2.0),
                    (0.24, outside / 2.0 - 0.75),
                    (0.56, outside / 2.0 - 0.75),
                ] {
                    corners
                        .push((from_angle(TAU * (k as f64 + share) / teeth as f64) * r).to_array());
                }
            }
            let idler = size.contains("idler");
            let flange = outside + 4.0;
            let foot = if idler { 1.0 } else { 7.0 };
            kit.round("foot", (flange, 5.0), (0.0, foot), ALUMINIUM)?;
            kit.plate(
                "teeth",
                Ring::Polygon(corners),
                &bore(5.0),
                (foot, foot + 7.0),
                ALUMINIUM,
            )?;
            kit.round("flange", (flange, 5.0), (foot + 7.0, foot + 8.0), ALUMINIUM)?;
            kit.frame("belt", [0.0, 0.0, foot + 3.5], Point3::Z);
        }
        "Pinion module 0.5 12T 2 mm bore" => {
            kit.plate("pinion", gear(12, 0.5), &bore(2.0), (0.0, 6.0), BRASS)?;
        }
        "Pinion 48 DP 20T 3.175 mm bore" => {
            kit.plate(
                "pinion",
                gear(20, INCH / 48.0),
                &bore(3.175),
                (0.0, 6.0),
                STEEL,
            )?;
            kit.round("neck", (8.0, 3.175), (6.0, 12.0), STEEL)?;
        }
        "Spur module 0.5 60T 5 mm bore" => {
            kit.plate("gear", gear(60, 0.5), &bore(5.0), (0.0, 5.0), WHITE)?;
            kit.round("neck", (12.0, 5.0), (5.0, 10.0), WHITE)?;
        }
        "Wheel hex 12 mm, 5 mm axle" => {
            let hexagon = (0..6)
                .map(|k| {
                    (from_angle(TAU * f64::from(k) / 6.0) * 6.0 / libm::cos(TAU / 12.0)).to_array()
                })
                .collect();
            kit.plate(
                "hex",
                Ring::Polygon(hexagon),
                &bore(5.0),
                (0.0, 5.0),
                ALUMINIUM,
            )?;
        }
        _ => anyhow::bail!("there is no {size:?} for a drivetrain"),
    }
    kit.frame("shaft", [0.0; 3], -Point3::Z);
    Ok(())
}

/// Parts of ships and submarines.
pub const MARINE: &[&str] = &[
    "Stern tube 4 mm x 150",
    "Rudder 40x50",
    "Underwater thruster 76 mm",
    "Cable penetrator M10",
    "Pressure hull tube 89x500",
    "End cap for 89 mm tube",
];

/// One of the [`MARINE`] parts; sizes typical, the tube a common 3 inch
/// acrylic one.
pub fn build_marine(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let along = |x: f64| frame(Point3::new(x, 0.0, 0.0), Point3::X, Point3::Y);
    match size {
        "Stern tube 4 mm x 150" => {
            kit.round_on("tube", along(0.0), (8.0, 5.0), (0.0, 150.0), BRASS)?;
            for (name, x) in [("bush", 0.0), ("other bush", 142.0)] {
                kit.round_on(name, along(x), (4.99, 4.01), (0.0, 8.0), BRASS)?;
            }
            kit.round_on("shaft", along(0.0), (4.0, 0.0), (-20.0, 175.0), STEEL)?;
            kit.frame("propeller", [-20.0, 0.0, 0.0], -Point3::X);
            kit.frame("coupling", [175.0, 0.0, 0.0], Point3::X);
        }
        "Rudder 40x50" => {
            kit.plate(
                "blade",
                Ring::Arm([0.0; 2], 3.0, [-28.0, 0.0], 0.8),
                &[],
                (-60.0, -10.0),
                BRASS,
            )?;
            kit.round("stock", (4.0, 0.0), (-10.0, 40.0), STEEL)?;
            kit.round("tube", (7.0, 4.1), (-8.0, 25.0), BRASS)?;
            kit.plate(
                "tiller",
                Ring::Arm([0.0; 2], 5.0, [0.0, 18.0], 3.0),
                &[Ring::Circle([0.0; 2], 2.0), Ring::Circle([0.0, 18.0], 1.0)],
                (28.0, 31.0),
                BLACK,
            )?;
            kit.frame("tiller", [0.0, 18.0, 31.0], Point3::Z);
        }
        "Underwater thruster 76 mm" => {
            // A motor in a nozzle, held by a foot with four holes; its
            // seat on the foot's top.
            let holes = [[-10.0, -10.0], [10.0, -10.0], [10.0, 10.0], [-10.0, 10.0]];
            kit.plate(
                "foot",
                Ring::Rect([0.0; 2], [32.0, 28.0], 3.0),
                &holes.map(|h| Ring::Circle(h, 1.6)),
                (-6.0, 0.0),
                BLACK,
            )?;
            kit.holes(&holes, 0.0);
            let on = frame(Point3::new(-20.0, 0.0, -44.0), Point3::X, Point3::Y);
            kit.turn_on(
                "nozzle",
                on,
                &[
                    [34.5, 0.0],
                    [38.0, 2.0],
                    [38.0, 34.0],
                    [36.0, 40.0],
                    [34.5, 40.0],
                ],
                BLUE,
            )?;
            kit.round_on("hub", on, (28.0, 6.0), (14.0, 26.0), BLACK)?;
            let hub = kit.bodies.len() - 1;
            anyhow::ensure!(hub > 0, "a hub");
            // (Blades about the hub's own axis: made flat, then turned.)
            let mut screw = Kit::new("screw");
            screw.round("hub", (28.0, 6.0), (14.0, 26.0), BLACK)?;
            screw.blades(4, (12.0, 33.5), 20.0, 50.0, (&|s| 11.0 + 6.0 * s, 0.1))?;
            let (solid, _, _) = screw.bodies.remove(0);
            kit.bodies[hub].0 = solid.moved(&|p| on.transform_point(p))?;
            kit.round_on("motor", on, (28.0, 0.0), (27.0, 62.0), ANODISED)?;
            for k in 0..3 {
                // Struts from the motor to the nozzle's rear.
                let a = TAU * (f64::from(k) + 0.25) / 3.0;
                let out = from_angle(a);
                let way = on.transform_vector(out.extend(0.0));
                let foot = on.transform_point((out * 13.8).extend(33.0));
                kit.round_on(
                    "strut",
                    frame(foot, way, Point3::X),
                    (4.0, 0.0),
                    (0.0, 21.0),
                    BLACK,
                )?;
            }
            kit.lead(
                "phases",
                [42.0, 0.0, -44.0],
                Point3::X,
                "Wire end 3-pin",
                "phase A, phase B, phase C",
                1000.0,
            );
        }
        "Cable penetrator M10" => {
            kit.round("head", (18.0, 6.5), (0.0, 8.0), RED)?;
            kit.round("thread", (10.0, 6.5), (-16.0, 0.0), RED)?;
            kit.plate(
                "nut",
                Ring::Polygon(
                    (0..6)
                        .map(|k| (from_angle(TAU * f64::from(k) / 6.0) * 9.2).to_array())
                        .collect(),
                ),
                &[Ring::Circle([0.0; 2], 5.0)],
                (-14.0, -9.0),
                RED,
            )?;
        }
        "Pressure hull tube 89x500" => {
            kit.round_on(
                "tube",
                along(0.0),
                (88.9, 76.2),
                (0.0, 500.0),
                super::kit::CLEAR,
            )?;
            kit.frame("start", [0.0; 3], -Point3::X);
            kit.frame("end", [500.0, 0.0, 0.0], Point3::X);
        }
        "End cap for 89 mm tube" => {
            let holes: Vec<[f64; 2]> = (0..4)
                .map(|k| (from_angle(TAU * f64::from(k) / 4.0) * 24.0).to_array())
                .collect();
            let rings: Vec<Ring> = holes.iter().map(|h| Ring::Circle(*h, 5.1)).collect();
            kit.plate(
                "cap",
                Ring::Circle([0.0; 2], 48.0),
                &rings,
                (0.0, 6.0),
                ALUMINIUM,
            )?;
            kit.holes(&holes, 6.0);
            kit.turn_on(
                "flange",
                Pose::IDENTITY,
                &[
                    [34.0, -20.0],
                    [38.0, -20.0],
                    [38.0, -16.0],
                    [36.0, -16.0],
                    [36.0, -13.0],
                    [38.0, -13.0],
                    [38.0, -8.0],
                    [36.0, -8.0],
                    [36.0, -5.0],
                    [38.0, -5.0],
                    [38.0, 0.0],
                    [34.0, 0.0],
                ],
                ALUMINIUM,
            )?;
            kit.frame("tube", [0.0; 3], -Point3::Z);
        }
        _ => anyhow::bail!("there is no {size:?} for a boat"),
    }
    Ok(())
}

/// Standoffs, dampers, shock absorbers, tubes and mounts.
pub const FITTINGS: &[&str] = &[
    "Standoff M3 x 5 hexagon",
    "Standoff M3 x 10 hexagon",
    "Standoff M3 x 20 hexagon",
    "Standoff M3 x 25 hexagon",
    "Standoff M3 x 30 hexagon",
    "Standoff M2.5 x 11 brass",
    "Vibration damper M3",
    "Shock absorber 60 mm",
    "Shock absorber 90 mm",
    "Carbon tube 10x8 x 200",
    "Carbon tube 16x14 x 300",
    "Servo bracket micro",
    "Motor bracket NEMA 17",
    "Motor bracket 25 mm",
];

/// One of the [`FITTINGS`], as these are commonly sold.
pub fn build_fitting(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let hexagon = |flats: f64| {
        Ring::Polygon(
            (0..6)
                .map(|k| {
                    (from_angle(TAU * f64::from(k) / 6.0) * flats / 2.0 / libm::cos(TAU / 12.0))
                        .to_array()
                })
                .collect(),
        )
    };
    let along = frame(Point3::ZERO, Point3::X, Point3::Y);
    match size {
        s if s.starts_with("Standoff") => {
            let (flats, bore, long, stuff) = match s {
                "Standoff M3 x 5 hexagon" => (5.5, 3.0, 5.0, ALUMINIUM),
                "Standoff M3 x 10 hexagon" => (5.5, 3.0, 10.0, ALUMINIUM),
                "Standoff M3 x 20 hexagon" => (5.5, 3.0, 20.0, ALUMINIUM),
                "Standoff M3 x 25 hexagon" => (5.5, 3.0, 25.0, ALUMINIUM),
                "Standoff M3 x 30 hexagon" => (5.5, 3.0, 30.0, ALUMINIUM),
                "Standoff M2.5 x 11 brass" => (5.0, 2.5, 11.0, BRASS),
                _ => anyhow::bail!("there is no {size:?}"),
            };
            kit.plate(
                "standoff",
                hexagon(flats),
                &[Ring::Circle([0.0; 2], bore / 2.0)],
                (0.0, long),
                stuff,
            )?;
            kit.frame("top", [0.0, 0.0, long], Point3::Z);
        }
        "Vibration damper M3" => {
            kit.turn_on(
                "damper",
                Pose::IDENTITY,
                &[
                    [1.6, 0.0],
                    [4.0, 0.0],
                    [4.0, 2.5],
                    [2.8, 3.5],
                    [2.8, 4.5],
                    [4.0, 5.5],
                    [4.0, 8.0],
                    [1.6, 8.0],
                ],
                ORANGE,
            )?;
            kit.frame("top", [0.0, 0.0, 8.0], Point3::Z);
        }
        "Shock absorber 60 mm" | "Shock absorber 90 mm" => {
            let long = if size.contains("60") { 60.0 } else { 90.0 };
            for (name, x) in [("eye", 0.0), ("other eye", long)] {
                kit.plate_on(
                    name,
                    frame(Point3::new(x, 0.0, 0.0), Point3::Y, Point3::X),
                    &[Ring::Circle([0.0; 2], 4.0)],
                    &[Ring::Circle([0.0; 2], 1.5)],
                    (-3.0, 3.0),
                    BLACK,
                )?;
                kit.frame(name, [x, 0.0, 0.0], Point3::Y);
            }
            kit.round_on("cylinder", along, (11.0, 0.0), (4.0, long * 0.5), ANODISED)?;
            kit.round_on("rod", along, (3.0, 0.0), (long * 0.5, long - 8.0), STEEL)?;
            kit.round_on("cup", along, (15.0, 0.0), (long - 8.0, long - 4.0), BLACK)?;
            // The spring's coils, as rings.
            let turns = 7;
            let (from, to) = (long * 0.16, long - 10.0);
            for k in 0..turns {
                let x = from + (to - from) * (f64::from(k) + 0.5) / f64::from(turns);
                let p = workpiece_core::math::Point2::new;
                kit.turn_arcs(
                    "coil",
                    along,
                    &[
                        (p(7.0, x - 0.8), Some((p(7.0, x), true))),
                        (p(7.0, x + 0.8), Some((p(7.0, x), true))),
                    ],
                    RED,
                )?;
            }
        }
        "Carbon tube 10x8 x 200" | "Carbon tube 16x14 x 300" => {
            let (outside, bore, long) = if size.contains("10x8") {
                (10.0, 8.0, 200.0)
            } else {
                (16.0, 14.0, 300.0)
            };
            kit.round_on("tube", along, (outside, bore), (0.0, long), CARBON)?;
            kit.frame("start", [0.0; 3], -Point3::X);
            kit.frame("end", [long, 0.0, 0.0], Point3::X);
        }
        "Servo bracket micro" => {
            // An angle: its foot screwed down, the servo through its wall.
            let holes = [[-13.85, 0.0], [13.85, 0.0]];
            let feet = [[-10.0, 6.0], [10.0, 6.0]];
            kit.plate(
                "foot",
                Ring::Rect([0.0, 6.0], [34.0, 12.0], 1.0),
                &feet.map(|h| Ring::Circle(h, 1.6)),
                (0.0, 2.0),
                ANODISED,
            )?;
            kit.holes(&feet, 2.0);
            let mut rings = holes.map(|h| Ring::Circle(h, 1.1)).to_vec();
            rings.push(Ring::Rect([0.0; 2], [23.2, 12.4], 0.0));
            kit.plate_on(
                "wall",
                frame(Point3::new(0.0, 0.0, 10.0), -Point3::Y, Point3::X),
                &[Ring::Rect([0.0; 2], [34.0, 16.0], 0.0)],
                &rings,
                (-2.0, 0.0),
                ANODISED,
            )?;
            kit.frame("servo", [0.0, 0.0, 10.0], -Point3::Y);
        }
        "Motor bracket NEMA 17" | "Motor bracket 25 mm" => {
            let (side, pilot, holes, high) = if size.contains("NEMA") {
                let h = 15.5;
                (44.0, 22.4, vec![[-h, -h], [h, -h], [h, h], [-h, h]], 25.0)
            } else {
                (28.0, 7.4, vec![[-8.5, 0.0], [8.5, 0.0]], 15.0)
            };
            let feet: [[f64; 2]; 2] = [[-side * 0.3, 14.0], [side * 0.3, 14.0]];
            kit.plate(
                "foot",
                Ring::Rect([0.0, 13.0], [side, 26.0], 2.0),
                &feet.map(|h| Ring::Circle(h, 2.2)),
                (0.0, 3.0),
                ALUMINIUM,
            )?;
            kit.holes(&feet, 3.0);
            let mut rings: Vec<Ring> = holes.iter().map(|h| Ring::Circle(*h, 1.6)).collect();
            rings.push(Ring::Circle([0.0; 2], pilot / 2.0));
            let up = high + 3.0;
            kit.plate_on(
                "wall",
                frame(Point3::new(0.0, 0.0, up), -Point3::Y, Point3::X),
                &[Ring::Rect([0.0, 0.0], [side, 2.0 * high], 1.0)],
                &rings,
                (-3.0, 0.0),
                ALUMINIUM,
            )?;
            kit.frame("motor", [0.0, 0.0, up], Point3::Y);
        }
        _ => anyhow::bail!("there is no fitting {size:?}"),
    }
    Ok(())
}
