//! The ESV payer mark in the main part of the payroll tax report (рядок 08 / 09 in the editions of
//! наказ № 243 / № 39), derived from the organization's Дія Сіті residency status and its
//! `esvPayerKind` field.

use engine::prelude::*;

/// ESV payer kind of the organization in month `p` → the tag of рядок 08 (R081G3…R085G3). «Резидент
/// Дія Сіті» (рядок 085, Порядок № 4 у ред. № 243, розділ II, підрозділ 1) is derived from the
/// status `diia_city_status`, not from the field `esvPayerKind`: 085 covers the months of the
/// special ESV regime of ч. 14¹ ст. 8 Закону № 2464-VI
/// ([`crate::payroll::queries::diia::DiiaMonth::preferential`]):
///
/// * 085 starts the month after the organization acquires Дія Сіті residency; in the month of
///   acquiring it the payer is an ordinary employer (081, no warning);
/// * a resident that is also a resident of Дефенс Сіті has no special regime (Закон № 4577-IX), so
///   no 085;
/// * the month of losing the status (not a resident on the last day) has no 085 either.
///
/// The field `esvPayerKind` has no value «Резидент Дія Сіті»: the status is its only source.
pub(crate) fn payer_kind(ctx: &ReadCtx<'_>, org: &CatalogItem, p: Period) -> Result<PayerKind> {
    let regime = crate::payroll::queries::diia::month_regime(ctx, &org.id, p)?;
    if regime.is_some_and(|r| r.preferential) {
        return Ok(PayerKind::DiiaCity);
    }
    if regime.is_some() {
        // A resident without the special regime: the month of acquiring the status, Дефенс Сіті.
        return Ok(PayerKind::Employer);
    }
    use engine::core_catalogs::{EsvPayerKind, OrganizationData};
    use engine::typed::TypedRow;
    // An empty field (not chosen) is an employer, as a code off the list.
    Ok(
        match EsvPayerKind::parse(&org.data.text_at(OrganizationData::F.esv_payer_kind)?) {
            Some(EsvPayerKind::Budget) => PayerKind::Budget,
            Some(EsvPayerKind::UtogUtos) => PayerKind::UtogUtos,
            Some(EsvPayerKind::DisabledNgo) => PayerKind::DisabledNgo,
            Some(EsvPayerKind::Employer) | None => PayerKind::Employer,
        },
    )
}

/// The ESV payer mark in the main part of the payroll tax report: рядок 08 (081–085) in the edition
/// of наказ № 243 and рядок 09 (091–095) in that of наказ № 39, with the same five kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayerKind {
    /// 081 / 091: an employer.
    Employer,
    /// 082 / 092: a budget institution.
    Budget,
    /// 083 / 093: an enterprise of УТОГ / УТОС.
    UtogUtos,
    /// 084 / 094: a public organization of persons with disabilities.
    DisabledNgo,
    /// 085 / 095: a Дія Сіті resident on the preferential regime.
    DiiaCity,
}
