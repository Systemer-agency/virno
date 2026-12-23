//! `payroll.diiaCityCompliance.set {org, period, avgPayOk?, headcountOk?, comment?, clear?}` sets
//! by hand whether a Дія Сіті resident complies with the requirements of ст. 5 ч. 1 п. 2, 3 Закону
//! № 1667-IX for a month (entered by hand with a comment: the data of Мінцифри), or with
//! `clear: true` removes the manual record. The closing step `payroll.diia_city_check` uses the
//! manual flags instead of those computed from the books (also when the euro rate is not set); the
//! transition period (пп. 170.14¹.6 ПКУ) still applies.

use engine::access::ProcAction;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};

use super::diia_city_compliance_get::ComplianceRecord;
use crate::payroll::queries::diia::compliance::{clear_manual, manual_compliance};
use crate::payroll::registers::diia_city_compliance::COMPLIANCE;

engine::input! {
    #[derive(Debug)]
    pub struct ComplianceSetInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        avgPayOk: "boolean",
        headcountOk: "boolean",
        comment: "string",
        clear: [{"default": false}, "boolean"],
    }
}

engine::receipt! {
    /// What `payroll.diiaCityCompliance.set` wrote: the organization's month and whether the manual
    /// record was set (`false` if `clear: true` removed it).
    pub struct ComplianceMarked {
        pub org: Id,
        pub period: Period,
        pub set: bool,
    }
}

pub struct DiiaCityComplianceSet;

impl Command for DiiaCityComplianceSet {
    const NAME: &'static str = "payroll.diiaCityCompliance.set";
    /// The manual record of the «Дія Сіті: відповідність вимогам» processor; it writes.
    const ACCESS: Access = Access::processor("payroll.diiaCityCompliance", ProcAction::Run);
    const DESCRIPTION: &'static str =
        "Встановити вручну відповідність вимогам Дія Сіті за місяць (ст. 5 Закону № 1667-IX)";
    const DETAILS: &'static str = "Дія Сіті: встановити вручну відповідність вимогам ст. 5 ч. 1 п. 2, 3 Закону № 1667-IX за місяць (дані Мінцифри) — крок закриття «Перевірка вимог Дія Сіті» бере ці ознаки; з clear: true — зняти ручний запис.";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("period", "Місяць"),
        (
            "avgPayOk",
            "Середньомісячна винагорода не менша за встановлену (п. 2 ч. 1 ст. 5 Закону № 1667-IX)",
        ),
        (
            "headcountOk",
            "Кількість спеціалістів не менша за встановлену (п. 3 ч. 1 ст. 5 Закону № 1667-IX)",
        ),
        ("comment", "Коментар"),
        ("clear", "Зняти ручний запис"),
    ];
    /// The record changes the closing of the month: not in a closed or locked month.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::PeriodLocked];
    /// A record in one of the module's information registers.
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = ComplianceSetInput;
    type Output = ComplianceMarked;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Option<ComplianceRecord>>()
    }

    /// The month's manual record as stored in the database; `null` after `clear: true`.
    fn respond(&self, done: &ComplianceMarked, ctx: &dyn InteractiveReads) -> Result<Value> {
        let mut record = None;
        // The manual record is the object `execute` wrote.
        if done.set
            && let Some(Value::Object(values)) = manual_compliance(ctx, &done.org, done.period)?
        {
            record = Some(ComplianceRecord {
                values,
                outdated: None,
            });
        }
        Ok(serde_json::to_value(record)?)
    }

    fn execute(
        &self,
        input: ComplianceSetInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<ComplianceMarked> {
        let p: Period = *input.period;
        ctx.catalog_item_of(Organization::CODE, &input.org)
            .map_err(|_| Error::field("org", "Організацію не знайдено"))?;
        if input.clear {
            // The record changes the result of the month's closing (the surcharges), so the period
            // must be open.
            ctx.check_period_open(&input.org, p.first_day())?;
            clear_manual(ctx, &input.org, p)?;
            return Ok(ComplianceMarked {
                org: *input.org,
                period: p,
                set: false,
            });
        }
        // saturate: text for the user: a missing value shows as empty text
        let comment = input.comment.as_deref().unwrap_or("").trim().to_string();
        let mut errors = Vec::new();
        if input.avg_pay_ok.is_none() {
            errors.push(FieldError::new(
                "avgPayOk",
                "Вкажіть, чи виконано вимогу п. 2 ч. 1 ст. 5 Закону № 1667-IX",
            ));
        }
        if input.headcount_ok.is_none() {
            errors.push(FieldError::new(
                "headcountOk",
                "Вкажіть, чи виконано вимогу п. 3 ч. 1 ст. 5 Закону № 1667-IX",
            ));
        }
        if comment.is_empty() {
            errors.push(FieldError::new(
                "comment",
                "Вкажіть підставу: дані Мінцифри або інший документ",
            ));
        }
        if crate::payroll::queries::diia::month_regime(&ctx.read(), &input.org, p)?.is_none() {
            errors.push(FieldError::new(
                "period",
                format!(
                    "За {} організація не є резидентом Дія Сіті: відповідність вимогам не встановлюється",
                    p.label_ua()
                ),
            ));
        }
        Error::check(errors)?;
        ctx.check_period_open(&input.org, p.first_day())?;
        let value = json!({
            "avgPayOk": input.avg_pay_ok,
            "headcountOk": input.headcount_ok,
            "manual": true,
            "comment": comment,
        });
        ctx.set_info(
            COMPLIANCE,
            Some(&input.org),
            p.first_day(),
            &[],
            value,
            None,
        )?;
        Ok(ComplianceMarked {
            org: *input.org,
            period: p,
            set: true,
        })
    }
}
