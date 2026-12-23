//! Т12 `DocTotalsMirror`: the movements of a register that a document writes equal a total or an
//! attribute of the document itself. The comparison is with the primary document, not with the
//! ledger (Т1 `Mirror`): the VAT of its events equals the VAT of its totals, the VAT of its
//! settlements equals the VAT of the events, a non-payer has no VAT. Declared as data: the register
//! and its resource, which movements (the source, values of dimensions), the value of a movement
//! (the signed resource or the owner's function: a return lowers the sum whatever its sign), what
//! of the document is compared ([`Total`]: a total, a header field, the sum of a column of a table,
//! the owner's function) and how ([`Compare`]: the values or their magnitudes).
//!
//! A document rule: a recorder without such movements, of a type the declaration does not apply to
//! ([`DocTotalsMirror::applies`]) or without the total (a register of rows, a report) is not
//! judged. A difference is a finding with the figures `{register, <register>, <total>, difference}`
//! (the names come from the declaration, [`DocTotalsMirror::names`]).
//!
//! The declaration: `engine.vat_events_match_document_totals` (ПКУ п. 187.1, 198.2; Закон № 996-XIV
//! ст. 9 ч. 1).

use kernel::Amount;
use serde_json::{Map, Value, json};

use super::super::meta::RuleMeta;
use super::super::{CheckCtx, Finding, Invariant, InvariantKind, RecorderData};
use crate::error::Result;
use crate::fields::Fields;
use crate::platform::document::Document;
use crate::platform::ledger::registers::StoredMovement;

/// What of the document is compared.
#[derive(Clone, Copy)]
pub enum Total {
    /// A total of the document (`totals.<name>`).
    Totals(&'static str),
    /// A header field.
    Header(&'static str),
    /// The sum of a column of a table.
    Column {
        table: &'static str,
        column: &'static str,
    },
    /// The owner's value.
    Custom(fn(&Document) -> Result<Option<Amount>>),
}

impl Total {
    /// The value of the document; `None` if the document has no such value (null or absent).
    pub fn of(&self, d: &Document) -> Result<Option<Amount>> {
        match self {
            Total::Totals(name) => {
                if d.totals.get(*name).is_none_or(Value::is_null) {
                    return Ok(None);
                }
                Ok(Some(d.totals.get_amount(name)?))
            }
            Total::Header(name) => {
                if d.header.get(*name).is_none_or(Value::is_null) {
                    return Ok(None);
                }
                Ok(Some(d.header.get_amount(name)?))
            }
            Total::Column { table, column } => {
                let mut sum = Amount::ZERO;
                for row in d.rows(table) {
                    sum += row.get_amount(column)?;
                }
                Ok(Some(sum))
            }
            Total::Custom(f) => f(d),
        }
    }
}

/// How the register and the document are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compare {
    /// The values.
    Exact,
    /// Their magnitudes (a document of returns shows their VAT as a positive or a negative
    /// sum); the difference is `|register| − |total|`.
    Magnitude,
}

/// What the finding's message is about.
#[derive(Debug, Clone)]
pub struct TotalsBreach<'a> {
    pub doc: &'a RecorderData,
    pub register_value: Amount,
    pub total: Amount,
    /// `register − total` ([`Compare::Magnitude`]: of the magnitudes).
    pub difference: Amount,
}

