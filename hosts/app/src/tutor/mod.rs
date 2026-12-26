//! Tutorials made from part files: what a user would have clicked to end
//! up with the same part is worked out, played in the application and
//! filmed.
//!
//! `workpiece-app tutorial part.wpc -o film.mp4` starts with an empty
//! part (and, before it, with one for every part file it places) and makes
//! it step by step: each step with its tool of the ribbon, its fields
//! filled in by the controls that show, what it refers to clicked in the
//! view, sketches drawn. Nothing of the way is in the file: at every
//! moment all that the interface offers is tried on a copy, and what
//! brings the step nearest to what it is to be is done with the pointer
//! and the keys. What cannot be come to so is a finding, not a trick: it
//! is written down as something a user cannot do, and the step then taken
//! from the file so that the rest can go on. With `--check` there is no
//! film, only the findings. With `--length 90` the hand is as fast as it
//! has to be for the film to be about that many seconds long.

mod board;
mod fields;
mod player;
mod sketch;
mod stage;
mod view;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use eframe::egui;
use workpiece_part::{AnyOperation, Part};
use workpiece_ui::{Message, Tab};

use crate::ui::marks::Mark;
use player::{Made, Player, args_of, gap, kept_of};

const USAGE: &str = "usage: workpiece-app tutorial part.wpc [-o film.mp4] [--check] \
                     [--report report.json] [--only part.wpc] [--steps 5] [--length 90]";

/// Whether `args` ask for a tutorial, and its making.
pub fn run(args: &[String]) -> Option<anyhow::Result<()>> {
    (args.first().map(String::as_str) == Some("tutorial")).then(|| start(&args[1..]))
}

/// What is asked for.
struct Asked {
    part: PathBuf,
    film: Option<PathBuf>,
    report: Option<PathBuf>,
    only: Option<String>,
    steps: usize,
    /// How long the film is to be, in seconds.
    length: Option<f64>,
}

fn asked(args: &[String]) -> anyhow::Result<Asked> {
    let (mut part, mut film, mut report, mut only, mut check) = (None, None, None, None, false);
    let (mut steps, mut length) = (usize::MAX, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().context(USAGE);
        match arg.as_str() {
            "-o" => film = Some(std::path::absolute(value()?)?),
            "--report" => report = Some(std::path::absolute(value()?)?),
            "--only" => only = Some(value()?.clone()),
            "--steps" => steps = value()?.parse().context(USAGE)?,
            "--length" => length = Some(value()?.parse().context(USAGE)?),
            "--check" => check = true,
            path if part.is_none() && !path.starts_with('-') => {
                part = Some(std::path::absolute(path)?);
            }
            _ => anyhow::bail!(USAGE),
        }
    }
    anyhow::ensure!(check != film.is_some(), USAGE);
    Ok(Asked {
        part: part.context(USAGE)?,
        film,
        report,
        only,
        steps,
        length,
    })
}

/// Where a run works: a folder of its own, with settings of its own. (The
/// user's recent files and settings are not touched.)
const ROOM: &str = "WORKPIECE_TUTORIAL_ROOM";

fn start(args: &[String]) -> anyhow::Result<()> {
    let asked = asked(args)?;
    if let Some(room) = std::env::var_os(ROOM) {
        return make(&asked, Path::new(&room));
    }
    let room = std::env::temp_dir().join(format!("workpiece-tutorial-{}", std::process::id()));
    std::fs::create_dir_all(room.join("config"))?;
    std::fs::create_dir_all(room.join("parts"))?;
    let done = std::process::Command::new(std::env::current_exe()?)
        .arg("tutorial")
        .arg(&asked.part)
        .args(match &asked.film {
            Some(film) => vec!["-o".into(), film.clone().into_os_string()],
            None => vec!["--check".into()],
        })
        .args(
            asked
                .report
                .iter()
                .flat_map(|r| ["--report".as_ref(), r.as_os_str()]),
        )
        .args(asked.only.iter().flat_map(|o| ["--only", o.as_str()]))
        .args(["--steps", &asked.steps.to_string()])
        .args(
            asked
                .length
                .iter()
                .flat_map(|l| ["--length".to_owned(), l.to_string()]),
        )
        .env(ROOM, &room)
        .env("WORKPIECE_CONFIG_DIR", room.join("config"))
        .status();
    std::fs::remove_dir_all(&room)?;
    anyhow::ensure!(done?.success(), "the tutorial was not made");
    Ok(())
}

