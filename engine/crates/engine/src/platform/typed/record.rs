//! Register records ([`RegisterRecord`], [`InfoRecordValue`]) and report rows
//! ([`ReportRowValues`]): the traits `#[derive(RegisterRecord)]` and `#[derive(ReportRow)]`
//! implement, and the types their fields may have.

use chrono::NaiveDate;
use kernel::{Amount, Id, Period, Qty};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::fields::Row;
use crate::platform::ledger::info::InfoRecord;
use crate::platform::ledger::registers::{
    DimDef, DimFormat, MovementQuery, RegMovement, RegRow, RegisterDef, ResourceKind,
    StoredMovement,
};
use crate::platform::meta::info_meta::InfoRegisterDef;
use crate::platform::report::Column;

use super::refs::{Kind, Ref};
use super::value::FieldValue;

/// The type of a dimension of a register record: its definition and its text in `d1…`.
pub trait DimValue: Sized {
    /// The definition of a dimension of the type (`#[dim(ctor = …)]` replaces it).
    fn dim_def(name: &str, label: &str) -> DimDef;
    /// The text stored in the dimension.
    fn dim_text(&self) -> String;
    /// The value of a stored text (`None` if empty).
    fn from_dim(key: &str, text: Option<&str>) -> Result<Option<Self>>;
}

impl<T: Kind> DimValue for Ref<T> {
    fn dim_def(name: &str, label: &str) -> DimDef {
        DimDef::new(name, label, Some(T::CODE))
    }
    fn dim_text(&self) -> String {
        self.id().to_string()
    }
    fn from_dim(key: &str, text: Option<&str>) -> Result<Option<Self>> {
        match text.filter(|t| !t.is_empty()) {
            None => Ok(None),
            Some(t) => Id::parse(t)
                .map(|id| Some(Ref::new(id)))
                .map_err(|e| Error::field(key, e.to_string())),
        }
    }
}

/// A code dimension (`DimDef::new(name, label, None)`; `#[dim(ctor = code(DimFormat::…))]` or
/// `ctor = enumeration(VALUES)` say what the codes are).
impl DimValue for String {
    fn dim_def(name: &str, label: &str) -> DimDef {
        DimDef::new(name, label, None)
    }
    fn dim_text(&self) -> String {
        self.clone()
    }
    fn from_dim(_key: &str, text: Option<&str>) -> Result<Option<Self>> {
        Ok(text.filter(|t| !t.is_empty()).map(str::to_string))
    }
}

impl DimValue for NaiveDate {
    fn dim_def(name: &str, label: &str) -> DimDef {
        DimDef::code(name, label, DimFormat::Date)
    }
    fn dim_text(&self) -> String {
        self.format("%Y-%m-%d").to_string()
    }
    fn from_dim(key: &str, text: Option<&str>) -> Result<Option<Self>> {
        crate::fields::value::get_date(key, text.map(|t| Value::String(t.into())).as_ref())
    }
}

impl DimValue for Period {
    fn dim_def(name: &str, label: &str) -> DimDef {
        DimDef::code(name, label, DimFormat::Month)
    }
    fn dim_text(&self) -> String {
        self.to_string()
    }
    fn from_dim(key: &str, text: Option<&str>) -> Result<Option<Self>> {
        crate::fields::value::get_period(key, text.map(|t| Value::String(t.into())).as_ref())
    }
}

/// A dimension value whose stored text ([`DimValue::dim_text`]) sorts like the value itself: a
/// month `YYYY-MM` or a date `YYYY-MM-DD` (four-digit years). A range of values is then a range of
/// texts, which [`crate::registers::DimFilter::between`] reads as one index range. A type whose
/// text does not sort this way (a reference, a code) has no range.
pub trait OrderedDim: DimValue + Ord {}

impl OrderedDim for NaiveDate {}

impl OrderedDim for Period {}

/// The type of a resource of an accumulation register.
pub trait ResourceValue: Sized {
    const KIND: ResourceKind;
    /// Adds the resource to the movement.
    fn put(&self, mv: RegMovement, name: &str) -> RegMovement;
    /// The resource of a row of a virtual table; an error when the row has no such resource
    /// (not a zero).
    fn get(row: &RegRow, name: &str) -> Result<Self>;
}

