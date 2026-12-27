//! Standard parts: screws, nuts, washers, pins, bearings, retaining
//! rings, O-rings and shaft seals by their sizes in the standards, in
//! millimetres. Each kind says where it
//! naturally sits (its seat), and is placed by that at first: only what
//! it goes onto is left to pick.

use std::f64::consts::TAU;
use workpiece_core::math::from_angle;

use anyhow::Context;
use workpiece_boolean::{Op, Solid, combine};
use workpiece_core::math::{Point2, Point3};
use workpiece_core::widgets::{Choice, HBox, Modelled};
use workpiece_core::world::JointKind;
use workpiece_core::world::topo::{Curve2, Curve3, Topo};
use workpiece_core::world::{DatumPlane, Profile, ProfileEdge, ProfileRegion, ProfileVertex};
use workpiece_core::{Builder, Edit, EditContext, EditVisualization, Operation, Widget};
use workpiece_ops_instances::Anchor;
use workpiece_ops_instances::connector::Snap;
use workpiece_ops_instances::placing::{self, Hold, Mating};
use workpiece_shape::sweep::{self, Make, Turn};

use workpiece_shape::swept::{Outline, Sides, Weighted, circle, polygon, steady, swept};
use workpiece_shape::ui;

use crate::components::{self, group};

/// What kind of part.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum StandardKind {
    /// A hexagon head screw (ISO 4017), its thread drawn plain.
    #[default]
    HexScrew,
    /// A hexagon socket head cap screw (ISO 4762), its thread and its
    /// socket drawn plain.
    SocketScrew,
    /// A hexagon socket countersunk head screw (ISO 10642), its thread
    /// and its socket drawn plain: its length is all of it, head and all.
    CountersunkScrew,
    /// A hexagon nut (ISO 4032), its thread drawn plain.
    HexNut,
    /// A plain washer (ISO 7089).
    Washer,
    /// A parallel pin, hardened (ISO 8734): a dowel.
    DowelPin,
    /// A deep groove ball bearing (ISO 15): drawn as its two rings, or
    /// in [`Detail::Full`] with its raceways, balls and seals.
    Bearing,
    /// A spiral retaining ring for a shaft (Smalley DNS), in the groove
    /// of DIN 471.
    ShaftRing,
    /// A spiral retaining ring for a bore (Smalley DNH), in the groove
    /// of DIN 472.
    HousingRing,
    /// An O-ring (ISO 3601-1), by its inside diameter and its cord:
    /// drawn round, as it is before it is squeezed.
    ORing,
    /// A radial shaft seal with a dust lip (DIN 3760 form AS), by its
    /// bore, outside diameter and width: its rubber body and lips, and
    /// in [`Detail::Full`] its garter spring as well.
    ShaftSeal,
    /// An outrunner motor, by its size.
    Outrunner,
    /// A motor, by its size.
    CanMotor,
    /// A gear motor, by its size.
    GearMotor,
    /// A stepper motor, by its size.
    Stepper,
    /// A servo, by its size.
    Servo,
    /// An actuator, by its size.
    Actuator,
    /// A speed controller (ESC), by its size.
    SpeedController,
    /// A driver board, by its size.
    MotorDriver,
    /// A LiPo battery, by its size.
    LipoPack,
    /// A battery cell, by its size.
    BatteryCell,
    /// A battery holder, by its size.
    BatteryHolder,
    /// A DC-DC converter board, by its size.
    Converter,
    /// A power part, by its size.
    Supply,
    /// A controller board, by its size.
    ControllerBoard,
    /// A flight controller, by its size.
    FlightController,
    /// A radio module, by its size.
    RadioModule,
    /// A sensor board, by its size.
    SensorBoard,
    /// A sensor, by its size.
    Detector,
    /// A display, by its size.
    Display,
    /// A light or sound, by its size.
    Signal,
    /// A propeller, by its size.
    Propeller,
    /// A boat propeller, by its size.
    BoatPropeller,
    /// A wheel, by its size.
    Wheel,
    /// A linkage, by its size.
    Linkage,
    /// A drivetrain part, by its size.
    Drivetrain,
    /// A boat part, by its size.
    Marine,
    /// A fitting, by its size.
    Fitting,
}

/// How much of a part is drawn.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum Detail {
    /// What shows from outside and in a quick section: a bearing as its
    /// two rings.
    #[default]
    Simple,
    /// All of it: a bearing's raceways, its balls and its two seals; a
    /// shaft seal's garter spring.
    Full,
}

/// A thread size: its name, the thread's diameter, the hexagon's width
/// across flats, the head's height, the nut's height, and the washer's
/// hole, width and thickness.
type Thread = (&'static str, f64, f64, f64, f64, [f64; 3]);

/// The diameter of a socket head cap screw's head (ISO 4762), by its
/// thread's; the head is as high as the thread is wide.
fn socket_head(d: f64) -> f64 {
    match d {
        d if d <= 2.5 => 4.5,
        d if d <= 3.0 => 5.5,
        d if d <= 4.0 => 7.0,
        d if d <= 5.0 => 8.5,
        d if d <= 6.0 => 10.0,
        d if d <= 8.0 => 13.0,
        d if d <= 10.0 => 16.0,
        d if d <= 12.0 => 18.0,
        _ => 24.0,
    }
}

/// The diameter of a socket countersunk screw's head by its thread: that
/// of its cone of 90° brought to an edge (ISO 10642).
const COUNTERSUNK: [(&str, f64); 8] = [
    ("M3", 6.72),
    ("M4", 8.96),
    ("M5", 11.2),
    ("M6", 13.44),
    ("M8", 17.92),
    ("M10", 22.4),
    ("M12", 26.88),
    ("M16", 33.6),
];

/// What a kind of part is, to look for it by: the catalogue's filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    /// Screws of every head.
    Screws,
    /// Nuts.
    Nuts,
    /// Washers.
    Washers,
    /// Pins.
    Pins,
    /// Bearings.
    Bearings,
    /// Retaining rings.
    Rings,
    /// O-rings and shaft seals.
    Seals,
    /// Motors.
    Motors,
    /// Servos and actuators.
    Servos,
    /// Speed controllers and drivers.
    MotorControl,
    /// Batteries.
    Batteries,
    /// Power, switches and terminals.
    Power,
    /// Computers and flight controllers.
    Boards,
    /// Radio and navigation.
    Radio,
    /// Sensors and cameras.
    Sensors,
    /// Displays, lights and sound.
    Signals,
    /// Propellers.
    Propellers,
    /// Wheels.
    Wheels,
    /// Linkages.
    Linkages,
    /// Couplings, pulleys and gears.
    Drivetrains,
    /// Boat parts.
    Boats,
    /// Standoffs, brackets and tubes.
    Fittings,
}

impl Family {
    /// Every family.
    pub const ALL: [Family; 22] = [
        Family::Screws,
        Family::Nuts,
        Family::Washers,
        Family::Pins,
        Family::Bearings,
        Family::Rings,
        Family::Seals,
        Family::Motors,
        Family::Servos,
        Family::MotorControl,
        Family::Batteries,
        Family::Power,
        Family::Boards,
        Family::Radio,
        Family::Sensors,
        Family::Signals,
        Family::Propellers,
        Family::Wheels,
        Family::Linkages,
        Family::Drivetrains,
        Family::Boats,
        Family::Fittings,
    ];

