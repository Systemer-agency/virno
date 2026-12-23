//! Checks of the module declarations. Declaring what a module may not (an object on behalf of
//! another module, a code twice, a reference that leads nowhere, a name outside its namespace) is a
//! finding of `App::build`.
//!
//! * Every check is a file: [`d01_attribution`], [`d02_unique`], [`d03_namespace`] (and
//!   [`d03_tables`] for migration tables, [`d03_objects`] for object codes), [`d04_disjoint`],
//!   [`d05_refs`] (and [`cap_view`] for capability views, [`cap_ref`] for references by a
//!   capability), [`d06_foreign`], [`d07_derived`], [`d08_arity`], [`d09_manifest`],
//!   [`d10_regforms`], [`d12_order`], [`d13_obligations`], [`d14_settings`], [`d15_reviews`],
//!   [`d16_workspace`], [`d17_notices`]. The parts of D02, D03, D05, D06 and D13 about permissions
//!   read one result, the catalog of permissions, and share one file, [`access`]. D11 is a rule of
//!   the write API, not a check of `build`.
//! * **Each check sets the mode of each of its parts** (a constant in its file): a [`Mode::Error`]
//!   finding joins the errors of `build` («некоректна конфігурація застосунку: …», every finding at
//!   once); a [`Mode::Report`] finding is kept in [`App::declaration_findings`]. The test
//!   `server/tests/it/declarations.rs` requires the full application to have no findings.
//! * Registrations record in the builder's state (a slot, not the metadata JSON) what `build` can
//!   no longer see: the module that registers each object and codes claimed twice.
//!   `AppBuilder::build` calls [`early`] before it resolves the metadata (for the declarations it
//!   consumes: choice conditions, default placements, processors) and [`run`] after.
//! * The text of a finding is Ukrainian:
//!   `D05 [vat] обробка «vat.regforms»: метод «regforms.form.list» не існує`; its key for the
//!   ratchet list is `D05<TAB>vat<TAB>processor:vat.regforms:method` ([`Finding::key`]).

use std::collections::HashMap;

use crate::app::{App, AppBuilder};

pub(crate) mod access;
pub(crate) mod access_methods;
pub(crate) mod cap_ref;
pub(crate) mod cap_view;
pub(crate) mod d01_attribution;
pub(crate) mod d02_unique;
pub(crate) mod d03_namespace;
pub(crate) mod d03_objects;
pub(crate) mod d03_tables;
pub(crate) mod d04_disjoint;
pub(crate) mod d05_refs;
pub(crate) mod d06_foreign;
pub(crate) mod d07_derived;
pub(crate) mod d08_arity;
pub(crate) mod d09_manifest;
pub(crate) mod d10_regforms;
pub(crate) mod d12_order;
pub(crate) mod d13_obligations;
pub(crate) mod d14_settings;
pub(crate) mod d15_reviews;
pub(crate) mod d16_workspace;
pub(crate) mod d17_notices;
pub(crate) mod spaces;
#[cfg(test)]
mod tests;
pub(crate) mod verbs;

/// Modules that every module may depend on: the core and the crates of the platform level. A
/// reference into them is never foreign (D05 mode, D06).
pub const CORE_MODULES: &[&str] = &[ENGINE, "print", "regforms"];

/// The code of the core module.
pub(crate) const ENGINE: &str = "engine";

