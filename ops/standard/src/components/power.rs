//! What gives and passes on power: batteries and their holders,
//! regulators, switches, terminals; and lights and sound.

use anyhow::Context;
use workpiece_core::math::Point3;

use super::kit::{
    ALUMINIUM, BLACK, BLUE, CLEAR, GOLD, GREY, Kit, ORANGE, RED, Ring, STEEL, Stuff, WHITE, YELLOW,
    frame,
};

/// A pack: its size, how many cells in series, its outline, its main plug
/// and whether it is in a hard case.
type Pack = (&'static str, u32, [f64; 3], &'static str, bool);

/// LiPo packs. The hard case is the 1/10 cars' (ROAR: 139 × 47 × 25.1);
/// the soft ones are typical of their capacity: makers differ by some
/// millimetres.
pub const PACKS: &[Pack] = &[
    ("1S 300 mAh", 1, [45.0, 11.5, 7.0], "JST-PH", false),
    ("1S 1000 mAh flat", 1, [50.0, 34.0, 6.0], "JST-PH", false),
    ("2S 450 mAh", 2, [55.0, 30.0, 12.0], "XT30", false),
    (
        "2S 5000 mAh hard case",
        2,
        [139.0, 47.0, 25.1],
        "T-plug",
        true,
    ),
    ("3S 850 mAh", 3, [58.0, 30.0, 21.0], "XT30", false),
    ("3S 1500 mAh", 3, [75.0, 34.0, 27.0], "XT60", false),
    ("3S 2200 mAh", 3, [105.0, 34.0, 24.0], "XT60", false),
    ("3S 5000 mAh", 3, [155.0, 48.0, 25.0], "XT60", false),
    ("4S 850 mAh", 4, [60.0, 30.0, 28.0], "XT30", false),
    ("4S 1500 mAh", 4, [75.0, 36.0, 36.0], "XT60", false),
    ("4S 5000 mAh", 4, [155.0, 48.0, 33.0], "XT60", false),
    ("6S 1300 mAh", 6, [78.0, 38.0, 48.0], "XT60", false),
    ("6S 5000 mAh", 6, [155.0, 48.0, 50.0], "XT90", false),
];

/// A LiPo pack lying flat, its leads out of its right end.
pub fn build_pack(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let &(_, cells, [x, y, z], plug, hard) = PACKS
        .iter()
        .find(|p| p.0 == size)
        .with_context(|| format!("there is no LiPo pack {size:?}"))?;
    let shrink: Stuff = if hard { BLACK } else { ("ABS", [40, 70, 120]) };
    let round = if hard { 3.0 } else { (z * 0.2).min(3.0) };
    // (Along its length, its long edges rounded.)
    kit.plate_on(
        "pack",
        frame(Point3::new(-x / 2.0, 0.0, z / 2.0), Point3::X, Point3::Y),
        &[Ring::Rect([0.0; 2], [y, z], round)],
        &[],
        (0.0, x),
        shrink,
    )?;
    kit.block("label", [0.0, 0.0, z], [x * 0.7, y * 0.7, 0.1], WHITE)?;
    let (nominal, full) = (f64::from(cells) * 3.7, f64::from(cells) * 4.2);
    let pins = format!("GND, BAT {nominal:.1}-{full:.1}V out");
    // (A female plug on the battery: its contacts are covered.)
    let small = plug == "JST-PH";
    kit.lead(
        "power",
        [x / 2.0, -y * 0.2, z / 2.0],
        Point3::X,
        &if small {
            format!("{plug} 2-pin female")
        } else {
            format!("{plug} female")
        },
        &pins,
        if small { 50.0 } else { 100.0 },
    );
    if !small {
        let taps: Vec<String> = (1..=cells)
            .map(|k| {
                format!(
                    "CELL{k} {:.1}-{:.1}V out",
                    f64::from(k) * 3.7,
                    f64::from(k) * 4.2
                )
            })
            .collect();
        kit.lead(
            "balance",
            [x / 2.0, y * 0.25, z / 2.0],
            Point3::X,
            &format!("JST-XH {}-pin female", cells + 1),
            &format!("GND, {}", taps.join(", ")),
            60.0,
        );
    }
    Ok(())
}

