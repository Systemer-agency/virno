//! The documents of a migration: one `opening_balance`, one `assets.opening` and one
//! [`PreStartTurnovers`] per (organization, date) among the documents of migrations. A new set of
//! rows is compared with the stored one by our accounts (by assets for `assets.opening`): new
//! accounts are added and equal ones kept, and different ones are replaced only with
//! `replaceBalances`, as a new version of the same document, never by deleting it.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use engine::acc;
use engine::accounting::assets::{FixedAsset, FixedAssetData};
use engine::core_docs::{
    AccountLine as AccountRow, CashFlowLine, CashKind, CashLine, EquityChangeLine, EquityColumn,
    EquityLine, OpeningBalance, OpeningBalanceTables, OpeningSide, PreStartTurnovers,
    PreStartTurnoversTables, SettlementLine, StockLine, TurnoverLine,
};
use engine::kinds::Currency as CurrencyCard;
use engine::prelude::*;

use crate::report::{MigrationNotice as N, Noticed};
use engine::typed::{FieldSet, Kind, TableId, TypedRow};
use kernel::CurAmount;

use super::Run;
use crate::batches::{self, BatchDocument};
use crate::report::{AccountTotal, CurrencyTotal, DocAccounts, DocReport, Issue, Place};

/// A table in the documents of a migration: the four tabs of «Введення залишків» (their structures
/// are in `engine::core_docs`); the rows of the assets module's document of opening balances of
/// fixed assets (`Cap::AssetOpening`, [`asset_row`]); and the tabs «Доходи й витрати», «Рух коштів»
/// і «Власний капітал» of «Обороти до початку обліку» (`run/turnovers.rs`, `run/pre_start.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DocTable {
    Accounts,
    Stock,
    Settlements,
    Cash,
    Assets,
    /// The turnovers of classes 7–9 from 1 January ([`TurnoverLine`]). They are data, not balances:
    /// they add nothing to the balances of the accounts ([`contribution`]).
    Turnovers,
    /// The cash flows by item from 1 January ([`CashFlowLine`]): data, no balances.
    CashFlows,
    /// The changes in equity from 1 January ([`EquityLine`]): data, not balances.
    Equity,
}

/// The key of a row of «Рух коштів»: the item (never an account, so the merge does not mix them).
pub(super) fn cash_flow_key(item: &Id) -> String {
    format!("{CASH_FLOW_KEY}{item}")
}

/// The key of a row of «Власний капітал»: the line and the column of form № 4.
pub(super) fn equity_key(line: EquityChangeLine, column: EquityColumn) -> String {
    format!("{EQUITY_KEY}{}/{}", line.line(), column.column())
}

const CASH_FLOW_KEY: &str = "cash_flow_item:";
const EQUITY_KEY: &str = "equity:";

/// The fields of a row of the opening balances of fixed assets (`Cap::AssetOpening`). The document
/// belongs to the assets module, a separate module, so its field names are that module's data,
/// spelled here the way the module reads them.
pub(super) mod asset_row {
    /// The table.
    pub const TABLE: &str = "assets";
    pub const ASSET: &str = "asset";
    pub const COMMISSIONED_ON: &str = "commissionedOn";
    pub const COST: &str = "cost";
    pub const ACCUMULATED: &str = "accumulated";
    pub const TAX_COST: &str = "taxCost";
    pub const TAX_ACCUMULATED: &str = "taxAccumulated";
    pub const PRIOR_WRITEDOWNS: &str = "priorWritedowns";
    pub const PRIOR_IMPAIRMENT: &str = "priorImpairment";
    pub const OUTPUT: &str = "output";
}

impl DocTable {
    /// The tables of «Введення залишків».
    const OPENING: &'static [DocTable] = &[
        DocTable::Accounts,
        DocTable::Stock,
        DocTable::Settlements,
        DocTable::Cash,
    ];

    /// The tables of «Обороти до початку обліку».
    pub(super) const PRE_START: &'static [DocTable] =
        &[DocTable::Turnovers, DocTable::CashFlows, DocTable::Equity];

    /// The name of the table in the body of the document.
    pub fn name(self) -> &'static str {
        fn of<T>(t: TableId<T, impl Sized>) -> &'static str {
            t.name()
        }
        let f = OpeningBalanceTables::F;
        match self {
            DocTable::Accounts => of(f.accounts),
            DocTable::Stock => of(f.stock),
            DocTable::Settlements => of(f.settlements),
            DocTable::Cash => of(f.cash),
            DocTable::Assets => asset_row::TABLE,
            DocTable::Turnovers => of(PreStartTurnoversTables::F.turnovers),
            DocTable::CashFlows => of(PreStartTurnoversTables::F.cash_flows),
            DocTable::Equity => of(PreStartTurnoversTables::F.equity),
        }
    }

    /// The tables of a migration's document type.
    fn of_type(app: &App, doc_type: &str) -> &'static [DocTable] {
        if app.document_has(doc_type, Cap::AssetOpening) {
            &[DocTable::Assets]
        } else if doc_type == PreStartTurnovers::CODE {
            DocTable::PRE_START
        } else {
            DocTable::OPENING
        }
    }
}

