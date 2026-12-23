//! `ui.target.resolve`: for each target, whether it exists in this build and database, whether the
//! caller may see it (the interface rule: the menu shows a journal, catalog, report, processor or
//! regulated form by its viewing permission, a new document by `CREATE`, and a section when
//! something placed in it is visible), its label in Ukrainian and its link.
//!
//! A target the caller may not see is answered like `api.method`: `available: false`, the text of
//! the 1007 rejection the screen would give (`reason`) and what is missing
//! (`need: {permission, grantedBy}`, the database roles that give it). A rejection names the kind
//! and the type, never a number, an amount or a counterparty: a document the caller may not read is
//! labelled with its type only.

use std::collections::BTreeSet;

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::{Settings, Target, link};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::access::{AccessView, CatAction, DocAction, PermCode, ProcAction, RoleRef};
use crate::platform::api::access::refusal;
use crate::platform::api::openrpc::refs;
use crate::platform::meta::sections::{ExtraReport, MenuItemKind, MenuSection};

/// What one target is for the caller.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Resolved {
    /// The target as requested, normalized (fields in the order of the type).
    #[schemars(with = "refs::Target")]
    pub target: Value,
    /// The screen exists: the type, object or page exists in this build and database.
    pub exists: bool,
    /// The caller may open it (the rule of the interface).
    pub available: bool,
    /// What the user sees: «Журнал: Реалізація товарів і послуг», «Звіт: Оборотно-сальдова
    /// відомість»; for a document the caller may not read, only its type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// `/#/open?t=…`, to be appended to the server address (that of `/rpc` or of an agent channel);
    /// only for an available target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Why not: what is missing, or why the caller may not open it (the text of the refusal).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// What is missing for an unavailable target.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub need: Option<Need>,
    /// With `org`: whether the screen has an item in that organization's menu. `false` is not a
    /// rejection; the organization's profile hides it (a ФОП has no chart of accounts, a company
    /// without production no «Виробництво»), and the client shows it with «показувати всі розділи».
    /// Without `org` it is not checked (absent).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown: Option<bool>,
    /// Why it is not in the menu of the organization (`meta.sections {org, all}`, `hiddenHint`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden_hint: Option<String>,
}

/// What is missing: the permission and the database roles that give it (as in `api.method`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Need {
    /// The permission code; none for a section (any viewing permission for what is placed there).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
    pub granted_by: Vec<RoleLine>,
}

/// A database role.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct RoleLine {
    pub code: String,
    pub label: String,
}

/// What decides whether the caller sees a found target.
#[derive(Debug, Clone)]
enum Gate {
    /// Everyone who has logged in to the database (the help).
    Free,
    /// A permission. A code that is not in the catalog is seen only by a user with every
    /// permission.
    Perm(PermCode),
    /// A section of the menu: something placed there is seen (`meta.sections`).
    Section(String),
    /// A section's document journal: the caller must see a journal of the section (`READ` of a
    /// document type placed there).
    Journals(String),
}

/// The filter of a journal in its label: «, що проводяться, непроведені, без позначки на
/// вилучення, 01.12.2026–31.12.2026».
fn journal_filter(target: &Target) -> String {
    let Target::DocumentJournal {
        status,
        from,
        to,
        postable,
        include_deleted,
        ..
    } = target
    else {
        return String::new();
    };
    let (status, from, to) = (*status, *from, *to);
    let mut out = String::new();
    if *postable == Some(true) {
        out.push_str(", що проводяться");
    }
    match status {
        Some(super::JournalStatus::Draft) => out.push_str(", непроведені"),
        Some(super::JournalStatus::Posted) => out.push_str(", проведені"),
        None => {}
    }
    if *include_deleted == Some(false) {
        out.push_str(", без позначки на вилучення");
    }
    match (from, to) {
        (Some(f), Some(t)) => out.push_str(&format!(
            ", {}–{}",
            kernel::format_date_ua(f),
            kernel::format_date_ua(t)
        )),
        (Some(f), None) => out.push_str(&format!(", з {}", kernel::format_date_ua(f))),
        (None, Some(t)) => out.push_str(&format!(", по {}", kernel::format_date_ua(t))),
        (None, None) => {}
    }
    out
}

/// A found target: what the user sees and what decides it.
struct Found {
    label: String,
    /// The label when the caller may not see it (a document: its type only).
    hidden_label: Option<String>,
    gates: Vec<Gate>,
}

impl Found {
    fn new(label: impl Into<String>, gate: Gate) -> Found {
        Found {
            label: label.into(),
            hidden_label: None,
            gates: vec![gate],
        }
    }
}

