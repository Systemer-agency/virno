//! Т6 mode `Covers`, of the coverage family: a consequence document does not cover more than its
//! basis. For every basis and key, the sum of the shares of the **posted** consequences is at most
//! what the basis offers: the customs declarations of a receipt by item ≤ the receipt, the
//! adjustments of a tax invoice ≤ the invoice, the returns of a sale ≤ the sale, the tax invoices
//! of a contract ≤ its first event. It is the mode of Т6 without a deadline: the consequence covers
//! the basis immediately, so the check is at the write (`Cm`), not after a term
//! (`CoverageByDeadline`).
//!
//! Declared as data ([`Covers::new`], a constant):
//!
//! * the basis and what it offers ([`Offer`]): either a posted document of the declared types
//!   offers its [`Share`] (a column of a table by the key columns, a header value, the owner's
//!   function of the document), or the owner's function gives the offer of any basis (a contract,
//!   the first event of a contract);
//! * the consequences ([`Claim`]): a document type, where it names its basis ([`BasisRef`]: a
//!   header field, `based_on`, a column of the table it claims by) and its share;
//! * the key: the values of the key columns (the item, the line of the basis), the same number on
//!   both sides. `Covers::new` and `Claim::new` reject a declaration whose sides do not match **at
//!   compile time** (a `const` declaration that panics in const evaluation does not build).
//!
//! **What is judged.** For a recorder of a consequence type, every basis it names and every key in
//! its share: `claimed > offered` is a finding of the consequence, so the accountant fixes the
//! document being written. For a recorder of a basis type, every key of the basis whose
//! consequences now claim more than it offers: the basis was edited down or unposted under its
//! consequences. The rule judges the documents themselves, not only the rows of the recorder
//! ([`super::super::Invariant::judges_documents`]), so it runs on an unposted recorder too.
//!
//! **The differential commit**. The commit blocks only a finding the transaction made new or worse.
//! «Before» is the state of the database before the transaction: the commit keeps every document as
//! it was before its first write in the transaction ([`CheckCtx::document_judged`]) and evaluates
//! the rule once more against that state. So reposting a document with an old excess that it does
//! not grow is recorded, not blocked; a repost that grows the excess (a larger quantity, a second
//! declaration on the same batch, the basis edited down or unposted) is blocked.
//!
//! **Concurrency.** Every writing call takes the write lock of the database first
//! (`BEGIN IMMEDIATE`, `platform::api::rpc::tx`), and the rule reads the consequences inside the
//! transaction it judges, before its commit. So two consequences of one basis posted at the same
//! time by two clients are judged one after the other, and the second sees the first committed
//! (`engine/tests/it/integrity_covers.rs`, `two_writers_cannot_overcover_one_basis`).
//!
//! The finding has the key `{basis, key}`, the excess as its magnitude, the figures
//! `{basis, key, offered, claimed, own, excess}` and, as its field, the table (or header field) of
//! the judged document's share. A finding of a consequence links to its basis.
//!
//! The document types of the declaration are its legal paths
//! ([`super::super::RuleMeta::legal_paths`]): the documents that carry the operations of the rule
//! are the consequences and the basis documents.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use kernel::{Decimal, Exact, Id};
use serde_json::json;

use super::super::meta::RuleMeta;
use super::super::names::DocPart;
use super::super::{CheckCtx, DeclaredNames, Finding, Invariant, InvariantKind, RecorderData};
use crate::codes::CodeEnum;
use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::platform::closing::Link;
use crate::platform::document::Document;
use crate::platform::typed::AnyDocRef;

/// The values of the key columns of a share, in the order of the declaration (an id, a code or a
/// number as text; `""` for a missing value).
pub type CoverKey = Vec<String>;

/// The share of a document by key: (key, quantity or amount), keys may repeat (they are summed).
pub type Parts = Vec<(CoverKey, Decimal)>;

/// How much of a key a document offers or claims.
#[derive(Clone, Copy)]
pub enum Share {
    /// The sum of the column `value` over the rows of `table`, grouped by the values of the `key`
    /// columns.
    Table {
        table: &'static str,
        key: &'static [&'static str],
        value: &'static str,
    },
    /// A value of the header; the key is empty (it stands for the document as a whole).
    Header(&'static str),
    /// The owner's function: the share of the document that concerns the basis (the second
    /// argument), with keys of `arity` values.
    Custom {
        arity: usize,
        f: fn(&Document, &Id) -> Result<Parts>,
    },
}

