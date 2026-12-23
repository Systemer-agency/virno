//! Report `payroll.stat_3borg` «№ 3-борг (місячна) «Звіт про заборгованість з оплати праці»»: rows
//! 2010–2050 with the codes of the form (наказ Держстату від 15.04.2024 № 115; electronic form
//! S0220104) as of the 1st of the month after the reporting one, with a breakdown by person and
//! month of accrual ([`crate::payroll::reports::stat::arrears`]). The report has no XML: the
//! accountant moves the figures into «Кабінет респондента» or M.E.Doc (the XML is built from the
//! same data by [`crate::payroll::reports::stat::forms::borg3`]). Without a debt it is a zero
//! report marked «Відсутнє явище, яке спостерігається» (Роз'яснення розд. ІІ п. 1), because it is
//! filed every month.

use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, ReportParams};

use crate::domain::text::fmt_date;
use crate::hr::Calendar;
use crate::payroll::reports::common::{StatRow, read_params, stat_columns};
use crate::payroll::reports::stat::arrears::{Arrears, Category, Lot};
use crate::payroll::reports::stat::editions::{BORG3_ROWS, NO_DATA_REASON};
use crate::payroll::reports::stat::forms::borg3;

pub const STAT_3BORG: &str = "payroll.stat_3borg";

/// `payroll.stat_3borg`.
pub struct Stat3Borg;

/// The parameters of № 3-борг: the organization and the reporting month.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct Borg3Params {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(
        label = "Звітний місяць",
        hint = "Звіт складається на 1-ше число наступного місяця"
    )]
    pub period: Period,
}

impl Report for Stat3Borg {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            STAT_3BORG,
            "№ 3-борг (місячна) «Звіт про заборгованість з оплати праці»",
        )
        .params(Borg3Params::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: Borg3Params = read_params(params)?;
        let (org, period) = (p.org.id(), p.period);
        let c = StatRow::F;
        let (f, a) = borg3(ctx, &org, period)?;
        let ed = f.edition;
        let mut r = ReportResult::new(
            format!("{} на {}", ed.form, fmt_date(a.date)),
            format!(
                "Звітний місяць — {}; бланк — {}{}; подати до {} (бланк: не пізніше 7-го числа кожного місяця; {}) територіальному органу Держстату",
                period.label_ua(),
                ed.order,
                if ed.electronic.is_empty() {
                    String::new()
                } else {
                    format!(", електронна форма {}", ed.electronic)
                },
                fmt_date(f.due()),
                f.due_note
            ),
            stat_columns("Усього (гр. 1)"),
        );
        let label = |code: &str| {
            BORG3_ROWS
                .iter()
                .find(|(c, _)| *c == code)
                .map(|(_, l)| *l)
                // saturate: a report or a read method shows a missing value as empty (0 / blank);
                // it writes nothing to the books
                .unwrap_or_default()
        };
        // saturate: a missing key or an empty list adds nothing, so the total is zero
        let value = |code: &str| f.get(code, 1).unwrap_or_default();
        let detail = |cat: Category, previous_years: bool| -> Vec<ReportRow> {
            let year = chrono::Datelike::year(&a.date);
            a.of(cat)
                .filter(|l| !previous_years || l.month.is_none_or(|m| m.year() < year))
                .map(detail_row)
                .collect()
        };
        let mut r2010 = ReportRow::new(0)
            .cell(c.line.name(), "2010")
            .cell(c.label.name(), label("2010"))
            .cell(c.value.name(), value("2010"));
        r2010.children = detail(Category::Wage, false);
        r.rows.push(r2010);
        let mut r2020 = ReportRow::new(0)
            .cell(c.line.name(), "2020")
            .cell(c.label.name(), label("2020"))
            .cell(c.value.name(), value("2020"));
        r2020.children = detail(Category::Wage, true);
        r.rows.push(r2020);
        r.rows.push(
            ReportRow::new(0)
                .cell(c.line.name(), "2030")
                .cell(c.label.name(), label("2030"))
                .cell(c.value.name(), value("2030")),
        );
        let mut r2040 = ReportRow::new(0)
            .cell(c.line.name(), "2040")
            .cell(c.label.name(), label("2040"))
            .cell(c.value.name(), value("2040"));
        r2040.children = detail(Category::SickEmployer, false);
        r.rows.push(r2040);
        r.rows.push(
            ReportRow::new(0)
                .cell(c.line.name(), "2050")
                .cell(c.label.name(), label("2050"))
                .cell(c.value.name(), value("2050")),
        );
        if f.no_data {
            r.rows.push(ReportRow::new(0).cell(
                c.label.name(),
                format!("Інформація щодо відсутності даних: V — «{NO_DATA_REASON}»"),
            ));
        }
        r.notices(f.notices.iter().cloned());
        notices(ctx, &mut r, &a, period)?;
        Ok(r)
    }
}

