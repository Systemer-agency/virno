//! The registry of the sets. A module declares a reference data set with `m.reference_sets(&[…])`,
//! as it declares its norms: its code, the version of its row schema that the module reads, the
//! type of a row's data, the checks of the set as a whole and where the set is stored in a
//! database, as the cards of a catalog ([`SetTarget::Catalog`]) or in the database's reference
//! table ([`SetTarget::Table`]).

use serde::de::DeserializeOwned;

use super::manifest::SetEntry;
use super::pack::SetRow;
use crate::fields::Row;

/// A catalog card built from the rows of a set ([`SetTarget::Catalog`]).
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogRow {
    pub code: String,
    pub name: String,
    /// The card fields that the set fills; the merge rewrites only these.
    pub data: Row,
}

/// Builds the cards of a catalog from the rows of its set. The structure of the catalog is defined
/// here (the level and use of a КЗЕП code are computed from the whole set).
pub type MapFn = fn(&[SetRow]) -> Result<Vec<CatalogRow>, String>;

/// Checks of a set as a whole (ДПІ: `C_STI = C_REG·100 + C_RAJ`; КЗЕП: the parent of every code is
/// in the set); returns the texts of the faults.
pub type CheckFn = fn(&[SetRow]) -> Vec<String>;

/// Where a set is stored in a database.
#[derive(Clone, Copy)]
pub enum SetTarget {
    /// The cards of the catalog `catalog`, built from the rows by `map`; the key of a row is the
    /// code of a card.
    Catalog { catalog: &'static str, map: MapFn },
    /// The rows as they are, in `pri_core_reference_rows`, read by [`super::RefSet`].
    Table,
}

impl std::fmt::Debug for SetTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SetTarget::Catalog { catalog, .. } => write!(f, "Catalog({catalog})"),
            SetTarget::Table => f.write_str("Table"),
        }
    }
}

/// The type of the data of a set's rows: rows are checked against it, and its JSON Schema documents
/// the set.
#[derive(Clone, Copy)]
pub struct RowType {
    parse: fn(&serde_json::Map<String, serde_json::Value>) -> Result<(), String>,
    schema: fn() -> serde_json::Value,
}

impl RowType {
    /// The type `T` (`Deserialize` with `deny_unknown_fields`, `JsonSchema`).
    pub const fn of<T: DeserializeOwned + schemars::JsonSchema>() -> RowType {
        RowType {
            parse: parse_as::<T>,
            schema: schema_of::<T>,
        }
    }

    /// Checks the data of a row.
    pub fn check(&self, data: &serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
        (self.parse)(data)
    }

    /// The JSON Schema of row data.
    pub fn schema(&self) -> serde_json::Value {
        (self.schema)()
    }
}

fn parse_as<T: DeserializeOwned>(
    data: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    serde_json::from_value::<T>(serde_json::Value::Object(data.clone()))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn schema_of<T: schemars::JsonSchema>() -> serde_json::Value {
    // saturate: a schema that cannot be serialized becomes null (it is only for documentation)
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or_default()
}

/// A module's declaration of a reference data set.
#[derive(Clone, Copy)]
pub struct ReferenceSetDef {
    /// `<module>.<snake_case>`: `engine.kved`, `trade.pkv`.
    pub code: &'static str,
    /// The name for the screen «Довідкові дані» and the signal of a missing set.
    pub label: &'static str,
    /// The highest version of the row schema that the module reads.
    pub schema: u32,
    pub target: SetTarget,
    pub rows: RowType,
    pub check: Option<CheckFn>,
}

impl std::fmt::Debug for ReferenceSetDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReferenceSetDef")
            .field("code", &self.code)
            .field("schema", &self.schema)
            .field("target", &self.target)
            .finish_non_exhaustive()
    }
}

impl ReferenceSetDef {
    /// The catalog the set fills, if it fills one.
    pub fn catalog(&self) -> Option<&'static str> {
        match self.target {
            SetTarget::Catalog { catalog, .. } => Some(catalog),
            SetTarget::Table => None,
        }
    }

    /// Whether the set is stored in the database's reference table.
    pub fn target_is_table(&self) -> bool {
        matches!(self.target, SetTarget::Table)
    }

    /// Checks whether a pack's set may be applied: the module reads its schema version, every row
    /// has the set's type, the set's checks pass and, for a catalog, its cards can be built.
    /// Returns the cards if so.
    pub fn admit(&self, entry: &SetEntry, rows: &[SetRow]) -> Result<Vec<CatalogRow>, String> {
        if entry.schema > self.schema {
            return Err(format!(
                "Набір «{}» новішої схеми: оновіть програму",
                self.label
            ));
        }
        for r in rows {
            self.rows
                .check(&r.data)
                .map_err(|e| format!("набір «{}», ключ «{}»: {e}", self.code, r.key))?;
        }
        if let Some(check) = self.check {
            let faults = check(rows);
            if !faults.is_empty() {
                return Err(format!("набір «{}»: {}", self.code, faults.join("; ")));
            }
        }
        match self.target {
            SetTarget::Catalog { map, .. } => {
                map(rows).map_err(|e| format!("набір «{}»: {e}", self.code))
            }
            SetTarget::Table => Ok(Vec::new()),
        }
    }
}
