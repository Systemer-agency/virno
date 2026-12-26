//! The port `OpeningContributor` (service `opening`): a tab of «Введення залишків»
//! (`opening_balance`) for a register of a module, without changing the core.
//!
//! A row of the tab is a row of «Залишки по рахунках» in the words of the register: the contributor
//! turns it into the account, its subconto and the balance ([`OpeningContributor::account_row`]),
//! and the document posts and checks it exactly like a row of that table: the entry Дт/Кт the
//! account Кт/Дт 00 and the movement of the register by the mirror of the register
//! (`register_side`, the policy of the mirror for the opening balances, its side rules). So the
//! opening balances entered on the tab, and the migration from BAS that fills it, follow the same
//! rules as an account row.
//!
//! A module registers a contributor with `app.opening_contributor(c)`
//! (`m.contribute::<OpeningContributors>(c)`); `build` adds its table to `opening_balance` after
//! the tables of the core. [`MirrorOpening`] derives the tab of any register with a ledger mirror
//! from the declaration: the accounts of the mirror, the key dimensions of the register as fields
//! (by the subconto kinds of the mirror), the balance by the policy of the mirror for the opening,
//! and the quantity and the currency amount when the mirror compares them.

use std::sync::Arc;

use serde_json::json;

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::fields::{Fields, Row};
use crate::meta::{ChoiceParam, FieldMeta, TableMeta};
use crate::platform::app::{App, AppBuilder, BuildView, Many, Point};
use crate::platform::integrity::mirror::From;
use crate::platform::integrity::{Allow, Measure, Mirror};

/// Code of the document the tabs are added to.
pub const OPENING_BALANCE: &str = "opening_balance";

/// The label of the account column in a table of opening balances.
const ACCOUNT_LABEL: &str = "Рахунок";

/// A «Введення залишків» tab for a register of a module.
#[engine_macros::scoped]
pub trait OpeningContributor: Send + Sync {
    /// The register whose opening balances the tab enters.
    fn register(&self) -> &'static str;