/// Where a screen is in the menu (for `shown`).
enum MenuRef {
    /// An item of a group of a section (`meta.sections`).
    Item(MenuItemKind, String),
    /// A section itself.
    Section(String),
    /// A regulated form in a year: the list of the forms decides (`regforms.form.list {org,
    /// year}`, [`RegformFiling`]).
    Regform(String, Option<i32>),
    /// No item of the menu decides it (the help).
    Always,
}

/// The rule of the regulated form list applied to one form: whether the organization files the form
/// `form` in a year (without a year, by its status today). `Ok(Ok)` means it does,
/// `Ok(Err(reason))` says why not, and `Ok(None)` means there is no such form. The forms crate
/// provides it (`regforms::usecases::form_list::filing`): it is the very function the list judges
/// by, not a copy.
pub type RegformFiling = fn(
    &ReadCtx<'_>,
    &str,
    &kernel::Id,
    Option<i32>,
) -> Result<Option<std::result::Result<(), String>>>;

/// The slot of [`RegformFiling`].
#[derive(Default)]
pub struct RegformFilingSlot(Option<RegformFiling>);

impl crate::app::CoreBuilder<'_> {
    /// The rule by which the list of the regulated forms shows a form to an organization.
    pub fn regform_filing(&mut self, f: RegformFiling) -> &mut Self {
        self.app().slot_mut::<RegformFilingSlot>().0 = Some(f);
        self
    }
}

/// Resolves the targets of one call.
pub struct Resolver<'c, 'a> {
    ctx: &'c ReadCtx<'a>,
    /// The caller's menu sections (computed once).
    sections: Option<BTreeSet<String>>,
    /// The saved variants of reports placed in sections (computed once).
    variants: Option<Vec<ExtraReport>>,
    /// The profile of organization `org` and the caller's menu for it, including hidden items
    /// (`meta.sections {org, all: true}`).
    profile: Option<std::sync::Arc<dyn crate::platform::meta::sections::ProfileFacts>>,
    org: Option<kernel::Id>,
    org_menu: Option<Vec<MenuSection>>,
}

impl<'c> Resolver<'c, 'c> {
    /// A resolver; with `org`, `shown` follows that organization's menu (1001 if the organization
    /// is unknown).
    pub fn new(
        ctx: &'c (dyn crate::InteractiveReads + 'c),
        org: Option<&kernel::Id>,
    ) -> Result<Self> {
        let ctx = crate::platform::api::interactive::platform_reads(ctx);
        let profile = match org {
            Some(org) => {
                ctx.catalog_item_of("organization", org)
                    .map_err(|_| Error::field("org", "Організацію не знайдено"))?;
                ctx.profile_facts(org, ctx.today())?
                    .map(std::sync::Arc::from)
            }
            None => None,
        };
        Ok(Resolver {
            ctx,
            sections: None,
            variants: None,
            profile,
            org: org.copied(),
            org_menu: None,
        })
    }
}

impl<'c, 'a> Resolver<'c, 'a> {
    fn variants(&mut self) -> Result<&[ExtraReport]> {
        if self.variants.is_none() {
            self.variants = Some(crate::platform::report::variants::placements(self.ctx)?);
        }
        Ok(self.variants.get_or_insert_with(Vec::new))
    }

    /// One target.
    pub fn resolve(&mut self, target: &Target) -> Result<Resolved> {
        let json = target.to_json();
        let found = match self.find(target)? {
            Ok(found) => found,
            Err(reason) => {
                return Ok(Resolved {
                    target: json,
                    exists: false,
                    available: false,
                    label: None,
                    link: None,
                    reason: Some(reason),
                    need: None,
                    shown: None,
                    hidden_hint: None,
                });
            }
        };
        for gate in &found.gates {
            if let Some((reason, need)) = self.refused(gate)? {
                return Ok(Resolved {
                    target: json,
                    exists: true,
                    available: false,
                    label: Some(match found.hidden_label {
                        Some(hidden) => hidden,
                        None => found.label,
                    }),
                    link: None,
                    reason: Some(reason),
                    need: Some(need),
                    shown: None,
                    hidden_hint: None,
                });
            }
        }
        let (shown, hidden_hint) = match self.shown(target)? {
            Some((shown, hint)) => (Some(shown), hint),
            None => (None, None),
        };
        Ok(Resolved {
            target: json,
            exists: true,
            available: true,
            label: Some(found.label),
            link: Some(link::link(target)),
            reason: None,
            need: None,
            shown,
            hidden_hint,
        })
    }

