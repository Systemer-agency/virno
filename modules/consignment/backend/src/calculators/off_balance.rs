//! The calculator `consignment.off_balance`: the off-balance record of a shortage of our
//! inventories at a commission agent or a processor while the claim is not recognised yet.
//!
//! **Basis.** МР № 2 з обліку запасів (наказ Мінфіну від 10.01.2007 № 2) п. 5.10: the owner writes
//! off the stock that the custodian lost «з включенням до інших операційних витрат за дебетом
//! субрахунку 947 … і внесенням даних до позабалансового субрахунку 072». The receivable and the
//! income of 716 are recorded only «на підставі документів про задоволення позову або інших
//! документів досудового врегулювання», with «одночасним виключенням даних з позабалансового
//! субрахунку 072». This applies to goods at a processor and a commission agent (206 / 283) by
//! analogy with the custody of п. 5.10. See also П(С)БО 9 п. 27 and Інструкція № 291, субрах. 072.
//!
//! **What the calculator does.** The cost of the shortage is known only after the costing protocol
//! provider has issued it, so, like `consignment.conditional`, it watches
//! `consignment.stock_at_agents` and runs after that provider. For every posted «Списання запасів у
//! комісіонера (переробника)» whose costing requests carry [`ATTR`] (a write-off without an amount
//! to compensate, that is, the claim not recognised), it books Dt 072 (off-balance, no credit) of
//! the cost written off, per row. When the counterparty agrees or the court decides, a manual
//! operation takes the record off 072 (Кт 072) with Дт 375 Кт 716. The same rule for the warehouse
//! is `inventory.off_balance` of «Списання товарів».

use std::collections::{BTreeMap, BTreeSet};

use engine::acc;
use engine::calc::CalculatorKind;
use engine::document::Loc;
use engine::prelude::*;
use engine::stock::COSTING;
use engine::typed::Kind;

use crate::documents::codes::AgentStockWriteoff;
use crate::registers::AgentStockRecord;

engine::calculator_kind!(
    /// `consignment.off_balance`: Dt 072 of a shortage at an agent before the claim is recognised.
    pub ConsignmentOffBalance = "consignment.off_balance"
);

/// Source of the calculator's entries.
pub const CODE: &str = ConsignmentOffBalance::CODE;
/// Attribute of the costing requests whose cost goes to the off-balance account.
pub const ATTR: &str = "offBalance";
/// The off-balance account of losses before the culprit compensates them (Інструкція № 291,
/// субрах. 072 «Невідшкодовані нестачі і втрати від псування цінностей»).
pub const ACCOUNT: &str = acc::UNCOMPENSATED_SHORTAGES.code();

/// A costing request with [`ATTR`] added to its other attributes.
pub fn mark(req: CostingRequest) -> CostingRequest {
    req.attr_value(ATTR, json!(ACCOUNT))
}

fn marked(req: &CostingRequest) -> bool {
    req.attrs.as_ref().and_then(|a| a.get(ATTR)).is_some()
}

/// `consignment.off_balance`.
pub struct OffBalanceCalculator;

impl Calculator for OffBalanceCalculator {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> Option<&str> {
        Some("Нестачі в комісіонерів і переробників до визнання претензії (072)")
    }

    fn watches(&self) -> &[&str] {
        &[AgentStockRecord::CODE]
    }

    /// It reads the cost the provider has just written off in the same round.
    fn after_if_registered(&self) -> &[&'static str] {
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
        let mut seen = BTreeSet::new();
        for key in keys.iter().filter(|k| k.register == AgentStockRecord::CODE) {
            // The dimensions of the module's register: counterparty, contract, kind, item.
            let (Some(cp), Some(contract), Some(kind), Some(item)) =
                (key.dim(0), key.dim(1), key.dim(2), key.dim(3))
            else {
                continue;
            };
            let Some(item) = engine::stored_id(Some(item), "товар у комісіонера")?
            else {
                continue;
            };
            let location = Loc(vec![cp.to_string(), contract.to_string(), kind.to_string()]);
            if !seen.insert((location.clone(), item)) {
                continue;
            }
            for r in tx.costing_requests_at(
                org,
                AgentStockRecord::CODE,
                &location,
                engine::typed::AnyItemRef(item),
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
    if doc.doc_type != AgentStockWriteoff::CODE {
        return Ok(());
    }
    let lines: BTreeSet<i64> = tx
        .recorder_costing_requests(id)?
        .into_iter()
        .map(|r| r.request)
        .filter(marked)
        .map(|r| r.line_no)
        .collect();
    if lines.is_empty() {
        return Ok(());
    }
    let mut cost: BTreeMap<i64, Amount> = BTreeMap::new();
    for m in tx.recorder_movements(id)? {
        if m.register == AgentStockRecord::CODE
            && m.sign < 0
            && m.source == COSTING
            && lines.contains(&m.line_no)
        {
            *cost.entry(m.line_no).or_insert(Amount::ZERO) +=
                m.row.amount(AgentStockRecord::F.amount.name())?;
        }
    }
    let mut set = MovementSet::new();
    for (line, amount) in cost {
        if amount.is_zero() {
            continue;
        }
        set.entry(
            GlEntry::debit_only(ACCOUNT, amount)
                .content(format!(
                    "Нестача в контрагента до визнання претензії, {}",
                    doc.number
                ))
                .line(line),
        );
    }
    if set.is_empty() {
        return Ok(());
    }
    let recorder = Recorder::of(&doc);
    tx.write_movements(&recorder, set)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_joins_the_other_attributes() {
        let req = CostingRequest::new(
            engine::typed::Ref::new(Id::new()),
            engine::typed::Ref::new(Id::new()),
            Qty::from_int(1),
            "947",
        )
        .with(&engine::vat::conditional::attrs(
            engine::vat::VatRate::Twenty,
            None,
        ));
        let req = mark(req);
        assert!(marked(&req));
        assert!(
            req.attrs
                .as_ref()
                .and_then(|a| a.get(engine::vat::conditional::ATTR))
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
