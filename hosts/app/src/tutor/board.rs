//! What is made on a sheet: a wire harness's diagram. Its components are
//! taken from the library and dragged to where they stand, its wires
//! dragged from port to port, the rest said in the panel at the side.

use anyhow::Context as _;
use eframe::egui;
use serde_json::{Value, json};
use workpiece_core::math::Point2;
use workpiece_part::AnyOperation;
use workpiece_ui::Message;

use super::fields::{Act, acts};
use super::player::{Made, Player, args_of, gap, now_of};
use crate::ui::marks::Mark;

/// The items of the list `key` of a harness.
fn list<'a>(args: &'a Value, key: &str) -> &'a [Value] {
    args["harness"][key].as_array().map_or(&[], Vec::as_slice)
}

/// `args` with the item `k` of the list `key` being `item`.
fn with(args: &Value, key: &str, k: usize, item: Value) -> Made {
    let mut args = args.clone();
    match args["harness"][key].as_array_mut() {
        Some(items) if k < items.len() => items[k] = item,
        Some(items) => items.push(item),
        None => args["harness"][key] = json!([item]),
    }
    Made {
        args,
        kept: json!({}),
    }
}

/// `item` called `id`: names nobody sees are the application's to give.
fn called(item: &Value, id: &Value) -> Value {
    let mut item = item.clone();
    item["id"] = id.clone();
    item
}

/// The pins of an end, in the order of the wire's conductors: said, or
/// all of them as they come.
fn pins(end: &Value, cores: usize) -> Vec<u64> {
    let said: Vec<u64> = end["pins"]
        .as_array()
        .map(|p| p.iter().filter_map(Value::as_u64).collect())
        .unwrap_or_default();
    if said.is_empty() {
        (0..cores as u64).collect()
    } else {
        said
    }
}

impl Player {
    /// Where what the sheet calls `name` is, on the sheet.
    pub fn on_sheet(&self, name: &str) -> Option<Point2> {
        let dialog = self.dialog()?;
        let named = &dialog.board()?.named;
        Some(named.iter().find(|(n, _)| n == name)?.1)
    }

    /// Where the point `at` of the sheet is on the window.
    pub fn sheet_on_window(&self, at: Point2) -> Option<egui::Pos2> {
        let place = self.stage.place(&Mark::Board)?;
        self.stage.app.board.on_window(place.rect, at)
    }

    /// Drags on the sheet from `from` to `to`.
    pub fn drag_on_sheet(&mut self, from: Point2, to: Point2) -> bool {
        self.stage.look();
        let (Some(a), Some(b)) = (self.sheet_on_window(from), self.sheet_on_window(to)) else {
            return false;
        };
        self.acts += 1;
        self.log(&format!("drag on the sheet {from:.1} to {to:.1}"));
        self.stage.drag(a, b, egui::PointerButton::Primary);
        self.stage.settle();
        self.stage.rest(0.15);
        true
    }

    /// Clicks the point `at` of the sheet.
    pub fn click_on_sheet(&mut self, at: Point2) -> bool {
        self.stage.look();
        let Some(at) = self.sheet_on_window(at) else {
            return false;
        };
        self.acts += 1;
        self.stage.click(at);
        self.stage.settle();
        self.stage.rest(0.1);
        true
    }

    /// Does what of the dialog makes the step so that `right`, at once or
    /// after one other thing (a list opened): whether there is such.
    pub fn have(&mut self, goal: &Made, right: &dyn Fn(&Value) -> bool) -> bool {
        let good = |a: &Act| a.made.as_ref().is_some_and(|m| right(&m.args));
        for _ in 0..3 {
            let all = acts(self.model(), goal);
            if let Some(act) = all.iter().find(|a| good(a)) {
                self.say(act.said.clone());
                if let Err(why) = self.work(act) {
                    self.log(&format!("{}: {why:#}", act.said));
                }
                if self.now().is_some_and(|n| right(&n.args)) {
                    return true;
                }
                continue;
            }
            let before = |a: &&Act| {
                let mut trial = self.model().rehearsal();
                trial.update(a.message.clone()).is_ok() && acts(&trial, goal).iter().any(good)
            };
            let Some(act) = all.iter().filter(|a| a.made.is_none()).find(before) else {
                return false;
            };
            self.say(act.said.clone());
            if let Err(why) = self.work(act) {
                self.log(&format!("{}: {why:#}", act.said));
            }
        }
        false
    }

