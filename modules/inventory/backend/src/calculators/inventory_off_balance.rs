//! The calculator `inventory.off_balance`: the off-balance record of a shortage or spoilage written
//! off with no culpable person (the warehouse side of «Списання товарів»).
//!
//! **Basis.** П(С)БО 9 «Запаси» п. 27: «Суми нестач і втрат від псування цінностей до прийняття
//! рішення про конкретних винуватців відображаються на позабалансових рахунках»; Положення про
//! інвентаризацію (наказ Мінфіну № 879) розд. IV п. 4 абз. 5 — нестача цінностей понад норми
//! природного убутку і втрати від псування без установлених винних «зараховуються на позабалансовий
//! рахунок до моменту встановлення винних осіб або закриття справи»; МР № 2 п. 5.7 абз. 3 і
//! Інструкція № 291 — субрахунок 072 «Невідшкодовані нестачі і втрати від псування цінностей».
//!
//! **What the calculator does.** The cost of the spoiled goods is known only after
//! `inventory.costing` has issued them, so, like `inventory.conditional`, this calculator watches
//! `stock` and runs after `inventory.costing`. For every posted document whose costing requests
//! carry [`ATTR`] (`inventory.stock_writeoff` with the reason «Нестача» or «Псування» and no
//! culpable person, including a shortage of an inventory count written off «на підставі» it) it
//! books Dt 072 (off-balance, no credit) of the cost written off, per row. The natural loss within
//! the norms is never marked; a waybill marks the unjustified consumption of fuel above the norm
//! written off on 947. The record leaves 072 as the retail write-off does: through a manual
//! operation Кт 072 when the culprit is found (with Дт 375 Кт 716) or the case is closed.

use std::collections::{BTreeMap, BTreeSet};

use engine::acc;
use engine::prelude::*;
use engine::stock::COSTING;
use engine::stock::register::StockRecord;
use engine::typed::{Kind, TypedRow};

use crate::documents::stock_writeoff::{StockWriteoff, StockWriteoffHeader, WriteoffReason};

/// Source of the calculator's entries.
pub const CODE: &str = "inventory.off_balance";
/// Attribute of the costing requests whose cost goes to the off-balance account. The mark belongs
/// to the engine, so a document of any module can mark its request
/// ([`engine::stock::with_off_balance`]).
pub const ATTR: &str = engine::stock::OFF_BALANCE;
/// The off-balance account of losses before the culprits are found (Інструкція № 291, субрах.
/// 072 «Невідшкодовані нестачі і втрати від псування цінностей»).
pub const ACCOUNT: &str = acc::UNCOMPENSATED_SHORTAGES.code();

fn marked(req: &CostingRequest) -> bool {
    req.attrs.as_ref().and_then(|a| a.get(ATTR)).is_some()
}

pub struct OffBalanceCalculator;

impl Calculator for OffBalanceCalculator {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> Option<&str> {
        Some("Нестачі і втрати від псування до встановлення винних (072)")
    }

    fn watches(&self) -> &[&str] {
        &[StockRecord::CODE]
    }

    /// It reads the cost `inventory.costing` has just written off in the same round.
    fn after(&self) -> &[&'static str] {
        &[COSTING]
    }

    /// Dt 072 (off-balance).
    fn writes(&self) -> Writes {
        Writes {
            accounts: &[ACCOUNT],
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
                if marked(&r.request) {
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

/// Rebuilds the off-balance record of one write-off.
fn rebuild(tx: &mut DerivedTx<'_, '_>, id: &Id) -> Result<()> {
    tx.delete_gl_entries(id, None)?;
    let Some(doc) = tx.document_opt(id)? else {
        return Ok(());
    };
    // Collects the marked lines and the content of their requests. A document of another module
    // (the unjustified consumption of fuel on 947) names its loss itself.
    let lines: BTreeMap<i64, String> = tx
        .recorder_costing_requests(id)?
        .into_iter()
        .map(|r| r.request)
        .filter(marked)
        .map(|r| (r.line_no, r.content))
        .collect();
    if lines.is_empty() {
        return Ok(());
    }
    let mut cost: BTreeMap<i64, Amount> = BTreeMap::new();
    for m in tx.recorder_movements(id)? {
        if m.register == StockRecord::CODE
            && m.sign < 0
            && m.source == COSTING
            && lines.contains_key(&m.line_no)
        {
            *cost.entry(m.line_no).or_insert(Amount::ZERO) +=
                m.row.amount(StockRecord::F.amount.name())?;
        }
    }
    let writeoff = if doc.doc_type == StockWriteoff::CODE {
        Some(content(doc.header.read(StockWriteoffHeader::F.reason)?))
    } else {
        None
    };
    let mut set = MovementSet::new();
    for (line, amount) in cost {
        if amount.is_zero() {
            continue;
        }
        let text = match writeoff {
            Some(what) => format!("{what}, {}", doc.number),
            // `cost` holds only marked lines, so each one has its content.
            None => match lines.get(&line) {
                Some(content) => format!("{content} — до встановлення винних"),
                None => {
                    return Err(Error::internal(format!(
                        "072: рядок {line} документа {} без позначеного запиту списання",
                        doc.number
                    )));
                }
            },
        };
        set.entry(
            GlEntry::debit_only(ACCOUNT, amount)
                .content(text)
                .line(line),
        );
    }
    if set.is_empty() {
        return Ok(());
    }
    let recorder = Recorder::of(&doc);
    tx.write_movements(&recorder, set)
}

/// The content of the off-balance entry for each write-off reason.
fn content(reason: Option<WriteoffReason>) -> &'static str {
    match reason {
        Some(WriteoffReason::Spoilage) => "Втрати від псування до встановлення винних",
        // A shortage or spoilage goes to 072, and the part of a natural loss beyond the norms is a
        // shortage. An entry for another reason (none is written) would count as a shortage too.
        Some(
            WriteoffReason::Shortage
            | WriteoffReason::NaturalLoss
            | WriteoffReason::Admin
            | WriteoffReason::Selling
            | WriteoffReason::Production
            | WriteoffReason::Overhead
            | WriteoffReason::MartialDestruction
            | WriteoffReason::DefenseTransfer,
        )
        | None => "Нестача до встановлення винних",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_attribute_joins_the_others() {
        let rate = engine::platform::ledger::attrs::with_attr(
            None,
            &crate::calculators::inventory_conditional::attrs(engine::vat::VatRate::Twenty, None),
        );
        let req = CostingRequest::new(
            engine::typed::Ref::new(Id::new()),
            engine::typed::Ref::new(Id::new()),
            Qty::from_int(1),
            "947",
        )
        .attrs(engine::stock::with_off_balance(Some(rate)));
        assert!(marked(&req));
        assert!(
            req.attrs
                .as_ref()
                .unwrap()
                .get(crate::calculators::inventory_conditional::ATTR)
                .is_some()
        );
        let plain = CostingRequest::new(
            engine::typed::Ref::new(Id::new()),
            engine::typed::Ref::new(Id::new()),
            Qty::from_int(1),
            "947",
        );
        assert!(!marked(&plain));
    }
}
