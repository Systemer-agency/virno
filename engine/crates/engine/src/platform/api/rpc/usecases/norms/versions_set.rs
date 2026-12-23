//! `norms.versions.set {code, validFrom, validTo?, value, status?, legalRef?, act?, actDate?,
//! redaction?, note?, trial?, confirmClosedMonths?}` — writes a version of a legal norm to the
//! accountant's layer. On the date of a built-in version it overrides it, and the built-in one
//! stays in the history. Writing the same key again replaces the version (a withdrawn one takes
//! effect again). The engine checks the code, the kind and the scale of the value. `trial: true`
//! writes nothing and names the closed months the version would touch; a version that touches them
//! needs `confirmClosedMonths: true` and `special:norm_closed_period` ([`super::closed_months`]).

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::ledger::norms::{BasisKind, NormVersion};
use crate::usecase::Command;

use super::closed_months::{NormWriteResult, NormWritten, WriteMode, norm_answer, write_checked};

crate::input! {
    #[derive(Debug)]
    pub struct NormsVersionsSetInput {
        code: ["trim", "required", "string"],
        validFrom: ["required", "date"],
        validTo: "date",
        value: ["trim", "required", "string"],
        status: {"one_of": BasisKind},
        legalRef: ["trim", "string"],
        act: ["trim", "string"],
        actDate: "date",
        redaction: "date",
        note: ["trim", "string"],
        trial: [{"default": false}, "boolean"],
        confirmClosedMonths: [{"default": false}, "boolean"],
    }
}

pub struct NormsVersionsSet;

impl Command for NormsVersionsSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "norms.versions.set";
    /// Writing the accountant's version is accounting setup; one that touches closed months also
    /// needs `special:norm_closed_period`, which the use case checks after the write
    /// ([`super::closed_months`]).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::SETUP);
    const DESCRIPTION: &'static str = "Запис версії норми";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("code", "Код норми"),
        ("trial", "Пробний запис"),
        ("confirmClosedMonths", "Підтвердження закритих місяців"),
    ];
    const DETAILS: &'static str = "Версія бухгалтера на дату вбудованої перекриває її; синхронізація релізу її не чіпає. trial — пробний запис: перелік закритих місяців, нічого не записано. Версія, що зачіпає закриті місяці, потребує confirmClosedMonths і права «Версія норми в закритому періоді».";
    const ERRORS: &'static [crate::usecase::ErrorCode] =
        &[crate::usecase::ErrorCode::Refused("CLOSED_MONTHS")];
    type Input = NormsVersionsSetInput;
    type Output = NormWritten;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<NormWriteResult>()
    }

    fn respond(
        &self,
        done: &NormWritten,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(norm_answer(ctx, Self::NAME, done)?)?)
    }

    fn execute(&self, input: NormsVersionsSetInput, ctx: &mut WriteCtx<'_>) -> Result<NormWritten> {
        let mut value = NormVersion::new(
            &input.code,
            *input.valid_from,
            input.valid_to.map(|v| v.into_inner()),
            &input.value,
            // saturate: an optional parameter: a version of an enacted act unless told otherwise
            input.status.map_or(BasisKind::Enacted, |s| s.get()),
            // saturate: an optional parameter: a version without a legal reference has an empty one
            &input.legal_ref.unwrap_or_default(),
        );
        if let Some(act) = input.act {
            value.act = act;
        }
        value.act_date = input.act_date.map(|v| v.into_inner());
        value.redaction = input.redaction.map(|v| v.into_inner());
        if let Some(note) = input.note {
            value.note = note;
        }
        let mode = WriteMode {
            trial: input.trial,
            confirm: input.confirm_closed_months,
        };
        let (result, ()) = write_checked(ctx, &input.code, Self::NAME, mode, |c| {
            c.set_norm_version(&value)
        })?;
        Ok(result)
    }
}
