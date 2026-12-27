//! «Перевірка обліку» for local taxes: a source for the panel «Потребує уваги» with the deadlines
//! of the local tax calendar (`localtax.calendar`), that is the returns not yet filed and the taxes
//! not yet paid (the calendar reconciles payments with the settlements register itself, so `DONE`
//! is not a deadline). The previous year counts too: its debt stays overdue until paid.

use engine::access::{Perm, ProcAction};
use engine::closing::DiagnosticTable;
use engine::prelude::*;
use engine::review::{
    Deadline, DeadlineAction, DeadlineMeta, DeadlineSource, RemarkObject, ReviewCtx,
};
use kernel::trace::Unit;
use serde_json::json;

use crate::queries::calendar::{CommunityPart, Obligation, ObligationKind, Status, calendar};

/// The code of the source.
pub const CODE: &str = "localtax.calendar";

/// Who sees it: the screen «Календар місцевих податків».
const SUBJECTS: &[Perm] = &[Perm::processor("localtax.calendarScreen", ProcAction::View)];

/// The deadline of a calendar row that is not done; `None` if it is done.
pub fn deadline_of(o: &Obligation) -> Option<Deadline> {
    let Obligation {
        key,
        kind,
        tax,
        tax_label,
        form,
        period,
        label,
        due,
        due_nominal,
        weekend,
        due_note,
        accrued,
        paid,
        balance,
        status,
        communities,
    } = o;
    let overdue = match status {
        Status::Done => return None,
        Status::Due => false,
        Status::Overdue => true,
    };
    let action = match kind {
        ObligationKind::Declaration => DeadlineAction::File,
        ObligationKind::Payment => DeadlineAction::Pay,
    };
    let code = match kind {
        ObligationKind::Declaration => "declaration",
        ObligationKind::Payment => "payment",
    };
    let mut d = Deadline::new(code, action, label.clone(), *due)
        .key(json!({"key": key}))
        .period(period.clone())
        .details(json!({
            "key": key,
            "tax": tax,
            "taxLabel": tax_label,
            "form": form,
            "dueNominal": due_nominal,
            "weekend": weekend,
            "accrued": accrued,
            "paid": paid,
            "balance": balance,
            "status": status,
        }));
    if !due_note.is_empty() {
        d = d.why(due_note.clone());
    }
    if let Some(f) = form {
        d = d.object(RemarkObject::form(f, format!("{f} — {tax_label}")));
    }
    if action == DeadlineAction::Pay && !balance.is_zero() {
        d = d.amount(*balance);
    }
    if !communities.is_empty() {
        let mut t = DiagnosticTable::new("communities", "Громади")
            .column("community", "Громада", Unit::Text)
            .column("accrued", "Нараховано", Unit::Money)
            .column("paid", "Сплачено", Unit::Money)
            .column("balance", "Залишок", Unit::Money);
        for c in communities {
            let CommunityPart {
                community,
                name,
                accrued,
                paid,
                balance,
            } = c;
            t.row(vec![
                Some(format!("{name} ({community})")),
                Some(accrued.to_string()),
                Some(paid.to_string()),
                Some(balance.to_string()),
            ]);
        }
        d = d.table(t);
    }
    if overdue {
        d = d.overdue();
    }
    Some(d)
}

/// The source `localtax.calendar`.
pub struct LocalTaxCalendar;

impl DeadlineSource for LocalTaxCalendar {
    fn meta(&self) -> DeadlineMeta {
        DeadlineMeta::new(CODE, "Календар місцевих податків", SUBJECTS)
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
        for y in std::iter::once(year).chain(year.prev()) {
            for o in calendar(&read, org, y)? {
                if let Some(d) = deadline_of(&o) {
                    out.push(d);
                }
            }
        }
        Ok(())
    }
}

/// The code of the group «Строки податку на майно, екологічного податку й рентної плати».
pub const DEADLINES_SIGNAL: &str = "localtax.deadlines";

