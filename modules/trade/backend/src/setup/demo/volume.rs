//! The volume layer of trade («Sales», «Purchases»): two Day parts in every template that buy and
//! sell for the template's volume master data, the lists `vol.customers`, `vol.suppliers`,
//! `vol.items` and `vol.services` of `engine::demo::vol` (written by the volume setup of
//! `mod-demo`). Without any of these lists the parts do nothing, so the story and the other
//! modules' volume parts run without this layer.
//!
//! **Purchases of the day** (order [`PURCHASES`]):
//! * goods receipts on working days, `profile.goods_receipts` a month (but every group at least
//!   every two months, [`MAX_TURN`]): a group of items in turn (round robin over the groups of
//!   `vol.items` that a goods supplier of `vol.suppliers` serves), from a supplier of the group.
//!   There is a line for every item of the group below its reorder point, up to the stock that
//!   covers the time until the group's next turn and half a month more. The demand of a month is
//!   what the sales of the profile take from the item (the expected number of lines and packs by
//!   the weight of the item) or, for an item another module consumes (materials of the bakery),
//!   what it plans to consume (`vol.material_demand`) or what was consumed since the last receipt,
//!   when that is more. On the first working day of the calendar every group is stocked once. The
//!   cost is `VolItem::cost` with the price index and ±1.5 % of the lot, so the FIFO layers differ;
//! * service receipts from the service suppliers, `profile.service_receipts` a month, to the
//!   expense account of the expense item of the service group;
//! * a return to a supplier every `profile.supplier_return_months` months (part of a line of a
//!   receipt of the last month that is still in stock).
//!
//! **Sales of the day** (order [`SALES`]):
//! * customer invoices (saved, not posted, like the story's). The sale follows «на підставі» the
//!   invoice 1–3 days later, or 3–6 days later for a customer who prepays (`PayProfile::Prepay`),
//!   whose prepayment is the first event;
//! * direct sales: the rest of `profile.sales`. Customers are picked by their weights, 1–12 lines
//!   by the weights of the items, quantities in packs (the bakery sells a share of the day's stock,
//!   only products in stock, so its revenue follows the output). A line never takes more than the
//!   stock of the day (`Demo::stock_on_hand`), and a sale with no line in stock is not made;
//! * returns from customers: part of a line of a sale of the last 2–20 days.
//!
//! The counts of a month are the profile × the season (trade) × the scale of the mode
//! (`Demo::scaled`), spread over the days by the weekday weights and the production calendar
//! (`generators::calendar::spread`). The prices follow a price index revised every quarter by +2–4
//! % (`trade.vol.price`), the customer's discount and, for a contract in a foreign currency, the
//! НБУ rate of the day.
//!
//! **What it leaves**: `vol.receivables` for every sale (for a prepaying customer, for the
//! invoice), `vol.payables` for every receipt, and an `IncomingInvoice`
//! `{doc, kind: "vol", number, date}` for a receipt with VAT (its supplier's tax invoice, which the
//! volume VAT part enters when the supplier registers it). A return lowers the receivable or
//! payable still in the list; if it is already paid, the money stays as an advance
//! (`creditAsAdvance`).
//!
//! Determinism: the streams `trade.purchases`, `trade.services`, `trade.prices`, `trade.sales`; the
//! objects from the session lists in their order; integers and decimals only.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate, Weekday};
use engine::accounting::catalogs::ExpenseItemData;
use engine::demo::generators::calendar;
use engine::demo::vol::{
    CustomerKind, MaterialDemand, PayProfile, Payable, Receivable, SupplierKind, VolCustomer,
    VolItem, VolService, VolSupplier,
};
use engine::demo::{Demo, DemoPart, DemoRng, amount_of, id_of};
use engine::fields::Row;
use engine::kinds::{ExpenseItem, Warehouse};
use engine::prelude::*;
use engine::typed::{Account, Body, Kind, Ref, TypedRow};
use engine::{acc, analytics::CostAddress};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::{
    days_after, goods_row, header_of, item_of, one, pick_reason, put_rows, rows_of, save_draft,
    service_row, working,
};
use crate::documents::customer_invoice::model::CustomerInvoice;
use crate::documents::customer_return::model::{
    CustomerReturn, CustomerReturnHeader, CustomerReturnTables,
};
use crate::documents::model::{LineFields, PricesFields, VatMode};
use crate::documents::purchase_receipt::model::{
    PurchaseReceipt, PurchaseReceiptHeader, PurchaseReceiptTables, ReceiptServiceRow,
};
use crate::documents::sales_invoice::model::{
    SalesInvoice, SalesInvoiceHeader, SalesInvoiceTables,
};
use crate::documents::supplier_return::model::{
    SupplierReturn, SupplierReturnHeader, SupplierReturnTables,
};

/// The order of the day's purchases (before the sales, so the goods bought that day can sell).
pub(super) const PURCHASES: u32 = 280;
/// The order of the day's sales.
pub(super) const SALES: u32 = 300;

/// The days on which a flow runs.
#[derive(Debug, Clone, Copy)]
enum Days {
    /// A wholesaler: working days, Friday more, Saturday a third, no Sundays and holidays.
    Trade,
    /// A bakery: every day, less on Sunday.
    Bakery,
    /// Working days of the production calendar.
    Office,
    /// The last three working days of the month (the monthly acts of an IT company).
    MonthEnd,
}

/// The volume profile of trade in a template: counts a month at the full scale.
struct Profile {
    template: &'static str,
    /// Sales a month, those «на підставі» an invoice included.
    sales: u32,
    /// Customer invoices a month.
    invoices: u32,
    customer_returns: u32,
    goods_receipts: u32,
    service_receipts: u32,
    /// A return to a supplier every this many months (0 if never).
    supplier_return_months: u32,
    /// Lines of a sale (goods, or services for a template without a warehouse).
    lines: (u32, u32),
    /// Packs of a goods line.
    packs: (u32, u32),
    /// A line takes this drawn share of its item's stock (per mille) instead of `packs`, and only
    /// the items in stock are offered. A bakery sells what it baked (the output is
    /// mod-production's), so its revenue follows the output.
    stock_share: Option<(u32, u32)>,
    /// The role of the warehouse the goods are sold from (`None` if there are only services).
    sale_wh: Option<&'static str>,
    /// The role of the warehouse the goods are bought into (`None` if no goods are bought).
    buy_wh: Option<&'static str>,
    sale_days: Days,
    /// The sales follow the season of trade.
    seasonal: bool,
    /// An item of a group no goods supplier serves is bought from any goods supplier.
    buy_unmatched: bool,
    /// Per mille of the goods sales with a service line (delivery).
    service_line: u32,
    /// The expense item of a bought service whose group is not a code of `expense_item`: a role
    /// of the template (`expense.<x>`) or a code.
    expense: &'static [&'static str],
    /// The acts go to the customers in turn (one a customer a month), not by weight.
    in_turn: bool,
    /// The sales of a year stay under this per mille of the minimum wage on 1 January: 650 ‰ of the
    /// income limit of single tax group 3, which is 1 167 minimum wages since 2022 (п. 291.4 ПКУ),
    /// that is 758 550 ‰. With the story's income and the receipts of the year before, it stays
    /// under the 80 % at which `fop.income_limit` warns (a full database at 740 ‰ of the limit
    /// reached 83 % in 2025; ≤ 90 %). The trade demo does not read the single tax norms: the cap is
    /// a figure of the story, in minimum wages.
    income_cap: Option<u32>,
}

