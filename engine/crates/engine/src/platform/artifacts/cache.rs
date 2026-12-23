//! [`KeyedCache`]: values under a key of validity, bounded in bytes, evicting the least recently used first (an in-memory cache has a key of validity and a bound). The value of a key is built once even when many callers miss it at the same moment (the tabs of a just-restarted server request the model together): the others wait for that build instead of making their own.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard};

/// The weight of a cache value: the bytes it holds.
pub trait Weighed {
    fn bytes(&self) -> usize;
}

struct Slot<V> {
    value: Arc<V>,
    bytes: usize,
    used: u64,
}

struct Inner<K, V> {
    map: HashMap<K, Slot<V>>,
    bytes: usize,
    tick: u64,
}

/// A cache of values by key with a byte bound: beyond it, the least recently used values are
/// evicted (a value that alone exceeds the bound is still kept, as the only one).
pub struct KeyedCache<K, V> {
    limit: usize,
    inner: Mutex<Inner<K, V>>,
    /// The keys being built now: a second caller of a key waits on its lock.
    flights: Mutex<HashMap<K, Arc<Mutex<()>>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl<K: Eq + Hash + Clone, V: Weighed> KeyedCache<K, V> {
    /// An empty cache bounded by `limit` bytes.
    pub fn new(limit: usize) -> Self {
        KeyedCache {
            limit,
            inner: Mutex::new(Inner {
                map: HashMap::new(),
                bytes: 0,
                tick: 0,
            }),
            flights: Mutex::new(HashMap::new()),
        }
    }

    /// The value of `key`, if cached; it becomes the most recently used.
    pub fn get(&self, key: &K) -> Option<Arc<V>> {
        let mut inner = lock(&self.inner);
        inner.tick += 1;
        let tick = inner.tick;
        inner.map.get_mut(key).map(|s| {
            s.used = tick;
            s.value.clone()
        })
    }

    /// The value of `key`, built by `build` if it is not cached. A caller that arrives while
    /// another is building the same key waits for that build and takes its value. A build error is
    /// not cached, so the next caller builds again.
    pub fn get_or_try_insert<E>(
        &self,
        key: &K,
        build: impl FnOnce() -> Result<V, E>,
    ) -> Result<Arc<V>, E> {
        if let Some(v) = self.get(key) {
            return Ok(v);
        }
        let flight = lock(&self.flights)
            .entry(key.clone())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone();
        let _building = lock(&flight);
        // Built by the caller this one waited for.
        if let Some(v) = self.get(key) {
            self.land(key, &flight);
            return Ok(v);
        }
        let built = build();
        let out = built.map(|v| self.insert(key.clone(), v));
        self.land(key, &flight);
        out
    }

    /// Forgets the flight of `key` once nobody else holds it.
    fn land(&self, key: &K, flight: &Arc<Mutex<()>>) {
        let mut flights = lock(&self.flights);
        // This caller, the map and nobody else: the last one out removes it.
        if Arc::strong_count(flight) <= 2 {
            flights.remove(key);
        }
    }

    /// Caches `value` under `key` and returns it; older values beyond the bound are evicted.
    pub fn insert(&self, key: K, value: V) -> Arc<V> {
        let bytes = value.bytes();
        let value = Arc::new(value);
        let mut inner = lock(&self.inner);
        inner.tick += 1;
        let used = inner.tick;
        if let Some(old) = inner.map.insert(
            key.clone(),
            Slot {
                value: value.clone(),
                bytes,
                used,
            },
        ) {
            inner.bytes -= old.bytes;
        }
        inner.bytes += bytes;
        while inner.bytes > self.limit && inner.map.len() > 1 {
            let Some(oldest) = inner
                .map
                .iter()
                .filter(|(k, _)| **k != key)
                .min_by_key(|(_, s)| s.used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(s) = inner.map.remove(&oldest) {
                inner.bytes -= s.bytes;
            }
        }
        value
    }

    /// Keeps only the values whose key passes `keep`.
    pub fn retain(&self, mut keep: impl FnMut(&K) -> bool) {
        let mut inner = lock(&self.inner);
        let mut freed = 0;
        inner.map.retain(|k, s| {
            let kept = keep(k);
            if !kept {
                freed += s.bytes;
            }
            kept
        });
        inner.bytes -= freed;
    }

    /// Whether a kept value has a key that passes `f`.
    pub fn any(&self, f: impl FnMut(&K) -> bool) -> bool {
        lock(&self.inner).map.keys().any(f)
    }

    /// The size of the cached values in bytes.
    pub fn bytes(&self) -> usize {
        lock(&self.inner).bytes
    }

    /// How many values are kept.
    pub fn len(&self) -> usize {
        lock(&self.inner).map.len()
    }

    /// Whether nothing is kept.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The bound in bytes.
    pub fn limit(&self) -> usize {
        self.limit
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    struct Blob(usize);

    impl Weighed for Blob {
        fn bytes(&self) -> usize {
            self.0
        }
    }

    #[test]
    fn the_least_recently_used_goes_past_the_bound() {
        let c: KeyedCache<&str, Blob> = KeyedCache::new(100);
        c.insert("a", Blob(40));
        c.insert("b", Blob(40));
        assert!(c.get(&"a").is_some());
        c.insert("c", Blob(40));
        assert!(c.get(&"b").is_none(), "b was used least recently");
        assert!(c.get(&"a").is_some());
        assert!(c.get(&"c").is_some());
        assert_eq!(c.bytes(), 80);
    }

    #[test]
    fn a_value_heavier_than_the_bound_is_kept_alone() {
        let c: KeyedCache<&str, Blob> = KeyedCache::new(10);
        c.insert("a", Blob(5));
        c.insert("big", Blob(50));
        assert_eq!(c.len(), 1);
        assert!(c.get(&"big").is_some());
    }

    #[test]
    fn a_key_is_built_once_by_callers_that_miss_together() {
        let c: Arc<KeyedCache<&str, Blob>> = Arc::new(KeyedCache::new(1000));
        let builds = Arc::new(AtomicUsize::new(0));
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let (c, builds) = (c.clone(), builds.clone());
                std::thread::spawn(move || {
                    c.get_or_try_insert(&"k", || {
                        builds.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        Ok::<_, ()>(Blob(1))
                    })
                    .map(|_| ())
                })
            })
            .collect();
        for t in threads {
            assert_eq!(t.join().ok(), Some(Ok(())));
        }
        assert_eq!(builds.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_failed_build_is_not_kept() {
        let c: KeyedCache<&str, Blob> = KeyedCache::new(100);
        assert!(c.get_or_try_insert(&"k", || Err::<Blob, _>("no")).is_err());
        assert!(c.get(&"k").is_none());
        assert!(c.get_or_try_insert(&"k", || Ok::<_, ()>(Blob(1))).is_ok());
    }
}
