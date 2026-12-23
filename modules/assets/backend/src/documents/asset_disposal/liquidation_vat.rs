//! The VAT liabilities when the payer decides to liquidate a fixed asset (ПКУ п. 189.9): «така
//! ліквідація для цілей оподаткування розглядається як постачання таких основних виробничих або
//! невиробничих засобів за звичайними цінами, але не нижче балансової вартості на момент
//! ліквідації». The norm does not apply (абз. 2) to destruction by force majeure, to liquidation
//! without the consent of the payer (a theft), or when the payer files a document on the
//! destruction, the dismantling or the conversion with the tax authority; the header field
//! `vatExemption` ([`VatExemption`]) records this.
//!
//! Who: a VAT payer on the date of the document. What: a fixed asset, that is, a tangible asset of
//! the tax groups other than 10, 11 (ПКУ пп. 14.1.138 does not count library funds and low-value
//! assets as fixed assets; an intangible asset is not one either). The base is the larger of the
//! ordinary price of the row (`liquidationPrice`) and the carrying amount at the liquidation (after
//! the depreciation of the month; for an asset held for sale, its balance on 286, the safer
//! reading). The liability is a result of the disposal (НП(С)БО 7 п. 34): Dt 976 (the account of
//! the residual value) Ct 641 (VAT), and the event `ASSET_LIQUIDATION` of `vat_events`, that is,
//! the tax invoice of type 05 with the conditional ІПН 400000000000 (Порядок № 1307, п. 8, 12; line
//! 1.1 of the return). The inventories received from the liquidation give no liabilities
//! (п. 189.10).

use engine::acc;
use engine::accounting::registers::vat_events::VatEventKind;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::Ref;
use engine::vat::{self, VatEvent, VatRate, VatRates};

use super::{DISPOSAL, DisposalLine, VatExemption};
use crate::documents::common::vat_on;
use crate::model::AssetCard;

/// The tax invoice type code of a liquidation (Порядок № 1307, п. 8).
pub const REASON_TYPE: &str = "05";
/// The conditional ІПН of the recipient in a liquidation's tax invoice (Порядок № 1307, п. 12): the
/// payer enters its own name.
pub const CONDITIONAL_IPN: &str = "400000000000";

/// Whether liquidating the card's asset is a supply of п. 189.9: only for a fixed asset, that is, a
/// tangible asset outside the groups 10, 11.
pub fn is_fixed_asset(card: &AssetCard) -> bool {
    !card.is_intangible() && !card.tax_one_off()
}

/// Whether the residual value goes to 947 «Нестачі і втрати від псування цінностей»: a shortage
/// found by a count, not a liquidation that the payer decided on.
pub fn is_shortage(residual_account: &str) -> bool {
    residual_account.starts_with(acc::SHORTAGES_AND_SPOILAGE.code())
}

/// Whether a liquidation gives liabilities: `payer` says that the organization is a VAT payer, and
/// `exemption` is the ground.
pub fn liable(payer: bool, exemption: VatExemption) -> bool {
    payer
        && match exemption {
            VatExemption::Liable => true,
            VatExemption::ForceMajeure
            | VatExemption::WithoutConsent
            | VatExemption::DismantlingDoc => false,
        }
}

/// The base and the VAT of the liquidation of a row: the base is the larger of the ordinary price
/// and the carrying amount, taxed at the rate of the row (the basic rate of the date, norm
/// `vat_rates`, when it is blank or not a percent).
pub fn base_and_vat(
    rates: &VatRates,
    line: &DisposalLine,
    carrying: Amount,
) -> Result<(Amount, Amount, VatRate)> {
    let taxed = line
        .vat_rate
        .filter(|r| rates.percent(*r).is_some_and(|p| !p.is_zero()));
    let rate = match taxed {
        Some(rate) => rate,
        // A liquidation row without a percent rate is taxed at the basic rate (п. 193.1).
        None => rates.standard()?,
    };
    // saturate: if no ordinary price is entered, the carrying amount is the base (п. 189.9 абз. 1)
    let ordinary = line.liquidation_price.unwrap_or(Amount::ZERO);
    let base = ordinary.max_of(carrying.max_of(Amount::ZERO));
    Ok((base, vat_on(rates, base, Some(rate)), rate))
}

/// Adds the entry and the event of an asset liquidation's liabilities: Dt `account` (976, with the
/// expense item of the residual value) Ct 641 and `vat_events` `ASSET_LIQUIDATION`.
pub fn post(
    ctx: &dyn PostingReads,
    rates: &VatRates,
    set: &mut MovementSet,
    (card, line): (&AssetCard, &DisposalLine),
    carrying: Amount,
    (account, item): (&str, Option<Ref<ExpenseItem>>),
) -> Result<()> {
    let (base, vat, rate) = base_and_vat(rates, line, carrying)?;
    if vat.is_zero() {
        return Ok(());
    }
    let tax = vat::liability::vat_tax_id(ctx)?;
    set.entry(vat::liability::direct(
        GlEntry::between(
            engine::typed::Account::parse(account, &ctx.chart()?)?,
            acc::TAX_LIABILITIES.account(),
            vat,
        )
        .dr_subs(item.map(|i| i.to_string()))
        .content(format!(
            "Податкові зобов'язання з ПДВ при ліквідації {} за рішенням платника (п. 189.9 ПКУ)",
            card.title()
        )),
        tax.as_deref(),
    ));
    // Records the rate, the document, the base and the details of the type 05 tax invoice, which
    // `mod-vat` reads.
    let attrs = engine::vat::attrs::VatEventAttrs {
        vat_rate: Some(rate),
        doc_type: Some(DISPOSAL.to_string()),
        base: Some(base),
        reason_type: Some(REASON_TYPE.to_string()),
        recipient_ipn: Some(CONDITIONAL_IPN.to_string()),
        asset: Some(card.id.id()),
        ..Default::default()
    };
    set.movement(
        VatEvent::out(VatEventKind::AssetLiquidation.code())
            .amounts(base + vat, vat)
            .rate(rates, rate.code())
            .attrs(attrs)
            .movement(),
    );
    Ok(())
}
