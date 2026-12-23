//! The two parts of the vacation provision: the pay and its ESV, how an amount is split
//! into them and posted, and what the entries of 471 hold of each.

use super::*;

/// The two parts of the vacation provision. One is the pay for unused days, the element «Витрати на
/// оплату праці» (814 «Оплата відпусток», ф. № 2 р. 2505). The other is the ESV on it,
/// «Відрахування на соціальні заходи» (821, р. 2510; НП(С)БО 16 п. 23, 24). The provision is a
/// single account (471), but its expense is two amounts: the ESV part carries the expense item
/// «Єдиний соціальний внесок» (`costElement` 821), so both expense schemes give the same lines
/// (class 8 by the hint, class 9 by the item).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReservePart {
    Pay,
    Esv,
}

impl ReservePart {
    pub const ALL: [ReservePart; 2] = [ReservePart::Pay, ReservePart::Esv];

    /// The code of the part's expense item, on the expense debit and on 471 (also for the 471 row
    /// of the setup wizard's opening balances).
    pub(crate) fn item(self) -> &'static str {
        match self {
            ReservePart::Pay => "salary",
            ReservePart::Esv => "esv",
        }
    }

    /// The class 8 element the expense is recorded on.
    pub(super) fn element(self) -> Class8Element {
        match self {
            ReservePart::Pay => Class8Element::Vacations,
            ReservePart::Esv => Class8Element::SocialInsurance,
        }
    }

    /// What the part is, for the text of an entry or a row.
    pub(crate) fn label(self) -> &'static str {
        match self {
            ReservePart::Pay => "оплата відпусток",
            ReservePart::Esv => "ЄСВ",
        }
    }
}

/// A provision amount broken down into its parts ([`ReservePart`]).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct ReserveSum {
    pub(super) pay: Amount,
    pub(super) esv: Amount,
}

impl ReserveSum {
    pub(super) fn total(self) -> Amount {
        self.pay + self.esv
    }

    pub(super) fn part(self, p: ReservePart) -> Amount {
        match p {
            ReservePart::Pay => self.pay,
            ReservePart::Esv => self.esv,
        }
    }

    /// `amount` split in the same proportion as the parts of `model`: the pay is computed to the
    /// kopeck and the ESV gets the rest. All of it is pay if the model is empty.
    pub(super) fn like(amount: Amount, model: ReserveSum) -> Self {
        let total = model.total();
        if total.is_zero() {
            return ReserveSum {
                pay: amount,
                esv: Amount::ZERO,
            };
        }
        let pay = Amount::new(amount.decimal() * model.pay.decimal() / total.decimal());
        ReserveSum {
            pay,
            esv: amount - pay,
        }
    }
}

impl std::ops::AddAssign for ReserveSum {
    fn add_assign(&mut self, o: Self) {
        self.pay += o.pay;
        self.esv += o.esv;
    }
}

/// Where a part of the reserve is charged: the wage place of the employees it is made for, that is,
/// the expense account, the personnel division and the values of the types of R in the cost address
/// of the wages (the provision is an expense with the same purpose as the wages, НП(С)БО 11 п. 13
/// абз. 2; Інструкція № 291, рах. 47 «Кт 47 — Дт 23, 91–94»). The expense item is not part of the
/// key, because each part of the reserve carries its own («Заробітна плата», «Єдиний соціальний
/// внесок»).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ReserveKey {
    pub(super) account: String,
    pub(super) division: Option<Id>,
    pub(super) dims: engine::analytics::Analytics,
}

impl ReserveKey {
    /// The key for the wage place `place`.
    pub(super) fn of(place: &WageDims) -> Self {
        ReserveKey {
            account: place.expense_account.clone(),
            division: place.division,
            dims: place.dims.clone(),
        }
    }

