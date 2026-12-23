//! Accumulation registers: definitions, movements and virtual tables (balance, turnovers,
//! movement lists). All registers share the `led_core_reg_movements` table: dimensions are stored in
//! `d1..d6` (text), resources in `r1..r4` (scaled integers), `sign` is +1 (receipt) or −1
//! (expense). The organization is the separate `org_id` column, not a dimension.

use chrono::NaiveDate;
use kernel::{Amount, Id, Moment, MomentBound, Qty};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::ctx::{DirtyEntry, ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::ledger::columns::{BookColumns, RegMovementRow};
use crate::platform::ledger::source::MovementSource;

/// Balance registers keep a running balance; turnover registers only accumulate turnovers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RegisterKind {
    Balance,
    Turnover,
}

/// Value type of a resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResourceKind {
    /// Money, stored in kopecks.
    Amount,
    /// Quantity, stored ×1000.
    Qty,
    /// Plain integer (e.g. a rate in basis points).
    Int,
}

/// What the values of a code dimension that is not an enumeration are (a dimension without a
/// reference type and without labels of its codes).
// Every dimension declares what its values are (a reference, [`DimDef::ref_type`]; an enumeration
// with Ukrainian labels, [`DimDef::values`]; or one of these formats), so that no code of an
// enumeration reaches the user («Мова»; the metadata lint
// `every_dimension_names_what_its_values_are`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DimFormat {
    /// A currency's letter code (ISO 4217: `USD`), as the accountant knows it.
    Currency,
    /// A chart account number (`661`).
    Account,
    /// A month `YYYY-MM`.
    Month,
    /// A date `YYYY-MM-DD`.
    Date,
    /// Free text entered by the user (the number of a customs declaration).
    Text,
}

/// `ref_type` of a dimension whose values are documents of any type ([`DimDef::ref_type`]).
pub const ANY_DOCUMENT: &str = "document";
/// `ref_type` of a dimension whose values are items of any catalog: a bank account or a cash
/// desk of `cash.account` ([`DimDef::ref_type`]).
pub const ANY_CATALOG: &str = "catalog";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DimDef {
    pub name: String,
    pub label: String,
    /// The catalog or document type of the values, absent for codes. `document` / `catalog` mean
    /// any type (each row states it, in `<dim>$type` of `doc.movements.get`).
    // [`ANY_DOCUMENT`], [`ANY_CATALOG`].
    // Any other type is one the build has (D05 of `App::build`).
    pub ref_type: Option<String>,
    /// Labels for the codes of a code dimension (`settlements.side`: `CUSTOMER` «Покупець»); the
    /// report builder shows them instead of the codes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<crate::meta::EnumValue>>,
    /// What the values of a code dimension that is neither a reference nor an enumeration are
    /// ([`DimFormat`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<DimFormat>,
    /// Choice parameters for the values of a manually entered record (form `register:<code>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choice: Vec<crate::meta::ChoiceParam>,
}

impl DimDef {
    pub fn new(name: &str, label: &str, ref_type: Option<&str>) -> Self {
        DimDef {
            name: name.to_string(),
            label: label.to_string(),
            ref_type: ref_type.map(str::to_string),
            values: None,
            format: None,
            choice: Vec::new(),
        }
    }

    /// Adds a choice parameter for the values of a manually entered record (`register:<code>`,
    /// [`crate::meta::choice::ChoiceForm::Register`]).
    pub fn choice(mut self, param: crate::meta::ChoiceParam) -> Self {
        self.choice.push(param);
        self
    }

    /// A code dimension whose values are not an enumeration ([`DimFormat`]).
    pub fn code(name: &str, label: &str, format: DimFormat) -> Self {
        DimDef {
            format: Some(format),
            ..Self::new(name, label, None)
        }
    }

    /// A code dimension with labels of its codes.
    pub fn enumeration(name: &str, label: &str, values: &[(&str, &str)]) -> Self {
        DimDef {
            values: Some(
                values
                    .iter()
                    .map(|(v, l)| crate::meta::EnumValue {
                        value: v.to_string(),
                        label: l.to_string(),
                        ..Default::default()
                    })
                    .collect(),
            ),
            ..Self::new(name, label, None)
        }
    }

    /// The values are items of any catalog ([`ANY_CATALOG`]).
    pub fn is_any_catalog(&self) -> bool {
        self.ref_type.as_deref() == Some(ANY_CATALOG)
    }

    /// The label of a code (the code itself when it has no label).
    pub fn value_label<'a>(&'a self, code: &'a str) -> &'a str {
        self.values
            .as_deref()
            .and_then(|vs| vs.iter().find(|v| v.value == code))
            .map(|v| v.label.as_str())
            // saturate: documented: a code without a label in the enumeration is shown as the code itself
            .unwrap_or(code)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResourceDef {
    pub name: String,
    pub label: String,
    pub kind: ResourceKind,
    /// An integer resource that is a rate in basis points (`2000` = 20 %): the client shows it
    /// as a percent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub basis_points: bool,
    /// For a currency amount (`curAmount`): the dimension that gives its currency (a code, or a
    /// reference to something with a currency). If absent, the amount is in hryvnias.
    // A code dimension holding the currency code (`cash.currency`) or a reference dimension whose
    // object has a currency (`settlements.contract`). Tables show it as «Валюта → Сума у валюті →
    // Сума, грн» and leave it blank in hryvnia rows. This is a plain comment because of the budget
    // of `api.module meta` (`MODULE_FULL_BUDGET`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency_of: Option<String>,
}

/// Register definition. Register shared registers in `engine`, module registers via
/// `AppBuilder::register_register`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RegisterDef {
    pub code: String,
    pub label: String,
    pub kind: RegisterKind,
    pub dims: Vec<DimDef>,
    pub resources: Vec<ResourceDef>,
    /// Negative balance control on posting.
    pub control_negative: bool,
    /// Dimensions forming the controlled key (e.g. warehouse + item, without the batch).
    pub control_dims: Vec<String>,
    /// Resources that must not become negative.
    pub control_resources: Vec<String>,
    /// Accounting policy flag that disables the control when `true` (e.g. `allowNegativeStock`).
    pub negative_policy_flag: Option<String>,
    /// The movement attribute (`attrs`) the register is filtered by; `null` if none.
    // Its value is kept in the column `attr_key` of the row, written with the row
    // ([`RegMovementRow::attr_key`]). A plain comment: the budget of `api.module meta`.
    pub keyed_attr: Option<String>,
}

impl RegisterDef {
    fn new(code: &str, label: &str, kind: RegisterKind) -> Self {
        RegisterDef {
            code: code.to_string(),
            label: label.to_string(),
            kind,
            dims: Vec::new(),
            resources: Vec::new(),
            control_negative: false,
            control_dims: Vec::new(),
            control_resources: Vec::new(),
            negative_policy_flag: None,
            keyed_attr: None,
        }
    }

    /// A balance register.
    pub fn balance(code: &str, label: &str) -> Self {
        Self::new(code, label, RegisterKind::Balance)
    }

    /// A turnover register.
    pub fn turnover(code: &str, label: &str) -> Self {
        Self::new(code, label, RegisterKind::Turnover)
    }

    /// Adds a dimension (`ref_type` is the catalog type used for display, `None` for codes).
    pub fn dim(mut self, name: &str, label: &str, ref_type: Option<&str>) -> Self {
        self.dims.push(DimDef::new(name, label, ref_type));
        self
    }

    /// Adds a code dimension with labels of its codes (`[(code, label)]`): the report builder
    /// shows and filters it as an enumeration.
    pub fn dim_enum(mut self, name: &str, label: &str, values: &[(&str, &str)]) -> Self {
        self.dims.push(DimDef::enumeration(name, label, values));
        self
    }

    /// Adds a code dimension whose values are not an enumeration: a currency code, an account,
    /// a month, a date or free text ([`DimFormat`]).
    pub fn dim_code(mut self, name: &str, label: &str, format: DimFormat) -> Self {
        self.dims.push(DimDef::code(name, label, format));
        self
    }

    pub fn resource(mut self, name: &str, label: &str, kind: ResourceKind) -> Self {
        self.resources.push(ResourceDef {
            name: name.to_string(),
            label: label.to_string(),
            kind,
            basis_points: false,
            currency_of: None,
        });
        self
    }

    /// Marks the last added (amount) resource as an amount in the currency given by the
    /// dimension `dim` ([`ResourceDef::currency_of`]); `App::build` checks that the dimension
    /// exists.
    pub fn currency_of(mut self, dim: impl AsRef<str>) -> Self {
        if let Some(r) = self.resources.last_mut() {
            r.currency_of = Some(dim.as_ref().to_string());
        }
        self
    }

    /// Keys the register queries by the movement attribute `name` ([`RegisterDef::keyed_attr`]).
    pub fn keyed_attr(mut self, name: &str) -> Self {
        self.keyed_attr = Some(name.to_string());
        self
    }

    /// Marks the last added (integer) resource as a rate in basis points.
    pub fn basis_points(mut self) -> Self {
        if let Some(r) = self.resources.last_mut() {
            r.basis_points = true;
        }
        self
    }

    /// Enables negative balance control for `resources` by the key of `dims`.
    pub fn control_negative<D: AsRef<str>, R: AsRef<str>>(
        mut self,
        dims: &[D],
        resources: &[R],
    ) -> Self {
        self.control_negative = true;
        self.control_dims = dims.iter().map(|s| s.as_ref().to_string()).collect();
        self.control_resources = resources.iter().map(|s| s.as_ref().to_string()).collect();
        self
    }

    /// The control is skipped when the organization's policy flag is `true`.
    pub fn unless_policy(mut self, flag: &str) -> Self {
        self.negative_policy_flag = Some(flag.to_string());
        self
    }

    /// Problems with the negative balance control of the register. Every dimension of its key and
    /// every controlled resource must be declared by the register, a resource must be an amount or
    /// a quantity, and a control must name at least one resource. `AppBuilder::build` checks this
    /// when it builds the application: a typo stops the program from starting instead of leaving a
    /// control that never runs.
    pub fn control_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.control_negative {
            return out;
        }
        if self.control_resources.is_empty() {
            out.push(format!(
                "register `{}`: control_negative names no resource",
                self.code
            ));
        }
        for d in &self.control_dims {
            if self.dims.iter().all(|x| x.name != *d) {
                out.push(format!(
                    "register `{}`: control_negative names unknown dimension `{d}`",
                    self.code
                ));
            }
        }
        for r in &self.control_resources {
            match self.resources.iter().find(|x| x.name == *r) {
                None => out.push(format!(
                    "register `{}`: control_negative names unknown resource `{r}`",
                    self.code
                )),
                Some(x) if x.kind == ResourceKind::Int => out.push(format!(
                    "register `{}`: control_negative of resource `{r}`, an integer — only an amount or a quantity has a balance",
                    self.code
                )),
                Some(_) => {}
            }
        }
        out
    }

    pub fn dim_index(&self, name: &str) -> Result<usize> {
        self.dims
            .iter()
            .position(|d| d.name == name)
            .ok_or_else(|| {
                Error::internal(format!("регістр «{}»: невідомий вимір «{name}»", self.code))
            })
    }

    pub fn resource_index(&self, name: &str) -> Result<usize> {
        self.resources
            .iter()
            .position(|r| r.name == name)
            .ok_or_else(|| {
                Error::internal(format!(
                    "регістр «{}»: невідомий ресурс «{name}»",
                    self.code
                ))
            })
    }
}

/// A resource value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum ResValue {
    Amount(Amount),
    Qty(Qty),
    Int(i64),
}

impl ResValue {
    fn kind(&self) -> ResourceKind {
        match self {
            ResValue::Amount(_) => ResourceKind::Amount,
            ResValue::Qty(_) => ResourceKind::Qty,
            ResValue::Int(_) => ResourceKind::Int,
        }
    }

    /// Whether the value is zero (values read back from the database always fit `i64`).
    fn is_zero(&self) -> bool {
        match self {
            ResValue::Amount(a) => a.is_zero(),
            ResValue::Qty(q) => q.is_zero(),
            ResValue::Int(i) => *i == 0,
        }
    }

    /// Scaled integer for storage; `None` outside the limits of the value type (see
    /// `kernel::Amount::MAX_UNITS`), so a register never stores a saturated value.
    fn storable(&self) -> Option<i64> {
        match self {
            // saturate: documented: a value that does not scale to i64 is not storable (`None`); the callers refuse it
            ResValue::Amount(a) if a.in_range() => a.try_to_scaled().ok(),
            // saturate: documented: a value that does not scale to i64 is not storable (`None`); the callers refuse it
            ResValue::Qty(q) if q.in_range() => q.try_to_scaled().ok(),
            ResValue::Int(i) => Some(*i),
            ResValue::Amount(_) | ResValue::Qty(_) => None,
        }
    }

