//! The XML of the Держстат electronic forms made from the payroll (format: додаток 2 до Порядку
//! подання електронної звітності до органів державної статистики, наказ Держкомстату від 12.01.2011
//! № 3):
//!
//! * **S0301016**: № 1-ПВ (місячна) «Звіт із праці», наказ Держстату від 15.04.2024 № 117;
//! * **S0301121**: № 1-ПВ (квартальна), the same наказ;
//! * **S0220104**: № 3-борг (місячна) «Звіт про заборгованість з оплати праці», наказ Держстату від
//!   15.04.2024 № 115.
//!
//! The values come from the reports `payroll.stat_1pv`, `payroll.stat_1pv_quarterly`,
//! `payroll.stat_3borg`: one function computes the cells of the form
//! ([`crate::payroll::reports::stat::forms`]), and the template maps cell `(row, column)` to its
//! XSD element. `regforms::autofill` fills the body header (ЄДРПОУ, name, КВЕД, OBL/RAY, КАТОТТГ,
//! the signer, the phone). The program has no electronic template for the editions before 2025
//! (наказ № 128, № 195): the form applies from January 2025 (`valid_from`), and the reports cover
//! earlier periods.

use engine::notice::Notice;
use engine::prelude::*;
use regforms::{
    FieldSpec, FillRequest, Filled, FormData, FormPackage, TaxPeriodKind, Term, derzhstat,
};

use crate::payroll::model::norms::{STAT_1PV_DUE_DAY, STAT_3BORG_DUE_DAY};
use crate::payroll::reports::stat::editions::{BORG3_ROWS, PV_MONTHLY_ROWS, PV_QUARTERLY_ROWS};
use crate::payroll::reports::stat::forms::{
    StatForm, borg3, pv_monthly, pv_quarterly, stat_quarter,
};
use crate::payroll::rules::notices::PayrollStatNotice;

/// The explanation of a deviation that the form asks for (`N1`, `N2`): the accountant's text, a
/// request parameter.
fn explanation(name: &str, label: &str) -> FieldMeta {
    FieldMeta::text(name, label)
        .hint("Заповніть, якщо звіт показує повідомлення «Пояснення…»: основна причина відхилення")
}

/// S0301016 — № 1-ПВ (місячна).
pub fn s0301016_package() -> FormPackage {
    let mut p = FormPackage::new("S0301016")
        .title("№ 1-ПВ (місячна) «Звіт із праці»")
        .norm("наказ Держстату від 15.04.2024 № 117 (зі звіту за січень 2025 року); не пізніше 7-го числа місяця, наступного за звітним")
        .periods(&[regforms::InYear::Month])
        .valid_from(kernel::period!(2025, 1))
        .deadline(
            &[TaxPeriodKind::Month],
            Term::DayOfNextMonthInForce(STAT_1PV_DUE_DAY),
            "",
        )
        .stat_calendar(
            crate::payroll::reports::stat::editions::ROW_PV_MONTHLY,
            crate::payroll::model::norms::STAT_DEADLINE_CALENDAR,
        )
        .source(crate::payroll::reports::stat_1pv::STAT_1PV, json!({}))
        .param(explanation(
            "n1",
            "Пояснення: причина відхилення середньооблікової кількості (ряд. 1040)",
        ))
        .param(explanation(
            "n2",
            "Пояснення: причина відхилення середньої заробітної плати",
        ));
    for (code, label) in PV_MONTHLY_ROWS {
        p = p.field(FieldSpec::new(&format!("A{code}"), code, label));
    }
    p
}

/// The arithmetic controls of S0301121, as the form states them (наказ Держстату від 15.04.2024
/// № 117): «Фонд оплати праці штатних працівників, усього (ряд.5020 + ряд.5030 + ряд.5060)». The
/// same formulas present the section's values in thousands (`regforms::presented`).
pub fn s0301121_checks() -> Vec<regforms::Check> {
    vec![
        regforms::Check::new(
            "A5010 = A5020 + A5030 + A5060",
            "Рядок 5010 = 5020 + 5030 + 5060 (фонд оплати праці штатних працівників)",
        ),
        // Роз'яснення щодо показників № 1-ПВ (квартальна) від 28.11.2024, розд. IV п. 2
        regforms::Check::new(
            "A5030 >= A5040 + A5050 + A5051 + A5052",
            "Рядок 5030 ≥ 5040 + 5050 + 5051 + 5052 (додаткова заробітна плата)",
        ),
        regforms::Check::new(
            "A5060 >= A5070 + A5080",
            "Рядок 5060 ≥ 5070 + 5080 (інші заохочувальні та компенсаційні виплати)",
        ),
    ]
}

