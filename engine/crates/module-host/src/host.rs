//! The host for the handlers of an over-ledger module ([`module_sdk::host`]), built on the context
//! of a core call. A call that reads the books or core data becomes a nested call of the
//! corresponding public method with the same input (`serde_json::to_value` of the call params) and
//! the rights of the user of the outer call ([`engine::platform::extension_module`]). A call to a
//! register is served from the register's declaration, and only for the module's own registers.

use std::sync::Arc;

use chrono::NaiveDate;
use engine::error::Error;
use engine::platform::extension_module::{HostRead, HostWrite};
use module_sdk::SdkError;
use module_sdk::decl::{FieldKind, RegisterDecl};
use module_sdk::error::{FieldError, SdkErrorKind};
use module_sdk::host::{CommandCall, Host, ReadCall, ReadHost, RegisterRead, RegisterWrite};
use serde_json::{Map, Value, json};

use crate::errors::Origins;

/// What the host knows about the module: its code, registers and catalogs.
pub struct Owned {
    pub module: String,
    pub registers: Vec<RegisterDecl>,
    pub catalogs: Vec<String>,
}

/// The date of every record in a register without periods (`periodic: false`): one record per set
/// of dimensions.
fn timeless() -> NaiveDate {
    NaiveDate::from_ymd_opt(1, 1, 1).unwrap_or_default()
}

/// The context of the call being served.
enum Ctx<'x, 'c, 'a> {
    /// A report: readings only.
    Read(&'x HostRead<'c, 'a>),
    /// A method; a reading method gets it only as a [`ReadHost`].
    Write(&'x mut HostWrite<'c, 'a>),
}

/// The host for one handler call.
pub struct Bridge<'x, 'c, 'a> {
    ctx: Ctx<'x, 'c, 'a>,
    owned: Arc<Owned>,
    pub origins: Origins,
    /// A write to the books that a host call discovered after the fact. The method then fails
    /// regardless of what its handler returns, so its transaction is rolled back.
    pub breach: Option<SdkError>,
}

impl<'x, 'c, 'a> Bridge<'x, 'c, 'a> {
    /// The host for a report.
    pub fn of_report(ctx: &'x HostRead<'c, 'a>, owned: Arc<Owned>) -> Self {
        Bridge {
            ctx: Ctx::Read(ctx),
            owned,
            origins: Origins::default(),
            breach: None,
        }
    }

    /// The host for a method.
    pub fn of_method(ctx: &'x mut HostWrite<'c, 'a>, owned: Arc<Owned>) -> Self {
        Bridge {
            ctx: Ctx::Write(ctx),
            owned,
            origins: Origins::default(),
            breach: None,
        }
    }

