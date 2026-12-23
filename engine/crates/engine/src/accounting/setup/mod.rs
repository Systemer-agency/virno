//! `org.create`: the backend of the «Нове підприємство» wizard.
//!
//! One atomic call creates everything the wizard collected: the organization with its profile, the
//! accounting policy from the start date, bank accounts and the main cash desk, the main warehouse,
//! sub-accounts, the counterparties, contracts and items named in the balances, the **posted**
//! «Введення залишків» document dated the day before the start of accounting, the period lock and
//! the user preferences. The dispatcher runs the call in one transaction, so either everything is
//! created or nothing.
//!
//! The work is split into [`SetupStep`]s sorted by `order`. The engine registers the core steps
//! ([`register_core_steps`]); modules add theirs with `AppBuilder::setup_step` and read their part
//! of the draft from `draft.modules.<module code>` ([`SetupDraft::module`]). A module step with
//! `order < 70` can add rows to the opening document ([`SetupState::opening`]); a later step
//! creates its own documents (e.g. `assets.opening`).
//!
//! # Draft (`{draft}`, camelCase JSON)
//!
//! ```jsonc
//! {
//!   "kind": "LEGAL",                         // or "FOP" (organization.kind)
//!   "organization": {"name": "ТОВ «Тест»", "edrpou": "…", "vatPayer": true,
//!                    "ipn": "…", "taxSystem": "GENERAL", "address": "…", …,
//!                    // kinds of activity: classes of `kved` by id or code, one main
//!                    "activities": [{"kved": "62.01", "main": true}, {"kved": "<id>"}]},
//!   // vatPayer of the single tax is derived: 1st–2nd group — no, 3rd — by the rate in the
//!   // part of the module of the single tax (`SetupStep::vat_payer`: 3 % — yes, 5 % — no; a
//!   // contradiction is an error)
//!   "profile": {"hasInventory": true, "hasEmployees": true, …},
//!   "policy": {"inventoryMethod": "FIFO", …},   // legal entities only (ФОП: ignored)
//!   "accountingStartDate": "2026-01-01",        // the 1st day of a month
//!   // the one IBAN policy (kernel::requisites::check_iban); an account is (IBAN, currency)
//!   "bankAccounts": [{"iban": "UA…", "kind": "CURRENT", "name": "…", "currency": "USD"}],
//!   "cashDesk": {"name": "Основна каса"},       // default name; created when cash is used
//!   "warehouse": {"name": "Основний склад"},    // when hasInventory or stock balances
//!   "subaccounts": [{"code": "3771", "parent": "377", …}],
//!   "balances": {
//!     // bankAccount: the row number in bankAccounts (the wizard), an id or an IBAN
//!     "cash": [{"kind": "CASH", "amount": "5000"}, {"kind": "BANK", "bankAccount": 0, "amount": "120000"}],
//!     // debtVat: VAT inside the debt (default for a VAT payer: debt × 20/120; 0 for a foreign
//!     // currency, a nonresident or a supplier that is not a VAT payer); advanceVat: VAT of the
//!     // advance (customer: default advance × 20/120 → Дт 643; supplier: with vatRegistered —
//!     // default advance × 20/120 → Кт 644, without the mark — only as entered)
//!     "customers": [{"counterparty": {"name": "ТОВ «Альфа»", "edrpou": "…"}, "debt": "30000", "debtVat": "5000"},
//!                   {"counterparty": "<id>", "advance": "12000", "advanceVat": "2000"}],
//!     "suppliers": [{"counterparty": {"name": "ТОВ «Бета»"}, "debt": "25000"},
//!                   {"counterparty": "<id>", "advance": "6000", "vatRegistered": true}],
//!     "stock": [{"item": {"name": "Цукор білий", "unit": "kg"}, "qty": "1000", "amount": "50000"}],
//!     "accounts": [{"account": "401", "cr": "100000"}, {"account": "441", "cr": "70000"}],
//!     // the start is not 1 January: the turnovers of classes 7–9 from 1 January to the day
//!     // before the start → «Обороти до початку обліку»; none — a warning
//!     "preStart": [{"account": "702", "cr": "1200000"}, {"account": "901", "dr": "900000"}]
//!   },
//!   "lockOpening": true,                        // lock the period up to the opening date
//!   // a Дія Сіті resident (legal entities only): the status record from `statusDate`
//!   "diiaCity": {"resident": true, "statusDate": "2025-03-14", "profitRegime": "SPECIAL",
//!                "specialFrom": "2025-04-01"},  // optional: the day of the passage
//!   "modules": {"<module code>": {…}}
//! }
//! ```
//!
//! Result: `{org, documents: [id], created: [{kind, type, id, name}], warnings: [{field, message}],
//! balance: {dr, cr, difference}}`.

