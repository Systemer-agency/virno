//! Records whether each command wrote (only in a build with the test stubs): the scenario runner
//! proves that every `Command` it called kept rows at least once before the seal. A method declared
//! with changes whose kept calls all changed nothing is either a read disguised as a command (a
//! `Query` that takes the writer) or a command the cases never make write.
//!
//! [`super::seal::finish`] notes every kept call of a method that declares changes; the runner
//! reads [`never_wrote`] after a full run of the cases.

use std::collections::BTreeMap;
use std::sync::Mutex;

/// Per method: whether any of its kept calls changed rows.
static WROTE: Mutex<BTreeMap<String, bool>> = Mutex::new(BTreeMap::new());

/// A kept call of `method`, a method that declares changes: whether it changed rows.
pub(super) fn note(method: &str, changed: bool) {
    let mut wrote = WROTE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match wrote.get_mut(method) {
        Some(any) => *any |= changed,
        None => {
            wrote.insert(method.to_string(), changed);
        }
    }
}

/// The methods declared with changes that were kept at least once and never changed a row.
pub fn never_wrote() -> Vec<String> {
    let wrote = WROTE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    wrote
        .iter()
        .filter(|(_, any)| !**any)
        .map(|(method, _)| method.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{never_wrote, note};

    #[test]
    fn a_command_is_silent_until_one_of_its_calls_writes() {
        let method = "test.writtenRegistry";
        note(method, false);
        note(method, false);
        assert!(never_wrote().iter().any(|m| m == method));
        note(method, true);
        note(method, false);
        assert!(!never_wrote().iter().any(|m| m == method));
    }
}
