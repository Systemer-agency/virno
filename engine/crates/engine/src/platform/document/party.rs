//! The parties of a document: who they are according to the metadata ([`crate::meta::PartyMeta`]),
//! by name and with their roles.
//!
//! * next to every party field in the header and in every row, the API representation of a document
//!   gets `"<field>$role"` (the code of the role; `null` means no role: a draft without an
//!   operation, or a field not marked yet) and `"<field>$role$"` (the label of the role), plus the
//!   list `parties` of the filled ones ([`decorate`]); they are computed, never stored: the input
//!   drops every key with `$` (`catalog::strip_display`), and `parties` is not a field of the
//!   document;
//! * the journal of documents (`party$` of `doc.list`) and the titles of explanations (the response
//!   for a subject, `explain::Explanations`) name the same people ([`party_of`], [`employees_of`]);
//! * the general mechanisms (the journal, `doc.list {counterparty}`, «на підставі» by a capability,
//!   the VAT of the core) find the deal party of a document by its role `settles` ([`deal_field`],
//!   [`deal_party`]), not by the literal `"counterparty"`.

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::App;
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::Result;
use crate::fields::{Fields, Row};
use crate::meta::party::EMPLOYEE_CATALOG;
use crate::meta::{DocumentTypeMeta, FieldMeta, PartyMeta, PartyRole};
use crate::platform::sql::{self, Sql, SqlParams};

/// Suffix of the role code of a party field in the API representation.
pub const ROLE_SUFFIX: &str = "$role";
/// Suffix of the role label of a party field.
pub const ROLE_LABEL_SUFFIX: &str = "$role$";

/// A filled party of a document (`parties` of the API representation).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocParty {
    pub field: String,
    /// The table part of the row; `None` for the header.
    pub table: Option<String>,
    /// The 0-based index of the row; `None` for the header.
    pub row: Option<usize>,
    pub role: Option<String>,
    #[serde(rename = "role$")]
    pub role_label: Option<String>,
    pub side: Option<crate::meta::PartySide>,
    pub settles: bool,
    pub id: String,
    pub name: String,
}

impl DocParty {
    /// The path of the field: `counterparty`, `expenses.counterparty` (a column of a table, the
    /// form of [`FieldMeta::computed_from`]).
    pub fn path(&self) -> String {
        match &self.table {
            None => self.field.clone(),
            Some(t) => format!("{t}.{}", self.field),
        }
    }
}

/// The code that decides an operation-dependent role in a form: the operation of the document in
/// the header, or the value of the field in the party's own row ([`PartyMeta::role_in_row`]);
/// `None` if it is blank (a draft without an operation).
fn operation_of<'a>(p: &PartyMeta, form: &'a Map<String, Value>) -> Option<&'a str> {
    let field = p.operation_field.as_deref()?;
    form.get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// The role of a party field of the document, or `None` if it has none. `row` is the form that
/// holds the field (the header for a header field, a row of a table for a column). A role that
/// depends on a field of a document named by a header reference ([`PartyMeta::via`]) reads that
/// document; a blank reference, or one to a document that does not exist, gives no role.
pub fn role_of<'a>(
    ctx: &'a (dyn crate::posting::BoundedReads + 'a),
    p: &PartyMeta,
    header: &Row,
    row: &Map<String, Value>,
) -> Result<Option<&'a PartyRole>> {
    let app = ctx.app();
    let code = match p.via.as_deref() {
        Some(via) => {
            // A blank reference names no document; a damaged one is an error, never «no role»: the
            // journal and the form read the values of a stored document that still parse
            // (`crate::document::damage`), and the posting rejects a damaged one.
            let Some(id) = header.get_id(via)? else {
                return Ok(None);
            };
            let Some(referenced) = ctx.document_opt(&id)? else {
                return Ok(None);
            };
            p.role_code(operation_of(p, &referenced.header))
                .and_then(|c| app.party_role(c))
        }
        None => {
            let form: &Map<String, Value> = if p.role_in_row { row } else { header };
            p.role_code(operation_of(p, form))
                .and_then(|c| app.party_role(c))
        }
    };
    Ok(code)
}

