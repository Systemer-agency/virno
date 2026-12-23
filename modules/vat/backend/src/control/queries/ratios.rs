//! VAT control ratios by contract: issued tax invoices and decreasing adjustments against the first
//! event, the balance of 643 against the VAT of advances and of documents awaiting registration,
//! the tax credit at risk and the expected supplier adjustments.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use engine::prelude::*;

use crate::domain::rules::DeadlineRules;
use crate::domain::text::contract_label;
use crate::invoices::documents::rows::InvoiceTotals;
use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::documents::{
    TAX_ADJUSTMENT, TAX_INVOICE, decrease_registered_on, invoice_basis, registered_incoming,
};
use crate::invoices::queries::first_event::{self, ContractKey, Direction, EventKind, Step};
use crate::invoices::registers::erpn::{self, Submitted};
use crate::model::reasons::ReasonType;
use crate::registers::vat_invoices::{InvoiceBasis, InvoiceDirection, REGISTER, VatInvoiceRecord};
use engine::acc;
use engine::accounting::registers::vat_events::{VatDirection, VatEventKind, VatEventRecord};
use engine::typed::TypedRow;
use engine::vat::Kind643;

/// A decrease of the first event of a contract (a return of goods, a refund of a payment, a lower
/// price), dated through the end of a period, that the decreasing adjustments drawn up through that
/// day do not cover in full. Until its adjustment is drawn up and registered, the liabilities are
/// not decreased (ПКУ пп. 192.1.1, останній абзац), so its VAT stays on the debit of 643.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenDecrease {
    pub date: NaiveDate,
    /// What decreased, in words of a message: «повернення товарів», «повернення оплати» …
    pub what: &'static str,
    /// The decrease of the cover (gross) and its VAT.
    pub gross: Amount,
    pub vat: Amount,
    /// The part of `gross` and of `vat` that no decreasing adjustment covers.
    pub open: Amount,
    pub open_vat: Amount,
    /// Whether the adjustment can no longer be registered at the end of the period: 1095 days have
    /// passed (п. 192.1 абз. 2 ПКУ) since the latest tax invoice of the contract's first event
    /// dated through the decrease, which is the one the adjustment would correct first
    /// (`generator::lookup::decrease_order`).
    pub expired: bool,
}

/// Control figures of one contract for a period.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContractControl {
    pub key: ContractKey,
    /// Net shipments (minus returns) and net payments of the period.
    pub shipments: Amount,
    pub payments: Amount,
    /// First-event increases of the period (tax invoices required).
    pub required: Amount,
    /// First-event decreases of the period (decreasing adjustments required).
    pub required_decrease: Amount,
    /// Issued first-event tax invoices and increasing adjustments of the period (gross).
    pub issued: Amount,
    /// Decreasing adjustments of the period (gross).
    pub decreased: Amount,
    /// Balance of 643 (Dt − Ct) at the end of the period.
    pub vat643: Amount,
    /// VAT of decreasing adjustments drawn up through the end of the period and not registered
    /// by the buyer by then: it stays on Dt 643 until the registration.
    pub awaiting_buyer: Amount,
    /// VAT of unregistered decreasing adjustments whose term has passed (1095 days from the tax
    /// invoice, п. 192.1 ПКУ). They can no longer decrease the liabilities, and the balance of 643
    /// they left is written off Дт 949 Кт 643 by a manual operation. Not in `expected643`.
    pub expired_decrease: Amount,
    /// The decreases of the first event through the end of the period that no decreasing
    /// adjustment drawn up through that day covers ([`OpenDecrease`]), in their order.
    pub open_decreases: Vec<OpenDecrease>,
    /// VAT of the [`Self::open_decreases`] whose adjustment can still be registered: the decrease
    /// of the liabilities waits for its adjustment on the debit of 643 (ПКУ пп. 192.1.1, останній
    /// абзац). Included in `expected643`; the VAT of those past the term of registration goes to
    /// `expired_decrease`.
    pub uncovered_decrease: Amount,
    /// Decreasing adjustments drawn up through the end of the period in excess of all the decreases
    /// of the first event through that day (gross): adjustments that no decrease calls for.
    pub excess_decreased: Amount,
    /// VAT of tax invoices of type 14 dated through the end of the period and not registered in
    /// ЄРПН by then: Dt 643 waits for the credit entry Dt 644 Ct 643 of the registration
    /// (п. 208.2, 198.2, 198.6 ПКУ).
    pub awaiting_registration: Amount,
    /// Compensating liabilities (пп. «а» п. 198.5, ст. 199 ПКУ) posted through the end of the
    /// period and not yet covered by a consolidated tax invoice of type 08. They are shown in the
    /// report; they have been on 641 since the event (Dt 949 Ct 641) and do not touch 643.
    pub compensating: Amount,
    /// VAT that a module accounts for on the debit of 643 at the end of the period
    /// (`engine::ports::VatLiabilityExplainer`): the liabilities of the first event of a supply
    /// whose revenue is not recognized yet, such as goods still at a commission agent.
    pub explained: Amount,
    /// Expected balance of 643: VAT of unclosed advances + `uncovered_decrease` +
    /// `awaiting_buyer` + `awaiting_registration` + `explained` (− `compensating` only under the
    /// scheme «через податкову накладну», `engine::vat::liability::pending_on_643`).
    pub expected643: Amount,
    /// The balance of 643 at the end of the period by «Вид залишку ПДВ», indexed
    /// by `Kind643::index`: «ПДВ авансу», «зменшення, що чекає реєстрації РК», «товари в
    /// комісіонера», «не визначено» (a side without a kind is counted here too).
    pub vat643_kinds: [Amount; 4],
    /// What each kind is expected to be ([`Self::expected_kinds`], filled by [`compute`]).
    pub expected643_kinds: [Amount; 4],
}

