//! Mating a part the classic way, as a person does: a pair of faces, edges
//! or vertices clicked for each mate, one after the other, and then what it
//! holds between the two.

use serde_json::Value;
use workpiece_core::{Source, Widget};
use workpiece_ops_instances::connector::Snap;
use workpiece_ops_instances::{Anchor, Hold, Mating};
use workpiece_ui::Candidate;
use workpiece_ui::view::EditDialog;

use super::fields::{Act, acts};
use super::player::{Made, Player};
use crate::ui::marks::{Bit, Mark, Pane};

/// How the step `made` holds what it places, if it places something.
fn hold_of(made: &Made) -> Option<Hold> {
    serde_json::from_value(made.args.get("hold")?.clone()).ok()
}

/// Whether `goal` places something held by classic mates.
pub fn classic(goal: &Made) -> bool {
    hold_of(goal).is_some_and(|h| !h.fixed && h.mates.iter().any(|m| m.relation.is_some()))
}

/// Whether `goal` places something by one joint on a face or an edge of its
/// own, and `now` is on neither side of it yet.
pub fn by_its_own(goal: &Made, now: &Made) -> bool {
    let first = |m: &Made| hold_of(m)?.mates.first().cloned();
    let own = |m: &Mating| {
        let with = m.with.as_ref().map(|a| &a.source);
        m.relation.is_none() && matches!(with, Some(Source::Topology(_)))
    };
    hold_of(goal).is_some_and(|h| !h.fixed && h.mates.len() == 1)
        && first(goal).is_some_and(|m| own(&m))
        && first(now).is_none_or(|m| m.onto.is_none() && !own(&m))
}

/// `goal` but for how it is held, which is as `now` has it: what is filled
/// in before the first mate is made (which part it is, its size).
pub fn but_held(goal: &Made, now: &Made) -> Made {
    let mut goal = goal.clone();
    if let Some(hold) = now.args.get("hold") {
        goal.args["hold"] = hold.clone();
    }
    goal.kept = now.kept.clone();
    goal
}

/// One of the two that a mate is between.
fn anchor(mate: &Mating, onto: bool) -> Option<&Anchor> {
    if onto {
        mate.onto.as_ref()
    } else {
        mate.with.as_ref()
    }
}

/// Whether the two mates have `onto` (or else what is placed) on the same.
fn on_the_same(a: &Mating, b: &Mating, onto: bool) -> bool {
    match (anchor(a, onto), anchor(b, onto)) {
        // (On the rim of a face, or else on the face.)
        (Some(a), Some(b)) => a.instance == b.instance && a.source == b.source && rim(a) == rim(b),
        _ => false,
    }
}

/// The edge of a face that was clicked for `anchor`, if it was one.
fn rim(anchor: &Anchor) -> Option<&str> {
    match &anchor.snap {
        Snap::FaceEdge { edge, .. } => Some(edge),
        _ => None,
    }
}

/// Whether one of the two is turned over against the other alike.
fn turned_alike(a: &Mating, b: &Mating) -> bool {
    (a.flip_onto != a.flip_with) == (b.flip_onto != b.flip_with)
}

/// `goal` said as `now` says the same: which of the two is turned over is
/// all one, and a distance is then measured from the other side.
fn said_as(goal: &Mating, now: &Mating) -> Mating {
    let over = goal.flip_onto != now.flip_onto;
    let measured = goal.relation == Some(workpiece_ops_instances::Relating::Distance);
    Mating {
        onto: now.onto.clone(),
        with: now.with.clone(),
        kind: now.kind,
        flip_onto: now.flip_onto,
        flip_with: now.flip_with,
        value: if over && measured {
            -goal.value
        } else {
            goal.value
        },
        offset: now.offset,
        turn: now.turn,
        angle: now.angle,
        distance: now.distance,
        ..goal.clone()
    }
}

impl Player {
    /// Makes the classic mates of `goal` one after the other, `goal` with
    /// them as they are said then; false where one cannot be made.
    pub fn mate_up(&mut self, goal: &mut Made) -> bool {
        let Some(mut wanted) = hold_of(goal) else {
            return false;
        };
        let held = |m: &Made| hold_of(m).unwrap_or_default();
        if !self.do_so(goal, |m| {
            let hold = held(m);
            !hold.fixed && hold.classic()
        }) {
            return false;
        }
        for k in 0..wanted.mates.len() {
            let mate = wanted.mates[k].clone();
            // (What is there is clicked first; but a library part begins
            // with its seat, which its own face is put for before.)
            let seated = self.now().is_some_and(|m| {
                let hold = held(&m);
                let now = hold.mates.get(k);
                now.is_some_and(|m| m.with.is_some() && m.onto.is_none())
            });
            for onto in [!seated, seated] {
                if !self.pick_side(k, &mate, onto, goal) {
                    return false;
                }
            }
            let now = |m: &Made| held(m).mates.get(k).cloned().unwrap_or_default();
            let done = self.do_so(goal, |m| now(m).relation == mate.relation)
                && self.do_so(goal, |m| {
                    now(m).relation == mate.relation && turned_alike(&now(m), &mate)
                })
                && self.do_so(goal, |m| {
                    let now = now(m);
                    now.relation == mate.relation
                        && turned_alike(&now, &mate)
                        && (said_as(&mate, &now).value - now.value).abs() < 1e-6
                });
            if !done {
                return false;
            }
            if let Some(made) = self.now() {
                wanted.mates[k] = said_as(&mate, &now(&made));
                goal.args["hold"]["mates"][k] =
                    serde_json::to_value(&wanted.mates[k]).unwrap_or_default();
            }
        }
        // (That it is held so is told by the mates.)
        if let Some(now) = self.now()
            && let Some(hold) = goal.args["hold"].as_object_mut()
        {
            match now.args["hold"].get("classic") {
                Some(said) => hold.insert("classic".into(), said.clone()),
                None => hold.remove("classic"),
            };
        }
        true
    }

