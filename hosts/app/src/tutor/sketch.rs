//! Drawing a sketch again: its figures with the tools that draw them, then
//! what holds them, then their dimensions.

use std::collections::BTreeMap;
use workpiece_core::math::{angle_to, from_angle};

use eframe::egui;
use glam::DVec2;
use workpiece_core::Widget;
use workpiece_ops_sketch::model::{Id, Item, Kind, Shape, SketchArgs, SketchAxis};
use workpiece_ops_sketch::{Sketch, SketchState, Tool};
use workpiece_part::AnyOperation;
use workpiece_ui::view::EditDialog;
use workpiece_ui::{Message, Model};

use super::fields::typed;
use super::player::{Made, Player, args_of, op_after};
use crate::ui::marks::{Bit, Mark, Pane};

/// The first of the points of `now` that are the same place as `point`,
/// tied to it.
fn first_of(now: &SketchArgs, point: Id) -> Id {
    let mut all = vec![point];
    let mut k = 0;
    while let Some(&p) = all.get(k) {
        for c in now.constraints.values() {
            if let Kind::Coincident(a, b) = c.kind {
                for (a, b) in [(a, b), (b, a)] {
                    if a == p && !all.contains(&b) {
                        all.push(b);
                    }
                }
            }
        }
        // (What stays where it is, in one place, is one: an edge's end on
        // the origin.)
        if now.points.get(&p).is_some_and(|p| p.fixed) {
            for (&q, other) in &now.points {
                if other.fixed && other.at.distance(now.at(p)) < 1e-6 && !all.contains(&q) {
                    all.push(q);
                }
            }
        }
        k += 1;
    }
    all.into_iter().min().unwrap_or(point)
}

/// `point`; where it stays where it is, the first that does there.
fn stands(now: &SketchArgs, point: Id) -> Id {
    if !now.points.get(&point).is_some_and(|p| p.fixed) {
        return point;
    }
    let at = now.at(point);
    now.points
        .iter()
        .find(|(_, p)| p.fixed && p.at.distance(at) < 1e-6)
        .map_or(point, |(&id, _)| id)
}

/// What `kind` of `now` says, points that are tied together being one.
fn said_in(now: &SketchArgs, kind: &Kind) -> Said {
    let mut out = said(kind);
    if out.what != "Coincident" {
        for p in &mut out.points {
            *p = first_of(now, *p);
        }
        out.points.sort_unstable();
    }
    out
}

/// Which of the drawn sketch's things is which of the goal's.
#[derive(Debug, Clone, Default)]
struct Same {
    points: BTreeMap<Id, Id>,
    entities: BTreeMap<Id, Id>,
    /// Points of the drawn sketch that are one point of the goal, and are
    /// not tied yet.
    apart: Vec<(Id, Id)>,
}

/// What a constraint says, however its operands are ordered.
#[derive(Debug, Clone, PartialEq)]
struct Said {
    what: String,
    points: Vec<Id>,
    entities: Vec<Id>,
    axis: Option<SketchAxis>,
}

fn said(kind: &Kind) -> Said {
    let name = format!("{kind:?}");
    let what = name
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default()
        .to_owned();
    let (mut points, mut entities) = kind.operands();
    points.sort_unstable();
    entities.sort_unstable();
    let axis = match kind {
        Kind::Along { axis, .. } | Kind::DistanceAlong { axis, .. } => Some(*axis),
        _ => None,
    };
    Said {
        what,
        points,
        entities,
        axis,
    }
}

impl Same {
    /// What `kind` of the goal is in the drawn sketch.
    fn said(&self, kind: &Kind) -> Option<Said> {
        let mut out = said(kind);
        for p in &mut out.points {
            *p = *self.points.get(p)?;
        }
        for e in &mut out.entities {
            *e = *self.entities.get(e)?;
        }
        out.points.sort_unstable();
        out.entities.sort_unstable();
        Some(out)
    }

    /// The constraint of `now` that says what `kind` of the goal says.
    fn has(&self, now: &SketchArgs, kind: &Kind) -> Option<Id> {
        let mut want = self.said(kind)?;
        if want.what != "Coincident" {
            for p in &mut want.points {
                *p = first_of(now, *p);
            }
            want.points.sort_unstable();
        }
        now.constraints
            .iter()
            .find(|(_, c)| {
                let have = said_in(now, &c.kind);
                have == want || alike(now, &have, &want)
            })
            .map(|(&id, _)| id)
    }

    /// The things of `now` not known yet that are where things of `goal`
    /// are, within `near`.
    fn learn(&mut self, goal: &SketchArgs, now: &SketchArgs, near: f64) {
        let known: Vec<Id> = self.entities.values().copied().collect();
        for (&id, entity) in &now.entities {
            if known.contains(&id) || entity.auto || entity.section {
                continue;
            }
            let found = goal.entities.iter().find_map(|(&g, other)| {
                if self.entities.contains_key(&g) || other.axis != entity.axis {
                    return None;
                }
                let one = |a: Id, b: Id| {
                    self.points
                        .get(&a)
                        .is_some_and(|k| first_of(now, *k) == first_of(now, b))
                };
                let pairs = paired(goal, g, now, id, near, &one)?;
                // (One that is another already is not this one.)
                pairs
                    .iter()
                    .enumerate()
                    .all(|(k, (a, b))| {
                        // (The centre of an arc drawn by its ends is tied
                        // to what it is the centre of after.)
                        let middle = k == 0 && matches!(entity.shape, Shape::Arc { .. });
                        middle || !self.points.contains_key(a) || one(*a, *b)
                    })
                    .then_some((g, pairs))
            });
            if let Some((g, pairs)) = found {
                self.entities.insert(g, id);
                for (g, n) in pairs {
                    let is = *self.points.entry(g).or_insert(n);
                    if first_of(now, is) != first_of(now, n) {
                        self.apart.push((is, n));
                    }
                }
            }
        }
    }
}

/// Whether two dimensions between the same points come to the same: along
/// an axis they are level on, and straight.
fn alike(now: &SketchArgs, a: &Said, b: &Said) -> bool {
    let distance = |s: &Said| s.what == "Distance" || s.what == "DistanceAlong";
    if !(distance(a) && distance(b) && a.points == b.points) {
        return false;
    }
    let [p, q] = a.points[..] else { return false };
    let d = now.at(q) - now.at(p);
    let flat = |s: &Said| {
        s.axis
            .is_none_or(|axis| d.dot(axis.other().unit()).abs() < 1e-4)
    };
    flat(a) && flat(b)
}

/// The points of entity `g` of `goal` with those of entity `id` of `now`,
/// if the one is where the other is.
/// (`one` says which points are known to be the same, wherever they are.)
fn paired(
    goal: &SketchArgs,
    g: Id,
    now: &SketchArgs,
    id: Id,
    near: f64,
    one: &dyn Fn(Id, Id) -> bool,
) -> Option<Vec<(Id, Id)>> {
    let close = |a: Id, b: Id| goal.at(a).distance(now.at(b)) <= near || one(a, b);
    let (a, b) = (&goal.entities[&g].shape, &now.entities[&id].shape);
    match (a, b) {
        (Shape::Point(p), Shape::Point(q)) => close(*p, *q).then(|| vec![(*p, *q)]),
        (Shape::Line(a, b), Shape::Line(c, d)) => {
            if close(*a, *c) && close(*b, *d) {
                Some(vec![(*a, *c), (*b, *d)])
            } else {
                (close(*a, *d) && close(*b, *c)).then(|| vec![(*a, *d), (*b, *c)])
            }
        }
        (
            Shape::Circle { center, radius },
            Shape::Circle {
                center: c,
                radius: r,
            },
        ) => (close(*center, *c) && (radius - r).abs() <= near).then(|| vec![(*center, *c)]),
        (
            Shape::Arc { center, start, end },
            Shape::Arc {
                center: c,
                start: s,
                end: e,
            },
        ) => {
            // (Its centre follows from its ends and how it leaves them: off
            // by more than they are.)
            let r = goal.at(*center).distance(goal.at(*start));
            let slack = (4.0 * near).max(0.05 * r);
            (goal.at(*center).distance(now.at(*c)) <= slack && close(*start, *s) && close(*end, *e))
                .then(|| vec![(*center, *c), (*start, *s), (*end, *e)])
        }
        (
            Shape::Axis { through, direction },
            Shape::Axis {
                through: t,
                direction: d,
            },
        ) => {
            let off = (now.at(*t) - goal.at(*through)).perp_dot(*direction).abs();
            (off <= near && direction.perp_dot(*d).abs() < 0.02).then(|| vec![(*through, *t)])
        }
        (Shape::Spline { control, .. }, Shape::Spline { control: c, .. }) => {
            (control.len() == c.len() && control.iter().zip(c).all(|(a, b)| close(*a, *b)))
                .then(|| control.iter().copied().zip(c.iter().copied()).collect())
        }
        _ => None,
    }
}

/// Something drawn with one tool: where it is clicked, and which point of
/// the goal each click makes.
#[derive(Debug, Clone)]
struct Figure {
    tool: Tool,
    clicks: Vec<(DVec2, Option<Id>)>,
    /// What ends it, where the last click does not.
    ends: bool,
    /// Whether it is construction geometry.
    construction: bool,
    /// Which clicks end an arc of a chain of lines.
    arcs: Vec<bool>,
}

