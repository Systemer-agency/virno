//! `doc.list {org?, types?, ids?, from?, to?, status?, search?, counterparty?, party?, partyRole?,
//! where?, choice?, choiceAll?, orderBy?, ascending?, includeDeleted?, limit?, offset?, after?}` —
//! the journal of documents.
//!
//! `after` is the `next` cursor of the previous page in moment order. It returns the page after
//! that page's last row, so a document written meanwhile neither repeats nor hides a row (an
//! `offset` would shift). A full page returns its own `next`. With no condition other than the
//! organization, the types and `includeDeleted`, the total is exact, taken from the documents fold
//! (`drv_core_doc_counts`); with any other condition it is counted up to 10 000.
//!
//! `ids` returns only these documents (at most [`MAX_IDS`]): the documents a user opened recently
//! (`ui.prefs` key `recentDocuments`), or an agent's «відкрий ці три документи». The other filters
//! still apply: a document of another organization, of a type the caller may not read, or a deleted
//! one with `includeDeleted: false` is not returned.
//!
//! Parties: `counterparty` filters by the deal party of the header (`party.settles`). `party`
//! matches any party of the header or the rows (a counterparty or an employee, in any role), and
//! `partyRole` narrows it to that role (on its own, any filled party with the role). A document has
//! one row however many fields the party is in. With `party` / `partyRole` the row has `partyRole`,
//! `partyRole$`, `partyField` (the first occurrence, looking at the header fields in order and then
//! the table parts, as `<table>.<field>`) and `partyRoles` (every role of the party, without
//! repeats). Every row with a `counterparty` has `counterparty$role` / `counterparty$role$` (the
//! role of the deal party, `null` if none).
//!
//! `choice` is the context of a document picker: its conditions are added to the filter and
//! returned as `applied`. `orderBy` sorts the whole list on the server (`date`, `number`, `type`,
//! `counterparty`, `total`, `status`, `comment`, `author` (who created it), `operation`,
//! `createdAt`, `changedBy`). Ties follow the moment, so `limit/offset` pages continue the same
//! order. Without `ascending`, the journal goes newest first when ordered by date and A→Z by the
//! other keys.
//!
//! A row of a document in a foreign currency has `currency` (`USD`), and its `total` is in that
//! currency. Print and the journal share one rule for it, `engine::fx::document_currency`: the
//! header `currency`, or the currency of the `contract`, the bank accounts and cash desks.
//!
//! Each row has who created it and when (`createdBy: {id, name} | null`, `createdAt`: the columns
//! «Автор» and «Дата створення») and who changed it last and when (`updatedBy`, `updatedAt`:
//! «Змінив»), read for the whole page in one query. A type that has an operation kind also has it
//! in the row (`operation`, `operation$`: the header field with `FieldRole::Operation`, «Вид
//! операції»). `availableActions` holds the row commands (`copy`, `markDeletion`, `post`, `unpost`,
//! `print`) with the reasons of `doc.get`.
//!
//! Author names are the names of the database users. Everyone who may read the document sees them,
//! as in its version history (`doc.version.list`), so `user.list` is not needed to see who wrote a
//! document in the journal.
//!
//! An unknown parameter is an error of that parameter (1001). Otherwise `doc.list {type: …}`
//! instead of `types: [...]` would silently list every document of the organization.

use chrono::NaiveDate;
use kernel::Id;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

use crate::choice::{ChoiceApplied, ChoiceRequest, list_conds};
use crate::document::{
    DOC_LIST_DEFAULT_LIMIT, DOC_LIST_MAX_LIMIT, DocFilter, DocOrderBy, DocStatus, Document,
};
use crate::error::{Error, FieldError, Result};
use crate::fields::Fields;
use crate::usecase::Query;
use kernel::count::page_bound;

crate::input! {
    #[derive(Debug)]
    pub struct DocListInput {
        org: "uuid",
        types: {"list_of": ["required", "string"]},
        ids: {"list_of": ["required", "uuid"]},
        from: "date",
        to: "date",
        status: {"one_of": DocStatus},
        search: ["string", {"max_length": 200}],
        counterparty: "uuid",
        party: "uuid",
        partyRole: "string",
        r#where: "object",
        choice: "object",
        choiceAll: "boolean",
        orderBy: {"one_of": DocOrderBy},
        ascending: "boolean",
        includeDeleted: "boolean",
        actions: "boolean",
        sums: "boolean",
        limit: "integer",
        offset: "integer",
        after: ["string", {"max_length": 40}],
    }
    objects { choice: crate::meta::choice::ChoiceContext }
    by_metadata { "where": crate::usecase::refs::KeyConditions }
}

/// The moment in the journal cursor (`after`, the `<date>/<seq>` of `next`); valid only in moment
/// order.
fn cursor_of(cursor: &str, by_moment: bool) -> Result<(chrono::NaiveDate, i64)> {
    if !by_moment {
        return Err(Error::field(
            "after",
            "Курсор сторінки — лише для журналу за датою; для іншого порядку — offset",
        ));
    }
    cursor
        .split_once('/')
        .and_then(|(d, s)| Some((d.parse().ok()?, s.parse().ok()?)))
        .ok_or_else(|| {
            Error::field(
                "after",
                format!(
                    "Некоректний курсор сторінки «{cursor}»: очікується next попередньої сторінки"
                ),
            )
        })
}