    fn from_scaled(kind: ResourceKind, v: i64) -> Self {
        match kind {
            ResourceKind::Amount => ResValue::Amount(Amount::from_scaled(v)),
            ResourceKind::Qty => ResValue::Qty(Qty::from_scaled(v)),
            ResourceKind::Int => ResValue::Int(v),
        }
    }

    fn to_json_text(self) -> String {
        match self {
            ResValue::Amount(a) => a.to_string(),
            ResValue::Qty(q) => q.to_string(),
            ResValue::Int(i) => i.to_string(),
        }
    }

    fn to_json(self) -> Value {
        match self {
            ResValue::Amount(a) => json!(a),
            ResValue::Qty(q) => json!(q),
            ResValue::Int(i) => json!(i),
        }
    }
}

/// A movement produced by `DocumentType::post` or a calculator.
///
/// ```
/// use engine::registers::RegMovement;
/// use kernel::{Amount, Id, Qty};
/// let (wh, item) = (Id::new(), Id::new());
/// let m = RegMovement::receipt("stock")
///     .dim("warehouse", wh)
///     .dim("item", item)
///     .qty("qty", Qty::from_int(10))
///     .amount("amount", Amount::from_int(500));
/// assert_eq!(m.sign, 1);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct RegMovement {
    pub register: String,
    /// +1 receipt, −1 expense.
    pub sign: i8,
    pub dims: Vec<(String, String)>,
    pub values: Vec<(String, ResValue)>,
    pub attrs: Option<Value>,
    /// 0 = assigned automatically (primary movements are numbered 1..n).
    pub line_no: i64,
    /// Moment override (calculators); defaults to the recorder's moment.
    pub moment: Option<Moment>,
    /// The module whose extension contributed the movement to the posting of another module's
    /// document (`Extension::contribute`), that is, its author ([`super::writer::author`]). Only
    /// the platform sets it; `None` means the writer of the set wrote it.
    pub(crate) by: Option<String>,
}

impl RegMovement {
    pub fn new(register: &str, sign: i8) -> Self {
        RegMovement {
            register: register.to_string(),
            sign,
            dims: Vec::new(),
            values: Vec::new(),
            attrs: None,
            line_no: 0,
            moment: None,
            by: None,
        }
    }

    /// Movement with `sign = +1`.
    pub fn receipt(register: &str) -> Self {
        Self::new(register, 1)
    }

    /// Movement with `sign = −1`.
    pub fn expense(register: &str) -> Self {
        Self::new(register, -1)
    }

    pub fn dim(mut self, name: &str, value: impl ToString) -> Self {
        self.dims.push((name.to_string(), value.to_string()));
        self
    }

    /// Sets a dimension only when the value is present.
    pub fn dim_opt(self, name: &str, value: Option<impl ToString>) -> Self {
        match value {
            Some(v) => self.dim(name, v),
            None => self,
        }
    }

    pub fn amount(mut self, name: &str, value: Amount) -> Self {
        self.values
            .push((name.to_string(), ResValue::Amount(value)));
        self
    }

    pub fn qty(mut self, name: &str, value: Qty) -> Self {
        self.values.push((name.to_string(), ResValue::Qty(value)));
        self
    }

    pub fn int(mut self, name: &str, value: i64) -> Self {
        self.values.push((name.to_string(), ResValue::Int(value)));
        self
    }

    pub fn attrs(mut self, attrs: Value) -> Self {
        self.attrs = Some(attrs);
        self
    }

    /// The movement with the typed attribute `value` put under its key, its other attributes kept
    /// ([`super::attrs::with_attr`]).
    pub fn with<T: super::attrs::Attr>(mut self, value: &T) -> Self {
        self.attrs = Some(super::attrs::with_attr(self.attrs.take(), value));
        self
    }

    pub fn line(mut self, line_no: i64) -> Self {
        self.line_no = line_no;
        self
    }

    pub fn at(mut self, moment: Moment) -> Self {
        self.moment = Some(moment);
        self
    }
}

/// Condition on one dimension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DimCond {
    Eq(String),
    In(Vec<String>),
    IsNull,
    /// From the first value through the second, as the texts of a value whose text sorts like the
    /// value ([`crate::typed::OrderedDim`]); only [`DimFilter::between`] builds it.
    Between(String, String),
}

/// One key of a register: the value of its **first** dimension, optionally narrowed by other
/// dimensions. A bounded read of a register takes it ([`ReadCtx::key_balance`], a bounded read). A
/// balance of one key reads the movements of that key through the key index, regardless of the
/// database size; a balance without the first dimension (all goods of a warehouse, all
/// counterparties) is a scan and has no bounded form.
///
/// ```
/// use engine::registers::RegKey;
/// let k = RegKey::of("item-1").eq("warehouse", "w-1");
/// assert_eq!(k.lead(), "item-1");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegKey {
    lead: String,
    rest: DimFilter,
}

impl RegKey {
    /// The key with the value of the first dimension of the register.
    pub fn of(lead: impl ToString) -> Self {
        RegKey {
            lead: lead.to_string(),
            rest: DimFilter::new(),
        }
    }

    /// Narrows the key by another dimension.
    pub fn eq(mut self, dim: impl AsRef<str>, value: impl ToString) -> Self {
        self.rest = self.rest.eq(dim, value);
        self
    }

    /// Narrows the key to the rows whose dimension `dim` is empty.
    pub fn is_null(mut self, dim: &str) -> Self {
        self.rest = self.rest.is_null(dim);
        self
    }

    /// The key of a filter that fixes the first dimension of the register `def` (`=`), narrowed by
    /// the other conditions; `None` if the filter reads more than one key (a scan).
    pub fn from_filter(def: &RegisterDef, filter: &DimFilter) -> Option<RegKey> {
        let first = &def.dims.first()?.name;
        let lead = filter.conds.iter().find_map(|(d, c)| match c {
            DimCond::Eq(v) if d == first => Some(v.clone()),
            DimCond::Eq(_) | DimCond::In(_) | DimCond::IsNull | DimCond::Between(..) => None,
        })?;
        Some(RegKey {
            lead,
            rest: DimFilter {
                conds: filter
                    .conds
                    .iter()
                    .filter(|(d, _)| d != first)
                    .cloned()
                    .collect(),
            },
        })
    }

    /// The value of the first dimension.
    pub fn lead(&self) -> &str {
        &self.lead
    }

    /// The key as a filter on the register `def`.
    pub(crate) fn filter(&self, def: &RegisterDef) -> Result<DimFilter> {
        let first = def
            .dims
            .first()
            .ok_or_else(|| Error::internal(format!("Регістр «{}» не має вимірів", def.code)))?;
        let mut f = DimFilter::new().eq(&first.name, &self.lead);
        for (dim, cond) in self.rest.conds() {
            f.conds.push((dim.clone(), cond.clone()));
        }
        Ok(f)
    }
}

/// Filter by dimensions.
///
/// ```
/// use engine::registers::DimFilter;
/// let f = DimFilter::new().eq("side", "CUSTOMER").is_in("counterparty", ["a", "b"]);
/// assert_eq!(f.conds().len(), 2);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DimFilter {
    conds: Vec<(String, DimCond)>,
}

impl DimFilter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn eq(mut self, dim: impl AsRef<str>, value: impl ToString) -> Self {
        self.conds
            .push((dim.as_ref().to_string(), DimCond::Eq(value.to_string())));
        self
    }

    /// Requires the dimension `F.<dim>` of a register record to equal `value`, as the text the
    /// record stores ([`crate::typed::DimValue::dim_text`]):
    /// `DimFilter::new().dim(SettlementMove::F.counterparty, &cp)`. A value of another type does
    /// not compile.
    pub fn dim<T: crate::typed::DimValue>(
        self,
        dim: crate::typed::FieldId<T, impl Sized>,
        value: &T,
    ) -> Self {
        self.eq(dim, value.dim_text())
    }

    /// [`DimFilter::dim`] only when the value is present.
    pub fn dim_opt<T: crate::typed::DimValue>(
        self,
        dim: crate::typed::FieldId<T, impl Sized>,
        value: Option<&T>,
    ) -> Self {
        match value {
            Some(v) => self.dim(dim, v),
            None => self,
        }
    }

    /// Adds an equality condition only when the value is present.
    pub fn eq_opt(self, dim: impl AsRef<str>, value: Option<impl ToString>) -> Self {
        match value {
            Some(v) => self.eq(dim, v),
            None => self,
        }
    }

    pub fn is_in<I, S>(mut self, dim: &str, values: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: ToString,
    {
        self.conds.push((
            dim.to_string(),
            DimCond::In(values.into_iter().map(|v| v.to_string()).collect()),
        ));
        self
    }

    /// Requires the dimension `F.<dim>` of a register record (a month or a date,
    /// [`crate::typed::OrderedDim`]: its stored text sorts like the value) to be from `lo` through
    /// `hi`: one range of an index whose earlier columns are fixed. A value of another type, or a
    /// dimension of a type whose texts have no order, does not compile.
    pub fn between<T: crate::typed::OrderedDim>(
        mut self,
        dim: crate::typed::FieldId<T, impl Sized>,
        lo: &T,
        hi: &T,
    ) -> Self {
        self.conds.push((
            dim.as_ref().to_string(),
            DimCond::Between(lo.dim_text(), hi.dim_text()),
        ));
        self
    }

    pub fn is_null(mut self, dim: &str) -> Self {
        self.conds.push((dim.to_string(), DimCond::IsNull));
        self
    }

    pub fn conds(&self) -> &[(String, DimCond)] {
        &self.conds
    }
}

/// Row of a balance query.
#[derive(Debug, Clone, PartialEq)]
pub struct RegRow {
    pub dims: Vec<(String, Option<String>)>,
    pub values: Vec<(String, ResValue)>,
}

impl RegRow {
    pub fn dim(&self, name: &str) -> Option<&str> {
        self.dims
            .iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }

    /// The id of the reference dimension `name` (`None` if blank). A text that is not an id means a
    /// damaged database and is an error that names the dimension ([`crate::stored_id`]), never «no
    /// card». Read a code dimension with [`RegRow::dim`] and a typed field with [`RegRow::ref_id`].
    pub fn dim_id(&self, name: &str) -> Result<Option<Id>> {
        crate::stored_id(self.dim(name), &format!("вимір «{name}» регістра"))
    }

    /// The id of the reference dimension `F.<dim>` of the register record: `None` if blank. A text
    /// that is not an id means a damaged database and is an error that names the dimension by its
    /// label («вимір «Договір» регістра», [`crate::stored_id`]), never «no card» and never its
    /// code.
    pub fn ref_id<T: ?Sized, O>(&self, dim: crate::typed::FieldId<T, O>) -> Result<Option<Id>> {
        crate::stored_id(
            self.dim(dim.name()),
            &format!("вимір «{}» регістра", dim.label()),
        )
    }

    fn value(&self, name: &str) -> Option<ResValue> {
        self.values.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }

