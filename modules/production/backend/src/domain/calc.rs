//! Pure arithmetic of the closing steps. Articles and products are subconto values
//! (`Option<String>`: `None` — an empty subconto); amounts are kopecks with the rounding of
//! `kernel` (half away from zero), `Amount::allocate` gives the remainder to the largest weight.
//! The bases of an allocation are exact values of their measure ([`Exact`]), a capacity is a
//! [`Capacity`], the capacity ratio a [`Share`].

use std::collections::BTreeMap;
use std::iter::Sum;

use engine::meta::FieldKind;
use engine::prelude::*;
use engine::typed::FieldValue;
use kernel::{Exact, Rounding, Share};
use serde::Serialize;

use crate::model::articles::Behavior;
use crate::model::policy::FixedOverheadMethod;

/// A subconto value of an article or a product.
pub type Sub = Option<String>;

/// Turns the values of an entry side, keyed by the codes of their kinds, into the ids that the core
/// places (`GlEntry::dr_by_kind`). A subconto of these kinds holds an id; any other text is a
/// defect in the stored books and is never skipped.
pub fn sub_ids<'a>(values: &[(&'a str, String)]) -> Result<Vec<(&'a str, Id)>> {
    values
        .iter()
        .map(|(kind, v)| {
            Id::parse(v).map(|id| (*kind, id)).map_err(|_| {
                Error::internal(format!(
                    "вид аналітики рахунку «{kind}»: «{v}» не є елементом довідника"
                ))
            })
        })
        .collect()
}

/// The reference for a stored subconto value (`None` if it is empty). Text that is not an id means
/// a damaged database and gives an error that names the text ([`engine::stored_id`]).
pub fn sub_ref<T>(s: &Sub) -> engine::Result<Option<engine::typed::Ref<T>>> {
    Ok(
        engine::stored_id(s.as_deref(), "аналітика рахунку виробництва проводки")?
            .map(engine::typed::Ref::new),
    )
}

/// A division's capacity in units of its measure (НП(С)БО 16 п. 16: the normal capacity is
/// «очікуваний середній обсяг діяльності»): pieces of output, hryvnias of direct wages, machine
/// hours. It is not an amount: the fixed overhead is allocated by the share of the actual capacity
/// in the normal one ([`Capacity::ratio`]), and that share keeps all its digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct Capacity(Exact);

impl Capacity {
    pub const ZERO: Capacity = Capacity(Exact::ZERO);

    pub fn new(value: Exact) -> Self {
        Capacity(value)
    }

    /// The value with all its digits.
    pub fn exact(self) -> Exact {
        self.0
    }

    pub fn is_zero(self) -> bool {
        self.0.is_zero()
    }

    pub fn is_positive(self) -> bool {
        self.0 > Exact::ZERO
    }

    /// The capacity, a negative one counted as zero.
    pub fn non_negative(self) -> Self {
        Capacity(self.0.max_of(Exact::ZERO))
    }

    /// The share of the capacity `self` (the actual) in `normal`, never above the whole:
    /// `min(C_a, C_n) / C_n` (НП(С)БО 16 п. 16); `None` for a zero normal capacity.
    pub fn ratio(self, normal: Capacity) -> Result<Option<Share>> {
        let part = self.non_negative().0.min_of(normal.0);
        Share::of(part, normal.0)
            .transpose()
            .map_err(|e| Error::internal(e.to_string()))
    }

    /// The capacity as the register `production.capacity` keeps it: an amount resource, two decimals.
    pub fn stored(self) -> Amount {
        self.0.round(Rounding::Kopeck)
    }
}

impl Sum for Capacity {
    fn sum<I: Iterator<Item = Capacity>>(iter: I) -> Capacity {
        Capacity(iter.map(|c| c.0).sum())
    }
}

/// The field «Нормальна потужність на місяць»: a decimal, read and written as one.
impl FieldValue for Capacity {
    const KINDS: &'static [FieldKind] = &[FieldKind::Decimal];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        let exact: Option<Exact> = FieldValue::read_value(key, v)
            .map(|d: Option<rust_decimal::Decimal>| d.map(Exact::new))?;
        Ok(exact.map(Capacity))
    }
    fn write_value(&self) -> Value {
        self.0.decimal().write_value()
    }
}

