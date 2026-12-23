//! The JSON-RPC methods of the module as use cases, one file per method; the methods of the
//! statement import are in `statement/usecases/`. Every output is a typed `Serialize` struct with
//! `schemars::JsonSchema` (`result_schema`).

mod accountable_excess_list;
mod balance_list;
mod bank_payments_export;
mod bank_payments_set_exported;
mod day_settlements_get;
mod order_number_reserve;

pub use accountable_excess_list::{AccountableExcessInput, AccountableExcessList};
pub use balance_list::{BalanceList, BalancesInput};
pub use bank_payments_export::{BankPaymentsExport, BankPaymentsExportInput};
pub use bank_payments_set_exported::{BankPaymentsSetExported, BankPaymentsSetExportedInput};
pub use day_settlements_get::{DaySettlementsGet, DaySettlementsInput};
pub use order_number_reserve::{OrderNumberReserve, ReserveOrderNumberInput, ReservedNumber};

use engine::ModuleBuilder;

/// Registers the methods (after those of the statement import).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(BalanceList)
        .usecase(AccountableExcessList)
        .usecase(DaySettlementsGet)
        .usecase(OrderNumberReserve)
        .usecase(BankPaymentsExport)
        .usecase(BankPaymentsSetExported);
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON their schemas describe: the same keys in the same
    //! order (every optional field filled), the enumeration values are the codes of the module.

    use chrono::NaiveDate;
    use engine::cash::HolderKind;
    use engine::prelude::*;
    use schemars::generate::SchemaSettings;

    use crate::model::ops::Direction;
    use crate::queries::balances::{Balance, HolderKindCode};
    use crate::queries::excess_per_diem::ExcessLine;
    use crate::queries::limits::DayTotal;
    use crate::statement::output::{
        ImportError, ImportedStatement, LineMatchOutput, ParsedStatement, RecognizedMatch,
        SkippedLine, SkippedMatch, StatementCheck, StatementLine, StatementSummary,
    };
    use crate::usecases::ReservedNumber;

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

    /// The values of an enumeration: `enum`, or the `const` of the `oneOf` variants (a variant with
    /// a doc comment is its own variant).
    fn enum_values<T: schemars::JsonSchema>() -> Vec<String> {
        let s = schema::<T>();
        if let Some(values) = s["enum"].as_array() {
            return values
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
        }
        s["oneOf"]
            .as_array()
            .expect("an enumeration")
            .iter()
            .map(|v| v["const"].as_str().expect("a constant").to_string())
            .collect()
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let day = NaiveDate::from_ymd_opt(2026, 3, 5).unwrap();
        let balance = Balance {
            kind: HolderKind::Bank.into(),
            id: Id::new(),
            name: "Поточний рахунок".into(),
            currency: "UAH".into(),
            account: "311".into(),
            bank_kind: Some("CURRENT".into()),
            amount: a("100.00"),
            cur_amount: kernel::CurAmount::uah(a("100.00")),
        };
        assert_eq!(keys(&balance), property_names::<Balance>());
        let excess = ExcessLine {
            doc: Id::new(),
            number: "АЗ-000001".into(),
            date: day,
            employee: Id::new(),
            employee_name: "Працівник".into(),
            amount: a("10.00"),
        };
        assert_eq!(keys(&excess), property_names::<ExcessLine>());
        let total = DayTotal {
            counterparty: Id::new(),
            counterparty_name: "ТОВ «Альфа»".into(),
            direction: Direction::In,
            total: a("11000.00"),
            limit: Some(a("10000.00")),
            available: Some(Amount::ZERO),
            exceeded: true,
            documents: vec![Id::new()],
        };
        assert_eq!(keys(&total), property_names::<DayTotal>());
        let number = ReservedNumber {
            number: "ПКО-000001".into(),
            field: engine::cash::ORDER_NUMBER_FIELD,
        };
        assert_eq!(keys(&number), property_names::<ReservedNumber>());
        let summary = StatementSummary {
            bank_account: Id::new(),
            bank_account_name: "Поточний рахунок".into(),
            iban: "UA933000010000026001000000001".into(),
            currency: "UAH".into(),
            encoding: "UTF-8".into(),
            format_version: "1.03".into(),
            period_from: Some(day),
            period_to: Some(day),
            opening_balance: Some(a("1.00")),
            closing_balance: Some(a("2.00")),
            total_in: a("1.00"),
            total_out: Amount::ZERO,
            documents: 1,
            new: 1,
            duplicates: 0,
            recognized: 1,
        };
        assert_eq!(keys(&summary), property_names::<StatementSummary>());
        let check = StatementCheck::from(engine::notice::Notice::new(
            crate::rules::notices::CashNotice::StatementTotalInMismatch,
            "Сума надходжень у документах виписки 1,00 не дорівнює підсумку «ВсегоПоступило» 2,00",
        ));
        assert_eq!(keys(&check), property_names::<StatementCheck>());
        let recognized = RecognizedMatch {
            kind: "counterparty",
            doc_type: "cash.bank_receipt",
            doc_type_name: "Надходження на банківський рахунок".into(),
            operation: Some("CUSTOMER_PAYMENT"),
            confidence: 95,
            confidence_label: "висока",
            reason: "за кодом ЄДРПОУ".into(),
            operation_name: Some("Оплата від покупця"),
            created_counterparty: Some(true),
        };
        assert_eq!(keys(&recognized), property_names::<RecognizedMatch>());
        let skipped = SkippedMatch {
            kind: "skipped",
            doc_type: None,
            confidence: 0,
            confidence_label: "не розпізнано",
            reason: "Рядок повторюється у файлі виписки".into(),
        };
        assert_eq!(keys(&skipped), property_names::<SkippedMatch>());
        let id = Some(Id::new());
        let name = Some("Назва".to_string());
        let line = StatementLine {
            index: 1,
            number: "101".into(),
            date: day,
            amount: a("1.00"),
            direction: Some(Direction::In),
            counterparty_name: "ТОВ «Альфа»".into(),
            counterparty_code: "41000001".into(),
            counterparty_iban: "UA123000020000026006000000011".into(),
            purpose: "Оплата".into(),
            status: "duplicate",
            duplicate_of: id,
            duplicate_of_name: name.clone(),
            counterparty: id,
            counterparty_repr: name.clone(),
            contract: id,
            contract_repr: name.clone(),
            invoice: id,
            invoice_repr: name.clone(),
            tax: id,
            tax_repr: name.clone(),
            employee: id,
            employee_repr: name,
            matched: Some(LineMatchOutput::Recognized(recognized)),
        };
        assert_eq!(keys(&line), property_names::<StatementLine>());
        let parsed = ParsedStatement {
            summary,
            checks: vec![check],
            lines: vec![line],
        };
        assert_eq!(keys(&parsed), property_names::<ParsedStatement>());
        let skipped_line = SkippedLine {
            index: 2,
            reason: "Уже відображено документом".into(),
            doc_id: Some(Id::new()),
        };
        assert_eq!(keys(&skipped_line), property_names::<SkippedLine>());
        let error = ImportError {
            index: 3,
            doc_id: Some(Id::new()),
            message: "не проведено".into(),
        };
        assert_eq!(keys(&error), property_names::<ImportError>());
        let imported = ImportedStatement {
            created: vec![Id::new()],
            posted: vec![],
            counterparties: vec![],
            skipped: vec![skipped_line],
            errors: vec![error],
        };
        assert_eq!(keys(&imported), property_names::<ImportedStatement>());
        // The enumerations are the codes of the module.
        assert_eq!(
            enum_values::<HolderKindCode>(),
            [HolderKind::Bank.code(), HolderKind::Cash.code()]
        );
        assert_eq!(
            enum_values::<Direction>(),
            [Direction::In.code(), Direction::Out.code()]
        );
    }
}
