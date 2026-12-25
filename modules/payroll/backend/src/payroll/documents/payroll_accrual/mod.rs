//! Document `payroll.accrual` («Нарахування зарплати»): accrues a month's pay for all employees,
//! with taxes and contributions.
//!
//! Postings:
//! * accrual: Dt the employee's expense account (23/91/92/93, item «Заробітна плата») or the kind's
//!   debit account (378 for the PFU part of sick leave) — Ct 661/663;
//! * ESV: Dt expense account (item «ЄСВ») — Ct 651;
//! * PDFO: Dt 661/663 — Ct 641; military levy: Dt 661/663 — Ct 642 (split by the income on each
//!   settlement account).
//!
//! Registers: `payroll.accruals` (each row), `payroll.taxes` (PSP, PDFO, military levy for the
//! month; ESV by months of action), `payroll.deductions` and `accountable` (the deductions of
//! [`crate::payroll::calc::deductions::post`]).
//!
//! The separate accrual documents of the month (vacation pay, compensation of unused vacation,
//! first-half salary, see [`crate::payroll::documents::interim`]) are not accrued again: their
//! income counts toward the month's PSP, PDFO and military levy (minus what they withheld), and
//! their ESV is charged here by months of action.

pub mod model;
pub mod print {
    pub mod payroll_sheet;
}

use std::collections::BTreeMap;

use crate::payroll::rules::notices::PayrollDocNotice as N;
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::Kind as _;

use engine::typed::{AnyDocRef, DocDraft, DocInvariants, TypedRow};

use model::{
    ACCRUALS, AccrualLine, PayrollAccrualHeader, PayrollAccrualTables, PayrollAccrualTotals, TAXES,
    TaxLine,
};

use crate::hr::Employee;
use crate::hr::Timeline;
use crate::payroll::calc::taxes::TaxResult;
use crate::payroll::calc::{
    self, ACCRUAL_DOC, Env, T_ACCRUALS, T_ESV, T_TAXES, accrual_rows, doc_period,
};
use crate::payroll::closing::payroll_vacation_reserve::charged_to_reserve as reserve_covers;
use crate::payroll::documents::posting::{
    SubValues, WageAccounts, cell_of, entry, explained, post_accrual_rows, post_withholdings,
    seeded, tax_movements,
};
use crate::payroll::model::catalogs::accrual_kind::Method;
use crate::payroll::registers::payroll_taxes::{PayrollTax, tax};

engine::document_kind!(
    /// «Нарахування зарплати».
    pub PayrollAccrual = crate::payroll::calc::ACCRUAL_DOC
);
engine::typed_document!(
    PayrollAccrual => header = PayrollAccrualHeader, tables = PayrollAccrualTables, totals = PayrollAccrualTotals
);

pub struct PayrollAccrualType;

/// Counterparty «Пенсійний фонд України» used on account 378.
pub const PFU_CODE: &str = "pfu";

/// The form's «Заповнити» (`payroll.payrollAccrual.fill`), also used by «Нарахування за першу
/// половину місяця». On a posted document it recalculates in place, as in BAS: saving the document
/// reposts it.
pub const FILL: &str = "payroll.payrollAccrual.fill";

impl DocumentType for PayrollAccrualType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            ACCRUAL_DOC,
            "Нарахування зарплати",
            "Нарахування зарплати",
        )
