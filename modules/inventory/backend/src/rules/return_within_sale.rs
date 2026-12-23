//! `inventory.return_cost_from_sale`: the goods that customers return at the cost of a sale do not
//! exceed what that sale issued.
//!
//! **Basis.** НП(С)БО 9 «Запаси» п. 16: the cost of the goods that left is determined by the method
//! of the policy. A customer return reverses that disposal (Інструкція № 291: Дт 281 Кт 902) at the
//! cost of the sale (`returnOf`, the costing protocol of the core; the method (unverified)). Goods
//! that the sale did not issue have no cost of that sale to come back with, so for each item the
//! returns of a sale are not more than its quantity. The return document checks this when it is
//! saved (mod-trade, `check_base`); the rule keeps it true when the sale changes later (its
//! quantity is reduced, or it is unposted).
//!
//! **What is checked.** For every sale whose goods a recorder returns (a costing request with
//! `returnOf`): per item, Σ the quantities of the return requests of all documents ≤ Σ the
//! quantities the sale issued by its costing requests. The cost of the returned goods (their share
//! of the sale's cost) comes from the provider's recalculation, which
//! `inventory.costing.incremental_equals_full` checks.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::stock::{RETURN_OF, REVALUE};
use engine::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};
use serde::Serialize;

/// Code of the rule.
pub const CODE: &str = "inventory.return_cost_from_sale";

/// See the module documentation.
pub struct ReturnWithinSale;

fn return_of(r: &CostingRequest) -> Option<String> {
    r.attrs
        .as_ref()?
        .get(RETURN_OF)?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// The returns of every sale of an organization by item: `(sale, item)` → the recorder and the
/// quantity of each return request, in request order.
type Returns = BTreeMap<(String, Id), Vec<(Id, Qty)>>;

/// [`Returns`] of `org`, read once per check: one read of the organization's costing requests
/// instead of one per returned item. The index `led_core_costing_requests__ix_key` starts with the
/// warehouse, so a query by the item alone would read every request of the organization (143 reads
/// of 60 000 requests in a month of a full database).
fn returns_of_org(ctx: &CheckCtx<'_>, org: &Id) -> Result<std::rc::Rc<Returns>> {
    let found = ctx.shared_typed(&format!("{CODE}:returns:{org}"), || {
        let read = || -> Result<Returns> {
            let mut out = Returns::new();
            for r in ctx.read.costing_requests(org, None, None, None)? {
                if let Some(sale) = return_of(&r.request) {
                    out.entry((sale, r.request.item))
                        .or_default()
                        .push((r.recorder_id, r.request.qty));
                }
            }
            Ok(out)
        };
        // The error as it was (not its text made internal).
        read().map(std::rc::Rc::new)
    });
    match found.as_ref() {
        Ok(all) => Ok(std::rc::Rc::clone(all)),
        Err(e) => Err(e.clone()),
    }
}

impl Invariant for ReturnWithinSale {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Повернення від покупця не перевищує кількості, проданої документом-підставою"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 9 «Запаси» п. 16 (собівартість вибуття — за методом облікової політики; повернення сторнує вибуття за собівартістю продажу)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// L2 of the module.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("НП(С)БО 9 «Запаси»", "п. 16", 2023, 1, 1))
            .area(crate::model::MODULE)
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Business)
            .since("0.5.0")
            .cost(Cost::PerRecorder)
        // The legal operation is a customer return at the cost of its sale together with the sale
        // itself. Both are documents of another module, named by their capabilities
        // (`Cap::SupplyReturn(Customer)`, `Cap::Supply(Customer)`, `super::register`), because this
        // module names no document of another module.
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let own = ctx.recorder_costing_requests(&doc.id)?;
        // Sale → item → quantity returned by this recorder.
        let mut returned: BTreeMap<String, BTreeMap<Id, Qty>> = BTreeMap::new();
        for r in own.iter() {
            if let Some(sale) = return_of(&r.request) {
                *returned
                    .entry(sale)
                    .or_default()
                    .entry(r.request.item)
                    .or_insert(Qty::ZERO) += r.request.qty;
            }
        }
        let returns = if returned.is_empty() {
            None
        } else {
            Some(returns_of_org(ctx, &doc.org)?)
        };
        for (sale, mine) in returned {
            // Adds the returns of the sale by the other documents.
            let mut total = mine.clone();
            for item in mine.keys() {
                let by_others = returns
                    .as_deref()
                    .and_then(|all| all.get(&(sale.clone(), *item)))
                    .into_iter()
                    .flatten()
                    .filter(|(recorder, _)| *recorder != doc.id);
                for (_, qty) in by_others {
                    *total.entry(*item).or_insert(Qty::ZERO) += *qty;
                }
            }
            let mut sold: BTreeMap<Id, Qty> = BTreeMap::new();
            if let Some(sale_id) =
                engine::stored_id(Some(&sale), "документ продажу, товар якого повернено")?
            {
                for r in ctx.recorder_costing_requests(&sale_id)?.iter() {
                    let attr = |k: &str| r.request.attrs.as_ref().and_then(|a| a.get(k)).is_some();
                    if attr(REVALUE) || attr(RETURN_OF) {
                        continue;
                    }
                    *sold.entry(r.request.item).or_insert(Qty::ZERO) += r.request.qty;
                }
            }
            for (item, qty) in total {
                // saturate: an item the sale did not issue: zero issued, so its return is reported as exceeding the sale
                let issued = sold.get(&item).copied().unwrap_or(Qty::ZERO);
                if qty <= issued {
                    continue;
                }
                out.push(
                    Finding::new(format!(
                        "«{}»: повернено {} — більше, ніж продано документом «{}» ({})",
                        ctx.name(&item.to_string()),
                        kernel::format_qty_ua(qty),
                        ctx.name(&sale),
                        kernel::format_qty_ua(issued),
                    ))
                    .field("goods")
                    .key(serde_json::to_value(ReturnKey { sale: &sale, item })?)
                    .magnitude((qty - issued).decimal())
                    .details(serde_json::to_value(ReturnDetails {
                        sale: &sale,
                        item,
                        returned: qty,
                        sold: issued,
                    })?),
                );
            }
        }
        Ok(())
    }
}

/// The key of a finding: the sale and the item returned.
#[derive(Serialize)]
struct ReturnKey<'a> {
    sale: &'a str,
    item: Id,
}

/// Details of a return that exceeds the quantity sold.
#[derive(Serialize)]
struct ReturnDetails<'a> {
    sale: &'a str,
    item: Id,
    returned: Qty,
    sold: Qty,
}