/// `Amount::allocate` by exact weights, with an internal error for impossible weights.
pub fn allocate(total: Amount, weights: &[Exact]) -> Result<Vec<Amount>> {
    let w: Vec<_> = weights.iter().map(|w| w.decimal()).collect();
    Amount::allocate(total, &w).map_err(|e| Error::internal(e.to_string()))
}

/// Shares of `total` by positive weights; `None` when the weights sum to zero.
pub fn shares(total: Amount, weights: &[Exact]) -> Result<Option<Vec<Amount>>> {
    let sum: Exact = weights.iter().sum();
    if sum.is_zero() {
        return Ok(None);
    }
    allocate(total, weights).map(Some)
}

/// `a × b / c` with all the digits, rounded to the kopeck (the ratio is not rounded in between).
fn product_ratio(a: Exact, b: Exact, c: Exact) -> Result<Amount> {
    (a * b)
        .checked_div(c)
        .map(|v| v.round(Rounding::Kopeck))
        .ok_or_else(|| Error::internal("ділення на нульову потужність"))
}

/// One item of 91 of a division.
#[derive(Debug, Clone, PartialEq)]
pub struct OverheadLine {
    pub article: Sub,
    pub behavior: Behavior,
    pub amount: Amount,
}

/// Input of step B for one division.
#[derive(Debug, Clone)]
pub struct OverheadInput<'a> {
    pub lines: &'a [OverheadLine],
    /// Base of allocation by product.
    pub bases: &'a [(Sub, Exact)],
    /// Actual capacity `C_a`.
    pub actual_capacity: Capacity,
    /// Normal capacity `C_n`; `None` or zero means that it is not set.
    pub normal_capacity: Option<Capacity>,
    pub method: FixedOverheadMethod,
    /// Normative fixed overhead of the month (method `normative_rate`).
    pub fixed_norm: Option<Amount>,
}

/// A share of an overhead item allocated to a product.
#[derive(Debug, Clone, PartialEq)]
pub struct OverheadShare {
    pub article: Sub,
    pub behavior: Behavior,
    pub product: Sub,
    pub amount: Amount,
}

/// Result of step B for one division.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OverheadResult {
    pub shares: Vec<OverheadShare>,
    /// Unallocated fixed overhead (or everything when there is no base) by item:
    /// Дт 901 (903) Кт 91.
    pub unallocated: Vec<(Sub, Amount)>,
    /// Allocated amount by item (variable in full, fixed within the capacity).
    pub allocated: Vec<(Sub, Amount)>,
    /// `min(C_a, C_n) / C_n` for `capacity_ratio` (informational).
    pub ratio: Option<Share>,
    /// No base: everything went to the cost of sales (`overhead_base_zero`).
    pub base_zero: bool,
    /// Fixed overhead without a normal capacity: allocated in full (`normal_capacity_missing`).
    pub capacity_missing: bool,
    /// The normative rate could not be used (no norm or capacity): `capacity_ratio` instead.
    pub norm_missing: bool,
}

