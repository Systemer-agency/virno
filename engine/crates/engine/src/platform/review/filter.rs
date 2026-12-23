//! Who sees what, in one function for every method: a check is counted only if the caller has any
//! permission of its `subjects`, and a remark or a deadline is shown only if the caller has any
//! permission of its `requires`. `requires` is never empty: it is what the source named, or else
//! the subjects of the check (`special:audit` for the rules of the books).

use super::Subjects;
use super::deadline::Deadline;
use super::remark::Remark;
use crate::platform::access::{AccessView, PermCode};

/// Whether the caller may see the remarks of a check at all.
pub(crate) fn sees_check(view: &AccessView, subjects: &Subjects) -> bool {
    subjects.visible(view)
}

/// Whether the caller sees this remark.
pub(crate) fn sees_remark(view: &AccessView, remark: &Remark) -> bool {
    sees(view, &remark.requires)
}

/// Whether the caller sees this deadline.
pub(crate) fn sees_deadline(view: &AccessView, deadline: &Deadline) -> bool {
    sees(view, &deadline.requires)
}

fn sees(view: &AccessView, requires: &[PermCode]) -> bool {
    view.is_all() || requires.iter().any(|c| view.can_code(c))
}
