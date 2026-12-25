//! «Перевірка обліку» for VAT: the source of the ЄРПН registration deadlines of tax invoices and
//! adjustments (`vat.registration_deadlines`) for the panel «Потребує уваги». It has the same lines
//! as `vat.deadline.list` (`StatusLine`), for the documents not registered. A passed deadline stays
//! on the panel until the last day of the registration by the norm (`vat.reg_max_days` from the
//! date of the tax invoice; for an adjustment, of the tax invoice it adjusts, also when the buyer
//! registers it, п. 192.1 абз. 2 ПКУ). After that day the document cannot be registered, and the
//! rules of the registration in time keep the remark on the screen «Перевірка обліку».

use engine::access::{Perm, ProcAction};
use engine::prelude::*;
use engine::review::{
    Deadline, DeadlineAction, DeadlineMeta, DeadlineSource, RemarkObject, ReviewCtx,
};
use serde_json::json;

use crate::invoices::registers::erpn::penalty::scale_note;
use crate::invoices::registers::erpn::simulator::{
    StatusLine, final_registration_day, status_line,
};
use crate::invoices::registers::erpn::{self, ErpnStatus};
use crate::model::norms::MAX_DAYS;

pub mod signals;

/// The code of the source.
pub const CODE: &str = "vat.registration_deadlines";

/// Who sees it: the processor «Строки реєстрації».
const SUBJECTS: &[Perm] = &[Perm::processor("vat.deadline.list", ProcAction::View)];

/// The deadline of an unregistered line; `None` if it is registered. `ends` is the last day of the
/// registration by the norm.
pub fn deadline_of(l: &StatusLine, ends: Option<Date>) -> Option<Deadline> {
    let StatusLine {
        doc_id,
        doc_type,
        type_label,
        kind,
        number,
        date,
        posted,
        counterparty,
        counterparty_repr,
        total,
        vat,
        // The deadline names the document and its VAT as entered, not the change of the period.
        signed_total: _,
        signed_vat: _,
        status,
        status_label,
        reason,
        deadline,
        buyer_registers,
        days_left,
        days_late,
        penalty,
        penalty_by_scale,
        reg_number,
        registered_at,
        external,
        deadline_basis,
        penalty_basis,
        // Named in the reason below ([`scale_note`]).
        scale_basis: _,
    } = l;
    if *status == ErpnStatus::Registered {
        return None;
    }
    let title = format!("{type_label} № {number} від {}", date.format("%d.%m.%Y"));
    let mut d = Deadline::new(
        doc_type,
        DeadlineAction::Register,
        format!("Зареєструвати в ЄРПН: {title} — {status_label}"),
        *deadline,
    )
    .key(json!({"document": doc_id}))
    .object(RemarkObject::document(*doc_id, title))
    .link(Link::Document { id: *doc_id })
    .amount(*vat)
    .details(json!({
        "type": doc_type,
        "kind": kind,
        "number": number,
        "date": date,
        "posted": posted,
        "counterparty": counterparty,
        "counterparty$": counterparty_repr,
        "total": total,
        "vat": vat,
        "status": status,
        "statusLabel": status_label,
        "buyerRegisters": buyer_registers,
        "daysLeft": days_left,
        "daysLate": days_late,
        "penalty": penalty,
        "penaltyByScale": penalty_by_scale,
        "regNumber": reg_number,
        "registeredAt": registered_at,
        "external": external,
    }));
    let mut why = Vec::new();
    if let Some(r) = reason {
        why.push(r.clone());
    }
    // The norm of the deadline and the paragraph of the penalty are the articles of the versions
    // the deadline and the rate are read from (under martial law the penalty is from п. 90 підрозд.
    // 2 розд. XX ПКУ, not from п. 120-1.1).
    if let Some(b) = deadline_basis {
        let who = if *buyer_registers {
            " покупцем"
        } else {
            ""
        };
        why.push(format!("Строк реєстрації{who} — {b}"));
    }
    if !penalty.is_zero() {
        // This is the paragraph of the rate record; a scale without one names none.
        let basis = match penalty_basis.as_deref() {
            Some(b) => format!(" ({b})"),
            None => String::new(),
        };
        why.push(format!(
            "Штраф за реєстрацію з порушенням строку на сьогодні — {} грн{basis}{}",
            engine::format::amount(*penalty),
            scale_note(l)
        ));
    }
    if !why.is_empty() {
        d = d.why(why.join(". "));
    }
    let mut fix = Vec::new();
    if !posted {
        fix.push("Проведіть документ і зареєструйте його в ЄРПН");
    }
    if *buyer_registers {
        fix.push("Коригування, що зменшує зобов'язання, реєструє покупець: нагадайте йому");
    }
    if !fix.is_empty() {
        d = d.fix(fix.join(". "));
    }
    if let Some(e) = ends {
        d = d.ends(e);
    }
    Some(d)
}

