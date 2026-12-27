//! Filling in a step's dialog: of all that its fields can do now, what
//! brings the step nearest to what it is to be is done, until it is that.

use std::collections::BTreeSet;

use anyhow::Context as _;
use eframe::egui;
use serde_json::Value;
use workpiece_core::math::Axis;
use workpiece_core::{Source, Widget};
use workpiece_ui::view::EditDialog;
use workpiece_ui::{Message, Model};

use super::mates;
use super::player::{Made, Player, after, gap, now_of, wanted};
use crate::ui::marks::{Bit, Mark, Pane};

/// How a control is worked.
#[derive(Debug, Clone, PartialEq)]
pub enum How {
    /// It is clicked.
    Click(Bit),
    /// Its option is chosen, called so.
    Choose(usize, String),
    /// A text is typed into it.
    Type(Bit, String),
    /// A text of several lines is written into it.
    Write(String),
    /// A file is chosen.
    File(String),
    /// What it takes is picked in the view.
    Pick(Source),
    /// A colour is typed into what its swatch opens.
    Colour(String),
    /// A port or a joint is picked in the view.
    Point(glam::DVec3),
    /// What is on the sheet it is edited on is clicked, there.
    Sheet(workpiece_core::math::Point2),
}

/// Something a user can do in a dialog.
#[derive(Debug, Clone)]
pub struct Act {
    pub pane: Pane,
    pub path: Vec<usize>,
    pub how: How,
    /// What is said of it.
    pub said: String,
    /// What the step is then; none for what changes only how it is edited.
    pub made: Option<Made>,
    pub message: Message,
}

/// Every pane of `dialog`.
fn panes(dialog: &EditDialog) -> Vec<(Pane, Vec<usize>, &Widget<Message>)> {
    let mut out = vec![(Pane::Dialog, Vec::new(), dialog.fields())];
    out.extend(dialog.inspector().map(|w| (Pane::Inspector, beside(w), w)));
    for (k, (_, w)) in dialog.pinned().enumerate() {
        out.push((Pane::Pinned, vec![k], w));
    }
    out
}

/// Where the widget paths of the panel at the side start (apart from the
/// dialog's; one row by itself is the first).
pub fn beside(inspector: &Widget<Message>) -> Vec<usize> {
    match inspector {
        Widget::VBox(_) => vec![usize::MAX],
        _ => vec![usize::MAX, 0],
    }
}

/// `value` as a person types it.
pub fn typed(value: f64) -> String {
    let text = format!("{value:.9}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    match text {
        "-0" | "" => "0".to_owned(),
        text => text.to_owned(),
    }
}

/// What is typed into the field `n`, of where a part stands on its joint,
/// for it to be at `to`; nothing for another field. (How far it moves from
/// where it is says how much, not which way: both are said.)
fn stood(
    n: &workpiece_core::widgets::NumericInput<Message>,
    to: &workpiece_core::Pose,
    now: &Made,
) -> Vec<String> {
    let turns = match n.label.as_str() {
        "Turned to (°)" => true,
        "Along" => false,
        _ => return Vec::new(),
    };
    let at = |v: f64| {
        let made = after(&n.set(v)?, now)?;
        let v: Vec<f64> = serde_json::from_value(made.kept.get("pose")?.clone()).ok()?;
        let [x, y, z, a, b, c, d] = v[..] else {
            return None;
        };
        let turn = glam::DQuat::from_xyzw(a, b, c, d);
        Some(workpiece_core::Pose::from_rotation_translation(
            turn,
            glam::DVec3::new(x, y, z),
        ))
    };
    let Some(from) = at(n.value + 1.0) else {
        return Vec::new();
    };
    let by = match turns {
        true => {
            let by = to.rotation() * from.rotation().inverse();
            2.0 * libm::atan2(by.xyz().length(), by.w).to_degrees()
        }
        false => (to.translation() - from.translation()).length(),
    };
    [by, -by]
        .map(|by| {
            let v = n.value + 1.0 + by;
            // (As the field shows it: within half a turn.)
            let v = if turns {
                v - 360.0 * ((v + 180.0) / 360.0 - 1e-9).floor()
            } else {
                v
            };
            typed((v * 1e6).round() / 1e6)
        })
        .into()
}

