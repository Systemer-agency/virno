//! The order of the remarks: `severity` (ERROR, WARNING, INFO) → `overdue` → `deadline` (earlier
//! first, none last) → the order of the checks in the registry → `code` → the canonical key. The
//! same input gives the same response byte for byte, except `checkedAt`.

use std::cmp::Ordering;

use super::identity::canonical_json;
use super::remark::Remark;
use crate::platform::closing::Severity;

fn rank(s: Severity) -> u8 {
    match s {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
    }
}

/// Sorts `remarks`; `position` gives the position of a check in the registry.
pub(crate) fn sort(remarks: Vec<Remark>, position: &dyn Fn(&str) -> usize) -> Vec<Remark> {
    let mut keyed: Vec<((String, usize), Remark)> = remarks
        .into_iter()
        .map(|r| ((canonical_json(&r.key), position(&r.check)), r))
        .collect();
    keyed.sort_by(|(ka, a), (kb, b)| compare(a, ka, b, kb));
    keyed.into_iter().map(|(_, r)| r).collect()
}

fn compare(a: &Remark, ka: &(String, usize), b: &Remark, kb: &(String, usize)) -> Ordering {
    rank(a.severity)
        .cmp(&rank(b.severity))
        .then(b.overdue.cmp(&a.overdue))
        .then(match (a.deadline, b.deadline) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        })
        .then(ka.1.cmp(&kb.1))
        .then(a.code.cmp(&b.code))
        .then(ka.0.cmp(&kb.0))
        .then(a.id.cmp(&b.id))
}
