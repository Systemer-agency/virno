//! The «Заповнити» command of the WIP count.

use std::collections::BTreeSet;

use engine::prelude::*;
use engine::typed::{Ref, TypedRow};

use super::{Completion, ITEMS, WipCountHeader, WipLine};
use engine::acc;

/// `production.wipCount.fill`: adds the products of the division with costs of the month or a
/// balance on 23 at the date of the count (quantity to be counted: 0).
pub(crate) fn fill_wip_count(ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
    let f = WipCountHeader::F;
    let w = WipLine::F;
    let division = doc
        .header
        .read(f.division)?
        .ok_or_else(|| Error::field(f.division.name(), "Оберіть підрозділ, щоб заповнити опис"))?;
    let period = Period::of(doc.date);
    let mut products: BTreeSet<String> = BTreeSet::new();
    let q = AccountQuery::new(acc::PRODUCTION.code())
        .by_subconto(3)
        .sub(1, division);
    for row in ctx.account_balance(&doc.org, &q, MomentBound::end_of_day(doc.date))? {
        if let Some(p) = &row.sub[2]
            && !row.net().is_zero()
        {
            products.insert(p.clone());
        }
    }
    for e in ctx.gl_entries(&EntryQuery {
        org: Some(doc.org),
        from: Some(period.first_day()),
        to: Some(doc.date),
        dr: Some(acc::PRODUCTION.to_string()),
        ..Default::default()
    })? {
        if e.entry.dr_sub[1].as_deref() == Some(division.to_string().as_str())
            && let Some(p) = &e.entry.dr_sub[2]
        {
            products.insert(p.clone());
        }
    }
    let mut present: BTreeSet<String> = BTreeSet::new();
    for r in doc.rows(ITEMS.name()) {
        if let Some(i) = r.read(w.product)? {
            present.insert(i.to_string());
        }
    }
    let names = ctx.names();
    let mut add: Vec<(String, String)> = products
        .into_iter()
        .filter(|p| !present.contains(p))
        .map(|p| (names.sort_key(&p), p))
        .collect();
    add.sort();
    for (_, p) in add {
        let Some(id) = engine::stored_id(Some(&p), "продукт незавершеного виробництва")?
        else {
            continue;
        };
        let mut row = Row::new();
        row.write(w.product, Ref::new(id));
        row.write(w.qty, Qty::ZERO);
        row.write(w.completion, Completion::full());
        doc.rows_mut(ITEMS.name()).push(row);
    }
    Ok(())
}
