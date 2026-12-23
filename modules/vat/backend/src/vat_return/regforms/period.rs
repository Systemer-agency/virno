//! The reporting period of the VAT return in its file: a month, or a quarter for a ФОП that chose
//! it (п. 202.3 ПКУ, Закон № 5064-IX). Covers which periods the organization files, the month in
//! the body of a quarterly return, and reading the monthly sources over a period.

use chrono::Datelike;
use engine::prelude::*;
use engine::tax_profile::{VatPeriodKind, VatReturnPeriod};
use regforms::FormData;

/// Whether the organization files the return for `period` (for the reporting calendar). It does if
/// the return period of its VAT status that ends in the last month of `period` is of the same kind:
/// a month for a monthly payer, a quarter for a ФОП with a quarterly period (п. 202.1, 202.3 ПКУ;
/// read by the shared core reader `engine::tax_profile::vat_return_period_ending_in`). A month
/// inside the quarter is not filed. Without a VAT status for the period, the month is filed, as the
/// flag of the card decides (`filed_by_vat_payers`).
pub(super) fn files_period(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: &regforms::ReportPeriod,
) -> Result<bool> {
    let end = period.last_day();
    let wanted = match period.kind() {
        regforms::TaxPeriodKind::Month => engine::tax_profile::VatPeriodKind::Month,
        regforms::TaxPeriodKind::Quarter => engine::tax_profile::VatPeriodKind::Quarter,
        regforms::TaxPeriodKind::HalfYear
        | regforms::TaxPeriodKind::NineMonths
        | regforms::TaxPeriodKind::Year => return Ok(false),
    };
    if let Some(p) =
        engine::tax_profile::vat_return_period_ending_in(ctx, org, end.year(), end.month())?
    {
        return Ok(p.kind() == wanted);
    }
    if engine::tax_profile::vat_return_period_on(ctx, org, end)?.is_some() {
        return Ok(false);
    }
    Ok(wanted == engine::tax_profile::VatPeriodKind::Month)
}

/// The month written in the body of a quarterly return (`HZM`, which the form requires; it has no
/// quarter field): the last month of the period. The header says PERIOD_TYPE 2 (тимчасово, до нової
/// форми декларації за наказом Мінфіну).
pub(super) fn quarter_month(period: Period) -> regforms::forms::Int {
    regforms::forms::Int::from(period.month())
}

/// Every annex of a quarterly return needs the month in its body too (`HZM`, required): the last
/// month of the quarter ([`quarter_month`]).
pub(super) fn put_quarter_month(span: &VatReturnPeriod, period: Period, annexes: &mut [FormData]) {
    if span.kind() != VatPeriodKind::Quarter {
        return;
    }
    for a in annexes {
        if !a.is_set(regforms::forms::standard::HZM.name()) {
            a.put(regforms::forms::standard::HZM, quarter_month(period));
        }
    }
}

/// The items of a source read by the month, over the months of a return period (a quarter of a
/// ФОП), in order.
pub(super) fn over<T>(
    months: &[Period],
    mut f: impl FnMut(Period) -> Result<Vec<T>>,
) -> Result<Vec<T>> {
    let mut out = Vec::new();
    for p in months {
        out.extend(f(*p)?);
    }
    Ok(out)
}

/// Checks that the period requested for the file is the organization's reporting period: a quarter
/// for a monthly payer, or a month for a ФОП with a quarterly period, is rejected with an error
/// that names the period to pick (п. 202.1, 202.3 ПКУ).
pub(super) fn check_kind(
    asked: regforms::ReportPeriod,
    decl: &crate::vat_return::queries::declaration::Declaration,
) -> Result<()> {
    let asked_quarter = asked.kind() == regforms::TaxPeriodKind::Quarter;
    let is_quarter = decl.span.kind() == engine::tax_profile::VatPeriodKind::Quarter;
    if asked_quarter != is_quarter {
        return Err(Error::business(format!(
            "Звітний період з ПДВ організації за {} — {} (п. 202.1, 202.3 ПКУ): оберіть {}",
            decl.period_label,
            if is_quarter {
                "квартал"
            } else {
                "календарний місяць"
            },
            if is_quarter {
                format!("квартал {}", decl.span.key_month().year())
            } else {
                decl.span.key_month().label_ua()
            }
        )));
    }
    Ok(())
}

/// Warns about the file of a quarterly return (a provisional decision, until the new form): the
/// form F0200126 / J0200126 is monthly and no form for the quarter is approved yet, so the DPS may
/// not accept the file.
pub(super) fn warn_quarter_form(span: &VatReturnPeriod, notices: &mut Vec<engine::notice::Notice>) {
    if span.kind() == VatPeriodKind::Quarter {
        notices.push(engine::notice::Notice::new(
            crate::rules::VatNotice::QuarterReturnOnMonthlyForm,
            "Декларацію за квартал сформовано на чинній формі, розрахованій на місяць (Порядок № 21; нової форми для квартального звітного періоду ФОП ще немає): у заголовку — ознака кварталу, у полі звітного місяця — останній місяць кварталу. ДПС може такий файл не прийняти — перевірте квитанцію (тимчасове рішення, правило уточнюється)",
        ));
    }
}
