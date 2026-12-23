//! `attachment.*`: files attached to documents and catalog items (the service
//! [`crate::platform::attachments`]), such as scans of a contract or of a primary document. Files
//! are marked for deletion but never removed: a file of a posted document stays in the database.
//!
//! The files may hold personal data (a passport of a person in a contract); an agent token reads
//! them as the user who issued it does.

mod create;
mod get;
mod list;
mod mark_deleted;

pub use create::{AttachmentCreate, AttachmentCreateInput, AttachmentCreateOutput};
pub use get::{AttachmentGet, AttachmentGetInput, AttachmentWithContent};
pub use list::{AttachmentList, AttachmentListInput, AttachmentListOutput};
pub use mark_deleted::{AttachmentMarkDeleted, AttachmentMarkDeletedInput};

use crate::app::CoreBuilder;

/// Param labels of the `attachment.*` methods.
pub(crate) const LABELS: &[(&str, &str)] = &[
    ("owner", "Документ або елемент довідника"),
    ("files", "Файли"),
    ("files.name", "Ім'я файлу"),
    ("files.content", "Вміст файлу"),
    ("id", "Файл"),
    ("mark", "Позначка на вилучення"),
];

/// The common details of the methods: what is kept and what is allowed.
pub(crate) const DETAILS: &str = "Файли зберігаються в базі (і в кожній її резервній копії) разом з іменем, типом, розміром, SHA-256, автором і часом додавання. Файл не видаляється фізично, лише позначається на вилучення: документи зберігаються протягом встановленого строку, не менше трьох років (ч. 3 ст. 8 Закону № 996-XIV), електронні — не менше, ніж паперові (п. 6.4 Положення № 88). Дозволено PDF, зображення, документи Word / Excel / ODF / RTF, текст, CSV, XML і підписи КЕП (p7s, asice, asics); вміст має відповідати розширенню. Найбільший розмір одного файлу — налаштування програми `attachment.max_kb` (типово 20 МБ, не більше 23 МБ; settings.set). Файли можуть містити персональні дані: токен агента читає їх, як людина, що його видала.";

/// File `id` without its bytes, as its owner's list shows it: the response of a command that added
/// or marked it, read after the commit.
pub(crate) fn attachment_info(
    ctx: &dyn crate::InteractiveReads,
    id: &kernel::Id,
) -> crate::error::Result<crate::attachments::Attachment> {
    // `attachment_owner` takes the id of the owner (a document, a catalog item), not of a file:
    // the file is read by its own id
    Ok(ctx.attachment(id)?.0)
}

/// The owner of file `id` (`Target::Via` of `attachment.get` / `markDeleted`): the kind and type
/// stored in the file row; `None` if there is no such file (the method returns 1004).
pub(crate) fn attachment_owner(
    ctx: &crate::ctx::ReadCtx<'_>,
    id: &str,
) -> crate::error::Result<Option<crate::usecase::ObjectRef>> {
    use crate::usecase::ObjectRef;
    let Ok(id) = kernel::Id::parse(id) else {
        return Ok(None);
    };
    let row: Option<(String, String)> = rusqlite::OptionalExtension::optional(
        ctx.conn()
            .prepare_cached(
                "SELECT owner_kind, owner_type FROM pri_core_attachments WHERE id = ?1",
            )?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?))),
    )?;
    Ok(row.map(|(kind, owner_type)| {
        if kind == crate::attachments::OwnerKind::Document.code() {
            ObjectRef::Document(owner_type)
        } else {
            ObjectRef::Catalog(owner_type)
        }
    }))
}

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(AttachmentList)
        .usecase(AttachmentGet)
        .usecase(AttachmentCreate)
        .usecase(AttachmentMarkDeleted);
}
