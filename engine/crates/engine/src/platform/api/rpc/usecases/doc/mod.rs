//! `doc.*` — documents: journal, drafts, saving and posting, movements, history.

mod based_on_option_list;
mod copy;
mod get;
pub(crate) mod list;
mod mark_deleted;
mod movements_get;
mod new;
mod number_set;
mod post;
mod recalculate;
mod repost;
mod save;
mod unpost;
mod version_diff;
mod version_get;
mod version_list;
mod version_restore;

pub use based_on_option_list::{BasedOnOption, DocBasedOnOptionList};
pub use copy::{DocCopy, DocCopyInput};
pub use get::DocGet;
pub use list::{DocList, DocListInput, DocListOutput};
pub use mark_deleted::{DocMarkDeleted, DocMarkDeletedInput};
pub use movements_get::{DocGlRow, DocMovementsGet, DocRegisterMovements};
pub use new::{DocNew, DocNewInput};
pub use number_set::{DocNumberSet, DocNumberSetInput};
pub use post::DocPost;
pub use recalculate::{DocRecalcInput, DocRecalculate};
pub use repost::{DocRepost, DocRepostInput};
pub use save::{DocSave, DocSaveInput};
pub use unpost::DocUnpost;
pub use version_diff::{DocDiffInput, DocVersionDiff};
pub use version_get::{DocVersionGet, DocVersionInput};
pub use version_list::DocVersionList;
pub use version_restore::{DocRestoreVersionInput, DocVersionRestore};

use crate::app::CoreBuilder;
use crate::error::{Error, Result};
use kernel::Id;

crate::input! {
    /// `{id}` of a document.
    #[derive(Debug)]
    pub struct DocIdInput {
        id: ["required", "uuid"],
    }
}

/// Param labels of the document methods.
pub(crate) const LABELS: &[(&str, &str)] = &[
    ("type", "Вид документа"),
    ("id", "Документ"),
    ("choice", "Параметри вибору"),
    ("choiceAll", "Показати всі"),
    ("where", "Відбір за ключами пошуку"),
    ("party", "Сторона документа"),
    ("partyRole", "Роль сторони"),
    ("orderBy", "Сортування"),
    ("changed", "Змінені поля"),
    ("actions", "Команди рядків журналу"),
    ("sums", "Підсумки за видом, станом і валютою"),
];

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(DocList)
        .usecase(DocGet)
        .usecase(DocNew)
        .usecase(DocRecalculate)
        .usecase(DocSave)
        .usecase(DocPost)
        .usecase(DocUnpost)
        .usecase(DocMarkDeleted)
        .usecase(DocCopy)
        .usecase(DocMovementsGet)
        .usecase(DocBasedOnOptionList)
        .usecase(DocVersionList)
        .usecase(DocVersionGet)
        .usecase(DocVersionDiff)
        .usecase(DocVersionRestore)
        .job(DocRepost)
        .usecase(crate::platform::steps::usecases::JobStep)
        .usecase(crate::platform::steps::usecases::JobGet)
        .usecase(crate::platform::steps::usecases::JobList)
        .usecase(crate::platform::steps::usecases::JobCancel);
}

/// System documents (e.g. `month_closing`) are changed only by their modules (1006).
pub(crate) fn ensure_user_editable(
    ctx: &dyn crate::InteractiveReads,
    doc_type: &str,
) -> Result<()> {
    if let Some(meta) = ctx.app().document_meta(doc_type)
        && meta.system
    {
        return Err(Error::business(format!(
            "Документ «{}» є службовим і змінюється лише своїм модулем",
            meta.label
        )));
    }
    Ok(())
}

/// [`ensure_user_editable`] for a stored document.
pub(crate) fn ensure_user_editable_doc(ctx: &dyn crate::InteractiveReads, id: &Id) -> Result<()> {
    let doc = ctx.document(id)?;
    ensure_user_editable(ctx, &doc.doc_type)
}
