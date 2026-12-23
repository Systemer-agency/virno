//! Splits a change in the cost of the goods of a receipt (a price change in a receipt row by
//! «Коригування надходження»; transport and procurement costs typed after the receipt by «Ручна
//! операція» with its «Партія») according to where the goods of the batch are
//! now ([`follow`]). НП(С)БО 9 п. 9 divides the transport costs between «залишок запасів» and the
//! stock «що вибули (використані, реалізовані, безоплатно передані тощо)», and books the share of
//! the stock gone «на тих самих рахунках обліку, у кореспонденції з якими відображено вибуття цих
//! запасів»; the same holds for a change of the price, which corrects the item the cost went to.
//! The method of the policy (the same as for a return to the supplier) decides:
//!
//! * FIFO: the units of the receipt's batch left on the date of the adjustment take the price
//!   change per unit; the rest is gone, split over the issues of the batch by their units (the
//!   batch is identified, and its units are the receipt's);
//! * the average: after the receipt the change dissolves in the pool of the item on the warehouse.
//!   Each issue takes the share q / Q of every part of the pool, so the share of the change left in
//!   the stock is f = Π (1 − qᵢ / Qᵢ) over the issues between the receipt and the adjustment; later
//!   receipts do not change it.
//!
//! A transfer to another warehouse is not an issue from the enterprise: the share of the units it
//! moved follows them. The batch keeps its receipt on the receiving warehouse (НП(С)БО 9 п. 20),
//! where the same split applies from the moment of the transfer: what is still there is that
//! warehouse's stock, and what was sold or written off there goes where that issue booked its cost.
//!
//! The part left is rounded to the kopeck (half away from zero), and the part gone is the rest,
//! split over the issues by their weights, each rounded to the kopeck and the last taking the
//! remainder, so the parts add up to the change of the row. An issue from a year earlier than the
//! adjustment is [`Lies::Earlier`] (the cost of a closed year is not reversed).

use std::collections::BTreeMap;

use chrono::Datelike;
use kernel::{Amount, Exact, Id, Moment, MomentBound, Qty, Rounding};

use super::costing::StoredCostingRequest;
use super::register::STOCK;
use super::target::{CostTarget, cost_target};
use crate::InventoryMethod;
use crate::PostingReads;
use crate::error::Result;
use crate::gl::GlEntry;
use crate::platform::document::Document;
use crate::platform::ledger::registers::{DimFilter, MovementQuery};
use crate::registers::RegMovement;

/// Where a part of a batch's cost change is now (every part has the sign of the change).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lies {
    /// In the receipt's batch in the stock of `warehouse`: the receipt's warehouse
    /// (`received: None`), or one the goods were transferred to, with the account and subconto on
    /// which the transfer received them.
    Stock {
        warehouse: Id,
        received: Option<(String, [Option<String>; 3])>,
        amount: Amount,
    },
    /// Sold in the year of the change (the predicate of [`follow`]): the cost of sales.
    Sales(Amount),
    /// Issued in another way in the year of the change (a write-off, production, a shortage): the
    /// account the issue debited, with its subconto, and the conditional supply flag of п. 198.5
    /// ПКУ from its costing request, if the issue bears VAT liabilities (a shortage beyond the
    /// norms: the share of a delivery bought with VAT joins the VAT base).
    Account {
        account: String,
        sub: [Option<String>; 3],
        amount: Amount,
        mark: Option<Box<crate::accounting::vat::conditional::ConditionalMark>>,
    },
    /// Gone in an earlier year: the cost of a closed year is not reversed.
    Earlier(Amount),
    /// Gone by an issue whose account cannot take the change: an account kept by a register (a
    /// return to the supplier on 631), a transfer to a place of another valued register (a
    /// commission agent, a processor), a receipt valued by the issue, or an issue without its
    /// request on the key.
    Other(Amount),
}

