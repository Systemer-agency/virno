//! Rules on the life cycle of a recorder:
//!
//! * `engine.unposted_has_no_movements`: a draft or a document marked for deletion has no entries,
//!   register movements, costing requests or information records (Закон № 996-XIV ст. 9 ч. 1:
//!   підставою для бухгалтерського обліку операцій є первинні документи — a document that is not
//!   posted is no basis for a record; Положення № 88 п. 1.3);
//! * `engine.entry_org_is_recorder_org`: every entry and movement of a recorder belongs to the
//!   recorder's organization: an organization is a separate entity with its own books (Закон
//!   № 996-XIV ст. 4, принцип автономності — прямої норми «запис на організацію документа» немає,
//!   **(unverified:** застосовність**)**).

use std::collections::BTreeMap;

use kernel::Id;
use serde::Serialize;

use super::links::value;

use super::{REDACTION_996, SINCE};
use crate::error::Result;
use crate::platform::integrity::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

/// `engine.unposted_has_no_movements` (a document rule, L1): checked at the commit of every
/// transaction that touches the recorder. A draft or a document marked for deletion that still has
/// rows is a program defect that stops the write (1008), not a finding that a manual check may run
/// into later. The rule judges the documents themselves ([`Invariant::judges_documents`]): it also
/// judges a draft without entries and movements (for its costing requests and information records),
/// and the commit compares it with the document as it was before the transaction.
pub struct UnpostedHasNoMovements;

impl Invariant for UnpostedHasNoMovements {
    fn code(&self) -> &str {
        "engine.unposted_has_no_movements"
    }

    fn label(&self) -> &str {
        "Непроведений документ не має проводок і рухів"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 1 (підстава запису — первинний документ); Положення № 88 п. 1.3"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn judges_documents(&self) -> bool {
        true
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 1", y, m, d))
            .also(Basis::verified("Положення № 88", "п. 1.3", 2023, 3, 9))
            .area("document")
            .level(Level::L1)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            // The legal operations: unposting and marking for deletion remove the rows with the
            // posting (the cases of the manual operation).
            .legal_paths(&["manual_operation"])
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::a_draft_with_entries_is_reported_by_the_full_check")
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::a_write_that_leaves_a_draft_with_rows_is_refused")
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        data: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // Reads only the status and the mark, since posted documents with rows are most of the
        // recorders. A recorder without a document (a test stub) is not judged here.
        match ctx.document_posted(&data.id)? {
            Some(false) => {}
            Some(true) | None => return Ok(()),
        }
        let Some(doc) = ctx.document_judged(&data.id)? else {
            return Ok(());
        };
        let (costing, info): (i64, i64) = ctx.read.conn().prepare_cached(
            "SELECT (SELECT COUNT(*) FROM led_core_costing_requests c WHERE c.recorder_id = ?1),
                    (SELECT COUNT(*) FROM pri_core_info_records i WHERE i.recorder_id = ?1)",
        )?
        .query_row([data.id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let count = |n: usize| {
            i64::try_from(n)
                .map_err(|_| crate::error::Error::internal("кількість рядків не вміщується в i64"))
        };
        let counts = [
            count(data.entries.len())?,
            count(data.movements.len())?,
            costing,
            info,
        ];
        if counts.iter().all(|c| *c == 0) {
            return Ok(());
        }
        let what = [
            "проводок",
            "рухів регістрів",
            "запитів собівартості",
            "записів відомостей",
        ];
        let listed: Vec<String> = counts
            .iter()
            .zip(what)
            .filter(|(c, _)| **c > 0)
            .map(|(c, w)| format!("{w}: {c}"))
            .collect();
        let deleted = doc.deletion_mark;
        let state = if deleted {
            "позначений на вилучення"
        } else {
            "не проведений"
        };
        let status = doc.status.code().to_string();
        out.push(
            Finding::new(format!(
                "Документ {state}, але має записи обліку ({})",
                listed.join(", ")
            ))
            .document(data.id)
            .details(value(&RecordsFigures {
                status: &status,
                deletion_mark: &deleted,
                entries: &counts[0],
                movements: &counts[1],
                costing_requests: &counts[2],
                info_records: &counts[3],
            })),
        );
        Ok(())
    }
}

/// `engine.entry_org_is_recorder_org` (document rule, L2).
pub struct EntryOrgIsRecorderOrg;

impl Invariant for EntryOrgIsRecorderOrg {
    fn code(&self) -> &str {
        "engine.entry_org_is_recorder_org"
    }

    fn label(&self) -> &str {
        "Проводки й рухи належать організації документа"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 4 (принцип автономності: підприємство — окрема особа зі своїм обліком) (застосовність норми ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Закон № 996-XIV", "ст. 4 (автономність)"))
            .area("document")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            // Every document writes the rows of its own organization.
            .legal_paths(&["manual_operation", "opening_balance"])
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::an_entry_of_another_organization_on_a_document_is_rolled_back")
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mut other: BTreeMap<(&str, Id), usize> = BTreeMap::new();
        for e in doc.entries.iter().filter(|e| e.org != doc.org) {
            *other.entry(("gl", e.org)).or_default() += 1;
        }
        for m in doc.movements.iter().filter(|m| m.org != doc.org) {
            *other.entry(("register", m.org)).or_default() += 1;
        }
        for ((table, org), n) in other {
            let what = if table == "gl" {
                ["проводку", "проводки", "проводок"]
            } else {
                ["рух регістрів", "рухи регістрів", "рухів регістрів"]
            };
            out.push(
                Finding::new(format!(
                    "{} документа записано на організацію «{}», а документ належить організації «{}»",
                    kernel::words::counted(n, what),
                    ctx.name(&org.to_string()),
                    ctx.name(&doc.org.to_string())
                ))
                .key(value(&TableOrgKey {
                    table: &table,
                    org: &org,
                }))
                .magnitude(kernel::count::len_i64(n).into())
                .details(value(&TableOrgFigures {
                    table: &table,
                    org: &org,
                    recorder_org: doc.org,
                    rows: &n,
                })),
            );
        }
        Ok(())
    }
}

/// The details of an `engine.unposted_has_no_movements` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordsFigures<'a, S: Serialize + ?Sized, D: Serialize + ?Sized, N: Serialize> {
    status: &'a S,
    deletion_mark: &'a D,
    entries: &'a N,
    movements: &'a N,
    costing_requests: &'a N,
    info_records: &'a N,
}

/// The key of `engine.entry_org_is_recorder_org`.
#[derive(Serialize)]
struct TableOrgKey<'a, T: Serialize + ?Sized, O: Serialize + ?Sized> {
    table: &'a T,
    org: &'a O,
}

/// The details of an `engine.entry_org_is_recorder_org` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TableOrgFigures<'a, T: Serialize + ?Sized, O: Serialize + ?Sized, N: Serialize> {
    table: &'a T,
    org: &'a O,
    recorder_org: kernel::Id,
    rows: &'a N,
}
