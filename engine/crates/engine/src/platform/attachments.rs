//! Files attached to documents and catalog items («Файли»): a scan of a signed contract or of a
//! primary document, a КЕП signature.
//!
//! * **Owner**: a document or a catalog item of a type that declares
//!   [`AttachmentsMeta`](crate::meta::AttachmentsMeta) (`CatalogTypeMeta::attachments`,
//!   `DocumentTypeMeta::attachments`). A catalog type with `in_documents` («з договору») shows its
//!   files in every document whose header references the item: `App::build` ([`resolve`]) gives
//!   those document types attachments and names the fields (`fromFields`).
//! * **Storage**: two core tables, `pri_core_attachments` (a file's name, MIME type, size and
//!   SHA-256, who added it and when, the deletion mark) and `pri_core_attachment_contents` (its
//!   bytes in a `BLOB`, one row per file). Only [`ReadCtx::attachment`] reads the bytes; a list of
//!   files and all other queries never touch them, so a database with many scans lists them as fast
//!   as an empty one (a large `BLOB` in the middle of a row would make SQLite walk its overflow
//!   pages to reach the columns after it). Only this module writes the tables
//!   ([`crate::platform::write_guard`]); the SQL is standard (PostgreSQL later).
//! * **No physical deletion.** A file is marked for deletion and stays in the database (with its
//!   bytes, in every backup); the trigger `pri_core_attachments__trg_no_delete` rejects a `DELETE`.
//!   A file of a posted document is part of its primary record, and «проведене не видаляється
//!   фізично» («Дані»): documents and registers are kept for the set term, at least three years
//!   (ст. 8 ч. 3 Закону № 996-XIV), and e-documents at least as long as paper ones (п. 6.4
//!   Положення № 88). The bytes, name and hash of a stored file never change (triggers
//!   `pri_core_attachments__trg_content_fixed`, `pri_core_attachment_contents__trg_fixed`,
//!   `pri_core_attachment_contents__trg_no_delete`).
//! * **Limits**: the size of one file is limited by the program setting [`MAX_KB`]
//!   (`attachment.max_kb`, 20 MB by default; the program's own choice, not a legal norm, so it is
//!   not among the norms), never above [`REQUEST_CAP_BYTES`] (the size of a server request, 32 MB
//!   with base64). The types are an allowlist of extensions ([`FILE_TYPES`]): PDF, images, office
//!   documents, text, XML and КЕП containers; the content must match the extension (its signature),
//!   so a program renamed to `.pdf` is rejected. Files are not scanned for viruses.
//! * **Change journal**: every addition and every mark is a record of the owner (`ATTACH_FILE`,
//!   `DETACH_FILE`, `RESTORE_FILE`) with the name, the size and the hash; the params of
//!   `attachment.create` keep only the names, sizes and hashes of the files (`Command::AUDIT_FILES`
//!   of `attachment.create`).

use base64::Engine as _;
use kernel::Id;
use rusqlite::{OptionalExtension, params};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::app::{AppBuilder, CoreBuilder};
use crate::audit::AuditEntry;
use crate::audit::diff::{UserRef, user_ref};
use crate::ctx::{ReadCtx, WriteCtx, now_ts};
use crate::error::{Error, FieldError, Result};
use crate::fields::Fields;
use crate::meta::AttachmentsMeta;
use crate::platform::api::openrpc::refs;
use crate::platform::settings::{Setting, SettingDef, about, bounds};

// The file tables, `pri_core_attachments` (what a file is) and `pri_core_attachment_contents` (its
// bytes), belong to the core's base schema (`platform::schema`). Files are never physically deleted
// or changed (triggers), and only the platform writes these tables.

/// The largest file that one server request carries: a 32 MB request (`server::MAX_BODY_BYTES`)
/// holds 24 MB of bytes in base64, and 23 MB leaves room for the JSON.
pub const REQUEST_CAP_BYTES: u64 = 23 * 1024 * 1024;

/// Program setting: the maximum size of one attached file, in KB; 20 MB by default, up to
/// [`REQUEST_CAP_BYTES`] (what one request carries). It is the program's own choice: no law sets
/// the size of a scan.
pub const MAX_KB: Setting<u32> = Setting::kilobytes(
    about(
        "attachment.max_kb",
        "Найбільший розмір файлу, КБ",
        "Найбільший розмір одного файлу, що прикріплюється до документа чи елемента довідника, у кілобайтах: 20480 — 20 МБ; більший файл не приймається",
    ),
    20_480,
    bounds(1, 23_552),
);
/// Files of one `attachment.create`.
pub const MAX_FILES_PER_CALL: usize = 10;
/// The maximum length of a file name.
pub const MAX_NAME_CHARS: usize = 200;

