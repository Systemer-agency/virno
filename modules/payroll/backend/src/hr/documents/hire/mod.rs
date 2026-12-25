//! Document `hr.hire` «Прийняття на роботу» (наказ за типовою формою № П-1) writes the employment
//! terms to the information register `payroll.hr` from the start date (the next payroll
//! recalculates a date in the past). Its additional rules are in [`validate`].

pub mod print {
    pub mod hire_order;
}
pub mod validate;

use engine::document::Phase;
use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, FieldSet, TypedRow};

use crate::domain::text::fmt_date;
use crate::hr::documents::common::{
    HrEvent, OrderTerms, TermsFields, check_terms, header_employee, hr_write, terms_record,
};
use crate::hr::model::catalogs::employee::EMPLOYEE;
use crate::hr::queries::employment::{Timeline, doc_types};
use crate::model::settings::WORK_RATE_MAX;

pub mod model;

pub use model::HireHeader;

engine::document_kind!(
    /// «Прийняття на роботу».
    pub Hire = doc_types::HIRE
);

impl DocumentType for Hire {
    fn meta(&self) -> DocumentTypeMeta {
        let terms = TermsFields::F;
        DocumentTypeMeta::of(
            doc_types::HIRE,
            "Прийняття на роботу",
            "Прийняття на роботу",
        )
        .number_prefix("ПР-")
        .printable()
        .fields(
            HireHeader::field_metas()
                .into_iter()
                .map(|f| {
                    if f.name == TermsFields::F.salary.name() {
                        f.derived(SALARY_RULE, &SALARY_FROM)
                    } else if CARD_TERMS.contains(&f.name.as_str()) {
                        // Uses the rate of the card, not the constant full rate of a new order.
                        let mut f = f;
                        f.default = None;
                        f.derived(CARD_TERMS_RULE, &[HireHeader::F.employee.name()])
                    } else {
                        f
                    }
                })
                .collect(),
        )
        // Groups: the employee, the start date, the division and the position are the order itself;
        // the other groups are set on the header fields.
        .facet(
            "Оплата праці",
            &[terms.salary.name(), terms.work_rate.name()],
        )
    }

    fn fill(&self, _ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = HireHeader::F;
        doc.header.unset(f.probation_end);
        if let (Some(start), Some(m)) = (
            doc.header.read(f.start_date)?,
            doc.header.read(f.probation_months)?,
        ) && (1..=12).contains(&m)
            // A term counted in months ends on the corresponding day of its last month, or on the
            // last day of a month that has no such day (КЗпП ч. 3 ст. 241-1); `Months::after`
            // clamps to the month end. The end is not moved off a day off.
            && let Some(end) = kernel::Months::of_count(m).after(start)
        {
            doc.header.write(f.probation_end, end);
        }
        Ok(())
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
        out.notices(crate::hr::documents::hire::validate::warnings(ctx, doc)?);
        Ok(())
    }

    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        out.notices(crate::hr::documents::hire::validate::books_warnings(
            ctx, doc,
        )?);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = HireHeader::read(&doc.header)?;
        let terms = OrderTerms {
            work_schedule: h.work_schedule,
            contract_kind: h.contract_kind,
            contract_end: h.contract_end,
            probation_end: h.probation_end,
            replaces_employee: h.replaces_employee,
            ..OrderTerms::of(&h.terms)
        };
        let mut set = MovementSet::new();
        set.info(hr_write(
            doc,
            h.employee.id(),
            h.start_date,
            terms_record(doc, HrEvent::Hire, &terms),
        ));
        Ok(set)
    }
}

/// The code of the rule that takes the terms of a hire from the employee's card
/// ([`derive_card_terms`]).
pub(crate) const CARD_TERMS_RULE: &str = "payroll.hireCardTerms";

/// The fields of a hire derived from the card of the employee ([`derive_card_terms`]).
const CARD_TERMS: [&str; 4] = [
    TermsFields::F.division.name(),
    TermsFields::F.position.name(),
    TermsFields::F.work_rate.name(),
    HireHeader::F.work_schedule.name(),
];

/// The terms of a hire from what is already known (QA it-diia-demo-c-10): like the order
/// of BAS, the division, the position, the rate and the work schedule of the card of the employee
/// chosen, until the accountant sets them; the salary is derived on its own ([`derive_salary`]).
/// The rate without one on the card is the full rate of a new order. An offer: a written order
/// keeps the terms it was written with (ст. 9 Закону № 996-XIV), whatever the card says today.
pub(crate) fn derive_card_terms(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let reads: &dyn engine::BoundedReads = ctx;
    let card = match scope.id(HireHeader::F.employee.name()) {
        Some(id) => reads
            .catalog_item_opt(&id)?
            .filter(|c| c.catalog_type == EMPLOYEE),
        None => None,
    };
    // The card names these terms as the order does: its value is taken as it is stored.
    let of_card = card
        .as_ref()
        .and_then(|c| c.data.get(scope.field))
        .filter(|v| !engine::meta::derived::blank(v))
        .cloned();
    if scope.field == TermsFields::F.work_rate.name() {
        return Ok(Some(of_card.unwrap_or_else(|| json!("1"))));
    }
    Ok(of_card)
}

