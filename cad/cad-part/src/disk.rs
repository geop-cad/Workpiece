//! What an engine built, kept on disk: a part opened again starts from
//! there, not from nothing.
//!
//! A part's world after its last step is written under the key it is
//! kept under (see [`crate::engine`]), in a folder of the program that
//! wrote it: a key says what a world is made from, not how the program
//! makes it, so what another build of the program made is never read
//! (its folder is cleared away instead). Each file is the part's cache
//! and what its references were pointed at, on the first line, then the
//! world ([`workpiece_core::world::store`]), compressed. A world that
//! cannot be written (it keeps something that is no data) is not.
//!
//! A key is a hash of everything a world is made from, wherever it was
//! made, so one folder serves every project: [`shared_cache`], the
//! user's.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::engine::{Built, Key};

/// Which build of the program this is: its file's size and when it was
/// written, and the format of what is written.
fn this_build() -> &'static str {
    static BUILD: OnceLock<String> = OnceLock::new();
    BUILD.get_or_init(|| {
        let file = std::env::current_exe()
            .ok()
            .and_then(|exe| std::fs::metadata(exe).ok());
        let (len, at) = file.map_or((0, 0), |m| {
            let at = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            (m.len(), at)
        });
        format!("{:016x}", crate::engine::hash_of((len, at, FORMAT)))
    })
}

/// What a file is written as: another, and it is not read.
const FORMAT: u32 = 1;

/// The first line of a file: what the build worked out besides the world.
#[derive(serde::Serialize, serde::Deserialize)]
struct Header {
    cache: workpiece_core::Cache,
    repaired: Vec<crate::naming::Repair>,
}

/// Keeps what operations work out while they are edited
/// ([`workpiece_core::kept`]) beside what is built in `root`, in this
/// build's folder; `None`, nowhere.
pub(crate) fn keep_edits_in(root: Option<&Path>) {
    workpiece_core::kept::keep_in(root.map(|root| root.join(this_build()).join("edits")));
}

/// The file of `key` in the folder `root`.
fn file(root: &Path, key: Key) -> PathBuf {
    root.join(this_build()).join(format!("{key:016x}.wpk"))
}

/// Where what is built is kept for every project of the user, if
/// anywhere: `$WORKPIECE_CACHE` if that is set (`off` for nowhere), else
/// the system's folder of caches for the user (`%LOCALAPPDATA%` on
/// Windows, `~/Library/Caches` on macOS, `$XDG_CACHE_HOME` or `~/.cache`
/// elsewhere), in `workpiece/builds`.
pub fn shared_cache() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(set) = var("WORKPIECE_CACHE") {
        return (set != "off").then(|| PathBuf::from(set));
    }
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    let base = if cfg!(target_os = "windows") {
        PathBuf::from(var("LOCALAPPDATA").or_else(|| var("APPDATA"))?)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(var("HOME")?).join("Library/Caches")
    } else if let Some(xdg) = var("XDG_CACHE_HOME") {
        PathBuf::from(xdg)
    } else {
        PathBuf::from(var("HOME")?).join(".cache")
    };
    Some(base.join("workpiece").join("builds"))
}

/// What was built under `key`, if it is kept in `root`.
pub(crate) fn read(root: &Path, key: Key) -> Option<Built> {
    let bytes = std::fs::read(file(root, key)).ok()?;
    let text = miniz_oxide::inflate::decompress_to_vec(&bytes).ok()?;
    let text = String::from_utf8(text).ok()?;
    // (Another key's file, where the same was built under both.)
    if let Some(other) = text.strip_prefix('@') {
        let other = u64::from_str_radix(other.trim(), 16).ok()?;
        return (other != key).then(|| read(root, other)).flatten();
    }
    let (header, world) = text.split_once('\n')?;
    let header: Header = serde_json::from_str(header).ok()?;
    let world = workpiece_core::world::store::from_json(world).ok()?;
    Some(Built {
        world,
        cache: header.cache,
        repaired: header.repaired,
    })
}

/// Writes what was built under `keys` (the first gets the file, the
/// others name it) to `root`, beside the thread that asked: what fails
/// is not written, and nothing waits for it.
pub(crate) fn write(root: PathBuf, keys: Vec<Key>, built: Built) {
    let job = move || {
        let Some((&first, others)) = keys.split_first() else {
            return;
        };
        let dir = root.join(this_build());
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        clear_other_builds(&root);
        let Ok(world) = workpiece_core::world::store::to_json(&built.world) else {
            return;
        };
        let header = Header {
            cache: built.cache,
            repaired: built.repaired,
        };
        let Ok(header) = serde_json::to_string(&header) else {
            return;
        };
        let put = |key: Key, text: &str| {
            let bytes = miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 3);
            // (Written aside and moved in: a file half written is never
            // read.)
            let path = file(&root, key);
            let aside = path.with_extension(format!("wpk.{}", std::process::id()));
            if std::fs::write(&aside, bytes).is_ok() {
                let _ = std::fs::rename(&aside, &path);
            }
        };
        put(first, &format!("{header}\n{world}"));
        for &other in others.iter().filter(|k| **k != first) {
            put(other, &format!("@{first:016x}"));
        }
        prune(&dir);
    };
    if workpiece_core::HAS_THREADS {
        std::thread::spawn(job);
    } else {
        job();
    }
}

/// How many files are kept: past that, the oldest go.
const MOST: usize = 2000;

/// How many bytes the files take at most: past that, the oldest go.
const MOST_BYTES: u64 = 2 << 30;

/// Takes away the oldest files of `dir` while it has more than [`MOST`],
/// or they take more than [`MOST_BYTES`]: down to three quarters of that.
fn prune(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut all: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            meta.is_file()
                .then(|| Some((meta.modified().ok()?, meta.len(), e.path())))
                .flatten()
        })
        .collect();
    let mut bytes: u64 = all.iter().map(|f| f.1).sum();
    if all.len() <= MOST && bytes <= MOST_BYTES {
        return;
    }
    all.sort();
    let mut left = all.len();
    for (_, len, path) in &all {
        if left <= MOST * 3 / 4 && bytes <= MOST_BYTES / 4 * 3 {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            left -= 1;
            bytes = bytes.saturating_sub(*len);
        }
    }
}

/// How long what another build of the program wrote is kept: the folder
/// is shared, and two builds (an app and a command line) may be at work
/// at once.
const OTHER_BUILDS: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 3600);

/// Clears away what other builds of the program wrote in `root` and have
/// not written to for a while, once.
fn clear_other_builds(root: &Path) {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let Ok(entries) = std::fs::read_dir(root) else {
            return;
        };
        let now = std::time::SystemTime::now();
        for entry in entries.flatten() {
            let path = entry.path();
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|at| now.duration_since(at).ok())
                .is_some_and(|age| age > OTHER_BUILDS);
            if entry.file_name().to_string_lossy() != this_build() && path.is_dir() && old {
                let _ = std::fs::remove_dir_all(path);
            }
        }
    });
}

/// (For tests: where a key's file is.)
#[cfg(test)]
pub(crate) fn path_of(root: &Path, key: Key) -> PathBuf {
    file(root, key)
}
