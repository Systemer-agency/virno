//! `norms.versions.withdraw {code, validFrom, status?, trial?, confirmClosedMonths?}` — withdraws a
//! version of the accountant. It stays in the history marked «Вилучена», calculations no longer
//! take it, and a built-in version with the same start date takes effect again («повернути
//! вбудовану»). A built-in version is never withdrawn: the business error says to add your own
//! version instead. `trial: true` withdraws nothing and names the closed months the withdrawal
//! would touch; a withdrawal that touches them needs `confirmClosedMonths: true` and
//! `special:norm_closed_period` ([`super::closed_months`]).

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::ledger::norms::BasisKind;
use crate::usecase::{Command, ErrorCode};

use super::closed_months::{NormWriteResult, NormWritten, WriteMode, norm_answer, write_checked};

crate::input! {
    #[derive(Debug)]
    pub struct NormsVersionsWithdrawInput {
        code: ["trim", "required", "string"],
        validFrom: ["required", "date"],
        status: {"one_of": BasisKind},
        trial: [{"default": false}, "boolean"],
        confirmClosedMonths: [{"default": false}, "boolean"],
    }
}

pub struct NormsVersionsWithdraw;

impl Command for NormsVersionsWithdraw {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "norms.versions.withdraw";
    /// A change to the accountant's layer is accounting setup; one that touches closed months also
    /// needs `special:norm_closed_period`.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::SETUP);
    const DESCRIPTION: &'static str = "Вилучення своєї версії норми";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("code", "Код норми"),
        ("validFrom", "Діє з"),
        ("trial", "Пробний запис"),
        ("confirmClosedMonths", "Підтвердження закритих місяців"),
    ];
    const DETAILS: &'static str = "Вбудовану версію вилучити не можна. Вилучення, що зачіпає закриті місяці, потребує confirmClosedMonths і права «Версія норми в закритому періоді»; trial — лише перелік місяців.";
    const ERRORS: &'static [ErrorCode] = &[
        ErrorCode::NotFound,
        ErrorCode::Business,
        ErrorCode::Refused("CLOSED_MONTHS"),
    ];
    type Input = NormsVersionsWithdrawInput;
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

    fn execute(
        &self,
        input: NormsVersionsWithdrawInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<NormWritten> {
        // saturate: an optional parameter: a version of an enacted act unless told otherwise
        let status = input.status.map_or(BasisKind::Enacted, |s| s.get());
        let mode = WriteMode {
            trial: input.trial,
            confirm: input.confirm_closed_months,
        };
        let valid_from = *input.valid_from;
        let (result, ()) = write_checked(ctx, &input.code, Self::NAME, mode, |c| {
            c.withdraw_norm_version(&input.code, valid_from, status, None)
        })?;
        Ok(result)
    }
}
