//! `payroll.diiaCityCompliance.get {org, period}`: a month's record in the register
//! `payroll.diia_city_compliance`, computed by the closing step `payroll.diia_city_check` or set by
//! hand (`payroll.diiaCityCompliance.set`); `checked: false` and no values if the month was not
//! checked. `outdated` means the computed result no longer matches the documents of the month
//! ([`crate::payroll::queries::diia::compliance::computed_outdated`]). `accountingStart` is the
//! organization's first day of accounting by the rule of the core
//! ([`engine::closing::accounting_start`]): the screen shows the months before it as «до початку
//! обліку», as the closing does, without calling `closing.month.list`, a method of another screen
//! whose permission the payroll accountant does not have. `taxDebtMark` is the accountant's mark of
//! the month's tax debt (п. 10 ч. 2 ст. 5 Закону № 1667-IX), if entered.

use std::borrow::Cow;

use chrono::NaiveDate;

use engine::access::ProcAction;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::Access;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::Serialize;
use serde_json::Map;

use super::diia_city_tax_debt_set::TaxDebtRecord;
use crate::payroll::registers::diia_city_compliance::{self, COMPLIANCE};

/// A month's record in the register `payroll.diia_city_compliance`: the register values
/// (`meta.infoRegisters`: `payTotal`, `specialists`, `avgPayEur`, `avgPayOk`, `headcountOk`,
/// `compliant`, the surcharges, `manual`, `comment`), the computed details (`noPayments`,
/// `transitionMonths`, `persons`) and, for `payroll.diiaCityCompliance.get`, `outdated`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComplianceRecord {
    #[serde(flatten)]
    pub values: Map<String, Value>,
    /// Whether the computed result no longer matches the documents of the month.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outdated: Option<bool>,
}

impl JsonSchema for ComplianceRecord {
    fn schema_name() -> Cow<'static, str> {
        "PayrollDiiaCityCompliance".into()
    }

    /// The register values, described by the register's metadata.
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let mut props: Map<String, Value> = diia_city_compliance::def()
            .values
            .iter()
            .map(|f| {
                (
                    f.name.clone(),
                    engine::platform::api::openrpc::bodies::field(f),
                )
            })
            .collect();
        props.insert(
            "noPayments".into(),
            json!({"type": "boolean", "description": "За місяць не було пільгових виплат"}),
        );
        props.insert(
            "transitionMonths".into(),
            json!({"type": "array", "description": "Донарахування після перехідного періоду за місяцями", "items": {"type": "object", "properties": {"period": {"$ref": "#/components/schemas/Period"}, "surcharge": {"$ref": "#/components/schemas/Amount"}, "esvSurcharge": {"$ref": "#/components/schemas/Amount"}}}}),
        );
        props.insert(
            "persons".into(),
            json!({"type": "array", "description": "Донарахування за особами (Д1, 4ДФ)", "items": {"type": "object"}}),
        );
        props.insert(
            "outdated".into(),
            json!({"type": "boolean", "description": "Розрахований результат уже не відповідає документам місяця: перезакрийте місяць"}),
        );
        let mut schema = Map::new();
        schema.insert("type".into(), json!("object"));
        schema.insert(
            "title".into(),
            json!("Дія Сіті: відповідність вимогам за місяць"),
        );
        schema.insert("properties".into(), Value::Object(props));
        schema.insert("additionalProperties".into(), json!(true));
        Schema::from(schema)
    }
}

/// `payroll.diiaCityCompliance.get`: the record of the month when there is one, whether the month
/// was checked and the start of accounting of the organization.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComplianceMonth {
    #[serde(flatten)]
    pub record: Option<ComplianceRecord>,
    /// Whether the month has a record, computed by the closing or set by hand.
    pub checked: bool,
    /// The first day of accounting of the organization, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accounting_start: Option<NaiveDate>,
    /// The accountant's mark of the month's tax debt, if entered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tax_debt_mark: Option<TaxDebtRecord>,
}