    /// Clicks what the one joint of `goal` has of the part it places. (Where
    /// that is not to be clicked yet it is once the part is held.)
    pub fn take_own(&mut self, goal: &Made) {
        if let Some(mate) = hold_of(goal).and_then(|h| h.mates.first().cloned()) {
            self.pick_side(0, &mate, false, goal);
        }
    }

    /// Works the one control of the dialog that has the step as `right`
    /// says, if it is not so already.
    fn do_so(&mut self, goal: &Made, right: impl Fn(&Made) -> bool) -> bool {
        for _ in 0..2 {
            if self.now().is_some_and(|m| right(&m)) {
                return true;
            }
            // (What a number is to be is looked for as `goal` has it: also
            // from the other side.)
            let act: Option<Act> = acts(self.model(), &both_ways(goal))
                .into_iter()
                .find(|a| a.made.as_ref().is_some_and(&right));
            let Some(act) = act else {
                self.log("  no control of the dialog does it");
                return false;
            };
            self.say(act.said.clone());
            if let Err(why) = self.work(&act) {
                self.log(&format!("{}: {why:#}", act.said));
            }
        }
        self.now().is_some_and(|m| right(&m))
    }

    /// Clicks what the mate `k` is to be on, `onto` what is there or else
    /// on what is placed.
    fn pick_side(&mut self, k: usize, mate: &Mating, onto: bool, goal: &Made) -> bool {
        let right = |m: &Made| {
            hold_of(m).is_some_and(|h| h.mates.get(k).is_some_and(|m| on_the_same(m, mate, onto)))
        };
        if self.now().is_some_and(|m| right(&m)) {
            return true;
        }
        let Some(anchor) = anchor(mate, onto) else {
            return false;
        };
        let mut instance = anchor.instance.clone();
        if !onto {
            let Some(id) = self.model().editing().last().cloned() else {
                return false;
            };
            instance.insert(0, id);
        }
        // Another mate, after as many as hold a part as a rule.
        let one_more = self.side_field(k, onto).is_none();
        if one_more
            && !self.do_so(goal, |m| {
                hold_of(m).is_some_and(|h| h.mates.len() == k + 1 && h.mates[k].onto.is_none())
            })
        {
            return false;
        }
        let Some(path) = self.side_field(k, onto) else {
            return false;
        };
        if self.model().picking() != Some(&path) {
            let mark = Mark::Field(Pane::Dialog, path, Bit::Whole);
            if !self.click(&mark) {
                self.log(&format!("  the field of mate {} does not show", k + 1));
                return false;
            }
            self.stage.settle();
        }
        let own = match rim(anchor) {
            Some(edge) => Source::Topology(edge.into()),
            None => anchor.source.clone(),
        };
        let source = Source::placed(&instance, own.clone());
        self.say(format!("Pick {}", source.name()));
        let places = self.places(&source);
        let asked = |c: &Candidate| {
            matches!(c, Candidate::Reference { instance: at, source }
                if *at == instance && *source == own)
        };
        !places.is_empty()
            && match self.pick_asked(&places, &right, &asked) {
                Ok(()) => true,
                Err(why) => {
                    self.log(&format!("  {}: {why:#}", source.name()));
                    false
                }
            }
    }

    /// Where in the dialog the field is that takes what the mate `k` is
    /// `onto`, or what of the part that is placed.
    fn side_field(&self, k: usize, onto: bool) -> Option<Vec<usize>> {
        let dialog = EditDialog::new(self.model())?;
        let mut stack = vec![(Vec::new(), dialog.fields())];
        let mut either = None;
        while let Some((path, widget)) = stack.pop() {
            for (n, child) in widget.children().iter().enumerate().rev() {
                let mut path: Vec<usize> = path.clone();
                path.push(n);
                stack.push((path, child));
            }
            if let Widget::ConnectorInput(c) = widget
                && c.pair == k
            {
                match c.label.as_str() {
                    "Onto" if onto => return Some(path),
                    "With" if !onto => return Some(path),
                    "Mate" | "Next mate" => either = Some(path),
                    _ => {}
                }
            }
        }
        either
    }
}

/// `goal` with the distances of its mates from the other side, too: for
/// what is looked for among its numbers.
fn both_ways(goal: &Made) -> Made {
    let mut both = goal.clone();
    let values: Vec<Value> = goal.args["hold"]["mates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m.get("value")?.as_f64())
        .map(|v| Value::from(-v))
        .collect();
    if let Some(args) = both.args.as_object_mut() {
        args.insert("other side".into(), Value::Array(values));
    }
    both
}