/// Step B: allocates variable overhead in full and fixed overhead within the normal capacity
/// (НП(С)БО 16 п. 16: k = min(1, C_a / C_n), never more than the actual amount); the rest goes to
/// the cost of sales.
pub fn allocate_overhead(input: &OverheadInput<'_>) -> Result<OverheadResult> {
    let mut out = OverheadResult::default();
    let weights: Vec<Exact> = input.bases.iter().map(|(_, b)| *b).collect();
    let base_sum: Exact = weights.iter().sum();
    if input.bases.is_empty() || base_sum.is_zero() {
        out.base_zero = !input.lines.is_empty();
        for l in input.lines {
            if !l.amount.is_zero() {
                out.unallocated.push((l.article.clone(), l.amount));
            }
        }
        return Ok(out);
    }
    let normal = input.normal_capacity.filter(|c| c.is_positive());
    let fixed: Vec<&OverheadLine> = input
        .lines
        .iter()
        .filter(|l| l.behavior == Behavior::Fixed)
        .collect();
    let fixed_total: Amount = fixed.iter().map(|l| l.amount).sum();
    let mut allocated_fixed: BTreeMap<usize, Amount> = BTreeMap::new();
    let actual = input.actual_capacity.non_negative();
    let use_norm = input.method == FixedOverheadMethod::NormativeRate;
    let norm = input.fixed_norm.filter(|a| a.is_positive());
    match (normal, use_norm, norm) {
        (Some(cn), true, Some(norm)) if fixed_total.is_positive() => {
            // Rate = norm / C_n; allocated = min(F, round(rate × C_a, 2)) by items of F.
            let by_rate = product_ratio(norm.exact(), actual.exact(), cn.exact())?;
            let total = by_rate.min_of(fixed_total);
            let w: Vec<Exact> = fixed.iter().map(|l| l.amount.exact()).collect();
            for (i, a) in allocate(total, &w)?.into_iter().enumerate() {
                allocated_fixed.insert(i, a);
            }
        }
        (Some(cn), _, _) => {
            if use_norm && fixed_total.is_positive() {
                out.norm_missing = norm.is_none();
            }
            let k_num = actual.exact().min_of(cn.exact());
            out.ratio = actual.ratio(cn)?;
            for (i, l) in fixed.iter().enumerate() {
                let a = if l.amount.is_positive() {
                    // A_j = round(F_j × min(C_a, C_n) / C_n, 2), where k is not rounded in between.
                    product_ratio(l.amount.exact(), k_num, cn.exact())?
                } else {
                    l.amount
                };
                allocated_fixed.insert(i, a);
            }
        }
        (None, _, _) => {
            out.capacity_missing = fixed_total.is_positive();
            if use_norm && fixed_total.is_positive() {
                out.norm_missing = true;
            }
            for (i, l) in fixed.iter().enumerate() {
                allocated_fixed.insert(i, l.amount);
            }
        }
    }
    let mut fixed_index = 0usize;
    for l in input.lines {
        let alloc = match l.behavior {
            Behavior::Variable => l.amount,
            Behavior::Fixed => {
                let a = allocated_fixed
                    .get(&fixed_index)
                    .copied()
                    // saturate: a line without an allocation of the fixed overhead keeps its amount
                    .unwrap_or(l.amount);
                fixed_index += 1;
                a
            }
        };
        let rest = l.amount - alloc;
        if !rest.is_zero() {
            out.unallocated.push((l.article.clone(), rest));
        }
        if alloc.is_zero() {
            continue;
        }
        out.allocated.push((l.article.clone(), alloc));
        for ((product, _), share) in input.bases.iter().zip(allocate(alloc, &weights)?) {
            if share.is_zero() {
                continue;
            }
            out.shares.push(OverheadShare {
                article: l.article.clone(),
                behavior: l.behavior,
                product: product.clone(),
                amount: share,
            });
        }
    }
    Ok(out)
}

/// An output document of a product to stock.
#[derive(Debug, Clone, PartialEq)]
pub struct StockOutput {
    pub doc: Id,
    pub moment: Moment,
    pub warehouse: Id,
    pub qty: Qty,
    /// The document's planned credits of 23 by article.
    pub planned: BTreeMap<Sub, Amount>,
}

impl StockOutput {
    pub fn planned_total(&self) -> Amount {
        self.planned.values().copied().sum()
    }
}

/// The correction of a product's output to the actual cost (step C, points 1–2).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StockCorrection {
    /// Дт 26 (25) [product, warehouse] Кт 23 [article, division, product], possibly negative
    /// (red storno).
    pub entries: Vec<(Id, Sub, Amount)>,
    /// Corrections of the batches in `stock`: (document, warehouse, moment, δ).
    pub batches: Vec<(Id, Id, Moment, Amount)>,
}

