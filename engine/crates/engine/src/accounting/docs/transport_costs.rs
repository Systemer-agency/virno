//! Calculator «Частка ТЗВ вибулих запасів» (`stock.transport_costs`): the share of the transport
//! and procurement costs typed by «Ручна операція» for a batch (an amount without quantity on the
//! debit of a stock account with its «Партія») that belongs to the goods of the batch already gone
//! or moved to another warehouse.
//!
//! НП(С)БО 9 п. 9 (ред. від 01.01.2023): the transport costs are divided «між сумою залишку запасів
//! на кінець звітного місяця і сумою запасів, що вибули (використані, реалізовані, безоплатно
//! передані тощо) за звітний місяць», and the share of the stock gone is booked «на тих самих
//! рахунках обліку, у кореспонденції з якими відображено вибуття цих запасів». The operation posts
//! the whole amount to the batch (Дт 281 Кт 631); the calculator books on its behalf the share of
//! the goods gone where it belongs ([`super::manual_operation`]'s `batch_cost_rows`, the split of
//! the core `crate::stock::batch_split::follow`): to the cost of sales, the account of a
//! requisition (23) or a shortage (947), the stock of the warehouse the goods were transferred to.
//!
//! The share depends on every issue of the batch before the operation, so it is computed again
//! whenever the movements of the key change (a sale entered back-dated before the operation, its
//! unposting, a transfer): the calculator watches `stock` and runs after the costing (it reads the
//! issues that the costing writes). Its own movements (the batch of the operation loses the share,
//! the batch on a receiving warehouse gains it) are rewritten only when they change, so the costing
//! they trigger converges; the entries make no key dirty and are rewritten every time.

use std::collections::{BTreeMap, BTreeSet};

use kernel::{Amount, Id, Moment};

use crate::document::DocFilter;
use crate::error::Result;
use crate::platform::ledger::calc::{Calculator, DimKey, Writes};
use crate::platform::ledger::derived::DerivedTx;
use crate::posting::PostingReads;
use crate::registers::{Recorder, RegMovement, StoredMovement};
use crate::stock::STOCK;
use crate::stock::batch_split::{BatchCostRows, BatchCosts};
use crate::stock::register::StockRecord;

use super::manual_operation::{ManualOperation, batch_cost_rows};

/// The code of the calculator (the source of its rows).
pub const CODE: &str = "stock.transport_costs";

/// The calculator (see the module documentation).
pub struct TransportCosts;

/// Registers the calculator.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.calculator(TransportCosts);
}

/// A movement of `stock` compared by what the costing reads: the key, the sign and the amount.
type MoveKey = (
    i8,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<Amount>,
);

fn stored_key(m: &StoredMovement) -> Result<MoveKey> {
    let f = StockRecord::F;
    Ok((
        m.sign,
        m.row.dim(f.warehouse.name()).map(str::to_string),
        m.row.dim(f.item.name()).map(str::to_string),
        m.row.dim(f.batch.name()).map(str::to_string),
        Some(m.row.amount(f.amount.name())?),
    ))
}

fn new_key(m: &RegMovement) -> MoveKey {
    let f = StockRecord::F;
    let dim = |name: &str| {
        m.dims
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.to_string())
    };
    // A movement of the calculator always has its amount, so one without it counts as different.
    let amount = m.values.iter().find_map(|(n, v)| match v {
        crate::registers::ResValue::Amount(a) if n == f.amount.name() => Some(*a),
        crate::registers::ResValue::Amount(_)
        | crate::registers::ResValue::Qty(_)
        | crate::registers::ResValue::Int(_) => None,
    });
    (
        m.sign,
        dim(f.warehouse.name()),
        dim(f.item.name()),
        dim(f.batch.name()),
        amount,
    )
}

/// The share-row builder of a document type that enters costs of batches: «Ручна операція» of the
/// core and the types of modules ([`BatchCosts`]); `None` for other types.
fn rows_of(app: &crate::app::App, doc_type: &str) -> Option<BatchCostRows> {
    if doc_type == <ManualOperation as crate::typed::Kind>::CODE {
        return Some(batch_cost_rows);
    }
    app.contributions::<BatchCosts>()
        .iter()
        .find(|c| c.item().doc_type == doc_type)
        .map(|c| c.item().rows)
}

/// The document types whose costs the calculator follows.
fn source_types(app: &crate::app::App) -> Vec<String> {
    let mut out = vec![<ManualOperation as crate::typed::Kind>::CODE.to_string()];
    out.extend(
        app.contributions::<BatchCosts>()
            .iter()
            .map(|c| c.item().doc_type.to_string()),
    );
    out
}

