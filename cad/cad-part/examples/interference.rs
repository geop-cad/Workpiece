//! Says which placed parts of an assembly run into each other, and by
//! how much: `cargo run --release -p workpiece-part --example
//! interference -- folder assembly.wpc [--between] [--skip a,b]` (the assembly read
//! with the parts it places, each beside the file that places it). Each
//! pair of solids of different placed parts whose boxes meet is
//! intersected; with `--between`, only those of different parts placed
//! by the assembly itself (not within one of its subassemblies); with
//! `--skip`, none whose name has one of those in it (what is shut in).

use std::collections::BTreeMap;

use workpiece_boolean::model::Solid;
use workpiece_core::pose::Pose;
use workpiece_core::world::World;
use workpiece_part::{Part, Workspace};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (folder, top) = (args.next().expect("folder"), args.next().expect("assembly"));
    let (mut between, mut skip) = (false, Vec::new());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--between" => between = true,
            "--skip" => skip.extend(
                args.next()
                    .unwrap_or_default()
                    .split(',')
                    .map(str::to_owned),
            ),
            other => anyhow::bail!("what is {other}?"),
        }
    }
    std::env::set_current_dir(&folder)?;
    let parts: BTreeMap<String, Part> = workpiece_part::file_set::read(&top, &|_| false)?;
    let world = Workspace::new(parts).build(&top)?;
    let mut solids: Vec<(String, Solid)> = Vec::new();
    collect(&world, Pose::IDENTITY, "", &mut solids);
    solids.retain(|(name, _)| {
        !skip
            .iter()
            .any(|s| !s.is_empty() && name.contains(s.as_str()))
    });
    println!("{} solids", solids.len());
    let mut hits = 0;
    for i in 0..solids.len() {
        for j in i + 1..solids.len() {
            let ((a, sa), (b, sb)) = (&solids[i], &solids[j]);
            if a.split('#').next() == b.split('#').next() {
                continue; // bodies of one placed part
            }
            let first = |n: &str| n.split(['/', '#']).next().unwrap_or_default().to_owned();
            if between && first(a) == first(b) {
                continue; // within one subassembly
            }
            match workpiece_boolean::interference(sa, sb) {
                Ok(m) if m.volume > 1e-6 => {
                    hits += 1;
                    println!("INTERFERE {a} / {b}: {:.4} mm3", m.volume);
                }
                Ok(m) if m.gap < 0.2 => println!("close     {a} / {b}: gap {:.4}", m.gap),
                Ok(_) => {}
                Err(e) => println!("refused   {a} / {b}: {e:?}"),
            }
        }
    }
    println!("{hits} interfering pairs");
    Ok(())
}

/// Every solid of `world` and of what is placed in it, where `pose`
/// puts it, named `instance#body`.
fn collect(world: &World, pose: Pose, prefix: &str, out: &mut Vec<(String, Solid)>) {
    let topo = &world.topo;
    for (id, _) in topo.bodies().iter() {
        if let Ok(solid) = workpiece_boolean::read(topo, id)
            && let Ok(moved) = solid.moved(&|p| pose.transform_point(p))
        {
            let body = topo.name_of(id).unwrap_or("body");
            out.push((format!("{prefix}#{body}"), moved));
        }
    }
    for (name, instance) in &world.instances {
        let inner = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        collect(&instance.world, pose * instance.pose, &inner, out);
    }
}
