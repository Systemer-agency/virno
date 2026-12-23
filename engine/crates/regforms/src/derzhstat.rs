//! The Derzhstat format of an electronic report (додаток 2 «Формат (стандарт) електронного
//! документа звітності респондентів» до Порядку подання електронної звітності до органів
//! державної статистики, затвердженого наказом Держкомстату від 12.01.2011 № 3, у ред. наказу
//! Держстату від 28.03.2023 № 124; https://zakon.rada.gov.ua/laws/show/z0408-11, редакція від
//! 14.04.2026): the 37-position file name and the territory codes `C_REG`,
//! `C_RAJ` by КАТОТТГ.
//!
//! File name (п. 2 формату):
//!
//! | Pos.  | Len | Field          |
//! |-------|-----|----------------|
//! | 1–2   | 2   | `C_REG` — область за КАТОТТГ |
//! | 3–5   | 3   | `C_RAJ` — район області, для Києва й Севастополя — район у місті |
//! | 6–15  | 10  | `TIN` (zero-padded; passport → `00` + series + number) |
//! | 16–18 | 3   | `C_DOC`        |
//! | 19–21 | 3   | `C_DOC_SUB`    |
//! | 22–23 | 2   | `C_DOC_VER`    |
//! | 24    | 1   | `C_DOC_STAN` (always 1, таблиця 3 формату) |
//! | 25–26 | 2   | `C_DOC_TYPE`   |
//! | 27–31 | 5   | `C_DOC_CNT`    |
//! | 32–33 | 2   | `PERIOD_MONTH` |
//! | 34–37 | 4   | `PERIOD_YEAR`  |
//!
//! The text of п. 2 numbers the positions of `C_DOC_TYPE` as «24…25» and of `C_DOC_CNT` as
//! «26…30» in its remarks; its own examples (`800070022224444S100020610000083062009.xml`) and the
//! list of positions above give 25–26 and 27–31.

use std::fmt;
use std::sync::OnceLock;

use kernel::Month;
use regex::Regex;
use serde::Serialize;

use crate::filename::{FileNameError, number_at, tin_field};

/// Parts of a Derzhstat file name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformStatFileName")]
pub struct StatFileName {
    pub c_reg: u32,
    pub c_raj: u32,
    /// Code as written in `TIN` (ЄДРПОУ, РНОКПП or a passport).
    pub tin: String,
    pub c_doc: String,
    pub c_doc_sub: String,
    pub c_doc_ver: u32,
    pub c_doc_stan: u32,
    pub c_doc_type: u32,
    pub c_doc_cnt: u32,
    pub period_month: u32,
    pub period_year: i32,
}

#[expect(
    clippy::expect_used,
    reason = "a constant pattern: it compiles, and every test of a Derzhstat file name runs it"
)]
fn name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^[0-9]{2}[0-9]{3}([0-9]{10}|00[АБВГДЕЄЖЗИІКЛМНОПРСТУФХЦЧШЩЮЯ]{2}[0-9]{6})S[0-9]{2}[0-9]{3}[0-9]{2}[1-3][0-9]{2}[0-9]{5}(0[1-9]|1[0-2])(19|20)[0-9]{2}\.xml$",
        )
        .expect("regex of the Derzhstat file name")
    })
}

/// Checks `name` against п. 2–3 of the format (37 positions + `.xml`).
pub fn check(name: &str) -> Result<(), FileNameError> {
    if name_re().is_match(name) {
        Ok(())
    } else {
        Err(FileNameError(format!(
            "Ім'я файлу «{name}» не відповідає формату Держстату: 37 позицій (C_REG, C_RAJ, код ЄДРПОУ, код форми, стан, номери, місяць і рік) і розширення .xml"
        )))
    }
}

