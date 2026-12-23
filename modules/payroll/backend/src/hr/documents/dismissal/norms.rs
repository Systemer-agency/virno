//! The norms of the dismissal legislation: the date from which a basis of dismissal exists, the
//! severance ст. 44 КЗпП gives for it, and the date from which ч. 3 ст. 119 КЗпП keeps the job of a
//! called-up employee. The module only declares the norms; their versions with the dates and the
//! bases are in the data file `norms/hr.yaml`. A new redaction of ст. 44, or a new point of the law
//! that only moves a date, is a new version, not code; a new point is a new value of
//! [`DismissalBasis`] and a version that names it.

use chrono::NaiveDate;
use engine::norms::keys::def;
use engine::norms::{
    BasisKind, NormColumn, NormDef, NormGroup, NormKind, NormList, NormRow, NormSwitch, NormUnit,
    in_group,
};
use engine::prelude::*;

use super::DismissalBasis;

/// A dismissal basis in a row of a list: its [`DismissalBasis`] code (a code outside the values is
/// a read error that names it).
fn basis_code<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<DismissalBasis, D::Error> {
    let code = <String as serde::Deserialize>::deserialize(d)?;
    DismissalBasis::parse(&code)
        .ok_or_else(|| serde::de::Error::custom(format!("невідома підстава звільнення «{code}»")))
}

/// A row of [`DISMISSAL_BASES`]: a basis of dismissal in force on the date of the redaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BasisRow {
    #[serde(deserialize_with = "basis_code")]
    pub basis: DismissalBasis,
}

impl NormRow for BasisRow {
    const COLUMNS: &'static [NormColumn] = &[NormColumn {
        name: "basis",
        label: "Підстава звільнення",
        unit: NormUnit::Code,
    }];
}

/// The bases of dismissal that exist on a date (ст. 36, 38–41, 45 КЗпП, ч. 1 ст. 4 Закону
/// № 2136-IX). A version is the whole redaction of the list; a point added by a law makes a new
/// version from the day it enters into force. «Інша підстава» is in every redaction.
pub const DISMISSAL_BASES: NormList<BasisRow> = NormList::new(def(
    "hr.dismissal_bases",
    "Підстави припинення трудового договору (ст. 36, 38–41, 45 КЗпП; ч. 1 ст. 4 Закону № 2136-IX)",
    NormKind::List,
    None,
));

/// What ст. 44 КЗпП gives for a basis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SeveranceKind {
    /// «не менше N-місячного середнього заробітку»: the accountant may give more.
    AvgMonthsMin,
    /// «у розмірі N мінімальних заробітних плат» (п. 3 ст. 36): the document computes it, on the
    /// minimum wage of the dismissal date.
    MinWages,
}

/// A row of [`SEVERANCE_MINIMUMS`]: the severance of a basis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SeveranceRow {
    #[serde(deserialize_with = "basis_code")]
    pub basis: DismissalBasis,
    pub kind: SeveranceKind,
    pub value: u32,
}

impl NormRow for SeveranceRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "basis",
            label: "Підстава звільнення",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "kind",
            label: "Вид: AVG_MONTHS_MIN — не менше середніх місячних заробітків, MIN_WAGES — мінімальних заробітних плат",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "value",
            label: "Кількість",
            unit: NormUnit::Multiple,
        },
    ];
}

/// The severance pay on dismissal (ст. 44 КЗпП) by the basis: a basis without a row has none.
pub const SEVERANCE_MINIMUMS: NormList<SeveranceRow> = NormList::new(def(
    "hr.severance_minimums",
    "Вихідна допомога при звільненні (ст. 44 КЗпП)",
    NormKind::List,
    None,
));

/// An employee called up to military service in the special period keeps the job and the position
/// (ч. 3 ст. 119 КЗпП, from 01.04.2014, Закон № 1169-VII). A dismissal under п. 3 ст. 36 is then
/// possible only if the guarantee does not cover the employee («крім випадків, коли за працівником
/// зберігаються місце роботи, посада відповідно до частини третьої статті 119»). No version means
/// no guarantee.
pub const MILITARY_SERVICE_KEEPS_JOB: NormSwitch = NormSwitch::new(def(
    "hr.military_service_keeps_job",
    "Призваному на військову службу під час особливого періоду зберігаються місце роботи і посада (ч. 3 ст. 119 КЗпП)",
    NormKind::Integer,
    None,
));

