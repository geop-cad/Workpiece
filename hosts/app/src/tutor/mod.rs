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
//! film, only the findings. A film opens with the finished part, turning
//! round once. With `--length 90` the hand is as fast as it
//! has to be for the film to be about that many seconds long. A long film
//! can be made in pieces: `--only part.wpc --from 21 --steps 20` begins with
//! the first twenty steps as they are in the file, and takes its share of
//! the `--length` of the whole.

mod board;
mod fields;
pub mod making;
mod mates;
mod motion;
mod paper;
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
                     [--report report.json] [--only part.wpc] [--from 6] [--steps 5] [--length 90]";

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
    /// The first step that is made (told from 1), if the film is a piece of
    /// a longer one.
    from: Option<usize>,
    steps: usize,
    /// How long the film is to be, in seconds.
    length: Option<f64>,
}

fn asked(args: &[String]) -> anyhow::Result<Asked> {
    let (mut part, mut film, mut report, mut only, mut check) = (None, None, None, None, false);
    let (mut from, mut steps, mut length) = (None, usize::MAX, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().context(USAGE);
        match arg.as_str() {
            "-o" => film = Some(std::path::absolute(value()?)?),
            "--report" => report = Some(std::path::absolute(value()?)?),
            "--only" => only = Some(value()?.clone()),
            "--from" => from = Some(value()?.parse().context(USAGE)?),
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
    anyhow::ensure!(
        from != Some(0) && (from.is_none() || only.is_some()),
        "steps are told from 1, and --from needs --only: the part they are of"
    );
    Ok(Asked {
        part: part.context(USAGE)?,
        film,
        report,
        only,
        from,
        steps,
        length,
    })
}

/// How long the finished part turns before a film's first step, in seconds.
const TEASER: f64 = 5.0;

/// Where a run works: a folder of its own, with settings of its own. (The
/// user's recent files and settings are not touched.)
const ROOM: &str = "WORKPIECE_TUTORIAL_ROOM";

fn start(args: &[String]) -> anyhow::Result<()> {
    let asked = asked(args)?;
    if let Some(room) = std::env::var_os(ROOM) {
        return make(&asked, Path::new(&room));
    }
    let room = std::env::temp_dir().join(format!("workpiece-tutorial-{}", std::process::id()));
    let done = command(&asked, &room).and_then(|mut c| Ok(c.status()?));
    std::fs::remove_dir_all(&room)?;
    anyhow::ensure!(done?.success(), "the tutorial was not made");
    Ok(())
}

/// This program again, to make what is `asked` for in `room`.
fn command(asked: &Asked, room: &Path) -> anyhow::Result<std::process::Command> {
    std::fs::create_dir_all(room.join("config"))?;
    std::fs::create_dir_all(room.join("parts"))?;
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command.arg("tutorial").arg(&asked.part);
    match &asked.film {
        Some(film) => command.arg("-o").arg(film),
        None => command.arg("--check"),
    };
    if let Some(report) = &asked.report {
        command.arg("--report").arg(report);
    }
    if let Some(only) = &asked.only {
        command.args(["--only", only]);
    }
    if let Some(from) = asked.from {
        command.args(["--from", &from.to_string()]);
    }
    command.args(["--steps", &asked.steps.to_string()]);
    if let Some(length) = asked.length {
        command.args(["--length", &length.to_string()]);
    }
    command
        .env(ROOM, room)
        .env("WORKPIECE_CONFIG_DIR", room.join("config"));
    Ok(command)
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

/// `part` with no more than its first `n` steps.
fn begun(part: &Part, n: usize) -> Part {
    let program: Vec<AnyOperation> = part.program.iter().take(n).cloned().collect();
    let after = n - program.len();
    let outputs: Vec<AnyOperation> = part.outputs.iter().take(after).cloned().collect();
    let mut cache = part.cache.clone();
    for op in part.program.iter().chain(&part.outputs).skip(n) {
        cache.replace(op.id(), []);
    }
    Part {
        program,
        outputs,
        cache,
        ..part.clone()
    }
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
    let parts_room = room.join("parts");
    // (What the steps read besides parts is there: materials, shared
    // rules, pictures.)
    let beside = |to: &Path| -> anyhow::Result<()> {
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            if entry.path().extension().is_some_and(|e| e == "json") {
                std::fs::copy(entry.path(), to.join(entry.file_name()))?;
            }
        }
        Ok(())
    };
    beside(&parts_room)?;
    // (As it is once it is made: what a film opens with.)
    let finished = room.join("finished");
    if asked.film.is_some() {
        std::fs::create_dir_all(&finished)?;
        beside(&finished)?;
        for (path, part) in &parts {
            std::fs::write(finished.join(path), serde_json::to_string(part)?)?;
        }
    }
    // (What an assembly drills into its parts it puts into them itself, once
    // its step is made.)
    // (All but those of the steps before the first: they are made already.)
    let skipped = asked.from.map_or(0, |n| n - 1);
    let whole = parts
        .iter()
        .find(|(path, _)| Some(path) == asked.only.as_ref());
    let before: Vec<String> = whole.map_or_else(Vec::new, |(_, part)| {
        let before = part.program.iter().take(skipped);
        before.map(|op| op.id().to_owned()).collect()
    });
    for (_, part) in &mut parts {
        part.program.retain(|op| {
            let of = workpiece_part::features::stands_for(op);
            of.is_none_or(|of| {
                asked.only.as_ref() == Some(&of.assembly) && before.contains(&of.feature)
            })
        });
    }
    let mut made: Vec<(String, Part)> = Vec::new();
    let mut steps = 0;
    for (path, part) in &parts {
        let aside = asked.only.as_ref().is_some_and(|only| only != path);
        let start = begun(part, skipped);
        let first = if aside { part } else { &start };
        std::fs::write(parts_room.join(path), serde_json::to_string(first)?)?;
        if !aside {
            steps += part.program.len() + part.outputs.len();
            made.push((path.clone(), part.clone()));
        }
    }
    let first = made.first().context("there is no such part")?.0.clone();
    let begin = |gl: Option<&eframe::glow::Context>| {
        std::env::set_current_dir(&parts_room)?;
        crate::App::new(gl, std::slice::from_ref(&first))
    };
    let size = [1920, 1080];
    let stage = match (&asked.film, made.last()) {
        (Some(film), Some((last, _))) => {
            std::env::set_current_dir(&finished)?;
            let whole = |gl: Option<&eframe::glow::Context>| {
                crate::App::new(gl, std::slice::from_ref(last))
            };
            let mut stage = stage::Stage::new(whole, size, Some(film))?;
            if skipped == 0 {
                stage.show_off(TEASER, spoken(last));
            }
            stage.enter(begin)?;
            stage
        }
        _ => stage::Stage::new(begin, size, None)?,
    };
    let mut player = Player {
        stage,
        part: first,
        step: String::new(),
        misses: Vec::new(),
        moved: Vec::new(),
        acts: 0,
        otherwise: 0,
        began: web_time::Instant::now(),
    };
    let mut done = skipped;
    let whole = (made.iter()).flat_map(|(_, part)| part.program.iter().chain(&part.outputs));
    let whole: f64 = whole.map(much).sum();
    let all = made.iter().flat_map(|(_, part)| {
        let all = part.program.iter().chain(&part.outputs);
        all.skip(skipped).take(asked.steps)
    });
    let left: f64 = all.map(much).sum();
    let mut pacing = asked.length.map(|length| Pacing {
        length: match asked.from {
            Some(_) => length * left / whole.max(1.0),
            None => length,
        },
        // (A step of ten things said takes about as many seconds.)
        rate: 1.0,
        left,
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
        if skipped == 0 {
            player.say("A new part");
            player.stage.rest(0.8);
        }
        let all: Vec<&AnyOperation> = part
            .program
            .iter()
            .chain(&part.outputs)
            .take(skipped.saturating_add(asked.steps))
            .collect();
        for (k, op) in all.iter().enumerate().skip(skipped) {
            player.stage.said.title = format!("{} · {}", spoken(path), spoken(op.id()));
            player.stage.said.along = done as f32 / steps.max(1) as f32;
            player.step = op.id().to_owned();
            if std::env::var_os(making::PROGRESS).is_some() {
                let step = format!("{}: {}", spoken(path), spoken(op.id()));
                println!("{}", making::said(done, steps, &step));
            }
            let kept = kept_of(part, op.id());
            let (before, stood) = (player.misses.len(), player.moved.len());
            let (acts, clock) = (player.acts, web_time::Instant::now());
            let from = player.stage.filmed();
            if let Some(pacing) = &pacing {
                player.stage.pace = pacing.pace(from);
            }
            player.make_step(op, kept, all.get(k + 1).copied())?;
            let so_far: Vec<&str> = all[..=k].iter().map(|op| op.id()).collect();
            player.straighten(part, &so_far)?;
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
            for moved in &player.moved[stood..] {
                println!("    (moved on in its motion, and put back: {})", moved.what);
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
        player.stage.said.along = done as f32 / steps.max(1) as f32;
        if all.len() == part.program.len() + part.outputs.len() {
            player.say("Done");
            player.stage.rest(1.2);
        }
    }
    println!(
        "{} steps, {} acts, {} not done by hand; {:.0} s of film, made in {:.0} s",
        done - skipped,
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
        let moved: Vec<_> = player
            .moved
            .iter()
            .map(|m| serde_json::json!({"step": m.step, "by": m.what}))
            .collect();
        let said = serde_json::json!({
            "part": name,
            "steps": done - skipped,
            "acts": player.acts,
            "seconds": player.stage.filmed(),
            "by hand": misses.is_empty(),
            "ways in typed as numbers": player.otherwise,
            "moved on in their motion, and put back": moved,
            "not by hand": misses,
        });
        std::fs::write(report, serde_json::to_string_pretty(&said)?)?;
    }
    player.stage.finish()
}

/// The texts among `all`.
fn strings(all: &[serde_json::Value]) -> Vec<String> {
    all.iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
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
        // (A view for the instructions has no field: the button takes the
        // one there is.)
        let mut typed = false;
        // (Where copies are comes of what they are copies of.)
        if matches!(op.kind(), "PatternPart" | "MirrorPart") {
            goal.kept = serde_json::json!({});
        }
        if let Some(hold) = goal.args.get_mut("hold").and_then(|h| h.as_object_mut())
            && hold.get("view").is_some_and(|v| v.get("Taken").is_some())
        {
            hold.remove("view");
            typed = true;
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
        let called = op.id().to_owned();
        // (A library part's faces are called after its step, which has the
        // name in the file only once it is done.)
        let mut op = op.clone();
        if let Some(id) = self.model().edited_step().map(|e| e.id().to_owned())
            && !matches!(op.kind(), "AddPart" | "Mate")
            && goal.args.get("hold").is_some()
        {
            op.follow_rename(&called, &id);
            goal.args["hold"]["mates"] = args_of(&op)["hold"]["mates"].take();
        }
        let op = &op;
        // (Earlier and Later bring a step anywhere, one place a click; the
        // assembly taken apart says it with a click a part.)
        if op.kind() == "Instructions"
            && let Some(now) = self.now()
            && let Some(to_be) = goal.args["order"].as_array()
            && !to_be.is_empty()
            && now.args["order"] != goal.args["order"]
        {
            self.take_apart(&strings(to_be));
        }
        if op.kind() == "Instructions" {
            self.say_notes(&goal);
        }
        if op.kind() == "Sketch" {
            self.draw(op)?;
        } else if op.kind() == "Harness" {
            self.wire_up(op)?;
        } else if op.kind() == "Drawing" {
            self.draw_up(op)?;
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
            if !self.fill(&mut goal) && !(op.kind() == "HarnessWire" && self.routed(&mut goal)) {
                self.take_over(op, &goal)?;
            }
        }
        // (A linkage stands somewhere in its motion once its parts are mated:
        // near where the file has it, it is put there.)
        if let Some(now) = self.now()
            && let Some((by, turned)) = now.lies(&goal)
            && now.off(&goal) > 0
            && gap(&now.args, &goal.args) == 0
        {
            self.moved.push(player::Miss {
                step: format!("{}: {}", self.part, self.step),
                what: format!("{by:.2} mm, {turned:.2}°"),
            });
            self.keep_as(&now, &goal)?;
        }
        if typed {
            self.otherwise += 1;
        }
        // (The same said another way is said as in the file, which the steps
        // after it go by.)
        let as_said = self.now().is_some_and(|n| gap(&n.args, &args_of(op)) == 0);
        if !as_said && !matches!(op.kind(), "Sketch" | "Harness" | "Drawing") {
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
        if id != called {
            self.tell(Message::RenameOperation {
                path: vec![id],
                name: called,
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
        self.keep_as(&now, goal)
    }

    /// Has what is placed where `goal` has it, `now` being how it was.
    fn keep_as(&mut self, now: &Made, goal: &Made) -> anyhow::Result<()> {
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

    /// Has the wire that is edited find its way by itself: the button for it
    /// is pressed, and what it comes to is waited for.
    fn routed(&mut self, goal: &mut Made) -> bool {
        let all = fields::acts(self.model(), goal);
        let Some(act) = all.into_iter().find(|a| a.said == "Route it") else {
            return false;
        };
        self.say(act.said.clone());
        if let Err(why) = self.work(&act) {
            self.log(&format!("{}: {why:#}", act.said));
            return false;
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
        // (The kinds of a thing that has several are its one key: those are
        // said whole.)
        (Value::Object(x), Value::Object(y))
            if x.keys().eq(y.keys()) || x.len().min(y.len()) > 1 =>
        {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                let of = |all: &serde_json::Map<String, Value>| all.get(k).cloned();
                let (v, w) = (of(x).unwrap_or_default(), of(y).unwrap_or_default());
                differences(&format!("{at}/{k}"), &v, &w, out);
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