impl StatFileName {
    /// The name with `.xml`.
    pub fn render(&self) -> Result<String, FileNameError> {
        let tin = tin_field(&self.tin)?;
        let checks = [
            ((1..=99).contains(&self.c_reg), "C_REG"),
            ((1..=999).contains(&self.c_raj), "C_RAJ"),
            (self.c_doc_ver <= 99, "C_DOC_VER"),
            ((1..=3).contains(&self.c_doc_stan), "C_DOC_STAN"),
            (self.c_doc_type <= 99, "C_DOC_TYPE"),
            ((1..=99_999).contains(&self.c_doc_cnt), "C_DOC_CNT"),
            ((1..=12).contains(&self.period_month), "PERIOD_MONTH"),
            ((1900..=2099).contains(&self.period_year), "PERIOD_YEAR"),
            (self.c_doc.chars().count() == 3, "C_DOC"),
            (self.c_doc_sub.chars().count() == 3, "C_DOC_SUB"),
        ];
        if let Some((_, f)) = checks.iter().find(|(ok, _)| !ok) {
            return Err(FileNameError(format!(
                "Значення {f} не вміщується у позиції імені файлу за форматом Держстату"
            )));
        }
        let name = format!(
            "{:02}{:03}{tin}{}{}{:02}{}{:02}{:05}{:02}{:04}.xml",
            self.c_reg,
            self.c_raj,
            self.c_doc,
            self.c_doc_sub,
            self.c_doc_ver,
            self.c_doc_stan,
            self.c_doc_type,
            self.c_doc_cnt,
            self.period_month,
            self.period_year,
        );
        check(&name)?;
        Ok(name)
    }

    /// Parses a file name back into its parts (a passport `TIN` comes back without `00`).
    pub fn parse(name: &str) -> Result<StatFileName, FileNameError> {
        check(name)?;
        let c: Vec<char> = name.chars().collect();
        let s = |a: usize, b: usize| -> String { c[a..b].iter().collect() };
        let n = |a: usize, b: usize, field: &str| -> Result<u32, FileNameError> {
            number_at(name, &c, a..b, field)
        };
        let tin_raw = s(5, 15);
        let tin = match tin_raw.strip_prefix("00") {
            Some(rest) if rest.chars().next().is_some_and(|ch| !ch.is_ascii_digit()) => {
                rest.to_string()
            }
            _ => tin_raw,
        };
        Ok(StatFileName {
            c_reg: n(0, 2, "C_REG")?,
            c_raj: n(2, 5, "C_RAJ")?,
            tin,
            c_doc: s(15, 18),
            c_doc_sub: s(18, 21),
            c_doc_ver: n(21, 23, "C_DOC_VER")?,
            c_doc_stan: n(23, 24, "C_DOC_STAN")?,
            c_doc_type: n(24, 26, "C_DOC_TYPE")?,
            c_doc_cnt: n(26, 31, "C_DOC_CNT")?,
            period_month: n(31, 33, "PERIOD_MONTH")?,
            period_year: number_at(name, &c, 33..37, "PERIOD_YEAR")?,
        })
    }

    /// Form code of the name: `S0301016`.
    pub fn form_code(&self) -> String {
        format!("{}{}{:02}", self.c_doc, self.c_doc_sub, self.c_doc_ver)
    }
}

/// The territory of a respondent by КАТОТТГ: `C_REG`, `C_RAJ` of the head and the file name,
/// `OBL`, `RAY` and `KATOTTG_FACT` of the body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformStatTerritory")]
pub struct StatTerritory {
    /// Oblast (first level of КАТОТТГ): `80` — Київ.
    pub c_reg: u32,
    /// District within the oblast (second level); for Київ and Севастополь, the city district
    /// (additional level): `7` is Подільський район м. Києва.
    pub c_raj: u32,
    /// The 17 digits of the code without `UA` (`KATOTTG_FACT`, приклад п. 15 формату).
    pub digits: String,
}

impl StatTerritory {
    /// `C_REG` as written: 2 digits («значення елемента C_REG, доповненого зліва нулями до 2
    /// знаків»).
    pub fn reg(&self) -> String {
        format!("{:02}", self.c_reg)
    }

    /// `C_RAJ` as written: 3 digits.
    pub fn raj(&self) -> String {
        format!("{:03}", self.c_raj)
    }
}

impl fmt::Display for StatTerritory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.reg(), self.raj())
    }
}

/// Cities with a special status: their `C_RAJ` is the district of the city (таблиця 2 формату:
/// «за винятком міст зі спеціальним статусом (Київ і Севастополь), для яких зазначається код
/// району в містах»).
const SPECIAL_CITIES: [&str; 2] = ["80", "85"];