    /// Where the screen of an available target is in the menu.
    fn menu_ref(&self, target: &Target) -> Result<MenuRef> {
        let app = self.ctx.app();
        let route = |r: &str| match processor_of_route(app, r) {
            Some(p) => MenuRef::Item(MenuItemKind::Processor, p.code.clone()),
            None => MenuRef::Always,
        };
        Ok(match target {
            Target::Dashboard => route(DASHBOARD_ROUTE),
            Target::DocumentJournal {
                doc_type: None,
                section: None,
                ..
            } => route(JOURNAL_ROUTE),
            Target::DocumentJournal {
                doc_type: None,
                section: Some(code),
                ..
            } => MenuRef::Section(code.clone()),
            Target::DocumentJournal {
                doc_type: Some(t), ..
            }
            | Target::NewDocument { doc_type: t, .. } => {
                MenuRef::Item(MenuItemKind::Document, t.clone())
            }
            Target::Document { id } => match self.ctx.document_type_of(id)? {
                Some(t) => MenuRef::Item(MenuItemKind::Document, t),
                None => MenuRef::Always,
            },
            Target::Catalog { catalog_type }
            | Target::CatalogItem { catalog_type, .. }
            | Target::NewCatalogItem { catalog_type, .. } => {
                MenuRef::Item(MenuItemKind::Catalog, catalog_type.clone())
            }
            Target::Report { code, .. } => MenuRef::Item(MenuItemKind::Report, code.clone()),
            Target::Section { code } => MenuRef::Section(code.clone()),
            Target::Processor { code, .. } => MenuRef::Item(MenuItemKind::Processor, code.clone()),
            Target::Regform { form, period, .. } => {
                MenuRef::Regform(form.clone(), period.map(|p| p.year()))
            }
            Target::HelpPage { .. } => MenuRef::Always,
            Target::Closing { .. } => route(CLOSING_ROUTE),
            Target::ChartOfAccounts => route(ACCOUNTS_ROUTE),
            Target::Settings(tab) => route(settings_route(tab)),
            Target::AuditJournal { .. } => route(AUDIT_ROUTE),
        })
    }

    /// `shown` and `hiddenHint` of an available target when `org` is given; `None` without `org`.
    fn shown(&mut self, target: &Target) -> Result<Option<(bool, Option<String>)>> {
        let Some(profile) = self.profile.clone() else {
            return Ok(None);
        };
        let place = self.menu_ref(target)?;
        if self.org_menu.is_none() {
            let variants = self.variants()?.to_vec();
            self.org_menu = Some(crate::platform::meta::sections::sections_with(
                self.ctx.app(),
                Some(profile.as_ref()),
                true,
                &variants,
                &crate::platform::meta::sections::PastData::default(),
                self.ctx.access(),
            ));
        }
        let menu: &[MenuSection] = match &self.org_menu {
            Some(m) => m,
            None => &[],
        };
        // The text for a hidden item: the hint of its section, or the one from `meta.sections`.
        let hidden = |section: &MenuSection| -> String {
            match &section.hidden_hint {
                Some(h) => h.clone(),
                None if profile.holds(crate::platform::meta::sections::ProfileFlag::Fop) => {
                    "не використовується для ФОП".to_string()
                }
                None => "не використовується організацією".to_string(),
            }
        };
        Ok(Some(match place {
            MenuRef::Always => (true, None),
            MenuRef::Regform(form, year) => {
                let rule = self.ctx.app().slot::<RegformFilingSlot>().and_then(|s| s.0);
                match (rule, self.org) {
                    (Some(rule), Some(org)) => match rule(self.ctx, &form, &org, year)? {
                        Some(Ok(())) | None => (true, None),
                        Some(Err(reason)) => (false, Some(reason)),
                    },
                    _ => (true, None),
                }
            }
            MenuRef::Section(code) => match menu.iter().find(|s| s.code == code) {
                Some(s) if s.visible => (true, None),
                Some(s) => (false, Some(hidden(s))),
                None => (false, Some(NOT_IN_MENU.to_string())),
            },
            MenuRef::Item(kind, code) => {
                let mut hint: Option<String> = None;
                let mut shown = false;
                for s in menu {
                    for i in s.groups.iter().flat_map(|g| g.items.iter()) {
                        if i.kind == kind && i.code == code {
                            if s.visible && i.visible != Some(false) {
                                shown = true;
                            } else if hint.is_none() {
                                hint = Some(hidden(s));
                            }
                        }
                    }
                }
                match (shown, hint) {
                    (true, _) => (true, None),
                    (false, Some(h)) => (false, Some(h)),
                    (false, None) => (false, Some(NOT_IN_MENU.to_string())),
                }
            }
        }))
    }

