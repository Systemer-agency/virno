//! The framework of the «Нове підприємство» wizard: the parsed draft ([`SetupDraft`]), the state
//! shared by the steps ([`SetupState`]) and the step trait ([`SetupStep`]). Steps are registered
//! with `AppBuilder::setup_step` and run in `order` inside one `org.create` transaction. The draft,
//! the core steps and the runner are in [`crate::accounting::setup`].

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::{Amount, Id};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::ctx::WriteCtx;
use crate::error::{Error, FieldError, Result};
use crate::fields::Row;

/// The parsed, pre-validated draft of the wizard.
#[derive(Debug, Clone)]
pub struct SetupDraft {
    /// The draft as the client sent it, read as its type (`accounting::setup::OrgSetupDraft`)
    /// and written back: the keys the type names, the values as they were.
    pub raw: Map<String, Value>,
    /// `legal` or `fop`.
    pub kind: String,
    /// First day of accounting (`accountingStartDate`).
    pub start: NaiveDate,
    /// Date of the opening balances: the last day of the month before `start`.
    pub opening: NaiveDate,
    /// The VAT status: `organization.vatPayer`, or the status the part of a module decides
    /// ([`SetupStep::vat_payer`]).
    pub vat_payer: bool,
    /// The VAT registration date held by a module's part ([`SetupStep::vat_registration`]), `None`
    /// for a non-payer or no date. The first «Податковий статус» stores it as the single source of
    /// the date; it is not later than `start` (a payer at the start of the accounting).
    pub vat_registered_on: Option<NaiveDate>,
    /// Warnings from the profile rules found while the draft is parsed (a Дія Сіті resident on the
    /// single tax): the runner puts them into the result.
    pub warnings: crate::notice::Notices,
    /// The organization's activity codes (`organization.activities` resolved to `kved` classes),
    /// the main one first; empty if there are no activities.
    pub activity_codes: Vec<String>,
}

/// A module's part of the raw draft (`draft.modules.<code>`, not null). This is the only reader of
/// that key, for [`SetupDraft::module`] and for the hooks that see the draft before it is parsed
/// ([`SetupStep::vat_registration`]).
pub fn module_part<'a>(raw: &'a Map<String, Value>, code: &str) -> Option<&'a Value> {
    raw.get("modules")
        .and_then(|m| m.get(code))
        .filter(|v| !v.is_null())
}

/// The part of module `code` in a raw draft, read as its type `T` ([`SetupPart`]). `None` if it is
/// absent or does not match the type (its step or the draft check reports that). For values read
/// while the draft is parsed ([`SetupStep::rate3`], [`SetupStep::vat_registration`]).
pub fn module_part_as<T: crate::usecase::ParsedObject>(
    raw: &Map<String, Value>,
    code: &str,
) -> Option<T> {
    // saturate: a part of the draft absent or not of its type is None: its step, or the check of the draft, reports it
    module_part(raw, code).and_then(|v| serde_json::from_value(v.clone()).ok())
}

/// The draft part a step reads, `draft.modules.<module>`. Its type is the single source of the
/// schema that `OrgSetupDraft` publishes for it, the draft check before any step runs
/// ([`SetupPart::errors`]) and the step's reading ([`SetupDraft::module_as`]).
#[derive(Clone, Copy)]
pub struct SetupPart {
    module: &'static str,
    schema: fn() -> Value,
    errors: fn(&Value, &str) -> Vec<FieldError>,
    texts_off: fn() -> Vec<String>,
}

impl SetupPart {
    /// The part of module `module`, of type `T`.
    pub fn of<T: crate::usecase::ParsedObject>(module: &'static str) -> Self {
        SetupPart {
            module,
            schema: crate::usecase::inline_schema_of::<T>,
            errors: T::errors,
            texts_off: rpc_kit::texts_off_schema_of::<T>,
        }
    }

    /// The keys of the part type's texts that name no field of it
    /// ([`rpc_kit::texts_off_schema_of`]); empty for a sound part.
    pub fn texts_off_schema(&self) -> Vec<String> {
        (self.texts_off)()
    }