    /// Makes the harness of `op`.
    pub fn wire_up(&mut self, op: &AnyOperation) -> anyhow::Result<()> {
        let goal = args_of(op);
        let before = self.misses.len();
        self.paper(&goal)?;
        for (k, connector) in goal["harness"]["rules"]["connectors"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            self.connector(k, connector)?;
        }
        for (k, component) in list(&goal, "components").iter().enumerate() {
            self.component(k, component, &goal)?;
        }
        for (k, wire) in list(&goal, "wires").iter().enumerate() {
            self.wire(k, wire, &goal)?;
        }
        for (k, kind) in list(&goal, "types").iter().enumerate() {
            // (Those no wire has.)
            if !list(&goal, "wires").iter().any(|w| w["kind"] == kind["id"]) {
                self.kind(kind)?;
                self.log(&format!("type {k} has no wire"));
            }
        }
        for (k, rule) in goal["harness"]["rules"]["pairs"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            self.rule(k, rule)?;
        }
        if self.misses.len() == before {
            self.log("the harness is as it is to be");
        }
        self.stage.rest(0.8);
        // From here on its names are those of the file: what comes after
        // it says components and wires by them.
        let part = self.model().focused_part().context("no part is open")?;
        let mut new = op.clone();
        let id = self.model().edited_step().map(|e| e.id().to_owned());
        new.set_id(id.unwrap_or_default());
        self.tell(Message::ReplaceOperation { part, op: new })
    }

    pub fn args(&self) -> Value {
        self.now().map(|n| n.args).unwrap_or_default()
    }

    /// Fills in the panel at the side until the step is `goal`, and says
    /// what of `what` a user could not.
    pub fn fill_or_miss(&mut self, goal: &Made, what: &str) {
        if self.args() != goal.args && !self.fill(&mut goal.clone()) {
            let mut said = Vec::new();
            super::differences("", &self.args(), &goal.args, &mut said);
            for d in said.into_iter().take(6) {
                self.miss(format!("{what}: {d}"));
            }
        }
    }

    fn paper(&mut self, goal: &Value) -> anyhow::Result<()> {
        let mut args = self.args();
        if gap(&args["paper"], &goal["paper"]) > 0 {
            args["paper"] = goal["paper"].clone();
            let is = goal["paper"].clone();
            let made = Made {
                args,
                kept: json!({}),
            };
            if !self.have(&made, &|a| a["paper"] == is) {
                self.miss(format!("the sheet cannot be {is}"));
            }
        }
        Ok(())
    }