/// A check of the declarations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Check {
    /// Every object is attributed to the module that registers it.
    D01,
    /// A code is unique in its namespace.
    D02,
    /// A name is in the namespace of the module (its manifest).
    D03,
    /// The namespaces of the modules do not overlap.
    D04,
    /// Every reference by a string resolves.
    D05,
    /// No reference by a string to an object of a foreign module that is not the core.
    D06,
    /// The derived fields of the metadata are empty when registered.
    D07,
    /// A point of one contribution gets at most one.
    D08,
    /// The manifest is complete.
    D09,
    /// A DPS form package is correct.
    D10,
    /// A write of an undeclared parameter or information register (a rule of the write API).
    D11,
    /// The result of `build` does not depend on the order of the modules.
    D12,
    /// A module of the application meets its obligations: a print form of each document type, its
    /// marker, a place in the menu of each type and report.
    D13,
    /// A setting of the program is declared completely: a label, a description, a default within
    /// its bounds, the variants of a choice.
    D14,
    /// A «Перевірка обліку» review is declared completely: what it looks for (not just its label),
    /// who sees it, and the basis of a mark by dates.
    D15,
    /// An action or a signal of the workplace of a section is declared completely and within its
    /// limits: what a signal counts (not just its label), who sees it and where, its cases when it
    /// reads norms, and at most five actions of a module in a section.
    D16,
    /// A notice of the catalogue is declared completely: a Ukrainian name and condition, a norm, an
    /// action that exists in the interface (or informational), a confirmation mechanism that
    /// exists, and the cases where it fires and where it is silent.
    D17,
    /// A field of a document, of its table part or of an extension that refers to a document
    /// declares the kind of the link ([`crate::platform::links::meta`]).
    D21,
}

impl Check {
    /// `D01` … `D17`, `D21`.
    pub fn code(self) -> &'static str {
        match self {
            Check::D01 => "D01",
            Check::D02 => "D02",
            Check::D03 => "D03",
            Check::D04 => "D04",
            Check::D05 => "D05",
            Check::D06 => "D06",
            Check::D07 => "D07",
            Check::D08 => "D08",
            Check::D09 => "D09",
            Check::D10 => "D10",
            Check::D11 => "D11",
            Check::D12 => "D12",
            Check::D13 => "D13",
            Check::D14 => "D14",
            Check::D15 => "D15",
            Check::D16 => "D16",
            Check::D17 => "D17",
            Check::D21 => "D21",
        }
    }

    /// The mode of a finding a crate of the platform level reports itself
    /// ([`AppBuilder::finding`]): the mode of the default part of the check.
    pub(crate) fn default_mode(self) -> Mode {
        match self {
            Check::D01 => d01_attribution::MODE,
            Check::D02 => d02_unique::MODE,
            Check::D03 => d03_namespace::RPC,
            Check::D04 => d04_disjoint::MODE,
            Check::D05 => d05_refs::OWN,
            Check::D06 => d06_foreign::MODE,
            Check::D07 => d07_derived::MODE,
            Check::D08 => d08_arity::MODE,
            Check::D09 => d09_manifest::MODE,
            Check::D10 => d10_regforms::MODE,
            Check::D11 => Mode::Error,
            Check::D12 => d12_order::MODE,
            Check::D13 => d13_obligations::MODE,
            Check::D14 => d14_settings::MODE,
            Check::D15 => d15_reviews::MODE,
            Check::D16 => d16_workspace::MODE,
            Check::D17 => d17_notices::MODE,
            Check::D21 => crate::platform::links::meta::MODE,
        }
    }
}

/// What a finding does to `build`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Kept in [`App::declaration_findings`]; the test `declarations.rs` accepts none in the full
    /// application.
    Report,
    /// `build` fails and reports every finding at once.
    Error,
}

/// A finding of a declaration check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub check: Check,
    /// The module that registered what the finding is about (empty outside a module).
    pub module: String,
    /// The stable key of the subject (`processor:vat.regforms:method`).
    pub subject: String,
    /// The Ukrainian text: `D05 [vat] обробка «vat.regforms»: метод «…» не існує`.
    pub text: String,
    pub mode: Mode,
}

impl Finding {
    /// The line of the ratchet list: `D05<TAB>vat<TAB>processor:vat.regforms:method`.
    pub fn key(&self) -> String {
        format!("{}\t{}\t{}", self.check.code(), self.module, self.subject)
    }
}

/// Findings in the order they were found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Findings(Vec<Finding>);

impl Findings {
    /// Adds a finding; the same key with the same text is kept once.
    pub fn push(&mut self, f: Finding) {
        if !self
            .0
            .iter()
            .any(|x| x.key() == f.key() && x.text == f.text)
        {
            self.0.push(f);
        }
    }

