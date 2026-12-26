//! What the `workpiece` command line does, as a library: the command
//! line (`hosts/cli`) runs it on the disk, and the application in a
//! browser (`hosts/app`) runs the same commands on the files it keeps in
//! memory, for the Python layer running in the page.
//!
//! `workpiece make recipe.json -o part.wpc [--report report.json]
//! [--render dir]` makes a part of a recipe — its steps said compactly,
//! sketches by named points and curves with their constraints and
//! dimensions, every other step by its kind and the arguments that are
//! not as by default — solves its sketches, builds it step by step, and
//! says what came of it: which steps failed and why, what every sketch
//! can still do, the bodies and their volumes after every step, the
//! faces and edges of the result by name, and what in it does not look
//! like a person made it. `workpiece report part.wpc` says the same of a
//! part there is; `workpiece kinds` lists the kinds of steps with their
//! arguments as by default.
//!
//! Every file is read and written through [`workpiece_core::files`]: on
//! disk natively, in memory in a browser.

use std::collections::BTreeMap;

use anyhow::{Context, bail};
use serde_json::{Value, json};
use workpiece_core::files;
use workpiece_part::Part;

/// Says a line of what a command prints: `say!(say, "{x}")`.
macro_rules! say {
    ($say:expr, $($what:tt)*) => {
        $say(&format!($($what)*))
    };
}

mod inventory;
mod merge;
mod overlap;
mod picture;
#[cfg(not(target_arch = "wasm32"))]
pub mod program;
mod recipe;
mod report;
#[cfg(test)]
mod tests;
mod touching;

pub use picture::{picture, picture_of_part, side};
pub use recipe::{extended, kinds};
use {
    recipe::defaults, recipe::disk_cache, recipe::made, report::Layout, report::library_in,
    report::said, report::workspace_of,
};

/// The parts of the library whose name has all of `words`, a line each:
/// kind and size as a step says them, what they are, and under each its
/// ports with their pins. A kind made in many lengths is told once a
/// size.
fn library(words: &[String], say: &dyn Fn(&str)) {
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut last = None;
    for entry in workpiece_ops_standard::catalogue() {
        if last == Some((entry.kind, entry.size)) {
            continue;
        }
        last = Some((entry.kind, entry.size));
        let name = entry.kind.name();
        let label = entry.label();
        let all = format!("{name} {label}").to_lowercase();
        if !words.iter().all(|w| all.contains(w.as_str())) {
            continue;
        }
        say!(say, "{name} {:?}  {label}", entry.size);
        for (port, has) in workpiece_ops_standard::ports_of(entry.kind, entry.size) {
            let pins: Vec<String> = has.pins.iter().map(|p| p.words()).collect();
            say!(
                say,
                "    port {port:?}: {}; pins {}",
                has.connector,
                pins.join(", ")
            );
        }
    }
}

