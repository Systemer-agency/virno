//! The share of an asset's carrying amount that was bought with the right to the tax credit. It is
//! the base of the liabilities of п. 198.5 ПКУ for an asset bought before the registration as a VAT
//! payer and improved after it with the credit (the accepted reading: «нараховувати компенсуючі
//! ПДВ-зобов'язання лише щодо тієї частини необоротного активу, за якою був сформований податковий
//! кредит, тобто щодо капіталізованого поліпшення»). The base is the residual value at the start of
//! the month of the operation (п. 189.1 ПКУ) × the share. The Tax Code does not name a share of a
//! value, so this is a systemic reading of п. 198.3, 198.5 and 189.1, and the documents warn that
//! an audit may take the whole residual value (ЗІР 101.16 № 42274, a position of the tax service,
//! not a norm).
//!
//! **The share by the history of the asset** (the rule for several improvements is
//! **(unverified)**): 0 for an asset bought without the right to the credit; after an improvement
//! with the credit `share' = (share × residual before + improvement with credit) / residual after`,
//! where the residual after is the carrying amount at the end of the month of the improvement (with
//! its depreciation) and the residual before is that amount less the improvements of the month. An
//! asset bought with the right to the credit gives the whole residual value, so no share is
//! proposed.
//!
//! **An improvement with the credit** is the part of the improvement (`assets.improvement`, Dt 10x
//! Ct 15x) that came by «Надходження необоротних активів» of the asset dated after its purchase,
//! while the organization was a VAT payer, with VAT (the tax credit of п. 198.3). The
//! organization's own capital costs (materials, wages) are taken as without the credit: the program
//! does not trace their purchases, so the accountant corrects the share in the row.

use std::collections::BTreeMap;

use engine::prelude::*;
use kernel::{Exact, Percent, Rounding, Share};

use super::compensating::{bought_before_registration, posted_naming, receipts_of};
use crate::documents::asset_improvement::{IMPROVEMENT, ImprovementTables};
use crate::documents::asset_receipt::ReceiptTables;
use crate::model::AssetCard;
use crate::queries::state;

/// One month with improvements of the asset: its carrying amount at the end of the month (with the
/// improvements and the depreciation of the month), the improvements and their part with the
/// tax credit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImprovedMonth {
    pub residual_after: Amount,
    pub improved: Amount,
    pub credited: Amount,
}

/// The share after the improvements of `months`, applied in their order from `start`:
/// `share' = (share × (residual_after − improved) + credited) / residual_after`. A month whose
/// carrying amount is not positive (a fully depreciated asset) keeps the share. The credited part
/// never exceeds the improvement, nor the share the whole.
pub fn fold_share(start: Share, months: &[ImprovedMonth]) -> Share {
    months.iter().fold(start, |share, m| {
        if !m.residual_after.is_positive() {
            return share;
        }
        let before = (m.residual_after - m.improved).max_of(Amount::ZERO);
        let credited = m.credited.min_of(m.improved).max_of(Amount::ZERO);
        let part = before.exact() * share + credited.exact();
        match Share::of(part, m.residual_after.exact()) {
            Some(Ok(next)) => next,
            // Above the whole: the improvements of the month exceed the carrying amount.
            Some(Err(_)) => Share::WHOLE,
            None => share,
        }
    })
}

/// The share as the percent kept in the row: two digits after the comma, rounded half away from
/// zero (`33,33 %`), as the engine writes the percent of a share. A base of 1 500 000,00 moves by
/// less than 75,00 (the liabilities by less than 15,00), and the accountant may correct it.
pub fn to_percent(share: Share) -> Percent {
    Percent::new(
        Exact::new(share.percent_value())
            .round(Rounding::Kopeck)
            .decimal(),
    )
}