    /// The gate of a core screen that a menu item opens: the viewing permission of the processor
    /// with this `route` (the menu shows the item by it). A build without such an item leaves the
    /// screen free, since the client has it whatever the menu shows.
    fn screen_gate(&self, route: &str) -> Gate {
        match processor_of_route(self.ctx.app(), route) {
            Some(p) => Gate::Perm(PermCode::processor(&p.code, ProcAction::View)),
            None => Gate::Free,
        }
    }

    /// Whether the target exists: what it is and what decides its visibility, or why it is not
    /// there.
    fn find(&self, target: &Target) -> Result<std::result::Result<Found, String>> {
        let ctx = self.ctx;
        let app = ctx.app();
        let view = ctx.access();
        let can = |p: &PermCode| view.is_all() || view.can_code(p);
        let doc_meta = |code: &str| {
            app.document_meta(code).ok_or_else(|| {
                format!("Типу документа «{code}» у цій збірці немає (meta.documentTypes)")
            })
        };
        let catalog_meta = |code: &str| {
            app.catalog_meta(code)
                .ok_or_else(|| format!("Довідника «{code}» у цій збірці немає (meta.catalogTypes)"))
        };
        Ok(match target {
            Target::Dashboard => Ok(Found::new(
                "Робочий стіл",
                self.screen_gate(DASHBOARD_ROUTE),
            )),
            Target::DocumentJournal {
                doc_type: None,
                section: None,
                ..
            } => Ok(Found::new(
                format!("Журнал операцій{}", journal_filter(target)),
                self.screen_gate(JOURNAL_ROUTE),
            )),
            Target::DocumentJournal {
                doc_type: None,
                section: Some(code),
                ..
            } => match app.sections().into_iter().find(|s| s.code == *code) {
                None => Err(format!("Розділу «{code}» немає (meta.sections)")),
                Some(s) => Ok(Found::new(
                    format!(
                        "Журнал: документи розділу «{}»{}",
                        s.label,
                        journal_filter(target)
                    ),
                    Gate::Journals(code.clone()),
                )),
            },
            Target::DocumentJournal {
                doc_type: Some(code),
                ..
            } => doc_meta(code).map(|m| {
                Found::new(
                    format!("Журнал: {}{}", m.label_plural, journal_filter(target)),
                    Gate::Perm(PermCode::document(code, DocAction::Read)),
                )
            }),
            Target::Document { id } => match ctx.document_type_of(id)? {
                None => Err("Документа з таким id немає".to_string()),
                Some(code) => {
                    let type_label = app
                        .document_meta(&code)
                        .map_or_else(|| code.clone(), |m| m.label.clone());
                    let title = ctx
                        .document_title(id)?
                        .unwrap_or_else(|| type_label.clone());
                    Ok(Found {
                        label: title,
                        hidden_label: Some(format!("Документ «{type_label}»")),
                        gates: vec![Gate::Perm(PermCode::document(&code, DocAction::Read))],
                    })
                }
            },
            Target::NewDocument { doc_type, based_on } => match doc_meta(doc_type) {
                Err(e) => Err(e),
                Ok(m) if m.is_system() => Err(format!(
                    "Документ «{}» не створюють вручну: його створює програма",
                    m.label
                )),
                Ok(m) => {
                    let mut found = Found::new(
                        format!("Створити: {}", m.label),
                        Gate::Perm(PermCode::document(doc_type, DocAction::Create)),
                    );
                    match based_on {
                        None => Ok(found),
                        Some(basis) => match ctx.document_type_of(basis)? {
                            None => Err("Документа-підстави з таким id немає".to_string()),
                            // First check the right to read the base document, as
                            // `doc.new {basedOn}` does: a base document the caller may not read is
                            // rejected, whatever its type.
                            Some(source) if !can(&PermCode::document(&source, DocAction::Read)) => {
                                found
                                    .gates
                                    .push(Gate::Perm(PermCode::document(&source, DocAction::Read)));
                                Ok(found)
                            }
                            Some(source) if !m.based_on.contains(&source) => {
                                let source_label = app
                                    .document_meta(&source)
                                    .map_or_else(|| source.clone(), |s| s.label.clone());
                                Err(format!(
                                    "«{}» не вводять на підставі «{source_label}»",
                                    m.label
                                ))
                            }
                            Some(source) => {
                                let title = match ctx.document_title(basis)? {
                                    Some(t) => t,
                                    None => source_label_of(app, &source),
                                };
                                found.hidden_label = Some(found.label.clone());
                                found.label = format!("{} на підставі «{title}»", found.label);
                                found
                                    .gates
                                    .push(Gate::Perm(PermCode::document(&source, DocAction::Read)));
                                Ok(found)
                            }
                        },
                    }
                }
            },
            Target::Catalog { catalog_type } => catalog_meta(catalog_type).map(|m| {
                Found::new(
                    format!("Довідник: {}", m.label_plural),
                    Gate::Perm(PermCode::catalog(catalog_type, CatAction::Read)),
                )
            }),
            Target::CatalogItem { catalog_type, id } => match catalog_meta(catalog_type) {
                Err(e) => Err(e),
                Ok(m) => match ctx.catalog_item_opt(id)? {
                    Some(item) if item.catalog_type == *catalog_type => Ok(Found {
                        label: format!("{}: {}", m.label, item.name),
                        hidden_label: Some(format!("Елемент довідника «{}»", m.label)),
                        gates: vec![Gate::Perm(PermCode::catalog(catalog_type, CatAction::Read))],
                    }),
                    _ => Err(format!("Елемента довідника «{}» з таким id немає", m.label)),
                },
            },
            Target::NewCatalogItem {
                catalog_type,
                parent,
                group,
                copy_of,
            } => match catalog_meta(catalog_type) {
                Err(e) => Err(e),
                Ok(m) if (*group || parent.is_some()) && !m.hierarchical => {
                    Err(format!("Довідник «{}» не має груп", m.label_plural))
                }
                Ok(m) => {
                    let item_of =
                        |id: &kernel::Id| -> Result<Option<crate::platform::catalog::CatalogItem>> {
                            Ok(ctx
                                .catalog_item_opt(id)?
                                .filter(|i| i.catalog_type == *catalog_type))
                        };
                    let parent_ok = match parent {
                        Some(p) => item_of(p)?.is_some_and(|i| i.is_group),
                        None => true,
                    };
                    let copy = match copy_of {
                        Some(c) => item_of(c)?.map(Some).ok_or(()),
                        None => Ok(None),
                    };
                    match (parent_ok, copy) {
                        (false, _) => Err(format!(
                            "Групи довідника «{}» з таким id немає",
                            m.label_plural
                        )),
                        (_, Err(())) => {
                            Err(format!("Елемента довідника «{}» з таким id немає", m.label))
                        }
                        (true, Ok(copy)) => {
                            let label = match (&copy, group) {
                                (Some(item), _) => format!("Копія: {}", item.name),
                                (None, true) => format!("Нова група: {}", m.label_plural),
                                (None, false) => format!("Створити: {}", m.label),
                            };
                            Ok(Found {
                                label,
                                hidden_label: Some(format!("Створити: {}", m.label)),
                                gates: vec![Gate::Perm(PermCode::catalog(
                                    catalog_type,
                                    CatAction::Create,
                                ))],
                            })
                        }
                    }
                }
            },
            Target::Report { code, params, .. } => match app.report_meta(code) {
                None => Err(format!("Звіту «{code}» у цій збірці немає (meta.reports)")),
                Some(m) => {
                    let names: Vec<&str> = m.params.iter().map(|p| p.name.as_str()).collect();
                    let unknown: Vec<&String> = params
                        .iter()
                        .flat_map(|p| p.keys())
                        .filter(|k| !names.contains(&k.as_str()))
                        .collect();
                    if unknown.is_empty() {
                        Ok(Found::new(
                            format!("Звіт: {}", m.label),
                            Gate::Perm(PermCode::report(code)),
                        ))
                    } else {
                        let unknown: Vec<&str> = unknown.iter().map(|k| k.as_str()).collect();
                        Err(format!(
                            "У звіту «{}» немає параметрів {}; параметри: {}",
                            m.label,
                            unknown.join(", "),
                            names.join(", ")
                        ))
                    }
                }
            },
            Target::Section { code } => {
                match app.sections().into_iter().find(|s| s.code == *code) {
                    None => Err(format!("Розділу «{code}» немає (meta.sections)")),
                    Some(s) => Ok(Found::new(
                        format!("Розділ: {}", s.label),
                        Gate::Section(code.clone()),
                    )),
                }
            }
            Target::Processor { code, period } => {
                match app.processors().find(|p| p.code == *code) {
                    None => Err(format!(
                        "Обробки «{code}» у цій збірці немає (meta.sections)"
                    )),
                    // A month only where the screen shows one (`ProcessorMeta::on_month`):
                    // elsewhere the client would open the working period, not the month the target
                    // names.
                    Some(p) if period.is_some() && !p.on_month => Err(format!(
                        "Обробка «{}» не відкривається на місяці: її екран не показує місяць \
                     (ціль без period)",
                        p.label
                    )),
                    Some(p) => {
                        let section = app
                            .sections()
                            .into_iter()
                            .find(|s| s.code == p.section)
                            .map_or_else(|| p.section.clone(), |s| s.label.clone());
                        Ok(Found::new(
                            format!("{section} → {}", p.label),
                            Gate::Perm(PermCode::processor(code, ProcAction::View)),
                        ))
                    }
                }
            }
            Target::Regform {
                form,
                period,
                document,
                ..
            } => {
                let title = crate::platform::api::openrpc::catalog(app).and_then(|c| {
                    c.regforms()
                        .iter()
                        .find(|f| f.code == *form)
                        .map(|f| f.title.clone())
                });
                let (stored, document_type) = match document {
                    Some(d) => match ctx.document_type_of(d)? {
                        Some(t) => (true, Some(t)),
                        None => (false, None),
                    },
                    None => (true, None),
                };
                match title {
                    None => Err(format!(
                        "Форми звітності «{form}» у цій збірці немає (regforms.form.list)"
                    )),
                    Some(_) if !stored => Err("Документа з таким id немає".to_string()),
                    Some(title) => {
                        let label = match period {
                            Some(p) => format!("Звітність: {title} за {}", p.label_ua()),
                            None => format!("Звітність: {title}"),
                        };
                        let gate = match PermCode::parse(&format!("regform:{form}:VIEW")) {
                            Ok(p) => Gate::Perm(p),
                            Err(_) => Gate::Free,
                        };
                        let mut found = Found::new(label, gate);
                        // The form's document is read like any other.
                        if let Some(t) = document_type {
                            found
                                .gates
                                .push(Gate::Perm(PermCode::document(&t, DocAction::Read)));
                        }
                        Ok(found)
                    }
                }
            }
            Target::Closing { period, year } => {
                let label = match (period, year) {
                    (Some(p), _) => format!("Закриття місяця: {}", p.label_ua()),
                    (None, Some(y)) => format!("Закриття року: {y}"),
                    (None, None) => "Закриття місяця і року".to_string(),
                };
                Ok(Found::new(label, self.screen_gate(CLOSING_ROUTE)))
            }
            Target::ChartOfAccounts => Ok(Found::new(
                "План рахунків",
                self.screen_gate(ACCOUNTS_ROUTE),
            )),
            Target::Settings(tab) => self.settings(tab),
            Target::HelpPage { page, anchor } => {
                let wanted = match anchor {
                    Some(a) => a.as_str(),
                    None => "",
                };
                match app.help_title(page, wanted) {
                    None => Err(format!("Сторінки довідки «{page}» немає")),
                    Some((title, heading)) => match (anchor, heading) {
                        (None, _) => Ok(Found::new(format!("Довідка: {title}"), Gate::Free)),
                        (Some(_), Some(h)) => {
                            Ok(Found::new(format!("Довідка: {title} → {h}"), Gate::Free))
                        }
                        (Some(a), None) => Err(format!(
                            "На сторінці довідки «{title}» немає заголовка з якорем «{a}»"
                        )),
                    },
                }
            }
            Target::AuditJournal {
                user,
                entity,
                entity_id,
            } => {
                let label = if user.is_some() || entity.is_some() || entity_id.is_some() {
                    "Журнал змін (з відбором)"
                } else {
                    "Журнал змін"
                };
                Ok(Found::new(label, self.screen_gate(AUDIT_ROUTE)))
            }
        })
    }