    /// Its icon.
    fn icon(self) -> &'static str {
        match self {
            Family::Screws => "std-screw",
            Family::Nuts => "std-nut",
            Family::Washers => "std-washer",
            Family::Pins => "std-pin",
            Family::Bearings => "std-bearing",
            Family::Rings => "std-ring",
            Family::Seals => "std-seal",
            Family::Motors => "std-motor",
            Family::Servos => "std-servo",
            Family::MotorControl => "std-esc",
            Family::Batteries => "std-battery",
            Family::Power => "std-power",
            Family::Boards => "std-board",
            Family::Radio => "std-radio",
            Family::Sensors => "std-sensor",
            Family::Signals => "std-light",
            Family::Propellers => "std-propeller",
            Family::Wheels => "std-wheel",
            Family::Linkages => "std-linkage",
            Family::Drivetrains => "std-gear",
            Family::Boats => "std-boat",
            Family::Fittings => "std-fitting",
        }
    }

    /// What it is called.
    pub fn label(self) -> &'static str {
        match self {
            Family::Screws => "Screws",
            Family::Nuts => "Nuts",
            Family::Washers => "Washers",
            Family::Pins => "Pins",
            Family::Bearings => "Bearings",
            Family::Rings => "Retaining rings",
            Family::Seals => "Seals",
            Family::Motors => "Motors",
            Family::Servos => "Servos and actuators",
            Family::MotorControl => "Speed controllers and drivers",
            Family::Batteries => "Batteries",
            Family::Power => "Power, switches and terminals",
            Family::Boards => "Computers and flight controllers",
            Family::Radio => "Radio and navigation",
            Family::Sensors => "Sensors and cameras",
            Family::Signals => "Displays, lights and sound",
            Family::Propellers => "Propellers",
            Family::Wheels => "Wheels",
            Family::Linkages => "Linkages",
            Family::Drivetrains => "Couplings, pulleys and gears",
            Family::Boats => "Boat parts",
            Family::Fittings => "Standoffs, brackets and tubes",
        }
    }
}

/// The thread sizes, as the standards have them.
const THREADS: [Thread; 9] = [
    ("M2.5", 2.5, 5.0, 1.7, 2.0, [2.7, 6.0, 0.5]),
    ("M3", 3.0, 5.5, 2.0, 2.4, [3.2, 7.0, 0.5]),
    ("M4", 4.0, 7.0, 2.8, 3.2, [4.3, 9.0, 0.8]),
    ("M5", 5.0, 8.0, 3.5, 4.7, [5.3, 10.0, 1.0]),
    ("M6", 6.0, 10.0, 4.0, 5.2, [6.4, 12.0, 1.6]),
    ("M8", 8.0, 13.0, 5.3, 6.8, [8.4, 16.0, 1.6]),
    ("M10", 10.0, 16.0, 6.4, 8.4, [10.5, 20.0, 2.0]),
    ("M12", 12.0, 18.0, 7.5, 10.8, [13.0, 24.0, 2.5]),
    ("M16", 16.0, 24.0, 10.0, 14.8, [17.0, 30.0, 3.0]),
];

/// The pins: each one's name (its diameter) and the shortest and the
/// longest it comes in (ISO 8734).
const PINS: [(&str, f64, f64, f64); 8] = [
    ("3", 3.0, 8.0, 30.0),
    ("4", 4.0, 10.0, 40.0),
    ("5", 5.0, 12.0, 50.0),
    ("6", 6.0, 12.0, 60.0),
    ("8", 8.0, 16.0, 80.0),
    ("10", 10.0, 20.0, 100.0),
    ("12", 12.0, 25.0, 100.0),
    ("16", 16.0, 30.0, 100.0),
];

/// The bearings: each one's name, bore, outside diameter and width
/// (ISO 15: the 60, 62 and the thin-section 618 and 619 series).
const BEARINGS: [(&str, f64, f64, f64); 18] = [
    ("608", 8.0, 22.0, 7.0),
    ("6000", 10.0, 26.0, 8.0),
    ("6001", 12.0, 28.0, 8.0),
    ("6200", 10.0, 30.0, 9.0),
    ("6201", 12.0, 32.0, 10.0),
    ("6202", 15.0, 35.0, 11.0),
    ("6204", 20.0, 47.0, 14.0),
    ("6205", 25.0, 52.0, 15.0),
    ("61801", 12.0, 21.0, 5.0),
    ("61802", 15.0, 24.0, 5.0),
    ("61804", 20.0, 32.0, 7.0),
    ("61805", 25.0, 37.0, 7.0),
    ("61806", 30.0, 42.0, 7.0),
    ("61807", 35.0, 47.0, 7.0),
    ("61808", 40.0, 52.0, 7.0),
    ("61809", 45.0, 58.0, 7.0),
    ("61810", 50.0, 65.0, 7.0),
    ("61905", 25.0, 42.0, 9.0),
];

