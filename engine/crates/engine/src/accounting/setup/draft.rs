//! The draft of `org.create` and `setup.preview`, checked in two steps (all errors at once, by the
//! API rule «усі помилки полів — разом», 1001):
//!
//! * [`draft_errors`] — the check of the input, before the handler. It covers the structure by the
//!   type [`OrgSetupDraft`], every cell value (with messages worded for the accountant) and the
//!   parts of the modules by their types, that is everything that needs no database, with every
//!   error at once;
//! * [`parse_draft`] — in the handler, only what needs the database, namely the chart of accounts,
//!   the classifier of activities, the currency catalog and the norms of the profile.

use chrono::Datelike;
use kernel::{Amount, Id};
use serde_json::{Map, Value};

use super::OrgSetupDraft;
use super::model::{
    AccountBalance, CashBalance, CashHolder, PayrollBalance, SettlementBalance, StockBalance,
};
use super::{amount_of, cur_number, cur_number_of, obj, rows};
use crate::accounting::cash::BankAccountData;
use crate::accounting::catalogs::{ActivityRow, OrganizationData};
use crate::accounting::catalogs::{OrgKind, OrgTaxSystem};
use crate::accounting::tax_profile::{
    DiiaDraft, OrgTax, ProfileDraft, ProfileField, ProfileNorms, ProfileRules,
};
use crate::app::App;
use crate::ctx::ReadCtx;
use crate::diia_city::DiiaCityStatus;
use crate::error::{Error, FieldError, Result};
use crate::fields::Fields;
use crate::platform::setup::SetupDraft;
use crate::typed::TypedRow;

use super::labels;
use crate::accounting::docs::{BLANK_BALANCE, BLANK_STOCK};

/// The tables of the balances the rows of which the check reads, with their names for the
/// accountant.
const BALANCE_TABLES: [(&str, &str); 6] = [
    ("cash", "Гроші"),
    ("customers", "Покупці"),
    ("suppliers", "Постачальники"),
    ("stock", "Запаси"),
    ("payroll", "Зарплата"),
    ("accounts", "Інші залишки"),
];

/// The name of the table `code` of the balances for the accountant (`None` for one the check does
/// not read).
pub(super) fn balance_table_label(code: &str) -> Option<&'static str> {
    BALANCE_TABLES
        .iter()
        .find(|(table, _)| *table == code)
        .map(|(_, label)| *label)
}

/// Whether nothing is entered in the row `r` of the table `table` of the balances: the wizard
/// leaves such a row out. What a new row has by itself (the money of a cash desk, the unit of an
/// item, the VAT of the supplies, the main place of work) is not entered.
pub(super) fn blank_balance(table: &str, r: &Map<String, Value>) -> bool {
    fn nothing(v: &Value) -> bool {
        match v {
            Value::Null | Value::Bool(false) => true,
            Value::String(s) => s.trim().is_empty(),
            Value::Array(a) => a.iter().all(nothing),
            Value::Object(o) => o
                .iter()
                .all(|(key, v)| nothing(v) || matches!(key.as_str(), "unit" | "employmentType")),
            Value::Bool(true) | Value::Number(_) => false,
        }
    }
    r.iter().all(|(key, v)| {
        nothing(v)
            || key == "vatRegime"
            || (table == "cash" && key == "kind" && v.as_str() == Some(CashHolder::Cash.code()))
    })
}

/// The draft's kind; a blank kind means a legal entity. `Ok(Err)` holds a given code that matches
/// no kind; `Err` means the value is not text.
fn kind_of(
    raw: &Map<String, Value>,
) -> Result<std::result::Result<crate::accounting::catalogs::OrgKind, String>> {
    use crate::accounting::catalogs::OrgKind;
    let given = raw.text_at(OrganizationData::F.kind)?;
    if given.is_empty() {
        return Ok(Ok(OrgKind::Legal));
    }
    Ok(OrgKind::parse(&given).ok_or(given))
}

/// The tax system code of the draft's organization (both phases read it).
fn tax_system_code(org: &Map<String, Value>) -> Result<String> {
    org.text_at(OrganizationData::F.tax_system)
}

/// The class in an activities row, as given (a ДК 009:2010 code or an id).
fn kved_of(row: &Map<String, Value>) -> Result<String> {
    Ok(row.text_at(ActivityRow::F.kved)?.trim().to_string())
}

/// The code of a new subaccount as given (both phases read it).
fn subaccount_code(row: &Map<String, Value>) -> Result<String> {
    row.text_of("code", labels::SUBACCOUNT_CODE)
}

fn subaccount_name(row: &Map<String, Value>) -> Result<String> {
    row.text_of("name", labels::SUBACCOUNT_NAME)
}

/// Reads a value for the check of the input. A value that is not text (an object, a list) is an
/// error of its field under `path` (`draft.organization`), reported with the others. The result is
/// then `None`, so the rules of the field do not judge it (and it does not count as a blank value).
fn judged<T>(v: Result<T>, path: &str, errors: &mut Vec<FieldError>) -> Option<T> {
    match v {
        Ok(v) => Some(v),
        Err(e) => {
            let e = e.with_field_prefix(path);
            if let Error::Validation { messages } = e {
                errors.extend(messages);
            } else {
                errors.push(FieldError::new(path, e.to_string()));
            }
            None
        }
    }
}

/// The first day of accounting in the draft; `Err` holds the error message for the accountant.
fn start_of(raw: &Map<String, Value>) -> std::result::Result<chrono::NaiveDate, &'static str> {
    match raw.get_date("accountingStartDate") {
        Ok(Some(d)) if d.day() == 1 => Ok(d),
        Ok(Some(_)) => Err("Облік починається з першого числа місяця"),
        Ok(None) => Err("Не заповнено дату початку обліку"),
        // saturate(reported): a damaged date is this error of the field (the check of the draft)
        Err(_) => Err("Некоректна дата (очікується РРРР-ММ-ДД)"),
    }
}

