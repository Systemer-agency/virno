//! The tree of related documents: from the highest ancestors of a document, by every kind of link,
//! down to every document that refers to them. The parent is the document referred to; the child is
//! the document that refers to it (by its own field or by its base «на підставі»,
//! [`super::index`]).
//!
//! * **Roots**: the highest ancestors of the document that the caller may read (depth ≤ 32). A
//!   document is a root when no other ancestor it refers to is readable.
//! * **Pairs.** A child linked to its parent in several ways is one node: it takes the most
//!   specific kind ([`LinkKind`] order) and lists the others in `also`.
//! * **Repeats.** A document under several parents is shown under each of them. Every showing after
//!   the first (in walk order: root by root, top down) is a repeat with no children and no `more`,
//!   which also stops a cycle (`retail.inventory.previous_inventory`, `maternity.extends`).
//! * **Groups and limits.** The children of a node come in groups: the kinds in their order and the
//!   group «За розрахунками» last, sorted by date and number within a group. A group shows its
//!   first 20 and the rest is `more` ([`Budget`]); the forest stops at 300 nodes. The path to the
//!   requested document is shown regardless of the limits.
//! * **Access** (for every kind): a document of a type the caller may not read is not in the tree.
//!   The documents that refer to it take its place, each under the kind of its own link; it is
//!   counted in no group and no `more`.
//!
//! The use case decorates a node (its total, party, payment): the tree knows only documents and
//! links.

use std::collections::{HashMap, HashSet};

use kernel::{Amount, Id};

use super::LinkKind;
use super::figures::Settled;
use super::index::{Edge, referred, referring};
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::Result;

/// The maximum depth of the walks (a guard against cycles in damaged data).
pub const MAX_DEPTH: usize = 32;

/// The limits of a tree.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    /// The nodes of the forest (the path to the document of the request is shown beyond it).
    pub nodes: usize,
    /// How many documents a group of children shows before `more`.
    pub group: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Budget {
            nodes: 300,
            group: 20,
        }
    }
}

/// A group of the children of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    /// The documents that refer to the node with the kind.
    Kind(LinkKind),
    /// Documents that settled the node's debt without referring to it, by the settlement order
    /// within the contract.
    Settlement,
}

/// How a node relates to its parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeLink {
    /// The most specific kind of the pair.
    pub kind: LinkKind,
    /// The path, in the node's document, of the field with this kind (`None`: its base «на
    /// підставі»).
    pub field: Option<String>,
    /// The other kinds of the pair, in their order.
    pub also: Vec<LinkKind>,
}

/// What is left of a group beyond the documents shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct More {
    pub group: Group,
    /// The number of documents in the group that are not shown (readable ones only).
    pub count: usize,
}

/// A node of the tree.
#[derive(Debug, Clone)]
pub struct Node {
    pub doc: Document,
    /// The link to the parent (`None` for a root or a node of the group «За розрахунками»).
    pub link: Option<NodeLink>,
    /// How much of its parent's debt the document settled (the group «За розрахунками»).
    pub settlement: Option<Amount>,
    /// The document is shown above: no children, no `more`.
    pub repeat: bool,
    /// The requested document.
    pub current: bool,
    pub children: Vec<Node>,
    pub more: Vec<More>,
}

/// The forest of a document.
#[derive(Debug, Clone)]
pub struct Forest {
    pub roots: Vec<Node>,
}

/// What the tree needs from its caller: which documents it may show, and which documents settled a
/// document's debt without referring to it.
pub trait Scope {
    /// Whether the caller may read the document.
    fn readable(&self, doc: &Document) -> bool;
    /// The settlements that involve `doc` by the settlement order within the contract: the
    /// documents that closed its debt are its children in the group «За розрахунками», and the
    /// debts it closed are its parents. There are none by default.
    fn settlements(&self, ctx: &ReadCtx<'_>, doc: &Document) -> Result<Vec<Settled>> {
        let _ = (ctx, doc);
        Ok(Vec::new())
    }
}

