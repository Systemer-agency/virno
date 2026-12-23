//! Defines [`FieldValue`], a type a field may have: its metadata (the field kind), its lenient
//! reading from JSON (the rules of [`crate::fields::Fields`]) and its JSON when written.

use std::fmt;
use std::marker::PhantomData;

use chrono::NaiveDate;
use kernel::{Amount, Decimal, Id, Period, Price, Qty, Rate};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::fields::value;
use crate::meta::{FieldKind, FieldMeta};
use crate::platform::ledger::accounts::Chart;

use super::refs::{Kind, RefTarget};

/// The type of a structure field (`#[derive(DocFields)]` and the others).
///
/// * [`FieldValue::field_meta`]: the metadata of a field of the type (`Amount` gives
///   `FieldMeta::amount`, `Ref<Counterparty>` a reference to `counterparty`); the attributes of the
///   field refine it (`#[field(hint = …)]`), and `#[field(ctor = text)]` replaces it;
/// * [`FieldValue::read_value`]: the value of the key, `None` when it is blank (missing, `null`, an
///   empty string), an error bound to the key when it is malformed, exactly as the getters of
///   [`crate::fields::Fields`] read it;
/// * [`FieldValue::write_value`]: the JSON the value is stored as, the same as `Fields::put` writes
///   (amounts as strings, references as the UUID);
/// * [`FieldValue::KINDS`]: the metadata kinds a field of the type may have; `ctor = …` of another
///   kind is an error of `App::build` (`ctor = account` on an `Amount`);
/// * [`FieldValue::link`]: the link to a document that a field of the type declares
///   ([`Link<K, T>`](super::Link)); [`FieldValue::BARE_DOC_REF`]: a reference to a document without
///   a link kind, which a document rejects at compile time.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a type of a field",
    label = "a field type: a value of the kernel, `Ref<catalog>`, `Link<kind, document>`, an enum of `FieldEnum`…",
    note = "a field that refers to a document says the kind of the link: `Link<engine::links::<Kind>, …>`"
)]
pub trait FieldValue: Sized + Clone + std::fmt::Debug + PartialEq {
    /// A field of the type is never required, even if it is not an `Option`: a blank one reads as
    /// [`FieldValue::blank`] (`false` for `bool`, as in `Fields::get_bool`).
    const NEVER_REQUIRED: bool = false;

    /// The metadata kinds of a field of the type (the first is that of [`FieldValue::field_meta`]).
    const KINDS: &'static [FieldKind];

    /// A reference to a document without a link kind ([`AnyDocRef`](super::AnyDocRef), a
    /// [`CapRef`](super::CapRef) of a document capability). It may be a field of report parameters,
    /// result rows and register records, but not of a document: `typed_document!` and the
    /// extensions reject it at compile time.
    const BARE_DOC_REF: bool = false;

    /// The link to a document that a field of the type declares (`None` if not a link). The derives
    /// collect it for every field, including those the form does not show (`no_meta`)
    /// ([`FieldSet::links`](super::FieldSet::links)).
    fn link() -> Option<crate::platform::links::LinkSpec> {
        None
    }

    /// The metadata of a field `name` with the label `label`.
    fn field_meta(name: &str, label: &str) -> FieldMeta;

    /// The value of the field `key`; `v` is its JSON, `None` when the key is missing.
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>>;

    /// The value of the field `key` labelled `label`. Errors name the field by its label, as the
    /// accountant sees it in the form («Поле «Рядок податкової накладної»: очікується ціле число»),
    /// not by the key `invoiceLine` ([`labeled`], one rule for every type). A type whose own
    /// message already includes the label (an enum: «Поле «Ставка ПДВ»: недопустиме значення «…»»,
    /// the text of the generic check) overrides this.
    fn read_labeled(key: &str, label: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Self::read_value(key, v).map_err(|e| labeled(e, key, label))
    }

    /// The JSON of the value.
    fn write_value(&self) -> Value;

    /// The value of a blank field that is never required ([`FieldValue::NEVER_REQUIRED`]).
    fn blank() -> Option<Self> {
        None
    }
}

/// Rewrites the error `e` of reading the field `key` so that it names the field by its `label`. A
/// message on the key that names the key (`Поле «invoiceLine»: …`) gets the label instead; a
/// message that names no field (a type's message: «Некоректне число «x» для типу Сума») gets «Поле
/// «label»: » before it. Messages on other paths (the parts of a composite value) and other errors
/// are unchanged.
pub fn labeled(mut e: Error, key: &str, label: &str) -> Error {
    if label.is_empty() || label == key {
        return e;
    }
    if let Error::Validation { messages } = &mut e {
        for m in messages.iter_mut().filter(|m| m.field == key) {
            m.message = labeled_text(&m.message, key, label);
        }
    }
    e
}

