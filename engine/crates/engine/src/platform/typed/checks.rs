//! The checks `App::build` runs on the metadata generated from the structures:
//!
//! * **module boundaries**: every marker a field refers to (`Ref<T>`, `Code<T>`) names a registered
//!   type and is declared in the crate of the module that registers the type (or of the core), and
//!   each code has one marker;
//! * **declaration problems** found by the generated code ([`super::TypedOrigin`]): a `ctor` of a
//!   different kind than the type, two operations with one code;
//! * **a key declared twice** in a header, a table row or a catalog card, however the metadata was
//!   written (a `flatten` block, an operation, an extension);
//! * **the currency of an amount in a currency** (`#[field(currency_of = …)]`): the field it names
//!   is in the same row or in the header (not both), and it is what the identifier declares: a
//!   reference to the catalog `currency`, a reference to a catalog whose card has a currency
//!   (`currency`), or a code.

use std::collections::{HashMap, HashSet};

use crate::app::AppBuilder;
use crate::meta::{FieldKind, FieldMeta};

use super::currency::CurrencyField;
use super::origin::{MarkerInfo, crate_of};

/// The owner of a registered type: its module's code and crate (`None` if a test or the platform
/// registered the type outside a module).
struct TypeOwner<'a> {
    module: &'a str,
    krate: Option<&'a str>,
}

/// A place that holds fields: its name, its fields and, for a row, the header's fields (`None` for
/// a header or a card).
type Place<'a> = (String, &'a [FieldMeta], Option<&'a [FieldMeta]>);

pub(crate) fn check(app: &AppBuilder, errors: &mut Vec<String>) {
    let owner_of = |code: &str| -> Option<TypeOwner<'_>> {
        let module = match (app.documents.get(code), app.catalogs.get(code)) {
            (Some(d), _) => d.meta.module.as_str(),
            (None, Some(c)) => c.meta.module.as_str(),
            (None, None) => return None,
        };
        Some(TypeOwner {
            module,
            krate: app.module_crates.get(module).copied(),
        })
    };
    let mut markers: HashMap<&'static str, &'static str> = HashMap::new();
    let mut reported: HashSet<String> = HashSet::new();
    let mut report = |text: String, errors: &mut Vec<String>| {
        if reported.insert(text.clone()) {
            errors.push(text);
        }
    };

    // Each place's fields and, for a row, its header (`None` for a header or a card).
    let mut fields_of: Vec<Place<'_>> = Vec::new();
    for (code, e) in &app.documents {
        fields_of.push((format!("document `{code}`"), &e.meta.fields, None));
        for t in &e.meta.tables {
            fields_of.push((
                format!("document `{code}`, table `{}`", t.name),
                &t.fields,
                Some(&e.meta.fields),
            ));
        }
    }
    for (code, e) in &app.catalogs {
        fields_of.push((format!("catalog `{code}`"), &e.meta.fields, None));
        for t in &e.meta.tables {
            fields_of.push((
                format!("catalog `{code}`, table `{}`", t.name),
                &t.fields,
                Some(&e.meta.fields),
            ));
        }
    }
    let typed_totals: Vec<(String, Vec<FieldMeta>, Vec<FieldMeta>)> = app
        .slot_ref::<super::bodies::TypedBodies>()
        .map(|b| b.totals.clone())
        // saturate: a document without a body has no totals
        .unwrap_or_default();
    for (code, totals, header) in &typed_totals {
        for p in currency_problems(
            app,
            &format!("document `{code}`, totals"),
            totals,
            Some(header),
        ) {
            report(p, errors);
        }
    }

    if let Some(bodies) = app.slot_ref::<super::bodies::TypedBodies>() {
        for (code, e) in &app.documents {
            if let Some(keys) = bodies.keys.get(code) {
                for p in total_label_problems(code, &keys.totals, &e.meta.total_labels) {
                    report(p, errors);
                }
            }
        }
    }

    for (place, fields, header) in &fields_of {
        for p in currency_problems(app, place, fields, *header) {
            report(p, errors);
        }
    }

    for p in register_currency_problems(app) {
        report(p, errors);
    }

    for (place, fields, _) in &fields_of {
        let mut seen: HashSet<&str> = HashSet::new();
        for f in fields.iter() {
            if !seen.insert(f.name.as_str()) {
                report(
                    format!("{place}: the field `{}` is declared twice", f.name),
                    errors,
                );
            }
            for p in f.typed.problems() {
                report(format!("{place}: {p}"), errors);
            }
            for m in f.typed.markers() {
                check_marker(
                    m,
                    place,
                    &f.name,
                    &owner_of,
                    &mut markers,
                    errors,
                    &mut report,
                );
            }
        }
    }
}