    /// The table of the tab (its name is unique among the tables of `opening_balance`); an error
    /// of `build` when the application cannot give it. It reads the registrations through the
    /// view only.
    fn table(&self, view: &BuildView<'_>) -> std::result::Result<TableMeta, String>;

    /// Turns a row of the tab into a row of «Залишки по рахунках»: `account`, `sub1`..`sub3`, `dr`,
    /// `cr`, and `qty`, `currency`, `curAmount` when given.
    fn account_row(&self, ctx: &ReadCtx<'_>, row: &Row) -> Result<Row>;

    /// The field of the tab that a field of the account row comes from (`sub2` → `counterparty`),
    /// for the error texts.
    fn field_of(&self, ctx: &ReadCtx<'_>, row: &Row, account_field: &str) -> String;
}

/// The extension point of the «Введення залишків» tabs (`Many`): a module contributes the tab of
/// its register; `build` adds the tables in contribution order.
pub struct OpeningContributors;

// surface: the point OpeningContributors: the tabs of «Введення залишків» (`Many`)
impl Point for OpeningContributors {
    type Item = dyn OpeningContributor;
    type Arity = Many;
    const NAME: &'static str = "opening_contributors";

    // The contributor runs on behalf of its own module (the guard of the module tables).
    fn scoped(
        item: std::sync::Arc<dyn OpeningContributor>,
        scope: crate::platform::acting::ModuleScope,
    ) -> std::sync::Arc<dyn OpeningContributor> {
        std::sync::Arc::new(scope.wrap(item))
    }
}

impl<T: OpeningContributor + 'static> crate::platform::app::Accepts<T> for OpeningContributors {
    fn item(value: T) -> std::sync::Arc<dyn OpeningContributor> {
        std::sync::Arc::new(value)
    }
}

/// A registered contributor with the table `build` added.
#[derive(Clone)]
pub struct Contribution {
    pub contributor: Arc<dyn OpeningContributor>,
    /// The name of its table.
    pub table: String,
    /// The label of its table (the name of the tab).
    pub label: String,
}

/// The contributors with their tables, in the order of the contributions (a slot `build` fills).
#[derive(Default)]
struct Contributors(Vec<Contribution>);

/// The contributions of an application, in registration order (with their tables).
pub fn contributions(app: &App) -> &[Contribution] {
    app.slot::<Contributors>()
        .map(|c| c.0.as_slice())
        // saturate: a section without mirrors has none
        .unwrap_or(&[])
}

/// A step of `build` (registered by the core): adds the table of every contributor to
/// `opening_balance` after the tables of the core.
pub(crate) fn add_tabs(app: &mut AppBuilder, errors: &mut Vec<String>) {
    let tables: Vec<(
        Arc<dyn OpeningContributor>,
        std::result::Result<TableMeta, String>,
    )> = {
        let view = BuildView::new(app);
        app.contributed::<OpeningContributors>()
            .iter()
            .map(|c| (Arc::clone(c.item_arc()), c.item().table(&view)))
            .collect()
    };
    let mut kept = Vec::new();
    for (contributor, table) in tables {
        let mut c = Contribution {
            contributor,
            table: String::new(),
            label: String::new(),
        };
        let table = match table {
            Ok(t) => t,
            Err(e) => {
                errors.push(format!(
                    "opening contributor of register `{}`: {e}",
                    c.contributor.register()
                ));
                continue;
            }
        };
        let Some(entry) = app.documents.get_mut(OPENING_BALANCE) else {
            errors.push(format!(
                "opening contributor of register `{}`: the document `{OPENING_BALANCE}` is not registered",
                c.contributor.register()
            ));
            continue;
        };
        if entry.meta.tables.iter().any(|t| t.name == table.name) {
            errors.push(format!(
                "opening contributor of register `{}` adds table `{}` that `{OPENING_BALANCE}` already has",
                c.contributor.register(),
                table.name
            ));
            continue;
        }
        c.table = table.name.clone();
        c.label = table.label.clone();
        entry.meta.tables.push(table);
        kept.push(c);
    }
    app.slot_mut::<Contributors>().0 = kept;
}

/// The tab of a register derived from its ledger mirror (see the module documentation):
/// `app.opening_contributor(MirrorOpening { register, table: "agentStock", label: "…",
/// contract_kinds: &["COMMISSION_AGENT", "PROCESSOR"] })`.
pub struct MirrorOpening {
    pub register: &'static str,
    /// The table name.
    pub table: &'static str,
    /// The label of the tab.
    pub label: &'static str,
    /// The kinds of contracts a row may name (for a key dimension `contract`: the contract of the
    /// row's counterparty, of one of these kinds, ЦКУ ст. 626).
    pub contract_kinds: &'static [&'static str],
}

impl MirrorOpening {
    /// The key dimensions of the mirror (`(dimension, subconto kind)`), in the order of its
    /// groups.
    fn key_dims(mirror: &Mirror) -> Vec<(&'static str, &'static str)> {
        let mut out: Vec<(&'static str, &'static str)> = Vec::new();
        for g in &mirror.groups {
            for (d, from) in &g.dims {
                if let From::Subconto(kind) = from
                    && !out.iter().any(|(x, _)| x == d)
                {
                    out.push((d, kind));
                }
            }
        }
        out
    }

    fn mirror<'a>(&self, mirrors: &'a [Mirror]) -> Option<&'a Mirror> {
        mirrors.iter().find(|m| m.register == self.register)
    }
}

