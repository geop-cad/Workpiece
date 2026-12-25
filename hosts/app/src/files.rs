//! Part files in the working directory: listing, reading (with the parts
//! they place) and writing. Paths are relative to the working directory;
//! only opened files and what they place are read.
//!
//! Files go through [`workpiece_core::files`]: on disk, or in a browser
//! in memory (what the user opened, what was fetched). There, what is
//! saved or exported is also handed to the user as a download.

use std::collections::BTreeMap;
use std::path::Path;

use workpiece_core::files;
use workpiece_ops_instances::PART_EXTENSION;
use workpiece_part::{Part, Workspace};

/// How deep the file list looks into subdirectories.
const DEPTH: usize = 4;

/// The part files under the working directory, relative to it, sorted;
/// with `placing`, the STEP files too, which can be placed as parts.
pub fn list(placing: bool) -> Vec<String> {
    let mut out = Vec::new();
    if files::IN_MEMORY {
        let fits = |name: &String| {
            name.ends_with(&format!(".{PART_EXTENSION}"))
                || (placing && workpiece_part::is_step(name))
        };
        out = files::in_memory().into_iter().filter(fits).collect();
    } else {
        walk(Path::new("."), 0, placing, &mut out);
    }
    out.sort();
    out
}

fn walk(dir: &Path, depth: usize, placing: bool, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name == "target" {
            continue;
        }
        if path.is_dir() {
            if depth < DEPTH {
                walk(&path, depth + 1, placing, out);
            }
        } else if path.extension().is_some_and(|e| e == PART_EXTENSION)
            || (placing && workpiece_part::is_step(&name))
        {
            let relative = path.strip_prefix(".").unwrap_or(&path);
            out.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// The materials the working directory has in its library file, or
/// those a library starts with, if it has none.
pub fn library() -> anyhow::Result<workpiece_part::Library> {
    let path = workpiece_part::LIBRARY_FILE;
    if !files::exists(path) {
        return Ok(workpiece_part::Library::default());
    }
    let text = files::read_to_string(path).map_err(|e| anyhow::anyhow!("reading {path}: {e}"))?;
    workpiece_part::Library::from_text(&text).map_err(|e| e.context(format!("reading {path}")))
}

/// Writes `library` to the working directory's library file.
pub fn save_library(library: &workpiece_part::Library) -> anyhow::Result<()> {
    let path = workpiece_part::LIBRARY_FILE;
    files::write(path, library.to_text()?).map_err(|e| anyhow::anyhow!("writing {path}: {e}"))
}

/// The file a workspace keeps what the steps of each kind share in
/// (the sheet templates of drawings), in its directory.
pub const SHARED_FILE: &str = "shared.json";

/// What the steps of each kind share across the working directory's
/// parts, as its file says; nothing, if it has none.
pub fn shared() -> anyhow::Result<std::collections::BTreeMap<String, serde_json::Value>> {
    let path = SHARED_FILE;
    if !files::exists(path) {
        return Ok(Default::default());
    }
    let text = files::read_to_string(path).map_err(|e| anyhow::anyhow!("reading {path}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| anyhow::anyhow!("reading {path}: {e}"))
}

/// Writes `shared` to the working directory's file of it.
pub fn save_shared(
    shared: &std::collections::BTreeMap<String, serde_json::Value>,
) -> anyhow::Result<()> {
    let path = SHARED_FILE;
    let text = serde_json::to_string_pretty(shared)?;
    files::write(path, text).map_err(|e| anyhow::anyhow!("writing {path}: {e}"))
}

/// The properties parts have, as the working directory's file says, or
/// those a workspace starts with, if it has none.
pub fn schema() -> anyhow::Result<workpiece_part::Schema> {
    let path = workpiece_part::SCHEMA_FILE;
    if !files::exists(path) {
        return Ok(workpiece_part::Schema::default());
    }
    let text = files::read_to_string(path).map_err(|e| anyhow::anyhow!("reading {path}: {e}"))?;
    workpiece_part::Schema::from_text(&text).map_err(|e| e.context(format!("reading {path}")))
}

/// Writes `schema` to the working directory's file of it.
pub fn save_schema(schema: &workpiece_part::Schema) -> anyhow::Result<()> {
    let path = workpiece_part::SCHEMA_FILE;
    files::write(path, schema.to_text()?).map_err(|e| anyhow::anyhow!("writing {path}: {e}"))
}

/// The file of the user's settings: in the user's configuration directory
/// (`$WORKPIECE_CONFIG_DIR` if that is set, which tests and trials use).
#[cfg(not(target_arch = "wasm32"))]
fn settings_file() -> Option<std::path::PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let dir = if let Some(dir) = var("WORKPIECE_CONFIG_DIR") {
        std::path::PathBuf::from(dir)
    } else if cfg!(target_os = "windows") {
        std::path::PathBuf::from(var("APPDATA")?).join("workpiece")
    } else if cfg!(target_os = "macos") {
        let home = std::path::PathBuf::from(var("HOME")?);
        home.join("Library/Application Support/workpiece")
    } else if let Some(xdg) = var("XDG_CONFIG_HOME") {
        std::path::PathBuf::from(xdg).join("workpiece")
    } else {
        std::path::PathBuf::from(var("HOME")?).join(".config/workpiece")
    };
    Some(dir.join("settings.json"))
}

/// What the user's settings file holds, if there is one.
#[cfg(not(target_arch = "wasm32"))]
fn settings_text() -> Option<String> {
    std::fs::read_to_string(settings_file()?).ok()
}

/// Writes `text` to the user's settings file.
#[cfg(not(target_arch = "wasm32"))]
fn write_settings_text(text: &str) -> anyhow::Result<()> {
    let Some(path) = settings_file() else {
        return Ok(());
    };
    let write = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, text)
    };
    write().map_err(|e| anyhow::anyhow!("writing {}: {e}", path.display()))
}

/// In a browser, the settings are kept in the page's local storage.
#[cfg(target_arch = "wasm32")]
fn settings_text() -> Option<String> {
    crate::web::stored(SETTINGS_KEY)
}

#[cfg(target_arch = "wasm32")]
fn write_settings_text(text: &str) -> anyhow::Result<()> {
    crate::web::store(SETTINGS_KEY, text);
    Ok(())
}

/// Where in a browser's local storage the settings are.
#[cfg(target_arch = "wasm32")]
const SETTINGS_KEY: &str = "workpiece.settings";

/// The settings the user's file has; those not in it are as they are by
/// default. The recent files are those of the working directory.
pub fn settings() -> workpiece_ui::model::Settings {
    settings_from(settings_text().as_deref(), &workspace_key())
}

/// The settings `text` (a settings file) has, the recent files those of
/// the workspace `key`.
fn settings_from(text: Option<&str>, key: &str) -> workpiece_ui::model::Settings {
    let mut settings = workpiece_ui::model::Settings::default();
    let json: Option<serde_json::Value> = text.and_then(|t| serde_json::from_str(t).ok());
    if let Some(on) = json
        .as_ref()
        .and_then(|j| j.get("sketch_section"))
        .and_then(serde_json::Value::as_bool)
    {
        settings.sketch_section = on;
    }
    if let Some(on) = json
        .as_ref()
        .and_then(|j| j.get("turntable"))
        .and_then(serde_json::Value::as_bool)
    {
        settings.turntable = on;
    }
    if let Some(snaps) = json.as_ref().and_then(|j| j.get("snaps")) {
        use workpiece_core::handles::SnapKind;
        let on = |v: Option<&serde_json::Value>, or: bool| {
            v.and_then(serde_json::Value::as_bool).unwrap_or(or)
        };
        let mut kinds = settings.snaps;
        kinds.on = on(snaps.get("on"), kinds.on);
        for kind in SnapKind::ALL {
            kinds = kinds.with(kind, on(snaps.get(kind.label()), kinds.has(kind)));
        }
        settings.snaps = kinds;
    }
    if let Some(recent) = json
        .as_ref()
        .and_then(|j| j.get("recent"))
        .and_then(|r| r.get(key))
        .and_then(serde_json::Value::as_array)
    {
        settings.recent = recent
            .iter()
            .filter_map(|p| p.as_str().map(str::to_owned))
            .take(workpiece_ui::model::RECENT)
            .collect();
    }
    settings
}

/// Writes `settings` to the user's file of them (the recent files under
/// the working directory, beside those of other workspaces).
pub fn save_settings(settings: &workpiece_ui::model::Settings) -> anyhow::Result<()> {
    let text = settings_into(settings_text().as_deref(), &workspace_key(), settings)?;
    write_settings_text(&text)
}

/// The settings file `text` with `settings` in it, for the workspace
/// `key`.
fn settings_into(
    text: Option<&str>,
    key: &str,
    settings: &workpiece_ui::model::Settings,
) -> anyhow::Result<String> {
    let mut json: serde_json::Value = text
        .and_then(|t| serde_json::from_str(t).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    json["sketch_section"] = settings.sketch_section.into();
    json["turntable"] = settings.turntable.into();
    let mut snaps = serde_json::json!({ "on": settings.snaps.on });
    for kind in workpiece_core::handles::SnapKind::ALL {
        snaps[kind.label()] = settings.snaps.has(kind).into();
    }
    json["snaps"] = snaps;
    if !json.get("recent").is_some_and(serde_json::Value::is_object) {
        json["recent"] = serde_json::json!({});
    }
    json["recent"][key] = settings.recent.clone().into();
    Ok(serde_json::to_string_pretty(&json)?)
}

/// What the workspace is known by among the recent files: the working
/// directory, in full (in a browser, which has none, the empty name).
fn workspace_key() -> String {
    std::env::current_dir()
        .ok()
        .map(|d| d.canonicalize().unwrap_or(d))
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A name for a new part in `folder` (a path; empty for the working
/// directory): `untitled.wpc`, or with the smallest number from 2 that is
/// neither in `workspace` nor on disk.
pub fn untitled(workspace: &Workspace, folder: &str) -> String {
    let free = |name: &String| !workspace.parts.contains_key(name) && !files::exists(name);
    std::iter::once(format!("untitled.{PART_EXTENSION}"))
        .chain((2..).map(|n| format!("untitled{n}.{PART_EXTENSION}")))
        .map(|name| match folder {
            "" => name,
            folder => format!("{folder}/{name}"),
        })
        .find(free)
        .unwrap_or_default()
}

/// `name` with the part extension, if it has none.
pub fn with_extension(name: &str) -> String {
    let name = name.trim();
    if Path::new(name)
        .extension()
        .is_some_and(|e| e == PART_EXTENSION)
        || workpiece_part::is_step(name)
    {
        name.to_owned()
    } else {
        format!("{name}.{PART_EXTENSION}")
    }
}

/// What tells apart the versions of the part files read or written here,
/// by path, as they were then: a file that is not so any more was
/// changed by someone else, and saving does not write over it.
fn stamps() -> std::sync::MutexGuard<'static, BTreeMap<String, Option<u64>>> {
    static STAMPS: std::sync::Mutex<BTreeMap<String, Option<u64>>> =
        std::sync::Mutex::new(BTreeMap::new());
    STAMPS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Reads the part at `path` and, recursively, the parts it places (each
/// beside the file that places it), except those `workspace` has
/// already.
pub fn load(path: &str, workspace: &Workspace) -> anyhow::Result<BTreeMap<String, Part>> {
    let parts = workpiece_part::file_set::read(path, &|p| workspace.parts.contains_key(p))?;
    let mut stamps = stamps();
    for path in parts.keys() {
        stamps.insert(path.clone(), files::stamp(path));
    }
    Ok(parts)
}

/// Writes `part` to the file at `path`, what it places named relative to
/// it (in a browser, also handed to the user as a download).
pub fn save(path: &str, part: &Part) -> anyhow::Result<()> {
    export(path, part.to_file(path)?)?;
    stamps().insert(path.to_owned(), files::stamp(path));
    Ok(())
}

/// Saves the part at `path` with everything it needs to be opened again:
/// of the parts it places (in turn), each that differs from its file or
/// has none, then it — a part after those it places, so that a file
/// never names one that is not written yet. A part with no file yet goes
/// where the workspace has it (beside the part that places it, unless
/// it was named otherwise). Nothing is written if a part would go over a
/// file that is not its own (one it was not read from), or over its file
/// changed by someone else since it was read — but for the part at
/// `path` itself with `replace` (the user chose to write over that file).
/// The paths written; a
/// failure on the way says what was written and what not (those
/// written are written whole).
pub fn save_all(
    model: &workpiece_ui::Model,
    path: &str,
    replace: bool,
) -> (Vec<String>, anyhow::Result<()>) {
    let mut todo = model.unsaved(path);
    if !todo.iter().any(|p| p == path) {
        todo.push(path.to_owned());
    }
    // First what would go wrong before anything is written.
    for p in &todo {
        if !files::exists(p) || (replace && p == path) {
            continue;
        }
        let clash = if model.saved.contains_key(p) {
            stamps()
                .get(p)
                .is_some_and(|was| *was != files::stamp(p))
                .then(|| format!("{p} was changed on disk since it was read"))
        } else {
            Some(format!(
                "there is a file {p} already, which is not the part of that name here \
                 (that was never read from it)"
            ))
        };
        if let Some(clash) = clash {
            let by = placing(model, path, p);
            return (
                Vec::new(),
                Err(anyhow::anyhow!(
                    "{clash}{by}: nothing was saved. Save the part under another name \
                     (Open it on its own from the timeline, then Save as…), or move \
                     that file away."
                )),
            );
        }
    }
    let mut written = Vec::new();
    for (k, p) in todo.iter().enumerate() {
        let done = model
            .workspace
            .part(p)
            .map_err(anyhow::Error::from)
            .and_then(|part| save(p, part));
        if let Err(e) = done {
            let said = |paths: &[String]| match paths {
                [] => "nothing".to_owned(),
                paths => paths.join(", "),
            };
            let error = anyhow::anyhow!(
                "saving {p}: {e:#}. Written: {}; not written: {}",
                said(&written),
                said(&todo[k..])
            );
            return (written, Err(error));
        }
        written.push(p.clone());
    }
    (written, Ok(()))
}

/// Which part, of those the part at `top` needs, places `path` or is
/// edited in it, said as the end of a sentence (nothing for `top` itself).
fn placing(model: &workpiece_ui::Model, top: &str, path: &str) -> String {
    let parts = &model.workspace.parts;
    let all = model.needed(top);
    let by = |has: &dyn Fn(&Part) -> Vec<String>| {
        let mut all = all.iter();
        all.find(|p| {
            parts
                .get(*p)
                .is_some_and(|part| has(part).iter().any(|q| q == path))
        })
    };
    if let Some(by) = by(&Part::placed_parts) {
        return format!(" ({by} places it)");
    }
    by(&Part::needed_parts).map_or_else(String::new, |by| format!(" ({by} is edited in it)"))
}

/// Writes `bytes` to the file at `path`, for the user: in a browser, it is
/// handed to them as a download too.
pub fn export(path: &str, bytes: impl AsRef<[u8]>) -> anyhow::Result<()> {
    files::write(path, bytes.as_ref()).map_err(|e| anyhow::anyhow!("writing {path}: {e}"))?;
    #[cfg(target_arch = "wasm32")]
    crate::web::download(path, bytes.as_ref());
    Ok(())
}

/// What a folder holds that the file dialog shows: its folders, and its
/// part files (and the files `takes` says yes to) as paths the rest of
/// the program reads them by (see [`path_for`]); each sorted, hidden
/// ones left out.
pub fn folder(dir: &Path, takes: &dyn Fn(&str) -> bool) -> (Vec<String>, Vec<String>) {
    let (mut folders, mut parts) = (Vec::new(), Vec::new());
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (folders, parts);
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            folders.push(name);
        } else if path.extension().is_some_and(|e| e == PART_EXTENSION) || takes(&name) {
            parts.push(path_for(&path));
        }
    }
    folders.sort_by_key(|f| f.to_lowercase());
    parts.sort_by_key(|p| p.to_lowercase());
    (folders, parts)
}

/// The path the program reads the file at `path` by: relative to the
/// working directory where it lies in it (as every path of a workspace
/// is), else with `..` up to it, else (another drive) whole.
pub fn path_for(path: &Path) -> String {
    let slashes = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let Ok(here) = std::env::current_dir().and_then(|d| d.canonicalize()) else {
        return slashes(path);
    };
    let whole = path
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .map(|p| p.join(path.file_name().unwrap_or_default()))
        .unwrap_or_else(|| path.to_path_buf());
    if let Ok(inside) = whole.strip_prefix(&here) {
        return slashes(inside);
    }
    // Up from the working directory as far as the two share, then down.
    let (a, b): (Vec<_>, Vec<_>) = (here.components().collect(), whole.components().collect());
    let shared = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if shared == 0 {
        return slashes(&whole);
    }
    let mut out = std::path::PathBuf::new();
    for _ in shared..a.len() {
        out.push("..");
    }
    for part in &b[shared..] {
        out.push(part);
    }
    slashes(&out)
}

/// The file that makes a folder a project's: its root, which the parts
/// in it and in its folders are worked on from, wherever Workpiece is
/// started. (What it says is for later; that it is there is what
/// counts.)
pub const PROJECT_FILE: &str = "workpiece.toml";

/// The root of the project `dir` is in: the nearest folder from it up
/// that has a [`PROJECT_FILE`]; none outside a project.
pub fn project_root(dir: &Path) -> Option<std::path::PathBuf> {
    let dir = dir.canonicalize().ok()?;
    dir.ancestors()
        .find(|d| d.join(PROJECT_FILE).is_file())
        .map(Path::to_path_buf)
}

/// Makes `dir` a project's root (see [`PROJECT_FILE`]), if it is not one.
pub fn make_project(dir: &Path) -> anyhow::Result<()> {
    let file = dir.join(PROJECT_FILE);
    if file.exists() {
        return Ok(());
    }
    let text = "# A Workpiece project: its parts are worked on from this folder,\n\
                # with the materials (materials.json), properties and templates kept here.\n";
    std::fs::write(&file, text).map_err(|e| anyhow::anyhow!("writing {}: {e}", file.display()))
}

/// Makes the folder the file at `path` is worked on from the working
/// directory, if that is another — as if the program had been started
/// there: the root of the project it is in, or else its own folder. Its
/// parts are read relative to it, its library and templates are its
/// own. What the file is called from there.
pub fn enter_folder_of(path: &str) -> anyhow::Result<String> {
    let file = Path::new(path);
    let Some(dir) = file.parent() else {
        return Ok(path.to_owned());
    };
    if files::IN_MEMORY {
        return Ok(path.to_owned());
    }
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let whole = dir
        .canonicalize()
        .map_err(|e| anyhow::anyhow!("opening {}: {e}", dir.display()))?
        .join(file.file_name().unwrap_or_default());
    let to = project_root(dir).unwrap_or_else(|| whole.parent().unwrap_or(dir).to_path_buf());
    std::env::set_current_dir(&to).map_err(|e| anyhow::anyhow!("opening {}: {e}", to.display()))?;
    Ok(path_for(&whole))
}

/// Makes the folder `dir` the working directory, as if the program had
/// been started there (see [`enter_folder_of`]).
pub fn enter(dir: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(!files::IN_MEMORY, "a page in a browser has no folders");
    std::env::set_current_dir(dir).map_err(|e| anyhow::anyhow!("opening {}: {e}", dir.display()))
}

/// Whether `name` can name a file or folder in a folder: not empty, no
/// folder of its own, nothing the file systems refuse.
fn check_name(name: &str) -> anyhow::Result<()> {
    let bad = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
    anyhow::ensure!(!name.trim().is_empty(), "the name is empty");
    anyhow::ensure!(
        name != "." && name != ".." && !name.contains(bad),
        "{name:?} cannot be a file's name (no / \\ : * ? \" < > |)"
    );
    Ok(())
}

/// `name` in `dir`, or, if that is taken, with the smallest number from 2
/// that is free put before its extension (`stem 2.wpc`).
fn free_name(dir: &Path, stem: &str, extension: Option<&str>) -> std::path::PathBuf {
    std::iter::once(stem.to_owned())
        .chain((2..).map(|n| format!("{stem} {n}")))
        .map(|s| match extension {
            Some(e) => dir.join(format!("{s}.{e}")),
            None => dir.join(s),
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(stem))
}

/// Makes a new, empty folder in `dir`, called `New folder` (or with a
/// number, if there is one already). Where it is.
pub fn new_folder(dir: &Path) -> anyhow::Result<std::path::PathBuf> {
    let path = free_name(dir, "New folder", None);
    std::fs::create_dir(&path)
        .map_err(|e| anyhow::anyhow!("making the folder {}: {e}", path.display()))?;
    Ok(path)
}

/// Renames the file or folder at `path` to `name`, in the folder it is
/// in. A file named without an extension keeps the one it has (a part
/// stays a part file). Never over another: a name that is taken fails.
/// Where it is now.
pub fn rename(path: &Path, name: &str) -> anyhow::Result<std::path::PathBuf> {
    let name = name.trim();
    check_name(name)?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut to = dir.join(name);
    if path.is_file()
        && to.extension().is_none()
        && let Some(extension) = path.extension()
    {
        to.set_extension(extension);
    }
    if to == path {
        return Ok(to);
    }
    // (A name that differs only in its capitals is the same file on some
    // systems: that is a rename, not a clash.)
    let same = |a: &Path, b: &Path| {
        let lower = |p: &Path| p.to_string_lossy().to_lowercase();
        lower(a) == lower(b)
    };
    anyhow::ensure!(
        !to.exists() || same(&to, path),
        "there is a file or folder {} already",
        to.file_name().unwrap_or_default().to_string_lossy()
    );
    std::fs::rename(path, &to).map_err(|e| {
        anyhow::anyhow!(
            "renaming {} to {}: {e}",
            path.display(),
            to.file_name().unwrap_or_default().to_string_lossy()
        )
    })?;
    Ok(to)
}

/// Copies the file at `path` beside it, as `name copy.wpc` (or with a
/// number, if that is taken). Where the copy is.
pub fn duplicate(path: &Path) -> anyhow::Result<std::path::PathBuf> {
    anyhow::ensure!(path.is_file(), "only a file can be duplicated");
    let dir = path.parent().unwrap_or(Path::new("."));
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path.extension().map(|e| e.to_string_lossy().into_owned());
    let to = free_name(dir, &format!("{stem} copy"), extension.as_deref());
    std::fs::copy(path, &to).map_err(|e| anyhow::anyhow!("copying {}: {e}", path.display()))?;
    Ok(to)
}

/// Deletes the file at `path`, or the folder with everything in it.
pub fn delete(path: &Path) -> anyhow::Result<()> {
    let done = if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    done.map_err(|e| anyhow::anyhow!("deleting {}: {e}", path.display()))
}

/// Shows the file or folder at `path` in the system's file manager: a
/// file selected in its folder, where the system can.
pub fn reveal(path: &Path) -> anyhow::Result<()> {
    let mut command = if cfg!(target_os = "windows") {
        let mut c = std::process::Command::new("explorer");
        if path.is_file() {
            c.arg(format!("/select,{}", path.display()));
        } else {
            c.arg(path);
        }
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        if path.is_file() {
            c.arg("-R");
        }
        c.arg(path);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(if path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        });
        c
    };
    command
        .spawn()
        .map(drop)
        .map_err(|e| anyhow::anyhow!("showing {}: {e}", path.display()))
}

/// The places the file dialog offers beside the folder it shows: the
/// working directory, the user's home and its usual folders, and the
/// file system's roots and drives, as the system has them.
pub fn places() -> Vec<(String, std::path::PathBuf)> {
    use std::path::PathBuf;
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(here) = std::env::current_dir() {
        out.push(("Working folder".into(), here));
    }
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let home = if cfg!(target_os = "windows") {
        var("USERPROFILE")
    } else {
        var("HOME")
    };
    if let Some(home) = &home {
        out.push(("Home".into(), home.clone()));
        // The usual folders, where the system says they are (Linux:
        // `user-dirs.dirs`, which names them in the user's language).
        let named =
            std::fs::read_to_string(home.join(".config/user-dirs.dirs")).unwrap_or_default();
        let xdg = |key: &str| {
            named.lines().find_map(|l| {
                let value = l.strip_prefix(key)?.strip_prefix('=')?.trim_matches('"');
                Some(PathBuf::from(
                    value.replace("$HOME", &home.to_string_lossy()),
                ))
            })
        };
        for (label, key, plain) in [
            ("Desktop", "XDG_DESKTOP_DIR", "Desktop"),
            ("Documents", "XDG_DOCUMENTS_DIR", "Documents"),
            ("Downloads", "XDG_DOWNLOAD_DIR", "Downloads"),
        ] {
            let dir = xdg(key).unwrap_or_else(|| home.join(plain));
            if dir.is_dir() && dir != *home {
                out.push((label.into(), dir));
            }
        }
    }
    if cfg!(target_os = "windows") {
        for letter in b'A'..=b'Z' {
            let drive = PathBuf::from(format!("{}:\\", letter as char));
            if drive.is_dir() {
                out.push((format!("Drive {}:", letter as char), drive));
            }
        }
    } else {
        out.push(("Computer".into(), PathBuf::from("/")));
        // Disks mounted where the system puts them.
        let user = var("USER")
            .map(|u| u.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mounts = if cfg!(target_os = "macos") {
            vec![PathBuf::from("/Volumes")]
        } else {
            vec![
                PathBuf::from("/media").join(&user),
                PathBuf::from("/run/media").join(&user),
                PathBuf::from("/mnt"),
            ]
        };
        for at in mounts {
            let Ok(entries) = std::fs::read_dir(&at) else {
                continue;
            };
            let mut disks: Vec<_> = entries.flatten().filter(|e| e.path().is_dir()).collect();
            disks.sort_by_key(std::fs::DirEntry::file_name);
            for disk in disks {
                out.push((disk.file_name().to_string_lossy().into_owned(), disk.path()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_project_is_found_from_any_folder_in_it() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("workpiece-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let deep = dir.join("hood").join("parts");
        std::fs::create_dir_all(&deep)?;
        assert_eq!(super::project_root(&deep), None);
        super::make_project(&dir)?;
        let root = dir.canonicalize()?;
        assert_eq!(super::project_root(&deep), Some(root.clone()));
        assert_eq!(super::project_root(&dir), Some(root));
        // Made again, what it says stays.
        std::fs::write(dir.join(super::PROJECT_FILE), "# mine\n")?;
        super::make_project(&dir)?;
        assert_eq!(
            std::fs::read_to_string(dir.join(super::PROJECT_FILE))?,
            "# mine\n"
        );
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn folders_and_files_are_made_renamed_copied_and_deleted() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("workpiece-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        // New folders, each with a name of its own.
        let first = super::new_folder(&dir)?;
        let second = super::new_folder(&dir)?;
        assert_eq!(first.file_name().unwrap_or_default(), "New folder");
        assert_eq!(second.file_name().unwrap_or_default(), "New folder 2");
        // Renamed; not onto another, nor to what cannot be a name.
        let parts = super::rename(&first, "parts")?;
        assert!(parts.is_dir() && !first.exists());
        assert!(super::rename(&second, "parts").is_err());
        assert!(super::rename(&second, "a/b").is_err());
        assert!(super::rename(&second, "  ").is_err());
        // A part file keeps its extension when the new name has none.
        let part = parts.join("bracket.wpc");
        std::fs::write(&part, "{}")?;
        let renamed = super::rename(&part, "holder")?;
        assert_eq!(renamed, parts.join("holder.wpc"));
        let other = super::rename(&renamed, "holder.step")?;
        assert_eq!(other, parts.join("holder.step"));
        let renamed = super::rename(&other, "holder.wpc")?;
        // Copies beside it, then deleted, files and folders whole.
        let copy = super::duplicate(&renamed)?;
        assert_eq!(copy, parts.join("holder copy.wpc"));
        assert_eq!(super::duplicate(&renamed)?, parts.join("holder copy 2.wpc"));
        assert_eq!(std::fs::read_to_string(&copy)?, "{}");
        super::delete(&copy)?;
        assert!(!copy.exists() && renamed.exists());
        super::delete(&parts)?;
        assert!(!parts.exists());
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    #[test]
    fn a_file_is_read_by_its_path_from_the_working_directory() {
        let here = std::env::current_dir()
            .and_then(|d| d.canonicalize())
            .expect("here");
        assert_eq!(super::path_for(&here.join("Cargo.toml")), "Cargo.toml");
        assert_eq!(super::path_for(&here.join("src/main.rs")), "src/main.rs");
        let up = here.parent().expect("a folder above");
        let name = here.file_name().expect("a name").to_string_lossy();
        assert_eq!(
            super::path_for(&up.join(&*name).join("Cargo.toml")),
            "Cargo.toml"
        );
        assert_eq!(super::path_for(&up.join("other.wpc")), "../other.wpc");
    }

    use super::*;
    use workpiece_ops_instances::{AddPart, AddPartArgs};
    use workpiece_part::AnyOperation;

    #[test]
    fn parts_load_with_what_they_place() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("workpiece-files-load-{}", std::process::id()));
        let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let place = |part: String| -> AnyOperation {
            AddPart {
                id: "p".into(),
                args: AddPartArgs {
                    part,
                    variant: None,
                    hold: Default::default(),
                    bodies: Vec::new(),
                    ..Default::default()
                },
            }
            .into()
        };
        save(&path("nut.wpc"), &Part::default())?;
        save(
            &path("bolt.wpc"),
            &Part {
                program: vec![place(path("nut.wpc"))],
                ..Default::default()
            },
        )?;
        let loaded = load(&path("bolt.wpc"), &Workspace::default())?;
        assert_eq!(loaded.len(), 2);
        // What the workspace has already is not read again.
        let mut ws = Workspace::default();
        ws.parts.insert(path("nut.wpc"), Part::default());
        assert_eq!(load(&path("bolt.wpc"), &ws)?.len(), 1);
        assert!(load(&path("missing.wpc"), &ws).is_err());
        std::fs::remove_dir_all(&dir)?;
        assert_eq!(with_extension("a"), "a.wpc");
        assert_eq!(with_extension("a.wpc"), "a.wpc");
        Ok(())
    }

    #[test]
    fn saving_an_assembly_writes_every_part_it_needs() -> anyhow::Result<()> {
        use workpiece_ui::{Message, Model};
        let dir = std::env::temp_dir().join(format!("workpiece-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let top = path("arm/top.wpc");
        // An assembly that has a file; in it a new part, as the app makes
        // one (its file first), and in that another, in a folder of its
        // own, with a box in it.
        save(&top, &Part::default())?;
        let mut m = Model::new(Workspace::new(load(&top, &Workspace::default())?));
        m.update(Message::Load {
            parts: BTreeMap::new(),
            open: Some(top.clone()),
        })?;
        m.saved.insert(top.clone(), Part::default());
        for new in [path("arm/gearbox.wpc"), path("arm/screws/screw.wpc")] {
            save(&new, &Part::default())?;
            m.update(Message::NewPartHere(Some(new.clone())))?;
            m.update(Message::Saved(new))?;
        }
        let screw = path("arm/screws/screw.wpc");
        let id = m.workspace.part(&screw)?.fresh_id("box");
        let (sketch, extrude) =
            workpiece_ops_testing::block_steps(&id, workpiece_core::world::ORIGIN, [1.0; 3]);
        let steps: [workpiece_part::AnyOperation; 2] = [sketch.into(), extrude.into()];
        for op in steps {
            m.update(Message::AddOperation {
                part: screw.clone(),
                op,
            })?;
            m.update(Message::FinishEdit)?;
        }
        assert_eq!(
            m.unsaved(&top),
            [screw.clone(), path("arm/gearbox.wpc"), top.clone()]
        );
        // One save writes all three, each beside what places it.
        let (written, done) = save_all(&m, &top, false);
        done?;
        assert_eq!(written.len(), 3);
        for p in written {
            m.update(Message::Saved(p))?;
        }
        assert!(m.unsaved_all().is_empty());
        let gearbox = std::fs::read_to_string(path("arm/gearbox.wpc"))?;
        assert!(gearbox.contains("\"screws/screw.wpc\""), "{gearbox}");
        // The files alone open as they were: in a fresh workspace, and
        // on the command line.
        let read = Workspace::new(load(&top, &Workspace::default())?);
        assert_eq!(read.parts.len(), 3);
        let volume = |w: &workpiece_core::World| -> f64 {
            fn all(w: &workpiece_core::World) -> f64 {
                let own: f64 = w
                    .topo
                    .bodies()
                    .iter()
                    .filter_map(|(id, _)| workpiece_boolean::read(&w.topo, id).ok())
                    .map(|s| workpiece_boolean::measure(&s).volume)
                    .sum();
                own + w.instances.values().map(|i| all(&i.world)).sum::<f64>()
            }
            all(w)
        };
        let here = volume(&*m.workspace.build(&top)?);
        assert!(here > 0.0);
        assert!((volume(&*read.build(&top)?) - here).abs() < 1e-9);
        let report = path("report.json");
        let args = ["report", top.as_str(), "--report", report.as_str()];
        workpiece_make::command(&args.map(str::to_owned), &|_| {})?;
        let said: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&report)?)?;
        let placed = said["placed"].as_array().cloned().unwrap_or_default();
        let files: Vec<&str> = placed.iter().filter_map(|p| p["file"].as_str()).collect();
        assert_eq!(files, ["gearbox.wpc", "screws/screw.wpc"]);
        let cli: f64 = placed.iter().filter_map(|p| p["volume"].as_f64()).sum();
        assert!((cli - here).abs() < 1e-9, "{cli} {here}");

        // Saved as in another folder, it names the parts where they are.
        let moved = path("elsewhere/top.wpc");
        m.update(Message::SaveAs(moved.clone()))?;
        let (_, done) = save_all(&m, &moved, true);
        done?;
        let text = std::fs::read_to_string(&moved)?;
        assert!(text.contains("\"../arm/gearbox.wpc\""), "{text}");
        let read = Workspace::new(load(&moved, &Workspace::default())?);
        assert!((volume(&*read.build(&moved)?) - here).abs() < 1e-9);

        // A part never read that would go over a file there is refused,
        // and nothing is written.
        let other = path("arm/other.wpc");
        std::fs::write(&other, "{\"program\": []}")?;
        m.workspace.parts.insert(other.clone(), Part::default());
        m.workspace
            .part_mut(&moved)?
            .program
            .push(place_at("o", &other));
        let (written, done) = save_all(&m, &moved, false);
        assert!(written.is_empty());
        let said = format!("{:#}", done.expect_err("refused"));
        assert!(said.contains("nothing was saved"), "{said}");
        assert_eq!(std::fs::read_to_string(&other)?, "{\"program\": []}");
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    fn place_at(id: &str, part: &str) -> AnyOperation {
        AddPart {
            id: id.into(),
            args: AddPartArgs {
                part: part.into(),
                variant: None,
                hold: Default::default(),
                bodies: Vec::new(),
                ..Default::default()
            },
        }
        .into()
    }

    #[test]
    fn recent_files_are_kept_for_each_workspace() -> anyhow::Result<()> {
        let mut here = settings_from(None, "/a");
        assert!(here.recent.is_empty());
        here.remember("x.wpc");
        here.remember("y.wpc");
        here.remember("x.wpc");
        assert_eq!(here.recent, ["x.wpc", "y.wpc"]);
        // (What snaps is kept too, kind by kind.)
        here.snaps = here
            .snaps
            .with(workpiece_core::handles::SnapKind::Grid, false);
        // (And how the view turns.)
        assert!(here.turntable);
        here.turntable = false;
        let text = settings_into(None, "/a", &here)?;
        assert_eq!(settings_from(Some(&text), "/a").snaps, here.snaps);
        assert!(!settings_from(Some(&text), "/a").turntable);
        // Another workspace has its own; the first keeps its.
        let mut there = settings_from(Some(&text), "/b");
        assert!(there.recent.is_empty());
        there.remember("z.wpc");
        let text = settings_into(Some(&text), "/b", &there)?;
        assert_eq!(settings_from(Some(&text), "/a").recent, ["x.wpc", "y.wpc"]);
        assert_eq!(settings_from(Some(&text), "/b").recent, ["z.wpc"]);
        Ok(())
    }
}
