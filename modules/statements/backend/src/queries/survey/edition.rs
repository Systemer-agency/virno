//! The editions of form № 1-підприємництво (річна) as data with the years they apply to
//! (`data/editions.json`): наказ Держстату від 20.06.2025 № 96 for the report for 2025 (п. 1
//! «ввести її в дію, починаючи зі звіту за 2025 рік»), наказ від 13.08.2026 № 202 from the report
//! for 2026 (п. 1; № 96 «втрачає чинність із 01 січня 2027 року», п. 7). The edition is chosen by
//! the **reporting year**, not by the date of filing.
//!
//! The editions differ in the rows of section 4 by the Основна номенклатура продукції (ОНП-2020),
//! 34 groups in № 96 and 88 divisions in № 202, and in their «із рядків» lines (441–443 / 489–491);
//! in the columns of section 8 (№ 202 adds column 9 «пошкодження, знищення, викрадення у результаті
//! збройної агресії Російської Федерації»); in the row 1500 of section 8 (№ 96 only); in section XI
//! (№ 202 only); and in the numbering of the sections (Arabic in № 96, Roman in № 202).

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::Year;
use serde::Deserialize;

use super::rounding::SectionRounding;
use crate::model::norms::ENTERPRISE_SURVEY_DEADLINE;

const DATA: &str = include_str!("data/editions.json");

/// The form and its editions.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyForm {
    pub title: String,
    pub number: String,
    pub editions: Vec<SurveyEdition>,
    /// The groups of ОНП-2020 below the divisions that the rows of № 96 name (transport).
    pub onp_groups: Vec<OnpGroup>,
}

/// One edition of the form.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurveyEdition {
    pub code: String,
    pub order: String,
    pub url: String,
    pub from_year: i32,
    pub to_year: Option<i32>,
    /// The sections are numbered I–XI (№ 202), else 1–10.
    pub roman_sections: bool,
    /// The rows of section 4 «за видами продукції» (401…).
    pub products: Vec<ProductRow>,
    /// «витрати з оперативної оренди (лізингу) зі строком більше одного року».
    pub lease_line: String,
    pub lease_of: Vec<String>,
    /// «платежі агентствам з працевлаштування за послуги з підбору працівників».
    pub agency_line: String,
    pub agency_of: Vec<String>,
    /// «Добові витрати … (рахунок 37, субрахунок 372)».
    pub per_diem_line: String,
    /// Columns of section 8: 13 (№ 96) or 14 (№ 202).
    pub asset_columns: u32,
    /// Row 1500 «Необоротні активи, утримувані для продажу» (№ 96).
    pub assets_held_for_sale: bool,
    /// Section XI «Перекодування видів економічної діяльності … NACE 2.1–UA» (№ 202).
    pub recoding: bool,
    /// The controls and the «інші» rows of section 8 (the rounding, [`super::rounding`]).
    pub assets: SectionRounding,
    /// The controls and the «інші» rows of section 9.1.
    pub capex: SectionRounding,
}

/// A row of section 4.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRow {
    pub line: String,
    /// The codes of ОНП-2020 as the form prints them («58–63»).
    pub onp_text: String,
    /// The divisions or groups of ОНП-2020 of the row.
    pub onp: Vec<String>,
    pub label: String,
}

/// A group of ОНП-2020 under a division.
#[derive(Debug, Clone, Deserialize)]
pub struct OnpGroup {
    pub code: String,
    pub label: String,
}

/// The form with its editions (the data file is part of the program: a broken file fails the
/// unit test below, never a user).
pub fn form() -> SurveyForm {
    serde_json::from_str(DATA).unwrap_or_else(|e| SurveyForm {
        title: format!("Помилка даних бланка: {e}"),
        number: String::new(),
        editions: Vec::new(),
        onp_groups: Vec::new(),
    })
}