impl Lies {
    /// The amount of the part.
    pub fn amount(&self) -> Amount {
        match self {
            Lies::Stock { amount, .. } | Lies::Account { amount, .. } => *amount,
            Lies::Sales(a) | Lies::Earlier(a) | Lies::Other(a) => *a,
        }
    }
}

/// What a document is to the split: a sale (its issues reverse the cost of sales), and an account
/// a register keeps (an issue to it cannot take the change).
pub struct Judge<'a> {
    pub is_sale: &'a dyn Fn(&str) -> bool,
    pub kept_by_register: &'a dyn Fn(&str) -> bool,
}

/// How far a chain of warehouse transfers is followed; anything deeper is [`Lies::Other`].
const MAX_DEPTH: usize = 8;

/// A stock issue between the arrival of the goods on a warehouse and the change: its moment,
/// quantity, the quantity of the pool just before it (for the average), and its recorder and line.
struct Issue {
    moment: Moment,
    qty: Qty,
    pool: Qty,
    recorder: Id,
    line: i64,
}

/// The issues of `item` on `warehouse` (of the batch `batch`, if given) after `since` and before
/// the change `doc`, each with the quantity before it, plus the quantity on the key at `since`.
fn issues(
    ctx: &dyn PostingReads,
    doc: &Document,
    since: Moment,
    warehouse: crate::typed::Ref<crate::kinds::Warehouse>,
    item: crate::typed::Ref<crate::kinds::Item>,
    batch: Option<crate::typed::AnyDocRef>,
) -> Result<Vec<Issue>> {
    let warehouse = warehouse.id();
    let item = item.id();
    let batch = batch.map(|r| r.id());
    let mut filter = DimFilter::new().eq("warehouse", warehouse).eq("item", item);
    if let Some(b) = batch {
        filter = filter.eq("batch", b);
    }
    let start = ctx
        .balance_total(STOCK, &doc.org, MomentBound::Through(since), &filter)?
        .qty(
            crate::accounting::stock::register::StockRecord::F
                .qty
                .name(),
        )?;
    let mut moves = ctx.movements(
        &MovementQuery::new(STOCK, doc.org)
            .filter(filter)
            .after(MomentBound::Through(since))
            .through(MomentBound::Before(doc.moment()))
            .exclude_recorder(doc.id),
    )?;
    moves.sort_by_key(|m| (m.moment, m.id));
    let mut pool = start;
    let mut out = Vec::new();
    for m in moves {
        let q = m.row.qty(
            crate::accounting::stock::register::StockRecord::F
                .qty
                .name(),
        )?;
        if q.is_zero() {
            continue;
        }
        if m.sign < 0 {
            out.push(Issue {
                moment: m.moment,
                qty: q,
                pool,
                recorder: m.recorder_id,
                line: m.line_no,
            });
            pool -= q;
        } else {
            pool += q;
        }
    }
    Ok(out)
}

/// Splits the change `change` for `qty` units of `item` from the receipt `receipt` (its batch on
/// `warehouse`) by where the goods are on the date of the change document `doc` ([`Lies`], see the
/// module documentation). Equal places are merged, and the parts add up to `change` exactly.
#[expect(
    clippy::too_many_arguments,
    reason = "the row of the change, its receipt, the method and what a document is"
)]
pub fn follow(
    ctx: &dyn PostingReads,
    doc: &Document,
    receipt: &Document,
    method: InventoryMethod,
    warehouse: crate::typed::Ref<crate::kinds::Warehouse>,
    item: crate::typed::Ref<crate::kinds::Item>,
    qty: Qty,
    change: Amount,
    judge: &Judge<'_>,
) -> Result<Vec<Lies>> {
    let warehouse = warehouse.id();
    let item = item.id();
    let mut out = Vec::new();
    if change.is_zero() {
        return Ok(out);
    }
    if !qty.is_positive() {
        out.push(Lies::Stock {
            warehouse,
            received: None,
            amount: change,
        });
        return Ok(out);
    }
    let at = Place {
        warehouse,
        since: receipt.moment(),
        qty,
        received: None,
    };
    follow_at(
        ctx,
        doc,
        crate::typed::AnyDocRef(receipt.id),
        method,
        crate::typed::Ref::new(item),
        &at,
        change,
        judge,
        &mut vec![warehouse],
        &mut out,
    )?;
    Ok(merge(out))
}

