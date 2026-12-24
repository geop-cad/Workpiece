//! What was made and may be asked for again, up to so much of it: what
//! was asked for longest ago goes first.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

/// Values by their keys, each with its weight. (Unlike
/// [`Memo`](crate::Memo), for many small ones: thousands of
/// faces, found and let go without looking through them all.)
#[derive(Debug)]
pub struct Keep<K, V> {
    /// When each was asked for last, its weight, and it.
    values: HashMap<K, (u64, usize, Arc<V>)>,
    /// The keys by when they were asked for last.
    order: BTreeMap<u64, K>,
    asked: u64,
    weight: usize,
}

impl<K, V> Default for Keep<K, V> {
    fn default() -> Self {
        Self {
            values: HashMap::new(),
            order: BTreeMap::new(),
            asked: 0,
            weight: 0,
        }
    }
}

impl<K: Clone + Eq + Hash, V> Keep<K, V> {
    /// What is kept as `key`.
    pub fn get(&mut self, key: &K) -> Option<Arc<V>> {
        let found = self.values.get_mut(key)?;
        self.asked += 1;
        if let Some(key) = self.order.remove(&found.0) {
            self.order.insert(self.asked, key);
        }
        found.0 = self.asked;
        Some(found.2.clone())
    }

    /// Keeps `value` as `key`, and lets go of what was asked for longest
    /// ago while all that is kept weighs more than `most`. (Never of
    /// `value` itself.) What is kept as `key` already stays, and is what
    /// is returned.
    pub fn put(&mut self, key: K, value: Arc<V>, weight: usize, most: usize) -> Arc<V> {
        if let Some(found) = self.get(&key) {
            return found;
        }
        self.asked += 1;
        self.order.insert(self.asked, key.clone());
        self.values.insert(key, (self.asked, weight, value.clone()));
        self.weight += weight;
        while self.weight > most && self.values.len() > 1 {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            if let Some((_, weight, _)) = self.values.remove(&oldest) {
                self.weight -= weight;
            }
        }
        value
    }
}

/// Locks `mutex`; in a browser by spinning, as the page's thread may
/// not wait (the build threads hold it for a moment).
pub fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    if cfg!(target_arch = "wasm32") {
        loop {
            match mutex.try_lock() {
                Ok(guard) => return guard,
                Err(TryLockError::Poisoned(e)) => return e.into_inner(),
                Err(TryLockError::WouldBlock) => std::hint::spin_loop(),
            }
        }
    }
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_asked_for_longest_ago_goes_first() {
        let mut kept: Keep<u8, u8> = Keep::default();
        for k in 1..=3 {
            kept.put(k, Arc::new(k), 10, 30);
        }
        assert!(kept.get(&1).is_some());
        // (One more than fits: the second, not all of them.)
        kept.put(4, Arc::new(4), 10, 30);
        assert!(kept.get(&2).is_none());
        for k in [1, 3, 4] {
            assert!(kept.get(&k).is_some(), "{k}");
        }
        assert_eq!(kept.weight, 30);
    }

    #[test]
    fn what_is_heavier_than_all_that_fits_is_kept_alone() {
        let mut kept: Keep<u8, u8> = Keep::default();
        kept.put(1, Arc::new(1), 10, 30);
        kept.put(2, Arc::new(2), 99, 30);
        assert!(kept.get(&1).is_none());
        assert!(kept.get(&2).is_some());
        kept.put(3, Arc::new(3), 10, 30);
        assert!(kept.get(&2).is_none());
        assert_eq!((kept.weight, kept.order.len()), (10, 1));
    }
}