/// `C_REG` and `C_RAJ` from the КАТОТТГ code of the organization (`UA` + 17 digits).
///
/// A КАТОТТГ code is hierarchical: 2 digits for the oblast, 2 for the district, 3 for the
/// territorial community, 3 for the settlement, 2 for a city district, then 5 for the object
/// (Кодифікатор, наказ Мінрегіону від 26.11.2020 № 290 (unverified)). The examples of the format
/// agree: «для Подільського району міста Києва — 80007» and the code UA80000000000719633 of that
/// district; «для Гайсинського району Вінницької області — 05004».
pub fn territory(katottg: &str) -> Result<StatTerritory, String> {
    let code = katottg.trim();
    if code.is_empty() {
        return Err("У картці організації не вказано код за КАТОТТГ: для звітності до Держстату з нього визначаються код області й району (C_REG, C_RAJ, OBL, RAY)".into());
    }
    // saturate: the code of КАТОТТГ is written with or without its prefix «UA»
    let digits = code.strip_prefix("UA").unwrap_or(code);
    let malformed =
        || format!("Код за КАТОТТГ «{code}» у картці організації має складатися з «UA» і 17 цифр");
    if digits.len() != 17 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(malformed());
    }
    // 17 ASCII digits: every part below exists and is a number
    let part = |range: std::ops::Range<usize>| -> Result<(&str, u32), String> {
        let text = digits.get(range).ok_or_else(malformed)?;
        Ok((text, text.parse().map_err(|_| malformed())?))
    };
    let (reg, c_reg) = part(0..2)?;
    if c_reg == 0 {
        return Err(format!(
            "Код за КАТОТТГ «{code}» не визначає області: перші дві цифри — 00"
        ));
    }
    let city = SPECIAL_CITIES.contains(&reg);
    let (_, c_raj) = part(if city { 10..12 } else { 2..4 })?;
    if c_raj == 0 {
        return Err(if city {
            let name = if reg == "80" {
                "Києва"
            } else {
                "Севастополя"
            };
            format!(
                "Код за КАТОТТГ «{code}» — це код міста {name} в цілому: для звітності до Держстату вкажіть у картці організації код району міста, у якому вона розташована (наприклад, UA80000000000719633 — Подільський район м. Києва), бо форма вимагає код району в місті (C_RAJ, RAY)"
            )
        } else {
            format!(
                "Код за КАТОТТГ «{code}» — це код області в цілому: вкажіть у картці організації код населеного пункту чи громади, щоб визначився район (C_RAJ, RAY)"
            )
        });
    }
    Ok(StatTerritory {
        c_reg,
        c_raj,
        digits: digits.to_string(),
    })
}

const GENITIVE: [&str; 12] = [
    "січня",
    "лютого",
    "березня",
    "квітня",
    "травня",
    "червня",
    "липня",
    "серпня",
    "вересня",
    "жовтня",
    "листопада",
    "грудня",
];

const LOCATIVE: [&str; 12] = [
    "січні",
    "лютому",
    "березні",
    "квітні",
    "травні",
    "червні",
    "липні",
    "серпні",
    "вересні",
    "жовтні",
    "листопаді",
    "грудні",
];

/// The month `month`, a number below 1 taken as January and above 12 as December.
fn clamped_month(month: u32) -> Month {
    // The first month not before `month`; none after December.
    Month::all()
        .find(|m| m.get() >= month)
        // saturate: a month after the last reporting month of the form belongs to the year report (December)
        .unwrap_or(Month::DECEMBER)
}

/// The name of a month (1–12) in the genitive case: «на 1 листопада» (3-борг, `MY_DATE`).
pub fn month_genitive(month: u32) -> &'static str {
    GENITIVE[usize::from(clamped_month(month).index0())]
}

