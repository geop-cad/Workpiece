//! Picking in the view: where on it a click takes what is meant, and how
//! the view has to be turned for that.

use anyhow::Context as _;
use eframe::egui;
use glam::DVec3;
use workpiece_core::{Source, Widget};
use workpiece_rasterize::Pick;
use workpiece_ui::{CameraMove, Message, Model};

use super::player::{Made, Player, after, now_of};
use crate::ui::marks::Mark;

/// How the view is turned before a pick: by so many points of a drag, and
/// how much nearer it is.
#[derive(Debug, Clone, Copy)]
struct Turn {
    drag: [f32; 2],
    nearer: f32,
}

/// The turns tried, the least first.
fn turns() -> Vec<Turn> {
    let mut out = Vec::new();
    for nearer in [0.0, 240.0, 600.0] {
        for drag in [
            [0.0, 0.0],
            [120.0, 0.0],
            [-120.0, 0.0],
            [0.0, 120.0],
            [0.0, -120.0],
            [260.0, 0.0],
            [-260.0, 0.0],
            [0.0, -260.0],
            [0.0, 260.0],
            [200.0, 120.0],
            [-200.0, 120.0],
            [200.0, -200.0],
            [-200.0, -200.0],
            [420.0, 0.0],
            [-420.0, 60.0],
            [420.0, -220.0],
            [300.0, -320.0],
            [-300.0, -320.0],
            [0.0, -520.0],
            [0.0, 520.0],
            [640.0, 0.0],
            [-640.0, 0.0],
            [240.0, -520.0],
            [-240.0, -520.0],
            [640.0, -300.0],
            [-640.0, -300.0],
        ] {
            out.push(Turn { drag, nearer });
        }
    }
    out
}

/// A click in the view, and how many times the right button goes on to
/// what is behind first.
struct Shot {
    at: [f32; 2],
    behind: usize,
}

impl Player {
    /// Where the view is on the window.
    pub fn view_rect(&self) -> egui::Rect {
        self.stage
            .place(&Mark::View)
            .map_or(egui::Rect::NOTHING, |p| p.shows())
    }

    /// `at` of the view, on the window; none where something lies over it.
    pub fn on_window(&self, at: [f32; 2]) -> Option<egui::Pos2> {
        let view = self.view_rect();
        let p = view.min + egui::vec2(at[0], at[1]);
        let free = view.shrink(4.0).contains(p)
            && !self.stage.marks().iter().any(|(mark, place)| {
                matches!(
                    mark,
                    Mark::Field(..) | Mark::Finish | Mark::Cube(_) | Mark::Over(_)
                ) && place.shows().expand(14.0).contains(p)
            })
            && !self.covered(p);
        free.then_some(p)
    }

    /// Whether the dialog lies over `p`: anywhere in the box its fields
    /// span.
    fn covered(&self, p: egui::Pos2) -> bool {
        let mut over = egui::Rect::NOTHING;
        for (mark, place) in self.stage.marks() {
            if matches!(
                mark,
                Mark::Field(
                    crate::ui::marks::Pane::Dialog | crate::ui::marks::Pane::Inspector,
                    ..
                ) | Mark::Finish
            ) && self.view_rect().contains_rect(place.shows())
            {
                over |= place.shows();
            }
        }
        over.is_positive() && over.expand2(egui::vec2(20.0, 44.0)).contains(p)
    }

    /// The click that brings the edited step to what `right` takes, if one
    /// at one of `places` does, as `model` shows them.
    fn shot(
        &self,
        model: &mut Model,
        places: &[DVec3],
        right: &dyn Fn(&Made) -> bool,
        asked: Asked<'_>,
    ) -> Option<Shot> {
        let now = now_of(model)?;
        let mut second = None;
        for place in places {
            let Some(at) = model.on_view(*place) else {
                continue;
            };
            if self.on_window(at).is_none() {
                continue;
            }
            for (behind, offer) in model
                .would_click_on(at, false, false, asked)
                .into_iter()
                .enumerate()
            {
                let made = offer.message.and_then(|m| after(&m, &now));
                if made.is_some_and(|m| right(&m)) {
                    // (Of things equally near, the one the pointer came
                    // along is taken: this one from all sides?)
                    let plain = behind == 0
                        && [[9.0, 0.0], [-9.0, 0.0], [0.0, 9.0], [0.0, -9.0]]
                            .iter()
                            .all(|by| {
                                model.would_click_on(
                                    [at[0] + by[0], at[1] + by[1]],
                                    false,
                                    false,
                                    &|_| false,
                                );
                                let first = model
                                    .would_click_on(at, false, false, asked)
                                    .into_iter()
                                    .next();
                                first
                                    .and_then(|o| after(&o.message?, &now))
                                    .is_some_and(|m| right(&m))
                            });
                    if plain {
                        return Some(Shot { at, behind });
                    }
                    // (Seen is better than behind: looked for further.)
                    if behind < 6 && second.is_none() {
                        second = Some(Shot { at, behind });
                    }
                    break;
                }
            }
        }
        second
    }