impl ResourceValue for Amount {
    const KIND: ResourceKind = ResourceKind::Amount;
    fn put(&self, mv: RegMovement, name: &str) -> RegMovement {
        mv.amount(name, *self)
    }
    fn get(row: &RegRow, name: &str) -> Result<Self> {
        row.amount(name)
    }
}

impl ResourceValue for Qty {
    const KIND: ResourceKind = ResourceKind::Qty;
    fn put(&self, mv: RegMovement, name: &str) -> RegMovement {
        mv.qty(name, *self)
    }
    fn get(row: &RegRow, name: &str) -> Result<Self> {
        row.qty(name)
    }
}

impl ResourceValue for i64 {
    const KIND: ResourceKind = ResourceKind::Int;
    fn put(&self, mv: RegMovement, name: &str) -> RegMovement {
        mv.int(name, *self)
    }
    fn get(row: &RegRow, name: &str) -> Result<Self> {
        row.int(name)
    }
}

/// A record of an accumulation register: `#[derive(RegisterRecord)]` with
/// `#[register(code = …, label = …, balance | turnover)]`. The register definition is generated
/// from the structure; a movement is the record with a sign:
/// `tx.movement(SettlementMove { … }.receipt())`.
pub trait RegisterRecord: Sized {
    /// Register code.
    const CODE: &'static str;
    /// The definition of the register (`app.register_register(T::register_def())`).
    fn register_def() -> RegisterDef;
    /// The record as a movement with the given sign (+1 receipt, −1 expense).
    fn movement(&self, sign: i8) -> RegMovement;
    /// The movement with `sign = +1`.
    fn receipt(&self) -> RegMovement {
        self.movement(1)
    }
    /// The movement with `sign = −1`.
    fn expense(&self) -> RegMovement {
        self.movement(-1)
    }
    /// The record read from a row of a virtual table (a balance, a turnover) that has all the
    /// dimensions of the record.
    fn from_reg_row(row: &RegRow) -> Result<Self>;

    /// [`RegisterRecord::from_reg_row`] with the currencies of the resources in a currency
    /// (`#[resource(currency_of = Self::F.contract)]`). The currency of a reference dimension is in
    /// the database; a `Currency` code dimension is read without it.
    fn from_reg_row_in(row: &RegRow, currencies: &super::Currencies<'_>) -> Result<Self> {
        let _ = currencies;
        Self::from_reg_row(row)
    }

    /// The record of a stored movement: its dimensions, resources and the attributes of the
    /// movement (`#[attr(…)]`; a row of a balance has none of them).
    fn from_movement(m: &StoredMovement) -> Result<Self> {
        Self::from_movement_in(m, &super::Currencies::none())
    }

    /// [`RegisterRecord::from_movement`] with the currencies of the resources in a currency.
    fn from_movement_in(m: &StoredMovement, currencies: &super::Currencies<'_>) -> Result<Self> {
        Self::from_reg_row_in(&m.row, currencies)
    }
}

impl crate::ctx::ReadCtx<'_> {
    /// The balance at `at` of the register of record `R`, by all the dimensions of the record,
    /// returned as records: `ctx.balance_of::<SettlementMove>(&org, at,
    /// &DimFilter::new().dim(SettlementMove::F.counterparty, &cp))`. The type names the register,
    /// and the filter names its dimensions through `F`.
    pub fn balance_of<R: RegisterRecord>(
        &self,
        org: &Id,
        at: kernel::MomentBound,
        filter: &crate::platform::ledger::registers::DimFilter,
    ) -> Result<Vec<R>> {
        let def = R::register_def();
        let dims: Vec<&str> = def.dims.iter().map(|d| d.name.as_str()).collect();
        let currencies = self.currencies();
        self.balance(R::CODE, org, at, filter, &dims)?
            .iter()
            .map(|row| R::from_reg_row_in(row, &currencies))
            .collect()
    }
}

impl crate::ctx::ReadCtx<'_> {
    /// The stored movements of the register of record `R` (`query.register` is set to `R::CODE`),
    /// each with its record, including the attributes of the movement.
    pub fn movements_of<R: RegisterRecord>(
        &self,
        query: MovementQuery,
    ) -> Result<Vec<(StoredMovement, R)>> {
        let query = MovementQuery {
            register: R::CODE.to_string(),
            ..query
        };
        let currencies = self.currencies();
        self.movements(&query)?
            .into_iter()
            .map(|m| {
                let r = R::from_movement_in(&m, &currencies)?;
                Ok((m, r))
            })
            .collect()
    }
}

