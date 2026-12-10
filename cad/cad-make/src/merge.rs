//! A drawing made again by a script, over the same drawing as its file
//! has it, which somebody may have worked on by hand since: what was
//! changed by hand stays, what the script changed is taken, and what
//! is said of the model for the first time is put on the sheet by
//! itself.
//!
//! The sheet keeps what the script said of it last (`Sheet::scripted`):
//! what differs from that in the file was changed by hand.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use workpiece_ops_drawing::Sheet;

/// What a file has of a drawing the script makes again.
pub struct Before {
    /// The sheet as the file has it.
    pub mine: Sheet,
    /// What the script said of it last.
    pub base: Option<Value>,
}

/// What became of a drawing's dimensions and views as its sheet was
/// made again over the file's.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Told {
    /// Dimensions that stay where the file has them.
    pub kept: usize,
    /// Dimensions put on the sheet for the first time.
    pub added: Vec<String>,
    /// Dimensions the file had that are on the sheet no more (the model
    /// says them no more, or the script keeps them off now).
    pub removed: Vec<String>,
    /// What was changed by hand and stays: `views/front/at`, `format`.
    pub by_hand: Vec<String>,
}

impl Told {
    /// As the report has it.
    pub fn json(&self) -> Value {
        json!({
            "kept": self.kept,
            "added": self.added,
            "removed": self.removed,
            "by_hand": self.by_hand,
        })
    }
}

/// The drawings of the part in the file at `path`, by their steps'
/// ids; none if there is no such file (or none that reads).
pub fn before(path: &str) -> BTreeMap<String, Before> {
    let Ok(text) = workpiece_core::files::read_to_string(path) else {
        return BTreeMap::new();
    };
    let Ok(part) = workpiece_part::Part::from_text(&text) else {
        return BTreeMap::new();
    };
    part.program
        .iter()
        .filter_map(|op| {
            let drawing = op.downcast_ref::<workpiece_ops_drawing::Drawing>()?;
            let mut mine = drawing.args.clone();
            let base = mine.scripted.take();
            Some((drawing.id.clone(), Before { mine, base }))
        })
        .collect()
}

/// The fields of a sheet that are merged one by one: all but its
/// dimensions of the model (merged by name as they are placed) and what
/// the script said last.
fn fields(sheet: &Sheet) -> Value {
    let mut value = serde_json::to_value(sheet).unwrap_or(Value::Null);
    if let Some(map) = value.as_object_mut() {
        for key in ["notes", "left_off", "scripted"] {
            map.remove(key);
        }
    }
    value
}

/// `theirs` (the sheet as the script says it now) over the file's:
/// each field, and each view by its name, as the file has it where it
/// was changed by hand since the script said it last, else as the
/// script says it now. The sheet's dimensions of the model are the
/// script's (see `said`, which takes the file's by name).
pub fn sheet(before: &Before, theirs: &Sheet, told: &mut Told) -> Sheet {
    let theirs_fields = fields(theirs);
    let mine = fields(&before.mine);
    // (Said for the first time over a sheet made by hand, or by a
    // script before sheets kept what it said: all of it stays.)
    let base = before
        .base
        .as_ref()
        .map_or_else(|| theirs_fields.clone(), |b| b["sheet"].clone());
    let mut merged = three_way(&base, &mine, &theirs_fields, "", &mut told.by_hand);
    if let Some(map) = merged.as_object_mut() {
        map.insert("notes".into(), json!(theirs.notes));
    }
    // (What does not read as a sheet — a view by hand of a view the
    // script has taken away — is the script's.)
    let mut sheet: Sheet = serde_json::from_value(merged).unwrap_or_else(|_| theirs.clone());
    let has = |sheet: &Sheet, id: &str| sheet.views.iter().any(|v| v.id == id);
    let orphans: Vec<String> = sheet
        .views
        .iter()
        .filter(|v| {
            use workpiece_ops_drawing::sheet::ViewKind;
            match &v.kind {
                ViewKind::Base { .. } | ViewKind::Named { .. } => false,
                ViewKind::Section { of, .. } => of.as_ref().is_some_and(|of| !has(&sheet, of)),
                ViewKind::Projected { of, .. }
                | ViewKind::Auxiliary { of, .. }
                | ViewKind::Detail { of, .. } => !has(&sheet, of),
            }
        })
        .map(|v| v.id.clone())
        .collect();
    sheet.views.retain(|v| !orphans.contains(&v.id));
    sheet
}

/// What the script said of the sheet, to keep in it: its fields and
/// views as the script has them, the dimensions it put on the sheet and
/// kept off it, and where it asked for each.
pub fn scripted(theirs: &Value, on_sheet: &[String], off: &[String], asked: &Value) -> Value {
    json!({ "sheet": theirs, "notes": on_sheet, "left_off": off, "asked": asked })
}

/// The sheet's fields as a script says them: what [`scripted`] keeps.
pub fn said_by_script(sheet: &Sheet) -> Value {
    fields(sheet)
}