/// A retaining ring: its name (the shaft's or the bore's diameter), the
/// diameter of its groove, the groove's width, the ring's thickness and
/// its radial wall. Grooves as DIN 471 and DIN 472 give them, which
/// Smalley's DNS and DNH spiral rings fit; the walls are about theirs.
type RetainingRing = (&'static str, f64, f64, f64, f64);

/// Spiral retaining rings for shafts (Smalley DNS, DIN 471 grooves).
const SHAFT_RINGS: [RetainingRing; 12] = [
    ("8", 7.6, 0.9, 0.8, 1.2),
    ("10", 9.6, 1.1, 1.0, 1.4),
    ("12", 11.5, 1.1, 1.0, 1.7),
    ("15", 14.3, 1.1, 1.0, 2.0),
    ("17", 16.2, 1.1, 1.0, 2.0),
    ("20", 19.0, 1.3, 1.2, 2.3),
    ("25", 23.9, 1.3, 1.2, 2.6),
    ("30", 28.6, 1.6, 1.5, 3.0),
    ("35", 33.0, 1.6, 1.5, 3.3),
    ("40", 37.5, 1.85, 1.75, 3.6),
    ("45", 42.5, 1.85, 1.75, 3.8),
    ("50", 47.0, 2.15, 2.0, 4.0),
];

/// Spiral retaining rings for bores (Smalley DNH, DIN 472 grooves).
const HOUSING_RINGS: [RetainingRing; 13] = [
    ("22", 23.0, 1.1, 1.0, 2.0),
    ("26", 27.2, 1.3, 1.2, 2.3),
    ("28", 29.4, 1.3, 1.2, 2.4),
    ("32", 33.7, 1.3, 1.2, 2.6),
    ("35", 37.0, 1.6, 1.5, 2.8),
    ("37", 39.0, 1.6, 1.5, 2.9),
    ("42", 44.5, 1.85, 1.75, 3.2),
    ("47", 49.5, 1.85, 1.75, 3.4),
    ("52", 55.0, 2.15, 2.0, 3.6),
    ("58", 61.0, 2.15, 2.0, 3.9),
    ("62", 65.0, 2.15, 2.0, 4.0),
    ("65", 68.0, 2.65, 2.5, 4.2),
    ("72", 75.0, 2.65, 2.5, 4.5),
];

/// O-rings: each one's name (`inside x cord`), its inside diameter and
/// its cord (ISO 3601-1, the metric sizes stocked most).
const O_RINGS: [(&str, f64, f64); 25] = [
    ("10x1.5", 10.0, 1.5),
    ("15x1.5", 15.0, 1.5),
    ("20x1.5", 20.0, 1.5),
    ("20x2", 20.0, 2.0),
    ("25x2", 25.0, 2.0),
    ("30x2", 30.0, 2.0),
    ("35x2", 35.0, 2.0),
    ("40x2", 40.0, 2.0),
    ("45x2", 45.0, 2.0),
    ("50x2", 50.0, 2.0),
    ("56x2", 56.0, 2.0),
    ("60x2", 60.0, 2.0),
    ("63x2", 63.0, 2.0),
    ("66x2", 66.0, 2.0),
    ("70x2", 70.0, 2.0),
    ("72x2", 72.0, 2.0),
    ("75x2", 75.0, 2.0),
    ("80x2", 80.0, 2.0),
    ("80x2.5", 80.0, 2.5),
    ("90x2.5", 90.0, 2.5),
    ("95x2.5", 95.0, 2.5),
    ("100x2.5", 100.0, 2.5),
    ("100x3", 100.0, 3.0),
    ("110x3", 110.0, 3.0),
    ("120x3", 120.0, 3.0),
];

/// The groove of an O-ring of cord `cord` sealing between two flat faces
/// (ISO 3601-2, static axial): its depth and its width.
fn face_groove(cord: f64) -> (f64, f64) {
    // About three quarters of the cord deep (a quarter squeezed), and
    // wide enough for what it swells to.
    match cord {
        c if c <= 1.5 => (1.1, 2.0),
        c if c <= 2.0 => (1.5, 2.7),
        c if c <= 2.5 => (1.9, 3.4),
        _ => (2.3, 4.0),
    }
}

/// The groove an O-ring of `size` sits in between two flat faces: its
/// depth and its width (ISO 3601-2, static axial); the groove's inside
/// diameter is the ring's.
pub fn o_ring_groove(size: &str) -> Option<(f64, f64)> {
    o_ring(size).ok().map(|(_, cord)| face_groove(cord))
}

/// An O-ring's inside diameter and cord.
fn o_ring(size: &str) -> anyhow::Result<(f64, f64)> {
    O_RINGS
        .iter()
        .find(|r| r.0 == size)
        .map(|r| (r.1, r.2))
        .with_context(|| format!("there is no O-ring {size:?}"))
}

/// Radial shaft seals: each one's name (`bore x outside x width`), its
/// bore (the shaft it runs on), its outside diameter and its width (DIN
/// 3760; 59x68x5, 84x94x5 and 110x122x6 are seals of
/// strain wave gear units of three sizes).
const SHAFT_SEALS: [(&str, f64, f64, f64); 18] = [
    ("20x32x7", 20.0, 32.0, 7.0),
    ("25x35x7", 25.0, 35.0, 7.0),
    ("25x40x7", 25.0, 40.0, 7.0),
    ("30x42x7", 30.0, 42.0, 7.0),
    ("35x47x7", 35.0, 47.0, 7.0),
    ("40x52x7", 40.0, 52.0, 7.0),
    ("45x62x8", 45.0, 62.0, 8.0),
    ("50x65x8", 50.0, 65.0, 8.0),
    ("55x70x8", 55.0, 70.0, 8.0),
    ("59x68x5", 59.0, 68.0, 5.0),
    ("60x75x8", 60.0, 75.0, 8.0),
    ("65x85x10", 65.0, 85.0, 10.0),
    ("70x90x10", 70.0, 90.0, 10.0),
    ("75x95x10", 75.0, 95.0, 10.0),
    ("80x100x10", 80.0, 100.0, 10.0),
    ("84x94x5", 84.0, 94.0, 5.0),
    ("100x120x12", 100.0, 120.0, 12.0),
    ("110x122x6", 110.0, 122.0, 6.0),
];

/// A shaft seal's bore, outside diameter and width.
fn shaft_seal(size: &str) -> anyhow::Result<(f64, f64, f64)> {
    SHAFT_SEALS
        .iter()
        .find(|r| r.0 == size)
        .map(|r| (r.1, r.2, r.3))
        .with_context(|| format!("there is no shaft seal {size:?}"))
}

/// The groove a retaining ring of `kind` and `size` sits in: its
/// diameter and its width, to cut into the shaft or the bore.
pub fn ring_groove(kind: StandardKind, size: &str) -> Option<(f64, f64)> {
    retaining_ring(kind, size).ok().map(|r| (r.1, r.2))
}

/// The row of the table of `kind`'s retaining rings for `size`.
fn retaining_ring(kind: StandardKind, size: &str) -> anyhow::Result<RetainingRing> {
    let table: &[RetainingRing] = match kind {
        StandardKind::ShaftRing => &SHAFT_RINGS,
        StandardKind::HousingRing => &HOUSING_RINGS,
        _ => anyhow::bail!("a {} is no retaining ring", kind.label().to_lowercase()),
    };
    table
        .iter()
        .find(|r| r.0 == size)
        .copied()
        .with_context(|| format!("there is no {} {size:?}", kind.label().to_lowercase()))
}

impl StandardKind {
    /// Every kind.
    pub const ALL: [StandardKind; 38] = [
        StandardKind::HexScrew,
        StandardKind::SocketScrew,
        StandardKind::CountersunkScrew,
        StandardKind::HexNut,
        StandardKind::Washer,
        StandardKind::DowelPin,
        StandardKind::Bearing,
        StandardKind::ShaftRing,
        StandardKind::HousingRing,
        StandardKind::ORing,
        StandardKind::ShaftSeal,
        StandardKind::Outrunner,
        StandardKind::CanMotor,
        StandardKind::GearMotor,
        StandardKind::Stepper,
        StandardKind::Servo,
        StandardKind::Actuator,
        StandardKind::SpeedController,
        StandardKind::MotorDriver,
        StandardKind::LipoPack,
        StandardKind::BatteryCell,
        StandardKind::BatteryHolder,
        StandardKind::Converter,
        StandardKind::Supply,
        StandardKind::ControllerBoard,
        StandardKind::FlightController,
        StandardKind::RadioModule,
        StandardKind::SensorBoard,
        StandardKind::Detector,
        StandardKind::Display,
        StandardKind::Signal,
        StandardKind::Propeller,
        StandardKind::BoatPropeller,
        StandardKind::Wheel,
        StandardKind::Linkage,
        StandardKind::Drivetrain,
        StandardKind::Marine,
        StandardKind::Fitting,
    ];

    /// What it is called.
    pub fn label(self) -> &'static str {
        if let Some(group) = group(self) {
            return group.label;
        }
        match self {
            StandardKind::HexScrew => "Hexagon head screw",
            StandardKind::SocketScrew => "Socket head cap screw",
            StandardKind::CountersunkScrew => "Socket countersunk head screw",
            StandardKind::HexNut => "Hexagon nut",
            StandardKind::Washer => "Plain washer",
            StandardKind::DowelPin => "Dowel pin",
            StandardKind::Bearing => "Deep groove ball bearing",
            StandardKind::ShaftRing => "Spiral retaining ring for shafts",
            StandardKind::HousingRing => "Spiral retaining ring for bores",
            StandardKind::ORing => "O-ring",
            // (The others are components.)
            _ => "Radial shaft seal",
        }
    }

    /// The standard that gives its sizes.
    pub fn norm(self) -> &'static str {
        if let Some(group) = group(self) {
            return group.norm;
        }
        match self {
            StandardKind::HexScrew => "ISO 4017",
            StandardKind::SocketScrew => "ISO 4762",
            StandardKind::CountersunkScrew => "ISO 10642",
            StandardKind::HexNut => "ISO 4032",
            StandardKind::Washer => "ISO 7089",
            StandardKind::DowelPin => "ISO 8734",
            StandardKind::Bearing => "ISO 15",
            StandardKind::ShaftRing => "Smalley DNS",
            StandardKind::HousingRing => "Smalley DNH",
            StandardKind::ORing => "ISO 3601-1",
            _ => "DIN 3760 AS",
        }
    }

    /// What a parts list calls one of size `size` (a screw `length`
    /// long): `Socket head cap screw ISO 4762 M5×16`, `Deep groove ball
    /// bearing 6204`.
    pub fn designation(self, size: &str, length: f64) -> String {
        if let Some(group) = group(self) {
            return format!("{} {size}", group.label);
        }
        match self {
            StandardKind::Bearing => format!("{} {size}", self.label()),
            StandardKind::ShaftRing | StandardKind::HousingRing => {
                format!("{} {}-{size}", self.label(), self.norm())
            }
            StandardKind::ORing | StandardKind::ShaftSeal => {
                format!(
                    "{} {} {}",
                    self.label(),
                    self.norm(),
                    size.replace('x', "×")
                )
            }
            _ if self.long() => format!("{} {} {size}×{length}", self.label(), self.norm()),
            _ => format!("{} {} {size}", self.label(), self.norm()),
        }
    }

    /// How a section treats it (ISO 128-50): a screw or a pin cut along
    /// its axis is drawn whole; a nut, a washer and a bearing's rings are
    /// cut.
    pub fn sectioned(self) -> workpiece_core::world::Sectioned {
        match self.family() {
            Family::Screws | Family::Pins => {
                workpiece_core::world::Sectioned::WholeAlong(Point3::Z)
            }
            _ => workpiece_core::world::Sectioned::Cut,
        }
    }

    /// What it is, to look for it by.
    pub fn family(self) -> Family {
        if let Some(group) = group(self) {
            return group.family;
        }
        match self {
            StandardKind::HexScrew | StandardKind::SocketScrew | StandardKind::CountersunkScrew => {
                Family::Screws
            }
            StandardKind::HexNut => Family::Nuts,
            StandardKind::Washer => Family::Washers,
            StandardKind::DowelPin => Family::Pins,
            StandardKind::Bearing => Family::Bearings,
            StandardKind::ShaftRing | StandardKind::HousingRing => Family::Rings,
            _ => Family::Seals,
        }
    }

    /// Whether it has a length to choose: a screw's, under its head; a
    /// pin's.
    pub fn long(self) -> bool {
        matches!(self.family(), Family::Screws | Family::Pins)
    }

    /// The sizes it comes in, by name.
    pub fn sizes(self) -> Vec<&'static str> {
        if let Some(group) = group(self) {
            return (group.sizes)();
        }
        match self {
            StandardKind::Bearing => BEARINGS.iter().map(|b| b.0).collect(),
            StandardKind::DowelPin => PINS.iter().map(|p| p.0).collect(),
            StandardKind::ShaftRing => SHAFT_RINGS.iter().map(|r| r.0).collect(),
            StandardKind::HousingRing => HOUSING_RINGS.iter().map(|r| r.0).collect(),
            StandardKind::ORing => O_RINGS.iter().map(|r| r.0).collect(),
            StandardKind::ShaftSeal => SHAFT_SEALS.iter().map(|r| r.0).collect(),
            StandardKind::CountersunkScrew => COUNTERSUNK.iter().map(|r| r.0).collect(),
            _ => THREADS.iter().map(|t| t.0).collect(),
        }
    }

    /// Where it naturally sits, in its own coordinates: on its axis, z
    /// into it — a screw's or a bolt's bearing ring under its head, a
    /// nut's or a washer's face, a pin's end, a bearing's or a retaining
    /// ring's side face, an O-ring's flat side, a shaft seal's back (the
    /// side its lip turns away from). Put
    /// against a face (or the rim of a hole in one) z along that face's
    /// normal, it stands on the face, concentric with the hole: a screw
    /// with its head on the face and its shank in the hole.
    pub fn seat(self) -> workpiece_core::Pose {
        // (Each stands on its xy plane; the ring under a screw's head is
        // in it. What is mounted from below — a motor by its flange, a
        // servo by its ears — has it there.)
        workpiece_core::Pose::IDENTITY
    }

    /// What a file calls it: `Outrunner`.
    pub fn name(self) -> String {
        format!("{self:?}")
    }

    /// The kind a file calls `name`.
    pub fn named(name: &str) -> Option<StandardKind> {
        StandardKind::ALL.into_iter().find(|k| k.name() == name)
    }

    /// Whether it is wired up: it, or some of its sizes, has ports.
    pub fn wired(self) -> bool {
        // (Of the boats' parts, a thruster.)
        self == StandardKind::Marine
            || matches!(
                self.family(),
                Family::Motors
                    | Family::Servos
                    | Family::MotorControl
                    | Family::Batteries
                    | Family::Power
                    | Family::Boards
                    | Family::Radio
                    | Family::Sensors
                    | Family::Signals
            )
    }

    /// How it is held at its seat: concentric with what it goes onto and
    /// against it, free to turn about its axis (as a screw is turned in).
    pub fn seated(self) -> JointKind {
        JointKind::Revolute
    }
}

