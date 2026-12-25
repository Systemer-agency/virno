//! The cards with 100 % of the sick pay the data of the base does not confirm (ч. 1 ст. 17 Закону
//! № 1105-XIV): earlier the card had 100 % by default, whatever the tenure. A tenure entered that
//! gives less is a warning about the employee; a tenure not entered is one calm notice about all
//! of them. The accountant answers with the tenure in the person card or with the ground in the
//! card of the employee.

use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::TypedRow;

use crate::domain::text::fmt_date;
use crate::hr::model::catalogs::employee::{EMPLOYEE, Employee, EmployeeTerms, SickPayGround};
use crate::hr::queries::card::{Employments, FULL_PERCENT, known_tenure};
use crate::hr::queries::employment::Timeline;
use crate::hr::rules::notices::HrClosingNotice as N;
use crate::payroll::{SickPercent, sick_paid_in_full};

/// How many employees the calm notice names; the next ones show when these are answered.
const NAMED: usize = 10;

pub(super) fn diagnostics(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Vec<Diagnostic>> {
    let end = period.last_day();
    let mut suspects = Vec::new();
    for emp in Employee::list(ctx, org)? {
        if emp.employment.is_contractor() || !in_full(&emp) {
            continue;
        }
        let ground = match ctx.catalog_item_opt(&emp.id)? {
            Some(item) => item.data.read(EmployeeTerms::F.sick_pay_ground)?,
            None => None,
        };
        if ground == Some(SickPayGround::Privilege)
            || !Timeline::load(ctx, org, &emp)?.employed_any(period.first_day(), end)
            || sick_paid_in_full(ctx, &emp, end)?
        {
            continue;
        }
        suspects.push((emp, ground));
    }
    if suspects.is_empty() {
        return Ok(Vec::new());
    }
    let employments = Employments::load(ctx, None)?;
    let mut out = Vec::new();
    let mut unknown = Vec::new();
    for (emp, ground) in &suspects {
        match known_tenure(ctx, &employments, emp, end)? {
            Some(t) if t.sick_percent == FULL_PERCENT => {}
            Some(t) => out.push(
                Notice::new(
                    N::SickPercentAboveTenure,
                    format!(
                        "{}: у картці 100 % допомоги по тимчасовій непрацездатності, а внесений страховий стаж на {} — {}, це {} %. Вкажіть {} %, доповніть стаж у картці фізичної особи або виберіть підставу «Пільгова категорія»",
                        emp.name,
                        fmt_date(end),
                        t.insurance.text(),
                        t.sick_percent,
                        t.sick_percent,
                    ),
                )
                .link(card(emp))
                .into(),
            ),
            None if ground.is_none() => unknown.push(emp),
            None => {}
        }
    }
    if let Some(first) = unknown.first() {
        let names: Vec<&str> = unknown
            .iter()
            .take(NAMED)
            .map(|e| e.name.as_str())
            .collect();
        let more = match unknown.len().checked_sub(NAMED) {
            Some(n) if n > 0 => format!(" та ще {n}"),
            Some(_) | None => String::new(),
        };
        out.push(
            Notice::new(
                N::SickPercentUnconfirmed,
                format!(
                    "У картці 100 % допомоги по тимчасовій непрацездатності, а страховий стаж не внесено: {}{more}. Перевірте, чи стаж понад 8 років або чи є пільгова категорія, і вкажіть «Підстава 100 %» у картці; інакше змініть відсоток",
                    names.join("; "),
                ),
            )
            .link(card(first))
            .into(),
        );
    }
    Ok(out)
}

/// Whether the card has the full sick pay.
fn in_full(emp: &Employee) -> bool {
    emp.sick_percent
        .and_then(|p| SickPercent::parse(&p.value().normalize().to_string()))
        == Some(SickPercent::Full)
}

fn card(emp: &Employee) -> Link {
    Link::Catalog {
        catalog_type: EMPLOYEE.into(),
        id: emp.id,
    }
}