    /// The component `k`, as in the file.
    fn component(&mut self, k: usize, is: &Value, goal: &Value) -> anyhow::Result<()> {
        let name = is["name"].as_str().unwrap_or_default().to_owned();
        let wanted = Made {
            args: goal.clone(),
            kept: json!({}),
        };
        let n = list(&self.args(), "components").len();
        let there = |a: &Value| {
            let all = list(a, "components");
            all.len() == n + 1 && gap(&all[n]["part"], &is["part"]) == 0
        };
        if !self.have(&wanted, &there) {
            self.miss(format!("the component {name} cannot be added"));
            return self.put(|a| {
                if let Some(all) = a["harness"]["components"].as_array_mut() {
                    all.push(is.clone());
                }
            });
        }
        // Dragged to its place.
        for _ in 0..3 {
            let args = self.args();
            let now = &list(&args, "components")[k];
            let off = |i: usize| {
                is["at"][i].as_f64().unwrap_or(0.0) - now["at"][i].as_f64().unwrap_or(0.0)
            };
            let by = Point2::new(off(0), -off(1));
            if by.length() < 1e-6 {
                break;
            }
            let called = now["name"].as_str().unwrap_or_default().to_owned();
            self.say(format!("{called}: dragged to its place"));
            let Some(from) = self.on_sheet(&called) else {
                break;
            };
            // (By a hair is no drag but a click: away first, then there.)
            let to = from + by;
            let near = match (self.sheet_on_window(from), self.sheet_on_window(to)) {
                (Some(a), Some(b)) => a.distance(b) < 12.0,
                _ => false,
            };
            let to = if near { to + Point2::X * 20.0 } else { to };
            if !self.drag_on_sheet(from, to) {
                break;
            }
        }
        let args = self.args();
        let id = &list(&args, "components")[k]["id"];
        self.fill_or_miss(&with(&args, "components", k, called(is, id)), &name);
        Ok(())
    }

    /// Changes the step without the hand.
    fn put(&mut self, change: impl FnOnce(&mut Value)) -> anyhow::Result<()> {
        let op = self.model().edited_step().context("no step is edited")?;
        let mut all = serde_json::to_value(&op)?;
        let args = all
            .as_object_mut()
            .and_then(|o| o.values_mut().next())
            .context("a step has a kind")?;
        change(&mut args["args"]);
        let part = self.model().focused_part().context("no part is open")?;
        self.tell(Message::ReplaceOperation {
            part,
            op: serde_json::from_value(all)?,
        })
    }

    /// The place among the types of the step of the one that is as
    /// `kind`, whatever it is called by.
    fn has_kind(&self, kind: &Value) -> Option<usize> {
        list(&self.args(), "types")
            .iter()
            .position(|t| gap(&called(t, &kind["id"]), kind) == 0)
    }

    /// A type of wire, as in the file.
    fn kind(&mut self, is: &Value) -> anyhow::Result<()> {
        if self.has_kind(is).is_some() {
            return Ok(());
        }
        let args = self.args();
        let k = list(&args, "types").len();
        let more = |a: &Value| list(a, "types").len() == k + 1;
        let goal = with(&args, "types", k, is.clone());
        let name = is["name"].as_str().unwrap_or_default().to_owned();
        if !self.have(&goal, &more) {
            self.miss(format!("the type of wire {name} cannot be made"));
            return Ok(());
        }
        let args = self.args();
        let id = &list(&args, "types")[k]["id"];
        self.fill_or_miss(&with(&args, "types", k, called(is, id)), &name);
        Ok(())
    }

