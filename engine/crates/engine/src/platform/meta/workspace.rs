//! A section's workplace («Робоче місце ділянки»): what a section page offers besides its index,
//! namely the main «Створити» actions ([`Action`], declared by the object's owner with
//! `m.menu(Menu::action(..))`) and the «Потребує уваги» signals (`engine::review::SignalMeta`,
//! declared with `m.signals`, `m.deadline_signal`), plus the line describing the area
//! (`SectionMeta::summary`).
//!
//! The server decides which actions and signals a caller has, the client how to lay them out:
//! `meta.sections` gives each visible section its `workspace` with only the actions the caller may
//! perform (a new document needs `CREATE` on its type; a processor `RUN`, or `VIEW` for a screen
//! without a method; a report `RUN`) and only the signals the caller may see (any right on
//! `subjects`), for the organization profile (`Visibility`, the applicability of the declaring
//! module). **An action grants no right**: the bricks of the sections are generated from the
//! placements, not from the actions.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use super::sections::{MenuSection, ProfileFacts, Section, Visibility};
use crate::app::App;
use crate::platform::access::{AccessView, CatAction, DocAction, PermCode, ProcAction};
use crate::platform::api::target::Target;

/// The section of an action or a signal: a core section by its type ([`Section`]), or a section the
/// module registers itself ([`SectionRef::own`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionRef {
    code: String,
    own: bool,
}

impl SectionRef {
    /// A section the module registers itself («Виробництво», «Роздріб», «Місцеві податки»):
    /// `build` checks it is the module's (D06).
    pub fn own(code: &str) -> SectionRef {
        SectionRef {
            code: code.to_string(),
            own: true,
        }
    }

    /// The section code.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Named as a section of the module itself.
    pub(crate) fn is_own(&self) -> bool {
        self.own
    }
}

impl From<Section> for SectionRef {
    fn from(s: Section) -> SectionRef {
        SectionRef {
            code: s.code().to_string(),
            own: false,
        }
    }
}

/// What an action opens; the object belongs to the module (D05, D06).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ActionObject {
    /// A new document form of this type.
    NewDocument(String),
    /// A processor of the module (its screen, or the form of its method).
    Processor(String),
    /// A report of the module (its form, not yet run).
    Report(String),
    /// A catalog of the module (its list).
    Catalog(String),
}

impl ActionObject {
    /// The code of the object.
    pub(crate) fn code(&self) -> &str {
        match self {
            ActionObject::NewDocument(c)
            | ActionObject::Processor(c)
            | ActionObject::Report(c)
            | ActionObject::Catalog(c) => c,
        }
    }

    /// How the object is named in a finding of `build`.
    pub(crate) fn text(&self) -> String {
        match self {
            ActionObject::NewDocument(c) => format!("новий документ «{c}»"),
            ActionObject::Processor(c) => format!("обробка «{c}»"),
            ActionObject::Report(c) => format!("звіт «{c}»"),
            ActionObject::Catalog(c) => format!("довідник «{c}»"),
        }
    }
}

/// A «Створити» action of a section's workplace: a new document of one of the module's types, its
/// processor, its report or the list of its catalog, with its place among the section's actions
/// (`order`: 1…5 are the page keys 1…5) and the line under its name (`hint`).
///
/// ```
/// use engine::app::Menu;
/// use engine::sections::{Action, Section};
/// let a = Action::processor("reporting.allReports", Section::Reporting, 40);
/// let _ = Menu::action(a.hint("обрані першими, пошук"));
/// ```
///
/// A new document is of a document type only: a catalog marker does not compile.
///
/// ```compile_fail
/// use engine::kinds::Counterparty;
/// use engine::sections::{Action, Section};
/// let a = Action::create::<Counterparty>(Section::Sales, 10);
/// ```
#[derive(Debug, Clone)]
pub struct Action {
    pub(crate) object: ActionObject,
    pub(crate) section: SectionRef,
    pub(crate) order: u32,
    pub(crate) label: Option<String>,
    pub(crate) hint: Option<String>,
    pub(crate) visible: Option<Visibility>,
    pub(crate) preset: BTreeMap<String, Value>,
    pub(crate) module: String,
}

