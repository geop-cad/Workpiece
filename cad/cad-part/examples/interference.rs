//! Says which placed parts of an assembly run into each other, and by
//! how much: `cargo run --release -p workpiece-part --example
//! interference -- folder assembly.wpc` (every `.wpc` of the folder is
//! read as the parts it may place). Each pair of solids of different
//! placed parts whose boxes meet is intersected.

use std::collections::BTreeMap;

use workpiece_boolean::model::Solid;
use workpiece_core::pose::Pose;
use workpiece_core::world::World;
use workpiece_part::{Part, Workspace};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (folder, top) = (args.next().expect("folder"), args.next().expect("assembly"));
    std::env::set_current_dir(&folder)?;
    let mut parts = BTreeMap::new();
    for entry in std::fs::read_dir(".")? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "wpc") {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            parts.insert(name, Part::from_text(&std::fs::read_to_string(&path)?)?);
        }
    }
    let world = Workspace::new(parts).build(&top)?;
    let mut solids: Vec<(String, Solid)> = Vec::new();
    collect(&world, Pose::IDENTITY, "", &mut solids);
    println!("{} solids", solids.len());
    let mut hits = 0;
    for i in 0..solids.len() {
        for j in i + 1..solids.len() {
            let ((a, sa), (b, sb)) = (&solids[i], &solids[j]);
            if a.split('#').next() == b.split('#').next() {
                continue; // bodies of one placed part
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