/// The file settings ([`MAX_KB`]).
const SETTING_DEFS: &[SettingDef] = &[MAX_KB.def()];

/// How the content of a file of a type starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signature {
    /// `%PDF-`.
    Pdf,
    Png,
    Jpeg,
    Gif,
    Webp,
    Tiff,
    Bmp,
    /// A ZIP container: `docx`, `xlsx`, `odt`, `asice`…
    Zip,
    /// An OLE compound file: `doc`, `xls`, `ppt`.
    Ole,
    Rtf,
    /// UTF-8 or windows-1251 text without NUL bytes.
    Text,
    /// A CMS signature (`p7s`): DER (`0x30`) or PEM.
    Cms,
}

impl Signature {
    fn matches(self, b: &[u8]) -> bool {
        match self {
            Signature::Pdf => b.starts_with(b"%PDF-"),
            Signature::Png => b.starts_with(b"\x89PNG\r\n\x1a\n"),
            Signature::Jpeg => b.starts_with(&[0xFF, 0xD8, 0xFF]),
            Signature::Gif => b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a"),
            Signature::Webp => b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP",
            Signature::Tiff => b.starts_with(b"II*\0") || b.starts_with(b"MM\0*"),
            Signature::Bmp => b.starts_with(b"BM"),
            Signature::Zip => b.starts_with(b"PK\x03\x04"),
            Signature::Ole => b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]),
            Signature::Rtf => b.starts_with(b"{\\rtf"),
            Signature::Text => !b.contains(&0),
            Signature::Cms => b.first() == Some(&0x30) || b.starts_with(b"-----BEGIN"),
        }
    }
}

/// An allowed file type: the extension, the MIME type, how the content starts and the name of the
/// type in messages.
#[derive(Debug, Clone, Copy)]
pub struct FileType {
    pub ext: &'static str,
    pub mime: &'static str,
    pub signature: Signature,
    pub label: &'static str,
}

const fn ft(
    ext: &'static str,
    mime: &'static str,
    signature: Signature,
    label: &'static str,
) -> FileType {
    FileType {
        ext,
        mime,
        signature,
        label,
    }
}

/// The allowed types: scans (PDF, images), office documents, text and XML, КЕП containers (a
/// contract signed in «Дія» or M.E.Doc with a qualified electronic signature, Закон № 2155-VIII
/// «Про електронну ідентифікацію та електронні довірчі послуги»).
pub const FILE_TYPES: &[FileType] = &[
    ft("pdf", "application/pdf", Signature::Pdf, "PDF"),
    ft("png", "image/png", Signature::Png, "зображення PNG"),
    ft("jpg", "image/jpeg", Signature::Jpeg, "зображення JPEG"),
    ft("jpeg", "image/jpeg", Signature::Jpeg, "зображення JPEG"),
    ft("gif", "image/gif", Signature::Gif, "зображення GIF"),
    ft("webp", "image/webp", Signature::Webp, "зображення WebP"),
    ft("tif", "image/tiff", Signature::Tiff, "зображення TIFF"),
    ft("tiff", "image/tiff", Signature::Tiff, "зображення TIFF"),
    ft("bmp", "image/bmp", Signature::Bmp, "зображення BMP"),
    ft("doc", "application/msword", Signature::Ole, "документ Word"),
    ft(
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Signature::Zip,
        "документ Word",
    ),
    ft(
        "xls",
        "application/vnd.ms-excel",
        Signature::Ole,
        "таблиця Excel",
    ),
    ft(
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Signature::Zip,
        "таблиця Excel",
    ),
    ft(
        "ppt",
        "application/vnd.ms-powerpoint",
        Signature::Ole,
        "презентація PowerPoint",
    ),
    ft(
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        Signature::Zip,
        "презентація PowerPoint",
    ),
    ft(
        "odt",
        "application/vnd.oasis.opendocument.text",
        Signature::Zip,
        "документ ODF",
    ),
    ft(
        "ods",
        "application/vnd.oasis.opendocument.spreadsheet",
        Signature::Zip,
        "таблиця ODF",
    ),
    ft("rtf", "application/rtf", Signature::Rtf, "документ RTF"),
    ft("txt", "text/plain", Signature::Text, "текст"),
    ft("csv", "text/csv", Signature::Text, "таблиця CSV"),
    ft("xml", "application/xml", Signature::Text, "XML"),
    ft(
        "p7s",
        "application/pkcs7-signature",
        Signature::Cms,
        "підпис КЕП",
    ),
    ft(
        "asice",
        "application/vnd.etsi.asic-e+zip",
        Signature::Zip,
        "контейнер КЕП ASiC-E",
    ),
    ft(
        "asics",
        "application/vnd.etsi.asic-s+zip",
        Signature::Zip,
        "контейнер КЕП ASiC-S",
    ),
];