    /// The module code (`vat`): the key of the part under `modules`.
    pub fn module(&self) -> &'static str {
        self.module
    }

    /// The JSON Schema of the part, written in place.
    pub fn schema(&self) -> Value {
        (self.schema)()
    }

    /// The errors of this part in a raw draft, at `draft.modules.<module>.…`; none if the draft has
    /// no such part.
    pub fn errors(&self, raw: &Map<String, Value>) -> Vec<FieldError> {
        module_part(raw, self.module)
            .map(|v| (self.errors)(v, &format!("draft.modules.{}", self.module)))
            // saturate: a module without a part in the draft has no errors of it
            .unwrap_or_default()
    }
}

impl SetupDraft {
    /// The part of module `code` read as its type ([`SetupPart`]): `None` if absent. The errors are
    /// those of the draft check (1001, `draft.modules.<code>.…`).
    pub fn module_as<T: crate::usecase::ParsedObject>(&self, code: &str) -> Result<Option<T>> {
        self.module(code)
            .map(|v| crate::usecase::read_object::<T>(v, &format!("draft.modules.{code}")))
            .transpose()
    }

    /// A top-level part of the draft (`"balances"`, `"policy"`, …).
    pub fn part(&self, key: &str) -> Option<&Value> {
        self.raw.get(key).filter(|v| !v.is_null())
    }

    /// A module's part of the draft (`draft.modules.<code>`).
    pub fn module(&self, code: &str) -> Option<&Value> {
        module_part(&self.raw, code)
    }

    /// A profile flag of the organization card (`profile.<name>`, then `organization.<name>`),
    /// `default` if blank in both. A value that is not a flag is an error naming the field by its
    /// label; it does not fall through to the next part or the default.
    pub fn flag<T: ?Sized>(
        &self,
        field: crate::typed::FieldId<T, impl Sized>,
        default: bool,
    ) -> crate::error::Result<bool> {
        for part in ["profile", "organization"] {
            let v = self.part(part).and_then(|p| p.get(field.name()));
            if let Some(b) = crate::fields::value::boolean(field.name(), field.label(), v)? {
                return Ok(b);
            }
        }
        Ok(default)
    }

    pub fn is_fop(&self) -> bool {
        self.kind == "FOP"
    }
}

/// The single tax rate of the 3rd group held by a draft part ([`SetupStep::rate3`]), with its field
/// path for the rejections from the profile rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftRate {
    /// The code of the rate (`WITH_VAT`, `WITHOUT_VAT`; the accounting reads it as its rate of
    /// the 3rd group).
    pub code: &'static str,
    /// The path of the field (`draft.modules.fop.singleTaxRate`).
    pub path: String,
}

/// The VAT registration date held by a draft part ([`SetupStep::vat_registration`]), with its field
/// path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftDate {
    pub date: NaiveDate,
    /// The path of the field (`draft.modules.vat.registrationDate`).
    pub path: String,
}

/// An object created by `org.create`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetupCreated {
    /// `catalog`, `document` or `account`.
    pub kind: String,
    /// Catalog or document type code (`account` for a sub-account).
    #[serde(rename = "type")]
    pub object_type: String,
    /// Id (catalog item, document) or account code.
    pub id: String,
    pub name: String,
}

/// A value the steps computed for a draft field left blank, such as the hryvnias of an amount in a
/// currency at the НБУ rate or the VAT of an advance. The wizard shows it under the field, so the
/// client needs no rule of its own to compute it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct SetupDerived {
    /// The path of the field (`draft.balances.cash[1].amount`).
    pub field: String,
    pub value: Amount,
    /// How it was computed: «за курсом НБУ 41,8500 грн за 1 USD на 30.11.2026».
    pub note: String,
}

/// Rows of the «Введення залишків» document collected by the steps (tables of
/// `opening_balance`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OpeningRows {
    pub accounts: Vec<OpeningRow>,
    pub stock: Vec<OpeningRow>,
    pub settlements: Vec<OpeningRow>,
    pub cash: Vec<OpeningRow>,
}

