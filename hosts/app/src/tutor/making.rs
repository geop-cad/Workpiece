//! A tutorial film made beside the window that asks for it, by another
//! run of this program: how far it is, and what came of it.

use std::io::BufRead as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Context as _;

/// Told how far it is: a line at every step (see [`said`]).
pub const PROGRESS: &str = "WORKPIECE_TUTORIAL_PROGRESS";

/// Whether there is the program that writes films.
pub fn has_ffmpeg() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// How far a film is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Along {
    /// The steps that are done, of so many.
    pub done: usize,
    pub all: usize,
    /// The step that is made now.
    pub step: String,
}

/// The line that says that step `step`, after `done` of `all`, is begun.
pub fn said(done: usize, all: usize, step: &str) -> String {
    format!("along {done} {all} {step}")
}

/// What such a line says; none of any other.
fn heard(line: &str) -> Option<Along> {
    let mut words = line.strip_prefix("along ")?.splitn(3, ' ');
    Some(Along {
        done: words.next()?.parse().ok()?,
        all: words.next()?.parse().ok()?,
        step: words.next()?.to_owned(),
    })
}

/// A film that is being made. Given up (dropped), nothing is left of it.
#[derive(Debug)]
pub struct Making {
    child: Child,
    room: PathBuf,
    /// Where the film goes once it is whole.
    pub to: PathBuf,
    along: Arc<Mutex<Along>>,
}

/// How many films were begun: each has a room of its own.
static BEGUN: AtomicU64 = AtomicU64::new(0);

impl Making {
    /// Begins the film of how the part file `part` is made, to be written
    /// to `to`: about `length` seconds long if that is said; `alone`,
    /// without how the parts it places are made.
    pub fn begin(part: &Path, to: &Path, length: Option<f64>, alone: bool) -> anyhow::Result<Self> {
        let n = BEGUN.fetch_add(1, Ordering::Relaxed);
        let room = std::env::temp_dir().join(format!("workpiece-film-{}-{n}", std::process::id()));
        let asked = super::Asked {
            part: std::path::absolute(part)?,
            film: Some(room.join("film.mp4")),
            report: Some(room.join("report.json")),
            only: match (alone, part.file_name().and_then(|n| n.to_str())) {
                (true, Some(name)) => Some(name.to_owned()),
                _ => None,
            },
            from: None,
            steps: usize::MAX,
            length,
        };
        let to = std::path::absolute(to)?;
        let mut command = super::command(&asked, &room)?;
        let why = std::fs::File::create(room.join("why.txt"))?;
        let mut child = command
            .env(PROGRESS, "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(why)
            .spawn()
            .context("the film cannot be begun")?;
        let along = Arc::new(Mutex::new(Along::default()));
        if let Some(out) = child.stdout.take() {
            let along = along.clone();
            std::thread::Builder::new()
                .name("film".into())
                .spawn(move || {
                    for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                        if let Some(now) = heard(&line) {
                            *along.lock().unwrap_or_else(PoisonError::into_inner) = now;
                        }
                    }
                })?;
        }
        Ok(Self {
            child,
            room,
            to,
            along,
        })
    }

    /// How far it is.
    pub fn along(&self) -> Along {
        let along = self.along.lock();
        along.unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// What came of it, once it is over: what could not be done by hand
    /// in it (each a line), or why there is none.
    pub fn over(&mut self) -> Option<anyhow::Result<Vec<String>>> {
        let status = match self.child.try_wait() {
            Ok(None) => return None,
            Ok(Some(status)) => status,
            Err(e) => return Some(Err(e.into())),
        };
        Some(self.outcome(status.success()))
    }

    fn outcome(&self, well: bool) -> anyhow::Result<Vec<String>> {
        if !well {
            let why = std::fs::read_to_string(self.room.join("why.txt")).unwrap_or_default();
            let last = why.lines().rfind(|l| !l.trim().is_empty());
            anyhow::bail!("the film was not made: {}", last.unwrap_or("it stopped"));
        }
        std::fs::copy(self.room.join("film.mp4"), &self.to)
            .with_context(|| format!("writing {}", self.to.display()))?;
        let report = std::fs::read_to_string(self.room.join("report.json"))?;
        let report: serde_json::Value = serde_json::from_str(&report)?;
        let missed = report["not by hand"].as_array().into_iter().flatten();
        Ok(missed
            .map(|m| {
                let of = |key: &str| m[key].as_str().unwrap_or_default().to_owned();
                format!("{}: {}", of("step"), of("what"))
            })
            .collect())
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        // (It is over already, or is to be.)
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.room);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_far_a_film_is_is_heard_as_it_is_said() {
        let line = said(3, 12, "body.wpc: front holes");
        assert_eq!(
            heard(&line),
            Some(Along {
                done: 3,
                all: 12,
                step: "body.wpc: front holes".into()
            })
        );
        assert_eq!(heard("body.wpc 3/12 Hole front: 4 acts, 0.2 s"), None);
    }
}