/// The checks of the draft that need no database (the check of the input of `org.create` and
/// `setup.preview`, [`OrgSetupDraft`] as `ParsedObject`), with every error reported at once at
/// `path.…` (`draft.…`):
///
/// * cell values, by the rules worded for the accountant («Гроші, рядок 1: вкажіть суму або 0, якщо залишку немає»):
///   dates, sums, codes, the rows of the balances, the profile codes, bank accounts, subaccounts,
///   the policy, the status of Дія Сіті;
/// * the parts of the modules, by their types (`app` supplies the steps of the build; `None` checks
///   without the build and leaves the parts out);
/// * the structure, by the type: whatever the rules above do not name (`balances: 5`, a row that is
///   not an object). A branch the type rejects is not checked further, and its rows are not read.
///
/// The checks that need the database belong to [`parse_draft`], in the handler.
pub fn draft_errors(app: Option<&App>, draft: &Value, path: &str) -> Vec<FieldError> {
    let errors = errors_at_draft(app, draft);
    if path == "draft" {
        return errors;
    }
    errors
        .into_iter()
        .map(|mut e| {
            if let Some(rest) = e.field.strip_prefix("draft") {
                e.field = format!("{path}{rest}");
            }
            e
        })
        .collect()
}

fn errors_at_draft(app: Option<&App>, draft: &Value) -> Vec<FieldError> {
    let Some(raw) = draft.as_object() else {
        return vec![FieldError::new(
            "draft",
            "Чернетка майстра має бути об'єктом",
        )];
    };
    let mut errors = Vec::new();
    let kind = match judged(kind_of(raw), "draft", &mut errors) {
        Some(Ok(kind)) => kind,
        Some(Err(given)) => {
            errors.push(FieldError::new(
                "draft.kind",
                format!("Невідомий вид суб'єкта «{given}»: оберіть юридичну особу або ФОП"),
            ));
            crate::accounting::catalogs::OrgKind::Legal
        }
        // The error of the value is reported; the rest is judged as of a legal entity.
        None => crate::accounting::catalogs::OrgKind::Legal,
    }
    .code();
    match obj(raw.get("organization")) {
        None => errors.push(FieldError::new(
            "draft.organization",
            "Не заповнено реквізити організації",
        )),
        Some(o) => organization_errors(o, &mut errors),
    }
    if let Err(text) = start_of(raw) {
        errors.push(FieldError::new("draft.accountingStartDate", text));
    }
    if kind == "LEGAL"
        && let Some(p) = raw.get("policy").filter(|v| !v.is_null())
    {
        // Checks the wizard's policy the way `policy.set` does: the core type, its options named by
        // their labels, the keys the build declares, with every error at once.
        errors.extend(crate::accounting::usecases::policy::policy_input_errors(
            app,
            p,
            "draft.policy",
        ));
    }
    bank_account_errors(raw, &mut errors);
    subaccount_errors(app, raw, &mut errors);
    let balances = obj(raw.get("balances"));
    for (table, label) in BALANCE_TABLES {
        for (i, r) in rows(balances.and_then(|b| b.get(table))).iter().enumerate() {
            let path = format!("draft.balances.{table}[{i}]");
            let Some(r) = r.as_object() else {
                errors.push(FieldError::new(
                    path,
                    format!("{label}, рядок {}: очікується об'єкт", i + 1),
                ));
                continue;
            };
            if blank_balance(table, r) {
                continue;
            }
            let row = BalanceRow {
                r,
                path: &path,
                label,
                i,
            };
            match table {
                "cash" => row.cash_errors(&mut errors),
                "customers" | "suppliers" => row.settlement_errors(table, &mut errors),
                "stock" => row.stock_errors(&mut errors),
                "payroll" => row.payroll_errors(&mut errors),
                // «Інші залишки» (`pri_core_accounts`): the tables are the six of the loop
                _ => row.account_errors(&mut errors),
            }
        }
    }
    diia_city_errors(raw, &mut errors);
    // Checks the parts of the modules by their types and reports every error together with the
    // others.
    if let Some(app) = app {
        for part in app.setup_steps().iter().filter_map(|s| s.part()) {
            errors.extend(part.errors(raw));
        }
    }
    // The structure by the type (one source): a value the rules above name at its field keeps their
    // text (that of the accountant), the type adds what they do not see.
    let named: Vec<String> = errors.iter().map(|e| e.field.clone()).collect();
    errors.extend(
        rpc_kit::shape::errors_of::<OrgSetupDraft>(draft, "draft")
            .into_iter()
            .filter(|e| !named.iter().any(|n| related_fields(n, &e.field))),
    );
    errors
}

/// Checks the organization details that need no database: the names, the tax system code and the
/// activity rows (their codes belong to the classifier and are resolved by [`resolve_activities`]).
fn organization_errors(o: &Map<String, Value>, errors: &mut Vec<FieldError>) {
    const AT: &str = "draft.organization";
    let name = judged(o.text_of("name", labels::ORG_NAME), AT, errors);
    let name = name.as_deref().map(str::trim);
    if name.is_some_and(str::is_empty) {
        errors.push(FieldError::new(
            "draft.organization.name",
            "Не заповнено скорочене найменування",
        ));
    } else if name.is_some_and(|n| n.chars().count() > 150) {
        errors.push(FieldError::new(
            "draft.organization.name",
            "Скорочене найменування — не більше 150 символів",
        ));
    }
    if judged(o.text_at(OrganizationData::F.full_name), AT, errors)
        .is_some_and(|n| n.chars().count() > 500)
    {
        errors.push(FieldError::new(
            "draft.organization.fullName",
            "Повне найменування — не більше 500 символів",
        ));
    }
    if let Some(code) = judged(tax_system_code(o), AT, errors)
        && !code.is_empty()
        && OrgTaxSystem::parse(&code).is_none()
    {
        errors.push(FieldError::new(
            "draft.organization.taxSystem",
            format!("Невідома система оподаткування «{code}»"),
        ));
    }
    for (i, v) in rows(o.get("activities")).iter().enumerate() {
        let path = format!("draft.organization.activities[{i}].kved");
        let row_msg = |m: &str| format!("Види діяльності, рядок {}: {m}", i + 1);
        match v.as_object() {
            None => errors.push(FieldError::new(path, row_msg("очікується вид діяльності"))),
            Some(r) => {
                let at = format!("draft.organization.activities[{i}]");
                if judged(kved_of(r), &at, errors).is_some_and(|k| k.is_empty()) {
                    errors.push(FieldError::new(path, row_msg("не вибрано вид діяльності")));
                }
            }
        }
    }
}