const PROFILES: [Profile; 5] = [
    Profile {
        template: "demo_trade",
        sales: 130,
        invoices: 60,
        customer_returns: 3,
        goods_receipts: 22,
        service_receipts: 12,
        supplier_return_months: 2,
        lines: (1, 12),
        packs: (1, 12),
        stock_share: None,
        sale_wh: Some("wh.main"),
        buy_wh: Some("wh.main"),
        sale_days: Days::Trade,
        seasonal: true,
        buy_unmatched: true,
        service_line: 250,
        expense: &["delivery"],
        in_turn: false,
        income_cap: None,
    },
    // The wholesale of the same company at half the scale; the shops are mod-retail's.
    Profile {
        template: "demo_trade_retail",
        sales: 65,
        invoices: 30,
        customer_returns: 2,
        goods_receipts: 11,
        service_receipts: 6,
        supplier_return_months: 4,
        lines: (1, 12),
        packs: (1, 12),
        stock_share: None,
        sale_wh: Some("wh.main"),
        buy_wh: Some("wh.main"),
        sale_days: Days::Trade,
        seasonal: true,
        buy_unmatched: true,
        service_line: 250,
        expense: &["delivery"],
        in_turn: false,
        income_cap: None,
    },
    // Bread sold every day from the finished goods (the output is mod-production's), materials
    // bought into the raw materials warehouse; stale bread comes back.
    Profile {
        template: "demo_production",
        sales: 110,
        invoices: 20,
        customer_returns: 4,
        goods_receipts: 24,
        service_receipts: 6,
        supplier_return_months: 6,
        lines: (1, 6),
        packs: (2, 20),
        stock_share: Some((150, 450)),
        sale_wh: Some("wh.fg"),
        buy_wh: Some("wh.raw"),
        sale_days: Days::Bakery,
        seasonal: false,
        buy_unmatched: false,
        service_line: 0,
        expense: &["utilities"],
        in_turn: false,
        income_cap: None,
    },
    // A studio of a sole proprietor: acts of services, services bought.
    Profile {
        template: "demo_fop3",
        sales: 38,
        invoices: 0,
        customer_returns: 0,
        goods_receipts: 0,
        service_receipts: 9,
        supplier_return_months: 0,
        lines: (1, 2),
        packs: (1, 1),
        stock_share: None,
        sale_wh: None,
        buy_wh: None,
        sale_days: Days::Office,
        seasonal: false,
        buy_unmatched: false,
        service_line: 0,
        expense: &["rent"],
        in_turn: false,
        income_cap: Some(758_550),
    },
    // Monthly acts to every customer, services bought.
    Profile {
        template: "demo_it_diia",
        sales: 26,
        invoices: 0,
        customer_returns: 0,
        goods_receipts: 0,
        service_receipts: 55,
        supplier_return_months: 0,
        lines: (1, 2),
        packs: (1, 1),
        stock_share: None,
        sale_wh: None,
        buy_wh: None,
        sale_days: Days::MonthEnd,
        seasonal: false,
        buy_unmatched: false,
        service_line: 0,
        expense: &["expense.software", "utilities"],
        in_turn: true,
        income_cap: None,
    },
];

fn profile(template: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.template == template)
}

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    let purchases = DemoPart::day("", PURCHASES, "Обсяг: закупівлі дня", purchases);
    let sales = DemoPart::day("", SALES, "Обсяг: рахунки, продажі й повернення дня", sales);
    for part in [purchases, sales] {
        for template in PROFILES.iter().map(|p| p.template) {
            m.demo(DemoPart { template, ..part });
        }
    }
}

// ---- the session -------------------------------------------------------------------------

/// The price index in per mille (1 000 at the start of the calendar).
const PRICE: &str = "trade.vol.price";
/// Whether the first working day has stocked every group.
const STOCKED: &str = "trade.vol.stocked";
/// The next group to buy (round robin).
const GROUP: &str = "trade.vol.group";
/// The counter for the incoming numbers of receipts.
const SEQ: &str = "trade.vol.seq";
/// The stock of an item right after its last receipt (the consumption since then is its
/// demand).
const MARKS: &str = "trade.vol.marks";
/// The invoices waiting for their sale.
const PENDING: &str = "trade.vol.pending";
/// The last sales with goods (for the returns of customers).
const RECENT_SALES: &str = "trade.vol.sales";
/// The last goods receipts (for the returns to suppliers).
const RECENT_RECEIPTS: &str = "trade.vol.receipts";
/// The customer who gets the next act in turn.
const TURN: &str = "trade.vol.turn";
/// The customers that have been shipped to (a prepaying customer's first invoice is paid after
/// its shipment).
const SHIPPED: &str = "trade.vol.shipped";
/// How many recent documents are kept for the returns.
const RECENT: usize = 40;
/// At most this many lines in a receipt.
const RECEIPT_LINES: usize = 30;

fn load<T: DeserializeOwned + Default>(demo: &Demo<'_, '_>, key: &str) -> Result<T> {
    match demo.get(key) {
        None | Some(Value::Null) => Ok(T::default()),
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| {
            Error::internal(format!(
                "демо-шаблон {}: значення «{key}» не прочитано: {e}",
                demo.template
            ))
        }),
    }
}

/// The stock of an item after its last receipt.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Mark {
    qty: Decimal,
    date: NaiveDate,
}

/// An invoice waiting for its sale.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Pending {
    invoice: Id,
    cp: Id,
    contract: Id,
    ship: NaiveDate,
    /// The customer prepays: the receivable is the invoice's.
    prepaid: bool,
}

/// A recent document for a return.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Recent {
    doc: Id,
    date: NaiveDate,
}

fn remember(demo: &mut Demo<'_, '_>, key: &str, doc: Id, date: NaiveDate) -> Result<()> {
    let mut list: Vec<Recent> = load(demo, key)?;
    list.push(Recent { doc, date });
    if list.len() > RECENT {
        list.drain(..list.len() - RECENT);
    }
    demo.put(key, list)
}

fn next_counter(demo: &mut Demo<'_, '_>, key: &str) -> Result<u32> {
    let n: u32 = load(demo, key)?;
    demo.put(key, n + 1)?;
    Ok(n)
}

