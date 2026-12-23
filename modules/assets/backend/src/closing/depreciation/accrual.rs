//! Writes a month of depreciation: the entry Dt expense account Ct 131/132/133 with the subconto of
//! the expense account by kind, and the movement of `assets.tax_depreciation` ([`push_accrual`]).
//! The closing step writes it for every month of use; the documents that put a low-value asset into
//! use or take an asset out of use write it for their month ([`accrue_final_month`]: the closing
//! step of that month no longer sees the asset).

use engine::analytics::{Analytics, CostAddress};
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{Kind, RegisterRecord};

use crate::domain::accrual::{Balances, monthly_amounts};
use crate::model::AssetCard;
use crate::model::policy::AssetsPolicy;
use crate::queries::plan_bases::plan_bases;
use crate::queries::state;
use crate::registers::{TaxOp, TaxRecord};

/// The cost address of the depreciation of `period`: the card's address in effect for the month
/// (`expenseHistory`); a blank expense item becomes the seeded «Амортизація».
pub fn depreciation_address(
    ctx: &dyn PostingReads,
    card: &AssetCard,
    period: Period,
) -> Result<CostAddress> {
    let mut address = card.for_period(period).expense;
    if address.analytics.get(ExpenseItem::CODE).is_none()
        && let Some(item) = ExpenseItem::DEPRECIATION.find(ctx)?
    {
        address.analytics =
            Analytics::of([(ExpenseItem::CODE, item.id())])?.over(&address.analytics);
    }
    Ok(address)
}

/// Adds the movements of a depreciation accrual: Dt the account of the cost address Ct 131/132/133
/// (the account places the values of the address: its subconto, the types of the organization) and
/// the tax register.
pub fn push_accrual(
    set: &mut MovementSet,
    chart: &Chart,
    card: &AssetCard,
    address: &CostAddress,
    accounting: Amount,
    tax: Amount,
    content: &str,
) {
    if !accounting.is_zero() {
        set.entry(
            GlEntry::between(
                address.account.clone(),
                card.class.depreciation_account.account(),
                accounting,
            )
            .dr_analytics(chart, &address.analytics)
            .cr_subs([card.id])
            .content(content),
        );
    }
    if !tax.is_zero() {
        set.movement(TaxRecord::accrual(card.id, TaxOp::Accrual, tax).receipt());
    }
}

/// The last month of use of an asset: the month, the date the asset was commissioned on and
/// what the month is called in the entry text («місяць вибуття»).
#[derive(Debug, Clone, Copy)]
pub struct FinalMonth<'a> {
    pub period: Period,
    pub commissioned_on: Date,
    pub note: &'a str,
}

/// Accrues the depreciation of the last month of use in the document that takes the asset out of
/// use (disposal, reclassification to held for sale), because the closing step of that month no
/// longer sees the asset. `b` is updated with the accrued amounts.
pub fn accrue_final_month(
    ctx: &dyn PostingReads,
    (org, at): (&Id, MomentBound),
    set: &mut MovementSet,
    card: &AssetCard,
    month: FinalMonth<'_>,
    b: &mut Balances,
) -> Result<()> {
    let FinalMonth {
        period,
        commissioned_on,
        note,
    } = month;
    // Natural resources (114) are not depreciated (НП(С)БО 7 п. 22).
    if crate::model::groups::not_depreciated(card.account.code()) {
        return Ok(());
    }
    let output = state::cumulative_output(ctx, org, card.id, at)?;
    let basis = AssetsPolicy::for_org(ctx, org, period.last_day())?.year_basis;
    let bases = plan_bases(ctx, org, card, commissioned_on, period, at)?;
    let (_, accounting, tax) =
        monthly_amounts(card, commissioned_on, period, b, output, basis, &bases);
    push_accrual(
        set,
        &ctx.chart()?,
        card,
        &depreciation_address(ctx, card, period)?,
        accounting,
        tax,
        &format!(
            "Амортизація {} за {} ({note})",
            card.title(),
            period.label_ua()
        ),
    );
    b.accumulated += accounting;
    b.tax_accumulated += tax;
    Ok(())
}
