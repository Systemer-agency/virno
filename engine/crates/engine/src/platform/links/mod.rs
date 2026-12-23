//! Links between documents: the closed list of link kinds ([`LinkKind`], [`kind`]), the
//! declarations of the fields that refer to a document ([`LinkDecl`], read from the field types:
//! [`crate::typed::Link`]), the link index that the core writes with a document body ([`index`])
//! and the tree of related documents ([`graph`]).
//!
//! **Who writes what.** A module declares a link by the type of its field and never writes a link
//! itself. The core derives the link rows from the body and the declarations of the type in the
//! same transaction as the body (`WriteCtx::insert_document_row`, `WriteCtx::update_document_row`),
//! so a link cannot be forgotten.

pub mod figures;
pub mod graph;
pub mod index;
mod kind;
pub mod meta;

pub use kind::{
    BasedOn, Consolidates, Continues, Corrects, Executes, LinkKind, LinkKindMarker, Mentions, Pays,
    Returns, Source, TaxDocument,
};

use crate::meta::capabilities::Capability;

/// What a link field refers to (the `T` of [`Link<K, T>`](crate::typed::Link)).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum LinkTo {
    /// The document type with the code (a marker of the module or of the core).
    Type(&'static str),
    /// Every document type with the capability (a document of another module).
    Capability(Capability),
    /// Any document.
    Any,
}

/// The link a field type declares ([`crate::typed::FieldValue::link`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkSpec {
    pub kind: LinkKind,
    pub to: LinkTo,
}

/// A field of a document type that refers to a document: where it is in the body and what it
/// declares. The derives collect one for every field of a [`crate::typed::Link`] type, hidden ones
/// (`#[field(no_meta)]`) included ([`crate::typed::FieldSet::links`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkDecl {
    /// The table part (`None` for the header).
    pub table: Option<String>,
    /// The JSON key of the field.
    pub field: String,
    pub kind: LinkKind,
    pub to: LinkTo,
}

impl LinkDecl {
    /// A field of the header.
    pub fn header(field: &str, spec: LinkSpec) -> Self {
        LinkDecl {
            table: None,
            field: field.to_string(),
            kind: spec.kind,
            to: spec.to,
        }
    }

    /// The same field in the table part `table`.
    pub fn in_table(mut self, table: &str) -> Self {
        self.table = Some(table.to_string());
        self
    }

    /// The path of the field in the body: `invoice`, `payments.act`.
    pub fn path(&self) -> String {
        match &self.table {
            Some(t) => format!("{t}.{}", self.field),
            None => self.field.clone(),
        }
    }
}
