//! A closing step tries to write the books itself, bypassing the outcome the orchestrator writes:
//! movements under its own source on the closing document, the rows of another source, the records
//! of an information register, the write context itself. A step gets a `StepCtx`: it reads, returns
//! its `StepOutcome`, and writes only through the delegates (`check_rules`, `derived`,
//! `provisional`, `clear_info`); the write context under it is the engine's
//! (`engine::testing::step_raw` only with the test features). A step written with a `WriteCtx`
//! signature does not implement the trait.
use engine::info::InfoSource;
use engine::prelude::*;

struct WritesItself;

impl ClosingStep for WritesItself {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "writes_itself"
    }
    fn label(&self) -> &str {
        "Пише сам"
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn run(&self, tx: &mut WriteCtx<'_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let rec = Recorder::of(&tx.document(org)?);
        tx.replace_movements(&rec, self.code(), MovementSet::new())?;
        Ok(StepOutcome::skipped())
    }
}

fn escape(cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<()> {
    let rec = Recorder::of(&cx.document(org)?);
    cx.replace_movements(&rec, "writes_itself", MovementSet::new())?;
    cx.delete_movements(&rec.id(), Some("primary"), None)?;
    cx.delete_info_records("x", Some(org), period.first_day(), InfoSource::Any)?;
    let _ = engine::testing::step_raw(cx);
    let raw: &mut WriteCtx<'_> = cx;
    raw.run_calculators()
}

fn trial(cx: &mut StepCtx<'_, '_>, rec: &Recorder) -> Result<()> {
    cx.provisional(|t| {
        // A trial pass replaces rows, but has no other write of the books.
        t.delete_movements(&rec.id(), Some("primary"), None)?;
        Ok(())
    })
}

fn main() {
    let _ = (WritesItself, escape, trial);
}