/// A row of a document with its key (our account, or the asset) and where it came from.
#[derive(Debug, Clone)]
pub struct DocRow {
    pub table: DocTable,
    pub key: String,
    pub row: Row,
    pub place: Place,
}

impl DocRow {
    pub fn new(table: DocTable, key: &str, row: Row, place: Place) -> Self {
        DocRow {
            table,
            key: key.to_string(),
            row,
            place,
        }
    }
}

/// Balances of a fixed asset on 10x–12x / 13x.
#[derive(Debug, Clone, Default)]
pub struct AssetBalance {
    pub cost: Amount,
    pub accumulated: Amount,
    pub cost_place: Option<Place>,
    pub acc_place: Option<Place>,
}

/// The rows of the documents of a migration.
#[derive(Debug, Default)]
pub struct Plan {
    pub opening: Vec<DocRow>,
    pub assets: HashMap<Id, AssetBalance>,
    pub opening_assets: Vec<DocRow>,
    /// The rows of «Обороти до початку обліку» (`run/turnovers.rs`,
    /// `run/pre_start.rs`): the turnovers, the cash flows, the changes of equity.
    pub pre_start: Vec<DocRow>,
}

/// A value of an assets module row as text (`""` if blank).
fn text(v: &Row, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn amount(v: &Row, k: &str) -> Amount {
    // saturate: a blank value in a draft row is zero (the form wrote the amounts)
    text(v, k).parse::<Amount>().unwrap_or(Amount::ZERO)
}

fn qty(v: &Row, k: &str) -> Qty {
    // saturate: a blank value in a draft row is zero (the form wrote the quantities)
    text(v, k).parse::<Qty>().unwrap_or(Qty::ZERO)
}

/// A draft value as the text used to compare rows (`""` if blank).
fn shown<T: ToString>(v: &Option<T>) -> String {
    // saturate: a blank draft value compares as blank
    v.as_ref().map(ToString::to_string).unwrap_or_default()
}

/// The default account of a settlement balance, as the posting of «Введення залишків» picks it: 361
/// / 362 and 681 for a customer, 631 / 632 and 371 for a supplier. `foreign` means a nonresident,
/// regardless of the currency (`engine::settlements::foreign_accounts`).
pub(super) fn settlement_account(side: OpeningSide, owed: Owed, foreign: bool) -> &'static str {
    match (side, owed, foreign) {
        (OpeningSide::Customer, Owed::Debt, false) => acc::DOMESTIC_CUSTOMERS.code(),
        (OpeningSide::Customer, Owed::Debt, true) => acc::FOREIGN_CUSTOMERS.code(),
        (OpeningSide::Customer, Owed::Advance, _) => acc::ADVANCES_RECEIVED.code(),
        (OpeningSide::Supplier, Owed::Debt, false) => acc::SUPPLIERS.code(),
        (OpeningSide::Supplier, Owed::Debt, true) => acc::FOREIGN_SUPPLIERS.code(),
        (OpeningSide::Supplier, Owed::Advance, _) => acc::ADVANCES_ISSUED.code(),
    }
}

/// What a settlement balance is: a debt in the settlements with the counterparty (on debit for a
/// customer, on credit for a supplier) or an advance (an overpayment) on the opposite side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Owed {
    Debt,
    Advance,
}

/// Whether the currency of a row is foreign (neither blank nor the hryvnia).
fn foreign(
    currency: Option<engine::typed::Ref<CurrencyCard>>,
    uah: Option<engine::typed::Ref<CurrencyCard>>,
) -> bool {
    currency.is_some() && currency != uah
}