/// The party fields of a document type as `(table, field, party)`: the header in the order of the
/// fields, then every table part in its order.
pub fn party_fields(
    meta: &DocumentTypeMeta,
) -> impl Iterator<Item = (Option<&str>, &FieldMeta, &PartyMeta)> {
    let header = meta
        .fields
        .iter()
        .filter_map(|f| f.party.as_ref().map(|p| (None, f, p)));
    let rows = meta.tables.iter().flat_map(|t| {
        t.fields
            .iter()
            .filter_map(move |f| f.party.as_ref().map(|p| (Some(t.name.as_str()), f, p)))
    });
    header.chain(rows)
}

/// The header field of a document type's deal party, the one its metadata declare as
/// `party(…, settles)`; `None` if the type has no deal party (a personnel order, a document the
/// application does not know).
pub fn deal_field(meta: Option<&DocumentTypeMeta>) -> Option<&str> {
    meta?
        .fields
        .iter()
        .find(|f| f.party.as_ref().is_some_and(|p| p.settles))
        .map(|f| f.name.as_str())
}

/// The header field of the deal party of the document type `doc_type` ([`deal_field`]).
pub fn deal_field_of<'a>(app: &'a App, doc_type: &str) -> Option<&'a str> {
    deal_field(app.document_meta(doc_type))
}

/// The deal party of a document: the value of its header field [`deal_field_of`].
pub fn deal_party(app: &App, doc: &Document) -> Result<Option<String>> {
    match deal_field_of(app, &doc.doc_type) {
        Some(field) => doc
            .header
            .opt_text_of(field, &app.doc_field_label(&doc.doc_type, None, field)),
        None => Ok(None),
    }
}

/// The deal party of a document as an id ([`deal_party`]); `None` if there is no deal party or it
/// is blank. A stored value that is no id is an error naming the field by its label, not «no
/// party»: the VAT status of the counterparty, the rate of a supply abroad, the lines of the VAT
/// return and the settlements read the party here, and reading a damaged one as none would change
/// them silently.
pub fn deal_party_id(app: &App, doc: &Document) -> Result<Option<kernel::Id>> {
    let Some(field) = deal_field_of(app, &doc.doc_type) else {
        return Ok(None);
    };
    doc.header.get_id(field).map_err(|e| {
        crate::typed::labeled(e, field, &app.doc_field_label(&doc.doc_type, None, field))
    })
}

/// The roles that the party fields in a document header have now, declared on the field or taken
/// from the operation of the document, each once, in the order of the fields. A blank field counts
/// too, because the role comes from the operation. A payment of dividends gives «Учасник», a
/// payment of a tax «Казначейство», an advance to an accountable person «Підзвітна особа»: they
/// show what the document is, for the «на підставі» rules of other types.
pub fn header_roles<'a>(
    ctx: &'a (dyn crate::posting::BoundedReads + 'a),
    doc: &Document,
) -> Result<Vec<&'a PartyRole>> {
    let Some(meta) = ctx.app().document_meta(&doc.doc_type) else {
        return Ok(Vec::new());
    };
    let mut out: Vec<&PartyRole> = Vec::new();
    for f in &meta.fields {
        let Some(p) = &f.party else { continue };
        if let Some(role) = role_of(ctx, p, &doc.header, &doc.header)?
            && !out.iter().any(|r| r.code == role.code)
        {
            out.push(role);
        }
    }
    Ok(out)
}

/// The filled parties of a document: the header in the order of the fields, then the table parts
/// in their order, the rows by index.
pub fn parties(ctx: &ReadCtx<'_>, doc: &Document) -> Result<Vec<DocParty>> {
    parties_named(ctx, doc, &|_, _, _| None)
}