/// The part file `name` and all that it places, in the order they are
/// made: what is placed first.
fn gather(folder: &Path, name: &str, out: &mut Vec<(String, Part)>) -> anyhow::Result<()> {
    if out.iter().any(|(n, _)| n == name) {
        return Ok(());
    }
    let text = std::fs::read_to_string(folder.join(name))
        .with_context(|| format!("{name} cannot be read"))?;
    let part: Part = serde_json::from_str(&text).with_context(|| format!("{name} is no part"))?;
    let part = part.migrated();
    for op in part.program.iter().chain(&part.outputs) {
        if let Some((file, _)) = op.placed()
            && file.ends_with(".wpc")
        {
            gather(folder, file, out)?;
        }
        // (A component of a harness is a part of its own too.)
        for file in op.files() {
            if file.ends_with(".wpc") {
                gather(folder, file, out)?;
            }
        }
    }
    out.push((name.to_owned(), part));
    Ok(())
}

/// A name as it is said: without what files and steps need.
fn spoken(name: &str) -> String {
    name.trim_end_matches(".wpc").replace(['_', '-'], " ")
}

fn make(asked: &Asked, room: &Path) -> anyhow::Result<()> {
    // (What reads a step has to know the kinds there are.)
    workpiece_part::registry();
    let folder = asked.part.parent().context("the part is in no folder")?;
    let name = asked
        .part
        .file_name()
        .and_then(|n| n.to_str())
        .context("the part has no name")?;
    let mut parts = Vec::new();
    gather(folder, name, &mut parts)?;
    // (What an assembly drills into its parts it puts into them itself, once
    // its step is made.)
    for (_, part) in &mut parts {
        part.program.retain(|op| op.kind() != "AssemblyFeature");
    }
    let parts_room = room.join("parts");
    // (What the steps read besides parts is there: materials, shared
    // rules, pictures.)
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if entry.path().extension().is_some_and(|e| e == "json") {
            std::fs::copy(entry.path(), parts_room.join(entry.file_name()))?;
        }
    }
    let mut made: Vec<(String, Part)> = Vec::new();
    let mut steps = 0;
    for (path, part) in &parts {
        let aside = asked.only.as_ref().is_some_and(|only| only != path);
        let start = Part {
            program: Vec::new(),
            outputs: Vec::new(),
            cache: Default::default(),
            ..part.clone()
        };
        let first = if aside { part } else { &start };
        std::fs::write(parts_room.join(path), serde_json::to_string(first)?)?;
        if !aside {
            steps += part.program.len() + part.outputs.len();
            made.push((path.clone(), part.clone()));
        }
    }
    std::env::set_current_dir(&parts_room)?;
    let first = made.first().context("there is no such part")?.0.clone();
    let stage = stage::Stage::new(
        |gl| crate::App::new(gl, std::slice::from_ref(&first)),
        [1920, 1080],
        asked.film.as_deref(),
    )?;
    let mut player = Player {
        stage,
        part: first,
        step: String::new(),
        misses: Vec::new(),
        acts: 0,
        otherwise: 0,
        passed_over: Vec::new(),
        began: web_time::Instant::now(),
    };
    let mut done = 0;
    let all = made
        .iter()
        .flat_map(|(_, part)| part.program.iter().chain(&part.outputs).take(asked.steps));
    let mut pacing = asked.length.map(|length| Pacing {
        length,
        // (A step of ten things said takes about as many seconds.)
        rate: 1.0,
        left: all.map(much).sum(),
        done: (0.0, 0.0),
    });
    for (path, part) in &made {
        player.part.clone_from(path);
        player.stage.said.title = spoken(path);
        player.step = "opening".into();
        if player.model().active_part.as_deref() != Some(path) {
            let text = std::fs::read_to_string(path)?;
            let part: Part = serde_json::from_str(&text)?;
            let parts = BTreeMap::from([(path.clone(), part)]);
            player.tell(Message::Load {
                parts,
                open: Some(path.clone()),
            })?;
        }
        player.stage.settle();
        player.say("A new part");
        player.stage.rest(0.8);
        let all: Vec<&AnyOperation> = part
            .program
            .iter()
            .chain(&part.outputs)
            .take(asked.steps)
            .collect();
        for (k, op) in all.iter().enumerate() {
            player.stage.said.title = format!("{} · {}", spoken(path), spoken(op.id()));
            player.stage.said.along = done as f32 / steps.max(1) as f32;
            player.step = op.id().to_owned();
            let kept = kept_of(part, op.id());
            let before = player.misses.len();
            let (acts, clock) = (player.acts, web_time::Instant::now());
            let from = player.stage.filmed();
            if let Some(pacing) = &pacing {
                player.stage.pace = pacing.pace(from);
            }
            player.make_step(op, kept, all.get(k + 1).copied())?;
            if let Some(pacing) = &mut pacing {
                let took = (player.stage.filmed() - from) * player.stage.pace;
                pacing.passed(much(op), took);
            }
            done += 1;
            println!(
                "{path} {}/{} {} {}: {} acts, {:.1} s{}",
                k + 1,
                all.len(),
                op.kind(),
                op.id(),
                player.acts - acts,
                clock.elapsed().as_secs_f64(),
                match player.misses.len() - before {
                    0 => String::new(),
                    n => format!(", {n} not done by hand"),
                }
            );
            for miss in &player.misses[before..] {
                println!("    {}", miss.what);
            }
        }
        // As it was to be, and saved for what places it.
        let is = player
            .model()
            .workspace
            .parts
            .get(path)
            .context("the part is gone")?
            .clone();
        player.step = "the whole".into();
        for (a, b) in is
            .program
            .iter()
            .chain(&is.outputs)
            .zip(part.program.iter().chain(&part.outputs))
        {
            if a.id() != b.id() || a.kind() != b.kind() || gap(&args_of(a), &args_of(b)) > 0 {
                player.miss(format!("{} is not as in the file", b.id()));
            }
        }
        if let Some(why) = &player.model().viewport.shown.error {
            let why = format!("it does not build: {why}");
            player.miss(why);
        }
        std::fs::write(path, serde_json::to_string(&is)?)?;
        player.tell(Message::Saved(path.clone()))?;
        player.say("Done");
        player.stage.said.along = done as f32 / steps.max(1) as f32;
        player.stage.rest(1.2);
    }
    println!(
        "{done} steps, {} acts, {} not done by hand; {:.0} s of film, made in {:.0} s",
        player.acts,
        player.misses.len(),
        player.stage.filmed(),
        player.began.elapsed().as_secs_f64()
    );
    if let Some(report) = &asked.report {
        let misses: Vec<_> = player
            .misses
            .iter()
            .map(|m| serde_json::json!({"step": m.step, "what": m.what}))
            .collect();
        let said = serde_json::json!({
            "part": name,
            "steps": done,
            "acts": player.acts,
            "seconds": player.stage.filmed(),
            "by hand": misses.is_empty(),
            "ways in typed as numbers": player.otherwise,
            "orders not clicked through": player.passed_over,
            "not by hand": misses,
        });
        std::fs::write(report, serde_json::to_string_pretty(&said)?)?;
    }
    player.stage.finish()
}

