//! «The result of the trace is the value of the document»: what a subject names in a document (a
//! field, a cell, a total, an entry, a resource of a movement) and whether the result of a trace
//! agrees with it. The platform checks every trace before it writes a set; the runner of the cases
//! (check Г2) checks every stored set with [`ReadCtx::verify_explanation_set`].

use std::str::FromStr;

use kernel::Decimal;
use kernel::trace::{Unit, Value};

use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::Result;
use crate::fields::Row;
use crate::platform::ledger::registers::ResValue;

use super::ItemState;
use super::store::{ExplanationSet, Lookup};
use super::subject::{Subject, SubjectKind};

/// What a subject names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The value, as text (`"1200.00"`, `"15"`, `"2026-03-31"`).
    Value(String),
    /// Nothing: no such field, row, total, entry or movement, or the value is empty.
    Missing,
    /// A subject the document does not hold: a closing step, a cell of a report.
    Unchecked,
}

/// What is wrong with a stored set ([`ReadCtx::verify_explanation_set_problems`]). The runner of
/// the cases names the check by this kind (Г1 for the tree, Г2 for the rest), not by the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SetProblemKind {
    /// A node of the tree does not follow from its arguments ([`kernel::trace::Trace::verify`]).
    Tree,
    /// The address of an item does not match the grammar.
    Address,
    /// The stored trace is of another rule than its item.
    Rule,
    /// The result of the trace differs from the result of its item.
    Result,
    /// An explained item has no readable trace.
    NoTrace,
    /// The result of an explained item is not the value of the document at its address.
    Document,
    /// The value the item explains is not in the document.
    Missing,
    /// A carried set points at a version that has no set.
    Carried,
    /// A `NOT_REPRODUCED` item whose number equals the value of the document.
    Reproduced,
}

/// One problem of a stored set: its kind and the Ukrainian text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetProblem {
    pub kind: SetProblemKind,
    pub text: String,
}

/// Whether a result agrees with the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Agreement {
    Agrees,
    /// The value of the document.
    Differs {
        document: String,
    },
    Missing,
    Unchecked,
}

fn text_of(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::Null => None,
        serde_json::Value::String(s) if s.is_empty() => None,
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(b) => Some(b.to_string()),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => Some(v.to_string()),
    }
}

fn from_row(row: Option<&Row>, name: &str) -> Target {
    row.and_then(|r| r.get(name))
        .and_then(text_of)
        // saturate: a field the row lacks is missing from the document
        .map_or(Target::Missing, Target::Value)
}

/// The value at `subject` in the body of `doc`: a field, a cell, a total. Entries and movements
/// are in the books, not in the body: [`ReadCtx::explanation_target`].
pub fn document_target(doc: &Document, subject: &Subject) -> Target {
    match subject.kind() {
        SubjectKind::Field => match subject.table_cell() {
            Some((table, row, field)) => from_row(doc.rows(table).get(row), field),
            None => from_row(Some(&doc.header), subject.path()),
        },
        SubjectKind::Total => from_row(Some(&doc.totals), subject.path()),
        SubjectKind::Entry | SubjectKind::Movement | SubjectKind::Step | SubjectKind::Cell => {
            Target::Unchecked
        }
    }
}

/// Whether `result` is the value `document`: numbers by their value (`1200` is `1200.00`),
/// dates, months and text by their text.
pub fn agrees(result: &Value, document: &str) -> bool {
    let document = document.trim();
    match result.unit() {
        Unit::Text | Unit::Date | Unit::Period => result.to_string() == document,
        Unit::Money
        | Unit::MoneyExact
        | Unit::Rate
        | Unit::Percent
        | Unit::Qty
        | Unit::Days
        | Unit::Hours
        | Unit::Months
        | Unit::Count
        | Unit::Coef
        | Unit::FxRate => match (result.decimal(), Decimal::from_str(document)) {
            (Some(r), Ok(d)) => r == d,
            _ => false,
        },
    }
}

/// [`agrees`] with a [`Target`].
pub fn agreement(result: &Value, target: Target) -> Agreement {
    match target {
        Target::Value(v) if agrees(result, &v) => Agreement::Agrees,
        Target::Value(v) => Agreement::Differs { document: v },
        Target::Missing => Agreement::Missing,
        Target::Unchecked => Agreement::Unchecked,
    }
}