/// Checks what needs no database in the new subaccounts: that the code is made of digits, the name,
/// and the kinds of analytics (`app` supplies the kinds the build declares).
/// [`subaccount_chart_errors`] checks their place in the chart.
fn subaccount_errors(app: Option<&App>, raw: &Map<String, Value>, errors: &mut Vec<FieldError>) {
    for (i, a) in rows(raw.get("subaccounts")).iter().enumerate() {
        let path = format!("draft.subaccounts[{i}]");
        let Some(a) = a.as_object() else {
            errors.push(FieldError::new(path, "Очікується опис субрахунку"));
            continue;
        };
        if judged(subaccount_code(a), &path, errors).is_some_and(|c| !subaccount_code_ok(&c)) {
            errors.push(FieldError::new(
                format!("{path}.code"),
                "Код субрахунку складається з цифр",
            ));
        }
        if judged(subaccount_name(a), &path, errors).is_some_and(|n| n.trim().is_empty()) {
            errors.push(FieldError::new(
                format!("{path}.name"),
                "Не заповнено назву субрахунку",
            ));
        }
        let kinds: Vec<String> = a
            .get("subconto")
            .and_then(Value::as_array)
            .map(|v| {
                v.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            // saturate: a subaccount without the list «subconto» has no kinds of analytics
            .unwrap_or_default();
        if kinds.len() > 3 {
            errors.push(FieldError::new(
                format!("{path}.subconto"),
                "Не більше трьох видів аналітики",
            ));
        }
        if let Some(app) = app {
            for k in &kinds {
                if app.subconto_kind(k).is_none() {
                    errors.push(FieldError::new(
                        format!("{path}.subconto"),
                        format!("Невідомий вид аналітики «{k}»"),
                    ));
                }
            }
        }
    }
}

fn subaccount_code_ok(code: &str) -> bool {
    code.len() > 1 && code.chars().all(|c| c.is_ascii_digit())
}

/// Checks the new subaccounts against the chart of the database: the code must not exist yet, and
/// the parent must exist, be a prefix of the code and already have subaccounts (except a root of a
/// tax card's account, which gives a warning). A code of Інструкція № 291 under another name also
/// gives a warning.
fn subaccount_chart_errors(
    ctx: &ReadCtx<'_>,
    chart: &crate::Chart,
    raw: &Map<String, Value>,
    errors: &mut Vec<FieldError>,
    warnings: &mut Vec<FieldError>,
) -> Result<()> {
    for (i, a) in rows(raw.get("subaccounts")).iter().enumerate() {
        let path = format!("draft.subaccounts[{i}]");
        let Some(a) = a.as_object() else {
            continue;
        };
        let code = subaccount_code(a)?;
        let parent = a.text_of("parent", labels::SUBACCOUNT_PARENT)?;
        if chart.get(&code).is_some() {
            errors.push(FieldError::new(
                format!("{path}.code"),
                format!("Рахунок {code} уже є в плані рахунків"),
            ));
        }
        let name = subaccount_name(a)?;
        // The check of the input rejects a blank name.
        if !name.trim().is_empty()
            && let Some(w) =
                crate::accounting::chart::instruction291::taken_code_warning(&code, &name)?
        {
            // Warns about a code of Інструкція № 291 used under another name (379 in the examples).
            warnings.push(w.at(format!("{path}.name")).into_field_error());
        }
        match chart.get(&parent) {
            None => errors.push(FieldError::new(
                format!("{path}.parent"),
                format!("Рахунку {parent} немає в плані рахунків"),
            )),
            Some(p) => {
                if !code.starts_with(&p.code) {
                    errors.push(FieldError::new(
                        format!("{path}.code"),
                        format!("Код субрахунку має починатися з коду рахунку {}", p.code),
                    ));
                }
                // Modules post to the leaf accounts of the chart (361, 631, 281 …), so a leaf must
                // stay a leaf; otherwise its existing entries and every module posting to it would
                // break («проводки можливі лише на субрахунок»). Accounts of a kind of payment that
                // modules post to only through a tax card (642, 651: `TaxRoot::opens_sub_accounts`)
                // may take the enterprise's own sub-accounts (6421 «Розрахунки з військового
                // збору»). The card then names the new sub-account (see the warning below; the core
                // rule `engine.chart_leaf_stays_leaf` keeps a leaf with entries a leaf).
                let tax_root = crate::core_catalogs::TaxRoot::ALL
                    .into_iter()
                    .find(|r| r.code() == p.code && r.opens_sub_accounts());
                if let Some(root) = tax_root {
                    for t in
                        ctx.catalog_items(<crate::kinds::Tax as crate::typed::Kind>::CODE, None)?
                    {
                        if crate::core_catalogs::tax_account(&t)? == root.code() {
                            warnings.push(
                                crate::notice::Notice::new(
                                    crate::notice::EngineRecordNotice::SetupTaxCardAccountParent,
                                    format!(
                                        "Картка «{}» (довідник «Податки та збори») веде рахунок {}: після створення субрахунку {code} вкажіть його в картці — на рахунок, що має субрахунки, проводки не робляться",
                                        t.name,
                                        root.code()
                                    ),
                                )
                                .at(format!("{path}.code"))
                                .into_field_error(),
                            );
                        }
                    }
                } else if chart.is_leaf(&p.code) {
                    errors.push(FieldError::new(
                        format!("{path}.parent"),
                        format!(
                            "Рахунок {} не має субрахунків і використовується для проводок; \
                             додайте субрахунок до рахунку вищого рівня або ведіть аналітику на ньому",
                            p.code
                        ),
                    ));
                }
            }
        }
    }
    Ok(())
}

/// The currency of a settlements row, as the check knows it without the database.
enum RowCurrency {
    /// No currency, or the hryvnia.
    Hryvnia,
    /// A code of another currency («USD»).
    Foreign,
    /// A reference to the «Валюти» catalog (`currency_id` of the step «Залишки»); its code comes
    /// from the database ([`parse_draft`]).
    ById(Id),
}

fn row_currency(r: &Map<String, Value>) -> RowCurrency {
    match r.get("currency").and_then(Value::as_str).map(str::trim) {
        Some(c) => match Id::parse(c) {
            Ok(id) => RowCurrency::ById(id),
            Err(_) if c.is_empty() || c.to_uppercase() == crate::info::UAH => RowCurrency::Hryvnia,
            Err(_) => RowCurrency::Foreign,
        },
        None => RowCurrency::Hryvnia,
    }
}

/// A row of a table of the balances (`draft.balances.<table>[i]`).
struct BalanceRow<'a> {
    r: &'a Map<String, Value>,
    path: &'a str,
    label: &'a str,
    i: usize,
}

impl BalanceRow<'_> {
    fn msg(&self, m: &str) -> String {
        format!("{}, рядок {}: {m}", self.label, self.i + 1)
    }

    fn err(&self, key: &str, m: &str) -> FieldError {
        FieldError::new(format!("{}.{key}", self.path), self.msg(m))
    }

    fn cash_errors(&self, errors: &mut Vec<FieldError>) {
        let (r, path) = (self.r, self.path);
        let f = CashBalance::F;
        // saturate(reported): a damaged kind is this error of the field (the check of the draft)
        if !matches!(r.read(f.kind), Ok(Some(_))) {
            errors.push(self.err(f.kind.name(), "вкажіть касу або банківський рахунок"));
        }
        let a = amount_of(r, f.amount, path, errors);
        let c = cur_number_of(r, f.cur_amount, path, errors);
        if a.is_some_and(Amount::is_negative) || c.is_some_and(Amount::is_negative) {
            errors.push(self.err(f.amount.name(), "залишок грошей не може бути від'ємним"));
        }
        // An amount in a currency is of a currency row only.
        let c = c.filter(|_| !matches!(row_currency(r), RowCurrency::Hryvnia));
        if a.is_none() && c.is_none() {
            errors.push(self.err(f.amount.name(), BLANK_BALANCE));
        }
    }

    fn settlement_errors(&self, table: &str, errors: &mut Vec<FieldError>) {
        let (r, path) = (self.r, self.path);
        if r.get("counterparty").is_none_or(Value::is_null) {
            errors.push(self.err("counterparty", "не вказано контрагента"));
        }
        let f = SettlementBalance::F;
        let debt = amount_of(r, f.debt, path, errors);
        let adv = amount_of(r, f.advance, path, errors);
        let vat = amount_of(r, f.advance_vat, path, errors);
        let debt_vat = amount_of(r, f.debt_vat, path, errors);
        for (k, v) in [
            (f.debt, debt),
            (f.advance, adv),
            (f.advance_vat, vat),
            (f.debt_vat, debt_vat),
        ] {
            if v.is_some_and(|a| a.is_negative()) {
                errors.push(self.err(k.name(), "сума не може бути від'ємною"));
            }
        }
        if let (Some(v), Some(a)) = (vat, adv)
            && v > a
        {
            errors.push(self.err(f.advance_vat.name(), "ПДВ не може перевищувати суму авансу"));
        }
        // ПКУ п. 198.6: without a registered tax invoice the advance has no tax credit, so an
        // unchecked flag together with an entered amount is a contradiction. For the flag «Вхідну
        // ПН зареєстровано», a value that is not a flag is an error of the field.
        let registered = match r.opt_flag_of("vatRegistered", labels::VAT_REGISTERED) {
            Ok(v) => v,
            // saturate(reported): a damaged flag becomes this error of the field (the check of the
            // draft)
            Err(_) => {
                errors.push(self.err(
                    "vatRegistered",
                    "Поле «Вхідну ПН зареєстровано»: очікується «так» або «ні»",
                ));
                None
            }
        };
        if table == "suppliers" && registered == Some(false) && vat.is_some_and(|v| !v.is_zero()) {
            errors.push(self.err(
                f.advance_vat.name(),
                "ПК з авансу вказано, а позначку «Вхідну ПН зареєстровано» знято: без зареєстрованої ПН податкового кредиту немає (ПКУ п. 198.6)",
            ));
        }
        // Checks the VAT of the row: exempt supplies and supplies without VAT bear no VAT, so an
        // entered VAT amount contradicts that.
        match r.read(f.vat_regime) {
            Ok(regime) if !super::model::VatRegime::taxed(regime) => {
                for (k, v) in [(f.debt_vat, debt_vat), (f.advance_vat, vat)] {
                    if v.is_some_and(|a| !a.is_zero()) {
                        errors.push(self.err(
                            k.name(),
                            "ПДВ вказано, а постачання рядка — без ПДВ чи звільнене: залиште поле порожнім або 0",
                        ));
                    }
                }
                if registered == Some(true) {
                    errors.push(self.err(
                        "vatRegistered",
                        "позначено «Вхідну ПН зареєстровано», а постачання рядка — без ПДВ чи звільнене: податкового кредиту немає (ПКУ п. 198.6)",
                    ));
                }
            }
            Ok(_) => {}
            // saturate(reported): a damaged regime is this error of the field (the check of the draft)
            Err(_) => errors.push(self.err(f.vat_regime.name(), "невідомий режим ПДВ")),
        }
        // A VAT without the debt exceeds the debt not entered (any positive VAT).
        if let Some(v) = debt_vat
            // saturate: a VAT entered without the debt is compared with no debt (any positive VAT exceeds it)
            && debt.map_or(v.is_positive(), |d| v > d)
        {
            errors.push(self.err(f.debt_vat.name(), "ПДВ не може перевищувати суму боргу"));
        }
        match row_currency(r) {
            RowCurrency::Hryvnia => self.currency_errors(false, errors),
            RowCurrency::Foreign => self.currency_errors(true, errors),
            // The currency code comes from the database: see `parse_draft`.
            RowCurrency::ById(_) => {}
        }
    }

    /// The rules of a settlements row that depend on its currency (`foreign` means not the
    /// hryvnia). The row's `curAmount` is the debt in the currency, and the revaluation of the
    /// monetary debt works from it (НП(С)БО 21 п. 7 «а», 8); without it the hryvnia debt would be
    /// taken as the debt in the currency. A currency advance is a non-monetary item carried at the
    /// rate of each advance (п. 6, 7 «б») with its own amount in the currency, so the wizard does
    /// not accept it (one `curAmount` would go to both the debt and the advance). It is entered as
    /// a separate row of «Введення залишків», as the client also says (setup_logic.dart).
    fn currency_errors(&self, foreign: bool, errors: &mut Vec<FieldError>) {
        let r = self.r;
        let f = SettlementBalance::F;
        // `settlement_errors` checks the amounts themselves.
        // saturate(input): `settlement_errors` rejects a damaged amount; here it counts as no
        // amount
        let debt = r.read(f.debt).ok().flatten();
        // saturate(input): `settlement_errors` rejects a damaged amount; here it counts as no
        // amount
        let adv = r.read(f.advance).ok().flatten();
        // A debt in a currency is entered by its amount in the currency: its hryvnias are those of
        // the НБУ rate of the opening date (`balances`).
        let debt_cur = foreign && matches!(cur_number(r, f.cur_amount), Ok(Some(_)));
        if debt.is_none() && adv.is_none() && !debt_cur {
            errors.push(self.err(f.debt.name(), BLANK_BALANCE));
        }
        if !foreign {
            return;
        }
        let cur = cur_number_of(r, f.cur_amount, self.path, errors);
        if debt.is_some_and(|a| !a.is_zero()) && cur.is_none_or(|c| c.is_zero()) {
            errors.push(self.err(f.cur_amount.name(), "вкажіть суму заборгованості у валюті"));
        }
        if cur.is_some_and(|c| c.is_negative()) {
            errors.push(self.err(f.cur_amount.name(), "сума не може бути від'ємною"));
        }
        if adv.is_some_and(|a| !a.is_zero()) {
            errors.push(self.err(
                f.advance.name(),
                "аванс у валюті введіть після створення документом «Введення залишків»; тут — лише заборгованість у валюті",
            ));
        }
    }

    fn stock_errors(&self, errors: &mut Vec<FieldError>) {
        let (r, path) = (self.r, self.path);
        if r.get("item").is_none_or(Value::is_null) {
            errors.push(self.err("item", "не вказано номенклатуру"));
        }
        let f = StockBalance::F;
        let (qty, amount) = (r.read(f.qty), r.read(f.amount));
        if let (Ok(None), Ok(None)) = (&qty, &amount) {
            errors.push(self.err(f.qty.name(), BLANK_STOCK));
            return;
        }
        // No stock of the item: a quantity and an amount of zero (one of them may be blank).
        if let (Ok(qty), Ok(amount)) = (&qty, &amount)
            && qty.is_none_or(|q| q.is_zero())
            && amount.is_none_or(|a| a.is_zero())
        {
            return;
        }
        match qty {
            Ok(Some(q)) if q.is_positive() => {}
            _ => errors.push(self.err(f.qty.name(), "кількість має бути більшою за нуль")),
        }
        match amount_of(r, f.amount, path, errors) {
            Some(a) if !a.is_negative() => {}
            _ => errors.push(self.err(f.amount.name(), "вкажіть невід'ємну суму")),
        }
    }

    /// The salary debt of an employee: an amount, 0 for an employee without a debt (their card is
    /// created all the same).
    fn payroll_errors(&self, errors: &mut Vec<FieldError>) {
        let f = PayrollBalance::F;
        let mut own = Vec::new();
        let amount = amount_of(self.r, f.amount, self.path, &mut own);
        if own.is_empty() && amount.is_none() {
            own.push(self.err(f.amount.name(), BLANK_BALANCE));
        }
        errors.extend(own);
    }

    /// Checks what needs no database in an «Інші залишки» row: the amounts (the account is checked
    /// against the chart by [`parse_draft`]).
    fn account_errors(&self, errors: &mut Vec<FieldError>) {
        let (r, path) = (self.r, self.path);
        let f = AccountBalance::F;
        let dr = amount_of(r, f.dr, path, errors);
        let cr = amount_of(r, f.cr, path, errors);
        let some = |a: Option<Amount>| a.is_some_and(|a| !a.is_zero());
        if dr.is_none() && cr.is_none() {
            errors.push(self.err(f.dr.name(), BLANK_BALANCE));
        } else if some(dr) && some(cr) {
            errors.push(self.err(f.dr.name(), "вкажіть суму або в Дт, або в Кт"));
        }
    }
}