/// The name of the frame a standard part has at its seat.
pub const SEAT: &str = "seat";

/// The mate a standard part of `kind` starts with: its seat, the
/// reference on what it goes onto still to pick.
pub fn seat_mate(kind: StandardKind) -> Mating {
    Mating {
        with: Some(Anchor {
            instance: Vec::new(),
            source: workpiece_core::Source::Datum(SEAT.into()),
            snap: Snap::Datum,
        }),
        kind: kind.seated(),
        ..Mating::default()
    }
}

/// The solid an outline sweeps straight up z from `from` to `to`.
fn column(id: &str, outline: &(Sides, Weighted), from: f64, to: f64) -> anyhow::Result<Solid> {
    let path = Curve3::line(Point3::new(0.0, 0.0, from), Point3::new(0.0, 0.0, to))?;
    let at = steady(&outline.1);
    let outline = Outline {
        sides: outline.0.clone(),
        at: &at,
    };
    swept(
        id,
        &outline,
        &path,
        path.domain(),
        Point3::Y,
        (to - from).abs() * 4.0,
    )
}

/// A hexagon `flats` wide across its flats.
fn hexagon(flats: f64) -> (Sides, Weighted) {
    let radius = flats / 3.0_f64.sqrt();
    let corners: Vec<Point2> = (0..6)
        .map(|k| from_angle(TAU * f64::from(k) / 6.0) * radius)
        .collect();
    polygon(&corners)
}

/// The ring between the diameters `bore` and `outside`, `height` high.
fn ring(id: &str, bore: f64, outside: f64, height: f64) -> anyhow::Result<Solid> {
    let disk = column(id, &circle(Point2::ZERO, outside / 2.0), 0.0, height)?;
    let hole = column(
        &format!("{id}/bore"),
        &circle(Point2::ZERO, bore / 2.0),
        -height,
        height * 2.0,
    )?;
    Ok(combine(Op::Cut, &disk, &hole)?.solid)
}

/// A pin's diameter.
fn pin(size: &str) -> anyhow::Result<f64> {
    PINS.iter()
        .find(|p| p.0 == size)
        .map(|p| p.1)
        .with_context(|| format!("there is no pin {size:?}"))
}

/// The bodies of the part of `kind` and `size` (see [`standard`]), each
/// with its name: one, called `id` (of a shaft seal in [`Detail::Full`]
/// its garter spring `id/spring` as well); of a bearing, its outer ring `id`
/// and its inner ring `id/inner` (cut, each hatched its own way), and in
/// [`Detail::Full`] its balls `id/ball/<k>` and its seals `id/seal/a`
/// and `id/seal/b` as well.
pub fn bodies(
    id: &str,
    kind: StandardKind,
    size: &str,
    length: f64,
    detail: Detail,
) -> anyhow::Result<Vec<(Solid, String)>> {
    if kind == StandardKind::ShaftSeal && detail == Detail::Full {
        let (bore, outside, width) = shaft_seal(size)?;
        return Ok(vec![
            (lip_seal(id, bore, outside, width)?, id.to_owned()),
            garter_spring(id, bore, outside, width)?,
        ]);
    }
    if kind != StandardKind::Bearing {
        return Ok(vec![(standard(id, kind, size, length)?, id.to_owned())]);
    }
    let (bore, outside, width) = bearing(size)?;
    if detail == Detail::Full {
        return full_bearing(id, bore, outside, width);
    }
    // (Each ring a third of the section high; the balls between them
    // are not drawn.)
    let wall = (outside - bore) / 2.0 * 0.36;
    let inner = format!("{id}/inner");
    Ok(vec![
        (
            ring(id, outside - 2.0 * wall, outside, width)?,
            id.to_owned(),
        ),
        (ring(&inner, bore, bore + 2.0 * wall, width)?, inner),
    ])
}