    pub fn as_slice(&self) -> &[Finding] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The policy option or clause `section.name` and the module that registered it. D03 of the policy
/// sections needs it, because `PolicyOption.module` is the key of the section, not the module.
#[derive(Debug, Clone)]
pub(crate) struct PolicyOwner {
    pub section: String,
    pub name: String,
    pub module: String,
}

/// What the registrations record for the checks (a slot of the builder).
#[derive(Default)]
pub(crate) struct State {
    pub findings: Findings,
    /// `(kind, code) → module` for codes whose registration does not check repeats itself (D02).
    pub claims: HashMap<(&'static str, String), String>,
    pub policy_owners: Vec<PolicyOwner>,
    /// `(kind, code, module)` of the default placements ([`d05_refs::placement`]).
    pub placements: Vec<(crate::platform::meta::sections::ItemKind, String, String)>,
    /// `(form, path) → module` of the fields the catalog and document extensions add to the
    /// forms of other modules (`catalog:employee`, `tabNumber`): the field is the extension's.
    pub field_owners: HashMap<(String, String), String>,
    /// `(form, path)` of the reference fields that name their type by a capability
    /// (`FieldMeta::document_ref_with`): `build` resolves the type, the module names no code.
    pub by_capability: std::collections::HashSet<(String, String)>,
}

impl State {
    /// The module of the field `path` of the form `key:code`: the extension that added it, else
    /// `owner` (the module of the form).
    pub(crate) fn field_owner<'a>(
        &'a self,
        key: &str,
        code: &str,
        path: &str,
        owner: &'a str,
    ) -> &'a str {
        match self
            .field_owners
            .get(&(format!("{key}:{code}"), path.to_string()))
        {
            Some(m) => m,
            None => owner,
        }
    }
}

/// The columns that mirrors add to the tables of documents with typed sides (`build`,
/// `resolve_typed_sides`: the community of a local tax in «Ручна операція») belong to the mirror's
/// module.
fn mirror_field_owners(b: &mut AppBuilder) {
    let mut owners: Vec<((String, String), String)> = Vec::new();
    for (doc, _) in &b.typed_side_documents {
        let Some(e) = b.documents.get(doc) else {
            continue;
        };
        for m in b.mirrors.iter().filter(|m| m.has_typed_side()) {
            for (field, _, _) in m.row_fields() {
                for t in e
                    .meta
                    .tables
                    .iter()
                    .filter(|t| t.fields.iter().any(|f| f.name == field))
                {
                    owners.push((
                        (format!("document:{doc}"), format!("{}.{field}", t.name)),
                        m.module.clone(),
                    ));
                }
            }
        }
    }
    let state = b.slot_mut::<State>();
    for (key, module) in owners {
        state.field_owners.entry(key).or_insert(module);
    }
}

/// Records which module owns each extension field before `build` merges them.
fn field_owners(b: &mut AppBuilder) {
    let mut owners: HashMap<(String, String), String> = HashMap::new();
    for p in &b.catalog_extensions {
        let form = format!("catalog:{}", p.catalog_type);
        for f in &p.ext.fields {
            owners.insert((form.clone(), f.name.clone()), p.ext.module.clone());
        }
        for t in &p.ext.tables {
            for f in &t.fields {
                owners.insert(
                    (form.clone(), format!("{}.{}", t.name, f.name)),
                    p.ext.module.clone(),
                );
            }
        }
    }
    for (ty, field, module) in b.pending_document_extension_fields() {
        owners.insert((format!("document:{ty}"), field), module);
    }
    let by_capability = d05_refs::fields(b)
        .into_iter()
        .filter(|(_, _, f)| f.ref_capability.is_some())
        .map(|(form, path, _)| (format!("{}:{}", form.key, form.code), path))
        .collect();
    let state = b.slot_mut::<State>();
    state.field_owners = owners;
    state.by_capability = by_capability;
}

