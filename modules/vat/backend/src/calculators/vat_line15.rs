//! Calculator `vat.line15`: books the entry of the accountant's statement (бухгалтерська довідка)
//! for line 15 of the VAT return, Дт 644 Кт 641 on the last day of the month of the return, per
//! contract, for the VAT of line 15 ([`crate::vat_return::queries::declaration::line15`]). It also
//! books the red storno of the entry Дт 644 Кт 641 of a decreasing adjustment registered later,
//! whose decrease line 15 has already made.
//!
//! **Basis.** Line 15 reduces the tax credit of the month of the return or of the refund (ПКУ
//! пп. «б» пп. 192.1.1; Порядок № 21 розд. V п. 4 пп. 4) on the basis of the accountant's statement
//! (ЗІР 101.13 № 43615, графа 3.4 of table 2.2 of Д1). The tax is accrued in that month (Інструкція
//! № 291, субрахунок 641: податки, «які нараховуються»; субрахунок 644: the VAT by which the
//! enterprise has the right to reduce its liabilities), and the statement is the primary document
//! of the entry (Закон № 996-XIV ст. 4: нарахування, повне висвітлення; ст. 9). Without this entry,
//! Дт 644 Кт 641 would come only with the registration of the supplier's adjustment; without an
//! adjustment (a tax invoice older than 1095 days, п. 192.1 абз. 2 ПКУ, or one the supplier never
//! made), Кт 644 and a Дт 641 that the budget knows nothing about would remain forever.
//!
//! **Why a calculator.** Line 15 of a month is known only at the end of the month (an adjustment
//! registered within it moves the return to line 14) and depends only on the registers `vat_events`
//! (the first event of purchases: returns, refunds) and `vat.invoices` (the registered credit). So
//! a calculator keeps the entry equal to the line whatever is entered, changed or unposted, and the
//! VAT return agrees with 641 in every month without waiting for the month closing. The entry is
//! written on the latest return or refund of the month that the line covers (the document the
//! statement is drawn up for; its date goes into графа 3.4), and the storno on the adjustment.
//!
//! **A refund of a prepayment past the term** (the option `SELF_INVOICE`). The part of the refund
//! that the liabilities by the mechanism of п. 198.5 ПКУ compensate is not part of line 15. Its
//! entry Дт 644 Кт 641 is the liability of the month's consolidated tax invoice «на себе», which
//! books nothing itself. The calculator writes this entry too, on the refund, on the last day of
//! the month ([`SELF_INVOICE_LINE`]): the same balance of 644, now by the liability of line 4.1.

use std::collections::{BTreeMap, BTreeSet};

use engine::acc;
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};

use crate::invoices::documents::common::vat_tax_ref;
use crate::invoices::documents::incoming_tax_adjustment::IncomingTaxAdjustmentHeader;
use crate::invoices::queries::first_event::{ContractKey, EVENTS};
use crate::model::rates::ua_date;
use crate::registers::vat_invoices::{InvoiceDirection, REGISTER};
use crate::vat_return::queries::declaration::line15;

/// Source code of the calculator's entries.
pub const CODE: &str = "vat.line15";

/// Line number of the statement entry on its recorder (a return or a refund).
const STATEMENT_LINE: i64 = 1;
/// Line number of the storno on a registered adjustment.
const STORNO_LINE: i64 = 2;
/// Line number of the liabilities by the mechanism of п. 198.5 ПКУ on a refund of a prepayment past
/// the term ([`line15::SelfInvoiced`]): here Дт 644 Кт 641 is a liability of line 4.1, not a
/// decrease of the credit (`vat.declaration_matches_ledger` reads it that way).
pub const SELF_INVOICE_LINE: i64 = 3;

/// Line number of the statement on a receipt that took an advance at a rate other than that of its
/// goods ([`line15::ReturnCredit::nomenclature`]).
const NOMENCLATURE_LINE: i64 = 4;

/// The accounts the calculator writes: Дт 644 Кт 641.
const ACCOUNTS: &[&str] = &[acc::TAXES.code(), acc::TAX_CREDIT.code()];

/// See the module documentation.
pub struct Line15Calculator;

/// One entry of the calculator as compared: `(recorder, line) → (moment, amount, content)`.
type Want = BTreeMap<(Id, i64), (Moment, Amount, String)>;

impl Calculator for Line15Calculator {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> Option<&str> {
        Some("Бухгалтерська довідка до рядка 15 декларації з ПДВ")
    }

