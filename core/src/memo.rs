//! What takes long to work out and is asked for again and again — what
//! a plane cuts of a world, what a world weighs — kept in memory by
//! what it is made from: a [`Memo`].
//!
//! A memo holds the few things asked for last, each under a key that
//! names all it is made from (the [stamp](crate::world::World::stamp)
//! of the world it is of, and the rest of what it is asked with). Two
//! parts looked at in turn each find their own; what was not asked for
//! longest goes first. For what is to outlast the program, see
//! [`kept`](crate::kept).

use std::sync::Mutex;

/// The last `most` values asked for, by their keys.
#[derive(Debug)]
pub struct Memo<K, V> {
    most: usize,
    /// Used longest ago first.
    kept: Mutex<Vec<(K, V)>>,
}

impl<K: PartialEq, V: Clone> Memo<K, V> {
    /// A memo of at most `most` values (a few: a key is looked for
    /// among them one by one).
    pub const fn new(most: usize) -> Self {
        Self {
            most,
            kept: Mutex::new(Vec::new()),
        }
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Vec<(K, V)>> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What is kept as `key`.
    pub fn get(&self, key: &K) -> Option<V> {
        let mut kept = self.held();
        let at = kept.iter().position(|(k, _)| k == key)?;
        let found = kept.remove(at);
        let value = found.1.clone();
        kept.push(found);
        Some(value)
    }

    /// Keeps `value` as `key` from now on.
    pub fn put(&self, key: K, value: V) {
        let mut kept = self.held();
        kept.retain(|(k, _)| *k != key);
        while kept.len() >= self.most.max(1) {
            kept.remove(0);
        }
        kept.push((key, value));
    }

    /// What is kept as `key`, else what `make` makes, kept from now on.
    /// (Nothing is held while `make` runs: it may ask this memo too,
    /// and two threads that ask for the same at once both make it.)
    pub fn get_or(&self, key: K, make: impl FnOnce() -> V) -> V {
        if let Some(found) = self.get(&key) {
            return found;
        }
        let made = make();
        self.put(key, made.clone());
        made
    }

    /// Lets go of all that is kept.
    pub fn clear(&self) {
        self.held().clear();
    }

    /// How many values are kept.
    pub fn len(&self) -> usize {
        self.held().len()
    }

    /// Whether nothing is kept.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::Memo;

    #[test]
    fn two_keys_asked_in_turn_are_each_made_once() {
        static KEPT: Memo<u64, u64> = Memo::new(2);
        let mut made = 0;
        for _ in 0..3 {
            for key in [1, 2] {
                let value = KEPT.get_or(key, || {
                    made += 1;
                    key * 10
                });
                assert_eq!(value, key * 10);
            }
        }
        assert_eq!(made, 2);
    }

    #[test]
    fn what_was_asked_for_longest_ago_goes_first() {
        let kept: Memo<u64, u64> = Memo::new(2);
        kept.put(1, 1);
        kept.put(2, 2);
        assert_eq!(kept.get(&1), Some(1));
        kept.put(3, 3);
        assert_eq!(kept.get(&2), None);
        assert_eq!(kept.get(&1), Some(1));
        assert_eq!(kept.get(&3), Some(3));
        assert_eq!(kept.len(), 2);
    }
}
