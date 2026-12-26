//! A drawing made on its sheet: the sheet is said first (its size, its
//! scale), then its views are added and dragged to where they stand, then
//! the title block is filled in.

use anyhow::Context as _;
use serde_json::{Value, json};
use workpiece_core::handles::{CanvasEvent, CanvasEventKind, CanvasView};
use workpiece_core::math::Point2;
use workpiece_part::AnyOperation;
use workpiece_ui::view::EditDialog;
use workpiece_ui::{Message, Model};

use super::player::{Made, Player, args_of, gap, now_of};

/// What of a sheet is said with nothing of it selected, in the panel.
const OF_SHEET: [&str; 14] = [
    "format",
    "upright",
    "scale",
    "projection",
    "general_tolerance",
    "numbers",
    "centres",
    "parts_list",
    "auto_balloons",
    "drafting",
    "template",
    "tangent_edges",
    "spacing",
    "parts_columns",
];

/// What of it has no name a person gives: its own, those of its views,
/// and what a script said of it (which only the script goes by).
fn nameless(sheet: &Value) -> Value {
    let mut sheet = sheet.clone();
    if let Some(all) = sheet.as_object_mut() {
        all.remove("name");
        all.remove("scripted");
    }
    let named: Vec<(String, String)> = views(&sheet)
        .iter()
        .enumerate()
        .filter_map(|(k, v)| Some((v["id"].as_str()?.to_owned(), format!("view {k}"))))
        .collect();
    fn renamed(v: &mut Value, named: &[(String, String)]) {
        match v {
            Value::String(s) => {
                if let Some((_, to)) = named.iter().find(|(from, _)| from == s) {
                    s.clone_from(to);
                }
            }
            Value::Array(all) => all.iter_mut().for_each(|v| renamed(v, named)),
            Value::Object(all) => {
                for (key, v) in all {
                    if matches!(key.as_str(), "id" | "of" | "view" | "kind") {
                        renamed(v, named);
                    }
                }
            }
            _ => {}
        }
    }
    for key in ["views", "notes", "own", "words", "lines", "balloons"] {
        for one in sheet[key].as_array_mut().into_iter().flatten() {
            renamed(one, &named);
        }
    }
    sheet
}

fn views(sheet: &Value) -> &[Value] {
    sheet["views"].as_array().map_or(&[], Vec::as_slice)
}

/// `sheet` as what a step is to be.
fn to_be(args: Value) -> Made {
    Made {
        args,
        kept: json!({}),
    }
}

/// Sends the pointer's event to the sheet of `model`: whether it took it.
fn sent(model: &mut Model, kind: CanvasEventKind, at: Point2) -> bool {
    let event = CanvasEvent {
        kind,
        at,
        add: false,
        free: false,
        view: CanvasView {
            pixel: 0.3,
            ..CanvasView::default()
        },
    };
    let message = EditDialog::new(model).and_then(|d| d.board()?.event(event));
    message.is_some_and(|m| model.update(m).is_ok())
}

impl Player {
    /// Makes the drawing of `op`.
    pub fn draw_up(&mut self, op: &AnyOperation) -> anyhow::Result<()> {
        let goal = args_of(op);
        let before = self.misses.len();
        // The sheet, while nothing of it is selected.
        let mut sheet = self.args();
        for key in OF_SHEET {
            sheet[key] = goal[key].clone();
        }
        self.fill_or_miss(&to_be(sheet), "the sheet");
        for (k, view) in views(&goal).iter().enumerate() {
            self.view(k, view)?;
        }
        let mut block = self.args();
        if gap(&block["block"], &goal["block"]) > 0 {
            block["block"] = goal["block"].clone();
            self.fill_or_miss(&to_be(block), "the title block");
        }
        // What is left: the notes and dimensions put on it one by one.
        let (is, wanted) = (nameless(&self.args()), nameless(&goal));
        if self.misses.len() == before && gap(&is, &wanted) > 0 {
            let mut said = Vec::new();
            super::differences("", &is, &wanted, &mut said);
            for what in said.into_iter().take(12) {
                self.miss(what);
            }
        }
        if self.misses.len() > before {
            self.say("The rest is taken from the file");
        }
        self.stage.rest(0.8);
        // Its names are those of the file from here on.
        let part = self.model().focused_part().context("no part is open")?;
        let mut new = op.clone();
        let id = self.model().edited_step().map(|e| e.id().to_owned());
        new.set_id(id.unwrap_or_default());
        self.tell(Message::ReplaceOperation { part, op: new })
    }

    /// Its view `k` as `is`: added, dragged to its place, and what the
    /// panel says of it.
    fn view(&mut self, k: usize, is: &Value) -> anyhow::Result<()> {
        let name = is["id"].as_str().unwrap_or_default().to_owned();
        let there =
            |a: &Value| views(a).len() == k + 1 && gap(&views(a)[k]["kind"], &is["kind"]) == 0;
        let mut goal = self.args();
        if let Some(all) = goal["views"].as_array_mut() {
            all.push(is.clone());
        }
        if !self.have(&to_be(goal), &there) {
            self.miss(format!("the view {name} cannot be added"));
            return Ok(());
        }
        for _ in 0..3 {
            let to = is["at"].clone();
            let now = views(&self.args())[k]["at"].clone();
            let off = |i: usize| to[i].as_f64().unwrap_or(0.0) - now[i].as_f64().unwrap_or(0.0);
            let by = Point2::new(off(0), off(1));
            if by.length() < 1e-6 {
                break;
            }
            let Some(from) = self.held_at(k, &now, by) else {
                break;
            };
            self.say("The view: dragged to its place");
            if !self.drag_on_sheet(from, from + by) {
                break;
            }
        }
        let mut goal = self.args();
        let id = views(&goal)[k]["id"].clone();
        goal["views"][k] = is.clone();
        goal["views"][k]["id"] = id;
        self.fill_or_miss(&to_be(goal), &format!("the view {name}"));
        Ok(())
    }

    /// Where to take hold of the view `k`, which stands at `at`, to drag
    /// it `by` so far: its middle, or beside it where another is in front.
    fn held_at(&self, k: usize, at: &Value, by: Point2) -> Option<Point2> {
        let middle = Point2::new(at[0].as_f64()?, at[1].as_f64()?);
        let to = middle + by;
        let mut round = vec![Point2::ZERO];
        for far in [6.0, 15.0, 30.0, 50.0] {
            for (x, y) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (-1, -1),
                (1, -1),
                (-1, 1),
            ] {
                round.push(Point2::new(f64::from(x), f64::from(y)) * far);
            }
        }
        round.into_iter().map(|o| middle + o).find(|from| {
            let mut trial = self.model().rehearsal();
            sent(&mut trial, CanvasEventKind::Press, *from);
            sent(&mut trial, CanvasEventKind::Drag, *from + by);
            now_of(&trial).is_some_and(|m| {
                let is = &views(&m.args)[k]["at"];
                gap(is, &json!([to.x, to.y])) == 0
            })
        })
    }
}
