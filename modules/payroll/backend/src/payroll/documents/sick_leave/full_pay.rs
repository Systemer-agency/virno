//! Who is paid the benefit of a temporary incapacity in full regardless of the insurance tenure
//! (п. 5 і 6 ч. 1 ст. 17 Закону № 1105-XIV; до 01.01.2023 — ч. 1 ст. 24), as far as the base knows
//! it. The parent of a sick child affected by the Chornobyl catastrophe is a mark of the sick
//! leave itself (`childChernobyl`). A family of a fallen defender, a victim of the Nazi
//! persecution, a donor and the 3rd category of the Chornobyl catastrophe are kept nowhere: the
//! accountant sets 100 %, the notice of a percent by the tenure says so.

use chrono::NaiveDate;
use engine::people::person::PspKind;
use engine::prelude::*;

use crate::hr::{Employee, PersonInfo, VacationRightKind, vacation_right_rows};

/// Whether `emp` is an employee or a gig specialist of a Дія Сіті resident on `start`, the first
/// day of the incapacity: п. 6 ч. 1 and ч. 2 ст. 17 Закону № 1105-XIV — the salary the
/// contributions were paid from, regardless of the tenure. The point is in the law since
/// 14.08.2021 (Закон № 1667-IX), before the first resident, so the status needs no date of its own.
pub(crate) fn is_resident_specialist(
    ctx: &dyn engine::BoundedReads,
    emp: &Employee,
    start: NaiveDate,
) -> Result<bool> {
    let Some(org) = emp.org else {
        return Ok(false);
    };
    Ok(crate::payroll::queries::diia::is_specialist(emp)
        && ctx.tax_regime(&org, start)?.diia_city.is_some())
}

/// Whether the base shows that `emp` is paid in full regardless of the tenure on `start`:
///
/// * a specialist of a Дія Сіті resident ([`is_resident_specialist`]);
/// * a veteran of the war, an affected participant of the Революція Гідності, a rehabilitated
///   person: the right to the leave of ст. 16-2 Закону «Про відпустки», whose categories are all in
///   п. 5; a participant of hostilities abroad by the tax benefit (пп. «е» пп. 169.1.3 ПКУ);
/// * the 1st or the 2nd category of the Chornobyl catastrophe: the right to the additional leave
///   or the tax benefit (пп. «в» пп. 169.1.3 ПКУ).
pub(crate) fn full_pay(
    ctx: &dyn engine::BoundedReads,
    emp: &Employee,
    start: NaiveDate,
) -> Result<bool> {
    if is_resident_specialist(ctx, emp, start)? {
        return Ok(true);
    }
    let holds = |from: Option<NaiveDate>, to: Option<NaiveDate>| {
        from.is_none_or(|d| d <= start) && to.is_none_or(|d| start <= d)
    };
    if let Some(item) = ctx.catalog_item_opt(&emp.id)? {
        for r in vacation_right_rows(&item)? {
            let category = matches!(
                r.kind,
                Some(
                    VacationRightKind::Veteran
                        | VacationRightKind::Chornobyl1
                        | VacationRightKind::Chornobyl2
                )
            );
            if category && holds(r.from, r.to) {
                return Ok(true);
            }
        }
    }
    let of_benefit = |kind: &str| {
        matches!(
            PspKind::parse(kind),
            Some(PspKind::Chornobyl | PspKind::CombatAbroad)
        )
    };
    Ok(of_benefit(&emp.psp_kind)
        || PersonInfo::of(ctx, emp)?
            .psp_benefits
            .iter()
            .any(|b| of_benefit(&b.kind) && holds(Some(b.from), b.to)))
}
