//! Т7 `Lifecycle`: an object of a catalog moves only as its state on the date allows: a fixed asset
//! is depreciated only while in use, a disposed asset has no movements, a dismissed employee gets
//! no accrual, a closed place accepts no values. Declared as data: the catalog, the state of an
//! object on a date (the owner's function over its card, its dated attributes or a register of its
//! states), how a recorder refers to the object ([`Through`]: a dimension of a register, a subconto
//! of an entry, a reference in the header of the document) and what each state allows ([`Permit`]:
//! anything, receipts only, expenses only, nothing). A state the declaration does not name allows
//! anything.
//!
//! A document rule: every movement or entry of a recorder on an object in a state that does not
//! allow its direction is a finding with the key `{object, state, line}`, the field of the document
//! the accountant corrects ([`Lifecycle::field`], 1001 for `Outcome::Business`) and the figures
//! `{object, state, date, direction}`.
//!
//! The declaration: `template.place_open_for_receipts` of the module template (`mod-template`: a
//! closed place of storage accepts no values, but the owners still get theirs back).

use chrono::NaiveDate;
use kernel::Id;
use serde_json::json;

use super::super::meta::RuleMeta;
use super::super::{CheckCtx, Finding, Invariant, InvariantKind, RecorderData};
use crate::error::Result;
use crate::platform::meta::fields::Fields;

/// The state of an object on a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// `UPPER_SNAKE_CASE` code (`IN_USE`, `DISPOSED`, `CLOSED`).
    pub code: &'static str,
    /// Words of the texts («закрито з 01.04.2026»).
    pub label: String,
}

/// The owner's state of `object` on `date`; `None` if the object has no state then (not judged).
pub type StateFn = fn(&CheckCtx<'_>, &Id, NaiveDate) -> Result<Option<State>>;

/// The direction of a movement or an entry side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// A receipt (a movement with sign +1, a debit).
    Receipt,
    /// An expense (sign −1, a credit).
    Expense,
}

impl Direction {
    pub fn code(self) -> &'static str {
        match self {
            Direction::Receipt => "RECEIPT",
            Direction::Expense => "EXPENSE",
        }
    }
}

/// What a state allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permit {
    Any,
    Receipts,
    Expenses,
    None,
}

impl Permit {
    pub fn allows(self, d: Direction) -> bool {
        match self {
            Permit::Any => true,
            Permit::Receipts => d == Direction::Receipt,
            Permit::Expenses => d == Direction::Expense,
            Permit::None => false,
        }
    }
}

/// How a recorder refers to the object.
#[derive(Debug, Clone, Copy)]
pub enum Through {
    /// A dimension of a register (the movements of the register with the object in `dim`).
    Register {
        register: &'static str,
        dim: &'static str,
    },
    /// A subconto kind on the accounts (with sub-accounts) of the entries.
    Subconto {
        accounts: &'static [&'static str],
        kind: &'static str,
    },
    /// A reference in the header of the document: the object of every movement of `register` the
    /// document writes.
    Header {
        field: &'static str,
        register: &'static str,
    },
}

/// What the finding's message is about.
#[derive(Debug, Clone)]
pub struct Moved<'a> {
    pub doc: &'a RecorderData,
    pub object: Id,
    /// The display name of the object.
    pub name: String,
    pub state: State,
    pub date: NaiveDate,
    pub direction: Direction,
    /// The line of the movement or the entry.
    pub line: i64,
}