/// The norms the source reads.
const NORMS: &[engine::norms::NormDef] = &[MAX_DAYS.def()];

/// The source `vat.registration_deadlines`.
pub struct RegistrationDeadlines;

impl DeadlineSource for RegistrationDeadlines {
    fn meta(&self) -> DeadlineMeta {
        DeadlineMeta::new(CODE, "Строки реєстрації ПН / РК", SUBJECTS).norms(NORMS)
    }

    fn list(
        &self,
        ctx: &ReviewCtx<'_>,
        org: &Id,
        _from: Date,
        to: Date,
        out: &mut Vec<Deadline>,
    ) -> Result<()> {
        for (line, ends) in open_lines(ctx, org, to)? {
            if let Some(d) = deadline_of(&line, ends) {
                out.push(d);
            }
        }
        Ok(())
    }
}

/// The lines of the posted documents issued up to `to` that are not registered and whose last day
/// of the registration by the norm has not passed on the business date, with that day (`None` if
/// there is no limit). The source `vat.registration_deadlines` and the signals «ПН і РК не
/// зареєстровано» and «Реєстрацію зупинено» read them.
///
/// The cost is O(the documents not registered), by the state index `(org_id, status)`
/// ([`erpn::unregistered`]). The posting of a tax invoice or an adjustment writes its state «не
/// подано» ([`erpn::keep_in_step`]), so every posted document has a state row, and the registered
/// ones (nearly all of the three years of the window) are not read at all. A draft is not a
/// document of the books (Закон № 996-XIV ст. 9 ч. 1): it is not here until it is posted, and an
/// unposted or marked document drops out (a document not accepted keeps its receipt state when it
/// is unposted to be fixed, and waits to be posted again).
pub(crate) fn open_lines(
    ctx: &ReviewCtx<'_>,
    org: &Id,
    to: Date,
) -> Result<Vec<(StatusLine, Option<Date>)>> {
    let read = ctx.read();
    let today = ctx.today();
    // The last day of the registration counts from the date of the tax invoice, for an adjustment
    // from that of the tax invoice it adjusts (п. 192.1 абз. 2 ПКУ: «пізніше 1095 календарних днів
    // з дати складання податкової накладної, до якої складений такий розрахунок коригування»). An
    // adjustment is never older than its tax invoice, so a window by the date of the document keeps
    // every document whose last day has not passed: the documents from the month before today minus
    // the norm as of today (without the norm, all of them). The rest is decided per document by the
    // same last day.
    let since = match MAX_DAYS.on(&read, today)? {
        Some(n) => match today.checked_sub_signed(chrono::Duration::days(n.get())) {
            Some(d) => kernel::Period::of(d).prev().first_day(),
            None => Date::MIN,
        },
        None => Date::MIN,
    };
    let mut docs = Vec::new();
    for (id, _) in erpn::unregistered(&read, org)? {
        let Some(doc) = read.document_opt(&id)? else {
            continue;
        };
        if !doc.is_posted() || doc.deletion_mark || doc.date < since || doc.date > to {
            continue;
        }
        docs.push(doc);
    }
    // In the order of the moments, as the journal.
    docs.sort_by_key(|d| (d.date, d.seq));
    let mut out = Vec::new();
    for doc in docs {
        // This is the module's single function for it, which the declaration and the controls use
        // too; the open end of time means there is no limit on the date.
        let (last, _) = final_registration_day(&read, &doc)?;
        if last < today {
            continue;
        }
        let ends = (last != kernel::dates::OPEN_END).then_some(last);
        out.push((status_line(&read, &doc, today)?, ends));
    }
    Ok(out)
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.deadlines(RegistrationDeadlines);
    signals::register(m);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(doc: u128, status: ErpnStatus) -> StatusLine {
        StatusLine {
            doc_id: Id::from_u128(doc),
            doc_type: "vat.tax_adjustment".into(),
            type_label: "Розрахунок коригування".into(),
            kind: Some(crate::model::codes::AdjustmentKind::Decrease),
            number: "РК-000007".into(),
            date: Date::from_ymd_opt(2026, 10, 12).unwrap(),
            posted: false,
            counterparty: Some(Id::from_u128(9)),
            counterparty_repr: "ТОВ «Покупець»".into(),
            total: Amount::from_int(12_000),
            vat: Amount::from_int(2_000),
            signed_total: Amount::from_int(-12_000),
            signed_vat: Amount::from_int(-2_000),
            status,
            status_label: "Не подано на реєстрацію".into(),
            reason: Some("Причина зупинення".into()),
            deadline: Date::from_ymd_opt(2026, 11, 5).unwrap(),
            buyer_registers: true,
            days_left: Some(-10),
            days_late: 10,
            penalty: Amount::from_int(40),
            penalty_by_scale: Some(Amount::from_int(55)),
            reg_number: Some("9000000001".into()),
            registered_at: Some(Date::from_ymd_opt(2026, 11, 16).unwrap()),
            external: true,
            deadline_basis: Some("ПКУ п. 89 підрозд. 2 розд. XX абз. 4".into()),
            penalty_basis: Some("п. 120-1.1 абз. 7, 12 ПКУ".into()),
            scale_basis: Some("п. 90 підрозд. 2 розд. XX ПКУ".into()),
        }
    }

    /// `review_sources_complete`: every field of a registration line is in the deadline.
    #[test]
    fn every_field_of_a_line_of_the_registration_is_in_the_deadline() {
        // The last day of the registration: 01.10.2026 + 1095 days (п. 192.1 абз. 2 ПКУ).
        let ends = Date::from_ymd_opt(2029, 9, 30);
        let d = deadline_of(&line(1, ErpnStatus::NotSubmitted), ends).unwrap();
        let v = serde_json::to_value(&d).unwrap().to_string();
        for needle in [
            &Id::from_u128(1).to_string(),
            "vat.tax_adjustment",
            "Розрахунок коригування",
            "DECREASE",
            "РК-000007",
            "2026-10-12",
            "\"posted\":false",
            &Id::from_u128(9).to_string(),
            "ТОВ «Покупець»",
            "12000.00",
            "2000.00",
            "Не подано на реєстрацію",
            "Причина зупинення",
            "2026-11-05",
            "\"buyerRegisters\":true",
            "-10",
            "\"daysLate\":10",
            "40.00",
            "9000000001",
            "2026-11-16",
            "\"external\":true",
            "2029-09-30",
            "реєструє покупець",
            "Строк реєстрації покупцем — ПКУ п. 89 підрозд. 2 розд. XX абз. 4",
            "\"penaltyByScale\":\"55.00\"",
            "40,00 грн (п. 120-1.1 абз. 7, 12 ПКУ); якщо контролюючий орган застосує загальну шкалу від суми ПДВ (п. 90 підрозд. 2 розд. XX ПКУ) — 55,00\u{a0}грн",
        ] {
            assert!(v.contains(needle), "«{needle}» is lost: {v}");
        }
        assert!(deadline_of(&line(1, ErpnStatus::Registered), ends).is_none());
        let other = deadline_of(&line(2, ErpnStatus::NotSubmitted), ends).unwrap();
        assert_ne!(
            serde_json::to_value(&d).unwrap()["key"],
            serde_json::to_value(&other).unwrap()["key"]
        );
    }
}
