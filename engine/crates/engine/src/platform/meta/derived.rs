//! Derived fields: values that the program derives from other fields of the same form (the VAT rate
//! of a row from its item and the status of the seller, the expense account of an employee from the
//! division, the kind, currency and VAT mode of a contract from its counterparty) **until the
//! accountant changes them by hand**. One mechanism for documents and catalog cards, declared in
//! the metadata ([`crate::meta::FieldMeta::derived`]) and applied only by the server; the client
//! has no filling rules of its own.
//!
//! * **The declaration**: [`Derive`] holds the code of a rule that a higher layer registers
//!   ([`crate::app::AppBuilder::derive_rule`]) and the form fields that it reads (`from`: a field
//!   of the same row, else of the header / the card). A change of one of them re-derives the field
//!   ([`crate::choice`] links); every recalculation re-derives it too (a source outside the form
//!   changed: the card of the seller, the date), so a value that is not manual is always the
//!   derived one.
//! * **The manual mark**: the key [`MANUAL`] of the map that holds the field (the header, a row,
//!   the data of a card) lists the derived fields of that map that the accountant set by hand (a
//!   `doc.recalculate {changed}` / `choice.links.calculate {changed}` that names the field). A
//!   manual value is never re-derived; clearing the field removes the mark and derives it again
//!   («повернути типове»).
//! * **The server decides what was typed**, by the stamp of what it derived, not by what the client
//!   says: every map that holds derived fields keeps [`DERIVED`], `{field: value}`, the value the
//!   rule gave last. An unmarked value equal to its stamp is untouched and follows the rule (a
//!   source changed: the card of the supplier was corrected; the item of the row was changed
//!   through the API; the kind of the financial contract after the template gave «З покупцем»). A
//!   value that differs from its stamp, or, without a stamp, from the derived one (a save through
//!   the API, an accounting scenario, an import, a version stored before the rule existed), was
//!   typed and becomes manual. So `doc.new` → the API sets a field → `doc.save` keeps it, with or
//!   without `changed`; `changed` of the form is a hint that sets the mark immediately. A blank
//!   value removes the mark and is derived.
//! * **What a rule answers**: [`Derived`], not an optional value, because «no value» has two
//!   meanings and a rule says which one it means ([`or_gone`], [`or_undecided`], [`offers`] at its
//!   registration). A field of a written document is not emptied or changed because a card has
//!   changed since: what a rule takes from today's cards for a new form (the price of an item, the
//!   only bank account) is an offer, and the written form keeps the one it took while its own
//!   sources stay the same.
//! * **No default**: a derived field has no `default_value` (its value comes from derivation, not
//!   from a constant that would make the field «not blank» and hide it from the rule, such as the
//!   rate 20 of a row of a tax invoice), it is not `readOnly` (the accountant may change it) and
//!   has no `fillFrom` (one mechanism per field): [`derive_errors`] stops the build.
//! * **Only the declaration writes it**: a recalculation of a type (`DocumentType::fill`,
//!   `CatalogType::fill`) that changes a derived field without the manual mark is an error
//!   ([`guard_unchanged`]). A module that copies a value of a base on purpose uses
//!   [`set_manual_value`], which marks it.
//! * **A part of a composite value**: with [`Derive::part`] (`FieldMeta::derived_part`) the rule
//!   derives one part (`account`, `analytics.<kind>` of a cost address) and the accountant types
//!   the others: the wage account from the division with the item typed, or the item «Амортизація»
//!   of a fixed asset with the account typed. The mark and the stamp belong to the part
//!   (`manualFields: ["expense.account"]`, `derivedValues: {"expense.account": "23"}`), while the
//!   value written is the whole field with the part set, so typing another part does not make the
//!   field manual.

use std::sync::Arc;

use chrono::NaiveDate;
use indexmap::IndexMap;
use kernel::Id;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::fields::Row;
use crate::meta::{FieldMeta, TableMeta};

/// The key of a map (header, row, card data) that lists its derived fields set by hand.
pub const MANUAL: &str = "manualFields";

/// The key in a map that holds the stamps of its derived fields: `{field: value}`, the value the
/// rule gave last (see the module docs).
pub const DERIVED: &str = "derivedValues";

/// The value the rule gave last to the field of the map.
fn stamp<'m>(map: &'m Row, field: &str) -> Option<&'m Value> {
    map.get(DERIVED)
        .and_then(Value::as_object)
        .and_then(|o| o.get(field))
}

/// Stamps the value that the rule gave the field (`None` removes the stamp).
fn set_stamp(map: &mut Row, field: &str, value: Option<&Value>) {
    let mut o = map
        .get(DERIVED)
        .and_then(Value::as_object)
        .cloned()
        // saturate: a map without stamps has none yet
        .unwrap_or_default();
    match value {
        Some(v) => {
            o.insert(field.to_string(), v.clone());
        }
        None => {
            o.remove(field);
        }
    }
    if o.is_empty() {
        map.remove(DERIVED);
    } else {
        map.insert(DERIVED.to_string(), Value::Object(o));
    }
}

/// Writes the derived value of the rule into the slot of `f`: the value and its stamp, without a
/// manual mark.
pub(crate) fn write_derived(map: &mut Row, f: &FieldMeta, value: Value) {
    let key = mark_key(f);
    set_stamp(map, &key, Some(&value));
    put_slot(map, f, Some(value));
    set_manual(map, &key, false);
}

/// The declaration of a derived field ([`crate::meta::FieldMeta::derived`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Derive {
    /// The code of the rule ([`crate::app::AppBuilder::derive_rule`]).
    pub rule: String,
    /// The form fields that the rule reads: a change of any of them re-derives the field. A name
    /// refers to a field of the same row first, else of the header (or the card).
    pub from: Vec<String>,
    /// The module that made a field of a card type of another layer derived
    /// ([`crate::ModuleBuilder::derive_field`]: the code of the position from the profession of the
    /// classifier of payroll); `None` if the type declares it itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// The part of a composite value that the rule derives (`account`, `analytics.<kind>` of a cost
    /// address; dots separate the keys inside); the other parts are typed. `None`: the whole value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
}

/// The key of the mark and stamp of the derived field `f`: its name, or `name.part` if it has a
/// part (see the module docs).
pub fn mark_key(f: &FieldMeta) -> String {
    match f.derive.as_ref().and_then(|d| d.part.as_deref()) {
        Some(part) => format!("{}.{part}", f.name),
        None => f.name.clone(),
    }
}