    /// A «Налаштування» tab: its option, norm or setting exists.
    fn settings(&self, tab: &Settings) -> std::result::Result<Found, String> {
        let app = self.ctx.app();
        let label = match tab {
            Settings::Accounting { option: None } => "Період і облікова політика".to_string(),
            Settings::Accounting { option: Some(code) } => {
                let found = app
                    .policy_options()
                    .find(|o| format!("{}.{}", o.module, o.field.name) == *code)
                    .ok_or_else(|| {
                        format!("Опції облікової політики «{code}» немає (meta.policyOptions)")
                    })?;
                format!("Облікова політика: {}", found.field.label)
            }
            Settings::Rates { currency } => match currency {
                // The label names a currency of the catalog, never the text of the request.
                Some(c) => match self.ctx.catalog_by_code(CURRENCY_CATALOG, c) {
                    Ok(Some(item)) => format!("Курси валют: {} {}", item.code, item.name),
                    Ok(None) => {
                        return Err(format!("Валюти «{c}» у довіднику «Валюти» немає"));
                    }
                    Err(e) => return Err(e.to_string()),
                },
                None => "Курси валют".to_string(),
            },
            Settings::Norms { norm, date } => {
                let base = match norm {
                    None => "Норми законодавства".to_string(),
                    Some(code) => {
                        let def = app
                            .norm_defs()
                            .iter()
                            .find(|d| d.code == code.as_str())
                            .ok_or_else(|| format!("Норми «{code}» немає (norms.list)"))?;
                        format!("Норми законодавства: {}", def.label)
                    }
                };
                match date {
                    Some(d) => format!("{base} на {}", kernel::format_date_ua(*d)),
                    None => base,
                }
            }
            Settings::Program { setting } => match setting {
                None => "Налаштування програми".to_string(),
                Some(code) => {
                    let def = app
                        .setting_defs()
                        .iter()
                        .find(|d| d.code == code.as_str())
                        .ok_or_else(|| {
                            format!("Налаштування програми «{code}» немає (settings.list)")
                        })?;
                    format!("Налаштування програми: {}", def.label)
                }
            },
            Settings::Interface => "Налаштування інтерфейсу".to_string(),
            Settings::Network => "Мережевий доступ".to_string(),
            Settings::BugReports => "Повідомлення про проблему".to_string(),
            Settings::ReferenceData => "Довідкові дані".to_string(),
            Settings::General => "Налаштування: база даних".to_string(),
        };
        Ok(Found::new(label, self.screen_gate(settings_route(tab))))
    }