/// The stored parts of an information record.
pub struct InfoParts<'a> {
    pub dims: &'a [Option<String>; 3],
    pub value: &'a Value,
}

/// A record of an information register: `#[derive(RegisterRecord)]` with
/// `#[register(code = …, label = …, info, overlap = exclusive, class = closing_input)]`. Dimensions
/// are marked `#[dim]`, and the keys of the JSON value `#[value]`.
pub trait InfoRecordValue: Sized {
    /// Register code.
    const CODE: &'static str;
    fn info_def() -> InfoRegisterDef;
    /// The dimensions `d1…d3`.
    fn dims(&self) -> [Option<String>; 3];
    /// The JSON value.
    fn value(&self) -> Value;
    /// The record built from its stored parts.
    fn from_parts(parts: &InfoParts<'_>) -> Result<Self>;
    /// The record read from a stored information record.
    fn from_record(r: &InfoRecord) -> Result<Self> {
        Self::from_parts(&InfoParts {
            dims: &r.dims,
            value: &r.value,
        })
    }
}

/// A column type of a report row: the column type of `Column` (`amount`, `date`, …) and the cell
/// (the JSON of the value; for a code enum, its label).
pub trait ColumnValue: FieldValue {
    const COL_TYPE: &'static str;
    /// The cell of the value.
    fn cell(&self) -> Value {
        self.write_value()
    }
    /// Whether a flow column leaves the value blank (a zero amount or quantity: `ReportRow::put`,
    /// like `ReportRow::amount`).
    fn blank_in_flow(&self) -> bool {
        false
    }
}

impl ColumnValue for Amount {
    const COL_TYPE: &'static str = "amount";
    fn blank_in_flow(&self) -> bool {
        self.is_zero()
    }
}
impl ColumnValue for Qty {
    const COL_TYPE: &'static str = "qty";
    fn blank_in_flow(&self) -> bool {
        self.is_zero()
    }
}
impl ColumnValue for kernel::Price {
    const COL_TYPE: &'static str = "price";
}
impl ColumnValue for kernel::Rate {
    const COL_TYPE: &'static str = "rate";
}
impl ColumnValue for NaiveDate {
    const COL_TYPE: &'static str = "date";
}
impl ColumnValue for i64 {
    const COL_TYPE: &'static str = "int";
}
impl ColumnValue for String {
    const COL_TYPE: &'static str = "string";
}

/// The totals of a report: `#[derive(ReportTotals)]` with `#[totals(of = Row)]`. Each field is a
/// column of the row structure `Row` with the same type (otherwise it does not compile), so a total
/// for a column the report lacks cannot be written: `result.set_totals(&MyTotals { … })`.
pub trait ReportTotalsValues {
    /// The cells of the totals (a blank `Option` gives no cell).
    fn cells(&self) -> Row;
}

/// A row of a report: `#[derive(ReportRow)]`. The columns come from the structure; a column
/// without a value or a value without a column cannot be written.
pub trait ReportRowValues {
    /// The columns of the report.
    fn columns() -> Vec<Column>;
    /// The cells of the row.
    fn cells(&self) -> Row;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stored texts of months and dates must sort like the values ([`OrderedDim`]), across a
    /// year and across months of different lengths, so that a range of values is a range of texts.
    #[test]
    fn the_texts_of_months_and_dates_order_as_the_values() {
        let months: Vec<Period> = [
            "2025-09", "2025-10", "2025-12", "2026-01", "2026-02", "2026-11",
        ]
        .iter()
        .map(|m| m.parse().expect("month"))
        .collect();
        for a in &months {
            for b in &months {
                assert_eq!(a.cmp(b), a.dim_text().cmp(&b.dim_text()), "{a} {b}");
            }
        }
        let dates: Vec<NaiveDate> = [
            "2025-09-30",
            "2025-10-01",
            "2025-12-31",
            "2026-01-01",
            "2026-02-09",
        ]
        .iter()
        .map(|d| d.parse().expect("date"))
        .collect();
        for a in &dates {
            for b in &dates {
                assert_eq!(a.cmp(b), a.dim_text().cmp(&b.dim_text()), "{a} {b}");
            }
        }
    }
}
