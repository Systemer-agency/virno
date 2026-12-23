//! The calculator `fuel.conditional`: the VAT liabilities of a conditional supply on fuel consumed
//! above the norm (п. 198.5 «г» ПКУ). The position of the tax service is that consumption above the
//! norms not justified by documents is use outside the business activity: consultations of the ДПС,
//! ЗІР category 101.04 «об'єкт оподаткування» (verified: the consultation is about losses above the
//! natural-loss norms; applying it to fuel is the reading of the press, (unverified) as the ДПС
//! position).
//!
//! The cost of the fuel above the norm is known only after the `inventory.costing` calculator has
//! issued it from the tank, so this calculator watches `stock`, like `inventory.conditional` of
//! `mod-inventory` does for write-offs, and writes the same records:
//!
//! * Dt <the account of the row> [its subconto] Ct 643 — the VAT on the cost (not lower than the
//!   purchase price, п. 189.1 ПКУ: the fuel is never written down by the module, so the cost is the
//!   base);
//! * `vat_events {direction: out, event: conditional}` with `attrs.docType = fuel.waybill` — the
//!   event of the consolidated tax invoice of type 13 that `mod-vat` draws up on the last day of
//!   the month.
//!
//! The liability and the event are the core's conditional supply (`engine::vat::conditional`).

use std::collections::{BTreeMap, BTreeSet};

use engine::acc;
use engine::calc::CalculatorKind;
use engine::prelude::*;
use engine::stock::COSTING;
use engine::stock::register::StockRecord;
use engine::typed::{Kind, ResourceValue};
use engine::vat::conditional::{self, ConditionalLine, liability};
use serde::{Deserialize, Serialize};

use crate::documents::waybill::Waybill;

engine::calculator_kind!(
    /// The calculator of VAT on fuel above the norm.
    pub FuelConditional = "fuel.conditional"
);

/// Source of the calculator's entries and movements.
pub const CODE: &str = FuelConditional::CODE;
/// Attribute of the costing requests above the norm that bear the liabilities.
pub const ATTR: &str = "fuelConditional";

/// The accounts the calculator writes: 641 and 643.
const ACCOUNTS: &[&str] = &[acc::TAXES.code(), acc::TAX_LIABILITIES.code()];

/// The mark of a costing request above the norm (`{"fuelConditional": {"rate": …}}`): the VAT rate
/// of the fuel. A mark without its rate, with a code that is not a rate or with a key the module
/// does not know cannot be read: this is error 1008, not «no liabilities» (otherwise the tax
/// liabilities would silently not be charged).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FuelMark {
    rate: engine::vat::VatRate,
}

impl engine::platform::ledger::attrs::Attr for FuelMark {
    const KEY: &'static str = ATTR;
}

/// The mark of a costing request that carries the liabilities.
pub fn attrs(rate: engine::vat::VatRate) -> FuelMark {
    FuelMark { rate }
}

/// The VAT rate of the liabilities of a waybill's costing request (`None` if the request has no
/// mark of the module); a mark that cannot be read is error 1008.
fn rate_of(req: &CostingRequest) -> Result<Option<engine::vat::VatRate>> {
    Ok(req.attr::<FuelMark>()?.map(|m| m.rate))
}

pub struct FuelConditionalCalculator;

impl Calculator for FuelConditionalCalculator {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> Option<&str> {
        Some("ПДВ на пальне, витрачене понад норму")
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> engine::Reads {
        engine::Reads {
            info: &["accounting_policy", "tax_status"],
            cards: &["organization"],
            posted_cards: &["counterparty", "tax"],
            tables: &[],
            document_tables: &[],
        }
    }

    fn watches(&self) -> &[&str] {
        &[StockRecord::CODE]
    }

    /// It reads the cost `inventory.costing` has just issued from the tank in the same round.
    fn after(&self) -> &[&'static str] {
        &[COSTING]
    }