/// Parses a draft that passed the check of the input ([`draft_errors`]) and does what needs the
/// database, reporting all errors at once (paths `draft.…`): the profile against its norms, the
/// date of registration as a VAT payer, the subaccounts and the «Інші залишки» accounts in the
/// chart, the currencies of the catalog, the activity classes.
pub fn parse_draft(ctx: &ReadCtx<'_>, draft: &Value) -> Result<SetupDraft> {
    let Some(raw) = draft.as_object() else {
        return Err(Error::field("draft", "Чернетка майстра має бути об'єктом"));
    };
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    // The codes and the date are refused by the check of the input.
    let kind = kind_of(raw)?
        // saturate: `draft_errors` (the check of the input) rejects a kind with no matching code;
        // here it counts as a legal entity
        .unwrap_or(crate::accounting::catalogs::OrgKind::Legal)
        .code()
        .to_string();
    // saturate: the check of the input rejects a date that does not parse; here it counts as no
    // date
    let start = start_of(raw).ok();
    let vat_payer = match obj(raw.get("organization")) {
        Some(o) => check_profile(ctx, raw, &kind, o, start, &mut errors, &mut warnings)?,
        None => false,
    };
    let vat_registered_on = vat_registration(ctx, raw, vat_payer, start, &mut errors);
    let chart = ctx.chart()?;
    subaccount_chart_errors(ctx, &chart, raw, &mut errors, &mut warnings)?;
    let balances = obj(raw.get("balances"));
    for (table, label) in BALANCE_TABLES {
        for (i, r) in rows(balances.and_then(|b| b.get(table))).iter().enumerate() {
            let path = format!("draft.balances.{table}[{i}]");
            let Some(r) = r.as_object().filter(|r| !blank_balance(table, r)) else {
                continue;
            };
            let row = BalanceRow {
                r,
                path: &path,
                label,
                i,
            };
            match table {
                "customers" | "suppliers" => {
                    // A reference to the catalog «Валюти»: the row currency is its code.
                    if let RowCurrency::ById(id) = row_currency(r) {
                        let code = ctx.catalog_item_opt(&id)?.map(|i| i.code);
                        let foreign = code
                            .as_deref()
                            .is_some_and(|c| !c.is_empty() && c != crate::info::UAH);
                        row.currency_errors(foreign, &mut errors);
                    }
                }
                "accounts" => {
                    let f = AccountBalance::F;
                    // saturate(input): a damaged account names none of the chart (the check of the row
                    // refuses it)
                    let account = r.read(f.account).ok().flatten();
                    match account.as_deref() {
                        Some(a) if chart.get(a).is_some() => {}
                        Some(a) => errors.push(row.err(
                            f.account.name(),
                            &format!("рахунку «{a}» немає в плані рахунків"),
                        )),
                        None => errors
                            .push(row.err(f.account.name(), "рахунку «» немає в плані рахунків")),
                    }
                }
                _ => {}
            }
        }
    }
    // The draft that the steps read is the draft read as the type and written back, so a key the
    // type does not name is absent (the check of the input has already rejected a draft that does
    // not match the type).
    let mut raw = match serde_json::from_value::<OrgSetupDraft>(draft.clone()) {
        // A struct is written as an object.
        Ok(typed) => serde_json::to_value(&typed)?
            .as_object()
            .cloned()
            .unwrap_or_else(|| raw.clone()),
        Err(_) => raw.clone(),
    };
    let activity_codes = resolve_activities(ctx, &mut raw, &mut errors)?;
    Error::check(errors)?;
    let Some(start) = start else {
        return Err(Error::field(
            "draft.accountingStartDate",
            "Не заповнено дату початку обліку",
        ));
    };
    let opening = start.pred_opt().ok_or_else(|| {
        Error::field(
            "draft.accountingStartDate",
            "Дата початку обліку поза діапазоном",
        )
    })?;
    Ok(SetupDraft {
        raw,
        kind,
        start,
        opening,
        vat_payer,
        vat_registered_on,
        warnings: crate::notice::Notices::made(warnings),
        activity_codes,
    })
}