/// Round cells and the 9 V block: diameter and length as IEC 60086 has
/// them for AA (R6), AAA (R03) and CR2032, and as the lithium ones'
/// names say.
pub const CELLS: &[(&str, f64, f64)] = &[
    ("18650", 18.4, 65.0),
    ("21700", 21.2, 70.0),
    ("26650", 26.2, 65.4),
    ("AA", 14.5, 50.5),
    ("AAA", 10.5, 44.5),
    ("CR2032", 20.0, 3.2),
    ("9 V block", 26.5, 48.5),
];

/// A cell standing on its minus.
pub fn build_cell(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let &(_, d, long) = CELLS
        .iter()
        .find(|c| c.0 == size)
        .with_context(|| format!("there is no cell {size:?}"))?;
    let sleeve: Stuff = match size {
        "AA" | "AAA" => ("ABS, black", [44, 46, 52]),
        "CR2032" => STEEL,
        "9 V block" => BLACK,
        _ => ("ABS", [70, 130, 180]),
    };
    if size == "9 V block" {
        kit.plate(
            "case",
            Ring::Rect([0.0; 2], [d, 17.5], 2.0),
            &[],
            (0.0, 46.4),
            sleeve,
        )?;
        kit.plate(
            "plus",
            Ring::Circle([-6.35, 0.0], 2.9),
            &[],
            (46.4, long),
            STEEL,
        )?;
        kit.plate(
            "minus",
            Ring::Circle([6.35, 0.0], 4.0),
            &[],
            (46.4, long),
            STEEL,
        )?;
        kit.port(
            "minus",
            [6.35, 0.0, long],
            Point3::Z,
            Point3::X,
            "9 V snap",
            "GND",
            1,
        );
        kit.port(
            "plus",
            [-6.35, 0.0, long],
            Point3::Z,
            Point3::X,
            "9 V snap",
            "BAT 9V",
            1,
        );
        return Ok(());
    }
    let (nub, up, volts) = match size {
        "CR2032" => (17.0, 0.4, "BAT 3V"),
        "AA" => (5.5, 1.0, "BAT 1.5V"),
        "AAA" => (3.8, 0.8, "BAT 1.5V"),
        _ => (d * 0.55, 0.6, "BAT 3.6-4.2V out"),
    };
    kit.round("cell", (d, 0.0), (0.0, long - up), sleeve)?;
    kit.round("plus", (nub, 0.0), (long - up, long), STEEL)?;
    // (Its tabs, for one that is spot-welded; else a holder's springs.)
    kit.port(
        "plus",
        [0.0, 0.0, long],
        Point3::Z,
        Point3::X,
        "Battery contact",
        volts,
        1,
    );
    kit.port(
        "minus",
        [0.0; 3],
        -Point3::Z,
        Point3::X,
        "Battery contact",
        "GND",
        1,
    );
    Ok(())
}

/// Battery holders: how many cells side by side, their diameter and
/// length, and the voltages they give together.
type Holder = (&'static str, usize, f64, f64, &'static str);

/// Battery holders, of typical outline round their cells.
pub const HOLDERS: &[Holder] = &[
    ("1x 18650", 1, 18.4, 65.0, "3.6-4.2V"),
    ("2x 18650", 2, 18.4, 65.0, "7.2-8.4V"),
    ("3x 18650", 3, 18.4, 65.0, "10.8-12.6V"),
    ("2x AA", 2, 14.5, 50.5, "2.4-3V"),
    ("4x AA", 4, 14.5, 50.5, "4.8-6V"),
    ("6x AA", 6, 14.5, 50.5, "7.2-9V"),
];