    /// The value of the resource `name` of kind `kind`. A register row carries every resource the
    /// register declares, so a name it does not have (a typo, a renamed resource) or a resource of
    /// another kind is a code error, not zero.
    fn resource(&self, name: &str, kind: &str) -> Result<ResValue> {
        self.value(name).ok_or_else(|| {
            Error::internal(format!(
                "у рядку регістра немає ресурсу «{name}» ({kind}); є: {}",
                self.values
                    .iter()
                    .map(|(n, _)| n.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })
    }

    fn wrong_kind(name: &str, kind: &str) -> Error {
        Error::internal(format!("ресурс «{name}» рядка регістра — не {kind}"))
    }

    /// Amount resource; an error when the row has no amount resource `name`.
    pub fn amount(&self, name: &str) -> Result<Amount> {
        match self.resource(name, "сума")? {
            ResValue::Amount(a) => Ok(a),
            ResValue::Qty(_) | ResValue::Int(_) => Err(Self::wrong_kind(name, "сума")),
        }
    }

    /// Quantity resource; an error when the row has no quantity resource `name`.
    pub fn qty(&self, name: &str) -> Result<Qty> {
        match self.resource(name, "кількість")? {
            ResValue::Qty(q) => Ok(q),
            ResValue::Amount(_) | ResValue::Int(_) => Err(Self::wrong_kind(name, "кількість")),
        }
    }

    /// Integer resource; an error when the row has no integer resource `name`.
    pub fn int(&self, name: &str) -> Result<i64> {
        match self.resource(name, "ціле число")? {
            ResValue::Int(i) => Ok(i),
            ResValue::Amount(_) | ResValue::Qty(_) => Err(Self::wrong_kind(name, "ціле число")),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        for (n, v) in &self.dims {
            m.insert(n.clone(), json!(v));
        }
        for (n, v) in &self.values {
            m.insert(n.clone(), v.to_json());
        }
        Value::Object(m)
    }
}

/// Grouping period of turnovers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Periodicity {
    #[default]
    None,
    Day,
    Month,
}

/// Row of a turnover query.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnoverRow {
    /// First day of the group period (`None` without periodicity).
    pub period: Option<NaiveDate>,
    pub dims: Vec<(String, Option<String>)>,
    /// Sum of receipts (sign +1) per resource.
    pub receipt: RegRow,
    /// Sum of expenses (sign −1) per resource, as positive numbers.
    pub expense: RegRow,
}

impl TurnoverRow {
    pub fn dim(&self, name: &str) -> Option<&str> {
        self.receipt.dim(name)
    }

    /// Net turnover (receipt − expense) of an amount resource; an error when the register has
    /// no amount resource `name`.
    pub fn net_amount(&self, name: &str) -> Result<Amount> {
        Ok(self.receipt.amount(name)? - self.expense.amount(name)?)
    }

    /// Net turnover of a quantity resource; an error when there is no such resource.
    pub fn net_qty(&self, name: &str) -> Result<Qty> {
        Ok(self.receipt.qty(name)? - self.expense.qty(name)?)
    }
}

/// A stored movement (see [`ReadCtx::movements`]).
#[derive(Debug, Clone, PartialEq)]
pub struct StoredMovement {
    pub id: i64,
    pub register: String,
    pub recorder_id: Id,
    pub line_no: i64,
    pub source: MovementSource,
    pub org: Id,
    pub moment: Moment,
    pub sign: i8,
    pub row: RegRow,
    pub attrs: Option<Value>,
}

/// Query of individual movements.
#[derive(Debug, Clone)]
pub struct MovementQuery {
    pub register: String,
    pub org: Id,
    pub filter: DimFilter,
    /// Lower bound: only movements *not* included in this bound (i.e. after it).
    pub after: Option<MomentBound>,
    /// Upper bound: only movements included in this bound.
    pub through: Option<MomentBound>,
    pub source: Option<MovementSource>,
    pub recorder: Option<Id>,
    /// Movements of this recorder are skipped.
    pub exclude_recorder: Option<Id>,
    /// Movements with these sources are skipped.
    pub exclude_sources: Vec<String>,
}

/// Movements left out of a balance or turnover query: one recorder (e.g. the document being
/// recalculated, whose old movements are still stored) and/or sources (e.g. a closing step's
/// own movements during a re-close).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exclude {
    pub recorder: Option<Id>,
    pub sources: Vec<String>,
}

impl Exclude {
    /// Nothing excluded.
    pub fn none() -> Self {
        Self::default()
    }
    /// Movements of one recorder are excluded.
    pub fn recorder(id: Id) -> Self {
        Exclude {
            recorder: Some(id),
            sources: Vec::new(),
        }
    }
    /// Movements of these sources are excluded.
    pub fn sources(sources: &[&str]) -> Self {
        Exclude {
            recorder: None,
            sources: sources.iter().map(|s| s.to_string()).collect(),
        }
    }
    /// Also excludes movements of `source`.
    pub fn and_source(mut self, source: &str) -> Self {
        self.sources.push(source.to_string());
        self
    }