impl JsonSchema for ComplianceMonth {
    fn schema_name() -> Cow<'static, str> {
        "PayrollDiiaCityComplianceMonth".into()
    }

    /// The month's record (a reference to its shared schema, which `.set` also returns) and the
    /// month's marks.
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let record = generator.subschema_for::<ComplianceRecord>();
        let marks = MonthMarks::json_schema(generator);
        let mut schema = Map::new();
        schema.insert(
            "allOf".into(),
            Value::Array(vec![Value::from(record), Value::from(marks)]),
        );
        Schema::from(schema)
    }
}

/// A month's marks beside its record. Only the schema of [`ComplianceMonth`] uses this type; the
/// values are fields of [`ComplianceMonth`].
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct MonthMarks {
    /// Місяць перевірено: є запис закриття або ручний запис.
    checked: bool,
    /// Перший день обліку організації в програмі: місяці до нього — «до початку обліку».
    #[serde(skip_serializing_if = "Option::is_none")]
    accounting_start: Option<NaiveDate>,
    /// Позначка бухгалтера про податковий борг за місяць (п. 10 ч. 2 ст. 5 Закону № 1667-IX), якщо внесена.
    #[serde(skip_serializing_if = "Option::is_none")]
    tax_debt_mark: Option<TaxDebtRecord>,
}

engine::input! {
    #[derive(Debug)]
    pub struct ComplianceGetInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
    }
}

/// Adds `employee$` to the persons of a record, so the client does not have to list the employees
/// to name them.
fn name_persons(ctx: &engine::ReadCtx<'_>, values: &mut Map<String, Value>) {
    let names = ctx.names();
    if let Some(Value::Array(persons)) = values.get_mut("persons") {
        for p in persons.iter_mut() {
            if let Some(id) = p
                .get("employee")
                .and_then(Value::as_str)
                .map(str::to_string)
            {
                p["employee$"] = json!(names.get(&id));
            }
        }
    }
}

pub struct DiiaCityComplianceGet;

impl Query for DiiaCityComplianceGet {
    const NAME: &'static str = "payroll.diiaCityCompliance.get";
    /// A method of the «Дія Сіті: відповідність вимогам» processor.
    const ACCESS: Access = Access::processor("payroll.diiaCityCompliance", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Відповідність вимогам Дія Сіті за місяць (ст. 5 Закону № 1667-IX)";
    const DETAILS: &'static str = "Дія Сіті: відповідність вимогам ст. 5 Закону № 1667-IX за місяць — пільгові нарахування, кількість спеціалістів, середньомісячна винагорода в євро, ознаки, донарахування ПДФО.";
    const LABELS: &'static [(&'static str, &'static str)] = &[("period", "Місяць")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = ComplianceGetInput;
    type Output = ComplianceMonth;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ComplianceGetInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<ComplianceMonth> {
        let p: Period = *input.period;
        let org = ctx
            .catalog_item_of(Organization::CODE, &input.org)
            .map_err(|_| Error::field("org", "Організацію не знайдено"))?;
        let accounting_start = engine::closing::accounting_start(ctx, &org.id)?;
        let values = ctx
            .slice_last(COMPLIANCE, Some(&input.org), p.first_day(), &[])?
            .filter(|r| r.period == p.first_day())
            .and_then(|r| match r.value {
                Value::Object(values) => Some(values),
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_) => None,
            });
        let record = match values {
            // `outdated` marks a computed result that no longer matches the documents of the month.
            Some(mut values) => Some(ComplianceRecord {
                values: {
                    name_persons(ctx, &mut values);
                    values
                },
                outdated: Some(
                    crate::payroll::queries::diia::compliance::computed_outdated(
                        ctx, &input.org, p,
                    )?,
                ),
            }),
            None => None,
        };
        let tax_debt_mark = TaxDebtRecord::of_month(ctx, &input.org, p)?;
        Ok(ComplianceMonth {
            checked: record.is_some(),
            record,
            accounting_start,
            tax_debt_mark,
        })
    }
}
