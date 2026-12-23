//! D03 for the codes of objects: the code of a document type, a catalog, a register, an information
//! register, a report and a print form is in the namespace of the module that registers it, like
//! the tables of its migrations ([`super::d03_tables`]).
//!
//! * **The namespace of a code** is the part before its first dot (`<space>.<name>`): the code of
//!   the module or of one of its areas (`trade.sales_invoice`, `hr.vacation` of `payroll`). So the
//!   module `zz` cannot declare `yy.doc` in the namespace of `yy`, nor `freedoc`, which has none.
//!   There is no list of exceptions.
//! * **The core and the crates of the platform** ([`super::CORE_MODULES`]) have no namespace of
//!   codes: their objects (`counterparty`, `month_closing`) are the core's by definition. A
//!   registration outside a module (the root of the composition) has none either.
//! * **The norms of the legislation** of a module ([`ObjectKind::Norm`]: a code of
//!   `ModuleBuilder::norms`, the prefix of a family of `NormFamilies`) are in the namespace of the
//!   module too, without exceptions (`hr.annual_leave_days`, `vat.reg_max_days`): a code outside it
//!   is an error of `build`, as for a document. The norms of the core (`min_wage`,
//!   `tax_limitation_days`) have no namespace, like every code of the core.
//! * **The settings of the program** of a module ([`ObjectKind::Setting`]) are in the namespace of
//!   the module from the start: the kind has no old codes, so a code outside is an error of
//!   `build`, as for a document.
//! * **The registrations of a test** (the manifest says `Manifest::of_tests`: the module `test` of
//!   `TestAppBuilder::configure`, or a module a test declares for itself) are not checked. A test
//!   type stands in for a type of the core or of a module to exercise the core (`t_pay`,
//!   `cash.bank_payment`) and lives only in a test database, while the namespace guards the codes
//!   of the modules of an application. The same exemption applies to the obligations (D13).

use std::collections::BTreeSet;

use super::spaces::{Spaces, list};
use super::{CORE_MODULES, Check, Finding, Mode, finding};
use crate::app::AppBuilder;
use crate::platform::manifest::ObjectKind;

/// A code outside the namespace of its module is an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// Whether `code` is `<space>.<name>` with a space from `spaces` and a name after the dot.
pub(crate) fn inside(code: &str, spaces: &BTreeSet<String>) -> bool {
    code.split_once('.')
        .is_some_and(|(space, name)| spaces.contains(space) && !name.is_empty())
}

/// The subject of a finding: `document:freedoc`.
fn key(kind: ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Document => "document",
        ObjectKind::Catalog => "catalog",
        ObjectKind::Register => "register",
        ObjectKind::InfoRegister => "info_register",
        ObjectKind::Report => "report",
        ObjectKind::PrintForm => "print_form",
        ObjectKind::Norm => "norm",
        ObjectKind::Setting => "setting",
    }
}

/// `(kind, code, module)` of every object of the build, kind by kind, each in the order of
/// registration.
fn objects(b: &AppBuilder) -> Vec<(ObjectKind, &str, &str)> {
    let mut out: Vec<(ObjectKind, &str, &str)> = Vec::new();
    for e in b.documents.values() {
        out.push((ObjectKind::Document, &e.meta.code, &e.meta.module));
    }
    for e in b.catalogs.values() {
        out.push((ObjectKind::Catalog, &e.meta.code, &e.meta.module));
    }
    // A register without a module is a registration outside a module: no namespace.
    for code in b.registers.keys() {
        if let Some(module) = b.register_modules.get(code) {
            out.push((ObjectKind::Register, code, module));
        }
    }
    for code in b.info_registers.keys() {
        if let Some(module) = b.info_register_modules.get(code) {
            out.push((ObjectKind::InfoRegister, code, module));
        }
    }
    for e in b.reports.values() {
        out.push((ObjectKind::Report, &e.meta.code, &e.meta.module));
    }
    for e in b.print_forms.values() {
        out.push((ObjectKind::PrintForm, &e.meta.code, &e.meta.module));
    }
    for (d, module) in b.hooks.norm_defs.iter().zip(&b.hooks.norm_owners) {
        out.push((ObjectKind::Norm, d.code, module));
    }
    for (f, module) in b
        .hooks
        .norm_def_families
        .iter()
        .zip(&b.hooks.norm_family_owners)
    {
        out.push((ObjectKind::Norm, f.prefix, module));
    }
    for (d, module) in b.hooks.setting_defs.iter().zip(&b.hooks.setting_owners) {
        out.push((ObjectKind::Setting, d.code, module));
    }
    out
}

pub(crate) fn check(b: &AppBuilder, spaces: &Spaces, out: &mut Vec<Finding>) {
    let of_tests = |module: &str| b.manifests.iter().any(|m| m.code == module && m.of_tests);
    // Reference data sets: the code of a core set is `engine.<name>`, that of a module's set is in
    // its namespace.
    for (d, module) in &b.hooks.reference_sets {
        if of_tests(module) {
            continue;
        }
        let ok = if module.is_empty() || CORE_MODULES.contains(&module.as_str()) {
            d.code.starts_with("engine.")
        } else {
            spaces.own_of(module).is_none_or(|own| inside(d.code, own))
        };
        if !ok {
            out.push(finding(
                Check::D03,
                MODE,
                module,
                format!("reference_set:{}", d.code),
                format!(
                    "набір довідкових даних «{}» поза простором модуля: код набору — «<простір>.<назва>»",
                    d.code
                ),
            ));
        }
    }
    for (kind, code, module) in objects(b) {
        if module.is_empty() || CORE_MODULES.contains(&module) || of_tests(module) {
            continue;
        }
        let Some(own) = spaces.own_of(module) else {
            continue;
        };
        if inside(code, own) {
            continue;
        }
        out.push(finding(
            Check::D03,
            MODE,
            module,
            format!("{}:{code}", key(kind)),
            format!(
                "{} «{code}» поза простором модуля ({}): код об'єкта — «<простір>.<назва>», \
                 простір — код модуля чи його області",
                kind.label(),
                list(Some(own))
            ),
        ));
    }
}