fn labeled_text(message: &str, key: &str, label: &str) -> String {
    if let Some(rest) = message.strip_prefix(&format!("Поле «{key}»")) {
        return format!("Поле «{label}»{rest}");
    }
    if message.contains(&format!("«{label}»")) {
        return message.to_string();
    }
    format!("Поле «{label}»: {}", lower_first(message))
}

/// The message after «Поле «…»: »: its first letter in lower case, unless the first word is an
/// abbreviation («ЄДРПОУ», «IBAN»).
fn lower_first(message: &str) -> String {
    let mut chars = message.chars();
    let first = chars.next();
    let rest = chars.as_str();
    match (first, rest.chars().next()) {
        (Some(first), Some(second)) if first.is_uppercase() && !second.is_uppercase() => {
            first.to_lowercase().chain(rest.chars()).collect()
        }
        _ => message.to_string(),
    }
}

macro_rules! number_value {
    ($ty:ty, $ctor:ident, $read:ident, $kind:ident) => {
        impl FieldValue for $ty {
            const KINDS: &'static [FieldKind] = &[FieldKind::$kind];
            fn field_meta(name: &str, label: &str) -> FieldMeta {
                FieldMeta::$ctor(name, label)
            }
            fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
                value::$read(key, v)
            }
            fn write_value(&self) -> Value {
                // saturate: a typed value always serializes (it holds only numbers, dates and
                // strings)
                serde_json::to_value(self).unwrap_or(Value::Null)
            }
        }
    };
}

number_value!(Amount, amount, opt_amount, Amount);
number_value!(Qty, qty, opt_qty, Qty);
number_value!(Price, price, opt_price, Price);
number_value!(Rate, rate, opt_rate, Rate);
number_value!(Decimal, decimal, opt_decimal, Decimal);

impl FieldValue for i64 {
    const KINDS: &'static [FieldKind] = &[FieldKind::Int];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::int(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        value::opt_i64(key, v)
    }
    fn write_value(&self) -> Value {
        Value::from(*self)
    }
}

impl FieldValue for NaiveDate {
    const KINDS: &'static [FieldKind] = &[FieldKind::Date];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::date(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        value::get_date(key, v)
    }
    fn write_value(&self) -> Value {
        // saturate: a typed value always serializes (it holds only numbers, dates and strings)
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

impl FieldValue for Period {
    const KINDS: &'static [FieldKind] = &[FieldKind::Period];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::period(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        value::get_period(key, v)
    }
    fn write_value(&self) -> Value {
        // saturate: a typed value always serializes (it holds only numbers, dates and strings)
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// A boolean: never blank and never required, so a missing one is `false`. It reads the stored
/// forms that [`value::boolean`] reads (`true`, `"так"`, `"0"`…); any other value is an error
/// naming the field, not `false`.
impl FieldValue for bool {
    const NEVER_REQUIRED: bool = true;
    const KINDS: &'static [FieldKind] = &[FieldKind::Bool];

    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::boolean(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        value::boolean(key, key, v)
    }
    fn write_value(&self) -> Value {
        Value::Bool(*self)
    }
    fn blank() -> Option<Self> {
        Some(false)
    }
}

/// Text: a number or a boolean is read as its text, a blank value (spaces only) is `None`
/// ([`crate::fields::Fields::opt_str`]), the text is not trimmed, and an object or a list is an
/// error naming the field ([`value::text`]), not a blank text. The kinds are `String`, `Text`
/// (`ctor = text`) and `Enum` for an open or computed list of values (`ctor = subconto_kind`,
/// values that other modules add, `enum_source`). For a closed list of codes use a
/// `#[derive(FieldEnum)]` enum, for an account [`Account`], for the code of a catalog item
/// [`Code`].
impl FieldValue for String {
    const KINDS: &'static [FieldKind] = &[FieldKind::String, FieldKind::Text, FieldKind::Enum];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::string(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        value::text(key, key, v)
    }
    fn write_value(&self) -> Value {
        Value::String(self.clone())
    }
}

/// Several values of a type: `FieldMeta::multiple` (the quick filter «у списку» of a report builder
/// variant). Stored as a JSON array; a single value is read as a list of one, an empty array as
/// blank.
impl<T: FieldValue> FieldValue for Vec<T> {
    const KINDS: &'static [FieldKind] = T::KINDS;
    const BARE_DOC_REF: bool = T::BARE_DOC_REF;
    fn link() -> Option<crate::platform::links::LinkSpec> {
        T::link()
    }
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        T::field_meta(name, label).multiple()
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Self::read_labeled(key, key, v)
    }
    fn read_labeled(key: &str, label: &str, v: Option<&Value>) -> Result<Option<Self>> {
        let items: Vec<&Value> = match v {
            Some(Value::Array(a)) => a.iter().collect(),
            v if value::is_blank(v) => return Ok(None),
            Some(v) => vec![v],
            None => return Ok(None),
        };
        let mut out = Vec::new();
        for item in items {
            if let Some(x) = T::read_labeled(key, label, Some(item))? {
                out.push(x);
            }
        }
        Ok(if out.is_empty() { None } else { Some(out) })
    }
    fn write_value(&self) -> Value {
        Value::Array(self.iter().map(FieldValue::write_value).collect())
    }
}