/// Our account of a stored row (with the defaults that the posting of `opening_balance` applies).
fn account_of(ctx: &ReadCtx<'_>, table: DocTable, row: &Row, uah: Option<Id>) -> Result<String> {
    match table {
        DocTable::Accounts => {
            let r = AccountRow::read_draft(row).strict()?;
            Ok(shown(&r.account.map(|a| a.code().to_string())))
        }
        DocTable::Stock => {
            let r = StockLine::read_draft(row).strict()?;
            Ok(r.account.map_or_else(
                || acc::GOODS_IN_WAREHOUSE.code().to_string(),
                |a| a.code().to_string(),
            ))
        }
        DocTable::Cash => {
            // saturate(own_value): this migration built the row from the file in this call; its
            // foreign-currency amount is read as a number (`cur_number`), not through the typed
            // structure, which is read here without the database
            let r = CashLine::read_draft(row).value;
            if let Some(a) = r.account {
                return Ok(a.code().to_string());
            }
            let foreign = foreign(r.currency, uah.map(engine::typed::Ref::new));
            Ok(match (r.kind, foreign) {
                (Some(CashKind::Bank), false) => acc::BANK_UAH.code(),
                (Some(CashKind::Bank), true) => acc::BANK_FOREIGN.code(),
                (Some(CashKind::Cash) | None, false) => acc::CASH_UAH.code(),
                (Some(CashKind::Cash) | None, true) => acc::CASH_FOREIGN.code(),
            }
            .to_string())
        }
        DocTable::Settlements => {
            // saturate(own_value): this migration built the row from the file in this call; its
            // foreign-currency amount is read as a number (`cur_number`), not through the typed
            // structure, which is read here without the database
            let r = SettlementLine::read_draft(row).value;
            if let Some(a) = r.account {
                return Ok(a.code().to_string());
            }
            // By the counterparty, not the currency: a nonresident defaults to 362 / 632 also in
            // hryvnias, a domestic party to 361 / 631 also in a currency.
            let party = match r.counterparty {
                Some(cp) => engine::settlements::foreign_accounts(ctx, &cp.id())?,
                None => false,
            };
            let owed = if r.amount.is_some_and(|v| v.is_negative()) {
                Owed::Advance
            } else {
                Owed::Debt
            };
            Ok(match r.side {
                Some(side) => settlement_account(side, owed, party),
                // A row without its side: the account of an advance issued, as the posting.
                None => acc::ADVANCES_ISSUED.code(),
            }
            .to_string())
        }
        DocTable::Assets => Ok(text(row, asset_row::ASSET)),
        DocTable::Turnovers => {
            let r = TurnoverLine::read_draft(row).strict()?;
            Ok(shown(&r.account.map(|a| a.code().to_string())))
        }
        DocTable::CashFlows => {
            let r = CashFlowLine::read_draft(row).strict()?;
            // A row without its item has no key (its validation names the field).
            Ok(match r.cash_flow_item {
                Some(i) => cash_flow_key(&i.id()),
                None => String::new(),
            })
        }
        DocTable::Equity => {
            let r = EquityLine::read_draft(row).strict()?;
            Ok(match (r.line, r.column) {
                (Some(l), Some(c)) => equity_key(l, c),
                _ => String::new(),
            })
        }
    }
}

/// The comparable content of a row (a damaged number in a currency is the error of its field).
fn signature(table: DocTable, row: &Row, uah: Option<Id>) -> Result<String> {
    let currency =
        |c: Option<engine::typed::Ref<CurrencyCard>>| c.map(|c| c.id()).filter(|c| Some(*c) != uah);
    let parts: Vec<String> = match table {
        DocTable::Accounts => {
            let r = AccountRow::read_draft(row).strict()?;
            vec![
                shown(&r.sub1.map(|v| v.text())),
                shown(&r.sub2.map(|v| v.text())),
                shown(&r.sub3.map(|v| v.text())),
                // saturate: a blank value in the file means none
                r.dr.unwrap_or(Amount::ZERO).to_string(),
                // saturate: a blank value in the file means none
                r.cr.unwrap_or(Amount::ZERO).to_string(),
                // saturate: a blank value in the file means none
                r.qty.unwrap_or(Qty::ZERO).to_string(),
                shown(&currency(r.currency)),
                cur_number(row, AccountRow::F.cur_amount)?
                    // saturate: a blank value in the file means none
                    .unwrap_or(Amount::ZERO)
                    .to_string(),
            ]
        }
        DocTable::Stock => {
            let r = StockLine::read_draft(row).strict()?;
            vec![
                shown(&r.warehouse.map(|w| w.id())),
                shown(&r.item.map(|i| i.id())),
                // saturate: a blank value in the file means none
                r.qty.unwrap_or(Qty::ZERO).to_string(),
                // saturate: a blank value in the file means none
                r.amount.unwrap_or(Amount::ZERO).to_string(),
            ]
        }
        DocTable::Settlements => {
            // saturate(own_value): this migration built the row from the file in this call; its
            // foreign-currency amount is read as a number (`cur_number`), not through the typed
            // structure, which is read here without the database
            let r = SettlementLine::read_draft(row).value;
            vec![
                shown(&r.counterparty.map(|c| c.id())),
                shown(&r.contract.map(|c| c.id())),
                shown(&r.side.map(|s| s.code())),
                // saturate: a blank value in the file means none
                r.amount.unwrap_or(Amount::ZERO).to_string(),
                // saturate: a blank value in the file means none
                r.vat_amount.unwrap_or(Amount::ZERO).to_string(),
                shown(&currency(r.currency)),
                cur_number(row, SettlementLine::F.cur_amount)?
                    // saturate: a blank value in the file means none
                    .unwrap_or(Amount::ZERO)
                    .abs()
                    .to_string(),
            ]
        }
        DocTable::Cash => {
            // saturate(own_value): this migration built the row from the file in this call; its
            // foreign-currency amount is read as a number (`cur_number`), not through the typed
            // structure, which is read here without the database
            let r = CashLine::read_draft(row).value;
            vec![
                shown(&r.kind.map(|k| k.code())),
                shown(&r.bank_account.map(|b| b.id())),
                shown(&r.cash_desk.map(|c| c.id())),
                // saturate: a blank value in the file means none
                r.amount.unwrap_or(Amount::ZERO).to_string(),
                shown(&currency(r.currency)),
                cur_number(row, CashLine::F.cur_amount)?
                    // saturate: a blank value in the file means none
                    .unwrap_or(Amount::ZERO)
                    .to_string(),
            ]
        }
        DocTable::Assets => vec![
            text(row, asset_row::ASSET),
            text(row, asset_row::COMMISSIONED_ON),
            amount(row, asset_row::COST).to_string(),
            amount(row, asset_row::ACCUMULATED).to_string(),
            amount(row, asset_row::TAX_COST).to_string(),
            amount(row, asset_row::TAX_ACCUMULATED).to_string(),
            amount(row, asset_row::PRIOR_WRITEDOWNS).to_string(),
            amount(row, asset_row::PRIOR_IMPAIRMENT).to_string(),
            qty(row, asset_row::OUTPUT).to_string(),
        ],
        DocTable::Turnovers => {
            let r = TurnoverLine::read_draft(row).strict()?;
            vec![
                shown(&r.sub1.map(|v| v.text())),
                shown(&r.sub2.map(|v| v.text())),
                shown(&r.sub3.map(|v| v.text())),
                shown(&r.dr),
                shown(&r.cr),
            ]
        }
        DocTable::CashFlows => {
            let r = CashFlowLine::read_draft(row).strict()?;
            vec![shown(&r.inflow), shown(&r.outflow)]
        }
        DocTable::Equity => {
            let r = EquityLine::read_draft(row).strict()?;
            vec![shown(&r.amount)]
        }
    };
    Ok(format!("{}|{}", table.name(), parts.join("|")))
}

