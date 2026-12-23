//! The report of a run, the same for `migration.preview` and `migration.import`, and
//! its `hash`.

use indexmap::IndexMap;
use kernel::{Amount, Id, Qty};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use engine::notice::NoticeCatalog;

pub use crate::notices::MigrationNotice;

/// An error or a warning of a run.
#[derive(Debug, Clone, Default, Serialize, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "MigrationIssue")]
pub struct Issue {
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sheet: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub message: String,
}

/// A warning of a run: an [`Issue`] with a code from the [`MigrationNotice`] catalogue, the only
/// shape that [`Report::notice`] takes. Its place (the file, the row, the account) is set as for
/// any issue.
#[derive(Debug, Clone, PartialEq)]
pub struct Noticed(Issue);

impl Noticed {
    /// The warning `code` with the place and the message of `issue`.
    pub fn of(code: MigrationNotice, issue: Issue) -> Self {
        Noticed(Issue {
            code: code.code().to_string(),
            ..issue
        })
    }

    /// The warning `code` of the whole run (no file, no row).
    pub fn new(code: MigrationNotice, message: impl Into<String>) -> Self {
        Noticed::of(
            code,
            Issue {
                message: message.into(),
                ..Default::default()
            },
        )
    }
}

impl std::ops::Deref for Noticed {
    type Target = Issue;
    fn deref(&self) -> &Issue {
        &self.0
    }
}

impl std::ops::DerefMut for Noticed {
    fn deref_mut(&mut self) -> &mut Issue {
        &mut self.0
    }
}

/// Where a row of the files is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub file: String,
    pub sheet: usize,
    pub row: usize,
}

impl Place {
    /// «<файл>, рядок <N>: »
    pub fn prefix(&self) -> String {
        format!("{}, рядок {}: ", self.file, self.row)
    }

    pub fn issue(&self, code: &str, message: impl Into<String>) -> Issue {
        Issue {
            code: code.to_string(),
            file: Some(self.file.clone()),
            sheet: Some(self.sheet),
            row: Some(self.row),
            message: message.into(),
            ..Default::default()
        }
    }

    /// An issue whose text starts with «<файл>, рядок <N>: ».
    pub fn at(&self, code: &str, text: impl AsRef<str>) -> Issue {
        self.issue(code, format!("{}{}", self.prefix(), text.as_ref()))
    }

    /// The warning `code` of the row: the place of [`Place::issue`].
    pub fn notice(&self, code: MigrationNotice, message: impl Into<String>) -> Noticed {
        Noticed::of(code, self.issue("", message))
    }

    /// The row's warning `code`, with a text that starts with «<файл>, рядок <N>: »
    /// ([`Place::at`]).
    pub fn notice_at(&self, code: MigrationNotice, text: impl AsRef<str>) -> Noticed {
        Noticed::of(code, self.at("", text))
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "MigrationFieldChange")]
pub struct FieldChange {
    pub field: String,
    pub label: String,
    pub from: Value,
    pub to: Value,
    /// The change as the accountant reads it (labels of enumerations, «Так» / «Ні»).
    pub text: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "MigrationFieldConflict")]
pub struct FieldConflict {
    pub field: String,
    pub label: String,
    pub file: Value,
    pub base: Value,
}

/// A row of a catalog sheet or an object created from a balance row.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "MigrationItem")]
pub struct ItemRecord {
    pub file: String,
    pub sheet: usize,
    pub row: usize,
    #[serde(rename = "type")]
    pub object_type: String,
    /// `create`, `update`, `match`, `duplicate`, `skip`, `error`
    pub action: String,
    /// The text in the file that the item comes from (not a reference: the key stays `source`).
    #[serde(rename = "source")]
    pub source_text: String,
    pub name: String,
    pub matched_by: Option<String>,
    pub id: Option<Id>,
    pub changes: Vec<FieldChange>,
    pub conflicts: Vec<FieldConflict>,
    pub duplicate_of: Option<usize>,
    pub message: Option<String>,
    /// The owner of a contract.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterparty: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterparty_matched_by: Option<String>,
}