mod balances;
pub mod defaults;
mod draft;
mod input;
pub mod model;
mod steps;

/// The labels, as the client names them (`features/setup`), of draft fields that are not fields of
/// a card (a card field is read by its identifier, `TypedRow::text_at`). A strict read names the
/// field by its label, not by its key.
mod labels {
    /// `draft.organization.name`.
    pub const ORG_NAME: &str = "Скорочене найменування";
    /// `draft.subaccounts[i].parent`.
    pub const SUBACCOUNT_PARENT: &str = "Рахунок вищого рівня";
    /// `draft.subaccounts[i].code`.
    pub const SUBACCOUNT_CODE: &str = "Код субрахунку";
    /// `draft.subaccounts[i].name`.
    pub const SUBACCOUNT_NAME: &str = "Назва";
    /// `draft.subaccounts[i].quantitative` (no column of the wizard: the API).
    pub const SUBACCOUNT_QUANTITATIVE: &str = "Кількісний облік";
    /// `draft.subaccounts[i].currency` (no column of the wizard: the API).
    pub const SUBACCOUNT_CURRENCY: &str = "Валютний облік";
    /// `draft.balances.<tab>[i].vatRegistered`.
    pub const VAT_REGISTERED: &str = "Вхідну ПН зареєстровано";
    /// `draft.lockOpening`.
    pub const LOCK_OPENING: &str = "Встановити дату заборони змін";
}

pub use draft::parse_draft;
pub use input::{DRAFT_PART as DRAFT_PART_COMPONENT, OrgSetupDraft, OrgSetupDraftPart};
pub(crate) use input::{
    MODULES as MODULES_COMPONENT, NEW_COUNTERPARTY as NEW_COUNTERPARTY_COMPONENT,
};
pub use steps::PROFILE_FLAGS;

use chrono::NaiveDate;
use kernel::{Amount, Id, MomentBound};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::app::CoreBuilder;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, FieldError, Result};
use crate::gl::AccountQuery;
use crate::platform::ledger::registers::DimFilter;
use crate::platform::setup::{SetupCreated, SetupState};

/// Replaces the `data.` prefix of catalog validation paths with a draft path.
/// Only a validation error has field paths; any other error passes as it is.
fn remap(err: Error, prefix: &str) -> Error {
    if let Error::Validation { messages } = err {
        Error::Validation {
            messages: messages
                .into_iter()
                .map(|m| {
                    // saturate: a field without the prefix «data.» is named as it is
                    let rest = m.field.strip_prefix("data.").unwrap_or(&m.field);
                    FieldError::new(
                        if rest.is_empty() {
                            prefix.to_string()
                        } else {
                            format!("{prefix}.{rest}")
                        },
                        m.message,
                    )
                })
                .collect(),
        }
    } else {
        err
    }
}

fn obj(v: Option<&Value>) -> Option<&Map<String, Value>> {
    v.and_then(Value::as_object)
}

fn rows(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array)
        .map(Vec::as_slice)
        // saturate: a part of the wizard without fields has none
        .unwrap_or(&[])
}

