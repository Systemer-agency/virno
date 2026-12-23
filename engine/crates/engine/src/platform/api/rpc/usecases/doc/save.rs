//! `doc.save {doc, post?, timeSeq?}` — saves a document (numbering it on the first save) and posts
//! it with `post: true`; saving a posted document reposts it.
//!
//! A blank field that saving fills itself ([`crate::meta::FieldMeta::fill_on_save`]: the contract
//! of a trade or money document gets the counterparty's «Основний договір») is reported in the
//! answer's `choiceNotices: [{field, message}]`, as `doc.recalculate` reports its links.
//!
//! The `seq` sent by the client is never trusted: a document's position in the timeline changes
//! only through an explicit, validated `timeSeq`.

use serde_json::{Value, json};

use super::ensure_user_editable;
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::{Command, DocInput, InputCtx, Validate};

/// `{doc, post?, timeSeq?}`.
#[derive(Debug, Clone)]
pub struct DocSaveInput {
    pub doc: DocInput,
    pub post: bool,
    pub time_seq: Option<i64>,
}

fn extra() -> Value {
    json!({"post": "boolean", "timeSeq": "integer"})
}

impl Validate for DocSaveInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        let doc = DocInput::validate_with(data, ctx, &extra())?;
        let post = crate::fields::value::boolean("post", "Провести", doc.params.get("post"))?
            // saturate: an optional parameter: a save does not post unless asked
            .unwrap_or(false);
        let time_seq = doc.params.get("timeSeq").and_then(Value::as_i64);
        Ok(DocSaveInput {
            doc,
            post,
            time_seq,
        })
    }

    fn schema() -> Value {
        let mut schema = DocInput::schema();
        if let (Some(m), Value::Object(extra)) = (schema.as_object_mut(), extra()) {
            m.extend(extra);
        }
        schema
    }
}

pub struct DocSave;

impl Command for DocSave {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Ledger;
    /// The assistant tries out the document before the user saves or posts it, so a dry run is open
    /// to a read-only agent token.
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::ReadToken;
    const NAME: &'static str = "doc.save";
    /// `CREATE` of a new document, `EDIT` of a stored one, `POST` too with `post` or for a posted one (the baseline).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Edit,
        crate::usecase::Target::Body("doc"),
    )
    .rule(crate::usecase::Rule::Save {
        body: "doc",
        post: Some("post"),
    });
    const DESCRIPTION: &'static str = "Запис документа";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["doc.movements.get"],
        preview: Some("doc.recalculate"),
        ..crate::usecase::Workflow::NONE
    };
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Conflict,
        crate::usecase::ErrorCode::PeriodLocked,
        crate::usecase::ErrorCode::InsufficientStock,
        crate::usecase::ErrorCode::Business,
    ];
    type Input = DocSaveInput;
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
        input: DocSaveInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<crate::usecase::DocReceipt> {
        let (post, time_seq) = (input.post, input.time_seq);
        input.doc.run(ctx, |ctx, mut doc| {
            ensure_user_editable(&ctx.read(), &doc.doc_type)?;
            doc.seq = match time_seq {
                Some(seq) => ctx.check_time_seq(&doc.id, seq)?,
                // saturate: a new document has no sequence yet (0: the store gives it one)
                None => ctx.document_opt(&doc.id)?.map_or(0, |old| old.seq),
            };
            let (d, notices) = ctx.save_document_noticed(doc, post)?;
            // The fields that saving filled itself (the «Основний договір») are reported the way
            // `doc.recalculate` reports its links; the representation is built after the commit,
            // without the database writer.
            crate::usecase::DocReceipt::posted(ctx, &d, notices)
        })
    }
}