/// A row of the opening document with the row of the draft it was made of.
#[derive(Debug, Clone, PartialEq)]
pub struct OpeningRow {
    pub row: Row,
    pub from: DraftPlace,
}

/// A row of the draft behind a row of the opening document: an error of the document is reported
/// there, where the accountant entered the value.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftPlace {
    /// `draft.balances.customers[0]`.
    pub path: String,
    /// «Покупці, рядок 1».
    pub label: String,
    /// The fields of the draft row whose names differ from those of the document row (`(document,
    /// draft)`).
    pub fields: &'static [(&'static str, &'static str)],
}

impl DraftPlace {
    /// The path of the draft behind the field `field` of the document row.
    fn at(&self, field: &str) -> String {
        let renamed = self.fields.iter().find(|(document, _)| *document == field);
        match renamed {
            Some((_, draft)) => format!("{}.{draft}", self.path),
            None => format!("{}.{field}", self.path),
        }
    }

    /// The error `e` of the field `field` of the document row, at the field of the draft. The row
    /// the text names («Грошові кошти, рядок 1: …») is that of the draft.
    fn error(&self, row_mark: &str, field: &str, e: FieldError) -> FieldError {
        let text = match e.message.split_once(row_mark) {
            Some((_, text)) => format!("{}: {text}", self.label),
            None => e.message,
        };
        FieldError::new(self.at(field), text)
    }
}

impl OpeningRows {
    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty()
            && self.stock.is_empty()
            && self.settlements.is_empty()
            && self.cash.is_empty()
    }
}

/// The error of the opening document made of `tables` (`(table, places of its rows)`) as an error
/// of the draft; what names no row of the draft goes under `opening`.
pub(crate) fn opening_error(tables: &[(&str, Vec<DraftPlace>)], e: Error) -> Error {
    let Error::Validation { messages } = e else {
        return e;
    };
    Error::Validation {
        messages: messages
            .into_iter()
            .map(|m| match place_of(tables, &m.field) {
                Some((place, index, field)) => {
                    let row_mark = format!(", рядок {}: ", index + 1);
                    place.error(&row_mark, &field, m)
                }
                None if m.field.is_empty() => FieldError::new("opening", m.message),
                None => FieldError::new(format!("opening.{}", m.field), m.message),
            })
            .collect(),
    }
}

/// The place behind the document path `cash[0].amount`: the row of the draft, the index and the
/// field of the document row.
fn place_of<'a>(
    tables: &'a [(&str, Vec<DraftPlace>)],
    path: &str,
) -> Option<(&'a DraftPlace, usize, String)> {
    tables.iter().find_map(|(table, places)| {
        places.iter().enumerate().find_map(|(index, place)| {
            let field = path.strip_prefix(&format!("{table}[{index}]."))?;
            Some((place, index, field.to_string()))
        })
    })
}

/// State shared by the steps of one `org.create` call.
#[derive(Debug, Clone, Default)]
pub struct SetupState {
    /// The created organization (set by the `organization` step, order 10).
    pub org: Option<Id>,
    pub created: Vec<SetupCreated>,
    /// Documents created (and posted) by the steps.
    pub documents: Vec<Id>,
    /// Warnings for the summary page and for «Головне» (do not block anything): notices of
    /// catalogues only ([`SetupState::notice`]).
    pub warnings: crate::notice::Notices,
    /// Named objects for later steps: `cashDesk`, `warehouse`, `bank:<IBAN>`,
    /// `bank:<IBAN>:<currency>` (a bank account is an IBAN and currency pair: an opening balance
    /// row with the text of an IBAN takes the account in the row's currency), `bank#<n>`,
    /// `counterparty:<name>`, `contract:<counterparty>:<kind>`, `item:<name>`.
    pub refs: BTreeMap<String, Id>,
    /// Rows of the opening document, posted by the `opening_balance` step (order 70).
    pub opening: OpeningRows,
    /// Totals of the opening document: debit balances, credit balances, difference.
    pub balance: Option<(Amount, Amount, Amount)>,
    /// The account to which a module closes the difference of the draft's opening balances
    /// ([`SetupStep::close_opening_difference`], `401` for a ФОП): 00 cannot stay unbalanced, so
    /// the control of 00 does not apply to the draft.
    pub balance_closed_to: Option<&'static str>,
    /// The values computed for the fields left blank ([`SetupDerived`]).
    pub derived: Vec<SetupDerived>,
}