impl OpeningContributor for MirrorOpening {
    fn register(&self) -> &'static str {
        self.register
    }

    fn table(&self, view: &BuildView<'_>) -> std::result::Result<TableMeta, String> {
        let mirror = self
            .mirror(view.mirrors())
            .ok_or("the register has no ledger mirror")?;
        let def = view
            .register_def(self.register)
            .ok_or("the register is not registered")?;
        let (debit, credit) = match mirror.policy.opening {
            Allow::Any => (true, true),
            Allow::DebitOnly => (true, false),
            Allow::CreditOnly => (false, true),
            Allow::None => {
                return Err(
                    "the mirror allows no opening balances (`EntryPolicy::opening`)".into(),
                );
            }
        };
        // The leaf accounts of the groups in the standard chart, with the patches of the modules.
        let mut chart = crate::accounting::chart::chart_291();
        view.patch_chart(&mut chart);
        // These are the patches of the modules registered so far; every module registers before
        // `build`.
        let chart = crate::platform::ledger::accounts::Chart::from_accounts(chart);
        let mut accounts: Vec<(String, String)> = Vec::new();
        for g in &mirror.groups {
            for a in &g.accounts {
                for leaf in chart.leaves(a) {
                    if !accounts.iter().any(|(c, _)| *c == leaf.code) {
                        accounts.push((leaf.code.clone(), format!("{} {}", leaf.code, leaf.name)));
                    }
                }
            }
        }
        if accounts.is_empty() {
            return Err("the accounts of the mirror are not in the standard chart".into());
        }
        let values: Vec<(&str, &str)> = accounts
            .iter()
            .map(|(c, l)| (c.as_str(), l.as_str()))
            .collect();
        let mut fields = vec![FieldMeta::enumeration("account", ACCOUNT_LABEL, &values).required()];
        let dims = Self::key_dims(mirror);
        let quantitative = mirror.resources.iter().any(|r| r.measure == Measure::Qty);
        for (d, _) in &dims {
            let dim = def
                .dims
                .iter()
                .find(|x| x.name == *d)
                .ok_or_else(|| format!("the register has no dimension `{d}`"))?;
            let with_counterparty = dims.iter().any(|(x, _)| *x == "counterparty");
            let f = match dim.ref_type.as_deref() {
                // The contract of the row's counterparty, of the register's kinds (ЦКУ ст. 626).
                Some("contract") if with_counterparty => crate::core_catalogs::contract_ref(
                    d,
                    &dim.label,
                    "counterparty",
                    self.contract_kinds,
                ),
                // An item kept in stock: not a group, not a service (П(С)БО 9).
                Some("item") if quantitative => FieldMeta::reference(d, &dim.label, "item")
                    .choice(
                        ChoiceParam::value("$isGroup", json!(false))
                            .message("«{value}» — група номенклатури, оберіть запас"),
                    )
                    .choice(
                        ChoiceParam::values("kind", crate::core_catalogs::STOCK_ITEM_KINDS)
                            .message("«{value}» — послуга, залишки вводяться лише для запасів"),
                    ),
                // The row's counterparty is the party of its own deal: the role follows from the
                // contract (an agent, a processor), so it is not declared.
                Some(t @ crate::meta::party::COUNTERPARTY_CATALOG) => {
                    FieldMeta::reference(d, &dim.label, t)
                        .party(crate::meta::PartyMeta::default().settles())
                }
                // An employee in the row is the row's person.
                Some(t @ crate::meta::party::EMPLOYEE_CATALOG) => {
                    FieldMeta::reference(d, &dim.label, t).party(crate::meta::PartyMeta::default())
                }
                Some(t) => FieldMeta::reference(d, &dim.label, t),
                None => FieldMeta::string(d, &dim.label),
            }
            .required();
            fields.push(f);
        }
        if mirror.resources.iter().any(|r| r.measure == Measure::Qty) {
            fields.push(FieldMeta::qty("qty", "Кількість").required());
        }
        if debit {
            fields.push(FieldMeta::amount("dr", "Сальдо Дт"));
        }
        if credit {
            fields.push(FieldMeta::amount("cr", "Сальдо Кт"));
        }
        if mirror
            .resources
            .iter()
            .any(|r| r.measure == Measure::Currency)
        {
            fields.push(FieldMeta::reference("currency", "Валюта", "currency"));
            fields.push(FieldMeta::amount("curAmount", "Сума у валюті").currency_of("currency"));
        }
        Ok(TableMeta::new(self.table, self.label, fields))
    }

    fn account_row(&self, ctx: &ReadCtx<'_>, row: &Row) -> Result<Row> {
        let mut out = Row::new();
        let code = row.text_of("account", ACCOUNT_LABEL)?;
        out.put("account", code.as_str());
        let mirror = ctx
            .app()
            .mirrors()
            .iter()
            .find(|m| m.register == self.register)
            .cloned();
        // saturate: a row without a mirror has no key dimensions
        let dims = mirror.as_deref().map(Self::key_dims).unwrap_or_default();
        if let Some(account) = ctx.account(&code)? {
            for (i, kind) in account.subconto.iter().enumerate().take(3) {
                if let Some((d, _)) = dims.iter().find(|(_, k)| *k == kind.as_str()) {
                    let label = ctx
                        .app()
                        .doc_field_label(OPENING_BALANCE, Some(self.table), d);
                    let v = row.text_of(d, &label)?;
                    if !v.is_empty() {
                        out.put(&format!("sub{}", i + 1), v);
                    }
                }
            }
        }
        for key in ["dr", "cr"] {
            // A blank amount stays blank (the document asks for it); a damaged one is an error that
            // names it.
            if !row.is_blank(key) {
                out.put(key, row.get_amount(key)?);
            }
        }
        for key in ["qty", "currency", "curAmount"] {
            if let Some(v) = row.get(key).filter(|v| !v.is_null() && *v != &json!("")) {
                out.insert(key.to_string(), v.clone());
            }
        }
        Ok(out)
    }

    fn field_of(&self, ctx: &ReadCtx<'_>, row: &Row, account_field: &str) -> String {
        let Some(n) = account_field
            .strip_prefix("sub")
            // saturate: a field name without a number is no subconto field
            .and_then(|n| n.parse::<usize>().ok())
        else {
            return account_field.to_string();
        };
        // saturate(input): only for the path of an error: row validation reports a damaged account
        // of the row on its own field
        let Ok(code) = row.text_of("account", ACCOUNT_LABEL) else {
            return account_field.to_string();
        };
        let kind = ctx
            .account(&code)
            // saturate: a field name without a number is no subconto field
            .ok()
            .flatten()
            .and_then(|a| a.subconto.get(n.wrapping_sub(1)).cloned());
        let mirror = ctx
            .app()
            .mirrors()
            .iter()
            .find(|m| m.register == self.register)
            .cloned();
        // saturate: a row without a mirror has no key dimensions
        let dims = mirror.as_deref().map(Self::key_dims).unwrap_or_default();
        kind.and_then(|k| {
            dims.iter()
                .find(|(_, x)| *x == k.as_str())
                .map(|(d, _)| d.to_string())
        })
        .unwrap_or_else(|| "account".to_string())
    }
}