impl Share {
    /// The number of values in a key.
    pub const fn arity(&self) -> usize {
        match self {
            Share::Table { key, .. } => key.len(),
            Share::Header(_) => 0,
            Share::Custom { arity, .. } => *arity,
        }
    }

    /// The field of a finding: the table or the header field the accountant corrects.
    fn field(&self) -> Option<&'static str> {
        match self {
            Share::Table { table, .. } => Some(table),
            Share::Header(name) => Some(name),
            Share::Custom { .. } => None,
        }
    }

    /// The share of `d` for `basis`. `of` is the column that names the basis of each row (only the
    /// rows that name `basis` count).
    fn parts(&self, app: &crate::App, d: &Document, basis: &Id, of: Option<&str>) -> Result<Parts> {
        let parts = match self {
            Share::Table { table, key, value } => {
                let basis = basis.to_string();
                let label = |c: &str| app.doc_field_label(&d.doc_type, Some(table), c);
                let mut out = Vec::new();
                for row in d.rows(table) {
                    if let Some(c) = of
                        && row.text_of(c, &label(c))? != basis
                    {
                        continue;
                    }
                    let k: CoverKey = key
                        .iter()
                        .map(|c| row.text_of(c, &label(c)))
                        .collect::<Result<_>>()?;
                    out.push((k, row.get_decimal(value)?));
                }
                out
            }
            Share::Header(name) => vec![(Vec::new(), d.header.get_decimal(name)?)],
            Share::Custom { f, .. } => f(d, basis)?,
        };
        let arity = self.arity();
        if let Some((k, _)) = parts.iter().find(|(k, _)| k.len() != arity) {
            return Err(Error::internal(format!(
                "покриття: ключ {k:?} документа {} має {} значень, а оголошено {arity}",
                d.id,
                k.len()
            )));
        }
        Ok(parts)
    }

    fn declared(&self, names: DeclaredNames, doc_type: &'static str) -> DeclaredNames {
        match self {
            Share::Table { table, key, value } => {
                let mut names = names.type_value(doc_type, DocPart::Column(table), value);
                for k in *key {
                    names = names.type_value(doc_type, DocPart::Column(table), k);
                }
                names
            }
            Share::Header(name) => names.type_value(doc_type, DocPart::Header, name),
            Share::Custom { .. } => names,
        }
    }
}

/// Where a consequence names its basis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BasisRef {
    /// A header field holding the id of the basis.
    Header(&'static str),
    /// `based_on` of the document.
    BasedOn,
    /// A column in the rows of the share's table ([`Share::Table`]): each row covers the basis it
    /// names.
    Column(&'static str),
}

/// What a basis offers.
#[derive(Clone, Copy)]
pub enum Offer {
    /// A posted document of one of `types` offers its share; an unposted one (or a document of
    /// another type) offers nothing.
    Document {
        types: &'static [&'static str],
        share: Share,
    },
    /// The owner's capacity of a basis, given (organization, basis), such as a contract or the
    /// first event of a contract, with keys of `arity` values. It reads the database as the check
    /// finds it; a basis that is not a document is judged only when its consequences are written.
    Custom {
        arity: usize,
        f: fn(&CheckCtx<'_>, &Id, &Id) -> Result<Parts>,
    },
}

impl Offer {
    /// A posted document of `types` offers `share`.
    pub const fn document(types: &'static [&'static str], share: Share) -> Self {
        assert!(!types.is_empty(), "покриття: підстава без типів документів");
        Offer::Document { types, share }
    }

    pub const fn arity(&self) -> usize {
        match self {
            Offer::Document { share, .. } => share.arity(),
            Offer::Custom { arity, .. } => *arity,
        }
    }

    fn types(&self) -> &'static [&'static str] {
        match self {
            Offer::Document { types, .. } => types,
            Offer::Custom { .. } => &[],
        }
    }
}

/// A consequence: a document type that covers a part of its basis.
#[derive(Clone, Copy)]
pub struct Claim {
    pub doc_type: &'static str,
    pub basis: BasisRef,
    pub share: Share,
}

impl Claim {
    /// `doc_type` names its basis by `basis` and claims `share` of it. A basis named by a column
    /// needs the share of that table.
    pub const fn new(doc_type: &'static str, basis: BasisRef, share: Share) -> Self {
        assert!(
            !matches!(basis, BasisRef::Column(_)) || matches!(share, Share::Table { .. }),
            "покриття: підстава в колонці рядка потребує частки з таблиці (Share::Table)"
        );
        Claim {
            doc_type,
            basis,
            share,
        }
    }