/// An amount of a draft row (`None` when absent or blank); a value that does not parse gives
/// «Некоректна сума» on its path.
fn amount_of(
    row: &Map<String, Value>,
    field: crate::typed::FieldId<Amount, impl Sized>,
    path: &str,
    errors: &mut Vec<FieldError>,
) -> Option<Amount> {
    use crate::typed::TypedRow;
    match row.read(field) {
        Ok(v) => v,
        // saturate(reported): a damaged amount is this error of the field (the check of the draft)
        Err(_) => {
            errors.push(FieldError::new(
                format!("{path}.{}", field.name()),
                "Некоректна сума",
            ));
            None
        }
    }
}

/// The number of a currency amount in a draft row (`None` when absent or blank). The checks of the
/// draft judge the number before the balances step finds the currency of the row
/// (`balances::row_currency`). A value that does not parse gives «Некоректна сума» on its path.
fn cur_number_of(
    row: &Map<String, Value>,
    field: crate::typed::FieldId<kernel::CurAmount, impl Sized>,
    path: &str,
    errors: &mut Vec<FieldError>,
) -> Option<Amount> {
    match cur_number(row, field) {
        Ok(v) => v,
        Err(_) => {
            errors.push(FieldError::new(
                format!("{path}.{}", field.name()),
                "Некоректна сума",
            ));
            None
        }
    }
}

/// The number of an amount in a currency of a draft row (the number of a field in a currency is
/// an [`Amount`], `typed::InCurrency::Number`).
fn cur_number(
    row: &Map<String, Value>,
    field: crate::typed::FieldId<kernel::CurAmount, impl Sized>,
) -> Result<Option<Amount>> {
    use crate::typed::TypedRow;
    row.read_number(field)
}

/// An amount in a currency of a draft row in the currency of the row the step of the balances
/// found (`balances::row_currency`).
fn cur_in(
    row: &Map<String, Value>,
    field: crate::typed::FieldId<kernel::CurAmount, impl Sized>,
    currency: kernel::Currency,
) -> Result<Option<kernel::CurAmount>> {
    Ok(cur_number(row, field)?.map(|n| kernel::CurAmount::new(n, currency)))
}

/// Registers the core steps of `org.create`.
pub(crate) fn register_core_steps(app: &mut CoreBuilder<'_>) {
    app.setup_step(steps::OrganizationStep)
        .setup_step(steps::DiiaCityStep)
        .setup_step(steps::PolicyStep)
        .setup_step(steps::MoneyStep)
        .setup_step(steps::WarehouseStep)
        .setup_step(steps::SubaccountsStep)
        .setup_step(balances::BalancesStep)
        .setup_step(steps::OpeningStep)
        .setup_step(steps::PreStartStep)
        .setup_step(steps::TaxStatusStep)
        .setup_step(steps::LockStep)
        .setup_step(steps::PrefsStep);
}