/// How `goal` is drawn.
fn figures(goal: &SketchArgs) -> Vec<Figure> {
    let own = |id: &Id| {
        let e = &goal.entities[id];
        e.projected.is_none()
            && e.axis.is_none()
            && !e.section
            && {
                // (The origin's dot is there from the start.)
                !matches!(e.shape, Shape::Point(p) if goal.points.get(&p).is_some_and(|p| p.fixed && p.at == DVec2::ZERO))
            }
    };
    let mut left: Vec<Id> = goal.entities.keys().copied().filter(own).collect();
    let has = |want: &dyn Fn(&Kind) -> bool| goal.constraints.values().any(|c| want(&c.kind));
    let mut out = Vec::new();
    let along = |line: Id, axis: SketchAxis| {
        let Shape::Line(a, b) = goal.entities[&line].shape else {
            return false;
        };
        has(&|k| {
            matches!(k, Kind::Along { a: p, b: q, axis: x }
                if *x == axis && ((*p, *q) == (a, b) || (*p, *q) == (b, a)))
        })
    };
    while let Some(&first) = left
        .iter()
        .find(|id| {
            matches!(goal.entities[id].shape, Shape::Line(..)) && !goal.entities[id].construction
        })
        .or_else(|| {
            // (After the outlines: the diagonal of a rectangle comes with it.)
            left.iter()
                .find(|id| matches!(goal.entities[id].shape, Shape::Line(..)))
        })
        .or(left.first())
    {
        let entity = &goal.entities[&first];
        let construction = entity.construction;
        // The lines of the loop or the chain it is of.
        if let Shape::Line(..) = entity.shape {
            if let Some((ring, points)) = ring(goal, &left, first) {
                let level = |k: usize, axis| along(ring[k], axis);
                let upright = [SketchAxis::V, SketchAxis::U];
                let flat = [SketchAxis::U, SketchAxis::V];
                let is = |axes: [SketchAxis; 2]| (0..4).all(|k| level(k, axes[k % 2]));
                if ring.len() == 4
                    && ring.iter().all(|id| goal.is_line(*id))
                    && (is(flat) || is(upright))
                {
                    left.retain(|id| !ring.contains(id));
                    // The diagonal and the middle, where it was drawn so.
                    let middle = goal.constraints.values().find_map(|c| match c.kind {
                        Kind::Midpoint { point, line } => match goal.entities.get(&line)?.shape {
                            Shape::Line(a, b)
                                if goal.entities[&line].construction
                                    && [(0, 2), (2, 0), (1, 3), (3, 1)]
                                        .iter()
                                        .any(|&(i, j)| (points[i], points[j]) == (a, b)) =>
                            {
                                Some((point, line, b))
                            }
                            _ => None,
                        },
                        _ => None,
                    });
                    if let Some((point, line, corner)) = middle {
                        left.retain(|id| {
                            *id != line
                                && !matches!(goal.entities[id].shape, Shape::Point(p) if p == point)
                        });
                        out.push(Figure {
                            tool: Tool::CenterRectangle,
                            clicks: vec![
                                (goal.at(point), Some(point)),
                                (goal.at(corner), Some(corner)),
                            ],
                            ends: false,
                            construction,
                            arcs: Vec::new(),
                        });
                    } else {
                        out.push(Figure {
                            tool: Tool::Rectangle,
                            clicks: vec![
                                (goal.at(points[0]), Some(points[0])),
                                (goal.at(points[2]), Some(points[2])),
                            ],
                            ends: false,
                            construction,
                            arcs: Vec::new(),
                        });
                    }
                    continue;
                }
            }
            if let Some((all, figure)) = slot(goal, &left, first) {
                left.retain(|id| !all.contains(id));
                out.push(figure);
                continue;
            }
            // A chain of lines, as far as it goes either way.
            let (all, points) = chain(goal, &left, first);
            left.retain(|id| !all.contains(id));
            let closed = points.first() == points.last();
            let round = |id: &Id| matches!(goal.entities[id].shape, Shape::Arc { .. });
            out.push(Figure {
                tool: Tool::Line,
                clicks: points.iter().map(|p| (goal.at(*p), Some(*p))).collect(),
                ends: !closed,
                construction,
                arcs: std::iter::once(false)
                    .chain(all.iter().map(round))
                    .collect(),
            });
            continue;
        }
        if let Some((all, figure)) = slot(goal, &left, first) {
            left.retain(|id| !all.contains(id));
            out.push(figure);
            continue;
        }
        left.retain(|id| *id != first);
        let mut ends = false;
        let (tool, clicks) = match &entity.shape {
            Shape::Point(p) => (Tool::Point, vec![(goal.at(*p), Some(*p))]),
            Shape::Circle { center, radius } => {
                let c = goal.at(*center);
                let on = c + from_angle(0.6) * *radius;
                (Tool::Circle, vec![(c, Some(*center)), (on, None)])
            }
            Shape::Arc { center, start, end } => {
                let (c, s, e) = (goal.at(*center), goal.at(*start), goal.at(*end));
                let turn = (s - c).perp_dot(e - c);
                // (Drawn from its centre only one end is tied to what is
                // there; by its ends both are.)
                let middle = goal.points[center].fixed || goal.entities_at(*center).len() > 1;
                let shared =
                    !middle && goal.entities_at(*end).len() + goal.entities_at(*start).len() > 2;
                if turn > 0.0 && !shared {
                    (
                        Tool::CenterArc,
                        vec![(c, Some(*center)), (s, Some(*start)), (e, Some(*end))],
                    )
                } else {
                    let half = angle_to(s - c, e - c).rem_euclid(std::f64::consts::TAU) / 2.0;
                    let on = c + from_angle(half).rotate(s - c);
                    (
                        Tool::Arc,
                        vec![(s, Some(*start)), (e, Some(*end)), (on, None)],
                    )
                }
            }
            Shape::Axis { through, direction } => {
                let p = goal.at(*through);
                let reach = goal
                    .points
                    .values()
                    .map(|q| (q.at - p).dot(*direction))
                    .fold(1.0, f64::max);
                (
                    Tool::RotationAxis,
                    vec![(p, Some(*through)), (p + *direction * reach, None)],
                )
            }
            Shape::Spline { control, .. } => {
                ends = true;
                (
                    Tool::Spline,
                    control.iter().map(|p| (goal.at(*p), Some(*p))).collect(),
                )
            }
            _ => continue,
        };
        out.push(Figure {
            tool,
            clicks,
            ends,
            construction,
            arcs: Vec::new(),
        });
    }
    out
}

/// The lines of `left` of the closed loop `first` is of, and its corners:
/// corner k between lines k - 1 and k.
fn ring(goal: &SketchArgs, left: &[Id], first: Id) -> Option<(Vec<Id>, Vec<Id>)> {
    let (all, points) = chain(goal, left, first);
    (points.first() == points.last() && all.len() >= 3)
        .then(|| (all, points[..points.len() - 1].to_vec()))
}

/// The lines of `left` end to end with `first`, with the arcs that run on
/// smoothly from one to the next, and the points along them.
fn chain(goal: &SketchArgs, left: &[Id], first: Id) -> (Vec<Id>, Vec<Id>) {
    let ends = |id: Id| match goal.entities[&id].shape {
        Shape::Line(a, b) => Some((a, b)),
        Shape::Arc { start, end, .. } => Some((start, end)),
        _ => None,
    };
    let round = |id: Id| matches!(goal.entities[&id].shape, Shape::Arc { .. });
    let touch = |a: Id, b: Id| {
        goal.constraints.values().any(|c| {
            matches!(c.kind, Kind::Tangent { a: p, b: q, .. } if (p, q) == (a, b) || (p, q) == (b, a))
        })
    };
    let kind = goal.entities[&first].construction;
    let next = |at: Id, from: Id, all: &[Id]| {
        left.iter().find_map(|&id| {
            let (a, b) = ends(id)?;
            // (One whose centre is a point of something else is drawn
            // from there.)
            let held = matches!(goal.entities[&id].shape, Shape::Arc { center, .. }
                if goal.points[&center].fixed || goal.entities_at(center).len() > 1);
            let fits = !held
                && !all.contains(&id)
                && goal.entities[&id].construction == kind
                && (!round(id) && !round(from) || touch(id, from));
            fits.then_some(match (a == at, b == at) {
                (true, _) => Some((id, b)),
                (_, true) => Some((id, a)),
                _ => None,
            })
            .flatten()
        })
    };
    let Some((a, b)) = ends(first) else {
        return (vec![first], Vec::new());
    };
    let (mut all, mut points) = (vec![first], vec![a, b]);
    while points.first() != points.last()
        && let Some((id, to)) = next(points[points.len() - 1], all[all.len() - 1], &all)
    {
        all.push(id);
        points.push(to);
    }
    while points.first() != points.last()
        && let Some((id, to)) = next(points[0], all[0], &all)
    {
        all.insert(0, id);
        points.insert(0, to);
    }
    // (An arc runs on from what is before it: one at the beginning is
    // drawn by itself.)
    while all.len() > 1 && round(all[0]) {
        all.remove(0);
        points.remove(0);
    }
    (all, points)
}