impl ContractControl {
    pub fn issue_difference(&self) -> Amount {
        self.required - self.issued
    }

    pub fn decrease_difference(&self) -> Amount {
        self.required_decrease - self.decreased
    }

    /// The part of [`Self::open_decreases`] whose adjustment can still be registered (gross).
    pub fn open_decrease(&self) -> Amount {
        self.open_decreases
            .iter()
            .filter(|d| !d.expired)
            .map(|d| d.open)
            .sum()
    }

    pub fn balance_difference(&self) -> Amount {
        self.vat643 - self.expected643
    }

    /// The expected balance of every kind of 643. «ПДВ авансу»: the VAT of the advances not closed
    /// (the rest of [`Self::expected643`]). «зменшення»: the decreases no adjustment is drawn up
    /// for (`uncovered_decrease`) and the adjustments waiting for the buyer (`awaiting_buyer`).
    /// «товари в комісіонера»: what a module explains (`explained`). «не визначено»: only what the
    /// switched-off scheme «через податкову накладну» keeps on 643 (the tax invoices of type 14
    /// awaiting registration, less the compensating liabilities waiting for the consolidated tax
    /// invoice). The sum is [`Self::expected643`].
    pub fn expected_kinds(&self) -> [Amount; 4] {
        let type14 = if engine::vat::liability::reverse_charge_on_644() {
            Amount::ZERO
        } else {
            self.awaiting_registration
        };
        let compensating = if engine::vat::liability::pending_on_643() {
            self.compensating
        } else {
            Amount::ZERO
        };
        let pending = self.uncovered_decrease + self.awaiting_buyer;
        let undefined = type14 - compensating;
        let advance = self.expected643 - pending - self.explained - undefined;
        [advance, pending, self.explained, undefined]
    }

    /// The kinds whose balance differs from the expected one, in the order of the catalog.
    pub fn kind_differences(&self) -> Vec<(Kind643, Amount)> {
        Kind643::ALL
            .into_iter()
            .map(|k| {
                (
                    k,
                    self.vat643_kinds[k.index()] - self.expected643_kinds[k.index()],
                )
            })
            .filter(|(_, d)| !d.is_zero())
            .collect()
    }

    pub fn is_ok(&self) -> bool {
        self.issue_difference().is_zero()
            && self.decrease_difference().is_zero()
            && self.balance_difference().is_zero()
            && self.kind_differences().is_empty()
    }
}

/// The contract of an issued tax invoice or adjustment (the fields `counterparty` and
/// `contract`, the same in both headers).
fn deal_key(d: &Document) -> Result<ContractKey> {
    let f = TaxInvoiceHeader::F;
    Ok(ContractKey {
        counterparty: d.header.read(f.counterparty)?.map(|r| r.id()),
        contract: d.header.read(f.contract)?.map(|r| r.id()),
    })
}

/// The VAT total of a tax invoice or an adjustment.
fn vat_of(d: &Document) -> Result<Amount> {
    // saturate: a blank total is zero, as the form shows it
    Ok(d.totals.read(InvoiceTotals::F.vat)?.unwrap_or(Amount::ZERO))
}

/// The reason type of a tax invoice (`None` if blank; a stored code that is not in the list is an
/// error naming the field).
fn reason_of(d: &Document) -> Result<Option<ReasonType>> {
    d.header.read(TaxInvoiceHeader::F.reason_type)
}

/// Whether an adjustment increases the liabilities
/// ([`crate::invoices::documents::tax_adjustment::effect`]). A blank kind is a decrease (`effect`);
/// a kind that is not in the list is an error.
fn is_increase(d: &Document) -> Result<bool> {
    crate::invoices::documents::tax_adjustment::is_increase(d)
}

