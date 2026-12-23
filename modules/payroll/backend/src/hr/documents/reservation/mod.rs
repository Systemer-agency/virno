//! Document `hr.reservation` «Бронювання працівника»: the reservation of an employee liable for
//! military service (Порядок бронювання, постанова КМУ від 27.01.2023 № 76), kept in the
//! information register `hr.reservations`.

pub mod model;

pub use model::{ReservationHeader, ReservationStatus, ReservationTermBasis};

use engine::document::Phase;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, FieldSet, TypedRow};

use crate::domain::text::fmt_date;
use crate::hr::model::catalogs::critical_decision::CriticalDecisionData;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::person::{MilitaryCategory, military_row_on};
use crate::hr::queries::employment::Timeline;
use crate::hr::queries::military::person_item;
use crate::hr::rules::notices::HrDocNotice as N;
use engine::notice::Notice;

pub const RESERVATION: &str = "hr.reservation";

pub const RESERVATIONS_REGISTER: &str = "hr.reservations";

pub const RESERVATION_STATUSES: &[(&str, &str)] = &[
    ("SUBMITTED", "Подано"),
    ("GRANTED", "Заброньовано"),
    ("CANCELLED", "Анульовано"),
];

engine::document_kind!(
    /// «Бронювання працівника».
    pub Reservation = RESERVATION
);

impl DocumentType for Reservation {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            RESERVATION,
            "Бронювання працівника",
            "Бронювання працівників",
        )
        .number_prefix("БР-")
        .fields(ReservationHeader::field_metas())
    }

    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let f = ReservationHeader::F;
        if let Some(e) = doc.header.read(f.employee)?
            && let Some(item) = ctx.catalog_item_opt(&e.id())?
        {
            let emp = Employee::from_item(&item)?;
            let on = military_row_on(&person_item(ctx, &emp)?, doc.date)?
                .and_then(|m| m.category)
                .is_some_and(MilitaryCategory::is_liable);
            if !on {
                out.notice(Notice::on(
                    N::ReservationNotLiable,
                    FieldError::new(
                        f.employee.name(),
                        "Бронюють військовозобов'язаних: заповніть таблицю «Військовий облік» картки фізичної особи",
                    ),
                ));
            }
        }
        if doc.header.read(f.term_basis)? == Some(ReservationTermBasis::NewHire) {
            out.notices(new_hire_warnings(ctx, doc)?);
        } else if let (Some(d), Some(v)) =
            (doc.header.read(f.decision)?, doc.header.read(f.valid_to)?)
            && let Some(item) = ctx.catalog_item_opt(&d.id())?
        {
            out.notices(term_limit_warnings(ctx, doc.date, &item, v)?);
        }
        if let (Some(d), Some(v)) = (doc.header.read(f.decision)?, doc.header.read(f.valid_to)?)
            && let Some(item) = ctx.catalog_item_opt(&d.id())?
            && let Some(to) = item.data.read(CriticalDecisionData::F.valid_to)?
            && v > to
        {
            out.notice(Notice::on(
                N::ReservationTermOverDecision,
                FieldError::new(
                    f.valid_to.name(),
                    format!(
                        "Строк бронювання довший за строк дії рішення про критичність (до {})",
                        fmt_date(to)
                    ),
                ),
            ));
        }
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = ReservationHeader::read(&doc.header)?;
        let mut set = MovementSet::new();
        set.info(InfoWrite {
            register: RESERVATIONS_REGISTER.into(),
            org: Some(doc.org),
            period: doc.date,
            dims: vec![h.employee.id().to_string()],
            value: json!({
                "status": h.status.code(),
                "decision": h.decision.map(|r| r.id()),
                "validTo": h.valid_to,
                "doc": doc.id,
            }),
        });
        Ok(set)
    }
}

