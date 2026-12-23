//! Calculator `trade.return_diff`: the price difference on returns to suppliers.
//!
//! A supplier return writes goods off at cost through costing requests Dt 631 / 632 Ct 281 (the
//! amount is known only after the `inventory.costing` calculator of `mod-inventory` has valued
//! them), while the debt to the supplier decreases by the return price. This calculator watches
//! `stock`, and for every supplier return whose write-off was (re)valued it books the difference
//! **by row** ([`crate::domain::return_diff`]: НП(С)БО 1 розд. IV п. 3 абз. 2 forbids netting
//! income and expense): Dt 631 / 632 Ct 719 for the rows above cost, Dt 949 Ct 631 / 632 for the
//! rows below cost. For a currency contract the return price of a row is taken at the rate of the
//! receipt (the request carries it as `net`), and the entry on 632 has the currency amount 0: the
//! document itself books the exchange part of the debt reduction (714 / 945).
//!
//! Nothing is booked while the write-off has not been valued (no derived `stock` movements, e.g.
//! without `mod-inventory`).

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::typed::TypedRow;
use kernel::{CurAmount, Currency};

use crate::documents::supplier_return::SupplierReturnHeader;

use crate::documents::supplier_return::RETURN_ATTR;
use crate::domain::return_diff::return_differences;
use crate::model::accounts::TradeAccounts;
use crate::setup::seed::{RETURN_GAIN_ITEM, RETURN_LOSS_ITEM};

/// Source code of the calculator's entries.
pub const CODE: &str = "trade.return_diff";

/// See the module documentation.
pub struct ReturnPriceDifference;

/// Data a supplier-return costing request carries for the calculator.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReturnLine {
    net: Amount,
    /// The contract currency (a currency contract).
    currency: Option<String>,
}

/// The return line of a costing request of a supplier return (`None` for a request of another
/// document). The posting of the return writes the attribute, so an amount that does not read is an
/// error, not «no return» (otherwise the price difference would silently not be booked). So is a
/// currency line without its currency: the posting writes the currency of every currency line, so
/// such a line is a defect.
fn return_line(req: &CostingRequest) -> Result<Option<ReturnLine>> {
    let Some(obj) = req
        .attrs
        .as_ref()
        .and_then(|a| a.get(RETURN_ATTR))
        .and_then(Value::as_object)
    else {
        return Ok(None);
    };
    // The attribute carries the currency of the contract and the flag of a document in it: the
    // errors name them by the labels of those fields.
    let prices = crate::documents::model::PricesFields::F;
    let currency = obj
        .opt_text_of("currency", prices.currency_code.label())?
        .filter(|c| !c.is_empty());
    if obj.flag_of("foreign", prices.foreign_currency.label())? && currency.is_none() {
        return Err(Error::internal(
            "повернення постачальнику: валютний рядок запиту собівартості без валюти",
        ));
    }
    Ok(Some(ReturnLine {
        net: obj.get_amount("net")?,
        currency,
    }))
}