/// The type of a file, by the extension of its name.
pub fn file_type_of(name: &str) -> Option<&'static FileType> {
    let (_, ext) = name.rsplit_once('.')?;
    let ext = ext.to_lowercase();
    FILE_TYPES.iter().find(|t| t.ext == ext)
}

/// A file name as it is stored: the last part of a path (`C:\Скани\договір.pdf` → `договір.pdf`),
/// without control characters or invisible text-direction marks (`U+202E` would show
/// `рахунок\u{202E}fdp.exe` as `рахунокexe.pdf`), with the characters Windows does not allow in a
/// name (`< > : " | ? *`) replaced by `_`, and without spaces and dots at the end (Windows drops
/// them). The client never passes a name to a shell: the temporary copy it opens is
/// `<id>.<extension>`.
pub fn clean_name(name: &str) -> String {
    // saturate: a name without a path is the name itself
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    last.chars()
        .filter(|c| !c.is_control() && !is_invisible_mark(*c))
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .trim_end_matches(['.', ' '])
        .to_string()
}

/// The format characters that change the direction or the joining of text without being seen.
fn is_invisible_mark(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}'
    )
}

/// `1,5 МБ`, `120 КБ`, `900 Б`.
pub fn size_label(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * 1024;
    if bytes >= MB {
        let tenths = (bytes * 10 + MB / 2) / MB;
        if tenths.is_multiple_of(10) {
            format!("{} МБ", tenths / 10)
        } else {
            format!("{},{} МБ", tenths / 10, tenths % 10)
        }
    } else if bytes >= KB {
        format!("{} КБ", (bytes + KB / 2) / KB)
    } else {
        format!("{bytes} Б")
    }
}

/// What owns files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema, crate::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "AttachmentOwnerKind")]
pub enum OwnerKind {
    #[value(code = "DOCUMENT")]
    Document,
    #[value(code = "CATALOG_ITEM")]
    CatalogItem,
}

impl OwnerKind {
    /// The entity kind in the change journal.
    fn entity(self) -> crate::audit::EntityKind {
        match self {
            OwnerKind::Document => crate::audit::AuditEntity::Document.into(),
            OwnerKind::CatalogItem => crate::audit::AuditEntity::Catalog.into(),
        }
    }
}

/// A document or a catalog item that keeps files.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AttachmentOwner")]
pub struct Owner {
    pub kind: OwnerKind,
    /// The document or catalog type.
    #[serde(rename = "type")]
    pub type_code: String,
    pub id: Id,
    /// «Договір: Договір № 15» or «Реалізація РН-000001 від 12.11.2026».
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org: Option<Id>,
    /// A posted document: its files are a part of the primary record.
    pub posted: bool,
    pub deletion_mark: bool,
    #[serde(skip)]
    pub meta: AttachmentsMeta,
}

/// The source of a file of another object that is shown with the owner: the contract of the
/// document.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AttachmentSource")]
pub struct Source {
    /// The header field of the document that references the object.
    pub field: String,
    pub field_label: String,
    /// The catalog type of the object.
    #[serde(rename = "type")]
    pub type_code: String,
    pub id: Id,
    /// The name of the object.
    pub name: String,
    /// «з договору» (`AttachmentsMeta::in_documents` of the catalog).
    pub label: String,
}

/// A file attached to an object (without its bytes).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "Attachment")]
pub struct Attachment {
    pub id: Id,
    pub owner_kind: OwnerKind,
    pub owner_type: String,
    pub owner_id: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org: Option<Id>,
    /// The file name with its extension.
    pub name: String,
    /// The MIME type given by the extension (`application/pdf`, `image/jpeg`).
    pub mime: String,
    /// Bytes.
    pub size: u64,
    /// `1,5 МБ`.
    pub size_label: String,
    /// SHA-256 of the bytes, hex.
    pub sha256: String,
    #[schemars(with = "refs::Timestamp")]
    pub created_at: String,
    pub created_by: UserRef,
    pub deletion_mark: bool,
    /// When and by whom the current mark was set or cleared.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<refs::Timestamp>")]
    pub marked_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marked_by: Option<UserRef>,
    /// Present for a file of another object shown with this one (the contract of a document); it is
    /// changed through that object (`attachment.markDeleted` of the contract's file).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
}