/// How much there is to do for `op`: how much its arguments say.
fn much(op: &AnyOperation) -> f64 {
    fn leaves(value: &serde_json::Value) -> usize {
        match value {
            serde_json::Value::Array(all) => all.iter().map(leaves).sum(),
            serde_json::Value::Object(all) => all.values().map(leaves).sum(),
            _ => 1,
        }
    }
    4.0 + leaves(&args_of(op)) as f64
}

/// How fast the hand has to be for a film to be as long as is wished.
struct Pacing {
    length: f64,
    /// The seconds a unit of [`much`] takes a person, as it went so far.
    rate: f64,
    /// How much is still to do.
    left: f64,
    /// What is done, and the seconds a person would have taken.
    done: (f64, f64),
}

impl Pacing {
    fn pace(&self, filmed: f64) -> f64 {
        let seconds = (self.length - filmed).max(1.0);
        (self.left * self.rate / seconds).clamp(1.0, 40.0)
    }

    fn passed(&mut self, much: f64, took: f64) {
        self.left -= much;
        self.done = (self.done.0 + much, self.done.1 + took);
        // (Slow to believe the first few.)
        self.rate = (self.done.1 + 30.0) / (self.done.0 + 30.0);
    }
}

/// A tool of the ribbon: its tab, the menu it is in, its name.
struct Found {
    tab: Tab,
    menu: Option<String>,
    name: String,
    off: usize,
}

