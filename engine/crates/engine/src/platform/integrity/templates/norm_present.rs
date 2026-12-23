//! Т11 `NormPresent`: what an operation needs is defined on its date: a norm of the legislation, a
//! rate (of a tax, of a currency, of a community) in force on the date the operation or the period
//! needs it. Declared as data: where the needs come from ([`Demands`]: the movements of a register
//! of a recorder, the owner's function of a recorder or of the balances of an organization) and
//! what «defined» means ([`Presence`]: a parameter enacted on the date, under the code of the need
//! or a fixed code; or the owner's check that names why it is absent, such as a rate that is not in
//! force on the date).
//!
//! Every need that is not met is a finding with the text of the declaration, the date of the need
//! (`at`, so the rule applies when its norm is in force then), the key and the figures the need
//! carries. The rule is a document rule when its needs come from a recorder, a state rule
//! otherwise.
//!
//! The declaration: `engine.vat_rate_valid_on_date` (the VAT rate of every event of `vat_events` is
//! a rate in force on its date, ПКУ п. 193.1).

use chrono::NaiveDate;
use kernel::Id;
use serde_json::{Value, json};

use super::super::meta::RuleMeta;
use super::super::{Area, CheckCtx, Finding, Invariant, InvariantKind, RecorderData};
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::ledger::registers::StoredMovement;

/// One need: what is needed (a parameter code, a rate code, a currency) on which date, with the key
/// and figures for the finding.
#[derive(Debug, Clone, PartialEq)]
pub struct Demand {
    pub what: String,
    pub at: NaiveDate,
    /// Words of the texts about the need (the event, the line).
    pub label: String,
    /// The key of the differential check.
    pub key: Value,
    pub details: Value,
    /// The document behind a need of a state rule.
    pub document: Option<Id>,
}