/// What may be attached (for the file chooser of the client and the messages).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AttachmentLimits")]
pub struct Limits {
    /// The maximum size of one file, bytes.
    pub max_bytes: u64,
    pub max_label: String,
    /// The allowed extensions without the dot (`pdf`, `jpg`, …).
    pub extensions: Vec<String>,
    /// Files in one `attachment.create`.
    pub max_files: usize,
}

const COLS: &str = "id, owner_kind, owner_type, owner_id, org_id, file_name, mime, size, sha256, \
                    created_at, created_by, deletion_mark, marked_at, marked_by";

struct Row {
    id: Id,
    owner_kind: String,
    owner_type: String,
    owner_id: Id,
    org: Option<Id>,
    name: String,
    mime: String,
    size: i64,
    sha256: String,
    created_at: String,
    created_by: Id,
    deletion_mark: bool,
    marked_at: Option<String>,
    marked_by: Option<Id>,
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        owner_kind: r.get(1)?,
        owner_type: r.get(2)?,
        owner_id: r.get(3)?,
        org: r.get(4)?,
        name: r.get(5)?,
        mime: r.get(6)?,
        size: r.get(7)?,
        sha256: r.get(8)?,
        created_at: r.get(9)?,
        created_by: r.get(10)?,
        deletion_mark: r.get(11)?,
        marked_at: r.get(12)?,
        marked_by: r.get(13)?,
    })
}

fn not_found(id: &Id) -> Error {
    Error::not_found("attachment", id, "Файл не знайдено")
}

impl ReadCtx<'_> {
    /// The document or catalog item `id` as an owner of files. Errors: 1004 if there is no such
    /// object, 1006 if its type keeps no files.
    pub fn attachment_owner(&self, id: &Id) -> Result<Owner> {
        if let Some(doc) = self.document_opt(id)? {
            let meta = self.app().document_meta(&doc.doc_type);
            let Some(files) = meta.and_then(|m| m.attachments.clone()) else {
                return Err(Error::business(format!(
                    "До документів виду «{}» файли не прикріплюються",
                    // saturate: a type without metadata is named by its code in the message
                    meta.map_or(doc.doc_type.as_str(), |m| m.label.as_str())
                )));
            };
            return Ok(Owner {
                kind: OwnerKind::Document,
                label: self.document_label(&doc),
                type_code: doc.doc_type.clone(),
                id: doc.id,
                org: Some(doc.org),
                posted: doc.status == crate::document::DocStatus::Posted,
                deletion_mark: doc.deletion_mark,
                meta: files,
            });
        }
        if let Some(item) = self.catalog_item_opt(id)? {
            let meta = self.app().catalog_meta(&item.catalog_type);
            let Some(files) = meta.and_then(|m| m.attachments.clone()) else {
                return Err(Error::business(format!(
                    "До елементів довідника «{}» файли не прикріплюються",
                    // saturate: a catalog without metadata is named by its code in the message
                    meta.map_or(item.catalog_type.as_str(), |m| m.label_plural.as_str())
                )));
            };
            let org = if item.catalog_type == "organization" {
                Some(item.id)
            } else {
                item.org
            };
            return Ok(Owner {
                kind: OwnerKind::CatalogItem,
                label: self.catalog_label(&item),
                type_code: item.catalog_type.clone(),
                id: item.id,
                org,
                posted: false,
                deletion_mark: item.deletion_mark,
                meta: files,
            });
        }
        Err(Error::not_found(
            "object",
            id,
            "Документ або елемент довідника не знайдено",
        ))
    }

    /// The limits: the size of the setting [`MAX_KB`], the types, the files of a call.
    pub fn attachment_limits(&self) -> Result<Limits> {
        let max_bytes = u64::from(MAX_KB.get(self)?)
            .saturating_mul(1024)
            .clamp(1, REQUEST_CAP_BYTES);
        Ok(Limits {
            max_bytes,
            max_label: size_label(max_bytes),
            extensions: FILE_TYPES.iter().map(|t| t.ext.to_string()).collect(),
            max_files: MAX_FILES_PER_CALL,
        })
    }

    fn attachment_of(&self, r: Row, source: Option<Source>) -> Result<Attachment> {
        // The size is written from the length of the stored bytes, so a negative one means a
        // corrupted database.
        let size = u64::try_from(r.size).map_err(|_| {
            Error::internal(format!("Вкладення {}: від'ємний розмір {}", r.id, r.size))
        })?;
        Ok(Attachment {
            id: r.id,
            owner_kind: OwnerKind::parse(&r.owner_kind).ok_or_else(|| {
                Error::internal(format!(
                    "Вкладення {}: невідомий власник «{}»",
                    r.id, r.owner_kind
                ))
            })?,
            owner_type: r.owner_type,
            owner_id: r.owner_id,
            org: r.org,
            name: r.name,
            mime: r.mime,
            size,
            size_label: size_label(size),
            sha256: r.sha256,
            created_at: r.created_at,
            created_by: user_ref(self, Some(&r.created_by))?,
            deletion_mark: r.deletion_mark,
            marked_at: r.marked_at,
            marked_by: match r.marked_by {
                Some(u) => Some(user_ref(self, Some(&u))?),
                None => None,
            },
            source,
        })
    }

    fn attachment_rows(&self, owner: &Id) -> Result<Vec<Row>> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {COLS} FROM pri_core_attachments WHERE owner_id = ?1 ORDER BY created_at, id"
        ))?;
        let rows = stmt.query_map([owner], row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// The files of an object in the order they were added, including marked ones. For a document
    /// they are followed by the files of the objects its header references whose catalog shows them
    /// in documents (`source`: the contract).
    pub fn attachments_of(&self, owner: &Owner) -> Result<Vec<Attachment>> {
        let mut out = Vec::new();
        for r in self.attachment_rows(&owner.id)? {
            out.push(self.attachment_of(r, None)?);
        }
        if owner.kind == OwnerKind::Document && !owner.meta.from_fields.is_empty() {
            let doc = self
                .document_opt(&owner.id)?
                .ok_or_else(|| not_found(&owner.id))?;
            let meta = self.app().document_meta(&doc.doc_type);
            let mut seen = vec![owner.id];
            for field in &owner.meta.from_fields {
                let Some(id) = doc.header.get_id(field)? else {
                    continue;
                };
                if seen.contains(&id) {
                    continue;
                }
                seen.push(id);
                let Some(item) = self.catalog_item_opt(&id)? else {
                    continue;
                };
                let Some(label) = self
                    .app()
                    .catalog_meta(&item.catalog_type)
                    .and_then(|m| m.attachments.as_ref())
                    .and_then(|a| a.in_documents.clone())
                else {
                    continue;
                };
                let field_label = meta
                    .and_then(|m| m.header_field(field))
                    // saturate: a field that the metadata does not describe is shown by its code
                    .map_or(field.clone(), |f| f.label.clone());
                for r in self.attachment_rows(&id)? {
                    let source = Source {
                        field: field.clone(),
                        field_label: field_label.clone(),
                        type_code: item.catalog_type.clone(),
                        id: item.id,
                        name: item.name.clone(),
                        label: label.clone(),
                    };
                    out.push(self.attachment_of(r, Some(source))?);
                }
            }
        }
        Ok(out)
    }

    /// One file with its bytes.
    pub fn attachment(&self, id: &Id) -> Result<(Attachment, Vec<u8>)> {
        let found = self
            .conn()
            .prepare_cached(&format!(
                "SELECT {COLS}, c.content FROM pri_core_attachments a
                     JOIN pri_core_attachment_contents c ON c.attachment_id = a.id WHERE a.id = ?1"
            ))?
            .query_row([id], |r| Ok((row(r)?, r.get::<_, Vec<u8>>(14)?)))
            .optional()?;
        let Some((r, bytes)) = found else {
            return Err(not_found(id));
        };
        Ok((self.attachment_of(r, None)?, bytes))
    }
}