fn part_of(f: &FieldMeta) -> Option<&str> {
    f.derive.as_ref().and_then(|d| d.part.as_deref())
}

/// The non-blank value in the derived slot of `f` in the map (the field or its part).
pub(crate) fn slot_value<'m>(map: &'m Row, f: &FieldMeta) -> Option<&'m Value> {
    let v = map.get(&f.name)?;
    let v = match part_of(f) {
        None => v,
        Some(part) => part.split('.').try_fold(v, |v, k| v.get(k))?,
    };
    Some(v).filter(|v| !blank(v))
}

/// Writes `value` into the slot of `f` (`None` removes the part): the whole field, or the field
/// with that part set (the other parts stay).
fn put_slot(map: &mut Row, f: &FieldMeta, value: Option<Value>) {
    let Some(part) = part_of(f) else {
        match value {
            Some(v) => {
                map.insert(f.name.clone(), v);
            }
            None => {
                map.remove(&f.name);
                map.remove(&format!("{}$", f.name));
            }
        }
        return;
    };
    let mut whole = match map.get(&f.name) {
        Some(Value::Object(o)) => o.clone(),
        // saturate: a blank or malformed composite gets only the part (its check reports a
        // malformed one)
        _ => serde_json::Map::new(),
    };
    let keys: Vec<&str> = part.split('.').collect();
    let mut at = &mut whole;
    for k in &keys[..keys.len() - 1] {
        let next = at
            .entry(k.to_string())
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        if !next.is_object() {
            *next = Value::Object(serde_json::Map::new());
        }
        // The entry was made an object above.
        let Value::Object(o) = next else { return };
        at = o;
    }
    let last = keys[keys.len() - 1];
    match value {
        Some(v) => {
            at.insert(last.to_string(), v);
        }
        None => {
            at.remove(last);
        }
    }
    map.remove(&format!("{}$", f.name));
    map.insert(f.name.clone(), Value::Object(whole));
}

/// A field of a card type of another layer a module made derived
/// ([`crate::ModuleBuilder::derive_field`]), applied by `App::build` to the metadata of the type.
#[derive(Debug, Clone)]
pub(crate) struct DeriveField {
    pub catalog: &'static str,
    pub field: &'static str,
    pub derive: Derive,
}

/// Adds to the metadata a derivation that a module declared for a field of a card type of another
/// layer (`fields` are those of the type, `None` if there is no such type). This is the only place
/// where a field says that it is derived and by whose rule. A field of an unknown type, an unknown
/// field and a field that already has a rule (of its type or of another module) are errors of
/// `build`; the lint of the derived fields then checks the rule, the sources and that the field has
/// no default.
pub(crate) fn apply_derive_field(
    fields: Option<&mut Vec<FieldMeta>>,
    d: &DeriveField,
    errors: &mut Vec<String>,
) {
    // saturate: a rule of the core names no module
    let module = d.derive.module.as_deref().unwrap_or_default();
    let Some(fields) = fields else {
        errors.push(format!(
            "module `{module}`: derived field `{}` of unknown catalog `{}`",
            d.field, d.catalog
        ));
        return;
    };
    let Some(f) = fields.iter_mut().find(|f| f.name == d.field) else {
        errors.push(format!(
            "module `{module}`: catalog `{}` has no field `{}` to derive",
            d.catalog, d.field
        ));
        return;
    };
    if let Some(had) = &f.derive {
        let by = match &had.module {
            Some(m) => format!("module `{m}`"),
            None => "the type".to_string(),
        };
        errors.push(format!(
            "catalog `{}`, field `{}`: derived by two rules — `{}` ({by}) and `{}` (module `{module}`)",
            d.catalog, d.field, had.rule, d.derive.rule
        ));
        return;
    }
    f.derive = Some(d.derive.clone());
}

/// What a rule of a derived field reads: the form around the field.
#[derive(Debug, Clone, Copy)]
pub struct DeriveScope<'a> {
    /// The code of the document type or of the catalog type of the form.
    pub form: &'a str,
    /// The id of the document or the card (`None` if it is a new one with no id yet). A rule that
    /// reads the books leaves out the records of the form itself.
    pub id: Option<Id>,
    /// The organization of the form (of a document or an `orgScoped` card).
    pub org: Option<Id>,
    /// The date of the form (of a document; for a card, today).
    pub date: Option<NaiveDate>,
    /// The header of a document, the data of a card.
    pub header: &'a Row,
    /// The field row, when the field is a column of a table part.
    pub row: Option<&'a Row>,
    /// The index of [`Self::row`] in its table part (`None` for a header field, or if the caller
    /// does not know it). A rule uses it to match the row against the other rows (an adjustment row
    /// to the first free row of its sale).
    pub row_index: Option<usize>,
    /// The table part of [`Self::row`] (`None` for a header field).
    pub table: Option<&'a str>,
    /// The document that the form is entered «на підставі» of, for a rule that follows the base
    /// (the receipt of a customs declaration). `None` if there is none, for a card, or if the
    /// caller does not know it.
    pub based_on: Option<Id>,
    /// The code of the card, for a rule that gives a card its typical attributes by its code.
    /// `None` for a document, or for a new card whose code is not known yet.
    pub code: Option<&'a str>,
    /// The table parts of the form (a document; the tables of a card) as they are before the field
    /// is derived, for a rule that reads other rows (a shortage row of the document, the products
    /// that a waste row follows). `None` if the caller has none to give.
    pub tables: Option<&'a IndexMap<String, Vec<Row>>>,
    /// The name of the derived field.
    pub field: &'a str,
}

