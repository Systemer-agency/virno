//! `meta.accounts {search?, choice?, choiceAll?, prefixes?, leafOnly?}` — the chart of accounts,
//! filtered by code prefix or name and, for a picker, by the choice parameters of the field
//! (`choice`); with both `prefixes` and `choice`, only the accounts that satisfy both are kept.
//! Every row has `selectable`: parent accounts of a leaf-only field and the ancestors of matching
//! accounts stay in the list with `selectable: false`, so the hierarchy is visible.
//!
//! An artifact of a database (`platform::artifacts`), cached by database, the caller's rights, the
//! mark of its chart and the params. Without a database, it returns the chart of the build
//! (`App::standard_accounts`); a field choice needs a database.

use std::collections::HashSet;

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::choice::{ChoiceRequest, ListConds, list_conds};
use crate::error::{Error, Result};
use crate::platform::artifacts::{Artifact, ChangeClass, OfBase, Src};
use crate::platform::ledger::accounts::{Account, Chart};

crate::input! {
    #[derive(Debug)]
    pub struct MetaAccountsInput {
        search: ["trim", "string", "to_lc", {"max_length": 200}],
        choice: "object",
        choiceAll: "boolean",
        prefixes: {"list_of": ["required", "string"]},
        leafOnly: "boolean",
    }
    objects { choice: crate::meta::choice::ChoiceContext }
}

/// An account of the chart in `meta.accounts`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountRow {
    #[serde(flatten)]
    pub account: Account,
    /// The account has no subaccounts.
    pub is_leaf: bool,
    /// Whether the account may be chosen in the picker's field; `false` for a parent shown only for
    /// the hierarchy or an account outside the choice conditions.
    pub selectable: bool,
}

pub struct MetaAccounts;

impl Artifact for MetaAccounts {
    const NAME: &'static str = "meta.accounts";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "План рахунків";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("choice", "Контекст вибору"),
        ("choiceAll", "Показати всі"),
        ("prefixes", "Рахунки"),
        ("leafOnly", "Лише субрахунки"),
    ];
    const HINTS: &'static [(&'static str, &'static str)] = &[(
        "search",
        "Початок коду або частина назви; регістр і апостроф не важать",
    )];
    const CLASSES: &'static [ChangeClass] = &[ChangeClass::Accounts];
    type Scope = OfBase;
    type Speed = crate::usecase::Fast;
    type Input = MetaAccountsInput;
    type Output = Vec<AccountRow>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn build(&self, input: MetaAccountsInput, src: Src<'_>) -> Result<Vec<AccountRow>> {
        let (chart, conds) = match src.ctx() {
            Some(ctx) => {
                let conds = match &input.choice {
                    Some(choice) => {
                        let req = ChoiceRequest::from_json(&Value::Object(choice.clone()))?;
                        // saturate: an optional parameter: the choice is filtered unless all are
                        // asked for
                        list_conds(ctx, &req, !input.choice_all.unwrap_or(false))?
                    }
                    None => ListConds::default(),
                };
                (ctx.chart()?, conds)
            }
            None if input.choice.is_some() => {
                return Err(Error::field(
                    "choice",
                    "Умови вибору поля читають базу: увійдіть, щоб вибрати рахунок",
                ));
            }
            None => match src.app().standard_accounts() {
                Some(accounts) => (Chart::from_accounts(accounts), ListConds::default()),
                // An application that declares no chart (the core without the accounting layer) has
                // no chart of the build to show.
                None => return Ok(Vec::new()),
            },
        };
        Ok(rows(&chart, conds, &input))
    }
}

/// The rows of the chart `chart` for the conditions of the choice `conds` and the filters of
/// `input`.
fn rows(chart: &Chart, mut conds: ListConds, input: &MetaAccountsInput) -> Vec<AccountRow> {
    {
        // Direct prefixes only narrow the list further and never widen the field's `$account`
        // condition: `catalog:bank_account.account` (311–316) with `prefixes: ["36"]` offers
        // nothing.
        if let Some(p) = input.prefixes.as_ref().filter(|p| !p.is_empty()) {
            conds.restrict_prefixes(p);
        }
        // saturate: an optional parameter: groups and leaves unless only leaves are asked for
        if input.leaf_only.unwrap_or(false) {
            conds.leaf_only = true;
        }
        // Case and the kind of the apostrophe do not matter (`kernel::search`).
        let search = input.search.as_deref().map(kernel::search::fold);
        let found = |a: &Account| {
            search.as_deref().is_none_or(|s| {
                kernel::search::fold(&a.code).starts_with(s)
                    || kernel::search::fold(&a.name).contains(s)
            })
        };
        let selectable = |a: &Account| {
            !conds.nothing
                && conds.account_matches(a)
                && (!conds.leaf_only || chart.is_leaf(&a.code))
        };
        let matching: Vec<&Account> = chart.all().filter(|a| found(a) && selectable(a)).collect();
        // Ancestors keep the hierarchy visible; they cannot be chosen.
        let mut shown: HashSet<String> = HashSet::new();
        for a in &matching {
            let mut cur = Some(a.code.clone());
            while let Some(code) = cur {
                if !shown.insert(code.clone()) {
                    break;
                }
                cur = chart.get(&code).and_then(|x| x.parent_code.clone());
            }
        }
        let filtered = conds.nothing
            || !conds.account_prefixes.is_empty()
            || !conds.account_prefixes_not.is_empty()
            || conds.leaf_only
            || conds.account_quantitative.is_some()
            || conds.account_currency.is_some()
            || conds.account_subconto1.is_some();
        chart
            .all()
            .filter(|a| {
                if filtered {
                    shown.contains(&a.code)
                } else {
                    found(a)
                }
            })
            .map(|a| AccountRow {
                account: a.clone(),
                is_leaf: chart.is_leaf(&a.code),
                selectable: selectable(a),
            })
            .collect()
    }
}
