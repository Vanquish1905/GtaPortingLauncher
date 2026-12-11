//! A short-lived cache for disk lookups the window would otherwise repeat
//! on every frame (finding programs, listing mod files...). Entries live a
//! few seconds, and everything is dropped whenever PortHub changes files.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const TTL: Duration = Duration::from_secs(4);

type Entries = HashMap<String, (Instant, Box<dyn Any>)>;

thread_local! {
    static CACHE: RefCell<Entries> = RefCell::new(HashMap::new());
}

/// The cached value for `key`, or `f()` (then kept for a few seconds).
pub fn get<T: Clone + 'static>(key: String, f: impl FnOnce() -> T) -> T {
    let hit = CACHE.with(|c| {
        c.borrow().get(&key).filter(|(at, _)| at.elapsed() < TTL).and_then(|(_, v)| v.downcast_ref::<T>().cloned())
    });
    if let Some(v) = hit {
        return v;
    }
    let v = f();
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 4000 {
            c.clear();
        }
        c.insert(key, (Instant::now(), Box::new(v.clone())));
    });
    v
}

/// Forgets everything (after PortHub installed, paired or moved files).
pub fn clear() {
    CACHE.with(|c| c.borrow_mut().clear());
}