/// What a row adds to the balance of one of our accounts: Dt, Ct, the quantity and the amount in a
/// foreign currency (signed by its side).
#[derive(Debug, Clone)]
pub(super) struct Contribution {
    pub account: String,
    pub dr: Amount,
    pub cr: Amount,
    pub qty: Option<Qty>,
    pub cur: Option<CurAmount>,
}

impl Contribution {
    fn of(account: String, dr: Amount, cr: Amount) -> Self {
        Contribution {
            account,
            dr,
            cr,
            qty: None,
            cur: None,
        }
    }
}

/// The number in a row's currency amount (`None` if blank). Rows are read without the database
/// (their currency comes from the run's cache, [`cur_of`]), so the number is read separately from
/// the typed row, whose currency amount needs the currency of its reference. A damaged number is an
/// error of the field.
fn cur_number(
    row: &Row,
    field: engine::typed::FieldId<CurAmount, impl Sized>,
) -> Result<Option<Amount>> {
    row.read_number(field)
}

/// The currency amount of a row. It means something only together with its currency: there is none
/// if the currency is blank or the hryvnia.
fn cur_of(
    run: &Run<'_>,
    currency: Option<engine::typed::Ref<CurrencyCard>>,
    number: Option<Amount>,
) -> Option<CurAmount> {
    let card = currency.map(|c| c.id())?;
    let code = run
        .get(CurrencyCard::CODE, &card)
        // saturate: a currency card whose code is not a currency counts as none: the row is in
        // hryvnias
        .and_then(|c| kernel::Currency::parse(&c.code).ok())
        .filter(|c| c.is_foreign())?;
    number.map(|a| CurAmount::new(a, code))
}

/// The currency amount with the sign of its side: positive for Dt, negative for Ct.
fn on_side(cur: Option<CurAmount>, debit: bool) -> Option<CurAmount> {
    cur.map(|c| {
        let c = c.abs();
        if debit {
            c
        } else {
            CurAmount::new(-c.amount(), c.currency())
        }
    })
}