    /// `None` if the caller passes the gate; otherwise the reason and what is missing.
    fn refused(&mut self, gate: &Gate) -> Result<Option<(String, Need)>> {
        let ctx = self.ctx;
        let view = ctx.access();
        if view.is_all() {
            return Ok(None);
        }
        match gate {
            Gate::Free => Ok(None),
            Gate::Perm(p) => {
                // The rule of the menu: the permission itself (`sections_with`, `can_code`).
                if view.can_code(p) {
                    return Ok(None);
                }
                let (message, data) = parts(refusal::no_permission(view, None, Some(p)));
                Ok(Some((
                    message,
                    Need {
                        permission: data["permission"].as_str().map(str::to_string),
                        granted_by: lines(&view.granted_by(Some(p))),
                    },
                )))
            }
            Gate::Section(code) => {
                if self.menu()?.contains(code) {
                    return Ok(None);
                }
                // The roles whose own menu has the section, applying the menu rule to each role
                // alone (`meta.sections` of a user with only that role).
                let variants = self.variants()?.to_vec();
                let app = ctx.app();
                let granted = view.roles_whose(|one| {
                    crate::platform::meta::sections::sections_with(
                        app,
                        None,
                        false,
                        &variants,
                        &crate::platform::meta::sections::PastData::default(),
                        one,
                    )
                    .iter()
                    .any(|s| s.code == *code)
                });
                let label = ctx
                    .app()
                    .sections()
                    .into_iter()
                    .find(|s| s.code == *code)
                    .map_or_else(|| code.clone(), |s| s.label.clone());
                Ok(Some((
                    section_refusal(view, &label, &granted),
                    Need {
                        permission: None,
                        granted_by: lines(&granted),
                    },
                )))
            }
            Gate::Journals(code) => {
                let variants = self.variants()?.to_vec();
                let app = ctx.app();
                if Self::has_journal(app, &variants, view, code) {
                    return Ok(None);
                }
                let granted = view.roles_whose(|one| Self::has_journal(app, &variants, one, code));
                let label = app
                    .sections()
                    .into_iter()
                    .find(|s| s.code == *code)
                    .map_or_else(|| code.clone(), |s| s.label.clone());
                Ok(Some((
                    section_refusal(view, &label, &granted),
                    Need {
                        permission: None,
                        granted_by: lines(&granted),
                    },
                )))
            }
        }
    }

