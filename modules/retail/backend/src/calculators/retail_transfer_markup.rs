//! The calculator `retail.transfer_markup`: the trade markup of goods transferred into a store at
//! sale prices.
//!
//! A transfer into a store posts a costing request Dt 282 Ct 281 marked `retailTransferIn` with the
//! sale value of the row. The `inventory.costing` calculator of mod-inventory values the request.
//! This calculator is declared to run after `inventory.costing` ([`Calculator::after`]:
//! mod-inventory is registered earlier, so in the same round this calculator sees the entries of
//! `inventory.costing`). It reads the cost of the request and writes, under the transfer and with
//! the line of the request:
//!
//! * Dt 282 [item, store] Ct 285 [store, item?] = sale − cost;
//! * when the cost exceeds the sale value: Dt 946 [inventory_writedown] Ct 282 = cost − sale
//!   (П(С)БО 9 «Запаси», п. 25, 28: goods are not carried above the net realisable value).
//!
//! So 282 of the item is always the sale value, and a back-dated change of the cost on the
//! wholesale warehouse rewrites the markup automatically.
//!
//! A transfer beyond the stock of the wholesale warehouse is valued provisionally; the receipt that
//! covers the shortage corrects the cost at its own date (НП(С)БО 6 п. 6–8). The markup follows by
//! the same dates: the row of the transfer keeps the markup of its provisional cost, each
//! correction gets a row of its own (Dt 282 Ct 285 or Dt 946 Ct 282 by the difference, a red
//! storno for a decrease), so 282 is the sale value on any date.
//!
//! The source differs from the closing step `retail.markup` on purpose: the step's average
//! percentage must exclude the step's own entries but keep the markup of the receipts.

use std::collections::BTreeMap;

