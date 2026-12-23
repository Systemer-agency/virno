//! Metadata of the periodic information registers (`pri_core_info_records`,
//! [`crate::platform::ledger::info`]): what the dimensions `d1..d3` and the keys of the JSON
//! `value` mean, so that the report builder can offer a register as a source
//! (`info:<code>.slice_last` / `info:<code>.history`) and `meta.infoRegisters` can describe it.
//!
//! A module declares its registers with [`crate::app::AppBuilder::info_register`]; the same
//! duplicate check as for accumulation registers applies. `accounting_policy` is deliberately not
//! declared: it is one large JSON with its own screen.

use serde::{Deserialize, Serialize};

use crate::meta::{FieldKind, FieldMeta};
use crate::platform::ledger::registers::{DimDef, DimFormat};

/// The register of exchange rates is declared by the engine.
pub use crate::platform::ledger::info::EXCHANGE_RATES;

/// Metadata of a periodic information register.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct InfoRegisterDef {
    pub code: String,
    pub label: String,
    /// Records belong to an organization (`org_id`), or else to the whole database
    /// (`org_id IS NULL`).
    pub org_scoped: bool,
    /// Meaning of `d1..d3` (at most 3), in the order of the positions.
    pub dims: Vec<DimDef>,
    /// The dimensions whose values identify «the same thing» for the slice of the last records
    /// (`slice_last`); if empty, all dimensions. `payroll.hr` keeps the order document in `d2` only
    /// to keep orders of one date apart, so its slice is by the employee alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slice_key: Vec<String>,
    /// Keys of the JSON `value` that may be shown: kind, label, reference type.
    pub values: Vec<FieldMeta>,
    /// Under a key of another document ([`Overlap`]).
    pub overlap: Overlap,
    /// How the closing reads the records: `ClosingInput` is an input of the closing (both
    /// fingerprints), `Analytic` is only carried over (the full fingerprint), `Protected` is not
    /// read (a register of an over-ledger module). Every register declares it; there is no default.
    #[serde(skip, default = "closing_input")]
    #[schemars(skip)]
    pub class: crate::typed::DataClass,
}

/// The class that a deserialized definition gets (the class is not part of the JSON of `meta.*`).
fn closing_input() -> crate::typed::DataClass {
    crate::typed::DataClass::ClosingInput
}

// What a record of an information register written by a document does to a record under the same
// key (the register, the organization, the dimensions, the date) written by another document (as in
// 1С, this is rejected for every register unless the register declares otherwise). Every register
// declares it; there is no default. The doc comments are one line because they are the descriptions
// in the schema of `meta.*` (its budget, `api_docs.rs`).
/// A record under a key of another document: refused or kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "InfoRegisterOverlap")]
pub enum Overlap {
    // The key belongs to the document that wrote it: another document is rejected (1006
    // `INFO_KEY_TAKEN`, «На {дату} уже діє {документ}»), so the April staffing order does not
    // silently remove the record of the March one.
    /// Refused (1006).
    Exclusive,
    // A later document legally supersedes the record of an earlier one under the same key: both
    // records are kept, a read takes that of the latest document (by its date and its place in the
    // day), and unposting it brings the earlier one back.
    /// Both kept, the later read.
    SupersededByLater,
}

impl InfoRegisterDef {
    /// A register with how its records affect the records of other documents under the same key
    /// ([`Overlap`]) and how the closing reads them ([`crate::typed::DataClass`]); neither has a
    /// default.
    pub fn new(code: &str, label: &str, overlap: Overlap, class: crate::typed::DataClass) -> Self {
        InfoRegisterDef {
            code: code.to_string(),
            label: label.to_string(),
            org_scoped: false,
            dims: Vec::new(),
            slice_key: Vec::new(),
            values: Vec::new(),
            overlap,
            class,
        }
    }

    /// Records belong to an organization.
    pub fn org_scoped(mut self) -> Self {
        self.org_scoped = true;
        self
    }

    /// Adds a dimension (`ref_type` is a catalog or document type, `None` for codes).
    pub fn dim(mut self, name: &str, label: &str, ref_type: Option<&str>) -> Self {
        self.dims.push(DimDef::new(name, label, ref_type));
        self
    }

    /// Adds a code dimension with labels of its codes.
    pub fn dim_enum(mut self, name: &str, label: &str, values: &[(&str, &str)]) -> Self {
        self.dims.push(DimDef::enumeration(name, label, values));
        self
    }