/// The words of a decrease of the first event for a message: the event of the step that lowered
/// the cover the most.
fn decrease_what(step: &Step) -> &'static str {
    let Some(e) = step
        .group
        .events
        .iter()
        .filter(|e| e.gross.is_negative())
        .max_by_key(|e| e.gross.abs())
    else {
        return "зменшення першої події";
    };
    match e.kind {
        EventKind::Return => "повернення товарів",
        EventKind::Payment => "повернення оплати",
        EventKind::Shipment => match e.adjustment_reason {
            Some("PRICE") => "зменшення ціни",
            Some("QTY") => "зменшення обсягу послуг",
            _ => "зменшення відвантаження",
        },
        EventKind::Offset
        | EventKind::Netting
        | EventKind::NettingAdvance
        | EventKind::Transfer
        | EventKind::Held
        | EventKind::Credit => "зменшення першої події",
    }
}

/// Control figures of all contracts with VAT activity (sales side) for a period.
pub fn compute(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Vec<ContractControl>> {
    let end = MomentBound::end_of_day(period.last_day());
    let mut out: BTreeMap<ContractKey, ContractControl> = BTreeMap::new();
    // Every decrease of the first event through the end of the period, by contract.
    let mut decreases: BTreeMap<ContractKey, Vec<OpenDecrease>> = BTreeMap::new();
    for (key, events) in first_event::load(ctx, org, Direction::Out, end, None)? {
        let c = out.entry(key).or_insert_with(|| ContractControl {
            key,
            ..Default::default()
        });
        let mut required_vat = Amount::ZERO;
        let mut shipment_vat = Amount::ZERO;
        for step in first_event::walk(events) {
            let delta = step.delta();
            let delta_vat = step.delta_vat();
            if delta.is_negative() {
                decreases.entry(key).or_default().push(OpenDecrease {
                    date: step.group.moment.date,
                    what: decrease_what(&step),
                    gross: -delta,
                    vat: delta_vat,
                    open: -delta,
                    open_vat: delta_vat,
                    expired: false,
                });
            }
            required_vat += if delta.is_negative() {
                -delta_vat
            } else {
                delta_vat
            };
            // A step that releases held decreases repeats the events of the step they came from, so
            // they are counted there.
            if !step.released {
                for e in &step.group.events {
                    if matches!(e.kind, EventKind::Shipment | EventKind::Return) {
                        shipment_vat += e.vat;
                    }
                }
            }
            // A balance moved by a replacement of a party carries its VAT, so 643 of the contract
            // holds the VAT of its advance. An advance taken over brings the VAT of the cover it
            // brought (`shift`) onto 643 of this contract, and an advance given away takes its VAT
            // off as a shipment would. A debt taken over brings its cover and its shipment alike,
            // while a debt given away changes neither, so it adds nothing.
            let (moved, moved_vat) = step
                .group
                .events
                .iter()
                .filter(|e| e.kind == EventKind::Transfer)
                .fold((Amount::ZERO, Amount::ZERO), |(g, v), e| {
                    (g + e.gross, v + e.vat)
                });
            if moved.is_positive() {
                shipment_vat +=
                    moved_vat - engine::vat::liability::share(moved_vat, step.shift, moved);
            } else if moved.is_negative() {
                required_vat += engine::vat::liability::share(-moved_vat, step.shift, -moved);
            }
            if period.contains(step.group.moment.date) && !step.released {
                for e in &step.group.events {
                    match e.kind {
                        // The money a payment agent credited is money received.
                        EventKind::Payment | EventKind::Credit => c.payments += e.gross,
                        // The money of returned goods credited as an advance moves no money, and
                        // neither does a netting or the money a payment agent holds.
                        EventKind::Offset
                        | EventKind::Netting
                        | EventKind::NettingAdvance
                        | EventKind::Transfer
                        | EventKind::Held => {}
                        EventKind::Shipment | EventKind::Return => c.shipments += e.gross,
                    }
                }
                if delta.is_positive() {
                    c.required += delta;
                } else {
                    c.required_decrease -= delta;
                }
            }
        }
        c.expected643 = required_vat - shipment_vat;
    }
    // Decreasing adjustments waiting for the buyer's registration at the end of the period.
    for (key, vat) in expired_decreases(ctx, org, period.last_day())? {
        let c = out.entry(key).or_insert_with(|| ContractControl {
            key,
            ..Default::default()
        });
        c.expired_decrease = vat;
    }
    for (key, vat) in awaiting_buyer(ctx, org, period.last_day())? {
        let c = out.entry(key).or_insert_with(|| ContractControl {
            key,
            ..Default::default()
        });
        c.awaiting_buyer = vat;
        c.expected643 += vat;
    }
    // Tax invoices of type 14 waiting for the registration at the end of the period.
    for (key, vat) in awaiting_registration(ctx, org, period.last_day())? {
        let c = out.entry(key).or_insert_with(|| ContractControl {
            key,
            ..Default::default()
        });
        c.awaiting_registration = vat;
        // That VAT now waits on the debit of 644 (`engine::vat::liability::reverse_charge_on_644`).
        if !engine::vat::liability::reverse_charge_on_644() {
            c.expected643 += vat;
        }
    }
    // The compensating liabilities waiting for the consolidated tax invoice are those of the
    // compensating events not yet covered by a consolidated tax invoice of type 08 (п. 198.5,
    // ст. 199 ПКУ; Порядок № 1307 п. 11). Once it is drawn up, nothing waits. They stand on the
    // credit of 643 only under the scheme where the tax invoice books the liability: there the
    // event books Dt 949 Ct 643, and the consolidated tax invoice (Dt 643 Ct 641) closes that
    // credit balance. Under the scheme in force the event books Dt 949 Ct 641 at once
    // (`engine::vat::liability::direct`).
    //
    // Reads every VAT event from the earliest date chekchek accepts.
    // saturate: the start of all data: 1 January of the earliest year chekchek accepts
    let since = NaiveDate::from_ymd_opt(kernel::MIN_YEAR, 1, 1).unwrap_or(NaiveDate::MIN);
    let mut compensating: BTreeMap<ContractKey, Amount> = BTreeMap::new();
    for r in ctx.turnovers(
        first_event::EVENTS,
        org,
        since,
        period.last_day(),
        &DimFilter::new()
            .dim(VatEventRecord::F.direction, &VatDirection::Out)
            .is_in(
                VatEventRecord::F.event.name(),
                [
                    VatEventKind::NotObjectUse.code(),
                    VatEventKind::PartialUse.code(),
                    VatEventKind::ExemptUse.code(),
                ],
            ),
        &[
            VatEventRecord::F.counterparty.name(),
            VatEventRecord::F.contract.name(),
        ],
        Periodicity::None,
    )? {
        let e = VatEventRecord::F;
        let vat = r.net_amount(e.vat_amount.name())?;
        *compensating
            .entry(ContractKey::stored(
                r.dim(e.counterparty.name()),
                r.dim(e.contract.name()),
            )?)
            .or_default() += vat;
    }
    for (key, issued) in consolidated_issued(ctx, org, period.last_day())? {
        *compensating.entry(key).or_default() -= issued;
    }
    for (key, waiting) in compensating {
        let waiting = waiting.max_of(Amount::ZERO);
        if waiting.is_zero() {
            continue;
        }
        let c = out.entry(key).or_insert_with(|| ContractControl {
            key,
            ..Default::default()
        });
        c.compensating += waiting;
        // The compensating liabilities are on 641 since the event; only the scheme «через податкову
        // накладну» keeps them on the credit of 643 until the consolidated invoice.
        if engine::vat::liability::pending_on_643() {
            c.expected643 -= waiting;
        }
    }
    // The VAT that a module accounts for on the debit of 643: for goods at a commission agent, the
    // tax invoice of the transfer charged it, and the agent's report will take it to the revenue
    // (пп. «е» пп. 14.1.191, п. 187.1 ПКУ, НП(С)БО 15 п. 8).
    // Asks every module that explains it (`Many`; with none, nothing is explained).
    for port in ctx
        .app()
        .contributions::<dyn engine::ports::VatLiabilityExplainer>()
    {
        for e in port.item().explained_643(ctx, org, period.last_day())? {
            let key = ContractKey {
                counterparty: Some(e.counterparty),
                contract: Some(e.contract),
            };
            let c = out.entry(key).or_insert_with(|| ContractControl {
                key,
                ..Default::default()
            });
            c.explained += e.vat;
            c.expected643 += e.vat;
        }
    }
    // Issued documents of the period.
    for r in ctx.turnovers(
        REGISTER,
        org,
        period.first_day(),
        period.last_day(),
        &DimFilter::new()
            .dim(VatInvoiceRecord::F.direction, &InvoiceDirection::Out)
            .is_in(
                VatInvoiceRecord::F.basis.name(),
                [InvoiceBasis::Shipment.code(), InvoiceBasis::Payment.code()],
            ),
        &[
            VatInvoiceRecord::F.counterparty.name(),
            VatInvoiceRecord::F.contract.name(),
            VatInvoiceRecord::F.kind.name(),
        ],
        Periodicity::None,
    )? {
        let v = VatInvoiceRecord::F;
        let key = ContractKey::stored(r.dim(v.counterparty.name()), r.dim(v.contract.name()))?;
        let c = out.entry(key).or_insert_with(|| ContractControl {
            key,
            ..Default::default()
        });
        c.issued += r.receipt.amount(v.base.name())? + r.receipt.amount(v.vat.name())?;
        c.decreased += r.expense.amount(v.base.name())? + r.expense.amount(v.vat.name())?;
    }
    // Finds the decreases of the first event that no decreasing adjustment drawn up through the end
    // of the period covers. The adjustments are taken against the decreases in their order, and
    // what is left waits for its adjustment on the debit of 643 (the state before the adjustment).
    let adjusted = decreasing_adjustments(ctx, org, since, period.last_day())?;
    let mut invoices: Option<BTreeMap<ContractKey, Vec<NaiveDate>>> = None;
    for (key, mut list) in decreases {
        // A contract without decreasing adjustments covers nothing.
        let mut left = match adjusted.get(&key) {
            Some(a) => *a,
            None => Amount::ZERO,
        };
        for d in &mut list {
            let take = left.min_of(d.gross).max_of(Amount::ZERO);
            left -= take;
            d.open = d.gross - take;
            d.open_vat = if d.open == d.gross {
                d.vat
            } else if d.open.is_zero() {
                Amount::ZERO
            } else {
                Amount::allocate(d.vat, &[d.open.decimal(), take.decimal()])?[0]
            };
        }
        list.retain(|d| d.open.is_positive());
        let c = out.entry(key).or_insert_with(|| ContractControl {
            key,
            ..Default::default()
        });
        c.excess_decreased = left.max_of(Amount::ZERO);
        if list.is_empty() {
            continue;
        }
        let invoices = match &mut invoices {
            Some(i) => i,
            None => invoices.insert(first_event_invoice_dates(ctx, org, period.last_day())?),
        };
        for d in &mut list {
            // The latest tax invoice of the contract dated through the decrease.
            let latest = invoices
                .get(&key)
                .and_then(|dates| dates.iter().filter(|t| **t <= d.date).max().copied());
            d.expired = match latest {
                Some(t) => {
                    DeadlineRules::load(ctx, t)?.final_registration_day(t) < period.last_day()
                }
                None => false,
            };
            if d.expired {
                c.expired_decrease += d.open_vat;
            } else {
                c.uncovered_decrease += d.open_vat;
                c.expected643 += d.open_vat;
            }
        }
        c.open_decreases = list;
    }
    // Reads the balances of 643 by «Вид залишку ПДВ»; an id that no kind names counts as «не
    // визначено».
    let balances = ctx.account_balance(
        org,
        &AccountQuery::new(acc::TAX_LIABILITIES.code()).by_subconto(3),
        end,
    )?;
    let mut ids: HashMap<String, Kind643> = HashMap::new();
    for k in Kind643::ALL {
        if let Some(r) = k.item().find(ctx)? {
            ids.insert(r.id().to_string(), k);
        }
    }
    let mut by_key: HashMap<ContractKey, (Amount, [Amount; 4])> = HashMap::new();
    for b in &balances {
        // A side without a kind (or with an id no kind names) counts as «не визначено».
        let kind = match b.sub[2].as_deref().and_then(|s| ids.get(s).copied()) {
            Some(k) => k,
            None => Kind643::Undefined,
        };
        let e = by_key
            .entry(ContractKey::stored(
                b.sub[0].as_deref(),
                b.sub[1].as_deref(),
            )?)
            .or_default();
        e.0 += b.net();
        e.1[kind.index()] += b.net();
    }
    for (key, (net, kinds)) in by_key {
        let c = out.entry(key).or_insert_with(|| ContractControl {
            key,
            ..Default::default()
        });
        c.vat643 = net;
        c.vat643_kinds = kinds;
    }
    for c in out.values_mut() {
        c.expected643_kinds = c.expected_kinds();
    }
    Ok(out.into_values().collect())
}

/// The posted tax invoices and adjustments of one organization, read once for a pass that queries
/// the functions below for many months ([`PostedHeads::enter`]).
struct Posted {
    org: Id,
    through: NaiveDate,
    docs: Vec<std::rc::Rc<Document>>,
}

thread_local! {
    static POSTED: std::cell::RefCell<Option<std::rc::Rc<Posted>>> =
        const { std::cell::RefCell::new(None) };
}

/// The scope of a pass that computes the control for many months of one organization. «ПН не
/// складено» calls [`compute`] for every month of three years, and each call would read the tax
/// invoices and the adjustments from the start five times. So they are read once, through the last
/// day of the pass, and [`posted`] through an earlier day takes its part of them, in the same
/// order. Nothing outlives the scope (no cache of results); the first scope of a thread owns it, a
/// nested one changes nothing.
pub(crate) struct PostedHeads {
    owner: bool,
}

impl PostedHeads {
    /// Reads the posted tax invoices and adjustments of `org` dated through `through`.
    pub(crate) fn enter(ctx: &ReadCtx<'_>, org: &Id, through: NaiveDate) -> Result<PostedHeads> {
        if POSTED.with(|p| p.borrow().is_some()) {
            return Ok(PostedHeads { owner: false });
        }
        let docs = read_posted(ctx, org, &[TAX_INVOICE, TAX_ADJUSTMENT], through)?
            .into_iter()
            .map(std::rc::Rc::new)
            .collect();
        let posted = Posted {
            org: *org,
            through,
            docs,
        };
        POSTED.with(|p| *p.borrow_mut() = Some(std::rc::Rc::new(posted)));
        Ok(PostedHeads { owner: true })
    }
}

impl Drop for PostedHeads {
    fn drop(&mut self) {
        if self.owner {
            POSTED.with(|p| *p.borrow_mut() = None);
        }
    }
}

/// The posted documents of `types` of `org` dated through `end` and not marked for deletion, with
/// their headers and totals only, because every rule here reads the reason, the kind, the contract
/// and the VAT of the totals, never a row. Taken from the scope of [`PostedHeads`] when it holds
/// them.
fn posted(
    ctx: &ReadCtx<'_>,
    org: &Id,
    types: &[&str],
    end: NaiveDate,
) -> Result<Vec<std::rc::Rc<Document>>> {
    let held = POSTED.with(|p| p.borrow().clone());
    if let Some(held) = held.filter(|h| h.org == *org && end <= h.through) {
        return Ok(held
            .docs
            .iter()
            .filter(|d| d.date <= end && types.contains(&d.doc_type.as_str()))
            .cloned()
            .collect());
    }
    Ok(read_posted(ctx, org, types, end)?
        .into_iter()
        .map(std::rc::Rc::new)
        .collect())
}

/// [`posted`] read by a statement, by date and number in the day.
fn read_posted(
    ctx: &ReadCtx<'_>,
    org: &Id,
    types: &[&str],
    end: NaiveDate,
) -> Result<Vec<Document>> {
    ctx.all_document_heads(&DocFilter {
        org: Some(*org),
        types: Some(types.iter().map(|t| (*t).to_string()).collect()),
        to: Some(end),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })
}

/// VAT of the posted consolidated tax invoices of types 08 and 09 (the compensating liabilities
/// of п. 198.5 ПКУ and ст. 199 ПКУ) dated through `end`, with their adjustments (an increase on its
/// date, a decrease once registered by `end`), by contract.
pub fn consolidated_issued(
    ctx: &ReadCtx<'_>,
    org: &Id,
    end: NaiveDate,
) -> Result<BTreeMap<ContractKey, Amount>> {
    let docs = posted(ctx, org, &[TAX_INVOICE, TAX_ADJUSTMENT], end)?;
    let consolidated = |d: &Document| -> Result<bool> {
        Ok(matches!(
            reason_of(d)?,
            Some(ReasonType::NotObjectSupplies | ReasonType::ExemptSupplies)
        ))
    };
    let mut out: BTreeMap<ContractKey, Amount> = BTreeMap::new();
    for d in docs {
        let vat = if d.doc_type == TAX_INVOICE {
            if !consolidated(&d)? {
                continue;
            }
            vat_of(&d)?
        } else {
            let Some(ti) = d.header.read(TaxAdjustmentHeader::F.tax_invoice)? else {
                continue;
            };
            let of_consolidated = match ctx.document_opt(&ti.id())? {
                Some(t) => consolidated(&t)?,
                None => false,
            };
            if !of_consolidated {
                continue;
            }
            if is_increase(&d)? {
                vat_of(&d)?
            } else if decrease_registered_on(ctx, &d)?.is_some_and(|on| on <= end) {
                -vat_of(&d)?
            } else {
                continue;
            }
        };
        let key = deal_key(&d)?;
        *out.entry(key).or_default() += vat;
    }
    Ok(out)
}

/// Decreasing adjustments of the first event dated `since` through `end`, registered or not, gross,
/// by contract: the expense side of the `OUT` movements of `vat.invoices` with the bases shipment
/// and payment. They are what covers the decreases of the first event through that day.
fn decreasing_adjustments(
    ctx: &ReadCtx<'_>,
    org: &Id,
    since: NaiveDate,
    end: NaiveDate,
) -> Result<BTreeMap<ContractKey, Amount>> {
    let v = VatInvoiceRecord::F;
    let mut out: BTreeMap<ContractKey, Amount> = BTreeMap::new();
    for r in ctx.turnovers(
        REGISTER,
        org,
        since,
        end,
        &DimFilter::new()
            .dim(v.direction, &InvoiceDirection::Out)
            .is_in(
                v.basis.name(),
                [InvoiceBasis::Shipment.code(), InvoiceBasis::Payment.code()],
            ),
        &[v.counterparty.name(), v.contract.name()],
        Periodicity::None,
    )? {
        *out.entry(ContractKey::stored(
            r.dim(v.counterparty.name()),
            r.dim(v.contract.name()),
        )?)
        .or_default() += r.expense.amount(v.base.name())? + r.expense.amount(v.vat.name())?;
    }
    Ok(out)
}

/// Dates of the posted tax invoices of the first event (shipment and payment bases) dated through
/// `end`, by contract.
fn first_event_invoice_dates(
    ctx: &ReadCtx<'_>,
    org: &Id,
    end: NaiveDate,
) -> Result<BTreeMap<ContractKey, Vec<NaiveDate>>> {
    let docs = posted(ctx, org, &[TAX_INVOICE], end)?;
    let mut out: BTreeMap<ContractKey, Vec<NaiveDate>> = BTreeMap::new();
    for d in docs {
        if !matches!(
            invoice_basis(&d)?,
            InvoiceBasis::Shipment | InvoiceBasis::Payment
        ) {
            continue;
        }
        out.entry(deal_key(&d)?).or_default().push(d.date);
    }
    Ok(out)
}

/// Whether a decreasing adjustment can no longer be registered on `end`: its last day of
/// registration (1095 days from the tax invoice it adjusts, п. 192.1 абз. 2 ПКУ)
/// has passed.
fn past_registration_term(ctx: &ReadCtx<'_>, d: &Document, end: NaiveDate) -> Result<bool> {
    Ok(crate::invoices::registers::erpn::simulator::final_registration_day(ctx, d)?.0 < end)
}

/// VAT of posted decreasing adjustments dated through `end`, not registered by then and past
/// their term of registration ([`past_registration_term`]), by contract.
pub fn expired_decreases(
    ctx: &ReadCtx<'_>,
    org: &Id,
    end: NaiveDate,
) -> Result<BTreeMap<ContractKey, Amount>> {
    let docs = posted(ctx, org, &[TAX_ADJUSTMENT], end)?;
    let mut out: BTreeMap<ContractKey, Amount> = BTreeMap::new();
    for d in docs {
        if is_increase(&d)?
            || decrease_registered_on(ctx, &d)?.is_some_and(|on| on <= end)
            || !past_registration_term(ctx, &d, end)?
        {
            continue;
        }
        let key = deal_key(&d)?;
        *out.entry(key).or_default() += vat_of(&d)?;
    }
    Ok(out)
}

/// VAT of posted decreasing adjustments dated through `end` and not registered in ЄРПН by the end
/// of that day, by contract. Only those **the buyer registers** count
/// ([`crate::invoices::registers::erpn::simulator::buyer_registers`], п. 192.1 абз. 3, 5 ПКУ):
/// their decrease waits on the debit of 643 until the buyer registers them (пп. 192.1.1, останній
/// абзац). An adjustment that the supplier registers itself never waits on 643. These are
/// adjustments to a consolidated tax invoice (the annual recalculation of the share, п. 199.4), to
/// a tax invoice with a reason type, or to a non-payer. The document that decreased the liabilities
/// has already booked the decrease on 641 (the recalculation of the share as a red storno Дт 949 Кт
/// 641), so it is no part of the expected balance (e.g. 523,02 expected on 643 after the
/// recalculation of the share).
pub fn awaiting_buyer(
    ctx: &ReadCtx<'_>,
    org: &Id,
    end: NaiveDate,
) -> Result<BTreeMap<ContractKey, Amount>> {
    let docs = posted(ctx, org, &[TAX_ADJUSTMENT], end)?;
    let mut out: BTreeMap<ContractKey, Amount> = BTreeMap::new();
    for d in docs {
        if is_increase(&d)?
            || !crate::invoices::registers::erpn::simulator::buyer_registers(ctx, &d)?
        {
            continue;
        }
        if decrease_registered_on(ctx, &d)?.is_some_and(|on| on <= end) {
            continue;
        }
        if past_registration_term(ctx, &d, end)? {
            continue;
        }
        let key = deal_key(&d)?;
        *out.entry(key).or_default() += vat_of(&d)?;
    }
    Ok(out)
}

/// VAT of posted tax invoices of type 14 (services of a nonresident) dated through `end` and not
/// registered in ЄРПН by the end of that day, by contract. Their liability is booked from the date
/// of the invoice (п. 208.2 ПКУ) and the tax credit only on registration (п. 198.2, 198.6 ПКУ).
/// Until then the VAT waits on the debit of 644 (`engine::vat::liability::reverse_charge_on_644`;
/// on 643 in the scheme «через податкову накладну»), which is a legal balance, not a mismatch.
pub fn awaiting_registration(
    ctx: &ReadCtx<'_>,
    org: &Id,
    end: NaiveDate,
) -> Result<BTreeMap<ContractKey, Amount>> {
    let docs = posted(ctx, org, &[TAX_INVOICE], end)?;
    let mut out: BTreeMap<ContractKey, Amount> = BTreeMap::new();
    for d in docs {
        if reason_of(&d)? != Some(ReasonType::NonresidentServices) {
            continue;
        }
        let registered = erpn::submission_in(ctx, &d.org, engine::typed::AnyDocRef(d.id))?
            .filter(|r| r.status == Submitted::Registered)
            .and_then(|r| r.registered_at);
        if registered.is_some_and(|on| on <= end) {
            continue;
        }
        let key = deal_key(&d)?;
        *out.entry(key).or_default() += vat_of(&d)?;
    }
    Ok(out)
}

/// Whether purchases from a counterparty give a tax credit through incoming tax invoices, that is,
/// whether the supplier is a resident VAT payer. Imports (their credit comes from the customs
/// declaration) and purchases from non-payers have no ПН.
fn issues_tax_invoices(
    ctx: &ReadCtx<'_>,
    counterparty: Option<Id>,
    period: Period,
) -> Result<bool> {
    let Some(cp) = counterparty else {
        return Ok(false);
    };
    let Some(item) = ctx.catalog_item_opt(&cp)? else {
        return Ok(false);
    };
    // A VAT payer in the period (dated card data): registered or annulled within it still issues
    // the tax invoices of its days as a payer.
    Ok(
        engine::vat::counterparty_vat_payer_on(&item.data, period.first_day())?
            || engine::vat::counterparty_vat_payer_on(&item.data, period.last_day())?,
    )
}

/// Purchase contracts that should have tax invoices, as `(key, cover, registered)` at the end of a
/// period: `cover` is the first event of purchases, and `registered` is the net registered incoming
/// tax invoices and adjustments (gross). Contracts with suppliers that issue no ПН and contracts
/// without VAT in their events are skipped. `opening` is the part of `cover` that the opening
/// balances entered (their tax invoices were registered before the books of the program, ПКУ
/// п. 198.2, 198.6; [`first_event::is_opening`]).
fn purchase_balances(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<Vec<(ContractKey, Amount, Amount, Amount)>> {
    let end = MomentBound::end_of_day(period.last_day());
    let mut out = Vec::new();
    for (key, events) in first_event::load(ctx, org, Direction::In, end, None)? {
        if events.iter().all(|e| e.vat.is_zero())
            || !issues_tax_invoices(ctx, key.counterparty, period)?
        {
            continue;
        }
        let steps = first_event::walk(events);
        let cover = first_event::final_cover(&steps);
        let opening = first_event::opening_rises(ctx, &steps, None)?;
        let registered = registered_incoming(ctx, org, key, end, None)?;
        out.push((key, cover, opening, registered));
    }
    Ok(out)
}

/// Purchases: a first event without registered incoming tax invoices at the end of a period, as
/// `(contract, cover, registered)`. The first event of the opening balances needs no tax invoice in
/// the program and is left out of `cover`, as on the sales side (`vat.invoices_cover_first_event`).
pub fn credit_at_risk(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<Vec<(ContractKey, Amount, Amount)>> {
    Ok(purchase_balances(ctx, org, period)?
        .into_iter()
        .map(|(key, cover, opening, registered)| {
            (key, (cover - opening).max_of(Amount::ZERO), registered)
        })
        .filter(|(_, cover, registered)| cover > registered)
        .collect())
}

/// Purchases: registered tax credit above the first event at the end of a period, as
/// `(contract, cover, registered)`. It comes from a return to the supplier or a refund of a
/// prepayment without the supplier's decreasing adjustment.
pub fn adjustment_expected(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<Vec<(ContractKey, Amount, Amount)>> {
    // Takes the whole cover, including that of the opening balances: an incoming tax invoice
    // entered for an opening debt is not an excess (the excess of the sales side is measured the
    // same way).
    Ok(purchase_balances(ctx, org, period)?
        .into_iter()
        .map(|(key, cover, _, registered)| (key, cover, registered))
        .filter(|(_, cover, registered)| registered > cover)
        .collect())
}

/// A human-readable name of a contract key: `ТОВ «Альфа-Маркет», договір поставки № П-1`. The
/// counterparty's name is printed as it is (`ТОВ «Альфа-Маркет»`, `ФОП Коваленко Ірина Василівна`),
/// without a second pair of quotes. A contract named «Договір …» is printed as it is (with a
/// lower-case first letter after the comma), any other contract name as `договір «…»`.
pub fn key_label(ctx: &ReadCtx<'_>, key: ContractKey) -> Result<String> {
    let cp = match key.counterparty {
        Some(c) => ctx.repr(&c.to_string())?.trim().to_string(),
        None => "без контрагента".to_string(),
    };
    Ok(match key.contract {
        Some(c) => format!("{cp}, {}", contract_label(&ctx.repr(&c.to_string())?)),
        None => format!("{cp} (без договору)"),
    })
}