/// A battery holder with its cells in it.
pub fn build_holder(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let &(_, count, d, long, volts) = HOLDERS
        .iter()
        .find(|h| h.0 == size)
        .with_context(|| format!("there is no battery holder {size:?}"))?;
    let step = d + 1.6;
    let (x, y) = (long + 11.0, step * count as f64 + 1.6);
    let holes = [[-long * 0.35, 0.0], [long * 0.35, 0.0]];
    let offset = if count % 2 == 0 { 0.0 } else { step / 2.0 };
    let holes: Vec<[f64; 2]> = holes
        .iter()
        .map(|h| [h[0], if count == 1 { 0.0 } else { h[1] + offset }])
        .collect();
    let rings: Vec<Ring> = holes.iter().map(|h| Ring::Circle(*h, 1.6)).collect();
    kit.plate(
        "tray",
        Ring::Rect([0.0; 2], [x, y], 1.0),
        &rings,
        (0.0, 1.6),
        BLACK,
    )?;
    kit.holes(&holes, 1.6);
    let high = d * 0.72;
    for side in [-1.0, 1.0] {
        kit.block(
            "end",
            [side * (x / 2.0 - 1.5), 0.0, 1.6],
            [3.0, y, high],
            BLACK,
        )?;
        kit.block(
            "side",
            [0.0, side * (y / 2.0 - 0.8), 1.6],
            [x - 6.0, 1.6, high],
            BLACK,
        )?;
    }
    for k in 0..count {
        let across = (k as f64 - (count as f64 - 1.0) / 2.0) * step;
        kit.round_on(
            "cell",
            frame(
                Point3::new(-long / 2.0, across, 1.6 + d / 2.0 + 0.1),
                Point3::X,
                Point3::Y,
            ),
            (d - 0.2, 0.0),
            (0.0, long),
            if d > 16.0 { BLUE } else { GREY },
        )?;
    }
    kit.lead(
        "power",
        [x / 2.0, y / 2.0 - 3.0, 4.0],
        Point3::X,
        "Wire end 2-pin",
        &format!("GND, BAT {volts} out"),
        150.0,
    );
    Ok(())
}

/// Regulators, switches, terminals and plugs.
pub const SUPPLIES: &[&str] = &[
    "BEC 5 V 3 A",
    "BEC 5 V 5 A",
    "DC-DC brick 24 V to 12 V 10 A",
    "Lever terminal 2-way",
    "Lever terminal 3-way",
    "Lever terminal 5-way",
    "Rocker switch KCD1",
    "Toggle switch MTS-102",
    "Slide switch SS-12D00",
    "Push button 12 mm",
    "Emergency stop 22 mm",
    "Blade fuse holder",
    "XT60 panel mount",
];