.total_labels(&[("accrued", "Нараховано"), ("psp", "ПСП"), ("pdfo", "ПДФО"), ("militaryLevy", "Військовий збір"), ("esv", "ЄСВ"), ("toPay", "До виплати")])
.total_duplicate("total", "Усього", "accrued").moves(&["payroll.accruals", "payroll.taxes", "payroll.deductions", "payroll.settlements", "accountable"])
        .number_prefix("НЗ-")
        // There is a row per person of the staff, and the posting computes the taxes of each. With
        // a staff of ≈ 200 people this is over the budget of a click and within that of a heavy
        // document.
        .heavy_posting()
        .printable()
        .totals_of::<PayrollAccrualTotals>()
        .command(
            DocumentCommand::new(FILL, "Заповнити")
                .hint("Нарахування місяця за кадровими наказами, табелем і видами нарахувань, як обробка «Розрахувати зарплату»; рядки, введені вручну, лишаються. У проведеному документі це перерахунок: документ перепроводиться, коли ви його запишете")
                .needs(&[PayrollAccrualHeader::F.period.name()]),
        )
        .header_of::<PayrollAccrualHeader>()
        .tables_of::<PayrollAccrualTables>()
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        // Takes the month of the document date: the working period of the client (`doc.new {date}`,
        // the end of the working month), else today, not the server's month.
        let p = Period::of(doc.date);
        doc.header.write(PayrollAccrualHeader::F.period, p);
        doc.date = p.last_day();
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        calc::recompute(ctx, doc)
    }

    /// «Заповнити» sets the accruals; the recalculation keeps them.
    fn filled_tables(&self) -> &'static [engine::document::fill::FilledTable] {
        &[crate::payroll::calc::fill::ACCRUALS_FILLED]
    }

    fn fill_command(&self) -> Option<&'static str> {
        Some(crate::payroll::documents::payroll_accrual::FILL)
    }

    fn fill_check(&self, ctx: &dyn engine::InteractiveReads, doc: &Document) -> Result<()> {
        crate::payroll::calc::fill::fill_check(ctx, doc, false)
    }

    fn fill_press_refusals(&self) -> &'static [&'static str] {
        crate::payroll::calc::fill::PRESS_REFUSALS
    }

    fn explain_filled(&self, ctx: &ReadCtx<'_>, doc: &Document) -> Result<()> {
        crate::payroll::explain::salary::explain_filled(ctx, doc)
    }

    /// Warns if the month of the accrual and the date of the document disagree. The warnings that
    /// read the books are in [`DocumentType::check_books`]: the annual Дія Сіті limit of 240 000 €
    /// for a specialist (ПКУ пп. 170.14¹.3: a warning from the month of the excess, the rate stays
    /// 5 %); the indexation of an employee taken over from the previous program without their base
    /// month, for whom the month of the budget law is assumed (п. 5 Порядку № 1078).
    fn check(
        &self,
        _ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let Some(p) = doc_period(doc)? else {
            return Ok(());
        };
        // The date and the month disagree: «Заповнити» accrues the month, not the date.
        if !p.contains(doc.date) {
            out.notice(Notice::on(N::AccrualMonthOtherDate, FieldError::new(
                "period",
                format!(
                    "Місяць нарахування — {}, а дата документа {} — в іншому місяці: «Заповнити» нарахує зарплату за {}. Перевірте «Місяць нарахування» (записати документ можна лише з датою в цьому місяці)",
                    p.label_ua(),
                    kernel::format_date_ua(doc.date),
                    p.label_ua()
                ),
            )));
        }
        Ok(())
    }

    /// Posting rejects an accrual whose stored taxes and ESV are behind the current state
    /// ([`taxes_stale`]). The form warns with the kept verdict of the document, judged once per
    /// saved version and state of the data it reads.
    fn judges(&self) -> bool {
        true
    }

    /// [`STALE_TAXES`] if the stored taxes of the accrual differ from what its rows give now. This
    /// is the rule of the posting invariants, applied to one load of the organization's data.
    fn judge(&self, ctx: &dyn PostingReads, doc: &Document) -> Result<engine::DocJudgement> {
        let Some(p) = doc_period(doc)? else {
            return Ok(engine::DocJudgement::default());
        };
        let env = Env::load(ctx, doc.org)?;
        Ok(engine::DocJudgement {
            posting_refusal: taxes_stale(&env, doc, p)?.then(|| STALE_TAXES.to_string()),
            stale_calculation: stale_totals(ctx, doc)?.map(|text| {
                engine::notice::Notice::new(
                    engine::platform::notices::PlatformNotice::CalculationStale,
                    text,
                )
                .into_field_error()
            }),
            detail: None,
        })
    }

    /// Warnings that read the books, the employees' history and other documents (warnings of the
    /// posting, not of the form): the assumed base months of the indexation, a combined job without
    /// the certificate, the CPI of a delayed payment, the storno of the vacation pay, work on a day
    /// off that the timesheet does not confirm, the Chornobyl leave, the annual limit of Дія Сіті.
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
        let Some(p) = doc_period(doc)? else {
            return Ok(());
        };
        let kinds = crate::payroll::model::catalogs::accrual_kind::Kinds::load(ctx)?;
        // One warning per kind of assumption with the list of the employees, not one per employee
        // (six of them took half of the form); the first row is the place.
        let mut seen = std::collections::BTreeSet::new();
        let mut before_start: BTreeMap<(Period, Date), (usize, Vec<String>)> = BTreeMap::new();
        let mut new_hires: BTreeMap<Period, (usize, Vec<String>)> = BTreeMap::new();
        // The base month assumed by the provisional rule for a new position is reported in every
        // month of the employee, with or without an indexation row (the month of hiring has none).
        let mut new_positions: Vec<(usize, String)> = Vec::new();
        let mut seen_any = std::collections::BTreeSet::new();
        for (i, row) in doc.rows(T_ACCRUALS).iter().enumerate() {
            let Some(emp_id) = row.read(AccrualLine::F.employee)?.map(|r| r.id()) else {
                continue;
            };
            if !seen_any.insert(emp_id) {
                continue;
            }
            let emp = Employee::load(ctx, &emp_id)?;
            if let Some((month, hired)) =
                crate::payroll::calc::indexation::assumed_new_position_base(ctx, &doc.org, &emp, p)?
            {
                let position =
                    crate::payroll::calc::indexation::position_on(ctx, &doc.org, &emp, hired)?
                        // saturate: a deleted or missing card reads as none, and the row shows it
                        // blank
                        .and_then(|id| ctx.catalog_item_opt(&id).ok().flatten())
                        .map(|item| format!("посаду «{}»", item.name))
                        // saturate: text for the user: a missing value shows as empty text
                        .unwrap_or_else(|| "посаду".to_string());
                new_positions.push((
                    i,
                    format!(
                        "{} (прийнято {}): базовий місяць індексації — {}, місяць прийняття. Штатного розпису в програмі немає, а {} у цій базі раніше ніхто не обіймав, тож програма вважає її новою: оклад установлено в місяці її запровадження (п. 10-2 Порядку № 1078). Якщо посада існувала раніше або її оклад установлено чи підвищено в іншому місяці, зазначте цей місяць у картці посади («Місяць установлення (підвищення) окладу посади») або задайте базовий місяць у картці працівника",
                        emp.name,
                        kernel::format_date_ua(hired),
                        month.label_ua(),
                        position
                    ),
                ));
            }
        }
        // An external combined job without the certificate of the main place.
        let mut no_certificate: Vec<(usize, Id, String)> = Vec::new();
        for (i, row) in doc.rows(T_ACCRUALS).iter().enumerate() {
            let employee = row.read(AccrualLine::F.employee)?.map(|r| r.id());
            let (Some(kind), Some(emp_id)) = (kinds.of_row(row)?, employee) else {
                continue;
            };
            if !kind.indexation_base || no_certificate.iter().any(|(_, id, _)| *id == emp_id) {
                continue;
            }
            let emp = Employee::load(ctx, &emp_id)?;
            let income = row.read_or_default(AccrualLine::F.amount)?;
            if crate::payroll::calc::indexation::external_without_certificate(
                ctx, &doc.org, &emp, p, income,
            )? {
                no_certificate.push((i, emp_id, emp.name));
            }
        }
        for (i, _, name) in no_certificate {
            out.notice(Notice::on(N::IndexationComboNoCertificate, FieldError::new(
                format!("{T_ACCRUALS}[{i}].amount"),
                format!(
                    "{name}: індексацію за зовнішнім сумісництвом не нараховано — немає довідки з основного місця роботи про дохід, що підлягає індексації (п. 7 Порядку № 1078: індексація за сумісництвом провадиться на підставі цієї довідки в межах прожиткового мінімуму з урахуванням заробітної плати за основним місцем). Коли довідку отримано, позначте її в картці працівника («Довідка з основного місця») і вкажіть суму в полі «Дохід з довідки»"
                ),
            )));
        }
        for (i, message) in new_positions {
            out.notice(Notice::on(
                N::IndexationNewPositionBase,
                FieldError::new(format!("{T_ACCRUALS}[{i}].amount"), message),
            ));
        }
        for (i, row) in doc.rows(T_ACCRUALS).iter().enumerate() {
            let f = AccrualLine::F;
            // saturate: a row without its own action period acts in the month of the document
            let action = row.read(f.action_period)?.unwrap_or(p);
            let employee = row.read(f.employee)?.map(|r| r.id());
            let (Some(kind), Some(emp_id)) = (kinds.of_row(row)?, employee) else {
                continue;
            };
            if kind.method != Method::Indexation || action != p || !seen.insert(emp_id) {
                continue;
            }
            let emp = Employee::load(ctx, &emp_id)?;
            if let Some((law, start)) =
                crate::payroll::calc::indexation::assumed_base(ctx, &doc.org, &emp, p)?
            {
                before_start
                    .entry((law, start))
                    .or_insert((i, Vec::new()))
                    .1
                    .push(emp.name.clone());
            } else if let Some((law, hired)) =
                crate::payroll::calc::indexation::assumed_new_hire_base(ctx, &doc.org, &emp, p)?
            {
                new_hires
                    .entry(law)
                    .or_insert((i, Vec::new()))
                    .1
                    .push(format!(
                        "{} (прийнято {})",
                        emp.name,
                        kernel::format_date_ua(hired)
                    ));
            }
        }
        for ((law, start), (i, names)) in before_start {
            let gap = if law.next() == Period::of(start).prev() {
                law.next().label_ua()
            } else {
                format!(
                    "{} – {}",
                    law.next().label_ua(),
                    Period::of(start).prev().label_ua()
                )
            };
            out.notice(Notice::on(N::IndexationAssumedBudgetBase, FieldError::new(
                format!("{T_ACCRUALS}[{i}].amount"),
                format!(
                    "{}: базовий місяць індексації не задано, взято {} — місяць, установлений законом про бюджет. Облік у програмі ведеться з {}, тож підвищення окладу в період «{gap}» програмі невідоме: якщо оклад підвищувався, місяць підвищення стає базовим (п. 5 Порядку № 1078) — задайте його в картці працівника («Базовий місяць індексації») або документом «Встановлення базового місяця індексації»",
                    names.join(", "),
                    law.label_ua(),
                    kernel::format_date_ua(start)
                ),
            )));
        }
        for (law, (i, names)) in new_hires {
            out.notice(Notice::on(N::IndexationAssumedHireBase, FieldError::new(
                format!("{T_ACCRUALS}[{i}].amount"),
                format!(
                    "{}: базовий місяць індексації не задано, взято {} — місяць, установлений законом про бюджет. Для новоприйнятого базовий місяць — місяць останнього підвищення окладу за посадою (п. 10-2 Порядку № 1078), а штатний розпис у програмі його не показує. Якщо оклад посади підвищувався пізніше або посаду (робоче місце) створено разом із прийняттям (тоді базовим є місяць прийняття — зазначте «Дату створення нового робочого місця» в наказі про прийняття), зазначте місяць у картці посади («Місяць установлення (підвищення) окладу посади»), задайте базовий місяць у картці працівника («Базовий місяць індексації») або документом «Встановлення базового місяця індексації»",
                    names.join(", "),
                    law.label_ua()
                ),
            )));
        }
        // Warns about wages of an earlier month paid late in this month, whose compensation needs a
        // CPI not entered yet (ст. 3 Закону № 2050-III, п. 4 Порядку № 159).
        for (emp_id, income, missing) in
            crate::payroll::calc::delay_compensation::missing_cpi(ctx, &doc.org, p)?
        {
            let name = Employee::load(ctx, &emp_id)?.name;
            out.notice(Notice::on(N::DelayCompensationCpiMissing, FieldError::new(
                T_ACCRUALS,
                format!(
                    "{name}: зарплату за {} виплачено із затримкою (місяць виплати — {}), але ІСЦ за {} ще не внесено — компенсацію втрати частини заробітної плати не нараховано (ст. 2–4 Закону № 2050-III, п. 4 Порядку № 159). Оновіть програму: ІСЦ Держстату за місяць додає оновлення (або імпорт ряду через API, norms.series.import), — і перерахуйте зарплату",
                    income.label_ua(),
                    p.label_ua(),
                    missing.label_ua()
                ),
            )));
        }
        // A day off in an order that the timesheet does not confirm is not paid. The discrepancy is
        // reported so that the primary documents are checked.
        let env = Env::load(ctx, doc.org)?;
        // The form warns through the verdict of the document (`judge`) that posting would reject
        // stored taxes behind the current state ([`taxes_stale`]). The storno of the vacation pay
        // for days granted in advance: the debt above 20 % stays on 661 (ч. 1 ст. 128 КЗпП). A
        // storno above the income of the month makes the income negative, which 4ДФ does not
        // provide for (not handled automatically).
        let storno_rows: Vec<crate::payroll::calc::AccrualRow> = accrual_rows(doc, p)?
            .into_iter()
            .filter(crate::payroll::calc::vacation_storno::is_storno)
            .collect();
        if !storno_rows.is_empty() {
            let taxes = crate::payroll::calc::taxes::compute_taxes(&env, doc, p)?;
            for d in &taxes.storno {
                let name = Employee::load(ctx, &d.employee)?.name;
                if d.unwithheld.is_positive() {
                    out.notice(Notice::on(N::AdvanceVacationDebt, FieldError::new(
                        T_TAXES,
                        format!(
                            "{name}: борг за відпускні за дні, надані авансом, — {} (сторно {} мінус ПДФО і військовий збір, які воно зняло). Утримано {} — не більше 20 % заробітної плати до виплати {} з урахуванням інших утримань (ч. 1 ст. 128 КЗпП); {} не утримано: сума лишається дебетовим сальдо 661 за працівником — він повертає її добровільно або за рішенням суду",
                            crate::domain::text::fmt_amount(d.debt),
                            crate::domain::text::fmt_amount(d.storno),
                            crate::domain::text::fmt_amount(d.withheld),
                            crate::domain::text::fmt_amount(d.net),
                            crate::domain::text::fmt_amount(d.unwithheld),
                        ),
                    )));
                }
            }
            for t in &taxes.employees {
                if (t.accrued + t.other_accrued).is_negative() {
                    let name = Employee::load(ctx, &t.employee)?.name;
                    out.notice(Notice::on(N::AdvanceVacationNegativeMonth, FieldError::new(
                        T_ACCRUALS,
                        format!(
                            "{name}: сторно відпускних за дні, надані авансом, більше за нараховане в місяці звільнення — дохід місяця від'ємний ({}), а 4ДФ від'ємного доходу не передбачає. Програма такий випадок автоматично не обробляє (позиції ДПС немає): позначте в «Звільненні» «Без сторно оплати відпустки за дні, надані авансом» і оформіть «Утримання з працівника» на борг, або зменште сторно, погодивши з податковим консультантом",
                            crate::domain::text::fmt_amount(t.accrued + t.other_accrued),
                        ),
                    )));
                }
            }
        }
        // The first payroll after the update of a database where the salary of a longer week was
        // raised by hand.
        if env
            .longer_week_fixed_through()?
            .is_some_and(|last| Period::of(last).next() == p)
        {
            let mut raised: BTreeMap<Id, String> = BTreeMap::new();
            for r in accrual_rows(doc, p)? {
                if raised.contains_key(&r.employee) {
                    continue;
                }
                let emp = Employee::load(ctx, &r.employee)?;
                let tl = crate::hr::Timeline::load(ctx, &doc.org, &emp)?;
                if crate::payroll::calc::salary::raised_for_longer_week(
                    &env,
                    &emp,
                    &tl,
                    p.last_day(),
                )? {
                    raised.insert(r.employee, emp.name);
                }
            }
            if !raised.is_empty() {
                out.notice(Notice::on(N::LongerWeekAfterUpdate, FieldError::new(
                    T_ACCRUALS,
                    format!(
                        "{}: оклад збільшено пропорційно тижню понад 40 годин (ч. 7 ст. 6 Закону № 2136-IX). Попередня версія програми цього не робила. Якщо оклад у картці вже збільшено, позначте в графіку «Оклади вже збільшено за нормою понад 40 год» і розрахуйте зарплату ще раз",
                        raised.into_values().collect::<Vec<_>>().join(", ")
                    ),
                )));
            }
        }
        // The documents of earlier months entered after their payroll: what the accountant decides.
        out.notices(crate::payroll::rules::late_documents::payroll_notices(
            ctx,
            &env,
            doc,
            p,
            &accrual_rows(doc, p)?,
        )?);
        for (r, sheet) in crate::payroll::documents::extra_work::unconfirmed_weekend(&env, p)? {
            let name = Employee::load(ctx, &r.employee)?.name;
            out.notice(Notice::on(N::ExtraWorkWeekendNotInTimesheet, FieldError::new(
                T_ACCRUALS,
                format!(
                    "{name}: за наказом «Робота понад норму» № {} — робота у вихідний день {} ({} год), але в табелі № {sheet} цього дня немає відпрацьованих годин (РВ). Оплату нараховано за табелем — цей день не оплачено (ст. 30 Закону «Про оплату праці», ст. 107 КЗпП). Перевірте первинні документи: якщо працівник працював, внесіть години в табель; якщо ні — скасуйте наказ",
                    r.number,
                    kernel::format_date_ua(r.date),
                    r.hours.value().normalize()
                ),
            )));
        }
        // Budget money for the Chornobyl leave is recognized in the month of the expense (Дт 377 Кт
        // 718). The employer gets it on its calculation submitted to the body of the Pension Fund
        // (Порядок № 936, п. 5, 6), so the accountant is reminded to file it.
        let chornobyl: Amount = crate::payroll::documents::interim::load_month(ctx, &doc.org, p)?
            .iter()
            .filter(|d| {
                d.vacation_kind.as_deref()
                    == Some(crate::payroll::closing::payroll_vacation_reserve::CHORNOBYL_KIND)
            })
            .flat_map(|d| d.rows.iter().map(|r| r.amount))
            .sum();
        if chornobyl.is_positive() {
            out.notice(Notice::on(N::ChornobylBudgetCompensation, FieldError::new(
                T_ACCRUALS,
                format!(
                    "«Чорнобильська» відпустка: компенсацію з державного бюджету визнано в цьому місяці — Дт 377 [Пенсійний фонд України] Кт 718 на відпускні {} і ЄСВ на них. Кошти надходять через орган ПФУ за розрахунком роботодавця: подайте його у строк, встановлений п. 6 Порядку № 936 (Закон № 796-XII, ст. 63)",
                    crate::domain::text::fmt_amount(chornobyl)
                ),
            )));
        }
        let rows: Vec<(Id, Amount)> = accrual_rows(doc, p)?
            .iter()
            .filter(|r| {
                kinds
                    .get(&r.kind)
                    .is_some_and(|k| k.diia_preferential && k.pdfo)
            })
            .map(|r| (r.employee, r.amount))
            .collect();
        out.notices(crate::payroll::queries::diia::limit::limit_warnings(
            ctx, doc, p, &rows, T_TAXES,
        )?);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let p = doc_period(doc)?.ok_or_else(|| {
            Error::field(PayrollAccrualHeader::F.period.name(), "Не заповнено місяць")
        })?;
        let env = Env::load(ctx, doc.org)?;
        let chart = ctx.chart()?;
        let rows = accrual_rows(doc, p)?;
        let taxes: TaxResult = crate::payroll::calc::taxes::compute_taxes(&env, doc, p)?;
        let month_rates = crate::payroll::model::rates::Rates::of_month(ctx, &doc.org, p)?;
        let esv_item = seeded(ctx, engine::kinds::ExpenseItem::CODE, "esv")?;
        // The ЄСВ and the account of its settlements from the card of the tax.
        let esv = engine::core_catalogs::require_tax_settlement(ctx, tax::ESV_ITEM)?;
        let tax_esv = esv.id();
        let mut set = MovementSet::new();
        let policy = crate::model::policy::PayrollPolicy::from_policy(&ctx.policy()?)?;
        // While the reserve is in use, the ESV on the vacation pay follows it to 471. This includes
        // the balance of a reserve created before the enterprise became a micro-enterprise
        // (`reserve_in_use`), and is read at the first row of vacation pay.
        let mut reserve = crate::payroll::closing::payroll_vacation_reserve::ReserveOfDocument::new(
            ctx,
            doc.org,
            p.first_day(),
            policy.vacation_reserve,
        );
        let interim = crate::payroll::documents::interim::load_month(ctx, &doc.org, p)?;
        // Each entry names the cell of the document it took the amount from (`explains`): the
        // amount of a row, the ESV of a month of action, or the PDFO and the military levy of an
        // employee.
        let cells = crate::payroll::calc::accrual_cells(doc, p)?;
        let mut employees: std::collections::HashMap<Id, Employee> =
            post_accrual_rows(ctx, &chart, &env.kinds, &rows, &cells, None, &mut set)?
                .into_iter()
                .map(|(id, places)| (id, places.into_employee()))
                .collect();
        let mut timelines: std::collections::HashMap<Id, Timeline> =
            std::collections::HashMap::new();
        for t in &taxes.employees {
            if let std::collections::hash_map::Entry::Vacant(e) = employees.entry(t.employee) {
                e.insert(Employee::load(ctx, &t.employee)?);
            }
        }
        for (j, line) in taxes.esv.iter().enumerate() {
            let emp = &employees[&line.employee];
            // The parts of the ESV (the vacation pay on the reserve) add up to the cell.
            let esv_cell = cell_of(doc, T_ESV, j, "esv", line.esv)?;
            let cr = SubValues {
                tax: Some(tax_esv),
                ..Default::default()
            };
            // With a vacation reserve, the ESV on the amounts charged to it (vacation pay,
            // compensation of unused vacation: `charged_to_reserve`) goes to 471 too (Інструкція
            // № 291, субрах. 471). The rest follows the expense accounts of the accruals it is
            // charged on (after a transfer to the sales division, the ESV for the days there is
            // also a selling expense), so without a transfer that changes the account there is only
            // one.
            if let std::collections::hash_map::Entry::Vacant(e) = timelines.entry(emp.id) {
                e.insert(Timeline::load(ctx, &doc.org, emp)?);
            }
            let tl = &timelines[&emp.id];
            let mut compensation = false;
            let mut vacation = Amount::ZERO;
            // The part of the ESV charged on the vacation pay of the Chornobyl leave is compensated
            // from the State Budget too.
            let mut chornobyl = Amount::ZERO;
            let mut esv_base = Amount::ZERO;
            // The ESV goes to the places of the accruals it is charged on (the account and the
            // division of the employment terms on their days).
            let mut by_account: Vec<(_, Amount)> = Vec::new();
            let all = || {
                rows.iter().map(|r| (r, None)).chain(
                    interim
                        .iter()
                        .flat_map(|d| d.rows.iter().map(|r| (r, d.vacation_kind.as_deref()))),
                )
            };
            let places = tl.wage_places(emp);
            let accounts = WageAccounts::new(&places, &env.kinds, all().map(|(r, _)| r))?;
            for (r, vacation_kind) in
                all().filter(|(r, _)| r.employee == line.employee && r.action == line.action)
            {
                if env.kinds.get(&r.kind).is_some_and(|k| k.esv) {
                    esv_base += r.amount;
                    if vacation_kind
                        == Some(crate::payroll::closing::payroll_vacation_reserve::CHORNOBYL_KIND)
                    {
                        chornobyl += r.amount;
                    }
                }
                match env.kinds.get(&r.kind) {
                    Some(k) if reserve_covers(k.method, vacation_kind) && reserve.in_use()? => {
                        compensation |= k.method == Method::Compensation;
                        vacation += r.amount;
                    }
                    Some(k) if k.esv => {
                        // The ESV on the average pay for a forced absence follows the debit account
                        // of its kind (Дт 949 Кт 651, like its accrual). The sick pay and the
                        // maternity benefit (Дт 378) keep the ESV on the employee's expense
                        // account.
                        let parts = match &k.debit_account {
                            Some(a) if !a.is_empty() && k.method == Method::ForcedAbsence => {
                                let end = r.to.or(r.from).unwrap_or_else(|| r.action.last_day());
                                vec![(accounts.on_account(end, a), r.amount)]
                            }
                            _ => accounts.of(r)?,
                        };
                        for (account, amount) in parts {
                            match by_account.iter_mut().find(|(a, _)| *a == account) {
                                Some((_, w)) => *w += amount,
                                None => by_account.push((account, amount)),
                            }
                        }
                    }
                    _ => {}
                }
            }
            if by_account.is_empty() {
                by_account.push((accounts.on(line.action.last_day()), Amount::ZERO));
            }
            // П1 (`engine::gl::split_regulated_by`): first the ESV is split between the regulated
            // places (the account, the division, the item of [`WageDims::regulated`], and the
            // reserve (471)) by the weights that the books without the R types have; then the share
            // of each place is split between its values of R. Splitting over the places with the
            // values at once could move a kopeck between the accounts.
            let rows: Vec<(Option<usize>, Option<crate::hr::WageDims>, Amount)> = by_account
                .iter()
                .enumerate()
                .map(|(i, (place, w))| (Some(i), Some(place.regulated()), *w))
                .chain(std::iter::once((None, None, vacation)))
                .collect();
            let groups = engine::gl::regulated_groups(&rows);
            // saturate: a place whose rows net to a negative amount takes no part of the ESV
            let level = |amount: Amount, weights: &[Amount]| -> Result<Vec<Amount>> {
                let weights: Vec<Amount> = weights.iter().map(|w| w.max_of(Amount::ZERO)).collect();
                Ok(crate::payroll::domain::rules::split_by_weights(
                    amount, &weights,
                ))
            };
            let mut parts = vec![Amount::ZERO; by_account.len()];
            let mut reserve_part = Amount::ZERO;
            for (at, part) in engine::gl::split_regulated_by(line.esv, groups, rows, level, level)?
            {
                match at {
                    Some(i) => parts[i] = part,
                    None => reserve_part = part,
                }
            }
            if chornobyl.is_positive() && esv_base.is_positive() {
                let shares = crate::payroll::domain::rules::split_by_weights(
                    line.esv,
                    &[(esv_base - chornobyl).max_of(Amount::ZERO), chornobyl],
                );
                if let Some(e) =
                    crate::payroll::closing::payroll_vacation_reserve::chornobyl_compensation_entry(
                        ctx,
                        &chart,
                        shares[1],
                        format!(
                            "Компенсація з бюджету ЄСВ «чорнобильської» відпустки: {} за {}",
                            emp.name,
                            line.action.label_ua()
                        ),
                    )?
                {
                    set.entry(e);
                }
            }
            let label = format!(
                "ЄСВ {}% за {}: {}",
                line.rate.value().normalize(),
                line.action.label_ua(),
                emp.name
            );
            let nothing = reserve_part.is_zero() && parts.iter().all(|p| p.is_zero());
            for (idx, (place, _)) in by_account.iter().enumerate() {
                let part = parts[idx];
                if part.is_zero() && !(idx == 0 && nothing) {
                    continue;
                }
                let dr = SubValues::charge(place, esv_item);
                set.entry(explained(
                    entry(
                        &chart,
                        &place.expense_account,
                        &dr,
                        esv.account(),
                        &cr,
                        part,
                        label.clone(),
                    )?,
                    esv_cell.as_ref(),
                ));
            }
            if !reserve_part.is_zero() {
                set.entry(explained(
                    entry(
                        &chart,
                        crate::payroll::closing::payroll_vacation_reserve::RESERVE_ACCOUNT,
                        // The ESV part of the provision: the item «Єдиний соціальний внесок» on
                        // 471.
                        &crate::payroll::closing::payroll_vacation_reserve::reserve_side(
                            ctx,
                            crate::payroll::closing::payroll_vacation_reserve::ReservePart::Esv,
                        )?,
                        esv.account(),
                        &cr,
                        reserve_part,
                        format!(
                            "{label} ({} — за рахунок забезпечення)",
                            if compensation {
                                "відпускні, компенсація відпустки"
                            } else {
                                "відпускні"
                            }
                        ),
                    )?,
                    esv_cell.as_ref(),
                ));
            }
            for m in tax_movements(
                emp.id,
                PayrollTax::Esv,
                line.action,
                line.base_delta,
                line.esv,
            ) {
                set.movement(m);
            }
        }
        for (k, t) in taxes.employees.iter().enumerate() {
            let emp = &employees[&t.employee];
            // The separate accrual documents of the month recorded their own PDFO and military levy
            // bases, so this document records the rest of the month's bases.
            if !t.psp.is_zero() {
                for m in tax_movements(emp.id, PayrollTax::Psp, p, t.pdfo_base, t.psp) {
                    set.movement(m);
                }
            }
            // The PDFO and the military levy by income feature.
            let parts = crate::payroll::calc::taxes::tax_parts(
                &env.kinds,
                &crate::payroll::calc::taxes::PartRates::of(&month_rates, emp),
                &rows,
                &emp.id,
                t.pdfo,
                t.military_levy,
            );
            for m in crate::payroll::documents::posting::part_movements(
                emp.id,
                p,
                &parts,
                t.own_pdfo_base - t.psp,
                t.own_military_levy_base,
            ) {
                set.movement(m);
            }
            let split = crate::payroll::calc::taxes::settlement_split(
                &env.kinds,
                &rows,
                &emp.id,
                t.pdfo,
                t.military_levy,
                crate::payroll::calc::taxes::diia_split_rates(&month_rates, emp),
            );
            let cells = [
                cell_of(doc, T_TAXES, k, "pdfo", t.pdfo)?,
                cell_of(doc, T_TAXES, k, "militaryLevy", t.military_levy)?,
            ];
            post_withholdings(ctx, &chart, emp.id, &emp.name, &split, p, cells, &mut set)?;
        }
        crate::payroll::calc::deductions::post(ctx, &chart, doc, p, &mut set)?;
        Ok(set)
    }
}