/// Differences on a date between the balances of the shared registers and the GL accounts that
/// reflect them (the same control as the monthly check of the demo):
/// * `cash` = 30 + 31;
/// * `stock` = quantitative inventory accounts (20x, 22, 25, 26, 28x…);
/// * `settlements` of customers = 361…363 − 681; of suppliers = 631…633 − 371.
///
/// A difference means balances were entered on the account without the register (the modules then
/// do not see the debt, the money or the goods). Returns texts for warnings.
pub fn register_gl_mismatches(ctx: &ReadCtx<'_>, org: &Id, on: NaiveDate) -> Result<Vec<String>> {
    let at = MomentBound::end_of_day(on);
    let net = |accounts: &[&str]| -> Result<Amount> {
        let mut total = Amount::ZERO;
        for a in accounts {
            if ctx.account(a)?.is_some() {
                total += ctx.account_net(org, &AccountQuery::new(a), at)?;
            }
        }
        Ok(total)
    };
    // The balance of the resource `amount` of a register (its typed record names it).
    let reg = |register: &str, amount: &str, filter: DimFilter| -> Result<Amount> {
        if ctx.app().register_def(register).is_err() {
            return Ok(Amount::ZERO);
        }
        ctx.balance_total(register, org, at, &filter)?
            .amount(amount)
    };
    let cash_amount = crate::accounting::cash::register::CashRecord::F
        .amount
        .name();
    let stock_amount = crate::accounting::stock::register::StockRecord::F
        .amount
        .name();
    let settlements_amount = crate::accounting::settlements::register::SettlementRecord::F
        .amount
        .name();
    let chart = ctx.chart()?;
    let stock_accounts: Vec<String> = chart
        .all()
        .filter(|a| a.quantitative && !a.off_balance && chart.is_leaf(&a.code))
        .map(|a| a.code.clone())
        .collect();
    let stock_refs: Vec<&str> = stock_accounts.iter().map(String::as_str).collect();
    let checks = [
        (
            "гроші (регістр «Грошові кошти» і рахунки 30, 31)",
            reg("cash", cash_amount, DimFilter::new())?,
            net(&["30", "31"])?,
        ),
        (
            "запаси (регістр «Запаси» і кількісні рахунки запасів)",
            reg("stock", stock_amount, DimFilter::new())?,
            net(&stock_refs)?,
        ),
        (
            "розрахунки з покупцями (регістр і рахунки 361–363, 681)",
            reg(
                "settlements",
                settlements_amount,
                DimFilter::new().eq("side", "CUSTOMER"),
            )?,
            net(&["361", "362", "363", "681"])?,
        ),
        (
            "розрахунки з постачальниками (регістр і рахунки 631–633, 371)",
            reg(
                "settlements",
                settlements_amount,
                DimFilter::new().eq("side", "SUPPLIER"),
            )?,
            -net(&["631", "632", "633", "371"])?,
        ),
    ];
    Ok(checks
        .into_iter()
        .filter(|(_, r, g)| r != g)
        .map(|(what, r, g)| {
            format!(
                "Залишки не узгоджені — {what}: регістр {}, рахунки {}. Введіть такі залишки на відповідній вкладці, а не рахунком",
                kernel::format_amount_ua(r),
                kernel::format_amount_ua(g)
            )
        })
        .collect())
}

/// The mode of a wizard run: [`Commit`] for `org.create`, [`DryRun`] for `setup.preview`. Both run
/// the same steps with the same code ([`run_setup`]); the mode only decides whether the transaction
/// keeps what they wrote. Sealed, so there is no third way to run the steps.
pub trait Mode: sealed::Sealed {
    /// Runs `f` and keeps (`Commit`) or rolls back (`DryRun`) what it wrote.
    fn scope<'a, R>(
        ctx: &mut WriteCtx<'a>,
        f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
    ) -> Result<R>;
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::Commit {}
    impl Sealed for super::DryRun {}
}

/// `org.create`: the transaction keeps what the steps write.
pub enum Commit {}

/// `setup.preview`: the steps run in a dry run of the transaction and everything they wrote is
/// rolled back. The response is what `org.create` of the same draft would create and post.
pub enum DryRun {}

impl Mode for Commit {
    fn scope<'a, R>(
        ctx: &mut WriteCtx<'a>,
        f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
    ) -> Result<R> {
        f(ctx)
    }
}

impl Mode for DryRun {
    fn scope<'a, R>(
        ctx: &mut WriteCtx<'a>,
        f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
    ) -> Result<R> {
        ctx.probe(f)
    }
}

/// The result of `org.create` and `setup.preview` (the same structure, because the «Підсумок» of
/// the wizard is what the creation posts).
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetupResult {
    pub org: Id,
    /// The documents created by the steps (posted).
    pub documents: Vec<Id>,
    pub created: Vec<SetupCreated>,
    pub warnings: crate::notice::Notices,
    /// Totals of the opening balances through 00 (`null` when nothing was entered).
    pub balance: Option<SetupBalance>,
    /// The account to which the profile rule closes the difference of the opening balances (`401`,
    /// the own funds of an entrepreneur). 00 cannot stay unbalanced, so the control of 00 does not
    /// apply to the organization and the wizard does not show it. `null` means a difference stays
    /// on 00.
    #[serde(rename = "balanceClosedTo")]
    pub balance_closed_to: Option<String>,
    /// The entries of the created documents that have entries, in the order of the steps.
    pub postings: Vec<SetupPosting>,
    /// The values computed for draft fields left blank.
    pub derived: Vec<crate::platform::setup::SetupDerived>,
}