/// The severance that the law gives for `basis` on `date`: the row of [`SEVERANCE_MINIMUMS`], or
/// `None` if there is no severance.
pub fn severance_of(
    ctx: &dyn engine::BoundedReads,
    basis: DismissalBasis,
    date: NaiveDate,
) -> Result<Option<SeveranceRow>> {
    Ok(SEVERANCE_MINIMUMS
        .on(ctx, date)?
        .into_iter()
        .find(|r| r.basis == basis))
}

/// Checks whether `basis` exists on `date`: `Ok(None)` if it does; `Ok(Some(..))` if it does not,
/// with the first later version of [`DISMISSAL_BASES`] that has it (`None` if there is no such
/// version).
pub fn basis_not_in_force(
    ctx: &dyn engine::BoundedReads,
    basis: DismissalBasis,
    date: NaiveDate,
) -> Result<Option<Option<engine::norms::NormVersion>>> {
    if DISMISSAL_BASES
        .on(ctx, date)?
        .iter()
        .any(|r| r.basis == basis)
    {
        return Ok(None);
    }
    let later = DISMISSAL_BASES
        .versions(ctx)?
        .into_iter()
        .filter(|v| v.valid_from > date && v.status != BasisKind::Proposed)
        .find(|v| {
            serde_json::from_str::<Vec<BasisRow>>(&v.value)
                .is_ok_and(|rows| rows.iter().any(|r| r.basis == basis))
        });
    Ok(Some(later))
}

/// The words of «не менше …» in ст. 44 КЗпП for `n` average monthly earnings: «середнього місячного
/// заробітку», «тримісячного середнього заробітку», «шестимісячного середнього заробітку» (the
/// numeral stems belong to the language, the numbers to the norm).
pub fn at_least_words(n: u32) -> String {
    let stem = match n {
        1 => return "середнього місячного заробітку".to_string(),
        2 => "дво",
        3 => "три",
        4 => "чотири",
        5 => "п'яти",
        6 => "шести",
        7 => "семи",
        8 => "восьми",
        9 => "дев'яти",
        10 => "десяти",
        11 => "одинадцяти",
        12 => "дванадцяти",
        _ => return format!("{n} середніх місячних заробітків"),
    };
    format!("{stem}місячного середнього заробітку")
}

/// The descriptions of the norms (`m.norms`), in the group of the payroll.
pub const DEFS: &[NormDef] = &in_group(
    NormGroup::Payroll,
    [
        DISMISSAL_BASES.def(),
        SEVERANCE_MINIMUMS.def(),
        MILITARY_SERVICE_KEEPS_JOB.def(),
    ],
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_the_minimum_follow_the_law() {
        // ст. 44 КЗпП: «не менше середнього місячного заробітку», «не менше тримісячного
        // середнього заробітку», «не менше ніж шестимісячний середній заробіток»
        assert_eq!(at_least_words(1), "середнього місячного заробітку");
        assert_eq!(at_least_words(3), "тримісячного середнього заробітку");
        assert_eq!(at_least_words(6), "шестимісячного середнього заробітку");
        assert_eq!(at_least_words(24), "24 середніх місячних заробітків");
    }

    #[test]
    fn the_rows_read_the_codes_of_the_bases() {
        let rows: Vec<SeveranceRow> = serde_json::from_str(
            r#"[{"basis": "ART41_P5", "kind": "AVG_MONTHS_MIN", "value": 6}, {"basis": "ART36_P3", "kind": "MIN_WAGES", "value": 2}]"#,
        )
        .unwrap();
        assert_eq!(rows[0].basis, DismissalBasis::Art41P5);
        assert_eq!(rows[1].kind, SeveranceKind::MinWages);
        assert!(serde_json::from_str::<Vec<BasisRow>>(r#"[{"basis": "ART41"}]"#).is_err());
    }
}
