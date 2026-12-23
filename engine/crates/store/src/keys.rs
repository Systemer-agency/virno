//! The generator of form A search keys: a single-valued key field of a card's data or of a document
//! header is indexed by a **partial index of the database** over the field's expression, which
//! SQLite maintains in the same statement that writes the row. So uniqueness (a counterparty's
//! ЄДРПОУ code, an individual's РНОКПП) holds for every way of writing (a form, an import, a
//! seeder, a batch), and a search by the key is `O(log n)`.
//!
//! **The expression text comes only from here** ([`key_expr!`]): the same text goes into the index
//! DDL ([`CardKey::index`]) and into every query by the key ([`CardKey::expr`],
//! [`CardKey::condition`]). The query and the index then share one string, so the planner uses the
//! index. A `json_extract` of a key field is not written by hand anywhere else (the lint
//! `json-sql`). The core declares its keys with [`card_key!`]. The keys in the metadata of the
//! modules (`#[field(key)]`, `Key<O, V>`) take form A for a single value of a header or a card
//! ([`DocHeaderKey`], [`CardFieldKey`]) and form B for a value of a row or a list (the rows of keys
//! that a writer keeps).

use crate::table::Index;

/// The only text used to access a key field: `json_extract(<column>, '$.<path>')`.
///
/// ```
/// assert_eq!(store::key_expr!(data, "edrpou"), "json_extract(data, '$.edrpou')");
/// ```
#[macro_export]
macro_rules! key_expr {
    ($column:ident, $path:literal) => {
        concat!("json_extract(", stringify!($column), ", '$.", $path, "')")
    };
}

/// A unique key on the cards of one catalog: the data field `path`, unique among the catalog's
/// cards that are not marked for deletion (and are not groups), when it is filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardKey {
    /// The part of the index name after `__ix_` (`k_counterparty_edrpou`).
    pub what: &'static str,
    /// The expression of the field, built with [`key_expr!`].
    pub expr: &'static str,
    /// The index columns: just the expression.
    pub columns: &'static [&'static str],
    /// The condition of the partial index: the card type, not marked for deletion, not a group, the
    /// field filled. A query by the key states it in full, so the planner uses the index.
    pub condition: &'static str,
    /// The card field that the duplicate error names.
    pub field: &'static str,
    /// The catalog of the key. A search key on the same field of this catalog ([`CardFieldKey`])
    /// would be a second index over the same expression, so the application rejects it.
    pub ty: &'static str,
}

impl CardKey {
    /// The key's partial `UNIQUE` index, for the `indexes` of the table declaration.
    pub const fn index(self) -> Index {
        crate::table::index::ix(self.what, self.columns)
            .unique()
            .partial(self.condition)
    }
}

/// A [`CardKey`] of the catalog `ty` over the field `path` of `data`:
/// `card_key!("counterparty", "edrpou", groups: false)`. The field is unique among the cards of the
/// type that are not marked for deletion, are not groups (`groups: false`; with `true`, groups have
/// the field too) and have the field filled (not `NULL`, not empty).
///
/// ```
/// const K: store::keys::CardKey = store::card_key!("person", "rnokpp", groups: true);
/// assert_eq!(K.what, "k_person_rnokpp");
/// assert_eq!(
///     K.condition,
///     "type = 'person' AND deletion_mark = 0 AND json_extract(data, '$.rnokpp') IS NOT NULL \
///      AND json_extract(data, '$.rnokpp') <> ''"
/// );
/// ```
#[macro_export]
macro_rules! card_key {
    ($ty:literal, $path:literal, groups: true) => {
        $crate::keys::CardKey {
            what: concat!("k_", $ty, "_", $path),
            expr: $crate::key_expr!(data, $path),
            columns: &[$crate::key_expr!(data, $path)],
            condition: concat!(
                "type = '",
                $ty,
                "' AND deletion_mark = 0 AND ",
                $crate::key_expr!(data, $path),
                " IS NOT NULL AND ",
                $crate::key_expr!(data, $path),
                " <> ''"
            ),
            field: $path,
            ty: $ty,
        }
    };
    ($ty:literal, $path:literal, groups: false) => {
        $crate::keys::CardKey {
            what: concat!("k_", $ty, "_", $path),
            expr: $crate::key_expr!(data, $path),
            columns: &[$crate::key_expr!(data, $path)],
            condition: concat!(
                "type = '",
                $ty,
                "' AND deletion_mark = 0 AND is_group = 0 AND ",
                $crate::key_expr!(data, $path),
                " IS NOT NULL AND ",
                $crate::key_expr!(data, $path),
                " <> ''"
            ),
            field: $path,
            ty: $ty,
        }
    };
}