/// S0301121 — № 1-ПВ (квартальна).
pub fn s0301121_package() -> FormPackage {
    let mut p = FormPackage::new("S0301121")
        .title("№ 1-ПВ (квартальна) «Звіт із праці»")
        .norm("наказ Держстату від 15.04.2024 № 117 (зі звіту за І квартал 2025 року); не пізніше 7-го числа місяця, наступного за звітним періодом")
        .periods(&[regforms::InYear::Quarter])
        .valid_from(kernel::period!(2025, 3))
        .deadline(
            &[TaxPeriodKind::Quarter],
            Term::DayOfNextMonthInForce(STAT_1PV_DUE_DAY),
            "",
        )
        .stat_calendar(
            crate::payroll::reports::stat::editions::ROW_PV_QUARTERLY,
            crate::payroll::model::norms::STAT_DEADLINE_CALENDAR,
        );
    for c in s0301121_checks() {
        p = p.check(c);
    }
    for r in PV_QUARTERLY_ROWS {
        for col in r.cols {
            if let Some(tag) = pv_quarterly_tag(r.code, *col) {
                p = p.field(FieldSpec::new(&tag, r.code, r.label).graph(&col.to_string()));
            }
        }
    }
    p
}

/// S0220104 — № 3-борг (місячна).
pub fn s0220104_package() -> FormPackage {
    let mut p = FormPackage::new("S0220104")
        .title("№ 3-борг (місячна) «Звіт про заборгованість з оплати праці»")
        .norm("наказ Держстату від 15.04.2024 № 115 (зі звіту за січень 2025 року); не пізніше 7-го числа кожного місяця")
        .periods(&[regforms::InYear::Month])
        .valid_from(kernel::period!(2025, 1))
        .deadline(
            &[TaxPeriodKind::Month],
            Term::DayOfNextMonthInForce(STAT_3BORG_DUE_DAY),
            "",
        )
        .stat_calendar(
            crate::payroll::reports::stat::editions::ROW_BORG3,
            crate::payroll::model::norms::STAT_DEADLINE_CALENDAR,
        )
        .source(crate::payroll::reports::stat_3borg::STAT_3BORG, json!({}))
        .param(explanation(
            "n1",
            "Пояснення: причина відхилення суми заборгованості (ряд. 2010)",
        ));
    for (code, label) in BORG3_ROWS {
        p = p.field(FieldSpec::new(&format!("A{code}_1"), code, label));
    }
    p
}

/// The S0301121 element of a cell: `A<row>_<col>` in розділ I; `A` (люд.год) / `B` (осіб) in розділ
/// II; `A<row>` in розділи III, V; `A` / `B` / `C` by column in розділ IV.
pub fn pv_quarterly_tag(row: &str, col: u8) -> Option<String> {
    let n: u32 = row.parse().ok()?;
    let letter = |c: u8| match c {
        1 => Some('A'),
        2 => Some('B'),
        3 => Some('C'),
        _ => None,
    };
    Some(match n {
        3000..=3999 => format!("A{row}_{col}"),
        4000..=4999 | 7000..=7999 => format!("{}{row}", letter(col)?),
        5000..=5999 | 8000..=8999 if col == 1 => format!("A{row}"),
        _ => return None,
    })
}

/// The cells of a [`StatForm`] as template values. A report with no data («Відсутнє явище, яке
/// спостерігається») is filed with only the mark `ZERO_ZVIT`, without its zero cells; the form
/// says: «У випадку відсутності даних необхідно поставити … позначку».
fn data_of<F: kernel::Form>(
    code: &str,
    f: &StatForm<F>,
    tag: impl Fn(&str, u8) -> Option<String>,
) -> Result<(FormData, Vec<Notice>)> {
    let mut d = FormData::new(code);
    let mut warnings = f.notices.clone();
    if f.no_data {
        d.set("ZERO_ZVIT", 1);
        warnings.push(Notice::new(
            PayrollStatNotice::StatNoData,
            "Даних за період немає: файл подається з позначкою «відсутність даних»; причину відсутності даних оберіть у програмі подання",
        ));
        return Ok((d, warnings));
    }
    for ((row, col), v) in &f.cells {
        let t = tag(row.as_str(), *col).ok_or_else(|| {
            Error::internal(format!(
                "{code}: немає елемента XSD для ряд. {row} гр. {col}"
            ))
        })?;
        d.set(&t, *v);
    }
    Ok((d, warnings))
}