/// An account of the chart of accounts (`FieldMeta::account`, a code such as «631» or «3311»). It
/// is not a string, so the compiler tells an account apart from text.
///
/// An account is created in one of three ways, each of which knows that it is in the chart:
/// - a chart constant in code, [`ChartAccount::account`] (`acc::SUPPLIERS.account()`); a number
///   that is not an account of the chart does not compile;
/// - a code from data checked against the chart of the database, [`Account::parse`]: the
///   sub-accounts an organization adds are data, so they are checked at run time;
/// - a code read back from what the engine stored after checking it (the books, a record field that
///   the generic check of an `account` field compared with the chart), crate-internal.
///
/// The code reads as text (`Deref<Target = str>`, `==` with a `&str`): printing it, binding it to
/// SQL and comparing it with another stored code are what a code is for. Ask the chart what an
/// account *is* (a member of a group of the chart): [`ChartAccount::covers`] and the named sets
/// [`AccountSet`] (`acc::MONEY.covers(&e.dr)`), never a literal prefix of the text
/// (`starts_with("30")`; the rule `account-literals` of `cargo xtask check-deps`).
///
/// [`ChartAccount::account`]: crate::accounting::chart::ChartAccount::account
/// [`ChartAccount::covers`]: crate::accounting::chart::ChartAccount::covers
/// [`AccountSet`]: crate::accounting::chart::AccountSet
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct Account(String);

impl Account {
    /// The account of a code, without asking the chart. Use [`Account::parse`] or the chart
    /// constants instead; the rule `disallowed-methods` reports every call outside the chart.
    pub fn new(code: impl Into<String>) -> Self {
        Account(code.into())
    }

    /// The account `code` (trimmed) in the chart of the database. It is rejected if the chart has
    /// no such account (1001, «Рахунок «…» відсутній у плані рахунків»), or if its place in the
    /// chart tree does not match its code: every account whose code is a prefix of the code must be
    /// above it, and the code of every account above it must be a prefix of the code (Інструкція
    /// № 291: a sub-account is numbered after its account, 361 under 36; the sub-account setup
    /// enforces this for those an organization adds). So «is under» follows from the order of the
    /// codes ([`ChartAccount::covers`]), without a second walk of the tree.
    ///
    /// [`ChartAccount::covers`]: crate::accounting::chart::ChartAccount::covers
    pub fn parse(code: &str, chart: &Chart) -> Result<Account> {
        let code = code.trim();
        let mut current = chart.require(code)?;
        while let Some(parent) = current.parent_code.as_deref() {
            if !current.code.starts_with(parent) {
                return Err(Error::validation(format!(
                    "Рахунок «{}»: код не починається з коду рахунку вищого рівня «{parent}»",
                    current.code
                )));
            }
            current = chart.require(parent)?;
        }
        for n in 1..code.len() {
            if let Some(prefix) = code.get(..n)
                && chart.get(prefix).is_some()
                && !chart.is_under(code, prefix)
            {
                return Err(Error::validation(format!(
                    "Рахунок «{code}»: код починається з коду рахунку «{prefix}», але рахунок \
                     не є його субрахунком"
                )));
            }
        }
        Ok(Account(code.to_string()))
    }

