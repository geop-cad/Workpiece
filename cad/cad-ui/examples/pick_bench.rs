//! How long picking takes on an assembly: `cargo run --release -p
//! workpiece-ui --example pick_bench -- folder assembly.wpc` (rays
//! straight down the y axis over a grid of the x–z plane).

use std::time::Instant;

use workpiece_core::math::Point3;
use workpiece_core::world::{Shades, Visibility};
use workpiece_core::{Pose, Projection, Ray};
use workpiece_part::{Part, Workspace};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (folder, top) = (args.next().expect("folder"), args.next().expect("assembly"));
    std::env::set_current_dir(&folder)?;
    let parts: std::collections::BTreeMap<String, Part> =
        workpiece_part::file_set::read(&top, &|_| false)?;
    let start = Instant::now();
    let world = Workspace::new(parts).build(&top)?;
    println!("built in {:.1} s", start.elapsed().as_secs_f64());
    fn count(
        w: &workpiece_core::world::World,
        n: &mut (usize, usize, std::collections::BTreeSet<u64>),
    ) {
        n.0 += 1;
        if w.stamp == 0 {
            n.1 += 1;
        }
        n.2.insert(w.stamp);
        for (name, i) in &w.instances {
            if i.world.stamp == 0 && n.1 < 8 {
                println!(
                    "no stamp: {name} ({} instances, {} faces)",
                    i.world.instances.len(),
                    i.world.topo.faces().len()
                );
            }
            count(&i.world, n);
        }
    }
    let mut n = (0, 0, std::collections::BTreeSet::new());
    count(&world, &mut n);
    println!(
        "{} worlds placed, {} without a stamp, {} stamps; the top: {} faces, {} edges, {} vertices, {} instances",
        n.0,
        n.1,
        n.2.len(),
        world.topo.faces().len(),
        world.topo.edges().len(),
        world.topo.vertices().len(),
        world.instances.len()
    );
    let visibility = Visibility::placed(&world, &Shades::new());
    let rays: Vec<Ray> = (0..20)
        .flat_map(|i| (0..20).map(move |j| (i, j)))
        .filter_map(|(i, j)| {
            let (x, z) = (-400.0 + 40.0 * f64::from(i), 1300.0 * f64::from(j) / 20.0);
            Ray::new(
                Point3::new(x, -2000.0, z),
                Point3::Y,
                Projection::Orthographic { radius: 1.0 },
            )
        })
        .collect();
    for round in 0..std::env::var("ROUNDS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(3)
    {
        let start = Instant::now();
        let mut hits = 0;
        for ray in &rays {
            hits += workpiece_ui::picking::references(
                &world,
                Pose::IDENTITY,
                &visibility,
                None,
                ray,
                &[],
            )
            .len();
        }
        let took = start.elapsed().as_secs_f64();
        println!(
            "round {round}: {} rays, {hits} candidates, {:.2} ms a ray",
            rays.len(),
            took * 1e3 / rays.len() as f64
        );
    }
    Ok(())
}