use engine::acc;
use engine::kinds::{ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::{Kind, Ref};

use crate::documents::common::{s282, s285};
use crate::documents::retail_transfer_in::{TRANSFER_ATTR, TransferAttrs};
use crate::model::catalogs::Store;
use crate::model::items::WRITEDOWN_ITEM;
use crate::model::policy::RetailPolicy;

engine::calculator_kind!(
    /// `retail.transfer_markup`: the markup of the goods transferred into a store.
    pub RetailTransferMarkup = "retail.transfer_markup"
);

/// Code (and `source`) of the calculator.
pub const TRANSFER_MARKUP: &str =
    <RetailTransferMarkup as engine::platform::ledger::calc::CalculatorKind>::CODE;

/// The correction of the cost by a receipt that covers the shortage of the transfer changes the
/// markup at the date of the receipt. Formerly the markup of the transfer itself was rewritten.
pub const MARKUP_BY_COVER_DATE: engine::rule_start::ChangedRule = engine::rule_start::ChangedRule {
    code: "retail.markup_by_cover_date",
};

/// See the module documentation.
pub struct TransferMarkup;

impl Calculator for TransferMarkup {
    fn code(&self) -> &str {
        TRANSFER_MARKUP
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> engine::Reads {
        engine::Reads {
            info: &["accounting_policy", engine::rule_start::RULE_START],
            cards: &[],
            posted_cards: &["expense_item", "retail.store"],
            tables: &[],
            document_tables: &[],
        }
    }
    fn label(&self) -> Option<&str> {
        Some("Торгова націнка")
    }

    fn watches(&self) -> &[&str] {
        &[engine::stock::STOCK]
    }

    /// It reads the entries `inventory.costing` has just written for the transfer in the same round.
    fn after(&self) -> &[&'static str] {
        &[engine::stock::COSTING]
    }

    /// Dt 282 Ct 285 (the markup) or Dt 946 Ct 282 (the write-down to the sale price).
    fn writes(&self) -> Writes {
        const ACCOUNTS: &[&str] = &[
            acc::GOODS_IN_RETAIL.code(),
            acc::TRADE_MARKUP.code(),
            acc::INVENTORY_IMPAIRMENT.code(),
        ];
        Writes {
            accounts: ACCOUNTS,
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
        let keys: Vec<(DimKey, Moment)> = keys.iter().map(|k| (k.clone(), from)).collect();
        self.recalc_keys(tx, org, &keys)
    }

    fn recalc_keys(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[(DimKey, Moment)],
    ) -> Result<()> {
        // (warehouse, item) → the earliest changed moment
        let mut dirty: BTreeMap<(Id, Id), Moment> = BTreeMap::new();
        for (key, moment) in keys {
            let (Some(wh), Some(item)) = (key.dim(0), key.dim(1)) else {
                continue;
            };
            let (Ok(wh), Ok(item)) = (Id::parse(wh), Id::parse(item)) else {
                continue;
            };
            let slot = dirty.entry((wh, item)).or_insert(*moment);
            if *moment < *slot {
                *slot = *moment;
            }
        }
        if dirty.is_empty() {
            return Ok(());
        }
        // Read once, and only when a transfer into a store is found: most changes of the stock are
        // of other warehouses.
        let mut former: Option<Option<chrono::NaiveDate>> = None;
        for ((wh, item), from) in dirty {
            let requests = tx.read().costing_requests(
                org,
                Some(&engine::document::Loc::one(wh)),
                Some(engine::typed::AnyItemRef(item)),
                Some(MomentBound::Before(from)),
            )?;
            for req in requests {
                if acc::GOODS_IN_RETAIL.is(&req.request.dr_account)
                    && let Some(attrs) = transfer_attrs(&req)?
                {
                    let former = match former {
                        Some(last) => last,
                        None => *former.insert(engine::rule_start::fixed_through(
                            &tx.read(),
                            org,
                            &MARKUP_BY_COVER_DATE,
                        )?),
                    };
                    write_markup(tx, org, &req, &attrs, former)?;
                }
            }
        }
        Ok(())
    }
}

/// The attributes of a costing request for a transfer into a store; `None` for another request, one
/// without the transfer flag. Unreadable attributes of a flagged request are an error; otherwise
/// the markup of the row would stay as it was before its cost.
fn transfer_attrs(req: &StoredCostingRequest) -> Result<Option<TransferAttrs>> {
    let marked = |a: &&serde_json::Value| a.get(TRANSFER_ATTR) == Some(&serde_json::json!(true));
    let Some(attrs) = req.request.attrs.as_ref().filter(marked) else {
        return Ok(None);
    };
    serde_json::from_value(attrs.clone())
        .map(Some)
        .map_err(|e| {
            Error::internal(format!(
                "запит собівартості переміщення в магазин: реквізити не читаються ({e})"
            ))
        })
}

/// The cost of the transfer row by date: at the transfer, then after each correction of it.
/// Corrections within the days `former` of the former rule belong to the transfer itself.
fn costs_by_moment(
    costing: &[StoredGlEntry],
    at: Moment,
    former: Option<chrono::NaiveDate>,
) -> BTreeMap<Moment, Amount> {
    let mut out = BTreeMap::from([(at, Amount::ZERO)]);
    for e in costing {
        let own = former.is_some_and(|last| e.moment.date <= last);
        *out.entry(if own { at } else { e.moment })
            .or_insert(Amount::ZERO) += e.entry.amount;
    }
    out
}

/// The markup (282/285) and the write-down (946/282) of goods of the sale value `sale` and `cost`.
fn split(sale: Amount, cost: Amount) -> (Amount, Amount) {
    let markup = sale - cost;
    (markup.max(Amount::ZERO), (-markup).max(Amount::ZERO))
}

/// Rewrites the markup entries of one transfer row.
fn write_markup(
    tx: &mut DerivedTx<'_, '_>,
    org: &Id,
    req: &StoredCostingRequest,
    attrs: &TransferAttrs,
    former: Option<chrono::NaiveDate>,
) -> Result<()> {
    let line = req.request.line_no;
    tx.delete_gl_entries(&req.recorder_id, Some(line))?;
    let read = tx.read();
    let store = Store::load(
        &read,
        org,
        &attrs.store,
        crate::documents::common::store_field_name(),
    )?;
    let costing: Vec<StoredGlEntry> = read
        .gl_entries(&EntryQuery {
            org: Some(*org),
            recorder: Some(req.recorder_id),
            source: Some(engine::stock::COSTING.into()),
            ..Default::default()
        })?
        .into_iter()
        .filter(|e| e.line_no == line)
        .collect();
    // A store without item accounting keeps 282 by amount only, so the transfer asks the costing
    // for no quantity on the debit (`attrs.debitQty: false`).
    let item = Some(Ref::<Item>::new(req.request.item));
    let mut entries = Vec::new();
    let mut cost = Amount::ZERO;
    let mut booked = (Amount::ZERO, Amount::ZERO);
    for (at, change) in costs_by_moment(&costing, req.moment, former) {
        let correction = at != req.moment;
        let policy = RetailPolicy::for_org(&read, org, at.date)?;
        cost += change;
        let due = split(attrs.sale, cost);
        let (markup, writedown) = (due.0 - booked.0, due.1 - booked.1);
        booked = due;
        if !writedown.is_zero() {
            let expense = read.require_catalog_by_code(ExpenseItem::CODE, WRITEDOWN_ITEM)?;
            let what = if correction {
                "Коригування собівартості переданих товарів, списаних понад залишок"
            } else {
                "Роздрібна ціна нижча за собівартість"
            };
            entries.push(
                acc::entry(
                    acc::INVENTORY_IMPAIRMENT.with(Some(Ref::<ExpenseItem>::new(expense.id))),
                    s282(&store, item),
                    writedown,
                )
                .content(format!(
                    "{what}: уцінка до ціни продажу (НП(С)БО 9 п. 25), «{}»",
                    store.name
                ))
                .line(line)
                .at(at),
            );
        }
        if !markup.is_zero() || (!correction && writedown.is_zero()) {
            let what = if correction {
                "Коригування торгової націнки: надходження змінило собівартість товарів, переданих понад залишок у магазин"
            } else {
                "Торгова націнка на товари, передані в магазин"
            };
            entries.push(
                acc::entry(s282(&store, item), s285(&store, &policy, item), markup)
                    .content(format!("{what} «{}»", store.name))
                    .line(line)
                    .at(at),
            );
        }
    }
    let chart = tx.chart()?;
    let rec = req.recorder();
    for entry in &entries {
        tx.insert_gl_entry(&rec, entry, &chart)?;
    }
    Ok(())
}