/// A file to attach: its name and its bytes in base64.
#[derive(Debug, Clone)]
pub struct NewFile {
    pub name: String,
    pub content: String,
}

impl WriteCtx<'_> {
    /// Attaches files to an object. All files are checked before any is stored: the name and type
    /// of each (an extension from [`FILE_TYPES`] and content that matches it) and its size
    /// ([`ReadCtx::attachment_limits`]). The errors of all files are reported together (1001, the
    /// path `files[i].name` / `files[i].content`). An object marked for deletion accepts no files.
    pub fn add_attachments(&mut self, owner_id: &Id, files: &[NewFile]) -> Result<Vec<Attachment>> {
        let owner = self.attachment_owner(owner_id)?;
        if owner.deletion_mark {
            return Err(Error::business(format!(
                "{} позначено на вилучення: файли до нього не прикріплюються. Зніміть позначку, щоб додати файл",
                owner.label
            )));
        }
        let limits = self.attachment_limits()?;
        let mut errors = Vec::new();
        let mut ready = Vec::new();
        for (i, file) in files.iter().enumerate() {
            let name = clean_name(&file.name);
            let at = |f: &str| format!("files[{i}].{f}");
            if name.is_empty() {
                errors.push(FieldError::new(at("name"), "Не вказано ім'я файлу"));
                continue;
            }
            if name.chars().count() > MAX_NAME_CHARS {
                errors.push(FieldError::new(
                    at("name"),
                    format!("Ім'я файлу довше за {MAX_NAME_CHARS} символів"),
                ));
                continue;
            }
            let Some(kind) = file_type_of(&name) else {
                errors.push(FieldError::new(
                    at("name"),
                    format!(
                        "Файл «{name}»: такий тип не прикріплюється. Дозволено: PDF, зображення (JPG, PNG, TIFF…), документи Word, Excel, ODF, RTF, текст, CSV, XML, підписи КЕП (p7s, asice)"
                    ),
                ));
                continue;
            };
            let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(file.content.trim())
            else {
                errors.push(FieldError::new(
                    at("content"),
                    format!("Файл «{name}»: вміст має бути переданий у base64"),
                ));
                continue;
            };
            if bytes.is_empty() {
                errors.push(FieldError::new(
                    at("content"),
                    format!("Файл «{name}» порожній"),
                ));
                continue;
            }
            let size = u64::try_from(bytes.len()).map_err(Error::internal)?;
            if size > limits.max_bytes {
                errors.push(FieldError::new(
                    at("content"),
                    format!(
                        "Файл «{name}» ({}) більший за дозволені {}. Зменште роздільність скану або розбийте файл",
                        size_label(size),
                        limits.max_label
                    ),
                ));
                continue;
            }
            if !kind.signature.matches(&bytes) {
                errors.push(FieldError::new(
                    at("content"),
                    format!(
                        "Файл «{name}»: вміст не відповідає типу «.{}» ({}). Перевірте, чи це справді {}",
                        kind.ext, kind.label, kind.label
                    ),
                ));
                continue;
            }
            ready.push((name, kind.mime, bytes));
        }
        Error::check(errors)?;
        let mut out = Vec::new();
        let user = self.actor().user_id;
        for (name, mime, bytes) in ready {
            let id = Id::new();
            let sha = hex::encode(Sha256::digest(&bytes));
            let at = now_ts();
            let size = i64::try_from(bytes.len()).map_err(Error::internal)?;
            crate::platform::write_guard::platform_write(|| {
                self.conn().execute(
                    "INSERT INTO pri_core_attachments(id, owner_kind, owner_type, owner_id, org_id, file_name,
                                             mime, size, sha256, created_at, created_by)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        id,
                        owner.kind.code(),
                        owner.type_code,
                        owner.id,
                        owner.org,
                        name,
                        mime,
                        size,
                        sha,
                        at,
                        user
                    ],
                )?;
                self.conn().execute(
                    "INSERT INTO pri_core_attachment_contents(attachment_id, content) VALUES (?1, ?2)",
                    params![id, bytes],
                )
            })?;
            let (file, _) = self.attachment(&id)?;
            self.audit_file(&owner, "ATTACH_FILE", &file)?;
            out.push(file);
        }
        self.notify(crate::audit::AuditEntity::Attachment, owner.id, "SAVED");
        Ok(out)
    }

    /// Sets or clears the deletion mark of a file. The file and its bytes stay in the database.
    pub fn mark_attachment_deleted(&mut self, id: &Id, mark: bool) -> Result<Attachment> {
        let (file, _) = self.attachment(id)?;
        if file.deletion_mark == mark {
            return Ok(file);
        }
        let owner = self.attachment_owner(&file.owner_id)?;
        let user = self.actor().user_id;
        let at = now_ts();
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "UPDATE pri_core_attachments SET deletion_mark = ?2, marked_at = ?3, marked_by = ?4 WHERE id = ?1",
                params![id, mark, at, user],
            )
        })?;
        let (file, _) = self.attachment(id)?;
        self.audit_file(
            &owner,
            if mark { "DETACH_FILE" } else { "RESTORE_FILE" },
            &file,
        )?;
        self.notify(
            crate::audit::AuditEntity::Attachment,
            owner.id,
            if mark { "DELETED" } else { "UNDELETED" },
        );
        Ok(file)
    }

    /// Writes an entry to the owner's change journal: the name, size and hash of the file, never
    /// its bytes.
    fn audit_file(&mut self, owner: &Owner, action: &str, file: &Attachment) -> Result<()> {
        let posted = if owner.posted {
            " (документ проведено: файл лишається в базі)"
        } else {
            ""
        };
        self.audit_entry(AuditEntry {
            action,
            entity: owner.kind.entity(),
            entity_id: owner.id.to_string(),
            object_type: owner.type_code.clone(),
            label: owner.label.clone(),
            org: owner.org,
            version: None,
            details: json!({
                "summary": {"fields": [format!("Файл «{}» ({}){posted}", file.name, file.size_label)]},
                "file": {
                    "id": file.id,
                    "name": file.name,
                    "mime": file.mime,
                    "size": file.size,
                    "sha256": file.sha256,
                },
            }),
        })
    }
}

