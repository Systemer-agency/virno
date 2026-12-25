//! Decides whether money paid under a contract is a first event for VAT, and of which direction.
//! Every document that moves money on the settlements of a contract gets this one answer (tr-c-01):
//! «Оплата від покупця», «Оплата постачальнику», their refunds, «Інше надходження» / «Інше
//! списання» on the account of the settlements of a contract, the first-event state of the opening
//! balances, and the rule `engine.contract_payments_have_vat_events` that checks the documents
//! against it.
//!
//! It is never one for an organization that is not a VAT payer on the date, or when the payments of
//! the contract are outside the first event ([`payments_outside_first_event`]: an export contract,
//! where an advance for goods that are exported changes no liabilities (п. 187.11 ПКУ), since the
//! liability arises on the date of the customs declaration (п. 187.1, пп. 195.1.1); a contract «без
//! ПДВ», where there is no VAT; services supplied abroad, which are not an object; a nonresident
//! supplier, which is not a VAT payer in Ukraine). The mode of the contract decides, not the
//! residence of the buyer: an advance of a nonresident for goods supplied in Ukraine or for
//! services with the place of supply in Ukraine is a first event, like that of a resident.
//! Otherwise:
//!
//! * **customers** (п. 187.1 «а» ПКУ — «дата зарахування коштів від покупця/замовника на рахунок
//!   платника податку … як оплата товарів/послуг, що підлягають постачанню»): the event `OUT`;
//! * **suppliers** (п. 198.2 ПКУ — «дата списання коштів з банківського рахунку платника податку в
//!   оплату товарів/послуг»): the event `IN` when the supplier is a VAT payer on the date of the
//!   payment.
//!
//! A refund of such a payment is the same event as an expense (`sign = −1`): it lowers the payments
//! of the contract, and `mod-vat` recalculates the first-event cover ([`super::cover`]).
//!
//! **The VAT of a payment for goods named by a document** ([`paid_base`], [`goods_lines`],
//! [`vat_by_rates`]). A payment has no rates of its own: the VAT of the first event of a payment
//! for an invoice or a sale is that of the goods paid for, at their rates (п. 187.1 «а», 193.1 ПКУ;
//! п. 16 Порядку № 1307 — the rate and the VAT of every item): 1 070,00 for goods at 7 % is
//! 1 000,00 + 70,00, not 1 070 × 20 / 120 = 178,33. One definition serves every reader: the header
//! of the money document (`Ставка ПДВ`, `У т.ч. ПДВ`), its entries (Дт 643 Кт 641 of the advance),
//! its `vat_events` movements, the settlements and the tax invoice on the advance (`mod-vat`). The
//! same applies to a payment to a supplier «на підставі» its receipt and to a refund of an advance,
//! which takes the rates of the advance refunded ([`advance_lines`]).

use kernel::{Amount, Date, Decimal, Id, MomentBound};

use super::rates::VAT_NOT_OBJECT;
use super::{IN, OUT};
use crate::accounting::caps::Cap;
use crate::accounting::catalogs::counterparty_vat_payer_on;
use crate::accounting::chart::acc::Item;
use crate::accounting::registers::vat_events::VatEventKind;
use crate::accounting::settlements::{PositionPart, Side};
use crate::document::Document;
use crate::error::Result;
use crate::fields::{Fields, Row};
use crate::platform::catalog::CatalogItem;
use crate::platform::ledger::registers::{Exclude, StoredMovement};
use crate::posting::PostingReads;
use crate::tax_profile::TaxProfileReadExt;
use crate::typed::Kind;
use crate::typed::TypedRow;

/// What the money pays for, by rate: `(rate code, weight)` lines of the goods of a document, the
/// open advance or the open debt of a contract ([`vat_by_rates`] splits an amount by them).
pub type RateLines = Vec<(String, Decimal)>;

/// Returns the document whose goods a payment of `counterparty` on `side` pays for.
///
/// * For a customer (`Side::Customer`): the invoice for payment that the payment names (a header
///   field referring to a document type with `Cap::InvoiceForPayment`: «Рахунок» of a receipt,
///   filled «на підставі» or by the bank statement), or else the document the payment is entered
///   «на підставі», when it is an invoice for payment or a sale to a customer
///   (`Cap::Supply(Customer)`).
/// * For a supplier (`Side::Supplier`): the receipt from the supplier that the payment is entered
///   «на підставі» (`Cap::Supply(Supplier)`: «Надходження товарів», of fixed assets). The «У т.ч.
///   ПДВ» of the payment is the VAT of the goods paid for (п. 193.1, 198.3 ПКУ), while the tax
///   credit itself comes from the supplier's tax invoice (п. 198.6).
///
/// Only a document of the same counterparty counts (the rate of an invoice to another buyer must
/// not give the VAT of the payer's advance; the side of the document is the side of its base).
pub fn paid_base(
    ctx: &dyn crate::posting::BoundedReads,
    payment: &Document,
    side: Side,
    counterparty: &Id,
) -> Result<Option<Document>> {
    let app = ctx.app();
    let named = if side == Side::Customer {
        let invoices = app.documents_with(Cap::InvoiceForPayment);
        app.document_meta(&payment.doc_type)
            .into_iter()
            .flat_map(|m| m.fields.iter())
            .filter(|f| {
                f.ref_type
                    .as_deref()
                    .is_some_and(|t| invoices.iter().any(|i| i == t))
            })
            .map(|f| payment.header.get_id(&f.name))
            .find_map(|r| r.transpose())
            .transpose()?
    } else {
        None
    };
    for id in [named, payment.based_on].into_iter().flatten() {
        let Some(base) = ctx.document_opt(&id)? else {
            continue;
        };
        let pays = match side {
            Side::Customer => {
                app.document_has(&base.doc_type, Cap::InvoiceForPayment)
                    || app.document_has(&base.doc_type, Cap::Supply(Side::Customer))
            }
            Side::Supplier => app.document_has(&base.doc_type, Cap::Supply(Side::Supplier)),
        };
        // Takes the deal party of a base from another module by its role.
        if pays && crate::document::party::deal_party_id(app, &base)? == Some(*counterparty) {
            return Ok(Some(base));
        }
    }
    Ok(None)
}

