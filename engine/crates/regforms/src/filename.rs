//! File name of a DPS document: 43 positions + `.xml` (наказ Міндоходів від 29.11.2013
//! № 729, «Формат (стандарт) електронного документа звітності», п. «Ім'я файлу»).
//!
//! | Pos.  | Len | Field          |
//! |-------|-----|----------------|
//! | 1–2   | 2   | `C_REG`        |
//! | 3–4   | 2   | `C_RAJ`        |
//! | 5–14  | 10  | `TIN` (zero-padded; passport → `00` + series + number) |
//! | 15–17 | 3   | `C_DOC`        |
//! | 18–20 | 3   | `C_DOC_SUB`    |
//! | 21–22 | 2   | `C_DOC_VER`    |
//! | 23    | 1   | `C_DOC_STAN`   |
//! | 24–25 | 2   | `C_DOC_TYPE`   |
//! | 26–32 | 7   | `C_DOC_CNT`    |
//! | 33    | 1   | `PERIOD_TYPE`  |
//! | 34–35 | 2   | `PERIOD_MONTH` |
//! | 36–39 | 4   | `PERIOD_YEAR`  |
//! | 40–43 | 4   | `C_STI_ORIG`   |

use std::fmt;

use serde::Serialize;

use crate::schemas;
use crate::xsd::{self, TypeRef};

/// Parts of a file name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformFileName")]
pub struct FileName {
    pub c_reg: u32,
    pub c_raj: u32,
    /// Tax number as written in `TIN` (8 or 10 digits, or a passport).
    pub tin: String,
    pub c_doc: String,
    pub c_doc_sub: String,
    pub c_doc_ver: u32,
    pub c_doc_stan: u32,
    pub c_doc_type: u32,
    pub c_doc_cnt: u32,
    pub period_type: u32,
    pub period_month: u32,
    pub period_year: i32,
    pub c_sti_orig: u32,
}

/// Why a file name cannot be built or parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct FileNameError(pub String);

impl fmt::Display for FileNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

const PASSPORT_LETTERS: &str = "АБВГДЕЄЖЗИІКЛМНОПРСТУФХЦЧШЩЮЯ";

fn is_passport(tin: &str) -> bool {
    let chars: Vec<char> = tin.chars().collect();
    chars.len() == 8
        && chars[..2].iter().all(|c| PASSPORT_LETTERS.contains(*c))
        && chars[2..].iter().all(char::is_ascii_digit)
}

/// `TIN` as positions 5–14 of the file name.
pub fn tin_field(tin: &str) -> Result<String, FileNameError> {
    if is_passport(tin) {
        return Ok(format!("00{tin}"));
    }
    if (5..=10).contains(&tin.len()) && tin.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(format!("{tin:0>10}"));
    }
    Err(FileNameError(format!(
        "Податковий номер «{tin}» не підходить для імені файлу: потрібно 5–10 цифр або серія (2 літери) і номер паспорта (6 цифр)"
    )))
}

impl FileName {
    /// The name with `.xml`.
    pub fn render(&self) -> Result<String, FileNameError> {
        let tin = tin_field(&self.tin)?;
        let checks = [
            (self.c_reg <= 99, "C_REG"),
            (self.c_raj <= 99, "C_RAJ"),
            (self.c_doc_ver <= 99, "C_DOC_VER"),
            ((1..=3).contains(&self.c_doc_stan), "C_DOC_STAN"),
            (self.c_doc_type <= 99, "C_DOC_TYPE"),
            (self.c_doc_cnt <= 9_999_999, "C_DOC_CNT"),
            ((1..=5).contains(&self.period_type), "PERIOD_TYPE"),
            ((1..=12).contains(&self.period_month), "PERIOD_MONTH"),
            ((2000..=2099).contains(&self.period_year), "PERIOD_YEAR"),
            (self.c_sti_orig <= 9999, "C_STI_ORIG"),
            (self.c_doc.chars().count() == 3, "C_DOC"),
            (self.c_doc_sub.chars().count() == 3, "C_DOC_SUB"),
        ];
        if let Some((_, f)) = checks.iter().find(|(ok, _)| !ok) {
            return Err(FileNameError(format!(
                "Значення {f} не вміщується у позиції імені файлу за наказом № 729"
            )));
        }
        let name = format!(
            "{:02}{:02}{tin}{}{}{:02}{}{:02}{:07}{}{:02}{:04}{:04}.xml",
            self.c_reg,
            self.c_raj,
            self.c_doc,
            self.c_doc_sub,
            self.c_doc_ver,
            self.c_doc_stan,
            self.c_doc_type,
            self.c_doc_cnt,
            self.period_type,
            self.period_month,
            self.period_year,
            self.c_sti_orig
        );
        check(&name)?;
        Ok(name)
    }