/// The price index of the day; revised on the first day of every quarter after the first.
fn price_index(demo: &mut Demo<'_, '_>) -> Result<Decimal> {
    let today = demo.today_of_run();
    let mut index: PriceIndex = load(demo, PRICE)?;
    let start = demo.plan().start.first_day();
    let quarter = today.day() == 1 && today.month() % 3 == 1 && today > start;
    if quarter && index.revised != Some(today) {
        let rise = demo.rng("trade.prices").range_u32(20, 40);
        let now = u64::from(index.per_mille()) * u64::from(1000 + rise) / 1000;
        index = PriceIndex {
            // saturate: the demo database: a per-mille index fits u32
            per_mille: Some(u32::try_from(now).unwrap_or(u32::MAX)),
            revised: Some(today),
        };
        demo.put(PRICE, &index)?;
    }
    Ok(Decimal::from(index.per_mille()) / Decimal::from(1000))
}

/// The price index and the day it was last revised (both parts of a day read it).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PriceIndex {
    per_mille: Option<u32>,
    revised: Option<NaiveDate>,
}

impl PriceIndex {
    fn per_mille(&self) -> u32 {
        // saturate: the demo base: no index yet is 1000 per mille (the prices as listed)
        self.per_mille.unwrap_or(1000)
    }
}

// ---- days and counts ---------------------------------------------------------------------

fn weight(days: Days, d: NaiveDate) -> u32 {
    match days {
        Days::Trade => {
            if d.weekday() == Weekday::Sun || (!calendar::is_weekend(d) && !working(d)) {
                0
            } else {
                calendar::weekday_per_mille(d)
            }
        }
        Days::Bakery => {
            if d.weekday() == Weekday::Sun {
                600
            } else {
                1000
            }
        }
        Days::Office => u32::from(working(d)) * 1000,
        Days::MonthEnd => {
            let last = Period::of(d).last_day();
            let later = d
                .iter_days()
                .skip(1)
                .take_while(|x| *x <= last)
                .filter(|x| working(*x))
                .count();
            u32::from(working(d) && later < 3) * 1000
        }
    }
}

/// How many of `per_month` (at the full scale) fall on the running day.
fn today_count(demo: &Demo<'_, '_>, per_month: u32, days: Days, seasonal: bool) -> u32 {
    if per_month == 0 {
        return 0;
    }
    let month = if seasonal {
        calendar::seasonal(per_month, demo.month)
    } else {
        per_month
    };
    calendar::spread(demo.scaled(month), demo.today_of_run(), |d| weight(days, d))
}

// ---- numbers -----------------------------------------------------------------------------

fn pack_of(item: &VolItem) -> Decimal {
    let p = item.pack.decimal();
    if p > Decimal::ZERO { p } else { Decimal::ONE }
}

/// A per mille factor of a stream (`lo..=hi`).
fn per_mille(rng: &mut DemoRng, lo: u32, hi: u32) -> Decimal {
    Decimal::from(rng.range_u32(lo, hi)) / Decimal::from(1000)
}

/// The price of a line: to the kopeck, half away from zero (`kernel::ROUNDING`; 12,345 → 12,35).
fn price_at(v: Decimal) -> Price {
    Price::new(v.round_dp_with_strategy(2, kernel::ROUNDING))
}

/// A line quantity, rounded to thousandths, half away from zero.
fn qty_at(v: Decimal) -> Qty {
    Qty::new(v.round_dp_with_strategy(3, kernel::ROUNDING))
}

/// The quantity of a document row in a response (blank → zero; not a number is an error).
fn qty_in(row: &Row) -> Result<Decimal> {
    let qty = row.read(LineFields::F.qty)?;
    // saturate: the demo database: a blank quantity is zero
    Ok(qty.map_or(Decimal::ZERO, Qty::decimal))
}

/// The НБУ rate of the day for a contract's currency (`Some(1)` for the hryvnia; `None` for a
/// currency without a rate, so there is no document for it today).
fn rate_of(demo: &Demo<'_, '_>, contract: Id) -> Result<Option<Decimal>> {
    let ctx: &WriteCtx<'_> = &*demo.ctx;
    let currency = engine::fx::contract_currency(ctx, &contract)?;
    if !engine::fx::is_foreign(&currency) {
        return Ok(Some(Decimal::ONE));
    }
    Ok(ctx
        .rate_opt(&currency, demo.today_of_run())?
        .map(|r| r.decimal())
        .filter(|r| *r > Decimal::ZERO))
}

// ---- purchases ---------------------------------------------------------------------------

/// A group of items and the suppliers that serve it.
struct Group {
    items: Vec<usize>,
    suppliers: Vec<usize>,
}

/// The item groups, ordered by their first item. A group without a supplier is bought from any
/// goods supplier if the profile says so, otherwise not at all.
fn groups(p: &Profile, items: &[VolItem], suppliers: &[VolSupplier]) -> Vec<Group> {
    let goods: Vec<usize> = suppliers
        .iter()
        .enumerate()
        .filter(|(_, s)| s.kind == SupplierKind::Goods && s.currency.is_none())
        .map(|(i, _)| i)
        .collect();
    let mut names: Vec<&str> = Vec::new();
    let mut members: Vec<Vec<usize>> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        match names.iter().position(|n| *n == item.group) {
            Some(g) => members[g].push(i),
            None => {
                names.push(&item.group);
                members.push(vec![i]);
            }
        }
    }
    names
        .into_iter()
        .zip(members)
        .filter_map(|(name, items)| {
            let own: Vec<usize> = goods
                .iter()
                .copied()
                .filter(|s| suppliers[*s].group == name)
                .collect();
            let suppliers = if own.is_empty() && p.buy_unmatched {
                goods.clone()
            } else {
                own
            };
            (!suppliers.is_empty()).then_some(Group { items, suppliers })
        })
        .collect()
}

/// What the purchases of a day work with.
struct Buying<'a> {
    p: &'a Profile,
    items: Vec<VolItem>,
    suppliers: Vec<VolSupplier>,
    groups: Vec<Group>,
    wh: Ref<Warehouse>,
    index: Decimal,
    today: NaiveDate,
    marks: BTreeMap<String, Mark>,
    /// The monthly consumption another module plans for a material (`vol.material_demand`).
    planned: BTreeMap<Id, Decimal>,
}

fn purchases(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(p) = profile(demo.template) else {
        return Ok(());
    };
    let index = price_index(demo)?;
    let suppliers: Vec<VolSupplier> = demo.vol()?;
    if suppliers.is_empty() {
        return Ok(());
    }
    let mut rng = demo.rng("trade.purchases");
    let today = demo.today_of_run();
    if let Some(wh) = p.buy_wh.and_then(|r| demo.find_ref(r).map(Ref::new)) {
        let items: Vec<VolItem> = demo.vol()?;
        let groups = groups(p, &items, &suppliers);
        if !groups.is_empty() {
            let mut b = Buying {
                p,
                items,
                suppliers: suppliers.clone(),
                groups,
                wh,
                index,
                today,
                marks: load(demo, MARKS)?,
                planned: demo
                    .vol::<MaterialDemand>()?
                    .into_iter()
                    .map(|d| (d.item, d.qty.decimal()))
                    .collect(),
            };
            goods_receipts(demo, &mut b, &mut rng)?;
            if p.supplier_return_months > 0
                && demo
                    .calendar_index()
                    .is_multiple_of(p.supplier_return_months)
                && calendar::spread(1, today, |d| {
                    u32::from((10..=20).contains(&d.day()) && working(d)) * 1000
                }) > 0
            {
                supplier_return(demo, &b, &mut rng)?;
            }
            demo.put(MARKS, &b.marks)?;
        }
    }
    service_receipts(demo, p, &suppliers, index)
}