/// Turns `where` of `doc.list` into conditions on the search keys: a field → `{eq}`, `{in}`,
/// `{notIn}`, `{blank: true}`, `{gte}` or `{lte}`, one condition per field. The query checks that
/// the field is a key of the list's types (1001 «поле не індексоване»).
fn key_filters(w: &serde_json::Map<String, Value>) -> Result<Vec<crate::typed::KeyFilter>> {
    use crate::typed::{KeyCond, KeyFilter};
    let mut out = Vec::new();
    let mut errors: Vec<FieldError> = Vec::new();
    for (field, cond) in w {
        let path = format!("where.{field}");
        let bad = |errors: &mut Vec<FieldError>| {
            errors.push(FieldError::new(
                path.clone(),
                "Умова відбору — одне з: eq, in, notIn, blank: true, gte, lte",
            ))
        };
        let Some(obj) = cond.as_object().filter(|o| o.len() == 1) else {
            bad(&mut errors);
            continue;
        };
        let list = |v: &Value| {
            v.as_array()
                .filter(|a| a.iter().all(|x| !x.is_array() && !x.is_object()))
                .cloned()
        };
        let c = match obj.iter().next() {
            Some((k, v)) if k == "eq" && !v.is_array() && !v.is_object() => KeyCond::Eq(v.clone()),
            Some((k, v)) if k == "in" => match list(v) {
                Some(a) => KeyCond::In(a),
                None => {
                    bad(&mut errors);
                    continue;
                }
            },
            Some((k, v)) if k == "notIn" => match list(v) {
                Some(a) => KeyCond::NotIn(a),
                None => {
                    bad(&mut errors);
                    continue;
                }
            },
            Some((k, Value::Bool(true))) if k == "blank" => KeyCond::Blank,
            Some((k, v)) if k == "gte" && !v.is_array() && !v.is_object() && !v.is_null() => {
                KeyCond::AtLeast(v.clone())
            }
            Some((k, v)) if k == "lte" && !v.is_array() && !v.is_object() && !v.is_null() => {
                KeyCond::AtMost(v.clone())
            }
            _ => {
                bad(&mut errors);
                continue;
            }
        };
        out.push(KeyFilter::named(field.clone(), c));
    }
    Error::check(errors)?;
    Ok(out)
}

/// The maximum number of ids one `doc.list {ids}` takes.
pub const MAX_IDS: usize = 100;

/// A user who wrote a document: its author or the author of its last change.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct DocAuthor {
    pub id: String,
    pub name: String,
}

/// A row of the journal of documents.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocListItem {
    pub id: Id,
    #[serde(rename = "type")]
    pub doc_type: String,
    pub type_label: String,
    pub org: Id,
    pub number: String,
    pub date: NaiveDate,
    pub status: DocStatus,
    pub deletion_mark: bool,
    /// `totals.total` (or `totals.amount`) of the document; in `currency` when it is set.
    #[schemars(with = "Option<crate::usecase::refs::Decimal>")]
    pub total: Value,
    pub comment: String,
    pub based_on: Option<Id>,
    /// The counterparty of the header.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterparty: Option<String>,
    #[serde(rename = "counterparty$", skip_serializing_if = "Option::is_none")]
    pub counterparty_repr: Option<String>,
    /// The role of the deal party (`null` if none); present with every `counterparty`.
    #[serde(rename = "counterparty$role", skip_serializing_if = "Option::is_none")]
    pub counterparty_role: Option<Option<String>>,
    #[serde(rename = "counterparty$role$", skip_serializing_if = "Option::is_none")]
    pub counterparty_role_label: Option<Option<String>>,
    /// Whom a document without a counterparty concerns: the employees of a payroll document.
    #[serde(rename = "party$", skip_serializing_if = "Option::is_none")]
    pub party_repr: Option<String>,
    /// `doc.list {party}`: the role of the party in the document (at the first occurrence; `null`
    /// for a field without a role).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub party_role: Option<Option<String>>,
    #[serde(rename = "partyRole$", skip_serializing_if = "Option::is_none")]
    pub party_role_label: Option<Option<String>>,
    /// `doc.list {party}`: the field of the first occurrence (`counterparty`, `expenses.counterparty`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub party_field: Option<String>,
    /// `doc.list {party}`: every role of the party in the document, without repeats.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub party_roles: Option<Vec<String>>,
    /// The foreign currency of the document (`USD`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    /// The operation kind («Вид операції») as a code; `operation$` is its name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    #[serde(rename = "operation$", skip_serializing_if = "Option::is_none")]
    pub operation_label: Option<String>,
    /// Who created the document («Автор»); `null` if unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_by: Option<Option<DocAuthor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The author of the last change («Змінив»); `null` if written before the journal of changes
    /// existed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_by: Option<Option<DocAuthor>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The document's state in the books alongside its status (`DocumentType::business_state`), for
    /// example «Не підтверджена обліковими даними» of an incoming tax invoice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub business_state: Option<crate::BusinessState>,
    /// The commands of the row (`copy`, `markDeletion`, `post`, `unpost`, `print`), as
    /// `availableActions` of `doc.get`: the journal enables its buttons by them. Absent with
    /// `actions: false` (the compact answer of an agent).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub available_actions: Vec<crate::actions::AvailableAction>,
    /// Fields whose stored value cannot be read (`DAMAGED`); whatever depends on them is absent.
    // `engine::document::damage`: the row stays in the journal and opens (`doc.get` shows the same
    // errors on the fields). `total` and `currency`, the party, the operation kind and the commands
    // are absent when they cannot be read. `damaged` is absent if the document reads.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(with = "Vec<crate::usecase::refs::FieldWarning>")]
    pub damaged: Vec<crate::error::FieldError>,
}