    /// Picks `source` in the view, so that the step is `made`.
    pub fn pick(&mut self, source: &Source, made: &Made) -> anyhow::Result<()> {
        let places = self.places(source);
        anyhow::ensure!(
            !places.is_empty(),
            "{} does not show in the view",
            source.name()
        );
        self.log(&format!(
            "  on it {:.1?} … {:.1?} … {:.1?}",
            places.first(),
            places.get(places.len() / 2),
            places.last()
        ));
        self.pick_at(&places, made, Some(source))
    }

    /// Places on `source` as it is drawn.
    pub fn places(&self, source: &Source) -> Vec<DVec3> {
        let (instance, own) = apart(source);
        let pick = Pick::Entity {
            instance,
            source: own,
        };
        self.model().places_on(&pick, 60)
    }

    /// Clicks at one of `places` so that the step is `made`.
    pub fn pick_at(
        &mut self,
        places: &[DVec3],
        made: &Made,
        source: Option<&Source>,
    ) -> anyhow::Result<()> {
        // (Not where the part is once it is mated there.)
        // (Where on a face it was clicked is where a hole goes, till its
        // place is typed.)
        let clicked = |m: &Made| {
            let mut m = m.args.clone();
            if made.args.get("face").is_some_and(|f| !f.is_null())
                && let (Some(at), Some(is)) = (made.args.get("at"), m.get_mut("at"))
            {
                *is = at.clone();
            }
            m
        };
        let right = |m: &Made| super::player::gap(&clicked(m), &made.args) == 0;
        // (That very thing first, which is soon found; else whatever comes
        // to the same.)
        let first = source.map(apart).is_some_and(|(at, own)| {
            let asked = |c: &workpiece_ui::Candidate| {
                matches!(c, workpiece_ui::Candidate::Reference { instance, source }
                    if *instance == at && *source == own)
            };
            self.pick_asked(places, &right, &asked).is_ok()
        });
        if first {
            return Ok(());
        }
        self.pick_so(places, &right).with_context(|| {
            source.map_or_else(
                || "nothing to click takes it".to_owned(),
                |s| format!("no click in the view takes {}", s.name()),
            )
        })
    }

    /// Clicks at one of `places` so that the step is as `right` says,
    /// turning the view where it does not show.
    pub fn pick_so(
        &mut self,
        places: &[DVec3],
        right: &dyn Fn(&Made) -> bool,
    ) -> anyhow::Result<()> {
        self.pick_asked(places, right, &|_| true)
    }

    /// The same, by the candidates `asked` takes only.
    /// Takes the assembly apart, a part a click, so that its instructions
    /// have their steps in `order`: the last comes off first.
    pub fn take_apart(&mut self, order: &[String]) {
        let of = |id: &str, name: &str| {
            name == id
                || name
                    .strip_prefix(id)
                    .is_some_and(|rest| rest.starts_with('/'))
        };
        self.say("The order: take it apart, last step first");
        if !self.press_icon("take-apart") {
            self.miss("the assembly is not to be taken apart");
            return;
        }
        let mut left = order.len();
        while left > 0 {
            let id = order[left - 1].clone();
            let off = self.model().taken_off();
            if off.iter().any(|name| of(&id, name)) {
                left -= 1;
                continue;
            }
            self.say(format!("Take off {}", super::spoken(&id)));
            let model = self.model();
            let names: Vec<String> = model
                .viewport
                .shown
                .before
                .instances
                .keys()
                .filter(|name| of(&id, name))
                .cloned()
                .collect();
            let places: Vec<DVec3> = names
                .iter()
                .take(12)
                .filter_map(|name| model.a_place_on(name))
                .flat_map(|source| self.places(&source))
                .chain(model.places_on_cable(&id))
                .collect();
            if places.is_empty() {
                self.miss(format!("{id} is nowhere to be clicked"));
                break;
            }
            let wanted = &order[left - 1..];
            let right = |m: &Made| {
                m.args["order"].as_array().is_some_and(|is| {
                    is.len() == order.len()
                        && is[left - 1..].iter().zip(wanted).all(|(a, b)| a == b)
                })
            };
            let asked = |c: &workpiece_ui::Candidate| match c {
                workpiece_ui::Candidate::Reference { instance, source } => {
                    let name = instance.first().or(source.instance().map(|_| &id));
                    name.is_some_and(|name| of(&id, name))
                }
                workpiece_ui::Candidate::Cable { instance, name } => {
                    instance.is_empty() && *name == id
                }
                _ => false,
            };
            if let Err(why) = self.pick_asked(&places, &right, &asked) {
                self.miss(format!("{id} cannot be taken off by a click: {why:#}"));
                break;
            }
            if !self.model().taken_off().iter().any(|name| of(&id, name)) {
                self.miss(format!("{id} was clicked, and did not come off"));
                break;
            }
        }
        self.press_icon("play");
    }