impl<'a> DeriveScope<'a> {
    /// The value of a field of the form: of the row first, then of the header.
    pub fn get(&self, field: &str) -> Option<&'a Value> {
        self.row
            .and_then(|r| r.get(field))
            .or_else(|| self.header.get(field))
            .filter(|v| !blank(v))
    }

    /// The value of the field `field` of the form ([`Self::get`] by its typed identifier).
    pub fn value<T: ?Sized, O>(&self, field: crate::typed::FieldId<T, O>) -> Option<&'a Value> {
        self.get(field.name())
    }

    /// The rows of the table part `table` of the form (`None` if the caller gave no tables or the
    /// form has no such table).
    pub fn rows<R: ?Sized, O>(&self, table: crate::typed::TableId<R, O>) -> Option<&'a Vec<Row>> {
        self.tables.and_then(|t| t.get(table.name()))
    }

    /// Whether the derived field is `field`.
    pub fn is<T: ?Sized, O>(&self, field: crate::typed::FieldId<T, O>) -> bool {
        self.field == field.name()
    }

    /// The id of the object chosen in the reference field `field` of the form.
    pub fn id(&self, field: &str) -> Option<Id> {
        self.get(field)
            .and_then(Value::as_str)
            // saturate: a value that is not an id names no object
            .and_then(|s| s.parse().ok())
    }
}

/// What the rule of a derived field returns for the form around it. It determines what happens to a
/// value that the rule gave before and nobody has touched since; a value typed by hand stays in
/// every case.
#[derive(Debug, Clone, PartialEq)]
pub enum Derived {
    /// The field's value: the field follows it on every recalculation.
    Value(Value),
    /// The value that today's cards offer a new form (the price of an item, the first warehouse): a
    /// stored form with the same sources ([`Derive::from`]) keeps the value it took.
    Offer(Value),
    /// Today's cards give no value (several bank accounts fit, the item card no longer has a
    /// price): a stored form with the same sources keeps the value it took; otherwise the value
    /// belongs to other sources and is removed.
    Undecided,
    /// The form itself no longer gives any ground for a value (the reason for the over-norm is not
    /// the driver, the buyer of a contract is a nonresident), so the value is removed.
    Gone,
}

impl Derived {
    /// The value to fill the field with, if the rule has one.
    pub(crate) fn into_value(self) -> Option<Value> {
        match self {
            Self::Value(v) | Self::Offer(v) => Some(v),
            Self::Undecided | Self::Gone => None,
        }
    }
}

/// The rule of a derived field.
pub type DeriveFn = Arc<dyn Fn(&ReadCtx<'_>, &DeriveScope<'_>) -> Result<Derived> + Send + Sync>;

/// The forced value of a derived field ([`DeriveForces`]); `None` if the ordinary rule applies.
pub type ForceFn =
    Arc<dyn Fn(&ReadCtx<'_>, &DeriveScope<'_>) -> Result<Option<Value>> + Send + Sync>;

/// A rule whose `None` means [`Derived::Gone`]: the ground of the value is in the form.
pub fn or_gone(
    f: impl Fn(&ReadCtx<'_>, &DeriveScope<'_>) -> Result<Option<Value>> + Send + Sync + 'static,
) -> DeriveFn {
    Arc::new(move |ctx: &ReadCtx<'_>, s: &DeriveScope<'_>| {
        Ok(match f(ctx, s)? {
            Some(v) => Derived::Value(v),
            None => Derived::Gone,
        })
    })
}

/// A rule whose `None` means [`Derived::Undecided`]: the value is read from the cards, and a stored
/// form does not lose what they lack today.
pub fn or_undecided(
    f: impl Fn(&ReadCtx<'_>, &DeriveScope<'_>) -> Result<Option<Value>> + Send + Sync + 'static,
) -> DeriveFn {
    Arc::new(move |ctx: &ReadCtx<'_>, s: &DeriveScope<'_>| {
        Ok(match f(ctx, s)? {
            Some(v) => Derived::Value(v),
            None => Derived::Undecided,
        })
    })
}

/// A rule that offers a new form today's value ([`Derived::Offer`], or [`Derived::Undecided`] if
/// there is none): a stored form keeps the one it took.
pub fn offers(
    f: impl Fn(&ReadCtx<'_>, &DeriveScope<'_>) -> Result<Option<Value>> + Send + Sync + 'static,
) -> DeriveFn {
    Arc::new(move |ctx: &ReadCtx<'_>, s: &DeriveScope<'_>| {
        Ok(match f(ctx, s)? {
            Some(v) => Derived::Offer(v),
            None => Derived::Undecided,
        })
    })
}

/// The rules of the derived fields, by code (`AppBuilder::derive_rule`).
#[derive(Default)]
pub(crate) struct DeriveRules(pub(crate) IndexMap<&'static str, DeriveFn>);

/// The forced values of derived fields, by the code of their rule (`derive_force`): a value that
/// the law sets regardless of what the accountant typed (the zero rate for exported goods,
/// пп. 195.1.1 ПКУ; «Без ПДВ» of a seller who is not a VAT payer, ст. 180, п. 201.1 ПКУ). Asked
/// before the rule: a value removes the manual mark; `None` means the ordinary rule applies (a
/// stamped forced value then follows it, so the row returns to the rate of its item once the reason
/// is gone).
#[derive(Default)]
pub(crate) struct DeriveForces(pub(crate) IndexMap<&'static str, ForceFn>);

/// The forced value of the field in the scope, if its rule has one.
pub(crate) fn forced_value(
    ctx: &ReadCtx<'_>,
    f: &FieldMeta,
    scope: &DeriveScope<'_>,
) -> Result<Option<Value>> {
    let Some(d) = &f.derive else {
        return Ok(None);
    };
    match ctx
        .app()
        .slot::<DeriveForces>()
        .and_then(|r| r.0.get(d.rule.as_str()))
    {
        Some(force) => force(ctx, scope),
        None => Ok(None),
    }
}

/// The cost address that a rule derives (`derived`), plus the analytics that the accountant added
/// to the address the field holds (`current`) and that the derived one does not name and the rule
/// does not own (`own`: the kinds the rule decides, an expense item of the reason). So a division
/// typed next to the account and the item of the reason stays when the reason changes.
pub fn with_added_analytics(mut derived: Value, current: Option<&Value>, own: &[&str]) -> Value {
    let key = crate::meta::ADDRESS_ANALYTICS;
    let Some(added) = current.and_then(|c| c.get(key)).and_then(Value::as_object) else {
        return derived;
    };
    let Some(address) = derived.as_object_mut() else {
        return derived;
    };
    let analytics = address
        .entry(key.to_string())
        .or_insert_with(|| Value::Object(serde_json::Map::new()));
    if let Some(analytics) = analytics.as_object_mut() {
        for (kind, value) in added {
            if !own.contains(&kind.as_str()) && !blank(value) && !analytics.contains_key(kind) {
                analytics.insert(kind.clone(), value.clone());
            }
        }
    }
    derived
}

/// The forced value of a derived cost address (`derive_force`). An address that the accountant gave
/// without its account and without the analytics the rule owns (`own`; a division alone, through
/// the API or an import) is completed by the rule `rule` (the account and the analytics of the rule
/// with the analytics given) instead of being kept as a manual address that cannot be posted. Any
/// other address follows the ordinary rule (one with a typed value of `own` stays manual: its check
/// asks for the account).
pub fn complete_address(rule: DeriveFn, own: &'static [&'static str]) -> ForceFn {
    Arc::new(move |ctx: &ReadCtx<'_>, scope: &DeriveScope<'_>| {
        let Some(current) = scope.get(scope.field) else {
            return Ok(None);
        };
        let account = current.get(crate::meta::ADDRESS_ACCOUNT);
        let owned = current
            .get(crate::meta::ADDRESS_ANALYTICS)
            .and_then(Value::as_object)
            .is_some_and(|a| own.iter().any(|k| a.get(*k).is_some_and(|v| !blank(v))));
        if account.is_some_and(|a| !blank(a)) || owned {
            return Ok(None);
        }
        Ok(rule(ctx, scope)?.into_value())
    })
}

/// Whether a value is blank: missing, `null`, an empty string or list.
pub fn blank(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Bool(_) | Value::Number(_) | Value::Object(_) => false,
    }
}

