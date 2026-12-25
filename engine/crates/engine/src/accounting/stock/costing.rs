//! The costing protocol of the stock service: how a document requests the cost of what it issues,
//! and how it previews that cost before posting.
//!
//! Only documents know *what* leaves a warehouse. The cost of an issue follows the method of the
//! accounting policy (FIFO or the weighted average, НП(С)БО 9 п. 16) over every earlier movement of
//! the key, so a document never computes it itself. It posts a [`CostingRequest`]
//! (`CostingRequest::new(crate::typed::Ref::new(warehouse), crate::typed::Ref::new(item), qty,
//! dr_account)`: Dt `dr_account` Ct the stock account at cost). The [`COSTING`] calculator values
//! the requests and writes the issue of `stock` and the entry, and does so again whenever an
//! earlier movement changes. The attributes below request a special issue. One module (today
//! `mod-inventory`) provides the calculator and its preview through the [`CostingProvider`] port,
//! so no module depends on it.

use kernel::{Amount, Id, Moment, Qty};
use serde_json::{Value, json};

use super::accounts::DEFAULT_STOCK;
use super::key::StockKey;
use super::register::STOCK;
use crate::document::Document;
use crate::error::Result;
use crate::fields::Fields;
use crate::platform::document::Loc;
use crate::platform::typed::AnyDocRef;
use crate::posting::PostingReads;

pub use crate::platform::document::{CostingRequest, StoredCostingRequest};

/// Source code of the movements and entries the costing calculator writes (the issues of
/// `stock` at cost and their entries); calculators that read the cost written off name it in
/// `Calculator::after`.
// core-code: the contract code of the core in the namespace of the costing provider
// (mod-inventory), under which the provider writes at cost. It is stored in `movements.source` and
// in the entries of every database, so renaming it into a namespace of the core is a change of the
// format (an epoch window, by decision)
pub const COSTING: &str = "inventory.costing";

/// The month closing milestone that the provider's step completes when the cost of the month is
/// final (`ClosingStep::completes`): a step of another module that needs it runs `after` it without
/// naming the provider's step.
pub const COSTING_CLOSED: &str = "stock.costing";

/// Attribute of a request whose written-off cost is a shortage or a spoilage loss before the
/// culprits are found: the calculator `inventory.off_balance` books Dt 072 «Невідшкодовані нестачі
/// і втрати від псування цінностей» for that cost (НП(С)БО 9 п. 27; Інструкція № 291, субрах. 947 і
/// 072). Any document can flag its request (a write-off of goods, an unjustified consumption of
/// fuel on 947), and one calculator records them all.
pub const OFF_BALANCE: &str = "offBalance";

/// Flags the attributes of a costing request with [`OFF_BALANCE`], keeping the attributes already
/// there.
pub fn with_off_balance(attrs: Option<Value>) -> Value {
    let mut obj = match attrs {
        Some(Value::Object(o)) => o,
        _ => serde_json::Map::new(),
    };
    obj.insert(
        OFF_BALANCE.to_string(),
        json!(crate::acc::UNCOMPENSATED_SHORTAGES.code()),
    );
    Value::Object(obj)
}