/// Distributes the actual cost `A_e` of a product between the warehouses and the batches of its
/// output documents so that the ledger by warehouse equals the stock register:
/// `actual(w, e) = allocate(A_e, qty_w)`, `A_w = Σ_e actual(w, e)`,
/// `actual_j = allocate(A_w, qty_j)`, `δ_j = actual_j − planned_j`.
pub fn correct_stock_output(
    actual: &BTreeMap<Sub, Amount>,
    outputs: &[StockOutput],
) -> Result<StockCorrection> {
    let mut out = StockCorrection::default();
    let mut warehouses: Vec<(Id, Qty)> = Vec::new();
    for o in outputs {
        match warehouses.iter_mut().find(|(w, _)| *w == o.warehouse) {
            Some((_, q)) => *q += o.qty,
            None => warehouses.push((o.warehouse, o.qty)),
        }
    }
    let wq: Vec<Exact> = warehouses.iter().map(|(_, q)| Exact::from(*q)).collect();
    let mut a_w: Vec<Amount> = vec![Amount::ZERO; warehouses.len()];
    for (article, a) in actual {
        let parts = match shares(*a, &wq)? {
            Some(p) => p,
            None => {
                // No quantity (zero-quantity rows cannot be posted): the first warehouse.
                let mut p = vec![Amount::ZERO; warehouses.len()];
                if let Some(first) = p.first_mut() {
                    *first = *a;
                }
                p
            }
        };
        for (i, (w, _)) in warehouses.iter().enumerate() {
            let planned: Amount = outputs
                .iter()
                .filter(|o| o.warehouse == *w)
                // saturate: an output without a planned cost of the article has none
                .map(|o| o.planned.get(article).copied().unwrap_or(Amount::ZERO))
                .sum();
            a_w[i] += parts[i];
            let correction = parts[i] - planned;
            if !correction.is_zero() {
                out.entries.push((*w, article.clone(), correction));
            }
        }
    }
    // Planned credits of articles that have no actual amount at all (the whole article moved to WIP
    // or was cancelled): corrected to zero.
    for (i, (w, _)) in warehouses.iter().enumerate() {
        let mut extra: BTreeMap<Sub, Amount> = BTreeMap::new();
        for o in outputs.iter().filter(|o| o.warehouse == *w) {
            for (article, p) in &o.planned {
                if !actual.contains_key(article) {
                    *extra.entry(article.clone()).or_default() += *p;
                }
            }
        }
        for (article, p) in extra {
            if !p.is_zero() {
                out.entries.push((*w, article, -p));
            }
        }
        let docs: Vec<&StockOutput> = outputs.iter().filter(|o| o.warehouse == *w).collect();
        let dq: Vec<Exact> = docs.iter().map(|o| Exact::from(o.qty)).collect();
        let parts = shares(a_w[i], &dq)?.unwrap_or_else(|| {
            let mut p = vec![Amount::ZERO; docs.len()];
            if let Some(first) = p.first_mut() {
                *first = a_w[i];
            }
            p
        });
        for (o, actual_j) in docs.iter().zip(parts) {
            let delta = actual_j - o.planned_total();
            if !delta.is_zero() {
                out.batches.push((o.doc, o.warehouse, o.moment, delta));
            }
        }
    }
    Ok(out)
}

/// A recipient of a service: a consumer of an auxiliary division or the external customers.
#[derive(Debug, Clone, PartialEq)]
pub struct ServiceRecipient<K> {
    pub key: K,
    pub qty: Qty,
    /// Planned credits of 23 for the recipient by article.
    pub planned: BTreeMap<Sub, Amount>,
}

/// Step C-aux: `amount(e, r) = allocate(A_e, qty_r)[r] − planned(e, r)` for every article and
/// recipient.
pub fn distribute_services<K: Clone>(
    actual: &BTreeMap<Sub, Amount>,
    recipients: &[ServiceRecipient<K>],
) -> Result<Vec<(K, Sub, Amount)>> {
    let q: Vec<Exact> = recipients.iter().map(|r| Exact::from(r.qty)).collect();
    let mut out = Vec::new();
    let mut articles: Vec<&Sub> = actual.keys().collect();
    for r in recipients {
        for a in r.planned.keys() {
            if !articles.contains(&a) {
                articles.push(a);
            }
        }
    }
    for article in articles {
        // saturate: a key without movements has a zero balance
        let a = actual.get(article).copied().unwrap_or(Amount::ZERO);
        let parts = shares(a, &q)?.unwrap_or_else(|| vec![Amount::ZERO; recipients.len()]);
        for (r, part) in recipients.iter().zip(parts) {
            // saturate: an output without a planned cost of the article has none
            let amount = part - r.planned.get(article).copied().unwrap_or(Amount::ZERO);
            if !amount.is_zero() {
                out.push((r.key.clone(), article.clone(), amount));
            }
        }
    }
    Ok(out)
}