/// Returns the rate code of a `vat_events` movement: `attrs.vatRate` when the producer wrote a
/// known code (it tells the zero rates and `EXEMPT` apart), or else by `rateBp`, or else from its
/// amounts ([`super::VatRates::undeclared_code`]). This is how `mod-vat` decodes the first event.
fn event_rate(rates: &super::VatRates, m: &StoredMovement) -> Result<String> {
    let declared = m
        .attrs_as::<super::attrs::VatEventAttrs>()?
        .vat_rate
        .filter(|r| super::rates::is_known_rate(r.code()));
    if let Some(rate) = declared {
        return Ok(rate.code().to_string());
    }
    rates
        .undeclared_code(
            m.row.int(
                crate::accounting::registers::vat_events::VatEventRecord::F
                    .rate_bp
                    .name(),
            )?,
            m.row.amount(
                crate::accounting::registers::vat_events::VatEventRecord::F
                    .amount_with_vat
                    .name(),
            )?,
            m.row.amount(
                crate::accounting::registers::vat_events::VatEventRecord::F
                    .vat_amount
                    .name(),
            )?,
        )
        .map(str::to_string)
}

/// Returns the open advance of a contract by rate before `before`, as `(rate code, amount)` lines
/// for [`vat_by_rates`]: this is what a refund of the advance gives back (п. 192.1 ПКУ: the refund
/// adjusts the liabilities of the tax invoice on the advance, at its rates; on 643, the VAT of the
/// advances received). It reads the `vat_events` of `direction` (`OUT` for the advances of a buyer,
/// `IN` for ours to a supplier): for every rate, the payments less the refunds above the shipments
/// less the returns of that rate. A rate whose shipments reached its payments has no advance. For
/// example, with 1 070,00 paid for goods at 7 % and nothing shipped there is one 7 % line: a refund
/// of 535,00 is 535 × 7 / 107 = 35,00, not 535 × 20 / 120 = 89,17. A mixed advance is refunded in
/// proportion to its rates, as a payment is split (**unverified**: the parties may agree on which
/// goods are refused). The result is empty when the events show no advance (the caller keeps the
/// rate of the document).
pub fn advance_lines(
    ctx: &dyn crate::posting::BoundedReads,
    rates: &super::VatRates,
    q: &PaymentQuery<'_>,
    contract: &Id,
) -> Result<RateLines> {
    Ok(by_rate(ctx, rates, q, contract)?
        .into_iter()
        .filter_map(|(rate, (paid, shipped))| {
            let open = paid - shipped;
            (open.is_positive() && rate != VAT_NOT_OBJECT).then(|| (rate, open.decimal()))
        })
        .collect())
}

/// Returns the open debt of a contract by rate before `before`, as `(rate code, amount)` lines for
/// [`vat_by_rates`], mirroring [`advance_lines`]: for every rate, the shipments less the returns
/// above the payments of that rate. This is what a payment that settles the debt pays for when it
/// names no document. For example, for a sale of 43 200,00 at 20 % and 21 400,00 at 7 %, paid
/// 20 000,00 without «на підставі», the VAT is 2 662,54, not 20 000 / 6 = 3 333,33 (п. 187.1, 193.1
/// ПКУ). The result is empty when the events show no debt (a debt that the first event never saw:
/// the shipment was before the organization became a VAT payer or before the books).
pub fn debt_lines(
    ctx: &dyn crate::posting::BoundedReads,
    rates: &super::VatRates,
    q: &PaymentQuery<'_>,
    contract: &Id,
) -> Result<RateLines> {
    Ok(by_rate(ctx, rates, q, contract)?
        .into_iter()
        .filter_map(|(rate, (paid, shipped))| {
            let open = shipped - paid;
            (open.is_positive() && rate != VAT_NOT_OBJECT).then(|| (rate, open.decimal()))
        })
        .collect())
}

/// Returns the direction of the `vat_events` of a contract on `side`: [`OUT`] for the liabilities
/// of a customer's contract, [`IN`] for the tax credit of a supplier's.
fn direction_of(side: Side) -> &'static str {
    match side {
        Side::Customer => OUT,
        Side::Supplier => IN,
    }
}

/// Returns the payments and the shipments of `contract` with the party of `q` by rate before
/// `q.before` (signed amounts with VAT over the `vat_events` of the direction of `q.side`):
/// `rate → (payments, shipments)`. It leaves out the events of `q.payment`, the money document that
/// asks: a payment saved again with a later date must not count its own posted event as a payment
/// of the contract, or its debt «disappears» and the header takes the whole amount as an advance
/// (the same rule as for the balance of the settlements, `PostingReads::balance_total_excluding` in
/// [`resolve`]).
fn by_rate(
    ctx: &dyn crate::posting::BoundedReads,
    rates: &super::VatRates,
    q: &PaymentQuery<'_>,
    contract: &Id,
) -> Result<std::collections::BTreeMap<String, (Amount, Amount)>> {
    // The counterparty is the first dimension of `vat_events`: a bounded read of one key.
    let movements = ctx.key_movements(
        super::VAT_EVENTS,
        &q.payment.org,
        &crate::registers::RegKey::of(q.counterparty)
            .eq("contract", contract)
            .eq("direction", direction_of(q.side)),
        None,
        Some(q.before),
    )?;
    // Money referred to an invoice for payment settles the supplies of that invoice (a payment) or
    // returns the advance of the invoice and the money paid without one (a refund), so only their
    // events count (`crate::accounting::settlements::invoice`).
    let invoice = match q.side {
        Side::Customer => crate::accounting::settlements::invoice_key(
            ctx,
            q.payment,
            crate::typed::Ref::new(q.counterparty),
        )?,
        Side::Supplier => crate::accounting::settlements::DealKey::Contract,
    };
    let dim = crate::accounting::settlements::invoice::dim();
    let movements: Vec<StoredMovement> = match invoice {
        crate::accounting::settlements::DealKey::Contract => movements,
        // The keys the money reaches: for a payment, its deal; for a refund, the advance of its
        // deal and the money paid without an invoice.
        key @ (crate::accounting::settlements::DealKey::Unassigned
        | crate::accounting::settlements::DealKey::Invoice(_)) => {
            let reached = key.reach(q.refund, std::iter::empty());
            let mut kept = Vec::new();
            for m in movements {
                if reached.contains(&m.row.dim_id(dim)?) {
                    kept.push(m);
                }
            }
            kept
        }
    };
    // Rate → (payments, shipments), signed amounts with VAT.
    let mut by_rate: std::collections::BTreeMap<String, (Amount, Amount)> = Default::default();
    for m in movements
        .into_iter()
        .filter(|m| m.recorder_id != q.payment.id)
    {
        let value = m
            .row
            .amount(
                crate::accounting::registers::vat_events::VatEventRecord::F
                    .amount_with_vat
                    .name(),
            )?
            .abs();
        let signed = if m.sign < 0 { -value } else { value };
        let entry = by_rate.entry(event_rate(rates, &m)?).or_default();
        match m.row.dim("event").and_then(VatEventKind::parse) {
            // The money that a payment agent credited is the buyer's payment; what the agent still
            // holds is not a payment yet.
            Some(VatEventKind::Payment | VatEventKind::AgentCredit) => entry.0 += signed,
            Some(VatEventKind::Shipment | VatEventKind::PriceIncrease) => entry.1 += signed,
            Some(VatEventKind::Return) => entry.1 -= value,
            // The special events and the codes the core does not know are no payment or shipment of
            // the contract.
            Some(
                VatEventKind::MinBase
                | VatEventKind::Conditional
                | VatEventKind::NotObject
                | VatEventKind::NotObjectUse
                | VatEventKind::PartialUse
                | VatEventKind::ExemptUse
                | VatEventKind::AssetLiquidation
                | VatEventKind::DocumentCredit
                | VatEventKind::PayableWriteOff
                | VatEventKind::AgentHeld,
            )
            | None => {}
        }
    }
    Ok(by_rate)
}

