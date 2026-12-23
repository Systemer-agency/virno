//! `payroll.diiaCityTaxDebt.set {org, period, taxDebt?, comment?, clear?}` sets the accountant's
//! mark that in a month the Дія Сіті resident had a tax debt of over 10 minimum wages for more than
//! 30 days (п. 10 ч. 2 ст. 5 Закону № 1667-IX), with its ground, or with `clear: true` removes it.
//! The program does not keep the settlements with the budget, so the fact is entered. The closing
//! step `payroll.diia_city_check` applies the mark to the ESV only: the minimum contribution of
//! ч. 14¹ ст. 8 Закону № 2464-VI is not granted, but the PDFO of 5 % stays.

use engine::access::ProcAction;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};
use schemars::JsonSchema;
use serde::Serialize;

use crate::payroll::queries::diia::compliance::tax_debt_mark;
use crate::payroll::registers::diia_city_tax_debt::TAX_DEBT;

engine::input! {
    #[derive(Debug)]
    pub struct TaxDebtSetInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        taxDebt: "boolean",
        comment: "string",
        clear: [{"default": false}, "boolean"],
    }
}

/// A month's tax debt mark as `payroll.diiaCityTaxDebt.set` and `payroll.diiaCityCompliance.get`
/// return it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PayrollDiiaCityTaxDebt")]
pub struct TaxDebtRecord {
    /// У місяці був податковий борг понад 10 мінімальних заробітних плат довше 30 днів (п. 10 ч. 2 ст. 5 Закону № 1667-IX).
    pub tax_debt: bool,
    /// Підстава позначки.
    pub comment: String,
}

impl TaxDebtRecord {
    /// The mark of month `p`, if entered ([`tax_debt_mark`]).
    pub fn of_month(ctx: &dyn engine::BoundedReads, org: &Id, p: Period) -> Result<Option<Self>> {
        Ok(tax_debt_mark(ctx, org, p)?.map(|m| TaxDebtRecord {
            tax_debt: m.tax_debt,
            comment: m.comment,
        }))
    }
}

engine::receipt! {
    /// What `payroll.diiaCityTaxDebt.set` wrote: the organization's month and whether the mark was
    /// set (`false` if `clear: true` removed it).
    pub struct TaxDebtMarked {
        pub org: Id,
        pub period: Period,
        pub set: bool,
    }
}

pub struct DiiaCityTaxDebtSet;

impl Command for DiiaCityTaxDebtSet {
    const NAME: &'static str = "payroll.diiaCityTaxDebt.set";
    /// A record of the «Дія Сіті: відповідність вимогам» processor; it writes.
    const ACCESS: Access = Access::processor("payroll.diiaCityCompliance", ProcAction::Run);
    /// Kept short because the summary goes into the related methods of every method of `payroll`
    /// (the budget of `api.method`, `discovery_fits_the_budgets`); the norm is in
    /// [`Self::DETAILS`].
    const DESCRIPTION: &'static str = "Податковий борг";
    const DETAILS: &'static str = "Дія Сіті: позначка, що в місяці резидент мав податковий борг понад 10 мінімальних заробітних плат довше 30 днів (п. 10 ч. 2 ст. 5 Закону № 1667-IX), з підставою. Крок закриття «Перевірка вимог Дія Сіті» за такий місяць не застосовує мінімальний страховий внесок (ч. 14¹ ст. 8 Закону № 2464-VI) — ЄСВ спеціалістів з фактичної бази; ставка ПДФО 5 % лишається. З clear: true — зняти позначку.";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("period", "Місяць"),
        (
            "taxDebt",
            "Податковий борг понад 10 мінімальних заробітних плат довше 30 днів (п. 10 ч. 2 ст. 5 Закону № 1667-IX)",
        ),
        ("comment", "Підстава"),
        ("clear", "Зняти позначку"),
    ];
    /// The mark changes the month's closing, so it is rejected in a closed or locked month and for
    /// a month without the minimum contribution (not a resident, the month the status was acquired,
    /// a resident of Дефенс Сіті).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::PeriodLocked, ErrorCode::Business];
    /// A record in one of the module's information registers.
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = TaxDebtSetInput;
    type Output = TaxDebtMarked;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Option<TaxDebtRecord>>()
    }

    /// The month's mark as stored in the database; `null` after `clear: true`.
    fn respond(&self, done: &TaxDebtMarked, ctx: &dyn InteractiveReads) -> Result<Value> {
        let record = if done.set {
            TaxDebtRecord::of_month(ctx, &done.org, done.period)?
        } else {
            None
        };
        Ok(serde_json::to_value(record)?)
    }

    fn execute(&self, input: TaxDebtSetInput, ctx: &mut WriteCtx<'_>) -> Result<TaxDebtMarked> {
        let p: Period = *input.period;
        ctx.catalog_item_of(Organization::CODE, &input.org)
            .map_err(|_| Error::field("org", "Організацію не знайдено"))?;
        if input.clear {
            // The mark changes the result of the month's closing (the ESV), so the period must be
            // open.
            ctx.check_period_open(&input.org, p.first_day())?;
            ctx.delete_info_records(
                TAX_DEBT,
                Some(&input.org),
                p.first_day(),
                engine::info::InfoSource::Manual,
            )?;
            return Ok(TaxDebtMarked {
                org: *input.org,
                period: p,
                set: false,
            });
        }
        let comment = input
            .comment
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(str::to_string);
        let mut errors = Vec::new();
        if input.tax_debt.is_none() {
            errors.push(FieldError::new(
                "taxDebt",
                "Вкажіть, чи був у місяці податковий борг понад 10 мінімальних заробітних плат довше 30 днів",
            ));
        }
        if comment.is_none() {
            errors.push(FieldError::new(
                "comment",
                "Вкажіть підставу: інтегрована картка платника, довідка ДПС або інший документ",
            ));
        }
        let (Some(tax_debt), Some(comment)) = (input.tax_debt, comment) else {
            return Err(Error::Validation { messages: errors });
        };
        // The mark matters only where the minimum contribution could apply: a preferential month of
        // a resident that is not a resident of Дефенс Сіті (ч. 14¹ абз. 1 ст. 8 Закону № 2464-VI:
        // from the month after the status was acquired).
        let regime = crate::payroll::queries::diia::month_regime(&ctx.read(), &input.org, p)?;
        match regime {
            None => {
                return Err(Error::business(format!(
                    "У {} організація не була резидентом Дія Сіті: мінімальний єдиний внесок не застосовувався, позначка про податковий борг не потрібна",
                    p.label_ua()
                )));
            }
            Some(r) if r.defence_city || !r.preferential => {
                return Err(Error::business(format!(
                    "У {} мінімальний єдиний внесок резидента Дія Сіті не застосовувався ({}): позначка про податковий борг не потрібна",
                    p.label_ua(),
                    if r.defence_city {
                        "резидент одночасно має статус резидента Дефенс Сіті"
                    } else {
                        "місяць набуття статусу — пільгові ставки з наступного місяця"
                    }
                )));
            }
            Some(_) => {}
        }
        ctx.check_period_open(&input.org, p.first_day())?;
        // The register record is the mark itself (its field keys are those of [`TaxDebtRecord`]).
        let record = TaxDebtRecord { tax_debt, comment };
        ctx.set_info(
            TAX_DEBT,
            Some(&input.org),
            p.first_day(),
            &[],
            serde_json::to_value(&record)?,
            None,
        )?;
        Ok(TaxDebtMarked {
            org: *input.org,
            period: p,
            set: true,
        })
    }
}
