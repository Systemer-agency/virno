//! Manual classification of a receipt for the income book. Its table is part of the module's base
//! schema (`fop_e9_001`, generated from the declarations).

use engine::prelude::*;
use rusqlite::{OptionalExtension, params};

pub const MIGRATIONS: &[Migration] = &[Migration::base(
    "fop_e9_001",
    engine::platform::schema::SNAPSHOT,
    TABLES,
    "",
)];

/// The manual classification of a money document for the income book
/// (`fop.receipt.classify {kind}`): the codes stored in the column `kind`. `Auto` means no manual
/// classification: it removes the stored one and is never stored itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum OverrideKind {
    #[value(code = "AUTO", label = "За операцією")]
    Auto,
    #[value(code = "SALE", label = "Дохід від продажу")]
    Sale,
    #[value(code = "OTHER", label = "Інший дохід")]
    Other,
    #[value(code = "VIOLATION", label = "Дохід з порушенням")]
    Violation,
    #[value(code = "PASSIVE", label = "Пасивний дохід")]
    Passive,
    #[value(code = "NONE", label = "Не дохід")]
    None,
    #[value(code = "REFUND", label = "Повернення коштів покупцю")]
    Refund,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Override {
    pub kind: String,
    pub comment: Option<String>,
}

/// The classification of a document, by its key (a bounded read: the answer of
/// `fop.receipt.classify` reads it after the commit).
pub fn get(ctx: &dyn engine::BoundedReads, doc: &Id) -> Result<Option<Override>> {
    Ok(ctx
        .own_tables()
        .prepare_cached("SELECT kind, comment FROM pri_fop_receipt_overrides WHERE doc_id = ?1")?
        .query_row(params![doc], |r| {
            Ok(Override {
                kind: r.get(0)?,
                comment: r.get(1)?,
            })
        })
        .optional()?)
}

/// Sets the classification of a posted money document (`auto` removes it). A change in a closed
/// period is rejected (1002). The income register is recalculated from the document date: the
/// income calculator declares the table (`Reads::tables`), so writing it marks the keys dirty
/// (`write_own`).
pub fn set(
    ctx: &mut WriteCtx<'_>,
    doc_id: &Id,
    kind: OverrideKind,
    comment: Option<&str>,
) -> Result<()> {
    let doc = ctx.document(doc_id)?;
    ctx.check_period_open(&doc.org, doc.date)?;
    ctx.write_own_of(
        RECEIPT_OVERRIDES,
        &doc,
        ChangeFrom::Date(doc.date),
        |own| {
            if kind == OverrideKind::Auto {
                own.execute(
                    "DELETE FROM pri_fop_receipt_overrides WHERE doc_id = ?1",
                    params![doc_id],
                )
            } else {
                own.execute(
                    "INSERT INTO pri_fop_receipt_overrides (doc_id, kind, comment) VALUES (?1, ?2, ?3)
                     ON CONFLICT(doc_id) DO UPDATE SET kind = excluded.kind, comment = excluded.comment",
                    params![doc_id, kind.code(), comment],
                )
            }
        },
    )?;
    ctx.notify(engine::audit::AuditEntity::Document, doc_id, "UPDATED");
    Ok(())
}

/// The module's tables: every table that its migrations create.
pub const TABLES: &[engine::storage::Table] = &[RECEIPT_OVERRIDES];
/// A table of the module `fop`.
pub const RECEIPT_OVERRIDES: engine::storage::Table = engine::table! {
    tier: Primary, owner: fop, entity: receipt_overrides,
    columns: {
        doc_id: Text [pk references(pri_core_documents(id))],
        kind: Text,
        comment: Text [null],
    },
};