    /// The regulated key of the place: the account and the division, without the values of R. The
    /// provision is calculated and rounded by this key, so books with the types of R have the same
    /// 23 / 91–93 and 471 as books without them, to the kopeck; its split between the sets comes
    /// afterwards ([`split_sets`]).
    pub(super) fn regulated(&self) -> ReserveKey {
        ReserveKey {
            account: self.account.clone(),
            division: self.division,
            dims: engine::analytics::Analytics::new(),
        }
    }

    /// The key of an amount without a place (no employee in the need): 92, no division, no
    /// values of R.
    fn administrative() -> Self {
        ReserveKey {
            account: engine::acc::ADMINISTRATIVE_EXPENSES.code().to_string(),
            division: None,
            dims: engine::analytics::Analytics::new(),
        }
    }
}

/// The weights of the two parts for one set of values of R within its regulated key: the exact pay
/// and ESV that the set has (the month's fund, the need).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PartWeights {
    pay: Decimal,
    esv: Decimal,
}

impl PartWeights {
    /// The pay and ESV weights of a set.
    pub(super) fn new(pay: Decimal, esv: Decimal) -> Self {
        PartWeights { pay, esv }
    }
}

impl From<ReserveSum> for PartWeights {
    fn from(s: ReserveSum) -> Self {
        PartWeights {
            pay: s.pay.decimal(),
            esv: s.esv.decimal(),
        }
    }
}

/// The keys of `by_key` by their regulated key ([`ReserveKey::regulated`]), in the order of the
/// keys.
pub(super) fn by_regulated<T: Copy>(
    by_key: &BTreeMap<ReserveKey, T>,
) -> BTreeMap<ReserveKey, Vec<(ReserveKey, T)>> {
    let mut out: BTreeMap<ReserveKey, Vec<(ReserveKey, T)>> = BTreeMap::new();
    for (k, v) in by_key {
        out.entry(k.regulated()).or_default().push((k.clone(), *v));
    }
    out
}

/// Splits `sum` between `sets`, each part by that part's weights (by the totals if they are all
/// zero, equally if the totals are zero too), allocating kopecks by the largest remainder
/// (`Amount::allocate`); a single set takes everything. This is the second level of the regulated
/// split: `sum` is the amount of a regulated key and the sets are its rows by the values of R, so
/// the parts of the regulated key do not depend on the sets.
pub(super) fn split_sets(
    sum: ReserveSum,
    sets: &[(ReserveKey, PartWeights)],
) -> Vec<(ReserveKey, ReserveSum)> {
    let weights: Vec<PartWeights> = sets.iter().map(|(_, w)| *w).collect();
    sets.iter()
        .map(|(k, _)| k.clone())
        .zip(split_sum(sum, &weights))
        .collect()
}

/// One level of splitting a [`ReserveSum`] ([`split_sets`]), with the parts in the order of
/// `weights`.
fn split_sum(sum: ReserveSum, weights: &[PartWeights]) -> Vec<ReserveSum> {
    match weights {
        [] => return Vec::new(),
        [_] => return vec![sum],
        _ => {}
    }
    let share = |amount: Amount, part: fn(&PartWeights) -> Decimal| -> Vec<Amount> {
        let mut w: Vec<Decimal> = weights.iter().map(part).collect();
        if w.iter().all(|w| w.is_zero()) {
            w = weights.iter().map(|w| w.pay + w.esv).collect();
        }
        if w.iter().all(|w| w.is_zero()) {
            w = vec![Decimal::ONE; weights.len()];
        }
        Amount::allocate(amount, &w).unwrap_or_else(|_| {
            // If weights of both signs add up to zero, the first set takes the part, as
            // `split_by_weights` does.
            let mut out = vec![Amount::ZERO; weights.len()];
            out[0] = amount;
            out
        })
    };
    let pays = share(sum.pay, |w| w.pay);
    let esvs = share(sum.esv, |w| w.esv);
    pays.into_iter()
        .zip(esvs)
        .map(|(pay, esv)| ReserveSum { pay, esv })
        .collect()
}

