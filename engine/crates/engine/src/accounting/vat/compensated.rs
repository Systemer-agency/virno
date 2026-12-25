//! The goods whose input VAT charges no п. 198.5 ПКУ liabilities at an untaxed use, and the part of
//! an untaxed use of goods that they cover.
//!
//! **Basis.** п. 198.5 ПКУ, абз. 1: the payer charges the liabilities «за товарами/послугами,
//! необоротними активами, придбаними (виготовленими) з податком на додану вартість (для
//! товарів/послуг, необоротних активів, придбаних або виготовлених до 1 липня 2015 року, - у разі
//! якщо під час такого придбання або виготовлення суми податку були включені до складу податкового
//! кредиту), у разі якщо такі товари/послуги … призначаються для їх використання або починають
//! використовуватися: а) в операціях, що не є об'єктом оподаткування …; б) в операціях, звільнених
//! від оподаткування …», once per purchase, at the first of the two events. Two kinds of goods
//! charge nothing at the use:
//!
//! * **compensated at the purchase**: a purchase marked «Лише у звільнених від оподаткування
//!   операціях» or «Лише в операціях, що не є об'єктом оподаткування» on the supplier's tax invoice
//!   has that designation from the purchase, and its liabilities are charged on the date of the
//!   purchase (`mod-vat`). Selling its goods exempt or where they are not an object of VAT, or
//!   handing them over to a charity, is not a new use of that credit;
//! * **bought without VAT**: goods whose rows in the purchase bear no VAT (the seller is not a VAT
//!   payer, «Без ПДВ — продавець не є платником ПДВ», or the supply is exempt, at the zero rate or
//!   not an object), whatever the rows of the other goods of the same document bear. They were not
//!   bought «з податком на додану вартість», so there is no credit to compensate
//!   ([`super::goods_vat`], [`bought_without_vat`]).
//!
//! Goods bought with the whole credit and used that way charge the liabilities at the use
//! ([`super::conditional`]).
//!
//! **Which goods of the item.** The goods bought with the compensated credit go to the item's
//! untaxed uses first (the credit is compensated once). The rest follow the stock valuation method
//! (the units the books write off). Under FIFO these are the layers of the stock in their order,
//! each by its purchase (`Pools::split_fifo`). Under the weighted average cost the batches lose
//! their individuality (НП(С)БО 9 п. 18, 19), so the goods bought with the credit, without VAT, of
//! ст. 199 and with the credit pending are taken in the proportion they are in the item's stock on
//! the day of the use, and every issue, a taxed one too, takes its proportion (`AverageParts` over
//! [`crate::accounting::stock::vat_parts`]). The document of the use stores the parts in the mark
//! of the costing request ([`super::conditional::with_covered`]); the conditional supply calculator
//! charges the liabilities on the rest of the written-off cost, and the columns 6–9 of table 2 of
//! Д4 take the compensated part as the purchase used (`mod-vat`, [`Compensated::uses`]). A purchase
//! entered after the use (or later dated before it) changes the part: the use then stores a part
//! that the walk no longer gives. [`Compensated::stale`] finds it, the documents warn
//! «перепроведіть», and the repost check of the books lists it («потребує перепроведення»).

use std::collections::BTreeMap;

use kernel::{Amount, Date, Id, Moment, MomentBound, Qty};

use super::conditional::{
    ConditionalTarget, Covered, MixedPart, PartCosts, PendingPart, TaxedLayer, Use, mark_of,
};
use super::goods_vat::{GoodsVat, goods_vat, purchase_without_vat};
use crate::accounting::caps::Cap;
use crate::accounting::invariants::notices::EngineVatNotice;
use crate::accounting::ports::{CompensatingTiming, PurchaseCredit, PurchaseTaxInvoices};
use crate::accounting::settlements::Side;
use crate::accounting::stock::register::StockRecord;
use crate::accounting::stock::vat_parts::{IssueKind, Pool, StockParts, Taken};
use crate::accounting::tax_profile::TaxProfileReadExt;
use crate::error::Result;
use crate::notice::Notice;
use crate::platform::document::Document;
use crate::platform::ledger::registers::{DimFilter, MovementQuery};
use crate::posting::PostingReads;
use crate::posting::memo::CallMemo;

/// The goods of an organization bought with the input VAT compensated at the purchase, per item:
/// `(date, quantity)` in date order ([`PurchaseTaxInvoices::compensated_goods`]). The goods bought
/// without VAT, those for the use of ст. 199 ПКУ and the purchases whose credit is pending are read
/// per item during the walk ([`bought_without_vat`], [`PurchaseTaxInvoices::purchase_credit`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Compensated {
    by_item: BTreeMap<Id, Vec<(Date, Qty)>>,
}

/// An untaxed use of goods (an exempt supply or a supply that is not an object of VAT: a costing
/// request marked with the use «а» or «б» of п. 198.5 ПКУ) and the parts of it covered, as its mark
/// stores them, by the goods bought with the compensated credit (`compensated`), without VAT
/// (`without_vat`), with the use of ст. 199 ПКУ (`mixed`) and with the credit pending at the use
/// (`pending`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompensatedUse {
    pub recorder: Id,
    pub register: String,
    pub line_no: i64,
    pub moment: Moment,
    pub use_: Use,
    pub qty: Qty,
    pub compensated: Qty,
    pub without_vat: Qty,
    pub mixed: Vec<MixedPart>,
    pub pending: Vec<PendingPart>,
    /// The batches charged at the use under FIFO ([`Covered::taxed`]).
    pub layers: Vec<TaxedLayer>,
    /// The mark's rate bears VAT: the use charges the liabilities on what is not covered.
    pub taxed: bool,
    /// The warehouse of the `stock` request (for the FIFO layers).
    pub warehouse: Option<Id>,
    /// The purchase price of the parts under the average cost, as the mark stores it.
    pub costs: Option<PartCosts>,
}

impl CompensatedUse {
    /// The parts of the use.
    pub fn covered(&self) -> Covered {
        Covered {
            compensated: self.compensated,
            without_vat: self.without_vat,
            mixed: self.mixed.clone(),
            pending: self.pending.clone(),
            taxed: self.layers.clone(),
            costs: self.costs.clone(),
        }
    }
}

/// A use whose stored parts differ from those the purchases give now ([`Compensated::stale`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleUse {
    pub recorder: Id,
    pub moment: Moment,
    pub item: Id,
    /// As stored in the mark.
    pub stored: Covered,
    /// As the walk over the purchases gives it now.
    pub due: Covered,
}

/// A receipt of an item's goods by a purchase (its own batch) and what it tells about their VAT. A
/// purchase that names the item in rows with VAT and in rows without it gives two of them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Receipt {
    purchase: Id,
    date: Date,
    qty: Qty,
    kind: ReceiptKind,
}

/// The VAT of a purchase ([`Receipt`]).
#[derive(Debug, Clone, PartialEq, Eq)]
enum ReceiptKind {
    /// Bought without VAT ([`super::goods_vat`]): no credit to compensate.
    WithoutVat,
    /// Bought with VAT: its tax credit as the VAT module reports it (`None` without the VAT
    /// module).
    WithVat(Option<PurchaseCredit>),
}

/// Whether the liabilities for the goods of a purchase with the credit `credit`, used on `on`, wait
/// for the credit ([`CompensatingTiming::CreditRight`]). `Some(None)` if there is no tax invoice
/// yet; `Some(Some(date))` if it was registered in a period later than the use; else `None` (the
/// credit exists in the period of the use, or the invoice charged its liabilities itself).
fn pending_credit(credit: &PurchaseCredit, on: Date) -> Option<Option<Date>> {
    use chrono::Datelike;
    match credit {
        PurchaseCredit::None => Some(None),
        PurchaseCredit::Registered { registered }
            if (registered.year(), registered.month()) > (on.year(), on.month()) =>
        {
            Some(Some(*registered))
        }
        PurchaseCredit::Registered { .. }
        | PurchaseCredit::Compensated
        | PurchaseCredit::Mixed { .. } => None,
    }
}

/// A layer of an item's stock at a use: the batch (the receipt) and its remaining quantity, in FIFO
/// issue order.
type Layer = (Id, Qty);

/// The goods of `item` bought so: the compensated ones, those of ст. 199 ПКУ and the receipts of
/// its purchases (without VAT or with VAT and their credit).
struct Pools {
    compensated: Vec<(Date, Qty)>,
    receipts: Vec<Receipt>,
    timing: CompensatingTiming,
}

impl Pools {
    fn bought(&self, on: Date) -> (Qty, Qty) {
        let compensated = self
            .compensated
            .iter()
            .filter(|(d, _)| *d <= on)
            .fold(Qty::ZERO, |acc, (_, q)| acc + *q);
        let without_vat = self
            .receipts
            .iter()
            .filter(|r| r.date <= on && r.kind == ReceiptKind::WithoutVat)
            .fold(Qty::ZERO, |acc, r| acc + r.qty);
        (compensated, without_vat)
    }

    fn is_empty(&self) -> bool {
        self.compensated.is_empty() && self.receipts.is_empty()
    }

    /// The kinds of goods in `layer` units of `batch`, with VAT first: one for a batch of one kind
    /// (`None` when it is not from a purchase); a batch bought partly without VAT is divided in the
    /// proportion of its receipt.
    fn kinds_of(&self, batch: &Id, layer: Qty) -> Vec<(Option<&ReceiptKind>, Qty)> {
        let sum = |without: bool| {
            self.receipts
                .iter()
                .filter(|r| r.purchase == *batch && (r.kind == ReceiptKind::WithoutVat) == without)
                .fold((None, Qty::ZERO), |(_, acc), r| {
                    (Some(&r.kind), acc + r.qty)
                })
        };
        let ((with, with_qty), (without, without_qty)) = (sum(false), sum(true));
        match (with, without) {
            (Some(_), Some(_)) => {
                let (w, n) = super::goods_vat::portions(layer, with_qty, without_qty);
                vec![(with, w), (without, n)]
            }
            (Some(_), None) | (None, None) => vec![(with, layer)],
            (None, Some(_)) => vec![(without, layer)],
        }
    }

    /// The parts of a use on `on` that `part` units of one kind of `batch` give.
    fn layer_part(&self, kind: Option<&ReceiptKind>, batch: Id, part: Qty, on: Date) -> Covered {
        // The batch is charged at the use on its whole cost (the base is its purchase cost).
        let taxed = |share: Option<kernel::VatCreditCoef>| Covered {
            taxed: vec![TaxedLayer {
                batch,
                qty: part,
                share,
            }],
            ..Covered::NONE
        };
        match kind {
            Some(ReceiptKind::WithoutVat) => Covered {
                without_vat: part,
                ..Covered::NONE
            },
            Some(ReceiptKind::WithVat(Some(PurchaseCredit::Mixed {
                invoice,
                taxable_share,
            }))) => Covered {
                mixed: vec![MixedPart {
                    invoice: *invoice,
                    qty: part,
                    taxable_share: *taxable_share,
                }],
                ..taxed(Some(*taxable_share))
            },
            Some(ReceiptKind::WithVat(Some(credit)))
                if self.timing == CompensatingTiming::CreditRight =>
            {
                match pending_credit(credit, on) {
                    Some(date) => Covered {
                        pending: vec![PendingPart {
                            purchase: batch,
                            qty: part,
                            credit: date,
                        }],
                        ..Covered::NONE
                    },
                    None => taxed(None),
                }
            }
            Some(ReceiptKind::WithVat(_)) | None => taxed(None),
        }
    }

