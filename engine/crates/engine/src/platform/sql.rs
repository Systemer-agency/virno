//! Pieces of SQL text built from values. A query is a constant text with `?N` parameters; a value
//! of a request is a parameter, never text. Anything that code substitutes into query text with
//! `format!`, `write!` or `push_str` is a constant (`SCREAMING_CASE`), a number or a helper of this
//! module; `cargo xtask check-deps sql-format` enforces this:
//!
//! - [`table`], [`col`]: a table or column name written in the code (`&'static str`: a request
//!   cannot supply one); [`field`]: a field name from the metadata;
//! - [`dim`], [`res`]: a dimension column (`d1`…`d6`) or a resource column (`r1`…`r4`) of
//!   `led_core_reg_movements` / `drv_core_reg_totals`, by number;
//! - [`ph`]: a placeholder `?N` by number; [`json_list`]: the list of an `IN` as one JSON parameter
//!   `?N`; [`dir`]: a sort direction; [`int`]: a number;
//! - [`SqlParams`]: the parameters of a query. [`SqlParams::push`] returns the placeholder for a
//!   value, [`SqlParams::push_list`] the list `(?1,?2)` of an `IN`, [`SqlParams::json_in`] and
//!   [`SqlParams::ids_in`] an `IN` over one JSON parameter read with `json_each`,
//!   [`SqlParams::included`] / [`SqlParams::excluded`] a bound of moments.
//!
//! The rule does not scan this module: it is the only place that turns a value into SQL text, and
//! its tests check what each helper writes.

use std::collections::HashSet;
use std::fmt;

use kernel::{Id, MomentBound};
use rusqlite::ToSql;
use serde_json::Value;

use crate::meta::FieldMeta;

/// A table named in the code.
pub fn table(name: &'static str) -> &'static str {
    name
}

/// A column named in the code.
pub fn col(name: &'static str) -> &'static str {
    name
}

/// The field name `name` from the metadata `fields`, if there is such a field and its name is an
/// identifier (letters, digits, `_`); otherwise `None`, so a name from a request that names no
/// field never reaches query text.
pub fn field<'m>(fields: &'m [FieldMeta], name: &str) -> Option<&'m str> {
    fields
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.name.as_str())
        .filter(|n| is_identifier(n))
}

/// A code written in the source (`vat.invoices`, a register code that a fold of the derived data
/// filters by) as a quoted SQL literal: only letters, digits, `_` and `.`, otherwise it panics. It
/// is a code from a declaration, never a value of a request.
pub fn code_lit(code: &'static str) -> Sql {
    assert!(
        !code.is_empty()
            && code
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.'),
        "not a code: {code}"
    );
    Sql::from_checked(format!("'{code}'"))
}

