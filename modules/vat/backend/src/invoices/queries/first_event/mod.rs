//! First event rule (ПКУ п. 187.1): VAT liabilities (and the right to tax credit) arise on the
//! earlier of shipment and payment, per contract.
//!
//! The rule is evaluated on the timeline of `vat_events` of a contract by the cover of the core,
//! [`engine::vat::cover::Cover`]: with shipments `S` (shipments minus returns) and payments for
//! goods `P`, the base covered by the first event at any moment is `max(0, S, P)`. Every document
//! that raises the cover needs a tax invoice for the increase; a document that lowers it needs an
//! adjustment decreasing liabilities:
//!
//! * prepayment 1200, then shipment 1200 → invoice 1200 on the payment date, nothing on shipment;
//! * shipment 1200, then payment → invoice 1200 on the shipment date;
//! * prepayment 500, then shipment 1200 → invoices 500 (payment) and 700 (shipment);
//! * shipment 1200 (invoice), return 200 → adjustment −200 on the date of the return, **paid or
//!   not** (п. 192.1 ПКУ: a return is a recalculation of the consideration). The money paid for the
//!   returned goods is the seller's debt. If it is refunded, nothing more happens. If it is
//!   credited as payment for future supplies (the return is marked `creditAsAdvance`), a second
//!   step of the same document, [`EventKind::Offset`], raises the cover: a tax invoice on the
//!   advance on the date of the return (п. 187.1 «а»). If it is settled by the next shipment, that
//!   shipment is the first event of its whole amount. For a buyer who is not a VAT payer the cover
//!   falls on the refund (п. 192.2 ПКУ).
//!
//! Conventions for producers of `vat_events` (trade, cash): resources are positive; `SHIPMENT` and
//! `PAYMENT` are receipts (`sign = +1`), and their reversal (refund of a payment, reversed
//! shipment) is an expense (`sign = −1`); a `RETURN` always reduces shipments by its amount
//! whatever its sign; `rateBp` is the VAT rate × 100 (20% → 2000). The rate code is taken from
//! `attrs.vatRate` when present (it tells `0_export` / `0_domestic` from `exempt`; every event
//! without VAT has it: `engine::vat::VatEvent::rate`), otherwise from `rateBp`, and when that is
//! zero it is inferred from `vatAmount`; no VAT means a supply without VAT
//! (`engine::vat::VatRates::undeclared_code`). `attrs.saleDate` of a return (retail) names the day
//! of the original sale: the adjustment goes to the tax invoice of that day. An event
//! `PRICE_INCREASE` (a later increase of the price of a sale, `attrs.sale`) raises the shipments
//! like a shipment; on the date the difference is paid it goes before the payment
//! ([`price_increase`]).
//!
//! **Export** (п. 187.1 ПКУ, абзац про вивезення товарів): for a contract with `vatMode = EXPORT`
//! the date of the liabilities is the date of the customs declaration, and a prepayment is not a
//! first event (п. 187.11). Payments are left out of the timeline of such contracts. A shipment is
//! dated with the customs declaration of its document (`header.customsDeclarationDate`, else the
//! document date) and valued at the NBU rate of that date (the date the liabilities arise; an
//! advance of an export creates none, п. 187.11 ПКУ): the volume of the document in the contract
//! currency × the rate. A nonresident buyer under a contract of an ordinary mode is no export: its
//! prepayment is a first event, as a resident's is.
//!
//! Events of other kinds (`MIN_BASE`: п. 188.1, `CONDITIONAL`: п. 198.5) are not part of the first
//! event; [`load_special`] reads them for the generator.

use engine::vat::attrs::{AdjustmentReason, VatEventAttrs};
use std::collections::BTreeMap;

use engine::accounting::registers::vat_events::{
    VatEventKind, VatEventRecord, VatEventRecordFields,
};
use engine::prelude::*;
use kernel::CurAmount;

/// The dimensions and resources of the register `vat_events` of the core.
const E: VatEventRecordFields = VatEventRecord::F;

use engine::vat::cover::{Cover, NettingKind, refund_first};

use crate::model::rates::RATE_CODES;
use engine::vat::{VatRateHistory, VatRates};
use kernel::{GrossAmount, Percent, Rounding};

pub const EVENTS: &str = "vat_events";

/// Kind of a VAT event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EventKind {
    Shipment,
    Payment,
    Return,
    /// Money paid for returned goods and credited as payment for future supplies (an advance,
    /// п. 187.1 «а» ПКУ). It is not a movement of `vat_events` but the second step that [`walk`]
    /// makes of a return marked `creditAsAdvance`.
    Offset,
    /// A debt settled by a netting (a document of [`Cap::DebtOffset`], Дт 631 Кт 361): the buyer's
    /// debt for the liabilities, our debt to the supplier for the tax credit. It is not a movement
    /// of `vat_events`: [`load`] reads it from `settlements` (`engine::vat::cover::nettings`). It
    /// settles what was shipped and never raises the cover itself
    /// (`engine::vat::cover::Cover::settle`: a netting is no first event, п. 187.1 «а», 198.2 ПКУ).
    /// But the next money is an advance for the cover, as it is for the settlements: the first
    /// event. A netting completes the settlement at the new price of a held decrease like a payment
    /// does.
    Netting,
    /// A netting of our debt against a future supply. What it settles above the unpaid shipments is
    /// an advance of the settlements without a first event: the seller's debt to the buyer
    /// (`engine::vat::cover::Cover::settle_into_advance`). The next shipment is the first event of
    /// its whole amount, and a refund of it is no tax document.
    NettingAdvance,
    /// A balance moved to or from the contract by a replacement of a party of the obligation (a
    /// document of [`Cap::PartyChange`]: відступлення права вимоги, переведення боргу,
    /// правонаступництво, ЦКУ ст. 104, 512, 520). It is not a movement of `vat_events`: [`load`]
    /// reads it from `settlements` (`engine::vat::cover::nettings`), with `gross` signed as the
    /// register moves it. The balance carries its first event along
    /// (`engine::vat::cover::Cover::transfer`): the contract that gives it away keeps its cover,
    /// and the contract that takes it over gets the cover without a tax document of its own,
    /// because the tax documents of the supply stay with the original party (пп. «д» п. 201.1 ПКУ).
    /// Its step changes no tax document ([`Step::shift`]).
    Transfer,
    /// Buyer's money that a payment agent of the seller received and has not yet credited to the
    /// seller's account (`AGENT_HELD`). It is no payment of the first event
    /// (`engine::vat::cover::Cover::hold`); a shipment settles its goods with it.
    Held,
    /// Buyer's money that the payment agent credited to the seller's account (`AGENT_CREDIT`). What
    /// was held and no shipment settled becomes a payment: the first event on the date of the
    /// crediting, of the whole contract value (`engine::vat::cover::Cover::credit`; п. 187.1 «а»,
    /// 188.1 ПКУ).
    Credit,
}