/// Contribution of a row to the balances of our accounts.
pub(super) fn contribution(
    run: &Run<'_>,
    table: DocTable,
    key: &str,
    row: &Row,
) -> Result<Vec<Contribution>> {
    let key = key.to_string();
    Ok(match table {
        DocTable::Accounts => {
            let r = AccountRow::read_draft(row).strict()?;
            // saturate: a blank value in the file means none
            let dr = r.dr.unwrap_or(Amount::ZERO);
            // saturate: a blank value in the file means none
            let cr = r.cr.unwrap_or(Amount::ZERO);
            vec![Contribution {
                qty: r
                    .qty
                    .or_else(|| (!row.blank_at(AccountRow::F.qty)).then_some(Qty::ZERO)),
                cur: on_side(
                    cur_of(run, r.currency, cur_number(row, AccountRow::F.cur_amount)?),
                    cr.is_zero(),
                ),
                ..Contribution::of(key, dr, cr)
            }]
        }
        DocTable::Stock => {
            let r = StockLine::read_draft(row).strict()?;
            vec![Contribution {
                // saturate: a blank value in the file means none
                qty: Some(r.qty.unwrap_or(Qty::ZERO)),
                // saturate: a blank value in the file means none
                ..Contribution::of(key, r.amount.unwrap_or(Amount::ZERO), Amount::ZERO)
            }]
        }
        DocTable::Cash => {
            // saturate(own_value): this migration built the row from the file in this call; its
            // foreign-currency amount is read as a number (`cur_number`), not through the typed
            // structure, which is read here without the database
            let r = CashLine::read_draft(row).value;
            vec![Contribution {
                cur: cur_of(run, r.currency, cur_number(row, CashLine::F.cur_amount)?),
                // saturate: a blank value in the file means none
                ..Contribution::of(key, r.amount.unwrap_or(Amount::ZERO), Amount::ZERO)
            }]
        }
        DocTable::Settlements => {
            // saturate(own_value): this migration built the row from the file in this call; its
            // foreign-currency amount is read as a number (`cur_number`), not through the typed
            // structure, which is read here without the database
            let r = SettlementLine::read_draft(row).value;
            // saturate: a blank value in the file means none
            let a = r.amount.unwrap_or(Amount::ZERO);
            let customer = r.side == Some(OpeningSide::Customer);
            let debit = customer != a.is_negative();
            let cur = on_side(
                cur_of(
                    run,
                    r.currency,
                    cur_number(row, SettlementLine::F.cur_amount)?,
                ),
                debit,
            );
            let (dr, cr) = if debit {
                (a.abs(), Amount::ZERO)
            } else {
                (Amount::ZERO, a.abs())
            };
            vec![Contribution {
                cur,
                ..Contribution::of(key, dr, cr)
            }]
        }
        DocTable::Assets => {
            // An asset: Dt 10x (cost), Ct 13x (depreciation).
            let f = FixedAssetData::F;
            let card = Id::parse(&key)
                // saturate(own_value): the keys this migration run built itself: the id of a card
                // it created or the key of a pre-start balance, which names no card
                .ok()
                .and_then(|i| run.get(FixedAsset::CODE, &i));
            // A blank account on the card means none; a damaged one is an error that names the
            // field.
            let acc = match card.map(|c| c.data.read(f.account)).transpose()?.flatten() {
                Some(a) => a.code().to_string(),
                None => String::new(),
            };
            // The card's depreciation account is a field that the assets module adds.
            let dep = match card {
                Some(c) => c.data.text_of(DEPRECIATION_ACCOUNT, "Рахунок зносу")?,
                None => acc::FIXED_ASSET_DEPRECIATION.code().into(),
            };
            let mut out = vec![Contribution::of(
                acc,
                amount(row, asset_row::COST),
                Amount::ZERO,
            )];
            let accumulated = amount(row, asset_row::ACCUMULATED);
            if !accumulated.is_zero() {
                out.push(Contribution::of(dep, Amount::ZERO, accumulated));
            }
            out
        }
        // Data from before the start is not balances, so no account gets a balance.
        DocTable::Turnovers | DocTable::CashFlows | DocTable::Equity => Vec::new(),
    })
}

/// «Рахунок зносу» of a card of a fixed asset: a field of the assets module.
const DEPRECIATION_ACCOUNT: &str = "depreciationAccount";

/// The rows of a stored document merged with the new ones.
pub(super) struct Merge {
    pub(super) rows: Vec<DocRow>,
    pub(super) accounts: DocAccounts,
    pub(super) changed: bool,
    pub(super) blocked: bool,
}