/// The entries of one document created by the wizard.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetupPosting {
    pub id: Id,
    /// The code of the type (`opening_balance`).
    #[serde(rename = "type")]
    pub doc_type: String,
    /// The type name («Введення залишків»).
    pub title: String,
    pub number: String,
    pub date: NaiveDate,
    pub entries: Vec<SetupEntry>,
}

/// An entry of a created document, as the accountant reads it: accounts, the names of the
/// analytics, the sum and the content.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetupEntry {
    pub dr: String,
    pub cr: String,
    pub amount: Amount,
    /// The analytics names of the debit, then those of the credit.
    pub dr_sub: Vec<String>,
    pub cr_sub: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qty: Option<kernel::Qty>,
    /// In the currency of `currency` (serialized as its number).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cur_amount: Option<kernel::CurAmount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    pub content: String,
}

/// The totals of the opening balances: debit, credit and their difference (left on 00).
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct SetupBalance {
    pub dr: kernel::Amount,
    pub cr: kernel::Amount,
    pub difference: kernel::Amount,
}

/// Runs the wizard in mode `M`: parses the draft, runs every registered step in order and then
/// reads the entries of the documents the steps created. This is the single code path of both
/// `org.create` ([`Commit`]) and `setup.preview` ([`DryRun`]).
pub fn run_setup<M: Mode>(ctx: &mut WriteCtx<'_>, draft: &Value) -> Result<SetupResult> {
    M::scope(ctx, |ctx| {
        let parsed = parse_draft(&ctx.read(), draft)?;
        let mut state = SetupState {
            warnings: parsed.warnings.clone(),
            ..SetupState::default()
        };
        let steps = ctx.app().setup_steps().to_vec();
        for step in steps {
            // A setup step acts as «Система»; the right is `setup`.
            crate::platform::acting::as_system(|| step.run(ctx, &parsed, &mut state))?;
        }
        let org = state.org()?;
        let postings = postings(&ctx.read(), &state.documents)?;
        Ok(SetupResult {
            org,
            documents: state.documents,
            created: state.created,
            warnings: state.warnings,
            balance: state.balance.map(|(dr, cr, d)| SetupBalance {
                dr,
                cr,
                difference: d,
            }),
            balance_closed_to: state.balance_closed_to.map(str::to_string),
            postings,
            derived: state.derived,
        })
    })
}

/// The entries of the documents that have them, with the names of the analytics (also the
/// answer of `org.create`, read again after the commit).
pub(crate) fn postings(
    ctx: &dyn crate::InteractiveReads,
    documents: &[Id],
) -> Result<Vec<SetupPosting>> {
    let names = ctx.names();
    let mut out = Vec::new();
    for id in documents {
        let stored = ctx.recorder_entries(id)?;
        if stored.is_empty() {
            continue;
        }
        let doc = ctx.document(id)?;
        let subs = |s: &[Option<String>; 3]| -> Vec<String> {
            s.iter().flatten().map(|v| names.get(v)).collect()
        };
        out.push(SetupPosting {
            id: *id,
            title: ctx
                .app()
                .document_meta(&doc.doc_type)
                .ok_or_else(|| {
                    Error::internal(format!("тип документа {} не зареєстровано", doc.doc_type))
                })?
                .label
                .clone(),
            doc_type: doc.doc_type,
            number: doc.number,
            date: doc.date,
            entries: stored
                .iter()
                .map(|e| {
                    let cur = e.entry.dr_cur.or(e.entry.cr_cur);
                    SetupEntry {
                        dr: e.entry.dr.to_string(),
                        cr: e.entry.cr.to_string(),
                        amount: e.entry.amount,
                        dr_sub: subs(&e.entry.dr_sub),
                        cr_sub: subs(&e.entry.cr_sub),
                        qty: e.entry.dr_qty.or(e.entry.cr_qty),
                        cur_amount: cur,
                        currency: cur.map(|c| c.currency().to_string()),
                        content: e.entry.content.clone(),
                    }
                })
                .collect(),
        });
    }
    Ok(out)
}