impl EventKind {
    /// The first-event kind of a `vat_events` event; `None` for a special event (the minimum base,
    /// a conditional supply, a supply that is not an object, the uses of a purchase). An increase
    /// of the price of a supply already made (п. 192.1 ПКУ) is a shipment of the increase.
    pub fn of(event: VatEventKind) -> Option<EventKind> {
        match event {
            VatEventKind::Shipment | VatEventKind::PriceIncrease => Some(EventKind::Shipment),
            VatEventKind::Payment => Some(EventKind::Payment),
            VatEventKind::Return => Some(EventKind::Return),
            VatEventKind::AgentHeld => Some(EventKind::Held),
            VatEventKind::AgentCredit => Some(EventKind::Credit),
            VatEventKind::MinBase
            | VatEventKind::Conditional
            | VatEventKind::NotObject
            | VatEventKind::NotObjectUse
            | VatEventKind::PartialUse
            | VatEventKind::ExemptUse
            | VatEventKind::AssetLiquidation
            | VatEventKind::PayableWriteOff
            | VatEventKind::DocumentCredit => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            EventKind::Shipment => "Відвантаження",
            EventKind::Payment => "Оплата",
            EventKind::Return => "Повернення",
            EventKind::Offset => "Зарахування оплати повернутого товару в аванс",
            EventKind::Netting => "Взаємозалік",
            EventKind::NettingAdvance => "Взаємозалік у рахунок майбутньої поставки",
            EventKind::Transfer => "Заміна сторони зобов'язання",
            EventKind::Held => "Оплата платіжному агенту",
            EventKind::Credit => "Зарахування коштів від платіжного агента",
        }
    }
}

/// Direction of events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Sales: VAT liabilities.
    Out,
    /// Purchases: tax credit.
    In,
}

impl Direction {
    pub fn code(self) -> &'static str {
        match self {
            Direction::Out => "OUT",
            Direction::In => "IN",
        }
    }
}

/// Contract key of the first event register: (counterparty, contract).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ContractKey {
    pub counterparty: Option<Id>,
    pub contract: Option<Id>,
}

impl ContractKey {
    /// The key (counterparty, contract) from stored dimensions of a register or a subconto of the
    /// books. Blank means none (no counterparty / no contract). A text that is not an id is a
    /// damaged database and an error ([`engine::stored_id`]), not the key «без договору».
    pub fn stored(counterparty: Option<&str>, contract: Option<&str>) -> Result<Self> {
        Ok(Self {
            counterparty: engine::stored_id(counterparty, "вимір «Контрагент»")?,
            contract: engine::stored_id(contract, "вимір «Договір»")?,
        })
    }
}

/// One VAT event (one movement of `vat_events`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub recorder: Id,
    pub moment: Moment,
    pub kind: EventKind,
    /// Signed change of shipments (shipment +, return −) or payments (payment +, refund −).
    pub gross: Amount,
    /// VAT of the event, signed like `gross`.
    pub vat: Amount,
    /// VAT rate code (`20`, `7`, `14`, `0_export`, `0_domestic`, `EXEMPT`, `NOT_OBJECT`).
    pub rate: &'static str,
    /// The percent of the rate in the list of rates on the date of the event (`None` for a rate
    /// without VAT). The VAT of a part of the event is split from its gross at this percent.
    pub percent: Option<Percent>,
    /// Day of the original sale of a return (`attrs.saleDate`).
    pub sale_date: Option<Date>,
    /// The sale whose price an event `PRICE_INCREASE` raises (`attrs.sale`). The increase is a
    /// shipment on the timeline, and its tax document is an increasing adjustment of that sale's
    /// tax invoice (п. 192.1 ПКУ).
    pub adjusts: Option<Id>,
    /// What a decrease after the supply changed (`attrs.adjustmentReason` of a «Коригування
    /// реалізації»): `PRICE` is the price (код причини 101), `QTY` the volume of services (102).
    /// `None` for a return of goods and for every other event.
    pub adjustment_reason: Option<&'static str>,
    /// A return whose money is credited as payment for future supplies (`attrs.creditAsAdvance`,
    /// [`engine::vat::cover::CREDIT_AS_ADVANCE`]).
    pub credit_as_advance: bool,
    /// A return to a buyer who is not a VAT payer on its date: the cover falls only with the
    /// refund of the money (п. 192.2 ПКУ).
    pub refund_first: bool,
    /// The adjustment date of a decrease after the supply: its own, or held until the settlement at
    /// the new price ([`DecreaseDate`]).
    pub decrease_date: DecreaseDate,
    /// The invoice for payment the event belongs to, from the dimension `invoice` of `vat_events`:
    /// the first event goes by the invoice a payment or a supply refers to (`None` means by the
    /// contract). Each key has its own cover in [`walk`].
    pub invoice: Option<Id>,
}

/// The adjustment date of a decrease of the price (or of the volume of services) after the supply.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DecreaseDate {
    /// The date of its own document (every event but the two below).
    #[default]
    Own,
    /// A price decrease dated by its own document and never held for a settlement: the sale by an
    /// agent below the price of the transfer (`attrs.priceDecrease` of «Звіт комісіонера»). The tax
    /// invoice of the transfer is adjusted on the date of the report.
    AgentPrice,
    /// A decrease whose adjustment waits for the settlement at the new price (the policy
    /// `vat.priceDecreaseAdjustmentDate = settlement`): see [`walk`].
    UntilSettled,
}

/// The VAT included in `gross` at `percent` («у т. ч. ПДВ», to the kopeck, half away from zero);
/// none without a percent. Same arithmetic as [`engine::vat::VatRates::in_gross`].
fn vat_of(gross: Amount, percent: Option<Percent>) -> Amount {
    match percent {
        Some(p) => GrossAmount::from_amount(gross)
            .split_vat(p, Rounding::Kopeck)
            .vat(),
        None => Amount::ZERO,
    }
}

/// Events of one document at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub recorder: Id,
    pub moment: Moment,
    pub events: Vec<Event>,
}

impl Group {
    pub fn has(&self, kind: EventKind) -> bool {
        self.events.iter().any(|e| e.kind == kind)
    }
}

