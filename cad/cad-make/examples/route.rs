//! Routes the wires of an assembly by themselves, one after the other,
//! and says how each lies: `cargo run --release -p workpiece-make
//! --example route -- asm.wpc [wire…]`.

use std::sync::Arc;

use workpiece_ops_cable::HarnessWire;
use workpiece_part::{Cancel, Engine, Part, Workspace};

#[allow(clippy::print_stdout)]
fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args.first().map_or("asm.wpc", String::as_str);
    let part = Part::from_text(&std::fs::read_to_string(path)?)?;
    let parts =
        workpiece_part::file_set::read_placed(path, Some(part.clone().read_at(path)), &|_| false)?;
    let workspace = Arc::new(Workspace::new(parts));
    let wire = |k: usize| part.program[k].downcast_ref::<HarnessWire>().is_some();
    let engine = Engine::default();
    let built = engine.build(&workspace, path, None, &|k| !wire(k), &Cancel::new())?;
    let mut world = (*built.world).clone();
    if std::env::var("SHOW").is_ok() {
        // The placed parts: their boxes, and their ports.
        for (name, instance) in &world.instances {
            let Some((lo, hi)) = instance.world.extent() else {
                continue;
            };
            let corners = [lo, hi].map(|p| instance.pose.transform_point(p));
            let (a, b) = (corners[0].min(corners[1]), corners[0].max(corners[1]));
            println!("{name}: {:.1} to {:.1}", a, b);
            for (port, said) in &instance.world.ports {
                let frame = instance.pose * said.frame;
                let way = frame.rotation() * workpiece_core::math::Point3::Z;
                println!(
                    "    {port} at {:.1} out {:.1}, tail {:?}",
                    frame.translation(),
                    way,
                    said.tail
                );
            }
        }
        return Ok(());
    }
    for op in &part.program {
        let Some(wire) = op.downcast_ref::<HarnessWire>() else {
            continue;
        };
        if args.len() > 1 && !args[1..].contains(&wire.id) {
            continue;
        }
        // (`VIA="x,y,z x,y,z"`: by these points instead, to see how it lies.)
        if let Ok(via) = std::env::var("VIA") {
            let mut tried = wire.args.clone();
            tried.via = via
                .split_whitespace()
                .filter_map(|p| {
                    let at: Vec<f64> = p.split(',').filter_map(|c| c.parse().ok()).collect();
                    let at = <[f64; 3]>::try_from(at).ok()?;
                    Some(workpiece_ops_cable::Via::open(at.into()))
                })
                .collect();
            let mut cable = tried.cable(&world, &Default::default())?;
            if let Some(points) = cable.points_in(&world) {
                cable.lengths = cable.lengths_for(&points, cable.slack);
            }
            println!("{}: {:?}", wire.id, cable.complaints(&world));
            if let Some(laid) = cable.laid(&world) {
                let line: Vec<String> = laid
                    .line
                    .iter()
                    .step_by(3)
                    .map(|p| format!("{p:.1}"))
                    .collect();
                println!("{}", line.join(" "));
            }
            world.cables.insert(wire.id.clone(), cable);
            continue;
        }
        let start = std::time::Instant::now();
        let routed = match wire.args.routed(&world, &Default::default(), &wire.id) {
            Ok(routed) => routed,
            Err(why) => {
                println!(
                    "{}: {why:#} ({:.1} s)",
                    wire.id,
                    start.elapsed().as_secs_f64()
                );
                continue;
            }
        };
        let mut cable = routed.cable(&world, &Default::default())?;
        if let Some(points) = cable.points_in(&world) {
            cable.lengths = cable.lengths_for(&points, cable.slack);
        }
        let length: f64 = cable.lengths.iter().sum();
        let at: Vec<[f64; 3]> = routed.via.iter().map(|v| v.at).collect();
        println!(
            "{}: {length:.0} long by {} points {at:?} ({:.1} s)",
            wire.id,
            at.len(),
            start.elapsed().as_secs_f64()
        );
        for why in cable.complaints(&world) {
            println!("    {why}");
        }
        world.cables.insert(wire.id.clone(), cable);
    }
    for met in workpiece_ops_cable::through(&world) {
        println!("  {}: {}", met.cable, met.said());
    }
    Ok(())
}