    /// Whether the menu of the caller `view` has a journal of documents in the section `code`.
    fn has_journal(
        app: &crate::app::App,
        variants: &[ExtraReport],
        view: &AccessView,
        code: &str,
    ) -> bool {
        crate::platform::meta::sections::sections_with(
            app,
            None,
            false,
            variants,
            &crate::platform::meta::sections::PastData::default(),
            view,
        )
        .iter()
        .filter(|s| s.code == code)
        .flat_map(|s| s.groups.iter().flat_map(|g| g.items.iter()))
        .any(|i| i.kind == MenuItemKind::Document)
    }

    /// The section codes of the caller's menu (`meta.sections`).
    fn menu(&mut self) -> Result<&BTreeSet<String>> {
        if self.sections.is_none() {
            let variants = self.variants()?.to_vec();
            let menu = crate::platform::meta::sections::sections_with(
                self.ctx.app(),
                None,
                false,
                &variants,
                &crate::platform::meta::sections::PastData::default(),
                self.ctx.access(),
            );
            self.sections = Some(menu.into_iter().map(|s| s.code).collect());
        }
        Ok(self.sections.get_or_insert_with(BTreeSet::new))
    }
}

/// Core screens that are targets in their own right, identified by the routes of their menu items
/// (`ProcessorMeta::route`, server metadata). The menu item is the gate, so the platform never
/// names a processor of the accounting core by its code.
const DASHBOARD_ROUTE: &str = "/";