/// Runs the command line `args` (without the program's name): each line
/// it prints is handed to `say` as it is printed. An error is what the
/// command line prints as `error: ...` and exits 1 for.
pub fn command(args: &[String], say: &dyn Fn(&str)) -> anyhow::Result<()> {
    let flag = |name: &str| {
        let at = args.iter().position(|a| a == name)?;
        args.get(at + 1).cloned()
    };
    match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            say!(say, "workpiece {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h" | "help") => {
            say!(say, "workpiece {}\n\n{USAGE}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("kinds") => {
            say!(say, "{}", serde_json::to_string_pretty(&defaults())?);
            Ok(())
        }
        Some("library") => {
            library(&args[1..], say);
            Ok(())
        }
        Some("materials") => {
            // The materials of a folder (its library file, or those a
            // library starts with): what is added to it is written back.
            let dir = std::path::PathBuf::from(flag("--in").unwrap_or_else(|| ".".to_owned()));
            say!(
                say,
                "{}",
                library_in(&dir)?.to_text()?.trim_end_matches('\n')
            );
            Ok(())
        }
        Some("make") => {
            let from = args.get(1).context("which recipe?")?;
            let recipe: Value = serde_json::from_str(&files::read_to_string(from)?)?;
            let out = flag("-o").context("where to (-o part.wpc)?")?;
            let (mut part, names) = made(&recipe, &out)?;
            // The drawings as the file has them, worked on by hand
            // perhaps: what was changed there stays (`--fresh-layout`:
            // all of it as the recipe says).
            let before = match args.iter().any(|a| a == "--fresh-layout") {
                true => BTreeMap::new(),
                // (`--over file`: the part as it was before a script
                // that builds it step by step first wrote it.)
                false => merge::before(&flag("--over").unwrap_or_else(|| out.clone())),
            };
            let mut told: BTreeMap<String, merge::Told> = BTreeMap::new();
            let mut scripts: BTreeMap<String, Value> = BTreeMap::new();
            for op in &mut part.outputs {
                let Some(drawing) = op.downcast_mut::<workpiece_ops_drawing::Drawing>() else {
                    continue;
                };
                scripts.insert(drawing.id.clone(), merge::said_by_script(&drawing.args));
                let on_sheet = |sheet: &workpiece_ops_drawing::Sheet| -> Vec<String> {
                    sheet.notes.iter().map(|n| n.note.clone()).collect()
                };
                let theirs_notes = on_sheet(&drawing.args);
                if let Some(was) = before.get(&drawing.id) {
                    let one = told.entry(drawing.id.clone()).or_default();
                    drawing.args = merge::sheet(was, &drawing.args, one);
                }
                // (Of a sheet whose dimensions the recipe places one by
                // one; one that places all that is said is told below.)
                drawing.args.scripted = Some(merge::scripted(
                    &scripts[&drawing.id],
                    &theirs_notes,
                    &drawing.args.left_off,
                    &Value::Null,
                ));
            }
            // A drawing made by hand in the file, which the recipe
            // knows nothing of, stays (one the recipe made before and
            // makes no more is gone).
            let old = files::read_to_string(&flag("--over").unwrap_or_else(|| out.clone())).ok();
            let old = old.filter(|_| !args.iter().any(|a| a == "--fresh-layout"));
            if let Some(old) = old.and_then(|t| Part::from_text(&t).ok()) {
                for op in old.outputs {
                    let by_hand = op
                        .downcast_ref::<workpiece_ops_drawing::Drawing>()
                        .is_some_and(|d| d.args.scripted.is_none());
                    if by_hand && part.operation(op.id()).is_none() {
                        say!(say, "drawing {}: made by hand, kept", op.id());
                        part.outputs.push(op);
                    }
                }
            }
            if before.is_empty() {
                told.clear();
            }
            let layout = Layout {
                before,
                told,
                scripts,
            };
            let was = files::read_to_string(&flag("--over").unwrap_or_else(|| out.clone())).ok();
            let was = was.and_then(|t| Part::from_text(&t).ok());
            files::write(&out, part.to_text()?)?;
            // The parts its features edit have their steps for them.
            for (file, steps) in report::followed(&out, was, part.clone())? {
                say!(say, "{file}: written with its steps for {out}: {steps}");
            }
            // The drawings that are to show all that is said of the model.
            let all_notes: BTreeMap<String, Value> = recipe["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["place_notes"].as_bool() == Some(true))
                .filter_map(|s| Some((s["id"].as_str()?.to_owned(), s.clone())))
                .collect();
            said(&out, part, &names, &all_notes, &layout, args, say, true)
        }
        Some(command @ ("step" | "export")) => {
            // A part's solids as a file for other programs, in its unit:
            // by the ending of the file's name a STEP file (AP214; what
            // a shop that makes it reads, and what `step` always
            // writes), an IGES file, or a mesh (STL, 3MF, OBJ, PLY, OFF,
            // glTF, AMF, VRML, X3D, COLLADA, USD).
            let path = args.get(1).context("which part?")?;
            let out = flag("-o").context("where to (-o part.step)?")?;
            let part = Part::from_text(&files::read_to_string(path)?)?;
            let unit = part.unit;
            let workspace = std::sync::Arc::new(workspace_of(path, part)?);
            let engine = engine();
            if let Some(folder) = disk_cache(path) {
                engine.keep_on_disk_after(folder, 0.5);
            }
            let cancel = workpiece_part::Cancel::new();
            let world = engine
                .build(&workspace, path, None, &|_| true, &cancel)
                .map(|built| built.world)?;
            // (Without its flat patterns.)
            let world = world.part();
            let lower = out.to_ascii_lowercase();
            let exact = command == "step"
                || lower.ends_with(".step")
                || lower.ends_with(".stp")
                || workpiece_ops_step::is_iges(&out);
            let file: Vec<u8> = if exact {
                // The faces as they are: of the part's own solids.
                let topo = &world.topo;
                let mut bodies = Vec::new();
                for (id, body) in topo.bodies().iter() {
                    if body.kind != workpiece_core::world::topo::BodyKind::Solid {
                        continue;
                    }
                    if let Ok(solid) = workpiece_boolean::read(topo, id) {
                        bodies.push((topo.name_of(id).unwrap_or("body").to_owned(), solid));
                    }
                }
                anyhow::ensure!(
                    !bodies.is_empty(),
                    "{path} has no solid of its own to write{}",
                    if world.instances.is_empty() {
                        ""
                    } else {
                        " (the parts placed in it are written as a mesh, like .stl or .glb, or each from its own file)"
                    }
                );
                let name = std::path::Path::new(path)
                    .file_stem()
                    .map_or_else(|| "part".to_owned(), |n| n.to_string_lossy().into_owned());
                if workpiece_ops_step::is_iges(&out) && command != "step" {
                    workpiece_ops_step::export_iges(&name, &bodies, unit)?.into()
                } else {
                    workpiece_ops_step::export(&name, &bodies, unit)?.into()
                }
            } else {
                // A mesh: of the part's solids and of what is placed in it.
                let file = workpiece_rasterize::mesh_files::file(&world, unit, &out).with_context(|| {
                    format!(
                        "{out}: no kind of file is known by that ending; there are .step, .igs, {}",
                        workpiece_rasterize::mesh_files::ENDINGS.join(", ")
                    )
                })?;
                anyhow::ensure!(
                    workpiece_rasterize::mesh_files::has_solids(&world),
                    "{path} has no solid to write"
                );
                file
            };
            let size = file.len();
            files::write(&out, file)?;
            say!(say, "{out}: {size} bytes");
            Ok(())
        }
        Some("facets") => {
            // How finely each face is cut into triangles: its name, its
            // triangles, and how many different normals they have (the
            // facets a round face shows).
            let path = args.get(1).context("which part?")?;
            let part = Part::from_text(&files::read_to_string(path)?)?;
            let workspace = std::sync::Arc::new(workspace_of(path, part)?);
            let engine = engine();
            let cancel = workpiece_part::Cancel::new();
            let world = engine
                .build(&workspace, path, None, &|_| true, &cancel)
                .map(|built| built.world)?;
            let topo = &world.topo;
            let faces = workpiece_rasterize::tessellate::Faces::of(topo);
            for (body, _) in topo.bodies().iter() {
                for face in topo.body_faces(body).unwrap_or_default() {
                    let Some(mesh) = faces.face(face) else {
                        continue;
                    };
                    let mut normals: Vec<[i64; 3]> = mesh
                        .triangles
                        .iter()
                        .map(|(p, _)| {
                            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
                            [n.x, n.y, n.z].map(|c| (c * 1e4).round() as i64)
                        })
                        .collect();
                    normals.sort_unstable();
                    normals.dedup();
                    say!(
                        say,
                        "{}  {} triangles, {} facets",
                        topo.name_of(face).unwrap_or("?"),
                        mesh.triangles.len(),
                        normals.len()
                    );
                }
            }
            Ok(())
        }
        Some("overlaps") => {
            // The parts of an assembly that stand in one another where
            // they are placed.
            let path = args.get(1).context("which part?")?;
            let part = Part::from_text(&files::read_to_string(path)?)?;
            let workspace = std::sync::Arc::new(workspace_of(path, part)?);
            let engine = engine();
            if let Some(folder) = disk_cache(path) {
                engine.keep_on_disk_after(folder, 0.5);
            }
            let cancel = workpiece_part::Cancel::new();
            let world = engine
                .build(&workspace, path, None, &|_| true, &cancel)
                .map(|built| built.world)?;
            let margin = flag("--margin")
                .and_then(|m| m.parse().ok())
                .unwrap_or(0.05);
            let found = overlap::overlaps(&world.part(), margin);
            for o in &found {
                say!(
                    say,
                    "overlap {} stands in {} ({} points, at [{:.1}, {:.1}, {:.1}])",
                    o.a,
                    o.b,
                    o.points,
                    o.at.x,
                    o.at.y,
                    o.at.z
                );
            }
            say!(
                say,
                "overlaps {path}: {} pair(s) deeper than {margin}",
                found.len()
            );
            if let Some(out) = flag("--json") {
                let all: Vec<Value> = found
                    .iter()
                    .map(|o| json!({"a": o.a, "b": o.b, "points": o.points, "at": [o.at.x, o.at.y, o.at.z]}))
                    .collect();
                files::write(&out, serde_json::to_string_pretty(&all)?)?;
            }
            Ok(())
        }
        Some("touching") => {
            // The mates that would hold placed parts where they are.
            let path = args.get(1).context("which part?")?;
            let asked = args
                .get(2)
                .context("which placed parts? their names, or [{part, onto, free, joint}]")?;
            let part = Part::from_text(&files::read_to_string(path)?)?;
            let workspace = std::sync::Arc::new(workspace_of(path, part)?);
            let engine = engine();
            if let Some(folder) = disk_cache(path) {
                engine.keep_on_disk_after(folder, 0.5);
            }
            let cancel = workpiece_part::Cancel::new();
            let world = engine
                .build(&workspace, path, None, &|_| true, &cancel)
                .map(|built| built.world)?;
            let all = touching::touching(&world.part(), &touching::asked(asked)?)?;
            for found in &all {
                say!(say, "{found}");
            }
            if let Some(out) = flag("--json") {
                files::write(&out, serde_json::to_string_pretty(&all)?)?;
            }
            Ok(())
        }
        Some("check") => {
            // The ways the assembly instructions' parts go in, and what
            // they go through where they cannot get in without: quick,
            // to iterate on (no drawings are laid out, no film drawn).
            let path = args.get(1).context("which part?")?;
            let part = Part::from_text(&files::read_to_string(path)?)?;
            let workspace = std::sync::Arc::new(workspace_of(path, part.clone())?);
            let engine = engine();
            if let Some(folder) = disk_cache(path) {
                engine.keep_on_disk_after(folder, 0.5);
            }
            let cancel = workpiece_part::Cancel::new();
            let started = web_time::Instant::now();
            let mut all = Vec::new();
            let mut clashing = 0usize;
            let mut times = [0.0f64; 3];
            let only: Option<Vec<String>> =
                flag("--step").map(|s| s.split(',').map(|n| n.trim().to_string()).collect());
            for op in &part.outputs {
                let Some(step) = op.downcast_ref::<workpiece_ops_drawing::Instructions>() else {
                    continue;
                };
                let t0 = web_time::Instant::now();
                // (Of the part its whole program makes, as every output.)
                let world = engine
                    .build(&workspace, path, None, &|_| true, &cancel)
                    .map(|built| built.world)?;
                let facts = workspace.facts(path);
                let t1 = web_time::Instant::now();
                let mut steps = step.args.film_steps(&world, &facts, false);
                times[0] += (t1 - t0).as_secs_f64();
                times[1] += t1.elapsed().as_secs_f64();
                // (Only the steps asked for, by their numbers: quicker.)
                if let Some(only) = &only {
                    steps.retain(|s| {
                        let number = s.caption.split_whitespace().next().unwrap_or("");
                        only.iter().any(|o| o == number)
                    });
                }
                let t2 = web_time::Instant::now();
                let checked = workpiece_ops_drawing::video::check(&steps);
                times[2] += t2.elapsed().as_secs_f64();
                for (caption, ways) in checked {
                    for way in &ways {
                        let how = if way.said { "its way" } else { "found" };
                        let first = way.path.first().copied().unwrap_or_default();
                        if way.clashes.is_empty() {
                            continue;
                        }
                        clashing += 1;
                        let through: Vec<String> = way
                            .clashes
                            .iter()
                            .map(|c| {
                                let with = if c.with.is_empty() {
                                    "the assembly's own body"
                                } else {
                                    c.with.as_str()
                                };
                                format!("{with} ({} points)", c.points)
                            })
                            .collect();
                        say!(
                            say,
                            "clash   {caption}: {} ({how}, from [{:.0}, {:.0}, {:.0}]) goes through {}",
                            way.part,
                            first.x,
                            first.y,
                            first.z,
                            through.join(", ")
                        );
                    }
                    all.push(json!({
                        "step": caption,
                        "parts": ways.iter().map(|w| json!({
                            "part": w.part,
                            "said": w.said,
                            "path": w.path.iter().map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>(),
                            "clashes": w.clashes.iter().map(|c| json!({"with": c.with, "points": c.points})).collect::<Vec<_>>(),
                        })).collect::<Vec<_>>(),
                    }));
                }
            }
            let parts: usize = all
                .iter()
                .map(|s| s["parts"].as_array().map_or(0, Vec::len))
                .sum();
            say!(
                say,
                "check {path}: {} steps, {parts} parts placed, {clashing} go through something ({:.1} s: built {:.1}, steps {:.1}, ways {:.1})",
                all.len(),
                started.elapsed().as_secs_f64(),
                times[0],
                times[1],
                times[2]
            );
            if let Some(out) = flag("--json") {
                files::write(&out, serde_json::to_string_pretty(&all)?)?;
            }
            if clashing > 0 {
                anyhow::bail!("{clashing} parts go through something on their way in");
            }
            Ok(())
        }
        Some("report") => {
            let path = args.get(1).context("which part?")?;
            let part = Part::from_text(&files::read_to_string(path)?)?;
            said(
                path,
                part,
                &BTreeMap::new(),
                &BTreeMap::new(),
                &Layout::default(),
                args,
                say,
                false,
            )
        }
        _ => bail!("{USAGE}"),
    }
}

/// Whether one engine is kept for every command of this process (see
/// [`keep_engine`]).
static KEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From now on every command of this process builds with one engine,
/// which keeps what it built: a part built again with a step more runs
/// that step only. For a program that serves many commands (`workpiece
/// serve`); a command run by itself has nothing to keep.
pub fn keep_engine() {
    KEPT.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The engine a command builds with: the process's one, if it is kept.
fn engine() -> workpiece_part::Engine {
    static ENGINE: std::sync::OnceLock<workpiece_part::Engine> = std::sync::OnceLock::new();
    if KEPT.load(std::sync::atomic::Ordering::Relaxed) {
        ENGINE.get_or_init(workpiece_part::Engine::inline).clone()
    } else {
        workpiece_part::Engine::inline()
    }
}

/// What the command line says of itself.
pub const USAGE: &str = "usage:
  workpiece make recipe.json -o part.wpc [--report r.json] [--render dir [--no-pictures]] [--times]
                  [--fresh-layout | --over was.wpc]  (a drawing of the file that is there, or of was.wpc,
                                                     keeps what was changed by hand; --fresh-layout: nothing of it)
                  [--picture file.png [--size 1200x900] [--samples 256] [--seconds 5]]
  workpiece report part.wpc [--report r.json] [--render dir]
  workpiece step part.wpc -o part.step  its solids as a STEP file (AP214)
  workpiece export part.wpc -o part.stl its solids as the file the name's ending says: .step, .igs, or a mesh
                                       (.stl, .3mf, .obj, .ply, .off, .glb, .gltf, .amf, .wrl, .x3d, .dae, .usda)
  workpiece report part.wpc --video film.mp4  its assembly instructions as a film (needs ffmpeg)
  workpiece check part.wpc [--step 12,2.1] [--json ways.json]  the ways its instructions' parts go in: what they go through
  workpiece overlaps asm.wpc [--margin 0.05] [--json out.json]  the placed parts that stand in one another
  workpiece touching asm.wpc screw,plate [--json out.json]  the mates that would hold these placed parts where they are
  workpiece kinds                      the kinds of steps, with their arguments as by default
  workpiece library [words]            the standard parts that have all these words, with their ports
  workpiece materials [--in folder]
  workpiece serve                      commands read from standard input, a line of JSON each, on one engine
  workpiece mcp                        the Model Context Protocol on standard input and output, for an agent:
                                       the Workpiece application's window is the server (started if it does not run)
  workpiece --version";

/// The value given after `name` on the command line, if it is given.
fn arg(args: &[String], name: &str) -> Option<String> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1).cloned()
}
