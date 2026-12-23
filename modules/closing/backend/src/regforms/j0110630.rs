//! The appendix АМ (J0110630) of the profit tax return: «Інформація щодо нарахованої амортизації»
//! by tax group (наказ Мінфіну від 20.10.2015 № 897, додаток АМ у ред. наказу від 05.12.2024 № 621
//! зі змінами № 659; XSD `engine/crates/regforms/xsd/J0100130/J0110630.xsd`; the printed form is
//! from the archive `j0100130.arj` of 01.10.2026).
//!
//! | Rows | Groups (field `taxGroup` of the card) | Columns |
//! |---|---|---|
//! | А2–А9, А12, А14–А16 (`R0102`…`R0116`) | fixed assets and other non-current assets of ПКУ пп. 138.3.3 (3.1–3.3 → А3, 4 and 4.1 → А4) | `G3` — the tax residual value of the group at the beginning of the reporting period (1 January: the return is cumulative, п. 137.4 ПКУ), `G4` — at its end, `G5` — the tax depreciation of the period (п. 138.3) |
//! | А17 (`R0117`) | the sum of А1–А16 | the same |
//! | Н1–Н6 (`R0201`…`R0206`) | intangible assets of п. 138.3.4 (`NMA1` … `NMA6`); `G2` — the number of the group | the same |
//! | Н7 (`R0207`) | the sum of Н1–Н6 | the same |
//! | 1.2.1 (`R00121G3`) | А17 + Н7, column 5 | goes to the line 1.2.1 АМ of the appendix РІ (примітка 1) |
//!
//! The form has «Х» in the rows А1 (land), А10 (library funds), А11 (low-value non-current assets)
//! and А13 (natural resources). ПКУ пп. 14.1.138 excludes library funds and assets of up to 20 000
//! грн from the fixed assets and п. 138.1, 138.2 speak of «основних засобів та/або нематеріальних
//! активів»: the groups 10, 11 take no part in the differences (`LAW`) and the assets module leaves
//! them out of the figures by group. Group 13 is a fixed asset of пп. 14.1.138 (запаси корисних
//! копалин) without a row: its tax depreciation stays in the line 1.2.1 АМ of the appendix РІ and
//! the package warns that the two lines differ (unverified). The sub-rows «у тому числі» А3.1, А3
//! (житлові), А4.1, А5.1, А9.1 (the minimum terms of п. 43, 43¹ and the dwellings of п. 69 підрозд.
//! 4 розд. XX ПКУ), the row КП (capitalised interest) and the inventory of the assets of п. 43¹
//! (`R0301`–`R0304`) are not filled: the assets module records none of these attributes.

use engine::ports::TaxGroupFigures;
use kernel::Amount;
use regforms::FormData;
use regforms::forms::Dec0;
use rust_decimal::Decimal;
use serde::Serialize;

/// Code of the appendix АМ.
pub const J0110630: &str = "J0110630";

/// A row of the appendix: А2 … А16, Н1 … Н6.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AmRow {
    /// The code of the form row (`А3`, `Н5`).
    pub code: String,
    /// Element prefix of the XSD (`R0103`, `R0205`).
    pub element: String,
    pub label: String,
    /// The number of the intangible group (column 2 of the rows Н1–Н6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<u8>,
    /// Column 3 — the carrying amount at the beginning of the reporting period.
    pub begin: Dec0,
    /// Column 4 — at the end of the reporting period.
    pub end: Dec0,
    /// Column 5 — the tax depreciation of the reporting period.
    pub depreciation: Dec0,
}

/// The values of the appendix in whole hryvnias (ПКУ п. 46.3; `DGdecimal0`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AmValues {
    /// Filled rows of fixed assets (А…) and then of intangible assets (Н…).
    pub rows: Vec<AmRow>,
    /// Row А17: the sum of А1–А16 (columns 3, 4, 5).
    pub a17: [Dec0; 3],
    /// Row Н7: the sum of Н1–Н6.
    pub n7: [Dec0; 3],
    /// Row 1.2.1 = А17 + Н7, column 5.
    pub r00121: Dec0,
    /// The exact tax depreciation of the groups that have a row (before rounding).
    #[serde(skip)]
    pub depreciation_exact: Amount,
    /// The groups without a row of the form («Х»: 13; the groups 10, 11 do not come from the assets
    /// module) with their exact tax depreciation of the period (`(group, label, depreciation)`).
    pub without_row: Vec<(String, String, Decimal)>,
}

impl AmValues {
    /// The appendix has something to file.
    pub fn is_filled(&self) -> bool {
        !self.rows.is_empty()
    }
}

