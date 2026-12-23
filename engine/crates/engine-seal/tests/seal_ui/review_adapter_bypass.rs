//! A module has no way to what only the core lets a check say: an `ERROR` and a block. Each way
//! around that is a line here that does not compile:
//! * the remark of a diagnostic of a source (`Remark::from_diagnostic`) is the core's;
//! * there is no declaration «I adapt a source» by free text (`ReviewMeta::adapts`);
//! * there are no rights of the platform by a code (`requires_of_platform`,
//!   `subjects_any_regform`);
//! * an adapter of the platform is registered only by `CoreBuilder::review_adapter`, and a module
//!   has a `ModuleBuilder`;
//! * the `Adapter` that builds such remarks and a `Refusal` of a gate are made by the core only;
//! * the rights of the core's sources (`special:audit`, a processor of the core) are the core's.
use engine::app::ModuleBuilder;
use engine::closing::Diagnostic;
use engine::invariants::Gate;
use engine::review::{
    Adapter, Identity, MarkRule, Refusal, Remark, ReviewAdapter, ReviewCtx, ReviewMeta,
    ReviewScope, Source,
};

fn from_diagnostic(d: &Diagnostic) -> Remark {
    Remark::from_diagnostic(d, Some(Gate::Commit))
}

fn meta() -> ReviewMeta {
    ReviewMeta::new(
        "x.review",
        "Огляд",
        "Що шукає",
        Identity::PerPeriod,
        MarkRule::Same,
        Source::any_of(&[]),
    )
}

fn adapts() -> ReviewMeta {
    meta().adapts("будь-що")
}

fn any_regform() -> ReviewMeta {
    meta().subjects_any_regform()
}

fn of_the_core() -> Source {
    Source::audit()
}

fn refusal(r: Remark) -> Refusal {
    Refusal::new(r)
}

fn stub() -> Adapter {
    Adapter::stub()
}

struct Forged;

impl ReviewAdapter for Forged {
    fn meta(&self) -> ReviewMeta {
        meta()
    }

    fn run(&self, _: &ReviewCtx<'_>, _: &ReviewScope, _: &mut Adapter) -> engine::Result<()> {
        Ok(())
    }
}

fn register(m: &mut ModuleBuilder<'_>) {
    m.review_adapter(Forged);
}

fn main() {
    let _ = (from_diagnostic, adapts, any_regform, of_the_core, refusal, stub, register);
}