/// A warehouse where goods of the batch arrived: since when, how many units, and the account on
/// which the transfer received them (`None` for the warehouse of the receipt).
struct Place {
    warehouse: Id,
    since: Moment,
    qty: Qty,
    received: Option<(String, [Option<String>; 3])>,
}

/// Where an issue took the goods to.
enum Went {
    Transfer {
        to: Id,
        account: String,
        sub: [Option<String>; 3],
    },
    Sale,
    Account {
        account: String,
        sub: [Option<String>; 3],
        mark: Option<Box<crate::accounting::vat::conditional::ConditionalMark>>,
    },
    Other,
}

#[expect(
    clippy::too_many_arguments,
    reason = "the place, the batch, the method and the path of the transfers"
)]
fn follow_at(
    ctx: &dyn PostingReads,
    doc: &Document,
    batch: crate::typed::AnyDocRef,
    method: InventoryMethod,
    item: crate::typed::Ref<crate::kinds::Item>,
    at: &Place,
    change: Amount,
    judge: &Judge<'_>,
    path: &mut Vec<Id>,
    out: &mut Vec<Lies>,
) -> Result<()> {
    let batch = batch.id();
    let item = item.id();
    let one = Exact::from(Qty::from_int(1));
    // Computes the share left in the stock of the place and the weight of each issue in the part
    // gone.
    let (stock_share, issues, weights) = match method {
        InventoryMethod::Fifo => {
            let left = ctx
                .balance_total(
                    STOCK,
                    &doc.org,
                    MomentBound::Before(doc.moment()),
                    &DimFilter::new()
                        .eq("warehouse", at.warehouse)
                        .eq("item", item)
                        .eq("batch", batch),
                )?
                .qty(
                    crate::accounting::stock::register::StockRecord::F
                        .qty
                        .name(),
                )?;
            let in_stock = left.min(at.qty).max(Qty::ZERO);
            let issues = issues(
                ctx,
                doc,
                at.since,
                crate::typed::Ref::new(at.warehouse),
                crate::typed::Ref::new(item),
                Some(crate::typed::AnyDocRef(batch)),
            )?;
            let weights: Vec<Exact> = issues.iter().map(|i| Exact::from(i.qty)).collect();
            (
                Exact::new(in_stock.decimal() / at.qty.decimal()),
                issues,
                weights,
            )
        }
        InventoryMethod::Average => {
            let issues = issues(
                ctx,
                doc,
                at.since,
                crate::typed::Ref::new(at.warehouse),
                crate::typed::Ref::new(item),
                None,
            )?;
            // F = Π (1 − qᵢ / Qᵢ): each issue takes the share left before it × qᵢ / Qᵢ.
            let mut left = one;
            let mut weights = Vec::with_capacity(issues.len());
            for i in &issues {
                // An issue from an empty pool (negative stock is allowed) takes whatever is left.
                let taken = match Exact::from(i.qty).checked_div(Exact::from(i.pool)) {
                    Some(t) if i.pool.is_positive() => t.min_of(one),
                    Some(_) | None => one,
                };
                let share = left * taken;
                weights.push(share);
                left -= share;
            }
            (left, issues, weights)
        }
    };
    let stock = (Exact::from(change) * stock_share).round(Rounding::Kopeck);
    if !stock.is_zero() {
        out.push(Lies::Stock {
            warehouse: at.warehouse,
            received: at.received.clone(),
            amount: stock,
        });
    }
    let gone = change - stock;
    if gone.is_zero() {
        return Ok(());
    }
    if issues.is_empty() {
        out.push(Lies::Other(gone));
        return Ok(());
    }
    let parts = shares(&weights, gone);
    let year = doc.date.year();
    // The transfers to one warehouse are followed together, from the first of them.
    let mut transfers: BTreeMap<Id, (Place, Amount)> = BTreeMap::new();
    for (issue, part) in issues.iter().zip(parts) {
        if part.is_zero() {
            continue;
        }
        let target = went(
            ctx,
            crate::typed::Ref::new(at.warehouse),
            crate::typed::Ref::new(item),
            issue,
            judge,
        )?;
        match target {
            Went::Transfer { to, account, sub } => {
                let e = transfers.entry(to).or_insert((
                    Place {
                        warehouse: to,
                        since: issue.moment,
                        qty: Qty::ZERO,
                        received: Some((account, sub)),
                    },
                    Amount::ZERO,
                ));
                e.0.qty += issue.qty;
                e.1 += part;
            }
            Went::Sale | Went::Account { .. } | Went::Other if issue.moment.date.year() < year => {
                out.push(Lies::Earlier(part));
            }
            Went::Sale => out.push(Lies::Sales(part)),
            Went::Account { account, sub, mark } => out.push(Lies::Account {
                account,
                sub,
                amount: part,
                mark,
            }),
            Went::Other => out.push(Lies::Other(part)),
        }
    }
    for (to, (place, amount)) in transfers {
        // A transfer back to a warehouse on the path, or a chain too long: the units are counted
        // there already, or cannot be followed.
        if path.contains(&to) || path.len() >= MAX_DEPTH {
            out.push(Lies::Other(amount));
            continue;
        }
        path.push(to);
        follow_at(
            ctx,
            doc,
            crate::typed::AnyDocRef(batch),
            method,
            crate::typed::Ref::new(item),
            &place,
            amount,
            judge,
            path,
            out,
        )?;
        path.pop();
    }
    Ok(())
}

