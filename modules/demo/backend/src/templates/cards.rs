//! The structures that the templates use to build the cards of the core catalogs and the core
//! documents (`engine::typed::Body`): one import for every template, plus the cards that several
//! templates share.

pub(crate) use engine::acc;
pub(crate) use engine::cash::{BankAccountData, BankAccountKind, CashDeskData};
pub(crate) use engine::core_catalogs::{
    CashFlowActivity, ContractData, ContractVatMode, CounterpartyData, CounterpartyKind, Currency,
    DivisionData, DivisionKind, EnterpriseCategory, ExpenseItemData, ExpenseKind, Item, ItemData,
    ItemKind, OrgKind, OrgTaxSystem, OrganizationData, ReportingFramework, TaxOfficeCatalog, Unit,
    Warehouse, WarehouseData, WarehouseKind,
};
pub(crate) use engine::core_docs::{
    AccountLine, CashKind, CashLine, OpeningBalance, OpeningBalanceTables, OpeningSide,
    SettlementLine, StockLine,
};
pub(crate) use engine::kinds::{BankAccount, CashDesk, Contract, Counterparty, ExpenseItem};
pub(crate) use engine::typed::{Body, Code, Kind, Ref};
pub(crate) use kernel::Address;

use engine::prelude::*;

/// A bank account of `org`: its IBAN, bank and kind (the keys in this order).
pub(crate) fn bank_account(
    org: Id,
    iban: &str,
    bank_name: &str,
    bank_code: Option<&str>,
    kind: BankAccountKind,
) -> Body {
    let f = BankAccountData::F;
    Body::new()
        .org(org)
        .set(f.iban, iban.into())
        .set(f.bank_name, bank_name.into())
        .opt(f.bank_code, bank_code.map(str::to_string))
        .set(f.kind, kind)
}

/// A contract of `org` with `cp`: the beginning of its card (the keys in this order); the kind and
/// the terms follow.
pub(crate) fn contract(org: Id, cp: Ref<Counterparty>) -> Body {
    let f = ContractData::F;
    Body::new()
        .set(f.org, Ref::new(org))
        .set(f.counterparty, cp)
}

/// The rows of a table of the opening balances another part left in the session as JSON.
pub(crate) fn opening_rows(values: Vec<Value>) -> Vec<Body> {
    super::rows(values)
}

/// An employee of the story the payroll parts pay (the session value `staff`): the salary as
/// the template wrote it.
#[derive(serde::Serialize)]
pub(crate) struct StaffEntry<'a> {
    pub employee: Id,
    pub salary: &'a str,
    pub hired: bool,
}

/// What a customer owes on the opening day (the session values `receivable.<p>` the cash parts
/// collect): the amount as the template wrote it.
#[derive(serde::Serialize)]
pub(crate) struct Receivable<'a> {
    pub amount: &'a str,
}

/// A decimal literal of a template (`"3642988.30"`).
pub(crate) fn amount(text: &str) -> Result<Amount> {
    text.parse()
        .map_err(|e| Error::internal(format!("сума «{text}» шаблону: {e}")))
}