    fn conds(&self, p: &mut SqlParams, prefix: &'static str) -> Vec<Sql> {
        let mut out = Vec::new();
        if let Some(r) = &self.recorder {
            let ph = p.push(*r);
            out.push(crate::sql!("{prefix}recorder_id <> {ph}"));
        }
        if !self.sources.is_empty() {
            let phs: Vec<String> = self.sources.iter().map(|s| p.push(s.clone())).collect();
            out.push(crate::sql!("{prefix}source NOT IN ({})", phs.join(",")));
        }
        out
    }
}

impl MovementQuery {
    pub fn new(register: &str, org: Id) -> Self {
        MovementQuery {
            register: register.to_string(),
            org,
            filter: DimFilter::new(),
            after: None,
            through: None,
            source: None,
            recorder: None,
            exclude_recorder: None,
            exclude_sources: Vec::new(),
        }
    }
    pub fn filter(mut self, filter: DimFilter) -> Self {
        self.filter = filter;
        self
    }
    pub fn after(mut self, bound: MomentBound) -> Self {
        self.after = Some(bound);
        self
    }
    pub fn through(mut self, bound: MomentBound) -> Self {
        self.through = Some(bound);
        self
    }
    pub fn source(mut self, source: &str) -> Self {
        self.source = Some(source.into());
        self
    }
    pub fn recorder(mut self, recorder: Id) -> Self {
        self.recorder = Some(recorder);
        self
    }
    /// Skips the movements of one recorder (e.g. the document being recalculated).
    pub fn exclude_recorder(mut self, recorder: Id) -> Self {
        self.exclude_recorder = Some(recorder);
        self
    }
    /// Skips the movements of a source.
    pub fn exclude_source(mut self, source: &str) -> Self {
        self.exclude_sources.push(source.to_string());
        self
    }
}

/// The parameters of a query (`crate::platform::sql`), where the ledger always found them.
pub(crate) use crate::platform::sql::SqlParams;
use crate::platform::sql::{self, Sql};

/// The filter fixes the first dimension of the register (an equality, a list or `IS NULL`): the
/// key index serves it ([`SqlParams::included_by_key`]).
pub(crate) fn keyed(def: &RegisterDef, filter: &DimFilter) -> bool {
    filter
        .conds()
        .iter()
        // saturate: an unknown dimension is not the first one; `filter_sql` reports it with `?`
        .any(|(dim, _)| def.dim_index(dim).ok() == Some(0))
}

fn filter_sql(def: &RegisterDef, filter: &DimFilter, p: &mut SqlParams) -> Result<Vec<Sql>> {
    let mut out = Vec::new();
    for (dim, cond) in filter.conds() {
        let col = sql::dim(def.dim_index(dim)? + 1);
        match cond {
            DimCond::Eq(v) => {
                let ph = p.push(v.clone());
                out.push(crate::sql!("{col} = {ph}"));
            }
            DimCond::In(vs) => {
                if vs.is_empty() {
                    out.push(Sql::lit("0"));
                } else {
                    let phs: Vec<String> = vs.iter().map(|v| p.push(v.clone())).collect();
                    out.push(crate::sql!("{col} IN ({})", phs.join(",")));
                }
            }
            DimCond::IsNull => out.push(crate::sql!("{col} IS NULL")),
            DimCond::Between(lo, hi) => {
                let (lo, hi) = (p.push(lo.clone()), p.push(hi.clone()));
                out.push(crate::sql!("{col} BETWEEN {lo} AND {hi}"));
            }
        }
    }
    Ok(out)
}

fn read_dims(
    def: &RegisterDef,
    names: &[&str],
    r: &rusqlite::Row<'_>,
    offset: usize,
) -> rusqlite::Result<Vec<(String, Option<String>)>> {
    let _ = def;
    let mut dims = Vec::with_capacity(names.len());
    for (i, n) in names.iter().enumerate() {
        dims.push((n.to_string(), r.get::<_, Option<String>>(offset + i)?));
    }
    Ok(dims)
}

/// Sums the rows with the same dimensions and returns them in dimension order.
fn sum_by_dims(def: &RegisterDef, rows: Vec<RegRow>) -> Vec<RegRow> {
    let mut sums: std::collections::BTreeMap<Vec<(String, Option<String>)>, Vec<i64>> =
        std::collections::BTreeMap::new();
    for row in rows {
        let slot = sums
            .entry(row.dims)
            .or_insert_with(|| vec![0; def.resources.len()]);
        for (s, (_, v)) in slot.iter_mut().zip(&row.values) {
            // saturate: values read back from the database always fit `i64`
            *s += v.storable().unwrap_or(0);
        }
    }
    sums.into_iter()
        .map(|(dims, values)| RegRow {
            dims,
            values: def
                .resources
                .iter()
                .zip(values)
                .map(|(r, v)| (r.name.clone(), ResValue::from_scaled(r.kind, v)))
                .collect(),
        })
        .collect()
}

impl ReadCtx<'_> {
    /// Balance of a register at a bound, grouped by `group_by` dimensions (empty → one total
    /// row). Rows whose resources are all zero are omitted.
    pub fn balance(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        filter: &DimFilter,
        group_by: &[&str],
    ) -> Result<Vec<RegRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "balance");
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        self.balance_excluding(register, org, at, filter, group_by, &Exclude::none())
    }

    /// [`ReadCtx::balance`] without the movements described by `exclude`.
    pub fn balance_excluding(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        filter: &DimFilter,
        group_by: &[&str],
        exclude: &Exclude,
    ) -> Result<Vec<RegRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "balance_excluding");
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        let def = self.app().register_def(register)?;
        // One key of the register (its first dimension), all its movements: the whole months before
        // the month of `at` come from the folds (`drv_core_reg_totals`), and the month of `at` from
        // its movements through the key index. Without one recorder (a document being posted reads
        // its key without itself), it takes the folds less the movements of the recorder before the
        // month (`recorder_before_month`): the folds hold every recorder, and this way a posting
        // does not sum the whole history of its key.
        let by_totals = exclude.sources.is_empty()
            && keyed(def, filter)
            && filter.conds().iter().all(|(_, c)| match c {
                DimCond::Eq(v) => !v.is_empty(),
                DimCond::In(vs) => vs.iter().all(|v| !v.is_empty()),
                DimCond::IsNull | DimCond::Between(..) => false,
            });
        // Taken before the movements of the month are read, so both see one state of the books
        // (`ledger::folds`).
        let folds = if by_totals { Some(self.folds()?) } else { None };
        let month = kernel::Period::of(at.moment().date);
        let mut p = SqlParams::new();
        let reg = p.push(register.to_string());
        let o = p.push(*org);
        let mut conds = vec![format!("register = {reg}"), format!("org_id = {o}")];
        if by_totals {
            // Only the month of `at`: without the unary `+`, the date bounds a range of the index
            // (of the key or of the dates, either way one month), not the whole history of the key.
            conds.push(p.included(at, ""));
            if let Some(before) = month.first_day().pred_opt() {
                conds.push(p.excluded(MomentBound::end_of_day(before), ""));
            }
        } else if keyed(def, filter) {
            conds.push(p.included_by_key(at, ""));
        } else {
            conds.push(p.included(at, ""));
        }
        conds.extend(sql::texts(filter_sql(def, filter, &mut p)?));
        conds.extend(sql::texts(exclude.conds(&mut p, "")));
        let mut dim_cols = Vec::new();
        for g in group_by {
            dim_cols.push(sql::dim(def.dim_index(g)? + 1).to_string());
        }
        let sums: Vec<String> = (1..=def.resources.len())
            .map(|i| format!("SUM(sign * {})", sql::res(i)))
            .collect();
        let select = dim_cols
            .iter()
            .cloned()
            .chain(sums.iter().cloned())
            .collect::<Vec<_>>()
            .join(", ");
        let group = if dim_cols.is_empty() {
            String::new()
        } else {
            format!(" GROUP BY {}", dim_cols.join(", "))
        };
        let sql = format!(
            "SELECT {select} FROM led_core_reg_movements WHERE {}{group}",
            conds.join(" AND ")
        );
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let refs = p.refs();
        let rows = stmt.query_map(refs.as_slice(), |r| {
            let dims = read_dims(def, group_by, r, 0)?;
            let mut values = Vec::new();
            for (i, res) in def.resources.iter().enumerate() {
                let v: Option<i64> = r.get(group_by.len() + i)?;
                values.push((
                    res.name.clone(),
                    // saturate: SQL `SUM` over no movements is NULL, which is a zero resource by definition
                    ResValue::from_scaled(res.kind, v.unwrap_or(0)),
                ));
            }
            Ok(RegRow { dims, values })
        })?;
        let mut rows = rows.collect::<rusqlite::Result<Vec<RegRow>>>()?;
        if let Some(folds) = &folds {
            rows.extend(self.balance_before_month(folds, def, org, month, filter, group_by)?);
            if let Some(recorder) = &exclude.recorder {
                rows.extend(
                    self.recorder_before_month(def, org, recorder, month, filter, group_by)?,
                );
            }
            rows = sum_by_dims(def, rows);
        }
        Ok(rows
            .into_iter()
            .filter(|row| row.values.iter().any(|(_, v)| !v.is_zero()))
            .collect())
    }

    /// The net resources from the movements of register `def` in months before `month`, from the
    /// folds (`drv_core_reg_totals`), grouped by `group_by` (an empty dimension is `None`).
    fn balance_before_month(
        &self,
        folds: &super::folds::Folds<'_>,
        def: &RegisterDef,
        org: &Id,
        month: kernel::Period,
        filter: &DimFilter,
        group_by: &[&str],
    ) -> Result<Vec<RegRow>> {
        let mut p = SqlParams::new();
        let reg = p.push(def.code.clone());
        let o = p.push(*org);
        let m = p.push(month.to_string());
        let mut conds = vec![
            format!("register = {reg}"),
            format!("org_id = {o}"),
            format!("period < {m}"),
        ];
        conds.extend(sql::texts(filter_sql(def, filter, &mut p)?));
        let mut dim_cols = Vec::new();
        for g in group_by {
            dim_cols.push(sql::dim(def.dim_index(g)? + 1).to_string());
        }
        let sums: Vec<String> = (1..=def.resources.len())
            .map(|i| format!("SUM({})", sql::res(i)))
            .collect();
        let select = dim_cols
            .iter()
            .cloned()
            .chain(sums)
            .collect::<Vec<_>>()
            .join(", ");
        let group = if dim_cols.is_empty() {
            String::new()
        } else {
            format!(" GROUP BY {}", dim_cols.join(", "))
        };
        let sql = format!(
            "SELECT {select} FROM drv_core_reg_totals WHERE {}{group}",
            conds.join(" AND ")
        );
        let mut stmt = folds.conn().prepare_cached(&sql)?;
        let refs = p.refs();
        let rows = stmt.query_map(refs.as_slice(), |r| {
            let mut dims = Vec::with_capacity(group_by.len());
            for (i, n) in group_by.iter().enumerate() {
                let v: Option<String> = r.get(i)?;
                dims.push((n.to_string(), v.filter(|v| !v.is_empty())));
            }
            let mut values = Vec::new();
            for (i, res) in def.resources.iter().enumerate() {
                let v: Option<i64> = r.get(group_by.len() + i)?;
                // saturate: SQL `SUM` over no rows is NULL, which is a zero resource by definition
                let v = v.unwrap_or(0);
                values.push((res.name.clone(), ResValue::from_scaled(res.kind, v)));
            }
            Ok(RegRow { dims, values })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The movements of `recorder` in the register `def` before `month`, negated (the part of the
    /// folds that [`ReadCtx::balance_excluding`] leaves out), grouped by `group_by`. Read through
    /// the index of the recorder: a handful of rows, not the history of the key.
    fn recorder_before_month(
        &self,
        def: &RegisterDef,
        org: &Id,
        recorder: &Id,
        month: kernel::Period,
        filter: &DimFilter,
        group_by: &[&str],
    ) -> Result<Vec<RegRow>> {
        let Some(before) = month.first_day().pred_opt() else {
            return Ok(Vec::new());
        };
        let mut p = SqlParams::new();
        let r = p.push(*recorder);
        let reg = p.push(def.code.clone());
        let o = p.push(*org);
        // The unary `+` keeps the register, organization and date conditions out of the choice of
        // index (`movements_sql`), so the index of the recorder, with its handful of rows, is used.
        let mut conds = vec![
            format!("recorder_id = {r}"),
            format!("+register = {reg}"),
            format!("+org_id = {o}"),
            p.included_by_key(MomentBound::end_of_day(before), ""),
        ];
        conds.extend(sql::texts(filter_sql(def, filter, &mut p)?));
        let mut dim_cols = Vec::new();
        for g in group_by {
            dim_cols.push(sql::dim(def.dim_index(g)? + 1).to_string());
        }
        let sums: Vec<String> = (1..=def.resources.len())
            .map(|i| format!("-SUM(sign * {})", sql::res(i)))
            .collect();
        let select = dim_cols
            .iter()
            .cloned()
            .chain(sums)
            .collect::<Vec<_>>()
            .join(", ");
        let group = if dim_cols.is_empty() {
            String::new()
        } else {
            format!(" GROUP BY {}", dim_cols.join(", "))
        };
        let sql = format!(
            "SELECT {select} FROM led_core_reg_movements WHERE {}{group}",
            conds.join(" AND ")
        );
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let refs = p.refs();
        let rows = stmt.query_map(refs.as_slice(), |r| {
            let dims = read_dims(def, group_by, r, 0)?;
            let mut values = Vec::new();
            for (i, res) in def.resources.iter().enumerate() {
                let v: Option<i64> = r.get(group_by.len() + i)?;
                // saturate: SQL `SUM` over no movements is NULL, a zero resource by definition
                let v = v.unwrap_or(0);
                values.push((res.name.clone(), ResValue::from_scaled(res.kind, v)));
            }
            Ok(RegRow { dims, values })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Single-row balance (totals over the filter) — zero row when there are no movements.
    pub fn balance_total(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        filter: &DimFilter,
    ) -> Result<RegRow> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "balance_total");
        self.balance_total_excluding(register, org, at, filter, &Exclude::none())
    }

    /// [`ReadCtx::balance_total`] without the movements described by `exclude`.
    /// The balance of one key of a register at a moment ([`RegKey`]; a bounded read):
    /// [`ReadCtx::balance`] of the key.
    pub fn key_balance(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        key: &RegKey,
        group_by: &[&str],
    ) -> Result<Vec<RegRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "key_balance");
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        let filter = key.filter(self.app().register_def(register)?)?;
        self.balance(register, org, at, &filter, group_by)
    }

    /// [`ReadCtx::key_balance`] without the movements described by `exclude` (a document being
    /// posted reads the balance of its key without its own movements; a bounded read).
    pub fn key_balance_excluding(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        key: &RegKey,
        group_by: &[&str],
        exclude: &Exclude,
    ) -> Result<Vec<RegRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "key_balance_excluding");
        let filter = key.filter(self.app().register_def(register)?)?;
        self.balance_excluding(register, org, at, &filter, group_by, exclude)
    }

    /// The movements of one key of a register ([`RegKey`]; a bounded read), after
    /// `after` (excluded) and through `through` (included) when given, in the order of
    /// [`ReadCtx::movements`].
    pub fn key_movements(
        &self,
        register: &str,
        org: &Id,
        key: &RegKey,
        after: Option<MomentBound>,
        through: Option<MomentBound>,
    ) -> Result<Vec<StoredMovement>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "key_movements");
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        let filter = key.filter(self.app().register_def(register)?)?;
        self.movements(&MovementQuery {
            register: register.to_string(),
            org: *org,
            filter,
            after,
            through,
            source: None,
            recorder: None,
            exclude_recorder: None,
            exclude_sources: Vec::new(),
        })
    }

    /// The total balance of one key of a register at a moment ([`RegKey`]; a bounded read).
    pub fn key_balance_total(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        key: &RegKey,
    ) -> Result<RegRow> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "key_balance_total");
        self.key_balance_total_excluding(register, org, at, key, &Exclude::none())
    }

    /// The total balance of one key of a register without some recorders ([`RegKey`]; a
    /// bounded read).
    pub fn key_balance_total_excluding(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        key: &RegKey,
        exclude: &Exclude,
    ) -> Result<RegRow> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "key_balance_total_excluding",
        );
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "key_balance_total_excluding",
        );
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        let filter = key.filter(self.app().register_def(register)?)?;
        self.balance_total_excluding(register, org, at, &filter, exclude)
    }

    pub fn balance_total_excluding(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        filter: &DimFilter,
        exclude: &Exclude,
    ) -> Result<RegRow> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).

        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "balance_total_excluding",
        );

        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).

        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "balance_total_excluding",
        );
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        let def = self.app().register_def(register)?;
        let rows = self.balance_excluding(register, org, at, filter, &[], exclude)?;
        Ok(rows.into_iter().next().unwrap_or_else(|| RegRow {
            dims: Vec::new(),
            values: def
                .resources
                .iter()
                .map(|r| (r.name.clone(), ResValue::from_scaled(r.kind, 0)))
                .collect(),
        }))
    }

    /// Turnovers for dates `from..=to`.
    #[expect(
        clippy::too_many_arguments,
        reason = "the separate inputs of one step; grouping them is a separate refactor"
    )]
    pub fn turnovers(
        &self,
        register: &str,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        filter: &DimFilter,
        group_by: &[&str],
        periodicity: Periodicity,
    ) -> Result<Vec<TurnoverRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "turnovers");
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        self.turnovers_excluding(
            register,
            org,
            from,
            to,
            filter,
            group_by,
            periodicity,
            &Exclude::none(),
        )
    }

    /// [`ReadCtx::turnovers`] without the movements described by `exclude`.
    #[expect(
        clippy::too_many_arguments,
        reason = "the separate inputs of one step; grouping them is a separate refactor"
    )]
    pub fn turnovers_excluding(
        &self,
        register: &str,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        filter: &DimFilter,
        group_by: &[&str],
        periodicity: Periodicity,
        exclude: &Exclude,
    ) -> Result<Vec<TurnoverRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "turnovers_excluding");
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        let def = self.app().register_def(register)?;
        let mut p = SqlParams::new();
        let reg = p.push(register.to_string());
        let o = p.push(*org);
        let f = p.push(from);
        let t = p.push(to);
        let mut conds = vec![
            format!("register = {reg}"),
            format!("org_id = {o}"),
            format!("date >= {f}"),
            format!("date <= {t}"),
        ];
        conds.extend(sql::texts(filter_sql(def, filter, &mut p)?));
        conds.extend(sql::texts(exclude.conds(&mut p, "")));
        let period_expr = match periodicity {
            Periodicity::None => None,
            Periodicity::Day => Some(Sql::lit("date")),
            Periodicity::Month => Some(Sql::lit("substr(date, 1, 7) || '-01'")),
        };
        let mut group_cols: Vec<String> = Vec::new();
        if let Some(pe) = &period_expr {
            group_cols.push(pe.sql_text().to_string());
        }
        for g in group_by {
            group_cols.push(sql::dim(def.dim_index(g)? + 1).to_string());
        }
        let mut select: Vec<String> = group_cols.clone();
        for i in 1..=def.resources.len() {
            select.push(format!(
                "SUM(CASE WHEN sign = 1 THEN {} ELSE 0 END)",
                sql::res(i)
            ));
            select.push(format!(
                "SUM(CASE WHEN sign = -1 THEN {} ELSE 0 END)",
                sql::res(i)
            ));
        }
        let group = if group_cols.is_empty() {
            String::new()
        } else {
            format!(
                " GROUP BY {} ORDER BY {}",
                group_cols.join(", "),
                group_cols.join(", ")
            )
        };
        let sql = format!(
            "SELECT {} FROM led_core_reg_movements WHERE {}{group}",
            select.join(", "),
            conds.join(" AND ")
        );
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let refs = p.refs();
        let has_period = period_expr.is_some();
        let rows = stmt.query_map(refs.as_slice(), |r| {
            let mut idx = 0;
            let period: Option<NaiveDate> = if has_period {
                idx = 1;
                r.get(0)?
            } else {
                None
            };
            let dims = read_dims(def, group_by, r, idx)?;
            idx += group_by.len();
            let mut rec = Vec::new();
            let mut exp = Vec::new();
            for (i, res) in def.resources.iter().enumerate() {
                let a: Option<i64> = r.get(idx + 2 * i)?;
                let b: Option<i64> = r.get(idx + 2 * i + 1)?;
                rec.push((
                    res.name.clone(),
                    // saturate: SQL `SUM` over no receipts is NULL, which is a zero turnover by definition
                    ResValue::from_scaled(res.kind, a.unwrap_or(0)),
                ));
                exp.push((
                    res.name.clone(),
                    // saturate: SQL `SUM` over no expenses is NULL, which is a zero turnover by definition
                    ResValue::from_scaled(res.kind, b.unwrap_or(0)),
                ));
            }
            Ok(TurnoverRow {
                period,
                dims: dims.clone(),
                receipt: RegRow {
                    dims: dims.clone(),
                    values: rec,
                },
                expense: RegRow { dims, values: exp },
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            let row = row?;
            let nonzero = row
                .receipt
                .values
                .iter()
                .chain(row.expense.values.iter())
                .any(|(_, v)| !v.is_zero());
            if nonzero {
                out.push(row);
            }
        }
        Ok(out)
    }

    /// Individual movements ordered by moment, then id.
    pub fn movements(&self, q: &MovementQuery) -> Result<Vec<StoredMovement>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "movements");
        crate::platform::verdict::capture::note_movements(self.capture_key(), &q.register, &q.org);
        let def = self.app().register_def(&q.register)?;
        let mut p = SqlParams::new();
        let sql = movements_sql(def, q, &mut p)?;
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let refs = p.refs();
        let rows = stmt.query_map(refs.as_slice(), |r| stored_from_row(def, r))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The open keys of the fold of one register's balance «now» (a member
    /// [`super::totals::RegTotalsBy::balance_of`] declared by `derived`) for `org`: the first
    /// dimension of the key and the folded net resources, one row per key with a balance. The cost
    /// is O(open keys), whatever the history, and the result includes every row the connection sees
    /// ([`ReadCtx::folds`]).
    pub fn open_keys(
        &self,
        derived: &crate::platform::storage::tiers::Derived,
        org: &Id,
    ) -> Result<Vec<OpenKey>> {
        use crate::platform::storage::tiers::DerivedKind;
        let (DerivedKind::Fold(fold @ super::totals::Fold::Reg(r)), Some(table)) =
            (&derived.kind, derived.tables.first())
        else {
            return Err(Error::internal(format!(
                "«{}» — не згортка регістру",
                derived.title
            )));
        };
        if r.by_month {
            return Err(Error::internal(format!(
                "«{}» — згортка за місяцями, а не сальдо",
                derived.title
            )));
        }
        let key = fold.key();
        let values = fold.values();
        let (Some(lead), true) = (key.get(1), key.len() == 2) else {
            return Err(Error::internal(format!(
                "«{}»: ключ сальдо — організація й один вимір",
                derived.title
            )));
        };
        let sql = format!(
            "SELECT {lead}, {values} FROM {table} WHERE org_id = ?1 ORDER BY {lead}",
            lead = Sql::lit(lead).sql_text(),
            values = Sql::join(values.iter().map(|v| Sql::lit(v)), ", ").sql_text(),
            table = sql::table(table.name()),
        );
        let folds = self.folds()?;
        let mut stmt = folds.conn().prepare_cached(&sql)?;
        let mut rows = stmt.query(rusqlite::params![org])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let mut v = Vec::with_capacity(values.len());
            for i in 0..values.len() {
                v.push(row.get::<_, i64>(1 + i)?);
            }
            out.push((row.get::<_, String>(0)?, v));
        }
        Ok(out)
    }

    /// The net resources by month of one key of a one-dimension register (`lead`), from the monthly
    /// totals (`drv_core_reg_totals`), going back from the month `through`. `f` gets the months
    /// with movements one by one, the latest first, and stops the read by returning `false`:
    /// walking back to the month where a balance was zero reads only the months after it (one range
    /// of the table's key, with the month last). Includes every row the connection sees
    /// ([`ReadCtx::folds`]).
    pub fn key_months_back(
        &self,
        register: &str,
        org: &Id,
        lead: &str,
        through: kernel::Period,
        mut f: impl FnMut(kernel::Period, [i64; 4]) -> Result<bool>,
    ) -> Result<()> {
        if self.app().register_def(register)?.dims.len() != 1 {
            return Err(Error::internal(format!(
                "регістр «{register}» має не один вимір: місяці ключа читаються за повним ключем"
            )));
        }
        let folds = self.folds()?;
        let mut stmt = folds.conn().prepare_cached(key_months_back_sql(&folds))?;
        let mut rows = stmt.query(rusqlite::params![register, org, lead, through.to_string()])?;
        while let Some(r) = rows.next()? {
            let text: String = r.get(0)?;
            let period = text.parse::<kernel::Period>().map_err(|_| {
                Error::internal(format!(
                    "у підсумках регістру «{register}» некоректний місяць «{text}». Перевірте базу або відновіть її з резервної копії"
                ))
            })?;
            let mut values = [0i64; 4];
            for (i, v) in values.iter_mut().enumerate() {
                *v = r.get(1 + i)?;
            }
            if !f(period, values)? {
                break;
            }
        }
        Ok(())
    }

    /// The movements of a register of an organization dated `from..=to` that match `filter`, in the
    /// order of [`ReadCtx::movements`]. The read uses the date index
    /// `(register, org_id, date, seq)` (`led_core_reg_movements__ix_date`), or the key index when
    /// the filter fixes the first dimension, so it is bounded by the window and never reads the
    /// history of the register (the test `movements_of_period_read_by_the_window`). Both ends of
    /// the window are required.
    pub fn movements_of_period(
        &self,
        register: &str,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        filter: &DimFilter,
    ) -> Result<Vec<StoredMovement>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "movements_of_period");
        self.movements(&period_query(register, org, from, to, filter))
    }
}

