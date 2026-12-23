//! The tax figures of the assets by tax group of ПКУ пп. 138.3.3, п. 138.3.4 for a period: the
//! tax residual value of the group at the beginning and at the end and the differences of
//! depreciation (the appendix АМ of the profit tax return, read by the closing module through
//! the port `engine::ports::AssetTaxes`).

use std::collections::BTreeMap;

use engine::ports::TaxGroupFigures;
use engine::prelude::*;

use super::load_card;
use super::tax_bases::tax_bases;
use super::tax_differences::tax_differences;
use crate::model::groups::TAX_GROUPS;

/// [`TaxGroupFigures`] of `org` for `from..=to`, in the order of [`TAX_GROUPS`]: the tax
/// residual values of the assets on the balance sheet (in use or held for sale, as
/// [`tax_bases`]) at the beginning of `from` and at the end of `to`, the differences of
/// [`tax_differences`] by the group of the card.
pub fn by_tax_group(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<TaxGroupFigures>> {
    let mut acc = Groups::default();
    let begin = kernel::dates::prev_day(from);
    for r in tax_bases(ctx, org, begin)?.rows {
        if let Some(g) = acc.of(ctx, &r.asset)? {
            g.tax_value_begin += r.tax_base;
        }
    }
    for r in tax_bases(ctx, org, to)?.rows {
        if let Some(g) = acc.of(ctx, &r.asset)? {
            g.tax_value_end += r.tax_base;
        }
    }
    for r in tax_differences(ctx, org, from, to)?.rows {
        let Some(g) = acc.of(ctx, &r.asset)? else {
            continue;
        };
        let d = &mut g.differences;
        d.accounting_depreciation += r.accounting_depreciation;
        d.tax_depreciation += r.tax_depreciation;
        d.disposed_book_value += r.disposed_book_value;
        d.disposed_tax_book_value += r.disposed_tax_book_value;
    }
    Ok(TAX_GROUPS
        .iter()
        .filter_map(|g| acc.groups.remove(g.code))
        .collect())
}

/// The figures being summed by group, with the group of each card read once.
#[derive(Default)]
struct Groups {
    cards: BTreeMap<Id, Option<&'static str>>,
    groups: BTreeMap<&'static str, TaxGroupFigures>,
}

impl Groups {
    /// The figures of the group of the card; `None` for the groups 10, 11, which are not fixed
    /// assets of ПКУ пп. 14.1.138 and have no row in the appendix АМ.
    fn of(&mut self, ctx: &dyn PostingReads, asset: &Id) -> Result<Option<&mut TaxGroupFigures>> {
        let code = match self.cards.get(asset) {
            Some(c) => *c,
            None => {
                let g = load_card(ctx, asset)?.tax_group;
                let c = if g.outside_tax_differences() {
                    None
                } else {
                    Some(g.code)
                };
                self.cards.insert(*asset, c);
                c
            }
        };
        Ok(code.map(|code| {
            self.groups.entry(code).or_insert_with(|| TaxGroupFigures {
                group: code.to_string(),
                ..Default::default()
            })
        }))
    }
}