    /// The parts of a use of `qty` on `on` under FIFO (the units the books write off). The
    /// compensated goods come first (a provisional decision: the order of the goods bought for an
    /// untaxed use is open). The rest of the use then comes from the `layers` of the stock in their
    /// order, skipping the layers of the compensated purchases. Each layer is judged by its
    /// purchase: without VAT, of ст. 199, with the credit pending, or with the whole credit (a
    /// layer that is not from a purchase, such as an opening balance, a surplus or a production,
    /// too: the rate of the card decides). A batch bought partly with VAT and partly without it is
    /// taken in the proportion of its receipt ([`Pools::kinds_of`]). What the layers do not cover is taken from the skipped
    /// compensated layers, and after that it counts as with the whole credit.
    fn split_fifo(&self, qty: Qty, on: Date, taken: &Covered, layers: &[Layer]) -> Covered {
        let (compensated_bought, _) = self.bought(on);
        let mut compensated = rest(qty, compensated_bought, taken.compensated);
        let mut left = qty - compensated;
        let mut out = Covered::NONE;
        let mut skipped = Qty::ZERO;
        for (batch, layer) in layers {
            if !left.is_positive() {
                break;
            }
            // The goods of a compensated purchase are skipped; the use takes the kinds of the rest
            // in their proportion.
            let mut free = *layer;
            let mut skip = false;
            for (kind, qty) in self.kinds_of(batch, *layer) {
                if let Some(ReceiptKind::WithVat(Some(PurchaseCredit::Compensated))) = kind {
                    skipped += qty;
                    free -= qty;
                    skip = true;
                }
            }
            let part = left.min_of(free);
            if !part.is_positive() {
                continue;
            }
            left -= part;
            let kinds = if skip {
                vec![(Some(&ReceiptKind::WithoutVat), part)]
            } else {
                self.kinds_of(batch, part)
            };
            for (kind, qty) in kinds {
                if qty.is_positive() {
                    out = out.plus(&self.layer_part(kind, *batch, qty, on));
                }
            }
        }
        let extra = left.min_of(skipped);
        if extra.is_positive() {
            compensated += extra;
        }
        out.compensated = compensated;
        out
    }
}

/// The layers of `item` (in `warehouse`, when given) left before `at`, after what the earlier rows
/// of the same document took (`took`), in FIFO issue order: by the moment of the batch's receipt (a
/// batch that is not a document comes first).
fn layers_at(
    ctx: &dyn PostingReads,
    org: &Id,
    warehouse: Option<crate::typed::Ref<crate::kinds::Warehouse>>,
    item: crate::typed::Ref<crate::kinds::Item>,
    at: Moment,
    took: &[Layer],
) -> Result<Vec<Layer>> {
    let warehouse = warehouse.map(|r| r.id());
    let item = &item.id();
    let mut filter = DimFilter::new().eq(StockRecord::F.item.name(), item);
    if let Some(w) = warehouse {
        filter = filter.eq(StockRecord::F.warehouse.name(), w);
    }
    let rows = ctx.balance(
        StockRecord::CODE,
        org,
        MomentBound::Before(at),
        &filter,
        &[StockRecord::F.batch.name()],
    )?;
    let mut out: Vec<(Option<Moment>, Id, Qty)> = Vec::new();
    for row in rows {
        // A layer without a document batch is not a purchase layer.
        let batch = row.dim(StockRecord::F.batch.name());
        let Some(batch) = crate::stored_id(batch, "партія регістру запасів")?
        else {
            continue;
        };
        let took_of = took
            .iter()
            .filter(|(b, _)| *b == batch)
            .fold(Qty::ZERO, |acc, (_, q)| acc + *q);
        let qty = row.qty(StockRecord::F.qty.name())? - took_of;
        if !qty.is_positive() {
            continue;
        }
        let moment = ctx.document_opt(&batch)?.map(|d| d.moment());
        out.push((moment, batch, qty));
    }
    out.sort_by_key(|(m, b, _)| (*m, *b));
    Ok(out.into_iter().map(|(_, b, q)| (b, q)).collect())
}

/// The purchase price of `qty` units of the batch `batch` of `item` of `org` taken at `at` under
/// FIFO, from its movements before that moment (not those of the recorder `except`), where the
/// earlier rows of the document have already taken `took` of its units. The batch is replayed as
/// one pool of [`StockParts`]: its receipt at its amount; a cost of the purchase entered afterwards
/// (a movement of value only by another document, not the costing), when that cost was bought with
/// the credit; and every issue at its share. The units of the batch bought without VAT are kept apart
/// ([`GoodsVat`]), so the price is that of the units bought with it. An internal transfer (the costing moves the batch and
/// the net quantity of the request is zero) changes nothing. `None` if the batch has no units to
/// price.
fn batch_price(
    ctx: &dyn PostingReads,
    org: &Id,
    (item, batch): (&Id, Id),
    (at, except): (Moment, &Id),
    (took, qty): (Qty, Qty),
) -> Result<Option<Amount>> {
    let q = MovementQuery::new(StockRecord::CODE, *org)
        .filter(
            DimFilter::new()
                .eq(StockRecord::F.item.name(), item)
                .eq(StockRecord::F.batch.name(), batch),
        )
        .through(MomentBound::Before(at))
        .exclude_recorder(*except);
    // (moment, recorder, line, costing) → signed quantity and amount
    let mut steps: BTreeMap<(Moment, Id, i64, bool), (Qty, Amount)> = BTreeMap::new();
    for m in ctx.movements(&q)? {
        let qty = m.row.qty(StockRecord::F.qty.name())?;
        let amount = m.row.amount(StockRecord::F.amount.name())?;
        let costing = m.source == crate::accounting::stock::COSTING;
        let e = steps
            .entry((m.moment, m.recorder_id, m.line_no, costing))
            .or_insert((Qty::ZERO, Amount::ZERO));
        if m.sign < 0 {
            e.0 -= qty;
            e.1 -= amount;
        } else {
            e.0 += qty;
            e.1 += amount;
        }
    }
    let goods = goods_vat(ctx, &batch, crate::typed::Ref::new(*item))?;
    let mut parts = StockParts::default();
    // The goods with VAT of a receipt of both kinds: their units and their purchase cost.
    let mut bought: Option<(Qty, Amount)> = None;
    for ((_, recorder, _, costing), (qty, amount)) in steps {
        if qty.is_zero() {
            // A value only: a cost of the purchase by another document, with the credit.
            if !costing
                && recorder != batch
                && !amount.is_zero()
                && !purchase_without_vat(ctx, &recorder)?
            {
                parts.add_cost(Pool::Credited, goods.split_even(amount).0);
            }
            continue;
        }
        if qty.is_positive() {
            let (with, without) = goods.split(qty);
            // The receipt itself is divided by its rows. What comes back later (a return by a
            // customer) comes at the price of the receipt's goods with VAT.
            let cost = match bought {
                Some((q, a)) if recorder != batch => with.share_of(q, a),
                Some(_) | None => goods.split_cost(amount).0,
            };
            if bought.is_none() && goods.is_of_both_kinds() {
                bought = Some((with, cost));
            } else if recorder == batch
                && let Some((q, a)) = bought.as_mut()
            {
                *q += with;
                *a += cost;
            }
            let cost_without = (amount - cost).max_of(Amount::ZERO);
            parts.receive(Pool::Credited, with, cost);
            parts.receive(Pool::NoVat, without, cost_without);
        } else {
            let _ = parts.issue(IssueKind::Taxed, -qty);
        }
    }
    let _ = parts.issue(IssueKind::Taxed, took);
    let taken = parts.issue(IssueKind::Of(Pool::Credited), qty);
    Ok((taken.of(Pool::Credited).is_positive()).then(|| taken.cost_of(Pool::Credited)))
}

/// The purchase prices of the batches of an untaxed use under FIFO ([`PartCosts::layers`]) and of
/// its parts whose credit is pending. [`batch_price`] prices them at `at` without the recorder
/// `except`, after the units `took` that the earlier rows of the document took.
fn fifo_costs(
    ctx: &dyn PostingReads,
    org: &Id,
    item: crate::typed::Ref<crate::kinds::Item>,
    (at, except): (Moment, &Id),
    covered: &Covered,
    took: &[Layer],
) -> Result<PartCosts> {
    let item = &item.id();
    let took_of = |b: &Id| {
        took.iter()
            .filter(|(x, _)| x == b)
            .fold(Qty::ZERO, |acc, (_, q)| acc + *q)
    };
    let mut layers = Vec::new();
    for t in &covered.taxed {
        if let Some(price) = batch_price(
            ctx,
            org,
            (item, t.batch),
            (at, except),
            (took_of(&t.batch), t.qty),
        )? {
            layers.push((t.batch, price));
        }
    }
    let mut pending = Vec::new();
    for p in &covered.pending {
        if let Some(price) = batch_price(
            ctx,
            org,
            (item, p.purchase),
            (at, except),
            (took_of(&p.purchase), p.qty),
        )? {
            pending.push((p.purchase, price));
        }
    }
    Ok(PartCosts {
        layers: Some(layers),
        pending,
        ..PartCosts::default()
    })
}

/// What FIFO issues of `layers` for `qty`: the first units in their order.
fn issued(layers: &[Layer], qty: Qty) -> Vec<Layer> {
    let mut left = qty;
    let mut out = Vec::new();
    for (batch, q) in layers {
        if !left.is_positive() {
            break;
        }
        let part = left.min_of(*q);
        out.push((*batch, part));
        left -= part;
    }
    out
}

/// Whether the stock of `org` is valued by FIFO on `on` (НП(С)БО 9 п. 16): then the units of an
/// untaxed use are those the stock writes off.
pub(super) fn is_fifo(ctx: &dyn PostingReads, org: &Id, on: Date) -> Result<bool> {
    use crate::accounting::policy::PolicyReadExt;
    Ok(ctx.policy(org, on)?.inventory_method == crate::InventoryMethod::Fifo)
}

/// The parts of an item's stock in an organization under the weighted average cost. The stock keeps
/// no batches (НП(С)БО 9 п. 18, 19), so an untaxed use takes the goods bought with the credit,
/// without VAT, of ст. 199 and with the credit pending in the proportion they are in the stock on
/// its day, after the goods bought for an untaxed use, which go first. The parts are [`StockParts`]
/// of the core, replayed over the movements of `stock` of the item in all the warehouses of the
/// organization in their order («залишок номенклатури»: an internal transfer changes nothing), with
/// every issue, a taxed one too, taking its proportion.
struct AverageParts {
    parts: StockParts,
    /// The purchases with VAT whose goods are kept apart while their credit may be pending at a use
    /// ([`Pool::Pending`]), with the date their tax invoice was registered (`None` if not yet).
    pending: Vec<(Id, Option<Date>)>,
    /// What the issues of a document took (a return by a customer brings it back).
    issued: BTreeMap<Id, Taken>,
}