/// Writes again the rows of the document `id` ([`batch_cost_rows`] of an operation, the rows of a
/// [`BatchCosts`] source).
fn rebuild(tx: &mut DerivedTx<'_, '_>, id: &Id) -> Result<()> {
    let Some(doc) = tx.document_opt(id)? else {
        return Ok(());
    };
    // Found by its movements, so posted (the calculators of a posting run before its status is
    // written, an unposted document has no movements).
    let Some(rows) = rows_of(tx.app(), &doc.doc_type) else {
        return Ok(());
    };
    let (entries, movements) = {
        let reads: &dyn PostingReads = &*tx;
        rows(reads, &doc)?
    };
    let recorder = Recorder::of(&doc);
    let chart = tx.chart()?;
    tx.delete_gl_entries(id, None)?;
    for (line, e) in (1_i64..).zip(entries) {
        tx.insert_gl_entry(&recorder, &e.line(line), &chart)?;
    }
    // The movements of `stock` are rewritten only when they change, so the costing they trigger
    // converges. The VAT events (the liabilities of a share gone by a shortage) trigger no costing
    // and are rewritten every time, on their own lines.
    let (stock_moves, other_moves): (Vec<RegMovement>, Vec<RegMovement>) =
        movements.into_iter().partition(|m| m.register == STOCK);
    let own = tx.recorder_movements(id)?;
    let mut stored: Vec<MoveKey> = own
        .iter()
        .filter(|m| m.source == CODE && m.register == STOCK)
        .map(stored_key)
        .collect::<Result<_>>()?;
    let stored_other: Vec<i64> = own
        .iter()
        .filter(|m| m.source == CODE && m.register != STOCK)
        .map(|m| m.line_no)
        .collect();
    let mut wanted: Vec<MoveKey> = stock_moves.iter().map(new_key).collect();
    stored.sort();
    wanted.sort();
    if stored != wanted {
        tx.delete_movements(id, None)?;
        for (line, mut m) in (1_i64..).zip(stock_moves) {
            m.line_no = line;
            tx.insert_movement(&recorder, &m)?;
        }
    } else {
        for line in stored_other {
            tx.delete_movements(id, Some(line))?;
        }
    }
    for (line, mut m) in (OTHER_LINES..).zip(other_moves) {
        m.line_no = line;
        tx.insert_movement(&recorder, &m)?;
    }
    Ok(())
}

/// The first line of the calculator's movements other than `stock` (the VAT events).
const OTHER_LINES: i64 = 1_000_001;

impl Calculator for TransportCosts {
    fn code(&self) -> &str {
        CODE
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> crate::calc::Reads {
        crate::calc::Reads {
            info: &["accounting_policy", "tax_status"],
            cards: &["item", "organization"],
            posted_cards: &["counterparty", "expense_item", "income_item", "tax"],
            tables: &[],
            document_tables: &[],
        }
    }

    fn label(&self) -> Option<&str> {
        Some("Частка ТЗВ вибулих запасів")
    }

    fn watches(&self) -> &[&str] {
        &[STOCK]
    }

    /// It reads the issues the costing writes in the same round.
    fn after_if_registered(&self) -> &[&'static str] {
        &[crate::stock::COSTING]
    }

    /// Writes the batch of the operation and the batch of a receiving warehouse (`stock`), and the
    /// VAT liability events of a share gone by a shortage (`vat_events`); the entries are Дт <where
    /// the share lies> Кт <the stock account of the row> (and Кт 641 for those liabilities). The
    /// account of an issue can be any (the requisition, the write-off, the transfer), so every
    /// class of the chart is listed.
    fn writes(&self) -> Writes {
        Writes {
            registers: &[STOCK, crate::accounting::vat::event::VAT_EVENTS],
            accounts: &["1", "2", "3", "4", "5", "6", "7", "8", "9"],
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
        let keyed: Vec<(DimKey, Moment)> = keys.iter().map(|k| (k.clone(), from)).collect();
        self.recalc_keys(tx, org, &keyed)
    }

    /// The operations with a row on a key at or after the change moment of the key: the batch of
    /// the operation (its own movement) or the batch on a warehouse its share moved to (a movement
    /// of the calculator). They are looked for among the operations dated from the earliest change.
    fn recalc_keys(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[(DimKey, Moment)],
    ) -> Result<()> {
        // The earliest change of each key (warehouse, item).
        let mut dirty: BTreeMap<(String, String), Moment> = BTreeMap::new();
        for (key, from) in keys.iter().filter(|(k, _)| k.register == STOCK) {
            let (Some(wh), Some(item)) = (key.dim(0), key.dim(1)) else {
                continue;
            };
            let e = dirty
                .entry((wh.to_string(), item.to_string()))
                .or_insert(*from);
            if *from < *e {
                *e = *from;
            }
        }
        let Some(earliest) = dirty.values().min().copied() else {
            return Ok(());
        };
        // The operations from the earliest change on (there are few of them: one query of their
        // headers, not a scan of every movement of a busy key). An operation of a key is one with a
        // row without quantity on that key, its own or this calculator's, at or after the change of
        // the key.
        let ops = tx.all_document_heads(&DocFilter {
            org: Some(*org),
            types: Some(source_types(tx.app())),
            from: Some(earliest.date),
            ..DocFilter::default()
        })?;
        let f = StockRecord::F;
        let mut recorders: BTreeSet<Id> = BTreeSet::new();
        for op in ops {
            let mut touched = false;
            for m in tx.recorder_movements(&op.id)?.iter() {
                if m.register == STOCK
                    && (m.source == "primary" || m.source == CODE)
                    && m.row.qty(f.qty.name())?.is_zero()
                    && match (m.row.dim(f.warehouse.name()), m.row.dim(f.item.name())) {
                        (Some(wh), Some(item)) => dirty
                            .get(&(wh.to_string(), item.to_string()))
                            .is_some_and(|from| m.moment >= *from),
                        (Some(_), None) | (None, Some(_)) | (None, None) => false,
                    }
                {
                    touched = true;
                    break;
                }
            }
            if touched {
                recorders.insert(op.id);
            }
        }
        for id in recorders {
            rebuild(tx, &id)?;
        }
        Ok(())
    }
}