    /// The distinct bases `d` names, in order.
    fn bases(&self, d: &Document) -> Result<Vec<Id>> {
        Ok(match self.basis {
            BasisRef::Header(field) => d.header.get_id(field)?.into_iter().collect(),
            BasisRef::BasedOn => d.based_on.into_iter().collect(),
            BasisRef::Column(column) => {
                let Share::Table { table, .. } = self.share else {
                    return Ok(Vec::new());
                };
                let mut seen = BTreeSet::new();
                let mut out = Vec::new();
                for row in d.rows(table) {
                    if let Some(id) = row.get_id(column)?
                        && seen.insert(id)
                    {
                        out.push(id);
                    }
                }
                out
            }
        })
    }

    /// The share of `d` for `basis`.
    fn parts(&self, app: &crate::App, d: &Document, basis: &Id) -> Result<Parts> {
        let of = match self.basis {
            BasisRef::Column(c) => Some(c),
            BasisRef::Header(_) | BasisRef::BasedOn => None,
        };
        self.share.parts(app, d, basis, of)
    }

    /// The ids of the posted documents of the type that name `basis` in the current database; when
    /// the check judges the state before the transaction, it also adds the documents the
    /// transaction changed. A field naming the basis is a link of the type (`links::meta`), so it
    /// is read through the index of document links (`drv_core_document_refs`, the field by its path
    /// `<table>.<column>`), not from the bodies of every document of the type. The base document
    /// «на підставі» is read from its column.
    fn find(&self, ctx: &CheckCtx<'_>, org: &Id, basis: AnyDocRef) -> Result<Vec<Id>> {
        const BY_LINK: &str = "SELECT id FROM pri_core_documents WHERE id IN (
             SELECT doc_id FROM drv_core_document_refs
              WHERE item_id = ?1 AND org_id = ?2 AND type = ?3 AND field = ?4)
           AND status = ?5";
        const BY_BASE: &str = "SELECT id FROM pri_core_documents
          WHERE type = ?3 AND org_id = ?2 AND status = ?4 AND based_on_id = ?1";
        let basis = basis.id();
        let posted = crate::DocStatus::Posted.sql();
        let field = match self.basis {
            BasisRef::Header(field) => field.to_string(),
            BasisRef::Column(column) => {
                let Share::Table { table, .. } = self.share else {
                    return Ok(Vec::new());
                };
                format!("{table}.{column}")
            }
            BasisRef::BasedOn => {
                let mut stmt = ctx.read.conn().prepare_cached(BY_BASE)?;
                let ids = stmt
                    .query_map(rusqlite::params![basis, org, self.doc_type, posted], |r| {
                        r.get(0)
                    })?
                    .collect::<rusqlite::Result<Vec<Id>>>()?;
                return Ok(ids);
            }
        };
        if crate::platform::links::index::kind_of(ctx.read.app(), self.doc_type, &field).is_none() {
            return Err(Error::internal(format!(
                "покриття: поле «{field}» типу «{}» не є зв'язком документа (links::meta) — \
                 підставу шукають за індексом зв'язків",
                self.doc_type
            )));
        }
        let mut stmt = ctx.read.conn().prepare_cached(BY_LINK)?;
        let ids = stmt
            .query_map(
                rusqlite::params![basis, org, self.doc_type, field, posted],
                |r| r.get(0),
            )?
            .collect::<rusqlite::Result<Vec<Id>>>()?;
        Ok(ids)
    }
}

/// Which side of the declaration the judged document is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judged {
    /// The basis: its consequences claim more than it offers.
    Basis,
    /// A consequence: with its share the consequences of its basis claim more than the basis
    /// offers.
    Claim,
}

/// What the finding's message is about.
#[derive(Debug, Clone)]
pub struct Excess<'a> {
    pub doc: &'a RecorderData,
    pub judged: Judged,
    pub basis: Id,
    /// The title of the basis («Надходження товарів НТ-000024 від 05.03.2026») or its name.
    pub basis_title: String,
    pub key: &'a [String],
    /// The display names of the key values (a catalog item, a document; the text as is).
    pub key_names: Vec<String>,
    /// What the basis offers for the key.
    pub offered: Exact,
    /// The total of the shares of all posted consequences of the basis for the key.
    pub claimed: Exact,
    /// The share of the judged consequence (0 for the basis).
    pub own: Exact,
    /// `claimed − offered` (> 0).
    pub excess: Exact,
}