impl Action {
    fn of(object: ActionObject, section: SectionRef, order: u32) -> Action {
        Action {
            object,
            section,
            order,
            label: None,
            hint: None,
            visible: None,
            preset: BTreeMap::new(),
            module: String::new(),
        }
    }

    /// A new document of the type marked by `K` (a document type of the module).
    pub fn create<K: crate::typed::Kind>(section: impl Into<SectionRef>, order: u32) -> Action {
        const {
            assert!(
                matches!(K::TARGET, crate::typed::RefTarget::Document),
                "Action::create — лише тип документа"
            );
        }
        Action::of(
            ActionObject::NewDocument(K::CODE.to_string()),
            section.into(),
            order,
        )
    }

    /// The processor `code` of the module (its screen or the form of its method).
    pub fn processor(code: &str, section: impl Into<SectionRef>, order: u32) -> Action {
        Action::of(
            ActionObject::Processor(code.to_string()),
            section.into(),
            order,
        )
    }

    /// The report `code` of the module (its form).
    pub fn report(code: &str, section: impl Into<SectionRef>, order: u32) -> Action {
        Action::of(
            ActionObject::Report(code.to_string()),
            section.into(),
            order,
        )
    }

    /// The list of the catalog marked by `K` (a catalog of the module).
    pub fn catalog<K: crate::typed::Kind>(section: impl Into<SectionRef>, order: u32) -> Action {
        const {
            assert!(
                matches!(K::TARGET, crate::typed::RefTarget::Catalog),
                "Action::catalog — лише довідник"
            );
        }
        Action::of(
            ActionObject::Catalog(K::CODE.to_string()),
            section.into(),
            order,
        )
    }

    /// Uses this name instead of the object's name («Надходження оплати від покупця»).
    pub fn label(mut self, label: &str) -> Self {
        self.label = Some(label.to_string());
        self
    }

    /// The line under the name («видаткова накладна, акт»).
    pub fn hint(mut self, hint: &str) -> Self {
        self.hint = Some(hint.to_string());
        self
    }

    /// The condition over the profile of the organization.
    pub fn visible(mut self, visible: Visibility) -> Self {
        self.visible = Some(visible);
        self
    }

    /// Sets a header field value on the new document (the kind of operation): `build` checks that
    /// the field is in the type's metadata and the value is among its `enumValues`.
    pub fn preset(mut self, field: &str, value: impl Into<Value>) -> Self {
        self.preset.insert(field.to_string(), value.into());
        self
    }
}

/// The actions declared with `m.menu(Menu::action(..))`, in the order of the registration.
#[derive(Debug, Default, Clone)]
pub(crate) struct Actions(pub Vec<Action>);

/// An action «Створити» of a section.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceAction {
    /// The code of the object: a document type, a processor, a report, a catalog.
    pub code: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The position among the actions; the first five get the keys 1…5.
    pub order: u32,
    // The screen the action opens: a `Target` of four kinds.
    #[schemars(with = "ActionTarget")]
    pub target: Value,
    /// Header values of the new document (`{operation: FROM_CUSTOMER}`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub preset: BTreeMap<String, Value>,
}

/// The `Target` an action opens: one of four kinds.
// The schema of `WorkspaceAction.target` only: the whole `Target` would double the description of
// `meta.*` for agents.
#[derive(schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ActionTarget {
    NewDocument {
        #[serde(rename = "type")]
        doc_type: String,
    },
    Processor {
        code: String,
    },
    Report {
        code: String,
    },
    Catalog {
        #[serde(rename = "type")]
        catalog_type: String,
    },
}

/// What the section's «Потребує уваги» panel counts (the numbers come from `review.signal.list`).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SignalInfo {
    pub code: String,
    pub label: String,
    /// The place on the panel of the section.
    pub order: u32,
    pub cost: crate::platform::review::SignalCost,
    pub scope: crate::platform::review::SignalSpan,
    /// What it counts (the hint «ⓘ», Shift+F1).
    pub explain: String,
}

/// The workplace of a section in `meta.sections`.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    /// What the accounting area is, in one line under the title.
    pub summary: String,
    /// «Створити», in order; empty if the caller has none.
    pub actions: Vec<WorkspaceAction>,
    /// «Потребує уваги», in order; empty if the caller has none.
    pub signals: Vec<SignalInfo>,
}