/// A unique key on documents over two header fields, a kind and a number (the number of a cash
/// order held by a document of another module, per order kind). It is unique within an organization
/// and a year among the documents that have the number filled. A document is never removed and
/// keeps its number, so the key ignores the deletion mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocKey {
    /// The part of the index name after `__ix_` (`k_cash_order`).
    pub what: &'static str,
    /// The columns of the index: the organization, the year, the kind and the number.
    pub columns: &'static [&'static str],
    /// The condition of the partial index: the number is filled.
    pub condition: &'static str,
    /// The header field that the duplicate error names.
    pub field: &'static str,
}

impl DocKey {
    /// The expression of the number (the last column of the index): the single text shared by the
    /// index and every query that reads the numbers the key holds.
    pub const fn number(self) -> &'static str {
        self.columns[3]
    }

    /// The key's partial `UNIQUE` index, for the `indexes` of the table declaration.
    pub const fn index(self) -> Index {
        crate::table::index::ix(self.what, self.columns)
            .unique()
            .partial(self.condition)
    }
}

/// A [`DocKey`] named `what` over the header fields `kind` and `number` (in `body`):
///
/// ```
/// const K: store::keys::DocKey =
///     store::doc_key!("cash_order", kind: "cashOrderKind", number: "cashOrderNumber");
/// assert_eq!(K.what, "k_cash_order");
/// assert_eq!(
///     K.columns,
///     [
///         "org_id",
///         "year",
///         "json_extract(body, '$.header.cashOrderKind')",
///         "json_extract(body, '$.header.cashOrderNumber')"
///     ]
/// );
/// assert_eq!(K.number(), "json_extract(body, '$.header.cashOrderNumber')");
/// ```
#[macro_export]
macro_rules! doc_key {
    ($what:literal, kind: $kind:literal, number: $number:literal) => {
        $crate::keys::DocKey {
            what: concat!("k_", $what),
            columns: &[
                "org_id",
                "year",
                concat!("json_extract(body, '$.header.", $kind, "')"),
                concat!("json_extract(body, '$.header.", $number, "')"),
            ],
            condition: concat!(
                "json_extract(body, '$.header.",
                $number,
                "') IS NOT NULL AND json_extract(body, '$.header.",
                $number,
                "') <> ''"
            ),
            field: $number,
        }
    };
}

/// A form A key on documents, generated from the metadata of the modules (`#[field(key)]` of a
/// header field): the index on `pri_core_documents` and the texts its queries repeat. The database
/// opening routine creates the program's key indexes (`engine::platform::storage::key_indexes`), as
/// it does the guard triggers.
///
/// Two shapes:
/// * **a reference** ([`DocHeaderKey::reference`]): one index per field for every type,
///   `(org_id, <expr>, date, seq) WHERE <expr> IS NOT NULL` (an id is unique, so the type is chosen
///   afterwards); «the documents that name X in the field» is paged by moment;
/// * **another value** ([`DocHeaderKey::typed`]: a code, a date, a month, a number): an index for
///   the types that declared the key,
///   `(type, org_id, <expr>, date, seq) WHERE type IN (…) AND <expr> IS NOT NULL` (only the
///   declared types and only the filled values, because a key over every code and date of the
///   headers would grow past 15 % of the file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocHeaderKey {
    /// The JSON key of the header field.
    pub field: String,
    /// The types that declared the key; empty for a reference (every type).
    pub types: Vec<String>,
}

/// The value of the header field `field` of the document `alias` in a query
/// (`json_extract(<alias>.body, '$.header.<field>')`): the generator's text for reading a field
/// over a set that a key has already bounded (a party's role through its referenced document, the
/// order of a bounded page). `None` if a name is not plain.
pub fn header_value(alias: &str, field: &str) -> Option<String> {
    (plain_name(alias, false) && plain_name(field, false))
        // sql-text: the key generator: plain names from the metadata of the code (`plain_name`),
        // never a value of a request
        .then(|| format!("json_extract({alias}.body, '$.header.{field}')"))
}