    /// The code the engine stored after checking it (the books, a JSON it wrote): read back as
    /// it is, without the chart.
    pub(crate) fn stored(code: impl Into<String>) -> Self {
        Account(code.into())
    }

    /// No account: the missing side of a one-sided entry on an off-balance account
    /// (`GlEntry::debit_only`), and the blank value of an account field that a module writes (the
    /// seed of a card whose key stays blank). Its code is empty.
    pub const NONE: Account = Account(String::new());

    /// The account code.
    pub fn code(&self) -> &str {
        &self.0
    }

    /// The account code.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl fmt::Debug for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Account({})", self.0)
    }
}
impl fmt::Display for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl AsRef<str> for Account {
    fn as_ref(&self) -> &str {
        &self.0
    }
}
impl std::borrow::Borrow<str> for Account {
    fn borrow(&self) -> &str {
        &self.0
    }
}
/// The code as text (read only: an account is not changed in place).
impl std::ops::Deref for Account {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}
/// Takes the code out of the account (for a key or a row of text).
impl From<Account> for String {
    fn from(a: Account) -> String {
        a.0
    }
}
impl PartialEq<str> for Account {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}
impl PartialEq<&str> for Account {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}
impl PartialEq<String> for Account {
    fn eq(&self, other: &String) -> bool {
        &self.0 == other
    }
}
impl PartialEq<Account> for str {
    fn eq(&self, other: &Account) -> bool {
        self == other.0
    }
}
impl PartialEq<Account> for &str {
    fn eq(&self, other: &Account) -> bool {
        *self == other.0
    }
}
impl PartialEq<Account> for String {
    fn eq(&self, other: &Account) -> bool {
        *self == other.0
    }
}
/// Serialized as the code (`"631"`). There is no `Deserialize`: an account read from data is
/// [`Account::parse`]d against the chart (the engine reads back the codes of the stored books
/// itself).
impl serde::Serialize for Account {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}
/// The code as `Fields::opt_str` reads it (`None` if blank), trimmed, because the generic check of
/// an `account` field compares the trimmed code with the chart.
impl FieldValue for Account {
    const KINDS: &'static [FieldKind] = &[FieldKind::Account];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::account(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(value::text(key, key, v)?.map(|s| Account(s.trim().to_string())))
    }
    fn write_value(&self) -> Value {
        Value::String(self.0.clone())
    }
}

/// An account that entries go to, chosen in a field (an accounting policy option: «Дохід від
/// реалізації товарів» 702): an [`Account`] without subaccounts, because entries are posted only to
/// such accounts (Інструкція № 291, розд. I; the posting check, 1006). The field metadata carries
/// the choice condition `$leaf`, so the picker offers only such accounts, and the policy record
/// itself rejects any other (1001), not the first posting that reads it.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
#[repr(transparent)]
pub struct PostingAccount(pub Account);

impl PostingAccount {
    /// The account code.
    pub fn code(&self) -> &str {
        self.0.code()
    }
}

impl FieldValue for PostingAccount {
    const KINDS: &'static [FieldKind] = &[FieldKind::Account];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::posting_account(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(Account::read_value(key, v)?.map(PostingAccount))
    }
    fn write_value(&self) -> Value {
        self.0.write_value()
    }
}

/// The value of a subconto field whose kind follows an account (`ctor = subconto(F.account, 1)`) or
/// a kind field (`ctor = subconto_value(F.kind)`): a catalog item or a document (`Ref`, its id) for
/// a kind with a catalog, a code for a kind without one (a period, a currency). It is read from the
/// stored text (an identifier is a `Ref`, anything else a `Code`) and written back as the same
/// text. The field needs its `ctor`, because the type alone does not know the account; without one,
/// `App::build` reports an error.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum SubcontoValue {
    /// An item of the catalog of the kind (or a document).
    Ref(Id),
    /// A code of a kind without a catalog.
    Code(String),
}

impl SubcontoValue {
    /// The stored text (the id or the code).
    pub fn text(&self) -> String {
        match self {
            SubcontoValue::Ref(id) => id.to_string(),
            SubcontoValue::Code(c) => c.clone(),
        }
    }
    /// The id of an item.
    pub fn id(&self) -> Option<Id> {
        match self {
            SubcontoValue::Ref(id) => Some(*id),
            SubcontoValue::Code(_) => None,
        }
    }
}