impl Player {
    /// The tool that starts a step nearest to `goal`.
    fn tool_for(&self, op: &AnyOperation, goal: &Made) -> Option<Found> {
        let mut best: Option<Found> = None;
        let here = self.model().tab;
        let tabs = std::iter::once(here).chain(Tab::ALL.into_iter().filter(|t| *t != here));
        for tab in tabs {
            let mut model = self.model().rehearsal();
            model.tab = tab;
            let ribbon = workpiece_ui::view::Ribbon::new(&model);
            let mut look = |tool: &workpiece_ui::view::Tool, menu: Option<&str>| {
                let Message::AddOperation { op: made, .. } = tool.button.click() else {
                    return;
                };
                if made.kind() != op.kind() || !tool.enabled {
                    return;
                }
                let off = gap(&args_of(&made), &goal.args);
                if best.as_ref().is_none_or(|b| off < b.off) {
                    best = Some(Found {
                        tab,
                        menu: menu.map(str::to_owned),
                        name: tool.button.label.clone(),
                        off,
                    });
                }
            };
            for tool in &ribbon.tools {
                look(tool, None);
                for item in &tool.menu {
                    look(item, Some(&tool.button.label));
                }
            }
        }
        best
    }

    /// Makes the step `op` of the file.
    fn make_step(
        &mut self,
        op: &AnyOperation,
        kept: serde_json::Value,
        next: Option<&AnyOperation>,
    ) -> anyhow::Result<()> {
        let mut goal = Made {
            args: args_of(op),
            kept,
        };
        // (A way in typed as numbers has no field: a user points at an edge
        // or a face for it. Only the instructions show it.)
        let mut typed = false;
        // (Where copies are comes of what they are copies of.)
        if matches!(op.kind(), "PatternPart" | "MirrorPart") {
            goal.kept = serde_json::json!({});
        }
        if let Some(hold) = goal.args.get_mut("hold").and_then(|h| h.as_object_mut()) {
            typed = hold.remove("approach").is_some();
            // (Nor a view for them: the button takes the one there is.)
            if hold.get("view").is_some_and(|v| v.get("Taken").is_some()) {
                hold.remove("view");
                typed = true;
            }
        }
        // (Its tool may have gone on to another by itself.)
        let started = self
            .model()
            .edited_step()
            .is_some_and(|e| e.kind() == op.kind());
        if !started {
            self.put_down();
            let part = self.model().focused_part().context("no part is open")?;
            let Some(found) = self.tool_for(op, &goal) else {
                self.miss(format!("no tool makes a {}", op.kind()));
                return self.tell(Message::AddOperation {
                    part,
                    op: op.clone(),
                });
            };
            self.say(found.name.clone());
            if self.model().tab != found.tab {
                self.click(&Mark::Tab(found.tab.label().to_owned()));
                self.stage.settle();
            }
            if let Some(menu) = &found.menu
                && self.stage.place(&Mark::Tool(found.name.clone())).is_none()
            {
                self.click(&Mark::Tool(menu.clone()));
                self.stage.rest(0.2);
            }
            self.click(&Mark::Tool(found.name.clone()));
            self.stage.settle();
        }
        if self
            .model()
            .edited_step()
            .is_none_or(|e| e.kind() != op.kind())
        {
            self.miss(format!("its tool did not start a {}", op.kind()));
            let part = self.model().focused_part().context("no part is open")?;
            self.put_down();
            return self.tell(Message::AddOperation {
                part,
                op: op.clone(),
            });
        }
        if op.kind() == "Sketch" {
            self.draw(op)?;
        } else if op.kind() == "Harness" {
            self.wire_up(op)?;
        } else if !self.fill(&mut goal) {
            // (The areas of a sketch are clicked once the sketch is.)
            let mut goal = self.areas(&goal);
            // (What has no field, the drill's diameter of a thread and the
            // depth of what goes through, is as it is.)
            if op.kind() == "Hole"
                && let Some(now) = self.now()
            {
                let idle = [
                    ("diameter", goal.args["kind"] == "Tapped"),
                    ("depth", goal.args["extent"] == "ThroughAll"),
                ];
                for (key, _) in idle.into_iter().filter(|(_, idle)| *idle) {
                    goal.args[key] = now.args[key].clone();
                }
            }
            // (Earlier and Later bring a step anywhere, one place a click:
            // hundreds of clicks for a large assembly, passed over.)
            if op.kind() == "Instructions"
                && let Some(now) = self.now()
                && let (Some(is), Some(to_be)) =
                    (now.args["order"].as_array(), goal.args["order"].as_array())
                && is.len() == to_be.len()
                && to_be.iter().all(|step| is.contains(step))
                && is != to_be
            {
                self.say("Earlier and Later put the steps in order");
                self.passed_over.push(op.id().to_owned());
                goal.args["order"] = now.args["order"].clone();
            }
            if !self.fill(&mut goal) && !(op.kind() == "HarnessWire" && self.routed(&mut goal)) {
                self.take_over(op, &goal)?;
            }
        }
        if typed {
            self.otherwise += 1;
        }
        // (The same said another way is said as in the file, which the steps
        // after it go by.)
        let as_said = self.now().is_some_and(|n| gap(&n.args, &args_of(op)) == 0);
        if !as_said && !matches!(op.kind(), "Sketch" | "Harness") {
            self.put_right(op)?;
        }
        self.say("Done");
        let id = self
            .model()
            .edited_step()
            .map_or_else(|| op.id().to_owned(), |e| e.id().to_owned());
        if !self.click(&Mark::Finish) {
            self.stage.key(egui::Key::Enter, egui::Modifiers::NONE);
        }
        self.stage.settle();
        if op.kind() == "Sketch" {
            self.home();
        }
        self.stage.rest(0.3);
        let again = self.model().edited_step().is_some_and(|e| e.id() != id);
        if again && next.is_none_or(|n| n.kind() != op.kind()) {
            self.put_down();
        }
        if id != op.id() {
            self.tell(Message::RenameOperation {
                path: vec![id],
                name: op.id().to_owned(),
            })?;
        }
        Ok(())
    }

