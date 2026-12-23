//! A rule of the books reads norms only through the check.
//!
//! `CheckCtx::norm` (declared by the accounting, `engine::norms`) returns a `NormOn<T>`, the value
//! in force or the gap, and records here every gap «норму … на … не задано» it returned
//! ([`CheckCtx::note_norm`]). After the rule returns, the runner turns the gaps it met into Т11
//! findings of that rule, in the same form for every rule ([`gap_finding`]). A rule handles a gap
//! by skipping what it cannot judge (`NormOn` has no `Deref`, so `?` over it does not compile). It
//! never stops the check with «не задано», which would turn one advance of 2010 into a −32603
//! error. A shared reader of several norms (`Rates` of payroll, `DeadlineRules` of VAT) reads them
//! through the check as its `NormSource`; `NormSource::about` names the document a gap is about.
//!
//! The rule declares the norms it reads ([`super::RuleMeta::reads_norms`]): the screen of a norm
//! shows who reads it, and a debug build of the check rejects a read of an undeclared norm.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use kernel::Id;
use serde_json::json;

use super::{CheckCtx, Finding, RuleMeta};
use crate::error::Result;
use crate::platform::ledger::norms::NormGap;

/// The norm reads and gaps of the rule being run.
#[derive(Default)]
pub(crate) struct NormReads {
    /// The gaps met, with the document each is about.
    gaps: Vec<(NormGap, Option<Id>)>,
    /// The codes of the norms read.
    read: BTreeSet<&'static str>,
}

impl CheckCtx<'_> {
    /// Records that the rule being run read the norm `code`, and the gap the read gave, if any,
    /// with the document the gap is about (each gap once). This covers reads through
    /// `CheckCtx::norm` and through the check as a `NormSource`.
    pub(crate) fn note_norm(&self, code: &'static str, gap: Option<(NormGap, Option<Id>)>) {
        let mut reads = self.norm_reads.borrow_mut();
        reads.read.insert(code);
        if let Some(gap) = gap
            && !reads.gaps.contains(&gap)
        {
            reads.gaps.push(gap);
        }
    }

    /// Returns the Т11 findings for the gaps met by the rule that just ran, and checks that it read
    /// only the norms it declared (in debug builds, so the tests of every rule reject an undeclared
    /// read).
    ///
    /// `watched` holds the gaps noted by the [`crate::platform::ledger::norms::GapWatch`] of this
    /// run of the rule. The runner opens one around each run to catch a posting calculation that
    /// the rule called and that failed with «не задано».
    pub(crate) fn take_norm_gaps(
        &self,
        meta: &RuleMeta,
        watched: Vec<(String, NaiveDate)>,
    ) -> Result<Vec<Finding>> {
        let (mut gaps, read) = {
            let mut r = self.norm_reads.borrow_mut();
            (std::mem::take(&mut r.gaps), std::mem::take(&mut r.read))
        };
        if cfg!(debug_assertions)
            && let Some(code) = read.iter().find(|c| !meta.norms.iter().any(|n| n == *c))
        {
            return Err(crate::error::Error::internal(format!(
                "правило «{}» читає норму «{code}», не оголошену в його метаданих",
                meta.code
            )));
        }
        // Gaps that a posting calculation failed with (bypassing the check) give the same finding,
        // unless the check reported the gap itself.
        let app = self.read.app();
        for (code, date) in watched {
            let Some(def) = app.norm_def(&code) else {
                continue;
            };
            let gap = NormGap {
                code: def.code,
                label: def.label,
                date,
            };
            if !gaps.iter().any(|(g, _)| *g == gap) {
                gaps.push((gap, None));
            }
        }
        Ok(gaps
            .into_iter()
            .map(|(gap, doc)| {
                let f = gap_finding(&gap);
                match doc {
                    Some(d) => f.document(d),
                    None => f,
                }
            })
            .collect())
    }
}

/// The Т11 `NormPresent` finding of a gap, with the same text, key and figures for every rule: the
/// norm, the date and what to do.
pub fn gap_finding(gap: &NormGap) -> Finding {
    Finding::new(gap.text())
        .at(gap.date)
        .key(json!({"norm": gap.code, "date": gap.date}))
        .details(json!({"norm": gap.code, "date": gap.date, "label": gap.label}))
        .cause(format!(
            "У «Нормах законодавства» немає версії норми «{}», чинної на {}: правило не може \
             перевірити операції цієї дати",
            gap.label,
            kernel::format_date_ua(gap.date)
        ))
        .fix("Додайте версію норми з її підставою в «Нормах законодавства» і повторіть перевірку")
}
