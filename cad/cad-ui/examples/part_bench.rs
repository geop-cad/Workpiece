//! What a frame and a change cost while one part is worked on: its steps
//! and its faces under the pointer, a sketch of it edited. `cargo run
//! --release -p workpiece-ui --example part_bench -- folder part.wpc`

use std::time::Instant;

use workpiece_part::Part;
use workpiece_ui::{Message, Model, Pointer, View};

const SIZE: [f32; 2] = [1400.0, 900.0];

/// What drawing `frames` frames costs, each: the view worked out, and
/// what is drawn over the model made ready for the graphics card.
fn frames(m: &Model, what: &str) {
    const FRAMES: u32 = 30;
    let start = Instant::now();
    let (mut sent, mut last) = (0, None);
    for _ in 0..FRAMES {
        let view = View::new(m).viewport;
        let mut send = |scene: &workpiece_rasterize::Scene| {
            sent += workpiece_rasterize::quads::mesh(&scene.front.triangles, true).len()
                + workpiece_rasterize::quads::lines(&scene.lines.lines).len();
        };
        send(&view.handles);
        // (Sent once, as long as it is the same.)
        if let Some(over) = view.over.items.first()
            && last
                .as_ref()
                .is_none_or(|l| !std::sync::Arc::ptr_eq(l, &over.scene))
        {
            send(&over.scene);
            last = Some(over.scene.clone());
        }
    }
    println!(
        "{what:44} {:8.2} ms a frame, {:.1} MB sent for all {FRAMES}",
        start.elapsed().as_secs_f64() * 1e3 / f64::from(FRAMES),
        sent as f64 * 4.0 / 1e6
    );
}

/// Waits for what is built and looked for beside the interface.
fn settle(m: &mut Model) {
    while m.poll() || m.working_beside() {
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
}

fn step(m: &mut Model, what: &str, message: Message) -> anyhow::Result<()> {
    let start = Instant::now();
    m.update(message)?;
    let blocked = start.elapsed().as_secs_f64() * 1e3;
    settle(m);
    println!(
        "{what:44} {:8.1} ms ({blocked:.1} ms of it the interface stands)",
        start.elapsed().as_secs_f64() * 1e3
    );
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (folder, top) = (args.next().expect("folder"), args.next().expect("part"));
    std::env::set_current_dir(&folder)?;
    let parts: std::collections::BTreeMap<String, Part> =
        workpiece_part::file_set::read(&top, &|_| false)?;
    let ids: Vec<(String, bool)> = parts[&top]
        .program
        .iter()
        .map(|op| {
            let sketch = op.downcast_ref::<workpiece_ops_sketch::Sketch>().is_some();
            (op.id().to_owned(), sketch)
        })
        .collect();
    let mut m = Model::default();
    m.engine = workpiece_part::Engine::threaded(8);
    m.background = true;
    step(
        &mut m,
        "opened",
        Message::Load {
            parts,
            open: Some(top),
        },
    )?;
    m.update(Message::Camera(workpiece_ui::CameraMove::Home))?;
    let only = std::env::var("ONLY").unwrap_or_default();
    let wanted = |what: &str| only.is_empty() || only == what;
    if wanted("faces") {
        let world = &m.viewport.shown.world;
        let start = Instant::now();
        let meshes = workpiece_rasterize::tessellate::Faces::of(&world.topo);
        let mut faces: Vec<(usize, String)> = world
            .topo
            .faces()
            .ids()
            .filter_map(|id| {
                let mesh = meshes.face(id)?;
                let surface = world.topo.surface(world.topo.face(id)?.surface)?;
                let (k, _) = surface.knots();
                Some((
                    mesh.triangles.len(),
                    format!(
                        "{} degrees {:?}, {:?} poles, {} knots",
                        world.topo.name_of(id).unwrap_or("?"),
                        surface.degrees(),
                        surface.counts(),
                        k.len()
                    ),
                ))
            })
            .collect();
        faces.sort_by_key(|f| std::cmp::Reverse(f.0));
        println!(
            "{} faces of {} triangles, in {:.0} ms",
            faces.len(),
            faces.iter().map(|f| f.0).sum::<usize>(),
            start.elapsed().as_secs_f64() * 1e3
        );
        for (count, what) in faces.iter().take(6).chain(faces.iter().rev().take(3)) {
            println!("  {count:8} {what}");
        }
    }
    frames(&m, "at rest");
    for (id, _) in ids.iter().filter(|_| wanted("steps")) {
        m.update(Message::HoverStep(Some(vec![id.clone()])))?;
        frames(&m, &format!("over the step {id}"));
    }
    m.update(Message::HoverStep(None))?;
    let mut slowest = (0.0_f64, String::new());
    let mut all = 0.0;
    let mut count = 0;
    for i in (1..8).filter(|_| wanted("pointer")) {
        for j in 1..8 {
            let position = [SIZE[0] * i as f32 / 8.0, SIZE[1] * j as f32 / 8.0];
            let start = Instant::now();
            m.update(Message::Pointer(Pointer::Moved {
                position,
                size: SIZE,
            }))?;
            settle(&mut m);
            let found = start.elapsed().as_secs_f64() * 1e3;
            let start = Instant::now();
            let view = View::new(&m);
            let frame = start.elapsed().as_secs_f64() * 1e3;
            all += found;
            count += 1;
            if found + frame > slowest.0 {
                slowest = (
                    found + frame,
                    format!("{:?} frame {frame:.1} ms", view.viewport.hovered),
                );
            }
        }
    }
    println!(
        "the pointer over the view: {:.1} ms to find on average, the slowest {:.1} ms with its frame ({})",
        all / f64::from(count),
        slowest.0,
        slowest.1
    );
    for (id, _) in ids.iter().filter(|(_, sketch)| *sketch && wanted("sketch")) {
        step(
            &mut m,
            &format!("edit {id}"),
            Message::Edit(vec![id.clone()]),
        )?;
        frames(&m, "while it is edited");
        // A point of what is drawn in it moved, as a drag moves it.
        let moves = std::env::var("MOVES")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(3);
        for by in (1..=moves).map(|k| 0.01 * f64::from(k)) {
            let part = m.focused_part().expect("a part");
            let step_now = m.workspace.part(&part)?.operation(id);
            let mut op = step_now.expect("the sketch").clone();
            let sketch = op.downcast_mut::<workpiece_ops_sketch::Sketch>();
            let args = &mut sketch.expect("a sketch").args;
            let mut drawn = args.entities.iter();
            let drawn = drawn.find(|(_, e)| !e.construction && !e.section);
            let points = drawn.map(|(id, _)| args.points_of(*id));
            let Some(point) = points.and_then(|p| p.first().copied()) else {
                println!("nothing is drawn in it");
                break;
            };
            if let Some(p) = args.points.get_mut(&point) {
                p.at.x += by;
            }
            step(
                &mut m,
                "a point moved",
                Message::ReplaceOperation { part, op },
            )?;
        }
        step(&mut m, "done", Message::CancelEdit)?;
        step(&mut m, "edit it again", Message::Edit(vec![id.clone()]))?;
        step(&mut m, "done again", Message::CancelEdit)?;
    }
    Ok(())
}