/// Warns about a deferment longer than the limit, which depends on the kind of the decision on the
/// date of the reservation (п. 3 Порядку бронювання № 76; до 01.12.2024 — п. 2). For an institution
/// critical for the economy it is `hr.reservation_max_months` counted from that date (6; 12 from
/// 08.06.2024). For an enterprise critical for the Armed Forces it is the term of the supply
/// contract (`hr.reservation_term_armed_forces`, from 08.06.2024), and before that the months. The
/// term ends on the same day of the month (ст. 241-1 КЗпП). It is only a warning, because the term
/// is taken from the extract of Дія.
fn term_limit_warnings(
    ctx: &dyn engine::BoundedReads,
    date: chrono::NaiveDate,
    decision: &CatalogItem,
    valid_to: chrono::NaiveDate,
) -> Result<Vec<Notice>> {
    use crate::hr::model::catalogs::critical_decision::DecisionKind;
    use crate::hr::model::norms::keys::{self as keys, ReservationTermArmedForces};
    let f = ReservationHeader::F;
    let d = CriticalDecisionData::F;
    let mut out = Vec::new();
    let kind = decision.data.read(d.kind)?;
    let by_contract = kind == Some(DecisionKind::ArmedForces)
        && keys::RESERVATION_TERM_ARMED_FORCES.on(ctx, date)?
            == Some(ReservationTermArmedForces::Contract);
    if by_contract {
        if let Some(to) = decision.data.read(d.contract_to)?
            && valid_to > to
        {
            out.push(Notice::on(N::ReservationTermContract, FieldError::new(
                f.valid_to.name(),
                format!(
                    "Строк відстрочки працівника підприємства, критично важливого для потреб ЗСУ, — не довше строку контракту на поставку для ЗСУ: до {} (абз. 7 п. 3 Порядку бронювання)",
                    fmt_date(to)
                ),
            )));
        }
        return Ok(out);
    }
    let Some(months) = keys::RESERVATION_MAX_MONTHS.on(ctx, date)? else {
        return Ok(out);
    };
    let Some(limit) = date.checked_add_months(chrono::Months::new(months)) else {
        return Ok(out);
    };
    if valid_to > limit {
        // The act of the version: постанова № 76 (6 місяців) or № 650 (12).
        let article = match keys::RESERVATION_MAX_MONTHS.version(ctx, date)? {
            Some((_, v)) if !v.act.is_empty() => {
                format!("Порядок бронювання, постанова КМУ № 76; {}", v.act)
            }
            Some(_) | None => "Порядок бронювання, постанова КМУ № 76".to_string(),
        };
        out.push(Notice::on(N::ReservationTermMax, FieldError::new(
            f.valid_to.name(),
            format!(
                "Строк відстрочки працівника критично важливої установи — не більше {}: до {} ({article})",
                kernel::words::counted(u64::from(months), ["місяця", "місяців", "місяців"]),
                fmt_date(limit)
            ),
        )));
    }
    Ok(out)
}