/// Whether two error fields are the same or one is nested in the other (`draft.balances.cash[0]`
/// and `draft.balances.cash[0].kind`).
fn related_fields(a: &str, b: &str) -> bool {
    let inside = |outer: &str, inner: &str| {
        inner
            .strip_prefix(outer)
            .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('['))
    };
    a == b || inside(a, b) || inside(b, a)
}

/// The draft's date of registration as a VAT payer (from the module part that asks for it,
/// [`crate::platform::setup::SetupStep::vat_registration`]) for the first «Податковий статус», only
/// for a payer. A date after the start of accounting is rejected: the organization is not a payer
/// on the start date (ст. 183 ПКУ: a payer from the date of registration; unverified: the item),
/// and its registration is a status «Реєстрація платником ПДВ» of that date.
fn vat_registration(
    ctx: &ReadCtx<'_>,
    raw: &Map<String, Value>,
    vat_payer: bool,
    start: Option<chrono::NaiveDate>,
    errors: &mut Vec<FieldError>,
) -> Option<chrono::NaiveDate> {
    if !vat_payer {
        return None;
    }
    let reg = ctx
        .app()
        .setup_steps()
        .iter()
        .find_map(|s| s.vat_registration(raw))?;
    if let Some(start) = start
        && reg.date > start
    {
        errors.push(FieldError::new(
            reg.path,
            format!(
                "Дата реєстрації платником ПДВ ({}) пізніша за дату початку обліку ({}): на початок \
                 обліку організація ще не платник ПДВ. Почніть облік неплатником, а з дати \
                 реєстрації оформіть «Податковий статус» з підставою «Реєстрація платником ПДВ»",
                kernel::format_date_ua(reg.date),
                kernel::format_date_ua(start),
            ),
        ));
        return None;
    }
    Some(reg.date)
}

