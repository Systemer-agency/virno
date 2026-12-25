//! The JSON-RPC methods of the module as use cases, one file per method; every output is a typed
//! `Serialize` struct with `schemars::JsonSchema` (the read models of [`crate::queries`]).

mod contract_state_get;
mod interest_calculate;
mod lease_calculate;
mod schedule_calculate;

pub use contract_state_get::{ContractStateGet, ContractStateInput};
pub use interest_calculate::{InterestCalcInput, InterestCalculate};
pub use lease_calculate::{LeaseCalculate, LeaseMeasureInput};
pub use schedule_calculate::{ScheduleBuildInput, ScheduleCalculate};

use engine::prelude::*;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(ScheduleCalculate)
        .usecase(ContractStateGet)
        .usecase(LeaseCalculate)
        .usecase(InterestCalculate);
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON their schemas describe: the same keys in the same
    //! order, the codes of the enumerations are those of the module, the schema names are
    //! prefixed with the module.

    use engine::prelude::*;
    use rust_decimal_macros::dec;
    use schemars::generate::SchemaSettings;

    use crate::domain::interest::{BaseDays, DayCount};
    use crate::model::fin_kind::contract_kind_codes;
    use crate::queries::contract_state::{ContractState, NextPayment, ScheduleRef};
    use crate::queries::interest_calc::{InterestCalc, InterestPeriodPart, InterestSegment};
    use crate::queries::lease_measure::{DiscountFactor, LeaseMeasure, LeasePaymentPv};
    use crate::queries::schedule::{RowOut, ScheduleOut, Totals};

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

    fn enum_values<T: schemars::JsonSchema>(property: &str) -> Vec<String> {
        schema::<T>()["properties"][property]["enum"]
            .as_array()
            .expect("an enumeration")
            .iter()
            .map(|v| v.as_str().expect("a code").to_string())
            .collect()
    }

    fn d(s: &str) -> Date {
        kernel::parse_date(s).unwrap()
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn row() -> RowOut {
        RowOut {
            date: d("2026-02-01"),
            days: BaseDays(30),
            principal: a("8431.10"),
            interest: a("3550.68"),
            total: a("11981.78"),
            balance: a("231568.90"),
        }
    }

    fn contract_state(kind: &'static str) -> ContractState {
        ContractState {
            contract: Id::new(),
            kind,
            currency: "UAH".into(),
            date: d("2026-03-31"),
            principal: a("1000"),
            principal_current: a("1000"),
            principal_long_term: Amount::ZERO,
            overdue: Amount::ZERO,
            overdue_since: None,
            interest_accrued: Amount::ZERO,
            interest_to_date: a("5.00"),
            next: Some(NextPayment {
                date: d("2026-04-01"),
                principal: a("500"),
                interest: a("10"),
                total: a("510"),
            }),
            schedule: Some(ScheduleRef {
                doc_id: None,
                date: d("2026-01-02"),
            }),
        }
    }

    fn segment() -> InterestSegment {
        InterestSegment {
            from: d("2026-03-01"),
            to: d("2026-03-10"),
            days: BaseDays(10),
            base: a("100000"),
            rate: kernel::Percent::new(dec!(18)),
            year_days: Some(BaseDays(365)),
            period_days: None,
            amount: a("493.15"),
            overdue: false,
        }
    }

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let r = row();
        assert_eq!(keys(&r), property_names::<RowOut>());
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["date"], json!("2026-02-01"));
        assert_eq!(v["days"], json!("30"));
        assert_eq!(v["principal"], json!("8431.10"));
        let totals = Totals {
            principal: a("8431.10"),
            interest: a("3550.68"),
            total: a("11981.78"),
        };
        assert_eq!(keys(&totals), property_names::<Totals>());
        let schedule = ScheduleOut {
            rows: vec![r],
            totals,
        };
        assert_eq!(keys(&schedule), property_names::<ScheduleOut>());

        let state = contract_state("LOAN_RECEIVED");
        assert_eq!(keys(&state), property_names::<ContractState>());
        let next = state.next.as_ref().unwrap();
        assert_eq!(keys(next), property_names::<NextPayment>());
        let in_force = state.schedule.as_ref().unwrap();
        assert_eq!(keys(in_force), property_names::<ScheduleRef>());
        let v = serde_json::to_value(&state).unwrap();
        assert_eq!(v["overdueSince"], Value::Null);
        assert_eq!(v["schedule"], json!({"docId": null, "date": "2026-01-02"}));

        let payment = LeasePaymentPv {
            n: 1,
            date: d("2026-01-31"),
            payment: a("10000"),
            factor: DiscountFactor::shown(kernel::Exact::new(dec!(0.990099))),
            present_value: a("9900.99"),
        };
        assert_eq!(keys(&payment), property_names::<LeasePaymentPv>());
        let measure = LeaseMeasure {
            minimum_payments: a("360000"),
            present_value: a("301075.05"),
            fair_value: None,
            recognized: a("301075.05"),
            finance_cost: a("58924.95"),
            rate: kernel::Percent::new(dec!(12)),
            monthly_rate: kernel::Percent::new(dec!(1)),
            payments: vec![payment],
        };
        assert_eq!(keys(&measure), property_names::<LeaseMeasure>());

        let s = segment();
        assert_eq!(keys(&s), property_names::<InterestSegment>());
        let period = InterestPeriodPart {
            from: d("2026-03-01"),
            to: d("2026-03-10"),
            days: BaseDays(10),
            amount: a("493.15"),
        };
        assert_eq!(keys(&period), property_names::<InterestPeriodPart>());
        let calc = InterestCalc {
            contract: Id::new(),
            from: d("2026-03-01"),
            to: d("2026-03-10"),
            day_count: "ACT_ACT",
            periods: vec![period.clone()],
            segments: vec![s],
            total: a("493.15"),
        };
        assert_eq!(keys(&calc), property_names::<InterestCalc>());
        assert_eq!(
            serde_json::to_value(&calc).unwrap()["dayCount"],
            json!("ACT_ACT")
        );
    }

    /// The codes a schema lists are the codes of the module: the kinds of a financial contract
    /// (`finKind`) and the day-count conventions (`dayCount`).
    #[test]
    fn enumerations_are_the_codes_of_the_module() {
        let kinds = enum_values::<ContractState>("kind");
        assert_eq!(kinds, contract_kind_codes());
        for kind in contract_kind_codes() {
            let v = serde_json::to_value(contract_state(kind)).unwrap();
            assert!(kinds.contains(&v["kind"].as_str().unwrap().to_string()));
        }
        let day_counts: Vec<&str> = DayCount::OPTIONS.iter().map(|(code, _)| *code).collect();
        assert_eq!(enum_values::<InterestCalc>("dayCount"), day_counts);
    }

    /// The schema names are those of the module (`Finance…`), not the generic names of the Rust
    /// types, so they do not collide in `components.schemas` of the OpenRPC document.
    #[test]
    fn schema_names_are_prefixed() {
        assert_eq!(schema::<ScheduleOut>()["title"], "FinanceSchedule");
        assert_eq!(schema::<RowOut>()["title"], "FinanceScheduleRow");
        assert_eq!(schema::<Totals>()["title"], "FinanceScheduleTotals");
        assert_eq!(schema::<ContractState>()["title"], "FinanceContractState");
        assert_eq!(schema::<NextPayment>()["title"], "FinanceNextPayment");
        assert_eq!(schema::<ScheduleRef>()["title"], "FinanceScheduleRef");
        assert_eq!(schema::<LeaseMeasure>()["title"], "FinanceLeaseMeasure");
        assert_eq!(schema::<LeasePaymentPv>()["title"], "FinanceLeasePayment");
        assert_eq!(schema::<InterestCalc>()["title"], "FinanceInterestCalc");
        assert_eq!(
            schema::<InterestSegment>()["title"],
            "FinanceInterestSegment"
        );
    }
}