/// One corner of an outline turned about z, in (radius, height), and
/// how it goes on to the next corner: straight, or on an arc about a
/// centre (counter-clockwise in (radius, height), or not).
pub(crate) type Corner = (Point2, Option<(Point2, bool)>);

/// The arc about `centre` from `start` to `end`, counter-clockwise in
/// the plane or clockwise, on `[0, 1]`.
pub(crate) fn arc(centre: Point2, start: Point2, end: Point2, ccw: bool) -> anyhow::Result<Curve2> {
    let angle = |p: Point2| libm::atan2(p.y - centre.y, p.x - centre.x);
    let (a0, a1) = (angle(start), angle(end));
    let radius = start.distance(centre);
    let (from, sweep) = if ccw {
        (a0, (a1 - a0).rem_euclid(TAU))
    } else {
        (a1, (a0 - a1).rem_euclid(TAU))
    };
    anyhow::ensure!(sweep > 1e-9, "an arc that turns through nothing");
    let (points, knots) = workpiece_shape::arcs::arc_form(sweep);
    let (c, s) = (libm::cos(from), libm::sin(from));
    let (points, weights): (Vec<Point2>, Vec<f64>) = points
        .into_iter()
        .map(|(p, w)| {
            let turned = Point2::new(p.x * c - p.y * s, p.x * s + p.y * c);
            (centre + turned * radius, w)
        })
        .unzip();
    let made = Curve2::new(2, knots, points, Some(weights))?;
    Ok(if ccw { made } else { made.reversed() })
}

/// The solid that turning the closed outline `corners` about z makes.
pub(crate) fn turned(id: &str, corners: &[Corner]) -> anyhow::Result<Solid> {
    // The plane through z with x across it: (radius, height) is
    // radius × x + height × z.
    let plane = DatumPlane::new(Point3::ZERO, -Point3::Y, Point3::X)?;
    let mut profile = Profile::new(plane);
    let n = corners.len();
    let mut area = 0.0;
    for (k, &(p, how)) in corners.iter().enumerate() {
        let next = corners[(k + 1) % n].0;
        area += p.x * next.y - next.x * p.y;
        profile.vertices.push(ProfileVertex {
            name: format!("v{k}"),
            point: p,
            tolerance: 1e-9,
        });
        let curve = match how {
            None => Curve2::line(p, next)?,
            Some((centre, ccw)) => arc(centre, p, next, ccw)?,
        };
        profile.edges.push(ProfileEdge {
            name: format!("e{k}"),
            entity: format!("e{k}"),
            span: (0.0, 1.0),
            curve,
            t0: 0.0,
            t1: 1.0,
            start: k,
            end: (k + 1) % n,
            tolerance: 1e-9,
        });
    }
    let walk: Vec<(usize, bool)> = (0..n).map(|k| (k, false)).collect();
    profile.regions.push(ProfileRegion {
        outer: walk.clone(),
        holes: Vec::new(),
        area: area / 2.0,
    });
    let turn = Turn {
        origin: Point3::ZERO,
        axis: Point3::Z,
    };
    let mut scratch = Topo::new();
    let body = sweep::revolve(
        &mut scratch,
        id,
        &profile,
        &[walk],
        true,
        turn,
        (0.0, TAU),
        Make::Solid,
    )?;
    Ok(workpiece_boolean::read(&scratch, body)?)
}

/// A deep groove ball bearing of `bore`, `outside` and `width` drawn
/// whole: both rings with their raceways, the balls, and a seal at each
/// side in a recess of the outer ring (2RS), its lip on the inner ring.
/// The proportions are a catalogue's usual ones: balls 0.3 of the
/// section, raceways 0.52 of a ball, shoulders 0.3 of a ball off the
/// pitch circle.
fn full_bearing(
    id: &str,
    bore: f64,
    outside: f64,
    width: f64,
) -> anyhow::Result<Vec<(Solid, String)>> {
    let ball = 0.3 * (outside - bore);
    let pitch = (bore + outside) / 4.0; // the pitch circle's radius
    let middle = width / 2.0;
    let groove = 0.52 * ball;
    // (The raceways a hair wider than the ball, so that it only touches
    // them.)
    let (outer_centre, inner_centre) = (pitch - 0.02 * ball + 0.005, pitch + 0.02 * ball - 0.005);
    let (outer_land, inner_land) = (pitch + 0.3 * ball, pitch - 0.3 * ball);
    let half = |land: f64, centre: f64| (groove * groove - (land - centre).powi(2)).sqrt();
    let (go, gi) = (
        half(outer_land, outer_centre),
        half(inner_land, inner_centre),
    );
    // The seals: in a recess of the outer ring, set in from each side.
    let (inset, seal) = (0.06 * width, (0.1 * width).max(0.4));
    let recess = pitch + 0.42 * ball;
    let p = Point2::new;
    let outer = turned(
        id,
        &[
            (p(outside / 2.0, 0.0), None),
            (p(outside / 2.0, width), None),
            (p(recess, width), None),
            (p(recess, width - inset - seal), None),
            (p(outer_land, width - inset - seal), None),
            (
                p(outer_land, middle + go),
                Some((p(outer_centre, middle), false)),
            ),
            (p(outer_land, middle - go), None),
            (p(outer_land, inset + seal), None),
            (p(recess, inset + seal), None),
            (p(recess, 0.0), None),
        ],
    )?;
    let inner_id = format!("{id}/inner");
    let inner = turned(
        &inner_id,
        &[
            (p(bore / 2.0, 0.0), None),
            (p(inner_land, 0.0), None),
            (
                p(inner_land, middle - gi),
                Some((p(inner_centre, middle), false)),
            ),
            (p(inner_land, middle + gi), None),
            (p(inner_land, width), None),
            (p(bore / 2.0, width), None),
        ],
    )?;
    let mut all = vec![(outer, id.to_owned()), (inner, inner_id)];
    // The balls, as many as go round the pitch circle half a ball apart.
    let count = (TAU * pitch / (1.5 * ball)).floor().max(3.0) as usize;
    for k in 0..count {
        let at = from_angle(TAU * k as f64 / count as f64) * pitch;
        let name = format!("{id}/ball/{k}");
        let sphere = turned(
            &name,
            &[
                (p(0.0, -ball / 2.0), Some((p(0.0, 0.0), true))),
                (p(0.0, ball / 2.0), None),
            ],
        )?;
        all.push((
            sphere.moved(&|q| q + Point3::new(at.x, at.y, middle))?,
            name,
        ));
    }
    // The seals: from just off the inner ring's shoulder (their lip) out
    // to the recess.
    for (side, from) in [("a", inset), ("b", width - inset - seal)] {
        let name = format!("{id}/seal/{side}");
        let disk = ring(&name, 2.0 * inner_land + 0.1, 2.0 * recess, seal)?;
        all.push((disk.moved(&|q| q + Point3::new(0.0, 0.0, from))?, name));
    }
    Ok(all)
}

/// A spiral retaining ring of `kind` and `size` as it sits in its
/// groove, standing on the xy plane: a flat ring as thick as the ring,
/// with the notch its end is taken out by.
fn retaining(id: &str, kind: StandardKind, size: &str) -> anyhow::Result<Solid> {
    let (_, groove, _, thickness, wall) = retaining_ring(kind, size)?;
    let (from, to) = if kind == StandardKind::ShaftRing {
        (groove, groove + 2.0 * wall)
    } else {
        (groove - 2.0 * wall, groove)
    };
    let body = ring(id, from, to, thickness)?;
    // The notch: at the free edge (the outside of a shaft's ring, the
    // inside of a bore's), 0.4 of the wall deep.
    let (notch, deep) = ((0.4 * wall).min(1.0), 0.4 * wall);
    let edge = if kind == StandardKind::ShaftRing {
        to / 2.0 - deep
    } else {
        from / 2.0 - 0.01
    };
    let cutter = workpiece_boolean::block(
        &format!("{id}/notch"),
        Point3::new(edge, -notch / 2.0, -thickness),
        [Point3::X, Point3::Y, Point3::Z],
        [deep + 0.01, notch, 3.0 * thickness],
    )?;
    Ok(combine(Op::Cut, &body, &cutter)?.solid)
}