/// A child of a node before it is shown: its document, the link and the group.
struct Child {
    doc: Document,
    link: Option<NodeLink>,
    settlement: Option<Amount>,
    group: Group,
}

/// The walk: the documents read once, the shown ones, the budget left.
struct Walk<'c, 'a, S: Scope + ?Sized> {
    ctx: &'c ReadCtx<'a>,
    scope: &'c S,
    budget: Budget,
    docs: HashMap<Id, Option<Document>>,
    /// The settlements of each document asked about (the scope computes them once).
    settled: HashMap<Id, Vec<Settled>>,
    shown: HashSet<Id>,
    nodes: usize,
    /// The documents on the paths from the roots to the document of the request.
    path: HashSet<Id>,
    current: Id,
}

impl<S: Scope + ?Sized> Walk<'_, '_, S> {
    fn doc(&mut self, id: &Id) -> Result<Option<Document>> {
        if let Some(d) = self.docs.get(id) {
            return Ok(d.clone());
        }
        // The head: the walk reads the links, the dates and the numbers, not the table parts.
        let d = self.ctx.document_head_opt(id)?;
        self.docs.insert(*id, d.clone());
        Ok(d)
    }

    /// The settlements of `doc` ([`Scope::settlements`]), fetched once per document.
    fn settlements(&mut self, doc: &Document) -> Result<Vec<Settled>> {
        if let Some(s) = self.settled.get(&doc.id) {
            return Ok(s.clone());
        }
        let s = self.scope.settlements(self.ctx, doc)?;
        self.settled.insert(doc.id, s.clone());
        Ok(s)
    }

    /// Groups the edges into pairs: each document with its link (the kinds and the field).
    fn pairs(edges: Vec<Edge>) -> Vec<(Id, NodeLink)> {
        let mut by_doc: Vec<(Id, Vec<Edge>)> = Vec::new();
        for e in edges {
            match by_doc.iter_mut().find(|(d, _)| *d == e.doc) {
                Some((_, list)) => list.push(e),
                None => by_doc.push((e.doc, vec![e])),
            }
        }
        by_doc
            .into_iter()
            .map(|(doc, mut list)| {
                list.sort_by(|a, b| (a.kind, &a.field).cmp(&(b.kind, &b.field)));
                let first = &list[0];
                let mut also: Vec<LinkKind> = list
                    .iter()
                    .map(|e| e.kind)
                    .filter(|k| *k != first.kind)
                    .collect();
                also.dedup();
                let link = NodeLink {
                    kind: first.kind,
                    field: (!first.field.is_empty()).then(|| first.field.clone()),
                    also,
                };
                (doc, link)
            })
            .collect()
    }

    /// The readable children of `doc`. A child of a type the caller may not read is replaced by its
    /// own children (each with the kind of its own link).
    fn children(&mut self, doc: &Document) -> Result<Vec<Child>> {
        let mut out = Vec::new();
        let mut seen: HashSet<Id> = HashSet::from([doc.id]);
        self.children_into(doc, 0, &mut seen, &mut out)?;
        for s in self.settlements(doc)? {
            if s.debt != doc.id {
                continue;
            }
            let (id, amount) = (s.by, s.amount);
            if out.iter().any(|c| c.doc.id == id) || !seen.insert(id) {
                continue;
            }
            if let Some(d) = self.doc(&id)?
                && self.scope.readable(&d)
            {
                out.push(Child {
                    doc: d,
                    link: None,
                    settlement: Some(amount),
                    group: Group::Settlement,
                });
            }
        }
        out.sort_by(|a, b| {
            (a.group, a.doc.date, &a.doc.number, a.doc.id).cmp(&(
                b.group,
                b.doc.date,
                &b.doc.number,
                b.doc.id,
            ))
        });
        Ok(out)
    }

    fn children_into(
        &mut self,
        doc: &Document,
        depth: usize,
        seen: &mut HashSet<Id>,
        out: &mut Vec<Child>,
    ) -> Result<()> {
        if depth > MAX_DEPTH {
            return Ok(());
        }
        for (id, link) in Self::pairs(referring(self.ctx, &doc.id)?) {
            if !seen.insert(id) {
                continue;
            }
            let Some(d) = self.doc(&id)? else { continue };
            if self.scope.readable(&d) {
                out.push(Child {
                    group: Group::Kind(link.kind),
                    doc: d,
                    link: Some(link),
                    settlement: None,
                });
            } else {
                self.children_into(&d, depth + 1, seen, out)?;
            }
        }
        Ok(())
    }