    /// Which step of assembly instructions the dialog says it shows.
    fn shown_step(&self) -> Option<String> {
        use workpiece_core::widgets::Widget;
        let dialog = self.dialog()?;
        let mut stack = vec![dialog.fields()];
        while let Some(widget) = stack.pop() {
            match widget {
                Widget::Label(l) if l.label == "Step" => return Some(l.text.clone()),
                other => stack.extend(other.children()),
            }
        }
        None
    }

    /// Writes what `goal` says of the steps of assembly instructions: steps
    /// on to each, and types it there.
    pub fn say_notes(&mut self, goal: &Made) {
        let notes = |made: &Made| made.args["notes"].as_array().cloned().unwrap_or_default();
        let wanted = notes(goal);
        if wanted.is_empty() {
            return;
        }
        // (Standing still, not played.)
        self.press_icon("pause");
        let mut left = wanted.len();
        // (All the steps, once round: more than any assembly has.)
        for _ in 0..1000 {
            // What a text typed now would be said of: the step shown.
            let act = super::fields::acts(self.model(), goal)
                .into_iter()
                .find(|act| {
                    let made = act.made.as_ref().map(notes).unwrap_or_default();
                    matches!(act.how, super::fields::How::Write(_))
                        && made.iter().all(|note| wanted.contains(note))
                });
            if let Some(act) = act {
                self.say(act.said.clone());
                if let Err(why) = self.work(&act) {
                    self.miss(format!("{}: {why:#}", act.said));
                    return;
                }
                self.stage.settle();
                left -= 1;
            }
            if left == 0 {
                return;
            }
            let was = self.shown_step();
            self.press_icon("step-on");
            if self.shown_step() == was {
                break;
            }
        }
        self.miss(format!("{left} notes are of no step shown"));
    }

    /// Clicks the button of the dialog with this icon.
    fn press_icon(&mut self, icon: &str) -> bool {
        let Some(dialog) = self.dialog() else {
            return false;
        };
        let mut stack = vec![(Vec::new(), dialog.fields())];
        while let Some((path, widget)) = stack.pop() {
            if matches!(widget, workpiece_core::widgets::Widget::ToolButton(b) if b.icon == icon) {
                let clicked = self.click(&Mark::Field(
                    crate::ui::marks::Pane::Dialog,
                    path,
                    crate::ui::marks::Bit::Whole,
                ));
                self.stage.settle();
                return clicked;
            }
            for (k, child) in widget.children().iter().enumerate() {
                let mut path: Vec<usize> = path.clone();
                path.push(k);
                stack.push((path, child));
            }
        }
        false
    }

    pub fn pick_asked(
        &mut self,
        places: &[DVec3],
        right: &dyn Fn(&Made) -> bool,
        asked: Asked<'_>,
    ) -> anyhow::Result<()> {
        if self.pick_turned(places, right, asked).is_ok() {
            return Ok(());
        }
        self.pick_close(places, right, asked)
    }

