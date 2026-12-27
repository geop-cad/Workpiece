//! The hand that makes a part again: it looks at what the application
//! shows, works out which control brings the edited step nearer to what it
//! is to be, and works that control.

use eframe::egui;
use serde_json::Value;
use workpiece_part::AnyOperation;
use workpiece_ui::view::EditDialog;
use workpiece_ui::{Message, Model};

use super::stage::Stage;
use crate::ui::marks::Mark;

/// What a step is, for comparing: its arguments, and what it keeps beside
/// them (where a part was dragged).
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    pub args: Value,
    pub kept: Value,
}

impl Made {
    /// How much of it is not as in `goal`.
    pub fn off(&self, goal: &Self) -> usize {
        // (Not placed yet it is where it comes in; and where nothing is
        // said of its place, it is where it comes to be.)
        const FIRST: [f64; 7] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let kept = match (pose_of(&self.kept), pose_of(&goal.kept)) {
            // (Its mates have it there: as near as they are solved for.)
            _ if self.lies(goal).is_some_and(|by| by.0 < 0.01 && by.1 < 0.01) => 0,
            (Some(a), Some(b)) if a.len() == 7 && b.len() == 7 => places_off(&a, &b),
            (None, Some(b)) if b.len() == 7 && self.kept == serde_json::json!({}) => {
                places_off(&FIRST, &b)
            }
            (Some(_), None) if goal.kept == serde_json::json!({}) => 0,
            _ => gap(&self.kept, &goal.kept),
        };
        gap(&self.args, &goal.args) + kept
    }

    /// How far from where `goal` has it what is placed lies, and how far
    /// turned (in degrees), if it is held by mates and they are those of
    /// `goal`: what they leave it free to move by.
    pub fn lies(&self, goal: &Self) -> Option<(f64, f64)> {
        let mates = goal.args["hold"]["mates"].as_array()?;
        if mates.is_empty() || gap(&self.args["hold"]["mates"], &goal.args["hold"]["mates"]) > 0 {
            return None;
        }
        let (a, b) = (pose_of(&self.kept)?, pose_of(&goal.kept)?);
        let of = |p: &[f64]| {
            let turn = glam::DQuat::from_slice(p.get(3..7)?).normalize();
            Some((glam::DVec3::from_slice(&p[..3]), turn))
        };
        let ((at, turned), (to, turn)) = (of(&a)?, of(&b)?);
        let by = turn * turned.inverse();
        let angle = 2.0 * libm::atan2(by.xyz().length(), by.w.abs());
        Some((at.distance(to), angle.to_degrees()))
    }
}

fn pose_of(kept: &Value) -> Option<Vec<f64>> {
    kept.get("pose")?
        .as_array()?
        .iter()
        .map(Value::as_f64)
        .collect()
}

/// How many of the numbers of two poses differ, as their fields show them:
/// a place, and the angles turned about each axis (a quaternion turns the
/// same as its negative).
fn places_off(a: &[f64], b: &[f64]) -> usize {
    let same = |sign: f64| (3..7).all(|k| (a[k] - sign * b[k]).abs() < 1e-5);
    let moved = (0..3).filter(|&k| (a[k] - b[k]).abs() >= 1e-4).count();
    if same(1.0) || same(-1.0) {
        return moved;
    }
    let angles = |p: &[f64]| {
        let turn = glam::DQuat::from_xyzw(p[3], p[4], p[5], p[6]).normalize();
        workpiece_core::Pose::from_rotation(turn).euler_degrees()
    };
    let turned = angles(a)
        .into_iter()
        .zip(angles(b))
        .filter(|(a, b)| (a - b).abs() >= 1e-4)
        .count();
    moved + turned.max(1)
}

/// The arguments of `op`.
pub fn args_of(op: &AnyOperation) -> Value {
    match serde_json::to_value(op) {
        Ok(Value::Object(kinds)) => kinds
            .into_iter()
            .next()
            .map(|(_, mut v)| v["args"].take())
            .unwrap_or_default(),
        _ => Value::Null,
    }
}