/// The declaration of a lifecycle rule (a constant). See the module documentation.
#[derive(Clone, Copy)]
pub struct Lifecycle {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub catalog: &'static str,
    pub state: StateFn,
    pub through: Through,
    /// What each state allows (a state not named allows anything).
    pub allowed: &'static [(&'static str, Permit)],
    pub message: fn(&Moved<'_>) -> String,
    pub cause: &'static str,
    pub fix: &'static str,
    /// The field of the document the accountant corrects (`Outcome::Business`: 1001).
    pub field: Option<&'static str>,
    pub finish: Option<fn(Finding, &Moved<'_>) -> Finding>,
    /// The metadata; the template fills the kind and what it reads.
    pub meta: fn(RuleMeta) -> RuleMeta,
}

fn no_meta(m: RuleMeta) -> RuleMeta {
    m
}

fn default_message(m: &Moved<'_>) -> String {
    format!(
        "«{}» {} на {}: {} не дозволено",
        m.name,
        m.state.label,
        kernel::format_date_ua(m.date),
        match m.direction {
            Direction::Receipt => "надходження",
            Direction::Expense => "вибуття",
        }
    )
}

impl Lifecycle {
    pub const fn new(
        code: &'static str,
        label: &'static str,
        norm: &'static str,
        catalog: &'static str,
        state: StateFn,
        through: Through,
    ) -> Self {
        Lifecycle {
            code,
            label,
            norm,
            catalog,
            state,
            through,
            allowed: &[],
            message: default_message,
            cause: "",
            fix: "",
            field: None,
            finish: None,
            meta: no_meta,
        }
    }

    pub const fn allowed(self, allowed: &'static [(&'static str, Permit)]) -> Self {
        Lifecycle { allowed, ..self }
    }

    pub const fn message(self, message: fn(&Moved<'_>) -> String) -> Self {
        Lifecycle { message, ..self }
    }

    pub const fn cause(self, cause: &'static str) -> Self {
        Lifecycle { cause, ..self }
    }

    pub const fn fix(self, fix: &'static str) -> Self {
        Lifecycle { fix, ..self }
    }

    pub const fn field(self, field: &'static str) -> Self {
        Lifecycle {
            field: Some(field),
            ..self
        }
    }

    pub const fn finish(self, finish: fn(Finding, &Moved<'_>) -> Finding) -> Self {
        Lifecycle {
            finish: Some(finish),
            ..self
        }
    }

    pub const fn meta(self, meta: fn(RuleMeta) -> RuleMeta) -> Self {
        Lifecycle { meta, ..self }
    }

    /// What `state` allows.
    pub fn allows(&self, state: &str) -> Permit {
        self.allowed
            .iter()
            .find(|(s, _)| *s == state)
            // saturate: a state the declaration does not list is not restricted
            .map_or(Permit::Any, |(_, a)| *a)
    }

    /// The (object, date, direction, line) the recorder moves.
    fn moves(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
    ) -> Result<Vec<(Id, NaiveDate, Direction, i64)>> {
        let dir = |sign: i8| {
            if sign < 0 {
                Direction::Expense
            } else {
                Direction::Receipt
            }
        };
        let mut out = Vec::new();
        match self.through {
            Through::Register { register, dim } => {
                for m in doc.movements.iter().filter(|m| m.register == register) {
                    if let Some(object) = m.row.dim_id(dim)? {
                        out.push((object, m.moment.date, dir(m.sign), m.line_no));
                    }
                }
            }
            Through::Subconto { accounts, kind } => {
                for e in &doc.entries {
                    let g = &e.entry;
                    for (account, sub, direction) in [
                        (&g.dr, &g.dr_sub, Direction::Receipt),
                        (&g.cr, &g.cr_sub, Direction::Expense),
                    ] {
                        if account.is_empty()
                            || !accounts.iter().any(|a| ctx.chart.is_under(account, a))
                        {
                            continue;
                        }
                        let value = ctx
                            .chart
                            .get(account)
                            .and_then(|a| a.subconto_index(kind))
                            .and_then(|i| sub[i].as_deref());
                        if let Some(value) = value {
                            // The subconto of an object kind holds the id of the object: any other
                            // value is damaged data, not an entry without the object.
                            let object = Id::parse(value).map_err(|_| {
                                crate::error::Error::internal(format!(
                                    "проводка рахунку {account}: аналітика «{kind}» має значення «{value}», яке не є ідентифікатором об'єкта"
                                ))
                            })?;
                            out.push((object, e.moment.date, direction, e.line_no));
                        }
                    }
                }
            }
            Through::Header { field, register } => {
                let moved: Vec<_> = doc
                    .movements
                    .iter()
                    .filter(|m| m.register == register)
                    .collect();
                if moved.is_empty() {
                    return Ok(out);
                }
                let Some(d) = ctx.read.document_opt(&doc.id)? else {
                    return Ok(out);
                };
                let Some(object) = d.header.get_id(field)? else {
                    return Ok(out);
                };
                for m in moved {
                    out.push((object, m.moment.date, dir(m.sign), m.line_no));
                }
            }
        }
        Ok(out)
    }
}

impl Invariant for Lifecycle {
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
        let names = super::super::DeclaredNames::new().catalog(self.catalog);
        match self.through {
            Through::Register { register, dim } => names.register(register, &[], &[dim]),
            Through::Subconto { accounts, kind } => names.accounts(accounts).subconto(&[kind]),
            Through::Header { field, register } => names
                .register(register, &[], &[])
                .document_value(Some(register), DocPart::Header, field),
        }
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let m = RuleMeta::of(self);
        let m = match self.through {
            Through::Register { register, .. } | Through::Header { register, .. } => {
                m.registers(&[register])
            }
            Through::Subconto { accounts, .. } => m.accounts(accounts),
        };
        (self.meta)(m)
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for (object, date, direction, line) in self.moves(ctx, doc)? {
            let Some(state) = (self.state)(ctx, &object, date)? else {
                continue;
            };
            if self.allows(state.code).allows(direction) {
                continue;
            }
            let moved = Moved {
                doc,
                object,
                name: ctx.name(&object.to_string()),
                state,
                date,
                direction,
                line,
            };
            let mut f = Finding::new((self.message)(&moved))
                .document(doc.id)
                .at(date)
                .key(json!({"object": object, "state": moved.state.code, "line": line}))
                .details(json!({
                    "catalog": self.catalog,
                    "object": object,
                    "state": moved.state.code,
                    "date": date,
                    "direction": direction.code(),
                }));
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
                Some(finish) => finish(f, &moved),
                None => f,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_allows_its_directions_and_an_unnamed_state_anything() {
        assert!(Permit::Any.allows(Direction::Receipt) && Permit::Any.allows(Direction::Expense));
        assert!(Permit::Expenses.allows(Direction::Expense));
        assert!(!Permit::Expenses.allows(Direction::Receipt));
        assert!(!Permit::None.allows(Direction::Expense));
        fn none(_: &CheckCtx<'_>, _: &Id, _: NaiveDate) -> Result<Option<State>> {
            Ok(None)
        }
        let l = Lifecycle::new(
            "x.y",
            "Х",
            "Н",
            "c",
            none,
            Through::Register {
                register: "r",
                dim: "d",
            },
        )
        .allowed(&[("CLOSED", Permit::Expenses)]);
        assert_eq!(l.allows("CLOSED"), Permit::Expenses);
        assert_eq!(l.allows("OPEN"), Permit::Any);
    }
}