/// The slot `first` is of: two arcs and two lines, end to end.
fn slot(goal: &SketchArgs, left: &[Id], first: Id) -> Option<(Vec<Id>, Figure)> {
    let ends = |id: Id| match goal.entities[&id].shape {
        Shape::Line(a, b) => Some((a, b)),
        Shape::Arc { start, end, .. } => Some((start, end)),
        _ => None,
    };
    let (start, mut at) = ends(first)?;
    let mut all = vec![first];
    while at != start {
        let (id, to) = left.iter().find_map(|&id| {
            let (a, b) = ends(id)?;
            (!all.contains(&id))
                .then_some(match (a == at, b == at) {
                    (true, _) => Some((id, b)),
                    (_, true) => Some((id, a)),
                    _ => None,
                })
                .flatten()
        })?;
        all.push(id);
        at = to;
        if all.len() > 4 {
            return None;
        }
    }
    let arcs: Vec<(Id, Id)> = all
        .iter()
        .filter_map(|id| match goal.entities[id].shape {
            Shape::Arc { center, start, .. } => Some((center, start)),
            _ => None,
        })
        .collect();
    let [(c1, s1), (c2, s2)] = arcs[..] else {
        return None;
    };
    let tangents = goal
        .constraints
        .values()
        .filter(|c| {
            matches!(c.kind, Kind::Tangent { a, b, .. } if all.contains(&a) && all.contains(&b))
        })
        .count();
    let round = |c: Id, on: Id| goal.at(c).distance(goal.at(on));
    if all.len() != 4 || tangents < 4 || c1 == c2 || (round(c1, s1) - round(c2, s2)).abs() > 1e-6 {
        return None;
    }
    let (a, b) = (goal.at(c1), goal.at(c2));
    let side = (b - a).try_normalize()?.perp() * goal.at(s1).distance(a);
    // (Beside the middle of it, clear of the ends.)
    let beside = a.lerp(b, 0.4) + side;
    let construction = goal.entities[&first].construction;
    Some((
        all,
        Figure {
            tool: Tool::Slot,
            clicks: vec![(a, Some(c1)), (b, Some(c2)), (beside, None)],
            ends: false,
            construction,
            arcs: Vec::new(),
        },
    ))
}

/// The sketch `model` draws, and how it is being drawn.
fn drawn(model: &Model) -> Option<(SketchArgs, SketchState)> {
    let op = model.edited_step()?;
    let args = op.downcast_ref::<Sketch>()?.args.clone();
    let state = model
        .edit_state()
        .and_then(|s| s.downcast_ref::<SketchState>())
        .cloned()
        .unwrap_or_default();
    Some((args, state))
}

/// The sketch `message` leaves, if it changes it.
fn sketch_after(message: &Message) -> Option<SketchArgs> {
    Some(op_after(message)?.downcast_ref::<Sketch>()?.args.clone())
}

/// The state `message` leaves the drawing in, if it changes that.
fn state_after(message: &Message) -> Option<SketchState> {
    match message {
        Message::EditState(s) => s.downcast_ref::<SketchState>().cloned(),
        Message::Batch(all) => all.iter().filter_map(state_after).next_back(),
        Message::Continuing(m) => state_after(m),
        _ => None,
    }
}