/// A row of «Залишки по рахунках» or of a tab of a contributor, as the document posts and
/// checks it.
pub(super) struct AccountRow {
    /// The table and its label.
    pub table: String,
    pub label: String,
    /// The index of the row in its table.
    pub index: usize,
    /// The row in the fields of «Залишки по рахунках».
    pub row: Row,
    /// The row as entered (a row of a tab) and its contributor.
    source: Option<(Row, Arc<dyn OpeningContributor>)>,
}

impl AccountRow {
    /// The table field behind a field of the account row.
    pub fn field(&self, ctx: &dyn crate::posting::BoundedReads, account_field: &str) -> String {
        match &self.source {
            Some((row, c)) => c.field_of(crate::posting::bounded_read_ctx(ctx), row, account_field),
            None => account_field.to_string(),
        }
    }
}

/// The rows of «Залишки по рахунках», followed by the rows of the contributors' tabs.
pub(super) fn account_rows(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &crate::document::Document,
) -> Result<Vec<AccountRow>> {
    let mut out: Vec<AccountRow> = doc
        .rows("accounts")
        .iter()
        .enumerate()
        .map(|(index, row)| AccountRow {
            table: "accounts".into(),
            label: "Залишки на рахунках".into(),
            index,
            row: row.clone(),
            source: None,
        })
        .collect();
    for c in contributions(ctx.app()) {
        for (index, row) in doc.rows(&c.table).iter().enumerate() {
            out.push(AccountRow {
                table: c.table.clone(),
                label: c.label.clone(),
                index,
                row: c
                    .contributor
                    .account_row(crate::posting::bounded_read_ctx(ctx), row)?,
                source: Some((row.clone(), c.contributor.clone())),
            });
        }
    }
    Ok(out)
}

/// The number of rows of the contributors' tabs.
pub(super) fn contributed_rows(app: &App, doc: &crate::document::Document) -> usize {
    contributions(app)
        .iter()
        .map(|c| doc.rows(&c.table).len())
        .sum()
}