/// The declaration of a rule «the consequences do not cover more than the basis» (a constant).
/// See the module documentation.
#[derive(Clone, Copy)]
pub struct Covers {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub offer: Offer,
    pub claims: &'static [Claim],
    pub message: fn(&Excess<'_>) -> String,
    pub cause: &'static str,
    pub fix: &'static str,
    pub finish: Option<fn(Finding, &Excess<'_>) -> Finding>,
    /// The metadata (gate, outcome, norms, cases); the template fills the kind and the legal
    /// paths (the types of the declaration).
    pub meta: fn(RuleMeta) -> RuleMeta,
}

fn no_meta(m: RuleMeta) -> RuleMeta {
    m
}

fn default_message(e: &Excess<'_>) -> String {
    let key = if e.key_names.is_empty() {
        String::new()
    } else {
        format!(" ({})", e.key_names.join(", "))
    };
    format!(
        "Документи на підставі «{}»{key} покривають {}, а підстава — лише {} (більше на {})",
        e.basis_title,
        e.claimed.decimal().normalize(),
        e.offered.decimal().normalize(),
        e.excess.decimal().normalize()
    )
}

impl Covers {
    /// A rule that the consequences `claims` do not cover more than a basis that offers `offer`.
    /// The keys of every claim have as many values as the keys of the offer (checked at compile
    /// time).
    pub const fn new(
        code: &'static str,
        label: &'static str,
        norm: &'static str,
        offer: Offer,
        claims: &'static [Claim],
    ) -> Self {
        assert!(!claims.is_empty(), "покриття: немає документів-наслідків");
        let arity = offer.arity();
        let mut i = 0;
        while i < claims.len() {
            assert!(
                claims[i].share.arity() == arity,
                "покриття: ключ наслідку має інше число значень, ніж ключ підстави"
            );
            i += 1;
        }
        Covers {
            code,
            label,
            norm,
            offer,
            claims,
            message: default_message,
            cause: "",
            fix: "",
            finish: None,
            meta: no_meta,
        }
    }

    pub const fn message(self, message: fn(&Excess<'_>) -> String) -> Self {
        Covers { message, ..self }
    }

    pub const fn cause(self, cause: &'static str) -> Self {
        Covers { cause, ..self }
    }

    pub const fn fix(self, fix: &'static str) -> Self {
        Covers { fix, ..self }
    }

    pub const fn finish(self, finish: fn(Finding, &Excess<'_>) -> Finding) -> Self {
        Covers {
            finish: Some(finish),
            ..self
        }
    }

    pub const fn meta(self, meta: fn(RuleMeta) -> RuleMeta) -> Self {
        Covers { meta, ..self }
    }

    /// What `basis` offers and what its consequences claim, by key, in the state the check
    /// judges; computed once per check and basis.
    fn totals(&self, ctx: &CheckCtx<'_>, org: &Id, basis: AnyDocRef) -> Result<Rc<Totals>> {
        let basis = &basis.id();
        let memo = ctx.shared_typed::<RefCell<HashMap<Id, Rc<Totals>>>>(
            &format!("covers:{}", self.code),
            Default::default,
        );
        if let Some(t) = memo.borrow().get(basis) {
            return Ok(Rc::clone(t));
        }
        let mut totals = Totals::default();
        let offered = match self.offer {
            Offer::Document { types, share } => match ctx.document_judged(basis)? {
                Some(d) if d.is_posted() && types.contains(&d.doc_type.as_str()) => {
                    share.parts(ctx.read.app(), &d, basis, None)?
                }
                _ => Vec::new(),
            },
            Offer::Custom { arity, f } => {
                let parts = f(ctx, org, basis)?;
                if let Some((k, _)) = parts.iter().find(|(k, _)| k.len() != arity) {
                    return Err(Error::internal(format!(
                        "покриття {}: ключ {k:?} підстави {basis} має {} значень, а оголошено {arity}",
                        self.code,
                        k.len()
                    )));
                }
                parts
            }
        };
        for (k, v) in offered {
            *totals.offered.entry(k).or_default() += v;
        }
        let changed = ctx.documents_changed();
        for claim in self.claims {
            let mut ids: BTreeSet<Id> = claim
                .find(ctx, org, AnyDocRef(*basis))?
                .into_iter()
                .collect();
            ids.extend(changed.iter().copied());
            for id in ids {
                let Some(d) = ctx.document_judged(&id)? else {
                    continue;
                };
                if !d.is_posted() || d.doc_type != claim.doc_type || d.org != *org {
                    continue;
                }
                if !claim.bases(&d)?.contains(basis) {
                    continue;
                }
                for (k, v) in claim.parts(ctx.read.app(), &d, basis)? {
                    *totals.claimed.entry(k).or_default() += v;
                }
            }
        }
        let totals = Rc::new(totals);
        memo.borrow_mut().insert(*basis, Rc::clone(&totals));
        Ok(totals)
    }

    fn finding(
        &self,
        ctx: &CheckCtx<'_>,
        e: &Excess<'_>,
        field: Option<&'static str>,
    ) -> Result<Finding> {
        let mut f = Finding::new((self.message)(e))
            .key(json!({"basis": e.basis, "key": e.key}))
            .magnitude(e.excess.decimal().normalize())
            .details(json!({
                "basis": e.basis,
                "key": e.key,
                // normalized: the figures do not depend on the scale the quantities were saved in
                "offered": e.offered.decimal().normalize(),
                "claimed": e.claimed.decimal().normalize(),
                "own": e.own.decimal().normalize(),
                "excess": e.excess.decimal().normalize(),
            }));
        if let Some(field) = field {
            f = f.field(field);
        }
        if e.judged == Judged::Claim && ctx.read.document_type_of(&e.basis)?.is_some() {
            f = f.link(Link::Document { id: e.basis });
        }
        if !self.cause.is_empty() {
            f = f.cause(self.cause);
        }
        if !self.fix.is_empty() {
            f = f.fix(self.fix);
        }
        Ok(match self.finish {
            Some(finish) => finish(f, e),
            None => f,
        })
    }

    /// The excess of `at` over what its basis offers (`None` if within it).
    fn excess<'a>(
        &self,
        ctx: &CheckCtx<'_>,
        at: At<'a>,
        totals: &Totals,
    ) -> Result<Option<Excess<'a>>> {
        let offered = totals.offered_of(at.key);
        let claimed = totals.claimed_of(at.key);
        let excess = claimed - offered;
        if excess <= Decimal::ZERO {
            return Ok(None);
        }
        let basis_title = match ctx.read.document_title(&at.basis)? {
            Some(t) => t,
            None => ctx.name(&at.basis.to_string()),
        };
        let key_names = at
            .key
            .iter()
            .map(|v| {
                if Id::parse(v).is_ok() {
                    ctx.name(v)
                } else {
                    v.clone()
                }
            })
            .collect();
        Ok(Some(Excess {
            doc: at.doc,
            judged: at.judged,
            basis: at.basis,
            basis_title,
            key: at.key,
            key_names,
            offered: Exact::new(offered),
            claimed: Exact::new(claimed),
            own: Exact::new(at.own),
            excess: Exact::new(excess),
        }))
    }
}

/// What a finding is judged about: the document, its side, the basis, the key and the document's
/// own share.
struct At<'a> {
    doc: &'a RecorderData,
    judged: Judged,
    basis: Id,
    key: &'a [String],
    own: Decimal,
}

/// What a basis offers and its consequences claim, by key.
#[derive(Debug, Default)]
struct Totals {
    offered: BTreeMap<CoverKey, Decimal>,
    claimed: BTreeMap<CoverKey, Decimal>,
}

impl Totals {
    /// What the basis offers for `key`; nothing for a key it does not have.
    fn offered_of(&self, key: &[String]) -> Decimal {
        match self.offered.get(key) {
            Some(v) => *v,
            None => Decimal::ZERO,
        }
    }

