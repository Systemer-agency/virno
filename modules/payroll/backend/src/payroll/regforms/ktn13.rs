//! Д1 rows with accrual type code 13: the difference between the minimum wage and the wages
//! accrued has a row of its own (Порядок № 4, ред. № 243, Д1 графа 09: «13 — сума різниці між
//! розміром мінімальної заробітної плати та фактично нарахованою заробітною платою (доходом) за
//! звітний період. Тип нарахувань 13 застосовується для сум у звітному періоді за попередній
//! звітний (податковий) період лише в таких випадках: під час нарахування сум допомоги з тимчасової
//! непрацездатності за попередні місяці; під час нарахування сум у зв'язку з вагітністю та пологами
//! за попередні місяці»). The code is for the reporting period, and for a past one only in those two
//! cases. The row fills only графи 18 and 20 and has no days (they are stated «лише в одному»
//! рядку, that of the wages). Розділ I, рядок 2.5 takes «графи 18 … з типом нарахувань 13, 14».
//!
//! * The reporting month ([`split_reporting_month`]): the difference and its ESV leave the wage row;
//!   the category is that of the wage row (the Порядок does not name it; unverified).
//! * A past month ([`benefit_row`], [`split`]): sick pay or a maternity benefit accrued for it
//!   changes the difference of that month. The category is that of the benefit row (29 / 36,
//!   42 / 43; unverified). A decrease of the difference gives negative графи 18, 20 (a provisional
//!   decision).

use engine::prelude::*;
use kernel::{Exact, Percent, Rounding};

use super::tax_calc::D1Row;

/// Moves the difference up to the minimum wage of the reporting month `p` out of its Д1 row into a
/// КТН 13 row: графа 18 and the ESV on it. The ESV of the two rows is the ESV of the row before.
pub(super) fn split_reporting_month(d1: &mut Vec<D1Row>, p: Period) {
    let mut out = Vec::with_capacity(d1.len());
    for mut r in d1.drain(..) {
        let own = matches!(r.accrual_type.as_str(), "13" | "14") || r.is_decrease();
        if r.action != Some(p) || own || !r.min_add.is_positive() {
            out.push(r);
            continue;
        }
        let esv = r.min_add.percent(r.rate, Rounding::Kopeck).min_of(r.esv);
        let difference = D1Row {
            accrual_type: "13".into(),
            sick_days: 0,
            unpaid_days: 0,
            employed_days: 0,
            maternity_days: 0,
            accrued: Amount::ZERO,
            within_max: Amount::ZERO,
            esv,
            pref: Amount::ZERO,
            ..r.clone()
        };
        r.min_add = Amount::ZERO;
        r.esv -= esv;
        out.push(r);
        out.push(difference);
    }
    *d1 = out;
}

/// The benefit row of a past month whose change of the difference makes a КТН 13 row: a sick pay
/// (29 / 36) or maternity (42 / 43) row accrued in the report, when the difference changed. `keys`
/// holds the (category, КТН, row, cause) of the month's rows, `weights` their accruals.
pub(super) fn benefit_row<K>(
    keys: &[(String, String, String, K)],
    weights: &[Amount],
    min_change: Amount,
) -> Option<usize> {
    if min_change.is_zero() {
        return None;
    }
    keys.iter().zip(weights).position(|((c, _, _, _), w)| {
        matches!(c.as_str(), "29" | "36" | "42" | "43") && w.is_positive()
    })
}

/// Splits the base within the maximum and the ESV between the month's rows and the КТН 13 row,
/// which comes last. Each row is charged at the rate on its own base (a negative recalculation and
/// a positive benefit row are not shares of one sum), and the kopecks left up to the charged ESV go
/// to the largest row. The КТН 13 row takes the change of the difference. Returns its index.
pub(super) fn split(
    delta: Amount,
    min_change: Amount,
    esv: Amount,
    rate: Percent,
    weights: &[Amount],
) -> (Vec<Amount>, Vec<Amount>, usize) {
    let esv13 = (Exact::from(min_change) * rate).round(Rounding::Kopeck);
    let mut within = super::tax_calc::allocate(delta - min_change, weights);
    let mut esvs: Vec<Amount> = within
        .iter()
        .map(|w| (Exact::from(*w) * rate).round(Rounding::Kopeck))
        .collect();
    let rest = esv - esv13 - esvs.iter().copied().sum::<Amount>();
    if let Some(big) = (0..within.len()).max_by_key(|i| within[*i].abs()) {
        esvs[big] += rest;
    }
    within.push(Amount::ZERO);
    esvs.push(esv13);
    let row = weights.len();
    (within, esvs, row)
}