/// One step of the timeline of a contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub group: Group,
    /// Cumulative shipments and payments after the group.
    pub shipments: Amount,
    pub payments: Amount,
    /// First-event cover before and after the group.
    pub before: Amount,
    pub after: Amount,
    /// The change of the cover that no tax document makes: a balance taken over by a replacement of
    /// a party ([`EventKind::Transfer`]), whose first event was the original party's. The step
    /// keeps `before == after` (no tax invoice, no adjustment), and the cover moves by `shift`.
    pub shift: Amount,
    /// The step releases decreases that were held until the overpayment they made was settled
    /// ([`DecreaseDate::UntilSettled`]). Its events are copies of those in their own document's
    /// step, which already counted them as shipments. A reader that sums the events of the steps
    /// skips them here; otherwise the VAT of a discount is counted twice and «Контроль ПДВ» waits
    /// for an «advance» on 643.
    pub released: bool,
}

impl Step {
    /// Change of the cover: positive → tax invoice, negative → adjustment decreasing liabilities.
    pub fn delta(&self) -> Amount {
        self.after - self.before
    }

    /// The side that raised the cover: payment when payments lead after the step.
    pub fn basis(&self) -> EventKind {
        if self.payments > self.shipments {
            EventKind::Payment
        } else {
            EventKind::Shipment
        }
    }

    /// The VAT of `|delta|`. When the delta equals the gross of the group's events that moved the
    /// cover (the whole document is covered), it is the producers' own VAT of those events, so the
    /// tax invoice matches the VAT posted by the source document to the kopeck. Otherwise it is
    /// split from the gross amount by rate.
    pub fn delta_vat(&self) -> Amount {
        let delta = self.delta();
        if delta.is_zero() {
            return Amount::ZERO;
        }
        let same: Vec<&Event> = self
            .vat_events()
            .into_iter()
            .filter(|e| e.gross.is_positive() == delta.is_positive() && !e.gross.is_zero())
            .collect();
        let gross: Amount = same.iter().map(|e| e.gross.abs()).sum();
        if gross == delta.abs() {
            same.iter().map(|e| e.vat.abs()).sum()
        } else if let Some(nets) = self.net_by_rate() {
            nets.iter().map(|(_, _, v)| *v).sum()
        } else {
            self.delta_by_rate().iter().map(|(_, _, v)| *v).sum()
        }
    }

    /// The events of the group whose VAT the step takes. A document that writes a supply and its
    /// payment at one moment (a Z-report: the sales of the day and their cash, RETURN of the same
    /// day) moves the cover by the supply, so the VAT is that of the supply: the fiscal VAT of the
    /// ПРРО (1 938,33 − 43,17 = 1 895,16), never the gross recomputed at the rate (11 371,00 / 6 =
    /// 1 895,17). A group of payments alone keeps them.
    fn vat_events(&self) -> Vec<&Event> {
        let supply = self
            .group
            .events
            .iter()
            .any(|e| matches!(e.kind, EventKind::Shipment | EventKind::Return));
        self.group
            .events
            .iter()
            .filter(|e| !(supply && e.kind == EventKind::Payment))
            .collect()
    }

    /// The group's events netted by rate, `(rate, |gross|, |vat|)` with the producers' own VAT,
    /// when together they moved the cover by exactly `delta` and every rate moved it the same way
    /// (e.g. a Z-report with sales and returns of the same day at several rates). `None` otherwise.
    fn net_by_rate(&self) -> Option<Vec<(&'static str, Amount, Amount)>> {
        let delta = self.delta();
        let events = self.vat_events();
        let total: Amount = events.iter().map(|e| e.gross).sum();
        if delta.is_zero() || total != delta {
            return None;
        }
        let mut nets: BTreeMap<&'static str, (Amount, Amount)> = BTreeMap::new();
        for e in events {
            let n = nets.entry(e.rate).or_default();
            n.0 += e.gross;
            n.1 += e.vat;
        }
        nets.retain(|_, (g, _)| !g.is_zero());
        if nets
            .values()
            .any(|(g, _)| g.is_positive() != delta.is_positive())
        {
            return None;
        }
        Some(
            nets.into_iter()
                .map(|(rate, (g, v))| (rate, g.abs(), v.abs()))
                .collect(),
        )
    }