/// The total of the rows of one document kind in one state and currency (`doc.list {sums: true}`).
/// No number in the answer adds up documents of different kinds or states.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocListSum {
    #[serde(rename = "type")]
    pub doc_type: String,
    pub status: DocStatus,
    pub deletion_mark: bool,
    /// `UAH` or the foreign currency of the rows (`currency` of a row).
    pub currency: String,
    /// The sum of the rows' `total`, with the journal's sign.
    #[schemars(with = "crate::usecase::refs::Decimal")]
    pub amount: kernel::Amount,
    /// The rows summed.
    pub count: i64,
}

/// A page of the journal of documents.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct DocListOutput {
    pub items: Vec<DocListItem>,
    /// The number of documents matching the filter (across all pages), not a sum; with a condition
    /// it is counted up to 10 000 (`totalExact: false` means «понад 10 000»).
    pub total: i64,
    /// `false` when `total` is the count limit of a filtered list rather than the actual count.
    #[serde(rename = "totalExact", skip_serializing_if = "is_exact")]
    pub total_exact: bool,
    /// The cursor of the next page in moment order (`after` of the next call): the page after this
    /// page's last row, whatever was added meanwhile. Absent for a page that is not full or a list
    /// in another order (`offset`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    /// With `sums: true`: the `total` of the rows of all pages by kind, state and currency.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sums: Option<Vec<DocListSum>>,
    /// Damaged documents without an amount: not in `sums`, last by `total`.
    // «без N пошкоджених». Absent if there are none, or if neither `sums` nor ordering by the
    // amount was requested.
    #[serde(rename = "damagedSkipped", skip_serializing_if = "is_zero")]
    pub damaged_skipped: i64,
    /// Conditions of `choice` applied to the list (chips of the picker).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub applied: Vec<ChoiceApplied>,
    /// `choiceAll` dropped soft conditions.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub relaxed: bool,
    /// The list commands, with the reason if the caller cannot run them. The journal of one type
    /// (`types` with one code) has «Створити» (Ins) and «Скопіювати» (F9); every journal has
    /// «Перепровести за період…» (`repost`, `special:audit`). Absent with `actions: false`.
    #[serde(rename = "availableActions", skip_serializing_if = "Vec::is_empty")]
    pub available_actions: Vec<crate::actions::AvailableAction>,
}

/// The code of a document's foreign currency (`USD`), or `None` for hryvnias. It follows the single
/// rule for a document's currency (`engine::fx::document_currency`,
/// [`crate::app::App::document_currency`]), which considers a type kept in hryvnias (a tax invoice
/// under a contract in dollars), the header's `currency` field, the contract, and the header's bank
/// accounts and cash desks.
pub(crate) fn foreign_currency(
    ctx: &dyn crate::InteractiveReads,
    d: &Document,
) -> Result<Option<String>> {
    let code = ctx.app().document_currency(ctx, d)?;
    Ok((code != crate::platform::ledger::info::UAH).then_some(code))
}

/// The total of `d` as the journal shows it: `totals.total` (or `totals.amount`), with «−» for a
/// decreasing document (`DocumentType::journal_sign`); `None` if there is no total. The
/// subordination tree (`links.get`) shows the same number.
pub(crate) fn signed_total(
    ctx: &dyn crate::InteractiveReads,
    d: &Document,
) -> Result<Option<kernel::Amount>> {
    let key = if d.totals.contains_key("total") {
        "total"
    } else if d.totals.contains_key("amount") {
        "amount"
    } else {
        return Ok(None);
    };
    if d.totals.get(key).is_none_or(Value::is_null) {
        return Ok(None);
    }
    let amount = d.totals.get_amount(key)?;
    Ok(Some(if journal_negative(ctx, d)? {
        -amount
    } else {
        amount
    }))
}

/// The amount of `d` as the journal sees it: the signed total ([`signed_total`]) and its foreign
/// currency ([`foreign_currency`]). A field error means the amount is unknown (a damaged total,
/// kind, currency, contract, bank account or cash desk): the row shows no amount, and the sums and
/// the ordering by amount skip the document. All three follow one rule.
fn amount_of(
    ctx: &dyn crate::InteractiveReads,
    d: &Document,
) -> Result<(Option<kernel::Amount>, Option<String>)> {
    Ok((signed_total(ctx, d)?, foreign_currency(ctx, d)?))
}

