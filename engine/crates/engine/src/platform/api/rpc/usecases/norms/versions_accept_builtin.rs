//! `norms.versions.acceptBuiltin {code, validFrom, trial?, confirmClosedMonths?}` — «Прийняти
//! вбудовану», the action on a built-in version marked «Перекрита вашою». The accountant's versions
//! with the same start date that override it are withdrawn (they stay in the history), and the
//! built-in version takes effect again. It is the same as `norms.versions.withdraw` on those
//! versions, but keyed by the built-in one, for use after a release fixes or confirms a value the
//! accountant entered themselves. `trial: true` changes nothing and names the closed months the
//! change would touch; a change that touches them needs `confirmClosedMonths: true` and
//! `special:norm_closed_period` ([`super::closed_months`]).

use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::ledger::norms::{Origin, undeclared_norm_text};
use crate::usecase::{Command, ErrorCode};

use super::closed_months::{NormWriteResult, NormWritten, WriteMode, norm_answer, write_checked};

crate::input! {
    #[derive(Debug)]
    pub struct NormsVersionsAcceptBuiltinInput {
        code: ["trim", "required", "string"],
        validFrom: ["required", "date"],
        trial: [{"default": false}, "boolean"],
        confirmClosedMonths: [{"default": false}, "boolean"],
    }
}

pub struct NormsVersionsAcceptBuiltin;

impl Command for NormsVersionsAcceptBuiltin {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "norms.versions.acceptBuiltin";
    /// A change to the accountant's layer is accounting setup; one that touches closed months also
    /// needs `special:norm_closed_period`.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::SETUP);
    const DESCRIPTION: &'static str = "Прийняти вбудовану версію норми";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("code", "Код норми"),
        ("validFrom", "Діє з"),
        ("trial", "Пробний запис"),
        ("confirmClosedMonths", "Підтвердження закритих місяців"),
    ];
    const DETAILS: &'static str = "Ваша версія лишається в історії вилученою. Зміна, що зачіпає закриті місяці, потребує confirmClosedMonths і права «Версія норми в закритому періоді»; trial — лише перелік місяців.";
    const ERRORS: &'static [ErrorCode] =
        &[ErrorCode::Business, ErrorCode::Refused("CLOSED_MONTHS")];
    type Input = NormsVersionsAcceptBuiltinInput;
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
        input: NormsVersionsAcceptBuiltinInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<NormWritten> {
        let code = input.code.as_str();
        let def = ctx
            .app()
            .norm_def(code)
            .ok_or_else(|| Error::field("code", undeclared_norm_text(code)))?;
        let valid_from = *input.valid_from;
        let day = kernel::format_date_ua(valid_from);
        let rows: Vec<_> = ctx
            .norm_version_rows(Some(code))?
            .into_iter()
            .filter(|v| v.valid_from == valid_from)
            .collect();
        if !rows
            .iter()
            .any(|v| v.origin == Origin::Builtin && v.status.applies())
        {
            return Err(Error::business(format!(
                "Вбудованої версії норми «{}» з {day} немає: приймати нічого. Свою версію \
                 вилучає дія «Вилучити»",
                def.label
            )));
        }
        let own: Vec<_> = rows
            .iter()
            .filter(|v| v.origin == Origin::User && v.status.applies() && !v.withdrawn)
            .map(|v| v.status)
            .collect();
        if own.is_empty() {
            return Err(Error::business(format!(
                "Вашої версії норми «{}» з {day} немає: вбудована вже діє",
                def.label
            )));
        }
        let mode = WriteMode {
            trial: input.trial,
            confirm: input.confirm_closed_months,
        };
        let (result, ()) = write_checked(ctx, code, Self::NAME, mode, |c| {
            for status in own {
                c.withdraw_norm_version(code, valid_from, status, Some("acceptBuiltin"))?;
            }
            Ok(())
        })?;
        Ok(result)
    }
}