/// The value of the total `name` in a document body, for a query
/// (`json_extract(body, '$.totals.<name>')`): the generator's text for sorting a journal page by
/// its total (a total is not a header field, and no list is filtered by it). It is a literal, so it
/// can go into a constant.
///
/// ```
/// assert_eq!(store::totals_value!("total"), "json_extract(body, '$.totals.total')");
/// ```
#[macro_export]
macro_rules! totals_value {
    ($name:literal) => {
        concat!("json_extract(body, '$.totals.", $name, "')")
    };
}

/// The value of the field `field` of a card's data, for a query
/// (`json_extract(data, '$.<field>')`): the generator's text for reading a field of a card already
/// found by its id (filtering cards by a field uses its key, [`CardFieldKey`]). It is a literal, so
/// it can go into a constant.
///
/// ```
/// assert_eq!(store::card_value!("counterparty"), "json_extract(data, '$.counterparty')");
/// ```
#[macro_export]
macro_rules! card_value {
    ($field:literal) => {
        $crate::key_expr!(data, $field)
    };
}

/// The part `part` of a document body (`header`, `totals`) as the text of its JSON object, or
/// `NULL` if the value there is not an object. It is used to read document heads without their
/// tables (a part of the body, not a field; a literal, so it can go into a `concat!`).
///
/// ```
/// assert_eq!(
///     store::body_part!("header"),
///     "CASE json_type(body, '$.header') WHEN 'object' THEN json_extract(body, '$.header') END"
/// );
/// ```
#[macro_export]
macro_rules! body_part {
    ($part:literal) => {
        concat!(
            "CASE json_type(body, '$.",
            $part,
            "') WHEN 'object' THEN json_extract(body, '$.",
            $part,
            "') END"
        )
    };
}

/// The documents table that the [`DocHeaderKey`] keys index.
pub const DOCUMENTS_TABLE: &str = "pri_core_documents";

/// Whether `name` may appear in SQL text as a JSON key or a type code: not empty, Latin letters,
/// digits, `_` and `.` (type codes such as `trade.sales_invoice`).
fn plain_name(name: &str, dots: bool) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || (dots && c == '.'))
}

impl DocHeaderKey {
    /// The key of a reference field of the header.
    pub fn reference(field: &str) -> Option<Self> {
        plain_name(field, false).then(|| DocHeaderKey {
            field: field.to_string(),
            types: Vec::new(),
        })
    }

    /// The key of any other header field, for the types `types` (sorted, without duplicates).
    pub fn typed(field: &str, types: &[&str]) -> Option<Self> {
        let mut t: Vec<String> = types.iter().map(|t| t.to_string()).collect();
        t.sort();
        t.dedup();
        (plain_name(field, false) && !t.is_empty() && t.iter().all(|t| plain_name(t, true))).then(
            || DocHeaderKey {
                field: field.to_string(),
                types: t,
            },
        )
    }

    /// Whether the key is a reference (one index for every type).
    pub fn is_reference(&self) -> bool {
        self.types.is_empty()
    }

    /// The expression of the field, `json_extract(body, '$.header.<field>')`: the single text
    /// shared by the index and every query by the key.
    pub fn expr(&self) -> String {
        // sql-text: the generator of the keys: the name of a field of the metadata, checked by `plain_name`
        format!("json_extract(body, '$.header.{}')", self.field)
    }

    /// The condition of the partial index; a query by the key states it in full. The planner uses a
    /// partial index only for a query whose `WHERE` implies its condition: the list of types is
    /// matched as text, and `IS NOT NULL` is implied by a comparison of the value.
    pub fn condition(&self) -> String {
        if self.is_reference() {
            // sql-text: the generator of the keys: the expression of the key, composed above
            format!("{} IS NOT NULL", self.expr())
        } else {
            format!(
                // sql-text: the key generator: type codes from the metadata (`plain_name`) and the
                // key expression
                "{} AND {} IS NOT NULL",
                types_in(&self.types),
                self.expr()
            )
        }
    }

    /// The index name: `pri_core_documents__ix_k_<field in snake_case>` (the naming rule for schema
    /// objects, `table::object_table`: `bankAccount` → `__ix_k_bank_account`).
    pub fn index_name(&self) -> String {
        format!("{DOCUMENTS_TABLE}__ix_k_{}", snake(&self.field))
    }