/// An O-ring of `inside` diameter and `cord`, round, lying on the xy
/// plane about z.
fn o_ring_solid(id: &str, inside: f64, cord: f64) -> anyhow::Result<Solid> {
    let (centre, r) = ((inside + cord) / 2.0, cord / 2.0);
    let p = Point2::new;
    turned(
        id,
        &[
            (p(centre, 0.0), Some((p(centre, r), true))),
            (p(centre, cord), Some((p(centre, r), true))),
        ],
    )
}

/// A radial shaft seal's rubber body (DIN 3760 form AS), its back on
/// the xy plane and its oil side up z: the outside rubber covered, the
/// sealing lip touching the `bore` 0.62 of the width up, a dust lip at
/// the back clear of it, and in front of the lip the recess its spring
/// sits in.
fn lip_seal(id: &str, bore: f64, outside: f64, width: f64) -> anyhow::Result<Solid> {
    let (r, h, b) = (bore / 2.0, (outside - bore) / 2.0, width);
    let p = |across: f64, up: f64| Point2::new(r + across * h, up * b);
    turned(
        id,
        &[
            (Point2::new(outside / 2.0, 0.0), None),
            (Point2::new(outside / 2.0, b), None),
            (p(0.72, 1.0), None),
            (p(0.72, 0.45), None),
            (p(0.42, 0.45), None),
            (p(0.42, 0.80), None),
            (p(0.20, 0.92), None),
            (p(0.0, 0.62), None),
            (p(0.18, 0.38), None),
            (p(0.30, 0.30), None),
            (p(0.12, 0.12), None),
            (p(0.08, 0.0), None),
        ],
    )
}

/// A shaft seal's garter spring, `id/spring`: a coil drawn as the ring
/// it makes, in the recess in front of the sealing lip.
fn garter_spring(id: &str, bore: f64, outside: f64, width: f64) -> anyhow::Result<(Solid, String)> {
    let h = (outside - bore) / 2.0;
    let wire = 0.12 * h; // the coil's radius
    let name = format!("{id}/spring");
    let spring = o_ring_solid(&name, bore + 2.0 * 0.43 * h, 2.0 * wire)?;
    let up = 0.65 * width - wire;
    Ok((spring.moved(&|q| q + Point3::new(0.0, 0.0, up))?, name))
}

/// A bearing's bore, outside diameter and width.
fn bearing(size: &str) -> anyhow::Result<(f64, f64, f64)> {
    let &(_, bore, outside, width) = BEARINGS
        .iter()
        .find(|b| b.0 == size)
        .with_context(|| format!("there is no bearing {size:?}"))?;
    Ok((bore, outside, width))
}

/// The part of `kind` and `size` (a screw `length` long under its
/// head, a pin `length` long) as one solid on the xy plane, about z: a
/// screw's head above the plane and its shank below, anything else
/// standing on it (a bearing as one ring from its bore to its outside).
pub fn standard(id: &str, kind: StandardKind, size: &str, length: f64) -> anyhow::Result<Solid> {
    let thread = || {
        THREADS
            .iter()
            .find(|t| t.0 == size)
            .with_context(|| format!("there is no thread size {size:?}"))
    };
    match kind {
        StandardKind::HexScrew => {
            let &(_, d, flats, head, ..) = thread()?;
            anyhow::ensure!(length > 0.0, "a screw has some length");
            let head = column(&format!("{id}/head"), &hexagon(flats), 0.0, head)?;
            let shank = column(
                &format!("{id}/shank"),
                &circle(Point2::ZERO, d / 2.0),
                -length,
                0.0,
            )?;
            Ok(combine(Op::Union, &head, &shank)?.solid)
        }
        StandardKind::SocketScrew => {
            let &(_, d, ..) = thread()?;
            anyhow::ensure!(length > 0.0, "a screw has some length");
            let head = circle(Point2::ZERO, socket_head(d) / 2.0);
            let head = column(&format!("{id}/head"), &head, 0.0, d)?;
            let shank = column(
                &format!("{id}/shank"),
                &circle(Point2::ZERO, d / 2.0),
                -length,
                0.0,
            )?;
            Ok(combine(Op::Union, &head, &shank)?.solid)
        }
        StandardKind::CountersunkScrew => {
            let &(_, d, ..) = thread()?;
            let across = countersunk_head(size)
                .with_context(|| format!("there is no countersunk screw {size}"))?;
            let deep = (across - d) / 2.0;
            anyhow::ensure!(length > deep, "a countersunk screw is longer than its head");
            let at = |r: f64, z: f64| (Point2::new(r, z), None);
            let corners = [
                at(0.0, -length),
                at(d / 2.0, -length),
                at(d / 2.0, -deep),
                at(across / 2.0, 0.0),
                at(0.0, 0.0),
            ];
            turned(id, &corners)
        }
        StandardKind::HexNut => {
            let &(_, d, flats, _, height, _) = thread()?;
            let body = column(id, &hexagon(flats), 0.0, height)?;
            let hole = column(
                &format!("{id}/bore"),
                &circle(Point2::ZERO, d / 2.0),
                -height,
                height * 2.0,
            )?;
            Ok(combine(Op::Cut, &body, &hole)?.solid)
        }
        StandardKind::Washer => {
            let &(.., [bore, outside, height]) = thread()?;
            ring(id, bore, outside, height)
        }
        StandardKind::DowelPin => {
            anyhow::ensure!(length > 0.0, "a pin has some length");
            column(id, &circle(Point2::ZERO, pin(size)? / 2.0), 0.0, length)
        }
        StandardKind::Bearing => {
            let (bore, outside, width) = bearing(size)?;
            ring(id, bore, outside, width)
        }
        StandardKind::ShaftRing | StandardKind::HousingRing => retaining(id, kind, size),
        StandardKind::ORing => {
            let (inside, cord) = o_ring(size)?;
            o_ring_solid(id, inside, cord)
        }
        StandardKind::ShaftSeal => {
            let (bore, outside, width) = shaft_seal(size)?;
            lip_seal(id, bore, outside, width)
        }
        _ => anyhow::bail!(
            "a {} is made of several bodies",
            kind.label().to_lowercase()
        ),
    }
}

/// How high a hexagon nut of thread `size` is (ISO 4032).
pub fn nut_height(size: &str) -> Option<f64> {
    THREADS.iter().find(|t| t.0 == size).map(|t| t.4)
}

/// How wide and how thick a plain washer for thread `size` is (ISO 7089).
pub fn washer_size(size: &str) -> Option<(f64, f64)> {
    let washer = THREADS.iter().find(|t| t.0 == size)?.5;
    Some((washer[1], washer[2]))
}

/// How wide the head of a screw of `kind` and thread `size` is where it
/// bears: a hexagon across its flats, a countersunk head at its rim.
pub fn head_width(kind: StandardKind, size: &str) -> Option<f64> {
    let thread = THREADS.iter().find(|t| t.0 == size)?;
    match kind {
        StandardKind::HexScrew => Some(thread.2),
        StandardKind::SocketScrew => Some(socket_head(thread.1)),
        StandardKind::CountersunkScrew => countersunk_head(size),
        _ => None,
    }
}

/// How wide a countersunk head of thread `size` is (see [`COUNTERSUNK`]).
fn countersunk_head(size: &str) -> Option<f64> {
    COUNTERSUNK.iter().find(|c| c.0 == size).map(|c| c.1)
}

