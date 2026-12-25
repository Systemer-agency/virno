//! Calculator `vat.buyer_supply`: the first event of the buyer's own supply when the supplier paid
//! the money back **before** the goods went back. The buyer's own supply is a return to the
//! supplier of goods whose tax invoice is older than 1095 days (a provisional decision;
//! [`crate::queries::buyer_supply`]).
//!
//! **Basis.** The liabilities of a supply arise on the earlier of the receipt of the money and the
//! passing of the goods (п. 187.1 «а», «б» ПКУ), and the buyer's supply is no exception. The return
//! books its liability on its own date (Дт 631 Кт 641, the event `OUT` `SHIPMENT`). Money that the
//! supplier refunded earlier, beyond what the buyer had overpaid and not explained by a return that
//! corrects the credit, is the payment for that supply received in advance. On such a refund the
//! calculator writes the event `OUT` `PAYMENT` (the generator dates its tax invoice by it,
//! «Попередня оплата») and the liability of the advance Дт 643 Кт 641, and on the return Дт 641 Кт
//! 643. The return then books Дт 631 Кт 643 in all, like a shipment after a prepayment (money paid
//! back 05.11, goods 10.11: the tax invoice is of 05.11, none on 10.11).
//!
//! **How it works**, per purchase contract, on the timeline of its `vat_events` (leaving out the
//! rows of this calculator). It follows the payments `P` and the supplies `S` of the purchases. A
//! refund first takes what the buyer overpaid (`P − S`), and the rest waits in a pool (the oldest
//! first). A return that corrects the credit (`IN` `RETURN`) takes from the pool what its money
//! explains. A buyer's supply (`OUT` `SHIPMENT` with [`crate::queries::buyer_supply::ATTR`]) takes
//! the rest, and that part of the refund is its advance (unverified: no norm orders a refund
//! between several returns; the oldest refund goes to the earliest return).

use std::collections::{BTreeMap, BTreeSet};

use engine::acc;
use engine::prelude::*;
use engine::typed::Ref;
use engine::vat::VatEvent;
use engine::vat::attrs::VatEventAttrs;

use crate::invoices::documents::common::vat_tax_ref;
use crate::invoices::queries::first_event::{ContractKey, EVENTS};
use crate::model::rates::ua_date;
use engine::accounting::registers::vat_events::{
    VatDirection, VatEventKind, VatEventRecord, VatEventRecordFields,
};
use engine::core_catalogs::ContractData;
use engine::settlements::Side;
use engine::typed::{RegisterRecord, TypedRow};

/// The dimensions and resources of `vat_events`.
const E: VatEventRecordFields = VatEventRecord::F;

/// Source code of the calculator's rows.
pub const CODE: &str = "vat.buyer_supply";

/// The accounts the calculator writes: Дт 643 Кт 641 and Дт 641 Кт 643.
const ACCOUNTS: &[&str] = &[acc::TAXES.code(), acc::TAX_LIABILITIES.code()];

/// See the module documentation.
pub struct BuyerSupplyCalculator;

