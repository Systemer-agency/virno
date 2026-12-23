//! The minimum VAT base of a sale of a non-current asset (п. 188.1 ПКУ): not lower than its balance
//! (residual) value at the start of the month of the sale. The VAT on the difference is a liability
//! of the seller that is not charged to the buyer (Dt 949 Ct 643, whose credit
//! `engine::vat::liability::direct` moves to the account of the scheme in force; `vat_events`
//! `MIN_BASE`; the tax invoice of type 15 of `mod-vat`). The expense item, the event and the switch
//! of the control are those of the core service (`engine::vat::min_base`). The entry keeps its own
//! text, because the base of an asset is its residual value, not a purchase price.

use std::collections::BTreeMap;

use engine::acc;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::Kind;
use engine::vat::{self, VatEvent, VatRate, min_base};

use crate::documents::common::vat_on;
use crate::model::AssetCard;
use crate::queries::state;

/// What the minimum VAT base of a sale row needs: its rate, the minimum base, the price without VAT
/// and the asset (for the text of the entry).
pub(crate) struct Floor {
    pub rate: Option<VatRate>,
    pub floor: Amount,
    pub net: Amount,
    pub title: String,
    /// The content of the entry when it is not a sale (the return of a leased object).
    pub content: Option<String>,
}

/// The minimum base applies to an organization that is a VAT payer, as the service of the core
/// decides (`engine::vat::min_base::enabled`; one reading for goods and assets). The accounting
/// policy cannot switch it off (п. 188.1 абз. 2 ПКУ).
pub(crate) fn min_base_applies(ctx: &dyn engine::BoundedReads, org: &Id, on: Date) -> Result<bool> {
    min_base::enabled(ctx, org, on)
}

/// Minimum VAT base of an asset sale (п. 188.1 ПКУ): the asset's balance (residual) value by the
/// accounting data at the start of the month of the sale or, for an asset that came on the balance
/// during the month, its carrying amount at `now` (before the disposal).
pub(crate) fn vat_floor(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    card: &AssetCard,
    on: Date,
    now: MomentBound,
) -> Result<Amount> {
    let start = MomentBound::start_of_day(Period::of(on).first_day());
    let at = if state::usage(ctx, org, card.id, start)?.on_balance() {
        start
    } else {
        now
    };
    Ok(state::balances(ctx, org, card, at)?
        .carrying_amount()
        .max_of(Amount::ZERO))
}

/// Books the VAT on the difference between the minimum base and the price of a sale: Dt 949 Ct 643
/// per asset, the credit moved to the account of the scheme in force (`liability::direct`), and
/// `vat_events` (`min_base`) per rate.
pub(crate) fn post_min_base(
    ctx: &dyn PostingReads,
    rates: &vat::VatRates,
    set: &mut MovementSet,
    (parties, doc_type): ([Id; 2], &str),
    floors: Vec<Floor>,
) -> Result<Amount> {
    let item = ctx
        .catalog_by_code(ExpenseItem::CODE, min_base::EXPENSE_ITEM)?
        .map(|i| i.id.to_string());
    let tax = vat::liability::vat_tax_id(ctx)?;
    let mut by_rate: BTreeMap<VatRate, (Amount, Amount)> = BTreeMap::new();
    for Floor {
        rate,
        floor,
        net,
        title,
        content,
    } in floors
    {
        let Some(taxed) = rate.filter(|r| r.is_taxed()) else {
            continue;
        };
        if net >= floor {
            continue;
        }
        let base = floor - net;
        let vat = vat_on(rates, base, rate);
        if vat.is_zero() {
            continue;
        }
        // The sale itself books the liability of the minimum base on 641.
        set.entry(vat::liability::direct(
            GlEntry::between(acc::OTHER_OPERATING_EXPENSE_ITEMS.account(),  acc::TAX_LIABILITIES.account(), vat)
                .dr_subs(item.clone())
                .cr_subs(parties)
                .content(content.unwrap_or_else(|| format!(
                    "Податкові зобов'язання на різницю між балансовою вартістю і ціною продажу {title} (п. 188.1 ПКУ)"
                ))),
            tax.as_deref(),
        ));
        let e = by_rate.entry(taxed).or_default();
        e.0 += base;
        e.1 += vat;
    }
    let [cp, contract] = parties;
    let mut total = Amount::ZERO;
    for (rate, (base, vat)) in by_rate {
        total += vat;
        set.movement(
            VatEvent::out(min_base::EVENT)
                .party(cp, contract)
                .amounts(base + vat, vat)
                .rate(rates, rate.code())
                .attrs(engine::vat::attrs::VatEventAttrs {
                    vat_rate: Some(rate),
                    doc_type: Some(doc_type.to_string()),
                    base: Some(base),
                    ..Default::default()
                })
                .movement(),
        );
    }
    Ok(total)
}
