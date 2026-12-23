//! `attachment.list {owner}` returns the files of a document or a catalog item; a document lists
//! the files of its contract after its own (`source`, «з договору»).

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::attachments::{Attachment, Limits, Owner};
use crate::error::Result;
use crate::usecase::{ErrorCode, Query};

crate::input! {
    #[derive(Debug)]
    pub struct AttachmentListInput {
        owner: ["required", "uuid"],
    }
}

/// An object's files and what may be added.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentListOutput {
    pub owner: Owner,
    /// The object's own files in the order they were added, marked ones included, then the files of
    /// the objects the document references (`source`).
    pub items: Vec<Attachment>,
    pub limits: Limits,
    /// Whether files can be added now.
    pub addable: bool,
    /// Why they cannot (the object is marked for deletion).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub add_hint: Option<String>,
}

pub struct AttachmentList;

impl Query for AttachmentList {
    const NAME: &'static str = "attachment.list";
    /// `READ` of the owner (the baseline).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::owner(
        crate::usecase::OwnerAction::Read,
        crate::usecase::Target::Id("owner"),
    );
    const DESCRIPTION: &'static str =
        "Файли документа чи елемента довідника (для документа — і файли його договору)";
    const DETAILS: &'static str = super::DETAILS;
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    type Speed = crate::usecase::Fast;
    type Input = AttachmentListInput;
    type Output = AttachmentListOutput;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: AttachmentListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<AttachmentListOutput> {
        let owner = ctx.attachment_owner(&input.owner)?;
        // A document's contract files are listed only for a caller who may read the contract (the
        // files may hold personal data: «право об'єкта-власника»).
        let view = ctx.access();
        let items = ctx
            .attachments_of(&owner)?
            .into_iter()
            .filter(|a| {
                a.source.as_ref().is_none_or(|s| {
                    view.can_code(&crate::platform::access::PermCode::catalog(
                        &s.type_code,
                        crate::platform::access::CatAction::Read,
                    ))
                })
            })
            .collect();
        let add_hint = owner
            .deletion_mark
            .then(|| "Об'єкт позначено на вилучення: файли до нього не прикріплюються".to_string());
        Ok(AttachmentListOutput {
            addable: add_hint.is_none(),
            add_hint,
            limits: ctx.attachment_limits()?,
            items,
            owner,
        })
    }
}