/// The share with the tax credit of `card` proposed for an operation on `date`: `Some` only for an
/// asset bought before the registration as a VAT payer ([`bought_before_registration`]) and
/// improved after it with the credit, counting the improvements dated before the month of `date`
/// (the base is the residual value at the start of that month, п. 189.1 ПКУ). `None` if there is no
/// such improvement (or the history is different): the row keeps its other meanings.
pub fn improved_share(
    ctx: &dyn BoundedReads,
    org: &Id,
    card: &AssetCard,
    date: Date,
) -> Result<Option<Percent>> {
    let asset = card.id;
    let Some(bought) = bought_before_registration(ctx, org, asset)? else {
        return Ok(None);
    };
    let month_start = Period::of(date).first_day();
    let Some(last) = month_start.pred_opt() else {
        return Ok(None);
    };
    // The receipts after the purchase with the credit: (date, the amount without VAT).
    let mut credited: Vec<(Date, Amount)> = Vec::new();
    for d in receipts_of(ctx, org, asset)? {
        if d.date <= bought || d.date > last || !ctx.is_vat_payer(org, d.date)? {
            continue;
        }
        let amount: Amount = d
            .table(ReceiptTables::F.assets)?
            .iter()
            .filter(|l| l.asset == asset)
            .filter(|l| l.vat_rate.is_taxed() && l.vat.is_some_and(Amount::is_positive))
            .map(|l| l.amount)
            .sum();
        if amount.is_positive() {
            credited.push((d.date, amount));
        }
    }
    if credited.is_empty() {
        return Ok(None);
    }
    let improvements = posted_naming(ctx, org, asset, IMPROVEMENT)?;
    // By month: (the improvements, their part with the credit).
    let mut months: BTreeMap<Period, (Amount, Amount)> = BTreeMap::new();
    let mut since = bought;
    for d in improvements {
        if d.date > last {
            continue;
        }
        let improved: Amount = d
            .table(ImprovementTables::F.assets)?
            .iter()
            .filter(|l| l.asset == asset)
            .filter_map(|l| l.amount)
            .sum();
        if !improved.is_positive() {
            continue;
        }
        // The capital costs with the credit received since the previous improvement.
        let with_credit: Amount = credited
            .iter()
            .filter(|(on, _)| *on > since && *on <= d.date)
            .map(|(_, a)| *a)
            .sum();
        since = d.date;
        let m = months.entry(Period::of(d.date)).or_default();
        m.0 += improved;
        m.1 += with_credit.min_of(improved);
    }
    let mut steps = Vec::with_capacity(months.len());
    for (period, (improved, credited)) in months {
        let end = MomentBound::end_of_day(period.last_day());
        steps.push(ImprovedMonth {
            residual_after: state::balances(ctx, org, card, end)?.carrying_amount(),
            improved,
            credited,
        });
    }
    let share = to_percent(fold_share(Share::ZERO, &steps));
    Ok((!share.is_zero()).then_some(share))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uah(v: i64) -> Amount {
        Amount::from_int(v)
    }

    fn month(residual_after: i64, improved: i64, credited: i64) -> ImprovedMonth {
        ImprovedMonth {
            residual_after: uah(residual_after),
            improved: uah(improved),
            credited: uah(credited),
        }
    }

    #[test]
    fn the_worked_example_gives_ten_percent() {
        // 1 404 000,00 without the credit + 156 000,00 with it = 1 560 000,00
        let share = to_percent(fold_share(
            Share::ZERO,
            &[month(1_560_000, 156_000, 156_000)],
        ));
        assert_eq!(share, Percent::from_int(10));
        assert_eq!(
            uah(1_475_500).percent(share, Rounding::Kopeck),
            uah(147_550)
        );
    }

    #[test]
    fn a_second_improvement_weighs_the_share_by_the_residual_value() {
        // The first improvement: 0 × 90 000 + 10 000 over 100 000 = 10 %. The second, a year later,
        // with a residual of 80 000 before it: (0,1 × 80 000 + 20 000) / 100 000 = 28 %.
        let share = fold_share(
            Share::ZERO,
            &[
                month(100_000, 10_000, 10_000),
                month(100_000, 20_000, 20_000),
            ],
        );
        assert_eq!(to_percent(share), Percent::from_int(28));
    }

    #[test]
    fn an_improvement_without_the_credit_dilutes_the_share() {
        // (0,5 × 60 000 + 0) / 100 000 = 30 %
        let share = fold_share(Share::percent(50, 0), &[month(100_000, 40_000, 0)]);
        assert_eq!(to_percent(share), Percent::from_int(30));
    }

    #[test]
    fn the_credited_part_never_exceeds_the_improvement_nor_the_whole() {
        let share = fold_share(Share::ZERO, &[month(50_000, 10_000, 90_000)]);
        assert_eq!(to_percent(share), Percent::from_int(20));
        let kept = fold_share(Share::percent(30, 0), &[month(0, 10_000, 10_000)]);
        assert_eq!(kept, Share::percent(30, 0));
        let whole = fold_share(Share::ZERO, &[month(5_000, 10_000, 10_000)]);
        assert_eq!(whole, Share::WHOLE);
    }

    #[test]
    fn a_share_of_a_third_keeps_two_digits_of_the_percent() {
        let share = fold_share(Share::ZERO, &[month(300_000, 100_000, 100_000)]);
        assert_eq!(to_percent(share), "33.33".parse::<Percent>().unwrap());
    }
}