    /// The wire `k`, as in the file.
    fn wire(&mut self, k: usize, is: &Value, goal: &Value) -> anyhow::Result<()> {
        let label = is["label"].as_str().unwrap_or_default().to_owned();
        let kind = list(goal, "types").iter().find(|t| t["id"] == is["kind"]);
        let kind = kind.cloned().unwrap_or_default();
        // The port of each end, as the sheet calls it.
        let port = |which: usize| {
            let end = &is["ends"][which];
            let c = list(goal, "components")
                .iter()
                .find(|c| c["id"] == end["component"])?;
            Some((
                c["name"].as_str()?.to_owned(),
                format!("{} › {}", c["name"].as_str()?, end["port"].as_str()?),
            ))
        };
        let (Some((a, from)), Some((b, to))) = (port(0), port(1)) else {
            self.miss(format!("the wire {label} goes nowhere"));
            return Ok(());
        };
        // Drawn as it is, it may get a type of its own that is the one it
        // is to have; else that is made first.
        let drawn = |player: &Self| {
            let mut trial = player.model().rehearsal();
            let board = player.dialog()?;
            let board = board.board()?;
            let place = |n: &str| Some(board.named.iter().find(|(m, _)| m == n)?.1);
            let view = workpiece_core::handles::CanvasView {
                pixel: 0.3,
                right: Point2::X,
                up: Point2::Y,
                middle: Point2::ZERO,
            };
            for (event, at) in [
                (
                    workpiece_core::handles::CanvasEventKind::Press,
                    place(&from)?,
                ),
                (workpiece_core::handles::CanvasEventKind::Drag, place(&to)?),
                (
                    workpiece_core::handles::CanvasEventKind::Release,
                    place(&to)?,
                ),
            ] {
                let event = workpiece_core::handles::CanvasEvent {
                    kind: event,
                    at,
                    add: false,
                    free: false,
                    view,
                };
                trial.update(Message::Board(event)).ok()?;
            }
            now_of(&trial).map(|n| n.args)
        };
        if self.has_kind(&kind).is_none()
            && !drawn(self).is_some_and(|a| {
                list(&a, "types")
                    .iter()
                    .any(|t| gap(&called(t, &kind["id"]), &kind) == 0)
            })
        {
            self.kind(&kind)?;
        }
        self.say(format!("Wire: {from} to {to}"));
        let (Some(p), Some(q)) = (self.on_sheet(&from), self.on_sheet(&to)) else {
            self.miss(format!("{from} or {to} is not on the sheet"));
            return Ok(());
        };
        self.drag_on_sheet(p, q);
        let args = self.args();
        if list(&args, "wires").len() != k + 1 {
            let why = self.dialog().and_then(|d| d.board()?.problem.clone());
            self.miss(format!(
                "the wire {label} from {from} to {to} cannot be drawn: {}",
                why.unwrap_or_default()
            ));
            return self.put(|a| {
                if let Some(all) = a["harness"]["wires"].as_array_mut() {
                    all.push(is.clone());
                }
            });
        }
        // Its label and its type.
        let cores = kind["conductors"].as_array().map_or(0, Vec::len);
        let now = list(&args, "wires")[k].clone();
        let mut wanted = now.clone();
        wanted["label"] = is["label"].clone();
        if let Some(j) = self.has_kind(&kind) {
            wanted["kind"] = list(&args, "types")[j]["id"].clone();
        } else {
            self.miss(format!("the wire {label} has not the type it is to have"));
        }
        self.fill_or_miss(&with(&args, "wires", k, wanted), &label);
        // Its conductors, each to its pin: dragged there by its handle.
        for _ in 0..2 * cores + 2 {
            let args = self.args();
            let now = &list(&args, "wires")[k];
            let off = (0..2).find_map(|which| {
                let is = pins(&is["ends"][which], cores);
                let has = pins(&now["ends"][which], cores);
                let core = (0..cores).find(|c| is.get(*c) != has.get(*c))?;
                Some((which, core, *is.get(core)?))
            });
            let Some((which, core, pin)) = off else {
                return Ok(());
            };
            let (port, component) = if which == 0 { (&from, &a) } else { (&to, &b) };
            let of = list(&args, "components")
                .iter()
                .find(|c| c["name"].as_str() == Some(component))
                .and_then(|c| {
                    let ports = c["ports"].as_array()?;
                    let end = ports
                        .iter()
                        .find(|p| p["name"] == is["ends"][which]["port"])?;
                    end["pins"][pin as usize]["name"]
                        .as_str()
                        .map(str::to_owned)
                })
                .unwrap_or_default();
            self.say(format!("Conductor {} to {of}", core + 1));
            let knob = format!("{label} › {} › {}", core + 1, ["start", "end"][which]);
            let (Some(p), Some(q)) = (
                self.on_sheet(&knob),
                self.on_sheet(&format!("{port} › {of}")),
            ) else {
                break;
            };
            let before = now.clone();
            self.drag_on_sheet(p, q);
            if list(&self.args(), "wires")[k] == before {
                break;
            }
        }
        self.miss(format!(
            "the conductors of {label} are not at the pins they are to be"
        ));
        Ok(())
    }