/// Attribute of a transfer request: the warehouse that receives the issued layers at their cost,
/// keeping the moment they arrived at the enterprise (НП(С)БО 9 п. 20).
pub const TRANSFER_TO: &str = "transferTo";
/// Attribute of a request that issues one batch first (a return to the supplier of a receipt):
/// the batch (the receipt document).
pub const BATCH: &str = "batch";
/// Attribute of a request that revalues the stock to its net realisable value (П(С)БО 9
/// п. 24–28): `{"nrv": "<price per unit>", "batch"?: "<id>", "gainAccount": "719",
/// "gainSub"?: "<id>", "gainContent"?: "…"}`; `dr_account` / `dr_sub` receive the write-down.
pub const REVALUE: &str = "revalue";
/// Attribute of a request that *receives* goods returned by a customer, at the cost of the document
/// that issued them (the sale): `{"returnOf": "<sale id>", "crSub"?: [..]}` (П(С)БО 9 п. 16;
/// Інструкція № 291: Дт 281 Кт 902).
pub const RETURN_OF: &str = crate::platform::document::COSTING_RETURN_OF;
/// Attribute of a customer-return request: the credit subconto of the entry.
pub const CR_SUB: &str = "crSub";
/// Attribute of an issue request whose debit is a currency account:
/// `{"currency": "USD", "amount": "100"}`, the currency amount of the entry's debit (a return to
/// the supplier under a currency contract reduces the debt on 632 in currency at the cost of the
/// goods).
pub const DR_CURRENCY: &str = "drCurrency";
/// Attribute of a transfer receipt the provider writes: the moment the goods arrived at the
/// enterprise (`{"date", "seq"}`), kept from the layer they left (НП(С)БО 9 п. 20).
pub const ARRIVED: &str = "arrived";
/// Attribute of a transfer receipt the provider writes: the write-down to net realisable value
/// the goods carry (П(С)БО 9 п. 28), handed over with them.
pub const WRITEDOWN: &str = "writedown";

/// The write-down that a `stock` movement carries ([`WRITEDOWN`]) as its typed attribute: an amount
/// as text (`"12.50"`), as the provider writes it. A value that is not an amount does not parse
/// (error 1008); it is never treated as a movement without a write-down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct Writedown(pub Amount);

impl crate::platform::ledger::attrs::Attr for Writedown {
    const KEY: &'static str = WRITEDOWN;
}

/// The moment of arrival at the enterprise that a transfer receipt carries ([`ARRIVED`],
/// `{"date", "seq"}`) as its typed attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Arrived(pub kernel::Moment);

impl crate::platform::ledger::attrs::Attr for Arrived {
    const KEY: &'static str = ARRIVED;
}
/// Attribute of a `stock` movement that corrects the cost of a batch received by another
/// document (the actual cost of production): that document.
pub const ADJUSTS_RECORDER: &str = "adjustsRecorder";
/// Attribute of a movement that the provider writes when a receipt covers units that an issue took
/// beyond the stock: the correction of the cost of that issue on the key it issued from, without
/// quantity, dated at the receipt. Its value is the receipt document. The correction belongs to the
/// issue's request (its recorder and line), so it is the request's own result, not an event of the
/// key.
pub const COVER_OF: &str = "coverOf";
/// The same correction on the key that received the issued goods (a transfer, a receipt valued by
/// the issue): it changes the cost of what is there (an event of that key). Its value is the
/// receipt document.
pub const COVER_TO: &str = "coverTo";
/// Attribute of a [`COVER_OF`] movement of a receipt that covered the issue's own shortage: the
/// units covered and their provisional cost, `{"qty", "provisional"}`. The п. 198.5 ПКУ liabilities
/// on them fall away entirely if the receipt brings no tax credit.
pub const COVER_COST: &str = "coverCost";
/// Attribute of a correction ([`COVER_OF`], [`COVER_TO`]) that the books record as a red reversal
/// of the cost (`true`): a register card shows it as a negative issue (or receipt), as the
/// turnovers of the stock account do, not as a receipt (or issue).
pub const STORNO: &str = "storno";
/// The value of [`COVER_COST`]: the units of the issue's own shortage that a receipt covered, and
/// their provisional cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverCost {
    pub qty: Qty,
    pub provisional: Amount,
}

/// Attribute of a [`COVER_TO`] movement: which provisional units the correction is about (the issue
/// whose shortage the receipt covered, and their positions; the provider defines the format). The
/// receiving key passes it on to the issues that have taken these units since.
pub const COVER_UNITS: &str = "coverUnits";
/// Attribute that the provider writes on a transfer receipt (or on the product of a receipt valued
/// by its issue): the units in it whose cost is still provisional, because an issue took them
/// beyond the stock of its key (the provider defines the format).
pub const PROVISIONAL: &str = "provisional";

