//! The XML of the electronic form **S0500913**: № 9-ЗЕЗ (квартальна) «Звіт про експорт-імпорт
//! послуг» за бланком наказу Держстату від 23.04.2024 № 132 (the format is додаток 2 до Порядку
//! подання електронної звітності до органів державної статистики).
//!
//! The rows are those of the report `trade.stat_9zez` ([`super::form::build`]); every row of the
//! form becomes one `ROWNUM` of its table:
//!
//! * розділи 1, 2 (`T1…` / `T2…`): гр. А–К (`G1S`–`G8S`), гр. 1 (`G9`);
//! * 3.2.1 / 4.2.1 (ділові подорожі) in `T3…` / `T4…`, 3.2.2 / 4.2.2 (особисті) in `T5…` / `T6…`:
//!   країна й валюта (`G1S`–`G4S`), then three columns per purpose (найменування, код, вартість).
//!
//! A template exists only for blank № 132 (I кв. 2025 – IV кв. 2026). Держстат has not published a
//! template for blank № 203 (from I кв. 2027; stat.gov.ua, «Формати звітних документів 2027»). For
//! those quarters there is only the report, and the package ends with IV кв. 2026 (`valid_to`).

use engine::prelude::*;
use regforms::{
    FieldSpec, FillRequest, Filled, FormData, FormPackage, TaxPeriodKind, Term, derzhstat,
};

use super::STAT_9ZEZ;
use super::edition::EDITION_132;
use super::form::{FormRow, Part, build};
use crate::model::norms::STAT_9ZEZ_DUE_DAY;
use crate::rules::TradeNotice;
use engine::notice::Notice;

/// The table of a row and the first of the three columns of its purpose (travel).
fn table_of(row: &FormRow) -> (&'static str, Option<u32>) {
    // saturate: a row without the purpose of the trip belongs to no table of purposes
    let purpose = row.travel_purpose.as_deref().unwrap_or_default();
    // 3.2.1 / 4.2.1: відрядження, сезонні робітники, інші ділові; 3.2.2 / 4.2.2: освітні,
    // оздоровчі, туристичні, інші особисті (`form::travel_place`)
    let (business, index) = super::form::TravelPurpose::slot(purpose);
    let first = Some(5 + 3 * index);
    match (row.part, business) {
        (Part::ExportServices, _) => ("T1", None),
        (Part::ImportServices, _) => ("T2", None),
        (Part::ExportTravel, true) => ("T3", first),
        (Part::ExportTravel, false) => ("T5", first),
        (Part::ImportTravel, true) => ("T4", first),
        (Part::ImportTravel, false) => ("T6", first),
    }
}

fn put(d: &mut FormData, tag: String, n: u32, v: &str) {
    if !v.is_empty() {
        d.cell(&tag, n, v);
    }
}

/// The S0500913 values for the rows of the form.
pub fn data_of(rows: &[FormRow]) -> FormData {
    let mut d = FormData::new("S0500913");
    let mut counts: std::collections::BTreeMap<&str, u32> = Default::default();
    for row in rows {
        let (t, first) = table_of(row);
        let n = {
            let c = counts.entry(t).or_default();
            *c += 1;
            *c
        };
        let col = |g: u32, text: bool| format!("{t}RXXXXG{g}{}", if text { "S" } else { "" });
        match first {
            None => {
                put(&mut d, col(1, true), n, &row.service_name);
                put(&mut d, col(2, true), n, &row.service_code);
                put(&mut d, col(3, true), n, &row.country_name);
                put(&mut d, col(4, true), n, &row.country_code);
                put(&mut d, col(5, true), n, &row.currency_name);
                put(&mut d, col(6, true), n, &row.currency_code);
                put(
                    &mut d,
                    col(7, true),
                    n,
                    // saturate: a row without a permit leaves its cell blank
                    row.permit.as_deref().unwrap_or_default(),
                );
                put(
                    &mut d,
                    col(8, true),
                    n,
                    // saturate: a row without a resolution leaves its cell blank
                    row.resolution.as_deref().unwrap_or_default(),
                );
                d.cell(&col(9, false), n, row.value.decimal());
            }
            Some(g) => {
                put(&mut d, col(1, true), n, &row.country_name);
                put(&mut d, col(2, true), n, &row.country_code);
                put(&mut d, col(3, true), n, &row.currency_name);
                put(&mut d, col(4, true), n, &row.currency_code);
                put(&mut d, col(g, true), n, &row.service_name);
                put(&mut d, col(g + 1, true), n, &row.service_code);
                d.cell(&col(g + 2, false), n, row.value.decimal());
            }
        }
    }
    d
}

