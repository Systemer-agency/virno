//! `engine.base_date_not_before`: a posted document that consumes what its base accrued (a payment
//! of an act or an accrual, a return of a sale, an adjustment of a tax invoice) is not dated before
//! the base, nor before a document that its reference field or row consumes. The rule reads the
//! whole database with the same declaration ([`crate::meta::DocumentTypeMeta::base_date`]) that
//! saving checks ([`crate::platform::meta::base_date::errors`]). Saving rejects a new violation, so
//! a finding is a document saved before the rule existed or written bypassing the API: before the
//! date of the base there is nothing to consume, the document records an operation that did not
//! take place (Закон № 996-XIV ст. 1, ст. 9 ч. 1, 5), and what it consumed of the base is not
//! counted as consumed (an act paid twice).

use kernel::Id;
use serde::Serialize;

use super::links::value;

use super::REDACTION_996;
use crate::document::{DocFilter, DocStatus};
use crate::error::Result;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use crate::platform::meta::base_date::BaseDateKind;

/// The code of `engine.base_date_not_before`.
pub const BASE_DATE_NOT_BEFORE: &str = "engine.base_date_not_before";

/// `engine.base_date_not_before`.
pub struct BaseDateNotBefore;

impl Invariant for BaseDateNotBefore {
    fn code(&self) -> &str {
        BASE_DATE_NOT_BEFORE
    }

    fn label(&self) -> &str {
        "Документ, що витрачає нараховане підставою, не датований раніше за документ-підставу"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 1 (первинний документ містить відомості про господарську операцію), ст. 9 ч. 1, ч. 5 (операцію відображають у періоді, коли її здійснено)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Закон № 996-XIV",
                "ст. 9 ч. 1, ч. 5",
                y,
                m,
                d,
            ))
            .area("document")
            .level(Level::L3)
            // Saving rejects a violation (1001), so a finding means that the database was changed
            // directly or the program has a defect; the rule stays as a guard.
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since("0.13.1")
            .cost(Cost::PerOrgPeriod)
            .violation_scenario("payroll/a-payment-dated-before-its-act-is-reported")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let app = ctx.read.app();
        let types: Vec<String> = app
            .document_metas()
            .filter(|m| {
                m.base_dates
                    .iter()
                    .any(|d| d.kind == BaseDateKind::Consumes)
            })
            .map(|m| m.code.clone())
            .collect();
        if types.is_empty() {
            return Ok(());
        }
        let docs = ctx.read.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(types),
            status: Some(DocStatus::Posted),
            from: area.from,
            to: area.to,
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        for doc in &docs {
            let Some(meta) = app.document_meta(&doc.doc_type) else {
                continue;
            };
            let errors = crate::platform::meta::base_date::errors(&ctx.read, meta, doc)?;
            if errors.is_empty() {
                continue;
            }
            let title = ctx
                .read
                .document_title(&doc.id)?
                .unwrap_or_else(|| doc.number.clone());
            for e in errors {
                out.push(
                    Finding::new(format!("{title}: {}", e.message))
                        .document(doc.id)
                        .key(value(&FieldKey {
                            document: doc.id,
                            field: &e.field,
                        }))
                        .cause("Документ, що витрачає нараховане підставою (виплата за актом чи нарахуванням, повернення, коригування), датовано раніше за підставу: на його дату витрачати ще нічого, а залишок підстави (до виплати, до повернення) його не бачить")
                        .fix("Скасуйте проведення документа і введіть його датою, не ранішою за підставу; гроші, видані до підстави, — аванс без підстави")
                        .details(value(&BaseFigures {
                            doc_type: &doc.doc_type,
                            field: &e.field,
                            based_on: doc.based_on,
                        })),
                );
            }
        }
        Ok(())
    }
}

/// The key of a finding of `engine.base_date_not_before`: the document and its field.
#[derive(Serialize)]
struct FieldKey<'a> {
    document: Id,
    field: &'a str,
}

/// The details of an `engine.base_date_not_before` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BaseFigures<'a> {
    doc_type: &'a str,
    field: &'a str,
    based_on: Option<Id>,
}
