//! `attachment.get {id}` returns one file with its content (base64), to view or save; a file marked
//! for deletion can be read too.

use base64::Engine as _;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::attachments::Attachment;
use crate::error::Result;
use crate::platform::api::openrpc::refs;
use crate::usecase::{ErrorCode, Query};

crate::input! {
    #[derive(Debug)]
    pub struct AttachmentGetInput {
        id: ["required", "uuid"],
    }
}

/// A file and its bytes.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentWithContent {
    #[serde(flatten)]
    pub file: Attachment,
    /// The file's bytes in base64.
    #[schemars(with = "refs::File")]
    pub content: String,
}

pub struct AttachmentGet;

impl Query for AttachmentGet {
    const NAME: &'static str = "attachment.get";
    /// `READ` on the file's owner (the baseline).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::owner(
        crate::usecase::OwnerAction::Read,
        crate::usecase::Target::Via("id", super::attachment_owner),
    );
    const DESCRIPTION: &'static str =
        "Файл, прикріплений до документа чи елемента довідника, з вмістом";
    const DETAILS: &'static str = super::DETAILS;
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = crate::usecase::Fast;
    type Input = AttachmentGetInput;
    type Output = AttachmentWithContent;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: AttachmentGetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<AttachmentWithContent> {
        let (file, bytes) = ctx.attachment(&input.id)?;
        Ok(AttachmentWithContent {
            file,
            content: base64::engine::general_purpose::STANDARD.encode(bytes),
        })
    }
}
