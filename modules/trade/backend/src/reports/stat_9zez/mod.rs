//! «№ 9-ЗЕЗ (квартальна) "Звіт про експорт-імпорт послуг"» (`trade.stat_9zez`): the Держстат form
//! as a report with the column letters and numbers of the form, for copying by hand into «Кабінет
//! респондента». The XML of the electronic form S0500913 (blank № 132) is built from the same rows
//! ([`xml`]).
//!
//! * The edition depends on the reporting quarter ([`edition`]): № 132 (I кв. 2025 – IV кв. 2026,
//!   two decimals) and № 203 (from I кв. 2027: one decimal, гр. А1 in the report for the IV
//!   quarter, гр. 2 «код основного способу постачання», гр. 3 «частка», row 1000).
//! * A row is a КЗЕП service × the country of the nonresident (ПК КС) × the currency of the
//!   contract (ПКВ, [`pkv`]) × the permit (гр. Ж) × the resolution (гр. К): «Вартість експорту тієї
//!   самої послуги, наданої тій самій країні та в тій самій валюті контракту, зазначається як
//!   загальна їх вартість» (Роз'яснення від 09.06.2025, розд. II п. 8). The total of the row is
//!   rounded, not each document, and half up (unverified).
//! * The value is in thousands of units of the currency of the contract (розд. IІ п. 2, 5, 8);
//!   Держстат converts it into dollars itself (МП № 231, ІІ.2).
//! * Section 04 of КЗЕП (travel) goes to sections 3–4 (III–IV), into tables 3.2.x / 4.2.x by the
//!   purpose of the subsection; the number of persons (3.1.x / 4.1.x) is filled in by hand.
//! * A nonresident without a country, or a service without a КЗЕП code, is shown in a row with
//!   blank columns and a note, and named in the notices: data are missing on the card.
//! * Every row drills down into the documents of its sum.
//!
//! The figures are computed by [`form::build`] (the rows of the form as data). This module only
//! renders them, so an XML of the form can take the same rows.

pub mod collect;
pub mod edition;
pub mod form;
pub mod pkv;
pub mod xml;

use engine::notice::{EngineRecordNotice, Notice};
use engine::prelude::*;
use engine::report::{ColumnKey, params_object};

use crate::rules::TradeNotice;
use edition::Edition;
use form::{Form, FormRow, Part, quarter_label};

/// Report code.
pub const STAT_9ZEZ: &str = "trade.stat_9zez";

pub struct Stat9ZezReport;

/// The columns of the form, with their letters and numbers. [`columns`] adds the columns of an
/// edition (А1, 2, 3 in № 203). «1. Вартість» and «3. Частка» are decimals of the form (neither
/// money nor a quantity, and there is no typed column of that kind yet), so they remain [`VALUE`]
/// and [`SHARE`] of type `decimal`.
const SECTION: ColumnKey<String> = ColumnKey::flow("section");
const A1: ColumnKey<String> = ColumnKey::flow("a1");
const SERVICE_NAME: ColumnKey<String> = ColumnKey::flow("serviceName");
const SERVICE_CODE: ColumnKey<String> = ColumnKey::flow("serviceCode");
const COUNTRY_NAME: ColumnKey<String> = ColumnKey::flow("countryName");
const COUNTRY_CODE: ColumnKey<String> = ColumnKey::flow("countryCode");
const CURRENCY_NAME: ColumnKey<String> = ColumnKey::flow("currencyName");
const CURRENCY_CODE: ColumnKey<String> = ColumnKey::flow("currencyCode");
const PERMIT: ColumnKey<String> = ColumnKey::flow("permit");
const RESOLUTION: ColumnKey<String> = ColumnKey::flow("resolution");
const MODE: ColumnKey<String> = ColumnKey::flow("mode");
const AMOUNT: ColumnKey<Amount> = ColumnKey::flow("amount");
const NOTE: ColumnKey<String> = ColumnKey::flow("note");
/// «1. Вартість, тис. од. валюти контракту» (a decimal of the form).
const VALUE: &str = "value";
/// «3. Частка основного способу, %» (a decimal of the form).
const SHARE: &str = "share";
/// The type of the decimal columns of the form.
const DECIMAL: &str = "decimal";