/// The query of [`ReadCtx::movements_of_period`].
fn period_query(
    register: &str,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    filter: &DimFilter,
) -> MovementQuery {
    MovementQuery {
        register: register.to_string(),
        org: *org,
        filter: filter.clone(),
        after: Some(MomentBound::start_of_day(from)),
        through: Some(MomentBound::end_of_day(to)),
        ..MovementQuery::new(register, *org)
    }
}

/// The SQL of [`ReadCtx::movements`], with its parameters pushed into `p`.
fn movements_sql(def: &RegisterDef, q: &MovementQuery, p: &mut SqlParams) -> Result<String> {
    let reg = p.push(q.register.clone());
    let o = p.push(q.org);
    // The movements of one recorder: the index `led_core_reg_movements__ix_recorder` holds a
    // handful of rows, but without the statistics of `ANALYZE` the planner picks
    // `reg_movements_date (register, org_id, date, seq)` for the ordering and walks every movement
    // of the register (13,6 млн кроків VM на 720 вхідних ПН). The unary `+` keeps the register and
    // organization conditions out of the choice of index; the rows and their order are the same.
    let plus = if q.recorder.is_some() { "+" } else { "" };
    let mut conds = vec![
        format!("{plus}register = {reg}"),
        format!("{plus}org_id = {o}"),
    ];
    // The movements of one key (the filter fixes the first dimension) in a range of moments are
    // read by the key index, not by going through every movement of the organization's register up
    // to the bound (`included_by_key`; e.g. one employee's history in the payroll check, 468 reads
    // of every accrual of a full database). The rows and their order are the same. A range with a
    // lower bound is bounded by either index (of the key or of the dates), so the unary `+` is kept
    // only for a range open at the start, where the date index would read the history of the whole
    // register (with `+` and a lower bound SQLite would read every movement of the key).
    let keyed_read = q.recorder.is_none() && keyed(def, &q.filter);
    let by_key = keyed_read && q.after.is_none();
    // A key in a range with both bounds: either index bounds it, and without `ANALYZE` the
    // planner's choice follows the order in which the indexes were created (the date index would
    // read every movement of the organization's register in the range: demo_trade,
    // `golden_tests::plans`). The query names the key index; the rows and their order are the same.
    let indexed = if keyed_read && q.after.is_some() {
        " INDEXED BY led_core_reg_movements__ix_key"
    } else {
        ""
    };
    if let Some(a) = q.after {
        conds.push(if by_key {
            p.excluded_by_key(a, "")
        } else {
            p.excluded(a, "")
        });
    }
    if let Some(t) = q.through {
        conds.push(if by_key {
            p.included_by_key(t, "")
        } else {
            p.included(t, "")
        });
    }
    if let Some(s) = &q.source {
        let ph = p.push(s.clone());
        conds.push(format!("source = {ph}"));
    }
    if let Some(r) = &q.recorder {
        let ph = p.push(*r);
        conds.push(format!("recorder_id = {ph}"));
    }
    conds.extend(sql::texts(
        Exclude {
            recorder: q.exclude_recorder,
            sources: q.exclude_sources.clone(),
        }
        .conds(p, ""),
    ));
    conds.extend(sql::texts(filter_sql(def, &q.filter, p)?));
    // `+date` in the order as well: the planner would take the index of dates for it
    let order = if by_key { "+date" } else { "date" };
    // Every column of the declaration, read by position ([`stored_from_row`]).
    Ok(format!(
        "SELECT {cols} FROM led_core_reg_movements{indexed} WHERE {} ORDER BY {order}, seq, id",
        conds.join(" AND "),
        cols = RegMovementRow::SELECT,
    ))
}

impl ReadCtx<'_> {
    /// The net movements of a register by month and key, from the monthly totals
    /// (`drv_core_reg_totals`, [`super::totals`]) including every row the connection sees
    /// ([`ReadCtx::folds`]): one movement per (month, key) with sign +1, the net resources and the
    /// moment at the end of the month's last day, for the months up to the month of `through`,
    /// ordered by month and key. A comparison that adds up a register's movements by key and month
    /// end (`Mirror::month_end_findings`) gets the same result from these as from the movements,
    /// while reading O(keys × months) rows instead of every movement. The recorder, line, source
    /// and attributes are empty.
    pub fn monthly_net_movements(
        &self,
        register: &str,
        org: &Id,
        through: NaiveDate,
    ) -> Result<Vec<StoredMovement>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "monthly_net_movements");
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        let def = self.app().register_def(register)?;
        let folds = self.folds()?;
        let mut stmt = folds.conn().prepare_cached(monthly_totals_sql(&folds))?;
        let last = kernel::Period::of(through).to_string();
        // (month, the six dimensions) → the four net resources, in the order of the query
        let mut sums: std::collections::BTreeMap<(String, [String; 6]), [i64; 4]> =
            std::collections::BTreeMap::new();
        let mut rows = stmt.query(rusqlite::params![register, org, last])?;
        while let Some(r) = rows.next()? {
            let mut dims: [String; 6] = Default::default();
            for (i, d) in dims.iter_mut().enumerate() {
                *d = r.get(1 + i)?;
            }
            let slot = sums.entry((r.get(0)?, dims)).or_default();
            for (i, v) in slot.iter_mut().enumerate() {
                *v += r.get::<_, i64>(1 + at::DIMS.len() + i)?;
            }
        }
        let mut out = Vec::new();
        for ((period, key), resources) in sums {
            let Some(month_end) = month_end_of(&period) else {
                continue;
            };
            let mut dims = Vec::with_capacity(def.dims.len());
            for (d, v) in def.dims.iter().zip(key) {
                dims.push((d.name.clone(), (!v.is_empty()).then_some(v)));
            }
            let mut values = Vec::with_capacity(def.resources.len());
            for (res, v) in def.resources.iter().zip(resources) {
                values.push((res.name.clone(), ResValue::from_scaled(res.kind, v)));
            }
            out.push(StoredMovement {
                id: 0,
                register: def.code.clone(),
                recorder_id: Id::from_u128(0),
                line_no: 0,
                source: MovementSource::of_static(""),
                org: *org,
                moment: Moment::new(month_end, i64::MAX),
                sign: 1,
                row: RegRow { dims, values },
                attrs: None,
            });
        }
        Ok(out)
    }

    /// All movements recorded by a document (any register, any source).
    pub fn recorder_movements(&self, recorder: &Id) -> Result<Vec<StoredMovement>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "recorder_movements");
        let mut stmt = self.conn().prepare_cached(recorder_movements_sql())?;
        let app = self.app();
        let rows = stmt.query_map([recorder], |r| {
            let register: String = r.get(at::REGISTER)?;
            match app.register_def(&register) {
                Ok(def) => stored_from_row(def, r).map(Some),
                // saturate: movements of a register no longer in the program (its module was
                // removed) stay in the database unread, as the dirty keys below skip them
                Err(_) => Ok(None),
            }
        })?;
        let mut out = Vec::new();
        for r in rows {
            if let Some(m) = r? {
                out.push(m);
            }
        }
        super::gl::in_step_order(
            &mut out,
            |a, b| a.register == b.register,
            |m| super::gl::source_rank_of(app, &m.source),
        );
        Ok(out)
    }
}

/// The last day of a `YYYY-MM` month.
fn month_end_of(period: &str) -> Option<NaiveDate> {
    let (y, m) = period.split_once('-')?;
    Some(
        kernel::Period::new(y.parse().ok()?, m.parse().ok()?)
            .ok()?
            .last_day(),
    )
}

/// Positions of a movement's columns in a row read with the `SELECT` generated from its declaration
/// ([`RegMovementRow`], [`crate::platform::ledger::columns::column_at`]), computed at compile time.
mod at {
    use crate::platform::ledger::columns::{BookColumns, RegMovementRow, column_at};
    use crate::platform::sql::Sql;

    const fn at(name: &str) -> usize {
        column_at(<RegMovementRow<'static> as BookColumns>::COLUMNS, name)
    }

    pub const ID: usize = at("id");
    pub const REGISTER: usize = at("register");
    pub const RECORDER: usize = at("recorder_id");
    pub const LINE_NO: usize = at("line_no");
    pub const SOURCE: usize = at("source");
    pub const ORG: usize = at("org_id");
    pub const DATE: usize = at("date");
    pub const SEQ: usize = at("seq");
    pub const SIGN: usize = at("sign");
    /// The six dimensions `d1…d6`.
    pub const DIMS: [usize; 6] = [at("d1"), at("d2"), at("d3"), at("d4"), at("d5"), at("d6")];
    /// The four resources `r1…r4`.
    pub const RESOURCES: [usize; 4] = [at("r1"), at("r2"), at("r3"), at("r4")];
    pub const ATTRS: usize = at("attrs");

    /// The names of the columns at `places`, comma-separated: the dimensions and the resources
    /// of a register as the monthly totals (`drv_core_reg_totals`) keep them too.
    pub fn names(places: &[usize]) -> Sql {
        let columns = <RegMovementRow<'static> as BookColumns>::COLUMNS;
        Sql::join(places.iter().map(|&i| Sql::lit(columns[i].name)), ", ")
    }

    /// ` AND <column> = ''` for each column at `places`: those dimensions empty.
    pub fn empty(places: &[usize]) -> Sql {
        let columns = <RegMovementRow<'static> as BookColumns>::COLUMNS;
        Sql::join(
            places.iter().map(|&i| {
                Sql::join(
                    [
                        Sql::lit(" AND "),
                        Sql::lit(columns[i].name),
                        Sql::lit(" = ''"),
                    ],
                    "",
                )
            }),
            "",
        )
    }
}

/// [`ReadCtx::recorder_movements`]: every column of the movement declaration for one recorder (put in the order of the closing steps after the read, [`super::gl::in_step_order`]).
fn recorder_movements_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "SELECT {cols} FROM led_core_reg_movements WHERE recorder_id = ?1
             ORDER BY register, source <> 'primary', source, line_no, id",
            cols = RegMovementRow::SELECT,
        )
    })
}

