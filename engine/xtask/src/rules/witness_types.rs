//! `witness-types`: a **value-witness** is a type that only the function owning its rule creates.
//! So a second copy of a calculation (a headcount counted another way, «the rate of the item, else
//! 20 %» again, the VAT of a payment by another formula) has no way into a form: the form takes the
//! witness, not an `Amount`. The compiler keeps the constructor private; this rule keeps the
//! declaration from opening it again and holds a seal of every witness:
//!
//! - no field of the witness is visible (`pub`, `pub(crate)`, `pub(super)` …), and it is not a unit
//!   struct (any code that names `struct X;` can build it);
//! - no public way around the owner: no `derive` and no `impl` of `Default`, `Deserialize`, `From`,
//!   `TryFrom` or `FromStr` for it;
//! - the constructor for tests (`for_test…` / `test…` of its inherent `impl`) is under a `cfg` with
//!   `test` (`#[cfg(test)]`, `#[cfg(any(test, feature = "test-stubs"))]`);
//! - a seal that it cannot be built outside: for a witness of `engine`, the `compile_fail` case
//!   `engine-seal/tests/seal_ui/<name>_forged.rs` (the engine as a module links it); for a witness
//!   of another crate, a `compile_fail` doctest in the documentation of the type.
//!
//! The registry [`WITNESSES`] is the list of the planned witnesses, not a list of violations: a
//! concept that creates «one function» adds its type here with its owner. A planned witness not
//! declared yet is reported at its planned place until its concept adds it (the pending place names
//! the concept); a declared witness is in the gate from that day.

use super::{
    Gate, Pending, Rule, Violation, Z2, Z4, Z6, attrs_before, attrs_mention, before_visibility,
    close_of, ident, is_product, units,
};
use crate::lexer::Token;
use crate::workspace::{Input, Unit};

pub const RULE: Rule = Rule {
    name: "witness-types",
    guarantee: "T-PROV",
    about: "A value-witness of the registry (a type only the owner of its rule creates) with a \
            visible field, a public way around the owner (Default, Deserialize, From, TryFrom, \
            FromStr), a test constructor outside cfg(test), or without its seal (engine — a \
            compile_fail case of engine-seal; another crate — a compile_fail doctest); a \
            witness of the plan not declared yet is reported until its concept adds it.",
    run,
    gate: Gate::AllBut(PENDING),
};

/// A value-witness: the type and the function that owns its rule (its only constructor).
#[derive(Debug, Clone, Copy)]
pub struct Witness {
    pub name: &'static str,
    /// The crate where it is planned: the place of the report while it is not declared.
    pub krate: &'static str,
    pub owner: &'static str,
}

/// The planned witnesses. `NoticeCode` is not here:
/// it is a closed catalogue (`engine::notices!`), not a struct with a constructor.
pub const WITNESSES: &[Witness] = &[
    Witness {
        name: "Remainder",
        krate: "engine",
        owner: "engine::document::fill::Taken::{rest, whole} (the remainder of a base)",
    },
    Witness {
        name: "StoreReceiptDoc",
        krate: "engine",
        owner: "engine::stock::store_receipt_doc",
    },
    Witness {
        name: "Permit",
        krate: "engine",
        owner: "engine::platform::withdraw::{document, card} (the judge of a withdrawal)",
    },
    Witness {
        name: "ItemVatRate",
        krate: "engine",
        owner: "engine::vat::vat_treatment",
    },
    Witness {
        name: "PaidVat",
        krate: "engine",
        owner: "engine::vat::payment::resolve",
    },
    Witness {
        name: "FilingState",
        krate: "regforms",
        owner: "regforms::filing::filing_state(org, form, period) (the journal of submissions is its home)",
    },
    Witness {
        name: "PriorYearFigure",
        krate: "engine",
        owner: "engine::year_frame::prior_year::figure (the port PriorYear)",
    },
    Witness {
        name: "YearCategory",
        krate: "engine",
        owner: "the port CategoryOfYear (engine::year_frame::category::of_year)",
    },
    Witness {
        name: "Headcount",
        krate: "mod-payroll",
        owner: "hr::headcount_days",
    },
    Witness {
        name: "CostObjectKey",
        krate: "engine",
        owner: "engine::ports::cost_object_key, revenue_object_key, counted_object_key",
    },
    Witness {
        name: "InterestPeriods",
        krate: "mod-finance",
        owner: "the function of the interest periods",
    },
    Witness {
        name: "DeclaredAmount",
        krate: "regforms",
        owner: "the amount to pay of the declaration",
    },
    Witness {
        name: "Class8Account",
        krate: "engine",
        owner: "engine::costs::class8_account (T-ACC)",
    },
    Witness {
        name: "StockAccount",
        krate: "engine",
        owner: "engine::stock::{item_accounts, goods_accounts, StockAccounts::of} (T-ACC)",
    },
    Witness {
        name: "IncomeAccount",
        krate: "engine",
        owner: "engine::stock::{item_accounts, goods_accounts} (T-ACC)",
    },
];

