//! What came of a part: built step by step and said — on the terminal
//! in short, in a report in full, as pictures — with what it weighs,
//! what its bodies are and what is placed in it.

use std::collections::BTreeMap;

#[cfg(not(target_arch = "wasm32"))]
use crate::picture::film;
use crate::{
    arg, engine, inventory, merge, picture::pictures, picture::traced, recipe::Names,
    recipe::disk_cache,
};
use anyhow::{Context, ensure};
use serde_json::{Value, json};
use workpiece_core::World;
use workpiece_core::files;
use workpiece_core::math::Point3;
use workpiece_core::world::topo::BodyKind;
use workpiece_ops_sketch::Sketch;
use workpiece_part::{AnyOperation, Part, Workspace};

/// The drawings of the file a recipe is made over, and what was merged
/// of them before their dimensions are placed.
#[derive(Default)]
pub(crate) struct Layout {
    /// Each drawing as it was in the file the recipe is made over.
    pub(crate) before: BTreeMap<String, merge::Before>,
    /// What was merged of each.
    pub(crate) told: BTreeMap<String, merge::Told>,
    /// Each drawing's sheet as the recipe says it.
    pub(crate) scripts: BTreeMap<String, Value>,
}

/// Builds `part` step by step and says what came of it: on the
/// terminal in short, in `report` in full, in `render` as pictures.
#[allow(clippy::too_many_arguments)]
pub(crate) fn said(
    path: &str,
    part: Part,
    names: &Names,
    all_notes: &BTreeMap<String, Value>,
    layout: &Layout,
    args: &[String],
    say: &dyn Fn(&str),
    keep_settled: bool,
) -> anyhow::Result<()> {
    let report = arg(args, "--report");
    let render = arg(args, "--render");
    // (The steps of the program, then the outputs: an output, past the
    // program's end, is of the program whole.)
    let ids: Vec<String> = part.steps().map(|op| op.id().to_owned()).collect();
    let programmed = part.program.len();
    let sketches: BTreeMap<String, Sketch> = part
        .program
        .iter()
        .filter_map(|op| {
            op.downcast_ref::<Sketch>()
                .map(|s| (s.id.clone(), s.clone()))
        })
        .collect();
    let kinds: Vec<&str> = part.steps().map(AnyOperation::kind).collect();
    let workspace = std::sync::Arc::new(workspace_of(path, part)?);
    // One engine for all of it: a step built once is not built again
    // for the steps after it. What takes a while (a whole part, what a
    // drawing's view or an instruction's picture sees) is kept on disk
    // beside the part, as the app keeps it, for the next build to read.
    let engine = engine();
    if let Some(folder) = disk_cache(path) {
        engine.keep_on_disk_after(folder, 0.5);
    }
    let cancel = workpiece_part::Cancel::new();
    let build_steps = |steps: usize| {
        engine
            .build(&workspace, path, None, &|i| i < steps, &cancel)
            .map(|built| built.world)
    };
    let times = args.iter().any(|a| a == "--times");
    let clock = web_time::Instant::now();
    let mut lap = clock.elapsed();
    let mut timed = |what: &str| {
        let now = clock.elapsed();
        if times {
            say!(say, "time    {:>8.3} s  {what}", (now - lap).as_secs_f64());
        }
        lap = now;
    };
    // What the build settled (where the parts it places are, which joints
    // were made) is kept in the file, as the app keeps it: an assembly
    // that places it is then built from the same part whether or not the
    // part was opened on its own first.
    // (Kept for the drawings too: a part rewritten with its sheets'
    // dimensions placed keeps it as well.)
    let mut settled = None;
    if keep_settled
        && let Ok(built) = engine.build(&workspace, path, None, &|_| true, &cancel)
        && let Ok(part) = workspace.part(path)
        && built.cache != part.cache
    {
        let mut part = part.clone();
        part.cache = built.cache.clone();
        files::write(path, part.to_file(path)?)?;
        settled = Some(built.cache);
    }
    let mut steps = Vec::new();
    let mut lint = Vec::new();
    let mut last: Option<std::sync::Arc<World>> = None;
    let mut failed = 0;
    // What became of the outputs, made of the program whole, side by
    // side: once, for all of them.
    let outputs: BTreeMap<String, Result<(), String>> = if programmed < ids.len() {
        engine
            .build(&workspace, path, None, &|_| true, &cancel)
            .and_then(|built| engine.outputs(&workspace, path, None, &built))
            .map(|made| made.into_iter().collect())
            .unwrap_or_default()
    } else {
        BTreeMap::new()
    };
    for n in 0..ids.len() {
        let id = &ids[n];
        let mut step = json!({ "id": id, "kind": kinds[n] });
        if n >= programmed {
            step["output"] = json!(true);
        }
        let built = build_steps(n + 1).and_then(|world| match outputs.get(id.as_str()) {
            Some(Err(why)) => Err(anyhow::anyhow!("{why}")),
            _ => Ok(world),
        });
        timed(&format!("step {id}"));
        match built {
            Ok(world) => {
                step["ok"] = json!(true);
                step["volumes"] = json!(volumes(&world));
                // What a dimension step measured, as the sheet writes it.
                if let Some(said) = world.annotations.get(id.as_str()) {
                    step["says"] = json!(said.text());
                }
                say!(say, "ok      {id}");
                // What went wrong without failing it: of the step, or
                // of the part it places.
                let mut warnings: Vec<String> =
                    world.warnings.get(id.as_str()).cloned().unwrap_or_default();
                if let Some(placed) = world.instances.get(id.as_str()) {
                    warnings.extend(placed.world.warnings.values().flatten().cloned());
                }
                for warning in &warnings {
                    say!(say, "warning {id}: {warning}");
                }
                if !warnings.is_empty() {
                    step["warnings"] = json!(warnings);
                }
                last = Some(world);
            }
            Err(error) => {
                failed += 1;
                step["ok"] = json!(false);
                step["error"] = json!(format!("{error:#}"));
                say!(say, "FAILED  {id}: {error:#}");
            }
        }
        if let Some(sketch) = sketches.get(id) {
            let d = sketch.args.diagnose();
            let (points, curves, constraints, _) = names.get(id).cloned().unwrap_or_default();
            let called = |ids: &std::collections::BTreeSet<u32>,
                          of: &BTreeMap<u32, String>|
             -> Vec<String> {
                ids.iter()
                    .map(|i| of.get(i).cloned().unwrap_or_else(|| format!("#{i}")))
                    .collect()
            };
            // Where the solver left everything: to see what a sketch
            // became without opening it.
            let at: BTreeMap<&String, [f64; 2]> = points
                .iter()
                .map(|(i, name)| (name, sketch.args.at(*i).to_array()))
                .collect();
            let radii: BTreeMap<&String, f64> = curves
                .iter()
                .filter_map(|(i, name)| Some((name, sketch.args.circle(*i)?.2)))
                .collect();
            step["sketch"] = json!({
                "solved": d.solved,
                "degrees_of_freedom": d.dof,
                "free_points": called(&d.free_points, &points),
                "free_radii": called(&d.free_entities, &curves),
                "redundant": called(&d.redundant, &constraints),
                "conflicting": called(&d.conflicting, &constraints),
                "dimensions": sketch.args.constraints.values().filter(|c| c.kind.is_dimension()).count(),
                "points": at,
                "radii": radii,
            });
            if !d.solved || !d.conflicting.is_empty() {
                lint.push(format!(
                    "sketch {id}: its constraints do not hold together (in conflict: {})",
                    called(&d.conflicting, &constraints).join(" ")
                ));
            } else if d.dof > 0 {
                let free = called(&d.free_points, &points).join(", ");
                lint.push(format!(
                    "sketch {id} is not fully constrained: {} degrees of freedom (can still move: {free})",
                    d.dof
                ));
            }
            if !d.redundant.is_empty() {
                lint.push(format!(
                    "sketch {id} says some things twice (redundant: {})",
                    called(&d.redundant, &constraints).join(" ")
                ));
            }
        }
        steps.push(step);
    }
    // What the parts each step puts in go through on their way in, of
    // the assembly as its last step leaves it: warnings of those steps.
    if let Some(world) = last.as_ref().filter(|w| !w.instances.is_empty()) {
        let facts = workpiece_core::operation::Facts {
            steps: workspace
                .part(path)?
                .program
                .iter()
                .map(|op| (op.kind(), op.id().to_owned()))
                .collect(),
            ..Default::default()
        };
        // (In the order its instructions put them together, if it has any.)
        let order = workspace.part(path)?.outputs.iter().find_map(|op| {
            Some(op.downcast_ref::<workpiece_ops_drawing::Instructions>()?.args.order.clone())
        });
        let facts = workpiece_ops_drawing::in_order(&facts, &order.unwrap_or_default());
        for (id, said) in workpiece_ops_drawing::collisions(world, &facts) {
            say!(say, "warning {id}: {said}");
            if let Some(step) = steps.iter_mut().find(|s| s["id"] == json!(id)) {
                match step.get_mut("warnings").and_then(Value::as_array_mut) {
                    Some(warnings) => warnings.push(json!(said)),
                    None => step["warnings"] = json!([said]),
                }
            }
        }
        timed("collisions");
    }
    // Steps of one kind that say the same but for what they are of:
    // one feature made again and again by hand.
    let mut alike: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (n, op) in workspace.part(path)?.program.iter().enumerate() {
        if op.is::<Sketch>() {
            continue;
        }
        let Ok(Value::Object(map)) = serde_json::to_value(op) else {
            continue;
        };
        let Some(mut args) = map.into_iter().next().map(|(_, v)| v["args"].clone()) else {
            continue;
        };
        // What its sketch is dimensioned to: steps of sketches that
        // differ in their numbers are different things, not one thing
        // made again.
        let sized = args["sketch"]["Profile"]
            .as_str()
            .and_then(|id| sketches.get(id))
            .map(|sketch| {
                let mut values: Vec<String> = sketch
                    .args
                    .constraints
                    .values()
                    .filter_map(|c| c.dimension.as_ref().map(|d| format!("{:.6}", d.value)))
                    .collect();
                values.sort();
                values.join(",")
            })
            .unwrap_or_default();
        for key in ["sketch", "plane", "references", "at"] {
            if let Some(o) = args.as_object_mut() {
                o.remove(key);
            }
        }
        alike
            .entry(format!("{} {args} {sized}", kinds[n]))
            .or_default()
            .push(&ids[n]);
    }
    for (what, same) in alike {
        if same.len() >= 3 {
            let kind = what.split(' ').next().unwrap_or_default();
            lint.push(format!(
                "{} {kind} steps say the same but for their sketch ({}): one feature and a pattern would say it once",
                same.len(),
                same.join(", ")
            ));
        }
    }
    // A material the library has not: the part cannot be weighed, and
    // the name is most likely a slip (or one to add to the library).
    if let Some(named) = workspace.part(path)?.material.as_deref()
        && workspace.library.get(named).is_none()
    {
        let names: Vec<String> = workspace
            .library
            .materials
            .iter()
            .map(|m| format!("{:?}", m.name))
            .collect();
        lint.push(format!(
            "material {named:?} is not in the material library, so the part cannot be weighed: one of {}, \
             or add it to the folder's library (Python: wp.material(folder, {named:?}, density))",
            names.join(", ")
        ));
    }
    // What each step says of what it refers to, for the sheet's inventory.
    let step_args: BTreeMap<String, Value> = workspace
        .part(path)?
        .steps()
        .filter_map(|op| {
            let Ok(Value::Object(map)) = serde_json::to_value(op) else {
                return None;
            };
            let args = map.into_iter().next()?.1["args"].clone();
            Some((op.id().to_owned(), args))
        })
        .collect();
    // The drawings: each laid out from the model as its whole program
    // leaves it, and written as PDF and SVG beside the pictures.
    let mut drawings = Vec::new();
    let mut part = workspace.part(path)?.clone();
    if let Some(cache) = settled {
        part.cache = cache;
    }
    let mut placed_any = false;
    #[allow(clippy::needless_range_loop)]
    for n in 0..ids.len() {
        let Some(drawing) = step_at(&part, n).downcast_ref::<workpiece_ops_drawing::Drawing>()
        else {
            continue;
        };
        let Ok(world) = build_steps(n + 1) else {
            continue;
        };
        let mut sheet = drawing.args.clone();
        // (What the part says of itself, as its sheets in the
        // application say it.)
        let subjected =
            workpiece_ops_drawing::bench::Subjected::of(&world, workspace.facts(path), &ids[n]);
        let subject = subjected.subject();
        let kept = workpiece_ops_drawing::lay::Kept::default();
        // What the recipe keeps off the sheet, by name.
        let mut kept_off: std::collections::BTreeSet<String> = Default::default();
        let mut placement_problems: Vec<String> = Vec::new();
        // The dimensions whose place the recipe says: those stay there.
        let mut held: std::collections::BTreeSet<String> = Default::default();
        // The sheet as the file had it, and what the script said of it
        // then: its dimensions stay where they stand there.
        let was = layout.before.get(&ids[n]);
        let mut told = layout.told.get(&ids[n]).cloned().unwrap_or_default();
        let mut specs = serde_json::Map::new();
        if let Some(asked) = all_notes.get(&ids[n]) {
            // Everything said of the model that stands nowhere yet, put
            // where it would stand by itself, each once: in the view
            // asked for for what says it (a sketch, a dimension step),
            // or the first that shows it; nothing of what is to stay
            // off the sheet.
            let said_by = |note: &str| note.split('/').next().unwrap_or(note).to_owned();
            let hidden: Vec<&str> = asked["hide_dimensions_of"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let mut seen: std::collections::BTreeSet<String> =
                sheet.notes.iter().map(|n| n.note.clone()).collect();
            // (Each thing said of the model, with where it is asked to
            // stand and how many decimals it has.)
            let mut wanted: Vec<workpiece_ops_drawing::lay::Wanted> = Vec::new();
            let mut decimals: Vec<Option<u8>> = Vec::new();
            // (And of a hole's callout, how many holes it says it is of.)
            let mut counts: Vec<Option<u32>> = Vec::new();
            let mut tos: Vec<Option<[f64; 2]>> = Vec::new();
            // (What the recipe says of a dimension by its own name — a
            // step's `bore/callout` — has to name one; a step, one of
            // the part's steps.)
            for key in [
                "dimension_views",
                "dimension_at",
                "dimension_decimals",
                "dimension_count",
                "dimension_to",
            ] {
                for asked_of in asked[key].as_object().into_iter().flatten().map(|(k, _)| k) {
                    let known = match asked_of.contains('/') {
                        true => world.said(asked_of).is_some(),
                        false => ids.iter().any(|id| id == asked_of),
                    };
                    anyhow::ensure!(
                        known,
                        "the drawing {} is told where {asked_of:?} goes, but the model says nothing by that name \
                         (what it says: {})",
                        ids[n],
                        world
                            .annotations
                            .keys()
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                }
            }
            // (And what a placed part says of itself that the recipe puts
            // on this sheet: `part/sketch/d3`.)
            let of_parts: Vec<String> = ["dimension_views", "dimension_at"]
                .iter()
                .flat_map(|key| {
                    asked[*key]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(k, _)| k.clone())
                })
                .filter(|k| !world.annotations.contains_key(k) && world.said(k).is_some())
                .collect();
            for said in world.annotations.keys().cloned().chain(of_parts) {
                // (Whatever view it is asked for in: another sheet's.)
                if sheet.is_of_other_flat_pattern(&world, &said) {
                    continue;
                }
                let by = said_by(&said);
                // (What is said of this one dimension goes before what
                // is said of all its sketch's.)
                let own = names.values().find_map(|named| named.3.get(&said));
                // (A view asked for this one dimension puts it on the
                // sheet, though its sketch's are kept off.)
                let off = match own
                    .and_then(|o| o.get("on_drawing"))
                    .and_then(Value::as_bool)
                {
                    Some(on) => !on,
                    None if own.and_then(|o| o.get("show_in")).is_some() => false,
                    None => hidden.contains(&said.as_str()) || hidden.contains(&by.as_str()),
                };
                // By hand, since the script said the sheet last: put on
                // it (though the script keeps it off), or taken off it.
                let mine = was.and_then(|w| w.mine.notes.iter().find(|n| n.note == said));
                let base = was.and_then(|w| w.base.as_ref());
                let put_on =
                    mine.is_some() && base.is_some_and(|b| !merge::listed(b, "notes", &said));
                let taken_off = was.is_some_and(|w| match &w.base {
                    Some(b) => {
                        (mine.is_none() && merge::listed(b, "notes", &said))
                            || (w.mine.left_off.contains(&said)
                                && !merge::listed(b, "left_off", &said))
                    }
                    None => w.mine.left_off.contains(&said),
                });
                if (off && !put_on) || (taken_off && !seen.contains(&said)) {
                    if taken_off && !off {
                        told.by_hand.push(format!("{said} (taken off the sheet)"));
                    }
                    kept_off.insert(said.clone());
                    continue;
                }
                if !seen.insert(said.clone()) {
                    continue;
                }
                let view = own
                    .and_then(|o| o.get("show_in"))
                    .and_then(Value::as_str)
                    .or_else(|| asked["dimension_views"][&said].as_str())
                    .or_else(|| asked["dimension_views"][&by].as_str())
                    .map(str::to_owned);
                // Where its text is to stand, if the recipe says: from
                // the view's middle.
                let at = own
                    .and_then(|o| o.get("at"))
                    .or_else(|| asked["dimension_at"].get(&said))
                    .or_else(|| asked["dimension_at"].get(&by))
                    .and_then(|at| Some([at.get(0)?.as_f64()?, at.get(1)?.as_f64()?]));
                let decimal = own
                    .and_then(|o| o.get("decimals"))
                    .or_else(|| asked["dimension_decimals"].get(&said))
                    .or_else(|| asked["dimension_decimals"].get(&by))
                    .and_then(Value::as_u64)
                    .map(|d| d as u8);
                // (Of a datum or a tolerance, where its leader ends.)
                let to = asked["dimension_to"]
                    .get(&said)
                    .and_then(|to| Some([to.get(0)?.as_f64()?, to.get(1)?.as_f64()?]));
                let count = own
                    .and_then(|o| o.get("count"))
                    .or_else(|| asked["dimension_count"].get(&said))
                    .or_else(|| asked["dimension_count"].get(&by))
                    .and_then(Value::as_u64)
                    .map(|n| n as u32);
                // As the file has it, where it stands there in a view
                // the sheet still has, and the script asks nothing new
                // of it: by hand or by itself, it stays.
                let spec = json!([view, at, decimal, count, to]);
                let asked_the_same = base.is_none_or(|b| match b["asked"].get(&said) {
                    Some(then) => *then == spec,
                    None => b["asked"].is_null() || put_on,
                });
                specs.insert(said.clone(), spec);
                if let Some(mine) = mine.filter(|m| asked_the_same && sheet.view(&m.view).is_some())
                {
                    sheet.notes.push(mine.clone());
                    held.insert(said);
                    told.kept += 1;
                    continue;
                }
                if was.is_some() {
                    told.added.push(said.clone());
                }
                decimals.push(decimal);
                tos.push(to);
                counts.push(count);
                wanted.push(workpiece_ops_drawing::lay::Wanted {
                    note: said,
                    view,
                    at,
                });
            }
            // Each put by itself in turn, clear of what stands before it
            // (in a view that was not asked for where the one asked for
            // does not see it true).
            // (What the recipe keeps off the sheet is said so on it: it is
            // not missing there.)
            sheet.left_off = kept_off.iter().cloned().collect();
            let places = workpiece_ops_drawing::lay::place_all(&sheet, &subject, &kept, &wanted);
            for ((((want, place), decimals), count), to) in wanted
                .into_iter()
                .zip(places)
                .zip(decimals)
                .zip(counts)
                .zip(tos)
            {
                // (In no view: named as missing below.)
                let Some((view, at, as_asked)) = place else {
                    continue;
                };
                if let (Some(asked), false) = (&want.view, as_asked) {
                    placement_problems.push(format!(
                        "the dimension {} cannot be shown true in the view {asked} (it would be seen askew or \
                         end on there, or it lies outside what a detail shows, or there is no such view): it is in \
                         the view {view} instead",
                        want.note
                    ));
                }
                if want.at.is_some() {
                    held.insert(want.note.clone());
                }
                sheet.notes.push(workpiece_ops_drawing::sheet::PlacedNote {
                    decimals,
                    note: want.note,
                    view,
                    at,
                    starts: [None; 2],
                    count,
                    to,
                });
            }
            // What stands off the sheet's frame by itself is brought
            // in: as far as it is out, a few times over (bringing one
            // in can change where its lines run).
            let [w, h] = sheet.size();
            for _ in 0..4 {
                let laid = workpiece_ops_drawing::lay::lay_out(&sheet, &subject, &kept, None);
                let mut moved = false;
                for note in laid.notes.iter().filter(|n| {
                    n.kind == workpiece_ops_drawing::lay::Placing::Note && n.preview.is_none()
                }) {
                    let Some(placed) = sheet.notes.get_mut(note.index) else {
                        continue;
                    };
                    if held.contains(&placed.note) {
                        continue;
                    }
                    let [lo, hi] = note.rect;
                    let (edge, room) = (12.0, 2.0);
                    let dx = (edge - lo.x).max(0.0) - (hi.x - (w - edge)).max(0.0);
                    let dy = (edge - lo.y).max(0.0) - (hi.y - (h - edge)).max(0.0);
                    if dx != 0.0 || dy != 0.0 {
                        placed.at[0] += dx + room * dx.signum();
                        placed.at[1] += dy + room * dy.signum();
                        moved = true;
                    }
                }
                if !moved {
                    break;
                }
            }
            // (What was asked for and found no view is not on the sheet.)
            told.added
                .retain(|name| sheet.notes.iter().any(|n| &n.note == name));
            if let Some(was) = was {
                told.removed = was
                    .mine
                    .notes
                    .iter()
                    .filter(|m| !sheet.notes.iter().any(|n| n.note == m.note))
                    .map(|m| m.note.clone())
                    .collect();
            }
            if let Some(script) = layout.scripts.get(&ids[n]) {
                let on_sheet: Vec<String> = sheet.notes.iter().map(|n| n.note.clone()).collect();
                // (What was taken off by hand is not what the script
                // keeps off: it stays taken off as long as the file
                // says so.)
                let off: Vec<String> = kept_off
                    .iter()
                    .filter(|name| {
                        !told
                            .by_hand
                            .iter()
                            .any(|h| h.starts_with(&format!("{name} ")))
                    })
                    .cloned()
                    .collect();
                sheet.scripted = Some(merge::scripted(
                    script,
                    &on_sheet,
                    &off,
                    &Value::Object(specs),
                ));
            }
            if let Some(drawing) =
                step_at_mut(&mut part, n).downcast_mut::<workpiece_ops_drawing::Drawing>()
            {
                drawing.args = sheet.clone();
                placed_any = true;
            }
        }
        let laid = workpiece_ops_drawing::lay::lay_out(&sheet, &subject, &kept, None);
        // What reaches off the sheet's frame: a view or a dimension's
        // text that would be cut off on paper.
        let mut laid = laid;
        let [w, h] = laid.size;
        let outside = |lo: workpiece_core::math::Point2, hi: workpiece_core::math::Point2| {
            lo.x < 10.0 || lo.y < 10.0 || hi.x > w - 10.0 || hi.y > h - 10.0
        };
        laid.problems.extend(placement_problems);
        // What is to be on the sheet and stands nowhere: named.
        let missing: Vec<&String> = laid
            .missing
            .iter()
            .filter(|name| !kept_off.contains(*name))
            .collect();
        for name in &missing {
            laid.problems.push(format!(
                "the dimension {name} is in no view: none of them sees it true (or it was asked for in a view there is none of)"
            ));
        }
        let missing = missing.len();
        for view in &laid.views {
            if outside(view.centre - view.half, view.centre + view.half) {
                laid.problems.push(format!(
                    "the view {} reaches off the sheet's frame: move it",
                    view.id
                ));
            }
        }
        let off = laid
            .notes
            .iter()
            .filter(|n| outside(n.rect[0], n.rect[1]))
            .count();
        if off > 0 {
            laid.problems.push(format!(
                "{off} dimension(s) stand off the sheet's frame: move their view inwards or show them in another view"
            ));
        }
        let sheet_text = inventory::of_sheet(
            &sheet,
            &laid,
            &world,
            names,
            &sketches,
            &step_args,
            &subjected.facts.placed,
        );
        let mut one = json!({
            "inventory": sheet_text,
            "id": ids[n],
            "views": laid.views.len(),
            "dimensions_shown": sheet.notes.len() + sheet.own.len(),
            "dimensions_missing": missing,
            "dimensions_kept_off": kept_off.len(),
            "kept_off": kept_off.iter().cloned().collect::<Vec<_>>(),
            "not_shown": laid.missing.clone(),
            "problems": laid.problems,
        });
        if was.is_some() {
            one["layout"] = told.json();
            say!(
                say,
                "drawing {}: {} dimensions kept where they were, {} added, {} removed, {} things kept as changed by hand",
                ids[n],
                told.kept,
                told.added.len(),
                told.removed.len(),
                told.by_hand.len()
            );
        }
        if let Some(dir) = &render {
            let (pdf, svg) = (
                format!("{dir}/{}.pdf", ids[n]),
                format!("{dir}/{}.svg", ids[n]),
            );
            files::write(&pdf, laid.pdf())?;
            files::write(&svg, laid.svg())?;
            one["pdf"] = json!(pdf);
            one["svg"] = json!(svg);
        }
        say!(
            say,
            "drawing {}: {} views, {} dimensions shown, {} missing",
            ids[n],
            laid.views.len(),
            sheet.notes.len() + sheet.own.len(),
            missing
        );
        for problem in &laid.problems {
            say!(say, "        {problem}");
        }
        drawings.push(one);
    }
    if placed_any {
        files::write(path, part.to_file(path)?)?;
    }
    // The assembly instructions: their pages, written as one PDF.
    let mut instructions = Vec::new();
    #[allow(clippy::needless_range_loop)]
    for n in 0..ids.len() {
        let Some(step) = step_at(&part, n).downcast_ref::<workpiece_ops_drawing::Instructions>()
        else {
            continue;
        };
        let Ok(world) = build_steps(n + 1) else {
            continue;
        };
        let facts = workspace.facts(path);
        let count = workpiece_ops_drawing::shown_steps(&step.args, &world, &facts);
        let pages = if render.is_some() {
            step.args.pages_to_write(&world, &facts)
        } else {
            step.args.pages(&world, &facts)
        };
        let mut one = json!({ "id": ids[n], "steps": count, "pages": pages.len() });
        if let Some(dir) = &render {
            let pdf = format!("{dir}/{}.pdf", ids[n]);
            let sheets: Vec<&workpiece_ops_drawing::lay::Page> = pages.iter().collect();
            files::write(&pdf, workpiece_ops_drawing::lay::pdf_pages(&sheets))?;
            one["pdf"] = json!(pdf);
        }
        say!(
            say,
            "instructions {}: {count} steps on {} pages",
            ids[n],
            pages.len()
        );
        instructions.push(one);
        // As a film too, where it is asked for (`--video film.mp4`).
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(out) = arg(args, "--video") {
            film(&step.args, &world, &facts, &out, say)?;
        }
    }
    // The wire harnesses: their diagrams and their cut lists.
    let mut harnesses = Vec::new();
    for n in 0..ids.len() {
        let Some(step) = step_at(&part, n).downcast_ref::<workpiece_ops_cable::HarnessDiagram>()
        else {
            continue;
        };
        let facts = workspace.facts(path);
        let harness = &step.args.harness;
        let done = facts.carried_out.get(&step.id).map_or(0, BTreeMap::len);
        let mut one = json!({
            "id": step.id,
            "components": harness.components.len(),
            "wires": harness.wires.len(),
            "problems": harness.problems().into_iter().map(|p| p.text).collect::<Vec<_>>(),
        });
        if let Some(dir) = &render {
            // (How long each wire is cut, as the build has it.)
            let mut cache = workpiece_core::Cache::default();
            for (name, cable) in last.iter().flat_map(|w| &w.cables) {
                let kept = [&[0.0][..], &cable.lengths].concat();
                cache.set(&format!("{name}/lengths"), Some(kept));
            }
            let [svg, list] = step.args.written(&step.id, &facts, &cache);
            for (kind, text) in [("svg", svg), ("csv", list)] {
                let file = format!("{dir}/{}.{kind}", step.id);
                files::write(&file, text)?;
                one[kind] = json!(file);
            }
        }
        say!(
            say,
            "harness {}: {} components, {} wires, {done} of them placed or routed",
            step.id,
            harness.components.len(),
            harness.wires.len()
        );
        harnesses.push(one);
    }
    let mut all = json!({ "part": path, "failed_steps": failed, "steps": steps, "lint": lint, "drawings": drawings,
                          "instructions": instructions, "harnesses": harnesses });
    if let Some(world) = &last {
        timed("lint and drawings");
        // (Its bodies are listed with its flat patterns, each said to be
        // one; it weighs, reaches and looks as the part without them.)
        let part = world.part();
        all["bodies"] = bodies(world, workpiece_core::Pose::IDENTITY);
        let (surfaces, curves) = surfaces_and_curves(world);
        all["surfaces"] = surfaces;
        all["curves"] = curves;
        // Its cables: what each is, and how long it is cut (its spans,
        // slack included, without its connectors).
        all["cables"] = world
            .cables
            .iter()
            .map(|(name, cable)| {
                // (As it lies: its centre line, for whoever routes it
                // clear of the parts.)
                let laid = cable.laid(world);
                let line: Vec<[f64; 3]> = laid
                    .iter()
                    .flat_map(|l| l.line.iter().map(|p| [p.x, p.y, p.z]))
                    .collect();
                json!({
                    "name": name,
                    "line": line,
                    "tightest": laid.as_ref().map(|l| l.tightest),
                    "label": cable.label,
                    "kind": cable.kind,
                    "length": cable.lengths.iter().sum::<f64>(),
                    "diameter": cable.diameter,
                    "bend_radius": cable.bend_radius,
                    "plugs": [cable.plugs[0].name, cable.plugs[1].name],
                    // (The wire of a harness it is, if it is one.)
                    "wire": cable.wired.as_ref().map(|w| [&w.harness, &w.wire]),
                })
            })
            .collect();
        // The parts placed in it, each with where it is, its bodies (their
        // faces and edges where they are in this part) and what it
        // weighs; and what it all weighs.
        let own = workspace.part(path)?;
        let cubic = cubic_metres(own.unit);
        let mut placed = Vec::new();
        placed_parts(
            world,
            path,
            &workspace,
            "",
            workpiece_core::Pose::IDENTITY,
            &mut placed,
        );
        // (Each file named as the file reported on would name it.)
        for entry in &mut placed {
            if let Some(file) = entry["file"].as_str().filter(|f| !f.is_empty()) {
                entry["file"] = workpiece_part::file_set::relative_to(path, file).into();
            }
        }
        let mut parts = Vec::new();
        let (volume, mass, material, density) = weighed(world, &workspace.library, cubic);
        if volume > 0.0 {
            parts.push(json!({
                "name": "(own bodies)", "file": path, "material": material,
                "volume": volume, "mass": mass, "density": density,
            }));
        }
        for p in &placed {
            parts.push(json!({
                "name": p["name"], "file": p["file"], "material": p["material"],
                "volume": p["volume"], "mass": p["mass"], "density": p["density"],
            }));
        }
        // What all of it weighs whose material is known, and what is not
        // weighed (said beside it, not taken as nothing).
        let known: Vec<f64> = parts.iter().filter_map(|p| p["mass"].as_f64()).collect();
        let total = (!known.is_empty()).then(|| known.iter().sum::<f64>());
        let unweighed: Vec<&str> = parts
            .iter()
            .filter(|p| p["mass"].is_null())
            .filter_map(|p| p["name"].as_str())
            .collect();
        for p in &placed {
            let at = &p["pose"]["at"];
            say!(
                say,
                "placed  {} ({}) at {at}, turned {}",
                p["name"].as_str().unwrap_or_default(),
                p["file"].as_str().unwrap_or_default(),
                p["pose"]["euler"],
            );
        }
        for p in &parts {
            match p["mass"].as_f64() {
                Some(kg) => say!(
                    say,
                    "mass    {}: {} g ({}{})",
                    p["name"].as_str().unwrap_or_default(),
                    kg * 1000.0,
                    p["material"].as_str().unwrap_or_default(),
                    p["density"]
                        .as_f64()
                        .map(|d| format!(", {d:.6} kg/m³ from the workspace's material library"))
                        .unwrap_or_default()
                ),
                None => say!(
                    say,
                    "mass    {}: not known: say what it is made of (a material of the library)",
                    p["name"].as_str().unwrap_or_default()
                ),
            }
        }
        if let (Some(total), true) = (total, parts.len() > 1) {
            match unweighed.is_empty() {
                true => say!(say, "mass    in all: {} g", total * 1000.0),
                false => say!(
                    say,
                    "mass    in all: at least {} g ({} not weighed: {})",
                    total * 1000.0,
                    unweighed.len(),
                    unweighed.join(", ")
                ),
            }
        }
        all["unweighed"] = json!(unweighed);
        all["placed"] = json!(placed);
        all["masses"] = json!(parts);
        all["mass"] = json!(total);
        timed("faces, edges and how the bodies are spread");
        if let Some((lo, hi)) = part.extent() {
            all["extent"] = json!([lo.to_array(), hi.to_array()]);
        }
        for (body, volume) in volumes(&part) {
            say!(say, "        {body}: volume {volume}");
        }
        // (`--no-pictures`: the sheets are drawn, the four pictures not.)
        if let (Some(dir), false) = (render, args.iter().any(|a| a == "--no-pictures")) {
            all["pictures"] = json!(pictures(&part, &workspace.library, &dir)?);
            timed("pictures");
        }
        // A picture traced as the Render step traces one, if asked for.
        if let Some(file) = arg(args, "--picture") {
            let size = match arg(args, "--size") {
                Some(size) => {
                    let (w, h) = size
                        .split_once(['x', 'X'])
                        .context("--size is WIDTHxHEIGHT, e.g. 1200x900")?;
                    [w.parse()?, h.parse()?]
                }
                None => [1200, 900],
            };
            let samples = arg(args, "--samples").map_or(Ok(256), |n| n.parse())?;
            let seconds: f64 = arg(args, "--seconds").map_or(Ok(5.0), |n| n.parse())?;
            // (`--from x,y,z`: the way towards the eye, z up;
            // `--framed x,y,z,x,y,z`: the box it is framed on, not the
            // model's own — for the frames of a film of what moves.)
            let numbers = |name: &str, count: usize| -> anyhow::Result<Option<Vec<f32>>> {
                let Some(text) = arg(args, name) else {
                    return Ok(None);
                };
                let all: Vec<f32> = text
                    .split(',')
                    .map(|n| n.trim().parse())
                    .collect::<Result<_, _>>()
                    .with_context(|| format!("{name} is {count} numbers with commas between"))?;
                ensure!(
                    all.len() == count,
                    "{name} is {count} numbers with commas between"
                );
                Ok(Some(all))
            };
            let from =
                numbers("--from", 3)?.map(|n| (glam::Vec3::new(n[0], n[1], n[2]), glam::Vec3::Z));
            let framed = numbers("--framed", 6)?.map(|n| {
                (
                    glam::Vec3::new(n[0], n[1], n[2]),
                    glam::Vec3::new(n[3], n[4], n[5]),
                )
            });
            let passes = traced(
                &part,
                &workspace.library,
                &file,
                size,
                (samples, seconds),
                from,
                framed,
            )?;
            say!(
                say,
                "picture {file}: {}×{}, {passes} samples a pixel",
                size[0],
                size[1]
            );
            if let Some((lo, hi)) = workpiece_ui::preview::bounds(&part, &workspace.library) {
                say!(
                    say,
                    "bounds {:.1},{:.1},{:.1},{:.1},{:.1},{:.1}",
                    lo.x,
                    lo.y,
                    lo.z,
                    hi.x,
                    hi.y,
                    hi.z
                );
            }
            all["picture"] = json!({ "file": file, "size": size, "samples": passes });
            timed("picture");
        }
    }
    say!(say, "{failed} of {} steps failed", ids.len());
    for line in &lint {
        say!(say, "lint    {line}");
    }
    if let Some(report) = report {
        files::write(&report, serde_json::to_string_pretty(&all)? + "\n")?;
    }
    Ok(())
}

/// The folder the part at `path` is in: where the parts it places and
/// its materials are.
fn folder_of(path: &str) -> std::path::PathBuf {
    std::path::Path::new(path)
        .parent()
        .map_or_else(|| ".".into(), std::path::Path::to_path_buf)
}

/// The materials of the folder `dir`: its `materials.json`, or those a
/// library starts with.
pub(crate) fn library_in(dir: &std::path::Path) -> anyhow::Result<workpiece_part::Library> {
    let file = dir.join(workpiece_part::LIBRARY_FILE);
    match files::read_to_string(&file.to_string_lossy()) {
        Ok(text) => workpiece_part::Library::from_text(&text)
            .with_context(|| format!("reading {}", file.display())),
        Err(_) => Ok(workpiece_part::Library::default()),
    }
}

/// A workspace of `part`, at `path`, and of every part it places (and
/// they place), each read from its file beside the file that places it
/// (see [`workpiece_part::file_set`]); with the materials of the folder
/// `part` is in. `part` names what it places as its file does.
pub(crate) fn workspace_of(path: &str, part: Part) -> anyhow::Result<Workspace> {
    let parts = workpiece_part::file_set::read_placed(path, Some(part.read_at(path)), &|_| false)?;
    let mut workspace = Workspace::new(parts);
    workspace.library = library_in(&folder_of(path))?;
    Ok(workspace)
}

/// Has the parts that features of the assembly `part`, at `path`, edit
/// follow it (see [`Workspace::follow`]): each gets its step for a feature
/// that edits it, and loses it where the assembly as it `was` had it edited
/// and no longer does. Those that change are written; they are given with
/// what their steps for the assembly are now.
pub(crate) fn followed(
    path: &str,
    was: Option<Part>,
    part: Part,
) -> anyhow::Result<Vec<(String, String)>> {
    let has = |p: &Part| p.program.iter().any(|op| !op.edits().is_empty());
    if !has(&part) && !was.as_ref().is_some_and(has) {
        return Ok(Vec::new());
    }
    let features: Vec<String> = part.program.iter().map(|op| op.id().to_owned()).collect();
    let mut now = workspace_of(path, part)?;
    // (With the parts only the assembly as it was had; if they are gone
    // since, there is nothing to take out of them.)
    if let Some(Ok(before)) = was.clone().map(|was| workspace_of(path, was)) {
        for (file, part) in before.parts {
            now.parts.entry(file).or_insert(part);
        }
    }
    let before = now.parts.clone();
    now.follow(path, was.map(|was| was.read_at(path)).as_ref());
    for feature in &features {
        now.put_in_missing(path, feature);
    }
    let mut written = Vec::new();
    for (file, part) in &now.parts {
        if file == path || before.get(file) == Some(part) {
            continue;
        }
        files::write(file, part.to_file(file)?)?;
        let steps = part.program.iter().filter(|op| {
            workpiece_part::features::stands_for(op).is_some_and(|f| f.assembly == path)
        });
        let steps: Vec<&str> = steps.map(AnyOperation::id).collect();
        let steps = match steps.is_empty() {
            true => "none".to_owned(),
            false => steps.join(", "),
        };
        written.push((file.clone(), steps));
    }
    Ok(written)
}

/// A cubic unit of a part in `unit`, in cubic metres.
fn cubic_metres(unit: workpiece_core::Unit) -> f64 {
    (unit.millimetres() / 1000.0).powi(3)
}

/// What the solid bodies of `world` itself (not what is placed in it)
/// come to: their volume, their mass in kilograms by what each is made
/// of — the body's own material, else its part's — as `library` has
/// it (none where that is not known), and the names of those
/// materials. `cubic` is a cubic unit of the part, in cubic metres.
fn weighed(
    world: &World,
    library: &workpiece_part::Library,
    cubic: f64,
) -> (f64, Option<f64>, String, Option<f64>) {
    let topo = &world.topo;
    let (mut volume, mut mass, mut known) = (0.0, 0.0, true);
    let mut made_of = std::collections::BTreeSet::new();
    for (id, body) in topo.bodies().iter() {
        if body.kind != BodyKind::Solid || world.is_flat_pattern(id) {
            continue;
        }
        let (Some(name), Ok(solid)) = (topo.name_of(id), workpiece_boolean::read(topo, id)) else {
            continue;
        };
        let v = workpiece_boolean::measure(&solid).volume;
        let material = world.body_look(name).material;
        let density = material
            .as_deref()
            .and_then(|m| library.get(m))
            .map(|m| m.density);
        volume += v;
        match density {
            Some(d) => mass += v * cubic * d,
            None => known = false,
        }
        made_of.insert(material.unwrap_or_else(|| "(none said)".to_owned()));
    }
    let made_of = made_of.into_iter().collect::<Vec<_>>().join(", ");
    // (The density weighed by, kg/m³: the library's for the material
    // named, over all of the bodies.)
    let density = (known && volume > 0.0).then_some(mass / (volume * cubic));
    (volume, known.then_some(mass), made_of, density)
}

/// The parts placed in `world` — the built part at `path` of
/// `workspace` — and in them, in turn: each by where it is (`within`
/// names the placed parts it is in, `at` is where `world` is in the
/// part reported on), with the file it is of, its pose, material,
/// bodies (their faces and edges where they are in the part reported
/// on), volume and mass.
fn placed_parts(
    world: &World,
    path: &str,
    workspace: &Workspace,
    within: &str,
    at: workpiece_core::Pose,
    out: &mut Vec<Value>,
) {
    let program = workspace
        .part(path)
        .map(|p| p.program.as_slice())
        .unwrap_or_default();
    let unit = workspace.part(path).map(|p| p.unit).unwrap_or_default();
    for (name, instance) in &world.instances {
        // The step that placed it: called as it is, or what it is one of
        // (`pattern/2`).
        let placed = program.iter().find_map(|op| {
            let id = op.id();
            let of = name == id || name.strip_prefix(id).is_some_and(|r| r.starts_with('/'));
            op.placed().filter(|_| of)
        });
        let (file, variant) = placed.map_or((String::new(), None), |(f, v)| {
            (f.to_owned(), v.map(str::to_owned))
        });
        let full = if within.is_empty() {
            name.clone()
        } else {
            format!("{within}/{name}")
        };
        let pose = at * instance.pose;
        let unit = workspace.part(&file).map_or(unit, |p| p.unit);
        let (volume, mass, material, density) =
            weighed(&instance.world, &workspace.library, cubic_metres(unit));
        let rotation = pose.rotation();
        out.push(json!({
            "name": full,
            "file": file,
            "variant": variant,
            "pose": {
                "at": pose.translation().to_array(),
                "euler": pose.euler_degrees(),
                "rotation": [rotation.x, rotation.y, rotation.z, rotation.w],
            },
            "fixed": instance.fixed,
            "material": material,
            "volume": volume,
            "mass": mass,
            "density": density,
            "bodies": bodies(&instance.world, pose),
        }));
        placed_parts(&instance.world, &file, workspace, &full, pose, out);
    }
}

/// The solid bodies of `world` with their volumes.
pub(crate) fn volumes(world: &World) -> BTreeMap<String, f64> {
    let topo = &world.topo;
    let mut all = BTreeMap::new();
    for (id, body) in topo.bodies().iter() {
        if body.kind != BodyKind::Solid {
            continue;
        }
        if let (Some(name), Ok(solid)) = (topo.name_of(id), workpiece_boolean::read(topo, id)) {
            all.insert(name.to_owned(), workpiece_boolean::measure(&solid).volume);
        }
    }
    all
}

/// The solid bodies of `world`: how each is spread, and its faces and
/// edges by name with where they are, to pick them by — where `pose`
/// puts them.
pub(crate) fn bodies(world: &World, pose: workpiece_core::Pose) -> Value {
    let topo = &world.topo;
    let mut all = Vec::new();
    let array = |p: Point3| {
        let p = pose.transform_point(p);
        json!([p.x, p.y, p.z])
    };
    let direction = |v: Point3| {
        let v = pose.transform_vector(v);
        json!([v.x, v.y, v.z])
    };
    for (id, body) in topo.bodies().iter() {
        if body.kind != BodyKind::Solid {
            continue;
        }
        let (Some(name), Ok(solid)) = (topo.name_of(id), workpiece_boolean::read(topo, id)) else {
            continue;
        };
        // (Not how its volume is spread: its moments take a fine mesh of
        // every face, far longer than all the rest.)
        let spread = workpiece_boolean::measure(&solid);
        let faces: Vec<Value> = (0..solid.faces.len())
            .filter_map(|f| {
                let face = &solid.faces[f];
                let (on, out) = workpiece_shape::on::middle(&solid, f);
                // (What kind of surface it is, however it was made.)
                use workpiece_shape::known::{Known, known};
                let kind = match known(&face.surface) {
                    Some(Known::Plane { .. }) => "plane",
                    Some(Known::Cylinder { .. }) => "cylinder",
                    Some(Known::Cone { .. }) => "cone",
                    None => "other",
                };
                Some(json!({
                    "name": face.name.as_ref()?,
                    "area": workpiece_boolean::face_area(&solid, f),
                    "middle": array(on),
                    "normal": direction(out),
                    "flat": kind == "plane",
                    "surface": kind,
                }))
            })
            .collect();
        let edges: Vec<Value> = solid
            .edges
            .iter()
            .filter_map(|edge| {
                let (a, b) = edge.range;
                let at = |k: usize| edge.point(a + (b - a) * k as f64 / 16.0);
                let length: f64 = (0..16).map(|k| at(k).distance(at(k + 1))).sum();
                Some(json!({
                    "name": edge.name.as_ref()?,
                    "from": array(at(0)),
                    "to": array(at(16)),
                    "middle": array(at(8)),
                    "length": length,
                    "straight": edge.curve.degree() == 1,
                }))
            })
            .collect();
        let mut one = json!({
            "name": name,
            "volume": spread.volume,
            "centre": array(spread.centre),
            "faces": faces,
            "edges": edges,
        });
        // (Laid out to be drawn, no more of the part.)
        if world.is_flat_pattern(id) {
            one["flat_pattern"] = json!(true);
        }
        all.push(one);
    }
    json!(all)
}

/// The surfaces (sheet bodies) and curves (wire bodies) of `world`
/// itself: of each surface its faces, how many of its edges two of its
/// faces share and how many are free (an edge of one face only), and
/// how many pieces it is in (faces joined through shared edges); of each
/// curve how many edges it has.
pub(crate) fn surfaces_and_curves(world: &World) -> (Value, Value) {
    use std::collections::{BTreeMap, BTreeSet};
    use workpiece_core::world::topo::FaceId;
    let topo = &world.topo;
    let (mut surfaces, mut curves) = (Vec::new(), Vec::new());
    for (id, body) in topo.bodies().iter() {
        let Some(name) = topo.name_of(id) else {
            continue;
        };
        match body.kind {
            BodyKind::Wire => curves.push(json!({
                "name": name,
                "edges": body.free_edges.len(),
            })),
            BodyKind::Sheet | BodyKind::General => {
                let faces = topo.body_faces(id).unwrap_or_default();
                // Of each edge, the faces that use it.
                let mut users: BTreeMap<_, Vec<FaceId>> = BTreeMap::new();
                for &face in &faces {
                    let Some(f) = topo.face(face) else { continue };
                    for &l in &f.loops {
                        let Some(l) = topo.loop_(l) else { continue };
                        for &c in &l.coedges {
                            if let Some(edge) = topo.coedge(c).and_then(|c| c.edge_id()) {
                                users.entry(edge).or_default().push(face);
                            }
                        }
                    }
                }
                let shared = users.values().filter(|u| u.len() >= 2).count();
                let free = users.values().filter(|u| u.len() == 1).count();
                // Pieces: faces joined by the edges they share.
                let mut piece: BTreeMap<FaceId, usize> =
                    faces.iter().enumerate().map(|(i, f)| (*f, i)).collect();
                let mut changed = true;
                while changed {
                    changed = false;
                    for u in users.values().filter(|u| u.len() >= 2) {
                        let least = u.iter().map(|f| piece[f]).min().unwrap_or(0);
                        for f in u {
                            if piece[f] != least {
                                piece.insert(*f, least);
                                changed = true;
                            }
                        }
                    }
                }
                let pieces: BTreeSet<usize> = piece.values().copied().collect();
                surfaces.push(json!({
                    "name": name,
                    "faces": faces.len(),
                    "shared_edges": shared,
                    "free_edges": free,
                    "pieces": pieces.len(),
                }));
            }
            BodyKind::Solid => {}
        }
    }
    (json!(surfaces), json!(curves))
}

/// The step at `n` of `part`'s steps: of its program, then (past its
/// end) of its outputs.
fn step_at(part: &workpiece_part::Part, n: usize) -> &AnyOperation {
    part.steps().nth(n).expect("a step of the part")
}

/// The same, to change it.
fn step_at_mut(part: &mut workpiece_part::Part, n: usize) -> &mut AnyOperation {
    part.steps_mut().nth(n).expect("a step of the part")
}
