//! The nodes of the tree of related documents in the API (`links.get`, `links.group.list`, the
//! client's contract): the core's tree (`platform::links::graph`) plus what the journal shows for
//! each document (by the same rules `list::signed_total`, `list::foreign_currency`,
//! `list::party_of`), the link to the parent, the payment of an invoice
//! (`platform::links::figures`) and the markers of a repeat and of the rest of a group.

use chrono::NaiveDate;
use schemars::JsonSchema;
use serde::Serialize;

use crate::ctx::ReadCtx;
use crate::document::{DocStatus, Document};
use crate::error::{Error, Result};
use crate::platform::api::rpc::usecases::doc::list::{
    Party, foreign_currency, party_of, signed_total,
};
use crate::platform::links::LinkKind;
use crate::platform::links::figures::{RelatedFigures, Settled, SettledCache};
use crate::platform::links::graph::{Group, More, Node, NodeLink, Scope};
use kernel::{Amount, Id};

// A document of the related documents (`links.get`).
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RelatedNode {
    pub id: Id,
    #[serde(rename = "type")]
    pub doc_type: String,
    pub type_label: String,
    pub number: String,
    pub date: NaiveDate,
    pub status: DocStatus,
    pub deletion_mark: bool,
    // `totals.total` (or `totals.amount`) with «−» for a decreasing document, as the journal shows
    // it; `null` if the document has no total.
    #[schemars(with = "Option<crate::usecase::refs::Decimal>")]
    pub total: Option<Amount>,
    // The foreign currency of [`Self::total`] (`USD`); absent for hryvnias.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    // The deal party of the header (an id) and its name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterparty: Option<String>,
    #[serde(rename = "counterparty$", skip_serializing_if = "Option::is_none")]
    pub counterparty_repr: Option<String>,
    // Whom a document without a counterparty concerns: the employees of a payroll document.
    #[serde(rename = "party$", skip_serializing_if = "Option::is_none")]
    pub party_repr: Option<String>,
    // The requested document, on every occurrence.
    pub current: bool,
    // `null` for a root and for a node of «За розрахунками».
    pub link: Option<RelatedLink>,
    // The node of the group «За розрахунками»: the document closed the debt of its
    // parent by the order of settlement within the contract, without a reference.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settlement: Option<RelatedSettlement>,
    // What is paid of an invoice for payment (the rule of «Рахунки покупцям без
    // оплати»), in the currency of the node.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment: Option<RelatedPayment>,
    // Set on a repeat: the document is already shown above (its first occurrence is the first node
    // with the same `id` and no `repeatOf`, root by root, top down). A repeat has no children and
    // no `more`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat_of: Option<Id>,
    pub children: Vec<RelatedNode>,
    // The child groups not shown in full, with the number of documents left in each
    // (`links.group.list` returns them).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<RelatedMore>,
    /// As `damaged` of a row of `doc.list`.
    // The node stays in the tree; the total, currency, party and payment are absent if they cannot
    // be read. `damaged` is absent if the document reads.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(with = "Vec<crate::usecase::refs::FieldWarning>")]
    pub damaged: Vec<crate::error::FieldError>,
}

// How a document refers to its parent.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RelatedLink {
    // The most specific kind of the pair.
    pub kind: LinkKind,
    // The field of this document (`invoice`, `sourceDocuments`); `null` for the base document «на
    // підставі».
    pub field: Option<String>,
    // The label of the field («Рахунок на оплату»); `null` for the base document or a field the
    // form does not show.
    pub field_label: Option<String>,
    // The other kinds of the pair, in their order.
    pub also: Vec<LinkKind>,
}

// The amount of its parent's debt that a document closed.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RelatedSettlement {
    #[schemars(with = "crate::usecase::refs::Decimal")]
    pub amount: Amount,
}

// What is paid of an invoice and its total.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct RelatedPayment {
    #[schemars(with = "crate::usecase::refs::Decimal")]
    pub paid: Amount,
    #[schemars(with = "crate::usecase::refs::Decimal")]
    pub total: Amount,
}

// The rest of a group of children: `{kind, count}` or `{settlement: true, count}`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RelatedMore {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<LinkKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settlement: Option<bool>,
    // The number of documents in the group not shown (only those the caller may read).
    pub count: usize,
}

/// What the caller may see: the documents of the types he may read and the settlements of the
/// accounting core.
pub(super) struct CallerScope<'c, 'a> {
    pub ctx: &'c ReadCtx<'a>,
    pub figures: Option<&'a dyn RelatedFigures>,
    /// The allocations of the settlement keys read during the request (each key once).
    cache: std::cell::RefCell<SettledCache>,
}

impl<'c, 'a> CallerScope<'c, 'a> {
    pub fn of(ctx: &'c ReadCtx<'a>) -> Self {
        CallerScope {
            ctx,
            figures: ctx.port::<dyn RelatedFigures>(),
            cache: Default::default(),
        }
    }
}

