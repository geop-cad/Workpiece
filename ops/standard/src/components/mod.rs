//! Components for models, robots and their electronics: motors, servos,
//! batteries, boards, sensors, propellers, wheels, linkages, by the
//! sizes they are commonly sold in.
//!
//! Each kind is a row of [`GROUPS`]: what it is called, its family, where
//! its sizes come from, what it is used in (to be found by), its sizes,
//! and what puts one of them together. Where a size is a standard's or a
//! published drawing's, the tables say so; the others are **typical** of
//! what is sold under that name, close enough to lay out a model by, and
//! to be measured before a hole is drilled for one.
//!
//! What is electrical has its ports, each with its connector and its
//! pins; what is mounted has a frame at each of its holes (`hole/1`), and
//! what turns has one at its shaft.

mod boards;
mod drives;
mod kit;
mod moving;
mod power;

use anyhow::Context;

use crate::standard::{Family, StandardKind};
pub(crate) use kit::Kit;

/// A kind of component.
pub(crate) struct Group {
    /// Its kind.
    pub kind: StandardKind,
    /// What it is called.
    pub label: &'static str,
    /// Its family.
    pub family: Family,
    /// Where its sizes come from.
    pub norm: &'static str,
    /// What it is used in: words to find it by.
    pub used: &'static str,
    /// The sizes it comes in.
    pub sizes: fn() -> Vec<&'static str>,
    /// Puts one of a size together.
    build: fn(&mut Kit, &str) -> anyhow::Result<()>,
}

fn board(kit: &mut Kit, table: &[boards::Board], size: &str) -> anyhow::Result<()> {
    let board = table
        .iter()
        .find(|b| b.size == size)
        .with_context(|| format!("there is no board {size:?}"))?;
    boards::build(kit, board)
}

macro_rules! group {
    ($kind:ident, $label:literal, $family:ident, $norm:literal, $used:literal, $sizes:expr, $build:expr $(,)?) => {
        Group {
            kind: StandardKind::$kind,
            label: $label,
            family: Family::$family,
            norm: $norm,
            used: $used,
            sizes: $sizes,
            build: $build,
        }
    };
}