/// [`ReadCtx::monthly_net_movements`]: the month, the six dimensions and the four net resources from the totals of a register (?1) of an organization (?2) through a month (?3), ordered by month and key. The totals keep the dimensions and resources of the movements under their names ([`at::names`], `super::totals`).
fn monthly_totals_sql(_: &super::folds::Folds<'_>) -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        let dims = at::names(&at::DIMS);
        format!(
            "SELECT period, {dims}, {resources} FROM drv_core_reg_totals
              WHERE register = ?1 AND org_id = ?2 AND period <= ?3
              ORDER BY period, {dims}",
            dims = dims.sql_text(),
            resources = at::names(&at::RESOURCES).sql_text(),
        )
    })
}

/// An open key of a fold of a register's balance ([`ReadCtx::open_keys`]): its first dimension and
/// the folded net resources.
pub type OpenKey = (String, Vec<i64>);

/// [`ReadCtx::key_months_back`]: the month and the four net resources from the totals of a register (?1) of an organization (?2) by its only dimension (?3), the other dimensions empty, through a month (?4), the latest month first: one range of the primary key of the table.
fn key_months_back_sql(_: &super::folds::Folds<'_>) -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "SELECT period, {resources} FROM drv_core_reg_totals
              WHERE register = ?1 AND org_id = ?2 AND d1 = ?3{rest} AND period <= ?4
              ORDER BY period DESC",
            resources = at::names(&at::RESOURCES).sql_text(),
            rest = at::empty(&at::DIMS[1..]).sql_text(),
        )
    })
}

/// The value of the keyed attribute of the register `def` ([`RegisterDef::keyed_attr`]) in a
/// movement's attributes, as the text of the column `attr_key`: a string as is, any other value as
/// its JSON. `None` if the register keys no attribute or the movement does not have it.
fn attr_key_of(def: &RegisterDef, attrs: Option<&Value>) -> Option<String> {
    let v = attrs?.get(def.keyed_attr.as_deref()?)?;
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
            Some(v.to_string())
        }
    }
}

/// A stored movement whose `attr_key` column differs from the value of its register's keyed
/// attribute in its `attrs` ([`attr_key_of`]): a row written bypassing the movement writer, or a
/// register whose keyed attribute was declared by another build ([`attr_key_mismatches`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttrKeyMismatch {
    /// The rowid of the movement.
    pub id: i64,
    pub register: String,
    pub recorder: String,
    /// The value the row keeps.
    pub stored: Option<String>,
    /// The value its attributes give.
    pub expected: Option<String>,
}

/// The movements of the registers of `app` whose `attr_key` differs from [`attr_key_of`] their
/// `attrs`, at most `limit` of them (all if `None`). The column mirrors the attributes and is
/// technical, so no journal seals it with them. The attributes are read and parsed here in code,
/// not by JSON in SQL. A register that keys no attribute keeps `NULL` in its rows.
pub fn attr_key_mismatches(
    app: &crate::app::App,
    conn: &rusqlite::Connection,
    limit: Option<u32>,
) -> Result<Vec<AttrKeyMismatch>> {
    let mut found: u32 = 0;
    let mut out = Vec::new();
    let mut stmt = conn.prepare_cached(
        "SELECT id, recorder_id, attrs, attr_key FROM led_core_reg_movements
          WHERE register = ?1 AND (attrs IS NOT NULL OR attr_key IS NOT NULL) ORDER BY id",
    )?;
    for def in app.register_defs() {
        let mut rows = stmt.query([&def.code])?;
        while let Some(r) = rows.next()? {
            if limit.is_some_and(|l| found >= l) {
                return Ok(out);
            }
            let attrs: Option<String> = r.get(2)?;
            let stored: Option<String> = r.get(3)?;
            let parsed = match attrs.as_deref().map(serde_json::from_str::<Value>) {
                None => None,
                Some(Ok(v)) => Some(v),
                Some(Err(e)) => {
                    return Err(Error::internal(format!(
                        "рух {} регістру «{}»: атрибути не є JSON: {e}",
                        r.get::<_, i64>(0)?,
                        def.code
                    )));
                }
            };
            let expected = attr_key_of(def, parsed.as_ref());
            if stored != expected {
                found += 1;
                out.push(AttrKeyMismatch {
                    id: r.get(0)?,
                    register: def.code.clone(),
                    recorder: r.get(1)?,
                    stored,
                    expected,
                });
            }
        }
    }
    Ok(out)
}

/// Writes `attr_key` of every movement whose key does not match its attributes
/// ([`attr_key_mismatches`]): the full pass of the database opening and rebuild, like the sort keys
/// of the names (`storage::tiers`), so a build that keys a register differently also keys its old
/// rows. Returns the number of rows written. Only the technical column changes: the sealed columns
/// of a row stay as they are.
pub(crate) fn rekey_attrs(app: &crate::app::App, conn: &rusqlite::Connection) -> Result<usize> {
    let found = attr_key_mismatches(app, conn, None)?;
    for m in &found {
        crate::platform::write_guard::platform_write(|| {
            conn.execute(
                "UPDATE led_core_reg_movements SET attr_key = ?1 WHERE id = ?2",
                rusqlite::params![m.expected, m.id],
            )
        })?;
    }
    Ok(found.len())
}

/// The stored row of the movement `m` of `recorder` under `source` ([`RegMovementRow`]): the
/// dimensions and resources at the register's positions, the attributes as text and the value of
/// the keyed attribute ([`attr_key_of`]).
#[expect(
    clippy::too_many_arguments,
    reason = "the values of a row the callers have already checked against the register"
)]
fn movement_row<'a>(
    register: &'a str,
    recorder: &Recorder,
    source: &'a MovementSource,
    m: &RegMovement,
    moment: Moment,
    dims: &'a [Option<String>; 6],
    res: [i64; 4],
    attrs: Option<&'a str>,
    attr_key: Option<&'a str>,
    author: super::writer::Author,
) -> RegMovementRow<'a> {
    RegMovementRow {
        register,
        recorder_id: recorder.id,
        line_no: m.line_no,
        source,
        org_id: recorder.org,
        date: moment.date,
        seq: moment.seq,
        sign: i64::from(m.sign),
        d1: dims[0].as_deref(),
        d2: dims[1].as_deref(),
        d3: dims[2].as_deref(),
        d4: dims[3].as_deref(),
        d5: dims[4].as_deref(),
        d6: dims[5].as_deref(),
        r1: res[0],
        r2: res[1],
        r3: res[2],
        r4: res[3],
        attrs,
        attr_key,
        author,
    }
}

/// The canonical lines of the stored movements of `recorder` under `source` at the line `line_no`.
/// Rust compares them as bytes with the line of the movement about to be written, as GL entries do
/// (`gl::stored_lines_of_line`).
fn stored_movement_lines(
    conn: &rusqlite::Connection,
    recorder: &Id,
    source: &str,
    line_no: i64,
    register: &str,
) -> Result<Vec<Vec<u8>>> {
    type R = RegMovementRow<'static>;
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let sql = SQL.get_or_init(|| {
        format!(
            "SELECT {} FROM {} WHERE recorder_id = ?1 AND source = ?2 AND line_no = ?3 AND register = ?4",
            R::GUARDED_COLUMNS,
            R::TABLE
        )
    });
    let mut stmt = conn.prepare_cached(sql)?;
    let mut rows = stmt.query(rusqlite::params![recorder, source, line_no, register])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push(super::canonical::stored_line::<R>(r, 0)?);
    }
    Ok(out)
}

/// [`WriteCtx::delete_movements_marked`]: every column of the movement declaration for the movements about to be deleted, of a recorder (?1), a source (?2, `NULL` means any), a line (?3, `NULL` means any) and a register (?4, `NULL` means any).
fn deleted_movements_sql() -> &'static str {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        format!(
            "SELECT {cols} FROM led_core_reg_movements WHERE recorder_id = ?1
               AND (?2 IS NULL OR source = ?2) AND (?3 IS NULL OR line_no = ?3)
               AND (?4 IS NULL OR register = ?4)",
            cols = RegMovementRow::SELECT,
        )
    })
}

/// A stored movement of the register `def` from a row read with the generated `SELECT` of
/// [`RegMovementRow`] ([`at`]).
fn stored_from_row(def: &RegisterDef, r: &rusqlite::Row<'_>) -> rusqlite::Result<StoredMovement> {
    let mut dims = Vec::new();
    for (d, &i) in def.dims.iter().zip(&at::DIMS) {
        dims.push((d.name.clone(), r.get::<_, Option<String>>(i)?));
    }
    let mut values = Vec::new();
    for (res, &i) in def.resources.iter().zip(&at::RESOURCES) {
        let v: i64 = r.get(i)?;
        values.push((res.name.clone(), ResValue::from_scaled(res.kind, v)));
    }
    let attrs: Option<String> = r.get(at::ATTRS)?;
    Ok(StoredMovement {
        id: r.get(at::ID)?,
        register: def.code.clone(),
        recorder_id: r.get(at::RECORDER)?,
        line_no: r.get(at::LINE_NO)?,
        source: r.get(at::SOURCE)?,
        org: r.get(at::ORG)?,
        moment: Moment::new(r.get(at::DATE)?, r.get(at::SEQ)?),
        sign: r.get::<_, i8>(at::SIGN)?,
        row: RegRow { dims, values },
        // The column holds the JSON that the write stored (`insert_movement`); any other text means
        // a damaged row, not a movement without attributes.
        attrs: attrs
            .map(|a| serde_json::from_str(&a))
            .transpose()
            .map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    at::ATTRS,
                    rusqlite::types::Type::Text,
                    e.into(),
                )
            })?,
    })
}

/// `engine.movement_register_granted`: a movement with the source `primary` of a recorder of the
/// type T is written only to a register R among the `related` registers of T: either the owner of T
/// declared R in its `moves` (its own registers and those of the core), or the module of R granted
/// it to T (`AppBuilder::document_moves`). The write path does not matter: the posting, a port the
/// posting calls, a use case. Derived movements (the other sources) are constrained by the limits
/// of their writers (`Calculator::writes`, `ledger/derived.rs`) and, for `related`, by the runner
/// of the accounting scenarios.
pub const MOVEMENT_REGISTER_GRANTED: &str = "engine.movement_register_granted";

/// The verdict of [`MOVEMENT_REGISTER_GRANTED`] on a movement.
enum Grant<'a> {
    /// The register is among the `related` registers of the type (or the type is not judged).
    Granted,
    /// The type (its code in the application) may not move the register.
    Denied(&'a str),
}

/// Whether the document type `ty` may move `register`: a type not registered
/// (`engine.document_type_registered` refuses its documents) and a stub of a test (`skips_rules`)
/// are not judged.
fn movement_granted<'a>(app: &'a crate::app::App, ty: &str, register: &str) -> Grant<'a> {
    let Some(meta) = app.document_meta(ty) else {
        return Grant::Granted;
    };
    let declared = meta.related.iter().any(|r| {
        r.kind == crate::meta::RelatedKind::Register && r.code.as_deref() == Some(register)
    });
    if declared
        || app
            .document_type(ty)
            .is_ok_and(crate::platform::document::skips_rules)
    {
        return Grant::Granted;
    }
    Grant::Denied(meta.code.as_str())
}

/// The recorder of movements: the document they belong to. Every row written for it is booked to
/// its organization (`org_id`) and, unless the row states its own moment, at its moment.
///
/// The fields belong to the engine: a module cannot make up a recorder with an organization other
/// than the document's. It takes the recorder of a document it read ([`Recorder::of`],
/// [`Recorder::at`] for another moment of the rows), of a stored movement
/// ([`StoredMovement::recorder`]) or of a stored costing request
/// ([`crate::document::StoredCostingRequest::recorder`]). A document that a module put together
/// itself with another organization is caught at commit by `engine.entry_org_is_recorder_org` (the
/// rows belong to the organization of the stored document). The tests make a recorder from parts
/// with `engine::testing::recorder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recorder {
    pub(crate) id: Id,
    pub(crate) org: Id,
    pub(crate) moment: Moment,
}

impl Recorder {
    /// The recorder from its parts: the engine only (the posting pipeline, the closing
    /// orchestrator, `engine::testing::recorder`).
    pub(crate) fn new(id: Id, org: Id, moment: Moment) -> Self {
        Recorder { id, org, moment }
    }

    /// The recorder of a document: its id, organization and moment.
    pub fn of(doc: &crate::document::Document) -> Self {
        Recorder::new(doc.id, doc.org, doc.moment())
    }