fn columns(e: &Edition) -> Vec<Column> {
    let mut cols = vec![SECTION.column("Розділ / таблиця, графи бланка")];
    if e.supply_mode {
        cols.push(A1.column("А1. Квартал"));
    }
    cols.extend([
        SERVICE_NAME.column("А. Найменування послуги (КЗЕП)"),
        SERVICE_CODE.column("Б. Код послуги (КЗЕП)"),
        COUNTRY_NAME.column("В. Назва країни (ПК КС)"),
        COUNTRY_CODE.column("Г. Код країни (ПК КС)"),
        CURRENCY_NAME.column("Д. Назва валюти (ПКВ)"),
        CURRENCY_CODE.column("Е. Код валюти (ПКВ)"),
        PERMIT.column("Ж. Номер дозволу"),
        RESOLUTION.column("К. Номер постанови"),
        Column::new(
            VALUE,
            if e.decimals == 1 {
                "1. Вартість, тис. од. валюти контракту (1 знак)"
            } else {
                "1. Вартість, тис. од. валюти контракту (2 знаки)"
            },
            DECIMAL,
        ),
    ]);
    if e.supply_mode {
        cols.push(MODE.column("2. Код основного способу постачання"));
        cols.push(Column::new(
            SHARE,
            "3. Частка основного способу, %",
            DECIMAL,
        ));
    }
    cols.push(AMOUNT.column("Сума у валюті договору, без ПДВ"));
    cols.push(NOTE.column("Примітка"));
    cols
}

impl Report for Stat9ZezReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            STAT_9ZEZ,
            "№ 9-ЗЕЗ «Звіт про експорт-імпорт послуг» (квартальна)",
        )
        .params(vec![
            FieldMeta::reference("org", "Організація", "organization").required(),
            FieldMeta::int("year", "Рік").plain().required(),
            FieldMeta::enumeration(
                "quarter",
                "Квартал",
                &[
                    ("1", "I квартал"),
                    ("2", "II квартал"),
                    ("3", "III квартал"),
                    ("4", "IV квартал"),
                ],
            )
            .required(),
        ])
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = params_object(params)?;
        let org = engine::report::Params(&p).org()?;
        let year = i32::try_from(p.get_i64("year")?)
            // saturate: the error becomes the field error «Вкажіть рік звіту» right below
            .ok()
            .filter(|y| (2000..=2100).contains(y))
            .ok_or_else(|| Error::field("year", "Вкажіть рік звіту"))?;
        let quarter: u32 = p
            .text_of("quarter", "Квартал")?
            .parse()
            // saturate: the error becomes the field error «Оберіть квартал» right below
            .ok()
            .filter(|q| (1..=4).contains(q))
            .ok_or_else(|| Error::field("quarter", "Оберіть квартал: 1, 2, 3 або 4"))?;
        Ok(render(&form::build(ctx, org, year, quarter)?))
    }
}