/// The kinds of components there are.
pub(crate) const GROUPS: &[Group] = &[
    group!(
        Outrunner,
        "Outrunner motor",
        Motors,
        "typical",
        "drone, plane",
        || drives::OUTRUNNERS.iter().map(|m| m.size).collect(),
        drives::build_outrunner,
    ),
    group!(
        CanMotor,
        "Motor",
        Motors,
        "typical",
        "car, boat, toy drone",
        || drives::CANS.iter().map(|m| m.size).collect(),
        drives::build_can,
    ),
    group!(
        GearMotor,
        "Gear motor",
        Motors,
        "typical",
        "robot",
        || drives::GEARMOTORS.to_vec(),
        drives::build_gearmotor,
    ),
    group!(
        Stepper,
        "Stepper motor",
        Motors,
        "NEMA ICS 16 flange",
        "robot, printer",
        || drives::STEPPERS.iter().map(|m| m.0).collect(),
        drives::build_stepper,
    ),
    group!(
        Servo,
        "Servo",
        Servos,
        "typical",
        "plane, car, boat, robot",
        || drives::SERVOS.iter().map(|m| m.size).collect(),
        drives::build_servo,
    ),
    group!(
        Actuator,
        "Actuator",
        Servos,
        "typical",
        "robot",
        || drives::ACTUATORS.to_vec(),
        drives::build_actuator,
    ),
    group!(
        SpeedController,
        "Speed controller (ESC)",
        MotorControl,
        "typical",
        "drone, plane, car, submarine",
        || drives::ESCS.iter().map(|m| m.0).collect(),
        drives::build_esc,
    ),
    group!(
        MotorDriver,
        "Driver board",
        MotorControl,
        "typical",
        "robot, Arduino",
        || boards::DRIVERS.iter().map(|b| b.size).collect(),
        |kit, size| board(kit, boards::DRIVERS, size),
    ),
    group!(
        LipoPack,
        "LiPo battery",
        Batteries,
        "typical",
        "drone, plane, car, boat",
        || power::PACKS.iter().map(|m| m.0).collect(),
        power::build_pack,
    ),
    group!(
        BatteryCell,
        "Battery cell",
        Batteries,
        "IEC 60086 or by its name",
        "robot",
        || power::CELLS.iter().map(|m| m.0).collect(),
        power::build_cell,
    ),
    group!(
        BatteryHolder,
        "Battery holder",
        Batteries,
        "typical",
        "robot, Arduino",
        || power::HOLDERS.iter().map(|m| m.0).collect(),
        power::build_holder,
    ),
    group!(
        Converter,
        "DC-DC converter board",
        Power,
        "typical",
        "robot, drone, Arduino",
        || boards::CONVERTERS.iter().map(|b| b.size).collect(),
        |kit, size| board(kit, boards::CONVERTERS, size),
    ),
    group!(
        Supply,
        "Power part",
        Power,
        "typical",
        "switch, regulator, terminal, connector",
        || power::SUPPLIES.to_vec(),
        power::build_supply,
    ),
    group!(
        ControllerBoard,
        "Controller board",
        Boards,
        "outline from its maker",
        "robot, computer",
        || boards::CONTROLLERS.iter().map(|b| b.size).collect(),
        |kit, size| board(kit, boards::CONTROLLERS, size),
    ),
    group!(
        FlightController,
        "Flight controller",
        Boards,
        "typical",
        "drone, plane, autopilot",
        || boards::FLIGHT.iter().map(|b| b.size).collect(),
        |kit, size| board(kit, boards::FLIGHT, size),
    ),
    group!(
        RadioModule,
        "Radio module",
        Radio,
        "typical",
        "receiver, telemetry, drone, plane, car",
        || boards::RADIO.iter().map(|b| b.size).collect(),
        |kit, size| board(kit, boards::RADIO, size),
    ),
    group!(
        SensorBoard,
        "Sensor board",
        Sensors,
        "typical",
        "robot, Arduino",
        || boards::SENSORS.iter().map(|b| b.size).collect(),
        |kit, size| board(kit, boards::SENSORS, size),
    ),
    group!(
        Detector,
        "Sensor",
        Sensors,
        "typical",
        "robot, printer, drone",
        || power::DETECTORS.to_vec(),
        power::build_detector,
    ),
    group!(
        Display,
        "Display",
        Signals,
        "typical",
        "Arduino, screen",
        || boards::DISPLAYS.iter().map(|b| b.size).collect(),
        |kit, size| board(kit, boards::DISPLAYS, size),
    ),
    group!(
        Signal,
        "Light or sound",
        Signals,
        "typical",
        "Arduino, robot, drone",
        || power::SIGNALS.to_vec(),
        power::build_signal,
    ),
    group!(
        Propeller,
        "Propeller",
        Propellers,
        "diameter x pitch in inches",
        "drone, plane",
        || moving::PROPELLERS.iter().map(|m| m.size).collect(),
        |kit, size| moving::build_propeller(kit, moving::PROPELLERS, size),
    ),
    group!(
        BoatPropeller,
        "Boat propeller",
        Propellers,
        "typical",
        "ship, submarine",
        || moving::SCREWS.iter().map(|m| m.size).collect(),
        |kit, size| moving::build_propeller(kit, moving::SCREWS, size),
    ),
    group!(
        Wheel,
        "Wheel",
        Wheels,
        "typical",
        "car, robot, plane",
        || {
            let turning = moving::WHEELS.iter().map(|m| m.size);
            turning.chain(moving::CASTERS.iter().copied()).collect()
        },
        moving::build_wheel,
    ),
    group!(
        Linkage,
        "Linkage",
        Linkages,
        "typical",
        "servo, plane, car, boat",
        || moving::LINKAGES.to_vec(),
        moving::build_linkage,
    ),
    group!(
        Drivetrain,
        "Drivetrain part",
        Drivetrains,
        "typical",
        "robot, car, printer, gear",
        || moving::DRIVETRAIN.to_vec(),
        moving::build_drivetrain,
    ),
    group!(
        Marine,
        "Boat part",
        Boats,
        "typical",
        "ship, submarine",
        || moving::MARINE.to_vec(),
        moving::build_marine,
    ),
    group!(
        Fitting,
        "Fitting",
        Fittings,
        "typical",
        "drone, car, robot, standoff, bracket, tube",
        || moving::FITTINGS.to_vec(),
        moving::build_fitting,
    ),
];

/// The group of `kind`, if it is a component.
pub(crate) fn group(kind: StandardKind) -> Option<&'static Group> {
    GROUPS.iter().find(|g| g.kind == kind)
}

/// The component of `kind` and `size`, its bodies called after `id`.
pub(crate) fn component(group: &Group, id: &str, size: &str) -> anyhow::Result<Kit> {
    let mut kit = Kit::new(id);
    (group.build)(&mut kit, size).with_context(|| format!("the {} {size}", group.label))?;
    Ok(kit)
}