/// The name of a party the caller already has: `(table, row, field)` → the display value
/// `field$` of the API representation.
type KnownName<'a> = &'a dyn Fn(Option<&str>, Option<usize>, &str) -> Option<String>;

/// [`parties`] with the names the caller already has ([`KnownName`]); the others are read.
fn parties_named(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    known: KnownName<'_>,
) -> Result<Vec<DocParty>> {
    let app = ctx.app();
    let Some(meta) = app.document_meta(&doc.doc_type) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut push = |table: Option<&str>,
                    row: Option<usize>,
                    f: &FieldMeta,
                    p: &PartyMeta,
                    r: &Row|
     -> Result<()> {
        let Some(id) = r.opt_text_of(&f.name, &f.label)? else {
            return Ok(());
        };
        let name = match known(table, row, &f.name) {
            Some(n) => n,
            None => ctx.repr(&id)?,
        };
        let role = role_of(ctx, p, &doc.header, r)?;
        out.push(DocParty {
            field: f.name.clone(),
            table: table.map(str::to_string),
            row,
            role: role.map(|r| r.code.to_string()),
            role_label: role.map(|r| r.label.to_string()),
            side: role.and_then(|r| r.side),
            settles: p.settles,
            name,
            id,
        });
        Ok(())
    };
    for f in &meta.fields {
        if let Some(p) = &f.party {
            push(None, None, f, p, &doc.header)?;
        }
    }
    for t in &meta.tables {
        let fields: Vec<(&FieldMeta, &PartyMeta)> = t
            .fields
            .iter()
            .filter_map(|f| f.party.as_ref().map(|p| (f, p)))
            .collect();
        if fields.is_empty() {
            continue;
        }
        for (i, r) in doc.rows(&t.name).iter().enumerate() {
            for (f, p) in &fields {
                push(Some(&t.name), Some(i), f, p, r)?;
            }
        }
    }
    Ok(out)
}

/// The role keys of the party fields of one form (the header or a row of a table).
fn role_keys(
    ctx: &ReadCtx<'_>,
    fields: &[FieldMeta],
    header: &Row,
    row: &mut Map<String, Value>,
) -> Result<()> {
    for f in fields {
        let Some(p) = &f.party else { continue };
        let role = role_of(ctx, p, header, row)?;
        row.insert(
            format!("{}{ROLE_SUFFIX}", f.name),
            // saturate: a row without a role of the party has none (null)
            role.map_or(Value::Null, |r| json!(r.code)),
        );
        row.insert(
            format!("{}{ROLE_LABEL_SUFFIX}", f.name),
            // saturate: a row without a role of the party has none (null)
            role.map_or(Value::Null, |r| json!(r.label)),
        );
    }
    Ok(())
}