/// Returns the weight of an item row of a document among its rows: its total with VAT, or else its
/// amount, or else price × quantity, or else one.
///
/// `on_top` is the rate of the row, used when the weight must be the amount with VAT before the VAT
/// is rounded: a row whose price is without VAT (its total is its amount plus its VAT) weighs its
/// amount × (1 + rate). The tax invoice of a document in a foreign currency distributes the hryvnia
/// amount of the event by this weight. Otherwise, since the VAT of a rate in the currency is
/// distributed over the rows by the kopeck, the totals of three rows of 10,03 USD (12,04, 12,04,
/// 12,03) would move a kopeck of the currency (0,41 грн at 41,2345) between their bases.
///
/// A blank field of the row is zero. A damaged one is an error that names it, so a row never weighs
/// as if it had no price, which would move the hryvnia amount of the event to the other rows.
pub fn row_weight(r: &Row, on_top: Option<kernel::Percent>) -> Result<Decimal> {
    let price = r.get_price("price")?;
    let qty = r.get_qty("qty")?;
    let total = r.get_amount("total")?;
    let amount = r.get_amount("amount")?;
    if let Some(rate) = on_top
        && amount.is_positive()
        && total != amount
    {
        return Ok(amount.decimal() + amount.decimal() * rate.fraction());
    }
    Ok([total, amount, price * qty]
        .into_iter()
        .find(|a| a.is_positive())
        .map(|a| a.decimal())
        // saturate: no coefficient: the whole amount
        .unwrap_or(Decimal::ONE))
}

/// Returns the rate of an item row: its own `vatRate`, or else the rate of the card of its item
/// ([`super::supply::card_rate`]: a damaged code is an error that names the card), or else
/// `default`, which is the basic rate on the date ([`super::item_rate`]) or the rate of the event
/// that a tax invoice is built for.
pub fn row_rate(r: &Row, item: &CatalogItem, default: &str) -> Result<String> {
    let own = r.text_of("vatRate", "Ставка ПДВ")?;
    if !own.is_empty() {
        return Ok(own);
    }
    Ok(match super::supply::card_rate(item)? {
        Some(rate) => rate.code().to_string(),
        None => default.to_string(),
    })
}

/// Returns the goods of a document as `(rate code, weight)`, one per item row of any table (a row
/// with an `item` from the catalog «Номенклатура»): what a payment for the document pays for. A row
/// that is not an object of VAT is left out (ст. 196, п. 201.1 ПКУ: no tax invoice, no first
/// event).
pub fn goods_lines(ctx: &dyn crate::posting::BoundedReads, doc: &Document) -> Result<RateLines> {
    // A row whose item has no rate takes the basic rate on the date of the document (пп. «а»
    // п. 193.1 ПКУ, [`super::item_rate`]).
    let rates = super::VatRates::on(ctx, doc.date)?;
    let standard = rates.standard()?.code();
    let mut out = Vec::new();
    for rows in doc.tables.values() {
        for r in rows {
            if r.text_of("vatRate", "Ставка ПДВ")? == VAT_NOT_OBJECT {
                continue;
            }
            let Some(item_id) = r.get_id("item")? else {
                continue;
            };
            let Some(item) = ctx.catalog_item_opt(&item_id)? else {
                continue;
            };
            if item.catalog_type != Item::CODE {
                continue;
            }
            out.push((row_rate(r, &item, standard)?, row_weight(r, None)?));
        }
    }
    Ok(out)
}

/// One rate of a payment split by the goods it pays for: the part of the payment and its VAT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RatePart {
    pub rate: String,
    pub gross: Amount,
    pub vat: Amount,
}

/// Splits by rate the amount `amount` paid for the goods `lines` ([`goods_lines`]): the amount is
/// allocated over the rows in proportion to their weights, the shares of each rate are summed, and
/// the VAT is taken from each sum by the rate (`gross × rate / (1 + rate)`). The tax invoice on the
/// advance (`mod-vat`) uses the same arithmetic, so the liability on 641 and the tax invoice agree
/// to the kopeck. The rates come in the order of their codes; no lines give an empty result.
pub fn vat_by_rates(
    rates: &super::VatRates,
    lines: &[(String, Decimal)],
    amount: Amount,
) -> Vec<RatePart> {
    if lines.is_empty() {
        return Vec::new();
    }
    let weights: Vec<Decimal> = lines.iter().map(|(_, w)| *w).collect();
    let shares = Amount::allocate(amount, &weights).unwrap_or_else(|_| {
        let mut v = vec![Amount::ZERO; lines.len()];
        v[0] = amount;
        v
    });
    let mut by_rate: std::collections::BTreeMap<&str, Amount> = Default::default();
    for ((rate, _), share) in lines.iter().zip(shares) {
        *by_rate.entry(rate.as_str()).or_default() += share;
    }
    by_rate
        .into_iter()
        .map(|(rate, gross)| RatePart {
            rate: rate.to_string(),
            gross,
            vat: super::math::in_gross(rates, gross, rate),
        })
        .collect()
}