/// Whether the journal shows the total of `d` with «−» (`DocumentType::journal_sign`).
fn journal_negative(ctx: &dyn crate::InteractiveReads, d: &Document) -> Result<bool> {
    Ok(match ctx.app().document_type(&d.doc_type) {
        Ok(ty) => ty.journal_sign(d)? < 0,
        // saturate: a document of a type the build does not register (its module switched off) shows its total as stored
        Err(_) => false,
    })
}

/// Whom a document concerns, as the journal names it ([`party_of`]).
pub(crate) enum Party<'a> {
    /// The deal party of the header (by its role, not by the field name): the field, the id and its
    /// name.
    Deal {
        field: &'a str,
        id: String,
        repr: String,
    },
    /// A payroll document without a counterparty: the performer of an act, the employees of a
    /// payment.
    Employees(String),
}

/// Whom `d` concerns: its deal party, otherwise the employees it names; `None` if nobody. The
/// journal (`counterparty`, `counterparty$`, `party$`) and the subordination tree (`links.get`)
/// read it from here.
pub(crate) fn party_of<'a>(
    ctx: &'a (dyn crate::InteractiveReads + 'a),
    d: &Document,
) -> Result<Option<Party<'a>>> {
    let deal_field = crate::document::party::deal_field_of(ctx.app(), &d.doc_type);
    if let Some(field) = deal_field
        && let Some(id) = d
            .header
            .opt_text_of(field, &ctx.app().doc_field_label(&d.doc_type, None, field))?
    {
        let repr = ctx.repr(&id)?;
        return Ok(Some(Party::Deal { field, id, repr }));
    }
    Ok(crate::document::party::employees_of(ctx, d)?.map(Party::Employees))
}

/// Who created a document and who changed it last, and when.
#[derive(Debug, Clone, PartialEq)]
struct Stamps {
    created_by: Option<DocAuthor>,
    created_at: String,
    updated_by: Option<DocAuthor>,
    updated_at: String,
}

/// The [`Stamps`] of `docs` by id: one query for the page, not one a row (the screens are
/// instant).
fn stamps_of(
    ctx: &dyn crate::InteractiveReads,
    docs: &[Document],
) -> Result<HashMap<String, Stamps>> {
    if docs.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: HashSet<Id> = docs.iter().map(|d| d.id).collect();
    // An empty id means a document written before users existed (no author); a user without a row
    // keeps the id with an empty name.
    let author = |id: Option<String>, name: Option<String>| {
        id.filter(|id| !id.is_empty()).map(|id| DocAuthor {
            id,
            // saturate: an author without a name shows it empty
            name: name.unwrap_or_default(),
        })
    };
    Ok(ctx
        .document_stamps(&ids)?
        .into_iter()
        .map(|r| {
            (
                r.id,
                Stamps {
                    created_by: author(r.created_by, r.created_by_name),
                    created_at: r.created_at,
                    updated_by: author(r.updated_by, r.updated_by_name),
                    updated_at: r.updated_at,
                },
            )
        })
        .collect())
}

/// The operation kind of `d` (`operation`, `operation$`), taken from the header field with
/// `FieldRole::Operation` of its type; `None` if the type has no such field or it is blank.
fn operation_of(
    ctx: &dyn crate::InteractiveReads,
    d: &Document,
) -> Result<Option<(String, String)>> {
    let Some(field) = ctx
        .app()
        .document_meta(&d.doc_type)
        .and_then(|m| m.operation_field())
    else {
        return Ok(None);
    };
    let Some(code) = d.header.opt_text_of(&field.name, &field.label)? else {
        return Ok(None);
    };
    let label = field.enum_label(&code).to_string();
    Ok(Some((code, label)))
}

/// The amount of `d` as the journal shows it: `total` with the journal's sign (the stored JSON for
/// an increasing document) and the foreign currency. A field error means the amount is unknown (a
/// damaged total, kind or currency field).
fn journal_amount(
    ctx: &dyn crate::InteractiveReads,
    d: &Document,
) -> Result<(Value, Option<String>)> {
    let (signed, currency) = amount_of(ctx, d)?;
    let total = match signed {
        None => Value::Null,
        // A decreasing document shows its total with «−» (`DocumentType::journal_sign`).
        Some(a) if journal_negative(ctx, d)? => {
            serde_json::to_value(a).map_err(|e| Error::internal(e.to_string()))?
        }
        // The total as the stored JSON.
        Some(_) => d
            .totals
            .get("total")
            .or_else(|| d.totals.get("amount"))
            .cloned()
            // saturate: `signed_total` read the total, so one of the keys is there
            .unwrap_or(Value::Null),
    };
    Ok((total, currency))
}