    /// Adds a code dimension whose values are not an enumeration ([`DimFormat`]).
    pub fn dim_code(mut self, name: &str, label: &str, format: DimFormat) -> Self {
        self.dims.push(DimDef::code(name, label, format));
        self
    }

    /// Sets the dimensions by which the slice of the last records is taken.
    pub fn slice_key(mut self, dims: &[&str]) -> Self {
        self.slice_key = dims.iter().map(|d| d.to_string()).collect();
        self
    }

    /// Adds a key of the JSON value.
    pub fn value(mut self, field: FieldMeta) -> Self {
        self.values.push(field);
        self
    }

    /// Positions (0-based) of the dimensions of the slice key.
    pub fn slice_positions(&self) -> Vec<usize> {
        if self.slice_key.is_empty() {
            return (0..self.dims.len()).collect();
        }
        self.dims
            .iter()
            .enumerate()
            .filter(|(_, d)| self.slice_key.contains(&d.name))
            .map(|(i, _)| i)
            .collect()
    }
}

/// A name that may become a key of a JSON path: `^[A-Za-z][A-Za-z0-9_]{0,63}$` (the report
/// builder passes paths as parameters, but a name outside the pattern is a developer error).
pub fn is_meta_name(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic())
        && s.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Errors of a definition (empty when it is valid): at most 3 dimensions, names of dimensions
/// and values by [`is_meta_name`] and unique, the slice key names known dimensions.
pub fn check(def: &InfoRegisterDef) -> Vec<String> {
    let mut out = Vec::new();
    let code = &def.code;
    if def.dims.len() > 3 {
        out.push(format!(
            "info register `{code}`: at most 3 dimensions are supported"
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for name in def
        .dims
        .iter()
        .map(|d| &d.name)
        .chain(def.values.iter().map(|v| &v.name))
    {
        if !is_meta_name(name) {
            out.push(format!("info register `{code}`: bad name `{name}`"));
        }
        if !seen.insert(name.clone()) {
            out.push(format!("info register `{code}`: `{name}` declared twice"));
        }
    }
    for k in &def.slice_key {
        if !def.dims.iter().any(|d| d.name == *k) {
            out.push(format!(
                "info register `{code}`: slice key `{k}` is not a dimension"
            ));
        }
    }
    out
}

/// The registers declared by the platform: exchange rates (`d1` is the currency code, value
/// `{"rate": "41.2500"}`, НП(С)БО 21 п. 4–5: the rate on the date of the operation). The accounting
/// core registers its own (the status of a Дія Сіті resident) right after them.
pub fn core_info_registers() -> Vec<InfoRegisterDef> {
    vec![
        InfoRegisterDef::new(
            EXCHANGE_RATES,
            "Курси валют",
            Overlap::Exclusive,
            crate::typed::DataClass::ClosingInput,
        )
        .dim_code("currency", "Валюта (код)", DimFormat::Currency)
        .value(FieldMeta::new("rate", "Курс", FieldKind::Rate)),
    ]
    .into_iter()
    .chain(crate::platform::analytics::registers::registers())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_are_checked() {
        assert!(check(&core_info_registers()[0]).is_empty());
        let bad = InfoRegisterDef::new(
            "x",
            "X",
            Overlap::Exclusive,
            crate::typed::DataClass::ClosingInput,
        )
        .dim("a", "A", None)
        .dim("b", "B", None)
        .dim("c", "C", None)
        .dim("d", "D", None)
        .value(FieldMeta::string("a", "A"))
        .value(FieldMeta::string("1x'", "B"))
        .slice_key(&["z"]);
        let errors = check(&bad);
        assert_eq!(errors.len(), 4, "{errors:?}");
        let hr = InfoRegisterDef::new(
            "hr",
            "HR",
            Overlap::Exclusive,
            crate::typed::DataClass::ClosingInput,
        )
        .dim("employee", "E", Some("employee"))
        .dim("doc", "D", Some("document"))
        .slice_key(&["employee"]);
        assert_eq!(hr.slice_positions(), vec![0]);
        assert_eq!(
            InfoRegisterDef::new(
                "r",
                "R",
                Overlap::Exclusive,
                crate::typed::DataClass::ClosingInput
            )
            .dim("a", "A", None)
            .dim("b", "B", None)
            .slice_positions(),
            vec![0, 1]
        );
        assert!(is_meta_name("vatPayer") && !is_meta_name("a.b") && !is_meta_name(""));
    }
}