/// One of the [`SUPPLIES`]. The lever terminals are those of the maker's
/// drawing (Wago 221: 13.1, 18.7 and 29.9 wide, 18.6 long, 8.3 high);
/// the switches' cut-outs are the common ones; the converters' outlines
/// typical.
pub fn build_supply(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    match size {
        "BEC 5 V 3 A" | "BEC 5 V 5 A" => {
            let [x, y, z] = if size.contains("5 A") {
                [50.0, 25.0, 13.0]
            } else {
                [42.0, 17.0, 8.0]
            };
            kit.plate(
                "case",
                Ring::Rect([0.0; 2], [x, y], 1.0),
                &[],
                (0.0, z),
                BLACK,
            )?;
            kit.lead(
                "input",
                [-x / 2.0, 0.0, z / 2.0],
                -Point3::X,
                "Wire end 2-pin",
                "GND, VBAT 6-26V in",
                120.0,
            );
            kit.lead(
                "output",
                [x / 2.0, 0.0, z / 2.0],
                Point3::X,
                "Servo female",
                "GND, 5V out, NC",
                150.0,
            );
        }
        "DC-DC brick 24 V to 12 V 10 A" => {
            let holes = [[-34.0, 0.0], [34.0, 0.0]];
            let rings: Vec<Ring> = holes.iter().map(|h| Ring::Circle(*h, 2.1)).collect();
            kit.plate(
                "foot",
                Ring::Rect([0.0; 2], [78.0, 52.0], 2.0),
                &rings,
                (0.0, 3.0),
                ALUMINIUM,
            )?;
            kit.holes(&holes, 3.0);
            kit.block("body", [0.0, 0.0, 3.0], [58.0, 52.0, 27.0], ALUMINIUM)?;
            kit.lead(
                "input",
                [-10.0, -26.0, 14.0],
                -Point3::Y,
                "Wire end 2-pin",
                "GND, VIN 15-32V in",
                150.0,
            );
            kit.lead(
                "output",
                [10.0, -26.0, 14.0],
                -Point3::Y,
                "Wire end 2-pin",
                "GND, 12V out",
                150.0,
            );
        }
        "Lever terminal 2-way" | "Lever terminal 3-way" | "Lever terminal 5-way" => {
            let (n, wide) = match size {
                s if s.contains('2') => (2, 13.1),
                s if s.contains('3') => (3, 18.7),
                _ => (5, 29.9),
            };
            kit.block("body", [0.0; 3], [wide, 18.6, 7.3], CLEAR)?;
            for k in 0..n {
                let x = (f64::from(k) - (f64::from(n) - 1.0) / 2.0) * 5.6;
                kit.block("lever", [x, -3.0, 7.3], [4.6, 10.0, 1.0], ORANGE)?;
                kit.port(
                    &format!("wire {}", k + 1),
                    [x, -9.3, 3.0],
                    -Point3::Y,
                    Point3::X,
                    "Spring terminal 1-pin",
                    "COMMON",
                    1,
                );
            }
        }
        "Rocker switch KCD1" => {
            // (In a hole 19 × 13.)
            kit.plate(
                "bezel",
                Ring::Rect([0.0; 2], [21.0, 15.0], 1.0),
                &[],
                (0.0, 2.0),
                BLACK,
            )?;
            kit.block("body", [0.0, 0.0, -11.0], [18.8, 12.8, 11.0], BLACK)?;
            kit.block("rocker", [0.0, 0.0, 2.0], [15.0, 10.0, 3.0], RED)?;
            for (k, x) in [-4.0, 4.0].into_iter().enumerate() {
                kit.block("tab", [x, 0.0, -18.0], [0.8, 4.8, 7.0], GOLD)?;
                kit.port(
                    &format!("pole {}", k + 1),
                    [x, 0.0, -18.0],
                    -Point3::Z,
                    Point3::Y,
                    "Tab 4.8 mm male",
                    "SW",
                    1,
                );
            }
        }
        "Toggle switch MTS-102" => {
            kit.block("body", [0.0, 0.0, -10.0], [13.2, 8.0, 10.0], BLUE)?;
            kit.round("bush", (6.0, 0.0), (0.0, 9.0), STEEL)?;
            kit.turn_on(
                "lever",
                workpiece_core::Pose::IDENTITY,
                &[[0.0, 9.0], [1.2, 9.0], [1.6, 19.0], [0.0, 19.5]],
                STEEL,
            )?;
            for x in [-4.7, 0.0, 4.7] {
                kit.block("tab", [x, 0.0, -14.0], [1.2, 1.8, 4.0], GOLD)?;
            }
            kit.port(
                "contacts",
                [0.0, 0.0, -14.0],
                -Point3::Z,
                Point3::X,
                "Solder pad 3-pin",
                "SW1, COM, SW2",
                1,
            );
        }
        "Slide switch SS-12D00" => {
            kit.block("body", [0.0; 3], [8.6, 3.7, 3.5], STEEL)?;
            kit.block("knob", [1.0, 0.0, 3.5], [1.5, 1.5, 4.0], BLACK)?;
            for x in [-2.5, 0.0, 2.5] {
                kit.block("pin", [x, 0.0, -3.5], [0.5, 0.5, 3.5], GOLD)?;
            }
            kit.port(
                "contacts",
                [0.0, 0.0, -3.5],
                -Point3::Z,
                Point3::X,
                "Solder pad 3-pin",
                "SW1, COM, SW2",
                1,
            );
        }
        "Push button 12 mm" => {
            kit.round("rim", (14.0, 0.0), (0.0, 2.0), STEEL)?;
            kit.round("thread", (12.0, 0.0), (-16.0, 0.0), STEEL)?;
            kit.round("button", (9.0, 0.0), (2.0, 4.0), RED)?;
            kit.port(
                "contacts",
                [0.0, 0.0, -16.0],
                -Point3::Z,
                Point3::X,
                "Solder pad 2-pin",
                "SW1, SW2",
                1,
            );
        }
        "Emergency stop 22 mm" => {
            kit.round("collar", (30.0, 0.0), (0.0, 6.0), YELLOW)?;
            kit.round("neck", (22.0, 0.0), (6.0, 14.0), BLACK)?;
            kit.turn_on(
                "mushroom",
                frame(Point3::ZERO, Point3::Z, Point3::X),
                &[
                    [0.0, 14.0],
                    [17.0, 14.0],
                    [20.0, 18.0],
                    [18.0, 25.0],
                    [10.0, 28.0],
                    [0.0, 28.0],
                ],
                RED,
            )?;
            kit.round("thread", (22.0, 0.0), (-18.0, 0.0), BLACK)?;
            kit.block("contacts", [0.0, 0.0, -50.0], [30.0, 40.0, 32.0], GREY)?;
            kit.port(
                "contacts",
                [0.0, -20.0, -30.0],
                -Point3::Y,
                Point3::X,
                "Screw terminal 2-pin",
                "SW11, SW12",
                1,
            );
        }
        "Blade fuse holder" => {
            kit.block("body", [0.0; 3], [23.0, 10.0, 18.0], BLACK)?;
            kit.block("fuse", [0.0, 0.0, 18.0], [19.0, 5.0, 10.0], BLUE)?;
            kit.lead(
                "in",
                [-11.5, 0.0, 4.0],
                -Point3::X,
                "Wire end 1-pin",
                "FUSE1",
                150.0,
            );
            kit.lead(
                "out",
                [11.5, 0.0, 4.0],
                Point3::X,
                "Wire end 1-pin",
                "FUSE2",
                150.0,
            );
        }
        "XT60 panel mount" => {
            // (Screws 20 apart.)
            let holes = [[-10.0, 0.0], [10.0, 0.0]];
            kit.plate(
                "flange",
                Ring::Rect([0.0; 2], [26.0, 11.0], 3.0),
                &holes.map(|h| Ring::Circle(h, 1.6)),
                (0.0, 2.5),
                YELLOW,
            )?;
            kit.holes(&holes, 2.5);
            kit.block("plug", [0.0, 0.0, 2.5], [15.6, 8.1, 8.0], YELLOW)?;
            kit.block("back", [0.0, 0.0, -7.0], [14.0, 7.5, 7.0], YELLOW)?;
            kit.port(
                "outside",
                [0.0, 0.0, 10.5],
                Point3::Z,
                Point3::X,
                "XT60 male",
                "GND, V+ in",
                1,
            );
            kit.port(
                "inside",
                [0.0, 0.0, -7.0],
                -Point3::Z,
                Point3::X,
                "Solder pad 2-pin",
                "GND, V+ out",
                1,
            );
        }
        _ => anyhow::bail!("there is no {size:?} among the switches and supplies"),
    }
    Ok(())
}

