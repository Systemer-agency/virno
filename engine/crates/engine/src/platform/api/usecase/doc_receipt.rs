//! Receipts of a [`super::Command`] that saves or changes a document ([`DocReceipt`]) or a catalog
//! item ([`CatalogReceipt`]).
//!
//! Under the writer a command returns only what it wrote: the id and the version of the document,
//! notices about the fields the call filled itself (`choiceNotices`) and the warnings of its
//! posting. Those warnings read other documents inside the posting transaction, so the response
//! after the commit cannot compute them again. [`DocReceipt::respond`] builds the full response
//! (the document representation with its field states and actions, as `doc.get` returns it) on a
//! reader snapshot after the commit. The command bridge defers it, and a repeat of the `requestId`
//! passes the kept receipt to it again, over the current state of the document.

use serde_json::Value;

use super::Notices;
use super::document::add_posting_warnings;
use crate::ctx::WriteCtx;
use crate::error::{FieldError, Result};
use crate::platform::api::interactive::InteractiveReads;
use crate::platform::catalog::CatalogItem;
use crate::platform::document::Document;

crate::receipt! {
    /// What a command wrote to a document (module docs).
    pub struct DocReceipt {
        /// The document.
        pub id: kernel::Id,
        /// The version the call wrote: a repeat of its `requestId` shows the current document,
        /// while this says what the first call stored.
        pub version: i64,
        /// The fields the call filled itself (`choiceNotices`).
        pub notices: Notices,
        /// The warnings of the call's posting.
        pub posting: Notices,
    }
}

impl DocReceipt {
    /// The receipt for `doc` saved or changed without posting it (a copy, an unposting, a deletion
    /// mark), with the notices `notices`: the receipt counterpart of [`super::document_answer`].
    pub fn of(doc: &Document, notices: Vec<FieldError>) -> DocReceipt {
        DocReceipt {
            id: doc.id,
            version: doc.version,
            notices: Notices::made(notices),
            posting: Notices::default(),
        }
    }

    /// The receipt for `doc` saved with its posting (`doc.save`, `doc.post`, a calculation that
    /// posts), the counterpart of [`super::posting_answer`]. If `doc` is posted, the warnings of
    /// its posting are read here, inside the transaction, on the sealed posting. A call from code
    /// (the demo seeding, [`crate::platform::api::call::in_code_call`]) does not pay for them.
    pub fn posted(
        ctx: &WriteCtx<'_>,
        doc: &Document,
        notices: Vec<FieldError>,
    ) -> Result<DocReceipt> {
        let posting = if doc.is_posted() && !crate::platform::api::call::in_code_call() {
            ctx.warnings_of_posting(doc)?
        } else {
            Vec::new()
        };
        Ok(DocReceipt {
            posting: Notices::made(posting),
            ..DocReceipt::of(doc, notices)
        })
    }

    /// The command's response: the document as `doc.get` represents it, with `choiceNotices` and
    /// the posting warnings after the form's (a message the form already has is not repeated).
    pub fn respond(&self, ctx: &dyn InteractiveReads) -> Result<Value> {
        let doc = ctx.document(&self.id)?;
        let mut v = crate::actions::document_response(ctx, &doc)?;
        if !self.notices.is_empty() {
            v["choiceNotices"] = serde_json::to_value(&self.notices)?;
        }
        add_posting_warnings(&mut v, &serde_json::to_value(&self.posting)?);
        Ok(v)
    }
}

crate::receipt! {
    /// What a command wrote to a catalog item: its id, its version and the save warnings that read
    /// other objects, computed in the transaction and kept for the response.
    pub struct CatalogReceipt {
        /// The item.
        pub id: kernel::Id,
        /// The version the call wrote.
        pub version: i64,
        /// The warnings of the save.
        pub warnings: Notices,
    }
}

impl CatalogReceipt {
    pub fn of(item: &CatalogItem, warnings: Vec<FieldError>) -> CatalogReceipt {
        CatalogReceipt {
            id: item.id,
            version: item.version,
            warnings: Notices::made(warnings),
        }
    }

    /// The response: the card as `catalog.get` returns it, with the save warnings after the card's
    /// own.
    pub fn respond(&self, ctx: &dyn InteractiveReads) -> Result<Value> {
        let item = ctx.catalog_item(&self.id)?;
        let mut v = crate::actions::catalog_item_response(ctx, &item)?;
        add_posting_warnings(&mut v, &serde_json::to_value(&self.warnings)?);
        Ok(v)
    }
}
