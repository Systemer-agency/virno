//! A method's examples in the OpenRPC document.
//!
//! The scenario runner writes one file per method (`engine/docs/api/examples/<method>.json`):
//!
//! ```jsonc
//! {"method": "doc.post",
//!  "examples": [{"name": "…", "description": "Сценарій «…», крок 3 «…»",
//!                "params": [{"name": "id", "value": "$sale"}],
//!                "result": {"name": "result", "value": {}, "x-truncated": {"/tables/goods": 7}},
//!                "x-source": {"case": "trade/…", "step": 3, "implicit": false}}],
//!  "errorExamples": [{"name": "…", "description": "…", "params": [], "error": {"code": 1002, "message": "…", "data": {}},
//!                     "x-source": {}}]}
//! ```
//!
//! In the document the successful examples become Example Pairing Objects (`examples`). The
//! specification allows no extensions on a pairing, so `x-source` stays in the file (the
//! `description` names the scenario and the step, without the step name that the file repeats at
//! its end, because that is `name`); Example Objects keep `x-truncated`. Errors, which a pairing
//! cannot express, go to the `x-errorExamples` extension of the Method Object. `$name` in a value
//! is the id of the object with that name in the case (`$org`: the organization, `$sale`: a
//! reference `as: sale`, `$tax:vat`: a catalog item by code).

use serde_json::{Map, Value, json};

/// How many of a file's examples the document embeds; the rest stay in the file (`x-examplesFile`),
/// so `rpc.discover` stays within its budget.
pub const EMBEDDED_SUCCESSES: usize = 3;
pub const EMBEDDED_ERRORS: usize = 3;

/// Where the files are, for `x-examplesFile`.
pub const DIR: &str = "engine/docs/api/examples";

/// What a Method Object gets from an examples file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MethodExamples {
    /// Example Pairing Objects.
    pub examples: Vec<Value>,
    /// `x-errorExamples`.
    pub errors: Vec<Value>,
    /// The file has more examples than the document embeds.
    pub more: bool,
}

/// The parts of the Method Object of `method` from its file, or what is wrong with the file.
pub fn of_file(method: &str, file: &Value) -> Result<MethodExamples, String> {
    if file["method"] != method {
        return Err(format!("the file names the method {}", file["method"]));
    }
    let successes = file["examples"].as_array().ok_or("no `examples` array")?;
    if successes.is_empty() {
        return Err("no successful example".into());
    }
    let all_errors = file["errorExamples"]
        .as_array()
        // saturate: a file of examples without error examples has none
        .map_or(&[][..], Vec::as_slice);
    // A rejection for a missing permission (1007 `NO_PERMISSION`) has the same shape across the
    // whole API: the document describes it once (`x-errors`), and the permission a method needs is
    // its `x-access`. Such examples stay only in the file (`x-examplesFile`): the test cases of the
    // roles add them to almost every method, and they would take ≈ 70 КБ of `rpc.discover`.
    let errors: Vec<&Value> = all_errors.iter().filter(|e| !refused_right(e)).collect();
    let mut out = MethodExamples {
        more: successes.len() > EMBEDDED_SUCCESSES
            || errors.len() > EMBEDDED_ERRORS
            || errors.len() < all_errors.len(),
        ..MethodExamples::default()
    };
    for e in successes.iter().take(EMBEDDED_SUCCESSES) {
        let result = e.get("result").ok_or("an example without `result`")?;
        let mut pairing = head(e)?;
        pairing.insert("params".into(), params(e)?);
        pairing.insert("result".into(), result.clone());
        out.examples.push(Value::Object(pairing));
    }
    for e in errors.into_iter().take(EMBEDDED_ERRORS) {
        let error = e.get("error").ok_or("an error example without `error`")?;
        let mut x = head(e)?;
        x.insert("params".into(), params(e)?);
        x.insert("error".into(), error.clone());
        out.errors.push(Value::Object(x));
    }
    Ok(out)
}

