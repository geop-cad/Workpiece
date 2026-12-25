//! The types of wire a harness starts with: hook-up wire by its gauge, in
//! the colours its pins ask for.

use workpiece_core::world::harness::{Colouring, ComponentPort, Harness, WireType};
use workpiece_core::world::wiring::{Fitting, Role};

/// Silicone hook-up wire as it is commonly sold: its gauge, and how thick
/// it is over its insulation, in millimetres. **Typical**: makers differ
/// by a tenth or two.
const GAUGES: &[(u32, f64)] = &[
    (30, 0.8),
    (28, 1.2),
    (26, 1.5),
    (24, 1.6),
    (22, 1.7),
    (20, 1.8),
    (18, 2.3),
    (16, 3.0),
    (14, 3.5),
    (12, 4.5),
    (10, 5.5),
    (8, 6.7),
];

/// How tight such a wire is bent at most, by its thickness, measured to
/// its middle.
const BEND: f64 = 3.0;

const BLACK: [u8; 3] = [30, 30, 32];
const RED: [u8; 3] = [200, 30, 35];

/// The colours signals get, in order.
const SIGNALS: [[u8; 3]; 7] = [
    [240, 200, 40],
    [40, 110, 200],
    [50, 150, 70],
    [235, 235, 235],
    [230, 120, 30],
    [120, 70, 160],
    [130, 85, 50],
];

/// How thick `n` conductors of `diameter` are, laid beside each other as
/// close as they go.
pub(crate) fn bundled(n: usize, diameter: f64) -> f64 {
    // (Circles in a circle: up to seven, exactly; more, about.)
    let times = match n {
        0 | 1 => 1.0,
        2 => 2.0,
        3 => 2.155,
        4 => 2.414,
        5 => 2.701,
        6 | 7 => 3.0,
        n => 1.13 * (n as f64).sqrt(),
    };
    (diameter * times * 100.0).round() / 100.0
}

/// The gauges there are, in words.
pub(crate) fn gauges() -> Vec<String> {
    GAUGES
        .iter()
        .map(|(awg, d)| format!("{awg} AWG silicone, Ø{d}"))
        .collect()
}

/// Makes `kind` of the `k`th gauge: how thick it and how tight its bends
/// may be; its name, where it is still a preset's.
pub(crate) fn gauged(kind: &mut WireType, k: usize) {
    let Some(&(awg, diameter)) = GAUGES.get(k) else {
        return;
    };
    if kind.name.is_empty() || kind.name.contains("AWG") {
        kind.name = named(awg, kind.conductors.len());
    }
    // (A jacket is about half a millimetre thick.)
    let jacket = if kind.jacket.is_some() { 1.0 } else { 0.0 };
    kind.diameter = bundled(kind.conductors.len(), diameter) + jacket;
    kind.bend_radius = (kind.diameter * BEND * 10.0).round() / 10.0;
}

/// What wire of `cores` conductors of gauge `awg` is called.
fn named(awg: u32, cores: usize) -> String {
    if cores == 1 {
        format!("{awg} AWG silicone")
    } else {
        format!("{cores} × {awg} AWG silicone")
    }
}

/// Whether a wire that joins `pairs` of the ports `a` and `b` feeds a
/// motor, or a whole device from a battery: all of its conductors carry
/// power, and one of the ports is a motor's or takes or gives more than
/// a board's own 5 V.
fn feeds(a: &ComponentPort, b: &ComponentPort, pairs: &[[usize; 2]]) -> bool {
    let heavy = |port: &ComponentPort| {
        port.pins.iter().any(|p| match p.role {
            Role::Drive => true,
            Role::Gives([_, high]) | Role::Takes(Some([_, high])) => high > 5.5,
            _ => false,
        })
    };
    let powers = |port: &ComponentPort, pin: usize| {
        port.pins.get(pin).is_some_and(|p| {
            matches!(
                p.role,
                Role::Ground | Role::Gives(_) | Role::Takes(_) | Role::Drive
            )
        })
    };
    (heavy(a) || heavy(b)) && pairs.iter().all(|[i, j]| powers(a, *i) || powers(b, *j))
}

/// The type of wire for the pins `pairs` of the ports `a` and `b`: as
/// heavy as such a connector is wired with, its conductors in the colours
/// of what they carry — black the ground, red the power, yellow, blue and
/// so on the signals.
pub(crate) fn fitting(a: &ComponentPort, b: &ComponentPort, pairs: &[[usize; 2]]) -> WireType {
    let family = |port: &ComponentPort| Fitting::read(&port.connector).map(|f| f.family.name);
    let awg = [family(a), family(b)]
        .into_iter()
        .flatten()
        .filter_map(|name| match name {
            "XT90" | "EC5" | "Bullet 5.5 mm" => Some(12),
            "XT60" | "EC3" | "T-plug" | "Tamiya" | "Bullet 4 mm" => Some(14),
            "XT30" | "Bullet 3.5 mm" => Some(16),
            "Bullet 2 mm" | "JST-RCY" => Some(20),
            "Servo" => Some(22),
            "JST-GH" | "JST-SH" | "JST-ZH" => Some(28),
            _ => None,
        })
        // (The lighter of two that are said: it has to go in both.)
        .max()
        .unwrap_or(if feeds(a, b, pairs) { 22 } else { 26 });
    let mut signals = SIGNALS.iter().cycle();
    let conductors: Vec<Colouring> = pairs
        .iter()
        .map(|[i, j]| {
            let roles = [a.pins.get(*i), b.pins.get(*j)].map(|p| p.map(|p| p.role));
            let any = |f: fn(&Role) -> bool| roles.iter().flatten().any(f);
            Colouring::plain(if any(|r| matches!(r, Role::Ground)) {
                BLACK
            } else if any(|r| matches!(r, Role::Gives(_) | Role::Takes(_))) {
                RED
            } else {
                *signals.next().expect("a cycle goes on")
            })
        })
        .collect();
    let mut kind = WireType {
        conductors,
        ..WireType::default()
    };
    kind.name = String::new();
    let k = GAUGES.iter().position(|g| g.0 == awg).unwrap_or(2);
    gauged(&mut kind, k);
    kind
}

/// The id in `harness` of a type as `kind`, whatever it is called there;
/// `kind` is put in it where there is none.
pub(crate) fn taken_up(harness: &mut Harness, mut kind: WireType) -> String {
    let same = harness.types.iter().find(|t| {
        t.diameter == kind.diameter
            && t.conductors == kind.conductors
            && t.jacket == kind.jacket
            && t.plugs == kind.plugs
    });
    if let Some(same) = same {
        return same.id.clone();
    }
    kind.id = harness.fresh_type();
    let id = kind.id.clone();
    harness.types.push(kind);
    id
}