/// Resolves the draft's kinds of activity (`draft.organization.activities[i]`): each row names a
/// class of the `kved` classifier by its id or code (`"62.01"`), and codes become ids. The code of
/// the main row (a single row is the main one) becomes `organization.kved`, the one fact that later
/// steps read (the headers of the statements). The codes of all rows, the main one first, are
/// [`SetupDraft::activity_codes`], which the steps of the modules take: the status of a single tax
/// payer names its activities. A code outside the classifier is an error of its row.
fn resolve_activities(
    ctx: &ReadCtx<'_>,
    raw: &mut Map<String, Value>,
    errors: &mut Vec<FieldError>,
) -> Result<Vec<String>> {
    let Some(org) = raw.get_mut("organization").and_then(Value::as_object_mut) else {
        return Ok(Vec::new());
    };
    let Some(list) = org.get("activities").and_then(Value::as_array).cloned() else {
        return Ok(Vec::new());
    };
    let single = list.len() == 1;
    let mut rows = Vec::new();
    let mut main_code = None;
    let mut codes: Vec<String> = Vec::new();
    for (i, v) in list.iter().enumerate() {
        let path = format!("draft.organization.activities[{i}].kved");
        let row_msg = |m: &str| format!("Види діяльності, рядок {}: {m}", i + 1);
        // The check of the input (`organization_errors`) rejects a row that is not an object or
        // names no class.
        let Some(r) = v.as_object() else {
            continue;
        };
        let given = kved_of(r)?;
        if given.is_empty() {
            continue;
        }
        let class = if let Ok(id) = kernel::Id::parse(&given) {
            ctx.catalog_item_opt(&id)?
                .filter(|c| c.catalog_type == crate::core_catalogs::KVED)
        } else {
            ctx.catalog_by_code(crate::core_catalogs::KVED, &given)?
        };
        let Some(class) = class else {
            errors.push(FieldError::new(
                path,
                row_msg(&format!(
                    "код КВЕД «{given}» відсутній у класифікаторі ДК 009:2010"
                )),
            ));
            continue;
        };
        let main = single || r.flag_at(ActivityRow::F.main)?;
        if main && main_code.is_none() {
            main_code = Some(class.code.clone());
            codes.insert(0, class.code.clone());
        } else {
            codes.push(class.code.clone());
        }
        let mut row = r.clone();
        row.insert("kved".into(), serde_json::json!(class.id));
        row.insert("main".into(), Value::Bool(main));
        rows.push(Value::Object(row));
    }
    org.insert("activities".into(), Value::Array(rows));
    if let Some(code) = main_code {
        org.insert("kved".into(), Value::String(code));
    }
    Ok(codes)
}