    /// The same recorder with the rows at another moment (a derived row is dated by the event it
    /// follows, not by the document); the document and its organization stay the same.
    #[must_use]
    pub fn at(self, moment: Moment) -> Self {
        Recorder { moment, ..self }
    }

    /// The id of the document.
    pub fn id(&self) -> Id {
        self.id
    }

    /// The organization the rows are booked on: the document's.
    pub fn org(&self) -> Id {
        self.org
    }

    /// The moment of rows that state none.
    pub fn moment(&self) -> Moment {
        self.moment
    }
}

impl StoredMovement {
    /// The typed attribute `T` of the movement (`None` if it has none); one that cannot be read is
    /// error 1008 ([`super::attrs::attr_in`]).
    pub fn attr<T: super::attrs::Attr>(&self) -> Result<Option<T>> {
        super::attrs::attr_in(self.attrs.as_ref())
    }

    /// The movement's attributes as the structure of its register (the default if there are none);
    /// attributes that cannot be read are error 1008 ([`super::attrs::register_attrs`]).
    pub fn attrs_as<T: super::attrs::RegisterAttrs>(&self) -> Result<T> {
        super::attrs::register_attrs(self.attrs.as_ref())
    }

    /// The movement's recorder at the movement's moment: its document and the organization it is
    /// booked to (for a derived row written for the same document and moment).
    pub fn recorder(&self) -> Recorder {
        Recorder::new(self.recorder_id, self.org, self.moment)
    }
}

impl ReadCtx<'_> {
    /// Whether `recorder` keeps exactly the movement `m` (numbered: `m.line_no` > 0) under
    /// `source` at line `m.line_no`: the columns [`WriteCtx::insert_movement`] would write,
    /// compared with the stored ones (`WriteCtx::replace_changed`).
    pub(crate) fn movement_line_unchanged(
        &self,
        recorder: &Recorder,
        source: &MovementSource,
        m: &RegMovement,
    ) -> Result<bool> {
        let stored =
            stored_movement_lines(self.conn(), &recorder.id, source, m.line_no, &m.register)?;
        let [stored] = stored.as_slice() else {
            return Ok(false);
        };
        let def = self.app().register_def(&m.register)?;
        let mut dims: [Option<String>; 6] = Default::default();
        for (name, value) in &m.dims {
            dims[def.dim_index(name)?] = (!value.is_empty()).then(|| value.clone());
        }
        let mut res = [0i64; 4];
        for (name, value) in &m.values {
            let i = def.resource_index(name)?;
            let Some(v) = value.storable() else {
                return Ok(false);
            };
            res[i] = v;
        }
        // saturate: documented: a movement without its own moment takes the moment of the recorder
        let moment = m.moment.unwrap_or(recorder.moment);
        // The canonical line of the declaration: every `closing_input` and `protected` column of
        // the row that [`WriteCtx::insert_movement`] would write.
        let attrs = m.attrs.as_ref().map(|a| a.to_string());
        let attr_key = attr_key_of(def, m.attrs.as_ref());
        let row = movement_row(
            &def.code,
            recorder,
            source,
            m,
            moment,
            &dims,
            res,
            attrs.as_deref(),
            attr_key.as_deref(),
            // No part of the line: the row is only compared.
            super::writer::Author::COMPARED_ONLY,
        );
        Ok(*stored == row.canonical_line()?)
    }
}