/// The respondent's address parts (`FIRM_CITY`, `FIRM_STREET`, `FIRM_DOM1`, `FIRM_KORPUS`,
/// `FIRM_KVART` of the Держстат templates, «автоматичне заповнення з картки підприємства»), taken
/// from the organization card's one-line address: «01001, м. Київ, вул. Прикладна, 21, оф. 5». The
/// warning names the parts that were not recognized.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct AddressParts {
    pub city: String,
    pub street: String,
    pub house: String,
    pub korpus: String,
    pub flat: String,
}

pub fn address_parts(address: &str) -> AddressParts {
    let mut a = AddressParts::default();
    let starts = |t: &str, ps: &[&str]| ps.iter().any(|p| t.to_lowercase().starts_with(p));
    for raw in address.split(',') {
        let t = raw.trim();
        if t.is_empty() || (t.len() == 5 && t.chars().all(|c| c.is_ascii_digit())) {
            continue;
        }
        if starts(t, &["м.", "місто", "с.", "село", "смт", "селище"]) && a.city.is_empty()
        {
            a.city = t.to_string();
        } else if starts(
            t,
            &[
                "вул.",
                "вулиця",
                "просп.",
                "проспект",
                "пров.",
                "провулок",
                "бульв.",
                "бульвар",
                "пл.",
                "площа",
                "наб.",
                "набережна",
                "шосе",
                "узвіз",
                "проїзд",
            ],
        ) && a.street.is_empty()
        {
            a.street = t.to_string();
        } else if starts(t, &["корп.", "корпус"]) {
            a.korpus = t
                .trim_start_matches(|c: char| !c.is_ascii_digit())
                .to_string();
        } else if starts(
            t,
            &["кв.", "квартира", "оф.", "офіс", "прим.", "приміщення"],
        ) {
            a.flat = t.to_string();
        } else if a.house.is_empty()
            && !a.street.is_empty()
            && (t.chars().next().is_some_and(|c| c.is_ascii_digit())
                || starts(t, &["буд.", "будинок"]))
        {
            a.house = t
                .trim_start_matches("будинок")
                .trim_start_matches("буд.")
                .trim()
                .to_string();
        }
    }
    a
}

/// Fills the respondent's address parts from the card; missing parts go to the warnings, and the
/// respondent completes them in «Кабінет респондента» or M.E.Doc.
fn address_of(
    ctx: &ReadCtx<'_>,
    req: &FillRequest,
    d: &mut FormData,
    w: &mut Vec<Notice>,
) -> Result<()> {
    let org = ctx.catalog_item(&req.org)?;
    // The address is a composite field, stored as an object of parts or, in old records, as one
    // line.
    let address = engine::core_catalogs::address_text(&org.data, "address");
    let a = address_parts(&address);
    d.set_opt("FIRM_CITY", Some(a.city.clone()).filter(|v| !v.is_empty()));
    d.set_opt(
        "FIRM_STREET",
        Some(a.street.clone()).filter(|v| !v.is_empty()),
    );
    d.set_opt("FIRM_DOM1", Some(a.house.clone()).filter(|v| !v.is_empty()));
    d.set_opt(
        "FIRM_KORPUS",
        Some(a.korpus.clone()).filter(|v| !v.is_empty()),
    );
    d.set_opt("FIRM_KVART", Some(a.flat.clone()).filter(|v| !v.is_empty()));
    let missing: Vec<&str> = [
        ("населений пункт", &a.city),
        ("вулиця", &a.street),
        ("номер будинку", &a.house),
    ]
    .into_iter()
    .filter(|(_, v)| v.is_empty())
    .map(|(n, _)| n)
    .collect();
    if !missing.is_empty() {
        let text = if address.trim().is_empty() {
            "Адреса респондента: у картці організації не заповнено «Адресу» — у файлі лише індекс і КАТОТТГ; заповніть адресу в картці або в програмі подання".to_string()
        } else {
            format!(
                "Адреса респондента: з адреси картки «{}» не розпізнано: {} — у файлі цих частин немає (FIRM_CITY, FIRM_STREET, FIRM_DOM1); запишіть адресу як «індекс, м. Місто, вул. Назва, номер, оф. N» або доповніть у програмі подання",
                address.trim(),
                missing.join(", ")
            )
        };
        w.push(Notice::new(PayrollStatNotice::StatAddressIncomplete, text));
    }
    Ok(())
}

