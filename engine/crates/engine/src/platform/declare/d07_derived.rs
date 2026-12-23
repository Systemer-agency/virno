//! D07: the derived fields of the metadata are empty when a type is registered. `build` fills
//! `printable`, `printForms` and `actions` of the types and the processors and the standard
//! requisites of the documents; a module that wrote them itself would win over the core
//! (`standardFields`). This is an error of `build`; once the fields are `pub(crate)` for writing (a
//! guarantee of the compiler), this check only tests the core. A module does not write the
//! placements as a metadata field: the handle of the verb places the object
//! (`m.document(X).place(section, order)`) or `Menu::place` does, so they need no check here.

use super::{Check, Mode, push};
use crate::app::AppBuilder;
use crate::meta::{CatalogTypeMeta, DocumentTypeMeta, ReportMeta};
use crate::platform::meta::sections::ProcessorMeta;

/// A derived field written by a module: an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;

fn derived(b: &mut AppBuilder, kind: &str, key: &str, code: &str, fields: &[(&str, bool)]) {
    for (field, written) in fields {
        if *written {
            push(
                b,
                Check::D07,
                MODE,
                format!("{key}:{code}:{field}"),
                format!("{kind} «{code}»: поле «{field}» заповнює ядро"),
            );
        }
    }
}

pub(crate) fn document(b: &mut AppBuilder, m: &DocumentTypeMeta) {
    derived(
        b,
        "тип документа",
        "document",
        &m.code,
        &[
            ("printable", m.printable),
            ("printForms", !m.print_forms.is_empty()),
            ("actions", !m.actions.is_empty()),
            ("standardFields", !m.standard_fields.is_empty()),
            ("links", !m.links.is_empty()),
        ],
    );
}

pub(crate) fn catalog(b: &mut AppBuilder, m: &CatalogTypeMeta) {
    derived(
        b,
        "довідник",
        "catalog",
        &m.code,
        &[("actions", !m.actions.is_empty())],
    );
}

pub(crate) fn report(b: &mut AppBuilder, m: &ReportMeta) {
    derived(
        b,
        "звіт",
        "report",
        &m.code,
        &[("printForms", !m.print_forms.is_empty())],
    );
}

pub(crate) fn processor(b: &mut AppBuilder, p: &ProcessorMeta) {
    derived(
        b,
        "обробка",
        "processor",
        &p.code,
        &[("actions", !p.actions.is_empty())],
    );
}
