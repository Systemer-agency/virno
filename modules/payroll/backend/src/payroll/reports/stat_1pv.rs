//! Report `payroll.stat_1pv` «№ 1-ПВ (місячна) «Звіт із праці»»: the indicators of розділ I with
//! the row codes of the form (наказ Держстату від 15.04.2024 № 117; electronic form S0301016),
//! which the accountant moves into «Кабінет респондента» or M.E.Doc by hand (regforms builds the
//! XML of the electronic form from the same data).
//!
//! * 1020: the wage fund of all employees (Інструкція № 5 п. 1.3–1.6): the accruals of the fund's
//!   kinds ([`crate::payroll::model::catalogs::accrual_kind::WageFund`]) for every person (staff,
//!   combined jobs, civil-law and gig contracts (п. 2.1.8, п. 1.5 абз. 2), the dismissed); vacation
//!   pay follows the vacation days that fall in the month (п. 1.6.1);
//! * 1030: PDFO on the same sums («крім тимчасової непрацездатності»: none on sick pay or other
//!   payments outside the fund), accrued in the month (П-3 (а)), without the military levy;
//! * 1040: the average number of staff ([`crate::payroll::reports::stat::staff`]);
//! * 1060: the hours worked by the staff ([`crate::payroll::reports::stat::hours`]);
//! * 1070: the part of 1020 that goes to staff in the average list in the month of the accrual
//!   (п. 1.5 абз. 3).
//!
//! The report's notices are the checks of the form (Роз'яснення розд. І п. 8) and the explanation
//! of a change against the previous month of 25 % in 1040 or 10 % in the average wage.
//!
//! [`crate::payroll::reports::stat::forms::pv_monthly`] computes the values (the XML uses the same
//! data); the report renders them with the row names and a breakdown by person.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::FieldSet;

use crate::domain::text::fmt_date;
use crate::payroll::reports::common::{
    StatMonthParams, StatRow, payslip_drill, read_params, stat_columns,
};
use crate::payroll::reports::stat::editions::{NO_DATA_REASON, PV_MONTHLY_ROWS};
use crate::payroll::reports::stat::forms::pv_monthly;
use crate::payroll::reports::stat::fund::FundLine;

/// Code of the report.
pub const STAT_1PV: &str = "payroll.stat_1pv";

pub struct Stat1PvMonthly;