/// Whether the declaration of `module` applies to the organization of `profile` (per the module
/// manifest); without a profile it does.
fn module_applies(app: &App, module: &str, profile: Option<&dyn ProfileFacts>) -> bool {
    let Some(profile) = profile else {
        return true;
    };
    app.applies(
        crate::platform::manifest::Applied::Module(module),
        None,
        profile,
    )
}

/// The target and label of an action the caller may perform, or `None` if they may not (no right,
/// the object is not in this build, or it is a system document type).
fn action_of(app: &App, view: &AccessView, a: &Action) -> Option<(Target, String)> {
    let can = |p: PermCode| view.is_all() || view.can_code(&p);
    match &a.object {
        ActionObject::NewDocument(code) => {
            let m = app.document_meta(code)?;
            if m.is_system() || !can(PermCode::document(code, DocAction::Create)) {
                return None;
            }
            Some((
                Target::NewDocument {
                    doc_type: code.clone(),
                    based_on: None,
                },
                m.label.clone(),
            ))
        }
        ActionObject::Processor(code) => {
            let p = app.processors().find(|p| &p.code == code)?;
            let has_run = view
                .catalog()
                .index(&PermCode::processor(code, ProcAction::Run))
                .is_some();
            // A processor that runs a method: its right to run; a screen without one: to see it.
            let need = if has_run {
                ProcAction::Run
            } else {
                ProcAction::View
            };
            if !can(PermCode::processor(code, need)) {
                return None;
            }
            Some((
                Target::Processor {
                    code: code.clone(),
                    period: None,
                },
                p.label.clone(),
            ))
        }
        ActionObject::Report(code) => {
            let m = app.report_meta(code)?;
            if !can(PermCode::report(code)) {
                return None;
            }
            Some((
                Target::Report {
                    code: code.clone(),
                    params: None,
                    run: false,
                },
                m.label.clone(),
            ))
        }
        ActionObject::Catalog(code) => {
            let m = app.catalog_meta(code)?;
            if !can(PermCode::catalog(code, CatAction::Read)) {
                return None;
            }
            Some((
                Target::Catalog {
                    catalog_type: code.clone(),
                },
                m.label_plural.clone(),
            ))
        }
    }
}

/// The workplace of section `section` (one of the caller's menu sections `menu`, with its items)
/// for profile `profile` and caller `view`. `None` if the section is hidden (the «all» mode) or has
/// nothing for a workplace.
pub(crate) fn workspace_of(
    app: &App,
    profile: Option<&dyn ProfileFacts>,
    view: &AccessView,
    section: &MenuSection,
    summary: &str,
) -> Option<Workspace> {
    if !section.visible {
        return None;
    }
    let shown =
        |v: &Option<Visibility>| profile.is_none_or(|p| v.as_ref().is_none_or(|v| v.holds(p)));
    let mut actions: Vec<WorkspaceAction> = Vec::new();
    if let Some(declared) = app.slot::<Actions>() {
        for a in declared
            .0
            .iter()
            .filter(|a| a.section.code() == section.code)
        {
            if !shown(&a.visible) || !module_applies(app, &a.module, profile) {
                continue;
            }
            let Some((target, label)) = action_of(app, view, a) else {
                continue;
            };
            actions.push(WorkspaceAction {
                code: a.object.code().to_string(),
                label: match &a.label {
                    Some(own) => own.clone(),
                    None => label,
                },
                hint: a.hint.clone(),
                order: a.order,
                target: target.to_json(),
                preset: a.preset.clone(),
            });
        }
    }
    actions.sort_by_key(|a| a.order);
    let signals = crate::platform::review::signals_of(app, profile, view, section);
    if summary.is_empty() && actions.is_empty() && signals.is_empty() {
        return None;
    }
    Some(Workspace {
        summary: summary.to_string(),
        actions,
        signals,
    })
}

/// The document types of the section `section` of a menu the caller reads and the profile shows:
/// the journals of its group «Документи» (the types a signal of the section counts).
pub(crate) fn journal_types(app: &App, section: &MenuSection) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for g in &section.groups {
        for i in &g.items {
            if i.kind == super::sections::MenuItemKind::Document
                && i.visible != Some(false)
                && !out.contains(&i.code)
                && app.document_meta(&i.code).is_some_and(|m| m.postable)
            {
                out.push(i.code.clone());
            }
        }
    }
    out
}
