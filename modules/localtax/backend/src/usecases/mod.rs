//! The JSON-RPC methods of the module as use cases, one file per method. Every output is a typed
//! `Serialize` struct with `schemars::JsonSchema` (`result_schema`).

mod calculate;
mod calendar_get;
mod luxury_car_import;
mod luxury_car_list;
mod minimum_tax_liability_get;
mod tax_object_new;

pub use calculate::{Calculate, CalculateInput};
pub use calendar_get::{CalendarGet, CalendarInput};
pub use luxury_car_import::{LuxuryCarImport, LuxuryImportInput};
pub use luxury_car_list::{LuxuryCarList, LuxuryMatchInput};
pub use minimum_tax_liability_get::{MinimumTaxLiabilityGet, MpzInput};
pub use tax_object_new::{ObjectFromAssetInput, TaxObjectNew};

use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(CalendarGet)
        .usecase(Calculate)
        .usecase(MinimumTaxLiabilityGet)
        .usecase(TaxObjectNew)
        .usecase(LuxuryCarImport)
        .usecase(LuxuryCarList);
}

/// The organization exists (1004 otherwise).
fn require_org(ctx: &ReadCtx<'_>, org: &Id) -> Result<()> {
    ctx.catalog_item_of(Organization::CODE, org).map(|_| ())
}

/// A year from the input (error 1001 if out of range).
fn year(y: i64) -> Result<kernel::Year> {
    let wrong = || Error::field("year", "Вкажіть рік від 2000 до 2100");
    let y = i32::try_from(y).map_err(|_| wrong())?;
    if !(2000..=2100).contains(&y) {
        return Err(wrong());
    }
    kernel::Year::new(y).map_err(|_| wrong())
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON their schemas describe: the same keys in the same
    //! order (every optional field filled), the enumeration values are the codes of the module.

    use chrono::NaiveDate;
    use engine::prelude::*;
    use schemars::generate::SchemaSettings;

    use super::calculate::{CalcOutput, CalcRow};
    use super::luxury_car_import::{ImportResult, Skipped};
    use super::luxury_car_list::Candidate;
    use super::minimum_tax_liability_get::{MpzLine, MpzOutput};
    use super::tax_object_new::Draft;
    use crate::queries::calendar::{CommunityPart, Obligation, ObligationKind, Status};

    fn schema<T: schemars::JsonSchema>() -> Value {
        let schema = SchemaSettings::draft07()
            .for_serialize()
            .into_generator()
            .into_root_schema_for::<T>();
        serde_json::to_value(schema).unwrap()
    }

    fn property_names<T: schemars::JsonSchema>() -> Vec<String> {
        schema::<T>()["properties"]
            .as_object()
            .expect("an object schema")
            .keys()
            .cloned()
            .collect()
    }

    fn keys(v: &impl serde::Serialize) -> Vec<String> {
        serde_json::to_value(v)
            .unwrap()
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect()
    }

    fn enum_values<T: schemars::JsonSchema>() -> Vec<String> {
        schema::<T>()["enum"]
            .as_array()
            .expect("an enumeration")
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let day = NaiveDate::from_ymd_opt(2026, 2, 20).unwrap();
        let part = CommunityPart {
            community: Id::new(),
            name: "Громада".into(),
            accrued: a("100.00"),
            paid: a("40.00"),
            balance: a("60.00"),
        };
        assert_eq!(keys(&part), property_names::<CommunityPart>());
        let obligation = Obligation {
            key: "payment:land_tax:2026-01".into(),
            kind: ObligationKind::Payment,
            tax: "land_tax".into(),
            tax_label: "Земельний податок".into(),
            form: Some("J0602008".into()),
            period: "2026-01".into(),
            label: "Земельний податок за січень 2026".into(),
            due: day,
            due_nominal: day,
            weekend: false,
            due_note: "п. 287.3 ПКУ".into(),
            accrued: part.accrued,
            paid: part.paid,
            balance: part.balance,
            status: Status::Overdue,
            communities: vec![part],
        };
        assert_eq!(keys(&obligation), property_names::<Obligation>());
        let row = CalcRow {
            object: Id::new(),
            name: "Ділянка".into(),
            tax: "land_tax".into(),
            community: Id::new(),
            cadastral_number: Some("8000000000:91:123:0045".into()),
            registry_number: Some("123".into()),
            vin: Some("WDD0000000000T001".into()),
            ngo: Some(kernel::Exact::new(Decimal::ONE)),
            ngo_source: Some("index".into()),
            annual: a("12.00"),
            months: vec![a("1.00"); 12],
            quarters: vec![a("3.00"); 4],
            month_amount: Some(a("1.00")),
        };
        assert_eq!(keys(&row), property_names::<CalcRow>());
        let calc = CalcOutput {
            rows: vec![row],
            total: a("12.00"),
            problems: engine::notice::Notice::new(
                crate::rules::notices::LocaltaxNotice::ObjectRateMissing,
                "немає ставки",
            )
            .into(),
        };
        assert_eq!(keys(&calc), property_names::<CalcOutput>());
        let line = MpzLine {
            object: Id::new(),
            name: "Пай".into(),
            cadastral_number: String::new(),
            purpose: "01.01".into(),
            ngo: a("100000.00"),
            months: 12,
            mpz: a("5000.00"),
            minimum: Some(a("5000.00")),
            land_tax: a("1000.00"),
        };
        assert_eq!(keys(&line), property_names::<MpzLine>());
        let mpz = MpzOutput {
            rows: vec![line],
            total: a("5000.00"),
            land_tax: a("1000.00"),
            problems: engine::notice::Notice::new(
                crate::rules::notices::LocaltaxNotice::NgoMissing,
                "немає НГО",
            )
            .into(),
        };
        assert_eq!(keys(&mpz), property_names::<MpzOutput>());
        let draft = Draft {
            id: Some(Id::new()),
            catalog_type: "vehicle".into(),
            name: "Автомобіль".into(),
            data: Row::new(),
        };
        assert_eq!(keys(&draft), property_names::<Draft>());
        let imported = ImportResult {
            added: 1,
            removed: 0,
            skipped: vec![Skipped {
                line: 3,
                reason: "немає марки або моделі".into(),
            }],
        };
        assert_eq!(keys(&imported), property_names::<ImportResult>());
        assert_eq!(keys(&imported.skipped[0]), property_names::<Skipped>());
        let candidate = Candidate {
            id: Id::new(),
            name: "Марка Модель".into(),
            brand: "Марка".into(),
            model: "Модель".into(),
            manufacture_year: Some(2024),
            engine_cc: Some(2999),
            fuel: "PETROL".into(),
            matched: vec!["brand", "model"],
            exact: false,
        };
        assert_eq!(keys(&candidate), property_names::<Candidate>());
        assert_eq!(enum_values::<ObligationKind>(), ["DECLARATION", "PAYMENT"]);
        assert_eq!(enum_values::<Status>(), ["DONE", "DUE", "OVERDUE"]);
    }
}