/// How many of the numbers, words and choices of `a` and `b` differ.
pub fn gap(a: &Value, b: &Value) -> usize {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0));
            usize::from((x - y).abs() > 1e-6 * (1.0 + x.abs().max(y.abs())))
        }
        (Value::Array(x), Value::Array(y)) => {
            let both = x.iter().zip(y).map(|(a, b)| gap(a, b)).sum::<usize>();
            let n = x.len().min(y.len());
            both + x[n..].iter().chain(&y[n..]).map(leaves).sum::<usize>()
        }
        (Value::Object(x), Value::Object(y)) => {
            let mut off = 0;
            // (Where a face was clicked is kept, and nothing to a hole that
            // is placed otherwise.)
            let by_point =
                |o: &serde_json::Map<String, Value>| o.get("place").is_none_or(|p| p == "Point");
            let placed = by_point(x) || by_point(y);
            for (k, v) in x {
                if k == "at" && !placed {
                    continue;
                }
                // (Which of them was picked first is all the same.)
                if let (
                    "edges" | "faces" | "bodies" | "through",
                    Value::Array(a),
                    Some(Value::Array(b)),
                ) = (k.as_str(), v, y.get(k))
                    && a.len() == b.len()
                    && a.iter().all(|e| b.contains(e))
                    && b.iter().all(|e| a.contains(e))
                {
                    continue;
                }
                off += y.get(k).map_or_else(|| leaves(v), |w| gap(v, w));
            }
            off + y
                .iter()
                .filter(|(k, _)| !x.contains_key(*k))
                .map(|(_, v)| leaves(v))
                .sum::<usize>()
        }
        (a, b) if a == b => 0,
        (a, b) => leaves(a).max(leaves(b)),
    }
}

fn leaves(v: &Value) -> usize {
    match v {
        Value::Array(x) => 1 + x.iter().map(leaves).sum::<usize>(),
        Value::Object(x) => 1 + x.values().map(leaves).sum::<usize>(),
        _ => 1,
    }
}