/// Checks the draft's bank accounts (`draft.bankAccounts[i]`): every IBAN by the shared IBAN rule
/// (`kernel::requisites::check_iban`, ISO 13616), reporting all errors at once, each under its own
/// row and naming the value. An account is the pair (IBAN, currency), so a repeated pair is an
/// error of the second row.
fn bank_account_errors(raw: &Map<String, Value>, errors: &mut Vec<FieldError>) {
    let mut seen: Vec<(String, String, usize)> = Vec::new();
    for (i, b) in rows(raw.get("bankAccounts")).iter().enumerate() {
        let path = format!("draft.bankAccounts[{i}]");
        let row = |m: &str| format!("Банківські рахунки, рядок {}: {m}", i + 1);
        let Some(b) = b.as_object() else {
            errors.push(FieldError::new(path, row("очікується опис рахунку")));
            continue;
        };
        let Some(iban) = judged(b.text_at(BankAccountData::F.iban), &path, errors) else {
            continue;
        };
        if iban.trim().is_empty() {
            errors.push(FieldError::new(
                format!("{path}.iban"),
                row("не заповнено IBAN"),
            ));
            continue;
        }
        if let Some(problem) = kernel::requisites::iban_problem(&iban) {
            errors.push(
                FieldError::new(format!("{path}.iban"), row(&problem))
                    .with_code("WRONG_IBAN")
                    .with_rule("iban", Value::Null),
            );
            continue;
        }
        let norm = kernel::requisites::normalize_iban(&iban);
        let Some(currency) = judged(b.text_at(BankAccountData::F.currency), &path, errors) else {
            continue;
        };
        let currency = match currency.trim() {
            "" => crate::info::UAH.to_string(),
            c => c.to_uppercase(),
        };
        if let Some((_, _, first)) = seen.iter().find(|(n, c, _)| *n == norm && *c == currency) {
            errors.push(FieldError::new(
                format!("{path}.iban"),
                row(&format!(
                    "рахунок IBAN «{}» у валюті {currency} уже вказано в рядку {}",
                    kernel::requisites::group_iban(&norm),
                    first + 1
                )),
            ));
            continue;
        }
        seen.push((norm, currency, i));
    }
}