/// Why an accrual is not posted while its stored taxes do not match the current state
/// ([`taxes_stale`]). Posting rejects it with this text, and the form of the stored document warns
/// with it through the document's verdict ([`DocumentType::judge`]).
const STALE_TAXES: &str = "Податки в документі не відповідають нарахуванням або іншим документам. Перерахуйте документ («Заповнити» у формі або повторний розрахунок зарплати) і запишіть його.";

/// Whether the stored taxes and ESV of `doc` differ from what its rows give now (a card, a rate or
/// another document of the month changed after it was saved). This is the one rule of both the
/// posting validation and the verdict the form warns with ([`DocumentType::judge`]).
fn taxes_stale(env: &Env<'_>, doc: &Document, p: Period) -> Result<bool> {
    let fresh = crate::payroll::calc::taxes::compute_taxes(env, doc, p)?;
    let mut expected = doc.clone();
    crate::payroll::calc::taxes::write_taxes(&mut expected, &fresh);
    Ok(
        strip(expected.tables.get(T_TAXES)) != strip(doc.tables.get(T_TAXES))
            || strip(expected.tables.get(T_ESV)) != strip(doc.tables.get(T_ESV)),
    )
}

fn strip(rows: Option<&Vec<Row>>) -> Vec<Row> {
    rows.map(|rows| {
        rows.iter()
            .map(|r| {
                let mut r = r.clone();
                r.retain(|k, _| !k.ends_with('$'));
                r
            })
            .collect()
    })
    // saturate: an optional value that was not entered means none (0 / empty), as the form shows it
    .unwrap_or_default()
}