/// The catalog of the currencies (`SETTINGS RATES {currency}`: a code of it, not any text).
const CURRENCY_CATALOG: &str = "currency";

/// `hiddenHint` of a screen with no item in the organization's menu.
const NOT_IN_MENU: &str = "у меню цієї організації такого пункту немає";
const JOURNAL_ROUTE: &str = "/documents";
const ACCOUNTS_ROUTE: &str = "/accounts";
const CLOSING_ROUTE: &str = "/closing";
const AUDIT_ROUTE: &str = "/admin/audit";

/// The route of the menu item that opens a «Налаштування» tab.
pub fn settings_route(tab: &Settings) -> &'static str {
    match tab {
        Settings::Accounting { .. } => "/settings?tab=accounting",
        Settings::Rates { .. } => "/settings?tab=rates",
        Settings::Norms { .. } => "/settings?tab=norms",
        Settings::Program { .. } => "/settings?tab=program",
        Settings::Interface => "/settings?tab=interface",
        Settings::Network => "/settings?tab=network",
        Settings::BugReports => "/settings?tab=bugReports",
        Settings::ReferenceData => "/settings?tab=referenceData",
        Settings::General => "/settings?tab=general",
    }
}

/// The menu processor whose `route` is exactly `route` (the first by section and order).
pub fn processor_of_route<'a>(
    app: &'a crate::app::App,
    route: &str,
) -> Option<&'a crate::platform::meta::sections::ProcessorMeta> {
    app.processors()
        .filter(|p| p.route.as_deref() == Some(route))
        .min_by(|a, b| (&a.section, a.order, &a.code).cmp(&(&b.section, b.order, &b.code)))
}

/// The text of a section the caller does not see (as `api.module` of a module it does not see).
fn section_refusal(view: &AccessView, label: &str, granted: &[RoleRef]) -> String {
    if view.roles().is_empty() {
        return "Вам ще не надано прав у цій базі. Зверніться до адміністратора бази.".into();
    }
    let mine: Vec<&str> = view.roles().iter().map(|r| r.label.as_str()).collect();
    let gives = if granted.is_empty() {
        String::new()
    } else {
        let names: Vec<String> = granted.iter().map(|r| format!("«{}»", r.label)).collect();
        format!(" Доступ дають ролі {}.", names.join(", "))
    };
    format!(
        "Розділ «{label}» вам недоступний: ваші ролі не дають права на жоден його документ, довідник, звіт чи обробку. Ваші ролі: {}.{gives} Зверніться до адміністратора бази.",
        mine.join(", ")
    )
}

/// A document type's label, or its code if the build has no such type.
fn source_label_of(app: &crate::app::App, code: &str) -> String {
    match app.document_meta(code) {
        Some(m) => m.label.clone(),
        None => code.to_string(),
    }
}

fn lines(roles: &[RoleRef]) -> Vec<RoleLine> {
    roles
        .iter()
        .map(|r| RoleLine {
            code: r.code.clone(),
            label: r.label.clone(),
        })
        .collect()
}

/// The message and the data of a refusal.
fn parts(e: Error) -> (String, Value) {
    if let Error::Auth { message, data, .. } = e {
        return match data {
            Some(d) => (message, d),
            None => (message, Value::Null),
        };
    }
    (e.to_string(), Value::Null)
}