    fn reader(&self) -> &engine::ReadCtx<'a> {
        match &self.ctx {
            Ctx::Read(h) => h.ctx(),
            Ctx::Write(h) => h.reader(),
        }
    }

    fn core(&mut self, r: engine::error::Result<Value>) -> Result<Value, SdkError> {
        r.map_err(|e| self.origins.refused(e))
    }

    /// The declaration of a register of this module; any other register is rejected.
    fn register(&self, code: &str) -> Result<RegisterDecl, SdkError> {
        self.owned
            .registers
            .iter()
            .find(|r| r.code.as_str() == code)
            .cloned()
            .ok_or_else(|| {
                SdkError::new(
                    SdkErrorKind::Forbidden,
                    format!(
                        "регістр «{code}» не належить модулю «{}»: модуль читає й записує лише власні регістри",
                        self.owned.module
                    ),
                )
            })
    }

    fn register_read(&mut self, q: RegisterRead) -> Result<Value, SdkError> {
        let decl = self.register(q.register.as_str())?;
        let records = self
            .reader()
            .info_history(q.register.as_str(), None, &[])
            .map_err(|e| self.origins.refused(e))?;
        let mut unknown: Vec<FieldError> = Vec::new();
        for key in q.dimensions.keys() {
            if !decl.dimensions.iter().any(|d| d.code.as_str() == key) {
                unknown.push(FieldError {
                    path: format!("dimensions.{key}"),
                    message: format!("регістр «{}» не має виміру «{key}»", decl.code),
                });
            }
        }
        if !unknown.is_empty() {
            return Err(SdkError::invalid(unknown));
        }
        let mut out: Vec<(Vec<Option<String>>, NaiveDate, Value)> = Vec::new();
        for r in records {
            let matches = decl.dimensions.iter().enumerate().all(|(i, d)| {
                match q.dimensions.get(d.code.as_str()) {
                    Some(v) => r.dims.get(i).and_then(|x| x.clone()) == stored(v),
                    None => true,
                }
            });
            if !matches {
                continue;
            }
            let dims: Vec<Option<String>> = r.dims.to_vec();
            match q.on {
                Some(on) if decl.periodic => {
                    if r.period > on {
                        continue;
                    }
                    // The value on a date is the last record with the same dimensions not later
                    // than that date.
                    out.retain(|(d, _, _)| *d != dims);
                    out.push((dims, r.period, r.value));
                }
                Some(_) | None => out.push((dims, r.period, r.value)),
            }
        }
        let rows: Vec<Value> = out
            .into_iter()
            .map(|(dims, period, value)| {
                let mut dimensions = Map::new();
                for (i, d) in decl.dimensions.iter().enumerate() {
                    let text = dims.get(i).cloned().flatten();
                    dimensions.insert(d.code.to_string(), shown(&d.kind, text));
                }
                let mut row = json!({"dimensions": dimensions, "resources": value});
                if decl.periodic {
                    row["date"] = json!(period);
                }
                row
            })
            .collect();
        Ok(Value::Array(rows))
    }

    fn register_write(&mut self, w: RegisterWrite) -> Result<Value, SdkError> {
        let decl = self.register(w.register.as_str())?;
        let mut errors: Vec<FieldError> = Vec::new();
        let period = match (decl.periodic, w.date) {
            (true, Some(d)) => d,
            (true, None) => {
                errors.push(FieldError {
                    path: "date".to_string(),
                    message: format!("регістр «{}» періодичний: потрібна дата запису", decl.label),
                });
                timeless()
            }
            (false, _) => timeless(),
        };
        let mut dims: Vec<String> = Vec::new();
        for d in &decl.dimensions {
            match w.dimensions.get(d.code.as_str()).and_then(stored) {
                Some(v) => dims.push(v),
                None => errors.push(FieldError {
                    path: format!("dimensions.{}", d.code),
                    message: format!("потрібне значення виміру «{}»", d.label),
                }),
            }
        }
        for key in w.dimensions.keys() {
            if !decl.dimensions.iter().any(|d| d.code.as_str() == key) {
                errors.push(FieldError {
                    path: format!("dimensions.{key}"),
                    message: format!("регістр «{}» не має виміру «{key}»", decl.label),
                });
            }
        }
        for key in w.resources.keys() {
            if !decl.resources.iter().any(|r| r.code.as_str() == key) {
                errors.push(FieldError {
                    path: format!("resources.{key}"),
                    message: format!("регістр «{}» не має ресурсу «{key}»", decl.label),
                });
            }
        }
        for r in decl.resources.iter().filter(|r| r.required) {
            if w.resources.get(r.code.as_str()).is_none_or(Value::is_null) {
                errors.push(FieldError {
                    path: format!("resources.{}", r.code),
                    message: format!("потрібне значення «{}»", r.label),
                });
            }
        }
        if !errors.is_empty() {
            return Err(SdkError::invalid(errors));
        }
        let Ctx::Write(h) = &mut self.ctx else {
            return Err(SdkError::internal("запис регістру поза методом-командою"));
        };
        let dims: Vec<&str> = dims.iter().map(String::as_str).collect();
        let written = h.ctx().set_info(
            w.register.as_str(),
            None,
            period,
            &dims,
            Value::Object(w.resources),
            None,
        );
        self.core(written.map(|()| json!({"written": true})))
    }

    fn draft(&mut self, doc: Map<String, Value>) -> Result<Value, SdkError> {
        if !matches!(self.ctx, Ctx::Write(_)) {
            return Err(SdkError::internal(
                "чернетка документа поза методом-командою",
            ));
        }
        // `doc.save` on a posted document would repost it, so a module may save only a new document
        // or a stored draft, never a stored posted one. The call is rejected before anything runs,
        // so a module that swallows the error still writes nothing to the books
        let stored = doc
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| kernel::Id::parse(id).ok());
        if let Some(id) = stored {
            let existing = self.reader().document_opt(&id);
            let existing = existing.map_err(|e| self.origins.refused(e))?;
            if existing.as_ref().is_some_and(engine::Document::is_posted) {
                return Err(SdkError::new(
                    SdkErrorKind::Forbidden,
                    "документ проведено: модуль над обліком готує лише чернетку й не змінює проведеного документа",
                ));
            }
        }
        let Ctx::Write(h) = &mut self.ctx else {
            return Err(SdkError::internal(
                "чернетка документа поза методом-командою",
            ));
        };
        // The input of `doc.save` without `post`: saved, never posted.
        let answer = h.command("doc.save", json!({"doc": doc}));
        let answer = self.core(answer)?;
        // The answer of `doc.save` is the document: its `status` (`DRAFT`, `POSTED`); a posted one
        // here is a breach the call cannot take back, so the whole call fails ([`Bridge::breach`]).
        if answer.get("status").and_then(Value::as_str) == Some("POSTED")
            || answer.get("posted").and_then(Value::as_bool) == Some(true)
        {
            let e = SdkError::internal(
                "doc.save повернув проведений документ: модуль над обліком лише готує чернетку",
            );
            self.breach = Some(e.clone());
            return Err(e);
        }
        Ok(answer)
    }
}