/// Whether a list of `goal` has something before `source` that `now` has
/// not yet.
fn early(goal: &Value, now: &Value, source: &Source) -> bool {
    fn has(all: &Value, one: &Value) -> bool {
        all == one
            || match all {
                Value::Array(all) => all.iter().any(|v| has(v, one)),
                Value::Object(all) => all.values().any(|v| has(v, one)),
                _ => false,
            }
    }
    let Ok(source) = serde_json::to_value(source) else {
        return false;
    };
    let mut stack = vec![goal];
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(all) => {
                if let Some(k) = all.iter().position(|v| *v == source)
                    && all[..k].iter().any(|v| !has(now, v))
                {
                    return true;
                }
                stack.extend(all);
            }
            Value::Object(all) => stack.extend(all.values()),
            _ => {}
        }
    }
    false
}

/// All that can be done in the dialog of `model` to bring it nearer to
/// `goal`; and what only changes how the step is edited.
pub fn acts(model: &Model, goal: &Made) -> Vec<Act> {
    let (Some(dialog), Some(now)) = (EditDialog::new(model), now_of(model)) else {
        return Vec::new();
    };
    let mut parts = wanted(&now.args, &goal.args);
    parts.extend(wanted(&now.kept, &goal.kept));
    let numbers: Vec<f64> = parts.iter().filter_map(Value::as_f64).collect();
    let words: BTreeSet<&str> = parts.iter().filter_map(Value::as_str).collect();
    // (Whatever is named anywhere: a list has its members in order, so
    // one that is there may still be one that is not in its place.)
    let mut sources: Vec<Source> = Vec::new();
    for part in &parts {
        if let Ok(source) = serde_json::from_value::<Source>(part.clone())
            && !sources.contains(&source)
        {
            sources.push(source);
        }
        // A place on a placed part, said by the part and what of it.
        if let (Some(at), Some(what)) = (part.get("instance"), part.get("source"))
            && let (Ok(at), Ok(what)) = (
                serde_json::from_value::<Vec<String>>(at.clone()),
                serde_json::from_value::<Source>(what.clone()),
            )
        {
            sources.push(Source::placed(&at, what));
        }
    }
    let poses: Vec<workpiece_core::Pose> = parts
        .iter()
        .filter_map(|p| {
            serde_json::from_value(p.clone()).ok().or_else(|| {
                // (As kept: the place, then the quaternion.)
                let v: Vec<f64> = serde_json::from_value(p.clone()).ok()?;
                let [x, y, z, a, b, c, d] = v[..] else {
                    return None;
                };
                serde_json::from_value(serde_json::json!({
                    "translation": [x, y, z], "rotation": [a, b, c, d]
                }))
                .ok()
            })
        })
        .collect();
    let mut out = Vec::new();
    let mut add = |pane, path: &[usize], how, said: String, message: Message| {
        // (What has no caption is said by itself.)
        let said = said.trim_start_matches(": ").trim().to_owned();
        let made = after(&message, &now);
        if made.as_ref() != Some(&now) {
            out.push(Act {
                pane,
                path: path.to_vec(),
                how,
                said,
                made,
                message,
            });
        }
    };
    // What a click on the sheet takes, where the step is something of what
    // is on it. (A sheet that is itself what is made is worked by hand:
    // see [`super::board`].)
    if let Some(board) = dialog.board()
        && model.edited_step().is_some_and(|s| s.kind() != "Harness")
    {
        for (name, at) in &board.named {
            let view = workpiece_core::handles::CanvasView {
                pixel: 0.3,
                right: glam::DVec2::X,
                up: glam::DVec2::Y,
                middle: glam::DVec2::ZERO,
            };
            let click = workpiece_core::handles::CanvasEvent {
                kind: workpiece_core::handles::CanvasEventKind::Click,
                at: *at,
                add: false,
                free: false,
                view,
            };
            if let Some(m) = board.event(click)
                && after(&m, &now).is_some_and(|made| made != now)
            {
                add(Pane::Dialog, &[], How::Sheet(*at), name.clone(), m);
            }
        }
    }
    for (pane, start, root) in panes(&dialog) {
        let mut stack = vec![(start, root)];
        while let Some((path, widget)) = stack.pop() {
            for (k, child) in widget.children().iter().enumerate().rev() {
                let mut path = path.clone();
                path.push(k);
                stack.push((path, child));
            }
            match widget {
                Widget::Button(b) => {
                    add(
                        pane,
                        &path,
                        How::Click(Bit::Whole),
                        b.label.clone(),
                        b.click(),
                    );
                }
                Widget::ToolButton(b) => {
                    if let Some(m) = b.click() {
                        add(pane, &path, How::Click(Bit::Whole), b.label.clone(), m);
                    }
                }
                Widget::Check(c) => {
                    if let Some(m) = c.toggle() {
                        add(pane, &path, How::Click(Bit::Whole), c.label.clone(), m);
                    }
                }
                Widget::Choice(c) => {
                    // (Of a catalogue, only what the goal could mean by
                    // its words: every one made to look is slow.)
                    let many = c.options.len() > 60;
                    for (i, option) in c.options.iter().enumerate() {
                        if i == c.selected
                            || many
                                && !words.iter().any(|w| {
                                    w.len() > 1 && (option.contains(w) || w.contains(&**option))
                                })
                        {
                            continue;
                        }
                        if let Some(m) = c.set(i) {
                            let said = format!("{}: {option}", c.label);
                            add(pane, &path, How::Choose(i, option.clone()), said, m);
                        }
                    }
                }
                Widget::NumericInput(n) => {
                    let mut tried = BTreeSet::new();
                    let texts = numbers.iter().map(|v| typed(*v));
                    // (How far it is turned about its joint, or along it,
                    // is said by where it is to be.)
                    let stood = poses.iter().flat_map(|to| stood(n, to, &now));
                    let formulas = words.iter().map(|w| (*w).to_owned());
                    for text in texts
                        .chain(stood)
                        .chain(formulas.filter(|_| n.on_text.is_some()))
                    {
                        if tried.insert(text.clone())
                            && let Some(m) = n
                                .enter(&text)
                                .or_else(|| text.parse().ok().and_then(|v| n.set(v)))
                        {
                            let said = format!("{} {text}", n.label);
                            add(pane, &path, How::Type(Bit::Whole, text), said, m);
                        }
                    }
                }
                Widget::TextInput(t) => {
                    for word in &words {
                        let said = format!("{} {word}", t.label);
                        let how = match t.multiline {
                            true => How::Write((*word).to_owned()),
                            false => How::Type(Bit::Whole, (*word).to_owned()),
                        };
                        add(pane, &path, how, said, t.set(*word));
                    }
                }
                Widget::ColourInput(c) => {
                    for part in &parts {
                        if let Ok(colour) = serde_json::from_value::<[u8; 3]>(part.clone())
                            && c.value != Some(colour)
                        {
                            let [r, g, b] = colour;
                            let text = format!("#{r:02X}{g:02X}{b:02X}");
                            let said = format!("{} {text}", c.label);
                            add(pane, &path, How::Colour(text), said, c.set(Some(colour)));
                        }
                    }
                }
                Widget::PoseInput(p) => {
                    for pose in &poses {
                        let like = workpiece_core::widgets::PoseInput::new("", *pose, |p| p);
                        for (k, axis) in Axis::ALL.into_iter().enumerate() {
                            let v = like.position()[k];
                            if let Some(m) = p.set_position(axis, v) {
                                let how = How::Type(Bit::Number(k), typed(v));
                                add(pane, &path, how, format!("{axis:?} {}", typed(v)), m);
                            }
                            let v = like.angles()[k];
                            if let Some(m) = p.set_angle(axis, v) {
                                let how = How::Type(Bit::Number(3 + k), typed(v));
                                add(
                                    pane,
                                    &path,
                                    how,
                                    format!("Turned about {axis:?} {}°", typed(v)),
                                    m,
                                );
                            }
                        }
                    }
                }
                Widget::FileInput(f) => {
                    for word in &words {
                        if word.ends_with(&f.extension) {
                            let how = How::File((*word).to_owned());
                            add(
                                pane,
                                &path,
                                how,
                                format!("{} {word}", f.label),
                                f.set(*word),
                            );
                        }
                    }
                }
                Widget::ReferenceInput(r) => {
                    // (A placed part meant by its name: clicked on.)
                    if r.placed && r.kind == workpiece_core::ReferenceKind::Body {
                        for word in &words {
                            let there = model.viewport.shown.before.instances.contains_key(*word);
                            let source = model.a_place_on(word);
                            if there && let Some(source) = source {
                                let said = format!("{}: {word}", r.label);
                                add(pane, &path, How::Pick(source.clone()), said, r.set(source));
                            }
                        }
                    }
                    for source in &sources {
                        if r.value.as_ref() != Some(source) {
                            let said = format!("{}: {}", r.label, source.name());
                            add(
                                pane,
                                &path,
                                How::Pick(source.clone()),
                                said,
                                r.set(source.clone()),
                            );
                        }
                    }
                    if r.value.is_some()
                        && let Some(m) = r.clear()
                    {
                        add(
                            pane,
                            &path,
                            How::Click(Bit::Clear),
                            format!("{} emptied", r.label),
                            m,
                        );
                    }
                }
                Widget::ReferenceList(r) => {
                    for source in &sources {
                        // (In the order of the list: what is made of the
                        // first is called so.)
                        if early(&goal.args, &now.args, source) {
                            continue;
                        }
                        let said = format!("{}: {}", r.label, source.name());
                        let m = r.pick_adding(source.clone(), None, false, model.picking_row());
                        add(pane, &path, How::Pick(source.clone()), said, m);
                    }
                }
                Widget::PortInput(p) => {
                    for (k, offer) in p.offers.iter().enumerate() {
                        if let Ok(m) = p.set(k) {
                            let pose = model.viewport.shown.pose;
                            let how = How::Point((pose * offer.at).translation());
                            add(pane, &path, how, offer.said.clone(), m);
                        }
                    }
                }
                Widget::JointInput(j) => {
                    for word in &words {
                        if let Some(at) = model.joint_place(word) {
                            let said = format!("{} {word}", j.label);
                            add(pane, &path, How::Point(at), said, j.set((*word).to_owned()));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

impl Player {
    /// Fills in the edited step's dialog until the step is `goal`; false
    /// where a user could not come any nearer.
    pub fn fill(&mut self, goal: &mut Made) -> bool {
        // (Mates are made one after the other, once the part is there.)
        if mates::classic(goal)
            && let Some(now) = self.now()
            && now.args["hold"]["mates"] != goal.args["hold"]["mates"]
        {
            let mut before = mates::but_held(goal, &now);
            self.fill_in(&mut before, true);
            if !self.mate_up(goal) {
                self.fill_in(&mut before, true);
                return false;
            }
        } else if let Some(now) = self.now()
            && mates::by_its_own(goal, &now)
        {
            // (Its own first, while it still stands clear: once it is where
            // it goes that may well be hidden.)
            self.fill_in(&mut mates::but_held(goal, &now), true);
            self.take_own(goal);
        }
        self.fill_in(goal, false)
    }

    /// The same, without the mates; `unheld`, but for how it is held.
    fn fill_in(&mut self, goal: &mut Made, unheld: bool) -> bool {
        // What was tried, and did not come to what it was to.
        let mut failed: Vec<(Pane, Vec<usize>, String)> = Vec::new();
        let mut again = false;
        // The ways of editing gone through since the step last came nearer.
        let mut modes: Vec<(Pane, Vec<usize>, String)> = Vec::new();
        let mut least = usize::MAX;
        // How often each was done since then.
        let mut done_so_far = std::collections::HashMap::new();
        for _ in 0..400 {
            let Some(now) = self.now() else {
                return false;
            };
            if unheld {
                *goal = mates::but_held(goal, &now);
            }
            let off = now.off(goal);
            if off == 0 {
                return true;
            }
            if off < least {
                least = off;
                modes.clear();
                done_so_far.clear();
            }
            let fresh = |a: &Act, failed: &[(Pane, Vec<usize>, String)]| {
                !failed
                    .iter()
                    .any(|(p, w, s)| *p == a.pane && *w == a.path && *s == a.said)
            };
            let all = acts(self.model(), goal);
            // (How it is held is not looked at, before it is mated.)
            let wanted = goal.clone();
            let away = |made: &Made| match unheld {
                true => made.off(&mates::but_held(&wanted, made)),
                false => made.off(&wanted),
            };
            let mut best: Option<(usize, Act)> = None;
            for act in all.iter().filter(|a| fresh(a, &failed)) {
                let Some(made) = &act.made else { continue };
                let left = away(made);
                if left < off && best.as_ref().is_none_or(|(b, _)| left < *b) {
                    best = Some((left, act.clone()));
                }
            }
            // A connector takes what is pointed at, not a name: tried in
            // the view.
            if best.is_none() && !unheld && self.connect(goal, off) == Some(true) {
                continue;
            }
            // All is said that can be, and it stands a little on in the
            // motion its mates leave it.
            let near = now.lies(goal).is_some_and(|by| by.0 < 10.0 && by.1 < 5.0);
            if best.is_none() && near && now.off(goal) > 0 && gap(&now.args, &goal.args) == 0 {
                return true;
            }
            // Nothing helps at once: what helps once the step is edited
            // another way (a mode, a row opened, a tool of the dialog).
            if best.is_none() {
                for act in all.iter().filter(|a| fresh(a, &failed) && fresh(a, &modes)) {
                    let mut trial = self.model().rehearsal();
                    if trial.update(act.message.clone()).is_err() {
                        continue;
                    }
                    let Some(then) = now_of(&trial) else { continue };
                    // (No worse than one choice further off.)
                    let nearest = acts(&trial, goal)
                        .into_iter()
                        .filter(|a| fresh(a, &failed))
                        .filter_map(|a| Some(away(&a.made?)))
                        .min()
                        .unwrap_or(usize::MAX)
                        .min(away(&then));
                    if nearest < off && best.as_ref().is_none_or(|(b, _)| nearest < *b) {
                        best = Some((nearest, act.clone()));
                    }
                }
            }
            let Some((_, act)) = best else {
                return false;
            };
            if act.made.as_ref().is_none_or(|m| away(m) >= off) {
                modes.push((act.pane, act.path.clone(), act.said.clone()));
            }
            // (What is done over and over and leaves it as far off, a number
            // rounded as it is typed, will not do.)
            let key = (act.pane, act.path.clone(), act.said.clone());
            let times = done_so_far.entry(key.clone()).or_insert(0_usize);
            *times += 1;
            if *times > 3 {
                failed.push(key);
                continue;
            }
            self.say(act.said.clone());
            let before = self.now();
            let done = self.work(&act);
            if let Err(why) = &done {
                self.log(&format!("{}: {why:#}", act.said));
            }
            if done.is_err() || self.now() == before && act.made.is_some() {
                // (Once more: it may have moved from under the pointer.)
                if again || done.is_err() {
                    failed.push((act.pane, act.path, act.said));
                }
                again = !again;
            } else {
                again = false;
            }
        }
        false
    }

    /// Works the control of `act` as a user does.
    pub fn work(&mut self, act: &Act) -> anyhow::Result<()> {
        let mark = |bit| Mark::Field(act.pane, act.path.clone(), bit);
        match &act.how {
            How::Click(bit) => {
                anyhow::ensure!(self.click(&mark(*bit)), "{} does not show", act.said);
            }
            How::Choose(i, name) => {
                let option = mark(Bit::Option(*i));
                if self.stage.place(&option).is_none() {
                    if self.stage.place(&mark(Bit::Search)).is_some() {
                        self.click(&mark(Bit::Search));
                        // (What it is called, not all that is said of it.)
                        let short = name.split(" · ").next().unwrap_or(name);
                        self.stage.type_over(short);
                        self.stage.rest(0.2);
                    } else {
                        anyhow::ensure!(
                            self.click(&mark(Bit::Whole)),
                            "{} does not show",
                            act.said
                        );
                    }
                }
                self.stage.rest(0.1);
                if !self.click(&option) {
                    self.stage.key(egui::Key::Escape, egui::Modifiers::NONE);
                    anyhow::bail!("{name} does not show");
                }
            }
            How::Type(bit, text) => {
                anyhow::ensure!(self.click(&mark(*bit)), "{} does not show", act.said);
                self.stage.type_over(text);
                self.stage.key(egui::Key::Enter, egui::Modifiers::NONE);
            }
            // (Enter would begin another line.)
            How::Write(text) => {
                anyhow::ensure!(self.click(&mark(Bit::Whole)), "{} does not show", act.said);
                self.stage.type_over(text);
            }
            How::Colour(text) => {
                anyhow::ensure!(self.click(&mark(Bit::Whole)), "{} does not show", act.said);
                self.stage.rest(0.2);
                anyhow::ensure!(self.click(&mark(Bit::Search)), "no colours came up");
                self.stage.type_over(text);
                self.stage.key(egui::Key::Enter, egui::Modifiers::NONE);
            }
            How::File(name) => {
                anyhow::ensure!(self.click(&mark(Bit::Whole)), "{} does not show", act.said);
                self.choose_file(name)?;
            }
            How::Pick(source) => {
                self.take_up(act)?;
                let made = act.made.clone().context("a pick changes the step")?;
                self.pick(source, &made)?;
            }
            How::Sheet(at) => {
                anyhow::ensure!(self.click_on_sheet(*at), "{} is not on the sheet", act.said);
            }
            How::Point(at) => {
                self.take_up(act)?;
                let made = act.made.clone().context("a pick changes the step")?;
                self.pick_at(&[*at], &made, None)?;
            }
        }
        self.stage.settle();
        Ok(())
    }

    /// Makes the field of `act` the one that is picked.
    fn take_up(&mut self, act: &Act) -> anyhow::Result<()> {
        if self.model().picking() != Some(&act.path) {
            let mark = Mark::Field(act.pane, act.path.clone(), Bit::Whole);
            anyhow::ensure!(self.click(&mark), "{} does not show", act.said);
            self.stage.settle();
        }
        anyhow::ensure!(
            self.model().picking() == Some(&act.path),
            "{} does not take a pick",
            act.said
        );
        Ok(())
    }

    /// Chooses the file `name` in the file dialog that is open.
    pub fn choose_file(&mut self, name: &str) -> anyhow::Result<()> {
        self.stage.rest(0.3);
        let card = Mark::FileCard(name.to_owned());
        if !self.click(&card) {
            anyhow::ensure!(self.click(&Mark::FileName), "no file dialog opened");
            self.stage.type_over(name);
        }
        self.stage.rest(0.1);
        anyhow::ensure!(self.click(&Mark::FileTake), "{name} cannot be taken");
        self.stage.settle();
        Ok(())
    }
}
