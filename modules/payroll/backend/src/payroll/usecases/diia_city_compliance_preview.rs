//! `payroll.diiaCityCompliance.preview {org, period}`: a preliminary assessment of a month against
//! the requirements of ст. 5 Закону № 1667-IX before its closing. It returns the record of the
//! register `payroll.diia_city_compliance` and the diagnostics that the closing step
//! `payroll.diia_city_check` would give on the books as they are now. The step itself computes them
//! ([`crate::payroll::closing::diia_city_check::DiiaCityCheck::assess`]), so closing the same books
//! gives the same figures to the kopeck. Nothing is written (no surcharge entries, no record): the
//! final assessment is the closing's. `missing` names what the books still lack (the month's
//! accruals, acts of the gig contracts in force).

use std::borrow::Cow;

use chrono::NaiveDate;

use engine::access::ProcAction;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::Access;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Serialize;

use super::diia_city_compliance_get::ComplianceRecord;
use super::diia_city_tax_debt_set::TaxDebtRecord;
use crate::payroll::closing::diia_city_check::DiiaCityCheck;
use crate::payroll::queries::diia::compliance::manual_compliance;
use crate::payroll::registers::diia_city_compliance::COMPLIANCE;

/// The preliminary assessment of a month: the record the closing would leave in the register
/// (computed, or the manual one it keeps), its diagnostics and the gaps of the books.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompliancePreview {
    #[serde(flatten)]
    pub record: Option<ComplianceRecord>,
    /// Always `true`: the figures are preliminary; the closing gives the final ones.
    pub preliminary: bool,
    /// The month already has a record (closing or manual): `payroll.diiaCityCompliance.get`.
    pub checked: bool,
    /// The first day of accounting of the organization, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounting_start: Option<NaiveDate>,
    /// The step's diagnostics on the books as they are now.
    pub diagnostics: Vec<Diagnostic>,
    /// What the books of the month still lack (accruals, acts of gig contracts).
    pub missing: Vec<String>,
    /// The accountant's mark of the month's tax debt, if entered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tax_debt_mark: Option<TaxDebtRecord>,
}

/// The preview's marks beside its record; only the schema of [`CompliancePreview`] uses this type.
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct PreviewMarks {
    /// Завжди true: оцінка попередня, остаточну дає закриття місяця.
    preliminary: bool,
    /// За місяць уже є запис закриття або ручний запис.
    checked: bool,
    /// Перший день обліку організації в програмі.
    #[serde(skip_serializing_if = "Option::is_none")]
    accounting_start: Option<NaiveDate>,
    /// Діагностики кроку закриття «Перевірка вимог Дія Сіті» за даними обліку зараз.
    diagnostics: Vec<Diagnostic>,
    /// Чого ще бракує в обліку місяця: нарахувань, актів гіг-контрактів.
    missing: Vec<String>,
    /// Позначка бухгалтера про податковий борг за місяць (п. 10 ч. 2 ст. 5 Закону № 1667-IX), якщо внесена.
    #[serde(skip_serializing_if = "Option::is_none")]
    tax_debt_mark: Option<TaxDebtRecord>,
}

impl JsonSchema for CompliancePreview {
    fn schema_name() -> Cow<'static, str> {
        "PayrollDiiaCityCompliancePreview".into()
    }

    /// The month's record (the schema shared by `.get` and `.set`) and the marks.
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let record = generator.subschema_for::<ComplianceRecord>();
        let marks = PreviewMarks::json_schema(generator);
        let mut schema = serde_json::Map::new();
        schema.insert(
            "allOf".into(),
            Value::Array(vec![Value::from(record), Value::from(marks)]),
        );
        Schema::from(schema)
    }
}

engine::input! {
    #[derive(Debug)]
    pub struct CompliancePreviewInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
    }
}

pub struct DiiaCityCompliancePreview;

impl Query for DiiaCityCompliancePreview {
    const NAME: &'static str = "payroll.diiaCityCompliance.preview";
    /// A method of the «Дія Сіті: відповідність вимогам» processor; it writes nothing, so `VIEW`.
    const ACCESS: Access = Access::processor("payroll.diiaCityCompliance", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Попередня оцінка відповідності вимогам Дія Сіті за місяць до його закриття, без запису";
    const DETAILS: &'static str = "Дія Сіті: попередня оцінка вимог ст. 5 Закону № 1667-IX за місяць за даними обліку зараз — той самий розрахунок, що й крок закриття «Перевірка вимог Дія Сіті» (нарахування місяця, середньооблікова кількість спеціалістів, курс євро НБУ на перше число), без проводок донарахувань і без запису в регістр. Остаточну оцінку дає закриття місяця.";
    const LABELS: &'static [(&'static str, &'static str)] = &[("period", "Місяць")];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["closing.month.close"],
        ..engine::usecase::Workflow::NONE
    };
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = CompliancePreviewInput;
    type Output = CompliancePreview;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: CompliancePreviewInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<CompliancePreview> {
        let p: Period = *input.period;
        let org = ctx
            .catalog_item_of(Organization::CODE, &input.org)
            .map_err(|_| Error::field("org", "Організацію не знайдено"))?;
        let checked = ctx
            .slice_last(COMPLIANCE, Some(&org.id), p.first_day(), &[])?
            .is_some_and(|r| r.period == p.first_day());
        let out = DiiaCityCheck::assess(*ctx, &org.id, p)?;
        let written = out
            .movements
            .info
            .into_iter()
            .find(|w| w.register == COMPLIANCE)
            .map(|w| w.value);
        let values = match written {
            Some(v) => Some(v),
            None => manual_compliance(ctx, &org.id, p)?,
        };
        Ok(CompliancePreview {
            record: values.and_then(|v| match v {
                Value::Object(values) => Some(ComplianceRecord {
                    values,
                    outdated: None,
                }),
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_) => None,
            }),
            preliminary: true,
            checked,
            accounting_start: engine::closing::accounting_start(ctx, &org.id)?,
            diagnostics: out.diagnostics,
            missing: crate::payroll::queries::diia::preview::missing(ctx, &org.id, p)?,
            tax_debt_mark: TaxDebtRecord::of_month(ctx, &org.id, p)?,
        })
    }
}