/// One row of the form as a row of the report, with the documents of its sum.
fn report_row(e: &Edition, r: &FormRow) -> ReportRow {
    let section = r
        .travel_place
        .clone()
        .unwrap_or_else(|| r.part.number(e).to_string());
    let mut row = ReportRow::new(1)
        .put(&SECTION, &section)
        .put(&SERVICE_NAME, &r.service_name)
        .put(&SERVICE_CODE, &r.service_code)
        .put(&COUNTRY_NAME, &r.country_name)
        .put(&COUNTRY_CODE, &r.country_code)
        .put(&CURRENCY_NAME, &r.currency_name)
        .put(&CURRENCY_CODE, &r.currency_code)
        .cell(VALUE, r.value.decimal())
        .put(&AMOUNT, &r.amount)
        .put_opt(&PERMIT, r.permit.as_ref())
        .put_opt(&RESOLUTION, r.resolution.as_ref())
        .put_opt(&A1, r.a1.map(|q| q.to_string()).as_ref())
        .put_opt(&MODE, r.mode.map(str::to_string).as_ref());
    if let Some(s) = r.share {
        row = row.cell(SHARE, s.value());
    }
    if !r.notes.is_empty() {
        row = row.put(&NOTE, &r.notes.join("; "));
    }
    for x in &r.entries {
        let name = format!("{}: {}, {}", x.doc_title, x.counterparty_name, x.item_name);
        row = row.child(
            ReportRow::new(2)
                .put(&SERVICE_NAME, &name)
                .put(&AMOUNT, &x.amount)
                .drill_row(SERVICE_NAME.key(), &[AMOUNT.key()], &Drill::document(x.doc)),
        );
    }
    row
}

/// The report of a form: the sections in the order of the form, row 1000, the notices.
fn render(f: &Form) -> ReportResult {
    let e = f.edition;
    let mut rows: Vec<ReportRow> = Vec::new();
    if let Some(marks) = f.row_1000 {
        let quarters: Vec<String> = marks
            .iter()
            .enumerate()
            .filter(|(_, m)| **m)
            .map(|(i, _)| format!("V — {} квартал (гр. {})", i + 1, i + 1))
            .collect();
        let text = format!(
            "За які квартали поточного року подаються дані у звіті за 4 квартал: {}",
            quarters.join(", ")
        );
        rows.push(
            ReportRow::new(0)
                .style(RowStyle::Group)
                .put(&SECTION, &"1000".to_string())
                .put(&SERVICE_NAME, &text),
        );
    }
    let mut current: Option<Part> = None;
    for r in &f.rows {
        if current != Some(r.part) {
            current = Some(r.part);
            rows.push(
                ReportRow::new(0)
                    .style(RowStyle::Group)
                    .put(&SECTION, &r.part.number(e).to_string())
                    .put(&SERVICE_NAME, &r.part.title(e).to_string()),
            );
        }
        rows.push(report_row(e, r));
    }

    let mut notices = Vec::new();
    // Explains how to copy the rows over by hand, only when there are rows.
    if !f.is_empty() {
        notices.push(Notice::new(
            TradeNotice::Stat9zezManualTransfer,
            format!(
                "Для ручного перенесення в «Кабінет респондента» (statzvit.ukrstat.gov.ua): вартість — у тисячах одиниць валюти договору, {}, без ПДВ; рядок — послуга (КЗЕП) × країна (ПК КС) × валюта (ПКВ); дата — дата акта (реалізації або надходження послуг)",
                if e.decimals == 1 {
                    "з одним десятковим знаком"
                } else {
                    "із двома знаками після коми"
                }
            ),
        ));
    }
    if f.is_empty() {
        notices.push(Notice::new(
            TradeNotice::Stat9zezZeroReport,
            "Експорту й імпорту послуг з нерезидентами за квартал немає. Респондент подає звіт і без даних: у блоці «Інформація щодо відсутності даних» поставте «V» і причину «Відсутнє явище, яке спостерігається» (Роз'яснення Держстату щодо форми № 9-ЗЕЗ, розд. I п. 7)",
        ));
    }
    for name in &f.missing_country {
        notices.push(Notice::new(
            EngineRecordNotice::NonresidentCountryMissing,
            format!(
                "Контрагент «{name}» — нерезидент без країни реєстрації: заповніть «Країна реєстрації» в картці контрагента (гр. В, Г)"
            ),
        ));
    }
    for name in &f.ukraine {
        notices.push(Notice::new(
            EngineRecordNotice::NonresidentCountryUkraine,
            format!(
                "Контрагент «{name}» — нерезидент з країною «Україна»: у звіті № 9-ЗЕЗ код 804 не допускається (Роз'яснення, розд. II п. 4)"
            ),
        ));
    }
    for name in &f.missing_kzep {
        notices.push(Notice::new(
            TradeNotice::Stat9zezKzepMissing,
            format!(
                "Послуга «{name}» без коду КЗЕП: заповніть «Код послуги за КЗЕП» у картці номенклатури (гр. А, Б)"
            ),
        ));
    }
    for line in &f.not_positive {
        notices.push(Notice::new(
            TradeNotice::Stat9zezRowNotPositive,
            format!(
                "Рядок {line} — сума за квартал не більша за нуль (коригування реалізацій попередніх кварталів): рядок не подається"
            ),
        ));
    }
    if f.has_part(Part::ExportTravel) || f.has_part(Part::ImportTravel) {
        notices.push(Notice::new(
            TradeNotice::Stat9zezTravelPersons,
            format!(
                "Подорожі: кількість осіб-резидентів, які одержували послуги під час подорожей (таблиці {}), програма не рахує — вкажіть її вручну",
                match (f.has_part(Part::ExportTravel), f.has_part(Part::ImportTravel)) {
                    (true, true) => "3.1.x і 4.1.x",
                    (true, false) => "3.1.x",
                    _ => "4.1.x",
                }
            ),
        ));
    }

    let due = f
        .deadline
        .map(|d| format!(", подати до {}", kernel::format_date_ua(d)))
        // saturate: no deadline for the period: the title names none
        .unwrap_or_default();
    let mut result = ReportResult::new(
        "№ 9-ЗЕЗ «Звіт про експорт-імпорт послуг»",
        format!(
            "{} {} року; бланк за {}{due}",
            quarter_label(f.quarter),
            f.year,
            e.order
        ),
        columns(e),
    );
    result.rows = rows;
    result.notices(notices);
    result
}