impl CostingRequest {
    /// A request to write off `qty` of `item` from `warehouse` of `stock` at cost: Dt `dr_account`
    /// Ct 281 (for another stock account, see [`CostingRequest::cr_account`]).
    pub fn new(
        warehouse: crate::typed::Ref<crate::kinds::Warehouse>,
        item: crate::typed::Ref<crate::kinds::Item>,
        qty: Qty,
        dr_account: &str,
    ) -> Self {
        CostingRequest::of_register(
            STOCK,
            Loc::one(warehouse.id()),
            item.id(),
            qty,
            dr_account,
            DEFAULT_STOCK,
        )
    }

    /// [`CostingRequest::new`], which remains available, with typed arguments: the warehouse and
    /// the item as references, and the debit account as a constant of the chart (`acc::X`) or an
    /// [`Account`](crate::typed::Account) of a field, as in
    /// `CostingRequest::of_stock(wh, item, qty, acc::PRODUCTION)`.
    pub fn of_stock(
        warehouse: crate::typed::Ref<crate::accounting::catalogs::Warehouse>,
        item: crate::typed::Ref<crate::accounting::catalogs::Item>,
        qty: Qty,
        dr_account: impl Into<crate::typed::Account>,
    ) -> Self {
        CostingRequest::new(warehouse, item, qty, dr_account.into().code())
    }

    /// A transfer to the warehouse `to` ([`TRANSFER_TO`]).
    pub fn transfer_to(self, to: Id) -> Self {
        self.attr_value(TRANSFER_TO, json!(to))
    }

    /// [`CostingRequest::transfer_to`] by a reference.
    pub fn transfer_to_warehouse(
        self,
        to: crate::typed::Ref<crate::accounting::catalogs::Warehouse>,
    ) -> Self {
        self.transfer_to(to.id())
    }

    /// Adds an untyped attribute to the request's attributes (an object), used for the attributes
    /// of the stock service ([`TRANSFER_TO`], [`BATCH`] …); a flag that VAT reads is typed
    /// ([`CostingRequest::with`]).
    pub fn attr_value(mut self, key: &str, value: Value) -> Self {
        match self.attrs.as_mut().and_then(Value::as_object_mut) {
            Some(map) => {
                map.insert(key.to_string(), value);
            }
            None => {
                let mut map = serde_json::Map::new();
                map.insert(key.to_string(), value);
                self.attrs = Some(Value::Object(map));
            }
        }
        self
    }
}

/// The provider of the costing protocol (`app.provide::<dyn CostingProvider>(…)`, one module of the
/// application): the current cost estimate that a document shows before posting. Modules whose
/// documents preview the cost of their issues declare `requires_port` in their manifest.
#[engine_macros::scoped]
pub trait CostingProvider: Send + Sync {
    /// The estimated cost of the organization's issues `(key, qty)`, made one after another at `at`
    /// by the method of the accounting policy, ignoring the document `exclude` (the one being
    /// edited). A line with a non-positive quantity costs nothing. Returns one amount per line.
    fn preview_issues(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        at: Moment,
        lines: &[(StockKey, Qty)],
        exclude: Option<&AnyDocRef>,
    ) -> Result<Vec<Amount>>;

    /// The batch of the newest layer of a key just before `at`, ignoring the document `exclude`.
    /// The provider puts here an amount without quantity that names no batch (the transport costs
    /// of a delivery typed by hand: «без партії — найновіша партія»), so that the register movement
    /// names the same batch (the rule `engine.batch_nonnegative`). `None` if no layer has a batch
    /// (no goods, or the average method).
    fn newest_batch(
        &self,
        _ctx: &dyn PostingReads,
        _org: &Id,
        _key: &StockKey,
        _at: Moment,
        _exclude: Option<&AnyDocRef>,
    ) -> Result<Option<String>> {
        Ok(None)
    }

    /// The open shortages of a key just before `at`, ignoring the document `exclude`: the issues
    /// that took units beyond the stock and are waiting for a receipt to cover them at its price. A
    /// document that receives goods there warns about them. There are none by default (a provider
    /// without negative stock).
    fn open_shortages(
        &self,
        _ctx: &dyn PostingReads,
        _org: &Id,
        _key: &StockKey,
        _at: Moment,
        _exclude: Option<&AnyDocRef>,
    ) -> Result<Vec<OpenShortage>> {
        Ok(Vec::new())
    }
}