impl Run<'_> {
    /// The card of the hryvnia.
    fn uah(&mut self, ctx: &ReadCtx<'_>) -> Result<Option<Id>> {
        Ok(self
            .find(ctx, CurrencyCard::CODE, |c| {
                c.code == CurrencyCard::UAH.code()
            })?
            .first()
            .copied())
    }

    /// Merges the new rows into the rows of the stored document by keys.
    fn merge(
        &mut self,
        ctx: &ReadCtx<'_>,
        existing: Option<&Document>,
        new: Vec<DocRow>,
        tables: &[DocTable],
        date: NaiveDate,
    ) -> Result<Merge> {
        let uah = self.uah(ctx)?;
        let mut old: Vec<DocRow> = Vec::new();
        if let Some(doc) = existing {
            for t in tables {
                for r in doc.rows(t.name()) {
                    let key = account_of(ctx, *t, r, uah)?;
                    old.push(DocRow::new(*t, &key, r.clone(), Place::default()));
                }
            }
        }
        let keys = |rows: &[DocRow]| {
            let mut ks: Vec<String> = Vec::new();
            for r in rows {
                if !ks.contains(&r.key) {
                    ks.push(r.key.clone());
                }
            }
            ks
        };
        let sigs = |rows: &[DocRow], k: &str| -> Result<Vec<String>> {
            let mut s: Vec<String> = rows
                .iter()
                .filter(|r| r.key == k)
                .map(|r| signature(r.table, &r.row, uah))
                .collect::<Result<_>>()?;
            s.sort();
            Ok(s)
        };
        let mut out = Merge {
            rows: Vec::new(),
            accounts: DocAccounts::default(),
            changed: false,
            blocked: false,
        };
        let new_keys = keys(&new);
        // saturate: a new document has no number yet
        let number = existing.map(|d| d.number.clone()).unwrap_or_default();
        let label = |run: &Run<'_>, k: &str| -> String {
            if k.starts_with(CASH_FLOW_KEY) || k.starts_with(EQUITY_KEY) {
                return pre_start_label(run, k);
            }
            match Id::parse(k)
                // saturate(own_value): the keys this migration run built itself: the id of a card
                // it created or the key of a pre-start balance, which names no card
                .ok()
                .and_then(|i| run.get(FixedAsset::CODE, &i))
            {
                Some(a) => a.name.clone(),
                None => k.to_string(),
            }
        };
        for k in keys(&old) {
            if !new_keys.contains(&k) {
                out.accounts.kept.push(label(self, &k));
                out.rows.extend(old.iter().filter(|r| r.key == k).cloned());
                continue;
            }
            if sigs(&old, &k)? == sigs(&new, &k)? {
                out.accounts.kept.push(label(self, &k));
                out.rows.extend(old.iter().filter(|r| r.key == k).cloned());
                continue;
            }
            if self.req.options.replace_balances {
                out.accounts.replaced.push(label(self, &k));
                out.rows.extend(new.iter().filter(|r| r.key == k).cloned());
                out.changed = true;
            } else {
                let first = new
                    .iter()
                    .find(|r| r.key == k)
                    .map(|r| r.place.clone())
                    // saturate: a new document has no number yet
                    .unwrap_or_default();
                let what = match Id::parse(&k)
                    // saturate(own_value): the keys this migration run built itself: the id of a
                    // card it created or the key of a pre-start balance, which names no card
                    .ok()
                    .and_then(|i| self.get(FixedAsset::CODE, &i))
                {
                    Some(a) => format!("необоротного активу «{}»", a.name),
                    None => format!("рахунку {k}"),
                };
                let message = if tables == DocTable::PRE_START {
                    format!(
                        "{} з 1 січня до {} уже перенесено ({number}) і відрізняються від файлу; щоб замінити їх, увімкніть «Замінити залишки»",
                        pre_start_label(self, &k),
                        kernel::format_date_ua(date)
                    )
                } else {
                    format!(
                        "Залишки {what} на {} уже перенесено ({number}) і вони відрізняються від файлу; щоб замінити їх, увімкніть «Замінити залишки»",
                        kernel::format_date_ua(date)
                    )
                };
                let mut e = first.issue("balances_changed", message);
                e.account = Some(k.clone());
                self.report.error(e);
                out.blocked = true;
                out.rows.extend(old.iter().filter(|r| r.key == k).cloned());
            }
        }
        let old_keys = keys(&old);
        for k in new_keys {
            if !old_keys.contains(&k) {
                out.accounts.added.push(label(self, &k));
                out.rows.extend(new.iter().filter(|r| r.key == k).cloned());
                out.changed = true;
            }
        }
        Ok(out)
    }

    /// The stored document of a migration of this type on the date.
    fn stored(
        &mut self,
        ctx: &ReadCtx<'_>,
        doc_type: &str,
        date: NaiveDate,
    ) -> Result<Option<(Document, i64)>> {
        for d in batches::documents_on(ctx, &self.org_id, date)? {
            if d.doc_type != doc_type {
                continue;
            }
            if let Some(doc) = ctx.document_opt(&d.id)?
                && !doc.deletion_mark
                && doc.date == date
                && doc.org == self.org_id
            {
                return Ok(Some((doc, d.version)));
            }
        }
        Ok(None)
    }

    pub(super) fn write_documents(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        mut plan: Plan,
        date: NaiveDate,
    ) -> Result<()> {
        self.class_7_9(&plan.opening, date);
        self.items(&ctx.read(), FixedAsset::CODE)?;
        let files: Vec<String> = self.req.files.iter().map(|f| f.name.clone()).collect();
        let comment = format!("Перенесення з BAS / 1С: {}", files.join(", "));
        let lock = ctx.lock_date(&self.org_id)?;
        let mut totals: BTreeMap<String, AccountTotal> = BTreeMap::new();
        // The currency amounts of each account, per currency, as (Dt, Ct, currency amount). Amounts
        // in different currencies are never added together (НП(С)БО 21 п. 4, 7; Закон № 996-XIV
        // ст. 9 ч. 2).
        let mut by_currency: BTreeMap<(String, kernel::Currency), (Amount, Amount, CurAmount)> =
            BTreeMap::new();
        // The currencies of the rows are read by code (`contribution`).
        self.items(&ctx.read(), CurrencyCard::CODE)?;
        let mut ours = Vec::new();
        let opening_assets = std::mem::take(&mut plan.opening_assets);
        let mut specs: Vec<(String, &[DocTable], Vec<DocRow>)> = vec![
            (
                OpeningBalance::CODE.to_string(),
                DocTable::OPENING,
                std::mem::take(&mut plan.opening),
            ),
            // The turnovers of classes 7–9 from 1 January go to «Обороти до початку обліку», dated
            // like the balances, on the day before the start.
            (
                PreStartTurnovers::CODE.to_string(),
                DocTable::PRE_START,
                std::mem::take(&mut plan.pre_start),
            ),
        ];
        // The opening balances of fixed assets: the document of the assets module
        // (`Cap::AssetOpening`), when the application has one.
        match asset_opening_type(ctx.app()) {
            Some(t) => specs.push((t, &[DocTable::Assets], opening_assets)),
            None if !opening_assets.is_empty() => self.report.error(Issue {
                code: "assets_module".into(),
                message: "Залишки необоротних активів не перенесено: модуль «Необоротні активи» не підключено".into(),
                ..Default::default()
            }),
            None => {}
        }
        let mut merged: Vec<(String, Merge)> = Vec::new();
        let mut stored_docs = Vec::new();
        for (doc_type, tables, rows) in specs {
            let stored = self.stored(&ctx.read(), &doc_type, date)?;
            if rows.is_empty() && stored.is_none() {
                continue;
            }
            let existing = stored.as_ref().map(|(d, _)| d);
            let merge = self.merge(&ctx.read(), existing, rows, tables, date)?;
            merged.push((doc_type, merge));
            stored_docs.push(stored);
        }
        // For a ФОП, the difference between the balances of both documents is the entrepreneur's
        // own funds (run/fop.rs).
        if self.org_fop() {
            self.fop_own_funds(&mut merged)?;
        }
        for ((doc_type, merge), stored) in merged.into_iter().zip(stored_docs) {
            let doc_type = doc_type.as_str();
            if merge.rows.is_empty() && stored.is_none() {
                continue;
            }
            let existing = stored.as_ref().map(|(d, _)| d);
            if let Some(d) = existing {
                ours.push(d.id);
            }
            for r in &merge.rows {
                for c in contribution(self, r.table, &r.key, &r.row)? {
                    if c.account.is_empty()
                        || self.chart.get(&c.account).is_some_and(|a| a.off_balance)
                    {
                        continue;
                    }
                    let t = totals.entry(c.account.clone()).or_insert(AccountTotal {
                        account: c.account,
                        dr: Amount::ZERO,
                        cr: Amount::ZERO,
                        qty: None,
                        currencies: Vec::new(),
                    });
                    t.dr += c.dr;
                    t.cr += c.cr;
                    if let Some(q) = c.qty {
                        // saturate: a blank quantity is none
                        t.qty = Some(t.qty.unwrap_or(Qty::ZERO) + q);
                    }
                    if let Some(cur) = c.cur {
                        let s = by_currency
                            .entry((t.account.clone(), cur.currency()))
                            .or_insert((
                                Amount::ZERO,
                                Amount::ZERO,
                                CurAmount::zero(cur.currency()),
                            ));
                        s.0 += c.dr;
                        s.1 += c.cr;
                        s.2 = s.2.checked_add(cur)?;
                    }
                }
            }
            let action = match (existing, merge.changed) {
                (None, _) => "create",
                (Some(_), true) => "update",
                (Some(_), false) => "unchanged",
            };
            let mut report = DocReport {
                doc_type: doc_type.to_string(),
                action: action.to_string(),
                id: existing.map(|d| d.id),
                number: existing.map(|d| d.number.clone()),
                accounts: merge.accounts,
            };
            if let Some((d, recorded)) = &stored
                && action == "update"
                && d.version > *recorded
            {
                self.report.notice(Noticed::of(N::DocumentEdited, Issue {
                    message: format!(
                        "Документ {} змінено вручну після перенесення — заміна рахунків запише нову версію поверх цих змін",
                        d.number
                    ),
                    ..Default::default()
                }));
            }
            if action != "unchanged" && !merge.blocked {
                if let Some(l) = lock
                    && date <= l
                {
                    self.report.error(Issue {
                        code: "period_locked".into(),
                        message: format!(
                            "Дата залишків {} у закритому періоді (дата заборони змін {}) — зніміть заборону в «Закритті»",
                            kernel::format_date_ua(date),
                            kernel::format_date_ua(l)
                        ),
                        ..Default::default()
                    });
                    if self.report.period_lock.is_none() {
                        self.report.period_lock = Some(Error::PeriodLocked {
                            date,
                            lock_date: l,
                            by: None,
                            hint: None,
                        });
                    }
                } else {
                    match self.save_document(
                        ctx,
                        doc_type,
                        existing,
                        &merge.rows,
                        date,
                        &comment,
                    )? {
                        Ok(saved) => {
                            ours.push(saved.id);
                            report.id = self.shown_doc(existing.is_none(), saved.id);
                            report.number = (!self.req.preview || existing.is_some())
                                .then(|| saved.number.clone());
                            self.documents.push(BatchDocument {
                                doc_type: doc_type.to_string(),
                                id: saved.id,
                                number: saved.number.clone(),
                                version: saved.version,
                            });
                        }
                        Err(issues) => {
                            for i in issues {
                                self.report.error(i);
                            }
                        }
                    }
                }
            } else if let Some((d, _)) = &stored {
                self.documents.push(BatchDocument {
                    doc_type: doc_type.to_string(),
                    id: d.id,
                    number: d.number.clone(),
                    version: d.version,
                });
            }
            self.report.balances.documents.push(report);
        }
        let b = &mut self.report.balances;
        b.dr = totals.values().map(|t| t.dr).sum();
        b.cr = totals.values().map(|t| t.cr).sum();
        b.difference = b.dr - b.cr;
        for ((account, currency), (dr, cr, cur_amount)) in by_currency {
            if let Some(t) = totals.get_mut(&account) {
                t.currencies.push(CurrencyTotal {
                    currency: currency.to_string(),
                    dr,
                    cr,
                    cur_amount,
                });
            }
        }
        b.accounts = totals.into_values().collect();
        if !self.report.balances.documents.is_empty() {
            self.controls(&ctx.read(), date, &ours)?;
        }
        Ok(())
    }

    fn shown_doc(&self, created: bool, id: Id) -> Option<Id> {
        (!(self.req.preview && created)).then_some(id)
    }

    /// Writes and posts the document in a savepoint; errors of the engine and of the module
    /// become errors of the rows they came from.
    fn save_document(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        doc_type: &str,
        existing: Option<&Document>,
        rows: &[DocRow],
        date: NaiveDate,
        comment: &str,
    ) -> Result<std::result::Result<Document, Vec<Issue>>> {
        let mut doc = match existing {
            Some(d) => d.clone(),
            None => {
                let mut d = Document::new(doc_type, self.org_id, date);
                d.comment = comment.to_string();
                d
            }
        };
        let tables = DocTable::of_type(ctx.app(), doc_type);
        let mut origin: HashMap<String, Place> = HashMap::new();
        for t in tables {
            let mut list = Vec::new();
            for (i, r) in rows.iter().filter(|r| r.table == *t).enumerate() {
                list.push(r.row.clone());
                if !r.place.file.is_empty() {
                    origin.insert(format!("{}[{i}]", t.name()), r.place.clone());
                }
            }
            doc.tables.insert(t.name().to_string(), list);
        }
        // A lost transaction ends the migration (the outer `?`); a rejection of the document itself
        // becomes an issue of that document.
        let result = ctx.try_savepoint(|c| c.save_document(doc, true))?;
        Ok(match result {
            Ok(d) => Ok(d),
            Err(Error::Validation { messages }) => Err(messages
                .into_iter()
                .map(|m| {
                    // saturate: a field without its table is blank
                    let table_row = m.field.split('.').next().unwrap_or("").to_string();
                    match origin.get(&table_row) {
                        Some(p) => p.at("document_error", &m.message),
                        None => Issue {
                            code: "document_error".into(),
                            message: m.message,
                            ..Default::default()
                        },
                    }
                })
                .collect()),
            Err(e) => {
                if let Error::PeriodLocked { .. } = &e
                    && self.report.period_lock.is_none()
                {
                    self.report.period_lock = Some(e.clone());
                }
                Err(vec![Issue {
                    code: if matches!(e, Error::PeriodLocked { .. }) {
                        "period_locked".into()
                    } else {
                        "document_error".into()
                    },
                    message: e.to_string(),
                    ..Default::default()
                }])
            }
        })
    }
}