/// One line of the account map.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "MigrationAccountLine")]
pub struct AccountLine {
    pub from: String,
    pub from_name: Option<String>,
    pub to: Option<String>,
    /// `user`, `skip`, `same`, `parent`, `tax` (the tax's settlement account), `error`
    pub rule: String,
    pub sub: Option<Value>,
    pub dr: Amount,
    pub cr: Amount,
}

/// The balance of one of our accounts in the documents; currency sums are kept per currency.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "MigrationAccountTotal")]
pub struct AccountTotal {
    pub account: String,
    pub dr: Amount,
    pub cr: Amount,
    pub qty: Option<Qty>,
    /// Rows in a foreign currency, by currency.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub currencies: Vec<CurrencyTotal>,
}

/// Rows of an account in one currency.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "MigrationCurrencyTotal")]
pub struct CurrencyTotal {
    pub currency: String,
    pub dr: Amount,
    pub cr: Amount,
    /// Dt − Ct in the currency.
    pub cur_amount: kernel::CurAmount,
}

#[derive(Debug, Clone, Serialize, Default, JsonSchema)]
#[schemars(rename = "MigrationDocAccounts")]
pub struct DocAccounts {
    pub added: Vec<String>,
    pub replaced: Vec<String>,
    pub kept: Vec<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(rename = "MigrationDocument")]
pub struct DocReport {
    #[serde(rename = "type")]
    pub doc_type: String,
    /// `create`, `update`, `unchanged`
    pub action: String,
    pub id: Option<Id>,
    pub number: Option<String>,
    pub accounts: DocAccounts,
}

#[derive(Debug, Clone, Serialize, Default, JsonSchema)]
#[schemars(rename = "MigrationBalances")]
pub struct Balances {
    pub dr: Amount,
    pub cr: Amount,
    pub difference: Amount,
    pub accounts: Vec<AccountTotal>,
    pub documents: Vec<DocReport>,
}

/// Counts of one object type.
#[derive(Debug, Clone, Copy, Default, Serialize, JsonSchema)]
#[schemars(rename = "MigrationCounts")]
pub struct Counts {
    pub create: u32,
    pub update: u32,
    #[serde(rename = "match")]
    pub matched: u32,
    pub duplicate: u32,
    pub skip: u32,
}

/// Object types of the summary, in its order.
pub const TYPES: &[&str] = &[
    "counterparty",
    "contract",
    "item",
    "unit",
    "warehouse",
    "person",
    "employee",
    "division",
    "position",
    "fixed_asset",
    "bank_account",
    "cash_desk",
];

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub date: Option<chrono::NaiveDate>,
    pub counts: IndexMap<String, Counts>,
    pub items: Vec<ItemRecord>,
    pub account_map: Vec<AccountLine>,
    pub balances: Balances,
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
    /// Engine errors that decide the error code of an import (1002 of a locked period).
    pub period_lock: Option<engine::Error>,
}

impl Report {
    pub fn new() -> Self {
        let mut r = Report::default();
        for t in TYPES {
            r.counts.insert((*t).to_string(), Counts::default());
        }
        r
    }

    /// Records an item and counts its action.
    pub fn item(&mut self, rec: ItemRecord) {
        let c = self.counts.entry(rec.object_type.clone()).or_default();
        match rec.action.as_str() {
            "create" => c.create += 1,
            "update" => c.update += 1,
            "match" => c.matched += 1,
            "duplicate" => c.duplicate += 1,
            "skip" => c.skip += 1,
            _ => {}
        }
        self.items.push(rec);
    }

    pub fn error(&mut self, issue: Issue) {
        if !self.errors.contains(&issue) {
            self.errors.push(issue);
        }
    }

    /// Adds a catalogue warning once.
    pub fn notice(&mut self, w: Noticed) {
        if !self.warnings.contains(&w.0) {
            self.warnings.push(w.0);
        }
    }