/// A journal row. A damaged document keeps its row: `damaged` names its fields, and every part the
/// journal cannot read is absent. The amount and currency come from the stored document (damaged
/// ones are unknown); the party, operation kind, state and commands come from the values that can
/// be read ([`crate::document::damage::without_damaged`]).
fn list_item(
    ctx: &dyn crate::InteractiveReads,
    rows: &mut crate::actions::JournalRows,
    d: &Document,
    actions: bool,
    party: Option<(Option<&str>, Option<&str>)>,
    stamps: Option<&Stamps>,
) -> Result<DocListItem> {
    use crate::document::damage::{merge, split};
    let label = ctx
        .app()
        .document_meta(&d.doc_type)
        .map(|m| m.label.clone())
        // saturate: a stored document of a type no module registers shows its code
        .unwrap_or_else(|| d.doc_type.clone());
    let mut damage = crate::document::damage::damaged(ctx, d);
    let clean = (!damage.is_empty()).then(|| crate::document::damage::without_damaged(d, &damage));
    // saturate: with no damaged field, the document itself is read
    let src = clean.as_ref().unwrap_or(d);
    let (total, currency) = match split(journal_amount(ctx, d))? {
        Ok(amount) => amount,
        Err(m) => {
            merge(&mut damage, m);
            (Value::Null, None)
        }
    };
    let business_state = match ctx.app().document_type(&d.doc_type) {
        Ok(ty) => match split(ty.business_state(ctx, src))? {
            Ok(state) => state,
            Err(m) => {
                merge(&mut damage, m);
                None
            }
        },
        // saturate: a document of a type the build does not have (a module taken out) has no business state
        Err(_) => None,
    };
    let available_actions = if actions {
        match split(rows.actions(ctx, src))? {
            Ok(a) => a,
            Err(m) => {
                merge(&mut damage, m);
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    let mut item = DocListItem {
        id: d.id,
        doc_type: d.doc_type.clone(),
        type_label: label,
        org: d.org,
        number: d.number.clone(),
        date: d.date,
        status: d.status,
        deletion_mark: d.deletion_mark,
        total,
        comment: d.comment.clone(),
        based_on: d.based_on,
        counterparty: None,
        counterparty_repr: None,
        counterparty_role: None,
        counterparty_role_label: None,
        party_repr: None,
        party_role: None,
        party_role_label: None,
        party_field: None,
        party_roles: None,
        // A document in a foreign currency: its total is in that currency, not in hryvnias.
        currency,
        operation: None,
        operation_label: None,
        created_by: None,
        created_at: None,
        updated_by: None,
        updated_at: None,
        business_state,
        available_actions,
        damaged: Vec::new(),
    };
    if let Err(m) = split(item_parties(ctx, src, party, &mut item))? {
        merge(&mut damage, m);
    }
    match split(operation_of(ctx, src))? {
        Ok(Some((code, label))) => {
            item.operation = Some(code);
            item.operation_label = Some(label);
        }
        Ok(None) => {}
        Err(m) => merge(&mut damage, m),
    }
    // The author and the author of the last change.
    if let Some(s) = stamps {
        item.created_by = Some(s.created_by.clone());
        item.created_at = Some(s.created_at.clone());
        item.updated_by = Some(s.updated_by.clone());
        item.updated_at = Some(s.updated_at.clone());
    }
    item.damaged = damage;
    Ok(item)
}

/// The parties of a journal row: the deal party with its role, the employees, and where the party
/// of `doc.list {party}` occurs.
fn item_parties(
    ctx: &dyn crate::InteractiveReads,
    d: &Document,
    party: Option<(Option<&str>, Option<&str>)>,
    item: &mut DocListItem,
) -> Result<()> {
    match party_of(ctx, d)? {
        Some(Party::Deal { field, id, repr }) => {
            let role = match ctx
                .app()
                .document_meta(&d.doc_type)
                .and_then(|m| m.header_field(field))
                .and_then(|f| f.party.as_ref())
            {
                Some(p) => crate::document::party::role_of(ctx, p, &d.header, &d.header)?,
                None => None,
            };
            item.counterparty_repr = Some(repr);
            item.counterparty = Some(id);
            item.counterparty_role = Some(role.map(|r| r.code.to_string()));
            item.counterparty_role_label = Some(role.map(|r| r.label.to_string()));
        }
        Some(Party::Employees(names)) => item.party_repr = Some(names),
        None => {}
    }
    if let Some((id, role)) = party
        && let Some(m) = crate::document::party::party_match(ctx, d, id, role)?
    {
        item.party_role = Some(m.first.role.clone());
        item.party_role_label = Some(m.first.role_label.clone());
        item.party_field = Some(m.first.path());
        item.party_roles = Some(m.roles);
    }
    Ok(())
}

/// The maximum number of documents `doc.list {sums: true}` adds up. The total and currency are in
/// the body, so every document's head is read, at ≈ 0,04 ms per document (a debug build with the
/// `demo_trade` volume database: 3 398 documents take 0,15 s, 5 063 take 0,22 s, 12 560 take 0,48
/// s, against 0,02 s without sums). A filter of 20 000 fits within a second; a wider one covers
/// years of a large journal, which the caller should narrow by period.
///
/// The count of a filtered list stops at [`crate::usecase::TOTAL_BOUND`], so the sums have the same
/// limit: a larger count is not known exactly.
pub const SUMS_MAX_DOCUMENTS: i64 = 10_000;
const _: () = assert!(
    crate::usecase::TOTAL_BOUND == 10_000,
    "SUMS_MAX_DOCUMENTS is TOTAL_BOUND"
);

/// Whether a count is zero: the answer leaves it out then.
fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// `totalExact` is left out when the total is the count.
fn is_exact(exact: &bool) -> bool {
    *exact
}

/// The count of a filtered list is above the bound of the sums (or not known exactly).
fn over_sums_bound(total: crate::usecase::Total) -> bool {
    !total.is_exact() || total.count() > crate::usecase::TOTAL_BOUND
}

/// The list count in the API: a list never holds more rows than `i64` can count, so a count that
/// does not fit is a broken invariant, not a number to clamp.
fn wire_count(total: crate::usecase::Total) -> Result<i64> {
    i64::try_from(total.count()).map_err(Error::internal)
}

/// The count of a filtered list in words: «12 345» or «понад 10 000».
fn total_words(total: crate::usecase::Total) -> Result<String> {
    let n = kernel::format_qty_ua(kernel::Qty::from_int(wire_count(total)?));
    Ok(if total.is_exact() {
        n
    } else {
        format!("понад {n}")
    })
}

/// The `total` of the rows of every page of `filter`, with the journal's sign ([`signed_total`]),
/// by the kind of the document, its state (`status` and `deletionMark`, as the rows show them) and
/// the currency, and the number of damaged documents passed over (their amount is not known).
///
/// The payments of a customer for a year are thus one number (an agent that added up the rows
/// itself got it wrong), and no number adds sales to returns or drafts to posted documents. A row
/// without a total is not counted.
fn sums_of(
    ctx: &dyn crate::InteractiveReads,
    filter: &DocFilter,
) -> Result<(Vec<DocListSum>, i64)> {
    let mut count = filter.clone();
    (count.limit, count.offset) = (Some(1), None);
    let total = ctx.document_page(&count)?.total;
    if over_sums_bound(total) {
        return Err(Error::field(
            "sums",
            format!(
                "Підсумок sums — не більше {SUMS_MAX_DOCUMENTS} документів, у відборі {}: звузьте період (from, to) або відбір",
                total_words(total)?
            ),
        ));
    }
    type Key = (String, bool, bool, bool, String);
    let mut by: std::collections::BTreeMap<Key, (kernel::Amount, i64)> =
        std::collections::BTreeMap::new();
    let uah = crate::platform::ledger::info::UAH;
    // The whole filter, at most `SUMS_MAX_DOCUMENTS` (counted above): a bounded page.
    let mut all = filter.clone();
    (all.limit, all.offset) = (Some(SUMS_MAX_DOCUMENTS), None);
    let mut damaged = 0;
    for d in &ctx.document_heads_page(&all)? {
        // A damaged document has no known amount: it is skipped and counted.
        let read = crate::document::damage::split(amount_of(ctx, d))?;
        let (Some(amount), currency) = (match read {
            Ok(amount) => amount,
            Err(_) => {
                damaged += 1;
                continue;
            }
        }) else {
            continue;
        };
        let currency = match currency {
            Some(c) => c,
            None => uah.to_string(),
        };
        // The kind, posted first, not marked first, hryvnias first, then the currencies by code.
        let key = (
            d.doc_type.clone(),
            d.status != DocStatus::Posted,
            d.deletion_mark,
            currency != uah,
            currency,
        );
        let entry = by.entry(key).or_insert((kernel::Amount::ZERO, 0));
        entry.0 += amount;
        entry.1 += 1;
    }
    let sums = by
        .into_iter()
        .map(
            |((doc_type, draft, deletion_mark, _, currency), (amount, count))| DocListSum {
                doc_type,
                status: if draft {
                    DocStatus::Draft
                } else {
                    DocStatus::Posted
                },
                deletion_mark,
                currency,
                amount,
                count,
            },
        )
        .collect();
    Ok((sums, damaged))
}

pub struct DocList;

impl Query for DocList {
    const NAME: &'static str = "doc.list";
    /// `READ` of every type named in `types` (1007 for one without it); without `types`, the
    /// journal lists only the types with `READ`.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Read,
        crate::usecase::Target::Codes("types"),
    );
    const DESCRIPTION: &'static str = "Журнал документів";
    /// `ids` lists the documents the user opened recently (`recentDocuments`): one of a type the
    /// user can no longer read is left out instead of rejecting the whole journal.
    const FILTERED_REFS: &'static [&'static str] = &["ids"];
    const PAGING: Option<crate::usecase::Paging> =
        Some(crate::usecase::Paging::Offset { limit_max: None });
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const HINTS: &'static [(&'static str, &'static str)] = &[
        (
            "counterparty",
            "Сторона угоди шапки (party.settles); будь-яку сторону шапки чи рядків — party",
        ),
        (
            "party",
            "Контрагент або працівник у будь-якому полі-стороні шапки чи рядків, будь-яка роль: рядок — partyRole, partyField, partyRoles",
        ),
        (
            "partyRole",
            "Код ролі сторони (BUYER, SUPPLIER…; x-party полів)",
        ),
        (
            "ids",
            "Лише ці документи (до 100 ідентифікаторів); решта відборів діє: документ іншої організації, типу без права читання чи вилучений з includeDeleted: false не потрапляє",
        ),
        (
            "search",
            "Текст у номері, коментарі чи назві контрагента; регістр і вид апострофа (ʼ, ’, ') не важать, «%» і «_» — буквально",
        ),
        (
            "actions",
            "false — рядки без availableActions (команд журналу): стисла відповідь, напр. для підсумку оплат за рік",
        ),
        (
            "sums",
            "true — sums: сума total рядків усіх сторінок зі знаком журналу за видом документа, станом (status, deletionMark) і валютою, без згортання; усі оплати — рядки POSTED cash.bank_receipt і cash.receipt; total — кількість документів",
        ),
    ];
    type Speed = crate::usecase::Fast;
    type Input = DocListInput;
    type Output = DocListOutput;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: DocListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<DocListOutput> {
        // A sum over all document kinds of the journal means nothing, so the caller must name them.
        if input.sums == Some(true) && input.types.as_ref().is_none_or(Vec::is_empty) {
            return Err(Error::field(
                "sums",
                "Підсумок sums — лише з types: види документів, суми яких додаються (наприклад, types: [\"cash.bank_receipt\", \"cash.receipt\"])",
            ));
        }
        if input.ids.as_ref().is_some_and(|ids| ids.len() > MAX_IDS) {
            return Err(Error::field(
                "ids",
                format!("Не більше {MAX_IDS} документів за один виклик (ids)"),
            ));
        }
        // An unknown role would silently list nothing.
        if let Some(r) = &input.party_role
            && ctx.app().party_role(r).is_none()
        {
            let known: Vec<&str> = ctx.app().party_roles().iter().map(|r| r.code).collect();
            return Err(Error::field(
                "partyRole",
                format!(
                    "Невідома роль сторони «{r}». Допустимі ролі: {}",
                    known.join(", ")
                ),
            ));
        }
        // An unknown type would silently list nothing (x-valuesFrom meta.documentTypes).
        crate::usecase::codes::check_all(
            ctx.app(),
            crate::usecase::codes::CodeKind::DocumentType,
            "types",
            input.types.iter().flatten().map(String::as_str),
        )?;
        // The journal of operations without `types` lists only the types the caller may read; the
        // dispatcher rejects (1007) a type named in `types` without `READ`. The compact answer of
        // an agent (`actions: false`) has no commands.
        let mut list_actions = match input.types.as_deref() {
            Some([one]) if input.actions != Some(false) => {
                crate::actions::list_actions(ctx, true, one)
            }
            Some(_) | None => Vec::new(),
        };
        if input.actions != Some(false) {
            list_actions.extend(crate::actions::journal_actions(ctx));
        }
        let types = match input.types.filter(|t| !t.is_empty()) {
            Some(types) => Some(types),
            None if !ctx.access().is_all() => {
                let view = ctx.access();
                let readable: Vec<String> = ctx
                    .app()
                    .document_metas()
                    .filter(|m| {
                        view.can_code(&crate::platform::access::PermCode::document(
                            &m.code,
                            crate::platform::access::DocAction::Read,
                        ))
                    })
                    .map(|m| m.code.clone())
                    .collect();
                if readable.is_empty() {
                    return Ok(DocListOutput {
                        items: Vec::new(),
                        total: 0,
                        total_exact: true,
                        next: None,
                        sums: None,
                        damaged_skipped: 0,
                        applied: Vec::new(),
                        relaxed: false,
                        available_actions: Vec::new(),
                    });
                }
                Some(readable)
            }
            None => None,
        };
        let order_by = input.order_by.map(|o| o.get());
        let by_moment = matches!(order_by, None | Some(DocOrderBy::Date));
        let mut filter = DocFilter {
            org: input.org.map(|v| v.into_inner()),
            types,
            from: input.from.map(|v| v.into_inner()),
            to: input.to.map(|v| v.into_inner()),
            status: input.status.map(|s| s.get()),
            search: input.search,
            counterparty: input.counterparty.map(|v| v.into_inner()),
            party: input.party.map(|v| v.into_inner()),
            party_role: input.party_role.clone(),
            // saturate: an optional parameter: deleted documents are shown unless asked otherwise
            include_deleted: Some(input.include_deleted.unwrap_or(true)),
            // saturate: an optional parameter: by default, moment order is newest first and other
            // orders ascend
            ascending: input.ascending.unwrap_or(!by_moment),
            limit: Some(
                input
                    .limit
                    // saturate: an optional parameter: the default size of a page
                    .unwrap_or(DOC_LIST_DEFAULT_LIMIT)
                    .clamp(1, DOC_LIST_MAX_LIMIT),
            ),
            offset: input.offset,
            after: input
                .after
                .as_deref()
                .map(|c| cursor_of(c, by_moment))
                .transpose()?,
            where_: input
                .r#where
                .map(|w| key_filters(&w))
                .transpose()?
                // saturate: an optional parameter: by default no conditions on the keys
                .unwrap_or_default(),
            order_by,
            ids: input
                .ids
                .map(|ids| ids.into_iter().map(|v| v.into_inner()).collect()),
            ..Default::default()
        };
        let (mut applied, mut relaxed) = (Vec::new(), false);
        if let Some(choice) = input.choice {
            let req = ChoiceRequest::from_json(&Value::Object(choice))?;
            // saturate: an optional parameter: the choice is filtered unless all items are asked
            // for
            let conds = list_conds(ctx, &req, !input.choice_all.unwrap_or(false))?;
            filter.apply_conds(&conds);
            (applied, relaxed) = (conds.applied, conds.relaxed);
            // A field that refers to documents of one type narrows the list to that type: a type
            // the caller may not read is rejected, as if the caller had named it.
            for t in filter.types.iter().flatten() {
                ctx.access().require_code(
                    &crate::platform::access::PermCode::document(
                        t,
                        crate::platform::access::DocAction::Read,
                    ),
                    Some(Self::NAME),
                )?;
            }
        }
        // The journal shows a decreasing document with «−» (`DocumentType::journal_sign`), which
        // the stored total lacks. To order by total, the whole filtered list is therefore sorted
        // here by the signed total and then paged, so pages follow the order the rows show.
        let by_total = matches!(filter.order_by, Some(DocOrderBy::Total));
        let (sums, mut damaged_skipped) = match input.sums {
            Some(true) => {
                let (sums, damaged) = sums_of(ctx, &filter)?;
                (Some(sums), damaged)
            }
            _ => (None, 0),
        };
        let page = (filter.limit, filter.offset);
        if by_total {
            // The whole filter is sorted here: at most `SUMS_MAX_DOCUMENTS` of them, as the sums
            // (an interactive read is bounded).
            let mut count = filter.clone();
            (count.limit, count.offset) = (Some(1), None);
            let total = ctx.document_page(&count)?.total;
            if over_sums_bound(total) {
                return Err(Error::field(
                    "orderBy",
                    // The journal sends it when the accountant sorts by «Сума»: the words of the
                    // journal, not the names of the parameters.
                    format!(
                        "Упорядкувати журнал за сумою можна, коли в ньому не більше {} документів, а за цим відбором їх {}. Звузьте період або відбір журналу",
                        kernel::format_qty_ua(kernel::Qty::from_int(SUMS_MAX_DOCUMENTS)),
                        total_words(total)?
                    ),
                ));
            }
            (filter.limit, filter.offset) = (Some(SUMS_MAX_DOCUMENTS), None);
        }
        let found = ctx.document_page(&filter)?;
        let (mut docs, mut total) = (found.items, found.total);
        if by_total {
            // A damaged document has no known amount: last, as one without a total, and counted.
            let mut damaged = 0;
            let mut keyed = docs
                .into_iter()
                .map(|d| {
                    Ok(match crate::document::damage::split(amount_of(ctx, &d))? {
                        Ok((total, _)) => (total, d),
                        Err(_) => {
                            damaged += 1;
                            (None, d)
                        }
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            damaged_skipped = damaged_skipped.max(damaged);
            let ascending = filter.ascending;
            // stable: equal totals keep the order of the moment; documents without a total last
            keyed.sort_by(|(a, _), (b, _)| match (a, b) {
                (Some(a), Some(b)) if ascending => a.cmp(b),
                (Some(a), Some(b)) => b.cmp(a),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            });
            total =
                crate::usecase::Total::Exact(u64::try_from(keyed.len()).map_err(Error::internal)?);
            // saturate: an optional parameter: from the first row
            let skip = page_bound(page.1.unwrap_or(0));
            // saturate: an optional parameter: without a limit, every row
            let take = page.0.map_or(usize::MAX, page_bound);
            docs = keyed
                .into_iter()
                .skip(skip)
                .take(take)
                .map(|(_, d)| d)
                .collect();
        }
        let mut rows = crate::actions::JournalRows::default();
        // saturate: an optional parameter: row actions are included unless asked otherwise
        let actions = input.actions.unwrap_or(true);
        let party_id = filter.party.map(|v| v.to_string());
        let party = (filter.party.is_some() || filter.party_role.is_some())
            .then_some((party_id.as_deref(), filter.party_role.as_deref()));
        let stamps = stamps_of(ctx, &docs)?;
        let items = docs
            .iter()
            .map(|d| {
                let s = stamps.get(&d.id.to_string());
                list_item(ctx, &mut rows, d, actions, party, s)
            })
            .collect::<Result<_>>()?;
        // A full page in the order by the moment: the cursor after its last row.
        let next = docs
            .last()
            .filter(|_| by_moment && page.0.is_some_and(|l| page_bound(l) == docs.len()))
            .map(|d| format!("{}/{}", d.date, d.seq));
        Ok(DocListOutput {
            items,
            total: wire_count(total)?,
            total_exact: total.is_exact(),
            next,
            sums,
            damaged_skipped,
            applied,
            relaxed,
            available_actions: list_actions,
        })
    }
}