fn goods_receipts(demo: &mut Demo<'_, '_>, b: &mut Buying<'_>, rng: &mut DemoRng) -> Result<()> {
    let stocked: bool = load(demo, STOCKED)?;
    if !stocked && working(b.today) {
        for g in 0..b.groups.len() {
            goods_receipt(demo, b, rng, g)?;
        }
        demo.put(STOCKED, true)?;
    }
    let n = calendar::spread(receipts_a_month(demo, b), b.today, |d| {
        weight(Days::Office, d)
    });
    for _ in 0..n {
        let start: usize = load(demo, GROUP)?;
        let len = b.groups.len();
        for k in 0..len {
            let g = (start + k) % len;
            if goods_receipt(demo, b, rng, g)? {
                demo.put(GROUP, (g + 1) % len)?;
                break;
            }
        }
    }
    Ok(())
}

/// The longest time between two turns of a group, months: a receipt covers that and half a
/// month more.
const MAX_TURN: u32 = 2;

/// The number of goods receipts in a month: the profile's at the scale of the mode, but every group
/// at least every [`MAX_TURN`] months. Otherwise, at a small scale (`smoke`: two receipts a month
/// for fourteen groups), a group's turn would come once in seven months and its first stock would
/// be bought for all seven at once.
fn receipts_a_month(demo: &Demo<'_, '_>, b: &Buying<'_>) -> u32 {
    // saturate: the demo database: the count of groups fits u32
    let groups = u32::try_from(b.groups.len()).unwrap_or(u32::MAX);
    demo.scaled(b.p.goods_receipts)
        .max(groups.div_ceil(MAX_TURN))
        .max(1)
}

/// An item's demand in a month: what the profile's sales take from it if it is sold from the
/// warehouse it is bought into, otherwise (or when that is more) what was consumed since its last
/// receipt; at least two packs.
fn demand(demo: &Demo<'_, '_>, b: &Buying<'_>, i: usize, on_hand: Decimal) -> Decimal {
    let item = &b.items[i];
    let pack = pack_of(item);
    let mut month = Decimal::ZERO;
    if b.p.sale_wh == b.p.buy_wh {
        let total: u32 = b.items.iter().map(|x| x.weight.max(1)).sum();
        let sales = if b.p.seasonal {
            calendar::seasonal(b.p.sales, demo.month)
        } else {
            b.p.sales
        };
        let n = Decimal::from(b.items.len());
        let lines = (Decimal::from(b.p.lines.0 + b.p.lines.1) / Decimal::TWO).min(n);
        let packs = Decimal::from(b.p.packs.0 + b.p.packs.1) / Decimal::TWO;
        month = Decimal::from(demo.scaled(sales))
            * lines
            * packs
            * pack
            * Decimal::from(item.weight.max(1))
            / Decimal::from(total.max(1));
    }
    if let Some(planned) = b.planned.get(&item.item) {
        month = month.max(*planned);
    }
    if let Some(mark) = b.marks.get(&item.item.to_string()) {
        let days = (b.today - mark.date).num_days();
        let used = mark.qty - on_hand;
        if days >= 7 && used > Decimal::ZERO {
            month = month.max(used * Decimal::from(30) / Decimal::from(days));
        }
    }
    month.max(pack * Decimal::TWO)
}

/// A receipt of the items of group `g` below their reorder point; `false` when none is.
fn goods_receipt(
    demo: &mut Demo<'_, '_>,
    b: &mut Buying<'_>,
    rng: &mut DemoRng,
    g: usize,
) -> Result<bool> {
    // The months until the group's next turn, and half a month more.
    let receipts = receipts_a_month(demo, b);
    let cover = Decimal::from(b.groups.len()) / Decimal::from(receipts) + Decimal::new(5, 1);
    let mut rows = Vec::new();
    let mut after = Vec::new();
    for &i in &b.groups[g].items {
        let item = &b.items[i];
        let pack = pack_of(item);
        let on_hand = demo.stock_on_hand(b.wh, Ref::new(item.item))?.decimal();
        let target = demand(demo, b, i, on_hand) * cover;
        if on_hand >= target * Decimal::new(8, 1) {
            continue;
        }
        let packs = ((target - on_hand) / pack).ceil();
        if packs <= Decimal::ZERO {
            continue;
        }
        let qty = packs * pack;
        let price = item.cost.decimal() * b.index * per_mille(rng, 985, 1015);
        rows.push(goods_row(item.item, qty_at(qty), price_at(price)));
        after.push((item.item, on_hand + qty));
        if rows.len() >= RECEIPT_LINES {
            break;
        }
    }
    if rows.is_empty() {
        return Ok(false);
    }
    let s = b.groups[g].suppliers[rng.index(b.groups[g].suppliers.len())];
    let supplier = b.suppliers[s].clone();
    let number = format!("ВН-{:05}", next_counter(demo, SEQ)? + 1);
    let f = PurchaseReceiptHeader::F;
    let header = Body::new()
        .set(f.counterparty, Ref::new(supplier.cp))
        .set(f.contract, Ref::new(supplier.contract))
        .set(f.warehouse, b.wh)
        .set(f.supplier_number, number.clone())
        .set(f.supplier_date, b.today)
        .set(PricesFields::F.vat_mode, VatMode::Excluded)
        .set(f.due_date, days_after(b.today, supplier.pay_days));
    let receipt = demo.post(
        PurchaseReceipt::CODE,
        b.today,
        header.into(),
        Body::new()
            .table(PurchaseReceiptTables::F.goods, rows)
            .into(),
    )?;
    let doc = leave_payable(demo, &supplier, &receipt, &number)?;
    remember(demo, RECENT_RECEIPTS, doc, b.today)?;
    for (item, qty) in after {
        b.marks
            .insert(item.to_string(), Mark { qty, date: b.today });
    }
    Ok(true)
}

/// What the organization owes for a receipt (`vol.payables`) and the supplier's tax invoice to
/// enter ([`engine::demo::IncomingInvoice`], when the receipt has VAT); the receipt's id.
fn leave_payable(
    demo: &mut Demo<'_, '_>,
    supplier: &VolSupplier,
    receipt: &Value,
    number: &str,
) -> Result<Id> {
    let doc = id_of(receipt)?;
    let date = demo.today_of_run();
    let totals = &receipt["totals"];
    demo.vol_push(&Payable {
        doc,
        cp: supplier.cp,
        contract: supplier.contract,
        amount: amount_of(totals, "total")?,
        due: days_after(date, supplier.pay_days),
    })?;
    if amount_of(totals, "vat")?.is_positive() {
        // A hand-over to the VAT part, not a body of a document.
        super::leave_numbered_incoming(demo, doc, number, date)?;
    }
    Ok(doc)
}