/// Where the report appears in the menu, in order. Registered with the report as `Menu::place`,
/// because the metadata do not place the type.
pub(crate) fn placements() -> [Placement; 1] {
    [
        Placement::new("reporting", "regulatory", 70)
            .label("9-ЗЕЗ: експорт-імпорт послуг (Держстат)"),
    ]
}

#[cfg(test)]
mod tests {
    use super::form::{Part, thousands, travel_place};
    use super::*;

    fn a(s: &str) -> Amount {
        Amount::new(s.parse::<Decimal>().unwrap())
    }

    // 91 250,50 → 91,2505 → 91,25 (№ 132) / 91,3 (№ 203); 0,45 → 0,5 half up
    #[test]
    fn thousands_rounded_half_up() {
        assert_eq!(
            thousands(a("91250.50"), 2),
            "91.25".parse::<Decimal>().unwrap()
        );
        assert_eq!(
            thousands(a("91250.50"), 1),
            "91.3".parse::<Decimal>().unwrap()
        );
        assert_eq!(
            thousands(a("12345.67"), 2),
            "12.35".parse::<Decimal>().unwrap()
        );
        assert_eq!(thousands(a("450.00"), 1), "0.5".parse::<Decimal>().unwrap());
        assert_eq!(thousands(a("85.40"), 2), "0.09".parse::<Decimal>().unwrap());
    }

    #[test]
    fn travel_columns_by_edition() {
        assert_eq!(
            travel_place(Part::ImportTravel, "BUSINESS", &edition::EDITION_132),
            "4.2.1, гр. 7–9"
        );
        assert_eq!(
            travel_place(Part::ImportTravel, "BUSINESS", &edition::EDITION_203),
            "4.2.1, гр. 11–15"
        );
        assert_eq!(
            travel_place(Part::ExportTravel, "PERSONAL", &edition::EDITION_132),
            "3.2.2, гр. 10–12"
        );
    }
}
