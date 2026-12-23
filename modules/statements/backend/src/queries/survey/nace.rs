//! The mapping of the КВЕД-2010 (ДК 009:2010) classes to the NACE 2.1-UA classes: the Держстат
//! table as reference data (the set `statements.kved_nace` of the pack; the edition of 27.10.2026),
//! used for section XI «Перекодування видів економічної діяльності підприємства у зв'язку з
//! впровадженням NACE 2.1–UA» of form № 202 and for the NACE code in the header of the statements
//! from 2027. By the rule of the form (наказ № 483, виноска 3), a КВЕД class goes either to one
//! NACE class (1:1, n:1: the columns Б and В are filled from the table and the columns 1, 2 repeat
//! section III) or to several (1:n, n:m: the respondent chooses the classes and estimates the
//! split).

use engine::platform::reference::{RefSet, ReferenceSetDef, RowType, SetRow, SetTarget};
use engine::prelude::*;

/// The data of a row of the set `statements.kved_nace` (schema 1): the key is `<КВЕД>/<NACE>`.
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KvedNaceRow {
    /// The class of КВЕД-2010 (`62.01`).
    pub kved: String,
    /// The class of NACE 2.1-UA (`62.10`).
    pub nace_code: String,
    pub nace_name: String,
    /// `1:1`, `n:1`, `1:n` or `n:m`.
    pub change: String,
    /// The date of the Держстат table (`2026-10-27`).
    pub edition: String,
}

/// The reference set of the table (a table in the database).
pub const KVED_NACE_SET: ReferenceSetDef = ReferenceSetDef {
    code: "statements.kved_nace",
    label: "КВЕД → NACE 2.1-UA",
    schema: 1,
    target: SetTarget::Table,
    rows: RowType::of::<KvedNaceRow>(),
    check: Some(check_rows),
};

/// The rows of the set in a database.
pub const KVED_NACE: RefSet<KvedNaceRow> = RefSet::new("statements.kved_nace");

/// The remark when the table is not loaded.
pub const NOT_LOADED: &str = "таблицю КВЕД → NACE 2.1-UA не завантажено (Адміністрування → Довідкові дані): коди NACE заповніть вручну";

/// Checks that the key of a row is `<КВЕД>/<NACE>` of its data and that the change is one of the
/// four kinds.
fn check_rows(rows: &[SetRow]) -> Vec<String> {
    rows.iter()
        .filter(|r| {
            r.key != format!("{}/{}", r.text("kved"), r.text("naceCode"))
                || !matches!(r.text("change"), "1:1" | "n:1" | "1:n" | "n:m")
        })
        .map(|r| {
            format!(
                "рядок «{}»: ключ — «<КВЕД>/<NACE>», тип зміни — 1:1, n:1, 1:n або n:m",
                r.key
            )
        })
        .collect()
}

/// A NACE 2.1-UA class that a КВЕД-2010 class goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NaceTarget {
    pub code: String,
    pub name: String,
    /// `1:1`, `n:1`, `1:n` or `n:m`.
    pub change: String,
}

impl NaceTarget {
    /// Whether the КВЕД class goes to this class only.
    pub fn is_unique(&self) -> bool {
        matches!(self.change.as_str(), "1:1" | "n:1")
    }
}

/// The NACE 2.1-UA classes of a КВЕД-2010 class (`62.01`) in the database table, in code order;
/// empty if there is no such class or the table is not loaded.
pub fn targets<C: BoundedReads + ?Sized>(reads: &C, kved: &str) -> Result<Vec<NaceTarget>> {
    Ok(KVED_NACE
        .with_prefix(reads, &format!("{kved}/"))?
        .into_iter()
        .map(|r| NaceTarget {
            code: r.data.nace_code,
            name: r.data.nace_name.trim().to_string(),
            change: r.data.change,
        })
        .collect())
}

/// The edition of the table in the database as `ДД.ММ.РРРР`; `None` if the table is not loaded.
pub fn table_edition<C: BoundedReads + ?Sized>(reads: &C) -> Result<Option<String>> {
    if !KVED_NACE.applied(reads)? {
        return Ok(None);
    }
    let first = KVED_NACE.with_prefix(reads, "01.11/")?.into_iter().next();
    Ok(first.and_then(|r| {
        chrono::NaiveDate::parse_from_str(&r.data.edition, "%Y-%m-%d")
            // saturate: an edition that is no date names no date in the heading
            .ok()
            .map(|d| d.format("%d.%m.%Y").to_string())
    }))
}

/// The database table read once for a form: its edition and the NACE classes of every КВЕД class.
#[derive(Debug, Clone, Default)]
pub struct NaceTable {
    /// `ДД.ММ.РРРР` of the table; `None` if it is not loaded.
    pub edition: Option<String>,
    targets: std::collections::BTreeMap<String, Vec<NaceTarget>>,
}

impl NaceTable {
    /// Reads the table from the database.
    pub fn load<C: BoundedReads + ?Sized>(reads: &C) -> Result<NaceTable> {
        let mut out = NaceTable {
            edition: table_edition(reads)?,
            targets: std::collections::BTreeMap::new(),
        };
        for r in KVED_NACE.rows(reads)? {
            out.targets
                .entry(r.data.kved.clone())
                .or_default()
                .push(NaceTarget {
                    code: r.data.nace_code,
                    name: r.data.nace_name.trim().to_string(),
                    change: r.data.change,
                });
        }
        Ok(out)
    }

    /// The NACE classes of a КВЕД class, in code order.
    pub fn targets(&self, kved: &str) -> &[NaceTarget] {
        // saturate: a class missing from the table goes to no NACE class (filled in by hand)
        self.targets.get(kved).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_names_both_classes() {
        let row = |key: &str, change: &str| {
            SetRow::of(
                key,
                "",
                &KvedNaceRow {
                    kved: "62.01".into(),
                    nace_code: "62.10".into(),
                    nace_name: "x".into(),
                    change: change.into(),
                    edition: "2026-10-27".into(),
                },
            )
            .unwrap()
        };
        assert!(check_rows(&[row("62.01/62.10", "1:1")]).is_empty());
        assert_eq!(
            check_rows(&[row("62.01/62.20", "1:1"), row("62.01/62.10", "2:1")]).len(),
            2
        );
        assert!(
            NaceTarget {
                code: "62.10".into(),
                name: String::new(),
                change: "n:1".into()
            }
            .is_unique()
        );
    }
}