    /// Dt <the account of the row> Ct 641 and the `vat_events` event of the
    /// consolidated tax invoice of type 13.
    fn writes(&self) -> Writes {
        Writes {
            registers: &[engine::vat::VAT_EVENTS],
            accounts: ACCOUNTS,
            request_accounts: true,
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
        // The key of `stock`: [warehouse, item, batch].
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
                if rate_of(&r.request)?.is_some() {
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

/// Rebuilds the liabilities of one waybill.
fn rebuild(tx: &mut DerivedTx<'_, '_>, id: &Id) -> Result<()> {
    tx.delete_gl_entries(id, None)?;
    tx.delete_movements(id, None)?;
    let Some(doc) = tx.document_opt(id)? else {
        return Ok(());
    };
    if doc.doc_type != Waybill::CODE {
        return Ok(());
    }
    let mut requests: Vec<(CostingRequest, engine::vat::VatRate)> = Vec::new();
    for r in tx.recorder_costing_requests(id)? {
        if let Some(rate) = rate_of(&r.request)? {
            requests.push((r.request, rate));
        }
    }
    if requests.is_empty() {
        return Ok(());
    }
    let mut cost_by_line: BTreeMap<i64, Amount> = BTreeMap::new();
    for m in tx.recorder_movements(id)? {
        if m.register == StockRecord::CODE && m.sign < 0 && m.source == COSTING {
            *cost_by_line.entry(m.line_no).or_insert(Amount::ZERO) +=
                <Amount as ResourceValue>::get(&m.row, StockRecord::F.amount.name())?;
        }
    }
    let tax = engine::vat::liability::vat_tax_id(&tx.read())?;
    let mut set = MovementSet::new();
    let rates = engine::vat::VatRates::on(&tx.read(), doc.date)?;
    let mut by_rate: BTreeMap<engine::vat::VatRate, (Amount, Amount)> = BTreeMap::new();
    for (req, rate) in &requests {
        let cost = cost_by_line
            .get(&req.line_no)
            .copied()
            // saturate: a request without its costing movement (a zero quantity) costs none
            .unwrap_or(Amount::ZERO);
        let line = ConditionalLine {
            rate: *rate,
            min_base: None,
        };
        let Some((base, vat)) = liability(&rates, &line, cost) else {
            continue;
        };
        if vat.is_zero() {
            continue;
        }
        let mut entry = GlEntry::between(
            engine::typed::Account::parse(&req.dr_account, &tx.read().chart()?)?,
            acc::TAX_LIABILITIES.account(),
            vat,
        )
        .content(format!(
            "Податкові зобов'язання з ПДВ на перевитрату палива (п. 198.5 ПКУ), {}",
            doc.number
        ));
        entry.dr_sub = req.dr_sub.clone();
        // The liability of the event is booked on 641 (`engine::vat::liability`).
        set.entry(engine::vat::liability::direct(
            entry.line(req.line_no),
            tax.as_deref(),
        ));
        let e = by_rate.entry(*rate).or_insert((Amount::ZERO, Amount::ZERO));
        e.0 += base;
        e.1 += vat;
    }
    for (rate, (base, vat)) in by_rate {
        set.movement(conditional::event(&rates, rate, base, vat, Waybill::CODE));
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
    fn attributes_round_trip() {
        let req = CostingRequest::new(
            engine::typed::Ref::new(Id::new()),
            engine::typed::Ref::new(Id::new()),
            Qty::from_int(1),
            acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
        )
        .with(&attrs(engine::vat::VatRate::Twenty));
        assert_eq!(rate_of(&req).unwrap(), Some(engine::vat::VatRate::Twenty));
        assert_eq!(
            req.attrs,
            Some(serde_json::from_str(r#"{"fuelConditional": {"rate": "20"}}"#).unwrap())
        );
        let plain = CostingRequest::new(
            engine::typed::Ref::new(Id::new()),
            engine::typed::Ref::new(Id::new()),
            Qty::from_int(1),
            acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
        );
        assert_eq!(rate_of(&plain).unwrap(), None);
    }
}
