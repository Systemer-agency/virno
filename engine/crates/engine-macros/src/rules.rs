//! The items of `#[field(…)]` that a derive rejects. Every item the macro does not know is a
//! builder of `FieldMeta` called with the same arguments. That is the right default for a hundred
//! builders, but not for the names whose meaning the macro itself gives (the type gives the
//! required flag and the list of values, the variants of an operation give the visibility), nor for
//! the names reserved for the parties of a document: `party(role = …, settles | extra)` is the
//! attribute of the party ([`crate::party`]); the other names of the party (`person`, `subject`,
//! `side`, …) stay reserved, so no code writes them in its own way.

use crate::attr::{Item, err};

/// Where a field is declared.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A field of a structure (a header, a table row, a catalog card, report parameters).
    Struct,
    /// A field of a variant of an operation.
    Variant,
}

/// Names reserved for the parties of a document. The party is `party(…)` ([`crate::party`]), and
/// the engine derives the form layout role (`FieldMeta::role`) from it (`COUNTERPARTY` is the deal
/// party); a module that must set another role writes `meta = |f| f.role(…)`. `hint_when`, an
/// option of a variant (one field, another hint by the operation), is not implemented.
pub const RESERVED: &[&str] = &["person", "subject", "role", "side", "owner", "hint_when"];

/// The options of a variant of an operation: they may differ between the declarations of one field
/// in several variants and are not part of the check «the same options» (for example, the role of a
/// counterparty by operation). The macro keeps them per variant (`op::VariantField::variant_opts`):
/// `party` is the role in that operation (`roleByOperation`, [`crate::party`]); `hint_when` is
/// reserved ([`RESERVED`]).
pub const VARIANT_OPTIONS: &[&str] = &["party", "hint_when"];

/// A derived field (`derived(rule, &[from])`) has no `default_value` (its value is the rule: a
/// constant would make the field «not blank» and hide it from the rule, as with the rate 20 of a
/// row of a tax invoice), is not `read_only` (the accountant may change it by hand) and has no
/// `fill_from` (one mechanism per field). The metadata lint of `App::build` says the same for the
/// fields built by hand.
pub fn check_derived(builders: &[Item]) -> syn::Result<()> {
    if !builders
        .iter()
        .any(|i| i.name() == "derived" || i.name() == "derived_part")
    {
        return Ok(());
    }
    for i in builders {
        let name = i.name().to_string();
        if matches!(name.as_str(), "default_value" | "read_only" | "fill_from") {
            return Err(err(
                i.name().span(),
                format!(
                    "a derived field (`derived(…)`) has no `{name}`: its value is the rule until the accountant changes it by hand"
                ),
            ));
        }
    }
    Ok(())
}

/// Checks an item of `#[field(…)]` that the macro would pass to a builder of `FieldMeta`.
pub fn check_builder(item: &Item, place: Place) -> syn::Result<()> {
    let name = item.name().to_string();
    let span = item.name().span();
    if RESERVED.contains(&name.as_str()) {
        return Err(err(
            span,
            format!(
                "`{name}` is reserved for the parties of a document: the party is `party(role = …, settles | extra)`; for the role of the layout write `meta = |f| f.role(…)`"
            ),
        ));
    }
    match name.as_str() {
        "key" if place == Place::Variant => Err(err(
            span,
            "a key of search is declared on a field of a structure (`#[field(key)]` of the header, the row or the card), not on a field of a variant of an operation",
        )),
        "key" => Err(err(span, "`key` is a flag: `#[field(key)]`")),
        "required" => Err(err(
            span,
            "the type gives the required flag: `T` is required, `Option<T>` is not, `#[field(default)] T` reads a blank one as the default (a field of an operation is required in the variants where it is not an `Option`)",
        )),
        "multiple" => Err(err(
            span,
            "a field of several values is a `Vec<T>`: the type gives `multiple`",
        )),
        "visible_when" | "required_when" if place == Place::Variant => Err(err(
            span,
            format!(
                "the variants of the operation give `{name}` of their fields (the operations whose variant has the field); a condition of another field is `meta = |f| …` or `fieldStates`"
            ),
        )),
        _ => Ok(()),
    }
}