/// Where an issue took the goods of `item` from `warehouse`, by its costing request for the key
/// (the request for the movement's line, if there is one).
fn went(
    ctx: &dyn PostingReads,
    warehouse: crate::typed::Ref<crate::kinds::Warehouse>,
    item: crate::typed::Ref<crate::kinds::Item>,
    issue: &Issue,
    judge: &Judge<'_>,
) -> Result<Went> {
    let warehouse = warehouse.id();
    let item = item.id();
    let wh = warehouse.to_string();
    let on_key: Vec<StoredCostingRequest> = ctx
        .recorder_costing_requests(&issue.recorder)?
        .into_iter()
        .filter(|r| {
            r.request.register == STOCK
                && r.request.item == item
                && r.request.location.0.first() == Some(&wh)
        })
        .collect();
    let request = on_key
        .iter()
        .find(|r| r.request.line_no == issue.line)
        .or_else(|| on_key.first());
    let Some(r) = request else {
        return Ok(Went::Other);
    };
    let r = &r.request;
    match cost_target(ctx.app(), r)? {
        Some(CostTarget::Transfer(key)) => {
            return Ok(match key.warehouse()? {
                Some(to) if key.is_stock() => Went::Transfer {
                    to,
                    account: r.dr_account.clone(),
                    sub: r.dr_sub.clone(),
                },
                Some(_) | None => Went::Other,
            });
        }
        Some(CostTarget::Receive(_)) => return Ok(Went::Other),
        None => {}
    }
    let sale = ctx
        .document_type_of(&issue.recorder)?
        .as_deref()
        .is_some_and(judge.is_sale);
    if sale {
        return Ok(Went::Sale);
    }
    if (judge.kept_by_register)(&r.dr_account) {
        return Ok(Went::Other);
    }
    Ok(Went::Account {
        account: r.dr_account.clone(),
        sub: r.dr_sub.clone(),
        mark: crate::accounting::vat::conditional::mark_of(r)?.map(Box::new),
    })
}