/// The derived fields of a map that the accountant set by hand.
pub fn manual(map: &Row) -> Vec<&str> {
    match map.get(MANUAL) {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        // saturate: a mark that is not a list marks nothing
        _ => Vec::new(),
    }
}

/// Whether the derived field `field` of the map was set by hand.
pub fn is_manual(map: &Row, field: &str) -> bool {
    manual(map).contains(&field)
}

/// Marks the derived field `field` of the map as set by hand (`on`), or removes the mark.
pub fn set_manual(map: &mut Row, field: &str, on: bool) {
    let mut names: Vec<String> = manual(map).into_iter().map(str::to_string).collect();
    names.retain(|n| n != field);
    if on {
        names.push(field.to_string());
    }
    names.sort();
    if names.is_empty() {
        map.remove(MANUAL);
    } else {
        map.insert(
            MANUAL.to_string(),
            Value::Array(names.into_iter().map(Value::String).collect()),
        );
    }
}

/// Writes a value of a derived field that a module takes on purpose (a copy from a base, a value
/// the accountant confirmed in a command) and marks it manual, so no recalculation derives it
/// again.
pub fn set_manual_value(map: &mut Row, field: &str, value: Value) {
    map.insert(field.to_string(), value);
    set_manual(map, field, true);
}

/// Whether the form (its header or a table) has a derived field.
pub fn has_derived(header: &[FieldMeta], tables: &[TableMeta]) -> bool {
    header.iter().any(|f| f.derive.is_some())
        || tables
            .iter()
            .any(|t| t.fields.iter().any(|f| f.derive.is_some()))
}

fn rule<'a>(ctx: &'a ReadCtx<'_>, code: &str) -> Result<&'a DeriveFn> {
    ctx.app()
        .slot::<DeriveRules>()
        .and_then(|r| r.0.get(code))
        .ok_or_else(|| Error::Internal(format!("derived field rule `{code}` is not registered")))
}

/// The value the rule of `f` gives in the scope after a source changed, for the links of the form:
/// what a stored version took does not count. `None` if there is no value or the field is not
/// derived.
pub fn derive_value(
    ctx: &ReadCtx<'_>,
    f: &FieldMeta,
    scope: &DeriveScope<'_>,
) -> Result<Option<Value>> {
    let Some(d) = &f.derive else {
        return Ok(None);
    };
    Ok(rule(ctx, &d.rule)?(ctx, scope)?.into_value())
}

/// A value the pass wrote: its path in the form (`vatRate`, `rows[1].vatRate`) and the value.
#[derive(Debug, Clone, PartialEq)]
pub struct DerivedChange {
    pub path: String,
    pub value: Value,
}

/// The context of a form for [`derive_form`].
#[derive(Debug, Clone, Copy)]
pub struct FormOf<'a> {
    pub form: &'a str,
    pub id: Option<Id>,
    /// The base of a document ([`DeriveScope::based_on`]).
    pub based_on: Option<Id>,
    pub org: Option<Id>,
    pub date: Option<NaiveDate>,
    /// The code of a card ([`DeriveScope::code`]).
    pub code: Option<&'a str>,
}

/// The stored version of a form for [`derive_form`].
#[derive(Debug, Clone, Copy)]
pub struct StoredForm<'a> {
    /// The organization and the date of a stored document (`None`: a card).
    pub org: Option<Id>,
    pub date: Option<NaiveDate>,
    pub header: &'a Row,
    pub tables: &'a IndexMap<String, Vec<Row>>,
}

impl<'a> StoredForm<'a> {
    /// The stored card, by its data and its tables split out of them.
    pub(crate) fn of_card(
        data: Option<&'a Row>,
        tables: Option<&'a IndexMap<String, Vec<Row>>>,
    ) -> Option<Self> {
        Some(Self {
            org: None,
            date: None,
            header: data?,
            tables: tables?,
        })
    }

    /// Whether the stored version holds the value of the scope's field `f` with the same sources. A
    /// row is found by its values, not by its index, since removing a row above moves it.
    fn took(&self, f: &FieldMeta, d: &Derive, scope: &DeriveScope<'_>) -> bool {
        let same_slot = |a: Option<&Value>, b: Option<&Value>| match (a, b) {
            (a, None) => a.is_none_or(blank),
            (a, Some(b)) => same(a, b) || a.is_some_and(|a| same_number(a, b)),
        };
        // A source of a row is a field of the row or of the header: neither may differ.
        let sources = |row: Option<(&Row, &Row)>| {
            d.from.iter().all(|src| match src.as_str() {
                "date" => self.date.is_none() || self.date == scope.date,
                src => {
                    same_slot(self.header.get(src), scope.header.get(src))
                        && row.is_none_or(|(a, b)| same_slot(a.get(src), b.get(src)))
                }
            })
        };
        // The cards are of the organization.
        if self.org.is_some() && self.org != scope.org {
            return false;
        }
        match (scope.row, scope.table) {
            (Some(row), Some(table)) => self.tables.get(table).into_iter().flatten().any(|r| {
                same_slot(slot_value(r, f), slot_value(row, f)) && sources(Some((r, row)))
            }),
            _ => {
                same_slot(slot_value(self.header, f), slot_value(scope.header, f)) && sources(None)
            }
        }
    }
}

