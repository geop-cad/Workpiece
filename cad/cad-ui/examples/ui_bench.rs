//! How long the interface takes with an assembly open, as the app has it
//! (built beside the interface): each message's update on the interface's
//! thread, a frame's view, and how long what it starts builds beside it.
//! `cargo run --release -p workpiece-ui --example ui_bench -- folder
//! assembly.wpc`.

use std::time::{Duration, Instant};

use workpiece_ui::model::display::{Analysis, Display};
use workpiece_ui::{CameraMove, Message, Model, Panel, Tab, View};

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (folder, top) = (args.next().expect("folder"), args.next().expect("assembly"));
    std::env::set_current_dir(&folder)?;
    let parts = workpiece_part::file_set::read(&top, &|_| false)?;
    let mut m = Model::default();
    m.engine = workpiece_part::Engine::threaded(2);
    m.background = true;
    let start = Instant::now();
    m.update(Message::Load {
        parts,
        open: Some(top),
    })?;
    let settle = |m: &mut Model| {
        let start = Instant::now();
        while m.poll() || m.pointing() {
            std::thread::sleep(Duration::from_millis(2));
        }
        start.elapsed().as_secs_f64() * 1e3
    };
    settle(&mut m);
    println!("opened in {:.1} s", start.elapsed().as_secs_f64());
    m.update(Message::Camera(CameraMove::Home))?;
    let step = |m: &mut Model, what: &str, message: Message| -> anyhow::Result<()> {
        let start = Instant::now();
        m.update(message)?;
        let update = start.elapsed().as_secs_f64() * 1e3;
        let start = Instant::now();
        let view = View::new(m);
        drop(view);
        let frame = start.elapsed().as_secs_f64() * 1e3;
        let built = settle(m);
        let start = Instant::now();
        drop(View::new(m));
        let after = start.elapsed().as_secs_f64() * 1e3;
        println!(
            "{what:28} update {update:8.1} ms  view {frame:7.1} ms  beside {built:8.1} ms  view after {after:7.1} ms"
        );
        Ok(())
    };
    if let Ok(id) = std::env::var("ONLY_EDIT") {
        step(
            &mut m,
            &format!("edit {id}"),
            Message::Edit(vec![id.clone()]),
        )?;
        step(
            &mut m,
            "orbit while editing",
            Message::Camera(CameraMove::Orbit([5.0, 0.0])),
        )?;
        step(&mut m, "cancel edit", Message::CancelEdit)?;
        return Ok(());
    }
    // A part of it opened in a tab of its own, scrubbed back and forth,
    // closed: the assembly should show again from what was kept.
    if let Ok(part) = std::env::var("ONLY_OPEN") {
        let was = serde_json::to_value(&m.workspace.part(&part)?.cache)?;
        step(&mut m, &format!("open {part}"), Message::Open(part.clone()))?;
        let now = serde_json::to_value(&m.workspace.part(&part)?.cache)?;
        if let (Some(a), Some(b)) = (was.as_object(), now.as_object()) {
            let keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            let differ: Vec<_> = keys
                .into_iter()
                .filter(|k| a.get(*k) != b.get(*k))
                .collect();
            println!("cache entries changed by opening: {}", differ.len());
            for k in differ.iter().take(8) {
                println!("  {k}: {:?} -> {:?}", a.get(*k), b.get(*k));
            }
        }
        for at in [5, 20, 40] {
            step(&mut m, &format!("scrub to {at}"), Message::Scrub(Some(at)))?;
        }
        step(&mut m, "scrub to the end", Message::Scrub(None))?;
        let applied = m.engine.applied();
        step(&mut m, "close", Message::Close)?;
        println!("steps applied again: {}", m.engine.applied() - applied);
        return Ok(());
    }
    // A drawing of a part placed in it edited, then all saved, as the
    // app saves: what each part of saving takes.
    if let Ok(step_path) = std::env::var("ONLY_SAVE") {
        let top = m.active_part.clone().expect("a part");
        let path: Vec<String> = step_path.split('/').map(str::to_owned).collect();
        for part in m.workspace.parts.keys().cloned().collect::<Vec<_>>() {
            m.update(Message::Saved(part))?;
        }
        step(&mut m, "edit the drawing", Message::Edit(path.clone()))?;
        // (Its sheet's name changed: an edit of the drawing.)
        let part = m.focused_part().expect("a focused part");
        let id = path.last().expect("a step").clone();
        let mut op = m
            .workspace
            .part(&part)?
            .operation(&id)
            .expect("the step")
            .clone();
        op.downcast_mut::<workpiece_ops_drawing::Drawing>()
            .expect("a drawing")
            .args
            .name = "edited".into();
        step(
            &mut m,
            "change it",
            Message::ReplaceOperation {
                part: part.clone(),
                op,
            },
        )?;
        step(&mut m, "done", Message::FinishEdit)?;
        let timed = |what: &str, start: Instant| {
            println!("{what:28} {:8.1} ms", start.elapsed().as_secs_f64() * 1e3);
        };
        let start = Instant::now();
        m.take_preview(&top)?;
        timed("preview of the assembly", start);
        let start = Instant::now();
        let todo = m.unsaved(&top);
        timed("what is unsaved", start);
        println!("  {todo:?}");
        let start = Instant::now();
        let mut bytes = 0;
        for p in todo.iter().chain([&top]) {
            bytes += m.workspace.part(p)?.to_file(p)?.len();
        }
        timed("written as files", start);
        println!("  {bytes} bytes");
        let start = Instant::now();
        for p in todo.iter().chain([&top]) {
            m.update(Message::Saved(p.clone()))?;
        }
        timed("marked saved", start);
        return Ok(());
    }
    if std::env::var_os("ONLY_PROPERTIES").is_some() {
        for _ in 0..20 {
            step(&mut m, "tab Properties", Message::SetTab(Tab::Properties))?;
        }
        return Ok(());
    }
    for tab in Tab::ALL {
        step(&mut m, &format!("tab {tab:?}"), Message::SetTab(tab))?;
    }
    step(&mut m, "tab Modeling", Message::SetTab(Tab::Modeling))?;
    for panel in [Panel::Materials, Panel::Parameters, Panel::Properties] {
        step(
            &mut m,
            &format!("panel {panel:?}"),
            Message::ShowPanel(Some(panel)),
        )?;
    }
    step(&mut m, "panel none", Message::ShowPanel(None))?;
    for analysis in [
        Analysis::Zebra,
        Analysis::Curvature,
        Analysis::Draft,
        Analysis::None,
    ] {
        step(
            &mut m,
            &format!("analysis {analysis:?}"),
            Message::SetDisplay(Display {
                analysis,
                ..Display::default()
            }),
        )?;
    }
    step(
        &mut m,
        "explode 1.5",
        Message::SetDisplay(Display {
            explode: 1.5,
            ..Display::default()
        }),
    )?;
    step(
        &mut m,
        "explode off",
        Message::SetDisplay(Display::default()),
    )?;
    step(
        &mut m,
        "motion 0 at 0.7",
        Message::SetDisplay(Display {
            motion: Some((0, 0.7)),
            ..Display::default()
        }),
    )?;
    step(
        &mut m,
        "motion 1 at 0.3",
        Message::SetDisplay(Display {
            motion: Some((1, 0.3)),
            ..Display::default()
        }),
    )?;
    step(
        &mut m,
        "motion off",
        Message::SetDisplay(Display::default()),
    )?;
    step(
        &mut m,
        "measure",
        Message::SetDisplay(Display {
            measure: true,
            ..Display::default()
        }),
    )?;
    step(
        &mut m,
        "measure off",
        Message::SetDisplay(Display::default()),
    )?;
    step(
        &mut m,
        "orbit",
        Message::Camera(CameraMove::Orbit([30.0, 10.0])),
    )?;
    step(
        &mut m,
        "perspective",
        Message::Camera(CameraMove::ToggleProjection),
    )?;
    step(
        &mut m,
        "orthographic",
        Message::Camera(CameraMove::ToggleProjection),
    )?;
    step(&mut m, "home", Message::Camera(CameraMove::Home))?;
    for k in [0usize, 40, 80, 120, 159] {
        step(&mut m, &format!("scrub {k}"), Message::Scrub(Some(k)))?;
    }
    step(&mut m, "scrub none", Message::Scrub(None))?;
    for id in ["drawing", "instructions"] {
        step(
            &mut m,
            &format!("edit {id}"),
            Message::Edit(vec![id.to_owned()]),
        )?;
        step(
            &mut m,
            "orbit while editing",
            Message::Camera(CameraMove::Orbit([5.0, 0.0])),
        )?;
        step(&mut m, "cancel edit", Message::CancelEdit)?;
    }
    step(&mut m, "undo", Message::Undo)?;
    step(&mut m, "redo", Message::Redo)?;
    Ok(())
}