/// The part of `kind` and `size` (`length` long, if it has a length to
/// choose) as a world of its own, about its own origin: its bodies called
/// after `id` and how they look, its seat, its ports and its frames.
pub fn world_of(
    id: &str,
    kind: StandardKind,
    size: &str,
    length: f64,
    detail: Detail,
) -> anyhow::Result<workpiece_core::World> {
    if kind.long() {
        anyhow::ensure!(
            lengths(size).contains(&length),
            "a {} {size} does not come {length} long",
            kind.label().to_lowercase(),
        );
    }
    // Of steel, as fasteners and bearings are; called in a parts list by
    // its designation.
    // (O-rings and shaft seals are rubber, but for a seal's spring; each
    // body of a component says what it is of.)
    let material = match kind.family() {
        Family::Seals => Some("Rubber"),
        _ if group(kind).is_some() => None,
        _ => Some("Steel"),
    };
    let mut world = workpiece_core::World {
        material: material.map(Into::into),
        designation: Some(kind.designation(size, length)),
        sectioned: kind.sectioned(),
        ..workpiece_core::World::new()
    };
    let mut frames = vec![(SEAT.to_owned(), kind.seat())];
    if let Some(group) = group(kind) {
        let kit = components::component(group, id, size)?;
        for (solid, name, look) in kit.bodies {
            workpiece_boolean::write(&mut world.topo, &solid, &name)?;
            world.looks.insert(name, look);
        }
        world.ports.extend(kit.ports);
        frames.extend(kit.frames);
    } else {
        for (solid, name) in bodies(id, kind, size, length, detail)? {
            workpiece_boolean::write(&mut world.topo, &solid, &name)?;
            // (A bearing's seals are rubber.)
            let look = if name.contains("/seal/") {
                Some("Rubber")
            } else if name.ends_with("/spring") {
                Some("Steel")
            } else {
                None
            };
            if let Some(material) = look {
                world.looks.insert(
                    name,
                    workpiece_core::world::Look {
                        material: Some(material.into()),
                        ..Default::default()
                    },
                );
            }
        }
    }
    // Where it sits, as a frame of its own: what its first mate starts
    // at; and the frames of its holes and its shaft.
    for (name, pose) in frames {
        world.datums.insert(
            name,
            workpiece_core::world::Datum::Frame(workpiece_core::world::DatumFrame::from_pose(
                pose,
            )?),
        );
    }
    // Known by what it is (and the names its id gives its bodies), as a
    // part an engine builds is by its stamp: what is drawn and picked of
    // it is kept, not made again for every screw of an assembly with
    // every frame.
    {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (
            "standard part",
            id,
            kind.designation(size, length),
            format!("{detail:?}"),
        )
            .hash(&mut h);
        world.stamp = h.finish().max(1);
    }
    Ok(world)
}

/// The ports of the part of `kind` and `size`, by name.
pub fn ports_of(
    kind: StandardKind,
    size: &str,
) -> std::collections::BTreeMap<String, workpiece_core::world::Port> {
    group(kind)
        .and_then(|group| components::component(group, "part", size).ok())
        .map(|kit| kit.ports.into_iter().collect())
        .unwrap_or_default()
}

/// The lengths screws come in (ISO 4017, ISO 4762), in millimetres.
const LENGTHS: [f64; 24] = [
    6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 65.0, 70.0,
    80.0, 90.0, 100.0, 110.0, 120.0, 130.0, 140.0, 150.0,
];

/// The shortest and the longest screw of each thread size (ISO 4017;
/// socket head cap screws come in these too).
const LENGTH_RANGES: [(&str, f64, f64); 9] = [
    ("M2.5", 6.0, 25.0),
    ("M3", 6.0, 30.0),
    ("M4", 8.0, 40.0),
    ("M5", 10.0, 50.0),
    ("M6", 12.0, 60.0),
    ("M8", 16.0, 80.0),
    ("M10", 20.0, 100.0),
    ("M12", 25.0, 120.0),
    ("M16", 30.0, 150.0),
];

/// The lengths a screw of thread `size`, or a pin of that diameter,
/// comes in: those of the standard between its shortest and its
/// longest.
pub fn lengths(size: &str) -> Vec<f64> {
    let screw = LENGTH_RANGES
        .iter()
        .find(|r| r.0 == size)
        .map(|r| (r.1, r.2));
    let pin = PINS.iter().find(|p| p.0 == size).map(|p| (p.2, p.3));
    let Some((shortest, longest)) = screw.or(pin) else {
        return Vec::new();
    };
    LENGTHS
        .iter()
        .copied()
        .filter(|l| *l >= shortest && *l <= longest)
        .collect()
}

/// One part of the catalogue: its kind, its size and, for a screw, its
/// length.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// What kind of part.
    pub kind: StandardKind,
    /// Its size.
    pub size: &'static str,
    /// A screw's or a pin's length; nothing else has one.
    pub length: Option<f64>,
}

impl Entry {
    /// What it looks like, for a list of them: as it is placed.
    pub fn modelled(&self) -> Modelled {
        let entry = self.clone();
        Modelled {
            key: self.label(),
            make: std::sync::Arc::new(move || {
                let length = entry.length.unwrap_or_default();
                world_of("part", entry.kind, entry.size, length, Detail::default())
            }),
        }
    }

    /// What it is called in the catalogue: `Hexagon head screw M6 × 20
    /// · ISO 4017`.
    pub fn label(&self) -> String {
        let (kind, norm) = (self.kind.label(), self.kind.norm());
        match self.length {
            Some(length) => format!("{kind} {} × {length} · {norm}", self.size),
            // (With what a component is used in, to be found by.)
            None if let Some(group) = group(self.kind) => {
                format!("{kind} {} · {norm} · {}", self.size, group.used)
            }
            None => format!("{kind} {} · {norm}", self.size),
        }
    }
}

/// Every part of the catalogue, kind by kind and size by size.
pub fn catalogue() -> Vec<Entry> {
    let mut all = Vec::new();
    for kind in StandardKind::ALL {
        for size in kind.sizes() {
            if kind.long() {
                all.extend(lengths(size).into_iter().map(|length| Entry {
                    kind,
                    size,
                    length: Some(length),
                }));
            } else {
                all.push(Entry {
                    kind,
                    size,
                    length: None,
                });
            }
        }
    }
    all
}

/// What of the catalogue shows while a standard part is chosen: only
/// one family of parts, only one size. Not kept with the part.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Filter {
    /// The only family that shows; all of them while `None`.
    pub family: Option<Family>,
    /// The only size that shows; every size while `None`.
    pub size: Option<String>,
    /// How many times its going in was asked to be shown: each time it
    /// is, it is played again.
    pub previews: u32,
}

impl Filter {
    /// Whether `entry` shows.
    pub fn takes(&self, entry: &Entry) -> bool {
        self.family.is_none_or(|f| entry.kind.family() == f)
            && self.size.as_deref().is_none_or(|s| entry.size == s)
    }

    /// The sizes to filter by: those of the family that shows, each
    /// once.
    fn sizes(&self) -> Vec<&'static str> {
        let mut sizes = Vec::new();
        for kind in StandardKind::ALL {
            if self.family.is_none_or(|f| kind.family() == f) {
                for size in kind.sizes() {
                    if !sizes.contains(&size) {
                        sizes.push(size);
                    }
                }
            }
        }
        sizes
    }
}

/// Which part it is, and how it is held where it is put.
#[derive(
    Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, workpiece_core::Arguments,
)]
#[serde(default)]
pub struct StandardPartArgs {
    /// What kind of part.
    #[arg(hidden)]
    pub kind: StandardKind,
    /// Its size, as the standard names it: `M6`, `608`.
    #[arg(hidden)]
    pub size: String,
    /// A screw's length under its head (a pin's length), in
    /// millimetres: one of those its size comes in.
    #[arg(hidden)]
    pub length: f64,
    /// How much of it is drawn: a bearing as its two rings, or whole.
    #[arg(hidden)]
    pub detail: Detail,
    /// How it is held: fixed or not, and by its mates, each between a
    /// reference on what is there already and one of its own — the
    /// first starts at its seat ([`StandardKind::seat`]).
    #[arg(hidden)]
    pub hold: Hold,
}