/// [`split_sum`] weighted by the parts of the sums in `weights`: one level of [`split_parts`] and
/// the second level of [`split_over`].
fn split_by_parts(sum: ReserveSum, weights: &[ReserveSum]) -> Result<Vec<ReserveSum>> {
    let weights: Vec<PartWeights> = weights.iter().map(|w| (*w).into()).collect();
    Ok(split_sum(sum, &weights))
}

/// The keys of `needed` with their regulated keys and sums, in key order: these are the rows of the
/// regulated split (`engine::gl::split_regulated_by`).
fn rows_of(needed: &BTreeMap<ReserveKey, ReserveSum>) -> Vec<(ReserveKey, ReserveKey, ReserveSum)> {
    needed
        .iter()
        .map(|(k, s)| (k.clone(), k.regulated(), *s))
        .collect()
}

/// Splits `total` over the keys of `needed` in two levels (`engine::gl::split_regulated_by`): first
/// over the regulated keys, weighted by their needs, with each share divided in the proportion of
/// its key's parts, then each part between the sets of the key ([`split_sets`]). If there are no
/// keys, everything goes to 92 as pay.
pub(super) fn split_over(
    total: Amount,
    needed: &BTreeMap<ReserveKey, ReserveSum>,
) -> Result<Vec<(ReserveKey, ReserveSum)>> {
    if needed.is_empty() {
        return Ok(vec![(
            ReserveKey::administrative(),
            ReserveSum::like(total, ReserveSum::default()),
        )]);
    }
    let rows = rows_of(needed);
    let groups = engine::gl::regulated_groups(&rows);
    let by_needs = |total: Amount, models: &[ReserveSum]| -> Result<Vec<ReserveSum>> {
        let weights: Vec<Amount> = models.iter().map(|s| s.total()).collect();
        let shares = crate::payroll::domain::rules::split_by_weights(total, &weights);
        Ok(shares
            .into_iter()
            .zip(models)
            .map(|(share, model)| ReserveSum::like(share, *model))
            .collect())
    };
    engine::gl::split_regulated_by(total, groups, rows, by_needs, split_by_parts)
}

/// The analytics of the 471 side of a provision entry: the term «Поточне» and the part, which is
/// the expense item «Заробітна плата» (vacation pay) or «Єдиний соціальний внесок» (the ESV on it).
/// Every 471 entry the program makes names its part on 471: the accrual and the corrections (Кт
/// 471), the initial provision (Дт 441 Кт 471), the uses (Дт 471 Кт 661 for pay, Дт 471 Кт 651 for
/// ESV) and their storno above the balance. So the balance of 471 by item is what each part holds
/// ([`held`]).
pub fn reserve_side(ctx: &dyn PostingReads, part: ReservePart) -> Result<SubValues> {
    Ok(SubValues {
        term: ctx.catalog_by_code("term", "current")?.map(|c| c.id),
        expense_item: Some(seeded(ctx, ExpenseItem::CODE, part.item())?),
        ..Default::default()
    })
}

/// What 471 holds of each part of the provision ([`ReserveSum`]): the credit balance of the pay and
/// of the ESV, taken by the expense item on the 471 side of the entries ([`reserve_side`]). The
/// part is a required analytic of 471 (`engine.entry_required_subconto` rejects a manual operation
/// or an opening balance without it), so an entry without it is a defect. A storno keeps its sign.
pub(super) fn held<'a>(
    chart: &Chart,
    entries: impl Iterator<Item = &'a GlEntry>,
    items: (&str, &str),
) -> Result<ReserveSum> {
    let (pay_item, esv_item) = items;
    let at = chart
        .require(RESERVE_ACCOUNT)?
        .subconto_index(ExpenseItem::CODE)
        .ok_or_else(|| Error::internal("у рахунку 471 немає аналітики «Стаття витрат»"))?;
    let mut out = ReserveSum::default();
    for e in entries {
        let (amount, item) = if e.cr.code() == RESERVE_ACCOUNT {
            (e.amount, e.cr_sub.get(at).cloned().flatten())
        } else if e.dr.code() == RESERVE_ACCOUNT {
            (-e.amount, e.dr_sub.get(at).cloned().flatten())
        } else {
            continue;
        };
        match item.as_deref() {
            Some(i) if i == pay_item => out.pay += amount,
            Some(i) if i == esv_item => out.esv += amount,
            _ => {
                return Err(Error::internal(format!(
                    "проводка рахунку 471 «{}» без частини забезпечення (стаття «Заробітна плата» чи «Єдиний соціальний внесок»)",
                    e.content
                )));
            }
        }
    }
    Ok(out)
}