impl FieldValue for SubcontoValue {
    const KINDS: &'static [FieldKind] = &[FieldKind::Ref];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        let mut f = FieldMeta::new(name, label, FieldKind::Ref);
        f.typed.problem(format!(
            "the subconto field `{name}` needs its `ctor`: `subconto(F.account, i)` or `subconto_value(F.kind)`"
        ));
        f
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(value::text(key, key, v)?.map(|s| match Id::parse(&s) {
            Ok(id) => SubcontoValue::Ref(id),
            Err(_) => SubcontoValue::Code(s),
        }))
    }
    fn write_value(&self) -> Value {
        Value::String(self.text())
    }
}

/// The code of an item of the catalog `K`, kept as text (`FieldMeta::code_of`: a timesheet letter
/// code «Р», «ВЧ» from `hr.time_code`). The client offers the catalog picker and writes the code of
/// the chosen item, not its id, so no data migration is needed.
#[repr(transparent)]
pub struct Code<K: ?Sized> {
    code: String,
    _k: PhantomData<fn() -> K>,
}

impl<K: ?Sized> Code<K> {
    pub fn new(code: impl Into<String>) -> Self {
        Code {
            code: code.into(),
            _k: PhantomData,
        }
    }
    pub fn code(&self) -> &str {
        &self.code
    }
}
impl<K: ?Sized> Clone for Code<K> {
    fn clone(&self) -> Self {
        Code::new(self.code.clone())
    }
}
impl<K: ?Sized> PartialEq for Code<K> {
    fn eq(&self, other: &Self) -> bool {
        self.code == other.code
    }
}
impl<K: ?Sized> Eq for Code<K> {}
impl<K: ?Sized> std::hash::Hash for Code<K> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.code.hash(state);
    }
}
impl<K: ?Sized> fmt::Debug for Code<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Code({})", self.code)
    }
}
impl<K: ?Sized> fmt::Display for Code<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code)
    }
}