/// The rate a document shows for a payment split by rates ([`vat_by_rates`]): the rate with VAT
/// of the largest part (the first of equal ones), else the rate of the largest part.
pub fn main_rate(parts: &[RatePart]) -> Option<&str> {
    let largest = |taxed: bool| {
        parts
            .iter()
            .filter(|p| !taxed || super::math::is_taxed(&p.rate))
            .fold(None::<&RatePart>, |best, p| match best {
                Some(b) if b.gross >= p.gross => Some(b),
                _ => Some(p),
            })
    };
    largest(true)
        .or_else(|| largest(false))
        .map(|p| p.rate.as_str())
}

/// The source of the lines for the VAT of a payment ([`resolve`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaidSource {
    /// The goods of a document the payment names or is entered «на підставі» (its id).
    Goods(Id),
    /// The open advance of the contract, which a refund gives back.
    Advance,
    /// The open debt of the contract, which a payment that names no document settles first (at its
    /// rates, and without VAT for the debt that the first event never saw); the rest is an advance
    /// at the rate of the payment.
    Debt,
    /// The regime puts no VAT in the money (the first step of [`resolve`]): the organization is not
    /// a VAT payer on the date of the payment, or the payments of the contract are never a first
    /// event (an export contract, a contract «без ПДВ», services supplied abroad, a nonresident
    /// supplier). The regime sets the rate code.
    Untaxed,
}

/// The input of [`resolve`]: the money document, the side, the party and whether it is a refund.
pub struct PaymentQuery<'a> {
    pub payment: &'a Document,
    pub side: Side,
    pub counterparty: Id,
    pub contract: Option<Id>,
    pub refund: bool,
    /// The state of the contract is read as of before this moment (its day for a draft).
    pub before: MomentBound,
    /// The rate of the payment itself, that is, of the part above the debt (an advance): the
    /// accountant's or the default one, never the rate of the debt.
    pub rate: &'a str,
    /// The money is in a foreign currency (a currency holder): the debt of the settlements is in
    /// hryvnias and the amount of the payment is in its currency, so it keeps the rate of the
    /// document.
    pub foreign_holder: bool,
}

/// The VAT of a payment by rate, a value that witnesses the rule: only [`resolve`] creates it. It
/// is the single answer for the header of a money document («Ставка ПДВ», «У т.ч. ПДВ»), its
/// entries (Дт 643 Кт 641 of the advance), its `vat_events` movements, the VAT of the settlements
/// and the tax invoice on the advance, for the bank, the cash desk, a payment agent and the opening
/// balances alike.
#[derive(Debug, Clone, PartialEq)]
pub struct PaidVat {
    source: PaidSource,
    /// `(rate, weight)` of what is paid for: the goods, the advance refunded, the debt by events.
    lines: RateLines,
    /// [`PaidSource::Debt`]: the settlement debt of the contract that the payment settles first (gross), and its VAT.
    debt: (Amount, Amount),
    /// [`PaidSource::Debt`]: the part of [`Self::debt`] that the first event never saw, that is, the debt above the debt shown by the events (the shipment was before the organization became a VAT payer, п. 187.1, 201.1 ПКУ). It is paid first (it is the oldest), with the VAT the settlements hold for it, and it is no first event.
    unseen: Amount,
    /// The rate of the payment: the rate of the part above the debt.
    rate: String,
    rates: super::VatRates,
}

impl PaidVat {
    /// Where the lines come from.
    pub fn source(&self) -> PaidSource {
        self.source
    }

    /// The pieces of `amount`: the debt the first event never saw, the parts by the lines, the
    /// rest at the rate of the payment.
    fn pieces(&self, amount: Amount) -> (Option<RatePart>, Vec<RatePart>, Option<RatePart>) {
        match self.source {
            PaidSource::Untaxed => (
                None,
                vec![RatePart {
                    rate: self.rate.clone(),
                    gross: amount,
                    vat: Amount::ZERO,
                }],
                None,
            ),
            PaidSource::Goods(_) | PaidSource::Advance => {
                (None, vat_by_rates(&self.rates, &self.lines, amount), None)
            }
            PaidSource::Debt => {
                let (debt, debt_vat) = self.debt;
                let settled = amount.min_of(debt).max_of(Amount::ZERO);
                let unseen_paid = settled.min_of(self.unseen);
                let unseen = (!unseen_paid.is_zero()).then(|| {
                    // The VAT the settlements hold for the debt the events do not know.
                    let events_vat: Amount =
                        vat_by_rates(&self.rates, &self.lines, debt - self.unseen)
                            .iter()
                            .map(|p| p.vat)
                            .sum();
                    let vat = super::liability::share(
                        (debt_vat - events_vat).max_of(Amount::ZERO),
                        unseen_paid,
                        self.unseen,
                    );
                    // Without VAT this is the shipment of a seller who was not a VAT payer (the
                    // debt from before the registration, ст. 180, п. 201.1 ПКУ): no first event.
                    let rate = if vat.is_zero() {
                        super::treatment::VAT_NON_PAYER
                    } else {
                        self.rates
                            .undeclared_code(0, unseen_paid, vat)
                            // saturate: the VAT that the settlements hold for the unseen debt
                            // matches no rate on the date. The part is still no first event; the
                            // code only labels it in the hint.
                            .unwrap_or(super::treatment::VAT_EXEMPT)
                    };
                    RatePart {
                        rate: rate.to_string(),
                        gross: unseen_paid,
                        vat,
                    }
                });
                let seen = vat_by_rates(&self.rates, &self.lines, settled - unseen_paid);
                let rest = amount - settled;
                let rest = rest.is_positive().then(|| RatePart {
                    rate: self.rate.clone(),
                    gross: rest,
                    vat: super::math::in_gross(&self.rates, rest, &self.rate),
                });
                (unseen, seen, rest)
            }
        }
    }

