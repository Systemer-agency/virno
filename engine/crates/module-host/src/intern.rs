//! The texts and labels of declarations as `&'static` for the engine registries, each kept once for
//! the life of the process. The application is assembled again for every database and in tests,
//! while a module's declarations are the same each time.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock, PoisonError};

/// Returns the text as `&'static str`; equal texts share one copy.
pub fn text(s: &str) -> &'static str {
    static TEXTS: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut texts = TEXTS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(t) = texts.get(s) {
        return t;
    }
    let t: &'static str = Box::leak(s.to_string().into_boxed_str());
    texts.insert(t);
    t
}

/// Returns the input field labels (`(path, label)`) as a `&'static` slice; equal lists share one
/// copy.
pub fn labels(pairs: &[(String, String)]) -> &'static [(&'static str, &'static str)] {
    type Lists = HashMap<Vec<(String, String)>, &'static [(&'static str, &'static str)]>;
    static LISTS: OnceLock<Mutex<Lists>> = OnceLock::new();
    let mut lists = LISTS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some(l) = lists.get(pairs) {
        return l;
    }
    let list: Vec<(&'static str, &'static str)> =
        pairs.iter().map(|(k, v)| (text(k), text(v))).collect();
    let list: &'static [(&'static str, &'static str)] = Box::leak(list.into_boxed_slice());
    lists.insert(pairs.to_vec(), list);
    list
}