/// Adds the parties to the API representation `json` of `doc`: `<field>$role` and `<field>$role$`
/// for every party field in the header and in every row, and `parties`, the filled ones
/// ([`parties`]).
pub fn decorate(ctx: &ReadCtx<'_>, doc: &Document, json: &mut Value) -> Result<()> {
    let app = ctx.app();
    let Some(meta) = app.document_meta(&doc.doc_type) else {
        return Ok(());
    };
    // The names are the display values `field$` the representation already has.
    let list = {
        let shown: &Value = json;
        let known = |table: Option<&str>, row: Option<usize>, field: &str| -> Option<String> {
            let r = match (table, row) {
                (Some(t), Some(i)) => shown.get("tables")?.get(t)?.get(i)?,
                _ => shown.get("header")?,
            };
            r.get(format!("{field}$"))
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        parties_named(ctx, doc, &known)?
    };
    if let Some(h) = json.get_mut("header").and_then(Value::as_object_mut) {
        role_keys(ctx, &meta.fields, &doc.header, h)?;
    }
    if let Some(tables) = json.get_mut("tables").and_then(Value::as_object_mut) {
        for t in &meta.tables {
            if !t.fields.iter().any(|f| f.party.is_some()) {
                continue;
            }
            if let Some(rows) = tables.get_mut(&t.name).and_then(Value::as_array_mut) {
                for r in rows.iter_mut().filter_map(Value::as_object_mut) {
                    role_keys(ctx, &t.fields, &doc.header, r)?;
                }
            }
        }
    }
    if let Some(obj) = json.as_object_mut() {
        obj.insert("parties".into(), serde_json::to_value(list)?);
    }
    Ok(())
}

/// The employees concerned by a document without a counterparty: the main persons in the header
/// (the performer of an act; an employee field that is not an additional party), otherwise the
/// distinct main persons in the table rows, as one name or as the first one followed by «та ще N».
/// `None` if there are none.
///
/// Fields that are additional parties (`party(…, extra)`: a driver, a replaced employee) do not
/// name the document; a reference to an employee that is not a party (a hidden one, or one of
/// several values) does.
pub fn employees_of(
    ctx: &dyn crate::posting::BoundedReads,
    d: &Document,
) -> Result<Option<String>> {
    let Some(meta) = ctx.app().document_meta(&d.doc_type) else {
        return Ok(None);
    };
    let names = |f: &FieldMeta| {
        f.ref_type.as_deref() == Some(EMPLOYEE_CATALOG) && f.party.as_ref().is_none_or(|p| !p.extra)
    };
    let mut ids: Vec<String> = Vec::new();
    for f in meta.fields.iter().filter(|f| names(f)) {
        if let Some(v) = d.header.opt_text_of(&f.name, &f.label)? {
            ids.push(v);
        }
    }
    if ids.is_empty() {
        for t in &meta.tables {
            for f in t.fields.iter().filter(|f| names(f)) {
                for row in d.rows(&t.name) {
                    if let Some(v) = row.opt_text_of(&f.name, &f.label)?
                        && !ids.contains(&v)
                    {
                        ids.push(v);
                    }
                }
            }
            if !ids.is_empty() {
                break;
            }
        }
    }
    let Some(first) = ids.first() else {
        return Ok(None);
    };
    let name = ctx.repr(first)?;
    Ok(Some(match ids.len() {
        1 => name,
        n => format!("{name} та ще {}", n - 1),
    }))
}

/// Whom a document concerns: the deal party of its header ([`deal_party`]), else
/// [`employees_of`].
pub fn party_of(ctx: &ReadCtx<'_>, d: &Document) -> Result<Option<String>> {
    match deal_party(ctx.app(), d)? {
        Some(cp) => ctx.repr(&cp).map(Some),
        None => employees_of(ctx, d),
    }
}

/// The SQL expression of the deal party of a stored document (`pri_core_documents.body`): the
/// header field of the deal party of its type ([`deal_field`]), or `NULL` for a type without one
/// (and for a type the application does not know). The value is the text of the key generator
/// ([`sql::header_value`]) qualified by the table (`pri_core_documents.body`), because the
/// expression is also used inside a subquery of `pri_core_catalog_items`, which has its own `type`.
/// It orders a page of the journal by the name of the party (a filter by the party reads the index
/// of the parties, [`party_sql`]).
pub(crate) fn deal_party_sql(app: &App, p: &mut SqlParams) -> Sql {
    // The types by the field of their deal party (a name that is no plain name of the metadata is
    // no field the generator reads: skipped).
    let mut by_field: indexmap::IndexMap<String, (Sql, Vec<&str>)> = indexmap::IndexMap::new();
    for m in app.document_metas() {
        let Some(name) = deal_field(Some(m)) else {
            continue;
        };
        let Some(value) = sql::header_value("pri_core_documents", name) else {
            continue;
        };
        by_field
            .entry(name.to_string())
            .or_insert((value, Vec::new()))
            .1
            .push(&m.code);
    }
    if by_field.is_empty() {
        return Sql::lit("NULL");
    }
    let mut arms: Vec<Sql> = Vec::new();
    for (_, (expr, types)) in by_field {
        let phs: Vec<String> = types.iter().map(|t| p.push(t.to_string())).collect();
        arms.push(crate::sql!(
            "WHEN pri_core_documents.type IN ({}) THEN {}",
            phs.join(","),
            expr.sql_text()
        ));
    }
    crate::sql!("(CASE {} ELSE NULL END)", Sql::join(arms, " ").sql_text())
}

/// `(type, field) IN (VALUES …)` over the pairs, passed as parameters; `0` if there are none.
fn pairs_in(pairs: &[(&str, String)], alias: &'static str, p: &mut SqlParams) -> Sql {
    let values: Vec<String> = pairs
        .iter()
        .map(|(t, f)| format!("({}, {})", p.push(t.to_string()), p.push(f.clone())))
        .collect();
    if values.is_empty() {
        return Sql::lit("0");
    }
    crate::sql!(
        "({alias}type, {alias}field) IN (VALUES {})",
        values.join(", ")
    )
}

/// The pairs `(type, field)` of the deal party of every type ([`deal_field`]).
fn deal_pairs(app: &App) -> Vec<(&str, String)> {
    app.document_metas()
        .filter_map(|m| deal_field(Some(m)).map(|f| (m.code.as_str(), f.to_string())))
        .collect()
}

/// The condition «the deal party of the document is `item`» (`doc.list {counterparty}`). It reads
/// the index of the parties (`drv_core_document_refs`, form B), so it reaches the documents of the
/// party without reading the bodies of every document.
pub(crate) fn deal_sql(
    app: &App,
    org: Option<&kernel::Id>,
    item: crate::typed::AnyItemRef,
    p: &mut SqlParams,
) -> Sql {
    let item_ph = p.push(item.id().to_string());
    let org = match org {
        Some(o) => crate::sql!(" AND org_id = {}", p.push(o.to_string())),
        None => Sql::lit(""),
    };
    let pairs = pairs_in(&deal_pairs(app), "", p);
    crate::sql!(
        "id IN (SELECT doc_id FROM drv_core_document_refs WHERE item_id = {item_ph}{} \
         AND party = 1 AND {})",
        org.sql_text(),
        pairs.sql_text()
    )
}

/// The condition «the name of the deal party of the document contains `search`» (the search of the
/// journal). It finds the cards whose name has the text through the index of the searched texts of
/// the cards instead of scanning every card (`catalog::texts`: a text of 3 or more characters
/// matches anywhere in the name, as «банк» in «ПриватБанк»; one of 1–2 characters matches the start
/// of a word in it), then their documents through the index of the parties. `None` if the text
/// narrows nothing (1–2 characters without a letter or a digit).
pub(crate) fn deal_named_sql(
    app: &App,
    org: Option<&kernel::Id>,
    search: &str,
    p: &mut SqlParams,
) -> Option<Sql> {
    // Case and the kind of the apostrophe do not matter.
    let named = crate::platform::catalog::texts::cards_with_sql(search, Some("name"), None, p)?;
    let org = match org {
        Some(o) => crate::sql!(" AND org_id = {}", p.push(o.to_string())),
        None => Sql::lit(""),
    };
    let pairs = pairs_in(&deal_pairs(app), "", p);
    Some(crate::sql!(
        "id IN (SELECT doc_id FROM drv_core_document_refs WHERE item_id IN ({}){} \
         AND party = 1 AND {})",
        named.sql_text(),
        org.sql_text(),
        pairs.sql_text()
    ))
}

/// The condition «the document has the party `party` (any party field of the header or of the rows)
/// with the role `role`» (`doc.list {party, partyRole}`); without `party`, any party with the role.
/// It reads the index of the parties (`drv_core_document_refs`, where the role of each party is a
/// column). Only a role read through another document ([`crate::meta::PartyMeta::via`]: an
/// adjustment, by the operation of its tax invoice) also reads that document, using the expressions
/// of the keys of search of the two fields (`store::keys`).
pub(crate) fn party_sql(
    app: &App,
    org: Option<&kernel::Id>,
    types: Option<&[String]>,
    party: Option<&str>,
    role: Option<&str>,
    p: &mut SqlParams,
) -> Sql {
    let mut conds: Vec<String> = vec!["party = 1".into()];
    if let Some(id) = party {
        conds.push(format!("item_id = {}", p.push(id.to_string())));
    }
    if let Some(o) = org {
        conds.push(format!("org_id = {}", p.push(o.to_string())));
    }
    if let Some(ts) = types.filter(|t| !t.is_empty()) {
        let phs: Vec<String> = ts.iter().map(|t| p.push(t.clone())).collect();
        conds.push(format!("type IN ({})", phs.join(", ")));
    }
    if let Some(r) = role {
        let mut arms = vec![format!("role = {}", p.push(r.to_string()))];
        for m in app.document_metas() {
            if types.is_some_and(|t| !t.is_empty() && !t.contains(&m.code)) {
                continue;
            }
            for (table, f, pm) in party_fields(m) {
                let Some(via) = pm.via.as_deref() else {
                    continue;
                };
                let ops = pm.operations_of(r);
                // saturate: a party declaration without its own operation field reads «operation»
                let op_field = pm.operation_field.as_deref().unwrap_or("operation");
                if ops.is_empty() || table.is_some() {
                    continue;
                }
                let (Some(via_expr), Some(op_expr)) = (
                    sql::header_value("x", via),
                    sql::header_value("v", op_field),
                ) else {
                    continue;
                };
                let phs: Vec<String> = ops.iter().map(|c| p.push(c.to_string())).collect();
                let op = if ops.contains(&crate::meta::BLANK_VALUE) {
                    crate::sql!("COALESCE({}, '')", op_expr.sql_text())
                } else {
                    op_expr
                };
                let (ty, field) = (p.push(m.code.clone()), p.push(f.name.clone()));
                arms.push(format!(
                    "(role = '' AND type = {ty} AND field = {field} AND EXISTS (SELECT 1 FROM \
                     pri_core_documents x JOIN pri_core_documents v ON v.id = {} \
                     WHERE x.id = drv_core_document_refs.doc_id AND {} IN ({})))",
                    via_expr.sql_text(),
                    op.sql_text(),
                    phs.join(", ")
                ));
            }
        }
        conds.push(format!("({})", arms.join(" OR ")));
    }
    crate::sql!(
        "id IN (SELECT doc_id FROM drv_core_document_refs WHERE {})",
        conds.join(" AND ")
    )
}

/// The party `party` (or, without it, any party with the role `role`) in a document, as a row of
/// `doc.list {party}` shows it: its first occurrence (the header in the order of the fields, then
/// the table parts) and all its roles in the document, without repeats.
#[derive(Debug, Clone, PartialEq)]
pub struct PartyMatch {
    /// The first occurrence. Its `name` is not read, because the row takes the party's name from
    /// the filter.
    pub first: DocParty,
    pub roles: Vec<String>,
}

/// The [`PartyMatch`] of `doc`, or `None` if the document does not have the party.
pub fn party_match(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    party: Option<&str>,
    role: Option<&str>,
) -> Result<Option<PartyMatch>> {
    // The row of the journal takes the party's name from the filter, so no names are read.
    let all = parties_named(ctx, doc, &|_, _, _| Some(String::new()))?;
    let of_person: Vec<&DocParty> = all
        .iter()
        .filter(|x| party.is_none_or(|id| x.id == id))
        .collect();
    let Some(first) = of_person
        .iter()
        .find(|x| role.is_none_or(|r| x.role.as_deref() == Some(r)))
    else {
        return Ok(None);
    };
    let mut roles: Vec<String> = Vec::new();
    for x in of_person
        .iter()
        .filter(|x| party.is_some() || x.id == first.id)
    {
        if let Some(r) = &x.role
            && !roles.contains(r)
        {
            roles.push(r.clone());
        }
    }
    Ok(Some(PartyMatch {
        first: (*first).clone(),
        roles,
    }))
}