/// Warnings about the deferment of 45 days from the labour contract (абз. 10 п. 3 Порядку
/// бронювання № 76 у ред. постанови № 1608, from 09.12.2025; абз. 2 п. 4 ч. 1 ст. 25 Закону «Про
/// мобілізаційну підготовку та мобілізацію»). The term is `hr.reservation_new_hire_days` from the
/// date of the hire of the employment in force (the day after it is the first day, ст. 253 ЦК:
/// 15.12.2025 + 45 = 29.01.2026); before the norm there is no such ground. The deferment on this
/// ground is given «не більше одного разу на один календарний рік», so another posted reservation
/// of the employee on this ground in the year of the document is warned about. These are only
/// warnings, because the term is taken from the extract of Дія.
fn new_hire_warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    use crate::hr::model::norms::keys;
    let f = ReservationHeader::F;
    let mut out = Vec::new();
    let Some(days) = keys::RESERVATION_NEW_HIRE_DAYS.on(ctx, doc.date)? else {
        out.push(Notice::on(N::ReservationNewHireTermMissing, FieldError::new(
            f.term_basis.name(),
            format!(
                "Строку відстрочки 45 днів з дня трудового договору на {} ще немає: його встановлено з 09.12.2025 (абз. 10 п. 3 Порядку бронювання, постанова КМУ № 1608)",
                fmt_date(doc.date)
            ),
        )));
        return Ok(out);
    };
    let Some(e) = doc.header.read(f.employee)? else {
        return Ok(out);
    };
    // The day of the labour contract is the start of the employment in force on the date of the
    // document, by the timeline (the card's «Дата прийняття» is its first version).
    let hire = match ctx.catalog_item_opt(&e.id())? {
        Some(item) => {
            let emp = Employee::from_item(&item)?;
            Timeline::load(ctx, &doc.org, &emp)?.employment_start(doc.date)
        }
        None => None,
    };
    if let (Some(hire), Some(v)) = (hire, doc.header.read(f.valid_to)?) {
        let limit = kernel::dates::add_days(hire, days.get());
        if v > limit {
            out.push(Notice::on(N::ReservationNewHireTermOver, FieldError::new(
                f.valid_to.name(),
                format!(
                    "Строк відстрочки — не більше {} з дня укладення трудового договору ({}): до {} (абз. 10 п. 3 Порядку бронювання, абз. 2 п. 4 ч. 1 ст. 25 Закону про мобілізацію)",
                    kernel::words::counted(
                        days.get().unsigned_abs(),
                        ["календарного дня", "календарних днів", "календарних днів"]
                    ),
                    fmt_date(hire),
                    fmt_date(limit)
                ),
            )));
        }
    }
    // «бронювання надається такому військовозобов'язаному працівнику не більше одного разу на один
    // календарний рік» (абз. 2 п. 4 ч. 1 ст. 25 Закону)
    let year = chrono::Datelike::year(&doc.date);
    for r in ctx.info_history(
        RESERVATIONS_REGISTER,
        Some(&doc.org),
        &[&e.id().to_string()],
    )? {
        // The document that made the record (its recorder), if it is not this one.
        let Some(other) = r.recorder.filter(|id| *id != doc.id) else {
            continue;
        };
        if chrono::Datelike::year(&r.period) != year {
            continue;
        }
        if let Some(d) = ctx.document_opt(&other)?
            && d.header.read(f.term_basis)? == Some(ReservationTermBasis::NewHire)
        {
            out.push(Notice::on(N::ReservationNewHireOnceAYear, FieldError::new(
                f.term_basis.name(),
                format!(
                    "Бронювання на 45 днів з дня трудового договору надається не більше одного разу на календарний рік: у {year} році його вже оформлено документом {} від {} (абз. 2 п. 4 ч. 1 ст. 25 Закону про мобілізацію)",
                    d.number,
                    fmt_date(d.date)
                ),
            )));
            break;
        }
    }
    Ok(out)
}

/// The invariants of the reservation (`engine::typed::DocInvariants`): the employee
/// works on the date, a granted deferment has its term, a cancellation its reason.
impl DocInvariants for Reservation {
    type Reading = DocDraft<Reservation>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (f, h, date) = (ReservationHeader::F, &doc.header, doc.doc.date);
        // A malformed employee or term is the error of its field, as the strict reads were.
        doc.strict_fields(&[f.employee.erased(), f.valid_to.erased()], &[])?;
        if let Some(e) = h.employee {
            let emp = Employee::load(ctx, &e.id())?;
            if !Timeline::load(ctx, &doc.doc.org, &emp)?.is_employed_on(date) {
                errors.push(f.employee.error(format!(
                    "Працівник «{}» не працює в організації на {}",
                    emp.name,
                    fmt_date(date)
                )));
            }
        }
        // A malformed state counts as none.
        match h.status {
            Some(ReservationStatus::Granted) => match h.valid_to {
                None => errors.push(
                    f.valid_to
                        .error("Вкажіть, до якої дати надано відстрочку (строк бронювання)"),
                ),
                Some(v) if v < date => errors.push(
                    f.valid_to
                        .error("Строк бронювання не може закінчуватися раніше дати документа"),
                ),
                Some(_) => {}
            },
            Some(ReservationStatus::Cancelled) if h.cancel_reason.is_none() => errors.push(
                f.cancel_reason
                    .error("Вкажіть причину анулювання бронювання"),
            ),
            // Submitted, cancelled with a reason, or none: there is nothing to check.
            Some(ReservationStatus::Submitted | ReservationStatus::Cancelled) | None => {}
        }
        Ok(())
    }
}

/// Registers the document type.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(Reservation)
        .place("hr", 82)
        .typed::<Reservation>()
        .invariants();
}
