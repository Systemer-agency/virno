//! What the month's books still lack for the preliminary assessment of the Дія Сіті requirements
//! (`payroll.diiaCityCompliance.preview`). The requirement of 1 200 € is assessed by the
//! preferential accruals of the month, so a specialist on the staff without an accrual yet, or a
//! gig contract in force without an act dated in the month, will change the figures once the
//! accountant posts them. The closing step does the assessment itself
//! ([`crate::payroll::closing::diia_city_check::DiiaCityCheck::assess`]); this only names the gaps.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::typed::TypedRow;

use crate::hr::{Employee, EmploymentType};
use crate::payroll::queries::diia::preferential_pay;
use crate::payroll::{GPH_CONTRACT, GphContractData, GphContractKind};

/// The names shown in a message; the rest are counted.
const NAMES_SHOWN: usize = 5;

/// «А, Б, В та ще 2».
fn names(list: &[String]) -> String {
    let shown = list
        .iter()
        .take(NAMES_SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    match list.len().checked_sub(NAMES_SHOWN) {
        Some(rest) if rest > 0 => format!("{shown} та ще {rest}"),
        _ => shown,
    }
}

/// The gaps of month `p` for the preliminary assessment, as messages for the accountant. They are
/// the specialists on the staff employed in the month who have no preferential accrual in it, and
/// the gig contracts in force in the month whose specialist has no act (no preferential accrual) in
/// it. Empty when every specialist of the month has an accrual.
pub fn missing(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<Vec<String>> {
    let accrued: BTreeSet<String> =
        preferential_pay(ctx, org, p.last_day(), None, &[], &mut |m| Ok(m == p))?
            .into_keys()
            .collect();
    let mut staff: BTreeMap<String, String> = BTreeMap::new();
    let mut gig: BTreeMap<Id, Employee> = BTreeMap::new();
    for e in Employee::list(ctx, org)? {
        match e.employment {
            EmploymentType::Gig => {
                gig.insert(e.id, e);
            }
            // A civil-law contractor is not a specialist (ПКУ пп. 14.1.283).
            EmploymentType::Gph => {}
            EmploymentType::Main
            | EmploymentType::InternalCombo
            | EmploymentType::ExternalCombo => {
                let key = e.person_key();
                if !accrued.contains(&key)
                    && crate::hr::Timeline::load(ctx, org, &e)?
                        .employed_any(p.first_day(), p.last_day())
                {
                    staff.entry(key).or_insert(e.name);
                }
            }
        }
    }
    let mut out = Vec::new();
    if !staff.is_empty() {
        let list: Vec<String> = staff.into_values().collect();
        out.push(format!(
            "Пільгових нарахувань за {} ще немає (працівників — {}): {}. Після нарахування зарплати місяця оцінка зміниться.",
            p.label_ua(),
            list.len(),
            names(&list)
        ));
    }
    if !gig.is_empty() && ctx.app().catalog_meta(GPH_CONTRACT).is_some() {
        let f = GphContractData::F;
        let mut contracts = Vec::new();
        for c in ctx.catalog_items(GPH_CONTRACT, Some(org))? {
            if c.is_group || c.data.read(f.kind)? != Some(GphContractKind::Gig) {
                continue;
            }
            let Some(emp) = c.data.read(f.employee)?.and_then(|e| gig.get(&e.id())) else {
                continue;
            };
            let (Some(from), Some(to)) = (c.data.read(f.from)?, c.data.read(f.to)?) else {
                continue;
            };
            if from <= p.last_day() && to >= p.first_day() && !accrued.contains(&emp.person_key()) {
                contracts.push(format!("{} ({})", c.name, emp.name));
            }
        }
        if !contracts.is_empty() {
            out.push(format!(
                "Гіг-контракти діють, а акта за {} ще немає: {}. Винагороду за актом оцінка врахує після його проведення.",
                p.label_ua(),
                names(&contracts)
            ));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_counts_the_rest() {
        let list: Vec<String> = (1..=7).map(|i| format!("П{i}")).collect();
        assert_eq!(names(&list), "П1, П2, П3, П4, П5 та ще 2");
        assert_eq!(names(&list[..2]), "П1, П2");
    }
}