    /// Splits `|delta|` by VAT rate into `(rate, gross, vat)`, weighted by the group's events that
    /// moved the cover in the same direction.
    pub fn delta_by_rate(&self) -> Vec<(&'static str, Amount, Amount)> {
        let delta = self.delta();
        if delta.is_zero() {
            return Vec::new();
        }
        // The whole group moved the cover, so every rate takes its own net (sales of a rate less
        // the same-day returns of that rate), not a share of the gross of all sales.
        if let Some(nets) = self.net_by_rate() {
            return nets;
        }
        // Rate → (weight, percent of the rate on the date of the group).
        let mut weights: BTreeMap<&'static str, (Amount, Option<Percent>)> = BTreeMap::new();
        for e in self.vat_events() {
            if (e.gross.is_positive() && delta.is_positive())
                || (e.gross.is_negative() && delta.is_negative())
            {
                let w = weights.entry(e.rate).or_insert((Amount::ZERO, e.percent));
                w.0 += e.gross.abs();
            }
        }
        if weights.is_empty() {
            for e in &self.group.events {
                let w = weights.entry(e.rate).or_insert((Amount::ZERO, e.percent));
                w.0 += e.gross.abs();
            }
        }
        let rates: Vec<(&'static str, Option<Percent>)> =
            weights.iter().map(|(r, (_, p))| (*r, *p)).collect();
        let w: Vec<Decimal> = weights.values().map(|(a, _)| a.decimal()).collect();
        let shares = Amount::allocate(delta.abs(), &w).unwrap_or_else(|_| vec![delta.abs()]);
        rates
            .into_iter()
            .zip(shares)
            .map(|((rate, percent), gross)| (rate, gross, vat_of(gross, percent)))
            .collect()
    }
}

/// Groups events (already in moment order) by document and moment.
pub fn group_events(events: Vec<Event>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for e in events {
        match groups.last_mut() {
            Some(g) if g.recorder == e.recorder && g.moment == e.moment => g.events.push(e),
            _ => groups.push(Group {
                recorder: e.recorder,
                moment: e.moment,
                events: vec![e],
            }),
        }
    }
    groups
}

/// A decrease of the price held until the settlement at the new price ([`DecreaseDate::UntilSettled`]).
#[derive(Debug, Clone)]
struct Held {
    recorder: Id,
    /// The key of the first event of the decrease ([`Event::invoice`]).
    key: Option<Id>,
    events: Vec<Event>,
    /// The decrease (with VAT, positive).
    gross: Amount,
    /// The shipments of the contract at the new price right after the decrease, less the later
    /// decreases: the payments that reach it settle the supply at the new price.
    threshold: Amount,
    /// The overpayment the decrease made (the seller's debt to the buyer) not refunded,
    /// credited or settled yet.
    owed: Amount,
}

/// Walks the timeline of one contract (events in moment order). A return marked `creditAsAdvance`
/// gives two steps of its document: the return lowers the cover (an adjustment), then the money it
/// freed is credited as an advance ([`EventKind::Offset`], a tax invoice on the advance). These are
/// two events of п. 192.1 and п. 187.1 «а» ПКУ that do not net out.
///
/// **A decrease of the price waiting for the settlement** ([`DecreaseDate::UntilSettled`]). The
/// adjustment is dated with the settlement at the new price (ЗІР 101.15 № 43723). The overpayment
/// the decrease makes is the seller's debt until it is refunded or credited; then comes the
/// adjustment. The decrease lowers the shipments at once, but the cover keeps the old value,
/// `max(0, S + H, P)` with `H` the held decreases, until both of these happen: the payments reach
/// the shipments at the new price of the moment of the decrease (the debt at the new price is paid
/// in full), and the overpayment the decrease made is refunded, credited or settled by a later
/// shipment. Then a step of the decrease's document, dated with the moment that settled it, lowers
/// the cover: the adjustment on that date. A partial payment gives nothing. There is one
/// adjustment, on the payment that completes the settlement: the last payment, a netting
/// ([`EventKind::Netting`]) or the refund of the overpayment («датою події, що остаточно погашає
/// зобов'язання за новою ціною (остання оплата, взаємозалік, повернення переплати тощо)»). If it is
/// never settled, there is no adjustment and the liabilities stay.
///
/// **A balance moved by a replacement of a party** ([`EventKind::Transfer`]) moves the cover
/// without a tax document. Its step keeps `before == after` and records the move in
/// [`Step::shift`]. Every later step reports the cover of the documents (the cover less the shifts
/// so far), so a debt taken over and paid needs no tax invoice of the new party, and an advance
/// taken over covers the shipments to it.
pub fn walk(events: Vec<Event>) -> Vec<Step> {
    // Holds the cover of every first-event key of the contract (by the invoice for payment; `None`
    // means by the contract). Every event moves the cover of its own key.
    let mut covers: BTreeMap<Option<Id>, Cover> = BTreeMap::new();
    // The cover the balances taken over by a replacement of a party brought ([`Step::shift`]).
    let mut shifted = Amount::ZERO;
    let mut held: Vec<Held> = Vec::new();
    let value = |covers: &BTreeMap<Option<Id>, Cover>, held: &[Held]| -> Amount {
        covers
            .iter()
            .map(|(k, c)| {
                let h: Amount = held.iter().filter(|x| x.key == *k).map(|x| x.gross).sum();
                c.value().max_of(c.shipped + h)
            })
            .sum()
    };
    // Sums the shipments and the payments of the keys the events of a step moved, for its
    // [`Step::basis`] (the side that raised the cover of its own key).
    let totals = |covers: &BTreeMap<Option<Id>, Cover>, events: &[Event]| -> (Amount, Amount) {
        let mut keys: Vec<Option<Id>> = events.iter().map(|e| e.invoice).collect();
        keys.sort();
        keys.dedup();
        // A key without an event has no cover.
        let of = |k: &Option<Id>| match covers.get(k) {
            Some(c) => *c,
            None => Cover::default(),
        };
        (
            keys.iter().map(|k| of(k).shipped).sum(),
            keys.iter().map(|k| of(k).paid).sum(),
        )
    };
    let mut out = Vec::new();
    for group in group_events(events) {
        let before = value(&covers, &held);
        let mut offsets: Vec<Event> = Vec::new();
        for e in &group.events {
            let cover = covers.entry(e.invoice).or_default();
            match e.kind {
                EventKind::Shipment => cover.ship(e.gross),
                EventKind::Payment => cover.pay(e.gross),
                EventKind::Return => {
                    // A later decrease lowers the shipments the held decreases of its key wait for.
                    for h in held.iter_mut().filter(|h| h.key == e.invoice) {
                        h.threshold -= e.gross.abs();
                    }
                    let freed = cover.give_back(e.gross, e.refund_first);
                    if e.decrease_date == DecreaseDate::UntilSettled {
                        match held.iter_mut().find(|h| h.recorder == e.recorder) {
                            Some(h) => {
                                h.events.push(e.clone());
                                h.gross += e.gross.abs();
                                h.threshold = cover.shipped;
                                h.owed += freed;
                            }
                            None => held.push(Held {
                                recorder: e.recorder,
                                key: e.invoice,
                                events: vec![e.clone()],
                                gross: e.gross.abs(),
                                threshold: cover.shipped,
                                owed: freed,
                            }),
                        }
                        continue;
                    }
                    if e.credit_as_advance && freed.is_positive() {
                        let mut offset = e.clone();
                        offset.kind = EventKind::Offset;
                        offset.vat = if freed == e.gross.abs() {
                            e.vat.abs()
                        } else {
                            vat_of(freed, e.percent)
                        };
                        offset.gross = freed;
                        offset.credit_as_advance = false;
                        offsets.push(offset);
                    }
                }
                EventKind::Offset => {}
                // A netting settles what was shipped and never more, so it is no first event of its
                // own.
                EventKind::Netting => {
                    cover.settle(e.gross);
                }
                // What is above the unpaid shipments is the seller's debt, not a payment.
                EventKind::NettingAdvance => cover.settle_into_advance(e.gross),
                // A balance moved by a replacement of a party carries its first event along.
                EventKind::Transfer => cover.transfer(e.gross),
                // A payment agent first holds the money, then credits it.
                EventKind::Held => cover.hold(e.gross),
                EventKind::Credit => cover.credit(e.gross),
            }
        }
        // The debt of the held decreases is what is left of the seller's debt of their key, the
        // oldest first.
        for (k, c) in &covers {
            let mut left = c.owed;
            for h in held.iter_mut().filter(|h| h.key == *k) {
                h.owed = h.owed.min_of(left);
                left -= h.owed;
            }
        }
        let after = value(&covers, &held);
        // A replacement of a party moves the cover without a tax document: the cover the documents
        // make is the cover less what the balances taken over brought.
        let shift = if group.events.iter().all(|e| e.kind == EventKind::Transfer) {
            after - before
        } else {
            Amount::ZERO
        };
        let (recorder, moment) = (group.recorder, group.moment);
        let (shipments, payments) = totals(&covers, &group.events);
        out.push(Step {
            group,
            shipments,
            payments,
            before: before - shifted,
            after: after - shifted - shift,
            shift,
            released: false,
        });
        shifted += shift;
        let mut level = after;
        let mut i = 0;
        while i < held.len() {
            let paid = match covers.get(&held[i].key) {
                Some(c) => c.paid,
                None => Amount::ZERO,
            };
            if held[i].owed.is_positive() || paid < held[i].threshold {
                i += 1;
                continue;
            }
            let h = held.remove(i);
            let next = value(&covers, &held);
            let (shipments, payments) = totals(&covers, &h.events);
            out.push(Step {
                group: Group {
                    recorder: h.recorder,
                    moment,
                    events: h.events,
                },
                shipments,
                payments,
                before: level - shifted,
                after: next - shifted,
                shift: Amount::ZERO,
                released: true,
            });
            level = next;
        }
        if offsets.is_empty() {
            continue;
        }
        for o in &offsets {
            covers.entry(o.invoice).or_default().credit(o.gross);
        }
        let (shipments, payments) = totals(&covers, &offsets);
        out.push(Step {
            group: Group {
                recorder,
                moment,
                events: offsets,
            },
            shipments,
            payments,
            before: level - shifted,
            after: value(&covers, &held) - shifted,
            shift: Amount::ZERO,
            released: false,
        });
    }
    out
}

/// First-event cover after the last step (zero when there are no events).
pub fn final_cover(steps: &[Step]) -> Amount {
    // saturate: no events: zero cover (the doc above)
    steps.last().map(|s| s.after).unwrap_or(Amount::ZERO)
}

/// The document type of the opening balances («Введення залишків»).
pub const OPENING_BALANCE: &str = "opening_balance";

/// Whether a step of the timeline belongs to the opening balances. Its first event (the shipment of
/// a debt, the payment of an advance) took place before the books of the program, and its tax
/// invoice was drawn up and registered in the previous program (ПКУ п. 187.1, 198.2, 198.6), so it
/// needs no tax invoice of the program, on the sales side and on the purchases side alike. This is
/// the one rule of every coverage control: the tax invoices of the sales
/// (`vat.invoices_cover_first_event`), «Податковий кредит під ризиком» and the complaint
/// candidates.
pub fn is_opening(ctx: &dyn engine::BoundedReads, step: &Step) -> Result<bool> {
    Ok(ctx
        .document_opt(&step.group.recorder)?
        .is_some_and(|d| recorded_by_opening(&d)))
}

/// [`is_opening`] for a step whose recorder is already read: if the document records the opening
/// balances, the first event of its steps needs no tax invoice of the program. The generator of the
/// tax invoices asks this same rule too (no second tax invoice of an opening advance in the month
/// of the opening date).
pub fn recorded_by_opening(recorder: &Document) -> bool {
    opening_type(&recorder.doc_type)
}

/// [`recorded_by_opening`] for a movement of `vat_events` read without its recorder: a movement
/// carries the type of its document (`attrs.docType`). The credit taken before the books
/// (`input_credit::schedule`) and the expected 644 of the control use the same rule.
pub fn moved_by_opening(m: &StoredMovement) -> Result<bool> {
    Ok(m.attrs_as::<VatEventAttrs>()?
        .doc_type
        .as_deref()
        .is_some_and(opening_type))
}

/// The rule behind [`recorded_by_opening`] and [`moved_by_opening`]: a document of this type
/// records the opening balances.
fn opening_type(doc_type: &str) -> bool {
    doc_type == OPENING_BALANCE
}

/// The sum of the rises of the cover that the opening balances entered among `steps`, only for the
/// steps dated within `period` when it is given (see [`is_opening`]).
pub fn opening_rises(ctx: &ReadCtx<'_>, steps: &[Step], period: Option<Period>) -> Result<Amount> {
    let mut out = Amount::ZERO;
    for step in steps {
        if period.is_some_and(|p| !p.contains(step.group.moment.date))
            || !step.delta().is_positive()
        {
            continue;
        }
        if is_opening(ctx, step)? {
            out += step.delta();
        }
    }
    Ok(out)
}

/// Whether the sales under a contract key are exports: the contract has `vatMode = EXPORT`
/// (п. 187.1, 187.11 ПКУ: the goods that are exported). The mode of the contract decides, not the
/// residence of the buyer: a nonresident under a contract of an ordinary mode buys goods handed
/// over in Ukraine or services supplied in Ukraine, and its tax invoice is of type 02 or 21
/// ([`nonresident_reason`](crate::invoices::documents::generator::nonresident_reason)).
pub fn is_export(ctx: &dyn engine::BoundedReads, key: ContractKey) -> Result<bool> {
    let Some(c) = key.contract else {
        return Ok(false);
    };
    engine::core_catalogs::is_export_contract(ctx, &c)
}

/// The supply of a document in hryvnias, used as the base of the supplier's tax invoice or of the
/// adjustment calculation drawn up from it: `(gross with VAT, VAT)` in magnitude.
///
/// The totals of a document under a foreign-currency contract are in that currency (a resident VAT
/// payer under a contract in USD), but the tax invoice is in hryvnias. The foreign-currency base is
/// converted at the NBU rate of the date of the first event (ПКУ п. 188.1 абз. 3; п. 201.1 «є»,
/// «ж»; Порядок № 1307 п. 16 — графи у гривнях з копійками) (unverified). Such a document, if
/// posted, gives its own supply events of `direction` (`SHIPMENT` of a purchase, `RETURN` of a
/// return: what its first event and the tax credit were built from, in hryvnias). If not posted, it
/// gives its totals at the NBU rate of its date, the rate its posting takes (П(С)БО 21 п. 5). A
/// hryvnia document gives its totals `gross`, `vat` (1 000 + 200 USD at 41,00 are 41 000 / 8 200
/// «грн», not 1 000 / 200).
pub fn supply_in_uah(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    direction: Direction,
) -> Result<(Amount, Amount)> {
    let (gross, vat) = supply_totals(ctx, doc)?;
    let currency = gross.currency();
    if currency.is_uah() {
        return Ok((gross.amount(), vat.amount()));
    }
    let key = crate::invoices::documents::deal_key(ctx.app(), doc)?;
    if doc.is_posted() {
        // The events of the document itself in its key: the movements of its recorder.
        let mine: Vec<StoredMovement> = ctx
            .recorder_movements(&doc.id)?
            .into_iter()
            .filter(|m| {
                m.register == EVENTS && m.row.dim(E.direction.name()) == Some(direction.code())
            })
            .collect();
        let own: Vec<Event> = events_of(ctx, mine)?
            .remove(&key)
            // saturate: a contract with no events of the document: none
            .unwrap_or_default()
            .into_iter()
            .filter(|e| {
                e.recorder == doc.id && matches!(e.kind, EventKind::Shipment | EventKind::Return)
            })
            .collect();
        if !own.is_empty() {
            return Ok((
                own.iter().map(|e| e.gross.abs()).sum(),
                own.iter().map(|e| e.vat.abs()).sum(),
            ));
        }
    }
    let rate = crate::invoices::documents::common::fx_rate(ctx, currency, doc.date)?;
    let to_uah = |a| rate.convert(a).map_err(|e| Error::internal(e.to_string()));
    Ok((to_uah(gross)?, to_uah(vat)?))
}

/// The totals of a supply document of another module (a receipt, a return): the amount with VAT and
/// the VAT, in the currency of its contract. This is the view of the core
/// (`engine::vat::supply::supply_totals`).
pub fn supply_totals(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<(CurAmount, CurAmount)> {
    let currency = crate::invoices::documents::common::contract_currency_of(ctx, doc)?;
    let t = engine::vat::supply::supply_totals(doc, currency)?;
    Ok((t.total, t.vat))
}

/// Date of the customs declaration of an export document (`header.customsDeclarationDate`,
/// else the document date).
pub fn customs_date(doc: &Document) -> Result<Date> {
    let declared = doc.header.get_date("customsDeclarationDate")?;
    // saturate: an export without the date of its customs declaration is valued on the date of
    // the document (the doc above)
    Ok(declared.unwrap_or(doc.date))
}

/// The gross value of an export shipment for the base of the tax invoice: the volume of the
/// document in the contract currency × the NBU rate on the date of the customs declaration,
/// whatever advance was paid (п. 187.1 «б», п. 187.11 ПКУ). For UAH contracts it is the hryvnia
/// value of the event.
fn export_gross(
    ctx: &dyn engine::BoundedReads,
    key: ContractKey,
    doc: &Document,
    event: Amount,
) -> Result<Amount> {
    let currency = crate::invoices::documents::currency_of_contract(ctx, key.contract)?;
    if currency.is_uah() {
        return Ok(event);
    }
    // An export is taxed at the zero rate (пп. 195.1.1 ПКУ), so the whole consideration of the
    // document is the base, even if the document itself still shows VAT. Rows that are not an
    // object of VAT are left out (services supplied abroad, п. 186.3 ПКУ: line 5, no invoice). The
    // amounts of the document (of another module) are in the currency of its contract.
    let mut not_object = Amount::ZERO;
    for r in doc.tables.values().flatten() {
        if crate::invoices::queries::not_object::is_not_object_row(r)? {
            not_object += r.get_amount("total")?;
        }
    }
    let in_currency = |a| CurAmount::new(a, currency);
    let cur = engine::vat::supply::supply_totals(doc, currency)?
        .total
        .checked_sub(in_currency(not_object))
        .map_err(|e| Error::internal(e.to_string()))?;
    if !cur.is_positive() {
        return Ok(event);
    }
    let rate = crate::invoices::documents::common::fx_rate(ctx, currency, customs_date(doc)?)?;
    let value = rate
        .convert(cur)
        .map_err(|e| Error::internal(e.to_string()))?;
    Ok(if event.is_negative() { -value } else { value })
}

/// Loads the events of a direction through a bound, grouped by contract (in moment order).
/// `only` restricts the result to one counterparty (and contract when given).
pub fn load(
    ctx: &dyn PostingReads,
    org: &Id,
    direction: Direction,
    through: MomentBound,
    only: Option<ContractKey>,
) -> Result<BTreeMap<ContractKey, Vec<Event>>> {
    let out = load_raw(ctx, org, direction, through, only)?;
    let side = match direction {
        Direction::Out => engine::settlements::Side::Customer,
        Direction::In => engine::settlements::Side::Supplier,
    };
    let nets = engine::vat::cover::nettings(
        ctx,
        org,
        side,
        through,
        only.and_then(|k| k.counterparty.map(|cp| (cp, k.contract))),
    )?;
    finish(ctx, org, direction, out, nets)
}

/// The events of one contract key of a direction up to a bound ([`load`] with `only`), read by the
/// key of the registers (the counterparty is the first dimension of `vat_events` and of the
/// settlements). This is what a hook of a draft reads: the first event of one purchase or sale. A
/// key without a counterparty has no bounded read and no events here (a document of the first event
/// always names its counterparty).
pub fn load_of_key(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    direction: Direction,
    through: MomentBound,
    key: ContractKey,
) -> Result<BTreeMap<ContractKey, Vec<Event>>> {
    let Some(cp) = key.counterparty else {
        return Ok(BTreeMap::new());
    };
    let out = raw_of_key(ctx, org, direction, through, key)?;
    let side = match direction {
        Direction::Out => engine::settlements::Side::Customer,
        Direction::In => engine::settlements::Side::Supplier,
    };
    let nets = engine::vat::cover::nettings_of_key(
        ctx,
        org,
        side,
        through,
        engine::typed::Ref::new(cp),
        key.contract.map(engine::typed::Ref::new),
    )?;
    finish(ctx, org, direction, out, nets)
}

/// The events of the contract keys of the document `doc` up to `through`, each read by its key
/// ([`load_of_key`]). The keys are those of the document's own movements of `vat_events` in
/// `direction`. This is what «на підставі» a document of the first event reads. A key without a
/// counterparty (a sale to an anonymous buyer) has no bounded read of its other documents, so its
/// events are those of `doc` alone: no advance and no netting is of an anonymous buyer.
pub fn load_of_document(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    direction: Direction,
    through: MomentBound,
) -> Result<BTreeMap<ContractKey, Vec<Event>>> {
    let own: Vec<StoredMovement> = ctx
        .recorder_movements(&doc.id)?
        .into_iter()
        .filter(|m| {
            m.register == EVENTS
                && m.row.dim(E.direction.name()) == Some(direction.code())
                && through.includes(m.moment)
        })
        .collect();
    let mut out: BTreeMap<ContractKey, Vec<Event>> = BTreeMap::new();
    let mut anonymous: Vec<StoredMovement> = Vec::new();
    let mut keys: Vec<ContractKey> = Vec::new();
    for m in own {
        let key = ContractKey {
            counterparty: m.row.ref_id(E.counterparty)?,
            contract: m.row.ref_id(E.contract)?,
        };
        if key.counterparty.is_none() {
            anonymous.push(m);
        } else if !keys.contains(&key) {
            keys.push(key);
        }
    }
    for key in keys {
        out.extend(load_of_key(ctx, &doc.org, direction, through, key)?);
    }
    if !anonymous.is_empty() {
        let own = finish(
            ctx,
            &doc.org,
            direction,
            events_of(ctx, anonymous)?,
            Vec::new(),
        )?;
        out.extend(own);
    }
    Ok(out)
}

/// The register events of one contract key ([`load_raw`] with `only`, by the key of `vat_events`);
/// a key without a counterparty has none ([`load_of_key`]).
fn raw_of_key(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    direction: Direction,
    through: MomentBound,
    key: ContractKey,
) -> Result<BTreeMap<ContractKey, Vec<Event>>> {
    let Some(cp) = key.counterparty else {
        return Ok(BTreeMap::new());
    };
    let movements = match preloaded(org, direction, through, Some(key)) {
        Some(m) => m,
        None => {
            let mut k = RegKey::of(cp).eq(E.direction.name(), direction.code());
            if let Some(c) = key.contract {
                k = k.eq(E.contract.name(), c);
            }
            ctx.key_movements(EVENTS, org, &k, None, Some(through))?
        }
    };
    events_of(ctx, movements)
}

/// What [`load`] and [`load_of_key`] add to the events of the register: the refund-first rule of a
/// return to a non-payer, the dates of an export, the decrease of the price held until the
/// settlement, the nettings `nets` of the side, and an increase of the price before the payments of
/// its date.
fn finish(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    direction: Direction,
    mut out: BTreeMap<ContractKey, Vec<Event>>,
    nets: Vec<engine::vat::cover::Netting>,
) -> Result<BTreeMap<ContractKey, Vec<Event>>> {
    if direction == Direction::Out {
        // п. 192.2 ПКУ: a return to a buyer who is not a VAT payer lowers the liabilities only
        // with the refund of the money
        for (key, events) in out.iter_mut() {
            if !events.iter().any(|e| e.kind == EventKind::Return) {
                continue;
            }
            let card = match key.counterparty {
                Some(cp) => ctx.catalog_item_opt(&cp)?,
                None => None,
            };
            for e in events.iter_mut().filter(|e| e.kind == EventKind::Return) {
                e.refund_first = refund_first(card.as_ref().map(|c| &c.data), e.moment.date)?;
            }
        }
        for (key, events) in out.iter_mut() {
            if !is_export(ctx, *key)? {
                continue;
            }
            events.retain(|e| e.kind != EventKind::Payment);
            let mut docs: BTreeMap<Id, Option<Document>> = BTreeMap::new();
            for e in events.iter_mut() {
                let doc = match docs.get(&e.recorder) {
                    Some(d) => d.clone(),
                    None => {
                        let d = ctx.document_opt(&e.recorder)?;
                        docs.insert(e.recorder, d.clone());
                        d
                    }
                };
                let Some(doc) = doc else {
                    continue;
                };
                if e.kind == EventKind::Shipment {
                    // There is one event per rate, and an export document carries one zero rate.
                    e.gross = export_gross(ctx, *key, &doc, e.gross)?;
                }
                let md = customs_date(&doc)?;
                if md > e.moment.date {
                    e.moment = Moment::new(md, e.moment.seq);
                }
            }
            events.sort_by_key(|e| e.moment);
        }
        // By the policy on the date of the decrease, a decrease of the price waits for the
        // settlement at the new price (not for an export: its payments are no first event and are
        // left out of the timeline). The answer is about the price; a decrease of the volume of
        // services (`QTY`, code 102) keeps its own date.
        let held = |e: &Event| {
            e.kind == EventKind::Return
                && e.adjustment_reason == Some("PRICE")
                && !e.credit_as_advance
                && e.decrease_date == DecreaseDate::Own
        };
        let mut by_date: BTreeMap<Date, bool> = BTreeMap::new();
        for (key, events) in out.iter_mut() {
            if !events.iter().any(held) || is_export(ctx, *key)? {
                continue;
            }
            for e in events.iter_mut().filter(|e| held(e)) {
                let date = e.moment.date;
                let settles = match by_date.get(&date) {
                    Some(v) => *v,
                    None => {
                        let v = crate::model::policy::VatPolicy::load(ctx, org, date)?
                            .price_decrease_date
                            == crate::model::policy::PriceDecreaseDate::Settlement;
                        by_date.insert(date, v);
                        v
                    }
                };
                if settles {
                    e.decrease_date = DecreaseDate::UntilSettled;
                }
            }
        }
    }
    // The nettings of the side's debts settle the shipments of the cover. This holds for the
    // supplier side too: the money paid after a netting is an advance, the first event of the tax
    // credit (п. 198.2 ПКУ), and a netting that settles the debt at the new price completes the
    // settlement. It applies only where a payment is a first event
    // (`engine::vat::cover::nettings`), not for an export (its payments are left out).
    let mut touched = false;
    let history = if nets.is_empty() {
        None
    } else {
        Some(VatRateHistory::read(ctx)?)
    };
    for n in nets {
        let key = ContractKey {
            counterparty: n.counterparty,
            contract: n.contract,
        };
        if direction == Direction::Out && is_export(ctx, key)? {
            continue;
        }
        let (kind, vat, events) = match n.kind {
            // A contract without events of the first event has nothing to settle.
            NettingKind::Offset => match out.get_mut(&key) {
                Some(events) => (EventKind::Netting, Amount::ZERO, events),
                None => continue,
            },
            // A netting advance is kept even before the first shipment: the shipment that takes it
            // is the first event of its whole amount.
            NettingKind::IntoAdvance => (
                EventKind::NettingAdvance,
                Amount::ZERO,
                out.entry(key).or_default(),
            ),
            // A contract that takes a balance over may have no event of its own yet.
            NettingKind::Transfer => (EventKind::Transfer, n.vat, out.entry(key).or_default()),
        };
        touched = true;
        // An offset carries no VAT; a transfer carries the VAT of the balance it takes over. The
        // rate of either is the basic rate of its date.
        let (rate, percent) = match &history {
            Some(h) => {
                let rates = h.on(n.moment.date)?;
                let code = rates.standard()?.code();
                (code, rates.percent_of(code))
            }
            None => continue,
        };
        events.push(Event {
            recorder: n.recorder,
            moment: n.moment,
            kind,
            gross: n.amount,
            vat,
            rate,
            percent,
            sale_date: None,
            adjusts: None,
            adjustment_reason: None,
            credit_as_advance: false,
            refund_first: false,
            decrease_date: DecreaseDate::Own,
            invoice: n.invoice,
        });
    }
    if touched {
        for events in out.values_mut() {
            events.sort_by_key(|e| e.moment);
        }
    }
    if direction == Direction::Out {
        price_increase::before_payments(ctx, org, &mut out)?;
    }
    Ok(out)
}

fn load_raw(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    direction: Direction,
    through: MomentBound,
    only: Option<ContractKey>,
) -> Result<BTreeMap<ContractKey, Vec<Event>>> {
    let movements = match preloaded(org, direction, through, only) {
        Some(m) => m,
        None => {
            let mut filter = DimFilter::new().eq(E.direction.name(), direction.code());
            if let Some(k) = only {
                filter = filter
                    .eq_opt(E.counterparty.name(), k.counterparty)
                    .eq_opt(E.contract.name(), k.contract);
            }
            ctx.movements(
                &MovementQuery::new(EVENTS, *org)
                    .filter(filter)
                    .through(through),
            )?
        }
    };
    events_of(ctx, movements)
}

/// Turns movements of `vat_events` into events of the first event, grouped by contract.
fn events_of(
    ctx: &dyn engine::BoundedReads,
    movements: Vec<StoredMovement>,
) -> Result<BTreeMap<ContractKey, Vec<Event>>> {
    let mut out: BTreeMap<ContractKey, Vec<Event>> = BTreeMap::new();
    let history = VatRateHistory::read(ctx)?;
    let mut rates_of: BTreeMap<Date, VatRates> = BTreeMap::new();
    for m in movements {
        // A movement with a code the core does not know is no event of the first event.
        let Some(event) = m.row.dim(E.event.name()).and_then(VatEventKind::parse) else {
            continue;
        };
        let Some(kind) = EventKind::of(event) else {
            continue;
        };
        let price_increase = event == VatEventKind::PriceIncrease;
        let attrs = m.attrs_as::<VatEventAttrs>()?;
        let adjusts = if price_increase { attrs.sale } else { None };
        let amount = m.row.amount(E.amount_with_vat.name())?;
        let vat = m.row.amount(E.vat_amount.name())?;
        let bp = m.row.int(E.rate_bp.name())?;
        // `attrs.vatRate` (written by trade) tells `0` from `exempt`
        let declared = attrs
            .vat_rate
            .and_then(|r| RATE_CODES.iter().copied().find(|c| *c == r.code()));
        let rates = match rates_of.get(&m.moment.date) {
            Some(r) => r.clone(),
            None => {
                let r = history.on(m.moment.date)?;
                rates_of.insert(m.moment.date, r.clone());
                r
            }
        };
        let rate = match declared {
            Some(code) => code,
            None => rates.undeclared_code(bp, amount, vat)?,
        };
        let percent = rates.percent_of(rate);
        let sign = if m.sign < 0 {
            -Amount::from_int(1)
        } else {
            Amount::from_int(1)
        };
        let (gross, vat) = match kind {
            EventKind::Return => (-amount.abs(), -vat.abs()),
            // An offset and a netting are not movements of `vat_events` (`EventKind::of` does not
            // give them).
            EventKind::Shipment
            | EventKind::Payment
            | EventKind::Offset
            | EventKind::Netting
            | EventKind::NettingAdvance
            | EventKind::Transfer
            | EventKind::Held
            | EventKind::Credit => (amount.mul_dec(sign.decimal()), vat.mul_dec(sign.decimal())),
        };
        let key = ContractKey {
            counterparty: m.row.ref_id(E.counterparty)?,
            contract: m.row.ref_id(E.contract)?,
        };
        let sale_date = attrs.sale_date;
        let adjustment_reason = attrs.adjustment_reason.map(|r| match r {
            AdjustmentReason::Price => "PRICE",
            AdjustmentReason::Qty => "QTY",
        });
        out.entry(key).or_default().push(Event {
            recorder: m.recorder_id,
            moment: m.moment,
            kind,
            gross,
            vat,
            rate,
            percent,
            sale_date,
            adjusts,
            adjustment_reason,
            credit_as_advance: kind == EventKind::Return && attrs.credit_as_advance == Some(true),
            refund_first: false,
            decrease_date: if attrs.price_decrease == Some(true) {
                DecreaseDate::AgentPrice
            } else {
                DecreaseDate::Own
            },
            invoice: m.row.ref_id(E.invoice)?,
        });
    }
    Ok(out)
}

/// First-event cover of one counterparty/contract through a bound. With `contract = None` all
/// contracts of the counterparty are summed.
pub fn cover_of(
    ctx: &ReadCtx<'_>,
    org: &Id,
    direction: Direction,
    key: ContractKey,
    through: MomentBound,
) -> Result<Amount> {
    let by_contract = load(ctx, org, direction, through, Some(key))?;
    Ok(by_contract
        .into_values()
        .map(|events| final_cover(&walk(events)))
        .sum())
}

/// The cover of a contract key up to a moment with its history, as `(cover, rises, falls)`. `rises`
/// is the sum of the increases of the cover (each needs a tax invoice) and `falls` the sum of its
/// decreases (each needs a decreasing adjustment). A return or a refund lowers the cover at once,
/// while the invoices issued against the earlier, higher cover stay valid until the adjustment is
/// registered (пп. 192.1.1 ПКУ, the last paragraph). `cover = rises − falls`.
pub fn cover_moves_of(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    direction: Direction,
    key: ContractKey,
    through: MomentBound,
) -> Result<(Amount, Amount, Amount)> {
    let mut out = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
    for events in load(ctx, org, direction, through, Some(key))?.into_values() {
        let steps = walk(events);
        out.0 += final_cover(&steps);
        for s in &steps {
            let d = s.delta();
            if d.is_positive() {
                out.1 += d;
            } else {
                out.2 -= d;
            }
        }
    }
    Ok(out)
}

mod preload;
mod price_increase;
mod special;

pub(crate) use preload::Preload;
use preload::preloaded;
pub use special::{SpecialEvent, SpecialKind, load_special};

#[cfg(test)]
mod tests;