fn detail_row(l: &Lot) -> ReportRow {
    let what = match (l.month, l.doc_date) {
        (Some(m), Some(d)) if l.opening => format!(
            "{}: нараховано за {} (вступний залишок на {})",
            l.name,
            m.label_ua(),
            fmt_date(d)
        ),
        (Some(m), _) => format!("{}: нараховано за {}", l.name, m.label_ua()),
        (None, _) => format!(
            "{}: залишок без документа нарахування (введення залишків, ручна операція), рах. {}",
            l.name, l.account
        ),
    };
    let c = StatRow::F;
    let mut row = ReportRow::new(1)
        .cell(c.label.name(), what)
        .amount(c.amount.name(), l.debt);
    if let Some(d) = l.doc {
        row = row.drill(c.amount.name(), Drill::document(d));
    }
    row
}

fn notices(ctx: &ReadCtx<'_>, r: &mut ReportResult, a: &Arrears, period: Period) -> Result<()> {
    // The salary deadline for the reporting month: under ч. 1 ст. 115 КЗпП it is «не пізніше семи
    // днів після закінчення періоду»; under ч. 2, a day off moves the payment to the day before.
    let due = crate::payroll::queries::pay_terms::month_due(ctx, &Calendar::load(ctx)?, period)?;
    let upcoming: Amount = a.not_yet_due().map(|l| l.debt).sum();
    if upcoming.is_positive() {
        r.notice(engine::notice::Notice::new(crate::payroll::rules::notices::PayrollStatNotice::StatBorgNotYetDue, format!(
            "Не виплачено нарахованого за {} — {} грн: у цей звіт не входить; строк остаточного розрахунку — не пізніше {} (ч. 1, 2 ст. 115 КЗпП; колективний договір може встановити раніший день); не виплачене до кінця {} потрапить у звіт на {}",
            period.label_ua(),
            crate::domain::text::fmt_amount(upcoming),
            fmt_date(due),
            period.next().label_ua(),
            fmt_date(period.next().next().first_day())
        )));
    }
    // The opening debt counts as accrued in the month of the opening balances.
    let opening: Vec<&Lot> = a
        .lots
        .iter()
        .filter(|l| l.opening && l.category == Category::Wage)
        .collect();
    if let Some((month, date)) = opening.first().and_then(|l| l.month.zip(l.doc_date)) {
        let total: Amount = opening.iter().map(|l| l.debt).sum();
        r.notice(engine::notice::Notice::new(crate::payroll::rules::notices::PayrollStatNotice::StatBorgOpeningMonth, format!(
            "Вступний залишок рах. 661 на {} ({} грн) програма вважає нарахованим за {} — останній місяць перед початком обліку: місяць нарахування у вступних залишках не вказують. Невиплачене з нього стає боргом у звіті на {} (Роз'яснення Держстату до № 3-борг, розд. II п. 2, 3). Якщо в залишку є зарплата за давніші місяці, не виплачена вчасно, вона вже є заборгованістю — додайте її до рядків 2010–2030 самостійно",
            fmt_date(date),
            crate::domain::text::fmt_amount(total),
            month.label_ua(),
            fmt_date(month.next().next().first_day())
        )));
    }
    if a.lots
        .iter()
        .any(|l| (l.month.is_none() || l.opening) && l.category == Category::Outside)
    {
        r.notice(engine::notice::Notice::new(
            crate::payroll::rules::notices::PayrollStatNotice::StatBorgOutsideUnknown,
            "Залишок на рахунку 663 без документа нарахування (введення залишків, ручна операція) в звіт не включено: вид виплати невідомий — перевірте, чи немає в ньому заборгованості з оплати праці",
        ));
    }
    r.notice(engine::notice::Notice::new(
        crate::payroll::rules::notices::PayrollReportNotice::ReportMethodNote,
        "Подають респонденти, включені Держстатом до сукупності (перевірте на stat.gov.ua, «Моя звітність»); без заборгованості звіт подається щомісяця з позначкою «Відсутнє явище, яке спостерігається». Депонування програма не веде: неотримана з вини працівника зарплата теж показується боргом",
    ));
    Ok(())
}

/// The report's places in the menu, in order, registered with it as `Menu::place` (the metadata do
/// not place the type). The form is for legal entities, as on the Держстат forms tab
/// (`PayerKind::of_code`): form 3-борг (наказ Держстату від 15.04.2024 № 115) says «Подають:
/// юридичні особи».
pub(crate) fn placements() -> [Placement; 1] {
    [Placement::new("reporting", "regulatory", 62)
        .label("3-борг: заборгованість з оплати праці")
        .visible(Visibility::all([
            Visibility::flag(engine::ProfileFlag::HasEmployees),
            Visibility::legal_entity(),
        ]))]
}