/// Invariants of the monthly payroll (`engine::typed::DocInvariants`): the month and the date in
/// it, the accruals or the separate accrual documents of the month, the employees of the
/// organization, the month of action (a recalculation: a past one), amounts not zero, days not
/// negative; then voluntary deductions within the pay (ст. 128 КЗпП), one posted payroll per month,
/// and stored taxes that match the current state. The document is read as a draft: a malformed
/// month is «no month», a malformed month of action is reported with its own text, a malformed
/// amount or days is not checked here (the generic checks report it), and a malformed tax value is
/// reported as the error of its field.
impl DocInvariants for PayrollAccrual {
    type Reading = DocDraft<PayrollAccrual>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let Some(p) = doc.header.period else {
            return Err(Error::field(
                PayrollAccrualHeader::F.period.name(),
                "Місяць нарахування має формат РРРР-ММ, наприклад 2026-03",
            ));
        };
        let (org, date) = (doc.doc.org, doc.doc.date);
        if !p.contains(date) {
            errors.push(FieldError::new(
                "date",
                format!(
                    "Дата документа має належати місяцю нарахування ({}); зазвичай це останній день місяця",
                    p.label_ua()
                ),
            ));
        }
        let env = Env::load(ctx, org)?;
        let rows = &doc.tables.accruals;
        if rows.is_empty()
            && crate::payroll::documents::interim::load_month(ctx, &org, p)?.is_empty()
        {
            errors.push(FieldError::new(
                T_ACCRUALS,
                "Немає нарахувань: виконайте розрахунок зарплати або додайте рядки",
            ));
        }
        let f = AccrualLine::F;
        for (i, row) in rows.iter().enumerate() {
            if let Some(emp) = row.employee
                && let Some(item) = ctx.catalog_item_opt(&emp.id())?
                && item.org != Some(org)
            {
                errors.push(ACCRUALS.row_error(
                    i,
                    f.employee,
                    format!("працівник «{}» належить іншій організації", item.name),
                ));
            }
            let action = if doc.malformed_in_row(ACCRUALS, i, f.action_period) {
                errors.push(ACCRUALS.row_error(
                    i,
                    f.action_period,
                    "період дії має формат РРРР-ММ",
                ));
                None
            } else {
                // saturate: an open end (no «по» date) is treated as the date it is compared with
                Some(row.action_period.unwrap_or(p))
            };
            let kind = row.kind.and_then(|k| env.kinds.get(&k.id()));
            if let (Some(k), Some(a)) = (kind, action)
                && k.method == Method::Retro
                && a >= p
            {
                errors.push(ACCRUALS.row_error(
                    i,
                    f.action_period,
                    format!(
                        "перерахунок стосується минулих періодів — період дії має бути ранішим за {}",
                        p.label_ua()
                    ),
                ));
            }
            if !doc.malformed_in_row(ACCRUALS, i, f.amount)
                && row.amount.is_none_or(|a| a.is_zero())
            {
                errors.push(ACCRUALS.row_error(
                    i,
                    f.amount,
                    "сума нарахування не може бути нульовою",
                ));
            }
            if row.days.is_some_and(|d| d < 0) {
                errors.push(ACCRUALS.row_error(i, f.days, "кількість днів не може бути від'ємною"));
            }
        }
        Error::check(std::mem::take(errors))?;
        // ст. 128 КЗпП: voluntary deductions may not make the pay negative
        let tf = TaxLine::F;
        doc.strict_fields(
            &[],
            &[
                TAXES.column(tf.to_pay),
                TAXES.column(tf.deductions),
                TAXES.column(tf.employee),
            ],
        )?;
        for t in &doc.tables.taxes {
            if t.to_pay.is_some_and(|a| a.is_negative())
                && t.deductions.is_some_and(|a| a.is_positive())
            {
                let name = match t.employee {
                    Some(e) => Employee::load(ctx, &e.id())?.name,
                    None => String::new(),
                };
                return Err(Error::field(
                    crate::payroll::calc::T_DEDUCTIONS,
                    format!(
                        "{name}: утримання перевищують суму до виплати — зменште добровільні утримання"
                    ),
                ));
            }
        }
        // One posted payroll per organization and month.
        let others = calc::PayrollDocs::load(ctx, &org, Some(AnyDocRef(doc.doc.id)))?;
        if let Some(ids) = others.by_period.get(&p)
            && let Some(other) = ids.first()
        {
            // saturate: a document without a title shows an empty one
            let title = ctx.document_title(other)?.unwrap_or_default();
            return Err(Error::business(format!(
                "За {} уже проведено «{title}». Внесіть зміни в той документ або скасуйте його проведення.",
                p.label_ua()
            )));
        }
        // The stored taxes must match the current state.
        if taxes_stale(&env, &doc.doc, p)? {
            return Err(Error::business(STALE_TAXES));
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(PayrollAccrualType)
        .typed::<PayrollAccrual>()
        .invariants()
        // Deducting an unspent advance (ст. 127 КЗпП, Дт 661 Кт 372) is a legal operation of the
        // mirror of 372.
        .legal_path("engine.accountable_matches_ledger");
    // The sheet prints the accrual, the advance and the report of the same name, so it is a form of
    // several targets, registered by the verb (the first form of the module; `print_forms` keeps
    // its order).
    m.print_form(print::payroll_sheet::PayrollSheet);
}

/// «Розрахунок застарів» of the stored accrual `doc`: a copy of it is filled by «Заповнити» and
/// recalculated as a save would do. If one of its totals (as the form labels them) would change,
/// the warning reads «Розрахунок застарів: Нараховано — було X, стане Y; …». A month that
/// «Заповнити» rejects (nobody worked, no month) gives no warning: the posting says why. The trial
/// runs inside the judgement of the document and is kept as its verdict, once per saved version and
/// state of the data it read.
fn stale_totals(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<String>> {
    let mut fresh = doc.clone();
    match crate::payroll::calc::fill::fill_rows(ctx, &mut fresh, false)
        .and_then(|()| calc::recompute(ctx, &mut fresh))
    {
        Ok(()) => {}
        Err(e) if matches!(e.code(), 1001 | 1006) => return Ok(None),
        Err(e) => return Err(e),
    }
    let t = PayrollAccrualTotals::F;
    let totals = [
        (t.accrued, "Нараховано"),
        (t.pdfo, "ПДФО"),
        (t.military_levy, "Військовий збір"),
        (t.esv, "ЄСВ"),
        (t.to_pay, "До виплати"),
    ];
    let mut changes = Vec::new();
    for (field, label) in totals {
        // saturate: a total the form does not hold is a zero amount
        let was = doc.totals.read(field)?.unwrap_or_default();
        // saturate: a total the form does not hold is a zero amount
        let now = fresh.totals.read(field)?.unwrap_or_default();
        if was != now {
            changes.push(format!(
                "{label} — було {}, стане {}",
                kernel::format_amount_ua(was),
                kernel::format_amount_ua(now)
            ));
        }
    }
    Ok((!changes.is_empty()).then(|| {
        format!(
            "Розрахунок застарів: {}. Дані, з яких його пораховано, змінилися після запису: перерахуйте документ («Заповнити») і запишіть його",
            changes.join("; ")
        )
    }))
}
