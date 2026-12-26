//! The rule «тіло відповідає структурі» (`engine.body_matches_structure`): the body of every
//! document of a typed type is read with its structure (the header, table parts, totals and the
//! fields other modules add to the type, `document_extension_fields::<E>`). A posted document is
//! read strictly ([`FieldSet::read`]: every required field filled, every value well-formed), a
//! draft as a draft ([`FieldSet::read_draft`]: every value well-formed). A structure describes
//! every document type of the application (`AppBuilder::typed_document::<K>()`;
//! [`untyped_document_types`] is empty), and every body is checked for keys that are not fields of
//! its type (суворе введення, `crate::meta::unknown_keys`): save rejects them, so such a key comes
//! from a body of an earlier version, and the next save drops it.
//!
//! Save checks the same fields with the metadata generated from the structure, so a finding means a
//! body saved before the structure existed (an old program version, `pri_core_document_versions`)
//! or written around the API: reading such a document for posting, calculation or printing would
//! fail.
//!
//! Finding levels: a **posted** document is judged by `engine.body_matches_structure`
//! (`In·Business`: the accountant fills the named fields and reposts; a body of an earlier version
//! that lacks a field the structure now requires is data to correct, not a program defect, though
//! the scenario runner still counts it as a violation). A **draft** is judged by
//! `engine.draft_body_matches_structure` (`In·Warn`: the form shows the field blank and posting
//! rejects it with the field's text; nothing is wrong in the books yet).

use std::collections::HashMap;

use kernel::Id;
use serde_json::json;

use crate::app::AppBuilder;
use crate::document::{DocFilter, DocStatus, Document};
use crate::error::{FieldError, Result};
use crate::meta::capabilities::Capability;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use super::currency::Currencies;
use super::set::{FieldSet, TableSet};
use super::store::TypedDocument;

/// The code of [`BodyMatchesStructure`].
pub const BODY_MATCHES_STRUCTURE: &str = "engine.body_matches_structure";
/// The code of [`DraftBodyMatchesStructure`].
pub const DRAFT_BODY_MATCHES_STRUCTURE: &str = "engine.draft_body_matches_structure";