/// Whether two values are equal: scalars by their string form («7» and 7), anything else as a
/// whole. A composite value (a cost address) has no string form, and two different ones are not the
/// same (scenario `hr/employee/card-account-from-division`).
fn same(a: Option<&Value>, b: &Value) -> bool {
    match a {
        None => blank(b),
        Some(a) if blank(a) && blank(b) => true,
        Some(a) => match (crate::meta::string_form(a), crate::meta::string_form(b)) {
            (Some(x), Some(y)) => x == y,
            _ => a == b,
        },
    }
}

/// Whether two values are the same number in different forms (`5000` and `"5000.00"`): the type
/// stores an amount typed by hand in its own form, which does not write a different value.
fn same_number(a: &Value, b: &Value) -> bool {
    let number = |v: &Value| {
        // saturate: a value that is not a number has no other form of one
        crate::meta::string_form(v).and_then(|s| s.parse::<rust_decimal::Decimal>().ok())
    };
    match (number(a), number(b)) {
        (Some(x), Some(y)) => x == y,
        (None, _) | (_, None) => false,
    }
}

/// What [`derive_in`] decided for one field.
enum Decision {
    /// Write the derived value.
    Derive(Value),
    /// The value was given on purpose: mark it manual.
    Manual,
    /// The value is the derived one: stamp it.
    Stamp(Value),
    /// A value that the rule gave before and nobody has touched has no ground now
    /// ([`Derived::Gone`], or [`Derived::Undecided`] with other sources), so it is removed and the
    /// accountant chooses (the VAT mode of a contract with a nonresident buyer).
    Clear,
    /// Leave the field as it is.
    Keep,
}

/// How the value of a derived field that is not manual compares with the derived value `v`.
pub(crate) enum Judgement {
    /// Equal to the derived one (or the field holds nothing yet to compare): stamp it.
    Same,
    /// Blank or untouched since the rule gave it: follow the rule.
    Follow,
    /// Typed: another value without a stamp or one that differs from its stamp.
    Typed,
}

/// The rule shared by [`derive_in`] and the links ([`crate::choice`]): how the slot of `f` in the
/// map compares with the derived value `v`.
pub(crate) fn judge(map: &Row, f: &FieldMeta, v: &Value) -> Judgement {
    let Some(current) = slot_value(map, f) else {
        return Judgement::Follow;
    };
    if same(Some(current), v) {
        return Judgement::Same;
    }
    if stamp(map, &mark_key(f)).is_some_and(|s| same(Some(current), s)) {
        return Judgement::Follow;
    }
    Judgement::Typed
}

/// Whether the slot of a derived field that is not manual holds the value its rule gave last (equal
/// to its stamp). Such a value is stale if the rule gives no value now.
pub(crate) fn untouched(map: &Row, f: &FieldMeta) -> bool {
    let key = mark_key(f);
    let current = slot_value(map, f);
    current.is_some() && !is_manual(map, &key) && stamp(map, &key).is_some_and(|s| same(current, s))
}

/// Whether the slot of `f` is marked manual.
pub fn is_manual_slot(map: &Row, f: &FieldMeta) -> bool {
    is_manual(map, &mark_key(f))
}

/// Removes a value that the rule gave and no longer gives: the slot, its stamp and its mark.
pub(crate) fn clear_derived(map: &mut Row, f: &FieldMeta) {
    let key = mark_key(f);
    put_slot(map, f, None);
    set_stamp(map, &key, None);
    set_manual(map, &key, false);
}

/// Marks a value typed by hand: manual, no stamp.
pub(crate) fn mark_typed(map: &mut Row, f: &FieldMeta) {
    let key = mark_key(f);
    set_manual(map, &key, true);
    set_stamp(map, &key, None);
}

/// Processes one derived field of a map: derives a blank or untouched value and marks a typed one
/// (see the module docs).
fn derive_in(
    ctx: &ReadCtx<'_>,
    f: &FieldMeta,
    scope: DeriveScope<'_>,
    stored: Option<StoredForm<'_>>,
) -> Result<Decision> {
    let Some(d) = &f.derive else {
        return Ok(Decision::Keep);
    };
    // saturate: a header field: its map is the header
    let map = scope.row.unwrap_or(scope.header);
    let current = slot_value(map, f);
    let key = mark_key(f);
    if let Some(v) = forced_value(ctx, f, &scope)? {
        if current.is_some_and(|c| same(Some(c), &v)) && !is_manual(map, &key) {
            return Ok(Decision::Stamp(v));
        }
        return Ok(Decision::Derive(v));
    }
    if is_manual(map, &key) && current.is_some() {
        return Ok(Decision::Keep);
    }
    let took = || untouched(map, f) && stored.is_some_and(|s| s.took(f, d, &scope));
    let v = match rule(ctx, &d.rule)?(ctx, &scope)? {
        Derived::Offer(_) | Derived::Undecided if took() => return Ok(Decision::Keep),
        Derived::Value(v) | Derived::Offer(v) => v,
        Derived::Undecided | Derived::Gone if untouched(map, f) => return Ok(Decision::Clear),
        Derived::Undecided | Derived::Gone => return Ok(Decision::Keep),
    };
    Ok(match judge(map, f, &v) {
        Judgement::Same => Decision::Stamp(v),
        Judgement::Follow => Decision::Derive(v),
        Judgement::Typed => Decision::Manual,
    })
}

/// Restores the marks of the stored version that the map lost (a client that does not send
/// `manualFields`): a mark stays while its field holds the stored value. A value changed since
/// then, back to the derived one (cleared on the form and derived again) or to another one, is
/// judged anew by the pass: if equal to the derived one it follows the rule, otherwise it is typed.
fn keep_stored_marks(fields: &[FieldMeta], map: &mut Row, stored: Option<&Row>) {
    let Some(stored) = stored else { return };
    for f in fields.iter().filter(|f| f.derive.is_some()) {
        let kept = slot_value(map, f)
            .is_some_and(|v| slot_value(stored, f).is_some_and(|s| same(Some(v), s)));
        let key = mark_key(f);
        if is_manual(stored, &key) && kept {
            set_manual(map, &key, true);
        }
    }
}