/// Whether an error example is a rejection for a missing user permission (1007, `data.reason`
/// `NO_PERMISSION`).
fn refused_right(e: &Value) -> bool {
    e["error"]["data"]["reason"] == "NO_PERMISSION"
}

/// `name` and `description` of an example.
fn head(e: &Value) -> Result<Map<String, Value>, String> {
    let name = e["name"].as_str().ok_or("an example without `name`")?;
    let mut m = Map::new();
    m.insert("name".into(), json!(name));
    if let Some(d) = e["description"].as_str() {
        // «Сценарій «…», крок 3 «<name>»»: the name is already in `name`
        let short = match d.strip_suffix(&format!(" «{name}»")) {
            Some(head) => head,
            None => d,
        };
        m.insert("description".into(), json!(short));
    }
    Ok(m)
}

/// The Example Objects of the params (by-name).
fn params(e: &Value) -> Result<Value, String> {
    let list = e["params"]
        .as_array()
        .ok_or("an example without `params`")?;
    for p in list {
        if !p["name"].is_string() || p.get("value").is_none() {
            return Err("a param without `name` or `value`".into());
        }
    }
    Ok(Value::Array(list.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_for_want_of_a_right_stays_in_the_file() {
        let f = json!({
            "method": "cash.daySettlements.get",
            "examples": [{"name": "Так", "params": [], "result": {"name": "result", "value": {}}}],
            "errorExamples": [
                {"name": "Без права", "params": [],
                 "error": {"code": 1007, "message": "Немає права …",
                           "data": {"reason": "NO_PERMISSION", "permission": "report:x:RUN"}}},
                {"name": "Неправильна дата", "params": [],
                 "error": {"code": 1001, "message": "Дата"}}
            ]
        });
        let m = of_file("cash.daySettlements.get", &f).unwrap();
        assert_eq!(m.errors.len(), 1);
        assert_eq!(m.errors[0]["error"]["code"], 1001);
        // The file has what the document leaves out.
        assert!(m.more);
    }

    fn file() -> Value {
        json!({
            "method": "doc.post",
            "examples": [
                {"name": "Провести", "description": "Сценарій «Продаж», крок 1 «Провести»",
                 "params": [{"name": "id", "value": "$sale"}],
                 "result": {"name": "result", "value": {"status": "POSTED"}},
                 "x-source": {"case": "trade/x", "step": 1}},
                {"name": "Ще", "params": [], "result": {"name": "result", "value": {}}}
            ],
            "errorExamples": [
                {"name": "Закритий період", "params": [{"name": "id", "value": "$old"}],
                 "error": {"code": 1002, "message": "Період закрито"}, "x-source": {}}
            ]
        })
    }

    #[test]
    fn a_file_becomes_pairings_and_error_examples() {
        let m = of_file("doc.post", &file()).unwrap();
        assert_eq!(m.examples.len(), EMBEDDED_SUCCESSES.min(2));
        // The description does not repeat the name.
        assert_eq!(
            m.examples[0],
            json!({"name": "Провести", "description": "Сценарій «Продаж», крок 1",
                   "params": [{"name": "id", "value": "$sale"}],
                   "result": {"name": "result", "value": {"status": "POSTED"}}})
        );
        assert_eq!(m.errors[0]["error"]["code"], 1002);
        assert!(m.errors[0].get("x-source").is_none());
        assert_eq!(m.more, 2 > EMBEDDED_SUCCESSES || 1 > EMBEDDED_ERRORS);
    }

    #[test]
    fn broken_files_are_findings() {
        assert!(of_file("doc.get", &file()).is_err());
        assert!(of_file("doc.post", &json!({"method": "doc.post", "examples": []})).is_err());
        assert!(
            of_file(
                "doc.post",
                &json!({"method": "doc.post", "examples": [{"name": "x", "params": [{"value": 1}], "result": {}}]})
            )
            .is_err()
        );
    }
}
