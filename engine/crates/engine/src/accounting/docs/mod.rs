//! Core documents: `opening_balance` (Введення залишків) and `manual_operation` (Ручна операція),
//! with the rules shared by the wizard and the migration from BAS ([`opening`]), the tabs of
//! «Введення залишків» that modules add for their registers ([`opening_contributor`]), the sides of
//! the entries on the accounts that the shared registers mirror ([`register_side`]), and the
//! calculator of the transport cost share for a batch entered by «Ручна операція», which follows
//! the batch's goods that are gone or moved ([`transport_costs`]).

mod manual_operation;
pub(crate) use manual_operation::advance::{ADVANCE_MOVE, SETTLE, TRANSFER};
pub mod opening;
mod opening_balance;
pub mod opening_contributor;
pub mod pre_start_turnovers;
pub mod register_side;
pub(crate) mod transport_costs;

pub use manual_operation::{
    EntryLine, ManualOperation, ManualOperationTables, ManualOperationTotals, ManualOperationType,
};
pub use opening_balance::{
    AccountLine, BLANK_BALANCE, BLANK_STOCK, CashKind, CashLine, OpeningBalance,
    OpeningBalanceTables, OpeningBalanceTotals, OpeningBalanceType, OpeningSide, SettlementLine,
    StockLine,
};
pub use opening_contributor::{MirrorOpening, OpeningContributor, OpeningContributors};
pub use pre_start_turnovers::{
    CashFlowLine, EquityChangeLine, EquityColumn, EquityLine, PreStartTurnovers,
    PreStartTurnoversTables, PreStartTurnoversTotals, PreStartTurnoversType, TurnoverLine,
    year_reports_cover,
};

use serde_json::json;

use crate::error::{Error, Result};
use crate::meta::ChoiceParam;
use crate::typed::SubcontoValue;

/// Auxiliary account for opening balances.
pub const OPENING_ACCOUNT: &str = crate::acc::OPENING_BALANCES.code();

/// Entries are posted only to accounts without sub-accounts (Інструкція № 291).
fn leaf() -> ChoiceParam {
    ChoiceParam::value(crate::meta::LEAF_PARAM, json!(true))
}

/// Restricts the contract in the subconto of a settlement account by kind: contracts of the
/// customer side on 361, 362, 363 and 681, of the supplier side on 631, 632, 633 and 371
/// (Інструкція № 291: рах. 36 «Розрахунки з покупцями та замовниками», 63 «Розрахунки з
/// постачальниками та підрядниками», субрах. 371 «Розрахунки за виданими авансами», 681 «Розрахунки
/// за авансами одержаними»). The restriction is soft: it only warns, and «Показати всі» lifts it; a
/// new card created from the field takes the side (`catalog.new`). Another account lifts it (the
/// second subconto of such an account is not a contract, or is a contract of any kind).
fn contract_side_of(account_field: &str) -> ChoiceParam {
    use crate::accounting::settlements::{CUSTOMER_SIDE, SUPPLIER_SIDE};
    ChoiceParam::map(
        crate::accounting::catalogs::ContractData::F.kind.name(),
        account_field,
        &[
            ("361", CUSTOMER_SIDE),
            ("362", CUSTOMER_SIDE),
            ("363", CUSTOMER_SIDE),
            ("681", CUSTOMER_SIDE),
            ("631", SUPPLIER_SIDE),
            ("632", SUPPLIER_SIDE),
            ("633", SUPPLIER_SIDE),
            ("371", SUPPLIER_SIDE),
        ],
    )
    .soft()
    .message("Договір «{value}» має вид «{actual}»: на цьому рахунку ведуть розрахунки за договорами виду {expected}")
}

const STOCK_ACCOUNT_TEXT: &str = "Рахунок має бути кількісним субрахунком обліку запасів";

/// A subconto as stored: an identifier is an item, anything else a code.
fn subconto_value(text: String) -> SubcontoValue {
    match kernel::Id::parse(&text) {
        Ok(id) => SubcontoValue::Ref(id),
        Err(_) => SubcontoValue::Code(text),
    }
}

/// The currency of a code of the catalog «Валюта» (ISO 4217, `kernel::Currency`).
fn currency_of_code(code: &str) -> Result<kernel::Currency> {
    kernel::Currency::parse(code).map_err(|e| Error::validation(e.to_string()))
}

fn path(table: &str, i: usize, field: &str) -> String {
    format!("{table}[{i}].{field}")
}

fn row_msg(table_label: &str, i: usize, msg: &str) -> String {
    format!("{table_label}, рядок {}: {msg}", i + 1)
}

/// Registers the core documents.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    // Their rows are typed sides of entries (the register side of the mirrors, `build`).
    app.document(OpeningBalanceType)
        .typed_side(crate::platform::integrity::Place::Opening)
        .typed_side_rows("accounts")
        .typed::<OpeningBalance>()
        // The opening balances and the manual operations: only the brick `manual_entries`.
        .restricted()
        .invariants();
    app.document(ManualOperationType)
        .typed_side(crate::platform::integrity::Place::Manual)
        .typed_side_rows("entries")
        .typed::<ManualOperation>()
        .restricted()
        .invariants();
    // The data «до початку обліку»: no entries, read by the frame of the year.
    app.document(PreStartTurnoversType)
        .typed::<PreStartTurnovers>()
        .restricted()
        .invariants();
    // Adds the tabs of the modules once every module has registered.
    app.build_step(opening_contributor::add_tabs);
}