impl SurveyForm {
    /// The edition for the report of `year`.
    pub fn edition_for(&self, year: i32) -> Result<&SurveyEdition> {
        self.editions
            .iter()
            .find(|e| e.from_year <= year && e.to_year.is_none_or(|t| year <= t))
            .ok_or_else(|| {
                // saturate: with no editions, use the year of the first one
                let first = self.editions.iter().map(|e| e.from_year).min().unwrap_or(2025);
                Error::field(
                    "year",
                    format!(
                        "Форма № 1-підприємництво (річна) у програмі — зі звіту за {first} рік (наказ Держстату від 20.06.2025 № 96)"
                    ),
                )
            })
    }

    /// The deadline of the report for `year`: «не пізніше 28 лютого» of the next year, the norm
    /// [`ENTERPRISE_SURVEY_DEADLINE`] (`ММ-ДД`, taken from the official form) in force on the last
    /// day of `year`. A day off moves it to the next working day (ч. 5 ст. 254 Цивільного кодексу
    /// України: «Якщо останній день строку припадає на вихідний, святковий або інший неробочий
    /// день, … днем закінчення строку є перший за ним робочий день»; the calendars of Держстат: за
    /// 2025 рік — 02.03.2026, за 2026 рік — 01.03.2027), according to the production calendar of
    /// the core `cal`: under martial law holidays are working days (ч. 6 ст. 6 Закону № 2136-IX),
    /// so only Saturday and Sunday move it.
    pub fn deadline<C: PostingReads + ?Sized>(
        &self,
        ctx: &C,
        cal: &engine::calendar::NormCalendar,
        year: Year,
    ) -> Result<NaiveDate> {
        let code = ENTERPRISE_SURVEY_DEADLINE.code();
        // A year without the blank gets the same refusal as the edition.
        let Some(text) = ENTERPRISE_SURVEY_DEADLINE.on(ctx, year.last_day())? else {
            return self.edition_for(year.get()).and_then(|_| {
                Err(Error::internal(format!(
                    "норму «{code}» не задано на {} рік, хоча бланк форми є",
                    year.get()
                )))
            });
        };
        let next = year.get() + 1;
        let day = text
            .trim()
            .split_once('-')
            .and_then(|(m, d)| NaiveDate::from_ymd_opt(next, m.parse().ok()?, d.parse().ok()?))
            .ok_or_else(|| {
                Error::internal(format!(
                    "норма «{code}» має значення «{text}» замість дня року ММ-ДД"
                ))
            })?;
        // Uses the core rule for Держстат forms (the same as in the journal of submissions).
        Ok(cal.stat_form_due(day, "", None).0)
    }

    /// The values of the field «Вид продукції за ОНП-2020»: the divisions and groups the rows of
    /// the editions name, in the order of the classifier, with their names.
    pub fn onp_values(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for e in self.editions.iter().rev() {
            for r in &e.products {
                if r.onp.len() == 1 && !out.iter().any(|(c, _)| c == &r.onp[0]) {
                    out.push((r.onp[0].clone(), r.label.clone()));
                }
            }
        }
        for g in &self.onp_groups {
            if !out.iter().any(|(c, _)| c == &g.code) {
                out.push((g.code.clone(), g.label.clone()));
            }
        }
        out.sort_by_key(|a| onp_key(&a.0));
        out.into_iter()
            .map(|(c, l)| (c.clone(), format!("{c} {l}")))
            .collect()
    }
}

fn onp_key(code: &str) -> (u32, u32) {
    // saturate: a code without a point is a code of its group
    let (a, b) = code.split_once('.').unwrap_or((code, "0"));
    // saturate: a code without a point is a code of its group
    (a.parse().unwrap_or(0), b.parse().unwrap_or(0))
}

