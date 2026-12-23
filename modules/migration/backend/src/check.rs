//! Checks the dictionaries against the code and the metadata when the application is built (a
//! contribution to the extension point `engine::app::BuildChecks`). The tables that map BAS to our
//! fields are data (`dict/*.yaml`), but every name in them that is a name of the program must
//! exist: a field of a table the code reads, a code of a card enumeration, a kind of subconto, an
//! account, a tax. A name that does not exist is a startup error (and an error of every test that
//! builds the application), rather than a column, a value or a balance that the migration silently
//! drops.

use std::collections::BTreeSet;

use engine::app::BuildView;
use engine::core_catalogs::{PURCHASE_CONTRACTS, SALE_CONTRACTS};
use engine::kinds::Tax;
use engine::typed::Kind;
use indexmap::IndexMap;

use crate::dict::{KindDef, VALUE_DICTIONARIES, dict};
use crate::model::{ContractKindValue, SubcontoKind};
use crate::sheet::fields::SheetKind;

/// The check of `build`: the problems of the dictionaries and of the fields other modules add
/// to the cards of the core that the migration writes ([`extension_problems`]).
pub(crate) fn build_check(view: &BuildView<'_>, errors: &mut Vec<String>) {
    for p in problems().into_iter().chain(extension_problems(view)) {
        errors.push(format!("module `migration`: {p}"));
    }
}

/// Checks the fields of the core's cards that the migration writes by name for another module
/// ([`crate::run::ext`]: an employee's payroll fields, the depreciation of a fixed asset) against
/// the card as the application builds it (its catalog extensions merged). A module that is not
/// installed adds none of its fields, so there is nothing to check; one that adds only some of them
/// has renamed or dropped the rest, and the migration would write a key the card refuses.
fn extension_problems(view: &BuildView<'_>) -> Vec<String> {
    use crate::run::ext;
    let groups: [(&str, &str, &[&str]); 2] = [
        (
            engine::kinds::Employee::CODE,
            "the payroll module",
            &[
                ext::EMPLOYMENT_TYPE,
                ext::SALARY,
                ext::WORK_RATE,
                ext::EXPENSE,
            ],
        ),
        (
            engine::accounting::assets::FixedAsset::CODE,
            "the assets module",
            &[
                ext::METHOD,
                ext::USEFUL_LIFE,
                ext::RESIDUAL_VALUE,
                ext::TAX_USEFUL_LIFE,
                ext::TAX_GROUP,
            ],
        ),
    ];
    let mut out = Vec::new();
    for (catalog, module, names) in groups {
        let Some(meta) = view.catalog_meta(catalog) else {
            continue;
        };
        let has = |n: &str| meta.fields.iter().any(|f| f.name == n);
        if !names.iter().any(|n| has(n)) {
            continue;
        }
        for n in names.iter().filter(|n| !has(n)) {
            out.push(format!(
                "the field `{n}` of the card `{catalog}` ({module}) the migration writes is not a field of the card"
            ));
        }
    }
    out
}

/// Every problem of the dictionaries (empty — they agree with the code and the metadata).
pub fn problems() -> Vec<String> {
    let d = dict();
    let mut out = d.problems.clone();
    let chart = engine::accounts::chart_291();
    let accounts: BTreeSet<&str> = chart.iter().map(|a| a.code.as_str()).collect();
    let mut account = |what: &str, code: &str| {
        if !accounts.contains(code) {
            out.push(format!(
                "dict/values.yaml: `{what}` names the account {code} that is not in the chart"
            ));
        }
    };
    for a in &d.foreign_currency_accounts {
        account("foreign_currency_accounts", a);
    }
    for a in &d.nonresident_accounts {
        account("nonresident_accounts", a);
    }
    for a in d.tax_groups_by_account.keys() {
        account("tax_groups_by_account", a);
    }
    // The subconto kinds that the migration resolves are kinds on the accounts of the chart.
    let kinds: BTreeSet<&str> = chart
        .iter()
        .flat_map(|a| a.subconto.iter().map(String::as_str))
        .collect();
    for k in SubcontoKind::ALL {
        if !kinds.contains(k.code()) {
            out.push(format!(
                "the kind of subconto `{}` is not a kind of any account of the chart",
                k.code()
            ));
        }
    }
    // Our contract kinds are the built-in kinds of the core.
    for k in ContractKindValue::KINDS {
        let code = k.contract_kind();
        if !SALE_CONTRACTS.contains(&code) && !PURCHASE_CONTRACTS.contains(&code) {
            out.push(format!(
                "dict/values.yaml: `contract_kinds` gives the kind `{code}` that is not a kind of the contracts of the core"
            ));
        }
    }
    // A legal entity's taxes are the ones the core seeds. The own taxes of a ФОП (`fop`, and
    // `single_tax_legal`) are seeded by the ФОП module and found by code at run time (`tax_unknown`
    // if the module is absent).
    let core = [
        Tax::PDFO,
        Tax::MILITARY_LEVY,
        Tax::ESV,
        Tax::VAT,
        Tax::PROFIT_TAX,
    ]
    .map(|t| t.code());
    for t in &d.taxes {
        if t.fop.is_none() && t.fop_default != crate::dict::FopDefault::Own {
            out.push(format!(
                "dict/taxes.yaml: the tax `{}` has `fop_default` without `fop`",
                t.tax
            ));
        }
        if t.fop_default != crate::dict::FopDefault::Only && !core.contains(&t.tax.as_str()) {
            out.push(format!(
                "dict/taxes.yaml: the tax `{}` is not a tax the core seeds",
                t.tax
            ));
        }
    }
    out
}

