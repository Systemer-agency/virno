//! The tax credit of a period by document (lines 10.1–10.3, 11.x, 13.1, 14 of the return): the
//! items the layers of table 1 of Д2 are built from (`crate::vat_return::domain::layers`).

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::Kind as _;
use engine::typed::TypedRow;

use crate::registers::vat_invoices::REGISTER;
use crate::vat_return::domain::layers::{CreditItem, IPN_NONRESIDENT};

fn ipn_of(ctx: &dyn engine::BoundedReads, id: Option<Id>) -> Result<String> {
    Ok(match id {
        Some(id) => ctx
            .catalog_item_opt(&id)?
            .map(|i| i.data.read(engine::core_catalogs::CounterpartyData::F.ipn))
            .transpose()?
            .flatten()
            .map(|s| s.trim().to_string())
            // saturate: a counterparty that is not found (or without the ІПН) has no ІПН
            .unwrap_or_default(),
        None => String::new(),
    })
}

/// The tax credit of a period by document (lines 10.1–10.3, 11.x, 13.1, 14).
pub(super) fn credit_items(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    period: Period,
) -> Result<Vec<CreditItem>> {
    let own_ipn = ctx
        .catalog_item_of(engine::kinds::Organization::CODE, org)?
        .data
        .read(engine::core_catalogs::OrganizationData::F.ipn)?
        // saturate: an organization without the ІПН has none
        .unwrap_or_default()
        .trim()
        .to_string();
    let mut by_recorder: BTreeMap<(Moment, Id), CreditItem> = BTreeMap::new();
    let mut movements = ctx.movements(
        &MovementQuery::new(REGISTER, *org)
            .filter(DimFilter::new().eq("direction", "IN"))
            .after(MomentBound::start_of_day(period.first_day()))
            .through(MomentBound::end_of_day(period.last_day())),
    )?;
    // Type 14: the credit of the month the invoice is drawn up in (п. 198.2 ПКУ), as the return.
    movements.retain(|m| m.row.dim("basis") != Some("REVERSE_CHARGE"));
    movements
        .extend(crate::vat_return::queries::declaration::reverse_charge_credit(ctx, org, period)?);
    for m in movements {
        // saturate: the register always writes the rate; blank otherwise
        let rate = m.row.dim("rate").unwrap_or_default();
        if !crate::model::rates::TAXED_RATES.contains(&rate) {
            continue;
        }
        let vat = m.row.amount(
            crate::registers::vat_invoices::VatInvoiceRecord::F
                .vat
                .name(),
        )?;
        let vat = if m.sign < 0 { -vat } else { vat };
        if vat.is_zero() {
            continue;
        }
        let key = (m.moment, m.recorder_id);
        if let Some(e) = by_recorder.get_mut(&key) {
            e.vat += vat;
            continue;
        }
        let ipn = if m.row.dim("basis") == Some("REVERSE_CHARGE") {
            IPN_NONRESIDENT.to_string()
        } else {
            ipn_of(
                ctx,
                m.row
                    .ref_id(crate::registers::vat_invoices::VatInvoiceRecord::F.counterparty)?,
            )?
        };
        let drawn = match ctx.document_opt(&m.recorder_id)? {
            // saturate: an invoice without the supplier's date counts as drawn up on its own date
            Some(d) => Period::of(d.header.get_date("supplierDate")?.unwrap_or(d.date)),
            None => period,
        };
        by_recorder.insert(
            key,
            CreditItem {
                moment: m.moment,
                ipn: if ipn.is_empty() { own_ipn.clone() } else { ipn },
                drawn,
                vat,
            },
        );
    }
    let mut out: Vec<CreditItem> = by_recorder.into_values().collect();
    // Customs VAT of the month (lines 11.x) goes under the payer's own ІПН (unverified), as one
    // layer dated on the last day of the month.
    let customs: Amount = crate::queries::customs::customs_by_rate(
        ctx,
        org,
        Some(period.first_day()),
        period.last_day(),
    )?
    .iter()
    .map(|(_, v)| v.vat)
    .sum();
    if !customs.is_zero() {
        out.push(CreditItem {
            moment: Moment::new(period.last_day(), i64::MAX),
            ipn: own_ipn,
            drawn: period,
            vat: customs,
        });
    }
    out.sort_by_key(|i| i.moment);
    Ok(out)
}