    /// `amount` split by rate (the parts of one rate summed), in the order of the codes.
    pub fn parts(&self, amount: Amount) -> Vec<RatePart> {
        let (unseen, seen, rest) = self.pieces(amount);
        merge(unseen.into_iter().chain(seen).chain(rest))
    }

    /// Returns the parts of `amount` that are a first event under п. 187.1, 198.2 ПКУ (its
    /// `vat_events` movements), that is, without the debt the first event never saw. The parts come
    /// **in the order the money settles**: the debt by rate, then the part that bears the advance
    /// above the debt (merged with the debt at the same rate). The readers of the first event take
    /// the events of one payment part by part (the cover `vat::cover::walk`, the lots of the
    /// advance by rate `advance_lots`, the keys `settlements::invoice::key_cover_events`), and the
    /// advance must rise on the event of its own rate. Sorted by rate code, a payment of a debt at
    /// 7 % with an advance at 20 % would put the advance first («20» < «7»): it would pay the debt,
    /// and the advance would rise on the event of the debt, giving a lot at 7 % with 392,52 of VAT
    /// instead of 1 000,00 at 20 %.
    pub fn first_event_parts(&self, amount: Amount) -> Vec<RatePart> {
        let (_, seen, rest) = self.pieces(amount);
        let mut parts = merge(seen.into_iter());
        if let Some(rest) = rest {
            let advance = match parts.iter().position(|p| p.rate == rest.rate) {
                Some(i) => {
                    let mut p = parts.remove(i);
                    p.gross += rest.gross;
                    p.vat += rest.vat;
                    p
                }
                None => rest,
            };
            if !advance.gross.is_zero() {
                parts.push(advance);
            }
        }
        parts
    }

    /// Returns the part of `amount` that is no first event: the debt the first event never saw (the
    /// supplies before the registration as a VAT payer). Its payment writes no `vat_events`
    /// movement.
    pub fn outside_first_event(&self, amount: Amount) -> Amount {
        // saturate: without a piece of the debt that the first event never saw, nothing is outside
        // the first event.
        self.pieces(amount).0.map_or(Amount::ZERO, |p| p.gross)
    }

    pub fn vat(&self, amount: Amount) -> Amount {
        self.parts(amount).iter().map(|p| p.vat).sum()
    }

    /// Returns the VAT of the advance part `part` of a payment `total` (its tail above the debt).
    /// For the goods or the advance refunded it is taken at their rates; for a payment of the debt,
    /// at the rate of the payment.
    pub fn advance_vat(&self, total: Amount, part: Amount) -> Amount {
        if !part.is_positive() {
            return Amount::ZERO;
        }
        match self.source {
            PaidSource::Untaxed => Amount::ZERO,
            PaidSource::Goods(_) | PaidSource::Advance => {
                if part >= total {
                    self.vat(total)
                } else {
                    self.vat(part).min_of(self.vat(total))
                }
            }
            // saturate: if nothing is left above the debt, there is no advance part and so no VAT
            // of an advance
            PaidSource::Debt => self.pieces(total).2.map_or(Amount::ZERO, |r| {
                super::math::in_gross(&self.rates, part.min_of(r.gross), &self.rate)
            }),
        }
    }

    /// For [`PaidSource::Debt`], the part of `amount` above the debt: an advance at the rate of the
    /// payment (п. 187.1 «а» ПКУ: the rate of the goods that are to be supplied, not of the debt
    /// settled). `None` if there is no such part or the source is another one.
    pub fn above_debt(&self, amount: Amount) -> Option<RatePart> {
        match self.source {
            PaidSource::Debt => self.pieces(amount).2,
            PaidSource::Goods(_) | PaidSource::Advance | PaidSource::Untaxed => None,
        }
    }

    /// The rate shown in the header ([`main_rate`] of the parts of `amount`); if there is no part,
    /// the basic rate on the date.
    pub fn rate(&self, amount: Amount) -> Result<String> {
        Ok(match main_rate(&self.parts(amount)) {
            Some(code) => code.to_string(),
            None => self.rates.standard()?.code().to_string(),
        })
    }

    /// Whether `amount` bears more than one rate.
    pub fn mixed(&self, amount: Amount) -> bool {
        self.parts(amount).len() > 1
    }

    /// The VAT rates on the payment date.
    pub fn rates(&self) -> &super::VatRates {
        &self.rates
    }
}

/// The parts summed by rate, in the order of the codes, without zero ones.
fn merge(parts: impl Iterator<Item = RatePart>) -> Vec<RatePart> {
    let mut by: std::collections::BTreeMap<String, (Amount, Amount)> = Default::default();
    for p in parts {
        let e = by.entry(p.rate).or_default();
        e.0 += p.gross;
        e.1 += p.vat;
    }
    by.into_iter()
        .filter(|(_, (g, _))| !g.is_zero())
        .map(|(rate, (gross, vat))| RatePart { rate, gross, vat })
        .collect()
}