/// The findings of mode [`Mode::Report`] of the built application (a slot of the [`App`]).
#[derive(Default)]
pub(crate) struct Reported(pub Findings);

/// Records a finding of the module being registered.
pub(crate) fn push(b: &mut AppBuilder, check: Check, mode: Mode, subject: String, body: String) {
    let module = b.current_module.clone();
    push_as(b, check, mode, &module, subject, body);
}

/// Records a finding of `module`.
pub(crate) fn push_as(
    b: &mut AppBuilder,
    check: Check,
    mode: Mode,
    module: &str,
    subject: String,
    body: String,
) {
    let text = format!("{} [{module}] {body}", check.code());
    b.slot_mut::<State>().findings.push(Finding {
        check,
        module: module.to_string(),
        subject,
        text,
        mode,
    });
}

// The calls of the registrations: one line each in `app.rs`.

/// A catalog type is registered (D01, D07).
pub(crate) fn catalog(b: &mut AppBuilder, m: &crate::meta::CatalogTypeMeta) {
    d01_attribution::object(b, "довідник", "catalog", &m.code, &m.module);
    d07_derived::catalog(b, m);
}

/// A document type is registered (D01, D07).
pub(crate) fn document(b: &mut AppBuilder, m: &crate::meta::DocumentTypeMeta) {
    d01_attribution::object(b, "тип документа", "document", &m.code, &m.module);
    d07_derived::document(b, m);
}

/// A report is registered (D01, D07).
pub(crate) fn report(b: &mut AppBuilder, m: &crate::meta::ReportMeta) {
    d01_attribution::object(b, "звіт", "report", &m.code, &m.module);
    d07_derived::report(b, m);
}

/// A print form is registered (D01).
pub(crate) fn print_form(b: &mut AppBuilder, m: &crate::platform::print::PrintFormMeta) {
    d01_attribution::object(b, "друкована форма", "print_form", &m.code, &m.module);
}

/// A processor is registered (D01, D07).
pub(crate) fn processor(b: &mut AppBuilder, p: &crate::platform::meta::sections::ProcessorMeta) {
    d01_attribution::object(b, "обробка", "processor", &p.code, &p.module);
    d07_derived::processor(b, p);
}

/// A catalog extension is registered (D01).
pub(crate) fn catalog_extension(b: &mut AppBuilder, ty: &str, e: &crate::app::CatalogExtension) {
    d01_attribution::object(
        b,
        "розширення довідника",
        "catalog_extension",
        ty,
        &e.module,
    );
}

/// Claims the code `code` of the kind `key` (`subconto`, `negative_floor`, `typed_document`).
/// `false` if it is already claimed, which is a D02 finding.
pub(crate) fn unique(b: &mut AppBuilder, key: &'static str, code: &str) -> bool {
    d02_unique::claim(b, key, code)
}

/// Claims the point of one contribution `name`. `false` means a second contribution (D08).
pub(crate) fn one(b: &mut AppBuilder, name: &str) -> bool {
    d08_arity::claim(b, name)
}

/// Registers migrations. The module being registered claims the id of each one (a repeat is D02);
/// [`d03_tables`] checks the tables of its DDL.
pub(crate) fn migrations(b: &mut AppBuilder, migrations: &[store::Migration]) {
    for m in migrations {
        d02_unique::claim(b, "migration_id", m.id);
    }
}

/// The module that registers a seeder (D03 of the seeders).
pub(crate) fn seeder(b: &mut AppBuilder, name: &str) {
    d02_unique::owner(b, "seeder", name);
}

/// The module that registers a default placement (D05, D06).
pub(crate) fn placement(
    b: &mut AppBuilder,
    kind: crate::platform::meta::sections::ItemKind,
    code: &str,
) {
    d05_refs::placement(b, kind, code);
}

/// The module that registers the policy option or clause `section.name` (D03 of the policy).
pub(crate) fn policy(b: &mut AppBuilder, section: &str, name: &str) {
    d03_namespace::policy(b, section, name);
}