/// `FieldMeta::string(…).code_of(K::CODE)`: a catalog kind only.
impl<K: Kind> FieldValue for Code<K> {
    const KINDS: &'static [FieldKind] = &[FieldKind::String];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        let mut f = FieldMeta::string(name, label).code_of(K::CODE);
        f.typed.marker::<K>();
        if K::TARGET != RefTarget::Catalog {
            f.typed.problem(format!(
                "the field `{name}` is a code of `{}`, a document type: a code is of a catalog",
                K::CODE
            ));
        }
        f
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(value::text(key, key, v)?.map(Code::new))
    }
    fn write_value(&self) -> Value {
        Value::String(self.code.clone())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn values_read_as_the_getters_of_fields() {
        assert_eq!(
            Amount::read_value("a", Some(&json!("12,5"))).unwrap(),
            Some("12.50".parse().unwrap())
        );
        assert_eq!(Amount::read_value("a", Some(&json!(""))).unwrap(), None);
        assert_eq!(Amount::read_value("a", None).unwrap(), None);
        assert_eq!(
            Amount::read_value("a", Some(&json!(true)))
                .unwrap_err()
                .to_string(),
            "Поле «a»: очікується число"
        );
        assert_eq!(
            bool::read_value("b", Some(&json!("так"))).unwrap(),
            Some(true)
        );
        assert_eq!(bool::read_value("b", Some(&json!(0))).unwrap(), Some(false));
        assert_eq!(bool::read_value("b", None).unwrap(), None);
        assert_eq!(
            String::read_value("s", Some(&json!(5))).unwrap(),
            Some("5".into())
        );
        assert_eq!(String::read_value("s", Some(&json!("  "))).unwrap(), None);
        assert_eq!(
            String::read_value("s", Some(&json!(" x "))).unwrap(),
            Some(" x ".into())
        );
        assert_eq!(i64::read_value("i", Some(&json!("7"))).unwrap(), Some(7));
        assert_eq!(
            NaiveDate::read_value("d", Some(&json!("2026-03-01"))).unwrap(),
            NaiveDate::from_ymd_opt(2026, 3, 1)
        );
    }

    /// A stored value of another shape must be an error naming the field, not `false` or a blank
    /// text: otherwise a damaged «ризиковий» flag read as «ні» would register a tax invoice that
    /// must be stopped, and an object in `fullName` would give an XML without the name.
    #[test]
    fn a_boolean_and_a_text_of_another_shape_are_errors() {
        for (v, b) in [
            (json!(true), true),
            (json!(false), false),
            (json!("true"), true),
            (json!(" Так "), true),
            (json!("ні"), false),
            (json!("FALSE"), false),
            (json!("0"), false),
            (json!(1), true),
            (json!(0), false),
        ] {
            assert_eq!(bool::read_value("b", Some(&v)).unwrap(), Some(b), "{v}");
        }
        for v in [json!(null), json!(""), json!("  ")] {
            assert_eq!(bool::read_value("b", Some(&v)).unwrap(), None, "{v}");
        }
        assert_eq!(
            bool::read_labeled("risky", "Ризиковий платник", Some(&json!("зламано")))
                .unwrap_err()
                .to_string(),
            "Поле «Ризиковий платник»: очікується «так» або «ні», а не «зламано»"
        );
        for v in [json!(2), json!(0.5), json!([]), json!({"a": 1})] {
            assert!(bool::read_value("b", Some(&v)).is_err(), "{v}");
        }
        assert_eq!(
            String::read_labeled("fullName", "Повна назва", Some(&json!({"a": 1})))
                .unwrap_err()
                .to_string(),
            "Поле «Повна назва»: очікується текст, а не об'єкт"
        );
        assert!(String::read_value("s", Some(&json!(["x"]))).is_err());
        assert!(Account::read_value("a", Some(&json!({}))).is_err());
        assert!(kernel::Edrpou::read_value("e", Some(&json!({}))).is_err());
        assert!(Period::read_value("p", Some(&json!([]))).is_err());
        // The shapes that text is read from keep working.
        assert_eq!(
            String::read_value("s", Some(&json!(true))).unwrap(),
            Some("true".into())
        );
    }

    /// For every kind the strict readers serve, a missing or blank value (no key, `null`, `""`,
    /// spaces) must be «не заповнено» (`None`, not an error), and a value of another shape (an
    /// object, a list) must be an error naming the field, not a blank one.
    #[test]
    fn a_blank_value_is_none_and_a_damaged_one_an_error_for_every_kind() {
        use crate::accounting::catalogs::{CountryCatalog, ItemKind};
        fn kind<T: FieldValue>(name: &str) {
            for v in [None, Some(json!(null)), Some(json!("")), Some(json!("  "))] {
                assert_eq!(
                    T::read_labeled("k", "Поле картки", v.as_ref()).unwrap(),
                    None,
                    "{name}: {v:?}"
                );
            }
            for v in [json!({"a": 1}), json!(["x"])] {
                let err = T::read_labeled("k", "Поле картки", Some(&v))
                    .unwrap_err()
                    .to_string();
                assert!(err.starts_with("Поле «Поле картки»: "), "{name}: {err}");
            }
        }
        kind::<bool>("bool");
        kind::<String>("String");
        kind::<Account>("Account");
        kind::<PostingAccount>("PostingAccount");
        kind::<SubcontoValue>("SubcontoValue");
        kind::<Code<CountryCatalog>>("Code");
        kind::<ItemKind>("FieldEnum");
        kind::<Period>("Period");
        kind::<kernel::Edrpou>("Edrpou");
        kind::<kernel::Currency>("Currency");
    }

    /// The error of a value names the field by its label, not its key.
    #[test]
    fn the_error_of_a_value_names_the_label() {
        assert_eq!(
            i64::read_labeled("invoiceLine", "Рядок ПН", Some(&json!("x")))
                .unwrap_err()
                .to_string(),
            "Поле «Рядок ПН»: очікується ціле число"
        );
        assert_eq!(
            Amount::read_labeled("total", "Усього", Some(&json!("зламано")))
                .unwrap_err()
                .to_string(),
            "Поле «Усього»: некоректне число «зламано» для типу Сума"
        );
        // A field without its own label keeps the message with its key.
        assert_eq!(
            i64::read_labeled("n", "n", Some(&json!("x")))
                .unwrap_err()
                .to_string(),
            "Поле «n»: очікується ціле число"
        );
        // An abbreviation at the start keeps its letters.
        assert_eq!(
            labeled_text("ЄДРПОУ має 8 цифр", "edrpou", "Код"),
            "Поле «Код»: ЄДРПОУ має 8 цифр"
        );
    }

    #[test]
    fn values_are_written_as_put_writes_them() {
        let a: Amount = "10.5".parse().unwrap();
        assert_eq!(a.write_value(), json!("10.50"));
        assert_eq!(true.write_value(), json!(true));
        assert_eq!(
            NaiveDate::from_ymd_opt(2026, 3, 1).unwrap().write_value(),
            json!("2026-03-01")
        );
        assert_eq!(7i64.write_value(), json!(7));
    }
}
