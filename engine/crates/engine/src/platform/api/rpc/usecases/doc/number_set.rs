//! `doc.number.set {id, number, expectedVersion}` — «Змінити номер»: the form shows «Внутрішній №»
//! read-only, and this explicit command changes it, for a paper original made before the document
//! was entered (a receipt cash order registered in the journal КО-3). The journal of changes
//! records it as a new version of the document. The number is unique within the type, the
//! organization and the year; a posted document is reposted, a closed period gives 1002, a stale
//! form gives 1005.

use crate::usecase::Consent;
use serde_json::Value;

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct DocNumberSetInput {
        id: ["required", "uuid"],
        number: ["trim", "required", "string", {"max_length": 40}],
        expectedVersion: ["required", "positive_integer"],
    }
}

pub struct DocNumberSet;

impl Command for DocNumberSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Ledger;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "doc.number.set";
    /// `EDIT`, plus `POST` for a posted document, because it is reposted: the rights for changing
    /// the document.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Edit,
        crate::usecase::Target::Id("id"),
    )
    .rule(crate::usecase::Rule::Repost);
    const DESCRIPTION: &'static str = "Новий внутрішній № документа";
    const DETAILS: &'static str = "Номер унікальний у межах виду документа, організації й року. Проведений документ перепроводиться; зміну записує журнал змін як нову версію.";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("id", "Документ"),
        ("number", crate::meta::NUMBER_LABEL),
        ("expectedVersion", "Версія у формі"),
    ];
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Document);
    const CONSENT: Consent =
        Consent::Ask("Змінити внутрішній № документа (зміну буде записано в журнал змін)");
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Conflict,
        crate::usecase::ErrorCode::PeriodLocked,
        crate::usecase::ErrorCode::InsufficientStock,
        crate::usecase::ErrorCode::Business,
    ];
    type Input = DocNumberSetInput;
    type Output = crate::usecase::DocReceipt;

    /// The `Document` envelope of the OpenRPC document.
    fn result_schema() -> Option<serde_json::Value> {
        crate::platform::api::openrpc::result_component("Document")
    }

    fn respond(
        &self,
        done: &crate::usecase::DocReceipt,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Value> {
        done.respond(ctx)
    }

    fn execute(
        &self,
        input: DocNumberSetInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<crate::usecase::DocReceipt> {
        super::ensure_user_editable_doc(ctx, &input.id)?;
        let doc = ctx.set_document_number(&input.id, &input.number, input.expected_version)?;
        // built after the commit
        crate::usecase::DocReceipt::posted(ctx, &doc, Vec::new())
    }
}