/// An issue that took units beyond the stock of a key, not covered yet
/// ([`CostingProvider::open_shortages`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenShortage {
    /// The document of the issue.
    pub document: Id,
    /// Its moment.
    pub moment: Moment,
    /// The units not covered yet.
    pub qty: Qty,
}

/// The open shortages of `key` a document receiving goods there would cover
/// ([`OpenShortage`]), at [`stock_moment`] of the document; none when no module provides the
/// port.
pub fn open_shortages(
    ctx: &dyn PostingReads,
    doc: &Document,
    key: &StockKey,
) -> Result<Vec<OpenShortage>> {
    let Some(provider) = ctx.app().service_if_any::<dyn CostingProvider>() else {
        return Ok(Vec::new());
    };
    let exclude = (doc.seq > 0).then_some(AnyDocRef(doc.id));
    provider.open_shortages(ctx, &doc.org, key, stock_moment(doc), exclude.as_ref())
}

/// The attributes of a movement that concern provisional units and their corrections:
/// [`PROVISIONAL`], [`COVER_UNITS`], [`COVER_COST`], [`STORNO`]; `None` if it has none of them.
pub fn chain_attrs(attrs: Option<&Value>) -> Option<Value> {
    let attrs = attrs?.as_object()?;
    let mut out = serde_json::Map::new();
    for key in [PROVISIONAL, COVER_UNITS, COVER_COST, STORNO] {
        if let Some(v) = attrs.get(key) {
            out.insert(key.to_string(), v.clone());
        }
    }
    (!out.is_empty()).then_some(Value::Object(out))
}

/// The warning under a goods row of a document that brings goods to a warehouse where the item is
/// below zero (allowed on a retail warehouse). The goods sold or written off beyond the stock take
/// the price of these goods: their cost changes on the date of this document, in their own
/// documents, and the liabilities of the minimum base may grow on that date (п. 188.1 ПКУ).
pub const NEGATIVE_COVER_WARNING: &str = "надходження покриває від'ємний залишок: собівартість товару, проданого чи списаного понад залишок, буде доведено до ціни цього надходження датою документа — проводкою «Коригування собівартості…» в тих документах; якщо ціна придбання вища за ціну продажу, податкові зобов'язання мінімальної бази (п. 188.1 ПКУ) і подія ПН типу 15 — тією ж датою";

/// The warnings of a document that brings `item` to `warehouse` of `stock`
/// ([`NEGATIVE_COVER_WARNING`]) when the item is below zero there just before the document; and
/// when what it covers was issued in an earlier year — that the difference is of the current year
/// (a receipt of the new year is a new operation), unless the goods were in fact received
/// before the balance sheet date (п. 16 НП(С)БО 6: the date of the receipt is then wrong).
pub fn negative_cover_warnings(
    ctx: &dyn PostingReads,
    doc: &Document,
    warehouse: crate::typed::Ref<crate::kinds::Warehouse>,
    item: crate::typed::Ref<crate::kinds::Item>,
) -> Result<Vec<String>> {
    let warehouse = warehouse.id();
    let item = item.id();
    use chrono::Datelike;
    let balance = ctx
        .balance_total(
            STOCK,
            &doc.org,
            kernel::MomentBound::Before(stock_moment(doc)),
            &crate::DimFilter::new()
                .eq("warehouse", warehouse)
                .eq("item", item),
        )?
        .qty(
            crate::accounting::stock::register::StockRecord::F
                .qty
                .name(),
        )?;
    if !balance.is_negative() {
        return Ok(Vec::new());
    }
    let mut out = vec![NEGATIVE_COVER_WARNING.to_string()];
    let years: std::collections::BTreeSet<i32> = open_shortages(
        ctx,
        doc,
        &StockKey::new(
            crate::typed::Ref::new(warehouse),
            crate::typed::Ref::new(item),
        ),
    )?
    .iter()
    .map(|s| s.moment.date.year())
    .filter(|y| *y < doc.date.year())
    .collect();
    for y in years {
        out.push(format!(
            "серед покритого — товар, списаний понад залишок у {y} році: надходження цього року — нова операція, тож різниця його собівартості належить поточному року — на ті самі витрати датою цього документа (для продажу — Дт 902, здешевлення — сторно; НП(С)БО 6 п. 6–8); якщо товар фактично отримано ще в {y} році, вкажіть у документі фактичну дату надходження — тоді різниця належить {y} року (НП(С)БО 6 п. 16)"
        ));
    }
    Ok(out)
}

