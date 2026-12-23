//! The params of an operation as stored in `pri_core_audit_operations.params`:
//! * params the method declares secret (`Command::SECRET_PARAMS`, by path: `password`,
//!   `firstUser.password`) → `"***"`. This is the one list of a method's secrets: the server
//!   protects the same ones in its answers and its compression;
//! * strings over 4 KiB (base64 files, CSV, XML, statements) → `{omitted, bytes, sha256}`;
//! * the document of `doc.save` → `{id, type, number, date, version}` (the content is in
//!   `pri_core_document_versions`); the item of `catalog.save` → `{id, type, code, name, version}`
//!   (the content is in `pri_core_catalog_versions`, so an individual's personal data never reaches
//!   the params);
//! * params of a method that uploads files ([`FileParams`], declared by its use case with
//!   `Command::AUDIT_FILES`) → only the listed keys, plus the names, sizes and hashes of the files,
//!   never their contents;
//! * at most 32 KiB in total, otherwise `{truncated: true}` with the first keys.

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// Strings longer than this are replaced by their size and hash.
pub const MAX_STRING: usize = 4 * 1024;
/// The maximum size of the stored params.
pub const MAX_TOTAL: usize = 32 * 1024;

fn redact_value(v: &Value) -> Value {
    match v {
        Value::String(s) if s.len() > MAX_STRING => json!({
            "omitted": true,
            "bytes": s.len(),
            "sha256": hex::encode(Sha256::digest(s.as_bytes())),
        }),
        Value::Array(items) => Value::Array(items.iter().map(redact_value).collect()),
        Value::Object(map) => Value::Object(redact_map(map)),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => v.clone(),
    }
}

fn redact_map(map: &Map<String, Value>) -> Map<String, Value> {
    map.iter()
        .map(|(k, v)| (k.clone(), redact_value(v)))
        .collect()
}

/// Replaces the value at the dotted `path` (`firstUser.password`) by `"***"`, unless it is
/// absent or `null`.
fn mask(params: &mut Value, path: &str) {
    let mut at = params;
    let mut keys = path.split('.').peekable();
    while let Some(key) = keys.next() {
        let Some(next) = at.get_mut(key) else { return };
        if keys.peek().is_none() {
            if !next.is_null() {
                *next = json!("***");
            }
            return;
        }
        at = next;
    }
}

fn pick(v: &Value, keys: &[&str]) -> Value {
    let mut out = Map::new();
    for k in keys {
        if let Some(x) = v.get(*k) {
            out.insert((*k).to_string(), x.clone());
        }
    }
    Value::Object(out)
}

/// `{name, size, sha256}` of a file given as `{name, content: <base64>}`.
fn file_summary(file: &Value) -> Value {
    use base64::Engine as _;
    // saturate: a file without a name keeps null
    let name = file.get("name").cloned().unwrap_or(Value::Null);
    match file.get("content") {
        Some(Value::String(text)) => {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(text.trim())
                .unwrap_or_else(|_| text.as_bytes().to_vec());
            json!({"name": name, "size": bytes.len(), "sha256": hex::encode(Sha256::digest(&bytes))})
        }
        _ => json!({"name": name}),
    }
}

/// Params of a method that uploads files (`Command::AUDIT_FILES`). The journal keeps only the keys
/// in `keep` and, for each file of the list `files`, the summary `{name, size, sha256}`. A file is
/// given as `{name, content: <base64>}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileParams {
    pub method: String,
    pub keep: Vec<String>,
    pub files: String,
}

impl FileParams {
    /// The rule of `method`: keep `keep`, summarize the files of the list `files`.
    pub fn new(method: &str, keep: &[&str], files: &str) -> Self {
        FileParams {
            method: method.to_string(),
            keep: keep.iter().map(|k| (*k).to_string()).collect(),
            files: files.to_string(),
        }
    }
}