/// The reporting period's name as the heading of the official form writes it (`REP_PERNM`): «у
/// жовтні 2026 р.» → `жовтні 2026`, «за IV квартал 2026 р.» → `IV квартал 2026`, «за 2026 рік» →
/// `2026`. Держстат does not describe the format of the field **(unverified)**.
pub fn period_name(period: &crate::period::ReportPeriod) -> String {
    use kernel::TaxPeriodKind;
    let year = period.year_of();
    match period.kind() {
        TaxPeriodKind::Month => format!(
            "{} {year}",
            LOCATIVE[usize::from(period.end().month_of().index0())]
        ),
        TaxPeriodKind::Quarter => {
            // The last month of the quarter: 3, 6, 9, 12.
            let q = match period.end().quarter() {
                1 => "I",
                2 => "II",
                3 => "III",
                _ => "IV",
            };
            format!("{q} квартал {year}")
        }
        TaxPeriodKind::HalfYear => format!("I півріччя {year}"),
        TaxPeriodKind::NineMonths => format!("9 місяців {year}"),
        TaxPeriodKind::Year => year.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_of_the_format() {
        // п. 3 формату: «для Подільського району міста Києва»
        let kyiv = StatFileName::parse("800070022224444S100020610000083062009.xml").unwrap();
        assert_eq!(
            kyiv,
            StatFileName {
                c_reg: 80,
                c_raj: 7,
                tin: "0022224444".into(),
                c_doc: "S10".into(),
                c_doc_sub: "002".into(),
                c_doc_ver: 6,
                c_doc_stan: 1,
                c_doc_type: 0,
                c_doc_cnt: 83,
                period_month: 6,
                period_year: 2009,
            }
        );
        assert_eq!(kyiv.form_code(), "S1000206");
        assert_eq!(
            kyiv.render().unwrap(),
            "800070022224444S100020610000083062009.xml"
        );
        // «для Гайсинського району Вінницької області»
        let v = StatFileName::parse("050040022224444S100020610000083062009.xml").unwrap();
        assert_eq!((v.c_reg, v.c_raj), (5, 4));
    }

    #[test]
    fn name_of_a_report() {
        let f = StatFileName {
            c_reg: 80,
            c_raj: 7,
            tin: "12345678".into(),
            c_doc: "S03".into(),
            c_doc_sub: "010".into(),
            c_doc_ver: 16,
            c_doc_stan: 1,
            c_doc_type: 0,
            c_doc_cnt: 1,
            period_month: 10,
            period_year: 2026,
        };
        let name = f.render().unwrap();
        assert_eq!(name, "800070012345678S030101610000001102026.xml");
        assert_eq!(name.chars().count(), 37 + 4);
        let mut p = f.clone();
        p.tin = "КВ123456".into();
        let name = p.render().unwrap();
        assert_eq!(StatFileName::parse(&name).unwrap(), p);
    }

    #[test]
    fn rejects_bad_names() {
        assert!(check("800070012345678S030101610000001102026.txt").is_err());
        assert!(check("80070012345678S030101610000001102026.xml").is_err());
        // A DPS name is not a Derzhstat one.
        assert!(check("26500012345678J1201016100000001511020262650.xml").is_err());
        let f = StatFileName {
            c_reg: 80,
            c_raj: 0,
            tin: "12345678".into(),
            c_doc: "S03".into(),
            c_doc_sub: "010".into(),
            c_doc_ver: 16,
            c_doc_stan: 1,
            c_doc_type: 0,
            c_doc_cnt: 1,
            period_month: 10,
            period_year: 2026,
        };
        assert!(f.render().is_err());
    }

    #[test]
    fn names_of_periods() {
        use crate::period::ReportPeriod;
        let year = |y| kernel::Year::new(y).unwrap();
        assert_eq!(
            period_name(&ReportPeriod::month(kernel::Period::new(2026, 10).unwrap())),
            "жовтні 2026"
        );
        assert_eq!(
            period_name(&ReportPeriod::quarter(year(2026), 4).unwrap()),
            "IV квартал 2026"
        );
        assert_eq!(period_name(&ReportPeriod::year(year(2025))), "2025");
        assert_eq!(month_genitive(11), "листопада");
        assert_eq!(month_genitive(1), "січня");
    }

    #[test]
    fn territory_by_katottg() {
        // Подільський район м. Києва
        let t = territory("UA80000000000719633").unwrap();
        assert_eq!((t.reg(), t.raj()), ("80".to_string(), "007".to_string()));
        assert_eq!(t.digits, "80000000000719633");
        // Печерський район м. Києва
        assert_eq!(territory("UA80000000000624772").unwrap().c_raj, 6);
        // Тульчинський район Вінницької області (таблиця 2 формату)
        let t = territory("UA05100000000022396").unwrap();
        assert_eq!(t.to_string(), "05010");
        // A village of Бучанський район Київської області.
        assert_eq!(
            territory("UA32080000000000001").unwrap().to_string(),
            "32008"
        );
        // The city as a whole: the district of the city is required.
        let e = territory("UA80000000000093317").unwrap_err();
        assert!(e.contains("району міста"), "{e}");
        assert!(territory("").is_err());
        assert!(territory("UA8000000000009331").is_err());
        assert!(territory("UA00000000000000001").is_err());
    }
}