/// Reads a body: with `strict`, as a posted document (every required field filled), otherwise as a
/// draft (every value well-formed).
type Reader = fn(&Document, bool, &Currencies<'_>, &mut Vec<FieldError>);
type RoundTrip = fn(&Document, &Currencies<'_>) -> Option<Vec<String>>;

/// The readers of the typed document types, by code, and of the fields other modules add to
/// the documents of a capability.
#[derive(Default)]
pub(crate) struct TypedBodies {
    pub(crate) types: HashMap<String, (Reader, RoundTrip)>,
    pub(crate) extensions: Vec<(Capability, Reader)>,
    /// Header JSON keys of each typed type, including those the form does not show (`no_meta`): the
    /// keys of a body that do not count as unknown (суворе введення, `crate::meta::unknown_keys`).
    pub(crate) keys: HashMap<String, StructureKeys>,
    /// The JSON keys of the fields other modules add to the documents of a capability.
    pub(crate) extension_keys: Vec<(Capability, Vec<&'static str>)>,
    /// Document links of the fields of each typed type, hidden ones (`no_meta`) included
    /// ([`FieldSet::links`], [`TableSet::links`]).
    pub(crate) links: HashMap<String, Vec<crate::platform::links::LinkDecl>>,
    /// The links of the fields (and tables) other modules add to the documents of a capability.
    pub(crate) extension_links: Vec<(Capability, Vec<crate::platform::links::LinkDecl>)>,
    /// The total fields and header fields of each typed type: `App::build` checks the currency
    /// fields of totals in a currency (`checks`).
    pub(crate) totals: Vec<(
        String,
        Vec<crate::meta::FieldMeta>,
        Vec<crate::meta::FieldMeta>,
    )>,
}

/// JSON keys of a typed document type's structure ([`TypedBodies::keys`]): those of its header (for
/// rows, [`crate::meta::TableMeta::service_keys`]).
#[derive(Default, Clone)]
pub(crate) struct StructureKeys {
    pub(crate) header: Vec<&'static str>,
    /// The keys of its totals (`Document.totals`): `App::build` checks each has its label
    /// ([`crate::meta::DocumentTypeMeta::total_labels`], `checks`).
    pub(crate) totals: Vec<&'static str>,
}

/// JSON keys that a document of type `meta` may hold besides its metadata fields: the header
/// structure keys the form does not show (`no_meta`) and those of its capability extensions (for
/// rows, [`crate::meta::TableMeta::service_keys`]).
pub(crate) fn structure_keys(
    app: &crate::app::App,
    meta: &crate::meta::DocumentTypeMeta,
) -> StructureKeys {
    let Some(bodies) = app.slot::<TypedBodies>() else {
        return StructureKeys::default();
    };
    // saturate: a document type without keys of its body has none
    let mut keys = bodies.keys.get(&meta.code).cloned().unwrap_or_default();
    for (cap, ext) in &bodies.extension_keys {
        if meta.capabilities.contains(cap) {
            keys.header.extend(ext.iter().copied());
        }
    }
    keys
}

/// The keys whose JSON differs between two rows.
fn changed_keys(
    part: &str,
    before: &crate::fields::Row,
    after: &crate::fields::Row,
) -> Vec<String> {
    let mut keys: Vec<&String> = before.keys().chain(after.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter(|k| before.get(*k) != after.get(*k))
        .map(|k| {
            format!(
                "{part}{k}: {} → {}",
                // saturate: a key absent on one side is shown as «—» in the message of the difference
                before.get(k).map_or("—".to_string(), |v| v.to_string()),
                // saturate: a key absent on one side is shown as «—» in the message of the difference
                after.get(k).map_or("—".to_string(), |v| v.to_string())
            )
        })
        .collect()
}

/// Reads a body by its structure and writes it back, returning the keys whose JSON changed (writing
/// must give the same JSON). `None` if the body cannot be read strictly (a draft in progress).
fn roundtrip<K: TypedDocument>(doc: &Document, currencies: &Currencies<'_>) -> Option<Vec<String>> {
    let typed = super::store::doc_in::<K>(doc.clone(), currencies).ok()?;
    let mut header = doc.header.clone();
    typed.header.write(&mut header);
    let mut tables = doc.tables.clone();
    typed.tables.write(&mut tables);
    let mut totals = doc.totals.clone();
    typed.totals.write(&mut totals);
    let mut out = changed_keys("header.", &doc.header, &header);
    out.extend(changed_keys("totals.", &doc.totals, &totals));
    for name in doc.tables.keys().chain(tables.keys()) {
        let (before, after) = (doc.tables.get(name), tables.get(name));
        let (b, a) = (
            // saturate: a table absent on one side has no rows there
            before.map(Vec::as_slice).unwrap_or(&[]),
            // saturate: a table absent on one side has no rows there
            after.map(Vec::as_slice).unwrap_or(&[]),
        );
        if b.len() != a.len() {
            out.push(format!("{name}: {} rows → {}", b.len(), a.len()));
            continue;
        }
        for (i, (rb, ra)) in b.iter().zip(a).enumerate() {
            out.extend(changed_keys(&format!("{name}[{i}]."), rb, ra));
        }
    }
    out.dedup();
    Some(out)
}

/// Keys of a typed type's stored body that its structure writes back differently (`None` if the
/// type is not typed or the body cannot be read strictly). The demo databases are checked with it:
/// writing must keep the JSON.
///
/// An amount in a currency whose currency field is filled cannot be read without the database: use
/// [`roundtrip_problems_in`].
pub fn roundtrip_problems(app: &crate::app::App, doc: &Document) -> Option<Vec<String>> {
    roundtrip_problems_in(app, doc, &Currencies::none())
}

/// [`roundtrip_problems`] with the currencies for amounts in a currency (`Currencies::of(&ctx)`).
pub fn roundtrip_problems_in(
    app: &crate::app::App,
    doc: &Document,
    currencies: &Currencies<'_>,
) -> Option<Vec<String>> {
    let (_, roundtrip) = app.slot::<TypedBodies>()?.types.get(&doc.doc_type)?;
    roundtrip(doc, currencies)
}

fn read_body<K: TypedDocument>(
    doc: &Document,
    strict: bool,
    currencies: &Currencies<'_>,
    errors: &mut Vec<FieldError>,
) {
    let inner = currencies.with_header(&doc.header);
    match strict {
        true => {
            K::Header::read_from_in(&doc.header, currencies, errors);
            K::Tables::read_from_in(&doc.tables, &inner, errors);
            K::Totals::read_from_in(&doc.totals, &inner, errors);
        }
        false => {
            K::Header::read_draft_from_in(&doc.header, currencies, errors);
            K::Tables::read_draft_from_in(&doc.tables, &inner, errors);
            K::Totals::read_draft_from_in(&doc.totals, &inner, errors);
        }
    }
}

fn read_ext<E: FieldSet>(
    doc: &Document,
    strict: bool,
    currencies: &Currencies<'_>,
    errors: &mut Vec<FieldError>,
) {
    match strict {
        true => {
            E::read_from_in(&doc.header, currencies, errors);
        }
        false => {
            E::read_draft_from_in(&doc.header, currencies, errors);
        }
    }
}

pub(crate) fn register<K: TypedDocument>(app: &mut AppBuilder) {
    // A second body for the same type would silently replace the first (D02).
    if !crate::platform::declare::unique(app, "typed_document", K::CODE) {
        return;
    }
    let bodies = app.slot_mut::<TypedBodies>();
    bodies
        .types
        .insert(K::CODE.to_string(), (read_body::<K>, roundtrip::<K>));
    let mut keys = StructureKeys::default();
    K::Header::keys(&mut keys.header);
    K::Totals::keys(&mut keys.totals);
    bodies.keys.insert(K::CODE.to_string(), keys);
    let mut links = Vec::new();
    K::Header::links(&mut links);
    K::Tables::links(&mut links);
    bodies.links.insert(K::CODE.to_string(), links);
    let totals = K::Totals::field_metas();
    if totals.iter().any(|f| f.typed.currency_source().is_some()) {
        bodies
            .totals
            .push((K::CODE.to_string(), totals, K::Header::field_metas()));
    }
}

pub(crate) fn register_ext<E: FieldSet>(app: &mut AppBuilder, cap: Capability) {
    let mut keys = Vec::new();
    E::keys(&mut keys);
    let mut links = Vec::new();
    E::links(&mut links);
    let bodies = app.slot_mut::<TypedBodies>();
    if !links.is_empty() {
        bodies.extension_links.push((cap.clone(), links));
    }
    bodies.extension_keys.push((cap.clone(), keys));
    bodies.extensions.push((cap, read_ext::<E>));
}

/// Problems in the body of a typed-type document (`None` if the type is not typed).
pub fn body_problems(app: &crate::app::App, doc: &Document) -> Option<Vec<String>> {
    body_problems_in(app, doc, &Currencies::none())
}

/// [`body_problems`] with the currencies for amounts in a currency.
pub fn body_problems_in(
    app: &crate::app::App,
    doc: &Document,
    currencies: &Currencies<'_>,
) -> Option<Vec<String>> {
    body_errors(app, doc, currencies).map(|errors| {
        errors
            .into_iter()
            .map(|m| {
                if m.field.is_empty() {
                    m.message
                } else {
                    format!("{}: {}", m.field, m.message)
                }
            })
            .collect()
    })
}

/// The application's document types whose body no structure describes
/// (`AppBuilder::typed_document::<K>()`). The rule reads every type, so the list is empty.
pub fn untyped_document_types(app: &crate::app::App) -> Vec<String> {
    let typed = app.slot::<TypedBodies>();
    let mut out: Vec<String> = app
        .document_metas()
        .filter(|m| typed.is_none_or(|b| !b.types.contains_key(&m.code)))
        .map(|m| m.code.clone())
        .collect();
    out.sort();
    out
}

/// Errors in a document body, with their fields: keys that are not fields of its type (суворе
/// введення: a body saved by an earlier version or around the API) and errors from reading it by
/// its structure (`None` if the type has no metadata).
fn body_errors(
    app: &crate::app::App,
    doc: &Document,
    currencies: &Currencies<'_>,
) -> Option<Vec<FieldError>> {
    let meta = app.document_meta(&doc.doc_type)?;
    let mut errors = crate::meta::unknown_keys::document_errors(app, meta, doc);
    read_values(
        app,
        meta,
        doc,
        doc.status == DocStatus::Posted,
        currencies,
        &mut errors,
    );
    Some(errors)
}

/// Reads every value in `doc`'s body by its structure and the structures other modules add to its
/// type; `strict` reads it as a posted document.
fn read_values(
    app: &crate::app::App,
    meta: &crate::meta::DocumentTypeMeta,
    doc: &Document,
    strict: bool,
    currencies: &Currencies<'_>,
    errors: &mut Vec<FieldError>,
) {
    let Some(bodies) = app.slot::<TypedBodies>() else {
        return;
    };
    if let Some((reader, _)) = bodies.types.get(&doc.doc_type) {
        reader(doc, strict, currencies, errors);
    }
    for (cap, ext) in &bodies.extensions {
        if meta.capabilities.contains(cap) {
            ext(doc, strict, currencies, errors);
        }
    }
}

/// Damaged stored values of `doc`: every body value that its field cannot read, in a draft or a
/// posted document alike. What a draft has not got yet is not damage, posting asks for it: a blank
/// required field, the blank account of a cost address whose analytics is entered first.
/// Each error names the field by its label and has the code [`crate::error::DAMAGED`]; an empty
/// result means the body reads. Keys that are not fields of the type are not damage: nobody reads
/// them, and the next save drops them.
///
/// The journal flags the row, `doc.get` shows the fields with errors, and posting, printing and a
/// document on the basis of it are rejected ([`crate::document::damage`]).
pub fn damaged_fields(
    app: &crate::app::App,
    doc: &Document,
    currencies: &Currencies<'_>,
) -> Vec<FieldError> {
    unreadable_values(app, doc, currencies)
        .into_iter()
        .filter(|m| doc.is_posted() || !crate::analytics::CostAddress::is_blank_account(m))
        .map(|m| m.with_code(crate::error::DAMAGED))
        .collect()
}

/// Values in `doc`'s body that its structure cannot read as a draft (a blank required field is not
/// an error here), each with its field named. Save rejects them together with the metadata errors
/// (1001, `posting::pipeline::validate_document`): the metadata knows a code or a fraction kept as
/// text only as a string, while the structure reads it by its type. So a value that readers cannot
/// read is never stored, and a stored one counts as document damage ([`damaged_fields`]).
pub(crate) fn unreadable_values(
    app: &crate::app::App,
    doc: &Document,
    currencies: &Currencies<'_>,
) -> Vec<FieldError> {
    let Some(meta) = app.document_meta(&doc.doc_type) else {
        return Vec::new();
    };
    let mut errors = Vec::new();
    read_values(app, meta, doc, false, currencies, &mut errors);
    errors
}

/// Adds the findings of the two rules: the organization's documents of typed types in the area with
/// status `status` whose bodies do not match their structures.
fn findings_of(
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &Area,
    status: DocStatus,
    out: &mut Vec<Finding>,
) -> Result<()> {
    let app = ctx.read.app();
    // Every type: the metadata of any type checks the keys that are no fields, and a typed one is
    // also read by its structure (`untyped_document_types` is empty).
    let docs = ctx.read.all_documents(&DocFilter {
        org: Some(*org),
        from: area.from,
        to: area.to,
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let currencies = Currencies::of(&ctx.read);
    for doc in docs.iter().filter(|d| d.status == status) {
        let Some(errors) = body_errors(app, doc, &currencies) else {
            continue;
        };
        if errors.is_empty() {
            continue;
        }
        let only_unknown = errors.iter().all(crate::meta::unknown_keys::is_key_error);
        let field = errors
            .iter()
            .map(|e| e.field.clone())
            .find(|f| !f.is_empty());
        let problems: Vec<String> = errors
            .into_iter()
            .map(|m| {
                if m.field.is_empty() {
                    m.message
                } else {
                    format!("{}: {}", m.field, m.message)
                }
            })
            .collect();
        let title = ctx
            .read
            .document_title(&doc.id)?
            .unwrap_or_else(|| doc.number.clone());
        let (cause, fix) = match status {
            _ if only_unknown => (
                "Тіло документа містить ключі, яких немає серед його полів (збережено попередньою версією програми або в обхід API): їх ніхто не читає, але помилка в назві поля могла сховати значення",
                "Перевірте, чи не мало це значення стояти в полі документа, і запишіть документ: збереження прибирає ключі, яких немає серед полів",
            ),
            DocStatus::Posted => (
                "Тіло проведеного документа збережено до того, як його вид описано структурою (попередня версія програми), або записано в обхід API: перепроведення, розрахунок чи друк такого документа його не прочитає",
                "Відкрийте документ, заповніть названі поля й перепроведіть його",
            ),
            DocStatus::Draft => (
                "Значення поля чернетки не читається (збережено попередньою версією програми або в обхід API): форма покаже поле порожнім, а проведення відмовить",
                "Відкрийте чернетку, заповніть названі поля й збережіть",
            ),
        };
        let mut finding = Finding::new(format!("{title}: {}", problems.join("; ")))
            .document(doc.id)
            .key(json!({"document": doc.id}))
            .cause(cause)
            .fix(fix)
            .details(json!({"docType": doc.doc_type, "problems": problems}));
        if let Some(field) = field {
            finding = finding.field(field);
        }
        out.push(finding);
    }
    Ok(())
}

/// `engine.draft_body_matches_structure`: the drafts.
pub struct DraftBodyMatchesStructure;

impl Invariant for DraftBodyMatchesStructure {
    fn code(&self) -> &str {
        DRAFT_BODY_MATCHES_STRUCTURE
    }

    fn label(&self) -> &str {
        "Тіло чернетки відповідає структурі документа: значення кожного поля коректні"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 2 (обов'язкові реквізити первинного документа)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 2", 2026, 4, 1))
            .area("document")
            .level(Level::L3)
            // A draft is not in the books: the save rejects a malformed value, so a finding is data
            // from an earlier version or was written around the API; posting rejects it.
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.13.2")
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/typed.rs::a_body_that_does_not_match_its_structure_is_reported")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        findings_of(ctx, org, area, DocStatus::Draft, out)
    }
}

/// `engine.body_matches_structure`: the posted documents.
pub struct BodyMatchesStructure;

impl Invariant for BodyMatchesStructure {
    fn code(&self) -> &str {
        BODY_MATCHES_STRUCTURE
    }

    fn label(&self) -> &str {
        "Тіло документа відповідає його структурі: проведений має всі обов'язкові реквізити, значення кожного поля коректні"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 2 (обов'язкові реквізити первинного документа)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 2", 2026, 4, 1))
            .area("document")
            .level(Level::L3)
            // The save checks the same fields by the metadata generated from the structure, so a
            // finding is a posted body from an earlier version (lacking a field the structure now
            // requires) or one written around the API; the accountant fills in the fields and
            // reposts.
            .gate(Gate::Integrity)
            .outcome(Outcome::Business)
            .since("0.13.2")
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/typed.rs::a_body_that_does_not_match_its_structure_is_reported")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        findings_of(ctx, org, area, DocStatus::Posted, out)
    }
}
