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
use workpiece_ops_sketch::SketchArgs;

use anyhow::{Context, bail, ensure};
use serde_json::{Value, json};
use workpiece_core::files;
use workpiece_core::math::{Axis, Point2, Point3};
use workpiece_core::world::topo::BodyKind;
use workpiece_core::{Reference, World};
use workpiece_ops_sketch::{Kind, Shape, Sketch, SketchAxis};
use workpiece_part::{AnyOperation, Part, Workspace, registry};

mod inventory;
mod merge;
mod overlap;
#[cfg(not(target_arch = "wasm32"))]
pub mod program;
#[cfg(test)]
mod tests;

/// Says a line of what a command prints: `say!(say, "{x}")`.
macro_rules! say {
    ($say:expr, $($what:tt)*) => {
        $say(&format!($($what)*))
    };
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
            for op in &mut part.program {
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
                for op in old.program {
                    let by_hand = op
                        .downcast_ref::<workpiece_ops_drawing::Drawing>()
                        .is_some_and(|d| d.args.scripted.is_none());
                    if by_hand && !part.program.iter().any(|o| o.id() == op.id()) {
                        say!(say, "drawing {}: made by hand, kept", op.id());
                        part.program.push(op);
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
            files::write(&out, part.to_text()?)?;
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
            for (body, _) in topo.bodies().iter() {
                for face in topo.body_faces(body).unwrap_or_default() {
                    let Some(mesh) = workpiece_rasterize::tessellate::face(topo, face) else {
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
            let found = overlap::overlaps(&world, margin);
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
            for (n, op) in part.program.iter().enumerate() {
                let Some(step) = op.downcast_ref::<workpiece_ops_drawing::Instructions>() else {
                    continue;
                };
                let t0 = web_time::Instant::now();
                let world = engine
                    .build(&workspace, path, None, &|i| i <= n, &cancel)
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
  workpiece kinds                      the kinds of steps, with their arguments as by default
  workpiece materials [--in folder]
  workpiece serve                      commands read from standard input, a line of JSON each, on one engine
  workpiece mcp                        the Model Context Protocol on standard input and output, for an agent:
                                       the Workpiece application's window is the server (started if it does not run)
  workpiece --version";

/// The assembly instructions `args` of `world` as a film, written to
/// `out` (an .mp4, by ffmpeg, which has to be on the PATH): each step's
/// parts coming in, their captions under the picture.
#[cfg(not(target_arch = "wasm32"))]
fn film(
    args: &workpiece_ops_drawing::InstructionsArgs,
    world: &workpiece_core::World,
    facts: &workpiece_core::operation::Facts,
    out: &str,
    say: &dyn Fn(&str),
) -> anyhow::Result<()> {
    use std::io::Write;
    let how = workpiece_ops_drawing::video::Film::default();
    let steps = args.film_steps(world, facts, true);
    let frames = std::env::temp_dir().join(format!("workpiece-film-{}.rgb", std::process::id()));
    let mut file = std::io::BufWriter::new(std::fs::File::create(&frames)?);
    let started = web_time::Instant::now();
    let mut count = 0usize;
    let (said, ways) = workpiece_ops_drawing::video::film(&steps, &how, &mut |rgb| {
        let _ = file.write_all(rgb);
        count += 1;
    });
    file.flush()?;
    drop(file);
    // The captions, as subtitles burnt into the picture (an ASS file, so
    // that they stand where they are put, in the frame's own pixels).
    let subs = std::env::temp_dir().join(format!("workpiece-film-{}.ass", std::process::id()));
    let time = |frame: usize| {
        let cs = frame as u64 * 100 / u64::from(how.fps);
        format!(
            "{}:{:02}:{:02}.{:02}",
            cs / 360_000,
            cs / 6000 % 60,
            cs / 100 % 60,
            cs % 100
        )
    };
    let mut text = format!(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: {}\nPlayResY: {}\nWrapStyle: 2\n\n\
         [V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, OutlineColour, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV\n\
         Style: Step,DejaVu Sans,{},&H00262420,&H00FFFFFF,1,0,0,7,{},{},{}\n\n\
         [Events]\nFormat: Layer, Start, End, Style, Text\n",
        how.width,
        how.height,
        how.band * 4 / 10,
        how.band / 2,
        how.band / 2,
        how.band * 3 / 10
    );
    for s in &said {
        let line = s.text.replace(['\n', '{', '}'], " ");
        text += &format!("Dialogue: 0,{},{},Step,{line}\n", time(s.from), time(s.to));
    }
    std::fs::write(&subs, text)?;
    let filter = format!(
        "ass='{}'",
        subs.display()
            .to_string()
            .replace('\\', "/")
            .replace(':', "\\:")
    );
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
        ])
        .arg(format!("{}x{}", how.width, how.height))
        .args(["-r", &how.fps.to_string(), "-i"])
        .arg(&frames)
        .args([
            "-vf",
            &filter,
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "22",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(out)
        .status()
        .context("running ffmpeg (is it on the PATH?)")?;
    let _ = std::fs::remove_file(&frames);
    let _ = std::fs::remove_file(&subs);
    anyhow::ensure!(status.success(), "ffmpeg could not write {out}");
    let clashing: Vec<String> = ways
        .iter()
        .flat_map(|(caption, ways)| {
            ways.iter()
                .filter(|w| !w.clashes.is_empty())
                .map(move |w| format!("{caption}: {}", w.part))
        })
        .collect();
    if !clashing.is_empty() {
        say!(
            say,
            "film {out}: {} parts go through something on their way in (workpiece check says what): {}",
            clashing.len(),
            clashing.join("; ")
        );
    }
    say!(
        say,
        "film {out}: {} steps, {count} frames ({:.1} s) in {:.1} s",
        steps.len(),
        count as f64 / f64::from(how.fps),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

/// Every kind of step a tool makes, as the tool makes it: what its
/// arguments are when nothing else is said.
fn defaults() -> BTreeMap<String, Value> {
    let world = World::new();
    let mut all = BTreeMap::new();
    for tool in registry().tools() {
        let context = workpiece_core::registry::ToolContext {
            fresh_id: &|name| name.to_owned(),
            world: &world,
            unit: workpiece_core::Unit::default(),
            selection: &[],
            shared: &std::collections::BTreeMap::new(),
        };
        let made: AnyOperation = (tool.make)(&context);
        if let Ok(Value::Object(map)) = serde_json::to_value(&made) {
            for (kind, value) in map {
                all.entry(kind).or_insert(value);
            }
        }
    }
    all
}

/// `over` laid over `under`: objects field by field, anything else
/// whole.
fn overlaid(under: &mut Value, over: &Value) {
    match (under, over) {
        (Value::Object(under), Value::Object(over)) => {
            for (key, value) in over {
                overlaid(under.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        (under, over) => *under = over.clone(),
    }
}

/// Fails if a step's `given` arguments name one its kind does not have:
/// an argument that is silently dropped makes a part other than the one
/// meant. The arguments a kind has are those it is by default and those
/// it says when made (a few are left out of its saying while they are
/// empty, so an empty value is let by). Only the arguments themselves
/// are checked, not what lies inside them (an enum's variants, a map).
fn refuse_unknown(
    n: usize,
    kind: &str,
    id: &str,
    given: &serde_json::Map<String, Value>,
    default: &Value,
    made: &AnyOperation,
) -> anyhow::Result<()> {
    let mut valid: std::collections::BTreeSet<String> = default
        .as_object()
        .map(|d| d.keys().cloned().collect())
        .unwrap_or_default();
    if let Ok(Value::Object(said)) = serde_json::to_value(made)
        && let Some(Value::Object(args)) = said.values().next().map(|v| &v["args"])
    {
        valid.extend(args.keys().cloned());
    }
    let empty = |v: &Value| match v {
        Value::Null | Value::Bool(false) => true,
        Value::Array(a) => a.is_empty(),
        Value::String(t) => t.is_empty(),
        _ => false,
    };
    for (key, value) in given {
        ensure!(
            valid.contains(key) || empty(value),
            "step {n} ({kind} {id}): {kind} has no argument {key:?}; its arguments are: {}",
            valid.iter().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    Ok(())
}

/// The names a recipe gave the points and curves of each sketch, by
/// their ids in it.
type Names = BTreeMap<String, Named>;

/// The names of a sketch's points and of its curves, by their ids.
pub(crate) type Named = (
    BTreeMap<u32, String>,
    BTreeMap<u32, String>,
    BTreeMap<u32, String>,
    BTreeMap<String, Value>,
);

/// Where builds are kept on disk for the part at `path`: in the user's
/// cache that every project shares, as the app keeps them (see
/// [`workpiece_part::shared_cache`]: `WORKPIECE_CACHE` says another
/// folder, or `off` for none); where the system names no such folder,
/// in `.workpiece/cache` beside the part.
fn disk_cache(path: &str) -> Option<std::path::PathBuf> {
    if std::env::var("WORKPIECE_CACHE").is_ok_and(|v| v == "off") {
        return None;
    }
    workpiece_part::shared_cache().or_else(|| {
        let folder = std::path::Path::new(path)
            .parent()
            .unwrap_or(std::path::Path::new("."));
        Some(folder.join(".workpiece").join("cache"))
    })
}

/// The part a recipe says, with its sketches solved; `path` is where
/// it is to be written: the folder it is in is what every build on the
/// way is made in (the parts it places, its materials).
fn made(recipe: &Value, path: &str) -> anyhow::Result<(Part, Names)> {
    made_after(None, recipe, path)
}

/// The kinds of steps there are, each with its arguments as by default
/// (what `workpiece kinds` prints).
pub fn kinds() -> BTreeMap<String, Value> {
    defaults()
}

/// `part` with steps added at its end, said as a recipe says them
/// (`steps`: a list of `{"sketch": {...}}` and `{"op": kind, "id": name,
/// "args": {...}}`). `path`: the part's file, for what its steps refer
/// to beside it. What an agent adds to the part that is open.
pub fn extended(part: &Part, steps: &Value, path: &str) -> anyhow::Result<Part> {
    Ok(made_after(Some(part), &json!({ "steps": steps }), path)?.0)
}

/// [`made`], as more steps of `base` (a part that is there already,
/// which stays what it is in all else).
fn made_after(base: Option<&Part>, recipe: &Value, path: &str) -> anyhow::Result<(Part, Names)> {
    let defaults = defaults();
    let mut program = base.map(|part| part.program.clone()).unwrap_or_default();
    let mut names = Names::new();
    let mut poses: Vec<(String, workpiece_core::Pose)> = Vec::new();
    let steps = recipe["steps"].as_array().context("a recipe has steps")?;
    // (One engine for what sketches project from: what is built for one
    // is not built again for the next.)
    let engine = engine();
    let cancel = workpiece_part::Cancel::new();
    for (n, step) in steps.iter().enumerate() {
        let made = if let Some(sketch) = step.get("sketch") {
            // What it projects of the model is of the model as the steps
            // before it leave it.
            let world = match sketch.get("project").and_then(Value::as_object) {
                Some(wanted) if !wanted.is_empty() => {
                    let mut so_far = Part::new(program.clone());
                    for (id, pose) in &poses {
                        so_far
                            .cache
                            .replace(id, workpiece_ops_instances::assembly::kept(pose));
                    }
                    let workspace = workspace_of(path, so_far)?;
                    Some(
                        engine
                            .build(
                                &std::sync::Arc::new(workspace),
                                path,
                                None,
                                &|_| true,
                                &cancel,
                            )
                            .map(|built| built.world)
                            .with_context(|| format!("step {n}: building what it projects from"))?,
                    )
                }
                _ => None,
            };
            let (sketch, named) = sketched(sketch, world.as_deref())
                .with_context(|| format!("step {n}, a sketch"))?;
            names.insert(sketch.id.clone(), named);
            AnyOperation::from(sketch)
        } else {
            let kind = step["op"]
                .as_str()
                .with_context(|| format!("step {n}: \"op\" or \"sketch\""))?;
            let id = step["id"]
                .as_str()
                .with_context(|| format!("step {n}: its \"id\""))?;
            let mut value = defaults
                .get(kind)
                .cloned()
                .unwrap_or_else(|| json!({ "args": {} }));
            value["id"] = json!(id);
            let by_default = value["args"].clone();
            if let Some(args) = step.get("args") {
                overlaid(&mut value["args"], args);
            }
            by_sketch_names(&mut value["args"], &names);
            let load = registry()
                .kinds()
                .find(|k| k.name == kind)
                .with_context(|| {
                    format!("step {n}: there is no kind of step {kind:?} (see `workpiece kinds`)")
                })?
                .load;
            if let Some(pose) = step.get("pose").filter(|p| !p.is_null()) {
                // Where a part it places is put (for one held "Fixed" or
                // "Free"): kept where the app keeps it, in the cache.
                poses.push((
                    id.to_owned(),
                    pose_of(pose).with_context(|| format!("step {n} ({id}): its pose"))?,
                ));
            }
            let made = load(value.clone())
                .with_context(|| format!("step {n} ({kind} {id}): its arguments"))?;
            if let Some(given) = step.get("args").and_then(Value::as_object) {
                refuse_unknown(n, kind, id, given, &by_default, &made)?;
            }
            made
        };
        program.push(made);
    }
    // Two steps of one name: what refers to the name would mean either.
    let mut taken = std::collections::BTreeSet::new();
    for op in &program {
        ensure!(
            taken.insert(op.id().to_owned()),
            "two steps are called {:?}: every step (sketches too) needs a name of its own",
            op.id()
        );
    }
    let mut part = match base {
        Some(base) => {
            let mut part = base.clone();
            part.program = program;
            part
        }
        None => Part::new(program),
    };
    if let Some(unit) = recipe.get("unit").filter(|u| !u.is_null()) {
        part.unit = serde_json::from_value(unit.clone()).context("the unit")?;
    }
    if base.is_none() || recipe["material"].is_string() {
        part.material = recipe["material"].as_str().map(str::to_owned);
    }
    // (What the part says of itself: its title, ...)
    for (key, value) in recipe["properties"].as_object().into_iter().flatten() {
        if let Some(value) = value.as_str() {
            part.properties.insert(key.clone(), value.to_owned());
        }
    }
    for (id, pose) in poses {
        part.cache
            .replace(&id, workpiece_ops_instances::assembly::kept(&pose));
    }
    Ok((part, names))
}

/// `value` with each datum a recipe names by a sketch's name for one of
/// its curves (`{"Datum": "sketch1/axis"}`, a rotation axis drawn in it)
/// named as the sketch names the datum it makes of it (`sketch1/e7`).
fn by_sketch_names(value: &mut Value, names: &Names) {
    match value {
        Value::Object(map) => {
            if let (1, Some(Value::String(name))) = (map.len(), map.get_mut("Datum"))
                && let Some((sketch, curve)) = name.split_once('/')
                && let Some(id) = names
                    .get(sketch)
                    .and_then(|named| named.1.iter().find(|(_, n)| *n == curve))
                    .map(|(id, _)| *id)
            {
                *name = format!("{sketch}/e{id}");
            }
            for inner in map.values_mut() {
                by_sketch_names(inner, names);
            }
        }
        Value::Array(all) => {
            for inner in all {
                by_sketch_names(inner, names);
            }
        }
        _ => {}
    }
}

/// A pose a recipe says: `{"at": [x, y, z], "euler": [x, y, z]}` — where
/// the placed part's origin goes, and how it is turned (degrees about
/// x, y and z, as the app's pose fields have them).
fn pose_of(said: &Value) -> anyhow::Result<workpiece_core::Pose> {
    let three = |key: &str| -> anyhow::Result<[f64; 3]> {
        match said.get(key) {
            None | Some(Value::Null) => Ok([0.0; 3]),
            Some(v) => {
                let v: Vec<f64> = serde_json::from_value(v.clone())
                    .with_context(|| format!("{key:?} is three numbers"))?;
                <[f64; 3]>::try_from(v).map_err(|_| anyhow::anyhow!("{key:?} is three numbers"))
            }
        }
    };
    Ok(workpiece_core::Pose::IDENTITY
        .with_euler_degrees(three("euler")?)
        .with_translation(Point3::from_array(three("at")?)))
}

/// The plane a recipe names: `"XY"`, `"YZ"`, `"ZX"` of the origin, or a
/// reference as every step's are — a datum (`{"Datum": name}`), a flat
/// face (`{"Topology": name}`), a frame's plane.
fn plane(said: &Value) -> anyhow::Result<Reference<workpiece_core::world::DatumPlane>> {
    let told = "the plane is \"XY\", \"YZ\", \"ZX\", datum(name) or topo(face)";
    Ok(match said {
        Value::String(s) => match s.to_uppercase().as_str() {
            "XY" => Reference::frame_axis("origin", Axis::Z),
            "YZ" => Reference::frame_axis("origin", Axis::X),
            "ZX" | "XZ" => Reference::frame_axis("origin", Axis::Y),
            _ => bail!("{told}"),
        },
        Value::Object(_) => serde_json::from_value(said.clone()).context(told)?,
        _ => bail!("{told}"),
    })
}

/// The sketch a recipe says, solved; and the names of its points and
/// curves.
fn sketched(said: &Value, world: Option<&World>) -> anyhow::Result<(Sketch, Named)> {
    let id = said["id"].as_str().context("its \"id\"")?;
    let mut sketch = SketchArgs::new(id);
    sketch.args.plane = Some(plane(&said["plane"])?);
    // What it projects of the model: fixed construction geometry.
    let mut projected: Vec<(String, u32)> = Vec::new();
    for (name, source) in said
        .get("project")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let world = world.context("nothing is built yet to project from")?;
        let source: workpiece_core::Source = serde_json::from_value(source.clone())
            .with_context(|| format!("what {name:?} is the projection of"))?;
        let made = sketch
            .args
            .project(world, &source)
            .with_context(|| format!("projecting {name:?}"))?;
        let first = *made
            .first()
            .with_context(|| format!("{name:?} projects to nothing"))?;
        projected.push((name.clone(), first));
    }
    let args = &mut sketch.args;
    // What every sketch has: its origin and the plane's two axes.
    let mut points: BTreeMap<String, u32> = BTreeMap::new();
    let mut curves: BTreeMap<String, u32> = BTreeMap::new();
    for (id, entity) in args.entities.iter().filter(|(_, e)| e.projected.is_none()) {
        match (&entity.shape, entity.axis) {
            (Shape::Point(p), _) => {
                points.insert("origin".to_owned(), *p);
            }
            (_, Some(SketchAxis::U)) => {
                curves.insert("u".to_owned(), *id);
            }
            (_, Some(SketchAxis::V)) => {
                curves.insert("v".to_owned(), *id);
            }
            _ => {}
        }
    }
    // The projections by name: a point as a point; a curve as a curve,
    // with its points as `name_a`, `name_b` (a line's ends), `name_center`,
    // `name_start`, `name_end` (an arc's, a circle's).
    for (name, id) in projected {
        let ends: Vec<(&str, u32)> = match &args.entities[&id].shape {
            Shape::Point(p) => {
                points.insert(name.clone(), *p);
                Vec::new()
            }
            Shape::Line(a, b) => vec![("a", *a), ("b", *b)],
            Shape::Circle { center, .. } => vec![("center", *center)],
            Shape::Arc { center, start, end } => {
                vec![("center", *center), ("start", *start), ("end", *end)]
            }
            Shape::Spline { .. } | Shape::Axis { .. } | Shape::Text(_) => Vec::new(),
        };
        if !matches!(args.entities[&id].shape, Shape::Point(_)) {
            curves.insert(name.clone(), id);
        }
        for (end, point) in ends {
            points.insert(format!("{name}_{end}"), point);
        }
    }
    let object = |key: &str| {
        said.get(key)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    };
    let number = |v: &Value| v.as_f64().context("a number");
    for (name, at) in object("points") {
        let at = Point2::new(number(&at[0])?, number(&at[1])?);
        ensure!(
            !points.contains_key(&name),
            "two points are called {name:?}"
        );
        points.insert(name, args.add_point(at));
    }
    let point = |points: &BTreeMap<String, u32>, v: &Value| -> anyhow::Result<u32> {
        let name = v.as_str().context("a point's name")?;
        points
            .get(name)
            .copied()
            .with_context(|| format!("there is no point {name:?}"))
    };
    for (name, ends) in object("lines") {
        let line = args.add_line(point(&points, &ends[0])?, point(&points, &ends[1])?);
        curves.insert(name, line);
    }
    for (name, circle) in object("circles") {
        let made = args.add(Shape::Circle {
            center: point(&points, &circle["center"])?,
            radius: number(&circle["radius"])?,
        });
        curves.insert(name, made);
    }
    for (name, arc) in object("arcs") {
        // Counter-clockwise from its start to its end; "cw" says it the
        // other way around.
        let (mut start, mut end) = (point(&points, &arc["start"])?, point(&points, &arc["end"])?);
        if arc["cw"].as_bool() == Some(true) {
            std::mem::swap(&mut start, &mut end);
        }
        let made = args.add(Shape::Arc {
            center: point(&points, &arc["center"])?,
            start,
            end,
        });
        curves.insert(name, made);
    }
    // Ellipses: about a centre, `major` along the direction `along` (u
    // unless said) and `minor` across it; a closed rational spline, as the
    // app's ellipse tool draws one, at the centre's place as given.
    for (name, e) in object("ellipses") {
        let center = point(&points, &e["center"])?;
        let c = args.at(center);
        let along = match e["along"].as_array() {
            Some(d) => Point2::new(number(&d[0])?, number(&d[1])?),
            None => Point2::new(1.0, 0.0),
        };
        let along = along
            .try_normalize()
            .with_context(|| format!("ellipse {name:?}: `along` has no direction"))?;
        let (major, minor) = (number(&e["major"])?, number(&e["minor"])?);
        let (hull, weights, knots) =
            workpiece_ops_sketch::ellipse(c, c + along * major, c + along.perp() * minor)
                .with_context(|| format!("ellipse {name:?} has no size"))?;
        // Placed by its numbers: its control points are fixed (the solver
        // has no constraint that keeps an ellipse an ellipse).
        let mut control: Vec<u32> = hull[..8].iter().map(|at| args.add_point(*at)).collect();
        for id in &control {
            args.points.get_mut(id).expect("just added").fixed = true;
        }
        control.push(control[0]);
        let made = args.add(Shape::Spline {
            control,
            degree: 2,
            knots,
            weights,
        });
        curves.insert(name, made);
    }
    // The axes the sketch is turned about: each through a point, towards
    // another (which it passes through as well) or along a direction.
    for (name, axis) in object("rotation_axes") {
        let through = point(&points, &axis["through"])?;
        let towards = &axis["towards"];
        let (direction, also) = match towards.as_array() {
            Some(d) => (Point2::new(number(&d[0])?, number(&d[1])?), None),
            None => {
                let to = point(&points, towards).with_context(|| {
                    format!("rotation axis {name:?}: towards a point or (u, v)")
                })?;
                (args.at(to) - args.at(through), Some(to))
            }
        };
        ensure!(
            direction.length() > 1e-12,
            "rotation axis {name:?} has no direction"
        );
        let made = args.add_rotation_axis(through, direction);
        if let Some(point) = also {
            args.constrain(Kind::PointOn {
                point,
                entity: made,
            });
        }
        curves.insert(name, made);
    }
    // Points that stand for themselves: where holes go.
    for name in said["dots"].as_array().into_iter().flatten() {
        let id = point(&points, name)?;
        args.add(Shape::Point(id));
    }
    let curve = |curves: &BTreeMap<String, u32>, v: &Value| -> anyhow::Result<u32> {
        let name = v.as_str().context("a curve's name")?;
        curves
            .get(name)
            .copied()
            .with_context(|| format!("there is no line, circle or arc {name:?}"))
    };
    for name in said["construction"].as_array().into_iter().flatten() {
        let id = curve(&curves, name)?;
        args.entities.get_mut(&id).expect("just added").construction = true;
    }
    for name in said["fixed"].as_array().into_iter().flatten() {
        let id = point(&points, name)?;
        args.points.get_mut(&id).expect("just added").fixed = true;
    }
    let mut constraints: BTreeMap<u32, String> = BTreeMap::new();
    let mut on_sheet: BTreeMap<String, Value> = BTreeMap::new();
    let sketch_id = id.to_owned();
    for (n, c) in said["constraints"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let what = c[0]
            .as_str()
            .with_context(|| format!("constraint {n}: its kind first"))?;
        let p =
            |k: usize| point(&points, &c[k]).with_context(|| format!("constraint {n} ({what})"));
        let e =
            |k: usize| curve(&curves, &c[k]).with_context(|| format!("constraint {n} ({what})"));
        let last = c.as_array().and_then(|a| a.last()).and_then(Value::as_f64);
        let value = || last.with_context(|| format!("constraint {n} ({what}): its value last"));
        let axis = |name: &str| {
            if name.ends_with('v') || name.starts_with('v') {
                SketchAxis::V
            } else {
                SketchAxis::U
            }
        };
        let middle = |a: u32, b: u32| (args.at(a) + args.at(b)) / 2.0;
        let (kind, dimension) = match what {
            "coincident" => (Kind::Coincident(p(1)?, p(2)?), None),
            "point_on" => (
                Kind::PointOn {
                    point: p(1)?,
                    entity: e(2)?,
                },
                None,
            ),
            "horizontal" | "vertical" => {
                // Of a line (its ends), of two points, or of a rotation
                // axis (along the plane's axis).
                let axis = if what == "horizontal" {
                    SketchAxis::U
                } else {
                    SketchAxis::V
                };
                let kind = match e(1) {
                    Ok(line) => match args.entities[&line].shape {
                        Shape::Line(a, b) => Kind::Along { a, b, axis },
                        Shape::Axis { .. } => {
                            let level = args.plane_axis(axis).context("the plane's axis")?;
                            Kind::Parallel(line, level)
                        }
                        _ => bail!("constraint {n}: {what} is of a line or of two points"),
                    },
                    Err(_) => Kind::Along {
                        a: p(1)?,
                        b: p(2)?,
                        axis,
                    },
                };
                (kind, None)
            }
            "parallel" => (Kind::Parallel(e(1)?, e(2)?), None),
            "perpendicular" => (Kind::Perpendicular(e(1)?, e(2)?), None),
            "collinear" => (Kind::Collinear(e(1)?, e(2)?), None),
            "tangent" => (
                Kind::Tangent {
                    a: e(1)?,
                    b: e(2)?,
                    internal: c[3].as_bool() == Some(true),
                },
                None,
            ),
            "equal" => (Kind::Equal(e(1)?, e(2)?), None),
            "midpoint" => (
                Kind::Midpoint {
                    point: p(1)?,
                    line: e(2)?,
                },
                None,
            ),
            "symmetric" => (
                Kind::Symmetric {
                    a: p(1)?,
                    b: p(2)?,
                    line: e(3)?,
                },
                None,
            ),
            "distance" | "distance_far" => {
                // Between two points; or, measured to the side of what
                // is round: from a point or a line to a circle or arc
                // (its near side, or with "distance_far" its far one),
                // or between two circles where they are nearest.
                let far = what == "distance_far";
                let round = |id: u32| {
                    matches!(
                        args.entities[&id].shape,
                        Shape::Circle { .. } | Shape::Arc { .. }
                    )
                };
                let label = |id: u32| {
                    args.circle(id)
                        .map_or(Point2::ZERO, |(_, c, r)| c + Point2::new(r, r))
                };
                match (p(1), p(2), e(1), e(2)) {
                    (Ok(a), Ok(b), ..) => (Kind::Distance(a, b), Some((value()?, middle(a, b)))),
                    (Ok(point), _, _, Ok(to)) | (_, Ok(point), Ok(to), _) if round(to) => (
                        Kind::PointRound {
                            point,
                            round: to,
                            far,
                        },
                        Some((value()?, label(to))),
                    ),
                    (_, _, Ok(a), Ok(b)) if round(a) && round(b) => {
                        (Kind::Gap(a, b), Some((value()?, label(a))))
                    }
                    (_, _, Ok(a), Ok(b)) if round(a) != round(b) => {
                        let (line, to) = if round(a) { (b, a) } else { (a, b) };
                        (
                            Kind::LineRound {
                                line,
                                round: to,
                                far,
                            },
                            Some((value()?, label(to))),
                        )
                    }
                    _ => bail!(
                        "constraint {n} ({what}): between two points, a point or a line and a circle or arc, or two circles (for a point and a line: point_line)"
                    ),
                }
            }
            "diameter_about" => (
                Kind::PointLine {
                    point: p(1)?,
                    line: e(2)?,
                },
                Some((value()?, args.at(p(1)?))),
            ),
            "distance_u" | "distance_v" => {
                let (a, b) = (p(1)?, p(2)?);
                (
                    Kind::DistanceAlong {
                        a,
                        b,
                        axis: axis(&what[9..]),
                    },
                    Some((value()?, middle(a, b))),
                )
            }
            "point_line" => (
                Kind::PointLine {
                    point: p(1)?,
                    line: e(2)?,
                },
                Some((value()?, args.at(p(1)?))),
            ),
            "radius" | "diameter" => {
                let of = e(1)?;
                let at = args
                    .circle(of)
                    .map_or(Point2::ZERO, |(_, c, r)| c + Point2::new(r, r) * 0.8);
                (Kind::Size(of), Some((value()?, at)))
            }
            "angle" => {
                // Its text between the two lines, off where they cross.
                let (a, b) = (e(1)?, e(2)?);
                let label = match (args.line(a), args.line(b)) {
                    (Some((a0, a1)), Some((b0, b1))) => {
                        let (u, v) = (a1 - a0, b1 - b0);
                        let cross = u.perp_dot(v);
                        let at = if cross.abs() > 1e-12 {
                            a0 + u * ((b0 - a0).perp_dot(v) / cross)
                        } else {
                            a0
                        };
                        let reach = u.length().min(v.length()) * 0.5;
                        at + (u.normalize_or_zero() + v.normalize_or_zero()).normalize_or_zero()
                            * reach
                    }
                    _ => Point2::ZERO,
                };
                (Kind::Angle(a, b), Some((value()?, label)))
            }
            other => bail!(
                "constraint {n}: there is no {other:?} (coincident, point_on, horizontal, vertical, parallel, \
                 perpendicular, collinear, tangent, equal, midpoint, symmetric, distance, distance_far, distance_u, \
                 distance_v, point_line, radius, diameter, diameter_about, angle)"
            ),
        };
        // (Of a circle, or about a line as the axis: a diameter.)
        let diameter = matches!(what, "diameter" | "diameter_about");
        let id = match dimension {
            Some((value, label)) => args.dimension_of(kind, value, label, diameter),
            None => args.constrain(kind),
        };
        constraints.insert(id, c.to_string());
        // What the recipe says of where this dimension goes on drawings,
        // by the name its note has there.
        if let Some(how) = said["dimension_options"].get(n.to_string()) {
            // (Named by the recipe, it is called so: `sketch/width`.)
            let name = how["id"].as_str().map(str::to_owned);
            if let Some(d) = args
                .constraints
                .get_mut(&id)
                .and_then(|c| c.dimension.as_mut())
            {
                d.name.clone_from(&name);
            }
            let said_as = match &name {
                Some(name) => format!("{sketch_id}/{name}"),
                None => format!("{sketch_id}/d{id}"),
            };
            on_sheet.insert(said_as, how.clone());
            // For reference: it holds nothing, and says what is (driven).
            if how["reference"].as_bool() == Some(true) {
                args.set_driven(id, true);
            }
            // Its tolerance (`tol=` in the recipe).
            if let Some(said) = how.get("tolerance") {
                let tolerance: workpiece_notation::Tolerance = serde_json::from_value(said.clone())
                    .with_context(|| format!("constraint {n}: {said} is no tolerance"))?;
                anyhow::ensure!(
                    how["reference"].as_bool() != Some(true),
                    "constraint {n}: a reference dimension has no tolerance"
                );
                if let Some(d) = args
                    .constraints
                    .get_mut(&id)
                    .and_then(|c| c.dimension.as_mut())
                {
                    d.tolerance = tolerance;
                }
            }
        }
    }
    args.solve();
    // A recipe says nothing of where a dimension's text goes: each is
    // laid clear of the curves and of the others.
    let dimensions: Vec<u32> = args
        .constraints
        .iter()
        .filter(|(_, c)| c.dimension.is_some())
        .map(|(id, _)| *id)
        .collect();
    workpiece_ops_sketch::layout::spread(args, &dimensions);
    let back =
        |named: BTreeMap<String, u32>| named.into_iter().map(|(name, id)| (id, name)).collect();
    Ok((sketch, (back(points), back(curves), constraints, on_sheet)))
}

/// The drawings of the file a recipe is made over, and what was merged
/// of them before their dimensions are placed.
#[derive(Default)]
struct Layout {
    before: BTreeMap<String, merge::Before>,
    told: BTreeMap<String, merge::Told>,
    /// Each drawing's sheet as the recipe says it.
    scripts: BTreeMap<String, Value>,
}

/// Builds `part` step by step and says what came of it: on the
/// terminal in short, in `report` in full, in `render` as pictures.
#[allow(clippy::too_many_arguments)]
fn said(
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
    let ids: Vec<String> = part.program.iter().map(|op| op.id().to_owned()).collect();
    let sketches: BTreeMap<String, Sketch> = part
        .program
        .iter()
        .filter_map(|op| {
            op.downcast_ref::<Sketch>()
                .map(|s| (s.id.clone(), s.clone()))
        })
        .collect();
    let kinds: Vec<&str> = part.program.iter().map(AnyOperation::kind).collect();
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
    for n in 0..ids.len() {
        let id = &ids[n];
        let mut step = json!({ "id": id, "kind": kinds[n] });
        let built = build_steps(n + 1);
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
    // What each step says of what it refers to, for the sheet's inventory.
    let step_args: BTreeMap<String, Value> = workspace
        .part(path)?
        .program
        .iter()
        .filter_map(|op| {
            let Ok(Value::Object(map)) = serde_json::to_value(op) else {
                return None;
            };
            let args = map.into_iter().next()?.1["args"].clone();
            Some((op.id().to_owned(), args))
        })
        .collect();
    // The drawings: each laid out from the model as the steps before
    // it leave it, and written as PDF and SVG beside the pictures.
    let mut drawings = Vec::new();
    let mut part = workspace.part(path)?.clone();
    if let Some(cache) = settled {
        part.cache = cache;
    }
    let mut placed_any = false;
    #[allow(clippy::needless_range_loop)]
    for n in 0..ids.len() {
        let Some(drawing) = part.program[n].downcast_ref::<workpiece_ops_drawing::Drawing>() else {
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
            if let Some(drawing) = part.program[n].downcast_mut::<workpiece_ops_drawing::Drawing>()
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
        let Some(step) = part.program[n].downcast_ref::<workpiece_ops_drawing::Instructions>()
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
    let mut all = json!({ "part": path, "failed_steps": failed, "steps": steps, "lint": lint, "drawings": drawings,
                          "instructions": instructions });
    if let Some(world) = &last {
        timed("lint and drawings");
        all["bodies"] = bodies(world, workpiece_core::Pose::IDENTITY);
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
        if let Some((lo, hi)) = world.extent() {
            all["extent"] = json!([lo.to_array(), hi.to_array()]);
        }
        for (body, volume) in volumes(world) {
            say!(say, "        {body}: volume {volume}");
        }
        // (`--no-pictures`: the sheets are drawn, the four pictures not.)
        if let (Some(dir), false) = (render, args.iter().any(|a| a == "--no-pictures")) {
            all["pictures"] = json!(pictures(world, &workspace.library, &dir)?);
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
                world,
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
            if let Some((lo, hi)) = workpiece_ui::preview::bounds(world, &workspace.library) {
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
fn library_in(dir: &std::path::Path) -> anyhow::Result<workpiece_part::Library> {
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
fn workspace_of(path: &str, part: Part) -> anyhow::Result<Workspace> {
    let parts = workpiece_part::file_set::read_placed(path, Some(part.read_at(path)), &|_| false)?;
    let mut workspace = Workspace::new(parts);
    workspace.library = library_in(&folder_of(path))?;
    Ok(workspace)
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
        if body.kind != BodyKind::Solid {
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
    let density = (known && volume > 0.0).then(|| mass / (volume * cubic));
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
fn volumes(world: &World) -> BTreeMap<String, f64> {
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
fn bodies(world: &World, pose: workpiece_core::Pose) -> Value {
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
        all.push(json!({
            "name": name,
            "volume": spread.volume,
            "centre": array(spread.centre),
            "faces": faces,
            "edges": edges,
        }));
    }
    json!(all)
}

/// Pictures of `world` from four sides, written into `dir`: their
/// paths.
/// The value given after `name` on the command line, if it is given.
fn arg(args: &[String], name: &str) -> Option<String> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1).cloned()
}

/// Traces a picture of `world` (made of what `library` has) into the
/// PNG file `file`: `size` pixels, all of the model in view from the
/// front right and above, on a floor that catches its shadow; as many
/// as `samples` rays a pixel, as long as `seconds` allow (one at
/// least). How many each pixel got.
fn traced(
    world: &World,
    library: &workpiece_part::Library,
    file: &str,
    size: [usize; 2],
    (samples, seconds): (usize, f64),
    from: Option<(glam::Vec3, glam::Vec3)>,
    framed: Option<(glam::Vec3, glam::Vec3)>,
) -> anyhow::Result<usize> {
    let taking = workpiece_ui::preview::Taking {
        ground: true,
        from,
        framed,
        ..workpiece_ui::preview::Taking::new(size, samples)
    };
    let started = web_time::Instant::now();
    let passes = std::cell::Cell::new(1);
    let more = || {
        let more = started.elapsed().as_secs_f64() < seconds;
        passes.set(passes.get() + usize::from(more));
        more
    };
    let rgba = workpiece_ui::preview::shot(world, library, &taking, &more)
        .context("there is no body to take a picture of")?;
    files::write(
        file,
        encoded(&rgb_of(&rgba), size, Some(png::Compression::High))?,
    )?;
    Ok(passes.get().min(samples.max(1)))
}

/// Where a picture of a part is taken from: the direction towards the
/// eye and which way is up; `None` from the front right and above.
pub fn side(name: &str) -> anyhow::Result<Option<(glam::Vec3, glam::Vec3)>> {
    use glam::Vec3;
    Ok(match name {
        "iso" => None,
        "front" => Some((Vec3::NEG_Y, Vec3::Z)),
        "back" => Some((Vec3::Y, Vec3::Z)),
        "left" => Some((Vec3::NEG_X, Vec3::Z)),
        "right" => Some((Vec3::X, Vec3::Z)),
        "top" => Some((Vec3::Z, Vec3::Y)),
        "bottom" => Some((Vec3::NEG_Z, Vec3::NEG_Y)),
        _ => bail!("no side {name:?}: iso, front, back, left, right, top or bottom"),
    })
}

/// A shaded picture of `world` from `from` (see [`side`]), `size`
/// pixels with `samples` rays a pixel, as PNG; none if it has no body.
pub fn picture(
    world: &World,
    library: &workpiece_part::Library,
    from: Option<(glam::Vec3, glam::Vec3)>,
    size: [usize; 2],
    samples: usize,
) -> anyhow::Result<Option<Vec<u8>>> {
    let taking = workpiece_ui::preview::Taking {
        from,
        ..workpiece_ui::preview::Taking::new(size, samples)
    };
    match workpiece_ui::preview::shot(world, library, &taking, &|| true) {
        Some(rgba) => Ok(Some(encoded(&rgb_of(&rgba), size, None)?)),
        None => Ok(None),
    }
}

/// A shaded picture of the part file at `path` (and what it places,
/// beside it) as it builds, from the side `side` (see [`side`]), as PNG.
pub fn picture_of_part(
    path: &str,
    side_named: &str,
    size: [usize; 2],
    samples: usize,
) -> anyhow::Result<Vec<u8>> {
    let from = side(side_named)?;
    let part = Part::from_text(&files::read_to_string(path)?)
        .with_context(|| format!("reading {path}"))?;
    let workspace = std::sync::Arc::new(workspace_of(path, part)?);
    let built = engine().build(
        &workspace,
        path,
        None,
        &|_| true,
        &workpiece_part::Cancel::new(),
    )?;
    picture(&built.world, &workspace.library, from, size, samples)?
        .context("the part has no body to take a picture of yet")
}

/// RGBA pixels as RGB.
fn rgb_of(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect()
}

/// RGB pixels of `size` as a PNG file.
fn encoded(
    rgb: &[u8],
    size: [usize; 2],
    compression: Option<png::Compression>,
) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, size[0] as u32, size[1] as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    if let Some(compression) = compression {
        encoder.set_compression(compression);
    }
    encoder.write_header()?.write_image_data(rgb)?;
    Ok(bytes)
}

/// Pictures of `world` from four sides, written into `dir`: their
/// paths.
fn pictures(
    world: &World,
    library: &workpiece_part::Library,
    dir: &str,
) -> anyhow::Result<Vec<String>> {
    let size = [640, 480];
    let views = ["iso", "front", "top", "right"];
    let shoot = |name: &str| -> anyhow::Result<Option<Vec<u8>>> {
        picture(world, library, side(name)?, size, 48)
    };
    // (The four at once, each on a thread of its own, where there are
    // threads.)
    let shots: Vec<anyhow::Result<Option<Vec<u8>>>> = match workpiece_core::HAS_THREADS {
        false => views.iter().map(|name| shoot(name)).collect(),
        true => std::thread::scope(|scope| {
            let handles: Vec<_> = views
                .iter()
                .map(|name| scope.spawn(move || shoot(name)))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_else(|_| Ok(None)))
                .collect()
        }),
    };
    let mut written = Vec::new();
    for (name, shot) in views.into_iter().zip(shots) {
        let Some(png) = shot? else {
            continue;
        };
        let path = format!("{dir}/{name}.png");
        files::write(&path, png)?;
        written.push(path);
    }
    Ok(written)
}