/// The expense item of a bought service and its account: the item with the group's code, otherwise
/// the first of the profile's that exists. An item without an account goes to 92.
fn expense_of(demo: &Demo<'_, '_>, p: &Profile, group: &str) -> Result<Option<(Id, Account)>> {
    let ctx: &WriteCtx<'_> = &*demo.ctx;
    let mut found = None;
    if !group.is_empty() {
        found = ctx.catalog_by_code(ExpenseItem::CODE, group)?.map(|i| i.id);
    }
    for what in p.expense {
        if found.is_some() {
            break;
        }
        found = if what.starts_with("expense.") {
            demo.find_ref(what)
        } else {
            ctx.catalog_by_code(ExpenseItem::CODE, what)?.map(|i| i.id)
        };
    }
    let Some(id) = found else {
        return Ok(None);
    };
    let account = match ctx.catalog_item_opt(&id)? {
        Some(item) => item.data.read(ExpenseItemData::F.account)?,
        None => None,
    }
    .unwrap_or_else(|| acc::ADMINISTRATIVE_EXPENSES.account());
    Ok(Some((id, account)))
}

fn service_receipts(
    demo: &mut Demo<'_, '_>,
    p: &Profile,
    suppliers: &[VolSupplier],
    index: Decimal,
) -> Result<()> {
    let n = today_count(demo, p.service_receipts, Days::Office, false);
    let providers: Vec<&VolSupplier> = suppliers
        .iter()
        .filter(|s| s.kind == SupplierKind::Services && s.currency.is_none())
        .collect();
    if n == 0 || providers.is_empty() {
        return Ok(());
    }
    let services: Vec<VolService> = demo.vol()?;
    if services.is_empty() {
        return Ok(());
    }
    let today = demo.today_of_run();
    let mut rng = demo.rng("trade.services");
    for _ in 0..n {
        let supplier = providers[rng.index(providers.len())].clone();
        let own: Vec<&VolService> = services
            .iter()
            .filter(|s| !supplier.group.is_empty() && s.group == supplier.group)
            .collect();
        // A supplier without its own group sells one of the services that are bought (`cost` set),
        // never one the company sells; otherwise the IT company would buy its own development at
        // its sale price, 23 млн грн a month.
        let bought: Vec<&VolService> = services.iter().filter(|s| s.cost.is_positive()).collect();
        let service = match (own.is_empty(), bought.is_empty()) {
            (false, _) => own[rng.index(own.len())],
            (true, false) => bought[rng.index(bought.len())],
            (true, true) => &services[rng.index(services.len())],
        };
        let Some((expense, account)) = expense_of(demo, p, &service.group)? else {
            continue;
        };
        let base = if service.cost.is_positive() {
            service.cost
        } else {
            service.price
        };
        let price = base.decimal() * index * per_mille(&mut rng, 950, 1050);
        if price <= Decimal::ZERO {
            continue;
        }
        let number = format!("АКТ-{:05}", next_counter(demo, SEQ)? + 1);
        let f = PurchaseReceiptHeader::F;
        let header = Body::new()
            .set(f.counterparty, Ref::new(supplier.cp))
            .set(f.contract, Ref::new(supplier.contract))
            .set(f.supplier_number, number.clone())
            .set(f.supplier_date, today)
            .set(PricesFields::F.vat_mode, VatMode::Excluded)
            .set(f.due_date, days_after(today, supplier.pay_days));
        let address = CostAddress::by_kind(account, [(ExpenseItem::CODE, expense)])?;
        let row = service_row(service.item, one(), price_at(price))
            .set(ReceiptServiceRow::F.expense, address);
        let receipt = demo.post(
            PurchaseReceipt::CODE,
            today,
            header.into(),
            Body::new()
                .table(PurchaseReceiptTables::F.services, [row])
                .into(),
        )?;
        leave_payable(demo, &supplier, &receipt, &number)?;
    }
    Ok(())
}

/// Returns to the supplier part of a line of a receipt of the last month that is still in stock.
fn supplier_return(demo: &mut Demo<'_, '_>, b: &Buying<'_>, rng: &mut DemoRng) -> Result<()> {
    let recent: Vec<Recent> = load(demo, RECENT_RECEIPTS)?;
    let candidates: Vec<&Recent> = recent
        .iter()
        .filter(|r| (3..=30).contains(&(b.today - r.date).num_days()))
        .collect();
    let Some(chosen) = candidates.get(rng.index(candidates.len())).map(|r| r.doc) else {
        return Ok(());
    };
    let mut ret = demo.based_on(SupplierReturn::CODE, chosen)?;
    let goods = SupplierReturnTables::F.goods;
    let rows = rows_of(&ret, goods);
    if rows.is_empty() {
        return Ok(());
    }
    let row = rows[rng.index(rows.len())].clone();
    let Some(item) = item_of(&row)?.and_then(|id| b.items.iter().find(|i| i.item == id)) else {
        return Ok(());
    };
    let pack = pack_of(item);
    let on_hand = demo.stock_on_hand(b.wh, Ref::new(item.item))?.decimal();
    let row_qty = qty_in(&row)?;
    let packs = ((row_qty / pack) * per_mille(rng, 50, 200))
        .floor()
        .max(Decimal::ONE);
    let qty = (packs * pack)
        .min(row_qty)
        .min((on_hand / pack).floor() * pack);
    if qty <= Decimal::ZERO {
        return Ok(());
    }
    ret["date"] = json!(b.today);
    let row = Body::from_row(row).set(LineFields::F.qty, qty_at(qty));
    put_rows(&mut ret, goods, [row]);
    let reason = pick_reason(rng, SUPPLIER_REASONS);
    let mut payables: Vec<Payable> = demo.vol_take()?;
    let open = payables.iter().position(|x| x.doc == chosen);
    let f = SupplierReturnHeader::F;
    let h = header_of(&mut ret)
        .set(f.reason, reason.into())
        .set(f.credit_as_advance, open.is_none());
    ret["header"] = h.into();
    let saved = demo.post_json(ret);
    let saved = match saved {
        Ok(s) => s,
        Err(e) => {
            demo.vol_set(&payables)?;
            return Err(e);
        }
    };
    if let Some(i) = open {
        let total = amount_of(&saved["totals"], "total")?;
        payables[i].amount = (payables[i].amount - total).max_of(Amount::ZERO);
        if !payables[i].amount.is_positive() {
            payables.remove(i);
        }
    }
    demo.vol_set(&payables)?;
    forget(demo, RECENT_RECEIPTS, chosen)
}

fn forget(demo: &mut Demo<'_, '_>, key: &str, doc: Id) -> Result<()> {
    let mut list: Vec<Recent> = load(demo, key)?;
    list.retain(|r| r.doc != doc);
    demo.put(key, list)
}

const SUPPLIER_REASONS: &[&str] = &[
    "Пошкоджена упаковка (акт про розбіжності)",
    "Невідповідність якості (акт приймання)",
    "Пересорт за актом про розбіжності",
];