    /// The ancestors of the document, itself included, by every kind of link, up to the maximum
    /// depth.
    fn ancestors(&mut self, id: &Id) -> Result<Vec<Id>> {
        let mut out = vec![*id];
        let mut seen: HashSet<Id> = HashSet::from([*id]);
        let mut front = vec![*id];
        for _ in 0..MAX_DEPTH {
            let mut next = Vec::new();
            for d in &front {
                let mut up: Vec<Id> = referred(self.ctx, d)?.into_iter().map(|e| e.doc).collect();
                // The debts a payment closed: its parents in the group «За розрахунками».
                if let Some(doc) = self.doc(d)? {
                    for s in self.settlements(&doc)? {
                        if s.by == *d {
                            up.push(s.debt);
                        }
                    }
                }
                for u in up {
                    if seen.insert(u) && self.doc(&u)?.is_some() {
                        out.push(u);
                        next.push(u);
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            front = next;
        }
        Ok(out)
    }

    /// The node of `child` with its subtree.
    fn node(&mut self, child: Child) -> Result<Node> {
        let id = child.doc.id;
        let current = id == self.current;
        if !self.shown.insert(id) {
            self.nodes += 1;
            return Ok(Node {
                doc: child.doc,
                link: child.link,
                settlement: child.settlement,
                repeat: true,
                current,
                children: Vec::new(),
                more: Vec::new(),
            });
        }
        self.nodes += 1;
        let (children, more) = self.expand(&child.doc, None, 0)?;
        Ok(Node {
            doc: child.doc,
            link: child.link,
            settlement: child.settlement,
            repeat: false,
            current,
            children,
            more,
        })
    }

    /// The shown children of `doc` (of the group `only`, from `offset` in it) and the rest of
    /// each group.
    fn expand(
        &mut self,
        doc: &Document,
        only: Option<Group>,
        offset: usize,
    ) -> Result<(Vec<Node>, Vec<More>)> {
        let mut groups: Vec<(Group, Vec<Child>)> = Vec::new();
        for c in self.children(doc)? {
            if only.is_some_and(|g| g != c.group) {
                continue;
            }
            match groups.last_mut() {
                Some((g, list)) if *g == c.group => list.push(c),
                _ => groups.push((c.group, vec![c])),
            }
        }
        let mut nodes = Vec::new();
        let mut more = Vec::new();
        for (group, list) in groups {
            // A group's window is its first documents that are not on the path to the requested
            // document; a document on the path is shown in addition, wherever it is in the group. A
            // page of the group (`only`) skips the documents on the path, which the tree already
            // shows. `offset` (the number of documents of the group the caller has) counts them, so
            // they are subtracted: what remains is the number of window documents shown before.
            let on_path = list
                .iter()
                .filter(|c| self.path.contains(&c.doc.id))
                .count();
            let skip = if only.is_some() {
                offset.saturating_sub(on_path)
            } else {
                0
            };
            let mut window = self.budget.group;
            let mut passed = 0usize;
            let mut left = 0usize;
            for c in list {
                if self.path.contains(&c.doc.id) {
                    if only.is_none() {
                        nodes.push(self.node(c)?);
                    }
                    continue;
                }
                if passed < skip {
                    passed += 1;
                    continue;
                }
                if window > 0 && self.nodes < self.budget.nodes {
                    window -= 1;
                    nodes.push(self.node(c)?);
                } else {
                    left += 1;
                }
            }
            if left > 0 {
                more.push(More { group, count: left });
            }
        }
        Ok((nodes, more))
    }
}

/// The documents on the paths from the roots down to `current` (the ancestors that reach it).
fn path_of(ancestors: &[Id]) -> HashSet<Id> {
    ancestors.iter().copied().collect()
}

fn walk<'c, 'a, S: Scope + ?Sized>(
    ctx: &'c ReadCtx<'a>,
    scope: &'c S,
    current: &Id,
    budget: Budget,
) -> Walk<'c, 'a, S> {
    Walk {
        ctx,
        scope,
        budget,
        docs: HashMap::new(),
        settled: HashMap::new(),
        shown: HashSet::new(),
        nodes: 0,
        path: HashSet::new(),
        current: *current,
    }
}

/// The forest of the document `id` (the caller may read it).
pub fn graph<S: Scope + ?Sized>(
    ctx: &ReadCtx<'_>,
    scope: &S,
    id: &Id,
    budget: Budget,
) -> Result<Forest> {
    let mut w = walk(ctx, scope, id, budget);
    let roots = roots(&mut w, id)?;
    let mut out = Vec::new();
    for r in roots {
        out.push(w.node(Child {
            doc: r,
            link: None,
            settlement: None,
            group: Group::Settlement,
        })?);
    }
    Ok(Forest { roots: out })
}

/// The roots of the forest of `id`: its readable ancestors that have no readable ancestor of their
/// own, by date and number, or the document itself if there are none.
fn roots<S: Scope + ?Sized>(w: &mut Walk<'_, '_, S>, id: &Id) -> Result<Vec<Document>> {
    let ancestors = w.ancestors(id)?;
    w.path = path_of(&ancestors);
    let mut roots: Vec<Document> = Vec::new();
    for a in &ancestors {
        let Some(d) = w.doc(a)? else { continue };
        if !w.scope.readable(&d) {
            continue;
        }
        // A readable ancestor of `a` (other than itself) makes it no root.
        let mut higher = false;
        for up in w.ancestors(a)? {
            if up == *a {
                continue;
            }
            if let Some(u) = w.doc(&up)?
                && w.scope.readable(&u)
            {
                higher = true;
                break;
            }
        }
        if !higher {
            roots.push(d);
        }
    }
    if roots.is_empty() {
        // With a cycle of readable documents, take the document itself.
        if let Some(d) = w.doc(id)? {
            roots.push(d);
        }
    }
    roots.sort_by(|a, b| (a.date, &a.number, a.id).cmp(&(b.date, &b.number, b.id)));
    roots.dedup_by(|a, b| a.id == b.id);
    Ok(roots)
}

/// A page of one child group of a document in the forest of another (`links.group.list`): in the
/// forest of the document `forest`, the children of its document `node` in the group `group`, from
/// `offset`.
pub struct GroupPage {
    pub forest: Id,
    pub node: Id,
    pub group: Group,
    pub offset: usize,
}

/// The next page `page` of a child group of a node in a forest: up to [`Budget::group`] documents
/// from its offset, with their subtrees, and how many remain. Documents that the forest already
/// shows are repeats.
pub fn expand<S: Scope + ?Sized>(
    ctx: &ReadCtx<'_>,
    scope: &S,
    page: &GroupPage,
    budget: Budget,
) -> Result<(Vec<Node>, usize)> {
    let (id, node, group, offset) = (&page.forest, &page.node, page.group, page.offset);
    // Collect what the forest shows: the page marks those documents as repeats.
    let mut w = walk(ctx, scope, id, budget);
    let roots = roots(&mut w, id)?;
    for r in roots {
        w.node(Child {
            doc: r,
            link: None,
            settlement: None,
            group: Group::Settlement,
        })?;
    }
    let shown = std::mem::take(&mut w.shown);
    let mut page = walk(ctx, scope, id, budget);
    page.shown = shown;
    // The documents on the path: the tree showed them besides the windows of their groups.
    page.path = std::mem::take(&mut w.path);
    let Some(parent) = page.doc(node)? else {
        return Ok((Vec::new(), 0));
    };
    if !scope.readable(&parent) {
        return Ok((Vec::new(), 0));
    }
    let (nodes, more) = page.expand(&parent, Some(group), offset)?;
    let left = more.iter().map(|m| m.count).sum();
    Ok((nodes, left))
}