    /// The index DDL, in the form `Table::create_index` uses.
    pub fn ddl(&self) -> String {
        let columns = if self.is_reference() {
            format!("org_id, {}, date, seq", self.expr())
        } else {
            format!("type, org_id, {}, date, seq", self.expr())
        };
        format!(
            // sql-text: the key DDL generator: the name, columns and condition composed above from
            // the metadata of the code
            "CREATE INDEX {} ON {DOCUMENTS_TABLE}({columns}) WHERE {}",
            self.index_name(),
            self.condition()
        )
    }
}

/// The cards table that the [`CardFieldKey`] keys index.
pub const CARDS_TABLE: &str = "pri_core_catalog_items";

/// `bankAccount` → `bank_account`: the field part of a key's index name (the naming rule for schema
/// objects, `table::object_table`).
fn snake(field: &str) -> String {
    let mut what = String::with_capacity(field.len() + 4);
    for c in field.chars() {
        if c.is_ascii_uppercase() {
            what.push('_');
            what.push(c.to_ascii_lowercase());
        } else {
            what.push(c);
        }
    }
    what
}

/// `type IN ('a', 'b')` for the type codes (plain names, checked when the key was created).
fn types_in(types: &[String]) -> String {
    let lits: Vec<String> = types.iter().map(|t| format!("'{t}'")).collect();
    // sql-text: the key generator: type codes from the metadata, checked by `plain_name`
    format!("type IN ({})", lits.join(", "))
}

/// A form A key on cards, generated from the metadata of the modules (`#[field(key)]` of a data
/// field of a catalog): the index on [`CARDS_TABLE`] over that field for the catalogs that declared
/// it, `(type, <expr>, org_id) WHERE type IN (…) AND <expr> IS NOT NULL`, and the texts its queries
/// repeat (`catalog.list {dataIn}`, the conditions of a choice, `filter.key_in`). The value comes
/// before the organization: a catalog without an organization (an item, a bank) has none, and an
/// organization's list still uses the index by value. The database opening routine creates these
/// indexes, as it does those of the documents ([`DocHeaderKey`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardFieldKey {
    /// The JSON key of the field in the data.
    pub field: String,
    /// The catalogs that declared it (sorted, without repeats, not empty).
    pub types: Vec<String>,
}

impl CardFieldKey {
    /// The key of the field `field` of the catalogs `types`.
    pub fn new(field: &str, types: &[&str]) -> Option<Self> {
        let mut t: Vec<String> = types.iter().map(|t| t.to_string()).collect();
        t.sort();
        t.dedup();
        (plain_name(field, false) && !t.is_empty() && t.iter().all(|t| plain_name(t, true))).then(
            || CardFieldKey {
                field: field.to_string(),
                types: t,
            },
        )
    }

    /// The expression of the field, `json_extract(data, '$.<field>')`: the single text shared by
    /// the index and every query by the key.
    pub fn expr(&self) -> String {
        // sql-text: the generator of the keys: the name of a field of the metadata, checked by `plain_name`
        format!("json_extract(data, '$.{}')", self.field)
    }

    /// The value of the field in the row of the card table read as `table` (the outer row of a
    /// correlated subquery over the same table): `json_extract(<table>.data, '$.<field>')`. This is
    /// not the index text: it reads a value from a row found some other way (the rank of a search).
    pub fn expr_of(&self, table: &str) -> String {
        // sql-text: the key generator: a card table name and a field name from the metadata,
        // checked by `plain_name`
        format!("json_extract({table}.data, '$.{}')", self.field)
    }
}

/// The value of the field `field` of the card data in the row `table` of a query
/// (`json_extract(<table>.data, '$.<field>')`): the generator's text for a field that is not a key,
/// read from cards a list has already bounded by type. It orders a list by one of its columns
/// (`summary`), as the journal is ordered by its total ([`totals_value!`]). `None` if a name is not
/// plain.
///
/// ```
/// assert_eq!(
///     store::keys::card_field_value("c", "unit").as_deref(),
///     Some("json_extract(c.data, '$.unit')")
/// );
/// assert_eq!(store::keys::card_field_value("c", "a') OR ('1"), None);
/// ```
pub fn card_field_value(table: &str, field: &str) -> Option<String> {
    (plain_name(table, false) && plain_name(field, false))
        // sql-text: the key generator: plain names from the metadata of the code (`plain_name`),
        // never a value of a request
        .then(|| format!("json_extract({table}.data, '$.{field}')"))
}