/// A dimension value as the register stores it (text); `None` if there is no value.
fn stored(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) if s.is_empty() => None,
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        Value::Array(_) | Value::Object(_) => Some(v.to_string()),
    }
}

/// A dimension value as the module reads it back.
fn shown(kind: &FieldKind, text: Option<String>) -> Value {
    let Some(text) = text else {
        return Value::Null;
    };
    match kind {
        FieldKind::Int => text.parse::<i64>().map_or(Value::String(text), Value::from),
        FieldKind::Bool => Value::Bool(text == "true"),
        FieldKind::String
        | FieldKind::Text
        | FieldKind::Date
        | FieldKind::Amount
        | FieldKind::Qty
        | FieldKind::Ref { .. }
        | FieldKind::Enum { .. } => Value::String(text),
    }
}

/// The params of a call of the core: those of the tagged call (`{"call": …, "params": …}`).
fn params_of<T: serde::Serialize>(call: &T) -> Result<Value, SdkError> {
    let mut v = serde_json::to_value(call)?;
    Ok(v.get_mut("params").map(Value::take).unwrap_or(Value::Null))
}

impl ReadHost for Bridge<'_, '_, '_> {
    fn read(&mut self, call: ReadCall) -> Result<Value, SdkError> {
        let Some(method) = call.method() else {
            return match call {
                ReadCall::RegisterRead(q) => self.register_read(q),
                ReadCall::LedgerQuery(_)
                | ReadCall::CatalogList(_)
                | ReadCall::CatalogGet(_)
                | ReadCall::DocumentGet(_)
                | ReadCall::Rate(_) => Err(SdkError::internal("виклик без методу ядра")),
            };
        };
        let params = params_of(&call)?;
        let answer: Result<Value, Error> = match &mut self.ctx {
            Ctx::Read(h) => h.call(method, params),
            Ctx::Write(h) => h.call(method, params),
        };
        self.core(answer)
    }

    fn today(&self) -> NaiveDate {
        self.reader().today()
    }
}

impl Host for Bridge<'_, '_, '_> {
    fn command(&mut self, call: CommandCall) -> Result<Value, SdkError> {
        match call {
            CommandCall::RegisterWrite(w) => self.register_write(w),
            CommandCall::DraftDocument(d) => self.draft(d.doc),
            CommandCall::SaveItem(item) => {
                if !self
                    .owned
                    .catalogs
                    .iter()
                    .any(|c| c == item.catalog.as_str())
                {
                    return Err(SdkError::new(
                        SdkErrorKind::Forbidden,
                        format!(
                            "довідник «{}» не належить модулю «{}»: модуль записує лише власні довідники",
                            item.catalog, self.owned.module
                        ),
                    ));
                }
                let params = json!({"type": item.catalog, "item": item.item});
                let Ctx::Write(h) = &mut self.ctx else {
                    return Err(SdkError::internal("запис довідника поза методом-командою"));
                };
                let answer = h.command("catalog.save", params);
                self.core(answer)
            }
        }
    }
}