/// S0500913: the quarters of the form № 132.
pub fn s0500913_package() -> FormPackage {
    let package = FormPackage::new("S0500913")
        .title("№ 9-ЗЕЗ (квартальна) «Звіт про експорт-імпорт послуг»")
        .norm("наказ Держстату від 23.04.2024 № 132 (зі звіту за І квартал 2025 року по IV квартал 2026 року); з І кварталу 2027 року — бланк наказу № 203, його електронного шаблону Держстат ще не опублікував: за ці квартали — лише звіт «№ 9-ЗЕЗ» з кодами граф; не пізніше 10-го числа місяця, наступного за звітним періодом")
        .periods(&[regforms::InYear::Quarter])
        .valid_from(EDITION_132.from)
        .deadline(
            &[TaxPeriodKind::Quarter],
            Term::DayOfNextMonthInForce(STAT_9ZEZ_DUE_DAY),
            "",
        )
        .source(STAT_9ZEZ, json!({}))
        // Sections 1 and 2: the tables of the form with columns А–К and 1.
        .table(services_table("1", "Розділ 1. Експорт послуг (крім подорожей)"))
        .table(services_table("2", "Розділ 2. Імпорт послуг (крім подорожей)"));
    // № 132 is replaced by № 203 from the I quarter of 2027: its last quarter bounds the package
    match EDITION_132.to {
        Some(to) => package.valid_to(to),
        None => package,
    }
}

/// Fills S0500913 from [`build`]; problems in the data of the report block the export.
pub fn fill_s0500913(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let quarter = req.period.end().quarter();
    let f = build(ctx, req.org, req.period.year_of().get(), quarter)?;
    if f.edition.code != EDITION_132.code {
        return Err(Error::business(format!(
            "№ 9-ЗЕЗ за {} квартал {} подається за бланком {}: електронного шаблону цього бланка Держстат ще не опублікував — скористайтеся звітом «№ 9-ЗЕЗ» з кодами граф",
            quarter,
            req.period.year_of(),
            f.edition.order
        )));
    }
    let mut d = data_of(&f.rows);
    d.set("REP_PERNM", derzhstat::period_name(&req.period));
    let mut out = if f.is_empty() {
        d.set("ZERO_ZVIT", 1);
        Filled::new(d).notice(Notice::new(TradeNotice::Stat9zezZeroReport,
            "Операцій з експорту-імпорту послуг за квартал немає: файл подається з позначкою «відсутність даних»; причину оберіть у програмі подання",
        ))
    } else {
        Filled::new(d)
    };
    for name in &f.missing_country {
        out = out.error_text(format!(
            "Нерезидент «{name}» без країни реєстрації: заповніть країну в картці контрагента (гр. В, Г)"
        ));
    }
    for name in &f.ukraine {
        out = out.error_text(format!(
            "Контрагент «{name}» — нерезидент з країною «Україна»: код 804 у № 9-ЗЕЗ не допускається"
        ));
    }
    for name in &f.missing_kzep {
        out = out.error_text(format!(
            "Послуга «{name}» без коду КЗЕП: заповніть «Код послуги за КЗЕП» у картці номенклатури (гр. А, Б)"
        ));
    }
    for line in &f.not_positive {
        out = out.notice(Notice::new(
            TradeNotice::Stat9zezRowNotPositive,
            format!("Рядок {line} — сума за квартал не більша за нуль: рядок не подається"),
        ));
    }
    if f.has_part(Part::ExportTravel) || f.has_part(Part::ImportTravel) {
        out = out.notice(Notice::new(TradeNotice::Stat9zezTravelPersons,
            "Подорожі: кількість осіб (таблиці 3.1.x, 4.1.x; N1–N14) програма не рахує — заповніть її в програмі подання",
        ));
    }
    if let Some(due) = f.deadline {
        out = out.deadline(due);
    }
    Ok(out)
}

/// Registers S0500913.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(s0500913_package(), fill_s0500913));
}

/// Розділ `n` (1 — експорт, 2 — імпорт) of the form: columns А–К and 1 of its table
/// (`T<n>RXXXXG…`).
fn services_table(n: &str, title: &str) -> regforms::TableSpec {
    let tag = |g: &str| format!("T{n}RXXXXG{g}");
    let cols: [(String, &str, &str); 9] = [
        (tag("1S"), "А", "Найменування послуги за КЗЕП"),
        (tag("2S"), "Б", "Код послуги за КЗЕП"),
        (tag("3S"), "В", "Назва країни за ПККС"),
        (tag("4S"), "Г", "Код країни"),
        (tag("5S"), "Д", "Назва валюти за ПКВ"),
        (tag("6S"), "Е", "Код валюти"),
        (tag("7S"), "Ж", "Номер дозволу"),
        (tag("8S"), "К", "Номер постанови"),
        (tag("9"), "1", "Вартість, тис. од. валюти контракту"),
    ];
    cols.into_iter()
        .fold(regforms::TableSpec::new(n, title), |t, (tag, g, label)| {
            t.column(FieldSpec::column(&tag, g, label))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_is_valid() {
        let p = s0500913_package();
        assert!(p.problems().is_empty(), "{:?}", p.problems());
        assert_eq!(p.valid_to.map(|v| (v.year(), v.month())), Some((2026, 12)));
    }
}
