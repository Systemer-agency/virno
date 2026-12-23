//! Report `payroll.stat_1pv_quarterly` «№ 1-ПВ (квартальна) «Звіт із праці»»: розділи I–V with the
//! row and column codes of the form (наказ Держстату від 15.04.2024 № 117; electronic form
//! S0301121), each quarter calculated on its own («на дискретній основі», Роз'яснення кв. розд. І
//! п. 8). [`crate::payroll::reports::stat::forms::pv_quarterly`] computes the values (the XML uses
//! the same data); the report only renders them with the row names
//! ([`crate::payroll::reports::stat::editions::PV_QUARTERLY_ROWS`]).

use engine::prelude::*;
use engine::report::{Params, params_object};
use engine::typed::{ReportRow, ReportRowValues};

use crate::domain::text::fmt_date;
use crate::payroll::reports::stat::StatValue;
use crate::payroll::reports::stat::editions::PV_QUARTERLY_ROWS;
use crate::payroll::reports::stat::forms::{pv_quarterly, stat_quarter};
use kernel::Exact;

pub const STAT_1PV_QUARTERLY: &str = "payroll.stat_1pv_quarterly";

/// Quarters of the parameter (the external numbers of the quarters).
pub const QUARTERS: &[(&str, &str)] = &[
    ("1", "I квартал"),
    ("2", "II квартал"),
    ("3", "III квартал"),
    ("4", "IV квартал"),
];

/// `payroll.stat_1pv_quarterly`.
pub struct Stat1PvQuarterly;

/// A row of the quarterly № 1-ПВ: a line of the form and its three columns.
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct QuarterRow {
    #[column(label = "Код рядка")]
    pub line: Option<String>,
    #[column(label = "Назва показника")]
    pub label: Option<String>,
    #[column(label = "Гр. 1")]
    pub c1: Option<StatValue>,
    #[column(label = "Гр. 2")]
    pub c2: Option<StatValue>,
    #[column(label = "Гр. 3")]
    pub c3: Option<StatValue>,
}

impl Report for Stat1PvQuarterly {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(STAT_1PV_QUARTERLY, "№ 1-ПВ (квартальна) «Звіт із праці»").params(vec![
            FieldMeta::reference("org", "Організація", "organization").required(),
            FieldMeta::int("year", "Рік").required(),
            FieldMeta::enumeration("quarter", "Квартал", QUARTERS)
                .required()
                .default_value(json!("1")),
        ])
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = params_object(params)?;
        let org = Params(&p).org()?;
        let year = p
            .opt_i64("year")?
            .ok_or_else(|| Error::field("year", "Не заповнено поле «Рік»"))?;
        // Takes the enumeration value («1»…«4»); the API also accepts a number.
        let quarter = p
            .get("quarter")
            // saturate: a report or a read method shows a missing value as empty (0 / blank); it
            // writes nothing to the books
            .and_then(|v| v.as_i64().or_else(|| v.as_str()?.trim().parse().ok()))
            .ok_or_else(|| Error::field("quarter", "Оберіть квартал"))?;
        let period = stat_quarter(
            i32::try_from(year).map_err(|_| Error::field("year", "Некоректний рік"))?,
            u32::try_from(quarter).map_err(|_| Error::field("quarter", "Оберіть квартал"))?,
        )?;
        let f = pv_quarterly(ctx, &org, period)?;
        let mut r = ReportResult::new(
            format!("{} за {} квартал {} року", f.edition.form, quarter, year),
            format!(
                "Бланк — {}{}; подати до {} (бланк: не пізніше 7-го числа місяця, наступного за звітним періодом; {})",
                f.edition.order,
                if f.edition.electronic.is_empty() {
                    String::new()
                } else {
                    format!(", електронна форма {}", f.edition.electronic)
                },
                fmt_date(f.due()),
                f.due_note
            ),
            QuarterRow::columns(),
        );
        for d in PV_QUARTERLY_ROWS {
            if d.q4_only && quarter != 4 {
                continue;
            }
            if let Some(s) = d.section {
                r.rows.push(
                    ReportRow::new(0)
                        .style(RowStyle::Group)
                        .cell(QuarterRow::F.label.name(), s),
                );
            }
            let value = |col: u8| f.get(d.code, col).map(|v| StatValue::from(Exact::new(v)));
            r.rows.push(ReportRow::of(
                1,
                &QuarterRow {
                    line: Some(d.code.to_string()),
                    label: Some(d.label.to_string()),
                    c1: value(1),
                    c2: value(2),
                    c3: value(3),
                },
            ));
        }
        r.notices(f.notices);
        r.notice(engine::notice::Notice::new(
            crate::payroll::rules::notices::PayrollReportNotice::ReportMethodNote,
            "Позаштатні (ряд. 7030, 7040): середня кількість — за днями дії договорів, з округлених місячних значень; гіг-спеціалісти — як працюючі за цивільно-правовими договорами (гіг-контракт — цивільно-правовий договір, ст. 1 Закону № 1667-IX). Розділ V програма не веде — заповніть з колективного договору",
        ));
        Ok(r)
    }
}

/// The report's places in the menu, in order, registered with it as `Menu::place` (the metadata do
/// not place the type). The form is for legal entities, as on the Держстат forms tab
/// (`PayerKind::of_code`): the survey's target population is «юридичні особи (та їх відокремлені
/// підрозділи…)» (Методологічні положення ДСС «Обстеження підприємств із питань статистики праці»,
/// наказ Держстату від 06.01.2022 № 3, розд. III п. 1).
pub(crate) fn placements() -> [Placement; 1] {
    [Placement::new("reporting", "regulatory", 61)
        .label("1-ПВ (квартальна): звіт із праці")
        .visible(Visibility::all([
            Visibility::flag(engine::ProfileFlag::HasEmployees),
            Visibility::legal_entity(),
        ]))]
}