    /// Parses a file name back into its parts. A passport `TIN` (`00` + letters + digits) comes
    /// back without the `00`; a numeric `TIN` keeps its zero padding (the name does not tell
    /// an 8-digit ЄДРПОУ padded with zeros from a 10-digit number).
    pub fn parse(name: &str) -> Result<FileName, FileNameError> {
        check(name)?;
        let c: Vec<char> = name.chars().collect();
        let s = |a: usize, b: usize| -> String { c[a..b].iter().collect() };
        let n = |a: usize, b: usize, field: &str| -> Result<u32, FileNameError> {
            number_at(name, &c, a..b, field)
        };
        let tin_raw = s(4, 14);
        let tin = match tin_raw.strip_prefix("00") {
            Some(rest) if is_passport(rest) => rest.to_string(),
            _ => tin_raw,
        };
        Ok(FileName {
            c_reg: n(0, 2, "C_REG")?,
            c_raj: n(2, 4, "C_RAJ")?,
            tin,
            c_doc: s(14, 17),
            c_doc_sub: s(17, 20),
            c_doc_ver: n(20, 22, "C_DOC_VER")?,
            c_doc_stan: n(22, 23, "C_DOC_STAN")?,
            c_doc_type: n(23, 25, "C_DOC_TYPE")?,
            c_doc_cnt: n(25, 32, "C_DOC_CNT")?,
            period_type: n(32, 33, "PERIOD_TYPE")?,
            period_month: n(33, 35, "PERIOD_MONTH")?,
            period_year: number_at(name, &c, 35..39, "PERIOD_YEAR")?,
            c_sti_orig: n(39, 43, "C_STI_ORIG")?,
        })
    }

    /// Form code of the name: `J0200126`.
    pub fn form_code(&self) -> String {
        format!("{}{}{:02}", self.c_doc, self.c_doc_sub, self.c_doc_ver)
    }
}

/// Reads positions `range` (in characters) of the file name `name` (`chars` are its characters) as
/// a number. The name check has already required digits there; if there are still none, it is an
/// error that names the field, never a zero.
pub(crate) fn number_at<T: std::str::FromStr>(
    name: &str,
    chars: &[char],
    range: std::ops::Range<usize>,
    field: &str,
) -> Result<T, FileNameError> {
    chars
        .get(range)
        // saturate: a part of a file name that is not a number fails the check of the name below (None)
        .and_then(|c| c.iter().collect::<String>().parse().ok())
        .ok_or_else(|| {
            FileNameError(format!(
                "Ім'я файлу «{name}»: на позиціях {field} немає числа"
            ))
        })
}

/// Checks `name` against `DGFilename` of `common_types.xsd`.
pub fn check(name: &str) -> Result<(), FileNameError> {
    let schema = schemas::schema("J1201016").map_err(|e| FileNameError(e.to_string()))?;
    let ty = TypeRef::Named("DGFilename".into());
    xsd::check_value(&schema, &ty, name).map_err(|_| {
        FileNameError(format!(
            "Ім'я файлу «{name}» не відповідає стандарту (наказ № 729, тип DGFilename)"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pn() -> FileName {
        FileName {
            c_reg: 26,
            c_raj: 50,
            tin: "12345678".into(),
            c_doc: "J12".into(),
            c_doc_sub: "010".into(),
            c_doc_ver: 16,
            c_doc_stan: 1,
            c_doc_type: 0,
            c_doc_cnt: 15,
            period_type: 1,
            period_month: 10,
            period_year: 2026,
            c_sti_orig: 2650,
        }
    }

    #[test]
    fn tax_xml_examples() {
        // ПН № 15 від 15.10.2026
        assert_eq!(
            pn().render().unwrap(),
            "26500012345678J1201016100000001511020262650.xml"
        );
        // The example from наказ № 729 itself.
        let ex = FileName::parse("23010000223816J0100112100000000151220102301.xml").unwrap();
        assert_eq!((ex.c_reg, ex.c_raj, ex.tin.as_str()), (23, 1, "0000223816"));
        assert_eq!(ex.form_code(), "J0100112");
        assert_eq!(
            (
                ex.period_type,
                ex.period_month,
                ex.period_year,
                ex.c_sti_orig
            ),
            (5, 12, 2010, 2301)
        );
        // ФОП: РНОКПП, ДПІ 2651, F0103309 (version 9 → 09 in the name)
        let fop = FileName {
            c_raj: 51,
            tin: "3456789012".into(),
            c_doc: "F01".into(),
            c_doc_sub: "033".into(),
            c_doc_ver: 9,
            c_doc_cnt: 1,
            period_type: 5,
            period_month: 12,
            c_sti_orig: 2651,
            ..pn()
        };
        assert_eq!(
            fop.render().unwrap(),
            "26513456789012F0103309100000000151220262651.xml"
        );
    }

    #[test]
    fn round_trip_and_passport() {
        let mut f = pn();
        f.tin = "КВ123456".into();
        let name = f.render().unwrap();
        assert_eq!(
            name.chars().skip(4).take(10).collect::<String>(),
            "00КВ123456"
        );
        assert_eq!(FileName::parse(&name).unwrap(), f);
    }

    #[test]
    fn rejects_bad_parts() {
        let mut f = pn();
        f.c_doc_cnt = 10_000_000;
        assert!(f.render().is_err());
        let mut f = pn();
        f.tin = "12AB".into();
        assert!(f.render().is_err());
        assert!(FileName::parse("26500012345678J1201016100000001511020262650.txt").is_err());
        assert!(FileName::parse("2650012345678J1201016100000001511020262650.xml").is_err());
    }
}