/// What a movement of `stock` of the item is for the parts ([`AverageParts`]), in replay order
/// within a document: its untaxed uses first (as the rows of the document see the stock at its
/// posting, [`DocParts`]), then its receipts, then its other issues.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum StepGroup {
    Use,
    Receipt,
    Issue,
}

/// The steps of the replay in order (moment, recorder, group, line): the step, its quantity and its
/// amount at cost ([`AverageParts`]).
type Steps = BTreeMap<(Moment, Id, StepGroup, i64), (Step, Qty, Amount)>;

/// One step of the replay ([`AverageParts`]).
#[derive(Debug, Clone)]
enum Step {
    /// A receipt by a purchase or otherwise ([`AverageParts::pools_of`]).
    Receive(ReceiptPools),
    /// A customer's return of goods from the document (the sale).
    GiveBack(Id),
    /// An issue; for a return to the supplier (its batch), it takes the goods of that purchase
    /// first.
    Issue(Option<Id>),
    /// A cost of a purchase entered afterwards (a movement of value only of its batch: «Додаткові
    /// витрати», a change of the price). It goes to the price of that purchase's credited goods
    /// when the cost itself was bought with the credit (`with_credit`, a provisional decision).
    Cost { batch: Id, with_credit: bool },
    /// The untaxed use of п. 198.5 ПКУ; `taxed` means at a taxed rate (its parts are reported).
    Use { taxed: bool },
}

/// The pools the goods of a receipt go to: those bought with VAT to `with_vat`, the rest to
/// [`Pool::NoVat`], in the proportion of `goods`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ReceiptPools {
    goods: GoodsVat,
    with_vat: Pool,
}

impl ReceiptPools {
    /// Not a purchase, or no VAT module: the rate of the card decides.
    fn credited() -> ReceiptPools {
        ReceiptPools {
            goods: GoodsVat::all_with_vat(),
            with_vat: Pool::Credited,
        }
    }

    /// `qty` units of the receipt and their cost, per pool.
    fn split(&self, qty: Qty, cost: Amount) -> [(Pool, Qty, Amount); 2] {
        let (with, without) = self.goods.split(qty);
        let (cost_with, cost_without) = self.goods.split_cost(cost);
        [
            (self.with_vat, with, cost_with),
            (Pool::NoVat, without, cost_without),
        ]
    }
}

/// What a receipt that covers units an issue took beyond the stock brings to them for the
/// liabilities of п. 198.5 ПКУ on the date of the cover (the date of the receipt; the liabilities
/// follow the credit). The pool its goods join decides ([`cover_credit`]). The pool follows the tax
/// invoice of the purchase, mostly entered after the receipt, so the invoice makes the uses it
/// covered recalculate ([`cover_dependents`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoverCredit {
    /// Bought without VAT or for an untaxed use (its liabilities were charged at the purchase):
    /// there is no credit to compensate, so the provisional liabilities of the units go entirely.
    NoCredit,
    /// The credit exists on the date of the cover: the base follows the cost.
    Credited,
    /// The credit is not there yet (`CREDIT_RIGHT`): the provisional liabilities go on the date of
    /// the cover, and those of the purchase cost come on the date the tax invoice was registered
    /// (`Some`), or never (`None`: not registered).
    Pending(Option<Date>),
    /// A tax invoice with the use of ст. 199 ПКУ: only the part of the credit that п. 199.1 does
    /// not compensate, that is, the purchase cost × the share of the taxable supplies.
    Mixed(kernel::VatCreditCoef),
}

/// What a receipt brings to the units it covered ([`cover_credit`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cover {
    /// The proportion in which the receipt brought goods with VAT and without it.
    pub goods: GoodsVat,
    /// What it brings to the units bought with VAT ([`CoverCredit::NoCredit`] for a receipt wholly
    /// without VAT).
    pub credit: CoverCredit,
    /// The units bought with VAT and their purchase cost, for a receipt that brought both kinds of
    /// goods: the cost of the covered units alone does not tell the price of either kind.
    pub with_vat: Option<(Qty, Amount)>,
}

/// [`Cover`] of the goods of `item` by the receipt `recorder` that covered units on `on`: an
/// exhaustive `match` on the pool of its goods bought with VAT.
pub(crate) fn cover_credit(
    ctx: &dyn PostingReads,
    org: &Id,
    recorder: crate::typed::AnyDocRef,
    item: crate::typed::Ref<crate::kinds::Item>,
    on: Date,
) -> Result<Cover> {
    let recorder = &recorder.id();
    use chrono::Datelike;
    let port = ctx.port::<dyn PurchaseTaxInvoices>();
    let (pools, credit) = AverageParts::pools_of(ctx, port, recorder, item)?;
    let credit = match pools.with_vat {
        Pool::NoVat | Pool::Untaxed => CoverCredit::NoCredit,
        Pool::Credited => CoverCredit::Credited,
        Pool::Mixed(_, share) => CoverCredit::Mixed(share),
        Pool::Pending(_) => {
            let timing = match port {
                Some(p) => p.compensating_timing(ctx, org, on)?,
                None => CompensatingTiming::UseDate,
            };
            match (timing, credit.flatten()) {
                (CompensatingTiming::UseDate, _) => CoverCredit::Credited,
                // Registered in the period of the cover or earlier: the credit is there.
                (CompensatingTiming::CreditRight, Some(d))
                    if (d.year(), d.month()) <= (on.year(), on.month()) =>
                {
                    CoverCredit::Credited
                }
                (CompensatingTiming::CreditRight, registered) => CoverCredit::Pending(registered),
            }
        }
    };
    let mut with_vat = None;
    if pools.goods.is_of_both_kinds() {
        let f = StockRecord::F;
        let (mut qty, mut cost) = (Qty::ZERO, Amount::ZERO);
        for m in ctx.recorder_movements(recorder)? {
            if m.register == StockRecord::CODE
                && m.sign > 0
                && m.source != crate::accounting::stock::COSTING
                && m.row.dim_id(f.item.name())? == Some(item.id())
            {
                qty += m.row.qty(f.qty.name())?;
                cost += m.row.amount(f.amount.name())?;
            }
        }
        with_vat = Some((pools.goods.split(qty).0, pools.goods.split_cost(cost).0));
    }
    Ok(Cover {
        goods: pools.goods,
        credit,
        with_vat,
    })
}