    /// What the consequences claim for `key`: a key none of them has is not claimed.
    fn claimed_of(&self, key: &[String]) -> Decimal {
        match self.claimed.get(key) {
            Some(v) => *v,
            None => Decimal::ZERO,
        }
    }
}

impl Invariant for Covers {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn declared_names(&self) -> DeclaredNames {
        let mut names = DeclaredNames::new().documents(self.offer.types());
        if let Offer::Document { types, share } = self.offer {
            for t in types {
                names = share.declared(names, t);
            }
        }
        for c in self.claims {
            names = names.documents(&[c.doc_type]);
            names = match c.basis {
                BasisRef::Header(field) => names.type_value(c.doc_type, DocPart::Header, field),
                BasisRef::Column(column) => match c.share {
                    Share::Table { table, .. } => {
                        names.type_value(c.doc_type, DocPart::Column(table), column)
                    }
                    Share::Header(_) | Share::Custom { .. } => names,
                },
                BasisRef::BasedOn => names,
            };
            names = c.share.declared(names, c.doc_type);
        }
        names
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn judges_documents(&self) -> bool {
        true
    }

    fn meta(&self) -> RuleMeta {
        let mut paths: Vec<&str> = self.claims.iter().map(|c| c.doc_type).collect();
        for t in self.offer.types() {
            if !paths.contains(t) {
                paths.push(t);
            }
        }
        paths.dedup();
        (self.meta)(RuleMeta::of(self).legal_paths(&paths))
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let is_basis = self.offer.types().contains(&doc.doc_type.as_str());
        let claims: Vec<&Claim> = self
            .claims
            .iter()
            .filter(|c| c.doc_type == doc.doc_type)
            .collect();
        if !is_basis && claims.is_empty() {
            return Ok(());
        }
        if is_basis {
            let totals = self.totals(ctx, &doc.org, AnyDocRef(doc.id))?;
            let field = match self.offer {
                Offer::Document { share, .. } => share.field(),
                Offer::Custom { .. } => None,
            };
            for key in totals.claimed.keys() {
                let at = At {
                    doc,
                    judged: Judged::Basis,
                    basis: doc.id,
                    key,
                    own: Decimal::ZERO,
                };
                if let Some(e) = self.excess(ctx, at, &totals)? {
                    out.push(self.finding(ctx, &e, field)?);
                }
            }
        }
        if claims.is_empty() {
            return Ok(());
        }
        // The consequence in the state the check judges: an unposted one claims nothing.
        let Some(d) = ctx.document_judged(&doc.id)? else {
            return Ok(());
        };
        if !d.is_posted() {
            return Ok(());
        }
        // (basis, key) → own share and the field of the first claim that has it
        let mut own: BTreeMap<(Id, CoverKey), (Decimal, Option<&'static str>)> = BTreeMap::new();
        for claim in &claims {
            for basis in claim.bases(&d)? {
                for (k, v) in claim.parts(ctx.read.app(), &d, &basis)? {
                    let e = own
                        .entry((basis, k))
                        .or_insert((Decimal::ZERO, claim.share.field()));
                    e.0 += v;
                }
            }
        }
        for ((basis, key), (share, field)) in &own {
            if *share <= Decimal::ZERO {
                continue;
            }
            let totals = self.totals(ctx, &doc.org, AnyDocRef(*basis))?;
            let at = At {
                doc,
                judged: Judged::Claim,
                basis: *basis,
                key,
                own: *share,
            };
            if let Some(e) = self.excess(ctx, at, &totals)? {
                out.push(self.finding(ctx, &e, *field)?);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: Share = Share::Table {
        table: "goods",
        key: &["item"],
        value: "qty",
    };

    #[test]
    fn the_arity_of_a_share() {
        assert_eq!(ITEMS.arity(), 1);
        assert_eq!(Share::Header("amount").arity(), 0);
        assert_eq!(Offer::document(&["receipt"], ITEMS).arity(), 1);
    }

    #[test]
    fn a_table_share_counts_only_the_rows_of_the_basis_when_rows_name_it() {
        let basis = Id::new();
        let other = Id::new();
        let mut d = Document::new("decl", Id::new(), chrono::NaiveDate::MIN);
        let rows = d.rows_mut("goods");
        for (of, item, qty) in [(basis, "a", "2"), (other, "a", "5"), (basis, "b", "1.5")] {
            let mut r = crate::fields::Row::new();
            r.insert("of".into(), json!(of.to_string()));
            r.insert("item".into(), json!(item));
            r.insert("qty".into(), json!(qty));
            rows.push(r);
        }
        let claim = Claim::new("decl", BasisRef::Column("of"), ITEMS);
        assert_eq!(claim.bases(&d).unwrap(), vec![basis, other]);
        // A type without metadata: its columns are named by their keys.
        let app = crate::app::AppBuilder::new().build().unwrap();
        let parts = claim.parts(&app, &d, &basis).unwrap();
        assert_eq!(
            parts,
            vec![
                (vec!["a".to_string()], Decimal::from(2)),
                (vec!["b".to_string()], "1.5".parse::<Decimal>().unwrap()),
            ]
        );
    }
}