/// The VAT of a payment (the only way to a [`PaidVat`]): what the money pays for, in this order.
/// For a refund it is the advance of the contract ([`advance_lines`]); then the goods of the
/// document that the payment names or is entered «на підставі» ([`paid_base`], [`goods_lines`]);
/// then the open debt of the contract in the settlements ([`debt_lines`] by rate; the debt the
/// first event never saw is without VAT; the rest is an advance at the rate of the payment).
///
/// If the money pays for nothing of that, the result is `None`, an advance at the rate of the
/// payment, unless the program forces a rate without VAT (the organization or the supplier is not a
/// VAT payer, an export contract, «без ПДВ», services supplied abroad): then it is a [`PaidVat`]
/// from the source [`PaidSource::Untaxed`].
pub fn resolve(
    ctx: &dyn crate::posting::BoundedReads,
    q: &PaymentQuery<'_>,
) -> Result<Option<PaidVat>> {
    let doc = q.payment;
    let rates = super::VatRates::on(ctx, doc.date)?;
    // The rate is taken in the order «режим договору → оплачений документ → відкритий борг →
    // основна ставка». New money of a non-payer, or under a contract outside the first event, has
    // no VAT, and that is the rate of the part above the debt. What the money gives back (a
    // refunded advance) or settles (a debt) keeps the VAT it carries, whatever the regime on the
    // date (a service supplied with VAT under an export contract, a debt from the time when the
    // organization was a payer).
    let untaxed = untaxed_code(ctx, doc, q)?;
    let tail_rate = match untaxed {
        Some(code) => code,
        None => q.rate,
    };
    let make = |source, lines, debt, unseen, rates| PaidVat {
        source,
        lines,
        debt,
        unseen,
        rate: tail_rate.to_string(),
        rates,
    };
    // If nothing that the money pays for is found, it gets the rate of the payment, or no VAT if
    // the regime says so.
    let nothing = |rates| {
        untaxed.map(|code| PaidVat {
            source: PaidSource::Untaxed,
            lines: RateLines::new(),
            debt: (Amount::ZERO, Amount::ZERO),
            unseen: Amount::ZERO,
            rate: code.to_string(),
            rates,
        })
    };
    if q.refund {
        let Some(contract) = q.contract else {
            return Ok(nothing(rates));
        };
        let lines = advance_lines(ctx, &rates, q, &contract)?;
        if lines.is_empty() {
            return Ok(nothing(rates));
        }
        return Ok(Some(make(
            PaidSource::Advance,
            lines,
            (Amount::ZERO, Amount::ZERO),
            Amount::ZERO,
            rates,
        )));
    }
    if let Some(base) = paid_base(ctx, doc, q.side, &q.counterparty)? {
        let lines = goods_lines(ctx, &base)?;
        if !lines.is_empty() {
            return Ok(Some(make(
                PaidSource::Goods(base.id),
                lines,
                (Amount::ZERO, Amount::ZERO),
                Amount::ZERO,
                rates,
            )));
        }
    }
    let Some(contract) = q.contract else {
        return Ok(nothing(rates));
    };
    // The debt of the settlements is in hryvnias, the amount of a payment of a currency holder in
    // its currency: it keeps the rate of the document.
    if q.foreign_holder {
        return Ok(nothing(rates));
    }
    // Leaves out the movements of the payment itself, as its posting (`PostingCtx::balance_total`)
    // and its preview (`mod-cash` `balance_excluding`) do when they read the contract. None of
    // those movements precedes the payment's own moment, so the balance is the same, and the SQL
    // statement is theirs: SQLite then prepares it again once per switch of `query_only`, not
    // twice.
    let key = crate::accounting::settlements::queries::key(q.counterparty, contract, q.side);
    let row = ctx.key_balance_total_excluding(
        crate::accounting::settlements::REGISTER,
        &doc.org,
        q.before,
        &key,
        &Exclude::recorder(doc.id),
    )?;
    let f = crate::accounting::settlements::SettlementRecord::F;
    let debt = row.amount(f.amount.name())?;
    if !debt.is_positive() {
        return Ok(nothing(rates));
    }
    let debt_vat = row.amount(f.vat_amount.name())?;
    let lines = debt_lines(ctx, &rates, q, &contract)?;
    let by_events: Amount = lines.iter().map(|(_, w)| Amount::new(*w)).sum();
    let unseen = (debt - by_events).max_of(Amount::ZERO);
    // A debt that the events do not know is VAT-free only if it arose while the organization was
    // not a VAT payer (judged by its first settlement under the contract). A payer's debt without
    // events (data moved in past the documents) keeps the rate of the payment.
    let first = ctx
        .key_movements(
            crate::accounting::settlements::REGISTER,
            &doc.org,
            &key,
            None,
            Some(q.before),
        )?
        .iter()
        // Without the payment itself (a payment saved again with a later date).
        .filter(|m| m.recorder_id != doc.id)
        .map(|m| m.moment.date)
        .min();
    let before_registration = match first {
        Some(d) if unseen.is_positive() => !ctx.is_vat_payer(&doc.org, d)?,
        Some(_) | None => false,
    };
    if before_registration {
        return Ok(Some(make(
            PaidSource::Debt,
            lines,
            (debt, debt_vat),
            unseen,
            rates,
        )));
    }
    if !by_events.is_positive() {
        return Ok(nothing(rates));
    }
    let events_vat: Amount = vat_by_rates(&rates, &lines, by_events)
        .iter()
        .map(|p| p.vat)
        .sum();
    Ok(Some(make(
        PaidSource::Debt,
        lines,
        (by_events.min_of(debt), events_vat),
        Amount::ZERO,
        rates,
    )))
}

/// The part of the money `amount` that is no first event of п. 187.1, 198.2 ПКУ, where a posted
/// money document `payment` pays to (receives from) `counterparty` under `contract`
/// ([`PaidVat::outside_first_event`] of [`resolve`]: the debt for supplies made before the
/// registration as a VAT payer). It serves the rule `engine.contract_payments_have_vat_events`,
/// which compares the money of a document with its `PAYMENT` events. `rate` is the rate of the
/// document; `foreign_holder` means its money is in a foreign currency ([`PaymentQuery`]).
pub fn outside_first_event(
    ctx: &dyn PostingReads,
    payment: &Document,
    party: (Side, Id, Id),
    rate: &str,
    foreign_holder: bool,
    amount: Amount,
) -> Result<Amount> {
    if !amount.is_positive() {
        return Ok(Amount::ZERO);
    }
    let (side, counterparty, contract) = party;
    let paid = resolve(
        ctx,
        &PaymentQuery {
            payment,
            side,
            counterparty,
            contract: Some(contract),
            refund: false,
            before: MomentBound::Before(payment.moment()),
            rate,
            foreign_holder,
        },
    )?;
    // saturate: if `resolve` gives no answer, the rate of the document applies and every part is a
    // first event
    Ok(paid.map_or(Amount::ZERO, |p| p.outside_first_event(amount)))
}