/// The uses of goods whose liabilities of п. 198.5 ПКУ the sealed `doc` changes
/// ([`crate::document::SealDependentsFn`]). These are the ones where `doc` decides the pool of the
/// goods of a purchase (a registration of its tax invoice, by the field of the purchase or «на
/// підставі», as the credit of the purchase is read, [`PurchaseTaxInvoices::credit_purchase`]; an
/// adjustment, or whatever else is entered «на підставі» it, [`cover_credit`]), and that purchase
/// covered units that the documents of untaxed uses took beyond the stock (`COVER_OF`), on its own
/// keys or, for units passed on by a transfer, on the keys the transfer brought them to
/// (`COVER_TO`). The purchase that the stored version `old` named before counts too (the field
/// changed from one purchase to another, so the uses of the first lose the credit). They are found
/// through the index of the keys: the keys of the purchase, then those of the transfers.
pub(crate) fn cover_dependents(
    ctx: &crate::platform::ctx::ReadCtx<'_>,
    doc: &Document,
    old: Option<&Document>,
) -> Result<Vec<Id>> {
    let port = ctx.app().port::<dyn PurchaseTaxInvoices>();
    // Both the purchase in the field and the document «на підставі»: `registrations_of` counts a
    // registration for either, so when they differ, both pools change (a non-purchase gives none).
    let purchases_of = |d: &Document| -> Result<Vec<Id>> {
        let named = match port {
            Some(p) => p.credit_purchase(ctx, d)?,
            None => None,
        };
        Ok(named.into_iter().chain(d.based_on).collect())
    };
    let mut purchases: Vec<Id> = Vec::new();
    for d in std::iter::once(doc).chain(old) {
        for p in purchases_of(d)? {
            if !purchases.contains(&p) {
                purchases.push(p);
            }
        }
    }
    let mut out = Vec::new();
    for purchase in purchases {
        for id in purchase_dependents(ctx, doc, purchase)? {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    Ok(out)
}

/// The uses of goods `purchase` covered beyond the stock ([`cover_dependents`]); none when it is
/// not a purchase.
fn purchase_dependents(
    ctx: &crate::platform::ctx::ReadCtx<'_>,
    doc: &Document,
    purchase: Id,
) -> Result<Vec<Id>> {
    use crate::accounting::stock::{COSTING, COVER_OF, COVER_TO, store};
    let is_purchase = match ctx.document_opt(&purchase)? {
        Some(p) => ctx
            .app()
            .document_has(&p.doc_type, Cap::Supply(Side::Supplier)),
        None => false,
    };
    if !is_purchase {
        return Ok(Vec::new());
    }
    let layouts = store::Layouts::of(ctx.app())?;
    let by = purchase.to_string();
    let attr_is = |m: &crate::platform::ledger::registers::StoredMovement, name: &str| {
        m.source == COSTING
            && m.attrs
                .as_ref()
                .and_then(|a| a.get(name))
                .and_then(serde_json::Value::as_str)
                == Some(by.as_str())
    };
    let key_of = |m: &crate::platform::ledger::registers::StoredMovement| {
        let Some((layout, _)) = layouts.with_def(&m.register) else {
            return Ok(None);
        };
        let dims: Vec<Option<String>> = m.row.dims.iter().map(|(_, v)| v.clone()).collect();
        layout.key_of_dims(&dims)
    };
    // The keys to look at, from the moment of the purchase (the covers are dated by it).
    let mut queue: Vec<(crate::accounting::stock::StockKey, Moment)> = Vec::new();
    for m in ctx.recorder_movements(&purchase)? {
        if let Some(k) = key_of(&m)? {
            queue.push((k, m.moment));
        }
    }
    let mut seen_keys = std::collections::BTreeSet::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    while let Some((key, from)) = queue.pop() {
        if !seen_keys.insert(key.clone()) {
            continue;
        }
        for id in store::cover_recorders(ctx, &layouts, &doc.org, &key, from)? {
            if !seen.insert(id) {
                continue;
            }
            let movements = ctx.recorder_movements(&id)?;
            if !movements.iter().any(|m| attr_is(m, COVER_OF)) {
                continue;
            }
            // A transfer passed the correction on: the keys it brought the units to.
            for m in movements.iter().filter(|m| attr_is(m, COVER_TO)) {
                if let Some(k) = key_of(m)? {
                    queue.push((k, m.moment));
                }
            }
            if ctx
                .recorder_costing_requests(&id)?
                .iter()
                .any(|r| super::conditional::is_marked(&r.request))
            {
                out.push(id);
            }
        }
    }
    Ok(out)
}

impl AverageParts {
    /// The parts of `item` of `org` before the document `except` at `at` (its own movements are
    /// left out, since a posting replaces them).
    fn before(
        ctx: &dyn PostingReads,
        org: &Id,
        item: crate::typed::Ref<crate::kinds::Item>,
        (at, except): (Moment, &Id),
    ) -> Result<AverageParts> {
        let item = &item.id();
        Self::replay(
            ctx,
            org,
            crate::typed::Ref::new(*item),
            (Some(MomentBound::Before(at)), Some(except)),
            None,
        )
    }

    /// The covered parts of every untaxed use of `item` of `org` at a taxed rate, keyed by recorder
    /// and line, as a replay over all the movements gives them now.
    fn uses(
        ctx: &dyn PostingReads,
        org: &Id,
        item: crate::typed::Ref<crate::kinds::Item>,
    ) -> Result<BTreeMap<(Id, i64), Covered>> {
        let item = &item.id();
        let mut out = BTreeMap::new();
        Self::replay(
            ctx,
            org,
            crate::typed::Ref::new(*item),
            (None, None),
            Some(&mut out),
        )?;
        Ok(out)
    }

    /// Replays the movements of `stock` of `item` through `through` without the recorder `except`;
    /// the covered parts of the untaxed uses at a taxed rate go into `uses`.
    fn replay(
        ctx: &dyn PostingReads,
        org: &Id,
        item: crate::typed::Ref<crate::kinds::Item>,
        (through, except): (Option<MomentBound>, Option<&Id>),
        mut uses: Option<&mut BTreeMap<(Id, i64), Covered>>,
    ) -> Result<AverageParts> {
        let item = &item.id();
        // One pass: the credit of every purchase reads the share of ст. 199 of its invoice.
        let _memo = CallMemo::enter(ctx);
        let mut requests: BTreeMap<(Id, i64), crate::platform::document::CostingRequest> =
            BTreeMap::new();
        for r in ctx.costing_requests(org, None, Some(crate::typed::AnyItemRef(*item)), None)? {
            if r.request.register == StockRecord::CODE && Some(&r.recorder_id) != except {
                requests.insert((r.recorder_id, r.request.line_no), r.request);
            }
        }
        let mut q = MovementQuery::new(StockRecord::CODE, *org)
            .filter(DimFilter::new().eq(StockRecord::F.item.name(), item));
        if let Some(b) = through {
            q = q.through(b);
        }
        if let Some(e) = except {
            q = q.exclude_recorder(*e);
        }
        // The step and its quantity per (moment, recorder, group, line).
        let mut steps: Steps = BTreeMap::new();
        let mut pools: BTreeMap<Id, ReceiptPools> = BTreeMap::new();
        // The registration of the tax invoice of a purchase kept apart ([`Pool::Pending`]): it
        // joins the pending ones when its goods arrive.
        let mut registrations: BTreeMap<Id, Option<Date>> = BTreeMap::new();
        let mut state = AverageParts {
            parts: StockParts::default(),
            pending: Vec::new(),
            issued: BTreeMap::new(),
        };
        let port = ctx.port::<dyn PurchaseTaxInvoices>();
        for m in ctx.movements(&q)? {
            let qty = m.row.qty(StockRecord::F.qty.name())?;
            // The amount at cost of a receipt: the purchase price of its goods.
            let amount = m.row.amount(StockRecord::F.amount.name())?;
            if qty.is_zero() {
                // A value-only movement of a purchase's batch by another document (not the costing,
                // whose corrections of the written-off cost change no purchase price).
                let batch = match m.row.dim(StockRecord::F.batch.name()) {
                    Some(b) => Some(Id::parse(b)?),
                    None => None,
                }
                .filter(|b| *b != m.recorder_id);
                if let Some(batch) = batch
                    && m.source != crate::accounting::stock::COSTING
                    && !amount.is_zero()
                {
                    let with_credit = !purchase_without_vat(ctx, &m.recorder_id)?;
                    let e = steps
                        .entry((m.moment, m.recorder_id, StepGroup::Receipt, m.line_no))
                        .or_insert((Step::Cost { batch, with_credit }, Qty::ZERO, Amount::ZERO));
                    e.2 += if m.sign < 0 { -amount } else { amount };
                }
                continue;
            }
            let request = requests.get(&(m.recorder_id, m.line_no));
            let attr = |key: &str| {
                request
                    .and_then(|r| r.attrs.as_ref())
                    .and_then(|a| a.get(key))
            };
            let costing = m.source == crate::accounting::stock::COSTING;
            // An internal transfer leaves the stock of the organization unchanged.
            if costing && attr(crate::accounting::stock::TRANSFER_TO).is_some() {
                continue;
            }
            let (group, step) = if m.sign > 0 {
                let own_batch = m
                    .row
                    .dim(StockRecord::F.batch.name())
                    .is_some_and(|b| b == m.recorder_id.to_string());
                let step = match attr(crate::accounting::stock::RETURN_OF)
                    .and_then(serde_json::Value::as_str)
                    .map(Id::parse)
                {
                    Some(Ok(sale)) if costing => Step::GiveBack(sale),
                    Some(_) | None if own_batch && !costing => {
                        let to = match pools.get(&m.recorder_id) {
                            Some(p) => *p,
                            None => {
                                let (to, pending) = Self::pools_of(
                                    ctx,
                                    port,
                                    &m.recorder_id,
                                    crate::typed::Ref::new(*item),
                                )?;
                                if let Some(registered) = pending {
                                    registrations.insert(m.recorder_id, registered);
                                }
                                pools.insert(m.recorder_id, to);
                                to
                            }
                        };
                        Step::Receive(to)
                    }
                    // An opening balance, a surplus, a production: the rate of the card decides.
                    Some(_) | None => Step::Receive(ReceiptPools::credited()),
                };
                (StepGroup::Receipt, step)
            } else {
                let mark = match request {
                    Some(r) => mark_of(r)?,
                    None => None,
                };
                let use_ = mark.and_then(|mark| match mark.target {
                    ConditionalTarget::Use(Use::Exempt | Use::NotObject) => {
                        Some(mark.line.rate.is_taxed())
                    }
                    ConditionalTarget::Use(Use::NonBusiness) | ConditionalTarget::FreeSupply(_) => {
                        None
                    }
                });
                match use_ {
                    Some(taxed) if costing => (StepGroup::Use, Step::Use { taxed }),
                    Some(_) | None => {
                        // A return to the supplier takes the goods of its purchase first.
                        let batch = match attr(crate::accounting::stock::BATCH)
                            .and_then(serde_json::Value::as_str)
                        {
                            Some(b) => Some(Id::parse(b)?),
                            None => None,
                        };
                        (StepGroup::Issue, Step::Issue(batch))
                    }
                }
            };
            let e = steps
                .entry((m.moment, m.recorder_id, group, m.line_no))
                .or_insert((step, Qty::ZERO, Amount::ZERO));
            e.1 += qty;
            e.2 += amount;
        }
        for ((moment, recorder, _, line), (step, qty, amount)) in steps {
            state.settle(moment.date);
            match step {
                Step::Receive(to) => {
                    if let Pool::Pending(p) = to.with_vat
                        && !state.pending.iter().any(|(x, _)| *x == p)
                        && let Some(registered) = registrations.get(&p)
                    {
                        state.pending.push((p, *registered));
                    }
                    for (pool, qty, cost) in to.split(qty, amount) {
                        state.parts.receive(pool, qty, cost);
                    }
                }
                Step::Cost { batch, with_credit } => {
                    // A cost with the credit joins the price of the credited goods of its purchase;
                    // a cost without the credit is no purchase with VAT.
                    if with_credit
                        && let Some(to) = pools.get(&batch)
                        && let pool = state.pool_now(to.with_vat)
                        && pool.part() == crate::accounting::stock::VatCreditPart::Credited
                    {
                        state.parts.add_cost(pool, to.goods.split_even(amount).0);
                    }
                }
                Step::GiveBack(sale) => {
                    if let Some(taken) = state.issued.get(&sale) {
                        let back = taken.scaled(qty);
                        state.parts.give_back(&back);
                        // For what is not from the sale (more was returned than it took), the card
                        // decides, at its share of the return amount.
                        let extra = (qty - back.qty()).max_of(Qty::ZERO);
                        state
                            .parts
                            .receive(Pool::Credited, extra, extra.share_of(qty, amount));
                    } else {
                        state.parts.receive(Pool::Credited, qty, amount);
                    }
                }
                Step::Issue(batch) => {
                    let kinds = match batch.and_then(|b| pools.get(&b)) {
                        Some(to) => to
                            .split(qty, Amount::ZERO)
                            .map(|(pool, qty, _)| (IssueKind::Of(state.pool_now(pool)), qty)),
                        None => [(IssueKind::Taxed, qty), (IssueKind::Taxed, Qty::ZERO)],
                    };
                    for (kind, qty) in kinds {
                        let taken = state.parts.issue(kind, qty);
                        state.remember(recorder, &taken);
                    }
                }
                Step::Use { taxed } => {
                    let taken = state.parts.issue(IssueKind::Untaxed, qty);
                    if taxed && let Some(out) = uses.as_mut() {
                        out.insert(
                            (recorder, line),
                            state.covered(ctx, org, &taken, moment.date)?,
                        );
                    }
                    state.remember(recorder, &taken);
                }
            }
            // A receipt whose tax invoice was registered by its own month is credited immediately.
            state.settle(moment.date);
        }
        Ok(state)
    }

    /// The pools that the goods of `item` in the receipt `recorder` go to ([`ReceiptPools`]). Those
    /// of a purchase bought with VAT: for an untaxed use (the compensated credit), of ст. 199, or
    /// kept apart while the credit may be pending, with the registration date of its tax invoice
    /// (`Some(None)`: not registered). Not a purchase, or no VAT module: [`Pool::Credited`].
    fn pools_of(
        ctx: &dyn PostingReads,
        port: Option<&dyn PurchaseTaxInvoices>,
        recorder: &Id,
        item: crate::typed::Ref<crate::kinds::Item>,
    ) -> Result<(ReceiptPools, Option<Option<Date>>)> {
        let is_purchase = match ctx.document_opt(recorder)? {
            Some(doc) => ctx
                .app()
                .document_has(&doc.doc_type, Cap::Supply(Side::Supplier)),
            None => false,
        };
        if !is_purchase {
            return Ok((ReceiptPools::credited(), None));
        }
        let goods = goods_vat(ctx, recorder, item)?;
        let to = |with_vat: Pool| ReceiptPools { goods, with_vat };
        if goods.is_without_vat() {
            return Ok((to(Pool::NoVat), None));
        }
        let Some(port) = port else {
            return Ok((to(Pool::Credited), None));
        };
        Ok(match port.purchase_credit(ctx, recorder)? {
            PurchaseCredit::Compensated => (to(Pool::Untaxed), None),
            PurchaseCredit::Mixed {
                invoice,
                taxable_share,
            } => (to(Pool::Mixed(invoice, taxable_share)), None),
            PurchaseCredit::None => (to(Pool::Pending(*recorder)), Some(None)),
            PurchaseCredit::Registered { registered } => {
                (to(Pool::Pending(*recorder)), Some(Some(registered)))
            }
        })
    }

    /// Moves into the credited part the goods of the purchases whose tax invoice was registered by
    /// the month of `on`: their credit exists for a use from that month.
    fn settle(&mut self, on: Date) {
        use chrono::Datelike;
        let parts = &mut self.parts;
        self.pending
            .retain(|(purchase, registered)| match registered {
                Some(r) if (r.year(), r.month()) <= (on.year(), on.month()) => {
                    parts.settle(Pool::Pending(*purchase), Pool::Credited);
                    false
                }
                Some(_) | None => true,
            });
    }

    /// The pool that the goods received into `pool` are in now: the own pool of a purchase while its
    /// credit may be pending, [`Pool::Credited`] once settled.
    fn pool_now(&self, pool: Pool) -> Pool {
        match pool {
            Pool::Pending(p) if !self.pending.iter().any(|(x, _)| *x == p) => Pool::Credited,
            Pool::Pending(_) | Pool::Credited | Pool::NoVat | Pool::Untaxed | Pool::Mixed(..) => {
                pool
            }
        }
    }

    /// What an untaxed use of `qty` on `on` by a row of a document being posted takes.
    fn untaxed_use(&mut self, qty: Qty, on: Date) -> Taken {
        self.settle(on);
        self.parts.issue(IssueKind::Untaxed, qty)
    }

    fn remember(&mut self, recorder: Id, taken: &Taken) {
        let e = self.issued.entry(recorder).or_default();
        for g in &taken.pools {
            match e.pools.iter_mut().find(|x| x.pool == g.pool) {
                Some(x) => {
                    x.qty += g.qty;
                    x.cost += g.cost;
                }
                None => e.pools.push(*g),
            }
        }
        e.short += taken.short;
    }

    /// The covered parts of an untaxed use on `on` that took `taken`: the goods bought for an
    /// untaxed use, without VAT, of ст. 199 and, under `CREDIT_RIGHT` of
    /// `vat.compensatingLiabilityTiming`, those whose credit is pending. The credited goods and the
    /// units beyond the stock charge the liabilities.
    fn covered(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        taken: &Taken,
        on: Date,
    ) -> Result<Covered> {
        let timing = match ctx.port::<dyn PurchaseTaxInvoices>() {
            Some(p) => p.compensating_timing(ctx, org, on)?,
            None => CompensatingTiming::UseDate,
        };
        Ok(self.covered_by(taken, timing))
    }

    /// [`AverageParts::covered`] under the option `timing`.
    fn covered_by(&self, taken: &Taken, timing: CompensatingTiming) -> Covered {
        let mut out = Covered::NONE;
        // The purchase price of the parts (п. 189.1 ПКУ).
        let mut costs = PartCosts::default();
        for g in &taken.pools {
            match g.pool {
                Pool::Untaxed => out.compensated += g.qty,
                Pool::NoVat => out.without_vat += g.qty,
                Pool::Mixed(invoice, taxable_share) => {
                    out.mixed.push(MixedPart {
                        invoice,
                        qty: g.qty,
                        taxable_share,
                    });
                    costs.mixed.push((invoice, g.cost));
                }
                Pool::Pending(purchase) if timing == CompensatingTiming::CreditRight => {
                    out.pending.push(PendingPart {
                        purchase,
                        qty: g.qty,
                        credit: self
                            .pending
                            .iter()
                            .find(|(p, _)| *p == purchase)
                            .and_then(|(_, r)| *r),
                    });
                    costs.pending.push((purchase, g.cost));
                }
                Pool::Pending(_) | Pool::Credited => {
                    costs.charged_qty += g.qty;
                    costs.charged += g.cost;
                }
            }
        }
        out.costs = Some(costs);
        out
    }
}

impl Compensated {
    /// The goods `items` of `org` bought through `through` (the VAT module reports them; without
    /// it, none): it reads the invoices of these goods by the key of their rows, not every invoice
    /// of the organization. Any other item reads as bought with no compensated credit, so load
    /// every item the walk asks about.
    pub fn load(
        ctx: &dyn PostingReads,
        org: &Id,
        through: Date,
        items: &[Id],
    ) -> Result<Compensated> {
        // One pass: the share of ст. 199 ПКУ of the purchases once per year and month.
        let _memo = CallMemo::enter(ctx);
        Ok(match ctx.port::<dyn PurchaseTaxInvoices>() {
            Some(p) => Compensated {
                by_item: p.compensated_goods(ctx, org, through, items)?,
            },
            None => Compensated::default(),
        })
    }

    /// Builds from the given purchases (the VAT module itself).
    pub fn of(by_item: BTreeMap<Id, Vec<(Date, Qty)>>) -> Compensated {
        Compensated { by_item }
    }

    /// The quantity of `item` bought with the compensated credit through `on`.
    pub fn bought(&self, item: &Id, on: Date) -> Qty {
        match self.by_item.get(item) {
            Some(rows) => rows
                .iter()
                .filter(|(d, _)| *d <= on)
                .fold(Qty::ZERO, |acc, (_, q)| acc + *q),
            None => Qty::ZERO,
        }
    }

    /// The pools of `item` through `through`, the option of the timing read on `timing_on`.
    fn pools(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        item: crate::typed::Ref<crate::kinds::Item>,
        (through, timing_on): (Date, Date),
    ) -> Result<Pools> {
        let item = &item.id();
        // The credit of every receipt reads the share of ст. 199 ПКУ of its tax invoice.
        let _memo = CallMemo::enter(ctx);
        let port = ctx.port::<dyn PurchaseTaxInvoices>();
        let timing = match port {
            Some(p) => p.compensating_timing(ctx, org, timing_on)?,
            None => CompensatingTiming::UseDate,
        };
        Ok(Pools {
            compensated: match self.by_item.get(item) {
                Some(rows) => rows.clone(),
                None => Vec::new(),
            },
            receipts: purchase_receipts(ctx, org, crate::typed::Ref::new(*item), through)?,
            timing,
        })
    }

    /// The untaxed uses of `item` dated through `through` (before `before` and not by the recorder
    /// `except`, when given), in the order of the costing, each with its covered parts: the parts
    /// its mark stores. For an older mark that stores none, the compensated part is
    /// `min(quantity, the rest)` at an untaxed rate of the item card, and nothing at a taxed one
    /// (that use charged the liabilities on the whole cost). The parts without VAT, of ст. 199 and
    /// pending are as stored (an older mark took none).
    pub fn uses(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        item: crate::typed::Ref<crate::kinds::Item>,
        through: Date,
        before: Option<(Moment, &Id)>,
    ) -> Result<Vec<CompensatedUse>> {
        let item = &item.id();
        // The stored parts; the compensated part of an old mark follows the rule above.
        let mut taken = Qty::ZERO;
        Ok(
            walk(ctx, org, crate::typed::Ref::new(*item), through, before)?
                .into_iter()
                .map(|(mut u, has_compensated)| {
                    if !has_compensated && !u.taxed {
                        u.compensated = rest(u.qty, self.bought(item, u.moment.date), taken);
                    }
                    taken += u.compensated;
                    u
                })
                .collect(),
        )
    }

    /// The covered parts of a new untaxed use of `qty` of `item` by the document `doc` under FIFO
    /// (at its moment, on `warehouse` when known; its rows of the same item before this one took
    /// `taken` and issued the layers `took`): the goods bought with the compensated credit first,
    /// then the layers of the stock. Also returns the layers FIFO issues for the row.
    fn part_fifo(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        (item, qty, warehouse): (&Id, Qty, Option<Id>),
        taken: &Covered,
        took: &[Layer],
    ) -> Result<(Covered, Vec<Layer>)> {
        let at = doc.moment();
        let pools = self.pools(
            ctx,
            &doc.org,
            crate::typed::Ref::new(*item),
            (at.date, at.date),
        )?;
        if pools.is_empty() {
            return Ok((Covered::NONE, Vec::new()));
        }
        let earlier = self
            .uses(
                ctx,
                &doc.org,
                crate::typed::Ref::new(*item),
                at.date,
                Some((at, &doc.id)),
            )?
            .iter()
            .fold(taken.clone(), |acc, u| acc.plus(&u.covered()));
        let layers = layers_at(
            ctx,
            &doc.org,
            warehouse.map(crate::typed::Ref::new),
            crate::typed::Ref::new(*item),
            at,
            took,
        )?;
        let part = pools.split_fifo(qty, at.date, &earlier, &layers);
        Ok((part, issued(&layers, qty)))
    }

    /// Returns the untaxed uses of `item` at a taxed rate, dated `from` or later, whose stored
    /// parts differ from what the purchases give now. The causes are a purchase entered (or posted,
    /// unposted, redated) after the use, a tax invoice registered since, or an earlier issue under
    /// FIFO. The walk recomputes every use in costing order, taking into account what the earlier
    /// uses took according to their recomputed parts.
    pub fn stale(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        item: crate::typed::Ref<crate::kinds::Item>,
        from: Date,
    ) -> Result<Vec<StaleUse>> {
        let item = &item.id();
        let through = FAR;
        let pools = self.pools(ctx, org, crate::typed::Ref::new(*item), (through, from))?;
        let mut taken = Covered::NONE;
        let mut out = Vec::new();
        // Holds the layers issued by the earlier rows of each document (FIFO).
        let mut took: BTreeMap<Id, Vec<Layer>> = BTreeMap::new();
        // The parts of every untaxed use under the average cost come from a single replay.
        let mut average: Option<BTreeMap<(Id, i64), Covered>> = None;
        for (u, _) in walk(ctx, org, crate::typed::Ref::new(*item), through, None)? {
            if !u.taxed {
                continue;
            }
            let fifo = u.register == StockRecord::CODE && is_fifo(ctx, org, u.moment.date)?;
            let due = if fifo {
                let doc_took = took.entry(u.recorder).or_default();
                let layers = layers_at(
                    ctx,
                    org,
                    u.warehouse.map(crate::typed::Ref::new),
                    crate::typed::Ref::new(*item),
                    u.moment,
                    doc_took,
                )?;
                let mut due = pools.split_fifo(u.qty, u.moment.date, &taken, &layers);
                if !due.taxed.is_empty() || !due.pending.is_empty() {
                    due.costs = Some(fifo_costs(
                        ctx,
                        org,
                        crate::typed::Ref::new(*item),
                        (u.moment, &u.recorder),
                        &due,
                        doc_took,
                    )?);
                }
                doc_took.extend(issued(&layers, u.qty));
                due
            } else {
                let parts = match &average {
                    Some(p) => p,
                    None => {
                        average.insert(AverageParts::uses(ctx, org, crate::typed::Ref::new(*item))?)
                    }
                };
                match parts.get(&(u.recorder, u.line_no)) {
                    Some(c) => c.clone(),
                    None => Covered::NONE,
                }
            };
            taken = taken.plus(&due);
            let stored = u.covered();
            if u.moment.date >= from && !stored.same_parts(&due) {
                out.push(StaleUse {
                    recorder: u.recorder,
                    moment: u.moment,
                    item: *item,
                    stored,
                    due,
                });
            }
        }
        Ok(out)
    }
}

/// Returns, per `(invoice, item)`, the goods from purchases with the use of ст. 199 ПКУ that the
/// untaxed uses of `org` dated through `through` took. The result is for the annual recalculation
/// of п. 199.4, which no longer counts these goods. It takes one pass over the costing requests,
/// because the parts are stored in their marks.
pub fn mixed_used(
    ctx: &dyn crate::posting::PostingReads,
    org: &Id,
    through: Date,
) -> Result<BTreeMap<(Id, Id), Qty>> {
    let mut out: BTreeMap<(Id, Id), Qty> = BTreeMap::new();
    for r in ctx.costing_requests(org, None, None, None)? {
        if r.moment.date > through {
            break;
        }
        let Some(mark) = mark_of(&r.request)? else {
            continue;
        };
        for m in &mark.mixed {
            *out.entry((m.invoice, r.request.item)).or_insert(Qty::ZERO) += m.qty;
        }
    }
    Ok(out)
}

/// The covered parts of the untaxed rows of one document, row by row ([`DocParts::part`]). The
/// purchases of the items of the document are read once, at the first untaxed row under FIFO: one
/// read of the invoices by the key of their rows for every item, so the number of reads does not
/// grow with the items. Every row of an item takes what the earlier rows of the same item left: a
/// sale, a transfer to a charity, an issue into an exempt production.
pub struct DocParts<'d> {
    doc: &'d Document,
    /// The items of the document rows, sorted, each once ([`DocParts::new`]).
    items: Vec<Id>,
    /// The goods of `items` bought with the compensated credit, read at the first need.
    goods: Option<Compensated>,
    taken: BTreeMap<Id, Covered>,
    /// The layers the rows of an item issued under FIFO.
    took: BTreeMap<Id, Vec<Layer>>,
    /// The parts of the stock of an item under the average cost before the document, less what
    /// its earlier rows took ([`AverageParts`]).
    average: BTreeMap<Id, AverageParts>,
}

impl<'d> DocParts<'d> {
    /// Creates the parts for `doc`, whose rows name `items`. Pass every item a row may ask about: a
    /// row of any other item is a caller error.
    pub fn new(doc: &'d Document, items: impl IntoIterator<Item = Id>) -> Self {
        let mut items: Vec<Id> = items.into_iter().collect();
        items.sort();
        items.dedup();
        DocParts {
            doc,
            items,
            goods: None,
            taken: BTreeMap::new(),
            took: BTreeMap::new(),
            average: BTreeMap::new(),
        }
    }

    /// Returns the covered parts of a row of `qty` of `item`, issued from `warehouse` when it is
    /// known (FIFO then uses the layers of that warehouse). Under the average cost they are in
    /// proportion to the parts of the item's stock before the document, minus what its earlier rows
    /// took.
    pub fn part(
        &mut self,
        ctx: &dyn PostingReads,
        item: crate::typed::Ref<crate::kinds::Item>,
        qty: Qty,
        warehouse: Option<crate::typed::Ref<crate::kinds::Warehouse>>,
    ) -> Result<Covered> {
        let item = &item.id();
        let warehouse = warehouse.map(|r| r.id());
        let at = self.doc.moment();
        if !is_fifo(ctx, &self.doc.org, at.date)? {
            let parts = match self.average.entry(*item) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => e.insert(AverageParts::before(
                    ctx,
                    &self.doc.org,
                    crate::typed::Ref::new(*item),
                    (at, &self.doc.id),
                )?),
            };
            let taken = parts.untaxed_use(qty, at.date);
            return parts.covered(ctx, &self.doc.org, &taken, at.date);
        }
        if self.items.binary_search(item).is_err() {
            return Err(crate::error::Error::Internal(format!(
                "DocParts: товар {item} не названо серед товарів документа {}",
                self.doc.id
            )));
        }
        // Reads the goods of all the document's items in a single read: the invoices are found by
        // the key of their rows.
        let goods = match &self.goods {
            Some(g) => g,
            None => self.goods.insert(Compensated::load(
                ctx,
                &self.doc.org,
                self.doc.date,
                &self.items,
            )?),
        };
        let taken = match self.taken.remove(item) {
            Some(t) => t,
            None => Covered::NONE,
        };
        let took = self.took.entry(*item).or_default();
        let (mut part, issued) =
            goods.part_fifo(ctx, self.doc, (item, qty, warehouse), &taken, took)?;
        if !part.taxed.is_empty() || !part.pending.is_empty() {
            part.costs = Some(fifo_costs(
                ctx,
                &self.doc.org,
                crate::typed::Ref::new(*item),
                (at, &self.doc.id),
                &part,
                took,
            )?);
        }
        took.extend(issued);
        self.taken.insert(*item, taken.plus(&part));
        Ok(part)
    }

    /// Returns `mark` ([`super::conditional::attrs_of`], [`super::conditional::attrs_for`]) with
    /// the covered parts of a row of `qty` of `item` added ([`super::conditional::with_covered`]).
    /// The warehouse is unknown, so FIFO takes the layers of all warehouses.
    pub fn mark(
        &mut self,
        ctx: &dyn PostingReads,
        item: &Id,
        qty: Qty,
        mark: super::conditional::Mark,
    ) -> Result<super::conditional::Mark> {
        self.mark_at(ctx, None, crate::typed::Ref::new(*item), qty, mark)
    }

    /// Like [`DocParts::mark`], for a row issued from `warehouse`.
    pub fn mark_at(
        &mut self,
        ctx: &dyn PostingReads,
        warehouse: Option<crate::typed::Ref<crate::kinds::Warehouse>>,
        item: crate::typed::Ref<crate::kinds::Item>,
        qty: Qty,
        mark: super::conditional::Mark,
    ) -> Result<super::conditional::Mark> {
        let warehouse = warehouse.map(|r| r.id());
        let item = &item.id();
        // A rate without VAT charges nothing at the use, so the parts would change nothing (an old
        // mark reads the same, `Compensated::uses`).
        if !mark.rate().is_taxed() {
            return Ok(mark);
        }
        let mut part = self.part(
            ctx,
            crate::typed::Ref::new(*item),
            qty,
            warehouse.map(crate::typed::Ref::new),
        )?;
        let base = match ctx.port::<dyn crate::accounting::ports::ProductMaterials>() {
            Some(p) if is_product(ctx, item)? => Some(p.materials_cost(
                ctx,
                &self.doc.org,
                crate::typed::Ref::new(*item),
                qty,
                self.doc.date,
            )?),
            Some(_) | None => None,
        };
        // For a product, the base is the purchase price of its materials, not that of the product's
        // own receipts.
        if base.is_some() {
            part.costs = None;
        }
        Ok(super::conditional::with_purchase_base(
            super::conditional::with_covered(mark, part),
            base,
        ))
    }
}