/// Whether two parts are in the same place, ignoring their amounts.
fn same_place(a: &Lies, b: &Lies) -> bool {
    match a {
        Lies::Stock {
            warehouse,
            received,
            ..
        } => {
            matches!(b, Lies::Stock { warehouse: w, received: r, .. } if w == warehouse && r == received)
        }
        Lies::Sales(_) => matches!(b, Lies::Sales(_)),
        Lies::Account {
            account, sub, mark, ..
        } => {
            matches!(b, Lies::Account { account: a, sub: s, mark: m, .. } if a == account && s == sub && m == mark)
        }
        Lies::Earlier(_) => matches!(b, Lies::Earlier(_)),
        Lies::Other(_) => matches!(b, Lies::Other(_)),
    }
}

/// The parts merged by their place, in the order of their first appearance.
fn merge(parts: Vec<Lies>) -> Vec<Lies> {
    let mut out: Vec<Lies> = Vec::new();
    for p in parts {
        match out.iter_mut().find(|o| same_place(o, &p)) {
            Some(o) => add(o, p.amount()),
            None => out.push(p),
        }
    }
    out.retain(|p| !p.amount().is_zero());
    out
}

fn add(part: &mut Lies, more: Amount) {
    match part {
        Lies::Stock { amount, .. } | Lies::Account { amount, .. } => *amount += more,
        Lies::Sales(a) | Lies::Earlier(a) | Lies::Other(a) => *a += more,
    }
}

/// Splits `total` in proportion to `weights` (the amounts, quantities or weights of the rows of
/// «Додаткові витрати на придбання»): each part is rounded to the kopeck and the last one takes the
/// rest, so the parts add up to `total` exactly. If no weight is positive, the last part takes
/// everything.
pub fn allocate(weights: &[Exact], total: Amount) -> Vec<Amount> {
    shares(weights, total)
}

/// Splits `total` in proportion to `weights`: each part is rounded to the kopeck and the last one
/// takes the rest, so the parts add up to `total` exactly. If no weight is positive, the last part
/// takes everything.
fn shares(weights: &[Exact], total: Amount) -> Vec<Amount> {
    let sum = weights.iter().fold(Exact::ZERO, |a, w| a + *w);
    let n = weights.len();
    let mut left = total;
    let mut out = Vec::with_capacity(n);
    for (k, w) in weights.iter().enumerate() {
        if k + 1 == n {
            out.push(left);
            break;
        }
        let share = match w.checked_div(sum) {
            Some(f) => (Exact::from(total) * f).round(Rounding::Kopeck),
            None => Amount::ZERO,
        };
        let share = share.clamp_to(left);
        out.push(share);
        left -= share;
    }
    out
}

/// Caps an amount at `limit` in absolute value (`limit` has the same sign).
trait ClampTo {
    fn clamp_to(self, limit: Amount) -> Amount;
}

impl ClampTo for Amount {
    fn clamp_to(self, limit: Amount) -> Amount {
        if self.abs() > limit.abs() {
            limit
        } else {
            self
        }
    }
}

// ---- transport and procurement costs typed for a batch ----

/// The quantity that the receipt `receipt` brought to the key `(warehouse, item)` as its own batch
/// (its `stock` receipts with the batch of the receipt).
pub fn received_qty(
    ctx: &dyn PostingReads,
    receipt: &Document,
    warehouse: crate::typed::Ref<crate::kinds::Warehouse>,
    item: crate::typed::Ref<crate::kinds::Item>,
) -> Result<Qty> {
    let warehouse = warehouse.id();
    let item = item.id();
    let f = super::register::StockRecord::F;
    let (wh, it, own) = (
        warehouse.to_string(),
        item.to_string(),
        receipt.id.to_string(),
    );
    ctx.recorder_movements(&receipt.id)?
        .iter()
        .filter(|m| {
            m.register == STOCK
                && m.sign > 0
                && m.row.dim(f.warehouse.name()) == Some(wh.as_str())
                && m.row.dim(f.item.name()) == Some(it.as_str())
                && m.row.dim(f.batch.name()) == Some(own.as_str())
        })
        .map(|m| m.row.qty(f.qty.name()))
        .sum::<Result<Qty>>()
}

