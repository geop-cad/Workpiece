//! Stopping work that is no longer wanted.
//!
//! Whoever starts long work holds a [`Cancel`] and runs the work
//! [under it](Cancel::run); the work — a step being applied, a face
//! being sampled — passes [`checkpoint`]s, wherever it loops for long.
//! Once the `Cancel` is cancelled the next checkpoint unwinds the work
//! back to where it was started, as would a panic; that one is caught
//! there too, so a step that breaks is a step that failed, not a thread
//! lost.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The work stopped because it was no longer wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the build was cancelled")]
pub struct Cancelled;

/// Why work [run](Cancel::run) under a [`Cancel`] did not finish.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Stopped {
    /// It was cancelled.
    #[error("the build was cancelled")]
    Cancelled,
    /// It panicked, with this message.
    #[error("it broke: {0}")]
    Broke(String),
}

/// What stops work: shared between who asked for it and the threads
/// doing it. The threads also tell it how far they are
/// ([`report`](Cancel::report)), for whoever waits to show.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<Shared>);

#[derive(Debug, Default)]
struct Shared {
    cancelled: AtomicBool,
    /// What each part being built is at, the latest last.
    activity: Mutex<Vec<Activity>>,
}

/// How far the build of one part is: the step it is applying.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity {
    /// The part's path.
    pub part: String,
    /// The step being applied.
    pub step: String,
    /// How many of the steps to apply are done.
    pub done: usize,
    /// How many there are to apply (those found kept are not counted).
    pub of: usize,
}

thread_local! {
    /// What the work this thread is doing is run under.
    static CURRENT: RefCell<Option<Cancel>> = const { RefCell::new(None) };
}

impl Cancel {
    /// One that is not cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Stops the work that holds this.
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Release);
    }

    /// Whether it was cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Acquire)
    }

    /// Tells that the build of `part` is applying `step`, the `done`th
    /// of the `of` it applies.
    pub fn report(&self, part: &str, step: &str, done: usize, of: usize) {
        let mut all = self.0.activity.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|a| a.part != part);
        all.push(Activity {
            part: part.to_owned(),
            step: step.to_owned(),
            done,
            of,
        });
    }

    /// Tells that the build of `part` is done (or stopped).
    pub fn finished(&self, part: &str) {
        let mut all = self.0.activity.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|a| a.part != part);
    }

    /// What the parts being built under this are at, the one that told
    /// last, last.
    pub fn activity(&self) -> Vec<Activity> {
        self.0
            .activity
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Does `work` on this thread, its [`checkpoint`]s looking at this:
    /// what it makes, or why it stopped. (What the work was changing
    /// when it stopped is left half done, and is the caller's to drop.)
    pub fn run<T>(&self, work: impl FnOnce() -> T) -> Result<T, Stopped> {
        let outer = CURRENT.replace(Some(self.clone()));
        let done = catch_unwind(AssertUnwindSafe(work));
        CURRENT.set(outer);
        done.map_err(|payload| {
            if payload.is::<Cancelled>() {
                Stopped::Cancelled
            } else if let Some(text) = payload.downcast_ref::<&str>() {
                Stopped::Broke((*text).to_owned())
            } else if let Some(text) = payload.downcast_ref::<String>() {
                Stopped::Broke(text.clone())
            } else {
                Stopped::Broke("for no reason it gave".to_owned())
            }
        })
    }
}

/// Stops the work this thread is doing, if it was cancelled: unwinds to
/// where it was [started](Cancel::run). Costs a few nanoseconds; to be
/// passed in every loop that can run for long.
///
/// Where a panic cannot unwind (a browser's build, which aborts) it
/// stops nothing: unwinding would end the thread. There the work is
/// stopped where it looks at [`Cancel::is_cancelled`] itself — between
/// a part's steps — and what it makes is not wanted.
pub fn checkpoint() {
    let cancelled = CURRENT.with_borrow(|c| c.as_ref().is_some_and(Cancel::is_cancelled));
    if cancelled && cfg!(panic = "unwind") {
        resume_unwind(Box::new(Cancelled));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_work_stops_at_its_next_checkpoint_and_broken_work_is_told() {
        let cancel = Cancel::new();
        let stopper = cancel.clone();
        let stopped = cancel.run(|| {
            let mut passed = 0_u64;
            loop {
                checkpoint();
                passed += 1;
                if passed == 1000 {
                    stopper.cancel();
                }
            }
        });
        assert_eq!(stopped, Err::<(), _>(Stopped::Cancelled));
        // How far builds are is told to whoever holds it.
        cancel.report("a.wpc", "pad", 1, 3);
        cancel.report("b.wpc", "hole", 0, 2);
        cancel.report("a.wpc", "fillet", 2, 3);
        let at: Vec<_> = cancel
            .activity()
            .into_iter()
            .map(|a| (a.part, a.done))
            .collect();
        assert_eq!(at, [("b.wpc".to_owned(), 0), ("a.wpc".to_owned(), 2)]);
        cancel.finished("b.wpc");
        assert_eq!(cancel.activity().len(), 1);
        // (Outside of it, nothing is stopped.)
        checkpoint();
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let broke = Cancel::new().run(|| panic!("no such face"));
        std::panic::set_hook(hook);
        assert_eq!(
            broke,
            Err::<(), _>(Stopped::Broke("no such face".to_owned()))
        );
        assert_eq!(Cancel::new().run(|| 3), Ok(3));
    }
}
