//! `payroll.diia_city_report`, «Дані для звіту про відповідність резидента Дія Сіті вимогам»
//! (ст. 13 Закону № 1667-IX; the statements of ч. 4 in the order of the form of постанова КМУ
//! № 1492): both average monthly pays for every month, the average number of specialists for every
//! month, the share of qualified income by kind of activity, and the signatures of the head and the
//! chief accountant. It does not include the auditor's opinion.

use engine::prelude::*;
use kernel::CurAmount;
use print::data::{self, Col, Table};
use print::format;

use crate::payroll::queries::diia::annual::ReportKind;
use crate::payroll::reports::diia_city_annual::{ANNUAL_REPORT, report_of, share_notice};
use crate::print::common::source;

const TEMPLATE: &str = include_str!("../../../../../templates/diia_city_report.typ");

/// Code of the form.
pub const REPORT_FORM: &str = "payroll.diia_city_report";

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.print_form(ReportForm);
}

/// The print form of the report `payroll.diia_city_annual`.
pub struct ReportForm;

fn opt_amount(a: Amount, show: bool) -> String {
    if show {
        format::amount(a)
    } else {
        String::new()
    }
}

fn opt_eur(d: Option<CurAmount>) -> String {
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    d.map(|d| format::amount(d.amount())).unwrap_or_default()
}

