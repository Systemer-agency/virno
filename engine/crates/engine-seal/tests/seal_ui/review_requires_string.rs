//! A module's remark has no separate right: the right of the source of its check decides (`Source`,
//! an argument of `ReviewMeta::new`), in one place of the core. A module cannot widen or narrow who
//! may open its remark, by a string or a marker.
use engine::access::{Perm, PermCode, ProcAction};
use engine::review::Remark;

fn by_string() -> Remark {
    Remark::warning("x.review", "Давній борг").requires("special:audit")
}

fn by_marker() -> Remark {
    Remark::warning("x.review", "Давній борг").requires(Perm::processor("x.screen", ProcAction::View))
}

fn by_code() -> Remark {
    Remark::warning("x.review", "Давній борг")
        .requires_of_platform(PermCode::report("trial_balance"))
}

fn main() {
    let _ = (by_string, by_marker, by_code);
}
