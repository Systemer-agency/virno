//! VAT paid at customs: line 11 of the VAT return and ΣМитн of the СЕА ПДВ limit.
//!
//! The source is the port `engine::ports::ImportVat` of the customs declarations (provider
//! `mod-trade`): one movement per declaration and VAT rate with the VAT base and VAT, whatever
//! account the customs payments were prepaid on (377, 371 or 685). Entries Dt 641 (ПДВ) Ct 377
//! made by other documents (manual operations of earlier periods) are added for continuity; the
//! entries of customs declarations themselves (`Cap::CustomsImport`) are not counted twice.

use chrono::NaiveDate;
use engine::prelude::*;

use engine::acc;
use engine::ports::ImportVat;
use engine::vat::VatRate;

use crate::invoices::documents::vat_tax;
use crate::model::sources::is_customs_import;

/// Whether the import VAT of a rate is a tax credit (line 11 of the return): 20, 14 and 7 %.
fn taxable(rate: VatRate) -> bool {
    match rate {
        VatRate::Twenty | VatRate::Fourteen | VatRate::Seven => true,
        VatRate::ZeroExport
        | VatRate::ZeroDomestic
        | VatRate::Exempt
        | VatRate::NonPayer
        | VatRate::NotObject => false,
    }
}

/// Customs VAT of a date range.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CustomsVat {
    /// VAT base: customs value + duty + excise (zero for manual entries).
    pub base: Amount,
    pub vat: Amount,
}

/// The customs VAT of an organization from `from` (inclusive; from the beginning if `None`) through
/// the end of `to`.
pub fn customs_vat(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Option<NaiveDate>,
    to: NaiveDate,
) -> Result<CustomsVat> {
    let mut out = CustomsVat::default();
    for (_, v) in customs_by_rate(ctx, org, from, to)? {
        out.base += v.base;
        out.vat += v.vat;
    }
    Ok(out)
}

/// Customs VAT by rate (`20`, `7`, `14`, in the order of their codes): lines 11.1–11.3 of the
/// VAT return. Manual entries Dt 641 Ct 377 count at the basic rate.
pub fn customs_by_rate(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Option<NaiveDate>,
    to: NaiveDate,
) -> Result<Vec<(VatRate, CustomsVat)>> {
    let mut by_rate: std::collections::BTreeMap<&'static str, (VatRate, CustomsVat)> =
        Default::default();
    fn add<'a>(
        by_rate: &'a mut std::collections::BTreeMap<&'static str, (VatRate, CustomsVat)>,
        rate: VatRate,
    ) -> &'a mut CustomsVat {
        &mut by_rate
            .entry(rate.code())
            .or_insert((rate, CustomsVat::default()))
            .1
    }
    // Takes the customs VAT of every module that provides it (`Many`); with none, there are only
    // the manual entries.
    for customs in ctx.app().contributions::<dyn ImportVat>() {
        for m in customs.item().movements(ctx, org, from, to)? {
            // The rate of the port is a code of a rate; another code is not a tax credit.
            let Some(rate) = VatRate::parse(&m.rate).filter(|r| taxable(*r)) else {
                continue;
            };
            let out = add(&mut by_rate, rate);
            out.base += m.base;
            out.vat += m.vat;
        }
    }
    for (_, vat) in manual_entries(ctx, org, from, to)? {
        add(&mut by_rate, VatRate::Twenty).vat += vat;
    }
    Ok(by_rate.into_values().collect())
}

/// Customs VAT booked without a customs declaration: entries Dt 641 (ПДВ) Ct 377 of other documents
/// (a manual operation), `(recorder, VAT)` in date order. They give line 11.1 its VAT without the
/// volume of column А, because the volume of the imported goods (customs value + duty + excise) is
/// known only from a customs declaration (Порядок № 21, розд. V п. 4 пп. 1).
pub fn manual_entries(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Option<NaiveDate>,
    to: NaiveDate,
) -> Result<Vec<(Id, Amount)>> {
    let tax = vat_tax(ctx)?.to_string();
    let entries = ctx.gl_entries(&EntryQuery {
        org: Some(*org),
        from,
        to: Some(to),
        dr: Some(acc::TAXES.code().into()),
        cr: Some(acc::OTHER_DEBTORS.code().into()),
        ..Default::default()
    })?;
    // These are the documents whose customs VAT the port already gives, with its volume (a customs
    // declaration, the payment of a correction sheet of a declaration of «Додаткові витрати на
    // придбання»): their entries are not manual ones.
    let mut ported = std::collections::BTreeSet::new();
    for customs in ctx.app().contributions::<dyn ImportVat>() {
        for m in customs.item().movements(ctx, org, from, to)? {
            ported.insert(m.recorder);
        }
    }
    let mut out = Vec::new();
    for e in entries {
        if !e.entry.dr_sub[0].as_deref().is_none_or(|s| s == tax) {
            continue;
        }
        let by_declaration = ported.contains(&e.recorder_id)
            || ctx
                .document_opt(&e.recorder_id)?
                .is_some_and(|d| is_customs_import(ctx.app(), &d.doc_type));
        if !by_declaration {
            out.push((e.recorder_id, e.entry.amount));
        }
    }
    Ok(out)
}

/// Date of the first customs VAT of an organization (customs declarations or entries Dt 641
/// Ct 377).
pub fn first_date(ctx: &dyn PostingReads, org: &Id) -> Result<Option<NaiveDate>> {
    // Takes the earliest date among the modules that provide the customs VAT (`Many`; with none,
    // there is no date).
    let mut reg: Option<NaiveDate> = None;
    for customs in ctx.app().contributions::<dyn ImportVat>() {
        if let Some(d) = customs.item().first_date(ctx, org)? {
            reg = Some(match reg {
                Some(r) => r.min(d),
                None => d,
            });
        }
    }
    let gl = ctx.first_entry_date(org, acc::TAXES.code(), acc::OTHER_DEBTORS.code())?;
    Ok(match (reg, gl) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    })
}
