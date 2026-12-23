//! Explanations of wage indexation (Закон № 1282-XII, Порядок № 1078): the base month and where it
//! comes from, the CPI of the months and the thresholds exceeded, the indexed income within the
//! subsistence minimum, the fixed amount of a raise; also the recalculation of the indexation of
//! past months.
//!
//! The numbers come from the indexation rows of `payroll.accrual`, built on every recalculation
//! ([`crate::payroll::calc::indexation::rebuild`], origin `RECALC`) and filled for past months
//! ([`crate::payroll::calc::indexation`], `retro_indexation_rows_t`, origin `FILL`). The arithmetic
//! is in [`crate::payroll::domain::rules::indexation`].
//!
//! This rule also explains the row of the recalculation of a past month, not
//! `payroll.retro_recalc`: its number is the indexation of that month under the current data (the
//! nested trace `due`: the base month that a back-dated raise moved, the CPI, the minimum) less the
//! indexation accrued for it. Every branch of it is a branch of the indexation, and the norm that
//! makes the difference is п. 5 Порядку № 1078 (the month of a raise is the base month).
//!
//! [`register`] declares the rule: the norms checked against the primary sources (Закон № 1282-XII,
//! redaction of 30.04.2022; Порядок № 1078, 09.11.2021; Закон про Держбюджет-2026, 24.06.2026), the
//! operands and the reasons of the traces, the parameters, the option of the policy, the basis and
//! the cases that prove it.

use engine::Basis;

use crate::payroll::model::norms as payroll_norms;
use engine::explain::{CalcRule, CalcRules, Tone};
use engine::norms::keys;
use engine::prelude::*;
use engine::typed::TypedRow;
use kernel::trace::Unit;

use crate::domain::text::fmt_amount;
use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::calc::indexation::Due;
use crate::payroll::domain::rules::indexation::index_reasons as r;

/// The indexation of wages.
pub const INDEXATION: &str = "payroll.indexation";

/// Codes of the rules of this area.
pub const CODES: &[&str] = &[INDEXATION];

const SINCE: &str = "0.11.0";

/// Закон № 1282-XII, redaction 30.04.2022 (№ 2040-IX).
fn law_1282(article: &str) -> Basis {
    Basis::verified("Закон № 1282-XII", article, 2022, 4, 30)
}

/// Порядок № 1078, redaction 09.11.2021 (постанова КМУ № 1141).
fn order_1078(article: &str) -> Basis {
    Basis::verified("Порядок № 1078", article, 2021, 11, 9)
}

/// КЗпП as amended on 04.11.2026.
fn kzpp(article: &str) -> Basis {
    Basis::verified("КЗпП", article, 2026, 11, 4)
}

/// The law on the State Budget for 2026, redaction of 24.06.2026: under ст. 41, the CPI is counted
/// from January 2026.
fn budget_2026(article: &str) -> Basis {
    Basis::verified("Закон про Держбюджет-2026 № 4695-IX", article, 2026, 6, 24)
}

/// The note of an indexation row of the month (the column «Примітка» of `accruals`): the base
/// month, the growth, the indexed income, the fixed amount and the minimum of a combined job. These
/// are the values of the same calculation that the trace keeps, and the text is the one that the
/// documents, the print forms and the cases have.
pub fn row_note(d: &Due, main_income: Amount) -> String {
    let mut note = format!(
        "Індексація: базовий місяць {}, приріст ІСЦ {} %; дохід, що індексується, {} (не більше прожиткового мінімуму)",
        d.base_month.label_ua(),
        d.increments
            .value()
            .normalize()
            .to_string()
            .replace('.', ","),
        fmt_amount(d.indexed_income)
    );
    if d.fixed.is_positive() {
        note.push_str(&format!(
            "; фіксована величина {} (п. 5 Порядку № 1078)",
            fmt_amount(d.fixed)
        ));
    }
    if main_income.is_positive() {
        note.push_str(&format!(
            "; сумісництво — у межах прожиткового мінімуму з урахуванням зарплати за основним місцем {} (п. 7 Порядку № 1078)",
            fmt_amount(main_income)
        ));
    }
    // The row is rebuilt on every save, so deleting it has no effect. The note says why, since
    // otherwise Del and «−» would seem not to work.
    note.push_str(
        "; рядок розраховує програма при кожному збереженні: індексація обов'язкова (Закон № 1282-XII, Порядок № 1078), видалити рядок не можна — суму змінює базовий місяць у картці працівника або документ «Встановлення базового місяця індексації»",
    );
    note
}