/// [`negative_cover_warnings`] under every row of `table` of a document that brings its goods to
/// `warehouse` (`item` is the name of the item column of the row type, `table_label` the name of
/// the table in the messages): `engine.negative_stock_covered`.
pub fn negative_cover_row_warnings(
    ctx: &dyn PostingReads,
    doc: &Document,
    (table, item_column): (&str, &str),
    table_label: &str,
    warehouse: Id,
) -> Result<Vec<crate::notice::Notice>> {
    let mut out = Vec::new();
    for (i, row) in doc.rows(table).iter().enumerate() {
        let Some(item) = row.get_id(item_column)? else {
            continue;
        };
        // One warning per row: a field keeps one message.
        let messages = negative_cover_warnings(
            ctx,
            doc,
            crate::typed::Ref::new(warehouse),
            crate::typed::Ref::new(item),
        )?;
        if !messages.is_empty() {
            out.push(
                crate::notice::Notice::new(
                    crate::notice::EngineRecordNotice::NegativeStockCovered,
                    format!("{table_label}, рядок {}: {}", i + 1, messages.join("; ")),
                )
                .at(format!("{table}[{i}].{item_column}")),
            );
        }
    }
    Ok(out)
}

/// The moment at which a document "looks at" stock: its own moment once saved; for a new document,
/// the end of its day (it will be numbered after every existing document of that day).
pub fn stock_moment(doc: &Document) -> Moment {
    if doc.seq > 0 {
        doc.moment()
    } else {
        Moment::end_of(doc.date)
    }
}

/// A value estimated by the fill of a document at its moment, not a figure from the books: the cost
/// of issuing a row of a draft ([`estimate_issues`]). A posted document shows the cost of its
/// entries instead (`platform::document::cost_columns::PostedCost`, a separate type), so an
/// estimate is written only into the cost column of the body that the fill stores
/// ([`Estimated::estimate`]) and is never taken for a cost in the books.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Estimated<T>(T);

impl<T: Copy> Estimated<T> {
    /// The estimated value, to write into the cost column of the fill.
    pub fn estimate(self) -> T {
        self.0
    }
}

impl std::ops::Add for Estimated<Amount> {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Estimated(self.0 + rhs.0)
    }
}

impl std::ops::AddAssign for Estimated<Amount> {
    fn add_assign(&mut self, rhs: Self) {
        self.0 += rhs.0;
    }
}

impl std::iter::Sum for Estimated<Amount> {
    fn sum<I: Iterator<Item = Self>>(iter: I) -> Self {
        Estimated(iter.map(|e| e.0).sum())
    }
}