/// The compensating liabilities of п. 198.5 ПКУ on goods supplied without VAT. All documents that
/// supply goods at the rate «Звільнено» (пп. «б») or «Не є об'єктом оподаткування» (пп. «а») share
/// this rule: «Реалізація товарів» (`mod-trade`), the issue of materials into an untaxed product
/// (`mod-production`) and «Звіт про роздрібні продажі» of a store kept at cost (`mod-retail`). The
/// mark of a costing request ([`super::conditional::attrs_of`]) books Dt 949 (the expense item of
/// the compensating liabilities) Ct 641 on the cost written off (п. 189.1 ПКУ — «виходячи з
/// вартості їх придбання»), at the rate on the goods card (the basic rate on the date if the card
/// has none, [`super::item_rate`]; a card «Звільнено» charges nothing). [`DocParts::mark_at`] adds
/// the parts that charge nothing (bought without VAT, compensated at the purchase, …).
pub struct UntaxedSupply {
    expense_item: Option<String>,
}

impl UntaxedSupply {
    /// Reads the expense item of the compensating liabilities (`mod-vat` seeds it).
    pub fn new(ctx: &dyn PostingReads) -> Result<Self> {
        use crate::typed::Kind;
        let expense_item = ctx
            .catalog_by_code(
                crate::accounting::kinds::ExpenseItem::CODE,
                super::conditional::COMPENSATING_ITEM,
            )?
            .map(|i| i.id.to_string());
        Ok(UntaxedSupply { expense_item })
    }

