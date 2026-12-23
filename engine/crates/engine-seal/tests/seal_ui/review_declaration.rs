//! A module cannot mark its review as a check with a dry run
//! (the heavy method, with the write lock) — `recalculation` is the core's; and the identity, the
//! rule of a mark and the right of the source have no default — a review without one of them does
//! not compile.
use engine::access::Perm;
use engine::review::{Identity, MarkRule, ReviewMeta, Source};

const SCREEN: &[Perm] = &[Perm::report("trial_balance")];

fn heavy() -> ReviewMeta {
    ReviewMeta::new(
        "x.review",
        "Огляд",
        "Що шукає",
        Identity::AcrossPeriods,
        MarkRule::Same,
        Source::any_of(SCREEN),
    )
    .recalculation()
}

fn without_source() -> ReviewMeta {
    ReviewMeta::new("x.review", "Огляд", "Що шукає", Identity::PerPeriod, MarkRule::Same)
}

fn without_mark() -> ReviewMeta {
    ReviewMeta::new("x.review", "Огляд", "Що шукає", Identity::PerPeriod)
}

fn without_identity() -> ReviewMeta {
    ReviewMeta::new("x.review", "Огляд", "Що шукає")
}

fn main() {
    let _ = (heavy, without_source, without_mark, without_identity);
}
