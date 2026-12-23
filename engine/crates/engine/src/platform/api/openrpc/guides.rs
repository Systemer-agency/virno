//! Recipes of `api.guide`: an accountant's task as an ordered sequence of calls with payload
//! templates, which a test runs against a demo database (the accounting scenarios that prove a
//! recipe are not in the code: the knowledge base maps its topic to them). A recipe is data of the
//! module whose result it produces: the module lists the YAML text in its manifest
//! (`Manifest::guide`), and the composition root parses it into the [`super::ApiCatalog`] (the
//! recipes of the server level: [`super::ApiCatalog::guide`]).
//!
//! Templates in `params`: `"$today"` is the working date, `"$month"` its month, `"$year"` its year,
//! `"$prevMonth"` / `"$prevYear"` the previous month and year, `"$monthEnd"` / `"$prevMonthEnd"`
//! the last day of this and of the previous month ([`Vars::for_date`]), `"$<name>"` a value saved
//! by an earlier step (`save: {name: "/items/0/id"}`, a JSON Pointer into its result),
//! `"${year}-01-01"` a variable inside a text, and `{"$merge": "$draft", …}` the saved object with
//! the other keys merged into it (objects merge recursively). `expect` maps JSON Pointers into the
//! result to the expected values.
//!
//! `demo` names the demo template the test seeds for the recipe (`demo_trade`); `empty` means a new
//! database without an organization, for recipes that start accounting from scratch.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A recipe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Guide {
    /// `snake_case`, unique in the build.
    pub topic: String,
    /// What an accountant asks for: «Провести реалізацію товарів».
    pub label: String,
    /// The module whose result the recipe produces; it is also the module that registers the recipe
    /// (`Manifest::guide`).
    pub module: String,
    /// The position in `api.guide` (ascending): the accountant's daily tasks come first, and
    /// `api.overview` names the first ones.
    pub order: u32,
    /// One sentence: what the steps do.
    pub summary: String,
    /// Words an accountant asks with that the label and summary lack («винні», «відпускні»,
    /// «скільки заплатив»): `api.search` looks in them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// The demo template the test runs the recipe on (`demo.template.list`); `empty` means a new
    /// database without an organization.
    pub demo: String,
    /// The norms the result follows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub norms: Vec<String>,
    /// Notes for the agent (what to ask the user, what not to do).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    pub steps: Vec<GuideStep>,
}

/// One call of a recipe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GuideStep {
    pub title: String,
    /// The method.
    pub call: String,
    /// The params with templates.
    #[serde(default = "empty_object")]
    pub params: Value,
    /// Values to keep for later steps: name → JSON Pointer into the result (`/` means all of it).
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub save: Map<String, Value>,
    /// Expected values: JSON Pointer into the result → value.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub expect: Map<String, Value>,
    /// What the step is for, if the title is not enough.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn empty_object() -> Value {
    Value::Object(Map::new())
}

/// The variables of a running recipe.
#[derive(Debug, Clone, Default)]
pub struct Vars(pub Map<String, Value>);

/// What the templates of a recipe may use besides the saved values (`api.guide`, `templates`).
pub const TEMPLATES: &str = "У params: \"$today\" — робоча дата (today з system.info.get), \"$month\" — її місяць «РРРР-ММ», \"$year\" — її рік, \"$prevMonth\" і \"$prevYear\" — попередні місяць і рік, \"$monthEnd\" і \"$prevMonthEnd\" — останній день місяця робочої дати й попереднього місяця; \"$<ім'я>\" — значення, збережене кроком (save: {ім'я: JSON Pointer у результаті, \"/\" — увесь результат}); \"${year}-12-31\" — змінна всередині тексту; {\"$merge\": \"$draft\", …} — збережений об'єкт із доданими полями (об'єкти зливаються). expect — очікувані значення за JSON Pointer у результаті";

impl Vars {
    /// The built-in variables of a working date: `$today`, `$month`, `$year`, `$prevMonth`,
    /// `$prevYear`, `$monthEnd`, `$prevMonthEnd`.
    pub fn for_date(today: chrono::NaiveDate) -> Self {
        use chrono::Datelike;
        let mut m = Map::new();
        m.insert(
            "today".into(),
            Value::String(today.format("%Y-%m-%d").to_string()),
        );
        m.insert(
            "month".into(),
            Value::String(today.format("%Y-%m").to_string()),
        );
        m.insert("year".into(), Value::from(today.year()));
        let (y, mo) = if today.month() == 1 {
            (today.year() - 1, 12)
        } else {
            (today.year(), today.month() - 1)
        };
        m.insert("prevMonth".into(), Value::String(format!("{y:04}-{mo:02}")));
        m.insert("prevYear".into(), Value::from(today.year() - 1));
        // The last days: the day before the first day of the next month
        // saturate: the first day of a month always exists.
        let first = today.with_day(1).unwrap_or(today);
        let last = |first_of_month: chrono::NaiveDate| {
            let next = if first_of_month.month() == 12 {
                chrono::NaiveDate::from_ymd_opt(first_of_month.year() + 1, 1, 1)
            } else {
                chrono::NaiveDate::from_ymd_opt(
                    first_of_month.year(),
                    first_of_month.month() + 1,
                    1,
                )
            };
            next.and_then(|n| n.pred_opt())
                // saturate: the last day of a month always exists (the day before the first of the next)
                .unwrap_or(first_of_month)
                .format("%Y-%m-%d")
                .to_string()
        };
        m.insert("monthEnd".into(), Value::String(last(first)));
        m.insert(
            "prevMonthEnd".into(),
            Value::String(
                first
                    .pred_opt()
                    // saturate: a day before the first of a month exists in the range of dates of a guide
                    .unwrap_or(first)
                    .format("%Y-%m-%d")
                    .to_string(),
            ),
        );
        Vars(m)
    }