    /// The rule `k`, as in the file.
    fn rule(&mut self, k: usize, is: &Value) -> anyhow::Result<()> {
        let count = |a: &Value| {
            a["harness"]["rules"]["pairs"]
                .as_array()
                .map_or(0, Vec::len)
        };
        let said = format!("the rule {} – {}", is["names"][0], is["names"][1]);
        // Two pins (or ports) of these names, or any two: the names can be
        // typed.
        let args = self.args();
        let ends = |name: &Value| -> Vec<String> {
            let mut out = Vec::new();
            for c in list(&args, "components") {
                for p in c["ports"].as_array().into_iter().flatten() {
                    let port = format!(
                        "{} › {}",
                        c["name"].as_str().unwrap_or_default(),
                        p["name"].as_str().unwrap_or_default()
                    );
                    if is["of"] == json!("Pins") {
                        for pin in p["pins"].as_array().into_iter().flatten() {
                            if pin["name"] == *name {
                                out.push(format!("{port} › {}", name.as_str().unwrap_or_default()));
                            }
                        }
                    } else {
                        let words = p["connector"].as_str().unwrap_or_default();
                        if words.starts_with(name.as_str().unwrap_or("?")) {
                            out.push(port);
                        }
                    }
                }
            }
            out
        };
        let (first, second) = (ends(&is["names"][0]), ends(&is["names"][1]));
        let all = acts(
            self.model(),
            &Made {
                args: args.clone(),
                kept: json!({}),
            },
        );
        let tool = all.into_iter().find(|a| a.said == "Rule");
        // (Where there is but one of these names: any other beside it, whose
        // name is typed over then.)
        let mut any = Vec::new();
        if is["of"] != json!("Pins") {
            for c in list(&args, "components") {
                for p in c["ports"].as_array().into_iter().flatten() {
                    let has = |key: &str| p[key].as_str().is_some_and(|s| !s.trim().is_empty());
                    if has("connector") && has("name") {
                        any.push(format!(
                            "{} › {}",
                            c["name"].as_str().unwrap_or_default(),
                            p["name"].as_str().unwrap_or_default()
                        ));
                    }
                }
            }
        }
        let one = first.first().or(any.first());
        let other = second.iter().chain(&any).find(|b| one != Some(b));
        if let (Some(tool), Some(a), Some(b)) = (tool, one, other) {
            self.say(format!("Rule: {a} goes with {b}"));
            self.work(&tool)?;
            for end in [a, b] {
                if let Some(at) = self.on_sheet(end) {
                    self.click_on_sheet(at);
                }
            }
        }
        let args = self.args();
        if count(&args) != k + 1 {
            self.miss(format!("{said} cannot be made"));
            return Ok(());
        }
        let mut goal = args.clone();
        goal["harness"]["rules"]["pairs"][k] = is.clone();
        self.fill_or_miss(
            &Made {
                args: goal,
                kept: json!({}),
            },
            &said,
        );
        Ok(())
    }

    /// The connector `k` of one's own, as in the file.
    fn connector(&mut self, k: usize, is: &Value) -> anyhow::Result<()> {
        let said = format!("the connector {}", is["name"]);
        let count = |a: &Value| {
            a["harness"]["rules"]["connectors"]
                .as_array()
                .map_or(0, Vec::len)
        };
        let args = self.args();
        let goal = Made {
            args,
            kept: json!({}),
        };
        if !self.have(&goal, &|a| count(a) == k + 1) {
            self.miss(format!("{said} cannot be made"));
            return Ok(());
        }
        let mut goal = self.args();
        goal["harness"]["rules"]["connectors"][k] = is.clone();
        self.fill_or_miss(
            &Made {
                args: goal,
                kept: json!({}),
            },
            &said,
        );
        Ok(())
    }
}