/// Whether what the script said last has `name` under `list` (`notes`,
/// `left_off`).
pub fn listed(base: &Value, list: &str, name: &str) -> bool {
    base[list]
        .as_array()
        .is_some_and(|all| all.iter().any(|n| n.as_str() == Some(name)))
}

/// The lists of a sheet whose items have names of their own, by the
/// field that names them.
fn named(path: &str) -> Option<&'static str> {
    match path {
        "views" => Some("id"),
        _ => None,
    }
}

fn three_way(
    base: &Value,
    mine: &Value,
    theirs: &Value,
    path: &str,
    by_hand: &mut Vec<String>,
) -> Value {
    if mine == theirs || mine == base {
        return theirs.clone();
    }
    let under = |key: &str| match path {
        "" => key.to_owned(),
        _ => format!("{path}/{key}"),
    };
    match (base, mine, theirs) {
        (Value::Object(base), Value::Object(mine), Value::Object(theirs)) => {
            let mut out = Map::new();
            let keys: std::collections::BTreeSet<&String> = base
                .keys()
                .chain(mine.keys())
                .chain(theirs.keys())
                .collect();
            for key in keys {
                let of = |map: &Map<String, Value>| map.get(key).cloned().unwrap_or(Value::Null);
                let value = three_way(&of(base), &of(mine), &of(theirs), &under(key), by_hand);
                if !value.is_null() || theirs.contains_key(key) || mine.contains_key(key) {
                    out.insert(key.clone(), value);
                }
            }
            // (A field left out of a file is one that is as by default:
            // nothing of it is written.)
            out.retain(|key, value| {
                !value.is_null()
                    || theirs.get(key).is_some_and(Value::is_null)
                    || mine.get(key).is_some_and(Value::is_null)
            });
            Value::Object(out)
        }
        (Value::Array(base), Value::Array(mine), Value::Array(theirs)) if named(path).is_some() => {
            let name = named(path).unwrap_or("id");
            let find = |all: &[Value], id: &Value| all.iter().find(|v| &v[name] == id).cloned();
            let mut out = Vec::new();
            // The script's, in its order: each as it is by hand, where
            // it was changed by hand; none that was taken away by hand.
            for item in theirs {
                let id = &item[name];
                let (was, now) = (find(base, id), find(mine, id));
                let at = under(id.as_str().unwrap_or("?"));
                match (was, now) {
                    (Some(_), None) => by_hand.push(format!("{at} (taken away)")),
                    (None, None) => out.push(item.clone()),
                    (was, Some(now)) => out.push(three_way(
                        &was.unwrap_or_else(|| item.clone()),
                        &now,
                        item,
                        &at,
                        by_hand,
                    )),
                }
            }
            // And those added by hand.
            for item in mine {
                let id = &item[name];
                if find(theirs, id).is_none() && find(base, id).is_none() {
                    by_hand.push(format!("{} (added)", under(id.as_str().unwrap_or("?"))));
                    out.push(item.clone());
                }
            }
            Value::Array(out)
        }
        // Changed by hand (and by the script too, or not): as by hand.
        _ => {
            by_hand.push(path.to_owned());
            mine.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_changed_by_hand_stays_and_what_the_script_changed_is_taken() {
        let base = json!({"format": "A3", "scale": [1, 1], "views": [
            {"id": "front", "at": [100.0, 100.0], "style": "a"},
            {"id": "top", "at": [100.0, 200.0], "style": "a"},
            {"id": "side", "at": [200.0, 100.0], "style": "a"},
        ]});
        // By hand: the format, the front view moved, the side view
        // taken away, a detail added.
        let mine = json!({"format": "A2", "scale": [1, 1], "views": [
            {"id": "front", "at": [150.0, 120.0], "style": "a"},
            {"id": "top", "at": [100.0, 200.0], "style": "a"},
            {"id": "detail", "at": [50.0, 50.0], "style": "a"},
        ]});
        // By the script: the scale, the front view's style, the top
        // view moved, a section added.
        let theirs = json!({"format": "A3", "scale": [1, 2], "views": [
            {"id": "front", "at": [100.0, 100.0], "style": "b"},
            {"id": "top", "at": [100.0, 220.0], "style": "a"},
            {"id": "side", "at": [200.0, 100.0], "style": "a"},
            {"id": "cut", "at": [300.0, 100.0], "style": "a"},
        ]});
        let mut by_hand = Vec::new();
        let merged = three_way(&base, &mine, &theirs, "", &mut by_hand);
        assert_eq!(
            merged,
            json!({"format": "A2", "scale": [1, 2], "views": [
                {"id": "front", "at": [150.0, 120.0], "style": "b"},
                {"id": "top", "at": [100.0, 220.0], "style": "a"},
                {"id": "cut", "at": [300.0, 100.0], "style": "a"},
                {"id": "detail", "at": [50.0, 50.0], "style": "a"},
            ]})
        );
        assert_eq!(
            by_hand,
            [
                "format",
                "views/front/at",
                "views/side (taken away)",
                "views/detail (added)"
            ]
        );
        // Made again with nothing changed: the same.
        let again = three_way(&theirs, &merged, &theirs, "", &mut Vec::new());
        assert_eq!(again, merged);
    }
}