const PENDING: &[Pending] = &[
    Pending::planned(
        "engine/crates/engine-seal/tests/seal_ui/item_vat_rate_forged.rs",
        "planned: a forged VAT rate of an item",
    ),
    Pending::zone("modules/payroll/backend/", Z4),
    Pending::zone("modules/finance/backend/", Z6),
    Pending::zone("engine/crates/regforms/", Z2),
];

const SEAL_DIR: &str = "engine/crates/engine-seal/tests/seal_ui/";

/// The traits whose `derive` or `impl` builds the witness without its owner.
const AROUND: &[&str] = &["Default", "Deserialize", "From", "TryFrom", "FromStr"];

/// `StoreReceiptDoc` → `store_receipt_doc`.
pub fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The `compile_fail` case of an engine witness.
pub fn seal_case(name: &str) -> String {
    format!("{}_forged.rs", snake(name))
}

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for w in WITNESSES {
        let found: Vec<(&str, &Unit, usize)> = units(input, is_product)
            .flat_map(|(k, u)| declarations(&u.code, w.name).map(move |i| (k, u, i)))
            .collect();
        if found.is_empty() {
            let place = if w.krate == "engine" {
                format!("{SEAL_DIR}{}", seal_case(w.name))
            } else {
                format!("{}/", crate::workspace::crate_dir(w.krate))
            };
            out.push(Violation::new(
                &place,
                0,
                format!(
                    "planned witness {} (only {}) is not declared yet",
                    w.name, w.owner
                ),
            ));
            continue;
        }
        for &(krate, unit, at) in &found {
            shape(unit, at, w, &mut out);
            let crate_units: Vec<&Unit> = units(input, |k| k == krate).map(|(_, u)| u).collect();
            for u in &crate_units {
                around_impls(u, w.name, &mut out);
                test_constructors(u, w.name, &mut out);
            }
            if krate == "engine" {
                let case = seal_case(w.name);
                // At the declaration, not at the planned place of the case: once the type is
                // declared its planned place is stale and the missing seal fails the gate.
                if !input.seal_cases.contains(&case) {
                    out.push(Violation::new(
                        &unit.path,
                        unit.code[at].line,
                        format!(
                            "witness {} has no compile_fail case of engine-seal ({SEAL_DIR}{case})",
                            w.name
                        ),
                    ));
                }
            } else if !doc_has_compile_fail(&unit.text, unit.code[at].line) {
                out.push(Violation::new(
                    &unit.path,
                    unit.code[at].line,
                    format!("witness {} has no compile_fail doctest", w.name),
                ));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The indices of the `struct` keyword in the declarations of `name` in production code.
fn declarations<'a>(toks: &'a [Token], name: &'a str) -> impl Iterator<Item = usize> + 'a {
    (0..toks.len().saturating_sub(1))
        .filter(move |&i| toks[i].is_ident("struct") && toks[i + 1].is_ident(name))
}

/// The fields and the derives of the declaration at `toks[at]` (`struct`).
fn shape(unit: &Unit, at: usize, w: &Witness, out: &mut Vec<Violation>) {
    let toks = &unit.code;
    let line = toks[at].line;
    // The body: after the generics, `(…)`, `{…}` or `;`.
    let mut j = at + 2;
    if toks.get(j).is_some_and(|t| t.is_punct('<')) {
        j = close_of(toks, j) + 1;
    }
    match toks.get(j) {
        Some(t) if t.is_punct('(') || t.is_punct('{') => {
            let end = close_of(toks, j);
            if toks[j + 1..end].iter().any(|t| t.is_ident("pub")) {
                out.push(Violation::new(
                    &unit.path,
                    line,
                    format!("a field of the witness {} is visible", w.name),
                ));
            }
        }
        _ => out.push(Violation::new(
            &unit.path,
            line,
            format!(
                "the witness {} is a unit struct: any code that names it builds it",
                w.name
            ),
        )),
    }
    let attrs = attrs_before(toks, before_visibility(toks, at));
    for t in AROUND {
        if attrs_mention(toks, &attrs, &["derive", t]) {
            out.push(Violation::new(
                &unit.path,
                line,
                format!(
                    "the witness {} derives {t}: a way around {}",
                    w.name, w.owner
                ),
            ));
        }
    }
}

/// `impl … Trait … for Name` with a trait of [`AROUND`].
fn around_impls(unit: &Unit, name: &str, out: &mut Vec<Violation>) {
    let toks = &unit.code;
    for i in 0..toks.len().saturating_sub(1) {
        if !(toks[i].is_ident("for") && toks[i + 1].is_ident(name)) {
            continue;
        }
        let Some(start) = (0..i).rev().take(40).find(|&k| toks[k].is_ident("impl")) else {
            continue;
        };
        if toks[start..i]
            .iter()
            .any(|t| t.is_punct('{') || t.is_punct(';'))
        {
            continue;
        }
        for t in AROUND {
            if toks[start..i].iter().any(|x| x.is_ident(t)) {
                out.push(Violation::new(
                    &unit.path,
                    toks[i].line,
                    format!("impl {t} for the witness {name}: a way around its owner"),
                ));
            }
        }
    }
}

/// A test constructor of the inherent `impl Name` outside a `cfg` with `test`.
fn test_constructors(unit: &Unit, name: &str, out: &mut Vec<Violation>) {
    let toks = &unit.code;
    let mut i = 0;
    while i + 1 < toks.len() {
        if !toks[i].is_ident("impl") {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        if toks.get(j).is_some_and(|t| t.is_punct('<')) {
            j = close_of(toks, j) + 1;
        }
        if !toks.get(j).is_some_and(|t| t.is_ident(name)) {
            i += 1;
            continue;
        }
        let Some(open) = (j..toks.len()).find(|&k| toks[k].is_punct('{')) else {
            break;
        };
        if toks[j..open].iter().any(|t| t.is_ident("for")) {
            i = open;
            continue;
        }
        let end = close_of(toks, open);
        for k in open..end {
            let f = ident(toks.get(k + 1));
            if toks[k].is_ident("fn") && (f.starts_with("for_test") || f.starts_with("test")) {
                let attrs = attrs_before(toks, before_visibility(toks, k));
                if !attrs_mention(toks, &attrs, &["cfg", "test"]) {
                    out.push(Violation::new(
                        &unit.path,
                        toks[k].line,
                        format!("the test constructor {name}::{f} is outside cfg(test)"),
                    ));
                }
            }
        }
        i = end;
    }
}

/// Whether the documentation right above line `line` (1-based; the comments and the attributes of
/// the item) holds a `compile_fail` doctest.
fn doc_has_compile_fail(text: &str, line: u32) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let mut k = (line as usize).saturating_sub(1);
    while k > 0 {
        k -= 1;
        let l = lines[k].trim_start();
        if l.starts_with("///") {
            if l.contains("compile_fail") {
                return true;
            }
        } else if !(l.starts_with("#[")
            || l.starts_with("#![")
            || l.ends_with(")]")
            || l.ends_with(','))
        {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn input(files: &[(&str, &str, &str)], seal: &[&str]) -> Input {
        let mut sources: BTreeMap<String, Vec<Unit>> = BTreeMap::new();
        for (k, p, t) in files {
            sources
                .entry((*k).into())
                .or_default()
                .push(Unit::new(p, t));
        }
        Input {
            sources,
            seal_cases: seal.iter().map(|s| (*s).to_string()).collect(),
            ..Input::default()
        }
    }

    fn whats(input: &Input) -> Vec<String> {
        run(input)
            .into_iter()
            .filter(|v| !v.what.starts_with("planned witness"))
            .map(|v| format!("{}:{} {}", v.path, v.line, v.what))
            .collect()
    }

    #[test]
    fn a_sealed_witness_of_the_engine_passes() {
        let src = "pub struct StoreReceiptDoc<'a>(&'a Document);\n\
                   impl<'a> StoreReceiptDoc<'a> {\n\
                   pub fn doc(&self) -> &'a Document { self.0 }\n\
                   #[cfg(any(test, feature = \"test-stubs\"))]\n\
                   pub fn for_test(d: &'a Document) -> Self { StoreReceiptDoc(d) }\n}\n";
        let i = input(
            &[("engine", "engine/crates/engine/src/stock.rs", src)],
            &["store_receipt_doc_forged.rs"],
        );
        assert_eq!(whats(&i), Vec::<String>::new());
    }

    #[test]
    fn an_open_witness_is_found_by_every_way_around_its_owner() {
        let src = "#[derive(Debug, Default, serde::Deserialize)]\n\
                   pub struct PaidVat { pub amount: Amount }\n\
                   impl From<Amount> for PaidVat { fn from(a: Amount) -> Self { todo!() } }\n\
                   impl PaidVat { pub fn for_test(a: Amount) -> Self { todo!() } }\n";
        let i = input(&[("engine", "engine/crates/engine/src/vat.rs", src)], &[]);
        let got = whats(&i);
        for want in [
            "engine/crates/engine/src/vat.rs:2 a field of the witness PaidVat is visible",
            "engine/crates/engine/src/vat.rs:2 the witness PaidVat derives Default",
            "engine/crates/engine/src/vat.rs:2 the witness PaidVat derives Deserialize",
            "engine/crates/engine/src/vat.rs:3 impl From for the witness PaidVat",
            "engine/crates/engine/src/vat.rs:4 the test constructor PaidVat::for_test is outside",
            "engine/crates/engine/src/vat.rs:2 witness PaidVat has no compile_fail case",
        ] {
            assert!(got.iter().any(|g| g.starts_with(want)), "{want}\n{got:#?}");
        }
    }

    #[test]
    fn a_witness_of_a_module_is_sealed_by_its_doctest() {
        let sealed = "/// The headcount.\n///\n/// ```compile_fail,E0423\n\
                      /// let _ = mod_payroll::Headcount(1);\n/// ```\n\
                      #[derive(Debug, Clone, Copy)]\npub struct Headcount(i64);\n";
        let i = input(
            &[("mod-payroll", "modules/payroll/backend/src/h.rs", sealed)],
            &[],
        );
        assert_eq!(whats(&i), Vec::<String>::new());
        let open = "/// The headcount.\npub struct Headcount(i64);\n";
        let i = input(
            &[("mod-payroll", "modules/payroll/backend/src/h.rs", open)],
            &[],
        );
        assert_eq!(
            whats(&i),
            ["modules/payroll/backend/src/h.rs:2 witness Headcount has no compile_fail doctest"]
        );
    }

    #[test]
    fn a_witness_not_declared_is_planned_at_the_place_of_its_concept() {
        let planned: Vec<String> = run(&Input::default())
            .into_iter()
            .filter(|v| v.what.starts_with("planned witness"))
            .map(|v| v.path)
            .collect();
        assert_eq!(planned.len(), WITNESSES.len());
        let out = super::super::evaluate(RULE.gate, run(&Input::default()));
        // Permit, PriorYearFigure, YearCategory, StoreReceiptDoc, the typed accounts,
        // CostObjectKey, PaidVat and Remainder are not planned: they are declared with their cases, so with no sources
        // they fail, while the planned ones are reported
        assert_eq!(
            out.failed
                .iter()
                .map(|v| v.path.as_str())
                .collect::<Vec<_>>(),
            [
                "engine/crates/engine-seal/tests/seal_ui/class8_account_forged.rs",
                "engine/crates/engine-seal/tests/seal_ui/cost_object_key_forged.rs",
                "engine/crates/engine-seal/tests/seal_ui/income_account_forged.rs",
                "engine/crates/engine-seal/tests/seal_ui/paid_vat_forged.rs",
                "engine/crates/engine-seal/tests/seal_ui/permit_forged.rs",
                "engine/crates/engine-seal/tests/seal_ui/prior_year_figure_forged.rs",
                "engine/crates/engine-seal/tests/seal_ui/remainder_forged.rs",
                "engine/crates/engine-seal/tests/seal_ui/stock_account_forged.rs",
                "engine/crates/engine-seal/tests/seal_ui/store_receipt_doc_forged.rs",
                "engine/crates/engine-seal/tests/seal_ui/year_category_forged.rs"
            ]
        );
        assert!(out.stale.is_empty());
    }

    /// A witness declared without its seal fails the gate, although its case is still a planned
    /// place: the place goes stale, and the concept that declared the witness adds the case and
    /// removes the place.
    #[test]
    fn a_declared_witness_without_its_seal_is_in_the_gate() {
        let src = "pub struct ItemVatRate(Amount);\n";
        let i = input(&[("engine", "engine/crates/engine/src/vat.rs", src)], &[]);
        let out = super::super::evaluate(RULE.gate, run(&i));
        assert!(
            out.failed
                .iter()
                .any(|v| v.path == "engine/crates/engine/src/vat.rs"
                    && v.what
                        .starts_with("witness ItemVatRate has no compile_fail case")),
            "{:#?}",
            out.failed
        );
        assert!(
            out.stale
                .iter()
                .any(|p| p.place
                    == "engine/crates/engine-seal/tests/seal_ui/item_vat_rate_forged.rs")
        );
    }

    #[test]
    fn names_of_the_cases() {
        assert_eq!(seal_case("StoreReceiptDoc"), "store_receipt_doc_forged.rs");
        assert_eq!(snake("PaidVat"), "paid_vat");
    }
}