/// The parts of `goal` that `now` has otherwise, largest first.
pub fn wanted(now: &Value, goal: &Value) -> Vec<Value> {
    fn walk(now: Option<&Value>, goal: &Value, out: &mut Vec<Value>) {
        if now.is_some_and(|n| gap(n, goal) == 0) {
            return;
        }
        out.push(goal.clone());
        match goal {
            Value::Array(items) => {
                for (k, v) in items.iter().enumerate() {
                    walk(now.and_then(|n| n.get(k)), v, out);
                }
            }
            Value::Object(fields) => {
                for (k, v) in fields {
                    walk(now.and_then(|n| n.get(k)), v, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(Some(now), goal, &mut out);
    out
}

/// A thing a user could not do.
#[derive(Debug, Clone)]
pub struct Miss {
    pub step: String,
    pub what: String,
}

/// The hand.
pub struct Player {
    pub stage: Stage,
    /// The part being made (its path).
    pub part: String,
    /// The step being made.
    pub step: String,
    pub misses: Vec<Miss>,
    /// What moves as in the file, but is left a little on in its motion:
    /// it is put where the file has it.
    pub moved: Vec<Miss>,
    /// Clicks, keys and typed fields so far.
    pub acts: usize,
    /// What a user says otherwise than the program does, by pointing: the
    /// ways that parts go in by, typed as numbers.
    pub otherwise: usize,
    pub began: web_time::Instant,
}

impl Player {
    pub fn model(&self) -> &Model {
        &self.stage.app.model
    }

    /// Notes that a user could not do `what`.
    pub fn miss(&mut self, what: impl Into<String>) {
        let what = what.into();
        self.misses.push(Miss {
            step: format!("{}: {}", self.part, self.step),
            what,
        });
    }

    /// Tells who runs it what the hand does, where that is asked for.
    pub fn log(&self, what: &str) {
        if std::env::var_os("WORKPIECE_TUTORIAL_LOG").is_some() {
            let picks = self.model().picking().cloned();
            let picks = picks.map(|p| format!("(picks {p:?}) ")).unwrap_or_default();
            eprintln!(
                "  [{:.2}] {picks}{what}",
                self.began.elapsed().as_secs_f64()
            );
        }
    }

    /// What is done now, said under the picture.
    pub fn say(&mut self, doing: impl Into<String>) {
        let doing = doing.into();
        self.log(&doing);
        self.stage.tell(doing);
    }

    /// Does `message` without the hand: what the film passes over.
    pub fn tell(&mut self, message: Message) -> anyhow::Result<()> {
        self.stage.app.model.update(message)?;
        self.stage.settle();
        Ok(())
    }

    /// Clicks the control `mark`, if it shows; scrolls to it first where
    /// the list it is in cuts it off.
    pub fn click(&mut self, mark: &Mark) -> bool {
        // (What just came up is laid out first, then drawn.)
        for _ in 0..6 {
            let was = self.stage.place(mark);
            self.stage.look();
            if was.is_some() && self.stage.place(mark) == was {
                break;
            }
        }
        let Some(at) = self.reveal(mark) else {
            self.log(&format!(
                "{mark:?} does not show: {:?}",
                self.stage.place(mark)
            ));
            return false;
        };
        // (It may have moved while the pointer was on its way there.)
        let mut at = at;
        for _ in 0..6 {
            self.stage.move_to(at);
            self.still(mark);
            match self.reveal(mark) {
                Some(now) if now.distance(at) > 1.0 => at = now,
                _ => break,
            }
        }
        self.acts += 1;
        self.log(&format!("click {mark:?}"));
        self.stage.click(at);
        self.stage.rest(0.12);
        true
    }

    /// Waits until `mark` stands where it does: a list that is scrolled
    /// glides on for a while, however fast the film goes.
    fn still(&mut self, mark: &Mark) {
        for _ in 0..60 {
            let was = self.stage.place(mark);
            self.stage.frame();
            if self.stage.place(mark) == was {
                return;
            }
        }
    }

    /// Where `mark` can be clicked, once it is scrolled to.
    fn reveal(&mut self, mark: &Mark) -> Option<egui::Pos2> {
        // (How often the wheel moved nothing.)
        let mut stuck = 0;
        for _ in 0..200 {
            let place = self.stage.place(mark)?;
            let shows = place.shows();
            if shows.is_positive() && shows.height() >= place.rect.height().min(8.0) * 0.8 {
                return Some(shows.center());
            }
            let (clip, at) = (place.clip, place.rect.center());
            // (Over the list, not over what is beside it. Where the list
            // is itself scrolled out of what it is in, that is scrolled
            // first: the pointer at the edge the list lies beyond, and
            // farther in where another list there takes the wheel.)
            // (And from another place where nothing moved: a list within
            // the list took the wheel.)
            let (y, by) = if clip.height() >= 4.0 {
                const PLACES: [f32; 7] = [0.5, 0.95, 0.05, 0.75, 0.25, 0.85, 0.15];
                let y = clip.top() + PLACES[stuck % PLACES.len()] * clip.height();
                (y, clip.center().y - at.y)
            } else {
                let inwards = 14.0 + 30.0 * stuck as f32;
                if at.y > clip.bottom() {
                    (clip.bottom() - inwards, clip.bottom() - at.y - 60.0)
                } else {
                    (clip.top() + inwards, clip.top() - at.y + 60.0)
                }
            };
            if by.abs() < 1.0 || stuck > 12 {
                return None;
            }
            let x = at.x.clamp(clip.left(), clip.right().max(clip.left()));
            self.stage.move_to(egui::pos2(x, y));
            self.stage.wheel(by.clamp(-400.0, 400.0));
            self.still(mark);
            if self.stage.place(mark) == Some(place) {
                stuck += 1;
            }
        }
        None
    }

    /// The dialog of the edited step.
    pub fn dialog(&self) -> Option<EditDialog> {
        EditDialog::new(self.model())
    }

    /// The edited step as it is now.
    pub fn now(&self) -> Option<Made> {
        now_of(self.model())
    }
}

/// The step `model` edits, as it is.
pub fn now_of(model: &Model) -> Option<Made> {
    let op = model.edited_step()?;
    let part = model.workspace.parts.get(&model.focused_part()?)?;
    Some(Made {
        args: args_of(&op),
        kept: kept_of(part, op.id()),
    })
}

/// What the step `id` of `part` keeps.
pub fn kept_of(part: &workpiece_part::Part, id: &str) -> Value {
    // (What is measured of it as it is built is not kept, but found.)
    part.cache
        .of(id)
        .filter(|(name, _)| *name == "pose")
        .map(|(name, v)| (name.to_owned(), serde_json::json!(v)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

/// The step as `message` leaves it, if it changes the step at all.
pub fn after(message: &Message, now: &Made) -> Option<Made> {
    match message {
        Message::ReplaceOperation { op, .. } => Some(Made {
            args: args_of(op),
            kept: now.kept.clone(),
        }),
        Message::Keep { kept, .. } => Some(Made {
            args: now.args.clone(),
            kept: kept
                .iter()
                .filter(|(name, _)| name == "pose")
                .map(|(name, v)| (name.clone(), serde_json::json!(v)))
                .collect::<serde_json::Map<_, _>>()
                .into(),
        }),
        Message::Batch(all) => {
            let mut made = None;
            for m in all {
                if let Some(next) = after(m, made.as_ref().unwrap_or(now)) {
                    made = Some(next);
                }
            }
            made
        }
        Message::Continuing(m) => after(m, now),
        _ => None,
    }
}

/// The step itself as `message` leaves it.
pub fn op_after(message: &Message) -> Option<AnyOperation> {
    match message {
        Message::ReplaceOperation { op, .. } => Some(op.clone()),
        Message::Batch(all) => all.iter().filter_map(op_after).next_back(),
        Message::Continuing(m) => op_after(m),
        _ => None,
    }
}