/// An amount without quantity that a document debits to a receipt's batch on one stock key:
/// transport and procurement costs after the receipt (НП(С)БО 9 п. 9), from a row of «Ручна
/// операція» with its «Партія» or a row of «Додаткові витрати на придбання». The share of it that
/// belongs to goods of the batch already gone or moved is booked where they went ([`cost_parts`],
/// [`share_rows`]; the core calculator «Частка ТЗВ вибулих запасів» keeps it current,
/// [`BatchCosts`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchCostLine {
    /// The receipt whose batch takes the amount.
    pub batch: Id,
    pub warehouse: Id,
    pub item: Id,
    /// The stock account the amount is debited to and its subconto: the credit side of the rows
    /// that move the share away.
    pub stock: String,
    pub subs: [Option<String>; 3],
    pub amount: Amount,
    /// The content of the share rows (`None` gives only the standard text).
    pub content: Option<String>,
}

/// Where the amount of `line` is now, by the rule of the core ([`follow`], the same as «Коригування
/// надходження»): for the units of the batch received on the key, these are the stock of the
/// warehouse, the warehouses the goods were transferred to, the cost of sales, the account of any
/// other issue (production: 23, a shortage: 947), the goods gone in an earlier year and whatever no
/// account can take. `None` if the receipt is gone or did not bring the item to the warehouse (the
/// whole amount stays in the stock).
pub fn cost_parts(
    ctx: &dyn PostingReads,
    doc: &Document,
    accounts: &crate::register_side::RegisterAccounts,
    line: &BatchCostLine,
) -> Result<Option<Vec<Lies>>> {
    let Some(receipt) = ctx.document_opt(&line.batch)? else {
        return Ok(None);
    };
    let received = received_qty(
        ctx,
        &receipt,
        crate::typed::Ref::new(line.warehouse),
        crate::typed::Ref::new(line.item),
    )?;
    if !received.is_positive() {
        return Ok(None);
    }
    let method =
        crate::accounting::policy::PolicyReadExt::policy(ctx, &doc.org, doc.date)?.inventory_method;
    let sales = ctx
        .app()
        .documents_with(crate::accounting::caps::Cap::Supply(
            crate::settlements::Side::Customer,
        ));
    let parts = follow(
        ctx,
        doc,
        &receipt,
        method,
        crate::typed::Ref::new(line.warehouse),
        crate::typed::Ref::new(line.item),
        received,
        line.amount,
        &Judge {
            is_sale: &|t| sales.iter().any(|s| s == t),
            kept_by_register: &|a| accounts.mirror(a).is_some(),
        },
    )?;
    Ok(Some(parts))
}

/// The amount of `parts` that cannot follow the goods: gone in an earlier year, or by an issue
/// whose account cannot take it (it is booked to other operating expenses, 949).
pub fn unfollowed(parts: &[Lies]) -> Amount {
    parts
        .iter()
        .map(|p| match p {
            Lies::Earlier(a) | Lies::Other(a) => *a,
            Lies::Stock { .. } | Lies::Sales(_) | Lies::Account { .. } => Amount::ZERO,
        })
        .sum()
}