/// The buttons, checks and options of the dialog, each with what it says.
fn buttons(dialog: &EditDialog) -> Vec<(Mark, String, Message)> {
    let mut out = Vec::new();
    let panes = [
        (Pane::Dialog, Some(dialog.fields())),
        (Pane::Inspector, dialog.inspector()),
    ];
    for (pane, root) in panes {
        let start = |w| match pane {
            Pane::Inspector => super::fields::beside(w),
            _ => Vec::new(),
        };
        let mut stack: Vec<(Vec<usize>, &Widget<Message>)> =
            root.into_iter().map(|w| (start(w), w)).collect();
        while let Some((path, widget)) = stack.pop() {
            for (k, child) in widget.children().iter().enumerate().rev() {
                let mut path = path.clone();
                path.push(k);
                stack.push((path, child));
            }
            let mark = |bit| Mark::Field(pane, path.clone(), bit);
            match widget {
                Widget::ToolButton(b) => {
                    out.extend(b.click().map(|m| (mark(Bit::Whole), b.label.clone(), m)));
                }
                Widget::Check(c) => {
                    out.extend(c.toggle().map(|m| (mark(Bit::Whole), c.label.clone(), m)));
                }
                Widget::Choice(c) => {
                    for (i, option) in c.options.iter().enumerate() {
                        if i != c.selected {
                            let m = c.set(i);
                            out.extend(m.map(|m| (mark(Bit::Option(i)), option.clone(), m)));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// `goal` with every point that is held on both axes as the origin itself:
/// a click there takes the origin, which holds the same.
fn on_origin(goal: SketchArgs) -> SketchArgs {
    use serde_json::Value;
    fn put(value: &mut Value, from: Id, to: Id) {
        match value {
            Value::Number(n) if n.as_u64() == Some(u64::from(from)) => *value = to.into(),
            Value::Array(all) => all.iter_mut().for_each(|v| put(v, from, to)),
            Value::Object(all) => all.values_mut().for_each(|v| put(v, from, to)),
            _ => {}
        }
    }
    let axes: Vec<Id> = goal
        .entities
        .iter()
        .filter(|(_, e)| e.axis.is_some())
        .map(|(id, _)| *id)
        .collect();
    let Some(origin) = goal
        .points
        .iter()
        .find(|(_, p)| p.fixed && p.at == DVec2::ZERO)
        .map(|(id, _)| *id)
    else {
        return goal;
    };
    let mut made = goal;
    let points: Vec<Id> = made.points.keys().copied().collect();
    for id in points {
        let holds: Vec<Id> = made
            .constraints
            .iter()
            .filter(|(_, c)| {
                matches!(c.kind, Kind::PointOn { point, entity }
                    if point == id && axes.contains(&entity))
            })
            .map(|(c, _)| *c)
            .collect();
        if id == origin || holds.len() != 2 {
            continue;
        }
        let Ok(mut said) = serde_json::to_value(&made) else {
            continue;
        };
        for c in &holds {
            if let Some(all) = said["constraints"].as_object_mut() {
                all.remove(&c.to_string());
            }
        }
        if let Some(all) = said["points"].as_object_mut() {
            all.remove(&id.to_string());
        }
        for entity in said["entities"]
            .as_object_mut()
            .into_iter()
            .flat_map(|a| a.values_mut())
        {
            put(&mut entity["shape"], id, origin);
        }
        for one in said["constraints"]
            .as_object_mut()
            .into_iter()
            .flat_map(|a| a.values_mut())
        {
            put(&mut one["kind"], id, origin);
        }
        if let Ok(new) = serde_json::from_value(said) {
            made = new;
        }
    }
    made
}

impl Player {
    /// Draws the sketch `goal` on the plane it is on, in the sketch that
    /// is edited; the names within it are then the goal's.
    pub fn draw(&mut self, goal: &AnyOperation) -> anyhow::Result<()> {
        let Some(sketch) = goal.downcast_ref::<Sketch>() else {
            return Ok(());
        };
        let goal_args = on_origin(sketch.args.clone());
        self.choose_plane(goal)?;
        let Some((now, _)) = drawn(self.model()) else {
            anyhow::bail!("no sketch is edited");
        };
        let mut same = Same::default();
        same.learn(&goal_args, &now, 1e-9);
        for (&id, p) in goal_args.points.iter().filter(|(_, p)| p.fixed) {
            // (The origin, and the ends the axes are drawn by.)
            if now.points.get(&id).is_some_and(|q| q.fixed && q.at == p.at) {
                same.points.entry(id).or_insert(id);
            }
        }
        for (&id, entity) in goal_args.entities.iter().filter(|(_, e)| e.axis.is_some()) {
            if now.entities.get(&id).is_some_and(|e| e.axis == entity.axis) {
                same.entities.entry(id).or_insert(id);
            }
        }
        // (An edge of the model is there by itself.)
        for (&id, entity) in goal_args
            .entities
            .iter()
            .filter(|(_, e)| e.projected.is_some())
        {
            let there = now.entities.iter().find_map(|(&n, e)| {
                (e.projected == entity.projected)
                    .then(|| paired(&goal_args, id, &now, n, 1e-3, &|_, _| false))
                    .flatten()
                    .map(|pairs| (n, pairs))
            });
            if let Some((n, pairs)) = there {
                same.entities.entry(id).or_insert(n);
                for (g, n) in pairs {
                    same.points.entry(g).or_insert(n);
                }
            }
        }
        // All of it in the view.
        let mut around: Vec<glam::DVec3> = Vec::new();
        let model = self.model();
        for (&id, entity) in &goal_args.entities {
            if entity.axis.is_some() {
                continue;
            }
            for p in goal_args.points_of(id) {
                around.extend(model.canvas_place(goal_args.at(p)));
            }
            if let Shape::Circle { center, radius } = entity.shape {
                for d in [DVec2::X, DVec2::NEG_X, DVec2::Y, DVec2::NEG_Y] {
                    around.extend(model.canvas_place(goal_args.at(center) + d * radius));
                }
            }
        }
        // (The origin too, where something is held or measured to it.)
        let held = goal_args.constraints.values().any(|c| {
            let (points, entities) = c.kind.operands();
            points
                .iter()
                .any(|p| goal_args.points.get(p).is_some_and(|p| p.fixed))
                || entities
                    .iter()
                    .any(|e| goal_args.entities.get(e).is_some_and(|e| e.axis.is_some()))
        });
        // (And the dimensions, as they stand around it.)
        for c in goal_args.constraints.values() {
            if let Some(d) = &c.dimension {
                around.extend(self.model().canvas_place(d.label));
            }
        }
        if !around.is_empty() {
            if held {
                around.extend(self.model().canvas_place(DVec2::ZERO));
            }
            self.frame(&around);
        }
        for figure in figures(&goal_args) {
            self.figure(&goal_args, &mut same, &figure);
        }
        self.take_tool(Tool::Select);
        self.clear_up(&goal_args, &same);
        self.look_again(&goal_args, &mut same, None);
        self.marks_of(&goal_args, &mut same);
        self.hold_all(&goal_args, &mut same);
        self.measure_all(&goal_args, &mut same);
        self.look_again(
            &goal_args,
            &mut same,
            Some(1e-4 * (1.0 + goal_args.scale())),
        );
        self.compare(&goal_args, &same);
        // The same sketch: with the numbers the file has for its lines,
        // which the steps after it are told by.
        let mut op = self.model().edited_step().unwrap_or_else(|| goal.clone());
        if let Some(step) = op.downcast_mut::<Sketch>() {
            step.args = sketch.args.clone();
        }
        let part = self.model().focused_part().unwrap_or_default();
        self.tell(Message::ReplaceOperation { part, op })
    }

    /// Which curves and points are the goal's, of what is drawn: also what
    /// came as part of a figure (a rectangle's centre).
    fn look_again(&mut self, goal: &SketchArgs, same: &mut Same, near: Option<f64>) {
        let Some((now, _)) = drawn(self.model()) else {
            return;
        };
        let near = near.unwrap_or(self.pixel() * 4.0);
        same.learn(goal, &now, near);
        let known: Vec<Id> = same.points.values().map(|p| first_of(&now, *p)).collect();
        for (&g, point) in &goal.points {
            if same.points.contains_key(&g) {
                continue;
            }
            let mut there: Vec<Id> = now
                .points
                .iter()
                .filter(|(_, p)| p.at.distance(point.at) <= near)
                .map(|(id, _)| first_of(&now, *id))
                .filter(|p| !known.contains(p))
                .collect();
            there.sort_unstable();
            there.dedup();
            if let [one] = there[..] {
                same.points.insert(g, one);
            }
        }
    }

    /// Takes away what drawing held that the goal does not: its glyph is
    /// clicked and deleted.
    fn clear_up(&mut self, goal: &SketchArgs, same: &Same) {
        let mut tried = Vec::new();
        while let Some((now, state)) = drawn(self.model()) {
            let known: Vec<Said> = goal
                .constraints
                .values()
                .filter_map(|c| same.has(&now, &c.kind))
                .map(|id| said_in(&now, &now.constraints[&id].kind))
                .collect();
            let surplus = now.constraints.iter().find(|(id, c)| {
                c.dimension.is_none()
                    && !matches!(c.kind, Kind::Coincident(..))
                    && !tried.contains(*id)
                    && !known.contains(&said_in(&now, &c.kind))
            });
            let Some((&id, c)) = surplus else { return };
            tried.push(id);
            let what = format!("{:?}", c.kind);
            let Some(spot) = self.spot(now.label_at(id, &state.view)) else {
                continue;
            };
            let takes = self
                .would(spot, false, false)
                .and_then(|m| state_after(&m))
                .is_some_and(|s| s.selection == [Item::Constraint(id)]);
            if !takes {
                self.log(&format!("{what} is too much, and cannot be clicked"));
                continue;
            }
            self.say("Not held so: taken away");
            self.log(&what);
            self.acts += 2;
            self.stage.click(spot);
            self.stage.key(egui::Key::Delete, egui::Modifiers::NONE);
            self.stage.settle();
        }
    }

    /// Picks the plane `goal` is drawn on.
    fn choose_plane(&mut self, goal: &AnyOperation) -> anyhow::Result<()> {
        let plane = args_of(goal)["plane"].clone();
        let right = |m: &Made| m.args["plane"] == plane;
        if self.now().is_some_and(|m| right(&m)) {
            return Ok(());
        }
        self.say("Choose the plane to draw on");
        let source: workpiece_core::Source = serde_json::from_value(plane.clone())?;
        // The field that takes it, if it is not being picked already.
        if self.model().picking().is_none() {
            let dialog = self.dialog();
            let field = dialog.as_ref().and_then(|d| {
                let mut stack = vec![(Vec::new(), d.fields())];
                while let Some((path, widget)) = stack.pop() {
                    if matches!(widget, Widget::ReferenceInput(_)) {
                        return Some(path);
                    }
                    for (k, child) in widget.children().iter().enumerate() {
                        let mut path = path.clone();
                        path.push(k);
                        stack.push((path, child));
                    }
                }
                None
            });
            if let Some(path) = field {
                self.click(&Mark::Field(Pane::Dialog, path, Bit::Whole));
                self.stage.settle();
            }
        }
        let (instance, own) = super::view::apart(&source);
        let pick = workpiece_rasterize::Pick::Entity {
            instance,
            source: own,
        };
        let places = self.model().places_on(&pick, 60);
        if let Err(why) = self.pick_so(&places, &right) {
            self.miss(format!(
                "the plane {} could not be picked: {why:#}",
                source.name()
            ));
            let mut op = self.model().edited_step().unwrap_or_else(|| goal.clone());
            if let (Some(step), Some(goal)) =
                (op.downcast_mut::<Sketch>(), goal.downcast_ref::<Sketch>())
            {
                step.args.plane = goal.args.plane.clone();
            }
            let part = self.model().focused_part().unwrap_or_default();
            self.tell(Message::ReplaceOperation { part, op })?;
        }
        self.stage.settle();
        Ok(())
    }

    /// The size of a pixel in the sketch.
    fn pixel(&self) -> f64 {
        let model = self.model();
        let h = model.viewport.size[1];
        model.canvas_place(DVec2::ZERO).map_or(1.0, |p| {
            f64::from(model.viewport.camera.pixel_size(p.as_vec3(), h))
        })
    }

    /// Takes the drawing tool `tool` up, if it is not in the hand.
    fn take_tool(&mut self, tool: Tool) -> bool {
        if drawn(self.model()).is_some_and(|(_, s)| s.tool == tool) {
            return true;
        }
        self.press_so(&|m| {
            sketch_after(m).is_none() && state_after(m).is_some_and(|s| s.tool == tool)
        })
    }

    /// Presses the button of the dialog that says something `right`.
    fn press_so(&mut self, right: &dyn Fn(&Message) -> bool) -> bool {
        let Some(dialog) = self.dialog() else {
            return false;
        };
        let all = buttons(&dialog);
        let found = all.iter().find(|(_, _, m)| right(m)).cloned();
        if found.is_none() {
            let names: Vec<&str> = all.iter().map(|(_, name, _)| &**name).collect();
            self.log(&format!("none of these does it: {}", names.join(", ")));
        }
        let Some((mark, _, _)) = found else {
            return false;
        };
        self.click(&mark)
    }

    /// Where the sketch's `at` is on the window, if it can be clicked.
    fn spot(&self, at: DVec2) -> Option<egui::Pos2> {
        let model = self.model();
        self.on_window(model.on_view(model.canvas_place(at)?)?)
    }

    /// What a click at `at` of the sketch says.
    fn would(&self, at: egui::Pos2, add: bool, free: bool) -> Option<Message> {
        let from = self.view_rect().min;
        let mut trial = self.model().rehearsal();
        trial
            .would_click([at.x - from.x, at.y - from.y], add, free)
            .into_iter()
            .next()?
            .message
    }

    /// Draws `figure`.
    fn figure(&mut self, goal: &SketchArgs, same: &mut Same, figure: &Figure) {
        self.say(tool_said(figure.tool));
        if !self.take_tool(figure.tool) {
            self.miss(format!("the tool {:?} is not offered", figure.tool));
            return;
        }
        // Construction geometry is drawn as such.
        if drawn(self.model()).is_some_and(|(_, s)| s.construction != figure.construction) {
            let on = figure.construction;
            self.press_so(&|m| {
                sketch_after(m).is_none() && state_after(m).is_some_and(|s| s.construction == on)
            });
        }
        // (How far what was clicked may be off: from as far as any click of
        // it was made, but less than its points are apart.)
        let short = figure
            .clicks
            .windows(2)
            .map(|w| w[0].0.distance(w[1].0))
            .fold(f64::INFINITY, f64::min);
        // (And than they are from other points there are, or come to be.)
        let from_others = |at: DVec2, drawn: bool| {
            goal.points
                .iter()
                .filter(|(id, _)| !goal.is_axis_end(**id))
                .filter(|(id, _)| !drawn || same.points.contains_key(id))
                .map(|(_, p)| p.at.distance(at))
                .filter(|d| *d > 1e-6)
                .fold(f64::INFINITY, f64::min)
        };
        let short = figure
            .clicks
            .iter()
            .filter(|(_, point)| point.is_some())
            .map(|(at, _)| from_others(*at, false))
            .fold(short, f64::min);
        let beside_drawn: Vec<f64> = figure
            .clicks
            .iter()
            .map(|(at, _)| from_others(*at, true))
            .collect();
        let mut rough = self.pixel();
        if figure.clicks.iter().any(|(at, _)| self.spot(*at).is_none()) {
            let all: Vec<_> = figure
                .clicks
                .iter()
                .filter_map(|(at, _)| self.model().canvas_place(*at))
                .collect();
            self.frame(&all);
        }
        for (k, (at, point)) in figure.clicks.iter().enumerate() {
            // (Close beside the click before, it would be taken for that:
            // from nearer. So too what lies beside the view.)
            let before = k.checked_sub(1).map(|k| figure.clicks[k].0);
            let tight = before.is_some_and(|b| b.distance(*at) < 34.0 * self.pixel());
            // (So too close beside what was clicked earlier: it would snap
            // there.)
            let beside = figure.clicks[..k]
                .iter()
                .map(|(p, _)| p.distance(*at))
                .filter(|d| *d > 1e-6)
                .fold(beside_drawn[k], f64::min);
            if tight || self.spot(*at).is_none() {
                let about = before.map_or(10.0, |b| b.distance(*at) * 1.5);
                let both: Vec<_> = before
                    .into_iter()
                    .chain([*at])
                    .filter_map(|p| self.model().canvas_place(p))
                    .collect();
                self.frame_within(&both, about.max(0.5));
            }
            // (An arc is woken at the end before it, while that shows.)
            let arc = figure.arcs.get(k) == Some(&true);
            if figure.tool == Tool::Line && k > 0 {
                self.round_on(figure.clicks[k - 1].0, *at, arc);
            }
            if !tight && beside < 22.0 * self.pixel() {
                let there: Vec<_> = self.model().canvas_place(*at).into_iter().collect();
                self.frame_within(&there, (beside * 4.0).max(0.5));
            }
            rough = rough.max(self.pixel());
            let near = (rough * 4.0).min(0.4 * short).max(self.pixel() * 2.0);
            let Some(spot) = self.spot(*at) else {
                self.miss(format!("{:?}: {at} cannot be clicked", figure.tool));
                self.stage.key(egui::Key::Escape, egui::Modifiers::NONE);
                return;
            };
            // (The pointer back over the end of the chain turns from lines to
            // arcs and back.)
            if figure.tool == Tool::Line && k > 0 {
                self.round_on(figure.clicks[k - 1].0, *at, arc);
            }
            self.stage.move_to(spot);
            let Some((now, _)) = drawn(self.model()) else {
                return;
            };
            // Snapped, where all that this holds is as it is to be; else
            // free, with Shift.
            let wrong = |message: Option<Message>| -> Option<usize> {
                let message = message?;
                if let Some(after) = sketch_after(&message) {
                    let mut trial = same.clone();
                    trial.learn(goal, &after, near);
                    let extra = after
                        .constraints
                        .iter()
                        .filter(|(id, _)| !now.constraints.contains_key(id))
                        .filter(|(_, c)| {
                            let have = said_in(&after, &c.kind);
                            let ours = |g: &Kind| {
                                trial.has(&after, g).is_some_and(|x| {
                                    said_in(&after, &after.constraints[&x].kind) == have
                                })
                            };
                            !goal.constraints.values().any(|g| ours(&g.kind))
                                && !closes(&after, &c.kind, &trial)
                        })
                        .count();
                    let lost = after
                        .entities
                        .keys()
                        .filter(|id| !now.entities.contains_key(id))
                        .filter(|id| !trial.entities.values().any(|v| v == *id))
                        .count();
                    // (Of two ways that hold the same, the one that does
                    // not jump.)
                    let jump = point.is_none() && free_differs(&after, &now, *at, near / 5.0);
                    return Some(extra + 10 * lost + usize::from(jump));
                }
                let snap = state_after(&message)?.clicks.last().copied()?;
                // (A click that only says how large is not to jump.)
                let slack = if point.is_none() { near / 5.0 } else { near };
                if snap.at.distance(*at) > slack {
                    return Some(5);
                }
                Some(wrong_snap(goal, &now, same, *point, &snap))
            };
            let (snapped, free) = (
                wrong(self.would(spot, false, false)),
                wrong(self.would(spot, false, true)),
            );
            let hold = match (snapped, free) {
                (Some(0), _) => false,
                (Some(s), Some(f)) => f < s,
                (None, Some(_)) => true,
                _ => false,
            };
            if hold {
                self.stage.hold(egui::Modifiers::SHIFT);
            }
            self.acts += 1;
            self.stage.press(egui::PointerButton::Primary);
            if hold {
                self.stage.hold(egui::Modifiers::NONE);
            }
            self.stage.rest(0.08);
            if let Some((after, state)) = drawn(self.model()) {
                self.log(&format!(
                    "  {at:.2} at {spot:.0?}: wrong {snapped:?}, with Shift {free:?}; {} curves more, a pixel {:.3}, clicks {:?}",
                    after.entities.len() - now.entities.len(),
                    self.pixel(),
                    state.clicks.iter().map(|c| c.at).collect::<Vec<_>>()
                ));
                let now = after;
                same.learn(goal, &now, near);
                for (id, e) in &now.entities {
                    let ours = same.entities.values().any(|n| n == id);
                    if !ours && !e.auto && !e.section && e.axis.is_none() {
                        let at: Vec<String> = now
                            .points_of(*id)
                            .iter()
                            .map(|p| format!("{p} {:.3}", now.at(*p)))
                            .collect();
                        self.log(&format!(
                            "  not known ({near:.3}): {:?} {}",
                            e.shape,
                            at.join(" ")
                        ));
                    }
                }
            }
        }
        // (The middle of a rectangle drawn from it, which nothing else need be
        // on: known by the diagonal it is the middle of.)
        if figure.tool == Tool::CenterRectangle
            && let Some(&(at, Some(point))) = figure.clicks.first()
            && !same.points.contains_key(&point)
            && let Some((now, _)) = drawn(self.model())
        {
            let near = (rough * 4.0).min(0.4 * short);
            let middle = now.constraints.values().find_map(|c| match c.kind {
                Kind::Midpoint { point, .. } => {
                    (now.at(point).distance(at) <= near).then_some(point)
                }
                _ => None,
            });
            if let Some(middle) = middle {
                same.points.insert(point, middle);
            }
        }
        if figure.ends {
            self.acts += 1;
            self.stage.key(egui::Key::Escape, egui::Modifiers::NONE);
            self.stage.settle();
            if let Some((now, _)) = drawn(self.model()) {
                same.learn(goal, &now, (rough * 4.0).min(0.4 * short));
            }
        }
    }

    /// The chain that ends at `end` goes on to `next` with an arc, or with
    /// a line: back over its end with the pointer where it is the other.
    fn round_on(&mut self, end: DVec2, next: DVec2, arc: bool) {
        let is = |player: &Self| {
            drawn(player.model())
                .and_then(|(_, s)| s.chain.map(|c| c.arc))
                .is_none_or(|a| a == arc)
        };
        let model = self.model();
        let next = model
            .canvas_place(next)
            .and_then(|p| model.on_view(p))
            .map(|p| self.view_rect().min + egui::vec2(p[0], p[1]));
        let (Some(over), Some(next)) = (self.spot(end), next) else {
            return;
        };
        // (Away from it as the chain is to go on.)
        let away = over + (next - over).normalized() * (next - over).length().clamp(24.0, 44.0);
        for _ in 0..4 {
            self.stage.move_to(away);
            if is(self) {
                return;
            }
            self.stage.move_to(over);
        }
    }

    /// Selects `items` of the sketch by clicking them; false where one
    /// cannot be clicked by itself.
    fn select(&mut self, items: &[Item]) -> bool {
        if self.select_here(items) {
            return true;
        }
        // (One that lies under another, a point drawn on the origin, is
        // taken by a second click: that one first.)
        for k in 1..items.len() {
            let mut turned = items.to_vec();
            turned.rotate_left(k);
            if self.select_here(&turned) {
                return true;
            }
        }
        // (Small, among other things: from nearer.)
        let Some((now, state)) = drawn(self.model()) else {
            return false;
        };
        let small: Vec<_> = items
            .iter()
            .filter_map(|i| match i {
                Item::Entity(e) if !now.is_endless(*e) => Some(places(&now, *i, 0.0)),
                _ => None,
            })
            .flatten()
            .filter_map(|at| self.model().canvas_place(at))
            .collect();
        if small.is_empty() {
            return false;
        }
        self.frame_within(&small, 3.0);
        self.take_tool(Tool::Select);
        if state.tool != Tool::Select {
            self.take_tool(state.tool);
        }
        self.select_here(items)
    }

    fn select_here(&mut self, items: &[Item]) -> bool {
        // (What lies beside the view or under the dialog is brought in.)
        if let Some((now, _)) = drawn(self.model()) {
            let pixel = self.pixel();
            let hidden = items.iter().any(|i| {
                places(&now, *i, pixel)
                    .into_iter()
                    .all(|at| self.spot(at).is_none())
            });
            if hidden {
                let all: Vec<_> = items
                    .iter()
                    .filter(|i| !matches!(i, Item::Entity(e) if now.is_endless(*e)))
                    .flat_map(|i| places(&now, *i, pixel))
                    .filter_map(|at| self.model().canvas_place(at))
                    .collect();
                if !all.is_empty() {
                    self.frame(&all);
                }
            }
        }
        for (k, item) in items.iter().enumerate() {
            let Some((now, state)) = drawn(self.model()) else {
                return false;
            };
            if k == 0 && alike_items(&now, &state.selection, &[*item]) {
                continue;
            }
            let add = k > 0 && state.tool == Tool::Select;
            let mut wanted = items[..k].to_vec();
            wanted.push(*item);
            let find = |player: &Self| {
                places(&now, *item, player.pixel())
                    .into_iter()
                    .find_map(|at| {
                        let spot = player.spot(at)?;
                        let after = state_after(&player.would(spot, add, false)?)?;
                        alike_items(&now, &after.selection, &wanted).then_some(spot)
                    })
            };
            let mut spot = find(self);
            // (Small, a hole of a long plate: from nearer, this one alone.)
            if spot.is_none()
                && let Item::Entity(e) = item
                && !now.is_endless(*e)
            {
                let on: Vec<DVec2> = places(&now, *item, 0.0);
                let wide = on.iter().fold(0.0_f64, |w, p| w.max(p.distance(on[0])));
                if wide < 60.0 * self.pixel() || on.iter().all(|p| self.spot(*p).is_none()) {
                    let model = self.model();
                    let there: Vec<_> = on.iter().filter_map(|p| model.canvas_place(*p)).collect();
                    self.frame_within(&there, wide.max(0.3));
                    spot = find(self);
                }
            }
            let mut there = false;
            // (Of several in one place each click takes the next.)
            for _ in 0..6 {
                if spot.is_some() || k > 0 {
                    break;
                }
                let Some(over) = places(&now, *item, self.pixel())
                    .into_iter()
                    .find_map(|at| {
                        // (Where what lies over it is taken.)
                        let spot = self.spot(at)?;
                        let after = state_after(&self.would(spot, false, false)?)?;
                        matches!(
                            (item, &after.selection[..]),
                            (Item::Point(_), [Item::Point(_)])
                                | (Item::Entity(_), [Item::Entity(_)])
                        )
                        .then_some(spot)
                    })
                else {
                    break;
                };
                self.acts += 1;
                self.stage.move_to(over);
                self.stage.press(egui::PointerButton::Primary);
                self.stage.rest(0.1);
                if drawn(self.model())
                    .is_some_and(|(now, s)| alike_items(&now, &s.selection, &wanted))
                {
                    there = true;
                    break;
                }
                spot = find(self);
            }
            if there {
                continue;
            }
            let Some(spot) = spot else {
                let tried: Vec<String> = places(&now, *item, self.pixel())
                    .into_iter()
                    .take(4)
                    .map(|at| match self.spot(at) {
                        None => format!("{at:.1} is covered or outside"),
                        Some(spot) => format!(
                            "{at:.1} takes {:?}",
                            self.would(spot, add, false)
                                .and_then(|m| state_after(&m))
                                .map(|s| s.selection)
                        ),
                    })
                    .collect();
                let there = drawn(self.model()).map(|(_, s)| (s.tool, s.selection));
                self.log(&format!(
                    "{item:?} cannot be selected (a pixel {:.3}, now {there:?}): {}",
                    self.pixel(),
                    tried.join("; ")
                ));
                return false;
            };
            self.acts += 1;
            self.stage.move_to(spot);
            if add {
                self.stage.hold(egui::Modifiers::COMMAND);
            }
            self.stage.press(egui::PointerButton::Primary);
            if add {
                self.stage.hold(egui::Modifiers::NONE);
            }
            self.stage.rest(0.05);
        }
        drawn(self.model()).is_some_and(|(now, s)| alike_items(&now, &s.selection, items))
    }

    /// Makes construction geometry, and fixes, what is so in `goal`.
    fn marks_of(&mut self, goal: &SketchArgs, same: &mut Same) {
        let pairs: Vec<(Id, Id)> = same.entities.iter().map(|(a, b)| (*a, *b)).collect();
        for (g, id) in pairs {
            let Some((now, _)) = drawn(self.model()) else {
                return;
            };
            let want = goal.entities[&g].construction;
            if now.entities[&id].construction == want || now.entities[&id].axis.is_some() {
                continue;
            }
            self.say("Construction geometry");
            // (A point drawn by itself is clicked as a point.)
            let item = match now.entities[&id].shape {
                Shape::Point(p) => Item::Point(p),
                _ => Item::Entity(id),
            };
            let done = self.select(&[item])
                && self.press_so(&|m| {
                    sketch_after(m).is_some_and(|s| {
                        s.entities.get(&id).is_some_and(|e| e.construction == want)
                            && s.constraints.len() == now.constraints.len()
                    })
                });
            if !done {
                self.miss(format!("curve {g} could not be made construction geometry"));
            }
        }
        let pairs: Vec<(Id, Id)> = same.points.iter().map(|(a, b)| (*a, *b)).collect();
        for (g, id) in pairs {
            let Some((now, _)) = drawn(self.model()) else {
                return;
            };
            let want = goal.points[&g].fixed;
            if now.points.get(&id).is_none_or(|p| p.fixed == want) {
                continue;
            }
            self.say("Fixed in place");
            let done = self.select(&[Item::Point(id)])
                && self.press_so(&|m| {
                    sketch_after(m).is_some_and(|s| {
                        s.points.iter().any(|(p, q)| {
                            q.fixed == want
                                && first_of(&now, *p) == first_of(&now, id)
                                && now.points.get(p).is_some_and(|q| q.fixed != want)
                        })
                    })
                });
            if !done {
                self.miss(format!("point {g} could not be fixed"));
            }
        }
    }

    /// Gives the sketch the constraints of `goal` that it has not yet.
    fn hold_all(&mut self, goal: &SketchArgs, same: &mut Same) {
        for (a, b) in std::mem::take(&mut same.apart) {
            self.take_tool(Tool::Select);
            self.say("Coincident");
            let held = self.select(&[Item::Point(a), Item::Point(b)])
                && self.press_so(&|m| {
                    sketch_after(m).is_some_and(|s| first_of(&s, a) == first_of(&s, b))
                });
            if !held {
                self.miss(format!("the points {a} and {b} could not be made one"));
            }
        }
        let mut done: Vec<Id> = Vec::new();
        for (&id, constraint) in &goal.constraints {
            if constraint.dimension.is_some() || done.contains(&id) {
                continue;
            }
            let Some((now, _)) = drawn(self.model()) else {
                return;
            };
            if same.has(&now, &constraint.kind).is_some() {
                continue;
            }
            // Of lines that are to be level, all at once.
            let mut group = vec![(id, constraint.kind)];
            if let Kind::Along { axis, .. } = constraint.kind
                && line_of(&now, same, &constraint.kind).is_some()
            {
                group.extend(goal.constraints.iter().filter_map(|(&other, c)| {
                    (other != id
                        && matches!(c.kind, Kind::Along { axis: x, .. } if x == axis)
                        && same.has(&now, &c.kind).is_none()
                        && line_of(&now, same, &c.kind).is_some())
                    .then_some((other, c.kind))
                }));
            }
            self.take_tool(Tool::Select);
            self.say(hold_said(&constraint.kind));
            let ways = if group.len() > 1 {
                let lines = group.iter().filter_map(|(_, k)| line_of(&now, same, k));
                vec![lines.map(Item::Entity).collect()]
            } else {
                ways(&now, same, &constraint.kind)
            };
            let mut held = false;
            for way in ways {
                if !self.select(&way) {
                    continue;
                }
                let pressed = self.press_so(&|m| {
                    sketch_after(m)
                        .is_some_and(|s| group.iter().all(|(_, k)| same.has(&s, k).is_some()))
                });
                if pressed {
                    held = true;
                    break;
                }
            }
            if held {
                done.extend(group.iter().map(|(id, _)| *id));
            } else if group.len() > 1 {
                // (One by one, then.)
                for (id, kind) in group {
                    done.push(id);
                    let Some((now, _)) = drawn(self.model()) else {
                        return;
                    };
                    let one = ways_fit(self, &now, same, &kind);
                    if !one {
                        self.unheld(goal, same, &kind);
                    }
                }
            } else {
                self.unheld(goal, same, &constraint.kind);
            }
        }
    }

    /// Notes that `kind` could not be added: unless the rest holds it
    /// already.
    fn unheld(&mut self, _goal: &SketchArgs, same: &Same, kind: &Kind) {
        let Some((now, _)) = drawn(self.model()) else {
            return;
        };
        if now.diagnose().dof > 0 || same.said(kind).is_none() {
            self.miss(format!("the constraint {kind:?} could not be added"));
        }
    }

    /// Gives the sketch the dimensions of `goal`.
    fn measure_all(&mut self, goal: &SketchArgs, same: &mut Same) {
        for (id, constraint) in &goal.constraints {
            let Some(dimension) = &constraint.dimension else {
                continue;
            };
            let Some((now, _)) = drawn(self.model()) else {
                return;
            };
            if same.has(&now, &constraint.kind).is_some() {
                continue;
            }
            let text = dimension
                .formula
                .clone()
                .unwrap_or_else(|| typed(dimension.value));
            self.say(format!("Dimension: {text}"));
            self.take_tool(Tool::Dimension);
            let (mut placed, mut tried) = (false, false);
            let all = ways(&now, same, &constraint.kind);
            let tries = [true, false]
                .into_iter()
                .flat_map(|near| all.iter().map(move |way| (near, way)));
            'ways: for (near, way) in tries {
                if !self.select(way) {
                    // (Taken up again, it starts over.)
                    self.take_tool(Tool::Select);
                    self.take_tool(Tool::Dimension);
                    continue;
                }
                for nearer in [false, true] {
                    // (Too close together for a text between them: from
                    // nearer, at the last of them.)
                    if nearer {
                        let Some((at, wide)) = short_of(&now, same, &constraint.kind) else {
                            break;
                        };
                        if wide > 60.0 * self.pixel() {
                            break;
                        }
                        let Some(place) = self.model().canvas_place(at) else {
                            break;
                        };
                        self.frame_within(&[place], (wide * 3.0).max(0.3));
                    }
                    let all = beside(&now, same, &constraint.kind, dimension.label, self.pixel());
                    // (Where it was taken before, that is not in view.)
                    let mut seen = all.iter().filter(|p| self.spot(**p).is_some()).count();
                    if seen * 4 < all.len() && !nearer {
                        let model = self.model();
                        let there: Vec<_> = way
                            .iter()
                            .flat_map(|i| places(&now, *i, 0.0))
                            .chain([dimension.label])
                            .filter_map(|p| model.canvas_place(p))
                            .collect();
                        self.frame(&there);
                        seen = all.iter().filter(|p| self.spot(**p).is_some()).count();
                    }
                    self.log(&format!(
                        "  {seen} of {} places seen, the first {:.1?}",
                        all.len(),
                        all.first()
                    ));
                    for at in all {
                        let Some(spot) = self.spot(at) else { continue };
                        let Some(message) = self.would(spot, false, true) else {
                            continue;
                        };
                        if !tried {
                            tried = true;
                            let new = sketch_after(&message).and_then(|s| {
                                let id = s
                                    .constraints
                                    .keys()
                                    .find(|id| !now.constraints.contains_key(id))?;
                                Some(format!("{:?}", s.constraints[id]))
                            });
                            self.log(&format!("  would place {new:?}"));
                        }
                        let right = sketch_after(&message).is_some_and(|s| {
                            same.has(&s, &constraint.kind).is_some_and(|new| {
                                !now.constraints.contains_key(&new)
                                    && s.constraints[&new].dimension.as_ref().is_some_and(|d| {
                                        (d.diameter == dimension.diameter
                                            || matches!(constraint.kind, Kind::Size(_)))
                                            && (d.driven == dimension.driven || dimension.driven)
                                            // (The angle that is meant, not the one
                                            // beside it.)
                                            && (!near
                                                || (d.value.abs() - dimension.value.abs()).abs()
                                                    < 0.5 + 0.02 * dimension.value.abs())
                                    })
                            })
                        });
                        if right {
                            self.acts += 1;
                            self.stage.click(spot);
                            self.stage.rest(0.1);
                            placed = drawn(self.model())
                                .is_some_and(|(s, _)| same.has(&s, &constraint.kind).is_some());
                            if placed {
                                break 'ways;
                            }
                            let after = drawn(self.model()).map(|(s, state)| {
                                let last = state.selection.iter().find_map(|i| match i {
                                    Item::Constraint(c) => s.constraints.get(c),
                                    _ => None,
                                });
                                format!("{:?} {last:?}", state.selection)
                            });
                            self.log(&format!(
                                "a click at {spot:?} did not place it: {after:?}, wanted {:?}",
                                same.said(&constraint.kind)
                            ));
                        }
                    }
                }
                self.take_tool(Tool::Select);
                self.take_tool(Tool::Dimension);
            }
            if !placed {
                if let Some((s, state)) = drawn(self.model()) {
                    let at = same.has(&s, &constraint.kind).is_some();
                    let ways = ways(&now, same, &constraint.kind);
                    let holds: Vec<_> = s
                        .constraints
                        .values()
                        .filter(|c| {
                            let (points, _) = c.kind.operands();
                            ways.iter()
                                .flatten()
                                .any(|i| matches!(i, Item::Point(p) if points.contains(p)))
                        })
                        .map(|c| format!("{:?}", c.kind))
                        .collect();
                    self.log(&format!(
                        "{:?} cannot be placed: selected {:?}, there {at}, ways {ways:?}, held {}",
                        constraint.kind,
                        state.selection,
                        holds.join(" ")
                    ));
                }
                self.stage.key(egui::Key::Escape, egui::Modifiers::NONE);
                self.miss(format!(
                    "the dimension {id} ({:?} = {text}) could not be placed",
                    constraint.kind
                ));
                continue;
            }
            // Of an arc or a circle: across, or half.
            let Some((now, _)) = drawn(self.model()) else {
                return;
            };
            let Some(new) = same.has(&now, &constraint.kind) else {
                continue;
            };
            let across =
                |s: &SketchArgs| s.constraints[&new].dimension.as_ref().map(|d| d.diameter);
            if across(&now) != Some(dimension.diameter) {
                self.press_so(&|m| {
                    sketch_after(m).is_some_and(|s| {
                        s.constraints.contains_key(&new) && across(&s) == Some(dimension.diameter)
                    })
                });
                if let Some((_, path)) = self.value_field() {
                    self.click(&Mark::Field(Pane::Inspector, path, Bit::Whole));
                }
            }
            // (An angle is the same from one line to the other and back: it
            // is entered the way round it is measured.)
            let measured = drawn(self.model())
                .and_then(|(s, _)| s.constraints.get(&new)?.dimension.clone())
                .map(|d| d.value);
            let back = matches!(goal.constraints[id].kind, Kind::Angle(..))
                && measured.is_some_and(|v| v * dimension.value < 0.0);
            let (wanted, text) = match back {
                true => (-dimension.value, super::fields::typed(-dimension.value)),
                false => (dimension.value, text),
            };
            if !dimension.driven {
                self.acts += 1;
                self.stage.type_over(&text);
                self.stage.key(egui::Key::Enter, egui::Modifiers::NONE);
                self.stage.rest(0.15);
            }
            let is = drawn(self.model())
                .and_then(|(s, _)| s.constraints.get(&new)?.dimension.clone())
                .map(|d| d.value);
            if is.is_none_or(|v| (v - wanted).abs() > 1e-6 * (1.0 + v.abs())) {
                self.miss(format!(
                    "the dimension {id} is {is:?}, not {}",
                    dimension.value
                ));
            }
        }
        self.take_tool(Tool::Select);
    }

    /// The first number field of the panel at the side.
    fn value_field(&self) -> Option<(String, Vec<usize>)> {
        let dialog = self.dialog()?;
        let panel = dialog.inspector()?;
        let mut stack = vec![(super::fields::beside(panel), panel)];
        while let Some((path, widget)) = stack.pop() {
            if let Widget::NumericInput(n) = widget {
                return Some((n.label.clone(), path));
            }
            for (k, child) in widget.children().iter().enumerate().rev() {
                let mut path: Vec<usize> = path.clone();
                path.push(k);
                stack.push((path, child));
            }
        }
        None
    }

    /// Notes where what was drawn is not `goal`.
    fn compare(&mut self, goal: &SketchArgs, same: &Same) {
        let Some((now, _)) = drawn(self.model()) else {
            return;
        };
        for (id, entity) in &goal.entities {
            if !same.entities.contains_key(id) && entity.axis.is_none() && !entity.auto {
                self.miss(format!("curve {id} ({:?}) was not drawn", entity.shape));
            }
        }
        let (want, have) = (goal.diagnose(), now.diagnose());
        if have.dof > want.dof {
            let free: Vec<String> = have
                .free_points
                .iter()
                .map(|p| format!("{p} at {:.2}", now.at(*p)))
                .collect();
            let shapes: Vec<String> = now
                .entities
                .iter()
                .map(|(id, e)| format!("{id} {:?}", e.shape))
                .collect();
            let kinds: Vec<String> = now
                .constraints
                .values()
                .map(|c| format!("{:?}", c.kind))
                .collect();
            self.log(&format!(
                "free: {} {:?}; curves {}; held {}; same {same:?}",
                free.join(", "),
                have.free_entities,
                shapes.join(", "),
                kinds.join(", ")
            ));
            self.miss(format!(
                "the sketch is left with {} degrees of freedom, not {}",
                have.dof, want.dof
            ));
        }
        // (What is not held is where it was clicked, within a pixel.)
        let near = match have.dof {
            0 => 1e-5 * (1.0 + goal.scale()),
            _ => self.pixel() * 2.0,
        };
        let off = same
            .points
            .iter()
            .map(|(g, n)| goal.at(*g).distance(now.at(*n)))
            .fold(0.0, f64::max);
        if off > near {
            self.miss(format!(
                "a point of the sketch is {off:.4} from where it is to be"
            ));
        }
    }
}

/// Whether `a` are `b`, one by one: of points tied together, any.
fn alike_items(now: &SketchArgs, a: &[Item], b: &[Item]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| match (a, b) {
            (Item::Point(p), Item::Point(q)) => first_of(now, *p) == first_of(now, *q),
            (a, b) => a == b,
        })
}

/// Adds the constraint `kind` in whichever way of selecting works.
fn ways_fit(player: &mut Player, now: &SketchArgs, same: &Same, kind: &Kind) -> bool {
    ways(now, same, kind).into_iter().any(|way| {
        player.select(&way)
            && player.press_so(&|m| sketch_after(m).is_some_and(|s| same.has(&s, kind).is_some()))
    })
}

/// The line of `now` between the two points of `kind`.
fn line_of(now: &SketchArgs, same: &Same, kind: &Kind) -> Option<Id> {
    let want = same.said(kind)?;
    let [a, b] = want.points[..] else {
        return None;
    };
    let (a, b) = (first_of(now, a), first_of(now, b));
    let ends = |p, q| (first_of(now, p), first_of(now, q));
    now.entities.iter().find_map(|(&id, e)| match e.shape {
        Shape::Line(p, q) if ends(p, q) == (a, b) || ends(p, q) == (b, a) => {
            (e.axis.is_none() && e.projected.is_none()).then_some(id)
        }
        _ => None,
    })
}

/// What can be selected for `kind`, the simplest first.
fn ways(now: &SketchArgs, same: &Same, kind: &Kind) -> Vec<Vec<Item>> {
    let (points, entities) = kind.operands();
    let points: Option<Vec<Id>> = points.iter().map(|p| same.points.get(p).copied()).collect();
    let entities: Option<Vec<Id>> = entities
        .iter()
        .map(|e| same.entities.get(e).copied())
        .collect();
    let (Some(points), Some(entities)) = (points, entities) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if matches!(
        kind,
        Kind::Along { .. } | Kind::Distance(..) | Kind::DistanceAlong { .. }
    ) && let Some(line) = line_of(now, same, kind)
    {
        out.push(vec![Item::Entity(line)]);
    }
    let of = |points: &[Item], entities: &[Id]| {
        let mut items = points.to_vec();
        items.extend(entities.iter().map(|e| Item::Entity(*e)));
        items
    };
    let plain: Vec<Item> = points.iter().map(|p| Item::Point(*p)).collect();
    out.push(of(&plain, &entities));
    let mut turned = plain.clone();
    turned.reverse();
    if turned.len() > 1 {
        out.push(of(&turned, &entities));
    }
    if entities.len() > 1 {
        let mut other = entities.clone();
        other.reverse();
        out.push(of(&plain, &other));
    }
    // A centre by its circle, a point by another that is on it.
    let round = |p: Id| {
        now.entities.iter().find_map(|(&id, e)| match e.shape {
            Shape::Circle { center, .. } | Shape::Arc { center, .. } if center == p => {
                Some(Item::Entity(id))
            }
            _ => None,
        })
    };
    let by_round: Vec<Item> = points
        .iter()
        .map(|p| round(*p).unwrap_or(Item::Point(*p)))
        .collect();
    if by_round != plain {
        out.push(of(&by_round, &entities));
        for k in 0..points.len() {
            let mut one = plain.clone();
            one[k] = by_round[k];
            if one != plain && one != by_round {
                out.push(of(&one, &entities));
            }
        }
    }
    // A distance to an axis, by the axis: a point of it is the origin.
    out
}

/// Where `item` is clicked.
fn places(now: &SketchArgs, item: Item, pixel: f64) -> Vec<DVec2> {
    let id = match item {
        Item::Point(p) => return vec![now.at(p)],
        Item::Constraint(_) => return Vec::new(),
        Item::Entity(id) => id,
    };
    let steps = [
        0.5, 0.38, 0.62, 0.27, 0.73, 0.18, 0.82, 0.1, 0.9, 0.45, 0.55, 0.33, 0.67,
    ];
    if now.is_endless(id) {
        let Some((a, b)) = now.line(id) else {
            return Vec::new();
        };
        let d = (b - a).normalize_or_zero();
        // (Beside what is drawn too, where the origin is out of the view.)
        let beside = |p: &DVec2| a + d * (*p - a).dot(d);
        let drawn: Vec<DVec2> = now.points.values().map(|p| beside(&p.at)).collect();
        let mut out = Vec::new();
        for k in 1..40 {
            for s in [1.0, -1.0] {
                out.push(a + d * (s * f64::from(k) * 17.0 * pixel));
            }
        }
        for p in drawn {
            for k in [2.0, -2.0, 4.0, -4.0] {
                out.push(p + d * (k * 17.0 * pixel));
            }
        }
        return out;
    }
    match now.entities.get(&id).map(|e| &e.shape) {
        Some(Shape::Line(a, b)) => {
            let (a, b) = (now.at(*a), now.at(*b));
            steps.iter().map(|t| a.lerp(b, *t)).collect()
        }
        Some(Shape::Circle { center, radius }) => (0..24)
            .map(|k| now.at(*center) + from_angle(0.45 + f64::from(k) * 0.2618) * *radius)
            .collect(),
        Some(Shape::Arc { center, start, end }) => {
            let c = now.at(*center);
            let (s, e) = (now.at(*start) - c, now.at(*end) - c);
            let sweep = angle_to(s, e).rem_euclid(std::f64::consts::TAU);
            steps
                .iter()
                .map(|t| c + from_angle(sweep * t).rotate(s))
                .collect()
        }
        Some(Shape::Point(p)) => vec![now.at(*p)],
        Some(Shape::Spline { control, .. }) => control.iter().map(|p| now.at(*p)).collect(),
        _ => Vec::new(),
    }
}

/// Where the text of the dimension `kind` can go: `at`; for one along an
/// axis, level with the middle of what it measures, further and further to
/// the side; else around `at`.
fn beside(now: &SketchArgs, same: &Same, kind: &Kind, at: DVec2, pixel: f64) -> Vec<DVec2> {
    let mut out = vec![at];
    if let (Kind::DistanceAlong { axis, .. }, Some(said)) = (kind, same.said(kind))
        && let [a, b] = said.points[..]
    {
        let (a, b) = (now.at(a), now.at(b));
        let (u, v) = (axis.unit(), axis.other().unit());
        let (lo, hi) = (a.dot(v).min(b.dot(v)), a.dot(v).max(b.dot(v)));
        // (Off the middle too, where an axis runs through it.)
        for part in [0.5, 0.3, 0.7] {
            let level = a.dot(u) + (b - a).dot(u) * part;
            for k in 1..24 {
                let off = f64::from(k) * 16.0 * pixel;
                for end in [lo, hi] {
                    out.push(u * level + v * (end + off));
                    out.push(u * level + v * (end - off));
                }
            }
        }
    }
    // (Between the two lines, further and further out.)
    if let (Kind::Angle(..), Some(said)) = (kind, same.said(kind))
        && let [a, b] = said.entities[..]
        && let Some(((a1, b1), (a2, b2))) = now.line(a).zip(now.line(b))
    {
        let (d1, d2) = ((b1 - a1).normalize_or_zero(), (b2 - a2).normalize_or_zero());
        let across = d1.perp_dot(d2);
        if across.abs() > 1e-9 {
            let meet = a1 + d1 * ((a2 - a1).perp_dot(d2) / across);
            for k in 2..24 {
                let far = f64::from(k) * 16.0 * pixel;
                for (s, t) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                    out.push(meet + (d1 * s + d2 * t).normalize_or_zero() * far);
                }
            }
        }
    }
    out.extend(around(at, pixel));
    // (A text far off, or beside the view: near what it is of.)
    if let Some(said) = same.said(kind) {
        for item in said.entities.iter().map(|e| Item::Entity(*e)) {
            if let Some(on) = places(now, item, pixel).first() {
                out.extend(around(*on, pixel));
            }
        }
    }
    out
}

/// The last point of the dimension `kind` along an axis, and how far apart
/// its two are along that.
fn short_of(now: &SketchArgs, same: &Same, kind: &Kind) -> Option<(DVec2, f64)> {
    let Kind::DistanceAlong { a, b, axis } = kind else {
        return None;
    };
    let at = |p: &Id| same.points.get(p).map(|p| now.at(*p));
    let (a, b) = (at(a)?, at(b)?);
    let level = a.midpoint(b).dot(axis.unit());
    let v = axis.other().unit();
    // (Beside the one further out, level with the middle.)
    Some((
        axis.unit() * level + v * b.dot(v),
        (a - b).dot(axis.unit()).abs(),
    ))
}

/// `at`, then places further and further around it.
fn around(at: DVec2, pixel: f64) -> Vec<DVec2> {
    let mut out = vec![at];
    for ring in 1..14 {
        for k in 0..12 {
            let turn = f64::from(k) * std::f64::consts::TAU / 12.0;
            out.push(at + from_angle(turn) * (f64::from(ring) * 18.0 * pixel));
        }
    }
    out
}

/// Whether the last figure of `after` that `now` has not was not drawn
/// through `at`, within `slack`.
fn free_differs(after: &SketchArgs, now: &SketchArgs, at: DVec2, slack: f64) -> bool {
    after
        .entities
        .keys()
        .filter(|id| !now.entities.contains_key(id))
        .map(|id| after.distance_to(*id, at))
        .fold(f64::INFINITY, f64::min)
        > slack
}

/// How much of what `snap` ties the point `point` of the goal to is not
/// tied so there.
fn wrong_snap(
    goal: &SketchArgs,
    now: &SketchArgs,
    same: &Same,
    point: Option<Id>,
    snap: &workpiece_ops_sketch::tools::Snap,
) -> usize {
    let Some(point) = point else { return 0 };
    let known = |now: Id, of: &BTreeMap<Id, Id>| of.iter().find(|(_, n)| **n == now).map(|p| *p.0);
    let tied = |other: Id, entity: bool| {
        goal.constraints.values().any(|c| {
            let (points, entities) = c.kind.operands();
            c.dimension.is_none()
                && points.contains(&point)
                && if entity {
                    entities.contains(&other)
                } else {
                    points.contains(&other)
                }
        })
    };
    let mut wrong = 0;
    match snap.to {
        Some(Item::Point(q)) => {
            let ok = same
                .points
                .iter()
                .find(|(_, n)| **n == q || stands(now, **n) == stands(now, q))
                .map(|(g, _)| *g)
                .is_some_and(|g| g == point || tied(g, false));
            wrong += usize::from(!ok);
        }
        Some(Item::Entity(e)) => {
            wrong += usize::from(!known(e, &same.entities).is_some_and(|g| tied(g, true)));
        }
        _ => {}
    }
    if let Some(e) = snap.also {
        wrong += usize::from(!known(e, &same.entities).is_some_and(|g| tied(g, true)));
    }
    for (q, _) in [snap.aligned, snap.aligned_too].into_iter().flatten() {
        wrong += usize::from(!known(q, &same.points).is_some_and(|g| tied(g, false)));
    }
    wrong
}

/// Whether `kind` ties two points of the drawing that are one point of the
/// goal.
fn closes(now: &SketchArgs, kind: &Kind, same: &Same) -> bool {
    let Kind::Coincident(a, b) = kind else {
        return false;
    };
    // (Not onto what cannot move, a corner of the model: that holds the
    // point where dimensions are to.)
    let there = |own: &Id, other: &Id| {
        if now.points[other].fixed || now.projected_points().contains_key(other) {
            !same.points.values().any(|n| n == own)
                && same
                    .points
                    .values()
                    .any(|n| stands(now, *n) == stands(now, *other))
        } else {
            same.points.values().any(|n| n == own)
        }
    };
    now.at(*a).distance(now.at(*b)) < 1e-6 && (there(a, b) || there(b, a))
}

fn tool_said(tool: Tool) -> &'static str {
    match tool {
        Tool::Line => "Draw lines",
        Tool::Rectangle => "Draw a rectangle",
        Tool::CenterRectangle => "Draw a rectangle from its center",
        Tool::Circle => "Draw a circle",
        Tool::Arc | Tool::CenterArc => "Draw an arc",
        Tool::Slot => "Draw a slot",
        Tool::Point => "Place a point",
        Tool::Spline => "Draw a spline",
        Tool::RotationAxis => "Draw the rotation axis",
        _ => "Draw",
    }
}

fn hold_said(kind: &Kind) -> &'static str {
    match kind {
        Kind::Coincident(..) | Kind::PointOn { .. } => "Coincident",
        Kind::Along {
            axis: SketchAxis::U,
            ..
        } => "Level",
        Kind::Along { .. } => "Upright",
        Kind::Parallel(..) => "Parallel",
        Kind::Perpendicular(..) => "Perpendicular",
        Kind::Collinear(..) => "On one line",
        Kind::Tangent { .. } => "Tangent",
        Kind::Equal(..) => "Equal",
        Kind::Midpoint { .. } => "Midpoint",
        Kind::Symmetric { .. } => "Symmetric",
        _ => "Constrain",
    }
}