fn text_param(req: &FillRequest, name: &str) -> Option<String> {
    req.params
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn filled(d: FormData, notices: Vec<Notice>) -> Filled {
    notices.into_iter().fold(Filled::new(d), Filled::notice)
}

/// Fills S0301016 from [`pv_monthly`].
pub fn fill_s0301016(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let p = Period::of(req.period.last_day());
    let (f, _) = pv_monthly(ctx, &req.org, p)?;
    let (mut d, mut w) = data_of("S0301016", &f, |row, col| {
        (col == 1).then(|| format!("A{row}"))
    })?;
    address_of(ctx, req, &mut d, &mut w)?;
    d.set("REP_PERNM", derzhstat::period_name(&req.period));
    d.set_opt("N1", text_param(req, "n1"));
    d.set_opt("N2", text_param(req, "n2"));
    Ok(filled(d, w).deadline(f.due()))
}

/// Fills S0301121 from [`pv_quarterly`].
pub fn fill_s0301121(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let f = pv_quarterly(
        ctx,
        &req.org,
        stat_quarter(req.period.year_of().get(), req.period.end().quarter())?,
    )?;
    let (mut d, mut w) = data_of("S0301121", &f, pv_quarterly_tag)?;
    address_of(ctx, req, &mut d, &mut w)?;
    d.set("REP_PERNM", derzhstat::period_name(&req.period));
    Ok(filled(d, w).deadline(f.due()))
}

/// Fills S0220104 from [`borg3`]: the report «на 1 <month after the period> <its year> року».
pub fn fill_s0220104(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let p = Period::of(req.period.last_day());
    let (f, _) = borg3(ctx, &req.org, p)?;
    let (mut d, mut w) = data_of("S0220104", &f, |row, col| {
        (col == 1).then(|| format!("A{row}_1"))
    })?;
    address_of(ctx, req, &mut d, &mut w)?;
    let next = p.next();
    d.set("MY_DATE", derzhstat::month_genitive(next.month()));
    d.set("YY", next.year().to_string());
    d.set_opt("N1", text_param(req, "n1"));
    Ok(filled(d, w).deadline(f.due()))
}

/// Registers the three forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    use crate::model::filed_by_employers as employers;
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        employers(s0301016_package()),
        fill_s0301016,
    ));
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        employers(s0301121_package()),
        fill_s0301121,
    ));
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        employers(s0220104_package()),
        fill_s0220104,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    // The one-line address of the card.
    #[test]
    fn the_address_of_the_card_is_split_into_the_parts_of_the_template() {
        let a = address_parts("01001, м. Київ, вул. Прикладна, 21, оф. 5");
        assert_eq!(a.city, "м. Київ");
        assert_eq!(a.street, "вул. Прикладна");
        assert_eq!(a.house, "21");
        assert_eq!(a.flat, "оф. 5");
        let b = address_parts("м. Київ, просп. Перемоги, буд. 7, корп. 2, кв. 10");
        assert_eq!((b.house.as_str(), b.korpus.as_str()), ("7", "2"));
        assert_eq!(address_parts("Київ").city, "");
    }

    #[test]
    fn packages_are_valid() {
        for p in [s0301016_package(), s0301121_package(), s0220104_package()] {
            assert!(p.problems().is_empty(), "{}: {:?}", p.code, p.problems());
            assert_eq!(p.format, regforms::XmlFormat::Derzhstat);
        }
    }

    #[test]
    fn every_cell_of_the_quarterly_blank_has_its_element() {
        let schema = regforms::schemas::schema("S0301121").unwrap();
        for r in PV_QUARTERLY_ROWS {
            for col in r.cols {
                let tag = pv_quarterly_tag(r.code, *col).unwrap();
                assert!(
                    regforms::document::has_body_tag(&schema, &tag),
                    "{} гр. {col} → {tag}",
                    r.code
                );
            }
        }
        assert_eq!(pv_quarterly_tag("3090", 2).as_deref(), Some("A3090_2"));
        assert_eq!(pv_quarterly_tag("4080", 2).as_deref(), Some("B4080"));
        assert_eq!(pv_quarterly_tag("7010", 3).as_deref(), Some("C7010"));
        assert_eq!(pv_quarterly_tag("5010", 1).as_deref(), Some("A5010"));
    }
}
