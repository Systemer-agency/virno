//! The set of a version being saved:
//! the traces of the recalculation and of the filled values, checked against the
//! document, merged into the items the seal of the version writes.

use std::collections::BTreeMap;

use kernel::trace::{Trace, budget};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::ctx::WriteCtx;
use crate::document::{Document, DocumentType};
use crate::error::{Error, Result};
use crate::platform::integrity::Finding;

use super::reconcile::{Agreement, Target, agreement, document_target};
use super::rules::ExplainPolicy;
use super::store::{NewItem, SetWrite};
use super::subject::{Subject, SubjectKind};
use super::{Collected, EXPLANATION_RULE, ExplainSink, ItemState, Origin};

/// The canonical body of a trace that fits the budget of bytes (the tables of a larger
/// one are cut to [`budget::TABLE_ROWS`] rows, `truncated: true`), or why it cannot be stored.
fn storable_body(trace: &Trace) -> std::result::Result<String, String> {
    let json = trace.to_json();
    if json.len() <= budget::BYTES {
        return Ok(json);
    }
    let mut cut = trace.clone();
    cut.truncate_tables(budget::TABLE_ROWS);
    let json = cut.to_json();
    if json.len() <= budget::BYTES {
        Ok(json)
    } else {
        Err(format!(
            "слід займає {} байт і після обрізання таблиць, більше за межу {}",
            json.len(),
            budget::BYTES
        ))
    }
}

/// The SHA-256 of a body, in hex.
pub(crate) fn body_hash(body: &str) -> String {
    hex::encode(Sha256::digest(body.as_bytes()))
}

