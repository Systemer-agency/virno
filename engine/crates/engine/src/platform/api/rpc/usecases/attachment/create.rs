//! `attachment.create {owner, files: [{name, content}]}` attaches files to a document or a catalog
//! item, checking every file (type, content, size) before storing any.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::attachments::{Attachment, MAX_FILES_PER_CALL, NewFile};
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::usecase::{Command, ErrorCode};

crate::input! {
    #[derive(Debug)]
    pub struct AttachmentCreateInput {
        owner: ["required", "uuid"],
        files: ["required", {"list_of_objects": {
            name: ["required", "string"],
            content: ["required", "string"],
        }}],
    }
}

/// The files added, in the order given.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentCreateOutput {
    pub items: Vec<Attachment>,
}

pub struct AttachmentCreate;

impl Command for AttachmentCreate {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "attachment.create";
    /// `EDIT` of the owner (a document or a catalog item) (the baseline).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::owner(
        crate::usecase::OwnerAction::Edit,
        crate::usecase::Target::Id("owner"),
    );
    const DESCRIPTION: &'static str = "Прикріпити файли до документа чи елемента довідника";
    const DETAILS: &'static str = super::DETAILS;
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const HINTS: &'static [(&'static str, &'static str)] = &[
        (
            "owner",
            "id документа або елемента довідника, тип якого має файли (`attachments` у meta.model)",
        ),
        ("files", "1–10 файлів: ім'я з розширенням і вміст у base64"),
    ];
    const ERRORS: &'static [ErrorCode] = &[
        ErrorCode::Validation,
        ErrorCode::NotFound,
        ErrorCode::Business,
    ];
    /// The journal keeps of the params the owner and, of the files, their names, sizes and
    /// hashes.
    const AUDIT_FILES: Option<(&'static [&'static str], &'static str)> =
        Some((&["owner"], "files"));
    type Input = AttachmentCreateInput;
    type Output = Vec<kernel::Id>;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<AttachmentCreateOutput>()
    }

    fn audit_title(&self, input: &Self::Input) -> Option<String> {
        match input.files.as_slice() {
            [one] => Some(format!(
                "Прикріплено файл «{}»",
                crate::attachments::clean_name(&one.name)
            )),
            many => Some(format!("Прикріплено файли ({})", many.len())),
        }
    }

    fn respond(&self, done: &Vec<kernel::Id>, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        let items = done
            .iter()
            .map(|id| super::attachment_info(ctx, id))
            .collect::<Result<Vec<_>>>()?;
        Ok(serde_json::to_value(AttachmentCreateOutput { items })?)
    }

    fn execute(
        &self,
        input: AttachmentCreateInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<Vec<kernel::Id>> {
        if input.files.is_empty() {
            return Err(Error::field("files", "Не вибрано жодного файлу"));
        }
        if input.files.len() > MAX_FILES_PER_CALL {
            return Err(Error::field(
                "files",
                format!("За один раз можна прикріпити не більше {MAX_FILES_PER_CALL} файлів"),
            ));
        }
        let files: Vec<NewFile> = input
            .files
            .into_iter()
            .map(|f| NewFile {
                name: f.name,
                content: f.content,
            })
            .collect();
        Ok(ctx
            .add_attachments(&input.owner, &files)?
            .into_iter()
            .map(|a| a.id)
            .collect())
    }
}