/// The kinds and the fields of `columns.yaml` against the code ([`SheetKind`], `sheet::fields`).
pub(crate) fn columns(kinds: &IndexMap<String, KindDef>) -> Vec<String> {
    let mut out = Vec::new();
    for code in kinds.keys() {
        let Some(kind) = SheetKind::parse(code) else {
            out.push(format!(
                "dict/columns.yaml: the kind `{code}` is not a kind of table of the code"
            ));
            continue;
        };
        if kind.fields().is_none() {
            out.push(format!(
                "dict/columns.yaml: the kind `{code}` has no columns of its own"
            ));
        }
    }
    for kind in SheetKind::ALL {
        let Some(fields) = kind.fields() else {
            continue;
        };
        let Some(def) = kinds.get(kind.code()) else {
            out.push(format!(
                "dict/columns.yaml: no kind `{}` the code reads",
                kind.code()
            ));
            continue;
        };
        let names: Vec<&str> = fields.iter().map(|f| f.name()).collect();
        for f in &names {
            if !def.fields.contains_key(*f) {
                out.push(format!(
                    "dict/columns.yaml: `{}` has no field `{f}` the code reads",
                    kind.code()
                ));
            }
        }
        for f in def.fields.keys() {
            if !names.contains(&f.as_str()) {
                out.push(format!(
                    "dict/columns.yaml: the field `{}.{f}` is not read by the code",
                    kind.code()
                ));
            }
        }
        for r in &def.required {
            for alt in r.split('|') {
                if !def.fields.contains_key(alt) {
                    out.push(format!(
                        "dict/columns.yaml: `{}` requires the unknown field `{alt}`",
                        kind.code()
                    ));
                }
            }
        }
        for f in def.example.keys() {
            if !def.fields.contains_key(f) {
                out.push(format!(
                    "dict/columns.yaml: the example of `{}` has the unknown field `{f}`",
                    kind.code()
                ));
            }
        }
        for (f, field) in &def.fields {
            if let Some(format) = &field.format
                && let Some(name) = format.strip_prefix("values:")
                && !VALUE_DICTIONARIES.contains(&name)
            {
                out.push(format!(
                    "dict/columns.yaml: `{}.{f}` names the dictionary `{name}` that values.yaml has not",
                    kind.code()
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dictionaries_agree_with_the_code_and_the_metadata() {
        assert_eq!(problems(), Vec::<String>::new());
    }

    #[test]
    fn a_name_the_code_has_not_is_an_error_of_the_start() {
        let mut kinds: IndexMap<String, KindDef> = dict().kinds.clone();
        let def = kinds.get_mut("counterparties").expect("counterparties");
        let mut f = def.fields["code"].clone();
        f.headers = vec!["ЄДРПОУ".into()];
        def.fields.insert("edrpouu".into(), f);
        def.required.push("nam".into());
        let cars = def.clone();
        kinds.insert("cars".into(), cars);
        let found = columns(&kinds);
        for expected in [
            "dict/columns.yaml: the kind `cars` is not a kind of table of the code",
            "dict/columns.yaml: the field `counterparties.edrpouu` is not read by the code",
            "dict/columns.yaml: `counterparties` requires the unknown field `nam`",
        ] {
            assert!(
                found.iter().any(|p| p == expected),
                "{expected}: {found:#?}"
            );
        }
    }
}