/// Checks the declarations that `build` consumes while it resolves the metadata. Called first in
/// `AppBuilder::build`, once every module has registered.
pub(crate) fn early(b: &mut AppBuilder) {
    field_owners(b);
    let mut out = Vec::new();
    let spaces = spaces::Spaces::of(b);
    d05_refs::early(b, &spaces, &mut out);
    d06_foreign::early(b, &mut out);
    for f in out {
        b.slot_mut::<State>().findings.push(f);
    }
}

/// Checks the resolved metadata, then adds the [`Mode::Error`] findings to `errors` and keeps the
/// [`Mode::Report`] ones for [`App::declaration_findings`]. `AppBuilder::build` calls it after
/// resolving the metadata and before reporting its errors.
pub(crate) fn run(b: &mut AppBuilder, errors: &mut Vec<String>) {
    mirror_field_owners(b);
    // The threshold versions of the reviews, read once for D02, D05 and the run.
    b.slot_mut::<crate::platform::review::ReviewRegistry>()
        .settle(errors);
    let mut out = Vec::new();
    {
        // The owners of the points check their contributions.
        let mut verified = Findings::default();
        b.verify_points(&mut verified);
        out.extend(verified.0);
        let spaces = spaces::Spaces::of(b);
        d03_namespace::check(b, &spaces, &mut out);
        d03_tables::check(b, &mut out);
        d03_objects::check(b, &spaces, &mut out);
        d04_disjoint::check(b, &mut out);
        d05_refs::check(b, &spaces, &mut out);
        cap_view::check(b, &mut out);
        d06_foreign::check(b, &mut out);
        // The extensions: their targets, GUARDS, FILLS, MOVES.
        d02_unique::extensions(b, &mut out);
        // The object kinds of the journal of changes that modules declare.
        d02_unique::audit_entities(b, &mut out);
        d05_refs::extensions(b, &mut out);
        d06_foreign::extensions(b, &mut out);
        d09_manifest::check(b, &mut out);
        d12_order::check(b, &mut out);
        d13_obligations::check(b, &mut out);
        // D03, D05 and D13 for the declarations in the catalog of permissions
        access::check(b, &spaces, &mut out);
        d14_settings::check(b, &mut out);
        d15_reviews::check(b, &spaces, &mut out);
        d16_workspace::check(b, &spaces, &mut out);
        d17_notices::check(b, &spaces, &mut out);
        verbs::check(b, &mut out);
    }
    let state = b.slot_mut::<State>();
    for f in out {
        state.findings.push(f);
    }
    let findings = std::mem::take(&mut state.findings);
    let mut reported = Findings::default();
    for f in findings.0 {
        match f.mode {
            Mode::Error => errors.push(f.text),
            Mode::Report => reported.push(f),
        }
    }
    b.slot_mut::<Reported>().0 = reported;
}

/// A finding of `module` (for the checks that read the builder and collect into `out`).
pub(crate) fn finding(
    check: Check,
    mode: Mode,
    module: &str,
    subject: String,
    body: String,
) -> Finding {
    Finding {
        check,
        module: module.to_string(),
        subject,
        text: format!("{} [{module}] {body}", check.code()),
        mode,
    }
}

impl crate::app::CoreBuilder<'_> {
    /// A finding of a declaration check, made by the core as the module being registered, in the
    /// mode of the check. The crates of the platform report theirs from `Point::verify` (the
    /// problems of a DPS form package, D10).
    pub fn finding(
        &mut self,
        check: Check,
        subject: impl Into<String>,
        text: impl Into<String>,
    ) -> &mut Self {
        push(
            self.app(),
            check,
            check.default_mode(),
            subject.into(),
            text.into(),
        );
        self
    }
}

impl App {
    /// The [`Mode::Report`] findings of the declaration checks, in the order they were found.
    pub fn declaration_findings(&self) -> &[Finding] {
        match self.slot::<Reported>() {
            Some(r) => r.0.as_slice(),
            None => &[],
        }
    }
}