    /// Returns the mark of `goods` supplied (or used for a supply) at `supply_rate` on `date`.
    /// Returns `None` for a rate with VAT or the zero rate ([`Use::of_supply_rate`]), and for an
    /// exempt supply whose benefit the law excludes from п. 198.5 ПКУ on that date. The benefit is
    /// the code of `contract`, or else of the card of `benefit_item`. The list
    /// `vat_benefit_exclusions` holds these exclusions: those named in пп. «б» п. 198.5
    /// (пп. 197.1.28, п. 197.11) and in підрозд. 2 розд. XX (п. 26, пп. 4 і 5 п. 32, …).
    /// `benefit_item` is the goods themselves, or the product an issued material goes into.
    pub fn mark(
        &self,
        ctx: &dyn PostingReads,
        date: Date,
        supply_rate: Option<super::VatRate>,
        contract: Option<crate::typed::Ref<crate::kinds::Contract>>,
        benefit_item: crate::typed::Ref<crate::kinds::Item>,
        goods: crate::typed::Ref<crate::kinds::Item>,
    ) -> Result<Option<super::conditional::Mark>> {
        let contract = contract.map(|r| r.id());
        let contract = contract.as_ref();
        let benefit_item = &benefit_item.id();
        let goods = &goods.id();
        let Some(use_) = Use::of_supply_rate(supply_rate) else {
            return Ok(None);
        };
        if use_ == Use::Exempt
            && super::benefits::compensation_excluded(
                ctx,
                date,
                contract.copied().map(crate::typed::Ref::new),
                Some(crate::typed::Ref::new(*benefit_item)),
            )?
            .is_some()
        {
            return Ok(None);
        }
        // Takes the rate on the goods card, or the basic rate on the date if the card has none (the
        // shared item-rate rule, пп. «а» п. 193.1 ПКУ).
        let rates = super::VatRates::on(ctx, date)?;
        let rate = match ctx.catalog_item_opt(goods)? {
            Some(i) => super::item_rate(&i, &rates)?,
            None => rates.standard()?,
        };
        Ok(Some(super::conditional::attrs_of(
            rate,
            None,
            use_,
            Some((
                crate::accounting::chart::acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
                self.expense_item.clone().into_iter().collect(),
            )),
        )))
    }
}

/// Returns whether the card of `item` (`ItemData::kind`) marks it as the organization's own product
/// or semi-finished product. The п. 198.5 ПКУ base of such an item is the purchase cost of its
/// materials ([`super::conditional::with_purchase_base`]).
fn is_product(ctx: &dyn PostingReads, item: &Id) -> Result<bool> {
    use crate::accounting::catalogs::{ItemData, ItemKind};
    use crate::typed::TypedRow;
    Ok(match ctx.catalog_item_opt(item)? {
        Some(c) => matches!(
            c.data.read(ItemData::F.kind)?,
            Some(ItemKind::Product | ItemKind::Semi)
        ),
        None => false,
    })
}

/// The end of a walk over all the uses: the open end of the dates kept as text.
const FAR: Date = kernel::dates::OPEN_END;

/// Returns the documents with untaxed uses of `items`, dated `from` or later, whose stored parts
/// the purchases have changed since posting ([`Compensated::stale`]). Each document appears once,
/// in costing order.
pub fn stale_documents(
    ctx: &dyn PostingReads,
    org: &Id,
    items: &[Id],
    from: Date,
) -> Result<Vec<Id>> {
    // The walk only reads and never writes, so one call memo covers the whole pass.
    let _memo = CallMemo::enter(ctx);
    let goods = Compensated::load(ctx, org, FAR, items)?;
    let mut found: BTreeMap<Id, Moment> = BTreeMap::new();
    for item in items {
        for s in goods.stale(ctx, org, crate::typed::Ref::new(*item), from)? {
            found.entry(s.recorder).or_insert(s.moment);
        }
    }
    let mut out: Vec<(Moment, Id)> = found.into_iter().map(|(id, at)| (at, id)).collect();
    out.sort();
    Ok(out.into_iter().map(|(_, id)| id).collect())
}