/// The rows that move the share of `line` that has gone or moved to where it is now
/// ([`cost_parts`]; НП(С)БО 9 п. 9: «на тих самих рахунках обліку, у кореспонденції з якими
/// відображено вибуття цих запасів»). Each part is posted as Дт <where it lies> Кт <the stock
/// account of the line>, and the batch of the line loses the same amount (`source` gives the
/// movements of the line's key for a signed amount it loses, with the debit account of the part as
/// the other side of the entry). The debit is the cost of sales (902 by the item); the account and
/// subconto of the issue (Дт 23 of the requisition, Дт 947 of the shortage); the stock of the
/// warehouse the goods were transferred to (its Дт 281, where the batch gains the amount); or other
/// operating expenses (949) for goods gone in an earlier year and for an issue whose account cannot
/// take it.
pub fn share_rows(
    parts: &[Lies],
    line: &BatchCostLine,
    source: &mut dyn FnMut(Amount, &str) -> Result<Vec<RegMovement>>,
) -> Result<(Vec<GlEntry>, Vec<RegMovement>)> {
    let (mut entries, mut movements) = (Vec::new(), Vec::new());
    let cost_of_sales = crate::accounting::chart::acc::COST_OF_GOODS_SOLD.code();
    let other = crate::accounting::chart::acc::OTHER_OPERATING_EXPENSE_ITEMS.code();
    let content = match &line.content {
        Some(c) => format!("Частка ТЗВ, що припадає на вибулі запаси партії (НП(С)БО 9 п. 9), {c}"),
        None => "Частка ТЗВ, що припадає на вибулі запаси партії (НП(С)БО 9 п. 9)".to_string(),
    };
    for part in parts {
        // The debit of the part is where it lies; the stock of the line keeps the rest.
        let (dr, dr_sub, moved_to) = match part {
            Lies::Stock { received: None, .. } => continue,
            Lies::Stock {
                warehouse,
                received: Some((account, sub)),
                ..
            } => (account.clone(), sub.clone(), Some(*warehouse)),
            Lies::Sales(_) => (
                cost_of_sales.to_string(),
                [line.subs[0].clone(), None, None],
                None,
            ),
            Lies::Account { account, sub, .. } => (account.clone(), sub.clone(), None),
            Lies::Earlier(_) | Lies::Other(_) => (other.to_string(), [None, None, None], None),
        };
        let amount = part.amount();
        let content = match moved_to {
            Some(_) => content.replace(
                "що припадає на вибулі запаси партії",
                "що припадає на переміщені запаси партії",
            ),
            None => content.clone(),
        };
        let mut e = GlEntry::between(
            crate::typed::Account::stored(&dr),
            crate::typed::Account::stored(&line.stock),
            amount,
        )
        .content(content);
        e.dr_sub = dr_sub;
        e.cr_sub = line.subs.clone();
        entries.push(e);
        movements.extend(source(-amount, &dr)?);
        if let Some(to) = moved_to {
            let mv = if amount.is_negative() {
                super::StockMove::issue(to, line.item).amount(-amount)
            } else {
                super::StockMove::receipt(to, line.item).amount(amount)
            };
            movements.push(mv.batch(line.batch).movement());
        }
    }
    Ok((entries, movements))
}

/// The rows a document of `doc_type` writes on behalf of its amounts typed for batches: the share
/// gone or moved ([`share_rows`]), computed again whenever the movements of the key change.
pub type BatchCostRows =
    fn(&dyn PostingReads, &Document) -> Result<(Vec<GlEntry>, Vec<RegMovement>)>;

/// A document type that debits amounts without quantity to the batches of receipts
/// ([`BatchCostLine`]). The core calculator «Частка ТЗВ вибулих запасів» rebuilds its rows
/// ([`BatchCostRows`]) when the movements of a key it touches change: a sale entered back-dated
/// before it, its unposting, a transfer.
#[derive(Clone, Copy)]
pub struct BatchCostSource {
    pub doc_type: &'static str,
    pub rows: BatchCostRows,
}

impl std::fmt::Debug for BatchCostSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BatchCostSource")
            .field("doc_type", &self.doc_type)
            .finish()
    }
}

/// The point of the document types of other modules that type costs to batches
/// (`Many`: `m.contribute::<BatchCosts>(BatchCostSource { … })`); «Ручна операція» of the core is
/// one by itself.
pub struct BatchCosts;

// surface: the module document types that enter costs against batches («Додаткові витрати на
// придбання» of mod-trade); the core calculator «Частка ТЗВ вибулих запасів» follows them as it
// follows «Ручна операція»
impl crate::platform::app::Point for BatchCosts {
    type Item = BatchCostSource;
    type Arity = crate::platform::app::Many;
    const NAME: &'static str = "batch_costs";
}