/// Lights and sound.
pub const SIGNALS: &[&str] = &[
    "LED 3 mm",
    "LED 5 mm",
    "LED strip WS2812 8x",
    "LED ring WS2812 16x",
    "Buzzer 12 mm",
    "Loudspeaker 28 mm",
];

/// One of the [`SIGNALS`], its size the common one.
pub fn build_signal(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    let pixels = "GND, 5V in, DIN";
    match size {
        "LED 3 mm" | "LED 5 mm" => {
            let (d, long, rim) = if size.contains('3') {
                (3.0, 5.3, 3.8)
            } else {
                (5.0, 8.6, 5.8)
            };
            let r = d / 2.0;
            kit.round("rim", (rim, 0.0), (0.0, 1.0), CLEAR)?;
            let p = workpiece_core::math::Point2::new;
            kit.turn_arcs(
                "lens",
                workpiece_core::Pose::IDENTITY,
                &[
                    (p(0.0, 1.0), None),
                    (p(r, 1.0), None),
                    (p(r, long - r), Some((p(0.0, long - r), true))),
                    (p(0.0, long), None),
                ],
                RED,
            )?;
            for x in [-1.27, 1.27] {
                kit.block("leg", [x, 0.0, -20.0], [0.5, 0.5, 20.0], STEEL)?;
            }
            kit.port(
                "legs",
                [0.0, 0.0, -20.0],
                -Point3::Z,
                Point3::X,
                "Solder pad 2-pin",
                "ANODE, GND",
                1,
            );
        }
        "LED strip WS2812 8x" => {
            // (60 to the metre: 16.67 apart.)
            let step = 1000.0 / 60.0;
            kit.block("strip", [0.0; 3], [8.0 * step, 10.0, 0.4], WHITE)?;
            let at: Vec<Ring> = (0..8)
                .map(|k| Ring::Rect([(f64::from(k) - 3.5) * step, 0.0], [5.0, 5.0], 0.0))
                .collect();
            kit.plate_on(
                "leds",
                workpiece_core::Pose::IDENTITY,
                &at,
                &[],
                (0.4, 2.0),
                WHITE,
            )?;
            for (name, side) in [("in", -1.0), ("out", 1.0)] {
                kit.pads(
                    name,
                    [side * (4.0 * step - 1.6), 0.0],
                    0.4,
                    (Point3::Y, 3.0),
                    Point3::X * side,
                    if name == "in" {
                        pixels
                    } else {
                        "GND, 5V out, DOUT"
                    },
                )?;
            }
        }
        "LED ring WS2812 16x" => {
            kit.round("ring", (44.5, 31.7), (0.0, 1.6), BLACK)?;
            let at: Vec<Ring> = (0..16)
                .map(|k| {
                    let a = std::f64::consts::TAU * f64::from(k) / 16.0;
                    let at = workpiece_core::math::from_angle(a) * 19.05;
                    Ring::Rect(at.to_array(), [4.0, 4.0], 0.0)
                })
                .collect();
            kit.plate_on(
                "leds",
                workpiece_core::Pose::IDENTITY,
                &at,
                &[],
                (1.6, 3.2),
                WHITE,
            )?;
            kit.port(
                "in",
                [0.0, -19.0, 0.0],
                -Point3::Z,
                Point3::X,
                "Solder pad 3-pin",
                pixels,
                1,
            );
        }
        "Buzzer 12 mm" => {
            kit.round("case", (12.0, 2.0), (0.0, 9.5), BLACK)?;
            for x in [-3.8, 3.8] {
                kit.plate("leg", Ring::Circle([x, 0.0], 0.3), &[], (-6.0, 0.0), STEEL)?;
            }
            kit.port(
                "legs",
                [0.0, 0.0, -6.0],
                -Point3::Z,
                Point3::X,
                "Solder pad 2-pin",
                "BUZ, GND",
                1,
            );
        }
        "Loudspeaker 28 mm" => {
            kit.round("frame", (28.0, 0.0), (0.0, 3.0), STEEL)?;
            kit.round("magnet", (14.0, 0.0), (-2.5, 0.0), STEEL)?;
            kit.round("cone", (24.0, 0.0), (3.0, 4.5), BLACK)?;
            kit.port(
                "tabs",
                [10.0, 0.0, 0.0],
                -Point3::Z,
                Point3::Y,
                "Solder pad 2-pin",
                "SPK1, SPK2",
                1,
            );
        }
        _ => anyhow::bail!("there is no light or sounder {size:?}"),
    }
    Ok(())
}