/// Returns whether to withhold from `doc` the «перепроведіть …» warnings about the history of the
/// goods. A posted document dated in its organization's locked period (on or before the lock date,
/// `ReadCtx::lock_date`) cannot be reposted and its form is read-only, so walking every use of its
/// goods would report things nobody can act on there (a stale use in the open period shows the
/// warning on its own form). A draft, or a document of the open period, gets the warnings.
fn locked_history(ctx: &dyn PostingReads, doc: &Document) -> Result<bool> {
    if !doc.is_posted() {
        return Ok(false);
    }
    Ok(crate::posting::read_ctx(ctx)
        .lock_date(&doc.org)?
        .is_some_and(|lock| doc.date <= lock))
}

/// Returns the warning for a purchase whose goods were used untaxed by documents posted before the
/// purchase entered the books (`items` are its goods). The warning lists those documents and says
/// «перепроведіть їх» (`engine.untaxed_uses_to_repost`). Returns `None` if none of them changed.
pub fn purchase_repost_warning(
    ctx: &dyn PostingReads,
    doc: &Document,
    items: &[Id],
) -> Result<Option<Notice>> {
    purchase_repost_warning_from(ctx, doc, items, doc.date)
}

/// [`purchase_repost_warning`] of the uses dated from `from` (a tax invoice registered after the
/// goods were used: from the date its supplier drew it up).
pub fn purchase_repost_warning_from(
    ctx: &dyn PostingReads,
    doc: &Document,
    items: &[Id],
    from: Date,
) -> Result<Option<Notice>> {
    purchase_repost_warning_except(ctx, doc, items, from, &[])
}

/// Like [`purchase_repost_warning_from`], but leaves out the documents `except`: the uses in the
/// locked period whose waiting liabilities the registration itself charges
/// ([`super::locked_pending`]).
pub fn purchase_repost_warning_except(
    ctx: &dyn PostingReads,
    doc: &Document,
    items: &[Id],
    from: Date,
    except: &[Id],
) -> Result<Option<Notice>> {
    if items.is_empty() || locked_history(ctx, doc)? {
        return Ok(None);
    }
    let mut docs = stale_documents(ctx, &doc.org, items, from)?;
    docs.retain(|d| !except.contains(d));
    if docs.is_empty() {
        return Ok(None);
    }
    let mut titles = Vec::new();
    for id in &docs {
        titles.push(match ctx.document_title(id)? {
            Some(t) => t,
            None => id.to_string(),
        });
    }
    Ok(Some(Notice::new(
        EngineVatNotice::UntaxedUsesToRepost,
        format!(
            "Товар цього придбання вже використано в неоподатковуваних операціях документами, проведеними раніше: {}. Їхні ПЗ за п. 198.5 ПКУ пораховано без цього придбання — перепроведіть ці документи",
            titles.join("; ")
        ),
    )))
}

/// Returns the untaxed uses of `item` with the parts stored in their marks, and whether each mark
/// stores the compensated part. If a mark stores none (`None`), the part is zero here, and the
/// caller applies the rule for old marks.
fn walk(
    ctx: &dyn PostingReads,
    org: &Id,
    item: crate::typed::Ref<crate::kinds::Item>,
    through: Date,
    before: Option<(Moment, &Id)>,
) -> Result<Vec<(CompensatedUse, bool)>> {
    let item = &item.id();
    let mut out = Vec::new();
    for r in ctx.costing_requests(org, None, Some(crate::typed::AnyItemRef(*item)), None)? {
        if r.moment.date > through {
            break;
        }
        if let Some((at, except)) = before {
            if r.moment >= at {
                break;
            }
            if r.recorder_id == *except {
                continue;
            }
        }
        let Some(mark) = mark_of(&r.request)? else {
            continue;
        };
        let use_ = match mark.target {
            ConditionalTarget::Use(u @ (Use::Exempt | Use::NotObject)) => u,
            ConditionalTarget::Use(Use::NonBusiness) | ConditionalTarget::FreeSupply(_) => {
                continue;
            }
        };
        out.push((
            CompensatedUse {
                recorder: r.recorder_id,
                register: r.request.register.clone(),
                line_no: r.request.line_no,
                moment: r.moment,
                use_,
                qty: r.request.qty,
                compensated: qty_or_zero(mark.compensated),
                without_vat: qty_or_zero(mark.without_vat),
                mixed: mark.mixed.clone(),
                pending: mark.pending.clone(),
                layers: mark.taxed.clone(),
                taxed: mark.line.rate.is_taxed(),
                warehouse: r.request.location.id()?,
                costs: super::conditional::costs_of(&r.request)?,
            },
            mark.compensated.is_some(),
        ));
    }
    Ok(out)
}

/// Treats a part that the mark does not store as zero.
fn qty_or_zero(q: Option<Qty>) -> Qty {
    match q {
        Some(q) => q,
        None => Qty::ZERO,
    }
}

/// `min(qty, bought − taken)`, not below zero.
fn rest(qty: Qty, bought: Qty, taken: Qty) -> Qty {
    qty.min_of((bought - taken).max_of(Qty::ZERO))
}

/// Returns the warning for an untaxed use of `items` (taxed according to their cards) on the date
/// of `doc`, when some of the goods were bought with VAT that is not in the tax credit in the
/// period of the use. This happens for a purchase without a posted tax invoice from the supplier,
/// or with one registered in a later period. Under the default `CREDIT_RIGHT` of
/// `vat.compensatingLiabilityTiming`, the п. 198.5 ПКУ liabilities on those goods wait for the
/// period of the registration (ЗІР 101.06 № 41102). Under `USE_DATE` they are charged on the date
/// of the use, following the letter of абз. 9 п. 198.5. In both cases the accountant is told what
/// the program did and what the other reading says (`engine.untaxed_use_credit_pending`). Returns
/// `None` if there are no such goods.
pub fn pending_credit_warning(
    ctx: &dyn PostingReads,
    doc: &Document,
    items: &[Id],
) -> Result<Option<Notice>> {
    let Some(port) = ctx.port::<dyn PurchaseTaxInvoices>() else {
        return Ok(None);
    };
    let rates = super::VatRates::on(ctx, doc.date)?;
    let mut names: Vec<String> = Vec::new();
    for item in items {
        let Some(card) = ctx.catalog_item_opt(item)? else {
            continue;
        };
        // An item that is exempt according to its card charges nothing at the use.
        if !super::item_rate(&card, &rates)?.is_taxed() || names.contains(&card.name) {
            continue;
        }
        for (recorder, _) in own_receipts(ctx, &doc.org, crate::typed::Ref::new(*item), doc.date)? {
            let Some(purchase) = ctx.document_opt(&recorder)? else {
                continue;
            };
            let with_credit = ctx
                .app()
                .document_has(&purchase.doc_type, Cap::Supply(Side::Supplier))
                && !goods_vat(ctx, &recorder, crate::typed::Ref::new(*item))?.is_without_vat();
            if with_credit
                && pending_credit(&port.purchase_credit(ctx, &recorder)?, doc.date).is_some()
            {
                names.push(card.name.clone());
                break;
            }
        }
    }
    if names.is_empty() {
        return Ok(None);
    }
    let names = names.join(", ");
    Ok(Some(Notice::new(
        EngineVatNotice::UntaxedUseCreditPending,
        match port.compensating_timing(ctx, &doc.org, doc.date)? {
            CompensatingTiming::CreditRight => format!(
                "Частину товару ({names}) куплено з ПДВ, але вхідної ПН на це придбання ще немає або її зареєстровано пізніше за цей місяць — права на податковий кредит у цьому періоді немає. ПЗ за п. 198.5 ПКУ за таким товаром програма нараховує не датою цього документа, а в періоді податкового кредиту за ПН постачальника (облікова політика «ПЗ за п. 198.5 ПКУ до реєстрації ПН»; так само ДПС — ЗІР 101.06 № 41102); поки ПН не зареєстровано, ПЗ немає. Буква абз. 9 п. 198.5 називає дату використання — перевірка може донарахувати ПЗ за цей місяць. Коли ПН внесено — перепроведіть документ"
            ),
            CompensatingTiming::UseDate => format!(
                "Частину товару ({names}) куплено з ПДВ, але вхідної ПН на це придбання ще немає або її зареєстровано пізніше за цей місяць — податкового кредиту за ним у цьому періоді немає. ПЗ за п. 198.5 ПКУ програма нараховує датою цього документа за буквою абз. 9 пункту (облікова політика «ПЗ за п. 198.5 ПКУ до реєстрації ПН» — «На дату використання»); ДПС вважає, що їх нараховують у періоді, коли ПН зареєстровано в ЄРПН (ЗІР 101.06 № 41102), а якщо ПН так і не зареєстровано — не нараховують"
            ),
        },
    )))
}

/// Returns the warning for an untaxed use of `items` (taxed according to their cards) on the date
/// of `doc`, when some of the goods were bought with VAT before the organization became a VAT
/// payer. The program charges no п. 198.5 ПКУ liabilities on them, because there was no right to
/// the credit. The letter of абз. 1 п. 198.5 names no such condition for a purchase after
/// 01.07.2015, and no ДПС position on it is known: that is the argument an audit may raise
/// (`engine.untaxed_use_bought_before_registration`). Returns `None` if there are no such goods.
pub fn before_registration_warning(
    ctx: &dyn PostingReads,
    doc: &Document,
    items: &[Id],
) -> Result<Option<Notice>> {
    let rates = super::VatRates::on(ctx, doc.date)?;
    let mut names: Vec<String> = Vec::new();
    for item in items {
        let Some(card) = ctx.catalog_item_opt(item)? else {
            continue;
        };
        if !super::item_rate(&card, &rates)?.is_taxed() || names.contains(&card.name) {
            continue;
        }
        for (recorder, _) in own_receipts(ctx, &doc.org, crate::typed::Ref::new(*item), doc.date)? {
            let Some(purchase) = ctx.document_opt(&recorder)? else {
                continue;
            };
            if ctx
                .app()
                .document_has(&purchase.doc_type, Cap::Supply(Side::Supplier))
                && !ctx.is_vat_payer(&purchase.org, purchase.date)?
                && super::seller_vat_payer(ctx, &purchase, Side::Supplier)? != Some(false)
            {
                names.push(card.name.clone());
                break;
            }
        }
    }
    if names.is_empty() {
        return Ok(None);
    }
    Ok(Some(Notice::new(
        EngineVatNotice::UntaxedUseBoughtBeforeRegistration,
        format!(
            "Частину товару ({}) куплено з ПДВ до реєстрації організації платником ПДВ: права на податковий кредит за ним не було, тож ПЗ за п. 198.5 ПКУ програма за ним не нараховує. Абз. 1 п. 198.5 умови про податковий кредит для придбаного після 01.07.2015 не ставить, роз'яснення ДПС саме про таке придбання немає — це довід перевірки",
            names.join(", ")
        ),
    )))
}