impl SurveyEdition {
    /// The section 4 row for an ОНП code: the row whose division or group is the code or a prefix
    /// of it («62» → 458, «49.4» → 447 in № 202, 427 in № 96). Returns `None` if the code is less
    /// detailed than the rows (a division «49» in № 96, whose rows are by groups).
    pub fn product_line(&self, onp: &str) -> Option<&ProductRow> {
        let onp = onp.trim();
        self.products.iter().find(|r| {
            r.onp.iter().any(|c| {
                onp == c
                    || onp
                        .strip_prefix(c.as_str())
                        .is_some_and(|t| t.starts_with('.'))
            })
        })
    }

    /// The number of a section as the form prints it.
    pub fn section_number(&self, n: u32) -> String {
        if self.roman_sections {
            // The sections of the form are I–XI; any other number is printed as it is.
            match u8::try_from(n) {
                Ok(k @ 1..=11) => match engine::format::roman(k) {
                    Some(r) => r.to_string(),
                    None => n.to_string(),
                },
                Ok(_) | Err(_) => n.to_string(),
            }
        } else {
            n.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_file_parses_with_both_editions() {
        let f = form();
        assert_eq!(f.editions.len(), 2, "{}", f.title);
        assert_eq!(f.edition_for(2025).unwrap().code, "96");
        assert_eq!(f.edition_for(2026).unwrap().code, "202");
        assert_eq!(f.edition_for(2027).unwrap().code, "202");
        assert!(f.edition_for(2024).is_err());
        let e96 = f.edition_for(2025).unwrap();
        let e202 = f.edition_for(2026).unwrap();
        assert_eq!(e96.products.len(), 34);
        assert_eq!(e202.products.len(), 88);
        // Every ОНП division 01…96 of № 202 has a row in № 96 too.
        for r in &e202.products {
            for c in &r.onp {
                let detailed = matches!(c.as_str(), "49" | "50" | "51" | "52");
                assert!(
                    detailed || e96.product_line(c).is_some(),
                    "ОНП {c} has no row in № 96"
                );
            }
        }
        // Checks the rounding data of sections 8 and 9.1: a control «target = components», the key
        // and «інші» rows among the total rows, and the state columns among the columns of the
        // control (13 columns in № 96, 14 in № 202).
        for (e, end) in [(e96, "10"), (e202, "11")] {
            assert!(
                e.assets.balance.starts_with(&format!("{end}=")),
                "{}",
                e.code
            );
            assert_eq!(e.capex.balance, "1=2+3+4+5");
            for d in [&e.assets, &e.capex] {
                assert!(d.key.iter().all(|k| d.rows.contains_key(k)));
                for (total, others) in &d.others {
                    let f = &d.rows[total];
                    assert!(others.iter().all(|o| f.split('+').any(|x| x == o)));
                }
            }
        }
    }

    #[test]
    fn product_lines_by_onp() {
        let f = form();
        let (e96, e202) = (f.edition_for(2025).unwrap(), f.edition_for(2026).unwrap());
        let line = |e: &SurveyEdition, c: &str| e.product_line(c).map(|r| r.line.clone());
        assert_eq!(line(e202, "62").as_deref(), Some("458"));
        assert_eq!(line(e96, "62").as_deref(), Some("430"));
        assert_eq!(line(e202, "35.1").as_deref(), Some("434"));
        assert_eq!(line(e96, "35.1").as_deref(), Some("420"));
        assert_eq!(line(e202, "51.1").as_deref(), Some("449"));
        assert_eq!(line(e96, "51.1").as_deref(), Some("426"));
        assert_eq!(
            line(e96, "51"),
            None,
            "№ 96 needs the group of the transport"
        );
        assert_eq!(line(e202, "19"), None, "the rows of 19 are by groups");
        assert_eq!(line(e202, "68").as_deref(), Some("463"));
        assert_eq!(line(e96, "69").as_deref(), Some("432"));
        let values = f.onp_values();
        assert_eq!(values.first().map(|v| v.0.as_str()), Some("01"));
        assert!(values.iter().any(|v| v.0 == "49.1"));
        assert!(
            values
                .iter()
                .any(|v| v.0 == "62" && v.1.starts_with("62 Послуги"))
        );
    }
}
