//! The calculator `inventory.regrading`: the difference of a regrading offset that is a shortage
//! beyond the norms, with its VAT liabilities and its off-balance record.
//!
//! **Basis.** Положення № 879, розд. IV п. 5: when the shortage offset is worth more than the
//! surplus, the difference without culprits is «віднесена до нестач понад норми природного убутку».
//! So it is treated as a shortage of «Списання товарів»: the compensating VAT liabilities of
//! пп. «г» п. 198.5 ПКУ if the document is marked for them (the base is the difference, п. 189.1),
//! with the event of the consolidated tax invoice of type 13, and Dt 072 until the culprits are
//! found (П(С)БО 9 п. 27, Інструкція № 291 субрах. 072).
//!
//! **What the calculator does.** The difference is known only after `inventory.costing` has issued
//! the shortage (its receipt at a fixed amount, `receiveAs.fixed`, books Dt 947 Кт 281 of the
//! difference), so the calculator watches `stock` and runs after it. For every posted «Залік
//! пересортиці» it books Dt 072 of the difference per row. If the costing request of the row
//! carries [`ATTR`], it also books Dt 947 [Нестачі] Кт 641 (ПДВ) on the difference at the rate of
//! the shortage item and, per rate, the event of the consolidated tax invoice.

use std::collections::{BTreeMap, BTreeSet};

use engine::acc;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::stock::{COSTING, ReceiveSpec};
use engine::typed::Kind;

use crate::documents::regrading_offset::RegradingOffset;

/// Source of the calculator's entries and movements.
pub const CODE: &str = "inventory.regrading";
/// Attribute of the costing request of a pair whose difference carries VAT liabilities
/// ([`VatMark`]).
pub const ATTR: &str = "regradingVat";

/// The value of [`ATTR`]: the VAT rate of the shortage item. Reading a mark without its rate, or
/// with a key the module does not know, fails with error 1008. It is never taken as «no mark»,
/// because the liabilities would then silently go uncharged.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VatMark {
    pub rate: engine::vat::VatRate,
}

impl engine::platform::ledger::attrs::Attr for VatMark {
    const KEY: &'static str = ATTR;
}

/// The accounts the calculator writes: Dt 947 Кт 641, 643 of the earlier scheme, Dt 072.
const WRITTEN_ACCOUNTS: &[&str] = &[
    acc::SHORTAGES_AND_SPOILAGE.code(),
    acc::TAX_LIABILITIES.code(),
    acc::TAXES.code(),
    acc::UNCOMPENSATED_SHORTAGES.code(),
];

/// `inventory.regrading`.
pub struct RegradingCalculator;

impl Calculator for RegradingCalculator {
    fn code(&self) -> &str {
        CODE
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> engine::Reads {
        engine::Reads {
            info: &["accounting_policy"],
            cards: &[],
            posted_cards: &["expense_item", "tax"],
            tables: &[],
            document_tables: &[],
        }
    }

    fn label(&self) -> Option<&str> {
        Some("Сумова різниця пересортиці: ПДВ і рахунок 072")
    }

    fn watches(&self) -> &[&str] {
        &[StockRecord::CODE]
    }

    /// It reads the cost `inventory.costing` has just written off in the same round.
    fn after(&self) -> &[&'static str] {
        &[COSTING]
    }

    /// Dt 947 Кт 641, Dt 072 and the `vat_events` event.
    fn writes(&self) -> Writes {
        Writes {
            registers: &["vat_events"],
            accounts: WRITTEN_ACCOUNTS,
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
        for key in keys.iter().filter(|k| k.register == StockRecord::CODE) {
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
                if is_regrading(&r.request) {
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

/// Whether a request is a pair of an offset (a receipt at a fixed amount).
fn is_regrading(req: &CostingRequest) -> bool {
    req.attrs
        .as_ref()
        .and_then(|a| a.get(engine::stock::RECEIVE_AS))
        .and_then(|r| r.get(engine::stock::FIXED))
        .is_some_and(|f| !f.is_null())
}

/// Rebuilds the VAT and the off-balance record of one offset.
fn rebuild(tx: &mut DerivedTx<'_, '_>, id: &Id) -> Result<()> {
    tx.delete_gl_entries(id, None)?;
    tx.delete_movements(id, None)?;
    let Some(doc) = tx.document_opt(id)? else {
        return Ok(());
    };
    if doc.doc_type != RegradingOffset::CODE {
        return Ok(());
    }
    let app = tx.app();
    let rates = engine::vat::VatRates::on(&tx.read(), doc.date)?;
    let requests: Vec<CostingRequest> = tx
        .recorder_costing_requests(id)?
        .into_iter()
        .map(|r| r.request)
        .filter(is_regrading)
        .collect();
    let mut cost: BTreeMap<i64, Amount> = BTreeMap::new();
    for m in tx.recorder_movements(id)? {
        if m.register == StockRecord::CODE && m.sign < 0 && m.source == COSTING {
            *cost.entry(m.line_no).or_insert(Amount::ZERO) +=
                m.row.amount(StockRecord::F.amount.name())?;
        }
    }
    let read = tx.read();
    let tax = engine::vat::liability::vat_tax_id(&read)?;
    let shortage = ExpenseItem::SHORTAGE
        .find(&read)?
        .map(|i| i.id().to_string());
    let mut set = MovementSet::new();
    let mut by_rate: BTreeMap<engine::vat::VatRate, (Amount, Amount)> = BTreeMap::new();
    for req in &requests {
        let Some(engine::stock::CostTarget::Receive(ReceiveSpec {
            fixed: Some(fixed), ..
        })) = engine::stock::cost_target(app, req)?
        else {
            continue;
        };
        // saturate: a line without a costing movement wrote nothing off
        let written = cost.get(&req.line_no).copied().unwrap_or(Amount::ZERO);
        let difference = written - fixed.amount;
        if !difference.is_positive() {
            continue;
        }
        // Положення № 879, розд. IV п. 5: a shortage beyond the norms with no culprits goes to 072.
        set.entry(
            GlEntry::debit_only(acc::UNCOMPENSATED_SHORTAGES.code(), difference)
                .content(format!(
                    "Сумова різниця пересортиці до встановлення винних, {}",
                    doc.number
                ))
                .line(req.line_no),
        );
        let Some(VatMark { rate }) = req.attr::<VatMark>()? else {
            continue;
        };
        let line = engine::vat::conditional::ConditionalLine {
            rate,
            min_base: None,
        };
        let Some((base, vat)) = engine::vat::conditional::liability(&rates, &line, difference)
        else {
            continue;
        };
        if vat.is_zero() {
            continue;
        }
        let mut entry = GlEntry::between(
            acc::SHORTAGES_AND_SPOILAGE.account(),
            acc::TAX_LIABILITIES.account(),
            vat,
        )
        .content(format!(
            "Податкові зобов'язання з ПДВ на сумову різницю пересортиці (п. 198.5 ПКУ), {}",
            doc.number
        ));
        entry.dr_sub = [shortage.clone(), None, None];
        set.entry(engine::vat::liability::direct(
            entry.line(req.line_no),
            tax.as_deref(),
        ));
        let e = by_rate.entry(rate).or_insert((Amount::ZERO, Amount::ZERO));
        e.0 += base;
        e.1 += vat;
    }
    for (rate, (base, vat)) in by_rate {
        set.movement(engine::vat::conditional::event(
            &rates,
            rate,
            base,
            vat,
            &doc.doc_type,
        ));
    }
    if set.is_empty() {
        return Ok(());
    }
    let recorder = Recorder::of(&doc);
    tx.write_movements(&recorder, set)
}