impl SetupState {
    /// The organization or an internal error (for steps that run after order 10).
    pub fn org(&self) -> Result<Id> {
        self.org
            .ok_or_else(|| Error::internal("крок майстра виконано до створення організації"))
    }

    pub(crate) fn record(&mut self, kind: &str, object_type: &str, id: impl ToString, name: &str) {
        self.created.push(SetupCreated {
            kind: kind.to_string(),
            object_type: object_type.to_string(),
            id: id.to_string(),
            name: name.to_string(),
        });
    }

    /// Records the value computed for a field left blank ([`SetupDerived`]).
    pub fn derive(&mut self, field: impl Into<String>, value: Amount, note: impl Into<String>) {
        self.derived.push(SetupDerived {
            field: field.into(),
            value,
            note: note.into(),
        });
    }

    /// Adds a catalogue notice to the setup warnings, with its code, cause and action. The setup
    /// does not reject the draft because of a warning: a notice that should reject it is an error
    /// of the step (`Error::Validation` with `Notice::into_field_error`).
    pub fn notice(&mut self, n: crate::notice::Notice) {
        self.warnings.put(n);
    }

    /// Forwards warnings already made by a card or policy check. They keep their code, cause and
    /// action; only the path is moved under the draft's `prefix` (`draft.organization`), without
    /// the card's `data.` (`data.koatuu` → `draft.organization.koatuu`). These are not new
    /// warnings: the check that made them owns them.
    pub fn forward(&mut self, prefix: &str, mut ws: crate::notice::Notices) {
        for w in ws.iter_mut() {
            // saturate: a path of the draft itself (not of the card) has no `data.` to strip
            let field = w.field.strip_prefix("data.").unwrap_or(&w.field);
            w.field = format!("{prefix}.{field}");
        }
        self.warnings.append(ws);
    }
}

