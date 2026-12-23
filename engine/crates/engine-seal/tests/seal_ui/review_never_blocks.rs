//! A module's review never blocks and never says `ERROR`: its remark is built only by
//! `Remark::warning` / `Remark::info`, and what it blocks, its severity, the defect of the program,
//! its identity and whether it may be marked are the core's.
use engine::prelude::*;
use engine::review::Remark;
use engine::invariants::Gate;

fn remark() -> Remark {
    // `ERROR` from a module
    let mut r = Remark::of(Severity::Error, "x.review", "Помилка");
    // what it blocks
    r = r.blocking(Some(Gate::Close));
    r.severity = Severity::Error;
    r.blocks = Some(Gate::Commit);
    r.markable = true;
    r.program_defect = true;
    r
}

fn main() {
    let _ = remark;
}
