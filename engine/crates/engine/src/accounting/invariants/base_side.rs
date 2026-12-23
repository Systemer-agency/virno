//! `engine.base_side_consistent`: a posted document entered «на підставі» has the same side as its
//! base. The rule reads the whole database with the same declaration
//! ([`crate::meta::DocumentTypeMeta::base_side`]) that saving checks
//! ([`crate::platform::meta::base_side::errors`]). Saving rejects a new violation, so a finding is
//! a document saved before the rule existed (0.13.x) or written bypassing the API: the reference to
//! the base drives its accounting (which act's debt it pays off, the VAT rate of an advance, which
//! first event a tax invoice covers) although the side is a different one, and the analytic
//! accounts no longer equal the synthetic ones (Закон № 996-XIV ст. 9 ч. 3).

use kernel::Id;
use serde::Serialize;

use super::links::value;

use super::REDACTION_996;
use crate::document::{DocFilter, DocStatus};
use crate::error::Result;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

/// The code of `engine.base_side_consistent`.
pub const BASE_SIDE_CONSISTENT: &str = "engine.base_side_consistent";

/// `engine.base_side_consistent`.
pub struct BaseSideConsistent;

impl Invariant for BaseSideConsistent {
    fn code(&self) -> &str {
        BASE_SIDE_CONSISTENT
    }

    fn label(&self) -> &str {
        "Сторона документа, введеного на підставі, — та сама, що в документа-підстави"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 1, ч. 3 (первинний документ — підстава запису; аналітика тотожна синтетиці); Положення № 88 п. 4.8, 4.9 (помилку виправляють сторно й новим документом)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3", y, m, d))
            .also(Basis::verified(
                "Положення № 88",
                "п. 4.8, 4.9",
                2026,
                10,
                30,
            ))
            .area("document")
            .level(Level::L3)
            // Saving rejects a violation (1001), so a finding means that the database was changed
            // directly or the program has a defect; the rule stays as a guard.
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since("0.13.1")
            .cost(Cost::PerOrgPeriod)
            .violation_scenario(
                "payroll/a-payment-of-an-act-made-out-to-another-employee-is-reported",
            )
            .violation_scenario("vat/a-tax-invoice-of-another-buyer-than-its-sale-is-reported")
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
            .filter(|m| !m.base_sides.is_empty())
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
        for doc in docs.iter().filter(|d| d.based_on.is_some()) {
            let Some(meta) = app.document_meta(&doc.doc_type) else {
                continue;
            };
            let errors = crate::platform::meta::base_side::errors(&ctx.read, meta, doc)?;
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
                        .cause("Документ прив'язано до документа-підстави іншої сторони: облік читає підставу (борг за актом, ставку ПДВ рахунку, першу подію), а розрахунки ведуться з іншою особою")
                        .fix("Скасуйте проведення документа (або позначте на вилучення) і введіть документ для іншої сторони окремо, без підстави")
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

/// The key of a finding of `engine.base_side_consistent`: the document and its field.
#[derive(Serialize)]
struct FieldKey<'a> {
    document: Id,
    field: &'a str,
}

/// The details of an `engine.base_side_consistent` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BaseFigures<'a> {
    doc_type: &'a str,
    field: &'a str,
    based_on: Option<Id>,
}