impl PrintForm for ReportForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(REPORT_FORM, "Дані для звіту про відповідність (Мінцифри)")
            .report(ANNUAL_REPORT)
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, .. } = input else {
            return Err(Error::internal(
                "«Дані для звіту про відповідність» друкуються зі звіту",
            ));
        };
        let (org_id, year, r) = report_of(ctx, params)?;
        let r = match r {
            Ok(r) => r,
            Err(why) => return no_report(ctx, &org_id, year, why.message()),
        };
        let org = ctx.organization(&org_id, r.to)?;
        let name = if org.full_name.is_empty() {
            org.name.clone()
        } else {
            org.full_name.clone()
        };
        let mut pay = Table::new(vec![
            Col::text("Місяць", 2),
            Col::number("Курс € НБУ на 1-ше число"),
            Col::number("1 200 € у гривнях"),
            Col::number("Середня винагорода за виплатами (довідково), грн"),
            Col::number("За виплатами (довідково), €"),
            Col::number("Середня винагорода за нарахуваннями, грн"),
            Col::number("За нарахуваннями, €"),
            Col::text("Вимогу виконано", 2),
        ])
        .numbers();
        let mut headcount = Table::new(vec![
            Col::text("Місяць", 2),
            Col::number(
                "Середньооблікова кількість працівників і гіг-спеціалістів (→ у цілих одиницях)",
            ),
            Col::text("Вимогу (не менше 9) виконано", 2),
            Col::text("Вимоги місяця", 2),
        ])
        .numbers();
        for (n, m) in r.months.iter().enumerate() {
            let c = &m.c;
            let month = format!("{}. {}", n + 1, m.period.label_ua());
            pay.row(vec![
                month.clone(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                c.rate.map(|r| format::rate(r.rate())).unwrap_or_default(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                c.threshold_uah.map(format::amount).unwrap_or_default(),
                opt_amount(c.avg_pay, c.paid_specialists > 0),
                opt_eur(c.avg_pay_eur),
                opt_amount(c.avg_accrued, c.accrued_specialists > 0),
                opt_eur(c.avg_accrued_eur),
                m.avg_mark().to_string(),
            ]);
            headcount.row(vec![
                month,
                // Compared with 9 in whole units (Інструкція № 286).
                format!(
                    "{} → {}",
                    c.specialists.format_ua(),
                    c.headcount.whole_total()
                ),
                if m.headcount_ok { "так" } else { "ні" }.to_string(),
                m.state.label().to_string(),
            ]);
        }
        pay.fit_width(data::LANDSCAPE_WIDTH_MM);
        headcount.fit_width(data::LANDSCAPE_WIDTH_MM);
        let mut share = Table::new(vec![
            Col::text("Вид діяльності (ч. 4 ст. 5 Закону № 1667-IX)", 5),
            Col::number("Чистий дохід від реалізації, грн"),
            Col::number("Роялті, грн"),
            Col::number("Разом, грн"),
            Col::text("Кваліфікований", 1),
        ])
        .numbers();
        for l in &r.share.lines {
            share.row(vec![
                l.label(),
                format::amount_or_blank(l.revenue),
                format::amount_or_blank(l.royalty),
                format::amount(l.total()),
                if l.qualified() { "так" } else { "ні" }.to_string(),
            ]);
        }
        share.bold_row(vec![
            "Загальний дохід".into(),
            String::new(),
            String::new(),
            format::amount(r.share.total),
            String::new(),
        ]);
        share.bold_row(vec![
            "Кваліфікований дохід".into(),
            String::new(),
            String::new(),
            format::amount(r.share.qualified),
            String::new(),
        ]);
        share.fit_width(data::LANDSCAPE_WIDTH_MM);
        let (title, period_label) = match r.kind {
            ReportKind::Annual => (
                "Дані для річного звіту про відповідність резидента Дія Сіті вимогам",
                "Річний (ч. 3 ст. 13 Закону № 1667-IX)",
            ),
            ReportKind::Initial => (
                "Дані для початкового звіту про відповідність резидента Дія Сіті вимогам",
                "Початковий, три перші повні місяці (ч. 2 ст. 13 Закону № 1667-IX)",
            ),
        };
        let subtitle = format!(
            "за період {} – {}",
            format::date(r.from),
            format::date(r.to)
        );
        let share_value = r
            .share
            .share
            .map(|s| format!("{} відсотків", format::amount(Amount::new(s.value()))))
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            .unwrap_or_else(|| "—".into());
        let data = json!({
            "frame": data::report_frame(title, &subtitle, true),
            "title": title,
            "subtitle": subtitle,
            "info": [
                ["Резидент Дія Сіті", name],
                [org.code_label.clone(), org.code.clone()],
                ["Дата набуття статусу резидента", format::date(r.status_date)],
                ["Звіт", period_label],
                ["Строк подання до Мінцифри", format!("не пізніше {}", format::date(r.deadline))],
            ],
            "pay_title": "1. Розмір середньої місячної винагороди працівникам та гіг-спеціалістам за кожен календарний місяць (п. 2 ч. 4 ст. 13; п. 2 ч. 1 ст. 5 Закону № 1667-IX)",
            "pay": pay.to_json(),
            "headcount_title": "2. Середньооблікова кількість працівників та гіг-спеціалістів за підсумками кожного місяця (п. 3 ч. 4 ст. 13; п. 3 ч. 1 ст. 5)",
            "headcount": headcount.to_json(),
            "share_title": "3. Частка кваліфікованого доходу у загальному доході (п. 4 ч. 4 ст. 13; п. 4 ч. 1 ст. 5)",
            "share": share.to_json(),
            "share_info": [
                ["Загальний дохід за звітний період", if r.share.total.is_positive() { "отримував" } else { "не отримував" }],
                ["Частка кваліфікованого доходу", share_value],
                ["Висновок", share_notice(&r.share).message().to_string()],
            ],
            "note": "Середня винагорода — нарахування місяця на кількість осіб, яким нараховано (практика Мінцифри й ДПС; за нею оцінено вимогу 1 200 €), і, довідково, сума виплат (до утримання податків), здійснених у місяці, на кількість осіб, яким їх здійснено (п. 12 ч. 1 ст. 1 Закону № 1667-IX). Середньооблікову кількість порівняно з 9 у цілих одиницях за Інструкцією № 286. Звіт подається разом з незалежним висновком суб'єкта аудиторської діяльності (ч. 2, 3 ст. 13), який програма не формує.",
            "signatures": [
                data::signature("Керівник", data::DIRECTOR_POSITION, &org.director_name),
                data::signature("Головний бухгалтер", "", &org.accountant_name),
            ],
        });
        let file = match r.kind {
            ReportKind::Annual => format!("Дія Сіті звіт про відповідність {}", r.to.format("%Y")),
            ReportKind::Initial => format!(
                "Дія Сіті початковий звіт про відповідність {}",
                r.to.format("%Y-%m")
            ),
        };
        Ok(source(TEMPLATE, data, file))
    }
}

/// The page of a year without the report: the reason (not a resident, no preferential month).
fn no_report(ctx: &PrintCtx<'_>, org: &Id, year: i32, why: &str) -> Result<PrintSource> {
    let date = kernel::dates::year_last_day(year).unwrap_or_else(|| ctx.today());
    let org = ctx.organization(org, date)?;
    let title = "Дані для звіту про відповідність резидента Дія Сіті вимогам";
    let subtitle = format!("за {year} рік");
    let name = if org.full_name.is_empty() {
        org.name.clone()
    } else {
        org.full_name.clone()
    };
    let data = json!({
        "frame": data::report_frame(title, &subtitle, true),
        "title": title,
        "subtitle": subtitle,
        "info": [["Організація", name]],
        "empty": true,
        "note": why,
    });
    Ok(source(
        TEMPLATE,
        data,
        format!("Дія Сіті звіт про відповідність {year}"),
    ))
}