/// The calendar deadlines as a group, for the signal «Строки податку на майно, екологічного податку
/// й рентної плати» of the «Місцеві податки» workplace, with the same lines as the panel. The
/// signal shares the source's known flaw: a legal entity's land, real estate and vehicle taxes are
/// accrued by the month closing step, so the debt of a month that is not closed is missing from the
/// panel after its deadline. The help says so.
fn deadlines_signal() -> engine::review::DeadlineSignal {
    engine::review::DeadlineSignal::new(
        DEADLINES_SIGNAL,
        "Строки податку на майно, екологічного податку й рентної плати",
        "Декларації з податку на майно (плата за землю, податок на нерухоме майно, транспортний \
         податок), екологічного податку й рентної плати за спеціальне використання води, які ще \
         не подано, і ці податки, які ще не сплачено, зі строком, що минув або настане в \
         горизонті панелі; прострочені — окремим числом. Екологічний податок і рентна плата — \
         загальнодержавні податки (ПКУ пп. 9.1.5, 9.1.6, ст. 255), податок на майно — місцевий \
         (ст. 10)",
        CODE,
        engine::platform::api::target::Target::Processor {
            code: "localtax.calendarScreen".to_string(),
            period: None,
        },
    )
    .task("Подати декларації й сплатити місцеві податки")
    .place(engine::sections::SectionRef::own(crate::model::MODULE), 20)
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.deadlines(LocalTaxCalendar);
    m.deadline_signal(deadlines_signal());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ob(key: &str, status: Status) -> Obligation {
        Obligation {
            key: key.into(),
            kind: ObligationKind::Payment,
            tax: "eco_tax".into(),
            tax_label: "Екологічний податок".into(),
            form: Some("J0302006".into()),
            period: "2026-Q1".into(),
            label: "Сплатити екологічний податок за I квартал".into(),
            due: Date::from_ymd_opt(2026, 5, 20).unwrap(),
            due_nominal: Date::from_ymd_opt(2026, 5, 19).unwrap(),
            weekend: true,
            due_note: "Перенесено з вихідного".into(),
            accrued: "1234.56".parse::<Amount>().unwrap(),
            paid: "234.56".parse::<Amount>().unwrap(),
            balance: Amount::from_int(1_000),
            status,
            communities: vec![CommunityPart {
                community: Id::from_u128(5),
                name: "Київська громада".into(),
                accrued: "1234.56".parse::<Amount>().unwrap(),
                paid: "234.56".parse::<Amount>().unwrap(),
                balance: Amount::from_int(1_000),
            }],
        }
    }

    /// `review_sources_complete`: every field of a row of the calendar is in the
    /// deadline.
    #[test]
    fn every_field_of_a_row_of_the_calendar_is_in_the_deadline() {
        let d = deadline_of(&ob("payment:eco_tax:2026-Q1", Status::Overdue)).unwrap();
        let v = serde_json::to_value(&d).unwrap().to_string();
        for needle in [
            "payment:eco_tax:2026-Q1",
            "eco_tax",
            "Екологічний податок",
            "J0302006",
            "2026-Q1",
            "Сплатити екологічний податок",
            "2026-05-20",
            "2026-05-19",
            "\"weekend\":true",
            "Перенесено з вихідного",
            "1234.56",
            "234.56",
            "1000.00",
            "Київська громада",
            &Id::from_u128(5).to_string(),
            "OVERDUE",
        ] {
            assert!(v.contains(needle), "«{needle}» is lost: {v}");
        }
        assert!(deadline_of(&ob("payment:eco_tax:2026-Q1", Status::Done)).is_none());
        let other = deadline_of(&ob("payment:eco_tax:2026-Q2", Status::Due)).unwrap();
        assert_ne!(
            serde_json::to_value(&d).unwrap()["key"],
            serde_json::to_value(&other).unwrap()["key"]
        );
    }
}