/// `App::build` step: a document type whose header references an item of a catalog that shows its
/// files in documents (a contract) keeps files and names those fields (`fromFields`).
fn resolve(app: &mut AppBuilder, errors: &mut Vec<String>) {
    let shown: Vec<String> = app
        .catalogs
        .iter()
        .filter(|(_, e)| {
            e.meta
                .attachments
                .as_ref()
                .is_some_and(|a| a.in_documents.is_some())
        })
        .map(|(code, _)| code.clone())
        .collect();
    for (code, entry) in app.documents.iter_mut() {
        if entry.meta.system {
            continue;
        }
        let fields: Vec<String> = entry
            .meta
            .fields
            .iter()
            .filter(|f| {
                f.kind == crate::meta::FieldKind::Ref
                    && f.ref_kind != Some(crate::meta::RefKind::Document)
                    && f.ref_type.as_ref().is_some_and(|t| shown.contains(t))
            })
            .map(|f| f.name.clone())
            .collect();
        if fields.is_empty() {
            continue;
        }
        let files = entry
            .meta
            .attachments
            .get_or_insert_with(AttachmentsMeta::default);
        for f in fields {
            if !files.from_fields.contains(&f) {
                files.from_fields.push(f);
            }
        }
        if files.in_documents.is_some() {
            errors.push(format!(
                "document `{code}`: `attachments.inDocuments` is a label of catalog files"
            ));
        }
    }
}

