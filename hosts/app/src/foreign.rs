//! Files of other CAD programs, opened as parts: read beside the
//! interface by `workpiece-convert`, which only the desktop application
//! has (the feature `foreign`; never in a browser, whose page would have
//! to load it).

/// Whether `path` is a file of another CAD program that can be opened.
#[cfg(all(feature = "foreign", not(target_arch = "wasm32")))]
pub fn is_foreign(path: &str) -> bool {
    workpiece_convert::is_foreign(path)
}

/// Whether `path` is a file of another CAD program that can be opened:
/// none is here.
#[cfg(not(all(feature = "foreign", not(target_arch = "wasm32"))))]
pub fn is_foreign(_: &str) -> bool {
    false
}

#[cfg(all(feature = "foreign", not(target_arch = "wasm32")))]
pub use reading::Reading;

#[cfg(all(feature = "foreign", not(target_arch = "wasm32")))]
mod reading {
    use std::path::Path;
    use std::sync::mpsc::{Receiver, TryRecvError, channel};

    use workpiece_convert::map::{Fate, Outcome};
    use workpiece_convert::{Converted, Verdict};
    use workpiece_part::{Part, Workspace};

    /// More features than this are not listed one by one.
    const LISTED: usize = 8;

    /// A file being read.
    pub struct Reading {
        /// The file.
        pub path: String,
        /// The name the part gets.
        name: String,
        done: Receiver<anyhow::Result<Converted>>,
    }

    /// A part made of a file.
    pub struct Read {
        /// The name of the part: of no file yet.
        pub name: String,
        /// The part.
        pub part: Part,
        /// What to say of it.
        pub said: String,
    }

    impl Reading {
        /// Starts to read `path`. The part, and the STEP file it may
        /// need, get names that nothing in `workspace` or beside the
        /// file has.
        pub fn start(path: &str, workspace: &Workspace) -> anyhow::Result<Self> {
            let free = |name: &String| {
                !workspace.parts.contains_key(name)
                    && !Path::new(name).exists()
                    && !Path::new(name).with_extension("step").exists()
            };
            let stem = stem(path);
            let name = std::iter::once(format!("{stem}.wpc"))
                .chain((2..1000).map(|n| format!("{stem}-{n}.wpc")))
                .find(free)
                .ok_or_else(|| anyhow::anyhow!("no name is free for the part of {path}"))?;
            let beside = Path::new(&name).with_extension("step");
            let beside = beside.file_name().unwrap_or_default();
            let (send, done) = channel();
            let (file, beside) = (path.to_owned(), beside.to_string_lossy().into_owned());
            // (With room for what nests deep in a large file.)
            std::thread::Builder::new()
                .name("read a file".into())
                .stack_size(64 << 20)
                .spawn(move || {
                    let _ = send.send(workpiece_convert::convert_file(Path::new(&file), &beside));
                })?;
            Ok(Self {
                path: path.to_owned(),
                name,
                done,
            })
        }

        /// The part, once it is read. Writes the STEP file it imports,
        /// if it does.
        pub fn poll(&self) -> Option<anyhow::Result<Read>> {
            let done = match self.done.try_recv() {
                Ok(done) => done,
                Err(TryRecvError::Empty) => return None,
                // (The reader fell over: the file is one it was not
                // ready for.)
                Err(TryRecvError::Disconnected) => {
                    Err(anyhow::anyhow!("the file could not be read"))
                }
            };
            Some(
                done.and_then(|done| self.finish(done))
                    .map_err(|e| e.context(format!("opening {}", self.path))),
            )
        }

        fn finish(&self, done: Converted) -> anyhow::Result<Read> {
            let said = said(&self.path, &self.name, &done);
            if let Some(step) = &done.step {
                let to = Path::new(&self.name).with_extension("step");
                // (Never over a file that is there.)
                let file = std::fs::File::create_new(&to);
                let mut file =
                    file.map_err(|e| anyhow::anyhow!("writing {}: {e}", to.display()))?;
                std::io::Write::write_all(&mut file, step.as_bytes())?;
            }
            Ok(Read {
                name: self.name.clone(),
                part: done.part,
                said,
            })
        }
    }

    /// `path` without its ending (Creo's has a number after it).
    fn stem(path: &str) -> &str {
        let cut = |p: &'_ str| p.rfind('.').unwrap_or(p.len());
        let numbered = path
            .rsplit_once('.')
            .is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        let path = if numbered { &path[..cut(path)] } else { path };
        &path[..cut(path)]
    }

    fn said(path: &str, name: &str, done: &Converted) -> String {
        let mut out = match &done.verdict {
            Verdict::Rebuilt => {
                format!("{path} was opened with its history. The part has the shape the file has.")
            }
            Verdict::Unchecked(why) => format!(
                "{path} was opened with its history, but the file's own shape could not be read to compare with: {why}"
            ),
            Verdict::Imported(why) => {
                let step = Path::new(name).with_extension("step");
                format!(
                    "{path} was opened as a fixed shape, without its history: {why}\n\nThe shape is in {}, which the part needs beside it.",
                    step.display()
                )
            }
        };
        let left = |o: &&Outcome| {
            !o.notes.is_empty() && o.fate != Fate::Frozen && o.fate != Fate::NotNeeded
        };
        let notes: Vec<String> = done
            .outcomes
            .iter()
            .filter(left)
            .map(|o| format!("{}: {}", o.name, o.notes.join("; ")))
            .collect();
        if !notes.is_empty() && !matches!(done.verdict, Verdict::Imported(_)) {
            out.push('\n');
            for note in notes.iter().take(LISTED) {
                out.push_str(&format!("\n{note}"));
            }
            if notes.len() > LISTED {
                out.push_str(&format!("\nand {} more", notes.len() - LISTED));
            }
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_part_is_named_after_its_file() {
            assert_eq!(stem("a/bracket.SLDPRT"), "a/bracket");
            assert_eq!(stem("bracket.prt.12"), "bracket");
            assert_eq!(stem("v1.2.f3d"), "v1.2");
        }

        #[test]
        fn a_file_that_is_none_is_an_error_not_a_crash() {
            let dir =
                std::env::temp_dir().join(format!("workpiece-foreign-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let file = dir.join("not_a_part.sldprt");
            std::fs::write(&file, "nothing of the kind").unwrap();
            let reading = Reading::start(&file.to_string_lossy(), &Workspace::default()).unwrap();
            let read = loop {
                match reading.poll() {
                    Some(read) => break read,
                    None => std::thread::yield_now(),
                }
            };
            assert!(read.is_err());
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}
