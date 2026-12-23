//! A module does not write the fields of a review declaration that are the core's: the owner (set
//! by the registry), the mark of a check with a dry run, the mark of an adapter of the platform and
//! the right of the source. A declaration is also not a literal (its identity, its mark and its
//! source come from `new`).
use engine::review::{Identity, MarkRule, ReviewMeta, Source};

fn new() -> ReviewMeta {
    ReviewMeta::new(
        "x.review",
        "Огляд",
        "Що шукає",
        Identity::AcrossPeriods,
        MarkRule::Same,
        Source::any_of(&[]),
    )
}

fn forged() -> ReviewMeta {
    let mut m = new();
    m.recalculation = true;
    m.owner = "engine".to_string();
    m.adapter = true;
    m.subjects = new().subjects;
    m
}

fn literal() -> ReviewMeta {
    ReviewMeta {
        code: "x.review".into(),
        ..new()
    }
}

fn main() {
    let _ = (forged, literal);
}
