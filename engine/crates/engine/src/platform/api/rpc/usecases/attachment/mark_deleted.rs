//! `attachment.markDeleted {id, mark}` sets or clears a file's deletion mark. The file and its
//! bytes stay in the database (a file of a posted document is part of the primary document).

use crate::usecase::Consent;
use serde_json::Value;

use crate::attachments::Attachment;
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::{Command, ErrorCode};

crate::input! {
    #[derive(Debug)]
    pub struct AttachmentMarkDeletedInput {
        id: ["required", "uuid"],
        mark: ["required", "boolean"],
    }
}

pub struct AttachmentMarkDeleted;

impl Command for AttachmentMarkDeleted {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "attachment.markDeleted";
    /// `EDIT` on the file's owner (the baseline).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::owner(
        crate::usecase::OwnerAction::Edit,
        crate::usecase::Target::Via("id", super::attachment_owner),
    );
    const DESCRIPTION: &'static str = "Позначка на вилучення файлу (файл лишається в базі)";
    const DETAILS: &'static str = super::DETAILS;
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    const CONSENT: Consent = Consent::Ask("Позначити файл на вилучення");
    type Input = AttachmentMarkDeletedInput;
    type Output = kernel::Id;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Attachment>()
    }

    fn respond(
        &self,
        done: &kernel::Id,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(super::attachment_info(ctx, done)?)?)
    }

    fn execute(
        &self,
        input: AttachmentMarkDeletedInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<kernel::Id> {
        ctx.mark_attachment_deleted(&input.id, input.mark)
            .map(|a| a.id)
    }
}