fn check_marker<'a>(
    m: &MarkerInfo,
    place: &str,
    field: &str,
    owner_of: &impl Fn(&str) -> Option<TypeOwner<'a>>,
    markers: &mut HashMap<&'static str, &'static str>,
    errors: &mut Vec<String>,
    report: &mut impl FnMut(String, &mut Vec<String>),
) {
    match markers.get(m.code) {
        Some(other) if *other != m.marker => report(
            format!(
                "the type `{}` has two markers: `{other}` and `{}` (one type — one marker, declared next to the type)",
                m.code, m.marker
            ),
            errors,
        ),
        Some(_) => {}
        None => {
            markers.insert(m.code, m.marker);
        }
    }
    let Some(owner) = owner_of(m.code) else {
        report(
            format!(
                "{place}, field `{field}`: the marker `{}` names the type `{}` that no module registers",
                m.marker, m.code
            ),
            errors,
        );
        return;
    };
    let Some(krate) = owner.krate else {
        // Registered outside a module (a test, the platform): the owner is not known.
        return;
    };
    if crate_of(m.declared_in) != krate {
        report(
            format!(
                "{place}, field `{field}`: the marker of the type `{}` is declared in the crate `{}` (`{}`), but the type is registered by the module `{}` of the crate `{krate}` — a module refers to a type of another module by its capability (`CapRef`), not by a marker of its own",
                m.code,
                m.crate_name(),
                m.marker,
                owner.module
            ),
            errors,
        );
    }
}

/// Problems with the total labels of the typed document `code` (`keys` are the keys of its totals
/// structure). The line under the form takes the name of every amount from the metadata
/// ([`crate::meta::DocumentTypeMeta::total_labels`], `meta.documentTypes[].totalLabels`), so every
/// key needs a label. A label must name a key of the structure (a type without a totals structure
/// writes its totals manually, so its labels are not checked against one), and an amount that a
/// total repeats ([`crate::meta::TotalLabel::duplicates`]) must also be a labelled total of the
/// type.
fn total_label_problems(
    code: &str,
    keys: &[&str],
    labels: &[crate::meta::TotalLabel],
) -> Vec<String> {
    let mut out = Vec::new();
    for key in keys {
        if !labels.iter().any(|t| t.key == *key && !t.label.is_empty()) {
            out.push(format!(
                "document `{code}`: the total `{key}` has no label: name it in the metadata of \
                 the type (`DocumentTypeMeta::total_label`)"
            ));
        }
    }
    for t in labels {
        if !keys.is_empty() && !keys.contains(&t.key.as_str()) {
            out.push(format!(
                "document `{code}`: the label of the total `{}` names no key of its totals",
                t.key
            ));
        }
        if let Some(of) = &t.duplicates
            && !labels.iter().any(|o| &o.key == of)
        {
            out.push(format!(
                "document `{code}`: the total `{}` repeats `{of}`, which is no labelled total",
                t.key
            ));
        }
    }
    out
}