/// Whether payments under a contract on `side` are never a first event for VAT. The contract mode
/// decides this, not the buyer's residence:
///
/// * an export contract (`EXPORT`): an advance for goods that are exported changes no tax
///   liabilities (п. 187.11 ПКУ; ЗІР 101.09 № 27911); they arise on the date of the customs
///   declaration (п. 187.1, пп. 195.1.1 ПКУ);
/// * a contract «без ПДВ» (`NONE`): no VAT (ст. 197 ПКУ);
/// * services supplied abroad (`supplyPlaceAbroad` with a nonresident,
///   [`super::services_supplied_abroad`]): not an object of VAT (пп. «б» п. 185.1, п. 186.3 ПКУ);
/// * a nonresident **supplier**: not a VAT payer in Ukraine (п. 201.1 ПКУ). VAT on its goods is
///   paid at customs (п. 187.8), and on its services the recipient charges it (п. 208.2).
///
/// An advance of a nonresident buyer under a contract of an ordinary mode is a first event (пп. «а»
/// п. 187.1 ПКУ): goods handed over in Ukraine without export (пп. «а», «б» п. 186.1), services
/// with the place of supply in Ukraine (п. 186.2, 186.4). Nor do the opening balances need a
/// first-event record for a debt without VAT under a contract outside the first event.
pub fn payments_outside_first_event(
    ctx: &dyn crate::posting::BoundedReads,
    side: Side,
    counterparty: crate::typed::Ref<crate::kinds::Counterparty>,
    contract: Option<crate::typed::Ref<crate::kinds::Contract>>,
) -> Result<bool> {
    let counterparty = counterparty.id();
    let contract = contract.map(|r| r.id());
    if let Some(c) = contract
        && contract_without_vat(ctx, &c, false)?
    {
        return Ok(true);
    }
    if !crate::accounting::settlements::accounts::is_nonresident(ctx, &counterparty)? {
        return Ok(false);
    }
    Ok(match side {
        Side::Supplier => true,
        Side::Customer => supply_abroad(ctx, contract)?,
    })
}

/// Whether the contract says the services are supplied outside Ukraine (`supplyPlaceAbroad`; with a
/// nonresident they are not an object of VAT, п. 186.3 ПКУ).
fn supply_abroad(ctx: &dyn crate::posting::BoundedReads, contract: Option<Id>) -> Result<bool> {
    Ok(
        match contract
            .map(|c| ctx.catalog_item_opt(&c))
            .transpose()?
            .flatten()
        {
            Some(i) => i
                .data
                .read_or_default(crate::core_catalogs::ContractData::F.supply_place_abroad)?,
            None => false,
        },
    )
}

/// Whether a contract's mode (`vatMode`) puts its payments outside the first event. With
/// `exempt_only`, only a contract «без ПДВ» does (`NONE`: its supplies bear no VAT, ст. 197 ПКУ).
/// Otherwise an export one does too (`EXPORT`: 0 % for the goods, and an advance is no first event;
/// services under it with the place of supply in Ukraine keep their rate).
pub fn contract_without_vat(
    ctx: &dyn crate::posting::BoundedReads,
    contract: &Id,
    exempt_only: bool,
) -> Result<bool> {
    Ok(
        match crate::accounting::catalogs::contract_vat_mode(ctx, contract)? {
            Some(m) if m.is_exempt() => true,
            Some(m) if m.is_export() => !exempt_only,
            Some(_) | None => false,
        },
    )
}

/// The rate code of money that has no VAT by the regime ([`PaidSource::Untaxed`]); `None` if the
/// money bears VAT. It has none when the organization is not a VAT payer on the date (on the
/// customer side it is the seller; [`super::treatment::VAT_NON_PAYER`]), or when the payments of
/// the contract are never a first event ([`payments_outside_first_event`]): a contract «без ПДВ»
/// (exempt), services supplied abroad (not an object), an export contract (0 % export), a
/// nonresident supplier (not a VAT payer in Ukraine). Without this, an advance of 6 000,00 through
/// a payment agent under a contract «без ПДВ» would write 1 000,00 of VAT into the settlements.
fn untaxed_code(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    q: &PaymentQuery<'_>,
) -> Result<Option<&'static str>> {
    if q.side == Side::Customer && !ctx.is_vat_payer(&doc.org, doc.date)? {
        return Ok(Some(super::treatment::VAT_NON_PAYER));
    }
    if !payments_outside_first_event(
        ctx,
        q.side,
        crate::typed::Ref::new(q.counterparty),
        q.contract.map(crate::typed::Ref::new),
    )? {
        return Ok(None);
    }
    let exempt = match q.contract {
        Some(c) => contract_without_vat(ctx, &c, true)?,
        None => false,
    };
    Ok(Some(match (exempt, q.side) {
        (true, _) => super::treatment::VAT_EXEMPT,
        (false, Side::Customer) if supply_abroad(ctx, q.contract)? => VAT_NOT_OBJECT,
        (false, Side::Customer) => super::rates::VAT_ZERO_EXPORT,
        (false, Side::Supplier) => super::treatment::VAT_NON_PAYER,
    }))
}

/// Whether an opening balance of `counterparty`'s settlements under `contract` is part of the
/// contract's first-event history (the state at the start of the books: «Введення залишків»). A
/// debt counts as a shipment before the opening date, whatever VAT is in it (also an exempt supply,
/// or a supplier that is not a VAT payer; п. 187.1, 198.2 ПКУ). An advance counts as a payment
/// before the opening date, **with or without VAT**, because an advance for an exempt supply is a
/// first event too (п. 187.1 «а», 201.7 ПКУ); otherwise an opening advance of 18 000,00 for exempt
/// services would give a second tax invoice on the shipment. That holds for a buyer's advance only:
/// an advance paid to a supplier without VAT (a supplier that is not a VAT payer) gives no tax
/// credit (п. 198.2 ПКУ). A balance of a contract whose payments are never a first event (export,
/// «без ПДВ», services supplied abroad, a nonresident supplier: [`payments_outside_first_event`])
/// does not count unless it holds VAT. An advance of a nonresident buyer under a contract of an
/// ordinary mode is part of that history. `part` is a debt or an advance, `side` is the customers
/// or the suppliers.
pub fn opening_first_event(
    ctx: &dyn crate::posting::BoundedReads,
    counterparty: crate::typed::Ref<crate::kinds::Counterparty>,
    contract: Option<crate::typed::Ref<crate::kinds::Contract>>,
    vat: Amount,
    part: PositionPart,
    side: Side,
) -> Result<bool> {
    let counterparty = counterparty.id();
    let contract = contract.map(|r| r.id());
    if !vat.is_zero() {
        return Ok(true);
    }
    let history = match (part, side) {
        (PositionPart::Debt, Side::Customer | Side::Supplier)
        | (PositionPart::Advance, Side::Customer) => true,
        (PositionPart::Advance, Side::Supplier) => false,
    };
    Ok(history
        && !payments_outside_first_event(
            ctx,
            side,
            crate::typed::Ref::new(counterparty),
            contract.map(crate::typed::Ref::new),
        )?)
}