impl Demand {
    /// A need for `what` on `at`, with the key `{what, date}` and the same figures.
    pub fn new(what: impl Into<String>, at: NaiveDate) -> Self {
        let what = what.into();
        Demand {
            key: json!({"what": what, "date": at}),
            details: json!({"what": what, "date": at}),
            what,
            at,
            label: String::new(),
            document: None,
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn key(mut self, key: Value) -> Self {
        self.key = key;
        self
    }

    pub fn details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }

    pub fn document(mut self, id: Id) -> Self {
        self.document = Some(id);
        self
    }
}

/// Where the needs come from.
#[derive(Clone, Copy)]
pub enum Demands {
    /// The movements of a register that a recorder writes (only those of the source, if given):
    /// each gives at most one need.
    Movements {
        register: &'static str,
        source: Option<&'static str>,
        need: fn(&RecorderData, &StoredMovement) -> Option<Demand>,
    },
    /// The owner's needs of a recorder.
    Document(fn(&CheckCtx<'_>, &RecorderData) -> Result<Vec<Demand>>),
    /// The owner's needs of an organization in the area of a check (a state rule).
    State(fn(&CheckCtx<'_>, &Id, &Area) -> Result<Vec<Demand>>),
}

/// What «defined» means.
#[derive(Clone, Copy)]
pub enum Presence {
    /// [`Demand::what`] is the code of a norm of the legislation enacted on [`Demand::at`].
    Norm,
    /// This norm of the legislation is enacted on [`Demand::at`].
    NormCode(&'static str),
    /// The owner's check: `None` if defined, `Some(reason)` if not (the reason in Ukrainian).
    Custom(fn(&ReadCtx<'_>, &Demand) -> Result<Option<String>>),
}

impl Presence {
    /// `None` if the need is defined, `Some(reason)` if not.
    pub fn absence(&self, ctx: &ReadCtx<'_>, d: &Demand) -> Result<Option<String>> {
        let param = |code: &str| -> Result<Option<String>> {
            Ok(match ctx.norm_version(code, d.at)? {
                Some(_) => None,
                None => Some(format!(
                    "норму «{}» на {} не задано",
                    ctx.app()
                        .norm_def(code)
                        .map_or_else(|| code.to_string(), |p| p.label.to_string()),
                    kernel::format_date_ua(d.at)
                )),
            })
        };
        match self {
            Presence::Norm => param(&d.what),
            Presence::NormCode(code) => param(code),
            Presence::Custom(f) => f(ctx, d),
        }
    }
}

/// What the finding's message is about.
#[derive(Debug, Clone)]
pub struct Absent<'a> {
    pub demand: &'a Demand,
    /// Why it is not defined (the text of [`Presence::absence`]).
    pub why: String,
}

/// The declaration of a presence rule (a constant). See the module documentation.
#[derive(Clone, Copy)]
pub struct NormPresent {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub demands: Demands,
    pub presence: Presence,
    pub message: fn(&Absent<'_>) -> String,
    pub cause: &'static str,
    pub fix: &'static str,
    /// The field of the document the accountant corrects (`Outcome::Business`: 1001).
    pub field: Option<&'static str>,
    pub finish: Option<fn(Finding, &Absent<'_>) -> Finding>,
    /// The metadata; the template fills the kind and, for the movements of a register, the
    /// register.
    pub meta: fn(RuleMeta) -> RuleMeta,
}

fn no_meta(m: RuleMeta) -> RuleMeta {
    m
}

fn default_message(a: &Absent<'_>) -> String {
    let mut s = String::new();
    if !a.demand.label.is_empty() {
        s.push_str(&a.demand.label);
        s.push_str(": ");
    }
    s.push_str(&a.why);
    s
}

impl NormPresent {
    pub const fn new(
        code: &'static str,
        label: &'static str,
        norm: &'static str,
        demands: Demands,
        presence: Presence,
    ) -> Self {
        NormPresent {
            code,
            label,
            norm,
            demands,
            presence,
            message: default_message,
            cause: "",
            fix: "",
            field: None,
            finish: None,
            meta: no_meta,
        }
    }

    pub const fn message(self, message: fn(&Absent<'_>) -> String) -> Self {
        NormPresent { message, ..self }
    }

    pub const fn cause(self, cause: &'static str) -> Self {
        NormPresent { cause, ..self }
    }

    pub const fn fix(self, fix: &'static str) -> Self {
        NormPresent { fix, ..self }
    }

    pub const fn field(self, field: &'static str) -> Self {
        NormPresent {
            field: Some(field),
            ..self
        }
    }

    pub const fn finish(self, finish: fn(Finding, &Absent<'_>) -> Finding) -> Self {
        NormPresent {
            finish: Some(finish),
            ..self
        }
    }

    pub const fn meta(self, meta: fn(RuleMeta) -> RuleMeta) -> Self {
        NormPresent { meta, ..self }
    }

    fn judge(
        &self,
        ctx: &CheckCtx<'_>,
        document: Option<Id>,
        needs: Vec<Demand>,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for d in &needs {
            let Some(why) = self.presence.absence(&ctx.read, d)? else {
                continue;
            };
            let absent = Absent { demand: d, why };
            let mut f = Finding::new((self.message)(&absent))
                .at(d.at)
                .key(d.key.clone())
                .details(d.details.clone());
            if let Some(id) = d.document.or(document) {
                f = f.document(id);
            }
            if !self.cause.is_empty() {
                f = f.cause(self.cause);
            }
            if !self.fix.is_empty() {
                f = f.fix(self.fix);
            }
            if let Some(field) = self.field {
                f = f.field(field);
            }
            out.push(match self.finish {
                Some(finish) => finish(f, &absent),
                None => f,
            });
        }
        Ok(())
    }
}

impl Invariant for NormPresent {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn declared_names(&self) -> super::super::DeclaredNames {
        let names = super::super::DeclaredNames::new();
        let names = match self.demands {
            Demands::Movements { register, .. } => names.register(register, &[], &[]),
            Demands::Document(_) | Demands::State(_) => names,
        };
        match self.presence {
            Presence::NormCode(code) => names.norms(&[code]),
            Presence::Norm | Presence::Custom(_) => names,
        }
    }

    fn kind(&self) -> InvariantKind {
        match self.demands {
            Demands::State(_) => InvariantKind::State,
            Demands::Movements { .. } | Demands::Document(_) => InvariantKind::Document,
        }
    }

    fn meta(&self) -> RuleMeta {
        let m = RuleMeta::of(self);
        let m = match self.demands {
            Demands::Movements { register, .. } => m.registers(&[register]),
            Demands::Document(_) | Demands::State(_) => m,
        };
        (self.meta)(m)
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let needs = match self.demands {
            Demands::Movements {
                register,
                source,
                need,
            } => doc
                .movements
                .iter()
                .filter(|m| m.register == register && source.is_none_or(|s| m.source == s))
                .filter_map(|m| need(doc, m))
                .collect(),
            Demands::Document(f) => f(ctx, doc)?,
            Demands::State(_) => return Ok(()),
        };
        self.judge(ctx, Some(doc.id), needs, out)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let Demands::State(f) = self.demands else {
            return Ok(());
        };
        let needs = f(ctx, org, area)?;
        self.judge(ctx, None, needs, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_need_keys_by_what_and_date_unless_the_owner_says_otherwise() {
        let d = NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        let n = Demand::new("min_wage", d);
        assert_eq!(n.key, json!({"what": "min_wage", "date": "2026-03-01"}));
        let n = n.key(json!({"line": 1})).label("Рядок 1");
        assert_eq!(n.key, json!({"line": 1}));
        assert_eq!(
            default_message(&Absent {
                demand: &n,
                why: "не задано".into()
            }),
            "Рядок 1: не задано"
        );
    }
}