    fn watches(&self) -> &[&str] {
        &[EVENTS, REGISTER]
    }

    /// What it reads besides the books (`Calculator::reads`): the classes of data its runs read,
    /// checked on each run. These are the supplier (a payer of VAT, a nonresident) and the contract
    /// of the key, the policy option on a refund past the term, and whatever the documents of the
    /// key name.
    fn reads(&self) -> engine::Reads {
        engine::Reads {
            info: &["accounting_policy"],
            cards: &["contract", "counterparty"],
            posted_cards: &["currency", "item", "tax"],
            tables: &[],
            document_tables: &[],
        }
    }

    /// The credit of the incoming tax invoices on the dates of the first event (`vat.invoices`)
    /// is read here.
    fn after(&self) -> &[&'static str] {
        &[super::vat_input_credit::CODE]
    }

    fn writes(&self) -> Writes {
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
        _from: Moment,
    ) -> Result<()> {
        // Both registers have (counterparty, contract, direction, …) as their first dimensions.
        let contracts: BTreeSet<ContractKey> = keys
            .iter()
            .filter(|k| k.register == EVENTS || k.register == REGISTER)
            // `VatDirection::In` and `InvoiceDirection::In` are both `IN`
            .filter(|k| k.dim(2) == Some(InvoiceDirection::In.code()))
            .map(|k| ContractKey::stored(k.dim(0), k.dim(1)))
            .collect::<Result<_>>()?;
        for key in contracts {
            sync(tx, org, key)?;
        }
        Ok(())
    }
}

/// The entries the statements of line 15 of a contract and the storno of the adjustments it
/// repeats give.
fn wanted(ctx: &dyn PostingReads, org: &Id, key: ContractKey) -> Result<Want> {
    let mut want = Want::new();
    for (period, r) in line15::contract_lines(ctx, org, key)? {
        if r.vat.is_positive()
            && let Some(m) = r.moves.last()
        {
            want.insert(
                (m.recorder, STATEMENT_LINE),
                (
                    Moment::end_of(period.last_day()),
                    r.vat,
                    format!(
                        "ПДВ: зменшення податкового кредиту рядком 15 декларації за {} — бухгалтерська довідка (пп. «б» пп. 192.1.1 ПКУ)",
                        period.label_ua()
                    ),
                ),
            );
        }
        // The liabilities of п. 198.5 ПКУ of the refunds past the term, on the latest.
        if let Some(last) = r.self_invoice.iter().max_by_key(|p| p.on)
            && r.self_vat().is_positive()
        {
            want.insert(
                (last.recorder, SELF_INVOICE_LINE),
                (
                    Moment::end_of(period.last_day()),
                    r.self_vat(),
                    format!(
                        "ПДВ: податкові зобов'язання за механізмом п. 198.5 ПКУ за {} — повернення передоплати за ПН, складеною понад 1095 днів тому (зведена ПН «на себе», тип причини 13; ЗІР 101.15 № 41571)",
                        period.label_ua()
                    ),
                ),
            );
        }
        // A change of the nomenclature of an advance without the supplier's registered adjustment
        // goes on the receipt.
        let mut by_receipt: BTreeMap<Id, Amount> = BTreeMap::new();
        for d in &r.nomenclature {
            *by_receipt.entry(d.receipt).or_default() += d.vat;
        }
        for (receipt, vat) in by_receipt {
            want.insert(
                (receipt, NOMENCLATURE_LINE),
                (
                    Moment::end_of(period.last_day()),
                    vat,
                    format!(
                        "ПДВ: зменшення податкового кредиту рядком 15 декларації за {} — зміна номенклатури після авансу, розрахунок коригування постачальника не зареєстровано, бухгалтерська довідка (пп. «б» пп. 192.1.1 ПКУ)",
                        period.label_ua()
                    ),
                ),
            );
        }
        for (adjustment, _, vat) in &r.excluded {
            if vat.is_zero() {
                continue;
            }
            let Some(doc) = ctx.document_opt(adjustment)? else {
                continue;
            };
            // Required by a posted registration (`validate`).
            let number = doc
                .header
                .read_req(IncomingTaxAdjustmentHeader::F.supplier_number)?;
            // An adjustment is excluded only when it repeats an earlier line 15.
            let Some(reduced_in) = r.reduced_in else {
                return Err(Error::internal(format!(
                    "рядок 15: розрахунок коригування {} виключено без періоду рядка 15, який він повторює",
                    doc.number
                )));
            };
            want.insert(
                (doc.id, STORNO_LINE),
                (
                    doc.moment(),
                    -*vat,
                    format!(
                        "ПДВ: сторно — кредит за РК № {number} від {} уже зменшено рядком 15 декларації за {} (бухгалтерська довідка)",
                        ua_date(doc.date),
                        reduced_in.label_ua()
                    ),
                ),
            );
        }
    }
    Ok(want)
}