/// A row of the form: `(code, element, label, number of the intangible group)`.
type FormRow = (&'static str, &'static str, &'static str, Option<u8>);

/// The rows of the form by tax group; the form has «Х» for a group not listed.
// not-a-norm: form: the rows of the appendix АМ form by tax group, that is, the structure of the
// form; its edition is the XSD of J0110630
const ROWS: &[(&[&str], FormRow)] = &[
    (
        &["2"],
        (
            "А2",
            "R0102",
            "Група 2 — капітальні витрати на поліпшення земель",
            None,
        ),
    ),
    (
        &["3.1", "3.2", "3.3"],
        (
            "А3",
            "R0103",
            "Група 3 — будівлі, споруди, передавальні пристрої",
            None,
        ),
    ),
    (
        &["4", "4.1"],
        ("А4", "R0104", "Група 4 — машини та обладнання", None),
    ),
    (
        &["5"],
        ("А5", "R0105", "Група 5 — транспортні засоби", None),
    ),
    (
        &["6"],
        (
            "А6",
            "R0106",
            "Група 6 — інструменти, прилади, інвентар, меблі",
            None,
        ),
    ),
    (&["7"], ("А7", "R0107", "Група 7 — тварини", None)),
    (
        &["8"],
        ("А8", "R0108", "Група 8 — багаторічні насадження", None),
    ),
    (
        &["9"],
        ("А9", "R0109", "Група 9 — інші основні засоби", None),
    ),
    (
        &["12"],
        (
            "А12",
            "R0112",
            "Група 12 — тимчасові (нетитульні) споруди",
            None,
        ),
    ),
    (
        &["14"],
        ("А14", "R0114", "Група 14 — інвентарна тара", None),
    ),
    (
        &["15"],
        ("А15", "R0115", "Група 15 — предмети прокату", None),
    ),
    (
        &["16"],
        (
            "А16",
            "R0116",
            "Група 16 — довгострокові біологічні активи",
            None,
        ),
    ),
    (
        &["NMA1"],
        (
            "Н1",
            "R0201",
            "НМА група 1 — права користування природними ресурсами",
            Some(1),
        ),
    ),
    (
        &["NMA2"],
        (
            "Н2",
            "R0202",
            "НМА група 2 — права користування майном",
            Some(2),
        ),
    ),
    (
        &["NMA3"],
        (
            "Н3",
            "R0203",
            "НМА група 3 — права на комерційні позначення",
            Some(3),
        ),
    ),
    (
        &["NMA4"],
        (
            "Н4",
            "R0204",
            "НМА група 4 — права на об'єкти промислової власності",
            Some(4),
        ),
    ),
    (
        &["NMA5"],
        (
            "Н5",
            "R0205",
            "НМА група 5 — авторське право та суміжні з ним права",
            Some(5),
        ),
    ),
    (
        &["NMA6"],
        (
            "Н6",
            "R0206",
            "НМА група 6 — інші нематеріальні активи",
            Some(6),
        ),
    ),
];

/// The form row of a tax group; `None` if the form has «Х».
fn row_of(group: &str) -> Option<FormRow> {
    ROWS.iter()
        .find(|(groups, _)| groups.contains(&group))
        .map(|&(_, row)| row)
}

/// The label of a group that has no row in the form.
fn label_without_row(group: &str) -> String {
    match group {
        "10" => "група 10 — бібліотечні фонди".to_string(),
        "11" => "група 11 — малоцінні необоротні матеріальні активи".to_string(),
        "13" => "група 13 — природні ресурси".to_string(),
        other => format!("група {other}"),
    }
}

/// A row of the form with the exact sums of its groups: `(code, element, label, number of the
/// intangible group, [column 3, column 4, column 5])`.
type RowSums = (
    &'static str,
    &'static str,
    &'static str,
    Option<u8>,
    [kernel::Amount; 3],
);

/// The appendix from the figures of the assets module by tax group. Each row is rounded to
/// whole hryvnias from the exact sum of its groups; А17, Н7 and 1.2.1 add the rounded rows (the
/// arithmetic of the form).
pub fn am_values(groups: &[TaxGroupFigures]) -> AmValues {
    let mut v = AmValues::default();
    // Exact sums by row, in the order of the groups (А… before Н…)
    let mut exact: Vec<RowSums> = Vec::new();
    for g in groups {
        let Some((code, element, label, group)) = row_of(&g.group) else {
            let dep = g.differences.tax_depreciation;
            if !dep.is_zero() || !g.tax_value_begin.is_zero() || !g.tax_value_end.is_zero() {
                v.without_row
                    .push((g.group.clone(), label_without_row(&g.group), dep.decimal()));
            }
            continue;
        };
        let values = [
            g.tax_value_begin,
            g.tax_value_end,
            g.differences.tax_depreciation,
        ];
        v.depreciation_exact += g.differences.tax_depreciation;
        match exact.iter_mut().find(|r| r.0 == code) {
            Some(r) => {
                for (s, x) in r.4.iter_mut().zip(values) {
                    *s += x;
                }
            }
            None => exact.push((code, element, label, group, values)),
        }
    }
    exact.sort_by_key(|r| (r.3.is_some(), r.1));
    for (code, element, label, group, values) in exact {
        let [begin, end, depreciation] = values.map(|a| Dec0::round_uah(a.decimal()));
        if begin.is_zero() && end.is_zero() && depreciation.is_zero() {
            continue;
        }
        let total = if group.is_some() {
            &mut v.n7
        } else {
            &mut v.a17
        };
        for (t, x) in total.iter_mut().zip([begin, end, depreciation]) {
            *t += x;
        }
        v.rows.push(AmRow {
            code: code.to_string(),
            element: element.to_string(),
            label: label.to_string(),
            group,
            begin,
            end,
            depreciation,
        });
    }
    v.r00121 = v.a17[2] + v.n7[2];
    v
}

/// The XML body of the appendix; `regforms` supplies the header flags (state, year, period) and the
/// signatures.
pub fn am_form(v: &AmValues) -> FormData {
    let mut d = FormData::new(J0110630);
    let put = |d: &mut FormData, element: &str, values: [Dec0; 3]| {
        for (column, x) in ["G3", "G4", "G5"].iter().zip(values) {
            if !x.is_zero() {
                d.set(&format!("{element}{column}"), x.decimal());
            }
        }
    };
    for r in &v.rows {
        if let Some(n) = r.group {
            d.set(&format!("{}G2", r.element), Decimal::from(n));
        }
        put(&mut d, &r.element, [r.begin, r.end, r.depreciation]);
    }
    if v.rows.iter().any(|r| r.group.is_none()) {
        put(&mut d, "R0117", v.a17);
    }
    if v.rows.iter().any(|r| r.group.is_some()) {
        put(&mut d, "R0207", v.n7);
    }
    // The total of the appendix (line 1.2.1, carried to РІ 1.2.1 АМ) is a field of the form; the
    // rows of the groups above are elements by the code of each tax group (data of the form).
    d.put(regforms::forms::J0110630::R00121G3, v.r00121);
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::ports::DepreciationDifferences;
    use engine::testing::amount;
    use rust_decimal_macros::dec;

    fn g(group: &str, begin: &str, end: &str, dep: &str) -> TaxGroupFigures {
        TaxGroupFigures {
            group: group.to_string(),
            tax_value_begin: amount(begin),
            tax_value_end: amount(end),
            differences: DepreciationDifferences {
                tax_depreciation: amount(dep),
                ..Default::default()
            },
        }
    }

    #[test]
    fn rows_totals_and_the_line_121() {
        // Groups 3.1 and 3.3 share А3; 4.1 is А4; NMA5 is Н5 with the number of the group in column
        // 2; group 13 has no row («Х»).
        let v = am_values(&[
            g("3.1", "1000000.40", "900000.40", "100000"),
            g("3.3", "0", "50000.20", "1000.30"),
            g("4.1", "20000", "15000", "5000.50"),
            g("13", "0", "0", "9000"),
            g("NMA5", "12000", "6000", "6000"),
        ]);
        let codes: Vec<&str> = v.rows.iter().map(|r| r.code.as_str()).collect();
        assert_eq!(codes, ["А3", "А4", "Н5"]);
        // А3: 1 000 000,40 → 1 000 000; 950 000,60 → 950 001; 101 000,30 → 101 000
        assert_eq!(
            (v.rows[0].begin, v.rows[0].end, v.rows[0].depreciation),
            (
                Dec0::from(1000000i64),
                Dec0::from(950001i64),
                Dec0::from(101000i64)
            )
        );
        // А4: 5 000,50 → 5 001 (half away from zero)
        assert_eq!(v.rows[1].depreciation, Dec0::from(5001i64));
        assert_eq!(
            v.a17,
            [
                Dec0::from(1020000i64),
                Dec0::from(965001i64),
                Dec0::from(106001i64)
            ]
        );
        assert_eq!(
            v.n7,
            [
                Dec0::from(12000i64),
                Dec0::from(6000i64),
                Dec0::from(6000i64)
            ]
        );
        assert_eq!(v.r00121, Dec0::from(112001i64));
        assert_eq!(v.without_row.len(), 1);
        assert_eq!(v.without_row[0].2, dec!(9000));
        let d = am_form(&v);
        assert_eq!(d.number("R0205G2"), dec!(5));
        assert_eq!(d.number("R0117G5"), dec!(106001));
        assert!(!d.is_set("R0104G3") || d.number("R0104G3") == dec!(20000));
        assert_eq!(d.number("R00121G3"), dec!(112001));
    }

    #[test]
    fn empty_groups_give_no_rows() {
        let v = am_values(&[g("5", "0", "0", "0")]);
        assert!(!v.is_filled());
    }
}
