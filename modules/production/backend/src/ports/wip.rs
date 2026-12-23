//! The provider of `engine::ports::WipCount`: the work in progress by product from the month's
//! posted «Інвентаризація незавершеного виробництва», namely the amounts of its table «Ручна оцінка
//! за статтями» (the method `manual`). The other methods value the work in progress at this
//! module's closing (МР 373 п. 578), whose steps keep 23 themselves: the closing module's step
//! `closing.services_cost` stands aside for such an organization (the port `OverheadDistributor`),
//! so only a count of an organization for which the production module does not run reaches it.

use std::collections::BTreeMap;

use engine::ports::{CostObjectKey, CountedWip, WipCount, counted_object_key};
use engine::prelude::*;

use crate::documents::wip_count::{MANUAL, WIP_COUNT};

/// [`WipCount`] of the production module.
pub struct ProductionWipCounts;

impl WipCount for ProductionWipCounts {
    fn counted(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<Vec<CountedWip>> {
        let mut docs = ctx.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![WIP_COUNT.to_string()]),
            from: Some(from),
            to: Some(to),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            ..Default::default()
        })?;
        // The latest first: the latest count of the month that names a product wins.
        docs.sort_by_key(|d| std::cmp::Reverse(d.moment()));
        let mut out: BTreeMap<CostObjectKey, CountedWip> = BTreeMap::new();
        for doc in docs {
            let mut by_product: BTreeMap<CostObjectKey, Amount> = BTreeMap::new();
            for row in doc.table(MANUAL)? {
                *by_product
                    .entry(counted_object_key(None, Some(row.product)))
                    .or_default() += row.amount;
            }
            for (key, amount) in by_product {
                out.entry(key.clone()).or_insert(CountedWip {
                    key,
                    amount,
                    write_off: None,
                });
            }
        }
        Ok(out.into_values().collect())
    }
}