/// Returns the `stock` receipts of `item` through `through` whose batch is the receipt itself (not
/// a transfer, not an adjustment), as `(recorder, quantity)`.
fn own_receipts(
    ctx: &dyn PostingReads,
    org: &Id,
    item: crate::typed::Ref<crate::kinds::Item>,
    through: Date,
) -> Result<Vec<(Id, Qty)>> {
    let item = &item.id();
    Ok(
        own_receipts_dated(ctx, org, crate::typed::Ref::new(*item), through)?
            .into_iter()
            .map(|(r, _, q)| (r, q))
            .collect(),
    )
}

/// [`own_receipts`] with the date of each: `(recorder, date, quantity)`.
fn own_receipts_dated(
    ctx: &dyn PostingReads,
    org: &Id,
    item: crate::typed::Ref<crate::kinds::Item>,
    through: Date,
) -> Result<Vec<(Id, Date, Qty)>> {
    let item = &item.id();
    let q = MovementQuery::new(StockRecord::CODE, *org)
        .filter(DimFilter::new().eq(StockRecord::F.item.name(), item))
        .through(MomentBound::end_of_day(through));
    let mut out = Vec::new();
    for m in ctx.movements(&q)? {
        if m.sign < 0 {
            continue;
        }
        let own_batch = m
            .row
            .dim(StockRecord::F.batch.name())
            .is_some_and(|b| b == m.recorder_id.to_string());
        if own_batch {
            out.push((
                m.recorder_id,
                m.moment.date,
                m.row.qty(StockRecord::F.qty.name())?,
            ));
        }
    }
    Ok(out)
}

/// The goods of `item` that `org` bought without VAT through `through`, `(date, quantity)` in date
/// order: the receipts of `stock` whose batch is the receipt itself (not a transfer, not an
/// adjustment) by a purchase (`Cap::Supply(Side::Supplier)`) whose rows of the item bear no VAT
/// ([`super::goods_vat`]: the seller is not a VAT payer, an exempt supply, the zero rate, not an
/// object of VAT, «Без ПДВ» of the whole document). Goods that came otherwise (a
/// surplus, a production, an opening balance) are not here: the books do not say whether they were
/// bought with VAT, so the rate of the item card decides.
pub fn bought_without_vat(
    ctx: &dyn PostingReads,
    org: &Id,
    item: crate::typed::Ref<crate::kinds::Item>,
    through: Date,
) -> Result<Vec<(Date, Qty)>> {
    let item = &item.id();
    let mut verdicts: BTreeMap<Id, GoodsVat> = BTreeMap::new();
    let mut out = Vec::new();
    for (recorder, date, qty) in
        own_receipts_dated(ctx, org, crate::typed::Ref::new(*item), through)?
    {
        let goods = match verdicts.get(&recorder) {
            Some(v) => *v,
            None => {
                let v = goods_vat(ctx, &recorder, crate::typed::Ref::new(*item))?;
                verdicts.insert(recorder, v);
                v
            }
        };
        let without = goods.split(qty).1;
        if without.is_positive() {
            out.push((date, without));
        }
    }
    Ok(out)
}

/// Returns the receipts of `item` from the purchases of `org` (`Cap::Supply(Side::Supplier)`, their
/// own batches) through `through`, in date order. Each says what it tells about VAT: without VAT
/// ([`super::goods_vat`]), or with VAT and its tax credit
/// ([`PurchaseTaxInvoices::purchase_credit`]). Receipts that are not purchases are excluded.
fn purchase_receipts(
    ctx: &dyn PostingReads,
    org: &Id,
    item: crate::typed::Ref<crate::kinds::Item>,
    through: Date,
) -> Result<Vec<Receipt>> {
    let item = &item.id();
    let port = ctx.port::<dyn PurchaseTaxInvoices>();
    let mut kinds: BTreeMap<Id, Option<(GoodsVat, ReceiptKind)>> = BTreeMap::new();
    let mut out = Vec::new();
    for (recorder, date, qty) in
        own_receipts_dated(ctx, org, crate::typed::Ref::new(*item), through)?
    {
        if !qty.is_positive() {
            continue;
        }
        let kind = match kinds.get(&recorder) {
            Some(k) => k.clone(),
            None => {
                let k = match ctx.document_opt(&recorder)? {
                    Some(doc)
                        if ctx
                            .app()
                            .document_has(&doc.doc_type, Cap::Supply(Side::Supplier)) =>
                    {
                        let goods = goods_vat(ctx, &recorder, crate::typed::Ref::new(*item))?;
                        Some((
                            goods,
                            if goods.is_without_vat() {
                                ReceiptKind::WithoutVat
                            } else {
                                ReceiptKind::WithVat(match port {
                                    Some(p) => Some(p.purchase_credit(ctx, &recorder)?),
                                    None => None,
                                })
                            },
                        ))
                    }
                    Some(_) | None => None,
                };
                kinds.insert(recorder, k.clone());
                k
            }
        };
        let Some((goods, with_vat)) = kind else {
            continue;
        };
        let (with, without) = goods.split(qty);
        for (qty, kind) in [(with, with_vat), (without, ReceiptKind::WithoutVat)] {
            if qty.is_positive() {
                out.push(Receipt {
                    purchase: recorder,
                    date,
                    qty,
                    kind,
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(n: i64) -> Qty {
        Qty::from_int(n)
    }

    #[test]
    fn the_compensated_goods_go_first() {
        // With 1 000 bought and 500 used, 500 more are covered, and 200 of 700 are not.
        assert_eq!(rest(q(500), q(1000), q(0)), q(500));
        assert_eq!(rest(q(700), q(1000), q(500)), q(500));
        assert_eq!(rest(q(300), q(1000), q(1000)), q(0));
        // Nothing was bought that way, so nothing is covered.
        assert_eq!(rest(q(300), q(0), q(0)), q(0));
    }

    fn receipt(date: Date, n: i64, kind: ReceiptKind) -> Receipt {
        Receipt {
            purchase: Id::new(),
            date,
            qty: q(n),
            kind,
        }
    }

    fn average(pools: &[(Pool, i64)], pending: Vec<(Id, Option<Date>)>) -> AverageParts {
        let mut parts = StockParts::default();
        for (pool, n) in pools {
            parts.receive(*pool, q(*n), Amount::from_int(*n * 300));
        }
        AverageParts {
            parts,
            pending,
            issued: BTreeMap::new(),
        }
    }

    #[test]
    fn the_average_takes_the_parts_in_proportion_of_article_199_too() {
        // Stock: 300 bought for an untaxed use, 600 without VAT, 400 with the credit and 1 000 of
        // ст. 199. Using 500 takes all 300 bought for it and 200 in proportion (600 : 400 : 1 000 →
        // 60, 40, 100).
        let invoice = Id::new();
        let share = kernel::VatCreditCoef::HUNDRED;
        let mut a = average(
            &[
                (Pool::Untaxed, 300),
                (Pool::NoVat, 600),
                (Pool::Credited, 400),
                (Pool::Mixed(invoice, share), 1000),
            ],
            Vec::new(),
        );
        let taken = a.untaxed_use(q(500), kernel::date!(2026, 3, 16));
        let c = a.covered_by(&taken, CompensatingTiming::CreditRight);
        assert_eq!((c.compensated, c.without_vat), (q(300), q(60)));
        assert_eq!(c.mixed_of(&invoice), q(100));
        // The 40 credited charge the liabilities: not covered.
        assert_eq!(taken.of(Pool::Credited), q(40));
    }

    #[test]
    fn the_credit_pending_waits_for_the_registration() {
        // 50 units of a purchase registered in April are pending at a March use, with the date; at
        // an April use they are credited; under USE_DATE they are charged at the use.
        let purchase = Id::new();
        let april = kernel::date!(2026, 4, 20);
        let pending = || vec![(purchase, Some(april))];
        let mut a = average(&[(Pool::Pending(purchase), 50)], pending());
        let taken = a.untaxed_use(q(50), kernel::date!(2026, 3, 16));
        let c = a.covered_by(&taken, CompensatingTiming::CreditRight);
        assert_eq!(c.pending_of(&purchase), q(50));
        assert_eq!(c.pending[0].credit, Some(april));
        assert!(
            a.covered_by(&taken, CompensatingTiming::UseDate)
                .pending
                .is_empty()
        );
        let mut a = average(&[(Pool::Pending(purchase), 50)], pending());
        let taken = a.untaxed_use(q(50), kernel::date!(2026, 4, 30));
        assert_eq!(taken.of(Pool::Credited), q(50));
        assert!(
            a.covered_by(&taken, CompensatingTiming::CreditRight)
                .pending
                .is_empty()
        );
    }

    #[test]
    fn fifo_takes_the_layers_in_their_order() {
        // With 400 bought with the credit first and then 600 without VAT, selling 500 takes 400
        // with the credit (charged) and 100 without VAT. In the other order it takes 500 without
        // VAT.
        let d = kernel::date!(2026, 2, 5);
        let credit = receipt(
            d,
            400,
            ReceiptKind::WithVat(Some(PurchaseCredit::Registered { registered: d })),
        );
        let without = receipt(d, 600, ReceiptKind::WithoutVat);
        let pools = Pools {
            compensated: Vec::new(),
            receipts: vec![credit.clone(), without.clone()],
            timing: CompensatingTiming::CreditRight,
        };
        let on = kernel::date!(2026, 3, 16);
        let first = pools.split_fifo(
            q(500),
            on,
            &Covered::NONE,
            &[(credit.purchase, q(400)), (without.purchase, q(600))],
        );
        assert_eq!((first.compensated, first.without_vat), (q(0), q(100)));
        // The charged batch is named, because its own cost is the base.
        assert_eq!(
            first.taxed,
            vec![TaxedLayer {
                batch: credit.purchase,
                qty: q(400),
                share: None,
            }]
        );
        let other = pools.split_fifo(
            q(500),
            on,
            &Covered::NONE,
            &[(without.purchase, q(600)), (credit.purchase, q(400))],
        );
        assert_eq!(other.without_vat, q(500));
        // The compensated goods go first (a provisional decision), and their layer is skipped.
        let marked = receipt(
            d,
            30,
            ReceiptKind::WithVat(Some(PurchaseCredit::Compensated)),
        );
        let pools = Pools {
            compensated: vec![(d, q(30))],
            receipts: vec![credit.clone(), marked.clone()],
            timing: CompensatingTiming::CreditRight,
        };
        let part = pools.split_fifo(
            q(30),
            on,
            &Covered::NONE,
            &[(credit.purchase, q(400)), (marked.purchase, q(30))],
        );
        assert_eq!((part.compensated, part.without_vat), (q(30), q(0)));
        assert_eq!(
            issued(&[(credit.purchase, q(400))], q(30)),
            vec![(credit.purchase, q(30))]
        );
    }

    #[test]
    fn bought_through_a_date() {
        let item = Id::new();
        let c = Compensated::of(BTreeMap::from([(
            item,
            vec![
                (kernel::date!(2026, 2, 10), q(1000)),
                (kernel::date!(2026, 4, 1), q(400)),
            ],
        )]));
        assert_eq!(c.bought(&item, kernel::date!(2026, 2, 9)), q(0));
        assert_eq!(c.bought(&item, kernel::date!(2026, 3, 16)), q(1000));
        assert_eq!(c.bought(&item, kernel::date!(2026, 4, 1)), q(1400));
        assert_eq!(c.bought(&Id::new(), kernel::date!(2026, 4, 1)), q(0));
    }
}