impl Default for StandardPartArgs {
    fn default() -> Self {
        Self {
            kind: StandardKind::HexScrew,
            size: "M6".into(),
            length: 20.0,
            detail: Detail::Simple,
            hold: Hold::default(),
        }
    }
}

impl StandardPartArgs {
    /// A standard part called `id` as the tool starts one: an M6 × 20
    /// hexagon head screw at its seat, what it goes onto still to pick.
    pub fn new(id: impl Into<String>) -> StandardPart {
        let args = StandardPartArgs::default();
        let hold = Hold {
            fixed: false,
            mates: vec![seat_mate(args.kind)],
            ..Hold::default()
        };
        StandardPart {
            id: id.into(),
            args: StandardPartArgs { hold, ..args },
        }
    }
}

/// Places a part out of the standards — a screw, a nut, a washer, a
/// pin, a bearing, by its size — as a part of its own named after the
/// operation's id: dragged, fixed or held by its mates like any part
/// that is placed. Its numbers are millimetres.
pub type StandardPart = workpiece_core::Step<StandardPartArgs>;

impl Operation for StandardPartArgs {
    const KIND: &'static str = "StandardPart";
    type EditState = Filter;

    fn follow(&mut self, from: &str, to: &str) {
        self.hold.follow(from, to, true);
    }

    fn follow_inside(&mut self, from: &str, to: &str) {
        self.hold.follow_inside(from, to);
    }

    fn settles(&self) -> bool {
        true
    }

    fn make<'a>(
        &'a self,
        id: &'a str,
        builder: &dyn Builder,
    ) -> anyhow::Result<workpiece_core::Made<'a>> {
        let world = world_of(id, self.kind, &self.size, self.length, self.detail)?;
        let mut made = workpiece_core::Made::default();
        workpiece_ops_instances::placing::place(
            &mut made,
            builder,
            id,
            std::sync::Arc::new(world),
            &self.hold,
        )?;
        Ok(made)
    }

    fn visualize_edit(
        &self,
        context: &EditContext<'_>,
        filter: &Filter,
    ) -> EditVisualization<Edit<StandardPartArgs, Filter>> {
        // What part it is: the catalogue, searched and filtered. Then,
        // as every step that places a part: how it is held (its mates,
        // the first at its seat; or, fixed, where it is, from the part's
        // cache, and a gizmo there), how it goes in, and how its step is
        // shown.
        use workpiece_core::widgets::Group;
        let mut part: Vec<Widget<Edit<StandardPartArgs, Filter>>> = filter_fields(filter)
            .into_iter()
            .map(|field| field.map(Edit::state))
            .collect();
        part.push(catalogue_field(self, filter).map(Edit::args));
        if matches!(self.kind, StandardKind::Bearing | StandardKind::ShaftSeal) {
            part.push(detail_field(self).map(Edit::args));
        }
        let mut groups = vec![Group::new("Part", part).into()];
        let seat = seat_mate(self.kind);
        let with = {
            let args = self.clone();
            move |hold| {
                Edit::args(StandardPartArgs {
                    hold,
                    ..args.clone()
                })
            }
        };
        let (pose, gizmo) = placing::placement(context.step, context, &self.hold, with.clone());
        let again = Filter {
            previews: filter.previews + 1,
            ..filter.clone()
        };
        groups.extend(placing::placing_groups(
            &self.hold,
            context,
            Some(&seat),
            pose,
            with,
            move || Edit::state(again.clone()),
        ));
        let mut shown = EditVisualization::new(workpiece_core::widgets::VBox::new(groups), gizmo);
        // Its going in, played in the view as often as it is asked.
        if filter.previews > 0 {
            shown.playback = Some(workpiece_core::playback::Playback::Inserting {
                instance: context.step.to_owned(),
                run: filter.previews,
            });
        }
        shown
    }

    fn summary(&self) -> String {
        let a = self;
        let held = a.hold.said();
        if a.kind.long() {
            format!("{} {} × {}{held}", a.kind.label(), a.size, a.length)
        } else if a.detail == Detail::Full {
            format!("{} {}, in full{held}", a.kind.label(), a.size)
        } else {
            format!("{} {}{held}", a.kind.label(), a.size)
        }
    }
}

/// The two filters of the catalogue, side by side: a family of parts,
/// and a size. Another family keeps the size only if it comes in it.
fn filter_fields(filter: &Filter) -> Vec<Widget<Filter>> {
    let mut families = vec!["All parts".to_owned()];
    families.extend(Family::ALL.iter().map(|f| f.label().to_owned()));
    let family = filter
        .family
        .and_then(|f| Family::ALL.iter().position(|o| *o == f))
        .map_or(0, |i| i + 1);
    let with_family = {
        let filter = filter.clone();
        move |i: usize| {
            let mut filter = Filter {
                family: i.checked_sub(1).map(|i| Family::ALL[i]),
                size: filter.size.clone(),
                previews: filter.previews,
            };
            let sizes = filter.sizes();
            filter.size = filter.size.filter(|s| sizes.contains(&s.as_str()));
            filter
        }
    };
    let sizes = filter.sizes();
    let mut labels = vec!["Any size".to_owned()];
    labels.extend(sizes.iter().map(|s| (*s).to_owned()));
    let size = filter
        .size
        .as_deref()
        .and_then(|s| sizes.iter().position(|o| *o == s))
        .map_or(0, |i| i + 1);
    let with_size = {
        let filter = filter.clone();
        move |i: usize| Filter {
            family: filter.family,
            size: i.checked_sub(1).map(|i| sizes[i].to_owned()),
            previews: filter.previews,
        }
    };
    vec![
        HBox::new(vec![
            Choice::new("Show", families, family, with_family)
                .with_icons(
                    std::iter::once("std-all")
                        .chain(Family::ALL.map(Family::icon))
                        .map(Some)
                        .collect(),
                )
                .drop_down()
                .into(),
            Choice::new("Size", labels, size, with_size)
                .drop_down()
                .into(),
        ])
        .into(),
    ]
}

/// How much of a bearing or a shaft seal is drawn: a bearing's two
/// rings or a seal's rubber, or all of it.
fn detail_field(args: &StandardPartArgs) -> Widget<StandardPartArgs> {
    let simple = if args.kind == StandardKind::Bearing {
        "Rings"
    } else {
        "Rubber"
    };
    let now = usize::from(args.detail == Detail::Full);
    let set = ui::set(args, |a, i: usize| {
        a.detail = if i == 1 { Detail::Full } else { Detail::Simple };
    });
    Choice::new(
        "Detail",
        vec![simple.to_owned(), "Full".to_owned()],
        now,
        set,
    )
    .into()
}

/// The catalogue as a list that is searched by typing: the parts the
/// filter lets through, the one that is placed chosen.
fn catalogue_field(args: &StandardPartArgs, filter: &Filter) -> Widget<StandardPartArgs> {
    let entries: Vec<Entry> = catalogue()
        .into_iter()
        .filter(|e| filter.takes(e))
        .collect();
    let labels = entries.iter().map(Entry::label).collect();
    let now = |e: &Entry| {
        e.kind == args.kind && e.size == args.size && e.length.is_none_or(|l| l == args.length)
    };
    // (None of them, while the filter hides the one that is placed.)
    let chosen = entries.iter().position(now).unwrap_or(usize::MAX);
    let shown = entries.clone();
    let set = ui::set(args, move |a, i: usize| {
        let entry = &entries[i];
        a.kind = entry.kind;
        a.size = entry.size.to_owned();
        a.length = entry.length.unwrap_or(a.length);
    });
    Choice::new("", labels, chosen, set)
        .searched()
        .with_models(move |i| shown[i].modelled())
        .into()
}