impl WriteCtx<'_> {
    /// Inserts one register movement (validated against the register definition) and marks its key
    /// dirty for calculators. `line_no` 0 is not renumbered here: callers assign numbers. `author`
    /// is the version of the module that writes it ([`super::writer::author`]). A movement
    /// contributed by an extension of another module ([`RegMovement::by`]) belongs to that module
    /// whichever writer passes it on (a posting, a replacement of changed rows, a rewrite by a
    /// calculator, `settlements::split`). This is the only place that applies the rule.
    pub(in crate::platform::ledger) fn insert_movement(
        &mut self,
        recorder: &Recorder,
        source: &MovementSource,
        m: &RegMovement,
        author: super::writer::Author,
    ) -> Result<i64> {
        let author = match &m.by {
            Some(module) => self.author_of(module)?,
            None => author,
        };
        // The shared reads of the rows of this source are now stale.
        self.derived_memo.retain(|(s, _), _| s != source);
        let def = self.app().register_def(&m.register)?.clone();
        if m.sign != 1 && m.sign != -1 {
            return Err(Error::internal(format!(
                "регістр «{}»: знак руху має бути +1 або −1",
                def.code
            )));
        }
        let mut dims: [Option<String>; 6] = Default::default();
        for (name, value) in &m.dims {
            let i = def.dim_index(name)?;
            dims[i] = if value.is_empty() {
                None
            } else {
                Some(value.clone())
            };
        }
        let mut res = [0i64; 4];
        for (name, value) in &m.values {
            let i = def.resource_index(name)?;
            if def.resources[i].kind != value.kind() {
                return Err(Error::internal(format!(
                    "регістр «{}»: ресурс «{name}» має інший тип",
                    def.code
                )));
            }
            res[i] = value.storable().ok_or_else(|| {
                Error::validation(format!(
                    "Регістр «{}»: значення «{}» ({}) перевищує допустиму межу",
                    def.label,
                    def.resources[i].label,
                    value.to_json_text()
                ))
            })?;
        }
        // saturate: documented: a movement without its own moment takes the moment of the recorder
        let moment = m.moment.unwrap_or(recorder.moment);
        // The limits of the calculator or closing step that is writing now.
        self.derived_movement_check(&recorder.id, source, &def.code)?;
        // A document's own movement may go only into a register that its type may move.
        if source.is_primary() {
            self.judge_movement_grant(recorder, &def, moment.date)?;
        }
        self.integrity_before_write(&recorder.id)?;
        // The row of the book-column declaration: `INSERT` and the order of its values are
        // generated from it.
        let attrs = m.attrs.as_ref().map(|a| a.to_string());
        if let Some(text) = &attrs {
            self.check_json_integers(&def.code, Some(&recorder.org), text)?;
        }
        let attr_key = attr_key_of(&def, m.attrs.as_ref());
        let row = movement_row(
            &def.code,
            recorder,
            source,
            m,
            moment,
            &dims,
            res,
            attrs.as_deref(),
            attr_key.as_deref(),
            author,
        );
        super::columns::insert_row::<RegMovementRow<'_>>(self.conn(), &row.insert_params())?;
        let id = store::last_insert_id(self.conn());
        // `engine.period_lock_movements` (Закон № 996-XIV ст. 9 ч. 5, 7)
        self.guard_locked_insert(
            crate::platform::integrity::LockedRow::Movement,
            crate::typed::AnyDocRef(recorder.id),
            &recorder.org,
            moment.date,
            id,
        )?;
        self.touch(&recorder.id);
        self.integrity_after_write(&recorder.id, Some(source.as_str()));
        // The register's movements changed from the date of the row.
        self.note_books(
            &recorder.org,
            super::writer::InputClass::Movements(def.code.clone()),
            moment.date.into(),
        )?;
        // The monthly totals and the balance control apply to every source.
        let signed = res.map(|r| r * i64::from(m.sign));
        self.note_total(super::totals::TotalDelta::Reg(super::totals::RegRow {
            register: def.code.clone(),
            org: recorder.org,
            period: super::totals::period_of(moment.date),
            sign: i64::from(m.sign),
            dims: super::totals::dims6(&dims),
            values: signed,
        }));
        if def.control_negative {
            self.note_control_move(
                &def.code,
                &recorder.org,
                &dims,
                &signed,
                moment,
                &recorder.id,
                source,
            )?;
        }
        self.mark_dirty(DirtyEntry {
            register: def.code.clone(),
            org: recorder.org,
            dims: dims[..def.dims.len()].to_vec(),
            moment,
            part: source.to_string(),
            by_engine: false,
            for_calculator: None,
            recorder: Some(recorder.id),
        });
        Ok(id)
    }

    /// Records the document type of `recorder` for [`MOVEMENT_REGISTER_GRANTED`]: the posting
    /// pipeline knows it, so its movements need no database read.
    pub(crate) fn note_recorder_type(&mut self, recorder: &Id, doc_type: &str) {
        self.integrity_state()
            .ledger
            .recorder_types
            .entry(*recorder)
            .or_insert_with(|| doc_type.to_string());
    }

    /// Applies [`MOVEMENT_REGISTER_GRANTED`] to a movement with the source `primary` of `recorder`
    /// in the register `def`: the register must be among the `related` registers of the recorder's
    /// type. The type comes from the posting pipeline or from one read per recorder and
    /// transaction; the grants are metadata in memory. A recorder that is not a document, an
    /// unregistered type and a test stub (`skips_rules`) are not checked.
    fn judge_movement_grant(
        &mut self,
        recorder: &Recorder,
        def: &RegisterDef,
        date: NaiveDate,
    ) -> Result<()> {
        let app = self.app();
        let known = self
            .integrity_state()
            .ledger
            .recorder_types
            .get(&recorder.id)
            .map(|ty| movement_granted(app, ty, &def.code));
        let granted = match known {
            Some(g) => g,
            None => {
                let ty: Option<String> = rusqlite::OptionalExtension::optional(
                    self.conn()
                        .prepare_cached("SELECT type FROM pri_core_documents WHERE id = ?1")?
                        .query_row([recorder.id], |r| r.get(0)),
                )?;
                let Some(ty) = ty else {
                    return Ok(());
                };
                let g = movement_granted(app, &ty, &def.code);
                self.note_recorder_type(&recorder.id, &ty);
                g
            }
        };
        let Grant::Denied(ty) = granted else {
            return Ok(());
        };
        let Some(meta) = app.document_meta(ty) else {
            return Ok(());
        };
        let text = format!(
            "Документ «{}» записав рух регістру «{}», на який його тип не має дозволу: власник типу оголошує регістр у `moves`, модуль регістру — у дозволі розширення",
            meta.label, def.label
        );
        let finding = crate::platform::integrity::Finding::new(text)
            .org(recorder.org)
            .document(recorder.id)
            .at(date)
            .key(json!({"register": def.code}))
            .details(json!({"register": def.code, "documentType": ty, "module": meta.module}));
        self.write_rule_violation(
            MOVEMENT_REGISTER_GRANTED,
            finding,
            Error::internal(format!(
                "документ `{ty}` рухає регістр `{}`, на який його тип не має дозволу",
                def.code
            )),
        )
    }

    /// Applies [`MOVEMENT_REGISTER_GRANTED`] to a chart of accounts entry with the source `primary`
    /// of `recorder`: the entries are the register of the accounts, and a type writes them only
    /// when it may ([`crate::meta::DocumentTypeMeta::may_write_entries`]: it moves a register or
    /// declared `writes_entries`), so a type whose metadata says `movements: NONE` has none in the
    /// books. The type is the one the posting pipeline noted for the recorder before it writes the
    /// movement set, with no database read (a statement prepared again after every switch of
    /// `query_only` is a cost that demo seeding pays). An entry written another way, an
    /// unregistered type and a test stub are not checked.
    pub(crate) fn judge_entry_grant(&mut self, recorder: &Recorder, date: NaiveDate) -> Result<()> {
        let Some(ty) = self
            .integrity_state()
            .ledger
            .recorder_types
            .get(&recorder.id)
            .cloned()
        else {
            return Ok(());
        };
        let app = self.app();
        let Some(meta) = app.document_meta(&ty) else {
            return Ok(());
        };
        if meta.may_write_entries()
            || app
                .document_type(&ty)
                .is_ok_and(crate::platform::document::skips_rules)
        {
            return Ok(());
        }
        let text = format!(
            "Документ «{}» записав проводку, а його вид документа не має записів обліку: модуль, що веде вид, має оголосити регістри документа або проводки без регістрів",
            meta.label
        );
        let finding = crate::platform::integrity::Finding::new(text)
            .org(recorder.org)
            .document(recorder.id)
            .at(date)
            .key(json!({"register": "gl"}))
            .details(json!({"register": "gl", "documentType": ty, "module": meta.module}));
        self.write_rule_violation(
            MOVEMENT_REGISTER_GRANTED,
            finding,
            Error::internal(format!(
                "документ `{ty}` пише проводку, а його тип не оголошує записів обліку"
            )),
        )
    }

    /// Deletes movements of a recorder (optionally only of a source and/or line) and marks
    /// their keys dirty. Returns the number of deleted rows.
    ///
    /// Used by calculators to replace their own derived rows: keys of rows deleted with the
    /// calculator's own `source` do not re-trigger that calculator.
    pub(in crate::platform::ledger) fn delete_movements(
        &mut self,
        recorder_id: &Id,
        source: Option<&str>,
        line_no: Option<i64>,
    ) -> Result<usize> {
        self.delete_movements_marked(recorder_id, source, line_no, false)
    }

    /// Deletes the movements of one register at a line of a recorder's source and marks their keys
    /// dirty. A line number is unique within a register of a posting, not across its registers:
    /// table rows keep their numbers, and the other movements are numbered 1, 2, …
    pub(in crate::platform::ledger) fn delete_register_line(
        &mut self,
        recorder_id: &Id,
        source: &str,
        line_no: i64,
        register: &str,
    ) -> Result<usize> {
        self.delete_movement_rows(
            recorder_id,
            Some(source),
            Some(line_no),
            Some(register),
            false,
        )
    }

    /// Marks dirty, for the calculator `calculator` only, the keys of the movements of
    /// `recorder` in `registers` (from their moments), as written by `source`: the recorder's
    /// entries on accounts the calculator watches changed (`Calculator::watches_entries`).
    pub(crate) fn mark_recorder_keys_for(
        &mut self,
        recorder: &Id,
        registers: &[&str],
        source: &str,
        calculator: &str,
    ) -> Result<()> {
        self.mark_recorder_keys(recorder, registers, Some((source, calculator)))
    }

    /// Marks the keys of the movements of `recorder` in `registers` dirty from their moments: for
    /// one calculator, by the writer `source` ([`Self::mark_recorder_keys_for`]), or, with `None`,
    /// for every calculator, as the primary data of the recorder.
    pub(crate) fn mark_recorder_keys(
        &mut self,
        recorder: &Id,
        registers: &[&str],
        only: Option<(&str, &str)>,
    ) -> Result<()> {
        // The writer and the calculator, or, for every calculator, the primary data.
        let (source, calculator) = match only {
            Some((source, calculator)) => (source, Some(calculator)),
            None => ("primary", None),
        };
        let mut keys: Vec<DirtyEntry> = Vec::new();
        {
            let app = self.app();
            let mut stmt = self.conn().prepare_cached(
                "SELECT register, org_id, date, seq, d1, d2, d3, d4, d5, d6
                 FROM led_core_reg_movements WHERE recorder_id = ?1",
            )?;
            let rows = stmt.query_map(rusqlite::params![recorder], |r| {
                let register: String = r.get(0)?;
                let mut dims: Vec<Option<String>> = Vec::with_capacity(6);
                for i in 0..6 {
                    dims.push(r.get(4 + i)?);
                }
                Ok((
                    register,
                    r.get::<_, Id>(1)?,
                    Moment::new(r.get(2)?, r.get(3)?),
                    dims,
                ))
            })?;
            for row in rows {
                let (register, org, moment, mut dims) = row?;
                if !registers.contains(&register.as_str()) {
                    continue;
                }
                let Ok(def) = app.register_def(&register) else {
                    continue;
                };
                dims.truncate(def.dims.len());
                keys.push(DirtyEntry {
                    register,
                    org,
                    dims,
                    moment,
                    part: source.to_string(),
                    by_engine: false,
                    for_calculator: calculator.map(str::to_string),
                    // The entries of the recorder changed (rows); the dependents of a sealed
                    // document change without a row of theirs.
                    recorder: calculator.is_some().then_some(*recorder),
                });
            }
        }
        for k in keys {
            self.mark_dirty(k);
        }
        Ok(())
    }

    /// Deletes movements as [`WriteCtx::delete_movements`] does; `by_engine` marks the dirty
    /// keys as removed by the engine (see [`crate::ctx::DirtyEntry::by_engine`]).
    pub(in crate::platform::ledger) fn delete_movements_marked(
        &mut self,
        recorder_id: &Id,
        source: Option<&str>,
        line_no: Option<i64>,
        by_engine: bool,
    ) -> Result<usize> {
        self.delete_movement_rows(recorder_id, source, line_no, None, by_engine)
    }

    /// The delete of [`WriteCtx::delete_movements_marked`], optionally of one register.
    fn delete_movement_rows(
        &mut self,
        recorder_id: &Id,
        source: Option<&str>,
        line_no: Option<i64>,
        register: Option<&str>,
        by_engine: bool,
    ) -> Result<usize> {
        // Movements of a module that the build lacks stay (the mode «модуль відсутній»). This is
        // judged by the rows this deletion takes: those of one register when it names one (a line
        // of a table keeps its number across the registers).
        self.guard_absent_authors(
            super::writer::author::AuthoredTable::Movements,
            recorder_id,
            source,
            line_no,
            register,
        )?;
        // The shared reads of the rows of this source are now stale.
        match source {
            Some(s) => self.derived_memo.retain(|(x, _), _| x != s),
            None => self.derived_memo.clear(),
        }
        // Keys are read with the same conditions as the delete, so replacing one line of a
        // large document does not read every movement of the document.
        let mut keys: Vec<DirtyEntry> = Vec::new();
        // The rows about to go: (register, org, moment, source, all six dims, signed resources).
        type Deleted = (
            String,
            Id,
            Moment,
            String,
            Vec<Option<String>>,
            [i64; 4],
            i64,
        );
        let mut deleted: Vec<Deleted> = Vec::new();
        {
            let app = self.app();
            let mut stmt = self.conn().prepare_cached(deleted_movements_sql())?;
            let rows = stmt.query_map(
                rusqlite::params![recorder_id, source, line_no, register],
                |r| {
                    let register: String = r.get(at::REGISTER)?;
                    let mut dims: Vec<Option<String>> = Vec::with_capacity(at::DIMS.len());
                    for i in at::DIMS {
                        dims.push(r.get(i)?);
                    }
                    // The signed resources (`sign × r`).
                    let sign: i64 = r.get(at::SIGN)?;
                    let mut values = [0i64; 4];
                    for (v, &i) in values.iter_mut().zip(&at::RESOURCES) {
                        let stored: i64 = r.get(i)?;
                        *v = sign
                            .checked_mul(stored)
                            .ok_or(rusqlite::Error::IntegralValueOutOfRange(i, stored))?;
                    }
                    Ok((
                        register,
                        r.get::<_, Id>(at::ORG)?,
                        Moment::new(r.get(at::DATE)?, r.get(at::SEQ)?),
                        r.get::<_, String>(at::SOURCE)?,
                        dims,
                        values,
                        sign,
                    ))
                },
            )?;
            for row in rows {
                let (register, org, moment, src, mut dims, values, sign) = row?;
                deleted.push((
                    register.clone(),
                    org,
                    moment,
                    src.clone(),
                    dims.clone(),
                    values,
                    sign,
                ));
                // Movements of registers no longer registered are deleted but not tracked.
                let Ok(def) = app.register_def(&register) else {
                    continue;
                };
                dims.truncate(def.dims.len());
                keys.push(DirtyEntry {
                    register,
                    org,
                    dims,
                    moment,
                    part: src,
                    by_engine,
                    for_calculator: None,
                    recorder: Some(*recorder_id),
                });
            }
        }
        // What a calculator or a closing step may delete.
        self.derived_delete_check(
            recorder_id,
            source,
            crate::platform::integrity::LockedRow::Movement,
        )?;
        // `engine.period_lock_movements`: movements of the closed period about to go
        self.guard_locked_delete(
            crate::platform::integrity::LockedRow::Movement,
            recorder_id,
            source,
            line_no,
        )?;
        self.integrity_before_write(recorder_id)?;
        let n = crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "DELETE FROM led_core_reg_movements WHERE recorder_id = ?1 AND (?2 IS NULL OR source = ?2)
             AND (?3 IS NULL OR line_no = ?3) AND (?4 IS NULL OR register = ?4)",
                rusqlite::params![recorder_id, source, line_no, register],
            )
        })?;
        if n > 0 {
            self.touch(recorder_id);
            self.integrity_after_write(recorder_id, source);
        }
        // The monthly totals and the control of the balances lose the deleted rows.
        for (register, org, moment, src, dims, values, sign) in deleted {
            // The register's movements changed from the date of the row.
            self.note_books(
                &org,
                super::writer::InputClass::Movements(register.clone()),
                moment.date.into(),
            )?;
            let negated = values.map(|v| -v);
            self.note_total(super::totals::TotalDelta::Reg(super::totals::RegRow {
                register: register.clone(),
                org,
                period: super::totals::period_of(moment.date),
                sign,
                dims: super::totals::dims6(&dims),
                values: negated,
            }));
            self.note_control_move(&register, &org, &dims, &negated, moment, recorder_id, &src)?;
        }
        for k in keys {
            self.mark_dirty(k);
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A damaged reference dimension of a register row is an error that names the dimension by
    /// its label, as the accountant sees it, not by its JSON key; a blank one is
    /// «no card».
    #[test]
    fn a_damaged_reference_dimension_names_its_label() {
        let f = crate::accounting::settlements::SettlementRecord::F;
        let row = RegRow {
            dims: vec![
                ("contract".to_string(), Some("зламано".to_string())),
                ("counterparty".to_string(), None),
            ],
            values: vec![],
        };
        let e = row.ref_id(f.contract).unwrap_err().to_string();
        assert!(e.contains("вимір «Договір» регістра"), "{e}");
        assert!(!e.contains("«contract»"), "{e}");
        assert_eq!(row.ref_id(f.counterparty).unwrap(), None);
    }

    #[test]
    fn movement_builder_and_filters() {
        let m = RegMovement::expense("stock")
            .dim("warehouse", "w")
            .dim_opt("batch", None::<String>)
            .qty("qty", Qty::from_int(2))
            .line(3);
        assert_eq!(m.sign, -1);
        assert_eq!(m.dims, vec![("warehouse".to_string(), "w".to_string())]);
        assert_eq!(m.line_no, 3);
        let f = DimFilter::new()
            .eq_opt("item", Some("i"))
            .eq_opt("batch", None::<&str>)
            .is_null("batch");
        assert_eq!(
            f.conds(),
            &[
                ("item".to_string(), DimCond::Eq("i".into())),
                ("batch".to_string(), DimCond::IsNull)
            ]
        );
    }

    #[test]
    fn row_accessors_and_json() {
        let id = Id::new();
        let row = RegRow {
            dims: vec![
                ("item".into(), Some(id.to_string())),
                ("batch".into(), None),
            ],
            values: vec![
                ("qty".into(), ResValue::Qty(Qty::from_int(5))),
                ("amount".into(), ResValue::Amount(Amount::from_scaled(1050))),
                ("rateBp".into(), ResValue::Int(2000)),
            ],
        };
        assert_eq!(row.dim_id("item").unwrap(), Some(id));
        assert_eq!(row.dim("batch"), None);
        assert_eq!(row.qty("qty").unwrap(), Qty::from_int(5));
        assert_eq!(row.amount("amount").unwrap().to_string(), "10.50");
        assert_eq!(row.int("rateBp").unwrap(), 2000);
        // A resource the register does not have (a typo) is an error, not a zero; so is a resource
        // of another kind.
        let missing = row.amount("missing").unwrap_err().to_string();
        assert!(missing.contains("немає ресурсу «missing»"), "{missing}");
        assert!(missing.contains("amount"), "{missing}");
        assert!(row.qty("amount").is_err());
        assert!(row.int("qty").is_err());
        assert_eq!(
            row.to_json(),
            json!({"item": id.to_string(), "batch": null, "qty": "5.000", "amount": "10.50", "rateBp": 2000})
        );
    }
}

#[cfg(test)]
mod period_tests {
    use super::*;
    use crate::testing::TestApp;

    fn plan(t: &TestApp, filter: &DimFilter) -> Vec<String> {
        let def = t.app.register_def("vat_events").unwrap();
        let q = period_query(
            "vat_events",
            &Id::new(),
            kernel::parse_date("2026-01-01").unwrap(),
            kernel::parse_date("2026-12-31").unwrap(),
            filter,
        );
        let mut p = SqlParams::new();
        let sql = movements_sql(def, &q, &mut p).unwrap();
        let refs = p.refs();
        t.conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map(refs.as_slice(), |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// Movements in a window of dates are read by the date index of the organization's register,
    /// with both ends of the window in the search; with the first dimension in the filter, by the
    /// key index. Never a scan.
    #[test]
    fn movements_of_period_read_by_the_window() {
        let t = TestApp::new();
        for filter in [DimFilter::new(), DimFilter::new().eq("direction", "OUT")] {
            let plan = plan(&t, &filter);
            assert_eq!(plan.len(), 1, "{plan:?}");
            assert!(
                plan[0].starts_with(
                    "SEARCH led_core_reg_movements USING INDEX led_core_reg_movements__ix_date \
                     (register=? AND org_id=? AND (date,seq)>"
                ) && plan[0].contains("AND (date,seq)<"),
                "{plan:?}"
            );
        }
        let plan = plan(
            &t,
            &DimFilter::new().eq("counterparty", Id::new().to_string()),
        );
        assert!(
            plan.iter()
                .any(|l| l.contains("USING INDEX led_core_reg_movements__ix_key")),
            "{plan:?}"
        );
        assert!(!plan.iter().any(|l| l.starts_with("SCAN")), "{plan:?}");
    }
}