/// Checks the profile of the draft by the rule that every surface uses (`ProfileRules::check`): the
/// kind, the tax system, the rate of the 3rd group (from the module part that asks for it,
/// [`crate::platform::setup::SetupStep::rate3`]), the VAT status, a group 1 with employees, a Дія
/// Сіті resident and the lower bound of the start of accounting. Returns whether the organization
/// is a VAT payer, which has a single source: the rate of the 3rd group decides it (п. 293.3 ПКУ),
/// groups 1–2 are not payers (пп. 297.1.3 ПКУ; **unverified** пункт), and otherwise
/// `organization.vatPayer` decides. Single tax payers of groups 1–3 are exempt from compulsory
/// registration above 1 million hryvnias of supplies (ПКУ п. 181.1), so nothing else sets it. The
/// lower bounds of the start are norms of the core (`AccountingFloors`).
fn check_profile(
    ctx: &ReadCtx<'_>,
    raw: &Map<String, Value>,
    kind: &str,
    org: &Map<String, Value>,
    start: Option<chrono::NaiveDate>,
    errors: &mut Vec<FieldError>,
    warnings: &mut Vec<FieldError>,
) -> Result<bool> {
    let floors = crate::accounting::tax_profile::AccountingFloors::load(ctx)?;
    let kind = if kind == "FOP" {
        OrgKind::Fop
    } else {
        OrgKind::Legal
    };
    let code = tax_system_code(org)?;
    let system = match code.as_str() {
        "" => OrgTaxSystem::General,
        c => match OrgTaxSystem::parse(c) {
            Some(s) => s,
            // The code is refused by the check of the input (`organization_errors`).
            None => return Ok(false),
        },
    };
    let declared = org.opt_flag_at(OrganizationData::F.vat_payer)?;
    let rate = (system == OrgTaxSystem::Single3)
        .then(|| ctx.app().setup_steps().iter().find_map(|s| s.rate3(raw)))
        .flatten();
    let vat_payer = declared.unwrap_or_else(|| {
        rate.as_ref()
            .and_then(crate::platform::setup::DraftRate::rate3)
            .is_some_and(crate::accounting::tax_profile::Rate3::chosen_with_vat)
    });
    let diia = match diia_city_of(raw) {
        Some(Ok(s)) => Some(DiiaDraft {
            status_date: s.status_date,
            special: s.profit_regime == crate::diia_city::ProfitRegime::Special,
        }),
        // `diia_city_errors` reports the error of the structure.
        Some(Err(_)) | None => None,
    };
    // A missing flag means no employees (the rule then rejects nothing); a damaged one is an error
    // that names it.
    let has_employees = match obj(raw.get("profile")) {
        Some(p) => p.flag_at(OrganizationData::F.has_employees)?,
        None => false,
    };
    let verdict = ProfileRules::check(
        &ProfileDraft {
            kind,
            system,
            rate: rate
                .as_ref()
                .and_then(crate::platform::setup::DraftRate::rate3),
            vat_payer,
            has_employees,
            diia,
            date: start,
            previous: None,
            // The date of the state registration is in the module's part of the draft, so it is not
            // checked here: the first «Податковий статус» that the module's step posts with the
            // reason «Державна реєстрація» is checked, and rejected on the path of the rate, by the
            // same rule of the document (`status_doc::check_header`).
            at_state_registration: false,
            forced_transition: false,
            previous_registered_on: None,
        },
        &ProfileNorms {
            // Whether the window of the 2 % rate is open on the start of accounting (with no start
            // there is no rate to check: the date is reported as its own error).
            martial_rate_open: match start {
                Some(on) => ProfileNorms::martial_rate_open(ctx, on)?,
                None => false,
            },
            floors: Some(floors),
            // A new organization has no status before it: no cancellation of the VAT.
            application_days: None,
        },
    );
    for p in &verdict.problems {
        for field in &p.fields {
            let path = match field {
                ProfileField::Kind => "draft.kind".to_string(),
                ProfileField::TaxSystem => "draft.organization.taxSystem".to_string(),
                ProfileField::Rate => rate.as_ref().map_or_else(
                    || "draft.organization.taxSystem".to_string(),
                    |r| r.path.clone(),
                ),
                ProfileField::VatPayer => "draft.organization.vatPayer".to_string(),
                ProfileField::HasEmployees => "draft.profile.hasEmployees".to_string(),
                ProfileField::DiiaResident => "draft.diiaCity.resident".to_string(),
                ProfileField::DiiaStatusDate => "draft.diiaCity.statusDate".to_string(),
                ProfileField::DiiaSpecialFrom => "draft.diiaCity.specialFrom".to_string(),
                ProfileField::Date => "draft.accountingStartDate".to_string(),
                ProfileField::Kveds => "draft.activities".to_string(),
            };
            let out = if p.is_warning() {
                &mut *warnings
            } else {
                &mut *errors
            };
            out.push(p.at(path));
        }
    }
    // saturate: a refused profile keeps the declared VAT status: its errors stop the draft
    Ok(verdict.tax.map_or(vat_payer, OrgTax::vat_payer))
}

/// The resident status of the draft (`draft.diiaCity`), `None` when the organization is not a
/// resident of Дія Сіті.
pub(super) fn diia_city_of(
    raw: &Map<String, Value>,
) -> Option<Result<DiiaCityStatus, serde_json::Error>> {
    let part = raw.get("diiaCity").filter(|v| !v.is_null())?;
    // A part without the flag «resident» is not of a resident; a damaged flag is the error of the
    // structure (`diia_city_errors`), not «not a resident».
    let resident = match part.get("resident") {
        None | Some(Value::Null) => false,
        Some(v) => match serde_json::from_value::<bool>(v.clone()) {
            Ok(b) => b,
            Err(e) => return Some(Err(e)),
        },
    };
    if !resident {
        return None;
    }
    Some(serde_json::from_value(part.clone()))
}

/// Errors of `draft.diiaCity`: the structure of the status and the date of the special conditions
/// (the profile rules, [`check_profile`], check the kind and the date of entry).
fn diia_city_errors(raw: &Map<String, Value>, errors: &mut Vec<FieldError>) {
    let status = match diia_city_of(raw) {
        None => return,
        Some(Err(_)) => {
            errors.push(FieldError::new(
                "draft.diiaCity",
                "Некоректні відомості про статус резидента Дія Сіті: дата внесення до реєстру \
                 (РРРР-ММ-ДД) і режим оподаткування прибутку (GENERAL або SPECIAL)",
            ));
            return;
        }
        Some(Ok(s)) => s,
    };
    // «Особливі умови з»: for a resident that moved to the special conditions after the quarter of
    // entry, this is the first day of a quarter, no earlier than the quarter after the entry
    // (пп. 141.10.2 ПКУ; the rule of `org.diiaCityStatus.set`).
    match diia_city_special_from(raw) {
        Err(()) => errors.push(FieldError::new(
            "draft.diiaCity.specialFrom",
            "Дата переходу на особливі умови — у форматі РРРР-ММ-ДД",
        )),
        Ok(Some(from)) if status.profit_regime == crate::diia_city::ProfitRegime::Special => {
            let general = DiiaCityStatus {
                profit_regime: crate::diia_city::ProfitRegime::General,
                ..status.clone()
            };
            for e in crate::accounting::tax_profile::diia_city::regime_dates(
                from,
                &status,
                Some(&general),
            ) {
                errors.push(FieldError::new("draft.diiaCity.specialFrom", e.message));
            }
        }
        Ok(_) => {}
    }
}

/// The draft's «Особливі умови з» (`draft.diiaCity.specialFrom`): the day a resident on the special
/// conditions moved to them. `None` means the first day of the quarter after the entry in the
/// register; `Err` means the value is not a date.
pub(super) fn diia_city_special_from(
    raw: &Map<String, Value>,
) -> std::result::Result<Option<chrono::NaiveDate>, ()> {
    match raw.get("diiaCity").and_then(|d| d.get("specialFrom")) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
        Some(Value::String(s)) => s.trim().parse().map(Some).map_err(|_| ()),
        Some(_) => Err(()),
    }
}
