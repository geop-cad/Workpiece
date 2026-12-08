//! How long dragging a placed part takes, frame by frame: `cargo run
//! --release -p workpiece-ui --example drag_bench -- folder
//! assembly.wpc part` (the first point found on a part whose name
//! starts with `part`, then dragged sideways).

use std::time::Instant;

use workpiece_ui::{Message, Model, Pointer};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (folder, top) = (args.next().expect("folder"), args.next().expect("assembly"));
    let wanted: Vec<String> = args.collect();
    std::env::set_current_dir(&folder)?;
    let parts = workpiece_part::file_set::read(&top, &|_| false)?;
    let mut m = Model::default();
    // As the app has it: built, hovered and dragged beside the interface.
    let beside = std::env::var_os("BESIDE").is_some();
    if beside {
        m.engine = workpiece_part::Engine::threaded(2);
        m.background = true;
    }
    let start = Instant::now();
    m.update(Message::Load {
        parts,
        open: Some(top),
    })?;
    while m.poll() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    println!("opened in {:.1} s", start.elapsed().as_secs_f64());
    m.viewport.camera.home(Some((
        glam::Vec3::new(-900.0, -900.0, -100.0),
        glam::Vec3::new(900.0, 900.0, 1400.0),
    )));
    let size = [1600.0_f32, 1000.0];
    let moved = |m: &mut Model, x: f32, y: f32| {
        m.update(Message::Pointer(Pointer::Moved {
            position: [x, y],
            size,
        }))
    };
    // (What is under the pointer, found.)
    let rest = |m: &mut Model| {
        while m.pointing() {
            m.poll();
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
    };
    for part in wanted {
        // A point on the part.
        let mut found = None;
        let mut seen = std::collections::BTreeSet::new();
        'scan: for j in (50..950).step_by(25) {
            for i in (50..1550).step_by(25) {
                moved(&mut m, i as f32, j as f32)?;
                rest(&mut m);
                let hit = m
                    .viewport
                    .hovered()
                    .and_then(|c| c.instance_path())
                    .map(|p| p.join("/"));
                if let Some(p) = &hit {
                    seen.insert(p.split('/').next().unwrap_or_default().to_owned());
                }
                if hit.is_some_and(|p| p.starts_with(&part)) {
                    found = Some((i as f32, j as f32));
                    break 'scan;
                }
            }
        }
        let Some((x, y)) = found else {
            println!("no {part} in view, but {seen:?}");
            continue;
        };
        println!("on {part} at {x}, {y}");
        let pose = |m: &Model| -> Vec<(String, glam::DVec3)> {
            m.viewport
                .shown
                .world
                .instances
                .iter()
                .map(|(n, i)| {
                    (
                        n.clone(),
                        i.pose
                            .transform_point(glam::DVec3::new(100.0, 100.0, 100.0)),
                    )
                })
                .collect()
        };
        let before = pose(&m);
        m.update(Message::Pointer(Pointer::Press))?;
        moved(&mut m, x + 3.0, y)?;
        m.update(Message::Pointer(Pointer::DragStart { outer: false }))?;
        println!(
            "after drag start: notice {:?}, moving {}",
            m.notice(),
            m.viewport.moving().is_some()
        );
        let mut took = Vec::new();
        let moves: usize = std::env::var("MOVES")
            .ok()
            .and_then(|m| m.parse().ok())
            .unwrap_or(20);
        for k in 1..=moves {
            let start = Instant::now();
            let k = (k % 40) as f32;
            moved(&mut m, x + 3.0 + 4.0 * k, y + 2.0 * k)?;
            m.poll();
            let frame = start.elapsed();
            took.push(frame.as_secs_f64() * 1e3);
            // (Frames of 60 a second.)
            if beside {
                std::thread::sleep(std::time::Duration::from_millis(16).saturating_sub(frame));
            }
        }
        let start = Instant::now();
        m.update(Message::Pointer(Pointer::DragEnd))?;
        println!("drag end: {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
        let start = Instant::now();
        while m.poll() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        println!(
            "built again in {:.1} ms",
            start.elapsed().as_secs_f64() * 1e3
        );
        let mut sorted = took.clone();
        sorted.sort_by(f64::total_cmp);
        let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q) as usize];
        println!(
            "{} moves: median {:.1} ms, 90% {:.1} ms, longest {:.1} ms",
            sorted.len(),
            at(0.5),
            at(0.9),
            at(1.0)
        );
        let after = pose(&m);
        let moved: Vec<&String> = before
            .iter()
            .zip(&after)
            .filter(|(a, b)| a.1.distance(b.1) > 1e-6)
            .map(|(a, _)| &a.0)
            .collect();
        println!("{} parts moved; notice: {:?}", moved.len(), m.notice());
    }
    Ok(())
}