/// A step of `org.create`. Steps run in `order` inside the call's transaction; an error aborts
/// the whole setup (nothing is created) and is returned to the client with its field paths
/// (prefix them with `draft.…`, e.g. `draft.modules.assets[0].cost`).
///
/// Core steps: 10 organization, 20 policy, 30 bank accounts and cash desk, 40 warehouse,
/// 50 sub-accounts, 60 balances → opening rows, 70 opening document, 90 period lock,
/// 95 preferences.
#[engine_macros::scoped]
pub trait SetupStep: Send + Sync {
    fn code(&self) -> &str;
    fn order(&self) -> u32;
    fn run(&self, ctx: &mut WriteCtx<'_>, draft: &SetupDraft, state: &mut SetupState)
    -> Result<()>;

    /// The draft part the step reads (`draft.modules.<module>`). Its type ([`SetupPart::of`]) gives
    /// the schema that `OrgSetupDraft` publishes under `modules` (no param object without its
    /// schema), the draft check before any step runs, and what the step reads
    /// ([`SetupDraft::module_as`]). `None` (the default) if the step reads no part of its own.
    fn part(&self) -> Option<SetupPart> {
        None
    }

    /// The single tax rate of the 3rd group in the module's part of the draft, read while the draft
    /// is parsed (before any step runs), from the module that asks for the rate. The core checks it
    /// with the rest of the profile by the shared rule (`ProfileRules::check`): the VAT status of
    /// the 3rd group follows the rate (п. 293.3 ПКУ). `None` (the default) if the part holds no
    /// rate (or a wrong one, which its step reports). The first step that has one wins.
    fn rate3(&self, _draft: &Map<String, Value>) -> Option<DraftRate> {
        None
    }

    /// The VAT registration date in the module's part of the draft, read while the draft is parsed.
    /// The core writes it into the first «Податковий статус», the single source of the date
    /// (ст. 183 ПКУ: a payer from the date of the registration). `None` (the default) if the part
    /// holds no date (or a wrong one, which its step reports). The first step that has one wins.
    fn vat_registration(&self, _draft: &Map<String, Value>) -> Option<DraftDate> {
        None
    }

    /// The single tax rate of the 3rd group for the code `rate_code` (`WITH_VAT`) on a date, as the
    /// module that keeps its norm formats it (`"3 %"`). The wizard labels the rate choice with it
    /// (`setup.taxOption.list`; the client holds no statutory rate). `None` (the default) if the
    /// module does not keep the rates. The first step that returns one wins.
    fn rate3_percent(
        &self,
        _ctx: &dyn crate::posting::BoundedReads,
        _rate_code: &str,
        _on: NaiveDate,
    ) -> Result<Option<String>> {
        Ok(None)
    }

    /// How the module closes the difference of the opening balances (the balance left on 00 by the
    /// rows of «Введення залишків») **in the same document**. The opening document step asks for it
    /// before posting: the account the difference goes to and the text of the warning (a second
    /// document with the single entry Дт 00 Кт 401 would be seen neither in «Підсумок» nor in the
    /// journal). `None` (the default) if the module does not close it; the difference then stays on
    /// 00 with a warning. The first step that closes it wins.
    fn close_opening_difference(&self, _draft: &SetupDraft) -> Option<OpeningClose> {
        None
    }

    /// The «Введення залишків» («Залишки на рахунках») rows for a draft «Інші залишки» row
    /// (`draft.balances.accounts[i]`, at path `path`) on an account whose balance the module splits
    /// by its own analytics: for 471, the vacation pay and the ESV on it, by payroll expense item.
    /// The module checks the fields of the parts it asks for (errors at the field `{path}.<field>`)
    /// and returns the rows with their analytics; the core writes them as they are. `None` (the
    /// default) if the account is not the module's: the core then writes the row as the draft has
    /// it. The first step that returns rows wins.
    fn opening_account_rows(
        &self,
        _ctx: &dyn crate::posting::PostingReads,
        _row: &Map<String, Value>,
        _path: &str,
    ) -> Result<Option<Vec<Map<String, Value>>>> {
        Ok(None)
    }

    /// The account under the wizard's «Капітал і інше» whose balance the module enters in parts
    /// ([`SetupStep::opening_account_rows`]): the fields its row asks for and the policy option
    /// that offers it (`setup.balanceTables.get`; the client holds no account or field of a
    /// module). `None` (the default) if the module offers none.
    fn opening_account_offer(&self) -> Option<OpeningAccountOffer> {
        None
    }
}

/// An account of «Інші залишки» a module offers ([`SetupStep::opening_account_offer`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningAccountOffer {
    /// The code of the account (`471`).
    pub account: &'static str,
    /// The fields the account's row asks for besides the balance, as `(key, label)`, e.g.
    /// `("esv", "у т. ч. ЄСВ")`.
    pub fields: Vec<(&'static str, &'static str)>,
    /// The boolean accounting policy option (`<section>.<key>`) that offers the account while it is
    /// on; `None` if it is always offered.
    pub policy_option: Option<String>,
}

/// How a module closes the difference of the opening balances
/// ([`SetupStep::close_opening_difference`]): an «Інші залишки» row on `account`, a credit balance
/// when the debit balances are larger, otherwise a debit one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningClose {
    /// The account of the row (`401`: the own funds of an entrepreneur).
    pub account: &'static str,
    /// What the difference is, in the warning: «власні кошти підприємця».
    pub what: &'static str,
    /// Why it is not an error, in the warning.
    pub why: &'static str,
}
