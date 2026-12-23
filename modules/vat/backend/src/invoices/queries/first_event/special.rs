//! Events of the sales side that are not first events (п. 188.1, п. 198.5, ст. 199, п. 189.9 ПКУ).
//! Each needs a tax invoice of its own; the generator reads them with [`load_special`].

use engine::accounting::registers::vat_events::{VatDirection, VatEventKind};
use engine::prelude::*;
use engine::vat::VatRateHistory;

use super::{ContractKey, E, EVENTS};
use crate::model::rates::RATE_CODES;

/// Kind of an event that is not a first event: it needs its own tax invoice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpecialKind {
    /// The base below the purchase price (п. 188.1 ПКУ): tax invoice of type 15.
    MinBase,
    /// Use not in business activity, shortages above norms (п. 198.5 ПКУ): a consolidated tax
    /// invoice of type 13 at the end of the month.
    Conditional,
    /// A purchase used in supplies that are not an object of VAT (пп. «а» п. 198.5 ПКУ): a
    /// consolidated tax invoice of type 08, code 1 ([`crate::invoices::queries::compensating`]).
    NotObjectUse,
    /// A purchase used partly in taxable supplies (ст. 199 ПКУ): a consolidated tax invoice of
    /// type 08, code 2 ([`crate::invoices::queries::compensating`]).
    PartialUse,
    /// Goods or a non-current asset bought with tax credit and used in a supply exempt from VAT,
    /// such as a sale at the rate «Звільнено» or a free transfer to a charity (пп. «б» п. 198.5,
    /// пп. 197.1.15 ПКУ). The event is `EXEMPT_USE` (databases written by an earlier version also
    /// have the event `CONDITIONAL` with `attrs.reasonType = 09`), and it needs a consolidated tax
    /// invoice of type 09, code 1, at the end of the month.
    ExemptUse,
    /// A liquidation of a fixed asset by the decision of the payer (п. 189.9 ПКУ, the event of
    /// «Вибуття необоротних активів»). It needs a tax invoice of type 05 of its own, with the payer
    /// itself as the recipient under the conditional ІПН 400000000000 (Порядок № 1307 п. 8, 12),
    /// and goes to line 1.1 of the return. It posts no entries, because the disposal already booked
    /// the liability.
    AssetLiquidation,
}

impl SpecialKind {
    pub fn parse(s: &str) -> Option<SpecialKind> {
        match s {
            "MIN_BASE" => Some(SpecialKind::MinBase),
            "CONDITIONAL" => Some(SpecialKind::Conditional),
            crate::invoices::queries::compensating::EVENT_NOT_OBJECT => {
                Some(SpecialKind::NotObjectUse)
            }
            crate::invoices::queries::compensating::EVENT_PARTIAL => Some(SpecialKind::PartialUse),
            "ASSET_LIQUIDATION" => Some(SpecialKind::AssetLiquidation),
            c if c == VatEventKind::ExemptUse.code() => Some(SpecialKind::ExemptUse),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            SpecialKind::MinBase => "MIN_BASE",
            SpecialKind::Conditional => "CONDITIONAL",
            SpecialKind::NotObjectUse => crate::invoices::queries::compensating::EVENT_NOT_OBJECT,
            SpecialKind::PartialUse => crate::invoices::queries::compensating::EVENT_PARTIAL,
            SpecialKind::AssetLiquidation => VatEventKind::AssetLiquidation.code(),
            SpecialKind::ExemptUse => VatEventKind::ExemptUse.code(),
        }
    }
}

/// An event of [`SpecialKind`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecialEvent {
    pub key: ContractKey,
    pub recorder: Id,
    pub moment: Moment,
    pub kind: SpecialKind,
    /// Base + VAT (signed: a reversal is negative).
    pub gross: Amount,
    pub vat: Amount,
    pub rate: &'static str,
    /// The sale a reversal refers to (`attrs.sale`: a return of goods sold below the minimum
    /// base).
    pub sale: Option<Id>,
    /// A free supply (`attrs.free` of the minimum base, пп. 14.1.191, п. 188.1 ПКУ): the price is
    /// zero, so the recipient's tax invoice at the zero price goes with the tax invoice of type 15
    /// (Порядок № 1307 п. 15).
    pub free: bool,
    /// The non-current asset of the compensating liabilities of п. 198.5 ПКУ (`attrs.asset` of the
    /// documents of «Необоротні активи»). In its consolidated tax invoice, графа 2 names the tax
    /// invoices of its purchase (Порядок № 1307 п. 16 пп. 1).
    pub asset: Option<Id>,
    /// The documents of the purchase of [`Self::asset`] (`attrs.receipts`): the supplier's tax
    /// invoices are registered на підставі them.
    pub receipts: Vec<Id>,
    /// The date and number of the tax invoice of the purchase typed in the row of the source
    /// (`attrs.acquisitionInvoice`), first over [`Self::receipts`].
    pub acquisition_invoice: Option<String>,
}

/// Events of the special kinds of the sales side in a date range, in moment order.
pub fn load_special(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<SpecialEvent>> {
    let movements = ctx.movements(
        &MovementQuery::new(EVENTS, *org)
            .filter(DimFilter::new().eq(E.direction.name(), VatDirection::Out.code()))
            .after(MomentBound::start_of_day(from))
            .through(MomentBound::end_of_day(to)),
    )?;
    let mut out = Vec::new();
    let history = VatRateHistory::read(ctx)?;
    for m in movements {
        let Some(kind) = m.row.dim(E.event.name()).and_then(SpecialKind::parse) else {
            continue;
        };
        let attrs = m.attrs_as::<engine::vat::attrs::VatEventAttrs>()?;
        let kind = match kind {
            SpecialKind::Conditional
                if attrs.reason_type.as_deref()
                    == Some(engine::vat::conditional::EXEMPT_REASON) =>
            {
                SpecialKind::ExemptUse
            }
            SpecialKind::MinBase
            | SpecialKind::Conditional
            | SpecialKind::ExemptUse
            | SpecialKind::NotObjectUse
            | SpecialKind::PartialUse
            | SpecialKind::AssetLiquidation => kind,
        };
        let free = attrs.free == Some(true);
        let amount = m.row.amount(E.amount_with_vat.name())?;
        let vat = m.row.amount(E.vat_amount.name())?;
        let declared = attrs
            .vat_rate
            .and_then(|r| RATE_CODES.iter().copied().find(|c| *c == r.code()));
        let bp = m.row.int(E.rate_bp.name())?;
        let rate = match declared {
            Some(code) => code,
            None => history
                .on(m.moment.date)?
                .undeclared_code(bp, amount, vat)?,
        };
        // a reversal is negative
        let signed = |a: Amount| if m.sign < 0 { -a } else { a };
        out.push(SpecialEvent {
            key: ContractKey {
                counterparty: m.row.ref_id(E.counterparty)?,
                contract: m.row.ref_id(E.contract)?,
            },
            recorder: m.recorder_id,
            moment: m.moment,
            kind,
            gross: signed(amount),
            vat: signed(vat),
            rate,
            sale: attrs.sale,
            free,
            asset: attrs.asset,
            // saturate: an event without `receipts` names no posted receipt of the asset
            receipts: attrs.receipts.unwrap_or_default(),
            acquisition_invoice: attrs
                .acquisition_invoice
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        });
    }
    Ok(out)
}