impl Scope for CallerScope<'_, '_> {
    fn readable(&self, doc: &Document) -> bool {
        self.ctx
            .access()
            .can_code(&crate::platform::access::PermCode::document(
                &doc.doc_type,
                crate::platform::access::DocAction::Read,
            ))
    }

    fn settlements(&self, ctx: &ReadCtx<'_>, doc: &Document) -> Result<Vec<Settled>> {
        match self.figures {
            Some(f) => f.settlements(ctx, doc, &mut self.cache.borrow_mut()),
            None => Ok(Vec::new()),
        }
    }
}

/// The label of the field `path` of a document of the type `doc_type` (`payments.act`).
fn field_label(ctx: &ReadCtx<'_>, doc_type: &str, path: &str) -> Option<String> {
    let meta = ctx.app().document_meta(doc_type)?;
    meta.links
        .outgoing
        .iter()
        .find(|l| l.path() == path)
        .and_then(|l| l.label.clone())
}

fn link_of(ctx: &ReadCtx<'_>, doc_type: &str, l: NodeLink) -> RelatedLink {
    let label = l
        .field
        .as_deref()
        .and_then(|p| field_label(ctx, doc_type, p));
    RelatedLink {
        kind: l.kind,
        field_label: label,
        field: l.field.map(|f| match f.split_once('.') {
            // The field code, without its table.
            Some((_, field)) => field.to_string(),
            None => f,
        }),
        also: l.also,
    }
}

fn more_of(m: More) -> RelatedMore {
    match m.group {
        Group::Kind(kind) => RelatedMore {
            kind: Some(kind),
            settlement: None,
            count: m.count,
        },
        Group::Settlement => RelatedMore {
            kind: None,
            settlement: Some(true),
            count: m.count,
        },
    }
}

/// The API node for a node of the tree.
pub(super) fn node_of(
    ctx: &ReadCtx<'_>,
    scope: &CallerScope<'_, '_>,
    n: Node,
) -> Result<RelatedNode> {
    // The tree walks document heads, but a shown node reports what the journal says of the whole
    // document (a payroll document keeps its employees in its table parts). The head was read in
    // the same request, so the document exists.
    let full = ctx.document(&n.doc.id)?;
    let doc = &full;
    let label = ctx
        .app()
        .document_meta(&doc.doc_type)
        .map(|m| m.label.clone())
        .ok_or_else(|| {
            Error::not_found(
                "documentType",
                &doc.doc_type,
                format!("Невідомий тип документа «{}»", doc.doc_type),
            )
        })?;
    // A damaged document stays a node; the parts that cannot be read are absent.
    use crate::document::damage::{merge, split};
    let mut damage = crate::document::damage::damaged(ctx, doc);
    let clean =
        (!damage.is_empty()).then(|| crate::document::damage::without_damaged(doc, &damage));
    // saturate: with no damaged field, the document itself is read
    let src = clean.as_ref().unwrap_or(doc);
    let (counterparty, counterparty_repr, party_repr) = match split(party_of(ctx, src))? {
        Ok(Some(Party::Deal { id, repr, .. })) => (Some(id), Some(repr), None),
        Ok(Some(Party::Employees(names))) => (None, None, Some(names)),
        Ok(None) => (None, None, None),
        Err(m) => {
            merge(&mut damage, m);
            (None, None, None)
        }
    };
    // The invoice total is the node's total (the journal's rule); an amount that cannot be read is
    // unknown.
    let (total, currency) =
        match split(signed_total(ctx, doc).and_then(|t| Ok((t, foreign_currency(ctx, doc)?))))? {
            Ok(amount) => amount,
            Err(m) => {
                merge(&mut damage, m);
                (None, None)
            }
        };
    // The paid share of a document with a total (an invoice without a total has nothing to show).
    let payment = match scope.figures {
        Some(f) if !n.repeat => match split(f.paid(ctx, src))? {
            Ok(paid) => paid
                .zip(total)
                .map(|(paid, total)| RelatedPayment { paid, total }),
            Err(m) => {
                merge(&mut damage, m);
                None
            }
        },
        _ => None,
    };
    let mut children = Vec::with_capacity(n.children.len());
    for c in n.children {
        children.push(node_of(ctx, scope, c)?);
    }
    Ok(RelatedNode {
        id: doc.id,
        doc_type: doc.doc_type.clone(),
        type_label: label,
        number: doc.number.clone(),
        date: doc.date,
        status: doc.status,
        deletion_mark: doc.deletion_mark,
        total,
        currency,
        counterparty,
        counterparty_repr,
        party_repr,
        current: n.current,
        link: n.link.map(|l| link_of(ctx, &doc.doc_type, l)),
        settlement: n.settlement.map(|amount| RelatedSettlement { amount }),
        payment,
        repeat_of: n.repeat.then_some(doc.id),
        children,
        more: n.more.into_iter().map(more_of).collect(),
        damaged: damage,
    })
}