const CUSTOMER_REASONS: &[&str] = &[
    "Пошкоджена упаковка (акт про розбіжності)",
    "Закінчується термін придатності",
    "Надлишок замовлення, повернення за згодою сторін",
];

// ---- sales -------------------------------------------------------------------------------

/// What the sales of a day work with.
struct Selling<'a> {
    p: &'a Profile,
    customers: Vec<VolCustomer>,
    items: Vec<VolItem>,
    item_weights: Vec<u32>,
    services: Vec<VolService>,
    service_weights: Vec<u32>,
    /// The goods warehouse (`None` if there are only services).
    wh: Option<Ref<Warehouse>>,
    index: Decimal,
    today: NaiveDate,
}

fn sales(demo: &mut Demo<'_, '_>) -> Result<()> {
    let Some(p) = profile(demo.template) else {
        return Ok(());
    };
    let customers: Vec<VolCustomer> = demo.vol()?;
    if customers.is_empty() {
        return Ok(());
    }
    let items: Vec<VolItem> = demo.vol()?;
    let services: Vec<VolService> = demo.vol()?;
    let wh = p
        .sale_wh
        .and_then(|r| demo.find_ref(r).map(Ref::new))
        .filter(|_| !items.is_empty());
    if wh.is_none() && services.is_empty() {
        return Ok(());
    }
    let mut item_weights: Vec<u32> = items.iter().map(|i| i.weight.max(1)).collect();
    if let (Some(_), Some(wh)) = (p.stock_share, wh) {
        // Only what is in stock this morning is offered (the materials of a bakery are not sold).
        for (w, item) in item_weights.iter_mut().zip(&items) {
            if demo.stock_on_hand(wh, Ref::new(item.item))?.decimal() < pack_of(item) {
                *w = 0;
            }
        }
        if item_weights.iter().all(|w| *w == 0) {
            return Ok(());
        }
    }
    let s = Selling {
        p,
        item_weights,
        service_weights: services.iter().map(|i| i.weight.max(1)).collect(),
        customers,
        items,
        services,
        wh,
        index: price_index(demo)?,
        today: demo.today_of_run(),
    };
    let mut rng = demo.rng("trade.sales");
    ship_invoices(demo, &s)?;
    for _ in 0..today_count(demo, p.invoices, p.sale_days, p.seasonal) {
        invoice(demo, &s, &mut rng)?;
    }
    let direct = p.sales.saturating_sub(p.invoices);
    for _ in 0..today_count(demo, direct, p.sale_days, p.seasonal) {
        direct_sale(demo, &s, &mut rng)?;
    }
    for _ in 0..today_count(demo, p.customer_returns, Days::Office, false) {
        customer_return(demo, &s, &mut rng)?;
    }
    Ok(())
}

/// A customer of a document: by weight (a prepaying one only for an invoice where the profile
/// has invoices; no nonresident for goods), or the next one in turn.
fn pick_customer(
    demo: &mut Demo<'_, '_>,
    s: &Selling<'_>,
    rng: &mut DemoRng,
    invoice: bool,
) -> Result<Option<usize>> {
    let fits = |c: &VolCustomer| {
        (invoice || s.p.invoices == 0 || c.pay_profile != PayProfile::Prepay)
            && (s.wh.is_none() || c.kind != CustomerKind::Nonresident)
    };
    if s.p.in_turn {
        let start: usize = load(demo, TURN)?;
        let n = s.customers.len();
        for k in 0..n {
            let i = (start + k) % n;
            if fits(&s.customers[i]) {
                demo.put(TURN, (i + 1) % n)?;
                return Ok(Some(i));
            }
        }
        return Ok(None);
    }
    let weights: Vec<u32> = s
        .customers
        .iter()
        .map(|c| if fits(c) { c.weight.max(1) } else { 0 })
        .collect();
    Ok(rng.weighted(&weights))
}

/// The lines of a document to `c` (a sale and an invoice have the same tables) and its amount in
/// hryvnias, or `None` (nothing in stock, or no rate for the currency).
fn lines(
    demo: &Demo<'_, '_>,
    s: &Selling<'_>,
    rng: &mut DemoRng,
    c: &VolCustomer,
) -> Result<Option<(Body, Decimal)>> {
    let Some(rate) = rate_of(demo, c.contract)? else {
        return Ok(None);
    };
    let discount = Decimal::from(1000u32.saturating_sub(c.discount)) / Decimal::from(1000);
    let price_of = |base: Amount, noise: Decimal| -> Decimal {
        (base.decimal() * s.index * discount * noise / rate)
            .round_dp_with_strategy(2, kernel::ROUNDING)
    };
    let (mut goods, mut services) = (Vec::new(), Vec::new());
    let mut total = Decimal::ZERO;
    let mut chosen = BTreeSet::new();
    if let Some(wh) = s.wh {
        let n =
            usize::try_from(rng.range_u32(s.p.lines.0, s.p.lines.1)).map_err(Error::internal)?;
        let n = n.min(s.items.len());
        let mut attempts = n * 3;
        while goods.len() < n && attempts > 0 {
            attempts -= 1;
            let Some(i) = rng.weighted(&s.item_weights) else {
                break;
            };
            if !chosen.insert(i) {
                continue;
            }
            let item = &s.items[i];
            let pack = pack_of(item);
            let available = (demo.stock_on_hand(wh, Ref::new(item.item))?.decimal() / pack).floor();
            if available < Decimal::ONE {
                continue;
            }
            let packs = match s.p.stock_share {
                Some((lo, hi)) => (available * per_mille(rng, lo, hi)).ceil(),
                None => Decimal::from(rng.range_u32(s.p.packs.0, s.p.packs.1)),
            }
            .min(available);
            let qty = packs * pack;
            let price = price_of(item.price, Decimal::ONE);
            if price <= Decimal::ZERO {
                continue;
            }
            total += qty * price * rate;
            goods.push(goods_row(item.item, qty_at(qty), price_at(price)));
        }
        if goods.is_empty() {
            return Ok(None);
        }
        if !s.services.is_empty() && rng.chance(s.p.service_line) {
            // saturate: the demo database: the weights are not empty here (services exist)
            let k = rng.weighted(&s.service_weights).unwrap_or(0);
            let price = price_of(s.services[k].price, Decimal::ONE);
            if price > Decimal::ZERO {
                total += price * rate;
                services.push(service_row(s.services[k].item, one(), price_at(price)));
            }
        }
    } else {
        let n = usize::try_from(rng.range_u32(s.p.lines.0, s.p.lines.1))
            .map_err(Error::internal)?
            .min(s.services.len());
        let mut attempts = n * 3;
        while services.len() < n && attempts > 0 {
            attempts -= 1;
            let Some(k) = rng.weighted(&s.service_weights) else {
                break;
            };
            if !chosen.insert(k) {
                continue;
            }
            let price = price_of(s.services[k].price, per_mille(rng, 900, 1100));
            if price <= Decimal::ZERO {
                continue;
            }
            total += price * rate;
            services.push(service_row(s.services[k].item, one(), price_at(price)));
        }
        if services.is_empty() {
            return Ok(None);
        }
    }
    let t = SalesInvoiceTables::F;
    let mut tables = Body::new();
    if !goods.is_empty() {
        tables = tables.table(t.goods, goods);
    }
    if !services.is_empty() {
        tables = tables.table(t.services, services);
    }
    Ok(Some((tables, total)))
}