/// Applies a decision to the map; the change it wrote, if any.
fn apply(map: &mut Row, f: &FieldMeta, d: Decision, path: String) -> Option<DerivedChange> {
    match d {
        // The change is of the whole field (the form puts the field).
        Decision::Derive(v) => {
            write_derived(map, f, v);
            Some(DerivedChange {
                path,
                // saturate: a field taken off is null in the change
                value: map.get(&f.name).cloned().unwrap_or(Value::Null),
            })
        }
        Decision::Stamp(v) => {
            set_stamp(map, &mark_key(f), Some(&v));
            None
        }
        Decision::Clear => {
            clear_derived(map, f);
            Some(DerivedChange {
                path,
                // saturate: a field taken off is null in the change
                value: map.get(&f.name).cloned().unwrap_or(Value::Null),
            })
        }
        Decision::Manual => {
            mark_typed(map, f);
            None
        }
        Decision::Keep => None,
    }
}

/// Derives every derived field of a form that is not manual (the header first, then the rows, which
/// may read it): a blank or stale value gets the derived one, and a value given on purpose becomes
/// manual (see the module docs). `stored` is the stored version of the form. Returns what it wrote.
pub fn derive_form(
    ctx: &ReadCtx<'_>,
    of: FormOf<'_>,
    header_fields: &[FieldMeta],
    table_fields: &[TableMeta],
    header: &mut Row,
    tables: &mut IndexMap<String, Vec<Row>>,
    stored: Option<StoredForm<'_>>,
) -> Result<Vec<DerivedChange>> {
    if !has_derived(header_fields, table_fields) {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    keep_stored_marks(header_fields, header, stored.map(|s| s.header));
    for f in header_fields.iter().filter(|f| f.derive.is_some()) {
        let snapshot = header.clone();
        let scope = DeriveScope {
            form: of.form,
            id: of.id,
            based_on: of.based_on,
            org: of.org,
            date: of.date,
            header: &snapshot,
            row: None,
            row_index: None,
            table: None,
            code: of.code,
            tables: Some(&*tables),
            field: &f.name,
        };
        let d = derive_in(ctx, f, scope, stored)?;
        out.extend(apply(header, f, d, f.name.clone()));
    }
    let snapshot = header.clone();
    let tables_snapshot = tables.clone();
    for t in table_fields {
        let derived: Vec<&FieldMeta> = t.fields.iter().filter(|f| f.derive.is_some()).collect();
        if derived.is_empty() {
            continue;
        }
        let Some(rows) = tables.get_mut(&t.name) else {
            continue;
        };
        let stored_rows = stored.and_then(|s| s.tables.get(&t.name));
        for (i, row) in rows.iter_mut().enumerate() {
            let stored_row = stored_rows.and_then(|r| r.get(i));
            keep_stored_marks(&t.fields, row, stored_row);
            for f in &derived {
                let row_snapshot = row.clone();
                let scope = DeriveScope {
                    form: of.form,
                    id: of.id,
                    based_on: of.based_on,
                    org: of.org,
                    date: of.date,
                    header: &snapshot,
                    row: Some(&row_snapshot),
                    row_index: Some(i),
                    table: Some(&t.name),
                    code: of.code,
                    tables: Some(&tables_snapshot),
                    field: &f.name,
                };
                let d = derive_in(ctx, f, scope, stored)?;
                out.extend(apply(row, f, d, format!("{}[{i}].{}", t.name, f.name)));
            }
        }
    }
    Ok(out)
}

/// Applies the accountant's changes to derived fields (`changed` paths of `doc.recalculate` /
/// `choice.links.calculate`: `vatRate`, `rows[1].vatRate`): a typed value is manual from now on; a
/// cleared field is derived again (the mark is removed). Called before the links and the pass, so
/// the pass leaves a manual value alone.
pub fn mark_changed(
    header_fields: &[FieldMeta],
    table_fields: &[TableMeta],
    header: &mut Row,
    tables: &mut IndexMap<String, Vec<Row>>,
    changed: &[String],
) {
    if !has_derived(header_fields, table_fields) {
        return;
    }
    for path in changed {
        match split_path(path) {
            Some((None, field)) => {
                if let Some(f) = header_fields
                    .iter()
                    .find(|f| f.name == field && f.derive.is_some())
                {
                    mark_changed_slot(header, f);
                }
            }
            Some((Some((table, i)), field)) => {
                let derived = table_fields.iter().find(|t| t.name == table).and_then(|t| {
                    t.fields
                        .iter()
                        .find(|f| f.name == field && f.derive.is_some())
                });
                if let Some(f) = derived
                    && let Some(row) = tables.get_mut(table).and_then(|r| r.get_mut(i))
                {
                    mark_changed_slot(row, f);
                }
            }
            None => {}
        }
    }
}

/// Applies the accountant's change to the field of the derived `f`: a blank slot removes the mark
/// (the value is derived again); a typed one is manual. For a part, this applies only when the part
/// itself differs from what the rule gave (if another part of the value changed, the part still
/// follows the rule).
fn mark_changed_slot(map: &mut Row, f: &FieldMeta) {
    let key = mark_key(f);
    let current = slot_value(map, f).cloned();
    match current {
        None => {
            set_manual(map, &key, false);
            set_stamp(map, &key, None);
        }
        Some(c) if part_of(f).is_some() && stamp(map, &key).is_some_and(|s| same(Some(&c), s)) => {}
        Some(_) => mark_typed(map, f),
    }
}

/// `field` → `(None, field)`; `table[3].field` → `(Some((table, 3)), field)`.
fn split_path(path: &str) -> Option<(Option<(&str, usize)>, &str)> {
    match path.split_once('[') {
        None => Some((None, path)),
        Some((table, rest)) => {
            let (index, field) = rest.split_once("].")?;
            Some((Some((table, index.parse().ok()?)), field))
        }
    }
}

/// The values of the derived fields of a form (header and rows) with their manual marks, to
/// compare before and after the recalculation of a type ([`guard_unchanged`]).
pub fn snapshot(
    header_fields: &[FieldMeta],
    table_fields: &[TableMeta],
    header: &Row,
    tables: &IndexMap<String, Vec<Row>>,
) -> Vec<(String, Option<Value>, bool)> {
    let mut out = Vec::new();
    for f in header_fields.iter().filter(|f| f.derive.is_some()) {
        out.push((
            mark_key(f),
            slot_value(header, f).cloned(),
            is_manual_slot(header, f),
        ));
    }
    for t in table_fields {
        if !t.fields.iter().any(|f| f.derive.is_some()) {
            continue;
        }
        // The number of rows: a table the type filled again is not compared row by row
        // saturate: a table the form lacks has no rows.
        let rows = tables.get(&t.name).map_or(0, Vec::len);
        out.push((format!("{}[]", t.name), Some(Value::from(rows)), true));
        for f in t.fields.iter().filter(|f| f.derive.is_some()) {
            for (i, row) in tables.get(&t.name).into_iter().flatten().enumerate() {
                out.push((
                    format!("{}[{i}].{}", t.name, mark_key(f)),
                    slot_value(row, f).cloned(),
                    is_manual_slot(row, f),
                ));
            }
        }
    }
    out
}

/// Enforces «only the declaration writes a derived field»: if the recalculation of a type (`what`)
/// changed a derived field that is not manual after it, this is an error that names the type and
/// the field, so the scan of every test finds a module that fills a derived field by code. A row
/// added or removed by the type is not compared (its fields are new).
pub fn guard_unchanged(
    what: &str,
    before: &[(String, Option<Value>, bool)],
    after: &[(String, Option<Value>, bool)],
) -> Result<()> {
    for (path, value, manual) in after {
        if *manual {
            continue;
        }
        let Some((_, old, _)) = before.iter().find(|(p, ..)| p == path) else {
            continue;
        };
        if let Some((table, _)) = path.split_once('[') {
            let count = format!("{table}[]");
            let n = |s: &[(String, Option<Value>, bool)]| {
                s.iter()
                    .find(|(p, ..)| *p == count)
                    .map(|(_, v, _)| v.clone())
            };
            if n(before) != n(after) {
                continue;
            }
        }
        let changed = match (old, value) {
            (None, None) => false,
            (Some(a), None) | (None, Some(a)) => !blank(a),
            (Some(a), Some(b)) => !same(Some(a), b) && !same_number(a, b),
        };
        if changed {
            return Err(Error::Internal(format!(
                "{what}: the derived field `{path}` was written by the recalculation of the type \
                 ({old:?} → {value:?}); a derived field is written only by its rule \
                 (FieldMeta::derived) or with the manual mark (derived::set_manual_value)"
            )));
        }
    }
    Ok(())
}

/// The metadata lint of the derived fields of one list (`App::build`): no default, not read-only,
/// no `fillFrom`, a registered rule, sources from the same form.
pub(crate) fn derive_errors(
    what: &str,
    fields: &[FieldMeta],
    header: Option<&[FieldMeta]>,
    registered: &dyn Fn(&str) -> bool,
    errors: &mut Vec<String>,
) {
    for f in fields {
        let Some(d) = &f.derive else { continue };
        let mut err = |text: String| errors.push(format!("{what}, field `{}`: {text}", f.name));
        // For a derived part, the default gives the other parts (the account of a cost address),
        // not this part.
        let default_hides = match (&f.default, &d.part) {
            (None, _) => false,
            (Some(_), None) => true,
            (Some(v), Some(_)) => {
                let mut probe = Row::new();
                probe.insert(f.name.clone(), v.clone());
                slot_value(&probe, f).is_some()
            }
        };
        if default_hides {
            err("a derived field has no default value: its value is the rule".into());
        }
        if f.read_only {
            err("a derived field is not read-only: the accountant may change it by hand".into());
        }
        if !f.fill_from.is_empty() {
            err("a derived field has no fillFrom: its rule reads the source".into());
        }
        if !registered(&d.rule) {
            err(format!("derived rule `{}` is not registered", d.rule));
        }
        if d.from.is_empty() {
            err("a derived field names the fields it is derived from".into());
        }
        for src in &d.from {
            let known = fields.iter().any(|o| &o.name == src)
                || header.is_some_and(|h| h.iter().any(|o| &o.name == src))
                || matches!(src.as_str(), "date" | "org");
            if !known {
                err(format!("derived from unknown field `{src}`"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(v: Value) -> Row {
        v.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn marks_are_a_sorted_list_and_vanish_when_empty() {
        let mut r = row(json!({"vatRate": "7"}));
        set_manual(&mut r, "vatRate", true);
        set_manual(&mut r, "unit", true);
        assert_eq!(r[MANUAL], json!(["unit", "vatRate"]));
        assert!(is_manual(&r, "vatRate"));
        set_manual(&mut r, "vatRate", false);
        set_manual(&mut r, "unit", false);
        assert!(!r.contains_key(MANUAL));
    }

    #[test]
    fn paths_split_into_table_row_and_field() {
        assert_eq!(split_path("vatRate"), Some((None, "vatRate")));
        assert_eq!(
            split_path("rows[3].vatRate"),
            Some((Some(("rows", 3)), "vatRate"))
        );
        assert_eq!(split_path("rows[x].vatRate"), None);
    }

    #[test]
    fn the_guard_names_a_derived_field_a_type_wrote() {
        let before = vec![("rows[0].vatRate".to_string(), Some(json!("7")), false)];
        let after = vec![("rows[0].vatRate".to_string(), Some(json!("20")), false)];
        let e = guard_unchanged("document `t`", &before, &after).unwrap_err();
        assert!(e.to_string().contains("rows[0].vatRate"), "{e}");
        let marked = vec![("rows[0].vatRate".to_string(), Some(json!("20")), true)];
        guard_unchanged("document `t`", &before, &marked).unwrap();
    }
}

#[cfg(test)]
mod stamp_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_stamp_tells_an_untouched_value_from_a_typed_one() {
        let mut r = json!({}).as_object().cloned().unwrap_or_default();
        write_derived(&mut r, &FieldMeta::text("salary", "Оклад"), json!("1.00"));
        assert_eq!(stamp(&r, "salary"), Some(&json!("1.00")));
        // The API sets another value: it differs from the stamp, so it is typed.
        r.insert("salary".into(), json!("30000"));
        assert!(!stamp(&r, "salary").is_some_and(|s| same(r.get("salary"), s)));
        set_stamp(&mut r, "salary", None);
        assert!(!r.contains_key(DERIVED));
    }

    /// A composite value (a cost address) has no string form, so it is compared as a whole.
    /// Otherwise two different addresses are «the same»: the pass stamps the derived 23 over an
    /// untouched 92 (a change of the division does not derive the account again) and judges a typed
    /// 92 equal to the derived 23 (no manual mark).
    #[test]
    fn composite_values_are_compared_whole() {
        let a92 = json!({"account": "92"});
        let a23 = json!({"account": "23"});
        assert!(!same(Some(&a92), &a23));
        assert!(same(Some(&a92), &json!({"account": "92"})));
        // A typed address without a stamp that differs from the derived one is typed.
        let f = FieldMeta::text("expense", "Рахунок витрат").derived("r", &["division"]);
        let r = json!({"expense": a92})
            .as_object()
            .cloned()
            .unwrap_or_default();
        assert!(matches!(judge(&r, &f, &a23), Judgement::Typed));
        // The derived 92 is untouched and the division changed: it follows the rule.
        let mut r = json!({}).as_object().cloned().unwrap_or_default();
        write_derived(&mut r, &f, a92.clone());
        assert!(matches!(judge(&r, &f, &a23), Judgement::Follow));
        // String forms still compare: «7» equals 7, and an empty and a missing value are the same.
        assert!(same(Some(&json!("7")), &json!(7)));
        assert!(same(None, &json!("")));
    }

    /// A derived part of a composite (the account of a cost address): typing another part (the
    /// item) leaves the part derived; a typed part is manual; the value written keeps the other
    /// parts.
    #[test]
    fn a_derived_part_follows_its_rule_while_the_others_are_typed() {
        let f = FieldMeta::text("expense", "Рахунок витрат").derived_part(
            "r",
            "account",
            &["division"],
        );
        assert_eq!(mark_key(&f), "expense.account");
        let mut r = json!({}).as_object().cloned().unwrap_or_default();
        write_derived(&mut r, &f, json!("92"));
        assert_eq!(r["expense"], json!({"account": "92"}));
        assert_eq!(r[DERIVED], json!({"expense.account": "92"}));
        // The item is typed: the field changed but the part did not, so it is not manual and
        // follows the division.
        r.insert(
            "expense".into(),
            json!({"account": "92", "analytics": {"item": "x"}}),
        );
        mark_changed_slot(&mut r, &f);
        assert!(!is_manual_slot(&r, &f));
        assert!(matches!(judge(&r, &f, &json!("23")), Judgement::Follow));
        write_derived(&mut r, &f, json!("23"));
        assert_eq!(
            r["expense"],
            json!({"account": "23", "analytics": {"item": "x"}})
        );
        // The account is typed: manual.
        r.insert(
            "expense".into(),
            json!({"account": "91", "analytics": {"item": "x"}}),
        );
        mark_changed_slot(&mut r, &f);
        assert_eq!(r[MANUAL], json!(["expense.account"]));
        // a nested part
        let g = FieldMeta::text("expense", "Стаття").derived_part(
            "r",
            "analytics.expense_item",
            &["account"],
        );
        let mut r = json!({"expense": {"account": "92"}})
            .as_object()
            .cloned()
            .unwrap_or_default();
        write_derived(&mut r, &g, json!("id-1"));
        assert_eq!(
            r["expense"],
            json!({"account": "92", "analytics": {"expense_item": "id-1"}})
        );
        clear_derived(&mut r, &g);
        assert_eq!(r["expense"], json!({"account": "92", "analytics": {}}));
        // The default of a part-derived field gives the other parts, not the part.
        let lint = |f: FieldMeta| {
            let mut e = Vec::new();
            derive_errors(
                "t",
                &[f.clone(), FieldMeta::text("account", "Рахунок")],
                None,
                &|_| true,
                &mut e,
            );
            e
        };
        assert!(lint(g.clone().default_value(json!({"account": "92"}))).is_empty());
        let e = lint(g.default_value(json!({"account": "92", "analytics": {"expense_item": "x"}})));
        assert!(e.iter().any(|m| m.contains("no default value")), "{e:?}");
    }
}

#[cfg(test)]
mod stored_tests {
    use super::*;
    use serde_json::json;

    fn row(v: Value) -> Row {
        v.as_object().cloned().unwrap_or_default()
    }

    /// A stored form keeps an offer while its own sources are unchanged: a row is found by its
    /// values (removing a row above it moves it), and another item, another value or another
    /// organization means another offer.
    #[test]
    fn a_stored_form_keeps_the_offer_it_took_while_its_sources_are_the_same() {
        let f = FieldMeta::text("price", "Ціна").derived("r", &["item", "contract"]);
        let Some(d) = &f.derive else {
            panic!("a derived field");
        };
        let header = row(json!({"contract": "c1"}));
        let tables: IndexMap<String, Vec<Row>> = IndexMap::from([(
            "goods".to_string(),
            vec![
                row(json!({"item": "a", "price": "100"})),
                row(json!({"item": "b", "price": "120.00"})),
            ],
        )]);
        let org = Id::new();
        let stored = StoredForm {
            org: Some(org),
            date: None,
            header: &header,
            tables: &tables,
        };
        let took = |org: Id, header: &Row, line: Value| {
            let line = row(line);
            stored.took(
                &f,
                d,
                &DeriveScope {
                    form: "t",
                    id: None,
                    org: Some(org),
                    date: None,
                    header,
                    row: Some(&line),
                    row_index: Some(0),
                    table: Some("goods"),
                    based_on: None,
                    code: None,
                    tables: None,
                    field: "price",
                },
            )
        };
        // The first row of the stored version has been removed, so the second one is now first.
        assert!(took(org, &header, json!({"item": "b", "price": 120})));
        assert!(!took(org, &header, json!({"item": "b", "price": 100})));
        assert!(!took(org, &header, json!({"item": "c", "price": 120})));
        let other = row(json!({"contract": "c2"}));
        assert!(!took(org, &other, json!({"item": "b", "price": 120})));
        assert!(!took(
            Id::new(),
            &header,
            json!({"item": "b", "price": 120})
        ));
    }
}