/// Sensors that are no plain board.
pub const DETECTORS: &[&str] = &[
    "Limit switch V-156 lever",
    "Limit switch micro KW10",
    "FPV camera micro 19 mm",
    "Load cell bar 80 mm",
    "Potentiometer 9 mm",
];

/// One of the [`DETECTORS`]. The switches' holes are the common ones
/// (22.2 × 10.3 and 9.5 apart), a micro FPV camera is 19 mm wide.
pub fn build_detector(kit: &mut Kit, size: &str) -> anyhow::Result<()> {
    match size {
        "Limit switch V-156 lever" | "Limit switch micro KW10" => {
            let ([x, y, z], holes, hole, tabs): ([f64; 3], [[f64; 2]; 2], f64, f64) =
                if size.contains("156") {
                    ([27.8, 15.9, 10.3], [[-11.1, -5.15], [11.1, 5.15]], 3.1, 9.0)
                } else {
                    ([12.8, 6.5, 5.8], [[-3.25, -1.5], [3.25, -1.5]], 2.0, 5.08)
                };
            // (Flat on its side, its lever along +y.)
            kit.plate(
                "body",
                Ring::Rect([0.0; 2], [x, y], 0.5),
                &holes.map(|h| Ring::Circle(h, hole / 2.0)),
                (0.0, z),
                BLACK,
            )?;
            kit.holes(&holes, z);
            let up = y / 2.0;
            kit.block(
                "plunger",
                [x * 0.18, up + 0.5, z * 0.35],
                [2.0, 1.0, z * 0.3],
                RED,
            )?;
            kit.block(
                "lever",
                [x * 0.1, up + 1.3, z * 0.25],
                [x * 0.9, 0.6, z * 0.5],
                STEEL,
            )?;
            for k in [-1.0, 0.0, 1.0] {
                kit.block(
                    "tab",
                    [k * tabs, -up - 1.5, z * 0.3],
                    [0.8, 3.0, z * 0.4],
                    GOLD,
                )?;
            }
            kit.port(
                "contacts",
                [0.0, -up - 3.0, z / 2.0],
                -Point3::Y,
                Point3::X,
                "Solder pad 3-pin",
                "COM, NO, NCL",
                1,
            );
        }
        "FPV camera micro 19 mm" => {
            // (Looking up z, its side screws 19 apart along x.)
            kit.block("body", [0.0; 3], [11.0, 19.0, 11.0], BLACK)?;
            for (name, side) in [("left side", -1.0), ("right side", 1.0)] {
                // (An M2 screw goes 4 deep into each side.)
                kit.plate_on(
                    name,
                    frame(
                        Point3::new(side * 5.5, 0.0, 5.5),
                        Point3::X * side,
                        Point3::Y,
                    ),
                    &[Ring::Rect([0.0; 2], [19.0, 11.0], 0.0)],
                    &[Ring::Circle([0.0; 2], 1.0)],
                    (0.0, 4.0),
                    BLACK,
                )?;
            }
            kit.round("lens holder", (12.0, 0.0), (11.0, 17.0), BLACK)?;
            kit.round("lens", (10.0, 0.0), (17.0, 20.0), GREY)?;
            for (name, side) in [("left screw", -1.0), ("right screw", 1.0)] {
                kit.frame(name, [side * 9.5, 0.0, 5.5], Point3::X * side);
            }
            kit.lead(
                "video",
                [0.0, -5.0, 0.0],
                -Point3::Z,
                "Wire end 3-pin",
                "5V in, GND, VID",
                120.0,
            );
        }
        "Load cell bar 80 mm" => {
            let holes = [[-35.0, 0.0], [-20.0, 0.0], [20.0, 0.0], [35.0, 0.0]];
            let mut rings: Vec<Ring> = holes.iter().map(|h| Ring::Circle(*h, 2.2)).collect();
            rings.push(Ring::Circle([-5.0, 0.0], 4.5));
            rings.push(Ring::Circle([5.0, 0.0], 4.5));
            kit.plate(
                "bar",
                Ring::Rect([0.0; 2], [80.0, 12.7], 0.0),
                &rings,
                (0.0, 12.7),
                ALUMINIUM,
            )?;
            kit.holes(&holes, 12.7);
            kit.lead(
                "bridge",
                [0.0, 6.35, 6.0],
                Point3::Y,
                "Wire end 4-pin",
                "E+ in, E-, A-, A+",
                200.0,
            );
        }
        "Potentiometer 9 mm" => {
            // (In a hole of 7, its shaft 6 wide.)
            kit.block("body", [0.0, 0.0, -9.0], [9.5, 11.0, 9.0], BLUE)?;
            kit.round("bush", (6.8, 6.1), (0.0, 6.0), STEEL)?;
            kit.round("shaft", (6.0, 0.0), (0.0, 15.0), STEEL)?;
            kit.frame("shaft end", [0.0, 0.0, 15.0], Point3::Z);
            kit.port(
                "contacts",
                [0.0, -5.5, -7.0],
                -Point3::Y,
                Point3::X,
                "Solder pad 3-pin",
                "GND, WIPER, VCC in",
                1,
            );
        }
        _ => anyhow::bail!("there is no sensor {size:?}"),
    }
    Ok(())
}