    /// The same, of what is small, beside the view or under the dialog:
    /// the view turned first and then brought near it.
    fn pick_close(
        &mut self,
        places: &[DVec3],
        right: &dyn Fn(&Made) -> bool,
        asked: Asked<'_>,
    ) -> anyhow::Result<()> {
        let still = Turn {
            drag: [0.0, 0.0],
            nearer: 0.0,
        };
        self.home();
        let from = web_time::Instant::now();
        let mut behind = Vec::new();
        for turn in turns().into_iter().filter(|t| t.nearer == 0.0) {
            if from.elapsed().as_secs() > 40 {
                break;
            }
            let mut trial = self.model().rehearsal();
            turned(&mut trial, turn, places)?;
            brought_near(&mut trial, places)?;
            match self.shot(&mut trial, places, right, asked) {
                Some(shot) if shot.behind == 0 => {
                    self.turn(turn, places);
                    self.frame(places);
                    match self.shoot(still, places, right, asked) {
                        Ok(()) => return Ok(()),
                        Err(why) => self.log(&format!("missed close by: {why:#}")),
                    }
                    self.home();
                }
                Some(_) => behind.push(turn),
                None => {}
            }
        }
        for turn in behind.into_iter().take(4) {
            self.turn(turn, places);
            self.frame(places);
            match self.shoot(still, places, right, asked) {
                Ok(()) => return Ok(()),
                Err(why) => self.log(&format!("missed close by, behind: {why:#}")),
            }
            self.home();
        }
        let mut near = self.model().rehearsal();
        brought_near(&mut near, places)?;
        self.log(&self.why_not(near, places));
        anyhow::bail!("it is not seen from anywhere")
    }

    fn pick_turned(
        &mut self,
        places: &[DVec3],
        right: &dyn Fn(&Made) -> bool,
        asked: Asked<'_>,
    ) -> anyhow::Result<()> {
        // (From where the view is first, if it shows; else from its
        // beginning, which is known.)
        let mut trial = self.model().rehearsal();
        if self
            .shot(&mut trial, places, right, asked)
            .is_none_or(|s| s.behind > 0)
        {
            self.home();
        }
        let mut behind = Vec::new();
        let from = web_time::Instant::now();
        for turn in turns() {
            // (Behind something, with the click repeated, is good enough
            // once every side was looked from; and nobody looks for ever.)
            if turn.nearer > 0.0 && !behind.is_empty() || from.elapsed().as_secs() > 40 {
                break;
            }
            let mut trial = self.model().rehearsal();
            turned(&mut trial, turn, places)?;
            let Some(shot) = self.shot(&mut trial, places, right, asked) else {
                continue;
            };
            // One that is seen, if any turn shows it; else the first
            // that is behind something.
            if shot.behind > 0 {
                behind.push(turn);
                continue;
            }
            // (A small thing can be missed: turned by hand the view is not
            // to the pixel as it was meant.)
            match self.shoot(turn, places, right, asked) {
                Err(why) if turn.drag != [0.0, 0.0] || turn.nearer > 0.0 => {
                    self.log(&format!("missed: {why:#}"));
                    self.home();
                }
                done => return done,
            }
        }
        if behind.is_empty() {
            self.log(&self.why_not(self.model().rehearsal(), places));
            anyhow::bail!("it is not seen from anywhere");
        }
        let mut missed = Ok(());
        for turn in behind.into_iter().take(6) {
            missed = self.shoot(turn, places, right, asked);
            if missed.is_ok() {
                break;
            }
            self.home();
        }
        missed
    }

    /// What clicks at `places` would come to as the view is.
    fn why_not(&self, mut trial: Model, places: &[DVec3]) -> String {
        let mut said = vec![format!("  of {} places", places.len())];
        for place in places.iter().step_by((places.len() / 4).max(1)) {
            let Some(at) = trial.on_view(*place) else {
                continue;
            };
            let seen = self.on_window(at).is_some();
            let now = now_of(&trial);
            for offer in trial.would_click(at, false, false).into_iter().take(9) {
                let made = offer
                    .message
                    .as_ref()
                    .zip(now.as_ref())
                    .and_then(|(m, now)| after(m, now))
                    .map(|m| {
                        match m.args["hold"]["mates"]
                            .as_array()
                            .and_then(|all| all.last())
                        {
                            // (Of what is mated, the mate that is being made.)
                            Some(mate) => mate.to_string(),
                            None => m.args.to_string().chars().take(20).collect(),
                        }
                    });
                said.push(format!(
                    "  {place:.1} seen {seen}: {:?} -> {made:?}",
                    offer.candidate
                ));
            }
        }
        said.join("\n")
    }

    /// Has the view as it is first.
    pub fn home(&mut self) {
        if self.stage.place(&Mark::Home).is_some() {
            self.click(&Mark::Home);
            self.stage.settle();
            // (A sketch is drawn on square to it.)
            if self.stage.place(&Mark::Square).is_some() {
                self.click(&Mark::Square);
                self.stage.settle();
            }
        }
    }

