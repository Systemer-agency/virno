//! `notices.list {module?, kind?}` — the catalogue of every module's notices: the code, the name,
//! what it does to the action (`INFO`, `WARNING`, `ERROR`, `CONFIRM` and how to confirm), when it
//! fires, the norm, the action that fixes it, the module and the codes of the accounting scenarios
//! where it fires and where it is silent.
//!
//! **The basis of a norm belongs to the explanations**: a build without the port
//! `explain::Explanations` answers without saying whether a legal norm was checked
//! (`norm.verified`, the «норму ще звіряємо» mark in `citation`). A reading the program takes where
//! the law leaves a question open is just `{kind: READING}`, because the code does not know what it
//! rests on. With the port, a reading gets the fields of its basis and its citation
//! (`Explanations::reading_basis`).

use serde_json::Value;

use crate::error::Result;
use crate::platform::notice::{NoticeInfo, NoticeKindCode};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct NoticesListInput {
        module: "string",
        kind: {"one_of": NoticeKindCode},
    }
}

pub struct NoticesList;

impl Query for NoticesList {
    const NAME: &'static str = "notices.list";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    // One line in the engine summary (`api_docs.rs` `discovery_fits_the_budgets`); the rest is in
    // DETAILS.
    const DESCRIPTION: &'static str = "Каталог попереджень";
    const DETAILS: &'static str = "Каталог попереджень: код, назва, що попередження робить з дією (інформує, попереджає, забороняє, потребує підтвердження — і як підтвердити), коли спрацьовує, норма, дія, що його усуває, модуль-власник і YAML-випадки, де воно спрацьовує і де ні.";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("module", "Модуль"), ("kind", "Вид попередження")];
    type Speed = crate::usecase::Fast;
    type Input = NoticesListInput;
    type Output = Vec<Value>;

    /// The schema of [`NoticeInfo`] with the basis fields optional, because a build without the
    /// explanations leaves them out (see the module docs).
    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Vec<NoticeInfo>>().map(|mut s| {
            optional_basis(&mut s);
            s
        })
    }

    fn execute(
        &self,
        input: NoticesListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<Value>> {
        let presentation = ctx.port::<dyn crate::platform::explain::Explanations>();
        ctx.app()
            .notices()
            .iter()
            .filter(|n| input.module.as_ref().is_none_or(|x| n.owner == *x))
            .filter(|n| {
                input
                    .kind
                    .is_none_or(|k| n.spec.kind.kind_code() == k.get())
            })
            .map(|n| {
                let mut v = serde_json::to_value(n)
                    .map_err(|e| crate::error::Error::internal(e.to_string()))?;
                match presentation {
                    Some(p) => with_reading_basis(p, n, &mut v),
                    None => without_basis(n, &mut v),
                }
                Ok(v)
            })
            .collect()
    }
}

/// The fields that are a norm's basis rather than the norm itself (see the module docs): whether a
/// legal norm was checked ([`crate::platform::explain::CHECKED`]) and what a reading rests on, as
/// the explanations module names it.
const BASIS_FIELDS: &[&str] = &["question", "variant", crate::platform::explain::CHECKED];

/// `n` as a build without the explanations returns it: the norm without [`BASIS_FIELDS`] and the
/// citation without the not-yet-checked mark.
fn without_basis(n: &NoticeInfo, v: &mut Value) {
    if let Some(norm) = v.get_mut("norm").and_then(Value::as_object_mut) {
        for f in BASIS_FIELDS {
            norm.remove(*f);
        }
    }
    let citation = match n.spec.norm {
        crate::platform::notice::NoticeNorm::Law { act, article, .. } => {
            format!("{act} {article}")
        }
        crate::platform::notice::NoticeNorm::Reading
        | crate::platform::notice::NoticeNorm::Program { .. } => String::new(),
    };
    v["citation"] = Value::String(citation);
}

/// `n` as the explanations return it: a reading gets its basis fields and citation from the port.
fn with_reading_basis(
    p: &dyn crate::platform::explain::Explanations,
    n: &NoticeInfo,
    v: &mut Value,
) {
    if n.spec.norm != crate::platform::notice::NoticeNorm::Reading {
        return;
    }
    let Some((fields, citation)) = p.reading_basis(n.code) else {
        return;
    };
    if let Some(norm) = v.get_mut("norm").and_then(Value::as_object_mut) {
        norm.extend(fields);
    }
    v["citation"] = Value::String(citation);
}

/// Removes [`BASIS_FIELDS`] from every `required` list of `schema`.
fn optional_basis(schema: &mut Value) {
    match schema {
        Value::Object(m) => {
            if let Some(Value::Array(req)) = m.get_mut("required") {
                req.retain(|r| r.as_str().is_none_or(|r| !BASIS_FIELDS.contains(&r)));
            }
            m.values_mut().for_each(optional_basis);
        }
        Value::Array(a) => a.iter_mut().for_each(optional_basis),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}