    /// Puts down whatever tool is in the hand.
    fn put_down(&mut self) {
        for _ in 0..3 {
            if self.model().edited_step().is_none() {
                return;
            }
            self.stage.key(egui::Key::Escape, egui::Modifiers::NONE);
            self.stage.settle();
        }
        // (Escape puts down what the step is at; the button the step.)
        if self.model().edited_step().is_some()
            && let Err(why) = self.tell(Message::CancelEdit)
        {
            self.miss(format!("the step begun cannot be left: {why:#}"));
        }
    }

    /// Takes what a user could not come to from the file, and notes it.
    fn take_over(&mut self, op: &AnyOperation, goal: &Made) -> anyhow::Result<()> {
        let now = self.now().context("no step is edited")?;
        let mut said = Vec::new();
        differences("", &now.args, &goal.args, &mut said);
        differences("kept", &now.kept, &goal.kept, &mut said);
        for what in said.into_iter().take(12) {
            self.miss(what);
        }
        self.say("The rest is taken from the file");
        self.put_right(op)?;
        let part = self.model().focused_part().context("no part is open")?;
        let id = self
            .model()
            .edited_step()
            .map(|e| e.id().to_owned())
            .unwrap_or_default();
        if gap(&now.kept, &goal.kept) > 0
            && let Some(pose) = goal.kept.get("pose")
        {
            let pose: Vec<f64> = serde_json::from_value(pose.clone())?;
            self.tell(Message::Keep {
                part,
                id,
                kept: vec![("pose".into(), pose)],
            })?;
        }
        Ok(())
    }

    /// Routes the wire that is edited as `goal` has it, by hand; the last
    /// millimetres are then as in the file.
    fn routed(&mut self, goal: &mut player::Made) -> bool {
        let Some(off) = self.route(goal) else {
            return false;
        };
        self.log(&format!("the wire is dragged to within {off:.2} mm"));
        self.otherwise += 1;
        if let Some(now) = self.now() {
            goal.args["via"] = now.args["via"].clone();
        }
        self.fill(goal)
    }

    /// Has the edited step as `op` is.
    fn put_right(&mut self, op: &AnyOperation) -> anyhow::Result<()> {
        let part = self.model().focused_part().context("no part is open")?;
        let mut new = op.clone();
        let id = self.model().edited_step().map(|e| e.id().to_owned());
        new.set_id(id.unwrap_or_default());
        self.tell(Message::ReplaceOperation { part, op: new })
    }
}

/// Where `a` is not `b`, in words.
fn differences(at: &str, a: &serde_json::Value, b: &serde_json::Value, out: &mut Vec<String>) {
    use serde_json::Value;
    if gap(a, b) == 0 {
        return;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) if x.keys().eq(y.keys()) => {
            for (k, v) in x {
                differences(&format!("{at}/{k}"), v, &y[k], out);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (k, (v, w)) in x.iter().zip(y).enumerate() {
                differences(&format!("{at}/{k}"), v, w, out);
            }
        }
        _ => {
            let short = |v: &Value| v.to_string().chars().take(160).collect::<String>();
            out.push(format!(
                "{at}: {} is not to be come to from {}",
                short(b),
                short(a)
            ));
        }
    }
}