/// The document type of the opening balances of fixed assets (`Cap::AssetOpening`), none
/// without the assets module.
pub(crate) fn asset_opening_type(app: &App) -> Option<String> {
    app.documents_with(Cap::AssetOpening).into_iter().next()
}

/// The posted documents of the opening balances: of the accounts (`opening_balance` of the
/// core) and of fixed assets.
pub(crate) fn opening_types(app: &App) -> Vec<String> {
    let mut types = vec![OpeningBalance::CODE.to_string()];
    types.extend(asset_opening_type(app));
    types
}

/// What a key of a row of «Обороти до початку обліку» names, for the accountant: «Обороти рахунку
/// 702», «Рух коштів за статтею «…»», «Зміни капіталу в рядку 4200, графі 7».
fn pre_start_label(run: &Run<'_>, key: &str) -> String {
    if let Some(id) = key.strip_prefix(CASH_FLOW_KEY) {
        let Ok(item) = Id::parse(id) else {
            return format!("Рух коштів за статтею {id}");
        };
        return match run.get(engine::kinds::CashFlowItem::CODE, &item) {
            Some(c) => format!("Рух коштів за статтею «{}»", c.name),
            None => format!("Рух коштів за статтею {id}"),
        };
    }
    if let Some(rest) = key.strip_prefix(EQUITY_KEY) {
        return match rest.split_once('/') {
            Some((line, column)) => format!("Зміни капіталу в рядку {line}, графі {column}"),
            None => format!("Зміни капіталу {rest}"),
        };
    }
    format!("Обороти рахунку {key}")
}