impl CardFieldKey {
    /// The condition of the partial index; a query by the key states it in full.
    pub fn condition(&self) -> String {
        // sql-text: the generator of the keys: the list of the types and the expression composed above
        format!("{} AND {} IS NOT NULL", types_in(&self.types), self.expr())
    }

    /// `type IN (…)` of the catalogs that declared the key.
    pub fn types_condition(&self) -> String {
        types_in(&self.types)
    }

    /// The name of the index: `pri_core_catalog_items__ix_k_<field in snake_case>`.
    pub fn index_name(&self) -> String {
        format!("{CARDS_TABLE}__ix_k_{}", snake(&self.field))
    }

    /// The index DDL, in the form `Table::create_index` uses.
    pub fn ddl(&self) -> String {
        format!(
            // sql-text: the key DDL generator: the name, expression and condition composed above
            // from the metadata of the code
            "CREATE INDEX {} ON {CARDS_TABLE}(type, {}, org_id) WHERE {}",
            self.index_name(),
            self.expr(),
            self.condition()
        )
    }
}

/// The form A key indexes the database holds, as `(name, sql)` ordered by name: the indexes of
/// `table` whose name starts with `prefix`. It reads the schema catalog (the dialect layer); the
/// database opening routine compares them with the declarations.
pub fn held_indexes(
    conn: &rusqlite::Connection,
    table: &str,
    prefix: &str,
) -> rusqlite::Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT name, sql FROM sqlite_master
          WHERE type = 'index' AND tbl_name = ?1 AND sql IS NOT NULL
            AND substr(name, 1, length(?2)) = ?2
          ORDER BY name",
    )?;
    let rows = stmt.query_map(rusqlite::params![table, prefix], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    rows.collect()
}