/// Whether the purchases of a contract have anything that line 15 is about: a return to the
/// supplier, a refund of money, or an advance paid while the contract's advances and receipts bear
/// more than one rate. Only then may a receipt take the advance at another rate and change the
/// nomenclature of its tax invoice (a lot has the rate of the payment, and a receipt takes lots at
/// its own rate; both rates come from `attrs.vatRate`, else from the basis points,
/// `engine::vat::advance_lots`). This cheap test runs before the walk for every contract whose
/// events change, so a contract paid in advance at one rate is not walked.
fn has_decrease(ctx: &dyn PostingReads, org: &Id, key: ContractKey) -> Result<bool> {
    use engine::accounting::registers::vat_events::VatEventKind;
    let of = |event: &str| -> Result<Vec<StoredMovement>> {
        ctx.movements(
            &MovementQuery::new(EVENTS, *org).filter(
                DimFilter::new()
                    .eq_opt("counterparty", key.counterparty)
                    .eq_opt("contract", key.contract)
                    .eq("direction", InvoiceDirection::In.code())
                    .eq("event", event),
            ),
        )
    };
    if !of("RETURN")?.is_empty() {
        return Ok(true);
    }
    let payments = of("PAYMENT")?;
    // a refund
    if payments.iter().any(|m| m.sign < 0) {
        return Ok(true);
    }
    if payments.is_empty() {
        return Ok(false);
    }
    // Collects the rates of the advances and of the receipts (an increase of the price is a receipt
    // of the increase, `first_event::EventKind::of`); an advance without a known rate changes
    // nothing.
    let mut rates: BTreeSet<line15::EventRate> = BTreeSet::new();
    for m in &payments {
        let rate = line15::event_rate(m)?;
        if rate != (0, None) {
            rates.insert(rate);
        }
    }
    if rates.is_empty() {
        return Ok(false);
    }
    for kind in [VatEventKind::Shipment, VatEventKind::PriceIncrease] {
        for m in of(kind.code())?.iter().filter(|m| m.sign > 0) {
            rates.insert(line15::event_rate(m)?);
            if rates.len() > 1 {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The id of a subconto as the entries store it.
fn sub(id: Option<Id>) -> Option<String> {
    id.map(|i| i.to_string())
}

/// Updates the calculator's entries for a contract to match its line 15.
fn sync(tx: &mut DerivedTx<'_, '_>, org: &Id, key: ContractKey) -> Result<()> {
    let decreases = has_decrease(&tx.read(), org, key)?;
    let want = if decreases {
        wanted(&tx.read(), org, key)?
    } else {
        Want::new()
    };
    let mut have: Want = Want::new();
    for e in tx.gl_entries(&EntryQuery {
        org: Some(*org),
        account: Some(acc::TAX_CREDIT.code().into()),
        sub_filter: [sub(key.counterparty), sub(key.contract), None],
        source: Some(CODE.into()),
        ..Default::default()
    })? {
        have.insert(
            (e.recorder_id, e.line_no),
            (e.moment, e.entry.amount, e.entry.content.clone()),
        );
    }
    if have == want {
        return Ok(());
    }
    for (slot, row) in &have {
        if want.get(slot) != Some(row) {
            tx.delete_gl_entries(&slot.0, Some(slot.1))?;
        }
    }
    let tax = Some(vat_tax_ref(&tx.read())?);
    for ((recorder, line), (moment, amount, content)) in want {
        if have.get(&(recorder, line)) == Some(&(moment, amount, content.clone())) {
            continue;
        }
        let Some(doc) = tx.document_opt(&recorder)? else {
            continue;
        };
        let mut set = MovementSet::new();
        set.entry(
            acc::entry(
                acc::TAX_CREDIT.with((key.counterparty.map(Ref::new), key.contract.map(Ref::new))),
                acc::TAXES.with(tax),
                amount,
            )
            .content(content)
            .at(moment)
            .line(line),
        );
        tx.write_movements(&Recorder::of(&doc), set)?;
    }
    Ok(())
}
