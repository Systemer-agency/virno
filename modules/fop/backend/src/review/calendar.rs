//! `fop.calendar`: the deadlines of the tax calendar of a ФОП for the «Потребує уваги» panel,
//! namely the unmet obligations of `fop.calendar.get` (the single tax, the military levy, ЄСВ,
//! ПДФО, the declaration). The calendar reconciles the payments itself (`PAID`, `NONE`, `PAST` are
//! not deadlines). The previous year is included too, because its debt stays overdue until it is
//! paid. No separate check of the payments of a ФОП is needed.

use engine::access::Perm;
use engine::prelude::*;
use engine::review::{Deadline, DeadlineAction, DeadlineMeta, DeadlineSource, ReviewCtx};
use serde_json::json;

use crate::queries::obligations::{Obligation, ObligationKind, ObligationStatus, calendar};

/// The code of the source.
pub const CODE: &str = "fop.calendar";

/// Who sees it: the report «Податковий календар ФОП».
const SUBJECTS: &[Perm] = &[Perm::report("fop.tax_calendar")];

/// The deadline of an unmet obligation; `None` if it is met or there is nothing to do.
pub fn deadline_of(o: &Obligation) -> Option<Deadline> {
    let Obligation {
        due,
        kind,
        label,
        period,
        tax,
        accrued,
        paid,
        balance,
        status,
        report: _,
    } = o;
    let overdue = match status {
        ObligationStatus::Overdue => true,
        ObligationStatus::Due | ObligationStatus::Pending => false,
        ObligationStatus::Paid
        | ObligationStatus::None
        | ObligationStatus::Past
        | ObligationStatus::Filed => return None,
    };
    let (action, code) = match kind {
        ObligationKind::Declaration => (DeadlineAction::File, "declaration"),
        ObligationKind::SingleTax => (DeadlineAction::Pay, "single_tax"),
        ObligationKind::MilitaryLevy => (DeadlineAction::Pay, "military_levy"),
        ObligationKind::Esv => (DeadlineAction::Pay, "esv"),
        ObligationKind::Pdfo => (DeadlineAction::Pay, "pdfo"),
    };
    let tax_code = tax.map(crate::model::taxes::FopTax::code);
    let mut d = Deadline::new(code, action, label.clone(), *due)
        .key(json!({"kind": code, "tax": tax_code, "period": period}))
        .period(period.clone())
        .details(json!({
            "tax": tax_code,
            "accrued": accrued,
            "paid": paid,
            "balance": balance,
            "status": status,
        }));
    // A payment with nothing accrued is a note until its date and no deadline after it. The core
    // applies this rule to every calendar (`run::finish_deadline`), so it is not repeated here.
    if action == DeadlineAction::Pay && !balance.is_zero() {
        d = d.amount(*balance);
    }
    if overdue {
        d = d.overdue();
    }
    Some(d)
}

/// The source `fop.calendar`.
pub struct FopCalendar;

impl DeadlineSource for FopCalendar {
    fn meta(&self) -> DeadlineMeta {
        DeadlineMeta::new(CODE, "Податковий календар ФОП", SUBJECTS)
    }

    fn list(
        &self,
        ctx: &ReviewCtx<'_>,
        org: &Id,
        _from: Date,
        to: Date,
        out: &mut Vec<Deadline>,
    ) -> Result<()> {
        let read = ctx.read();
        let year = kernel::Year::of(to);
        // The year of `to` comes first (it carries the previous year's obligations still due), then
        // the previous year, whose debt stays overdue until it is paid (the core keeps the first of
        // identical deadlines).
        let years = std::iter::once(year).chain(year.prev());
        for y in years {
            for o in calendar(&read, org, y)? {
                if let Some(d) = deadline_of(&o) {
                    out.push(d);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::taxes::FopTax;

    fn ob(kind: ObligationKind, status: ObligationStatus, period: &str) -> Obligation {
        Obligation {
            due: Date::from_ymd_opt(2026, 4, 20).unwrap(),
            kind,
            label: "ЄСВ за I квартал".into(),
            period: period.into(),
            tax: Some(FopTax::EsvSelf),
            accrued: "5707.02".parse::<Amount>().unwrap(),
            paid: Amount::from_int(1_000),
            balance: "4707.02".parse::<Amount>().unwrap(),
            status,
            report: None,
        }
    }

    /// `review_sources_complete`: every field of an obligation is in the deadline.
    #[test]
    fn every_field_of_an_obligation_is_in_the_deadline() {
        let d = deadline_of(&ob(
            ObligationKind::Esv,
            ObligationStatus::Overdue,
            "1 квартал 2026",
        ))
        .unwrap();
        let v = serde_json::to_value(&d).unwrap().to_string();
        for needle in [
            "2026-04-20",
            "esv",
            "ЄСВ за I квартал",
            "1 квартал 2026",
            "5707.02",
            "1000.00",
            "4707.02",
            "OVERDUE",
            "PAY",
        ] {
            assert!(v.contains(needle), "«{needle}» is lost: {v}");
        }
        // Paid, nothing accrued after the date, a declaration past its date or already filed: none
        // of these is a deadline.
        for s in [
            ObligationStatus::Paid,
            ObligationStatus::None,
            ObligationStatus::Past,
            ObligationStatus::Filed,
        ] {
            assert!(deadline_of(&ob(ObligationKind::Esv, s, "1 квартал 2026")).is_none());
        }
        // Two periods or two kinds make two subjects.
        let q2 = deadline_of(&ob(
            ObligationKind::Esv,
            ObligationStatus::Due,
            "2 квартал 2026",
        ))
        .unwrap();
        let tax = deadline_of(&ob(
            ObligationKind::SingleTax,
            ObligationStatus::Due,
            "1 квартал 2026",
        ))
        .unwrap();
        assert_ne!(
            serde_json::to_value(&d).unwrap()["key"],
            serde_json::to_value(&q2).unwrap()["key"]
        );
        assert_ne!(
            serde_json::to_value(&d).unwrap()["key"],
            serde_json::to_value(&tax).unwrap()["key"]
        );
    }
}