/// The index named by an SQLite `UNIQUE` failure (`UNIQUE constraint failed: index '<name>'`), that
/// is, the key whose duplicate the writer turns into an error of its field.
pub fn violated_index(e: &rusqlite::Error) -> Option<&str> {
    let rusqlite::Error::SqliteFailure(f, Some(msg)) = e else {
        return None;
    };
    if f.extended_code != rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE {
        return None;
    }
    msg.split_once("index '")
        .and_then(|(_, rest)| rest.split_once('\''))
        .map(|(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_of_a_header_names_its_types_and_its_value() {
        let r = DocHeaderKey::reference("counterparty").unwrap();
        assert_eq!(
            r.ddl(),
            "CREATE INDEX pri_core_documents__ix_k_counterparty ON pri_core_documents(org_id, \
             json_extract(body, '$.header.counterparty'), date, seq) WHERE \
             json_extract(body, '$.header.counterparty') IS NOT NULL"
        );
        let t = DocHeaderKey::typed(
            "period",
            &["payroll.payment", "hr.time_sheet", "hr.time_sheet"],
        )
        .unwrap();
        assert_eq!(t.types, ["hr.time_sheet", "payroll.payment"]);
        assert_eq!(
            t.condition(),
            "type IN ('hr.time_sheet', 'payroll.payment') AND \
             json_extract(body, '$.header.period') IS NOT NULL"
        );
        // The index name is snake_case (the naming rule of the schema).
        assert_eq!(
            DocHeaderKey::reference("bankAccount").unwrap().index_name(),
            "pri_core_documents__ix_k_bank_account"
        );
        assert!(
            crate::table::object_table(
                &DocHeaderKey::typed("supplierDate", &["vat.incoming_tax_invoice"])
                    .unwrap()
                    .index_name(),
                crate::table::Object::Index
            )
            .is_some()
        );
        // A name that would break the text of SQL is no key.
        assert!(DocHeaderKey::reference("a') OR 1 --").is_none());
        assert!(DocHeaderKey::typed("period", &["x'"]).is_none());
        assert!(DocHeaderKey::typed("period", &[]).is_none());
    }

    #[test]
    fn a_key_of_a_card_is_an_index_of_its_catalogs_read_by_a_query_of_its_texts() {
        let k =
            CardFieldKey::new("counterparty", &["contract", "bank_account", "contract"]).unwrap();
        assert_eq!(k.types, ["bank_account", "contract"]);
        assert_eq!(
            k.ddl(),
            "CREATE INDEX pri_core_catalog_items__ix_k_counterparty ON pri_core_catalog_items(type, \
             json_extract(data, '$.counterparty'), org_id) WHERE type IN ('bank_account', \
             'contract') AND json_extract(data, '$.counterparty') IS NOT NULL"
        );
        assert_eq!(
            CardFieldKey::new("bankAccount", &["x"])
                .unwrap()
                .index_name(),
            "pri_core_catalog_items__ix_k_bank_account"
        );
        assert!(CardFieldKey::new("a') OR 1 --", &["x"]).is_none());
        assert!(CardFieldKey::new("kind", &["x'"]).is_none());
        assert!(CardFieldKey::new("kind", &[]).is_none());
        // A list of an organization and a list of no organization both take the index.
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        for sql in CARDS.ddl() {
            conn.execute_batch(&sql).unwrap();
        }
        conn.execute_batch("ALTER TABLE pri_core_catalog_items ADD COLUMN org_id TEXT")
            .unwrap();
        conn.execute_batch(&k.ddl()).unwrap();
        for org in [" AND ?2 IS NOT NULL", " AND org_id = ?2"] {
            let plan: String = conn
                .query_row(
                    &format!(
                        "EXPLAIN QUERY PLAN SELECT id FROM pri_core_catalog_items WHERE type = ?1 \
                         AND {} AND {} IN (SELECT value FROM json_each(?3)){org}",
                        k.condition(),
                        k.expr()
                    ),
                    rusqlite::params!["contract", "o", "[\"a\"]"],
                    |r| r.get(3),
                )
                .unwrap();
            assert!(plan.contains("__ix_k_counterparty"), "{plan}");
        }
    }

    const EDRPOU: CardKey = crate::card_key!("counterparty", "edrpou", groups: false);
    const CARDS: crate::table::Table = crate::table! {
        tier: Primary, owner: core, entity: catalog_items,
        columns: {
            id: Text [pk],
            type: Text,
            data: Text,
            deletion_mark: Integer [default(0)],
            is_group: Integer [default(0)],
        },
        indexes: [EDRPOU.index()],
        writer: Catalog,
    };

    #[test]
    fn a_duplicate_of_a_key_is_refused_by_its_index_and_named() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        for sql in CARDS.ddl() {
            conn.execute_batch(&sql).unwrap();
        }
        assert_eq!(
            CARDS.ddl()[1],
            "CREATE UNIQUE INDEX pri_core_catalog_items__ix_k_counterparty_edrpou ON \
             pri_core_catalog_items(json_extract(data, '$.edrpou')) WHERE type = 'counterparty' \
             AND deletion_mark = 0 AND is_group = 0 AND json_extract(data, '$.edrpou') IS NOT \
             NULL AND json_extract(data, '$.edrpou') <> ''"
        );
        let add = |id: &str, ty: &str, data: &str, mark: i64| {
            conn.execute(
                "INSERT INTO pri_core_catalog_items(id, type, data, deletion_mark) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![id, ty, data, mark],
            )
        };
        add("a", "counterparty", r#"{"edrpou":"12345678"}"#, 0).unwrap();
        // Marked on deletion, of another catalog, without the code, with an empty code: free.
        add("b", "counterparty", r#"{"edrpou":"12345678"}"#, 1).unwrap();
        add("c", "bank", r#"{"edrpou":"12345678"}"#, 0).unwrap();
        add("d", "counterparty", "{}", 0).unwrap();
        add("e", "counterparty", r#"{"edrpou":""}"#, 0).unwrap();
        add("f", "counterparty", r#"{"edrpou":""}"#, 0).unwrap();
        let e = add("g", "counterparty", r#"{"edrpou":"12345678"}"#, 0).unwrap_err();
        assert_eq!(
            violated_index(&e),
            Some("pri_core_catalog_items__ix_k_counterparty_edrpou")
        );
        // The query by the key uses the index.
        let plan: String = conn
            .query_row(
                &format!(
                    "EXPLAIN QUERY PLAN SELECT id FROM pri_core_catalog_items WHERE {} AND {} = ?1",
                    EDRPOU.condition, EDRPOU.expr
                ),
                ["12345678"],
                |r| r.get(3),
            )
            .unwrap();
        assert!(plan.contains("__ix_k_counterparty_edrpou"), "{plan}");
    }
}