/// Returns the params of `method` as the journal stores them. `secrets` are the paths of the params
/// the method declares secret (`Command::SECRET_PARAMS`), `file_params` the methods that upload
/// files ([`FileParams`]).
pub fn redact(
    method: &str,
    params: &Value,
    secrets: &[String],
    file_params: &[FileParams],
) -> Value {
    let original = params;
    let mut params = match params {
        Value::Object(map) => Value::Object(redact_map(map)),
        Value::Null => json!({}),
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            redact_value(params)
        }
    };
    for path in secrets {
        mask(&mut params, path);
    }
    match method {
        "doc.save" | "doc.post" if params.get("doc").is_some_and(Value::is_object) => {
            params["doc"] = pick(&params["doc"], &["id", "type", "number", "date", "version"]);
        }
        "catalog.save" => {
            let catalog_type = params.get("type").cloned();
            let item = params.get("item").filter(|i| i.is_object()).cloned();
            let src = item.unwrap_or_else(|| params.clone());
            let version = params.get("version").cloned();
            params = pick(&src, &["id", "type", "code", "name", "version"]);
            if let Some(t) = catalog_type {
                params["type"] = t;
            }
            if let Some(v) = version {
                params["version"] = v;
            }
        }
        // The files a module uploads (the migration from BAS): only their names, sizes and
        // hashes, never the contents
        _ => {
            if let Some(rule) = file_params.iter().find(|r| r.method == method) {
                let keep: Vec<&str> = rule.keep.iter().map(String::as_str).collect();
                let mut out = pick(&params, &keep);
                out[rule.files.as_str()] = Value::Array(
                    original
                        .get(rule.files.as_str())
                        .and_then(Value::as_array)
                        .map(|files| files.iter().map(file_summary).collect())
                        // saturate: a value without files has none to summarize
                        .unwrap_or_default(),
                );
                params = out;
            }
        }
    }
    let text = params.to_string();
    if text.len() <= MAX_TOTAL {
        return params;
    }
    let mut out = Map::new();
    out.insert("truncated".into(), json!(true));
    let mut size = 32;
    if let Value::Object(map) = &params {
        for (k, v) in map {
            let piece = v.to_string().len() + k.len() + 4;
            if size + piece > MAX_TOTAL {
                break;
            }
            size += piece;
            out.insert(k.clone(), v.clone());
        }
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> Vec<FileParams> {
        Vec::new()
    }

    #[test]
    fn uploaded_files_keep_only_name_size_and_hash() {
        let rules = vec![FileParams {
            method: "import.run".into(),
            keep: vec!["org".into(), "date".into(), "options".into()],
            files: "files".into(),
        }];
        // "Назва;Код\n" in base64 — a short file: under MAX_STRING it would stay in the params
        let p = redact(
            "import.run",
            &json!({"org": "o", "date": "2025-12-31", "options": {"update": "FILL_EMPTY"},
                    "files": [{"name": "a.csv", "content": "0J3QsNC30LLQsDvQmtC+0LQK"}],
                    "accounts": [{"from": "36", "to": "361"}]}),
            &[],
            &rules,
        );
        assert!(p.get("accounts").is_none(), "only the listed keys");
        assert_eq!(p["files"][0]["name"], "a.csv");
        assert_eq!(p["files"][0]["size"], 18);
        assert_eq!(p["files"][0]["sha256"].as_str().unwrap().len(), 64);
        assert!(p["files"][0].get("content").is_none());
        assert!(!p.to_string().contains("0J3QsNC30LLQsDvQmtC+0LQK"));
        assert_eq!(p["date"], "2025-12-31");
        assert_eq!(p["options"]["update"], "FILL_EMPTY");
    }

    #[test]
    fn redaction_rules() {
        let secrets = ["password".to_string(), "currentPassword".to_string()];
        let p = redact(
            "user.setPassword",
            &json!({"id": "x", "password": "секрет", "currentPassword": "старий", "token": null}),
            &secrets,
            &none(),
        );
        assert_eq!(p["password"], "***");
        assert_eq!(p["currentPassword"], "***");
        assert_eq!(p["token"], Value::Null);
        assert_eq!(p["id"], "x");
        // A nested path, as the method declares it; a long secret is masked, not hashed.
        let p = redact(
            "infobase.create",
            &json!({"name": "Б", "firstUser": {"name": "Анна", "password": "x".repeat(MAX_STRING + 1)}}),
            &["firstUser.password".to_string()],
            &none(),
        );
        assert_eq!(p["firstUser"]["password"], "***");
        assert_eq!(p["firstUser"]["name"], "Анна");

        let big = "A".repeat(MAX_STRING + 1);
        let p = redact(
            "cash.bankStatement.import",
            &json!({"content": big, "rows": [{"x": "A".repeat(5000)}]}),
            &[],
            &none(),
        );
        assert_eq!(p["content"]["omitted"], true);
        assert_eq!(p["content"]["bytes"], MAX_STRING + 1);
        assert_eq!(p["content"]["sha256"].as_str().unwrap().len(), 64);
        assert_eq!(p["rows"][0]["x"]["omitted"], true);

        let p = redact(
            "doc.save",
            &json!({"doc": {"id": "d", "type": "trade.sales_invoice", "number": "РН-1", "date": "2026-01-20",
                            "version": 2, "header": {"counterparty": "c"}}, "post": true}),
            &[],
            &none(),
        );
        assert_eq!(
            p["doc"],
            json!({"id": "d", "type": "trade.sales_invoice", "number": "РН-1", "date": "2026-01-20", "version": 2})
        );
        assert_eq!(p["post"], true);

        let p = redact(
            "catalog.save",
            &json!({"type": "person", "item": {"id": "p", "name": "Іван", "data": {"passport": "АА123456"}}}),
            &[],
            &none(),
        );
        assert_eq!(p, json!({"id": "p", "name": "Іван", "type": "person"}));

        let many: Map<String, Value> = (0..20)
            .map(|i| (format!("k{i:02}"), json!("x".repeat(3000))))
            .collect();
        let p = redact("x.y", &Value::Object(many), &[], &none());
        assert_eq!(p["truncated"], true);
        assert!(p.to_string().len() <= MAX_TOTAL);
        assert!(p.get("k00").is_some());
        assert!(p.get("k19").is_none());
    }
}