    /// `${name}` inside a text replaced by the variable (a text as it is, another value as
    /// JSON).
    fn interpolate(&self, s: &str) -> Result<String, String> {
        let mut out = String::new();
        let mut rest = s;
        while let Some((before, after)) = rest.split_once("${") {
            out.push_str(before);
            let (name, tail) = after
                .split_once('}')
                .ok_or_else(|| format!("незакрите ${{ у «{s}»"))?;
            match self.0.get(name) {
                Some(Value::String(v)) => out.push_str(v),
                Some(v) => out.push_str(&v.to_string()),
                None => return Err(format!("невідома змінна рецепта «${{{name}}}»")),
            }
            rest = tail;
        }
        out.push_str(rest);
        Ok(out)
    }

    /// The params of a step with its templates replaced. An unknown `$name` is an error.
    pub fn resolve(&self, v: &Value) -> Result<Value, String> {
        match v {
            Value::String(s) if s.contains("${") => self.interpolate(s).map(Value::String),
            Value::String(s) => match s.strip_prefix('$').filter(|name| !name.is_empty()) {
                Some(name) => self
                    .0
                    .get(name)
                    .cloned()
                    .ok_or_else(|| format!("невідома змінна рецепта «{s}»")),
                None => Ok(v.clone()),
            },
            Value::Array(items) => items.iter().map(|i| self.resolve(i)).collect(),
            Value::Object(m) => {
                let mut out = match m.get("$merge") {
                    Some(base) => match self.resolve(base)? {
                        Value::Object(b) => b,
                        other @ (Value::Null
                        | Value::Bool(_)
                        | Value::Number(_)
                        | Value::String(_)
                        | Value::Array(_)) => {
                            return Err(format!("$merge не об'єкт: {other}"));
                        }
                    },
                    None => Map::new(),
                };
                for (k, val) in m {
                    if k == "$merge" {
                        continue;
                    }
                    let val = self.resolve(val)?;
                    match (out.get_mut(k), val) {
                        (Some(Value::Object(old)), Value::Object(new)) => {
                            for (nk, nv) in new {
                                old.insert(nk, nv);
                            }
                        }
                        (_, val) => {
                            out.insert(k.clone(), val);
                        }
                    }
                }
                Ok(Value::Object(out))
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => Ok(v.clone()),
        }
    }

    /// Keeps the values a step saves from its result.
    pub fn save(&mut self, step: &GuideStep, result: &Value) -> Result<(), String> {
        for (name, pointer) in &step.save {
            // saturate: a pointer of a guide step that is not a string saves the whole result
            let p = pointer.as_str().unwrap_or("/");
            let p = if p == "/" { "" } else { p };
            let v = result
                .pointer(p)
                .cloned()
                .ok_or_else(|| format!("крок «{}»: у результаті немає {p}", step.title))?;
            self.0.insert(name.clone(), v);
        }
        Ok(())
    }
}

/// The unmet expectations of a step (`pointer: expected, got`).
pub fn unmet(step: &GuideStep, result: &Value) -> Vec<String> {
    step.expect
        .iter()
        .filter_map(|(pointer, expected)| {
            let got = result.pointer(pointer);
            (got != Some(expected)).then(|| format!("{pointer}: очікувано {expected}, є {got:?}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn templates_resolve_and_merge() {
        let mut vars = Vars::default();
        vars.0.insert("org".into(), json!("o-1"));
        vars.0
            .insert("draft".into(), json!({"type": "t", "header": {"a": 1}}));
        let p = vars
            .resolve(&json!({"doc": {"$merge": "$draft", "header": {"b": "$org"}}, "post": true}))
            .unwrap();
        assert_eq!(
            p,
            json!({"doc": {"type": "t", "header": {"a": 1, "b": "o-1"}}, "post": true})
        );
        assert!(vars.resolve(&json!("$nope")).is_err());
        let step: GuideStep = serde_json::from_value(json!({
            "title": "x", "call": "doc.save", "save": {"id": "/id"}, "expect": {"/status": "POSTED"}
        }))
        .unwrap();
        vars.save(&step, &json!({"id": "d-1", "status": "DRAFT"}))
            .unwrap();
        assert_eq!(vars.0["id"], json!("d-1"));
        assert_eq!(unmet(&step, &json!({"status": "DRAFT"})).len(), 1);
        let jan = Vars::for_date(chrono::NaiveDate::from_ymd_opt(2027, 1, 15).unwrap());
        assert_eq!(
            jan.resolve(&json!({"p": "$prevMonth", "y": "$prevYear", "to": "${prevYear}-12-31", "m": "${month}"}))
                .unwrap(),
            json!({"p": "2026-12", "y": 2026, "to": "2026-12-31", "m": "2027-01"})
        );
        assert!(jan.resolve(&json!("${nope}")).is_err());
        assert!(jan.resolve(&json!("${year")).is_err());
        // The last days of the month and of the month before, across the year and in February.
        assert_eq!(
            jan.resolve(&json!(["$monthEnd", "$prevMonthEnd"])).unwrap(),
            json!(["2027-01-31", "2026-12-31"])
        );
        let march = Vars::for_date(chrono::NaiveDate::from_ymd_opt(2028, 3, 1).unwrap());
        assert_eq!(
            march
                .resolve(&json!(["$monthEnd", "$prevMonthEnd"]))
                .unwrap(),
            json!(["2028-03-31", "2028-02-29"])
        );
        let dec = Vars::for_date(chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap());
        assert_eq!(
            dec.resolve(&json!(["$monthEnd", "$prevMonthEnd"])).unwrap(),
            json!(["2026-12-31", "2026-11-30"])
        );
    }
}