/// The code of the rule that derives the «Оклад» of a hire ([`derive_salary`]).
pub(crate) const SALARY_RULE: &str = "payroll.hireSalary";

/// The fields the salary of a hire is derived from.
const SALARY_FROM: [&str; 4] = ["employee", "position", "division", "startDate"];

/// The derived «Оклад» of a hire (QA it-diia-demo-c-10): like the order of BAS — the
/// salary of the card of the employee; else the salary of the position in the staffing table in
/// force on the start date (hr-full §5.4), of the division when the order names one; else
/// «Оклад за штатним розписом» of the position card; until the accountant enters the salary.
/// An offer: the salary of the card is in force only «доки немає кадрових документів», so a
/// written order keeps its own.
pub(crate) fn derive_salary(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let (f, t) = (HireHeader::F, TermsFields::F);
    let reads: &dyn engine::BoundedReads = ctx;
    let out = |s: Amount| Some(engine::typed::FieldValue::write_value(&s));
    if let Some(id) = scope.id(f.employee.name())
        && let Some(card) = reads.catalog_item_opt(&id)?
        && card.catalog_type == EMPLOYEE
        && let Some(s) = card.data.read(t.salary)?.filter(|s| s.is_positive())
    {
        return Ok(out(s));
    }
    let (Some(org), Some(position)) = (scope.org, scope.id(t.position.name())) else {
        return Ok(None);
    };
    let division = scope.id(t.division.name());
    // A blank start date of a draft means the date of the order; a damaged one is an error of the
    // field.
    let start = scope.header.read(f.start_date)?.or(scope.date);
    let Some(start) = start else {
        return Ok(None);
    };
    let scheduled = crate::hr::queries::staffing::current(reads, &org, start)?
        .and_then(|(_, rows)| {
            rows.into_iter()
                .filter(|r| r.position == position && !r.salary.is_zero())
                .find(|r| division.is_none_or(|d| d == r.division))
        })
        .map(|r| r.salary);
    let salary = match scheduled {
        Some(s) => Some(s),
        None => match reads.catalog_item_opt(&position)? {
            Some(p) => crate::hr::model::catalogs::position::base_salary(&p.data)?,
            None => None,
        },
    };
    Ok(salary.and_then(out))
}

/// The invariants of the hire order (`engine::typed::DocInvariants`): the terms, the employee (a
/// civil-law contractor, the age, an employment already in force) and the rules of [`validate`].
/// The order is read as a draft; a malformed value is an error of its field and stops the
/// document's own checks.
impl DocInvariants for Hire {
    type Reading = DocDraft<Hire>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (f, h) = (HireHeader::F, &doc.header);
        check_terms(&h.terms, WORK_RATE_MAX.get_in_check(ctx)?, errors);
        if let (Some(emp), Some(start)) = (
            header_employee(ctx, &doc.doc.org, h.employee, errors)?,
            h.start_date,
        ) {
            // A civil-law contractor is not hired by an order.
            if emp.employment.is_contractor() {
                errors.push(f.employee.error(format!(
                    "«{}» — виконавець за договором ЦПХ: наказ про прийняття не оформлюється, роботи приймаються актом",
                    emp.name
                )));
            }
            // The lowest hiring age under ст. 188 КЗпП: from 16; from 15 with the consent of a
            // parent; a student from 14 for light work (ч. 3).
            let min_age = crate::hr::model::norms::keys::HIRE_MIN_AGE_STUDENT.on(ctx, start)?;
            if let Some(birth) = crate::hr::model::person::PersonInfo::of(ctx, &emp)?.birth_date
                && crate::hr::model::person::younger_than(birth, start, min_age)
            {
                errors.push(f.start_date.error(format!(
                    "Прийняти на роботу можна з {min_age} років (ст. 188 КЗпП)"
                )));
            }
            let tl =
                Timeline::load_for_hire(ctx, &doc.doc.org, &emp, AnyDocRef(doc.doc.id), start)?;
            if tl.is_employed_on(start) {
                let from = tl.employment_start(start);
                // saturate: text for the user: a missing value shows as empty text
                let since = from.map(fmt_date).unwrap_or_default();
                // The employment comes from «Дата прийняття» on the card (an employee taken over
                // without an order: the first version of the timeline has no order), so an order
                // from a later date is a second hire.
                let card = if from.is_some_and(|f| tl.source_on(f).is_none()) {
                    format!(
                        ". Дата {since} — це «Дата прийняття» в картці працівника (працівник, прийнятий до початку обліку, без наказу). Якщо працівника приймає саме цей наказ, вкажіть у ньому дату початку роботи, не пізнішу за дату в картці, або очистьте дату в картці"
                    )
                } else {
                    String::new()
                };
                errors.push(f.start_date.error(format!(
                    "Працівник «{}» уже працює в організації з {since}; для зміни умов оформіть кадрове переведення{card}",
                    emp.name
                )));
            }
        }
        validate::validate(ctx, doc, errors)
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    // Registers the rule that derives the salary of a hire.
    m.derive_rule(SALARY_RULE, engine::meta::derived::offers(derive_salary));
    m.derive_rule(
        CARD_TERMS_RULE,
        engine::meta::derived::offers(derive_card_terms),
    );
    m.document(Hire)
        .print(print::hire_order::HireOrder)
        .typed::<Hire>()
        .invariants();
}
