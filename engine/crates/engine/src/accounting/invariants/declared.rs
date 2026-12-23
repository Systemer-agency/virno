//! Checks in `App::build` the names used by rules declared as data: a rule template
//! ([`crate::platform::integrity::templates`], [`crate::closing::StepRecompute`]) stays a constant
//! of its owner, holding the names of accounts, registers, resources, dimensions, parameters,
//! documents and their values as data, and every name it gives
//! ([`crate::platform::integrity::Invariant::declared_names`]) is looked up in the application's
//! metadata. A missing name is a startup error (and an error in every test that builds the
//! application) instead of a rule that silently judges nothing (a template skips an account missing
//! from the chart, reads a missing resource as 0 and a missing parameter as «not defined»).
//!
//! A module's rule is checked against the whole application: it may name the registers and accounts
//! of the core and its own; a name from a module that the application does not have is an error in
//! the same way.

use crate::platform::app::AppBuilder;
use crate::platform::integrity::{DeclaredNames, DocPart};
use crate::platform::ledger::accounts::{Account, ChartPatches};
use crate::platform::meta::RelatedKind;

/// The module code of the accounting core.
const CORE: &str = "engine";

/// The build step (`AppBuilder::build_step`): collects the problems of every declared rule.
pub(crate) fn check(app: &mut AppBuilder, errors: &mut Vec<String>) {
    let chart = chart(app);
    for (rule, module) in &app.invariants {
        let names = rule.declared_names();
        if names.is_empty() {
            continue;
        }
        for problem in problems(app, chart.as_deref(), module, &names) {
            errors.push(format!(
                "invariant `{}` (module `{module}`): {problem}",
                rule.code()
            ));
        }
    }
}

/// The standard chart with the modules' patches (`None` if the application seeds none).
fn chart(app: &AppBuilder) -> Option<Vec<Account>> {
    let f = app.standard_chart?;
    let mut accounts = f();
    if let Some(p) = app
        .extensions
        .get(&std::any::TypeId::of::<ChartPatches>())
        .and_then(|b| b.downcast_ref::<ChartPatches>())
    {
        p.apply(&mut accounts);
    }
    Some(accounts)
}