/// Problems with the currency of register resources that are in a currency
/// (`ResourceDef::currency_of`, `#[resource(currency_of = Self::F.<dim>)]`). The dimension they
/// name must hold a currency: a currency code (`DimFormat::Currency`), a reference to the catalog
/// `currency`, or to a catalog whose card has a currency (a contract, a bank account, a cash desk).
/// If the dimension held anything else, every amount of the resource would be read as hryvnias.
fn register_currency_problems(app: &AppBuilder) -> Vec<String> {
    let mut out = Vec::new();
    for (code, def) in &app.registers {
        for r in &def.resources {
            let Some(dim) = r.currency_of.as_deref() else {
                continue;
            };
            // An unknown dimension is the error of `register_register`.
            let Some(d) = def.dims.iter().find(|d| d.name == dim) else {
                continue;
            };
            let holds_currency = match d.ref_type.as_deref() {
                Some("currency") => true,
                Some(t) => app.catalogs.get(t).is_some_and(|c| {
                    c.meta.fields.iter().any(|g| {
                        g.name == "currency"
                            && g.kind == FieldKind::Ref
                            && g.ref_type.as_deref() == Some("currency")
                    })
                }),
                None => d.format == Some(crate::platform::ledger::registers::DimFormat::Currency),
            };
            if !holds_currency {
                out.push(format!(
                    "register `{code}`: the resource `{}` is in the currency of the dimension `{dim}`, which holds no currency (a code of a currency `DimFormat::Currency`, a reference to `currency` or to a card with a currency)",
                    r.name
                ));
            }
        }
    }
    out
}

/// Problems with the currency fields of the amounts in a currency among `fields` (for a row,
/// `header` is the document header).
fn currency_problems(
    app: &AppBuilder,
    place: &str,
    fields: &[FieldMeta],
    header: Option<&[FieldMeta]>,
) -> Vec<String> {
    let mut out = Vec::new();
    for f in fields {
        let Some(src) = f.typed.currency_source() else {
            continue;
        };
        // A currency fixed by the declaration (`currency_of = Currency::EUR`) has no field.
        if let CurrencyField::Fixed(_) = src.field {
            continue;
        }
        let own = fields.iter().find(|o| o.name == src.key);
        let outer = header.and_then(|h| h.iter().find(|o| o.name == src.key));
        let target = match (own, outer) {
            (Some(_), Some(_)) => {
                out.push(format!(
                    "{place}: the amount `{}` is in the currency of `{}`, a field of both the row and the header: the currency of the row is read, rename one of them",
                    f.name, src.key
                ));
                continue;
            }
            (Some(t), None) | (None, Some(t)) => t,
            (None, None) => {
                out.push(format!(
                    "{place}: the amount `{}` is in the currency of the unknown field `{}` (`currency_of`: a field of the row or of the header)",
                    f.name, src.key
                ));
                continue;
            }
        };
        let ref_type = target.ref_type.as_deref();
        match src.field {
            CurrencyField::Currency => {
                if target.kind != FieldKind::Ref || ref_type != Some("currency") {
                    out.push(format!(
                        "{place}: the amount `{}` is in the currency of `{}`, which is not a reference to the catalog `currency`",
                        f.name, src.key
                    ));
                }
            }
            CurrencyField::Object(code) => {
                if target.kind != FieldKind::Ref || ref_type != Some(code) {
                    out.push(format!(
                        "{place}: the amount `{}` is in the currency of `{}`, which is not a reference to `{code}`",
                        f.name, src.key
                    ));
                    continue;
                }
                let card_has_currency = app.catalogs.get(code).is_some_and(|c| {
                    c.meta.fields.iter().any(|g| {
                        g.name == "currency"
                            && g.kind == FieldKind::Ref
                            && g.ref_type.as_deref() == Some("currency")
                    })
                });
                if !card_has_currency {
                    out.push(format!(
                        "{place}: the amount `{}` is in the currency of `{}` (`{code}`), but the card of `{code}` has no field `currency` (a reference to the catalog `currency`)",
                        f.name, src.key
                    ));
                }
            }
            CurrencyField::Fixed(_) => {}
            CurrencyField::Code | CurrencyField::CodeOrCurrency => {
                if target.kind != FieldKind::String {
                    out.push(format!(
                        "{place}: the amount `{}` is in the currency of `{}`, which is not a code of a currency",
                        f.name, src.key
                    ));
                }
            }
        }
    }
    out
}