    /// Turns the view as `turn` says and clicks.
    fn shoot(
        &mut self,
        turn: Turn,
        places: &[DVec3],
        right: &dyn Fn(&Made) -> bool,
        asked: Asked<'_>,
    ) -> anyhow::Result<()> {
        self.turn(turn, places);
        let mut trial = self.model().rehearsal();
        let shot = self
            .shot(&mut trial, places, right, asked)
            .context("it does not show once the view is turned")?;
        let at = self.on_window(shot.at).context("it is beside the view")?;
        self.stage.move_to(at);
        self.stage.rest(0.15);
        // (Of things equally near, the one the pointer came along stays
        // first: which it is shows once it is there.)
        let now = self.now().context("no step is edited")?;
        let mut trial = self.model().rehearsal();
        let first = trial.viewport.candidate;
        let offers = trial.offers_of(asked);
        let n = offers.len().max(1);
        let behind = offers
            .into_iter()
            .position(|o| {
                o.message
                    .and_then(|m| after(&m, &now))
                    .is_some_and(|m| right(&m))
            })
            .map_or(shot.behind, |k| (k + n - first % n) % n);
        for _ in 0..behind {
            self.acts += 1;
            self.stage.press(egui::PointerButton::Secondary);
            self.stage.rest(0.15);
        }
        self.acts += 1;
        self.stage.press(egui::PointerButton::Primary);
        self.stage.settle();
        let made = self.now().context("no step is edited")?;
        if !right(&made) {
            let model = self.model();
            let found = |all: &[workpiece_ui::Candidate]| {
                all.iter()
                    .take(3)
                    .map(|c| format!("{:?}", c))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            self.log(&format!(
                "at {at:?} the view has {}; the {} of them (first {first} of {n}, planned {}, now {}): {}",
                found(&model.viewport.candidates),
                behind,
                shot.behind,
                model.viewport.candidate,
                made.args
            ));
            anyhow::bail!("the click took something else");
        }
        Ok(())
    }

    /// Clicks the areas of the sketch that `goal` has, one after another;
    /// `goal` with them as they are said then.
    pub fn areas(&mut self, goal: &Made) -> Made {
        let mut goal = goal.clone();
        let said = |m: &Made| m.args.get("areas").and_then(|a| a.as_array()).map(Vec::len);
        let Some(wanted) = goal.args.get("areas").and_then(|a| a.as_array()).cloned() else {
            return goal;
        };
        if wanted.is_empty() || self.now().is_none_or(|n| said(&n).is_none_or(|n| n > 0)) {
            return goal;
        }
        self.say("Click the areas");
        for (k, area) in wanted.iter().enumerate() {
            if let Some(field) = self.model().picking().cloned() {
                self.click(&Mark::Field(
                    crate::ui::marks::Pane::Dialog,
                    field,
                    crate::ui::marks::Bit::Whole,
                ));
                self.stage.settle();
            }
            let Some(at) = area["inside"]
                .as_array()
                .and_then(|p| Some(glam::DVec2::new(p.first()?.as_f64()?, p.get(1)?.as_f64()?)))
            else {
                continue;
            };
            let Some(place) = self.model().canvas_place(at) else {
                self.log("the areas are not to be clicked now");
                return goal;
            };
            if !self.area(place, k) {
                self.home();
                self.frame(&[place]);
                self.area(place, k);
            }
        }
        if let Some(now) = self.now()
            && said(&now) == Some(wanted.len())
        {
            goal.args["areas"] = now.args["areas"].clone();
        }
        goal
    }

    /// Clicks the area at `place`, `before` being chosen.
    fn area(&mut self, place: DVec3, before: usize) -> bool {
        let count = |m: &Made| m.args.get("areas").and_then(|a| a.as_array()).map(Vec::len);
        let (Some(at), Some(now)) = (self.model().on_view(place), self.now()) else {
            return false;
        };
        let Some(spot) = self.on_window(at) else {
            return false;
        };
        for add in [false, true] {
            let mut trial = self.model().rehearsal();
            let does = trial
                .would_click(at, add, false)
                .into_iter()
                .next()
                .and_then(|o| after(&o.message?, &now))
                .is_some_and(|m| count(&m) == Some(before + 1));
            if !does {
                continue;
            }
            self.acts += 1;
            self.stage.move_to(spot);
            if add {
                self.stage.hold(egui::Modifiers::COMMAND);
            }
            self.stage.press(egui::PointerButton::Primary);
            self.stage.hold(egui::Modifiers::NONE);
            self.stage.settle();
            return self.now().is_some_and(|m| count(&m) == Some(before + 1));
        }
        self.log("a click does not add the area");
        false
    }

    /// Turns the view with the right button, and goes nearer with the
    /// wheel.
    fn turn(&mut self, turn: Turn, places: &[DVec3]) {
        let view = self.view_rect();
        if turn.nearer != 0.0 {
            let at = middle(self.model(), places)
                .and_then(|at| self.on_window(at))
                .unwrap_or(view.center());
            self.stage.move_to(at);
            self.stage.wheel(turn.nearer / 2.0);
        }
        if turn.drag != [0.0, 0.0] {
            let by = egui::vec2(turn.drag[0], turn.drag[1]);
            // (On the ground beside the model, near the middle: there a
            // drag does not roll the view.)
            let from = view.center() - by / 2.0;
            self.stage
                .drag(from, from + by, egui::PointerButton::Secondary);
        }
        self.stage.settle();
    }

    /// Goes further away or nearer, and to the side, until all of `points`
    /// show, `within` of the view.
    pub fn frame(&mut self, points: &[DVec3]) {
        self.frame_within(points, 15.0);
    }

    /// As [`frame`](Self::frame), with at least `about` millimetres around
    /// their middle.
    pub fn frame_within(&mut self, points: &[DVec3], about: f64) {
        // (Something small with what is about it.)
        let lo = points.iter().copied().fold(DVec3::INFINITY, DVec3::min);
        let hi = points.iter().copied().fold(DVec3::NEG_INFINITY, DVec3::max);
        let mut wide = points.to_vec();
        if !points.is_empty() && (hi - lo).length() < 2.0 * about {
            let middle = (lo + hi) / 2.0;
            for by in [DVec3::X, DVec3::Y, DVec3::Z] {
                wide.extend([middle + by * about, middle - by * about]);
            }
        }
        let points = &wide[..];
        for _ in 0..20 {
            let view = self.view_rect();
            let model = self.model();
            let [w, h] = model.viewport.size;
            let camera = &model.viewport.camera;
            let clip = camera.view_proj(w / h.max(1.0));
            let mut lo = glam::Vec2::splat(f32::INFINITY);
            let mut hi = glam::Vec2::splat(f32::NEG_INFINITY);
            for p in points {
                let c = clip * p.as_vec3().extend(1.0);
                let at = glam::vec2((c.x / c.w + 1.0) / 2.0 * w, (1.0 - c.y / c.w) / 2.0 * h);
                (lo, hi) = (lo.min(at), hi.max(at));
            }
            let span = (hi - lo).max(glam::Vec2::splat(1.0));
            let fits = (w * 0.6 / span.x).min(h * 0.62 / span.y);
            let off = glam::vec2(w * 0.44, h * 0.44) - (lo + hi) / 2.0;
            if (0.8..1.6).contains(&fits) && off.length() < w * 0.08 {
                return;
            }
            // (Far off, from too near: seen whole again first.)
            if off.length() > 3.0 * w {
                self.stage.settle();
                self.home();
                continue;
            }
            // First to the middle, then near.
            if off.length() >= w * 0.08 {
                let by = egui::vec2(
                    off.x.clamp(-w * 0.4, w * 0.4),
                    off.y.clamp(-h * 0.4, h * 0.4),
                );
                let from = view.center() - by / 2.0;
                self.stage.hold(egui::Modifiers::SHIFT);
                self.stage
                    .drag(from, from + by, egui::PointerButton::Secondary);
                self.stage.hold(egui::Modifiers::NONE);
            } else {
                // (With the pointer on it: it stays there.)
                let at = (lo + hi) / 2.0;
                self.stage
                    .move_to(view.min + egui::vec2(at.x.clamp(0.0, w), at.y.clamp(0.0, h)));
                // (What one click of the wheel does is found out.)
                let size = |player: &Self| {
                    let camera = &player.model().viewport.camera;
                    f64::from(camera.pixel_size(points[0].as_vec3(), h))
                };
                let notch = if fits > 1.0 { 50.0 } else { -50.0 };
                let before = size(self);
                self.stage.wheel(notch);
                let one = libm::log(before / size(self)).abs();
                if one > 1e-4 {
                    let more = libm::log(f64::from(fits)).abs() / one - 1.0;
                    if more >= 1.0 {
                        // (In rounds, each kept in the middle.)
                        let most = libm::log(5.0) / one;
                        self.stage.wheel(notch * more.min(most) as f32);
                    }
                }
            }
            self.stage.settle();
        }
    }

    /// Picks what a connector field of the dialog takes, if one brings the
    /// step nearer than `off`; none where there is no such field.
    pub fn connect(&mut self, goal: &mut Made, off: usize) -> Option<bool> {
        let dialog = self.dialog()?;
        let mut fields = Vec::new();
        let mut stack = vec![(Vec::new(), dialog.fields())];
        while let Some((path, widget)) = stack.pop() {
            for (k, child) in widget.children().iter().enumerate().rev() {
                let mut path: Vec<usize> = path.clone();
                path.push(k);
                stack.push((path, child));
            }
            if matches!(widget, Widget::ConnectorInput(_)) {
                fields.push(path);
            }
        }
        if fields.is_empty() {
            return None;
        }
        let now = self.now()?;
        let mut sources = Vec::new();
        for part in super::player::wanted(&now.args, &goal.args) {
            if let (Some(at), Some(what)) = (part.get("instance"), part.get("source"))
                && let (Ok(at), Ok(what)) = (
                    serde_json::from_value::<Vec<String>>(at.clone()),
                    serde_json::from_value::<Source>(what.clone()),
                )
            {
                // (Of a part inside the one that is being placed.)
                let own = goal.args["hold"]["mates"]
                    .as_array()
                    .is_some_and(|all| all.iter().any(|m| m["with"] == part));
                let id = self.model().editing().last().filter(|_| own).cloned();
                let at: Vec<String> = id.into_iter().chain(at).collect();
                sources.push((Source::placed(&at, what), part));
            } else if part.get("snap").is_some()
                && let Some(what) = part.get("source")
                && let Ok(what) = serde_json::from_value::<Source>(what.clone())
                && let Some(id) = self.model().editing().last().cloned()
            {
                // (Of the part that is being placed itself.)
                sources.push((Source::placed(&[id], what), part));
            }
        }
        // (A part itself, clicked anywhere on it: the one that is said to be
        // a component of a harness.)
        if let Some(at) = goal.args.get("instance")
            && now.args.get("instance").is_some_and(|n| n != at)
            && let Ok(path) = serde_json::from_value::<Vec<String>>(at.clone())
        {
            return Some(self.point_out(&fields[0], &path, &|m| m.off(goal) < off));
        }
        for path in fields {
            if self.model().picking() != Some(&path) {
                let mark = Mark::Field(
                    crate::ui::marks::Pane::Dialog,
                    path.clone(),
                    crate::ui::marks::Bit::Whole,
                );
                if !self.click(&mark) {
                    continue;
                }
                self.stage.settle();
            }
            for (source, said) in &sources {
                let places = self.places(source);
                // (That very place, not only one that is nearer.)
                let right = |m: &Made| {
                    found(&m.args, said).is_some_and(|there| {
                        let mut goal = goal.clone();
                        put(&mut goal.args, said, there);
                        m.off(&goal) < off
                    })
                };
                self.say(format!("Pick {}", source.name()));
                if !places.is_empty() && self.pick_so(&places, &right).is_ok() {
                    // (Said another way, the goal says it so too: where the
                    // part then is tells whether it is the same.)
                    if let Some(now) = self.now()
                        && let Some(there) = found(&now.args, said)
                    {
                        put(&mut goal.args, said, there);
                    }
                    return Some(true);
                }
            }
        }
        Some(false)
    }

    /// Clicks the placed part at `instance`, for the connector field at
    /// `field`.
    fn point_out(
        &mut self,
        field: &[usize],
        instance: &[String],
        right: &dyn Fn(&Made) -> bool,
    ) -> bool {
        if self.model().picking().map(Vec::as_slice) != Some(field) {
            let mark = Mark::Field(
                crate::ui::marks::Pane::Dialog,
                field.to_vec(),
                crate::ui::marks::Bit::Whole,
            );
            if !self.click(&mark) {
                return false;
            }
            self.stage.settle();
        }
        self.say(format!("Pick {}", instance.join(" › ")));
        let places: Vec<DVec3> = self
            .model()
            .bodies_at(instance)
            .iter()
            .flat_map(|body| self.places(body))
            .collect();
        !places.is_empty() && self.pick_so(&places, right).is_ok()
    }
}

/// Which candidates under the pointer are looked at.
pub type Asked<'a> = &'a dyn Fn(&workpiece_ui::Candidate) -> bool;

/// The path of the placed part `source` is on, and what of that it is.
pub fn apart(source: &Source) -> (Vec<String>, Source) {
    let (mut path, mut own) = (Vec::new(), source);
    while let Source::Placed { instance, source } = own {
        path.push(instance.clone());
        own = source;
    }
    (path, own.clone())
}

/// The place on a part that `said` says, as it is somewhere in `all`: so,
/// or as a click says it. (The centre of a rim is that of an edge, or of
/// the edge of a face.)
fn found<'a>(
    all: &'a serde_json::Value,
    said: &serde_json::Value,
) -> Option<&'a serde_json::Value> {
    use serde_json::Value;
    let same = |v: &Value| {
        let rim = |v: &Value| match v["snap"].as_str() {
            Some("ArcCentre") => v["source"]["Topology"].as_str().map(str::to_owned),
            Some(_) => None,
            None => {
                let edge = &v["snap"]["FaceEdge"];
                (edge["at"] == "Centre").then(|| edge["edge"].as_str().map(str::to_owned))?
            }
        };
        super::player::gap(v, said) == 0
            || said["snap"] == "ArcCentre"
                && v["instance"] == said["instance"]
                && rim(v).is_some_and(|r| rim(said) == Some(r))
    };
    if all.is_object() && same(all) {
        return Some(all);
    }
    match all {
        Value::Array(all) => all.iter().find_map(|v| found(v, said)),
        Value::Object(all) => all.values().find_map(|v| found(v, said)),
        _ => None,
    }
}