/// The header of a sale or an invoice to `c` (both have the same fields).
fn header(s: &Selling<'_>, c: &VolCustomer, due: NaiveDate) -> Body {
    let mode = if c.kind == CustomerKind::Nonresident {
        VatMode::None
    } else {
        VatMode::Excluded
    };
    let f = SalesInvoiceHeader::F;
    Body::new()
        .set(f.counterparty, Ref::new(c.cp))
        .set(f.contract, Ref::new(c.contract))
        .set(PricesFields::F.vat_mode, mode)
        .set(f.due_date, due)
        .opt(f.warehouse, s.wh)
}

/// Keeps the year's income under the profile's cap (single tax group 3): returns `false` if adding
/// `uah` would cross it.
fn income_fits(demo: &mut Demo<'_, '_>, p: &Profile, uah: Decimal) -> Result<bool> {
    let Some(cap) = p.income_cap else {
        return Ok(true);
    };
    let year = demo.today_of_run().year();
    // saturate: 1 January exists in every year
    let jan1 = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(demo.today_of_run());
    let min_wage = {
        let ctx: &WriteCtx<'_> = &*demo.ctx;
        engine::norms::keys::MIN_WAGE.on(ctx, jan1)?.decimal()
    };
    let key = format!("trade.vol.income.{year}");
    let so_far: Decimal = load(demo, &key)?;
    if (so_far + uah) * Decimal::from(1000) > min_wage * Decimal::from(cap) {
        return Ok(false);
    }
    demo.put(&key, so_far + uah)?;
    Ok(true)
}

/// A sale without an invoice.
fn direct_sale(demo: &mut Demo<'_, '_>, s: &Selling<'_>, rng: &mut DemoRng) -> Result<()> {
    let Some(ci) = pick_customer(demo, s, rng, false)? else {
        return Ok(());
    };
    let c = s.customers[ci].clone();
    let Some((tables, uah)) = lines(demo, s, rng, &c)? else {
        return Ok(());
    };
    if !income_fits(demo, s.p, uah)? {
        return Ok(());
    }
    let due = days_after(s.today, c.pay_days);
    let sale = demo.post(
        SalesInvoice::CODE,
        s.today,
        header(s, &c, due).into(),
        tables.into(),
    )?;
    after_sale(demo, s, &sale, &c, Some((due, c.pay_profile)))
}

/// What the customer owes for a sale (`receivable` — its due date and profile; `None` for a
/// prepaid invoice, whose receivable is the invoice's) and the sale for a later return.
fn after_sale(
    demo: &mut Demo<'_, '_>,
    s: &Selling<'_>,
    sale: &Value,
    c: &VolCustomer,
    receivable: Option<(NaiveDate, PayProfile)>,
) -> Result<()> {
    let doc = id_of(sale)?;
    let mut shipped: BTreeSet<Id> = load(demo, SHIPPED)?;
    if shipped.insert(c.cp) {
        demo.put(SHIPPED, &shipped)?;
    }
    if let Some((due, profile)) = receivable {
        demo.vol_push(&Receivable {
            doc,
            cp: c.cp,
            contract: c.contract,
            amount: amount_of(&sale["totals"], "total")?,
            due,
            profile,
        })?;
    }
    if s.wh.is_some() {
        remember(demo, RECENT_SALES, doc, s.today)?;
    }
    Ok(())
}

/// A customer invoice (saved, not posted); its sale follows in 1–3 days, 3–6 for a customer who
/// prepays (who owes the invoice, due in two days).
fn invoice(demo: &mut Demo<'_, '_>, s: &Selling<'_>, rng: &mut DemoRng) -> Result<()> {
    let Some(ci) = pick_customer(demo, s, rng, true)? else {
        return Ok(());
    };
    let c = s.customers[ci].clone();
    let Some((tables, _)) = lines(demo, s, rng, &c)? else {
        return Ok(());
    };
    // a new customer's first order is shipped before it pays: an advance on a contract with no
    // shipment yet would leave its tax invoice without the goods to describe (the first event is
    // the payment, п. 187.1 ПКУ; the generator takes the goods of the contract's nearest shipment)
    let shipped: BTreeSet<Id> = load(demo, SHIPPED)?;
    let prepaid = c.pay_profile == PayProfile::Prepay && shipped.contains(&c.cp);
    let due = days_after(s.today, if prepaid { 2 } else { 5 });
    let saved = save_draft(
        demo,
        CustomerInvoice::CODE,
        s.today,
        header(s, &c, due),
        tables,
    )?;
    let invoice = id_of(&saved)?;
    let wait = if prepaid {
        rng.range_u32(3, 6)
    } else {
        rng.range_u32(1, 3)
    };
    if prepaid {
        let amount = amount_of(&saved["totals"], "total")?;
        if amount.is_positive() {
            demo.vol_push(&Receivable {
                doc: invoice,
                cp: c.cp,
                contract: c.contract,
                amount,
                due,
                profile: PayProfile::Prepay,
            })?;
        }
    }
    demo.push(
        PENDING,
        Pending {
            invoice,
            cp: c.cp,
            contract: c.contract,
            ship: days_after(s.today, wait),
            prepaid,
        },
    )
}

/// Makes the sales «на підставі» the invoices due today. A line takes what is in stock (an invoice
/// with nothing in stock is not shipped).
fn ship_invoices(demo: &mut Demo<'_, '_>, s: &Selling<'_>) -> Result<()> {
    let pending: Vec<Pending> = load(demo, PENDING)?;
    if pending.is_empty() {
        return Ok(());
    }
    let (due, rest): (Vec<Pending>, Vec<Pending>) =
        pending.into_iter().partition(|p| p.ship <= s.today);
    demo.put(PENDING, &rest)?;
    for p in due {
        let Some(c) = s
            .customers
            .iter()
            .find(|c| c.cp == p.cp && c.contract == p.contract)
        else {
            continue;
        };
        let c = c.clone();
        let mut sale = demo.based_on(SalesInvoice::CODE, p.invoice)?;
        sale["date"] = json!(s.today);
        if let Some(wh) = s.wh {
            let goods = SalesInvoiceTables::F.goods;
            let mut kept = Vec::new();
            for row in rows_of(&sale, goods) {
                let id = item_of(&row)?;
                let Some(item) = id.and_then(|id| s.items.iter().find(|i| i.item == id)) else {
                    continue;
                };
                let pack = pack_of(item);
                let available =
                    (demo.stock_on_hand(wh, Ref::new(item.item))?.decimal() / pack).floor() * pack;
                let qty = qty_in(&row)?.min(available);
                if qty <= Decimal::ZERO {
                    continue;
                }
                kept.push(Body::from_row(row).set(LineFields::F.qty, qty_at(qty)));
            }
            if kept.is_empty() {
                continue;
            }
            put_rows(&mut sale, goods, kept);
        }
        let due = days_after(s.today, c.pay_days);
        let h = header_of(&mut sale).set(SalesInvoiceHeader::F.due_date, due);
        sale["header"] = h.into();
        let posted = demo.post_json(sale)?;
        let receivable = (!p.prepaid).then_some((due, c.pay_profile));
        after_sale(demo, s, &posted, &c, receivable)?;
    }
    Ok(())
}