impl ReadCtx<'_> {
    /// The value at `subject` of `doc`: fields and totals come from the body, `entry:` and
    /// `movement:` from the stored entries and movements of the document (as they are now).
    pub fn explanation_target(&self, doc: &Document, subject: &Subject) -> Result<Target> {
        let parts: Vec<&str> = subject.path().split('/').collect();
        Ok(match (subject.kind(), parts.as_slice()) {
            (SubjectKind::Entry, [source, line]) => self
                .recorder_entries(&doc.id)?
                .into_iter()
                .find(|e| e.source == *source && e.line_no.to_string() == *line)
                // saturate: an entry that the posting lacks is missing from the document
                .map_or(Target::Missing, |e| {
                    Target::Value(e.entry.amount.to_string())
                }),
            (SubjectKind::Movement, [register, source, line, resource]) => self
                .recorder_movements(&doc.id)?
                .into_iter()
                .find(|m| {
                    m.register == *register && m.source == *source && m.line_no.to_string() == *line
                })
                .and_then(|m| {
                    m.row
                        .values
                        .iter()
                        .find(|(n, _)| n == resource)
                        .map(|(_, v)| match v {
                            ResValue::Amount(a) => a.to_string(),
                            ResValue::Qty(q) => q.to_string(),
                            ResValue::Int(i) => i.to_string(),
                        })
                })
                // saturate: a value the document lacks is missing from it
                .map_or(Target::Missing, Target::Value),
            _ => document_target(doc, subject),
        })
    }

    /// Whether `result` agrees with the value at `subject` of `doc`.
    pub fn check_explanation(
        &self,
        doc: &Document,
        subject: &Subject,
        result: &Value,
    ) -> Result<Agreement> {
        Ok(agreement(result, self.explanation_target(doc, subject)?))
    }

    /// The problems of a stored set, in Ukrainian; empty when there are none. Every trace must be
    /// stored, read back, verify ([`kernel::trace::Trace::verify`]), name the rule of its item and
    /// give its result. The result of an explained item is the value at its address in the body of
    /// the version it was computed in; the number of a `NOT_REPRODUCED` one is not (else it would
    /// be explained). Entries and movements are compared with the books of the document when the
    /// set is of its current version.
    pub fn verify_explanation_set(&self, set: &ExplanationSet) -> Result<Vec<String>> {
        Ok(self
            .verify_explanation_set_problems(set)?
            .into_iter()
            .map(|p| p.text)
            .collect())
    }

    /// [`ReadCtx::verify_explanation_set`] that also returns the kind of every problem.
    pub fn verify_explanation_set_problems(&self, set: &ExplanationSet) -> Result<Vec<SetProblem>> {
        let mut out = Vec::new();
        let mut push = |kind: SetProblemKind, text: String| out.push(SetProblem { kind, text });
        let body = crate::audit::diff::load_doc_version(self, &set.doc, set.calc_version)?;
        let current = self
            .document_opt(&set.doc)?
            .is_some_and(|d| d.version == set.version);
        if set.calc_version != set.version
            && self.explanation_set(&set.doc, set.calc_version)?.is_none()
        {
            push(
                SetProblemKind::Carried,
                format!(
                    "набір версії {} документа {} перенесено з версії {}, у якої набору немає",
                    set.version, set.doc, set.calc_version
                ),
            );
        }
        for item in self.explanation_items(set)? {
            let who = format!(
                "{} документа {} (версія {})",
                item.subject, set.doc, set.version
            );
            let Some(subject) = item.parsed_subject() else {
                push(
                    SetProblemKind::Address,
                    format!("{who}: адреса не за граматикою"),
                );
                continue;
            };
            let target = match subject.kind() {
                SubjectKind::Entry | SubjectKind::Movement if !current => Target::Unchecked,
                SubjectKind::Entry
                | SubjectKind::Movement
                | SubjectKind::Field
                | SubjectKind::Total
                | SubjectKind::Step
                | SubjectKind::Cell => self.explanation_target(&body, &subject)?,
            };
            let agreement = agreement(&item.result, target);
            match item.state {
                ItemState::Explained => {
                    match self.explanation(&set.doc, set.version, &item.subject)? {
                        Lookup::Explained { trace, .. } => {
                            if let Err(e) = trace.verify() {
                                push(
                                    SetProblemKind::Tree,
                                    format!("{who}: дерево не дає свого числа: {e}"),
                                );
                            }
                            if trace.rule() != item.rule {
                                push(
                                    SetProblemKind::Rule,
                                    format!(
                                        "{who}: слід правила «{}», а предмет — «{}»",
                                        trace.rule(),
                                        item.rule
                                    ),
                                );
                            }
                            if trace.result() != item.result {
                                push(
                                    SetProblemKind::Result,
                                    format!(
                                        "{who}: результат сліду {} не той, що в покажчику {}",
                                        trace.result(),
                                        item.result
                                    ),
                                );
                            }
                        }
                        other @ (Lookup::NoSet
                        | Lookup::NotCalculated { .. }
                        | Lookup::NotReproduced { .. }) => push(
                            SetProblemKind::NoTrace,
                            format!("{who}: немає сліду ({other:?})"),
                        ),
                    }
                    match agreement {
                        Agreement::Agrees | Agreement::Unchecked => {}
                        Agreement::Differs { document } => push(
                            SetProblemKind::Document,
                            format!("{who}: слід дає {}, а в документі {document}", item.result),
                        ),
                        Agreement::Missing => push(
                            SetProblemKind::Missing,
                            format!("{who}: у документі немає такого значення"),
                        ),
                    }
                }
                ItemState::NotReproduced => {
                    if agreement == Agreement::Agrees {
                        push(
                            SetProblemKind::Reproduced,
                            format!(
                                "{who}: позначено «не відтворюється», але розрахунок дає те саме число {}",
                                item.result
                            ),
                        );
                    }
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::{Amount, Id};
    use serde_json::json;

    fn doc() -> Document {
        let mut d = Document::new(
            "t",
            Id::new(),
            chrono::NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
        );
        d.header.insert("rate".into(), json!("18"));
        d.header.insert("month".into(), json!("2026-03"));
        d.header.insert("note".into(), json!(""));
        d.tables.insert(
            "lines".into(),
            vec![
                serde_json::from_value(json!({"amount": "1200.00", "days": 15})).unwrap(),
                serde_json::from_value(json!({"amount": "7.5"})).unwrap(),
            ],
        );
        d.totals.insert("total".into(), json!("1207.50"));
        d
    }

    #[test]
    fn every_kind_of_place_in_the_body() {
        let d = doc();
        let t = |s: &str| document_target(&d, &Subject::parse(s).unwrap());
        assert_eq!(t("field:rate"), Target::Value("18".into()));
        assert_eq!(t("field:lines/0/amount"), Target::Value("1200.00".into()));
        assert_eq!(t("field:lines/0/days"), Target::Value("15".into()));
        assert_eq!(t("field:lines/1/days"), Target::Missing);
        assert_eq!(t("field:lines/2/amount"), Target::Missing);
        assert_eq!(t("field:note"), Target::Missing);
        assert_eq!(t("field:nothing"), Target::Missing);
        assert_eq!(t("total:total"), Target::Value("1207.50".into()));
        assert_eq!(t("entry:primary/1"), Target::Unchecked);
        assert_eq!(t("step:x/1"), Target::Unchecked);
    }

    #[test]
    fn numbers_agree_by_value_text_by_text() {
        let money = Value::money(Amount::from_int(1200));
        assert!(agrees(&money, "1200"));
        assert!(agrees(&money, "1200.00"));
        assert!(agrees(&money, " 1200.000 "));
        assert!(!agrees(&money, "1200.01"));
        assert!(!agrees(&money, "abc"));
        assert!(agrees(&Value::days(15), "15"));
        let month = Value::period(kernel::Period::new(2026, 3).unwrap());
        assert!(agrees(&month, "2026-03"));
        assert!(!agrees(&month, "2026-3"));
        assert!(agrees(&Value::text("WORKED_DAYS"), "WORKED_DAYS"));
        let d = doc();
        assert_eq!(
            agreement(
                &money,
                document_target(&d, &Subject::cell("lines", 0, "amount"))
            ),
            Agreement::Agrees
        );
        assert_eq!(
            agreement(&money, document_target(&d, &Subject::total("total"))),
            Agreement::Differs {
                document: "1207.50".into()
            }
        );
    }
}
