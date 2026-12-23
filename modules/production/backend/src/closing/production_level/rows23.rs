//! Splits a level step's Кт 23 by the balance rows of 23 as read. The step works on 23 by the key
//! (division, product, article), where the policy's default division stands in for an entry without
//! a division ([`MonthData::division`]). The credit of a key goes back to the rows the entries were
//! posted to, so every row of 23 closes, not only the key (Інструкція № 291, рах. 23 — аналітика
//! «за видами виробництв, за статтями витрат і видами або групами продукції», «на великих
//! виробництвах … за підрозділами»).

use std::collections::BTreeMap;

use engine::prelude::*;

use crate::domain::calc::Sub;
use crate::queries::month_data::{Key23, MonthData};
use engine::acc;

fn plain(v: &Option<String>) -> Sub {
    v.as_ref().filter(|s| !s.is_empty()).cloned()
}

/// The key of a side of 23: (division with the default one, product, article).
fn key(data: &MonthData, sub: &[Option<String>; 3]) -> Key23 {
    (data.division(&sub[1]), plain(&sub[2]), plain(&sub[0]))
}

/// Returns the step's entries with every credit of 23 split by the balance rows of its key
/// (`MonthData::raw23` and the debits of the step, which go to the key's own division). The credits
/// of a key and what stays on it at the end of the month are the parts of one table
/// (`Amount::allocate_table`): each credit keeps its amount, and each row ends with its share of
/// what stays. A key whose only row has the key's division is left as it is. The entries keep their
/// order.
pub(super) fn credit23_by_rows(data: &MonthData, gl: Vec<GlEntry>) -> Result<Vec<GlEntry>> {
    let is23 = |a: &str| a.starts_with(acc::PRODUCTION.code());
    let mut credits: BTreeMap<Key23, Vec<usize>> = BTreeMap::new();
    for (i, e) in gl.iter().enumerate() {
        if is23(&e.cr) {
            credits.entry(key(data, &e.cr_sub)).or_default().push(i);
        }
    }
    let mut split: Vec<Option<Vec<GlEntry>>> = vec![None; gl.len()];
    for (k, indices) in credits {
        let mut rows: BTreeMap<Sub, Amount> = BTreeMap::new();
        if let Some(raw) = data.ledger.raw23.get(&k) {
            rows.extend(
                raw.iter()
                    .filter(|(_, a)| !a.is_zero())
                    .map(|(d, a)| (d.clone(), *a)),
            );
        }
        if rows.keys().all(|d| *d == k.0) {
            continue;
        }
        for e in gl
            .iter()
            .filter(|e| is23(&e.dr) && key(data, &e.dr_sub) == k)
        {
            *rows.entry(k.0.clone()).or_default() += e.amount;
        }
        let rows: Vec<(Sub, Amount)> = rows.into_iter().collect();
        let mut parts: Vec<Amount> = indices.iter().map(|&i| gl[i].amount).collect();
        let credited: Amount = parts.iter().copied().sum();
        let stays = rows.iter().map(|(_, a)| *a).sum::<Amount>() - credited;
        parts.push(stays);
        let nets: Vec<Amount> = rows.iter().map(|(_, a)| *a).collect();
        let cells =
            Amount::allocate_table(&parts, &nets).map_err(|e| Error::internal(e.to_string()))?;
        for (&i, by_row) in indices.iter().zip(cells) {
            let mut out = Vec::new();
            for ((division, _), part) in rows.iter().zip(by_row) {
                if part.is_zero() {
                    continue;
                }
                let mut entry = gl[i].clone();
                entry.amount = part;
                entry.cr_sub[1] = division.clone();
                out.push(entry);
            }
            split[i] = Some(out);
        }
    }
    let mut out = Vec::with_capacity(gl.len());
    for (e, s) in gl.into_iter().zip(split) {
        match s {
            Some(parts) => out.extend(parts),
            None => out.push(e),
        }
    }
    Ok(out)
}