/// Registers the attachment size setting and the `App::build` step ([`resolve`]). In the journal
/// the params of `attachment.create` keep names, sizes and hashes only. The tables belong to the
/// base schema.
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.settings(SETTING_DEFS);
    app.build_step(resolve);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TestApp;

    const PDF: &[u8] = b"%PDF-1.4\n%test\n%%EOF\n";

    /// A contract with one PDF attached through the API.
    fn contract_with_scan() -> (TestApp, Id, Id) {
        let mut t = TestApp::new();
        let org = t.org("ТОВ «Тест»");
        let cp = t.counterparty("ТОВ «Покупець»");
        let contract = t.contract(org, crate::typed::Ref::new(cp), "SALE");
        let content = base64::engine::general_purpose::STANDARD.encode(PDF);
        let added = t.ok(
            "attachment.create",
            json!({"owner": contract, "files": [{"name": "Договір.pdf", "content": content}]}),
        );
        let id = Id::parse(added["items"][0]["id"].as_str().unwrap()).unwrap();
        (t, contract, id)
    }

    #[test]
    fn a_stored_file_is_never_deleted_nor_changed() {
        let (t, _, id) = contract_with_scan();
        // Even past the write guard (a migration, a hand-made SQL): the triggers refuse.
        let delete = crate::platform::write_guard::platform_write(|| {
            t.conn
                .execute("DELETE FROM pri_core_attachments WHERE id = ?1", [id])
        });
        assert!(
            delete
                .unwrap_err()
                .to_string()
                .contains("не видаляється фізично")
        );
        let change = crate::platform::write_guard::platform_write(|| {
            t.conn.execute(
                "UPDATE pri_core_attachment_contents SET content = x'00' WHERE attachment_id = ?1",
                [id],
            )
        });
        assert!(change.unwrap_err().to_string().contains("не змінюється"));
        let rename = crate::platform::write_guard::platform_write(|| {
            t.conn.execute(
                "UPDATE pri_core_attachments SET file_name = 'x.pdf' WHERE id = ?1",
                [id],
            )
        });
        assert!(rename.unwrap_err().to_string().contains("не змінюється"));
        let drop_bytes = crate::platform::write_guard::platform_write(|| {
            t.conn.execute(
                "DELETE FROM pri_core_attachment_contents WHERE attachment_id = ?1",
                [id],
            )
        });
        assert!(
            drop_bytes
                .unwrap_err()
                .to_string()
                .contains("не видаляється фізично")
        );
        // Module code does not write the table at all.
        let raw = t.conn.execute(
            "UPDATE pri_core_attachments SET deletion_mark = 1 WHERE id = ?1",
            [id],
        );
        assert!(raw.is_err(), "the write guard refuses a module's raw SQL");
        let (file, bytes) = t.read(|ctx| ctx.attachment(&id));
        assert_eq!(bytes, PDF);
        assert!(!file.deletion_mark);
    }

    #[test]
    fn a_backup_of_the_base_keeps_the_files() {
        let (t, _, id) = contract_with_scan();
        let dir = std::env::temp_dir().join(format!("oblik-attachments-{}", Id::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("backup.db");
        store::backup_into(&t.conn, &target).unwrap();
        let copy = store::open(&target).unwrap();
        let (name, bytes, sha): (String, Vec<u8>, String) = copy
            .prepare_cached(
                "SELECT a.file_name, c.content, a.sha256 FROM pri_core_attachments a
                 JOIN pri_core_attachment_contents c ON c.attachment_id = a.id WHERE a.id = ?1",
            )
            .unwrap()
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap();
        assert_eq!(name, "Договір.pdf");
        assert_eq!(bytes, PDF);
        assert_eq!(sha, hex::encode(Sha256::digest(PDF)));
        drop(copy);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_list_of_files_holds_no_bytes() {
        let (mut t, contract, id) = contract_with_scan();
        // The bytes live apart: a list of files reads only `attachments`, which has no content.
        let columns: Vec<String> = {
            let mut stmt = t
                .conn
                .prepare_cached("SELECT name FROM pragma_table_info('pri_core_attachments')")
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        assert!(!columns.iter().any(|c| c == "content"), "{columns:?}");
        let listed = t.ok("attachment.list", json!({"owner": contract}));
        assert_eq!(listed["items"][0]["id"], json!(id.to_string()));
        assert!(listed["items"][0].get("content").is_none(), "{listed}");
    }

    #[test]
    fn the_journal_keeps_the_hash_not_the_content() {
        let (mut t, contract, _) = contract_with_scan();
        let ops = t.ok("audit.operation.list", json!({"kinds": ["FILES"]}));
        let op = ops["items"][0]["id"].as_i64().unwrap();
        let full = t.ok("audit.operation.get", json!({"id": op}));
        let params = &full["params"];
        assert_eq!(params["owner"], json!(contract.to_string()));
        assert_eq!(params["files"][0]["name"], "Договір.pdf");
        assert_eq!(params["files"][0]["size"], PDF.len());
        assert!(params["files"][0].get("content").is_none(), "{params}");
        // No generic record of the notification `attachment`: one record, of the contract.
        assert_eq!(full["entries"].as_array().unwrap().len(), 1, "{full}");
    }

    #[test]
    fn names_lose_their_path_and_control_characters() {
        assert_eq!(clean_name("C:\\Скани\\договір №5.pdf"), "договір №5.pdf");
        assert_eq!(clean_name("/home/x/a\u{0}b.png "), "ab.png");
        assert_eq!(clean_name("  акт.PDF"), "акт.PDF");
    }

    #[test]
    fn names_lose_what_hides_the_type_or_breaks_a_windows_name() {
        // The right-to-left mark would show `рахунокexe.pdf`.
        assert_eq!(clean_name("рахунок\u{202E}fdp.exe"), "рахунокfdp.exe");
        assert_eq!(clean_name("a\u{200B}b\u{2066}c\u{FEFF}.pdf"), "abc.pdf");
        assert_eq!(clean_name("звіт: \"1\" <2>|?*.pdf"), "звіт_ _1_ _2____.pdf");
        assert_eq!(clean_name("акт.pdf. . "), "акт.pdf");
        // Shell metacharacters are an ordinary part of a name: the name never reaches a shell.
        assert_eq!(
            clean_name("Акт & рахунок ^%(1)' 😀.pdf"),
            "Акт & рахунок ^%(1)' 😀.pdf"
        );
    }

    #[test]
    fn types_go_by_the_extension_and_the_content() {
        let pdf = file_type_of("Договір.PDF").unwrap();
        assert_eq!(pdf.mime, "application/pdf");
        assert!(pdf.signature.matches(b"%PDF-1.7\n"));
        assert!(
            !pdf.signature.matches(b"MZ\x90\0"),
            "a program is not a PDF"
        );
        assert!(file_type_of("setup.exe").is_none());
        assert!(file_type_of("без розширення").is_none());
        let jpg = file_type_of("скан.jpg").unwrap();
        assert!(jpg.signature.matches(&[0xFF, 0xD8, 0xFF, 0xE0]));
        assert!(
            file_type_of("x.docx")
                .unwrap()
                .signature
                .matches(b"PK\x03\x04...")
        );
        assert!(!file_type_of("x.txt").unwrap().signature.matches(b"a\0b"));
    }

    #[test]
    fn sizes_read_as_an_accountant_reads_them() {
        assert_eq!(size_label(900), "900 Б");
        assert_eq!(size_label(1024), "1 КБ");
        assert_eq!(size_label(150 * 1024), "150 КБ");
        assert_eq!(size_label(20 * 1024 * 1024), "20 МБ");
        assert_eq!(size_label(1024 * 1024 * 3 / 2), "1,5 МБ");
    }
}