/// The note for a row that recalculates the indexation of the past month `a` (reason
/// `INDEX_RECALC_PAST_MONTH` of its trace).
pub fn recalc_note(a: Period, due: Amount, base: Period, accrued: Amount) -> String {
    format!(
        "Перерахунок індексації за {}: належить {} (базовий місяць {}), нараховано {}",
        a.label_ua(),
        fmt_amount(due),
        base.label_ua(),
        fmt_amount(accrued)
    )
}

/// The calculation rule of the indexation.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<CalcRules>(
        CalcRule::new(INDEXATION, "Індексація заробітної плати")
            .norm(law_1282("ст. 2"))
            .norm(law_1282("ст. 4 ч. 1, 3, 4"))
            .norm(order_1078("п. 1-1, 4"))
            .norm(order_1078("додаток 1 п. 2"))
            .norm(budget_2026("ст. 41"))
            .operand("income", "Дохід місяця, що індексується", Unit::Money)
            .operand(
                "salary",
                "Оклад місяця за поточними кадровими даними",
                Unit::Money,
            )
            .operand(
                "otherIncome",
                "Інші нарахування місяця, що індексуються",
                Unit::Money,
            )
            .operand(
                "subsistenceMin",
                "Прожитковий мінімум для працездатних осіб",
                Unit::Money,
            )
            .operand(
                "mainIncome",
                "Зарплата за основним місцем роботи (внутрішнє сумісництво)",
                Unit::Money,
            )
            .operand(
                "timeShare",
                "Частка відпрацьованого часу місяця (з урахуванням ставки)",
                Unit::Coef,
            )
            .operand("workRate", "Ставка (частка повного робочого часу)", Unit::Coef)
            .operand("growth", "Приріст індексу споживчих цін", Unit::Percent)
            .operand(
                "increment",
                "Приріст індексу споживчих цін за одним перевищенням порогу",
                Unit::Percent,
            )
            .operand("hundred", "Сто (приріст і відсоток — у відсотках)", Unit::Coef)
            .operand("hundredIndex", "Сто відсотків (індекс без зростання)", Unit::Percent)
            .operand("noGrowth", "Приросту немає", Unit::Percent)
            .operand("zero", "Нуль", Unit::Money)
            .operand("fixed", "Фіксована величина індексації", Unit::Money)
            .operand(
                "newIncome",
                "Дохід після підвищення окладу",
                Unit::Money,
            )
            .operand("raise", "Сума підвищення доходу", Unit::Money)
            .operand(
                "accrued",
                "Індексацію за місяць уже нараховано проведеними документами",
                Unit::Money,
            )
            .operand("due", "Індексація, що належить за місяць", Unit::Money)
            .reason_norm(
                r::INDEX_BASE_BUDGET_LAW,
                Tone::Info,
                "базовий місяць {baseMonth} — установлено законом про Державний бюджет",
                budget_2026("ст. 41"),
            )
            .reason_norm(
                r::INDEX_BASE_POSITION,
                Tone::Info,
                "базовий місяць {baseMonth} — місяць останнього підвищення окладу за посадою новоприйнятого працівника",
                order_1078("п. 10-2"),
            )
            .reason_norm(
                r::INDEX_BASE_POSITION_CARD,
                Tone::Info,
                "базовий місяць {baseMonth} — місяць установлення окладу посади з її картки",
                order_1078("п. 10-2"),
            )
            .reason_norm(
                r::INDEX_BASE_NEW_POSITION,
                Tone::Warning,
                "базовий місяць {baseMonth} — місяць прийняття: посаду в базі раніше ніхто не обіймав, штатного розпису немає, тож її вважаємо новою (оклад установлено в місяці її запровадження)",
                order_1078("п. 10-2"),
            )
            .reason(
                r::INDEX_BASE_CARD,
                Tone::Info,
                "базовий місяць {baseMonth} — з картки працівника",
            )
            .reason(
                r::INDEX_BASE_DOCUMENT,
                Tone::Info,
                "базовий місяць {baseMonth} — документ «Встановлення базового місяця індексації» {document} від {documentDate}",
            )
            .reason_norm(
                r::INDEX_BASE_RAISE,
                Tone::Info,
                "базовий місяць {baseMonth} — місяць підвищення доходу на {raise}",
                order_1078("п. 5"),
            )
            .reason_norm(
                r::INDEX_BASE_LAW_SUPERSEDES,
                Tone::Info,
                "базовий місяць {baseMonth} — місяць закону про Державний бюджет, пізніший за власний базовий місяць працівника",
                budget_2026("ст. 41"),
            )
            .reason_norm(
                r::INDEX_THRESHOLD_EXCEEDED,
                Tone::Info,
                "індекс наростаючим підсумком {cumulative} у {month} перевищив поріг {threshold}: приріст {increment} з {from}",
                law_1282("ст. 4 ч. 1, 3, 4"),
            )
            .reason(
                r::INDEX_CPI_MISSING,
                Tone::Warning,
                "індекс споживчих цін за {month} не внесено: наступні місяці не враховано",
            )
            .reason_norm(
                r::INDEX_INCOME_CAPPED,
                Tone::Limit,
                "індексується дохід у межах {limit}: нараховано {income}",
                order_1078("п. 4"),
            )
            .reason_norm(
                r::INDEX_COMBO_MAIN_INCOME,
                Tone::Info,
                "внутрішнє сумісництво: прожитковий мінімум зменшено на зарплату за основним місцем {mainIncome}",
                // The income at the main place of work counts within the subsistence minimum (п. 7
                // абз. 1, not changed since 2003). Only internal combination is covered: external
                // combination (by a certificate), hourly work and civil-law contracts (абз. 2) are
                // not.
                order_1078("п. 7 абз. 1"),
            )
            .reason_norm(
                r::INDEX_PARTIAL_ACTUAL,
                Tone::Info,
                "неповний місяць (частка часу {timeShare}): індексується фактичний дохід місяця (облікова політика)",
                order_1078("п. 4"),
            )
            .reason_norm(
                r::INDEX_PARTIAL_PROPORTIONAL,
                Tone::Limit,
                "неповний місяць: прожитковий мінімум пропорційно відпрацьованому часу (частка {timeShare}, облікова політика)",
                order_1078("п. 4 абз. 6"),
            )
            .reason_norm(
                r::INDEX_TRIP_CONTRACT_WORKED,
                Tone::Info,
                "дні відрядження ({tripDays}) оплачено за умовами трудового договору — це відпрацьований час",
                kzpp("ст. 121 ч. 5"),
            )
            .reason_norm(
                r::INDEX_PART_TIME,
                Tone::Info,
                "неповний робочий час ({workRate} ставки): сума — з розрахунку повного робочого часу, виплачується пропорційно",
                order_1078("п. 4"),
            )
            .reason_norm(
                r::INDEX_FIXED_AMOUNT,
                Tone::Info,
                "підвищення доходу {raise} у {month} менше за індексацію {indexation}: різниця — фіксована величина",
                order_1078("п. 5"),
            )
            .reason_norm(
                r::INDEX_RAISE_COVERS,
                Tone::Info,
                "підвищення доходу {raise} у {month} не менше за індексацію {indexation}: фіксованої величини немає",
                order_1078("п. 5"),
            )
            .reason_norm(
                r::INDEX_DIIA_CITY_INDEXED,
                Tone::Info,
                "резидент Дія Сіті: індексація нараховується (норма «Дія Сіті: індексація зарплати працівників резидента» = {mode} з {validFrom}, перехідний період ч. 3 ст. 5 Закону № 1667-IX: {transition})",
                law_1282("ст. 2 ч. 7"),
            )
            .reason_norm(
                r::INDEX_CONTINUED_AFTER_SUSPENSION,
                Tone::Info,
                "облікова політика: продовжується приріст, що склався до зупинення індексації (2023 рік); нові перевищення з базового місяця закону додаються",
                order_1078("п. 5"),
            )
            .reason_norm(
                r::INDEX_RECALC_PAST_MONTH,
                Tone::Info,
                "перерахунок індексації за {month}: належить {due} (базовий місяць {baseMonth}), нараховано {accrued}",
                order_1078("п. 5"),
            )
            // The trace table (`domain::rules::indexation::CpiCount::table`).
            .table(
                "cpi",
                "Індекси споживчих цін від базового місяця",
                &[
                    ("period", "Місяць"),
                    ("index", "Індекс споживчих цін місяця"),
                    ("cumulative", "Наростаючий індекс"),
                    ("increment", "Приріст для індексації (поріг перевищено)"),
                    ("from", "Застосовується з місяця"),
                ],
            )
            .reads_norm(payroll_norms::CPI_MONTHLY.code())
            .reads_norm(payroll_norms::INDEXATION_THRESHOLD.code())
            .reads_norm(payroll_norms::INDEXATION_RESET_MONTH.code())
            .reads_norm(keys::SUBSISTENCE_MIN_ABLE.code())
            .reads_norm(payroll_norms::DIIA_INDEXATION.code())
            .policy("payroll", "indexationPartialMonth")
            .policy("payroll", "retroDepth")
            .subject(ACCRUAL_DOC, "field:accruals/*/amount")
            .help("payroll", "doc-payroll.accrual")
            .since(SINCE),
    );
}