/// The problems with the names of one rule.
fn problems(
    app: &AppBuilder,
    chart: Option<&[Account]>,
    owner: &str,
    names: &DeclaredNames,
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(chart) = chart {
        for a in &names.accounts {
            if !chart.iter().any(|x| x.code == *a) {
                out.push(format!("account `{a}` is not in the standard chart"));
            }
        }
    }
    for k in &names.subconto {
        if !app.subconto_kinds.contains_key(*k) {
            out.push(format!("subconto kind `{k}` is not registered"));
        }
    }
    for r in &names.registers {
        let Some(def) = app.registers.get(r.register) else {
            out.push(format!("register `{}` is not registered", r.register));
            continue;
        };
        for res in &r.resources {
            if !def.resources.iter().any(|x| x.name == *res) {
                out.push(format!("register `{}` has no resource `{res}`", r.register));
            }
        }
        for dim in &r.dims {
            if !def.dims.iter().any(|x| x.name == *dim) {
                out.push(format!(
                    "register `{}` has no dimension `{dim}`",
                    r.register
                ));
            }
        }
    }
    for p in &names.params {
        let declared = app.hooks.norm_defs.iter().any(|d| d.code == *p)
            || app
                .hooks
                .norm_def_families
                .iter()
                .any(|f| f.describe(p).is_some());
        if !declared {
            out.push(format!("norm of the legislation `{p}` is not declared"));
        }
    }
    for d in &names.documents {
        if !app.documents.contains_key(*d) {
            out.push(format!("document type `{d}` is not registered"));
        }
    }
    for c in &names.catalogs {
        if !app.catalogs.contains_key(*c) {
            out.push(format!("catalog type `{c}` is not registered"));
        }
    }
    for (t, part, name) in &names.type_values {
        let Some(m) = app.documents.get(*t).map(|e| &e.meta) else {
            continue; // reported above: the type is not registered
        };
        let found = match part {
            DocPart::Header => m.header_field(name).is_some(),
            DocPart::Totals => true,
            DocPart::Column(table) => m
                .tables
                .iter()
                .any(|x| x.name == *table && x.fields.iter().any(|f| f.name == *name)),
        };
        if !found {
            let what = match part {
                DocPart::Header => format!("header field `{name}`"),
                DocPart::Totals => format!("total `{name}`"),
                DocPart::Column(table) => format!("column `{table}.{name}`"),
            };
            out.push(format!("{what} is not a value of the document type `{t}`"));
        }
    }
    for s in &names.closing_steps {
        if !app.closing_steps.iter().any(|x| x.code() == *s) {
            out.push(format!("closing step `{s}` is not registered"));
        }
    }
    // A document type computes its totals (`DocumentType::fill`), and total labels
    // (`DocumentTypeMeta::total`) are optional, so a total is not a metadata name to check; header
    // fields and table columns are.
    for v in names
        .document_values
        .iter()
        .filter(|v| v.part != DocPart::Totals)
    {
        // The documents that write the register (if none, the rule has nothing to judge). A core
        // rule names values of module documents, so it is not checked in an application with core
        // documents only, which need not have them; a module's rule is checked against its own
        // documents too.
        let moving: Vec<_> = app
            .documents
            .values()
            .map(|e| &e.meta)
            .filter(|m| {
                v.register.is_none_or(|r| {
                    m.related
                        .iter()
                        .any(|x| x.kind == RelatedKind::Register && x.code.as_deref() == Some(r))
                })
            })
            .collect();
        if moving.iter().all(|m| m.module == CORE && owner == CORE) {
            continue;
        }
        let pool = moving;
        let found = pool.iter().any(|m| match v.part {
            DocPart::Header => m.header_field(v.name).is_some(),
            DocPart::Totals => true,
            DocPart::Column(table) => m
                .tables
                .iter()
                .any(|t| t.name == table && t.fields.iter().any(|f| f.name == v.name)),
        });
        if !found {
            let what = match v.part {
                DocPart::Header => format!("header field `{}`", v.name),
                DocPart::Totals => format!("total `{}`", v.name),
                DocPart::Column(table) => format!("column `{table}.{}`", v.name),
            };
            let of = v
                .register
                .map(|r| format!("of the documents that move `{r}`"))
                .unwrap_or_else(|| "of the documents".to_string());
            out.push(format!("{what} is not a value {of}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::platform::integrity::{
        Aggregate, Allowed, BalanceSign, Bound, Bounded, By, CheckCtx, Factor, Invariant,
        InvariantKind, Relation, RuleMeta, SignBreach, SignMoment, Unkeyed,
    };

    fn moments(
        _: &CheckCtx<'_>,
        _: &kernel::Id,
        _: &crate::platform::integrity::Area,
    ) -> crate::error::Result<Vec<SignMoment>> {
        Ok(Vec::new())
    }

    fn message(_: &SignBreach<'_>) -> String {
        String::new()
    }

    const SIGN: BalanceSign = BalanceSign {
        code: "test.sign",
        label: "Знак",
        norm: "—",
        accounts: &["23", "2399"],
        allowed: Allowed::DebitOrZero,
        by: By::Kinds(&["item", "itemm"]),
        at_most: &[],
        moments,
        message,
        cause: "",
        fix: "",
        link: None,
        meta: |m: RuleMeta| m,
    };

    const BOUND: Bounded = Bounded::state("test.bound", "Межа", "—", moments).bounds(&[Bound {
        name: "a",
        limit_name: "b",
        subject: Aggregate::register("stock", "amountt").by(&["warehouse", "shelf"]),
        limit: Aggregate::debit(&["281"]),
        relation: Relation::AtMost,
        factor: Factor::Norm("no_such_param"),
        unkeyed: Unkeyed::Pool,
        factor_at: None,
    }]);

    /// A rule that names nothing is not checked.
    struct Plain;
    impl Invariant for Plain {
        fn code(&self) -> &str {
            "test.plain"
        }
        fn label(&self) -> &str {
            "Без назв"
        }
        fn norm(&self) -> &str {
            "—"
        }
        fn kind(&self) -> InvariantKind {
            InvariantKind::State
        }
    }

    /// The error from building the core with the rule.
    fn error_of(rule: impl Invariant + 'static) -> String {
        let mut app = crate::platform::app::AppBuilder::new().platform(crate::EngineModule);
        app.core().rule(rule);
        match app.build() {
            Err(e) => e.to_string(),
            Ok(_) => String::new(),
        }
    }

    #[test]
    fn a_name_the_application_has_not_is_an_error_of_the_build() {
        let e = error_of(SIGN);
        assert!(
            e.contains("invariant `test.sign` (module ")
                && e.contains("account `2399` is not in the standard chart")
                && e.contains("subconto kind `itemm` is not registered")
                && !e.contains("account `23` "),
            "{e}"
        );
        let e = error_of(BOUND);
        for problem in [
            "register `stock` has no resource `amountt`",
            "register `stock` has no dimension `shelf`",
            "norm of the legislation `no_such_param` is not declared",
        ] {
            assert!(e.contains(problem), "{problem}: {e}");
        }
        assert!(!e.contains("dimension `warehouse`"), "{e}");
        assert!(!error_of(Plain).contains("invariant `test.plain` ("));
    }
}