/// The estimated cost of issuing the rows of `table` of a document (columns `item`, `qty`) from
/// `warehouse` one after another at [`stock_moment`], by the [`CostingProvider`] provider. There is
/// one value per row: `None` for a row without a warehouse or an item (and for every row when no
/// module provides the port). Each value is an [`Estimated`] amount: the fill of a draft writes it
/// into the cost column of the type, while a posted document is read with its entries.
pub fn estimate_issues(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    table: &str,
    warehouse: Option<Id>,
) -> Result<Vec<Option<Estimated<Amount>>>> {
    let lines: Vec<Option<(StockKey, Qty)>> = doc
        .rows(table)
        .iter()
        .map(|row| {
            // saturate(input): a damaged item of the form being typed is none: the row is not estimated
            // (the save refuses it)
            let item = row.get_id("item").ok().flatten();
            // saturate(input): a damaged quantity in the form being typed is zero, so the row is
            // not estimated (the save rejects it; `get_qty` itself reads a blank one as zero)
            let qty = row.get_qty("qty").unwrap_or(Qty::ZERO);
            match (warehouse, item) {
                (Some(w), Some(i)) => Some((
                    StockKey::new(crate::typed::Ref::new(w), crate::typed::Ref::new(i)),
                    qty,
                )),
                _ => None,
            }
        })
        .collect();
    // The shared code of the core: without the costing of a module there is no estimate.
    let Some(provider) = ctx.app().service_if_any::<dyn CostingProvider>() else {
        return Ok(vec![None; lines.len()]);
    };
    let known: Vec<(StockKey, Qty)> = lines.iter().flatten().cloned().collect();
    let exclude = (doc.seq > 0).then_some(AnyDocRef(doc.id));
    let costs =
        provider.preview_issues(ctx, &doc.org, stock_moment(doc), &known, exclude.as_ref())?;
    let mut costs = costs.into_iter();
    // A line without a stock key has no estimate (the posting values it); every known line gets the
    // estimate of the provider, in their order.
    lines
        .iter()
        .map(|l| match l {
            None => Ok(None),
            Some(_) => costs.next().map(|c| Some(Estimated(c))).ok_or_else(|| {
                crate::Error::internal("розрахунок собівартості дав менше оцінок, ніж рядків")
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_stock_request_is_the_request_of_codes() {
        use crate::accounting::chart::acc;
        use crate::typed::Ref;
        let (w, i, to) = (Id::new(), Id::new(), Id::new());
        let typed = CostingRequest::of_stock(
            Ref::new(w),
            Ref::new(i),
            Qty::from_int(2),
            acc::COST_OF_GOODS_SOLD,
        )
        .cr(acc::GOODS_IN_WAREHOUSE)
        .dr_subconto([crate::gl::Subconto::from(Ref::<
            crate::accounting::catalogs::Item,
        >::new(i))])
        .transfer_to_warehouse(Ref::new(to));
        let codes = CostingRequest::new(
            crate::typed::Ref::new(w),
            crate::typed::Ref::new(i),
            Qty::from_int(2),
            "902",
        )
        .cr_account("281")
        .dr_subs([i])
        .transfer_to(to);
        assert_eq!(typed, codes);
        assert_eq!(
            CostingRequest::new(
                crate::typed::Ref::new(w),
                crate::typed::Ref::new(i),
                Qty::from_int(1),
                "281"
            )
            .dr(acc::RAW_MATERIALS)
            .dr_account,
            "201"
        );
    }

    #[test]
    fn a_stock_request_credits_281_of_stock_and_keeps_its_attributes_in_order() {
        let (w, i, to) = (Id::new(), Id::new(), Id::new());
        let c = CostingRequest::new(
            crate::typed::Ref::new(w),
            crate::typed::Ref::new(i),
            Qty::from_int(2),
            "902",
        );
        assert_eq!(
            (c.register.as_str(), c.cr_account.as_str()),
            ("stock", "281")
        );
        assert_eq!(c.attrs, None);
        let t = CostingRequest::new(
            crate::typed::Ref::new(w),
            crate::typed::Ref::new(i),
            Qty::from_int(1),
            "281",
        )
        .transfer_to(to);
        assert_eq!(t.attrs, Some(json!({"transferTo": to})));
        let both = CostingRequest::new(
            crate::typed::Ref::new(w),
            crate::typed::Ref::new(i),
            Qty::from_int(1),
            "631",
        )
        .attrs(json!({"tradeReturn": {"net": "1.00"}}))
        .attr_value(BATCH, json!(to));
        assert_eq!(
            serde_json::to_string(&both.attrs).unwrap(),
            format!(r#"{{"tradeReturn":{{"net":"1.00"}},"batch":"{to}"}}"#)
        );
    }
}
