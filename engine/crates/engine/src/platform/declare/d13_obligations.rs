//! D13: the obligations of a module of the application, as the module guide requires them.
//!
//! * **Its own print form** for every document type of the module (ст. 9 Закону 996-XIV: a primary
//!   document has mandatory details): a default form of the module that targets the type. A type
//!   that does not print yet is a gap in the product: the module names it with the finding that
//!   records it ([`crate::Manifest::unprinted`]). An exception for a type that does print, or that
//!   the module does not register, is an error too: the exception goes away with the gap.
//! * **The marker of the type** (`m.document(X).typed::<K>()`): the body is read by its structure,
//!   and the fields are types, not strings.
//! * **A place in the menu** for every document type and report of the module (the same rule as
//!   `App::unplaced_types`: a system document and a report opened only by a drill-down have none).
//! * **A description for an agent** (an agent discovers the modules of a build and starts working
//!   with them) of a module an agent sees, meaning one with an RPC method, a document type or a
//!   report. It needs one line about itself (`Manifest::summary`, the line of
//!   `api.overview.modules`, instead of one made from its labels), and a recipe of `api.guide`
//!   (`Manifest::guide`) or the exception that says why there is none and where to go instead
//!   (`Manifest::without_guide`). Such an exception for a module that does give a recipe is an
//!   error too.
//!
//! The core and the crates of the platform ([`super::CORE_MODULES`]) are not modules of the
//! application in this sense. Neither are **the registrations of a test**
//! (`TestAppBuilder::configure`, `engine::testing::test_module`: the manifest says
//! `Manifest::of_tests`): a test type stands in for a type of some module to exercise the core, and
//! requiring a print form, a marker and a place for every such type would test nothing.

use super::{CORE_MODULES, Check, Finding, Mode, finding};
use crate::app::AppBuilder;
use crate::platform::print::PrintTarget;

/// A missing obligation is an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// Whether `module` has its own default print form that targets the document `code`.
fn prints(b: &AppBuilder, module: &str, code: &str) -> bool {
    b.print_forms.values().any(|f| {
        f.meta.module == module
            && f.meta.default
            && f.meta
                .targets
                .iter()
                .any(|t| matches!(t, PrintTarget::Document(d) if d == code))
    })
}

pub(crate) fn check(b: &AppBuilder, out: &mut Vec<Finding>) {
    let typed = b.slot_ref::<crate::platform::typed::bodies::TypedBodies>();
    for m in &b.manifests {
        if CORE_MODULES.contains(&m.code) || m.of_tests {
            continue;
        }
        let module = m.code;
        for e in b.documents.values().filter(|e| e.meta.module == module) {
            let code = e.meta.code.as_str();
            let subject = |what: &str| format!("{what}:document:{code}");
            let excepted = m.unprinted.iter().any(|(d, _)| *d == code);
            if !excepted && !e.meta.system && !prints(b, module, code) {
                out.push(finding(
                    Check::D13,
                    MODE,
                    module,
                    subject("print"),
                    format!(
                        "тип документа «{code}»: немає власної типової друкованої форми \
                         (ст. 9 Закону 996-XIV) — оголосіть її \
                         (`m.document(X).print(f)` або `m.print_form(f)`)"
                    ),
                ));
            }
            if typed.is_none_or(|t| !t.types.contains_key(code)) {
                out.push(finding(
                    Check::D13,
                    MODE,
                    module,
                    subject("typed"),
                    format!(
                        "тип документа «{code}»: немає маркера типу — оголосіть \
                         `m.document(X).typed::<K>()` (поля типами)"
                    ),
                ));
            }
            if !e.meta.system && e.meta.placements.is_empty() {
                out.push(finding(
                    Check::D13,
                    MODE,
                    module,
                    subject("place"),
                    format!(
                        "тип документа «{code}»: немає місця в меню — \
                         `m.menu(Menu::place(ItemRef::of::<K>(), …))`"
                    ),
                ));
            }
        }
        for e in b.reports.values().filter(|e| e.meta.module == module) {
            if e.meta.placements.is_empty() && !e.meta.drill_only {
                let code = &e.meta.code;
                out.push(finding(
                    Check::D13,
                    MODE,
                    module,
                    format!("place:report:{code}"),
                    format!(
                        "звіт «{code}»: немає місця в меню — `m.menu(Menu::place(ItemRef::report(..), \
                         …))` або `drill_only`, якщо його відкривають лише розшифровкою"
                    ),
                ));
            }
        }
        describes_itself(b, m, out);
        // The exceptions of the print are exact: each is a type of the module that does not print.
        for (code, _) in &m.unprinted {
            let problem = match b.documents.get(*code) {
                Some(e) if e.meta.module == module => {
                    if prints(b, module, code) {
                        "тип уже має власну типову друковану форму"
                    } else {
                        continue;
                    }
                }
                Some(_) | None => "модуль не оголошує такого типу документа",
            };
            out.push(finding(
                Check::D13,
                MODE,
                module,
                format!("unprinted:document:{code}"),
                format!(
                    "тип документа «{code}» у переліку документів без друкованої форми \
                     (`Manifest::unprinted`), але {problem}: приберіть виняток"
                ),
            ));
        }
    }
}

/// Whether an agent sees the module in the discovery of the API: it has an RPC method, a
/// document type or a report (`api.overview.modules` lists such a module).
fn seen_by_an_agent(b: &AppBuilder, module: &str) -> bool {
    b.rpc.iter().any(|r| r.ext().module == module)
        || b.documents.values().any(|e| e.meta.module == module)
        || b.reports.values().any(|e| e.meta.module == module)
}

/// The description of a module for an agent: its line and its recipes or their exception.
fn describes_itself(b: &AppBuilder, m: &crate::Manifest, out: &mut Vec<Finding>) {
    let module = m.code;
    let has_guides = !m.guides.is_empty();
    if has_guides && m.without_guide.is_some() {
        out.push(finding(
            Check::D13,
            MODE,
            module,
            "guide:module".to_string(),
            "модуль дає рецепти api.guide, але оголошує, що їх немає \
             (`Manifest::without_guide`): приберіть виняток"
                .to_string(),
        ));
    }
    if !seen_by_an_agent(b, module) {
        return;
    }
    // The line says what the module does, not its name: the label stands next to it in
    // `api.overview` and in the contents of the client (the same rule as in the server's test over
    // the core, `module_line_problem`); the label is a short name, not «<Ділянка>: …»
    let problems = [
        crate::platform::manifest::module_line_problem(m.label, m.summary.as_deref()),
        crate::platform::manifest::module_label_problem(m.label),
    ];
    for problem in problems.into_iter().flatten() {
        out.push(finding(
            Check::D13,
            MODE,
            module,
            "summary:module".to_string(),
            format!(
                "{problem}. Назва стоїть поруч (api.overview.modules[].label, зміст «Опису API»), \
                 рядок каже лише, що модуль уміє: `Manifest::summary(\"<що модуль уміє>\")` — \
                 рядок api.overview.modules"
            ),
        ));
    }
    if !has_guides && m.without_guide.is_none() {
        out.push(finding(
            Check::D13,
            MODE,
            module,
            "guide:module".to_string(),
            "немає рецепта api.guide: `Manifest::guide(include_str!(\"../guides/<тема>.yaml\"))` \
             або `Manifest::without_guide(\"чому; шлях — api.module …\")`"
                .to_string(),
        ));
    }
}
