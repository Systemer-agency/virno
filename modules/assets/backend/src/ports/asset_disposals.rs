//! `engine::ports::AssetDisposals`: the disposal of an asset in use by a document of another
//! module, namely the return of a finance lease object to the lessor (`finance.lease_return`). It
//! takes the same steps as a liquidation in «Вибуття необоротних активів»
//! ([`crate::documents::asset_disposal`]): the depreciation of the month of the disposal (П(С)БО 7
//! п. 29) and the rest of a low-value asset, Дт 13x Кт 10x for the accumulated depreciation, Дт 976
//! Кт 10x for the residual value, the end of a suspension, and the registers of usage and of tax
//! accounting (the residual value and the tax residual value of the disposed asset make the
//! differences of пп. 138.1, 138.2 ПКУ, through the port `AssetTaxes`).
//!
//! The VAT of the return (ПКУ пп. «а» пп. 14.1.191: a supply of goods, норма пряма): the caller
//! books the VAT on the price of the supply (`price`). The base is not lower than the residual
//! value at the start of the month of the return (п. 188.1 абз. 2), so the excess of that value
//! over the price is the minimum base of a sale: Дт 949 Кт 641, the event `MIN_BASE` of
//! `vat_events` (the tax invoice of type 15 of `mod-vat`), for an organization that is a VAT payer
//! on the date.

use engine::kinds::ExpenseItem;
use engine::ports::{AssetDisposalRequest, DisposedAsset};
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

use crate::documents::asset_disposal::min_base::{
    Floor, min_base_applies, post_min_base, vat_floor,
};
use crate::documents::asset_disposal::posting::depreciate_last_month;
use crate::documents::common::end_suspension;
use crate::model::AssetCard;
use crate::queries::state;
use crate::registers::{InUseRecord, TaxRecord};

/// The provider of the port [`engine::ports::AssetDisposals`].
pub struct DisposalsPort;

impl engine::ports::AssetDisposals for DisposalsPort {
    fn in_use(
        &self,
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        asset: Ref<engine::assets::FixedAsset>,
        at: MomentBound,
    ) -> Result<bool> {
        Ok(state::usage(ctx, org, asset, at)?.in_use)
    }

    fn dispose(
        &self,
        ctx: &PostingCtx<'_>,
        doc: &Document,
        set: &mut MovementSet,
        req: &AssetDisposalRequest,
        field: &str,
    ) -> Result<DisposedAsset> {
        let org = ctx.org();
        let asset = Ref::new(req.asset);
        let card =
            AssetCard::load(ctx, &org, asset).map_err(|e| Error::field(field, e.to_string()))?;
        let usage = state::usage(ctx, &org, asset, ctx.at())?;
        let (true, Some(commissioned_on)) = (usage.in_use, usage.commissioned_on) else {
            return Err(Error::field(
                field,
                format!(
                    "{} не перебуває в експлуатації (не введений, утримується для продажу або вже вибув)",
                    card.title()
                ),
            ));
        };
        // The minimum VAT base: the residual value at the start of the month (п. 188.1 абз. 2).
        let floor = match req.supply_to {
            Some(_) if min_base_applies(ctx, &org, doc.date)? => {
                Some(vat_floor(ctx, &org, &card, doc.date, ctx.at())?)
            }
            Some(_) | None => None,
        };
        let mut b = state::balances(ctx, &org, &card, ctx.at())?;
        depreciate_last_month(
            ctx,
            set,
            &card,
            commissioned_on,
            Period::of(doc.date),
            true,
            &mut b,
        )?;
        let what = &req.what;
        set.entry(
            GlEntry::between(
                card.class.depreciation_account.account(),
                card.account.clone(),
                b.accumulated,
            )
            .dr_subs([card.id])
            .cr_subs([card.id])
            .content(format!("Списання зносу: {what} {}", card.title())),
        );
        let item = ExpenseItem::ASSET_DISPOSAL.find(ctx)?;
        set.entry(
            GlEntry::between(
                engine::typed::Account::parse(&req.residual_account, &ctx.chart()?)?,
                card.account.clone(),
                b.book_value(),
            )
            .dr_subs(item.map(|i| i.to_string()))
            .cr_subs([card.id])
            .content(format!(
                "Списання залишкової вартості: {what} {}",
                card.title()
            )),
        );
        end_suspension(ctx, &org, card.id, ctx.at(), set)?;
        set.movement(InUseRecord::one(card.id).expense());
        set.movement(TaxRecord::written_off(card.id, b.tax_cost, b.tax_accumulated).expense());
        let vat = match (req.supply_to, floor) {
            (Some(parties), Some(floor)) => {
                let rates = engine::vat::VatRates::on(ctx, doc.date)?;
                post_min_base(
                    ctx,
                    &rates,
                    set,
                    (parties, &doc.doc_type),
                    vec![Floor {
                        // The basic rate of the date (п. 193.1).
                        rate: Some(rates.standard()?),
                        floor,
                        net: req.price,
                        title: card.title(),
                        content: Some(format!(
                            "Податкові зобов'язання з ПДВ на різницю між залишковою вартістю на початок місяця і вартістю повернення: {what} {} (пп. «а» пп. 14.1.191, п. 188.1 ПКУ)",
                            card.title()
                        )),
                    }],
                )?
            }
            (Some(_), None) | (None, _) => Amount::ZERO,
        };
        Ok(DisposedAsset {
            accumulated: b.accumulated,
            residual: b.book_value(),
            vat,
        })
    }
}