/// Letters, digits and `_`, not empty.
pub fn is_identifier(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A numbered column of `led_core_reg_movements` / `drv_core_reg_totals`: `d<n>` or `r<n>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Column {
    kind: char,
    n: usize,
}

impl fmt::Display for Column {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.kind, self.n)
    }
}

/// The column of dimension number `n` (from 1): `d<n>`.
pub fn dim(n: usize) -> Column {
    Column { kind: 'd', n }
}

/// The column of resource number `n` (from 1): `r<n>`.
pub fn res(n: usize) -> Column {
    Column { kind: 'r', n }
}

/// A nullable key column with `NULL` read as `''`, written exactly as the expression index of the
/// schema writes it: `coalesce(<col>, '')` of `pri_core_info_records__ix_key` (`schema.rs`). SQLite
/// uses an expression index only for the same expression (`ifnull` would not match `coalesce`), so
/// a query that should use the index compares the column through this helper. `coalesce` works the
/// same way in PostgreSQL.
pub fn index_key(col: &'static str) -> String {
    format!("coalesce({col}, '')")
}

/// ` INDEXED BY <table>__ix_<what>`: pins a read to the index from the table's declaration
/// ([`crate::platform::storage::Table::index`]), so renaming the index also changes the read (two
/// indexes with an equal estimate tie on a database without statistics, `golden_tests::plans`).
pub fn indexed_by(table: &crate::platform::storage::Table, what: &'static str) -> String {
    format!(" INDEXED BY {}", table.index(what))
}

/// The placeholder of parameter number `n` (from 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Placeholder(usize);

impl fmt::Display for Placeholder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "?{}", self.0)
    }
}

/// `?<n>`.
pub fn ph(n: usize) -> Placeholder {
    Placeholder(n)
}

/// `(SELECT value FROM json_each(?<n>))`: the list of an `IN` passed as one parameter, a JSON array
/// (the ids of a batch of recorders).
pub fn json_list(n: usize) -> String {
    format!("(SELECT value FROM json_each({}))", ph(n))
}

/// `ASC` or `DESC`.
pub fn dir(ascending: bool) -> &'static str {
    if ascending { "ASC" } else { "DESC" }
}

/// An integer type: a number in the text of a query is no injection.
pub trait Int: fmt::Display + Copy + private::Sealed {}

mod private {
    pub trait Sealed {}
}

macro_rules! ints {
    ($($t:ty),*) => {$(
        impl private::Sealed for $t {}
        impl Int for $t {}
    )*};
}
ints!(i32, i64, u8, u32, usize);

/// A number in the text (`LIMIT 50`, `WHEN ?3 THEN 2`): the type is the guarantee.
pub fn int<N: Int>(n: N) -> N {
    n
}

/// A piece of query text that a function builds for its caller (a condition, an expression, a
/// tail). Only this module and the macro [`sql!`](crate::sql) create one, and the rule `sql-format`
/// checks the template of every `sql!`, in any shape, as it checks one of `format!`. So a piece
/// consists only of constants, helpers of this module, placeholders and other pieces, and its
/// caller substitutes it ([`Sql::sql_text`]) without the rule following the call. It has no
/// `Display`: a piece goes into a template only through `sql_text`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct Sql(String);

impl Sql {
    /// A text written in the code.
    pub fn lit(text: &'static str) -> Sql {
        Sql(text.to_string())
    }

    /// The pieces with `sep` (`" AND "`, `", "`) between them.
    pub fn join(parts: impl IntoIterator<Item = Sql>, sep: &'static str) -> Sql {
        Sql(parts.into_iter().map(|p| p.0).collect::<Vec<_>>().join(sep))
    }

    /// The text, to substitute into a template or to prepare.
    pub fn sql_text(&self) -> &str {
        &self.0
    }

    /// The piece [`sql!`](crate::sql) made of its checked template; the rule `sql-format` refuses
    /// a call of it anywhere else.
    #[doc(hidden)]
    pub fn from_checked(text: String) -> Sql {
        Sql(text)
    }
}

/// The expression of a search key of form A: the text from the key generator
/// ([`store::keys::DocHeaderKey::expr`]), the same as in its index, so the planner uses the index.
pub fn key_expr(key: &store::keys::DocHeaderKey) -> Sql {
    Sql(key.expr())
}

/// The condition of the partial index of a key of search of form A
/// ([`store::keys::DocHeaderKey::condition`]): a query of the key names it whole.
pub fn key_condition(key: &store::keys::DocHeaderKey) -> Sql {
    Sql(key.condition())
}

/// The index name of a search key of form A, for `INDEXED BY`
/// ([`store::keys::DocHeaderKey::index_name`]).
pub fn key_index(key: &store::keys::DocHeaderKey) -> Sql {
    Sql(key.index_name())
}

/// The value of header field `field` of the document `alias` in a query, as the key generator
/// writes it ([`store::keys::header_value`]); `None` if it is not a plain name.
pub fn header_value(alias: &'static str, field: &str) -> Option<Sql> {
    store::keys::header_value(alias, field).map(Sql)
}

/// `type IN ('a', 'b')` for the types that declared a search key of form A that is not a reference
/// (their codes are plain names, checked by the key generator); for a reference, `1` (its index
/// holds every type).
pub fn key_types(key: &store::keys::DocHeaderKey) -> Sql {
    if key.is_reference() {
        return Sql::lit("1");
    }
    let lits: Vec<String> = key.types.iter().map(|t| format!("'{t}'")).collect();
    Sql(format!("type IN ({})", lits.join(", ")))
}

/// The expression of a search key of the cards: the text from the key generator
/// ([`store::keys::CardFieldKey::expr`]), the same as in its index.
pub fn card_key_expr(key: &store::keys::CardFieldKey) -> Sql {
    Sql(key.expr())
}

/// The value of a card key for the `pri_core_catalog_items` row being read, inside a correlated
/// subquery over the same table ([`store::keys::CardFieldKey::expr_of`]).
pub fn card_key_value_of_row(key: &store::keys::CardFieldKey) -> Sql {
    Sql(key.expr_of("pri_core_catalog_items"))
}

/// The value of field `field`, which is not a key, for the `pri_core_catalog_items` row being read
/// ([`store::keys::card_field_value`]): used to order a list by one of its columns. `None` if it is
/// not a plain name.
pub fn card_field_of_row(field: &str) -> Option<Sql> {
    store::keys::card_field_value("pri_core_catalog_items", field).map(Sql)
}

/// The condition of the partial index of a key of the cards
/// ([`store::keys::CardFieldKey::condition`]): a query of the key names it whole.
pub fn card_key_condition(key: &store::keys::CardFieldKey) -> Sql {
    Sql(key.condition())
}

/// The index name of a card key, for `INDEXED BY` ([`store::keys::CardFieldKey::index_name`]).
pub fn card_key_index(key: &store::keys::CardFieldKey) -> Sql {
    Sql(key.index_name())
}

/// `type IN (…)` of the catalogs that declared a key of the cards.
pub fn card_key_types(key: &store::keys::CardFieldKey) -> Sql {
    Sql(key.types_condition())
}

/// The texts of pieces, for a list of conditions joined later.
pub fn texts(pieces: impl IntoIterator<Item = Sql>) -> impl Iterator<Item = String> {
    pieces.into_iter().map(|p| p.0)
}

/// A piece of SQL ([`Sql`]) from a template, as `format!`: the rule `sql-format` checks each of
/// its substitutions (a constant, a helper of `sql`, a placeholder, the text of another piece).
#[macro_export]
macro_rules! sql {
    ($($arg:tt)*) => {
        $crate::platform::sql::Sql::from_checked(format!($($arg)*))
    };
}

/// The parameters of a query being built: each value gets its placeholder `?N`.
pub(crate) struct SqlParams {
    pub values: Vec<Box<dyn ToSql>>,
}

impl SqlParams {
    pub fn new() -> Self {
        SqlParams { values: Vec::new() }
    }

    /// Adds a parameter and returns its placeholder.
    pub fn push(&mut self, v: impl ToSql + 'static) -> String {
        self.values.push(Box::new(v));
        format!("?{}", self.values.len())
    }

    /// The list `(?a,?b,…)` of new parameters, for `IN`.
    pub fn push_list<T: ToSql + 'static>(&mut self, values: impl IntoIterator<Item = T>) -> String {
        let phs: Vec<String> = values.into_iter().map(|v| self.push(v)).collect();
        format!("({})", phs.join(","))
    }

    pub fn refs(&self) -> Vec<&dyn ToSql> {
        self.values.iter().map(|b| b.as_ref()).collect()
    }

    /// `expr IN (values)` (or «not in», where a missing value matches); the values are one JSON
    /// parameter read with `json_each`. An empty list matches nothing (everything for «not in»).
    /// `expr` is a column or a piece from the key generator (`store::keys`).
    pub fn json_in(&mut self, expr: &str, values: &[Value], negate: bool) -> String {
        if values.is_empty() {
            return if negate { "1" } else { "0" }.to_string();
        }
        let arr = self.push(Value::Array(values.to_vec()).to_string());
        if negate {
            format!("({expr} IS NULL OR {expr} NOT IN (SELECT value FROM json_each({arr})))")
        } else {
            format!("{expr} IN (SELECT value FROM json_each({arr}))")
        }
    }

    /// `column IN (ids)` / `NOT IN` with the ids as one JSON parameter.
    pub fn ids_in(&mut self, column: &'static str, ids: &HashSet<Id>, negate: bool) -> String {
        let mut list: Vec<String> = ids.iter().map(Id::to_string).collect();
        list.sort();
        self.json_in(
            column,
            &list.into_iter().map(Value::String).collect::<Vec<_>>(),
            negate,
        )
    }

    /// Condition "the row is included in the bound" for the columns `date`/`seq` (with a
    /// prefix: `""`, `"m."`).
    pub fn included(&mut self, bound: MomentBound, prefix: &'static str) -> String {
        let (d, s) = self.moment(bound);
        let op = match bound {
            MomentBound::Before(_) => "<",
            MomentBound::Through(_) => "<=",
        };
        format!("({prefix}date, {prefix}seq) {op} ({d}, {s})")
    }

    /// [`SqlParams::included`] for a query whose conditions fix the first dimension (`d1`) of the
    /// register. `+date` keeps SQLite off the date index (`led_core_reg_movements__ix_date`), which
    /// without `ANALYZE` it prefers for any range of moments, and on the key index
    /// (`led_core_reg_movements__ix_key`). The balance of one key at a recent moment then reads the
    /// history of that key, not every movement of the organization's register up to the moment. The
    /// condition is the same.
    pub fn included_by_key(&mut self, bound: MomentBound, prefix: &'static str) -> String {
        let (d, s) = self.moment(bound);
        let op = match bound {
            MomentBound::Before(_) => "<",
            MomentBound::Through(_) => "<=",
        };
        format!("(+{prefix}date, {prefix}seq) {op} ({d}, {s})")
    }

    /// [`SqlParams::excluded`] for a query whose conditions fix the first dimension (`d1`) of the
    /// register; it uses the key index, like [`SqlParams::included_by_key`]. The condition is the
    /// same.
    pub fn excluded_by_key(&mut self, bound: MomentBound, prefix: &'static str) -> String {
        let (d, s) = self.moment(bound);
        let op = match bound {
            MomentBound::Before(_) => ">=",
            MomentBound::Through(_) => ">",
        };
        format!("(+{prefix}date, {prefix}seq) {op} ({d}, {s})")
    }

    /// Condition "the row is not included in the bound".
    pub fn excluded(&mut self, bound: MomentBound, prefix: &'static str) -> String {
        // The complement of `included` written as a range of the indexes on `(…, date, seq)` (`NOT`
        // over a row value is not a range); `date` and `seq` are never NULL.
        let (d, s) = self.moment(bound);
        let op = match bound {
            MomentBound::Before(_) => ">=",
            MomentBound::Through(_) => ">",
        };
        format!("({prefix}date, {prefix}seq) {op} ({d}, {s})")
    }

    /// The `ORDER BY` terms, as `(expression, ascending)`, for the value of a card field (`value`
    /// is the key generator's expression, [`card_field_of_row`]: a list column or a card key), by
    /// field kind: numbers numerically, references by the name of the referenced item, enums by
    /// label, text in Ukrainian order. Empty values go last in both directions.
    pub fn order_by_key(
        &mut self,
        value: Sql,
        f: &FieldMeta,
        ascending: bool,
    ) -> Vec<(String, bool)> {
        use crate::meta::{FieldKind, RefKind};
        let value = value.0;
        let key = match f.kind {
            FieldKind::Int
            | FieldKind::Decimal
            | FieldKind::Amount
            | FieldKind::Qty
            | FieldKind::Price
            | FieldKind::Rate => format!("CAST({value} AS REAL)"),
            FieldKind::Bool => value,
            FieldKind::Ref if f.ref_kind == Some(RefKind::Document) => {
                format!(
                    "(SELECT d.date || ' ' || d.number FROM pri_core_documents d WHERE d.id = {value})"
                )
            }
            // The stored sort key of the referenced card's name (`name_key = ukey(name)`).
            FieldKind::Ref => {
                format!("(SELECT c.name_key FROM pri_core_catalog_items c WHERE c.id = {value})")
            }
            FieldKind::Enum => {
                let mut values: Vec<(String, String)> = f
                    .enum_values
                    .iter()
                    .flatten()
                    .map(|e| (crate::catalog::uk_sort_key(&e.label), e.value.clone()))
                    .collect();
                values.sort();
                if values.is_empty() {
                    format!("ukey(CAST({value} AS TEXT))")
                } else {
                    let arms: Vec<String> = values
                        .into_iter()
                        .enumerate()
                        .map(|(i, (_, v))| format!("WHEN {} THEN {}", self.push(v), int(i)))
                        .collect();
                    format!("(CASE CAST({value} AS TEXT) {} END)", arms.join(" "))
                }
            }
            FieldKind::String
            | FieldKind::Text
            | FieldKind::Date
            | FieldKind::Period
            | FieldKind::Account
            | FieldKind::Composite
            | FieldKind::Analytics
            | FieldKind::CostAddress
            | FieldKind::AnalyticsSplit => format!("ukey(NULLIF(CAST({value} AS TEXT), ''))"),
        };
        vec![
            (format!("({key}) IS NULL"), true),
            (format!("({key})"), ascending),
        ]
    }

    fn moment(&mut self, bound: MomentBound) -> (String, String) {
        let m = bound.moment();
        (self.push(m.date), self.push(m.seq))
    }
}

/// A JSON scalar as a parameter: a bool as `0`/`1`, an integer as such, another number as its
/// text, an array or an object as its JSON text.
pub(crate) fn sql_scalar(v: &Value) -> Box<dyn ToSql> {
    match v {
        Value::Null => Box::new(rusqlite::types::Null),
        Value::Bool(b) => Box::new(i64::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Box::new(i),
            None => Box::new(n.to_string()),
        },
        Value::String(s) => Box::new(s.clone()),
        Value::Array(_) | Value::Object(_) => Box::new(v.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use kernel::Moment;
    use serde_json::json;

    #[test]
    fn columns_placeholders_and_directions() {
        assert_eq!(dim(3).to_string(), "d3");
        assert_eq!(res(1).to_string(), "r1");
        assert_eq!(format!("{}", ph(12)), "?12");
        assert_eq!((dir(true), dir(false)), ("ASC", "DESC"));
        assert_eq!(json_list(1), "(SELECT value FROM json_each(?1))");
        assert_eq!((int(-1_i64), int(2_usize)), (-1, 2));
        assert_eq!(
            (table("led_core_gl_entries"), col("d1")),
            ("led_core_gl_entries", "d1")
        );
    }

    #[test]
    fn a_field_is_a_name_of_the_metadata() {
        let fields = [
            FieldMeta::text("counterparty", "Контрагент"),
            FieldMeta::text("bad name", "Погане ім'я"),
        ];
        assert_eq!(field(&fields, "counterparty"), Some("counterparty"));
        assert_eq!(field(&fields, "x') OR 1 --"), None);
        assert_eq!(field(&fields, "bad name"), None);
    }

    #[test]
    fn values_are_parameters() {
        let mut p = SqlParams::new();
        assert_eq!(p.push("a"), "?1");
        assert_eq!(p.push_list(["x", "y"]), "(?2,?3)");
        assert_eq!(
            p.json_in("code", &[json!("v')"), json!(1)], false),
            "code IN (SELECT value FROM json_each(?4))"
        );
        assert_eq!(
            p.json_in("id", &[json!("v")], true),
            "(id IS NULL OR id NOT IN (SELECT value FROM json_each(?5)))"
        );
        assert_eq!(p.json_in("id", &[], false), "0");
        assert_eq!(p.json_in("id", &[], true), "1");
        assert_eq!(p.ids_in("id", &HashSet::new(), false), "0");
        assert_eq!(p.values.len(), 5);
    }

    #[test]
    fn bounds_of_moments() {
        let m = Moment::new(NaiveDate::from_ymd_opt(2026, 1, 31).unwrap_or_default(), 7);
        let mut p = SqlParams::new();
        assert_eq!(
            p.included(MomentBound::Before(m), ""),
            "(date, seq) < (?1, ?2)"
        );
        assert_eq!(
            p.included_by_key(MomentBound::Through(m), "m."),
            "(+m.date, m.seq) <= (?3, ?4)"
        );
        assert_eq!(
            p.excluded(MomentBound::Through(m), ""),
            "(date, seq) > (?5, ?6)"
        );
    }
}