/// The traces of the rows of a payroll document that recalculate the indexation of past months
/// (`accruals/<i>/amount`, origin `FILL`). The rows of each employee are filled again with
/// recording on (`retro_indexation_rows_t`), and a row of the fill is matched to a row of the
/// document by the employee, the kind, the month of action and the amount. The hook of the filled
/// values (`DocumentType::explain_filled`) or a test puts the traces; a row changed by hand has no
/// trace here. Reads nothing it does not need and changes nothing.
pub fn recalculation_traces(
    ctx: &ReadCtx<'_>,
    doc: &Document,
) -> Result<Vec<(usize, kernel::trace::Trace)>> {
    use crate::hr::Employee;
    use crate::hr::Timeline;
    use crate::payroll::calc::indexation::retro_indexation_rows_t;
    use crate::payroll::calc::{Env, PayrollDocs, T_ACCRUALS, doc_period};
    use crate::payroll::documents::payroll_accrual::model::AccrualLine;
    use crate::payroll::model::catalogs::accrual_kind::kind_codes;
    use crate::payroll::registers::payroll_accruals::{employee_accrual_facts, history_bound};
    use engine::typed::AnyDocRef;

    let Some(p) = doc_period(doc)? else {
        return Ok(Vec::new());
    };
    let env = Env::load(ctx, doc.org)?;
    let kind = env.kinds.by_code(kind_codes::INDEXATION)?.id;
    let rows = doc.rows(T_ACCRUALS);
    let f = AccrualLine::F;
    let past = |r: &Row| -> Result<bool> {
        Ok(r.read(f.kind)?.map(|k| k.id()) == Some(kind)
            && r.read(f.action_period)?.is_some_and(|a| a != p))
    };
    let mut employees: Vec<Id> = Vec::new();
    for r in rows {
        if !past(r)? {
            continue;
        }
        if let Some(e) = r.read(f.employee)?.map(|e| e.id())
            && !employees.contains(&e)
        {
            employees.push(e);
        }
    }
    if employees.is_empty() {
        return Ok(Vec::new());
    }
    let docs = PayrollDocs::load(ctx, &doc.org, Some(AnyDocRef(doc.id)))?;
    let bound = history_bound(doc);
    let mut out = Vec::new();
    for emp_id in employees {
        let emp = Employee::load(ctx, &emp_id)?;
        let tl = Timeline::load(ctx, &doc.org, &emp)?;
        let facts = crate::payroll::calc::History::new(
            emp.reference(),
            bound,
            Some(AnyDocRef(doc.id)),
            employee_accrual_facts(
                ctx,
                &doc.org,
                emp.reference(),
                bound,
                Some(AnyDocRef(doc.id)),
            )?,
        );
        let filled = retro_indexation_rows_t(
            &env,
            &emp,
            &tl,
            p,
            &facts,
            &docs,
            bound,
            Some(AnyDocRef(doc.id)),
            true,
        )?;
        for (row, traces) in filled {
            let mut at = None;
            for (i, r) in rows.iter().enumerate() {
                if past(r)?
                    && r.read(f.employee)?.map(|e| e.id()) == Some(emp_id)
                    && r.read(f.action_period)? == Some(row.action)
                    && r.read_or_default(f.amount)? == row.amount
                {
                    at = Some(i);
                    break;
                }
            }
            if let Some(i) = at {
                out.extend(traces.into_iter().map(|(_, t)| (i, t)));
            }
        }
    }
    Ok(out)
}