impl WriteCtx<'_> {
    /// A defect of an explanation ([`ExplainPolicy`]). Under `Fail` it is an error. Under `Record`
    /// the rule of the books [`EXPLANATION_RULE`] judges it (a finding when the rule is registered
    /// with a non-blocking outcome), and the trace is dropped.
    fn explanation_defect(
        &mut self,
        doc: &Document,
        subject: &str,
        rule: &str,
        problem: &str,
    ) -> Result<()> {
        let message = format!(
            "Пояснення «{subject}» (правило «{rule}») документа «{}»: {problem}",
            self.document_label(doc)
        );
        match self.app().explain_policy() {
            ExplainPolicy::Fail => Err(Error::internal(message)),
            ExplainPolicy::Record => {
                tracing::warn!(doc = %doc.id, subject, rule, "{message}");
                let finding = Finding::new(message.clone())
                    .org(doc.org)
                    .document(doc.id)
                    .at(doc.date)
                    .key(json!({"subject": subject}))
                    .details(json!({"subject": subject, "rule": rule, "problem": problem}));
                self.write_rule_violation(EXPLANATION_RULE, finding, Error::internal(message))
            }
        }
    }

    /// One collected trace as an item, or `None` when it is a defect that the policy let
    /// through (dropped).
    fn checked_item(
        &mut self,
        doc: &Document,
        c: Collected,
        origin: Origin,
    ) -> Result<Option<NewItem>> {
        let subject = c.subject.to_string();
        let rule = c.trace.rule().to_string();
        if !matches!(c.subject.kind(), SubjectKind::Field | SubjectKind::Total) {
            self.explanation_defect(
                doc,
                &subject,
                &rule,
                "розрахунок документа пояснює лише поля, клітинки й підсумки",
            )?;
            return Ok(None);
        }
        if self.app().calc_rule(&rule).is_none() {
            self.explanation_defect(doc, &subject, &rule, "правило розрахунку не зареєстровано")?;
            return Ok(None);
        }
        if let Err(e) = c.trace.verify() {
            self.explanation_defect(
                doc,
                &subject,
                &rule,
                &format!("дерево не дає свого числа: {e}"),
            )?;
            return Ok(None);
        }
        let body = match storable_body(&c.trace) {
            Ok(b) => b,
            Err(problem) => {
                self.explanation_defect(doc, &subject, &rule, &problem)?;
                return Ok(None);
            }
        };
        let result = c.trace.result();
        let state = match agreement(&result, document_target(doc, &c.subject)) {
            Agreement::Agrees | Agreement::Unchecked => ItemState::Explained,
            // A filled value that the accountant changed or cleared (the fill set it, and the cell
            // now holds another value or nothing): this is the number of the fill, not a defect.
            Agreement::Differs { .. } | Agreement::Missing if origin == Origin::Fill => {
                ItemState::NotReproduced
            }
            Agreement::Differs { document } => {
                self.explanation_defect(
                    doc,
                    &subject,
                    &rule,
                    &format!("слід дає {result}, а в документі {document}"),
                )?;
                return Ok(None);
            }
            Agreement::Missing => {
                self.explanation_defect(
                    doc,
                    &subject,
                    &rule,
                    &format!("слід дає {result}, а в документі за цією адресою нічого немає"),
                )?;
                return Ok(None);
            }
        };
        Ok(Some(NewItem {
            subject,
            rule,
            origin,
            state,
            unit: result.unit(),
            result: result.to_string(),
            body: (state == ItemState::Explained).then(|| (body_hash(&body), body)),
        }))
    }

    /// The items of one pass, by subject; the same subject given twice with different traces is a
    /// defect.
    fn checked_items(
        &mut self,
        doc: &Document,
        collected: Vec<Collected>,
        origin: Origin,
    ) -> Result<BTreeMap<String, NewItem>> {
        let mut out: BTreeMap<String, NewItem> = BTreeMap::new();
        for c in collected {
            let Some(item) = self.checked_item(doc, c, origin)? else {
                continue;
            };
            match out.get(&item.subject) {
                Some(seen) if seen == &item => {}
                Some(_) => {
                    let (subject, rule) = (item.subject.clone(), item.rule.clone());
                    out.remove(&subject);
                    self.explanation_defect(
                        doc,
                        &subject,
                        &rule,
                        "розрахунок дав два різні сліди одного предмета",
                    )?;
                }
                None => {
                    out.insert(item.subject.clone(), item);
                }
            }
        }
        Ok(out)
    }

    /// The set of the version being saved (`doc.save`, `doc.version.restore`), made of the
    /// recalculation traces (`recalc`, collected by [`ExplainSink`] of [`Origin::Recalc`]) and
    /// those of the filled values. The type's filled tables ([`DocumentType::filled_tables`]) that
    /// did not change since the stored version carry over its filled items; otherwise
    /// [`DocumentType::explain_filled`] traces them again. A filled trace that agrees with the
    /// document replaces the recalculation trace of the same subject (it says more); one that does
    /// not agree is `NOT_REPRODUCED` unless the recalculation explains the value.
    pub(crate) fn prepare_explanations(
        &mut self,
        ty: &dyn DocumentType,
        doc: &Document,
        existing: Option<&Document>,
        recalc: &ExplainSink,
    ) -> Result<SetWrite> {
        let always = self.app().explains_type(&doc.doc_type);
        let mut items = self.checked_items(doc, recalc.take(), Origin::Recalc)?;
        let recalc_empty = items.is_empty();
        let filled = ty.filled_tables();
        if !filled.is_empty() {
            let previous = match existing {
                Some(e) => self.explanation_set(&doc.id, e.version)?,
                None => None,
            };
            let unchanged = existing
                .is_some_and(|e| filled.iter().all(|t| e.rows(t.table) == doc.rows(t.table)));
            let fill: Vec<NewItem> = match previous {
                Some(p) if unchanged => self.items_of_origin(&p, Origin::Fill)?,
                _ => {
                    let sink = ExplainSink::new(Origin::Fill);
                    ty.explain_filled(&self.read().with_explain(&sink), doc)?;
                    self.checked_items(doc, sink.take(), Origin::Fill)?
                        .into_values()
                        .collect()
                }
            };
            for item in fill {
                if item.state == ItemState::Explained {
                    items.insert(item.subject.clone(), item);
                } else {
                    items.entry(item.subject.clone()).or_insert(item);
                }
            }
        }
        // For a type that the rules explain whose recalculation explained nothing this time (a
        // document that keeps its paid sums by a decision and drops the traces of its trial (а)), a
        // value the save left as it was keeps the explanation of the version that computed it.
        if always
            && recalc_empty
            && let Some(e) = existing
            && let Some(p) = self.explanation_set(&doc.id, e.version)?
        {
            for origin in [Origin::Recalc, Origin::Fill] {
                for item in self.items_of_origin(&p, origin)? {
                    if item.state != ItemState::Explained || items.contains_key(&item.subject) {
                        continue;
                    }
                    let subject = Subject::parse(&item.subject).map_err(|e| {
                        Error::internal(format!("збережене пояснення «{}»: {e}", item.subject))
                    })?;
                    let before = document_target(e, &subject);
                    if matches!(before, Target::Value(_))
                        && before == document_target(doc, &subject)
                    {
                        items.insert(item.subject.clone(), item);
                    }
                }
            }
        }
        Ok(SetWrite::Computed {
            items: items.into_values().collect(),
            always,
        })
    }
}