/// Has `new` wherever `said` is in `all`.
fn put(all: &mut serde_json::Value, said: &serde_json::Value, new: &serde_json::Value) {
    use serde_json::Value;
    if all == said {
        *all = new.clone();
        return;
    }
    match all {
        Value::Array(all) => all.iter_mut().for_each(|v| put(v, said, new)),
        Value::Object(all) => all.values_mut().for_each(|v| put(v, said, new)),
        _ => {}
    }
}

/// The middle of `places` on the view.
fn middle(model: &Model, places: &[DVec3]) -> Option<[f32; 2]> {
    let sum = places.iter().sum::<DVec3>() / places.len().max(1) as f64;
    model.on_view(sum)
}

/// Has `places` in the middle of `model`'s view and large in it, much as
/// [`Player::frame`] brings the one that shows there.
fn brought_near(model: &mut Model, places: &[DVec3]) -> anyhow::Result<()> {
    let Some(first) = places.first() else {
        return Ok(());
    };
    let [w, h] = model.viewport.size;
    let mut near = places.to_vec();
    let middle = places.iter().sum::<DVec3>() / places.len() as f64;
    for by in [DVec3::X, DVec3::Y, DVec3::Z] {
        near.extend([middle + by * 15.0, middle - by * 15.0]);
    }
    for _ in 0..12 {
        let mut lo = glam::Vec2::splat(f32::INFINITY);
        let mut hi = glam::Vec2::splat(f32::NEG_INFINITY);
        let clip = model.viewport.camera.view_proj(w / h.max(1.0));
        for p in &near {
            let c = clip * p.as_vec3().extend(1.0);
            let at = glam::vec2((c.x / c.w + 1.0) / 2.0 * w, (1.0 - c.y / c.w) / 2.0 * h);
            (lo, hi) = (lo.min(at), hi.max(at));
        }
        let off = glam::vec2(w * 0.44, h * 0.44) - (lo + hi) / 2.0;
        let span = (hi - lo).max(glam::Vec2::splat(1.0));
        let fits = (w * 0.6 / span.x).min(h * 0.62 / span.y);
        if (0.8..1.6).contains(&fits) && off.length() < w * 0.08 {
            break;
        }
        model.update(Message::Camera(CameraMove::Pan(off.to_array())))?;
        // (What one click of the wheel does is found out.)
        let size = |m: &Model| f64::from(m.viewport.camera.pixel_size(first.as_vec3(), h));
        let notch = if fits > 1.0 { 50.0 } else { -50.0 };
        let before = size(model);
        model.update(Message::Camera(CameraMove::Zoom(notch)))?;
        let one = libm::log(before / size(model)).abs();
        if one > 1e-4 {
            let more = (libm::log(f64::from(fits)).abs() / one - 1.0).clamp(0.0, 1.5 / one);
            model.update(Message::Camera(CameraMove::Zoom(notch * more as f32)))?;
        }
    }
    Ok(())
}

/// Turns `model` as [`Player::turn`] turns the one that shows.
fn turned(model: &mut Model, turn: Turn, places: &[DVec3]) -> anyhow::Result<()> {
    if turn.nearer != 0.0 {
        let [w, h] = model.viewport.size;
        let at = middle(model, places).unwrap_or([w / 2.0, h / 2.0]);
        model.update(Message::Pointer(workpiece_ui::Pointer::Moved {
            position: at,
            size: [w, h],
        }))?;
        model.update(Message::Camera(CameraMove::Zoom(turn.nearer)))?;
    }
    if turn.drag != [0.0, 0.0] {
        model.update(Message::Camera(CameraMove::Orbit(turn.drag)))?;
    }
    Ok(())
}