impl Report for Stat1PvMonthly {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(STAT_1PV, "№ 1-ПВ (місячна) «Звіт із праці»")
            .params(StatMonthParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: StatMonthParams = read_params(params)?;
        let (org, period) = (p.org.id(), p.period);
        let c = StatRow::F;
        let (f, m) = pv_monthly(ctx, &org, period)?;
        let mut r = ReportResult::new(
            format!("{} за {}", f.edition.form, period.label_ua()),
            format!(
                "Бланк — {}{}; подати до {} (бланк: не пізніше 7-го числа місяця, наступного за звітним періодом; {}) територіальному органу Держстату",
                f.edition.order,
                if f.edition.electronic.is_empty() {
                    String::new()
                } else {
                    format!(", електронна форма {}", f.edition.electronic)
                },
                fmt_date(f.due()),
                f.due_note
            ),
            stat_columns("За звітний місяць (гр. 1)"),
        );
        let labels: BTreeMap<&str, &str> = PV_MONTHLY_ROWS.iter().copied().collect();
        let row = |code: &str| {
            let mut x = ReportRow::new(0)
                .cell(c.line.name(), code)
                .cell(c.label.name(), labels[code]);
            if let Some(v) = f.get(code, 1) {
                x = x.cell(c.value.name(), v);
            }
            x
        };
        // Breaks the rows down by person.
        let mut r1020 = row("1020");
        for (name, (sum, staff)) in by_person(&m.lines, FundLine::in_fund, |l| l.amount) {
            r1020 = r1020.child(
                ReportRow::new(1)
                    .cell(
                        c.label.name(),
                        format!(
                            "{name}{}",
                            if staff {
                                ""
                            } else {
                                " (поза штатом 1070)"
                            }
                        ),
                    )
                    .amount(c.amount.name(), sum),
            );
        }
        r.rows.push(r1020);
        let mut r1030 = row("1030");
        for (name, (sum, _)) in by_person(&m.lines, FundLine::in_fund, |l| l.pdfo) {
            r1030 = r1030.child(
                ReportRow::new(1)
                    .cell(c.label.name(), name)
                    .amount(c.amount.name(), sum),
            );
        }
        r.rows.push(r1030);
        r.rows.push(row("1040").child(ReportRow::new(1).cell(c.label.name(),
            format!(
                "Сума облікової кількості за календарні дні ÷ {} днів = {} (округлення за правилом парної цифри)",
                period.days(),
                crate::payroll::reports::stat::even_digit(kernel::Exact::new(m.average.decimal()), 3)
            ),
        )));
        let mut r1060 = row("1060");
        if !m.from_timesheet {
            r1060 = r1060.child(ReportRow::new(1).cell(c.label.name(),
                "Табель за місяць не проведено: години — за графіком роботи і проведеними документами (відпустки, лікарняні, відрядження)",
            ));
        }
        r.rows.push(r1060);
        let mut r1070 = row("1070");
        for (name, (sum, _)) in by_person(&m.lines, FundLine::in_staff_fund, |l| l.amount) {
            let emp = m
                .lines
                .iter()
                .find(|l| l.name == name)
                .map(|l| l.employee.to_string())
                // saturate: a report or a read method shows a missing value as empty (0 / blank);
                // it writes nothing to the books
                .unwrap_or_default();
            r1070 = r1070.child(
                ReportRow::new(1)
                    .cell(c.label.name(), &name)
                    .amount(c.amount.name(), sum)
                    .drill(c.amount.name(), payslip_drill(&org, period, &emp)),
            );
        }
        r.rows.push(r1070);
        if f.no_data {
            r.rows.push(ReportRow::new(0).cell(
                c.label.name(),
                format!("Інформація щодо відсутності даних: V — «{NO_DATA_REASON}»"),
            ));
        }
        r.notices(f.notices);
        r.notice(engine::notice::Notice::new(
            crate::payroll::rules::notices::PayrollReportNotice::ReportMethodNote,
            "Подають респонденти, включені Держстатом до вибірки (перевірте на stat.gov.ua, «Моя звітність»). Гроші — у тис. грн з одним знаком, кількість і години — у цілих числах, округлення за правилом парної цифри",
        ));
        Ok(r)
    }
}

/// Sums of the lines that pass `pick` by person name: `(sum, staff)`.
fn by_person(
    lines: &[FundLine],
    pick: fn(&FundLine) -> bool,
    value: fn(&FundLine) -> Amount,
) -> BTreeMap<String, (Amount, bool)> {
    let mut out: BTreeMap<String, (Amount, bool)> = BTreeMap::new();
    for l in lines.iter().filter(|l| pick(l)) {
        let e = out.entry(l.name.clone()).or_insert((Amount::ZERO, false));
        e.0 += value(l);
        e.1 |= l.in_staff_fund();
    }
    out
}

/// The report's places in the menu, in order, registered with it as `Menu::place` (the metadata do
/// not place the type). The form is for legal entities, as on the Держстат forms tab
/// (`PayerKind::of_code`): the survey's target population is «юридичні особи (та їх відокремлені
/// підрозділи…)» (Методологічні положення ДСС «Обстеження підприємств із питань статистики праці»,
/// наказ Держстату від 06.01.2022 № 3, розд. III п. 1).
pub(crate) fn placements() -> [Placement; 1] {
    [Placement::new("reporting", "regulatory", 60)
        .label("1-ПВ (місячна): звіт із праці")
        .visible(Visibility::all([
            Visibility::flag(engine::ProfileFlag::HasEmployees),
            Visibility::legal_entity(),
        ]))]
}