/// Returns part of a line of a sale of the last 2–20 days.
fn customer_return(demo: &mut Demo<'_, '_>, s: &Selling<'_>, rng: &mut DemoRng) -> Result<()> {
    if s.wh.is_none() {
        return Ok(());
    }
    let recent: Vec<Recent> = load(demo, RECENT_SALES)?;
    let candidates: Vec<Id> = recent
        .iter()
        .filter(|r| (2..=20).contains(&(s.today - r.date).num_days()))
        .map(|r| r.doc)
        .collect();
    let Some(chosen) = candidates.get(rng.index(candidates.len())).copied() else {
        return Ok(());
    };
    let mut ret = demo.based_on(CustomerReturn::CODE, chosen)?;
    let goods = CustomerReturnTables::F.goods;
    let rows = rows_of(&ret, goods);
    if rows.is_empty() {
        return forget(demo, RECENT_SALES, chosen);
    }
    let row = rows[rng.index(rows.len())].clone();
    let Some(item) = item_of(&row)?.and_then(|id| s.items.iter().find(|i| i.item == id)) else {
        return forget(demo, RECENT_SALES, chosen);
    };
    let pack = pack_of(item);
    let row_qty = qty_in(&row)?;
    let packs = ((row_qty / pack) * per_mille(rng, 100, 300))
        .floor()
        .max(Decimal::ONE);
    let qty = (packs * pack).min(row_qty);
    if qty <= Decimal::ZERO {
        return forget(demo, RECENT_SALES, chosen);
    }
    ret["date"] = json!(s.today);
    let row = Body::from_row(row).set(LineFields::F.qty, qty_at(qty));
    put_rows(&mut ret, goods, [row]);
    let reason = pick_reason(rng, CUSTOMER_REASONS);
    let mut receivables: Vec<Receivable> = demo.vol_take()?;
    let open = receivables.iter().position(|x| x.doc == chosen);
    let f = CustomerReturnHeader::F;
    let h = header_of(&mut ret)
        .set(f.reason, reason.into())
        .set(f.credit_as_advance, open.is_none());
    ret["header"] = h.into();
    let saved = match demo.post_json(ret) {
        Ok(v) => v,
        Err(e) => {
            demo.vol_set(&receivables)?;
            return Err(e);
        }
    };
    if let Some(i) = open {
        let total = amount_of(&saved["totals"], "total")?;
        receivables[i].amount = (receivables[i].amount - total).max_of(Amount::ZERO);
        if !receivables[i].amount.is_positive() {
            receivables.remove(i);
        }
    }
    demo.vol_set(&receivables)?;
    forget(demo, RECENT_SALES, chosen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn every_template_has_a_profile() {
        for t in [
            "demo_trade",
            "demo_trade_retail",
            "demo_production",
            "demo_fop3",
            "demo_it_diia",
        ] {
            let p = profile(t).unwrap();
            assert!(p.sales >= p.invoices, "{t}");
            assert!(p.lines.0 >= 1 && p.lines.0 <= p.lines.1, "{t}");
            assert_eq!(p.sale_wh.is_some(), p.buy_wh.is_some(), "{t}");
        }
        assert!(profile("demo_x").is_none());
    }

    #[test]
    fn the_days_of_the_flows() {
        // Sunday, Saturday, Friday
        assert_eq!(weight(Days::Trade, d("2025-03-09")), 0);
        assert_eq!(weight(Days::Trade, d("2025-03-08")), 300);
        assert_eq!(weight(Days::Trade, d("2025-03-07")), 1100);
        assert_eq!(weight(Days::Bakery, d("2025-03-09")), 600);
        assert_eq!(weight(Days::Office, d("2025-03-08")), 0);
        // The last three working days of March 2025: 27, 28, 31.
        let acts: Vec<u32> = d("2025-03-01")
            .iter_days()
            .take(31)
            .filter(|x| weight(Days::MonthEnd, *x) > 0)
            .map(|x| x.day())
            .collect();
        assert_eq!(acts, [27, 28, 31]);
    }

    #[test]
    fn groups_follow_the_suppliers() {
        let id = Id::from_u128;
        let item = |n: u128, group: &str| VolItem {
            item: id(n),
            group: group.into(),
            price: Amount::from_int(10),
            cost: Amount::from_int(8),
            pack: Qty::from_int(1),
            weight: 1,
        };
        let supplier = |n: u128, kind, group: &str| VolSupplier {
            cp: id(n),
            contract: id(n + 100),
            kind,
            group: group.into(),
            pay_days: 10,
            currency: None,
        };
        let items = [item(1, "a"), item(2, "b"), item(3, "a"), item(4, "c")];
        let suppliers = [
            supplier(10, SupplierKind::Goods, "a"),
            supplier(11, SupplierKind::Services, ""),
            supplier(12, SupplierKind::Goods, "b"),
        ];
        let trade = profile("demo_trade").unwrap();
        let g = groups(trade, &items, &suppliers);
        assert_eq!(g.len(), 3);
        assert_eq!(
            (g[0].items.clone(), g[0].suppliers.clone()),
            (vec![0, 2], vec![0])
        );
        assert_eq!(g[1].suppliers, [2]);
        // «c» has no supplier: any goods supplier for a trader, none for the bakery
        assert_eq!(g[2].suppliers, [0, 2]);
        let bakery = profile("demo_production").unwrap();
        assert_eq!(groups(bakery, &items, &suppliers).len(), 2);
    }

    #[test]
    fn numbers_as_the_documents_take_them() {
        assert_eq!(
            price_at(Decimal::new(123_456, 3)),
            Price::from_scaled(1_234_600)
        );
        assert_eq!(
            price_at(Decimal::new(12_345, 3)),
            Price::from_scaled(123_500)
        );
        assert_eq!(price_at(Decimal::from(40)), Price::from_int(40));
        assert_eq!(qty_at(Decimal::new(25_000, 3)), Qty::from_int(25));
        let row = |v: Value| -> Row {
            let mut r = Row::new();
            r.insert(LineFields::F.qty.name().to_string(), v);
            r
        };
        assert_eq!(qty_in(&row(json!("12.5"))).unwrap(), Decimal::new(125, 1));
        assert_eq!(qty_in(&row(json!(3))).unwrap(), Decimal::from(3));
        assert_eq!(qty_in(&row(json!(null))).unwrap(), Decimal::ZERO);
        assert!(qty_in(&row(json!("x"))).is_err());
    }
}
