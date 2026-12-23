//! «Таблиця даних платника податку» (Порядок КМУ №1165): УКТЗЕД/ДКПП codes of goods and
//! services the payer supplies and КВЕД codes of its activities. Codes in the table lift the
//! volume-based risk criterion of the ERPN simulator.

use engine::prelude::*;
use rusqlite::{OptionalExtension, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::domain::rows::code_is_well_formed;

/// The kind of a code of the table (`pri_vat_data_table_codes.kind`, [`DataCode::kind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum DataCodeKind {
    /// УКТЗЕД / ДКПП of goods and services.
    #[value(code = "UKTZED")]
    Uktzed,
    /// КВЕД of activities.
    #[value(code = "KVED")]
    Kved,
}

/// One code of the table.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "VatDataCode")]
pub struct DataCode {
    /// `uktzed` (УКТЗЕД / ДКПП of goods and services) or `kved`.
    #[schemars(extend("enum" = <DataCodeKind as engine::codes::CodeEnum>::CODES))]
    pub kind: String,
    pub code: String,
}

/// The whole table of an organization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatDataTable")]
pub struct DataTable {
    pub org: Id,
    pub codes: Vec<DataCode>,
    pub updated_at: Option<String>,
}

impl DataTable {
    /// Whether an УКТЗЕД/ДКПП code of a row is covered by the table. A table code covers all
    /// longer codes that start with it (a group code `1701` covers `1701991000`).
    pub fn covers(&self, code: &str) -> bool {
        let code = code.trim();
        !code.is_empty()
            && self
                .codes
                .iter()
                .any(|c| c.kind == DataCodeKind::Uktzed.code() && code.starts_with(c.code.as_str()))
    }
}

fn kved_is_well_formed(code: &str) -> bool {
    match code.split_once('.') {
        Some((a, b)) => {
            a.len() == 2
                && a.chars().all(|c| c.is_ascii_digit())
                && (1..=2).contains(&b.len())
                && b.chars().all(|c| c.is_ascii_digit())
        }
        None => false,
    }
}

/// Loads the table of an organization: the rows of one organization by its key (a bounded read).
pub fn load(ctx: &dyn engine::BoundedReads, org: &Id) -> Result<DataTable> {
    let tables = ctx.own_tables();
    let codes = tables
        .prepare_cached(
            "SELECT kind, code FROM pri_vat_data_table_codes WHERE org_id = ?1 ORDER BY kind DESC, code",
        )?
        .query_map([org], |r| {
            Ok(DataCode {
                kind: r.get(0)?,
                code: r.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let updated_at: Option<String> = tables
        .prepare_cached("SELECT updated_at FROM pri_vat_data_tables WHERE org_id = ?1")?
        .query_row([org], |r| r.get(0))
        .optional()?;
    Ok(DataTable {
        org: *org,
        codes,
        updated_at,
    })
}

/// Replaces the table of an organization. All codes are validated first; duplicates are
/// merged. The table is read back by [`load`].
pub fn save(ctx: &mut WriteCtx<'_>, org: &Id, codes: &[DataCode]) -> Result<()> {
    ctx.catalog_item_of("organization", org)?;
    let mut errors = Vec::new();
    let mut clean: Vec<DataCode> = Vec::new();
    for (i, c) in codes.iter().enumerate() {
        let code = c.code.trim().to_string();
        let kind = DataCodeKind::parse(c.kind.as_str());
        let ok = match kind {
            Some(DataCodeKind::Uktzed) => code_is_well_formed(&code),
            Some(DataCodeKind::Kved) => kved_is_well_formed(&code),
            None => {
                errors.push(FieldError::new(
                    format!("codes[{i}].kind"),
                    format!(
                        "Рядок {}: вид коду має бути «uktzed» (УКТ ЗЕД/ДКПП) або «kved» (КВЕД)",
                        i + 1
                    ),
                ));
                continue;
            }
        };
        if !ok {
            let hint = if kind == Some(DataCodeKind::Kved) {
                "код КВЕД має вигляд 46.90"
            } else {
                "код УКТ ЗЕД має містити 4–10 цифр, код ДКПП — групи цифр через крапку"
            };
            errors.push(FieldError::new(
                format!("codes[{i}].code"),
                format!("Рядок {}: некоректний код «{code}» — {hint}", i + 1),
            ));
            continue;
        }
        clean.push(DataCode {
            kind: c.kind.clone(),
            code,
        });
    }
    Error::check(errors)?;
    clean.sort();
    clean.dedup();
    // The codes of an organization hold for all its periods: a change from the beginning.
    ctx.write_own(
        crate::model::schema::DATA_TABLE_CODES,
        Some(org),
        ChangeFrom::Start,
        |own| {
            own.execute(
                "DELETE FROM pri_vat_data_table_codes WHERE org_id = ?1",
                [org],
            )?;
            for c in &clean {
                own.execute(
                    "INSERT INTO pri_vat_data_table_codes(org_id, kind, code) VALUES (?1, ?2, ?3)",
                    params![org, c.kind, c.code],
                )?;
            }
            Ok(())
        },
    )?;
    let now = ctx.app().now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    ctx.write_own(
        crate::model::schema::DATA_TABLES,
        Some(org),
        ChangeFrom::Start,
        |own| {
            own.execute(
                "INSERT INTO pri_vat_data_tables(org_id, updated_at) VALUES (?1, ?2)
                 ON CONFLICT(org_id) DO UPDATE SET updated_at = excluded.updated_at",
                params![org, now],
            )
        },
    )?;
    ctx.notify(crate::VatEntity::DataTable, org, "CHANGED");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_coverage() {
        let t = DataTable {
            org: Id::from_u128(1),
            codes: vec![
                DataCode {
                    kind: "UKTZED".into(),
                    code: "1701".into(),
                },
                DataCode {
                    kind: "KVED".into(),
                    code: "17.01".into(),
                },
            ],
            updated_at: None,
        };
        assert!(t.covers("1701"));
        assert!(t.covers("1701991000"));
        assert!(!t.covers("1702"));
        assert!(!t.covers(""));
        // КВЕД codes never cover goods codes
        assert!(!t.covers("17.01"));
    }

    #[test]
    fn kved_format() {
        assert!(kved_is_well_formed("46.90"));
        assert!(kved_is_well_formed("46.9"));
        assert!(!kved_is_well_formed("4690"));
        assert!(!kved_is_well_formed("46.900"));
        assert!(!kved_is_well_formed("4.90"));
    }
}