/// The direction of the `vat_events` `PAYMENT` event for money paid (or refunded) on the `side` of
/// a contract on `date` by the organization `org`: [`OUT`] for a customer's payment, the first
/// event of the liabilities; [`IN`] for a payment to a supplier, the first event of the tax credit;
/// `None` if it is not a first event (see the module documentation).
pub fn payment_direction(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: Date,
    side: Side,
    counterparty: crate::typed::Ref<crate::kinds::Counterparty>,
    contract: crate::typed::Ref<crate::kinds::Contract>,
) -> Result<Option<&'static str>> {
    let counterparty = &counterparty.id();
    let contract = &contract.id();
    if !ctx.is_vat_payer(org, date)?
        || payments_outside_first_event(
            ctx,
            side,
            crate::typed::Ref::new(*counterparty),
            Some(crate::typed::Ref::new(*contract)),
        )?
    {
        return Ok(None);
    }
    Ok(match side {
        Side::Customer => Some(OUT),
        Side::Supplier => {
            let payer = match ctx.catalog_item_opt(counterparty)? {
                Some(c) => counterparty_vat_payer_on(&c.data, date)?,
                None => false,
            };
            payer.then_some(IN)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn rates() -> super::super::VatRates {
        crate::accounting::testing::vat_rates_on(kernel::date!(2026, 1, 1))
    }

    fn lines(v: &[(&str, &str)]) -> Vec<(String, Decimal)> {
        v.iter()
            .map(|(r, w)| (r.to_string(), w.parse().unwrap()))
            .collect()
    }

    #[test]
    fn the_vat_of_a_payment_follows_the_rates_of_the_goods() {
        // 10 × 107,00 at 7 % paid in full → 1 070 × 7 / 107 = 70,00
        let parts = vat_by_rates(&rates(), &lines(&[("7", "1070")]), a("1070"));
        assert_eq!(
            parts,
            vec![RatePart {
                rate: "7".into(),
                gross: a("1070"),
                vat: a("70")
            }]
        );
        // 214,00 for goods at 7 % → 14,00, not 214 × 20 / 120 = 35,67
        assert_eq!(
            vat_by_rates(&rates(), &lines(&[("7", "214")]), a("214"))[0].vat,
            a("14")
        );
        // A mixed invoice 120,00 at 20 % and 107,00 at 7 %, paid in full → 20,00 + 7,00.
        let parts = vat_by_rates(&rates(), &lines(&[("20", "120"), ("7", "107")]), a("227"));
        assert_eq!(
            parts
                .iter()
                .map(|p| (p.rate.as_str(), p.gross, p.vat))
                .collect::<Vec<_>>(),
            vec![("20", a("120"), a("20")), ("7", a("107"), a("7"))]
        );
        assert_eq!(main_rate(&parts), Some("20"));
        // Paid half: 113,50 → 60,00 at 20 % (10,00) and 53,50 at 7 % (3,50).
        let parts = vat_by_rates(
            &rates(),
            &lines(&[("20", "120"), ("7", "107")]),
            a("113.50"),
        );
        assert_eq!(
            parts.iter().map(|p| (p.gross, p.vat)).collect::<Vec<_>>(),
            vec![(a("60"), a("10")), (a("53.50"), a("3.50"))]
        );
        // An exempt row bears no VAT; the rate shown is the taxed one even when smaller.
        let parts = vat_by_rates(
            &rates(),
            &lines(&[("EXEMPT", "600"), ("20", "120")]),
            a("720"),
        );
        assert_eq!(parts.iter().map(|p| p.vat).sum::<Amount>(), a("20"));
        assert_eq!(main_rate(&parts), Some("20"));
        assert_eq!(
            main_rate(&vat_by_rates(&rates(), &lines(&[("EXEMPT", "1")]), a("5"))),
            Some("EXEMPT")
        );
        assert!(vat_by_rates(&rates(), &[], a("100")).is_empty());
    }

    /// A payment of the debt `lines` (gross) with the advance above it at `rate`.
    fn debt_paid(lines_: &[(&str, &str)], rate: &str) -> PaidVat {
        let debt: Amount = lines_.iter().map(|(_, g)| a(g)).sum();
        let ls = lines(lines_);
        let vat = vat_by_rates(&rates(), &ls, debt)
            .iter()
            .map(|p| p.vat)
            .sum();
        PaidVat {
            source: PaidSource::Debt,
            lines: ls,
            debt: (debt, vat),
            unseen: Amount::ZERO,
            rate: rate.into(),
            rates: rates(),
        }
    }

    fn rows(parts: &[RatePart]) -> Vec<(&str, Amount, Amount)> {
        parts
            .iter()
            .map(|p| (p.rate.as_str(), p.gross, p.vat))
            .collect()
    }

    #[test]
    fn the_part_that_bears_the_advance_is_the_last_event_of_the_payment() {
        // Debt 10 700,00 at 7 % (700,00), paid 16 700,00, the advance 6 000,00 at 20 %: the debt
        // comes first, then the advance, 6 000 × 20 / 120 = 1 000,00. The parts are not ordered by
        // code («20» before «7»): with that order the cover would take the advance as a payment of
        // the debt, and the lot of the advance would get 7 %.
        let p = debt_paid(&[("7", "10700")], "20");
        assert_eq!(
            rows(&p.first_event_parts(a("16700"))),
            vec![("7", a("10700"), a("700")), ("20", a("6000"), a("1000"))]
        );
        // An advance at the rate of one part of the debt is merged into that part, which goes last
        // (1 200,00 at 20 % + 1 070,00 at 7 %, paid 3 270,00: 2 200,00 at 20 % after the 7 %).
        let p = debt_paid(&[("20", "1200"), ("7", "1070")], "20");
        assert_eq!(
            rows(&p.first_event_parts(a("3270"))),
            vec![("7", a("1070"), a("70")), ("20", a("2200"), a("366.67"))]
        );
        // Without an advance, the parts are the debt by rate.
        assert_eq!(
            rows(&p.first_event_parts(a("2270"))),
            vec![("20", a("1200"), a("200")), ("7", a("1070"), a("70"))]
        );
    }
}