/// Limits an article's WIP by its pool: `Pool ≤ 0` → 0; `W > Pool` → `Pool` (and `true`, the
/// warning `wip_exceeds_costs`).
pub fn limit_wip(wip: Amount, pool: Amount) -> (Amount, bool) {
    if !pool.is_positive() {
        return (Amount::ZERO, false);
    }
    if wip > pool {
        return (pool, true);
    }
    (wip.max_of(Amount::ZERO), false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::amount;

    /// A base or capacity for a test.
    fn d(s: &str) -> Exact {
        amount(s).exact()
    }

    fn c(s: &str) -> Capacity {
        Capacity::new(d(s))
    }

    fn line(article: &str, behavior: Behavior, a: &str) -> OverheadLine {
        OverheadLine {
            article: Some(article.into()),
            behavior,
            amount: amount(a),
        }
    }

    fn sum_of(r: &OverheadResult, article: &str, product: &str) -> Amount {
        r.shares
            .iter()
            .filter(|s| {
                s.article.as_deref() == Some(article) && s.product.as_deref() == Some(product)
            })
            .map(|s| s.amount)
            .sum()
    }

    fn unalloc(r: &OverheadResult, article: &str) -> Amount {
        r.unallocated
            .iter()
            .filter(|(a, _)| a.as_deref() == Some(article))
            .map(|(_, x)| *x)
            .sum()
    }

    #[test]
    fn prd1_step_b_capacity_80_percent() {
        // Worked example 1, step B: C_a = 800, C_n = 1 000; the base is direct wages, 28 054,30
        // (Хліб) / 11 945,70 (Батон).
        let lines = [
            line("utilities", Behavior::Variable, "9000"),
            line("salary", Behavior::Fixed, "15000"),
            line("esv", Behavior::Fixed, "3300"),
            line("depreciation", Behavior::Fixed, "6000"),
        ];
        let bases = [
            (Some("bread".to_string()), d("28054.30")),
            (Some("loaf".to_string()), d("11945.70")),
        ];
        let r = allocate_overhead(&OverheadInput {
            lines: &lines,
            bases: &bases,
            actual_capacity: c("800"),
            normal_capacity: Some(c("1000")),
            method: FixedOverheadMethod::CapacityRatio,
            fixed_norm: None,
        })
        .unwrap();
        // 9 000 × 28 054,30 / 40 000 = 6 312,2175 → 6 312,22; Батон gets the remainder, 2 687,78.
        assert_eq!(sum_of(&r, "utilities", "bread"), amount("6312.22"));
        assert_eq!(sum_of(&r, "utilities", "loaf"), amount("2687.78"));
        // 15 000 × 0,8 = 12 000 → 8 416,29 / 3 583,71; unallocated 3 000
        assert_eq!(sum_of(&r, "salary", "bread"), amount("8416.29"));
        assert_eq!(sum_of(&r, "salary", "loaf"), amount("3583.71"));
        assert_eq!(unalloc(&r, "salary"), amount("3000"));
        // 3 300 × 0,8 = 2 640 → 1 851,58 / 788,42; unallocated 660
        assert_eq!(sum_of(&r, "esv", "bread"), amount("1851.58"));
        assert_eq!(sum_of(&r, "esv", "loaf"), amount("788.42"));
        assert_eq!(unalloc(&r, "esv"), amount("660"));
        // 6 000 × 0,8 = 4 800 → 3 366,52 / 1 433,48; unallocated 1 200
        assert_eq!(sum_of(&r, "depreciation", "bread"), amount("3366.52"));
        assert_eq!(sum_of(&r, "depreciation", "loaf"), amount("1433.48"));
        assert_eq!(unalloc(&r, "depreciation"), amount("1200"));
        // Total unallocated 4 860,00 = Дт 901.
        let total: Amount = r.unallocated.iter().map(|(_, a)| *a).sum();
        assert_eq!(total, amount("4860.00"));
        assert_eq!(r.ratio, Some(Share::fraction(8, 1)));
        assert!(!r.base_zero && !r.capacity_missing);
    }

    #[test]
    fn prd4_capacity_exceeded_never_allocates_more_than_actual() {
        // Example 4.1: F = 10 000, C_n = 1 000, C_a = 1 250 → k = 1, allocated 10 000, 0 to 901.
        let lines = [line("rent", Behavior::Fixed, "10000")];
        let bases = [(Some("p".to_string()), d("1"))];
        let r = allocate_overhead(&OverheadInput {
            lines: &lines,
            bases: &bases,
            actual_capacity: c("1250"),
            normal_capacity: Some(c("1000")),
            method: FixedOverheadMethod::CapacityRatio,
            fixed_norm: None,
        })
        .unwrap();
        assert_eq!(sum_of(&r, "rent", "p"), amount("10000"));
        assert!(r.unallocated.is_empty());
        assert_eq!(r.ratio, Some(Share::WHOLE));
    }

    #[test]
    fn prd4_normative_rate() {
        // Example 4.2: norm 12 000, C_n = 600 000 (UAH of direct wages) → rate 0,02. With C_a =
        // 500 000, F = 11 000 gives 10 000 allocated and 1 000 to 901; F = 9 000 gives 9 000 and 0.
        let bases = [(Some("p".to_string()), d("500000"))];
        let run = |f: &str| {
            let lines = [line("rent", Behavior::Fixed, f)];
            allocate_overhead(&OverheadInput {
                lines: &lines,
                bases: &bases,
                actual_capacity: c("500000"),
                normal_capacity: Some(c("600000")),
                method: FixedOverheadMethod::NormativeRate,
                fixed_norm: Some(amount("12000")),
            })
            .unwrap()
        };
        let r = run("11000");
        assert_eq!(sum_of(&r, "rent", "p"), amount("10000"));
        assert_eq!(unalloc(&r, "rent"), amount("1000"));
        let r = run("9000");
        assert_eq!(sum_of(&r, "rent", "p"), amount("9000"));
        assert!(r.unallocated.is_empty());
    }

    #[test]
    fn prd4_no_base_goes_to_cost_of_sales() {
        // Example 4.3: 91 = 5 000, no direct costs and no output → Дт 901 Кт 91 5 000 and
        // `overhead_base_zero`.
        let lines = [line("utilities", Behavior::Variable, "5000")];
        let r = allocate_overhead(&OverheadInput {
            lines: &lines,
            bases: &[],
            actual_capacity: Capacity::ZERO,
            normal_capacity: Some(c("100")),
            method: FixedOverheadMethod::CapacityRatio,
            fixed_norm: None,
        })
        .unwrap();
        assert!(r.base_zero);
        assert_eq!(unalloc(&r, "utilities"), amount("5000"));
        assert!(r.shares.is_empty());
    }

    #[test]
    fn prd4_non_terminating_ratio_is_not_rounded_in_between() {
        // Example 4.4: F = 1 000, C_a = 2, C_n = 3 → A = round(1 000 × 2 / 3) = 666,67, N = 333,33.
        let lines = [line("rent", Behavior::Fixed, "1000")];
        let bases = [(Some("p".to_string()), d("2"))];
        let r = allocate_overhead(&OverheadInput {
            lines: &lines,
            bases: &bases,
            actual_capacity: c("2"),
            normal_capacity: Some(c("3")),
            method: FixedOverheadMethod::CapacityRatio,
            fixed_norm: None,
        })
        .unwrap();
        assert_eq!(sum_of(&r, "rent", "p"), amount("666.67"));
        assert_eq!(unalloc(&r, "rent"), amount("333.33"));
    }

    #[test]
    fn missing_capacity_allocates_fixed_overhead_in_full() {
        let lines = [line("rent", Behavior::Fixed, "500")];
        let bases = [(Some("p".to_string()), d("1"))];
        let r = allocate_overhead(&OverheadInput {
            lines: &lines,
            bases: &bases,
            actual_capacity: c("10"),
            normal_capacity: None,
            method: FixedOverheadMethod::CapacityRatio,
            fixed_norm: None,
        })
        .unwrap();
        assert!(r.capacity_missing);
        assert_eq!(sum_of(&r, "rent", "p"), amount("500"));
    }

    #[test]
    fn prd2_batches_are_corrected_by_quantity() {
        // Worked example 2: A = 48 480,00 for 8 + 12 pcs → 19 392,00 / 29 088,00; planned 16 000 /
        // 24 000 → δ = +3 392,00 / +5 088,00.
        let (wh, doc1, doc2) = (Id::new(), Id::new(), Id::new());
        let art = |s: &str| Some(s.to_string());
        let mut actual = BTreeMap::new();
        for (a, v) in [
            ("m", "31200"),
            ("w", "9000"),
            ("e", "1980"),
            ("v", "2300"),
            ("f", "4000"),
        ] {
            actual.insert(art(a), amount(v));
        }
        let planned = |vals: [&str; 5]| -> BTreeMap<Sub, Amount> {
            ["m", "w", "e", "v", "f"]
                .iter()
                .zip(vals)
                .map(|(a, v)| (art(a), amount(v)))
                .collect()
        };
        let m = |s: i64| Moment::new("2026-11-10".parse().unwrap(), s);
        let outputs = [
            StockOutput {
                doc: doc1,
                moment: m(1),
                warehouse: wh,
                qty: Qty::from_int(8),
                planned: planned(["9600", "3200", "704", "800", "1696"]),
            },
            StockOutput {
                doc: doc2,
                moment: m(2),
                warehouse: wh,
                qty: Qty::from_int(12),
                planned: planned(["14400", "4800", "1056", "1200", "2544"]),
            },
        ];
        let c = correct_stock_output(&actual, &outputs).unwrap();
        let by = |a: &str| {
            c.entries
                .iter()
                .find(|(_, x, _)| x.as_deref() == Some(a))
                .map(|(_, _, v)| *v)
                .unwrap()
        };
        assert_eq!(by("m"), amount("7200"));
        assert_eq!(by("w"), amount("1000"));
        assert_eq!(by("e"), amount("220"));
        assert_eq!(by("v"), amount("300"));
        assert_eq!(by("f"), amount("-240"), "red storno");
        assert_eq!(
            c.batches,
            vec![
                (doc1, wh, m(1), amount("3392")),
                (doc2, wh, m(2), amount("5088"))
            ]
        );
    }

    #[test]
    fn two_warehouses_keep_the_ledger_equal_to_the_batches() {
        let (w1, w2) = (Id::new(), Id::new());
        let mut actual = BTreeMap::new();
        actual.insert(Some("m".to_string()), amount("100"));
        actual.insert(Some("w".to_string()), amount("50.01"));
        let m = Moment::new("2026-11-10".parse().unwrap(), 1);
        let outputs = [
            StockOutput {
                doc: Id::new(),
                moment: m,
                warehouse: w1,
                qty: Qty::from_int(1),
                planned: BTreeMap::new(),
            },
            StockOutput {
                doc: Id::new(),
                moment: m,
                warehouse: w2,
                qty: Qty::from_int(2),
                planned: BTreeMap::new(),
            },
            StockOutput {
                doc: Id::new(),
                moment: m,
                warehouse: w2,
                qty: Qty::from_int(1),
                planned: BTreeMap::new(),
            },
        ];
        let c = correct_stock_output(&actual, &outputs).unwrap();
        for w in [w1, w2] {
            let gl: Amount = c
                .entries
                .iter()
                .filter(|(x, _, _)| *x == w)
                .map(|(_, _, a)| *a)
                .sum();
            let st: Amount = c
                .batches
                .iter()
                .filter(|(_, x, _, _)| *x == w)
                .map(|(_, _, _, a)| *a)
                .sum();
            assert_eq!(gl, st);
        }
        let all: Amount = c.batches.iter().map(|(_, _, _, a)| *a).sum();
        assert_eq!(all, amount("150.01"));
    }

    #[test]
    fn prd3_boiler_house_services_by_consumers() {
        // The worked example 3, level 1: 12 000 / 3 000 / 660 by 60 / 30 / 10 Gcal.
        let mut actual = BTreeMap::new();
        actual.insert(Some("fuel".to_string()), amount("12000"));
        actual.insert(Some("salary".to_string()), amount("3000"));
        actual.insert(Some("esv".to_string()), amount("660"));
        let r = |k: &str, q: i64| ServiceRecipient {
            key: k.to_string(),
            qty: Qty::from_int(q),
            planned: BTreeMap::new(),
        };
        let got = distribute_services(&actual, &[r("A", 60), r("B", 30), r("adm", 10)]).unwrap();
        let of = |k: &str| -> Amount {
            got.iter()
                .filter(|(x, _, _)| x == k)
                .map(|(_, _, a)| *a)
                .sum()
        };
        assert_eq!(of("A"), amount("9396"));
        assert_eq!(of("B"), amount("4698"));
        assert_eq!(of("adm"), amount("1566"));
    }

    #[test]
    fn wip_is_limited_by_the_pool() {
        assert_eq!(limit_wip(amount("10"), amount("-5")), (Amount::ZERO, false));
        assert_eq!(limit_wip(amount("10"), amount("6")), (amount("6"), true));
        assert_eq!(limit_wip(amount("4"), amount("6")), (amount("4"), false));
    }
}