/// The declaration of a rule «movements = the document» (a constant). See the module
/// documentation.
#[derive(Clone, Copy)]
pub struct DocTotalsMirror {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub register: &'static str,
    pub resource: &'static str,
    /// Only the movements of this part of a posting (`primary`: the document's own posting).
    pub part: Option<&'static str>,
    /// Only the movements whose dimension has one of these values.
    pub when: &'static [(&'static str, &'static [&'static str])],
    /// The value of a movement; `None` means the resource with the sign of the movement.
    pub value: Option<fn(&StoredMovement) -> Result<Amount>>,
    pub total: Total,
    pub compare: Compare,
    /// Whether the rule applies to the recorder (its type, its capabilities); an error of the
    /// predicate (a damaged stored value it reads) is an error of the check, not «does not apply».
    pub applies: Option<fn(&CheckCtx<'_>, &RecorderData) -> Result<bool>>,
    /// The names of the two values in the figures of a finding.
    pub names: (&'static str, &'static str),
    pub message: fn(&TotalsBreach<'_>) -> String,
    pub cause: &'static str,
    pub fix: &'static str,
    pub finish: Option<fn(Finding, &TotalsBreach<'_>) -> Finding>,
    /// The metadata; the template fills the kind and the register.
    pub meta: fn(RuleMeta) -> RuleMeta,
}

fn no_meta(m: RuleMeta) -> RuleMeta {
    m
}

fn default_message(b: &TotalsBreach<'_>) -> String {
    format!(
        "Рухи регістру — {}, а в документі — {} (різниця {})",
        b.register_value, b.total, b.difference
    )
}

impl DocTotalsMirror {
    /// The sum of `resource` over the movements of `register` equals the document's `total`.
    pub const fn on(
        code: &'static str,
        label: &'static str,
        norm: &'static str,
        register: &'static str,
        resource: &'static str,
        total: Total,
    ) -> Self {
        DocTotalsMirror {
            code,
            label,
            norm,
            register,
            resource,
            part: None,
            when: &[],
            value: None,
            total,
            compare: Compare::Exact,
            applies: None,
            names: ("registerValue", "total"),
            message: default_message,
            cause: "",
            fix: "",
            finish: None,
            meta: no_meta,
        }
    }

    pub const fn source(self, source: &'static str) -> Self {
        DocTotalsMirror {
            part: Some(source),
            ..self
        }
    }

    pub const fn when(self, when: &'static [(&'static str, &'static [&'static str])]) -> Self {
        DocTotalsMirror { when, ..self }
    }

    pub const fn value(self, value: fn(&StoredMovement) -> Result<Amount>) -> Self {
        DocTotalsMirror {
            value: Some(value),
            ..self
        }
    }

    pub const fn compare(self, compare: Compare) -> Self {
        DocTotalsMirror { compare, ..self }
    }

    pub const fn applies(self, applies: fn(&CheckCtx<'_>, &RecorderData) -> Result<bool>) -> Self {
        DocTotalsMirror {
            applies: Some(applies),
            ..self
        }
    }

    pub const fn names(self, register: &'static str, total: &'static str) -> Self {
        DocTotalsMirror {
            names: (register, total),
            ..self
        }
    }

    pub const fn message(self, message: fn(&TotalsBreach<'_>) -> String) -> Self {
        DocTotalsMirror { message, ..self }
    }

    pub const fn cause(self, cause: &'static str) -> Self {
        DocTotalsMirror { cause, ..self }
    }

    pub const fn fix(self, fix: &'static str) -> Self {
        DocTotalsMirror { fix, ..self }
    }

    pub const fn finish(self, finish: fn(Finding, &TotalsBreach<'_>) -> Finding) -> Self {
        DocTotalsMirror {
            finish: Some(finish),
            ..self
        }
    }

    pub const fn meta(self, meta: fn(RuleMeta) -> RuleMeta) -> Self {
        DocTotalsMirror { meta, ..self }
    }

    fn selected(&self, m: &StoredMovement) -> bool {
        m.register == self.register
            && self.part.is_none_or(|s| m.source == s)
            && self
                .when
                .iter()
                .all(|(dim, values)| m.row.dim(dim).is_some_and(|v| values.contains(&v)))
    }

    fn value_of(&self, m: &StoredMovement) -> Result<Amount> {
        match self.value {
            Some(f) => f(m),
            None => {
                let v = m.row.amount(self.resource)?;
                Ok(if m.sign < 0 { -v } else { v })
            }
        }
    }
}

impl Invariant for DocTotalsMirror {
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
        use super::super::DocPart;
        let dims: Vec<&'static str> = self.when.iter().map(|(d, _)| *d).collect();
        let names =
            super::super::DeclaredNames::new().register(self.register, &[self.resource], &dims);
        let register = Some(self.register);
        match self.total {
            Total::Totals(name) => names.document_value(register, DocPart::Totals, name),
            Total::Header(name) => names.document_value(register, DocPart::Header, name),
            Total::Column { table, column } => {
                names.document_value(register, DocPart::Column(table), column)
            }
            Total::Custom(_) => names,
        }
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        (self.meta)(RuleMeta::of(self).registers(&[self.register]))
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let moved: Vec<&StoredMovement> =
            doc.movements.iter().filter(|m| self.selected(m)).collect();
        if moved.is_empty() {
            return Ok(());
        }
        if let Some(applies) = self.applies
            && !applies(ctx, doc)?
        {
            return Ok(());
        }
        let Some(d) = ctx.read.document_opt(&doc.id)? else {
            return Ok(());
        };
        let Some(total) = self.total.of(&d)? else {
            return Ok(());
        };
        let register: Amount = moved
            .iter()
            .map(|m| self.value_of(m))
            .sum::<Result<Amount>>()?;
        let difference = match self.compare {
            Compare::Exact => register - total,
            Compare::Magnitude => register.abs() - total.abs(),
        };
        if difference.is_zero() {
            return Ok(());
        }
        let breach = TotalsBreach {
            doc,
            register_value: register,
            total,
            difference,
        };
        let mut details = Map::new();
        details.insert("register".into(), json!(self.register));
        details.insert(self.names.0.into(), json!(register));
        details.insert(self.names.1.into(), json!(total));
        details.insert("difference".into(), json!(difference));
        let mut f = Finding::new((self.message)(&breach))
            .document(doc.id)
            .magnitude(difference.abs().decimal())
            .details(Value::Object(details));
        if !self.cause.is_empty() {
            f = f.cause(self.cause);
        }
        if !self.fix.is_empty() {
            f = f.fix(self.fix);
        }
        out.push(match self.finish {
            Some(finish) => finish(f, &breach),
            None => f,
        });
        Ok(())
    }
}
