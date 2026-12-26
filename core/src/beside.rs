//! What a step works out beside the interface, once, because it was asked
//! to: a cable's way through an assembly takes seconds, in which the
//! interface goes on.
//!
//! The step's edit state holds the [`Beside`]: what is asked for while
//! the step shows is begun by the first look at it, and given up when
//! nothing holds it any more. [`finished`] changes whenever something is
//! done: what was shown before is shown anew then.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

static FINISHED: AtomicU64 = AtomicU64::new(0);

/// How many things worked out beside the interface are done so far.
pub fn finished() -> u64 {
    FINISHED.load(Ordering::Acquire)
}

/// Something that is worked out beside the interface; a copy is of the
/// same.
#[derive(Debug)]
pub struct Beside<T> {
    begun: Arc<OnceLock<Arc<Mutex<Option<T>>>>>,
}

impl<T> Default for Beside<T> {
    fn default() -> Self {
        Self {
            begun: Arc::default(),
        }
    }
}

impl<T> Clone for Beside<T> {
    fn clone(&self) -> Self {
        Self {
            begun: self.begun.clone(),
        }
    }
}

/// (Two are the same if one is a copy of the other.)
impl<T> PartialEq for Beside<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.begun, &other.begun)
    }
}

/// Tells who works something out whether it is still wanted.
#[derive(Debug, Clone)]
pub struct Wanted<T>(Weak<OnceLock<Arc<Mutex<Option<T>>>>>);

impl<T> Wanted<T> {
    /// Whether it is: something still holds what comes of it.
    pub fn still(&self) -> bool {
        self.0.strong_count() > 0
    }
}

impl<T: Clone + Send + 'static> Beside<T> {
    /// What came of it, once it is done. Begun with `work`, if it is not
    /// yet: on a thread of its own — or here, where there are none.
    pub fn look(&self, work: impl FnOnce(&Wanted<T>) -> T + Send + 'static) -> Option<T> {
        let mut work = Some(work);
        let at = self.begun.get_or_init(|| {
            let at = Arc::new(Mutex::new(None));
            let Some(work) = work.take() else {
                return at;
            };
            let wanted = Wanted(Arc::downgrade(&self.begun));
            if !crate::HAS_THREADS {
                let made = work(&wanted);
                *at.lock().unwrap_or_else(|e| e.into_inner()) = Some(made);
                FINISHED.fetch_add(1, Ordering::Release);
                return at;
            }
            let to = at.clone();
            let spawned = std::thread::Builder::new()
                .name("beside".into())
                .spawn(move || {
                    let made = work(&wanted);
                    *to.lock().unwrap_or_else(|e| e.into_inner()) = Some(made);
                    FINISHED.fetch_add(1, Ordering::Release);
                });
            drop(spawned);
            at
        });
        at.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_for_is_worked_out_once_and_given_up_when_no_one_wants_it() {
        let asked: Beside<u32> = Beside::default();
        let copy = asked.clone();
        assert!(asked == copy && asked != Beside::default());
        let before = finished();
        let first = asked.look(|wanted| u32::from(wanted.still()) + 6);
        let made = first.or_else(|| {
            (0..400).find_map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(5));
                copy.look(|_| unreachable!("it is begun already"))
            })
        });
        assert_eq!(made, Some(7));
        assert!(finished() > before);
        // One no one holds: whoever is at it is told so.
        let (tell, told) = std::sync::mpsc::channel();
        let left: Beside<()> = Beside::default();
        left.look(move |wanted| {
            while wanted.still() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let _ = tell.send(());
        });
        drop(left);
        let waited = told.recv_timeout(std::time::Duration::from_secs(10));
        assert!(waited.is_ok());
    }
}
