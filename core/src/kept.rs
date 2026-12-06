//! What an operation works out while it is edited, takes long and is no
//! part of what it builds — what each view of a drawing sees of the
//! model, say — kept on disk by a key that says what it is made from:
//! the edit opened again, in this run of the program or a later one,
//! finds it there.
//!
//! The host says where it is kept ([`keep_in`]): a folder of this build
//! of the program, as a key says what something is made from, not how
//! the program makes it. Without one nothing is kept. A key must name
//! all that what is kept is made from — the stamp of the world it is of
//! ([`World::stamp`](crate::world::World::stamp)), and the rest of what
//! it is asked with; a world without a stamp (0) is not told apart from
//! another, and nothing of it is kept.
//!
//! Each value is a file named by its key's hash, holding the key on its
//! first line (another key with the same hash is not taken for it) and
//! then the value as JSON, compressed.

use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::RwLock;

static FOLDER: RwLock<Option<PathBuf>> = RwLock::new(None);

/// How many files are kept: past that, the oldest go.
const MOST: usize = 2000;

/// Keeps what is kept in `folder` from now on; `None`, nowhere.
pub fn keep_in(folder: Option<PathBuf>) {
    *FOLDER.write().unwrap_or_else(|e| e.into_inner()) = folder;
}

fn folder() -> Option<PathBuf> {
    FOLDER.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn file(folder: &std::path::Path, key: &str) -> PathBuf {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    folder.join(format!("{:016x}.wpe", hasher.finish()))
}

/// What is kept as `key`, if anything is (and reads as a `T`).
pub fn read<T: serde::de::DeserializeOwned>(key: &str) -> Option<T> {
    let folder = folder()?;
    let bytes = std::fs::read(file(&folder, key)).ok()?;
    let text = miniz_oxide::inflate::decompress_to_vec(&bytes).ok()?;
    let text = String::from_utf8(text).ok()?;
    let (said, value) = text.split_once('\n')?;
    if said != key {
        return None;
    }
    serde_json::from_str(value).ok()
}

/// Keeps `value` as `key`, beside the thread that asks: what fails is
/// not kept, and nothing waits for it.
pub fn write<T: serde::Serialize + Send + Sync + 'static>(key: &str, value: std::sync::Arc<T>) {
    let Some(folder) = folder() else {
        return;
    };
    // (A key over lines could not be read back.)
    if key.contains('\n') {
        return;
    }
    let key = key.to_owned();
    let job = move || {
        if std::fs::create_dir_all(&folder).is_err() {
            return;
        }
        let Ok(value) = serde_json::to_string(&*value) else {
            return;
        };
        let bytes = miniz_oxide::deflate::compress_to_vec(format!("{key}\n{value}").as_bytes(), 3);
        // (Written aside and moved in: a file half written is never read.)
        let path = file(&folder, &key);
        let aside = path.with_extension(format!("wpe.{}", std::process::id()));
        if std::fs::write(&aside, bytes).is_ok() {
            let _ = std::fs::rename(&aside, &path);
        }
        prune(&folder);
    };
    if crate::HAS_THREADS {
        std::thread::spawn(job);
    } else {
        job();
    }
}

/// Takes away the oldest files of `dir` while it has more than [`MOST`].
fn prune(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut all: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if all.len() <= MOST {
        return;
    }
    all.sort();
    for (_, path) in &all[..all.len() - MOST * 3 / 4] {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_is_read_back_by_its_key_only() {
        let folder = std::env::temp_dir().join(format!("workpiece-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(read::<Vec<f64>>("a"), None);
        keep_in(Some(folder.clone()));
        let path = file(&folder, "7/view");
        write("7/view", std::sync::Arc::new(vec![1.5, 2.0]));
        // (Written beside this thread.)
        for _ in 0..200 {
            if path.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(read::<Vec<f64>>("7/view"), Some(vec![1.5, 2.0]));
        assert_eq!(read::<Vec<f64>>("8/view"), None);
        keep_in(None);
        assert_eq!(read::<Vec<f64>>("7/view"), None);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