    /// Whether a warning of this code (and account) was given already (for «one per
    /// account» warnings).
    pub fn warned(&self, code: MigrationNotice, account: Option<&str>) -> bool {
        self.warnings.iter().any(|w| {
            w.code == code.code() && (account.is_none() || w.account.as_deref() == account)
        })
    }

    pub fn conflicts(&self) -> usize {
        self.items.iter().map(|i| i.conflicts.len()).sum()
    }

    pub fn created(&self) -> u32 {
        self.counts.values().map(|c| c.create).sum()
    }

    fn summary(&self) -> Summary {
        Summary {
            counts: self.counts.clone(),
            errors: self.errors.len(),
            warnings: self.warnings.len(),
            conflicts: self.conflicts(),
        }
    }

    /// The report with its hash (`migration.preview`, `migration.import`).
    pub fn to_output(&self) -> MigrationReport {
        let mut out = MigrationReport {
            date: self.date,
            summary: self.summary(),
            items: self.items.clone(),
            account_map: self.account_map.clone(),
            balances: self.balances.clone(),
            errors: self.errors.clone(),
            warnings: self.warnings.clone(),
            hash: String::new(),
            batch: None,
        };
        out.hash = hash(&json!(out));
        out
    }
}

/// The counts of a run: by object type (`counterparty`, `contract`, `item`, …) and the numbers
/// of errors, warnings and conflicts.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(rename = "MigrationSummary")]
pub struct Summary {
    #[serde(flatten)]
    pub counts: IndexMap<String, Counts>,
    pub errors: usize,
    pub warnings: usize,
    pub conflicts: usize,
}

/// The report of a run: what would be (preview) or was (import) created, matched and
/// posted, the account map, the balances, the errors and warnings, and `hash` — the plan the
/// import must find unchanged (`expectedHash`).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MigrationReport {
    pub date: Option<chrono::NaiveDate>,
    pub summary: Summary,
    pub items: Vec<ItemRecord>,
    pub account_map: Vec<AccountLine>,
    pub balances: Balances,
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
    /// SHA-256 of the report without ids, numbers and time.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hash: String,
    /// `migration.import`: the batch in the migration journal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch: Option<Id>,
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36 && Id::parse(s).is_ok()
}

/// Removes what differs between a preview and an import of the same plan: ids and numbers of
/// objects and documents.
fn canonical(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| !matches!(k.as_str(), "id" | "number" | "hash"))
                .map(|(k, v)| (k.clone(), canonical(v)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(canonical).collect()),
        Value::String(s) if is_uuid(s) => Value::String(String::new()),
        other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => {
            other.clone()
        }
    }
}

/// SHA-256 of the canonical JSON of the report without ids, numbers and time.
pub fn hash(report: &Value) -> String {
    hex::encode(Sha256::digest(canonical(report).to_string().as_bytes()))
}

/// «1 помилка», «4 помилки», «9 помилок».
pub fn errors_text(n: usize) -> String {
    kernel::words::counted(n, ["помилка", "помилки", "помилок"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plural_forms() {
        assert_eq!(errors_text(1), "1 помилка");
        assert_eq!(errors_text(4), "4 помилки");
        assert_eq!(errors_text(9), "9 помилок");
        assert_eq!(errors_text(11), "11 помилок");
        assert_eq!(errors_text(21), "21 помилка");
        assert_eq!(errors_text(22), "22 помилки");
        assert_eq!(errors_text(12), "12 помилок");
    }

    #[test]
    fn hash_ignores_ids_and_numbers() {
        let a = json!({"items": [{"id": Id::new(), "name": "x", "counterparty": Id::new().to_string()}],
                       "documents": [{"number": "ВЗ-000001", "action": "create"}]});
        let b = json!({"items": [{"id": null, "name": "x", "counterparty": Id::new().to_string()}],
                       "documents": [{"number": null, "action": "create"}]});
        assert_eq!(hash(&a), hash(&b));
        let c = json!({"items": [{"id": null, "name": "y"}], "documents": [{"action": "create"}]});
        assert_ne!(hash(&a), hash(&c));
    }
}