/// Splits the parts of `total` over the keys of `needed` in two levels
/// (`engine::gl::split_regulated_by`): each part over the regulated keys, weighted by that part of
/// their needs (by the totals if there is none), then between the sets of each key
/// ([`split_sets`]). If there are no keys, it goes to 92.
pub(super) fn split_parts(
    total: ReserveSum,
    needed: &BTreeMap<ReserveKey, ReserveSum>,
) -> Result<Vec<(ReserveKey, ReserveSum)>> {
    if needed.is_empty() {
        return Ok(vec![(ReserveKey::administrative(), total)]);
    }
    let rows = rows_of(needed);
    let groups = engine::gl::regulated_groups(&rows);
    engine::gl::split_regulated_by(total, groups, rows, split_by_parts, split_by_parts)
}

/// Adds the entries «Дт `key.account` Кт 471» for `sum`, one per part: the pay with the expense
/// item «Заробітна плата» and the element 814, the ESV with the item «Єдиний соціальний внесок» and
/// the element 821. The item is set on both sides (for 471, see [`reserve_side`]), and the debit
/// also carries the division and the values of R of the key (the core breaks them down on that side
/// at the write, as for wages: [`SubValues::charge`]). `content` gives the text for a part.
pub(super) fn reserve_entries(
    ctx: &dyn PostingReads,
    chart: &Chart,
    key: &ReserveKey,
    sum: ReserveSum,
    content: impl Fn(ReservePart) -> String,
    out: &mut StepOutcome,
) -> Result<()> {
    for part in ReservePart::ALL {
        let amount = sum.part(part);
        if amount.is_zero() {
            continue;
        }
        let cr = reserve_side(ctx, part)?;
        out.movements.entry(
            entry(
                chart,
                &key.account,
                &SubValues {
                    expense_item: cr.expense_item,
                    division: key.division,
                    dims: key.dims.clone(),
                    ..Default::default()
                },
                RESERVE_ACCOUNT,
                &cr,
                amount,
                content(part),
            )?
            .element(part.element()),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn key(account: &str, set: Option<Id>) -> ReserveKey {
        ReserveKey {
            account: account.to_string(),
            division: None,
            dims: engine::analytics::Analytics::of(set.map(|id| ("user.t1", id))).unwrap(),
        }
    }

    fn kop(k: i64) -> Amount {
        Amount::from_scaled(k)
    }

    /// The sums of `parts` by the regulated key.
    fn regulated(parts: &[(ReserveKey, ReserveSum)]) -> BTreeMap<ReserveKey, ReserveSum> {
        let mut out: BTreeMap<ReserveKey, ReserveSum> = BTreeMap::new();
        for (k, s) in parts {
            *out.entry(k.regulated()).or_default() += *s;
        }
        out
    }

    /// 0,04 split between 92 of three projects (needs 0,01 each) and 93 (0,02): by the regulated
    /// keys 0,024 / 0,016 → 0,02 / 0,02, as in books without projects. The largest remainder over
    /// all four rows at once would give 92 0,03 (the projects' remainders, 0,008 × 3, outweigh 93's
    /// 0,006).
    #[test]
    fn the_sets_do_not_move_a_kopeck_between_the_regulated_keys() {
        let (a, b, c) = (Id::new(), Id::new(), Id::new());
        let pay = |k: i64| ReserveSum {
            pay: kop(k),
            esv: Amount::ZERO,
        };
        let with_sets = BTreeMap::from([
            (key("92", Some(a)), pay(1)),
            (key("92", Some(b)), pay(1)),
            (key("92", Some(c)), pay(1)),
            (key("93", None), pay(2)),
        ]);
        let without = BTreeMap::from([(key("92", None), pay(3)), (key("93", None), pay(2))]);
        let total = pay(4);
        let expected = BTreeMap::from([(key("92", None), pay(2)), (key("93", None), pay(2))]);
        assert_eq!(
            regulated(&split_parts(total, &with_sets).unwrap()),
            expected
        );
        assert_eq!(regulated(&split_parts(total, &without).unwrap()), expected);
        assert_eq!(
            regulated(&split_over(kop(4), &with_sets).unwrap()),
            expected
        );
        assert_eq!(regulated(&split_over(kop(4), &without).unwrap()), expected);
    }

    /// The kopeck case of scenario `analytics/vacation-reserve-kopeck-by-regulated-key`: 3 278,70
    /// of pay and 721,31 of ESV of 92 between two projects by the parts of their funds.
    #[test]
    fn a_part_is_split_between_the_sets_by_its_own_weights() {
        let (a, b) = (Id::new(), Id::new());
        let rate = Decimal::new(122, 2);
        let fund = |k: i64| {
            let f = Decimal::new(k, 2);
            PartWeights {
                pay: f / rate,
                esv: f - f / rate,
            }
        };
        let sets = [
            (key("92", Some(a)), fund(1_000_003)),
            (key("92", Some(b)), fund(1_000_004)),
        ];
        let sum = ReserveSum {
            pay: kop(327_870),
            esv: kop(72_131),
        };
        let parts = split_sets(sum, &sets);
        assert_eq!(
            parts.iter().map(|(_, s)| *s).collect::<Vec<_>>(),
            vec![
                ReserveSum {
                    pay: kop(163_935),
                    esv: kop(36_065)
                },
                ReserveSum {
                    pay: kop(163_935),
                    esv: kop(36_066)
                },
            ]
        );
    }

    proptest! {
        /// Whatever the sets, each regulated key gets what it would get without them, both in the
        /// inventory correction (`split_parts`) and in the initial provision (`split_over`).
        #[test]
        fn the_regulated_keys_get_what_they_get_without_sets(
            rows in prop::collection::vec((0usize..3, 0usize..3, 0i64..50_000, 0i64..12_000), 1..8),
            pay in -100_000i64..100_000,
            esv in -30_000i64..30_000,
        ) {
            let accounts = ["23", "92", "93"];
            let ids = [Id::new(), Id::new(), Id::new()];
            let mut with_sets: BTreeMap<ReserveKey, ReserveSum> = BTreeMap::new();
            let mut without: BTreeMap<ReserveKey, ReserveSum> = BTreeMap::new();
            for (acc, set, p, e) in rows {
                let s = ReserveSum { pay: kop(p), esv: kop(e) };
                *with_sets.entry(key(accounts[acc], Some(ids[set]))).or_default() += s;
                *without.entry(key(accounts[acc], None)).or_default() += s;
            }
            let total = ReserveSum { pay: kop(pay), esv: kop(esv) };
            let parts = split_parts(total, &with_sets).unwrap();
            prop_assert_eq!(regulated(&parts), regulated(&split_parts(total, &without).unwrap()));
            let mut sum = ReserveSum::default();
            for (_, s) in &parts {
                sum += *s;
            }
            prop_assert_eq!(sum, total);
            prop_assert_eq!(
                regulated(&split_over(total.total(), &with_sets).unwrap()),
                regulated(&split_over(total.total(), &without).unwrap())
            );
        }
    }
}
