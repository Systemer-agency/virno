//! `engine::ports::AssetTaxCost`: the compensating VAT liabilities of п. 199.1 ПКУ of a purchase of
//! assets as a part of their initial cost (НП(С)БО 7 п. 8 — «суми непрямих податків у зв'язку з
//! придбанням (створенням) основних засобів (якщо вони не відшкодовуються підприємству)»; an
//! intangible asset — unverified). Before the commissioning — Дт 15x, it goes to the cost with the
//! commissioning; after it — Дт 10x/11x/12x and the tax cost (ПКУ пп. 138.3.1), depreciated from the
//! next month over the months left (НП(С)БО 6 п. 7, 8; the analogy with НП(С)БО 7 п. 25 —
//! unverified), of an asset written off at the commissioning (112, 117) — in the same month.

use engine::assets::FixedAsset;
use engine::ports::{AcquiredAsset, CapitalizedTax, TaxPart};
use engine::prelude::*;
use engine::typed::{Kind, Ref, RegisterRecord};

use crate::closing::depreciation::accrual::{depreciation_address, push_accrual};
use crate::documents::AssetReceipt;
use crate::documents::asset_receipt::ReceiptTables;
use crate::domain::accrual::one_off_first;
use crate::model::AssetCard;
use crate::model::groups::MNMA_HALF_SHARE;
use crate::model::policy::AssetsPolicy;
use crate::queries::state;
use crate::registers::{InUseRecord, TaxOp, TaxRecord};

/// The provider of the port [`engine::ports::AssetTaxCost`].
pub struct TaxCostPort;

impl engine::ports::AssetTaxCost for TaxCostPort {
    fn in_use_register(&self) -> &'static str {
        InUseRecord::CODE
    }

    fn acquired(
        &self,
        _ctx: &dyn engine::BoundedReads,
        doc: &Document,
    ) -> Result<Vec<AcquiredAsset>> {
        if doc.doc_type != AssetReceipt::CODE {
            return Ok(Vec::new());
        }
        Ok(doc
            .table(ReceiptTables::F.assets)?
            .into_iter()
            .filter_map(|l| {
                let vat = l.vat.filter(|v| !v.is_zero())?;
                Some(AcquiredAsset {
                    asset: l.asset,
                    rate: l.vat_rate.code().to_string(),
                    vat,
                })
            })
            .collect())
    }

    fn capitalize(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        asset: Ref<FixedAsset>,
        part: TaxPart<'_>,
    ) -> Result<Option<CapitalizedTax>> {
        let TaxPart { amount, at, .. } = part;
        let card = AssetCard::load(ctx, org, asset)?;
        let usage = state::usage(ctx, org, asset, at)?;
        let mut movements = MovementSet::new();
        // Bought and not commissioned yet, or the costs of an improvement not completed yet: they
        // go to the cost with their document (an asset held for sale or disposed of has none).
        let waits = !usage.in_use && usage.held_for_sale.is_none() && usage.disposed.is_none();
        if waits || (usage.in_use && improvement_waits(ctx, org, &card, &part)?) {
            return Ok(Some(CapitalizedTax {
                account: card.class.capital_account.account(),
                movements,
            }));
        }
        let one_off = card.accounting_one_off();
        if !usage.in_use || (!one_off && book_value(ctx, org, &card, &part)? <= card.residual) {
            return Ok(None);
        }
        let cost = TaxRecord::cost(card.id, TaxOp::AcquisitionTax, amount.abs());
        movements.movement(if amount.is_negative() {
            cost.expense()
        } else {
            cost.receipt()
        });
        let tax_one_off = card.tax_one_off();
        if one_off || tax_one_off {
            let on = day_of(at);
            let policy = AssetsPolicy::for_org(ctx, org, on)?;
            let half = MNMA_HALF_SHARE.on(ctx, on)?;
            let first = one_off_first(amount, policy.mnma_method, half);
            push_accrual(
                &mut movements,
                &ctx.chart()?,
                &card,
                &depreciation_address(ctx, &card, Period::of(on))?,
                if one_off { first } else { Amount::ZERO },
                if tax_one_off { first } else { Amount::ZERO },
                &format!(
                    "Амортизація {} (податкові зобов'язання за ст. 199 ПКУ у вартості)",
                    card.title()
                ),
            );
        }
        Ok(Some(CapitalizedTax {
            account: card.account.clone(),
            movements,
        }))
    }
}

/// The last day of the entries a bound may include.
fn day_of(at: MomentBound) -> Date {
    match at {
        MomentBound::Before(m) | MomentBound::Through(m) => m.date,
    }
}

/// The asset in use has costs of an improvement that is not completed: the capital investments
/// since it was put into use or improved last (both take the whole balance of 15x). Without the
/// rows of the writer: the balance would depend on whether they are in the books.
fn improvement_waits(
    ctx: &dyn PostingReads,
    org: &Id,
    card: &AssetCard,
    part: &TaxPart<'_>,
) -> Result<bool> {
    let capital = card.class.capital_account.account();
    let key = SubcontoKey::new(capital.code(), card.id.id());
    let mut entries = ctx.key_entries(org, &key, None, Some(day_of(part.at)))?;
    entries.retain(|e| part.at.includes(e.moment) && e.source != part.writer);
    entries.sort_by_key(|e| (e.moment, e.id));
    let mut waits = Amount::ZERO;
    for e in entries.iter().map(|e| &e.entry) {
        if e.dr == card.account && e.cr == capital {
            waits = Amount::ZERO;
        } else if e.dr == capital {
            waits += e.amount;
        } else {
            waits -= e.amount;
        }
    }
    Ok(waits.is_positive())
}

/// The book value of the asset at the part: the rows of the writer are taken from the run
/// ([`TaxPart::before`]), not from the books.
fn book_value(
    ctx: &dyn PostingReads,
    org: &Id,
    card: &AssetCard,
    part: &TaxPart<'_>,
) -> Result<Amount> {
    let key = SubcontoKey::new(card.account.code(), card.id.id());
    let written: Amount = ctx
        .key_entries(org, &key, None, Some(day_of(part.at)))?
        .iter()
        .filter(|e| part.at.includes(e.moment) && e.source == part.writer)
        .filter(|e| e.entry.dr == card.account)
        .map(|e| e.entry.amount)
        .sum();
    let asset = card.id.id().to_string();
    let made: Amount = part
        .before
        .iter()
        .filter(|e| e.dr == card.account && e.dr_sub[0].as_deref() == Some(asset.as_str()))
        .map(|e| e.amount)
        .sum();
    Ok(state::balances(ctx, org, card, part.at)?.book_value() - written + made)
}