impl Calculator for ReturnPriceDifference {
    fn code(&self) -> &str {
        CODE
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> engine::Reads {
        engine::Reads {
            info: &["accounting_policy"],
            cards: &[],
            posted_cards: &["counterparty", "expense_item", "income_item"],
            tables: &[],
            document_tables: &[],
        }
    }
    fn label(&self) -> Option<&str> {
        Some("Різниця ціни повернення")
    }

    fn watches(&self) -> &[&str] {
        &["stock"]
    }

    // No `after`: the calculator reads the write-off valued by `inventory.costing` (derived `stock`
    // movements), and those movements re-trigger it, so it converges in the next round. It is
    // registered before `inventory.costing` (module order: trade, then inventory) and so runs before it in
    // every round.

    /// The difference entries: Dt 631 Ct 719 / Dt 949 Ct 631 (632 for a nonresident,
    /// and for a currency contract); the policy `trade_accounts` may name other accounts.
    fn writes(&self) -> Writes {
        Writes {
            accounts: const {
                &[
                    engine::acc::SUPPLIERS.code(),
                    engine::acc::FOREIGN_SUPPLIERS.code(),
                    engine::acc::OTHER_OPERATING_INCOME_ITEMS.code(),
                    engine::acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
                ]
            },
            ..Writes::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        let mut recorders: BTreeSet<Id> = BTreeSet::new();
        let mut seen: BTreeSet<(Id, Id)> = BTreeSet::new();
        for key in keys.iter().filter(|k| k.register == "stock") {
            let (Some(wh), Some(item)) = (key.dim(0), key.dim(1)) else {
                continue;
            };
            let (Ok(wh), Ok(item)) = (Id::parse(wh), Id::parse(item)) else {
                continue;
            };
            if !seen.insert((wh, item)) {
                continue;
            }
            for r in tx.costing_requests(
                org,
                Some(&engine::document::Loc::one(wh)),
                Some(engine::typed::AnyItemRef(item)),
                Some(MomentBound::Before(from)),
            )? {
                if return_line(&r.request)?.is_some() {
                    recorders.insert(r.recorder_id);
                }
            }
        }
        for id in recorders {
            rebuild(tx, &id)?;
        }
        Ok(())
    }
}

/// Rebuilds the difference entries of one supplier return.
fn rebuild(tx: &mut DerivedTx<'_, '_>, id: &Id) -> Result<()> {
    tx.delete_gl_entries(id, None)?;
    let Some(doc) = tx.document_opt(id)? else {
        return Ok(());
    };
    let mut lines: Vec<(i64, ReturnLine)> = Vec::new();
    for r in tx.recorder_costing_requests(id)? {
        if let Some(l) = return_line(&r.request)? {
            lines.push((r.request.line_no, l));
        }
    }
    if lines.is_empty() {
        return Ok(());
    }
    let mut cost_by_line: BTreeMap<i64, Amount> = BTreeMap::new();
    for m in tx.recorder_movements(id)? {
        if m.register == "stock" && m.sign < 0 && m.source != "primary" && m.source != CODE {
            *cost_by_line.entry(m.line_no).or_insert(Amount::ZERO) += m
                .row
                .amount(engine::stock::register::StockRecord::F.amount.name())?;
        }
    }
    // (net, cost) of every valued row
    let valued: Vec<(Amount, Amount)> = lines
        .iter()
        .filter_map(|(line, l)| cost_by_line.get(line).map(|c| (l.net, *c)))
        .collect();
    if valued.is_empty() {
        return Ok(());
    }
    // The currency of the debt on 632 for a currency contract (the difference carries no amount in
    // it: the price difference is in hryvnias).
    let currency = lines
        .iter()
        .find_map(|(_, l)| l.currency.as_deref())
        .map(|c| Currency::parse(c.trim()).map_err(|e| Error::validation(e.to_string())))
        .transpose()?;
    let acc = TradeAccounts::for_org(tx, &doc.org, doc.date)?;
    let chart = tx.chart()?;
    let f = SupplierReturnHeader::F;
    let cp = doc.header.read_req(f.counterparty)?.id();
    let contract = doc.header.read_req(f.contract)?.id();
    let gain = tx.require_catalog_by_code("income_item", RETURN_GAIN_ITEM)?;
    let loss = tx.require_catalog_by_code("expense_item", RETURN_LOSS_ITEM)?;
    // The payable of the party (632 for a nonresident also under a hryvnia contract).
    let party = engine::settlements::foreign_accounts(tx, &cp)?;
    let payable = engine::typed::Account::parse(acc.supplier_account(party), &chart)?;
    let content = format!(
        "Різниця між ціною повернення та собівартістю, {}",
        doc.number
    );
    let mut entries = Vec::new();
    let d = return_differences(valued);
    if d.gain.is_positive() {
        let mut e = GlEntry::between(payable.clone(), acc.other_income.clone(), d.gain)
            .dr_subs([cp, contract])
            .cr_subs([gain.id]);
        if let Some(c) = currency {
            e = e.dr_cur(CurAmount::zero(c));
        }
        entries.push(e);
    }
    if d.loss.is_positive() {
        let mut e = GlEntry::between(acc.other_expense.clone(), payable.clone(), d.loss)
            .dr_subs([loss.id])
            .cr_subs([cp, contract]);
        if let Some(c) = currency {
            e = e.cr_cur(CurAmount::zero(c));
        }
        entries.push(e);
    }
    let recorder = Recorder::of(&doc);
    for (line, entry) in (1i64..).zip(entries) {
        tx.insert_gl_entry(
            &recorder,
            &entry.content(content.clone()).line(line),
            &chart,
        )?;
    }
    Ok(())
}