impl Calculator for BuyerSupplyCalculator {
    fn code(&self) -> &str {
        CODE
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> engine::Reads {
        engine::Reads {
            info: &[],
            cards: &["contract"],
            posted_cards: &["tax", "vat_balance_kind"],
            tables: &[],
            document_tables: &[],
        }
    }

    fn label(&self) -> Option<&str> {
        Some("Аванс постачання покупця за поверненням постачальнику")
    }

    fn watches(&self) -> &[&str] {
        &[EVENTS]
    }

    fn writes(&self) -> Writes {
        Writes {
            registers: &[EVENTS],
            accounts: ACCOUNTS,
            ..Writes::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        _from: Moment,
    ) -> Result<()> {
        // `vat_events` has (counterparty, contract, direction, …) as its first dimensions
        let contracts: BTreeSet<ContractKey> = keys
            .iter()
            .filter(|k| k.register == EVENTS)
            .map(|k| ContractKey::stored(k.dim(0), k.dim(1)))
            .collect::<Result<_>>()?;
        for key in contracts {
            sync(tx, org, key)?;
        }
        Ok(())
    }
}

/// An advance of the buyer's supply: a part of a refund paid before the goods went back.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Advance {
    refund: Id,
    refund_moment: Moment,
    ret: Id,
    ret_moment: Moment,
    gross: Amount,
    vat: Amount,
    rate: String,
}

/// The advances of the buyer's supplies of a contract (see the module documentation).
fn advances(ctx: &dyn PostingReads, org: &Id, key: ContractKey) -> Result<Vec<Advance>> {
    let (Some(cp), Some(contract)) = (key.counterparty, key.contract) else {
        return Ok(Vec::new());
    };
    let mut rows = ctx.movements(
        &MovementQuery::new(EVENTS, *org).filter(
            DimFilter::new()
                .eq("counterparty", cp.to_string())
                .eq("contract", contract.to_string()),
        ),
    )?;
    let mut any_supply = false;
    for m in &rows {
        if m.source == "primary"
            && m.row.dim(E.direction.name()) == Some(VatDirection::Out.code())
            && is_buyer_supply(m)?
        {
            any_supply = true;
            break;
        }
    }
    if !any_supply {
        return Ok(Vec::new());
    }
    rows.retain(|m| m.source != CODE);
    rows.sort_by_key(|m| (m.moment, m.line_no));
    let history = engine::vat::VatRateHistory::read(ctx)?;
    let (mut paid, mut supplied) = (Amount::ZERO, Amount::ZERO);
    // (refund, its moment, what is left of it)
    let mut pool: Vec<(Id, Moment, Amount)> = Vec::new();
    let take = |pool: &mut Vec<(Id, Moment, Amount)>, want: Amount| {
        let mut out = Vec::new();
        let mut left = want;
        for p in pool.iter_mut() {
            if !left.is_positive() {
                break;
            }
            let t = p.2.min_of(left);
            if t.is_positive() {
                out.push((p.0, p.1, t));
                p.2 -= t;
                left -= t;
            }
        }
        pool.retain(|p| p.2.is_positive());
        out
    };
    let mut out = Vec::new();
    for m in &rows {
        let e = VatEventRecord::from_movement(m)?;
        let gross = e.amount_with_vat;
        let buyer_supply = m.source == "primary" && is_buyer_supply(m)?;
        match (e.direction, e.event) {
            (VatDirection::In, VatEventKind::Payment) if m.sign > 0 => paid += gross,
            (VatDirection::In, VatEventKind::Payment) => {
                let over = (paid - supplied).max_of(Amount::ZERO);
                let rest = gross - gross.min_of(over);
                paid -= gross;
                if rest.is_positive() {
                    pool.push((m.recorder_id, m.moment, rest));
                }
            }
            (VatDirection::In, VatEventKind::Shipment) => {
                if m.sign > 0 {
                    supplied += gross
                } else {
                    supplied -= gross
                }
            }
            (VatDirection::In, VatEventKind::Return) => {
                supplied -= gross.abs();
                take(&mut pool, gross.abs());
            }
            (VatDirection::Out, VatEventKind::Shipment) if buyer_supply => {
                let vat = e.vat_amount;
                let rate = rate_of(&history, m, e.rate_bp)?;
                for (refund, refund_moment, part) in take(&mut pool, gross) {
                    let part_vat = if part == gross {
                        vat
                    } else {
                        Amount::new(vat.decimal() * part.decimal() / gross.decimal())
                    };
                    out.push(Advance {
                        refund,
                        refund_moment,
                        ret: m.recorder_id,
                        ret_moment: m.moment,
                        gross: part,
                        vat: part_vat,
                        rate: rate.clone(),
                    });
                }
            }
            // The other events of the contract say nothing about the refunds: the minimum base, the
            // supplies that are not an object, the compensating liabilities, the buyer's advances
            // already written, a sale under a purchase contract.
            (VatDirection::In | VatDirection::Out, _) => {}
        }
    }
    Ok(out)
}

/// Whether the contract can have a buyer's supply or rows of the calculator: it is a contract of
/// the supplier side (the return to the supplier is made under it) with an `OUT` event of a buyer's
/// supply or of this calculator. This cheap test runs before the walk for every contract whose
/// events change.
fn touched(ctx: &ReadCtx<'_>, org: &Id, key: ContractKey) -> Result<bool> {
    let (Some(cp), Some(contract)) = (key.counterparty, key.contract) else {
        return Ok(false);
    };
    let supplier_side = match ctx.catalog_item_opt(&contract)? {
        Some(item) => item
            .data
            .read(ContractData::F.kind)?
            .is_some_and(|k| ctx.settlements().kind_fits(&k, Side::Supplier)),
        None => false,
    };
    if !supplier_side {
        return Ok(false);
    }
    let events = ctx.movements(
        &MovementQuery::new(EVENTS, *org).filter(
            DimFilter::new()
                .eq("counterparty", cp.to_string())
                .eq("contract", contract.to_string())
                .eq("direction", VatDirection::Out.code()),
        ),
    )?;
    for m in &events {
        if m.source == CODE || is_buyer_supply(m)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a movement of `vat_events` is the buyer's own supply (`attrs.buyerSupply`,
/// [`crate::queries::buyer_supply::ATTR`]); returns error 1008 if the attributes cannot be read.
fn is_buyer_supply(m: &engine::registers::StoredMovement) -> Result<bool> {
    Ok(m.attrs_as::<VatEventAttrs>()?.buyer_supply.is_some())
}

/// The rate code of a movement: `attrs.vatRate` (it tells `0_export` from `exempt`), else the
/// code of its rate in basis points or its amounts ([`engine::vat::VatRates::undeclared_code`]).
fn rate_of(rates: &engine::vat::VatRateHistory, m: &StoredMovement, bp: i64) -> Result<String> {
    match m.attrs_as::<engine::vat::attrs::VatEventAttrs>()?.vat_rate {
        Some(r) => Ok(r.code().to_string()),
        None => Ok(rates
            .on(m.moment.date)?
            .undeclared_code(
                bp,
                m.row.amount(
                    engine::accounting::registers::vat_events::VatEventRecord::F
                        .amount_with_vat
                        .name(),
                )?,
                m.row.amount(
                    engine::accounting::registers::vat_events::VatEventRecord::F
                        .vat_amount
                        .name(),
                )?,
            )?
            .to_string()),
    }
}

/// The rows of one recorder as they are compared, with how many times each is written: two refunds
/// of one amount give two equal entries on the return, and when one of the refunds is unposted, one
/// entry has to go.
#[derive(Debug, Default, PartialEq, Eq)]
struct Rows {
    /// `(register sign, rate, gross, vat)`.
    movements: BTreeMap<(i8, String, Amount, Amount), usize>,
    /// `(debit, credit, amount)`.
    entries: BTreeMap<(&'static str, &'static str, Amount), usize>,
}

impl Rows {
    fn add_movement(&mut self, sign: i8, rate: String, gross: Amount, vat: Amount) {
        *self.movements.entry((sign, rate, gross, vat)).or_default() += 1;
    }

    fn add_entry(&mut self, debit: &'static str, credit: &'static str, amount: Amount) {
        *self.entries.entry((debit, credit, amount)).or_default() += 1;
    }
}

/// Updates the calculator's rows for a contract to match its advances.
fn sync(tx: &mut DerivedTx<'_, '_>, org: &Id, key: ContractKey) -> Result<()> {
    let read = tx.read();
    if !touched(&read, org, key)? {
        return Ok(());
    }
    let list = advances(&read, org, key)?;
    let history = engine::vat::VatRateHistory::read(&read)?;
    let mut want: BTreeMap<Id, (Moment, MovementSet, Rows)> = BTreeMap::new();
    if !list.is_empty() {
        let tax = Some(vat_tax_ref(&read)?);
        // The advance of the buyer's supply and its closing by the return of the goods both carry
        // «ПДВ авансу».
        let parties = (
            key.counterparty.map(Ref::new),
            key.contract.map(Ref::new),
            engine::vat::balance_kind::kind_ref(&read, engine::vat::Kind643::Advance)?,
        );
        for a in &list {
            let (Some(cp), Some(contract)) = (key.counterparty, key.contract) else {
                continue;
            };
            // Both are the recorders of the movements just read.
            let ret = read.document(&a.ret)?;
            let ret_label = format!("{} від {}", ret.number, ua_date(ret.date));
            let doc_type = read.document(&a.refund)?.doc_type;
            // The refund: the advance of the supply and its liability (п. 187.1 «а» ПКУ).
            let slot = want
                .entry(a.refund)
                .or_insert_with(|| (a.refund_moment, MovementSet::new(), Rows::default()));
            slot.1.movement(
                VatEvent::out("PAYMENT")
                    .party(cp, contract)
                    .amounts(a.gross, a.vat)
                    .rate(&history.on(a.refund_moment.date)?, &a.rate)
                    .attrs(VatEventAttrs {
                        vat_rate: VatEventAttrs::rate_of(&a.rate)?,
                        doc_type: Some(doc_type.clone()),
                        buyer_supply: Some(true),
                        ..VatEventAttrs::default()
                    })
                    .movement(),
            );
            slot.2.add_movement(1, a.rate.clone(), a.gross, a.vat);
            slot.1.entry(
                acc::entry(acc::TAX_LIABILITIES.with(parties), acc::TAXES.with(tax), a.vat)
                    .content(format!(
                        "ПДВ: аванс постачання покупця — повернення товарів постачальнику {ret_label} за ПН, складеною понад 1095 днів тому (п. 187.1 «а», п. 192.1 абз. 2 ПКУ)"
                    )),
            );
            slot.2
                .add_entry(acc::TAX_LIABILITIES.code(), acc::TAXES.code(), a.vat);
            // The return: its liability was the advance's.
            let slot = want
                .entry(a.ret)
                .or_insert_with(|| (a.ret_moment, MovementSet::new(), Rows::default()));
            slot.1.entry(
                acc::entry(acc::TAXES.with(tax), acc::TAX_LIABILITIES.with(parties), a.vat)
                    .content(
                        "ПДВ: зобов'язання постачання покупця виникли раніше — на дату повернення коштів постачальником (п. 187.1 «а» ПКУ)".to_string(),
                    ),
            );
            slot.2
                .add_entry(acc::TAXES.code(), acc::TAX_LIABILITIES.code(), a.vat);
        }
    }
    // What is written now, by recorder.
    let mut have: BTreeMap<Id, Rows> = BTreeMap::new();
    if let (Some(cp), Some(contract)) = (key.counterparty, key.contract) {
        for m in read.movements(
            &MovementQuery::new(EVENTS, *org).filter(
                DimFilter::new()
                    .eq("counterparty", cp.to_string())
                    .eq("contract", contract.to_string()),
            ),
        )? {
            if m.source != CODE {
                continue;
            }
            let e = VatEventRecord::from_movement(&m)?;
            let rate = rate_of(&history, &m, e.rate_bp)?;
            have.entry(m.recorder_id).or_default().add_movement(
                m.sign,
                rate,
                e.amount_with_vat,
                e.vat_amount,
            );
        }
    }
    for e in read.gl_entries(&EntryQuery {
        org: Some(*org),
        account: Some(acc::TAX_LIABILITIES.code().into()),
        sub_filter: [
            key.counterparty.map(|i| i.to_string()),
            key.contract.map(|i| i.to_string()),
            None,
        ],
        source: Some(CODE.into()),
        ..Default::default()
    })? {
        let dr = if e.entry.dr.starts_with(acc::TAX_LIABILITIES.code()) {
            acc::TAX_LIABILITIES.code()
        } else {
            acc::TAXES.code()
        };
        let cr = if dr == acc::TAXES.code() {
            acc::TAX_LIABILITIES.code()
        } else {
            acc::TAXES.code()
        };
        have.entry(e.recorder_id)
            .or_default()
            .add_entry(dr, cr, e.entry.amount);
    }
    let recorders: BTreeSet<Id> = have.keys().chain(want.keys()).copied().collect();
    for id in recorders {
        let wanted = want.get(&id).map(|w| &w.2);
        if have.get(&id) == wanted || (wanted.is_none() && have.get(&id) == Some(&Rows::default()))
        {
            continue;
        }
        if have.contains_key(&id) {
            tx.delete_movements(&id, None)?;
            tx.delete_gl_entries(&id, None)?;
        }
        let Some((moment, set, _)) = want.remove(&id) else {
            continue;
        };
        let Some(doc) = tx.document_opt(&id)? else {
            continue;
        };
        tx.write_movements(&Recorder::of(&doc).at(moment), set)?;
    }
    Ok(())
}
