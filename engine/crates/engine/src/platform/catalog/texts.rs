//! Search texts of the cards ([`crate::platform::storage::tables::CARD_TEXTS`]): one row per card
//! with its code, its name and the `searchBy` requisites of its type, folded by the rule every
//! search uses ([`kernel::search::fold`]), plus the two FTS5 indexes of its text search
//! (`store::table::TextSearch`). The table is a projection of the card (`DerivedKind::Projection`):
//! written in the transaction of every card write (`storage::projection::write_object`), rebuilt
//! and checked by projecting every card.
//!
//! **The search keeps «contains»** (as in BAS/1С, «банк» finds «ПриватБанк»; the UX does not
//! change). A typed word of 3 or more characters is a phrase query on the substring index
//! (`trigram`) and matches every card whose texts contain it. A word of 1–2 characters is a
//! word-prefix query on the word index, because the trigram index has no shorter substrings. Either
//! way the search reads an index, O(matches), instead of scanning the cards of the type.
//!
//! A `searchBy` reference (the currency of a bank account: «USD» finds the dollar accounts) is not
//! projected into the card that names it. Its texts belong to another card, so renaming that card
//! would leave the projection stale. Instead, the search finds cards of the referenced type by
//! their own texts and then the cards that name them, by the key of the field (`#[field(key)]`,
//! `store::keys::CardFieldKey`; `App::build` refuses a `searchBy` reference that is not a key).

use rusqlite::types::Value as SqlValue;
use serde_json::Value;

use super::CatalogItem;
use crate::app::App;
use crate::error::Result;
use crate::meta::{CatalogTypeMeta, FieldKind};
use crate::platform::sql::Sql;
use crate::platform::storage::projection::{Object, Source};
use crate::platform::storage::{Derived, DerivedKind, Projection, tables};

/// The searched texts of the cards: a projection of the card ([`TextsOf`]).
pub static DERIVED: Derived = Derived {
    tables: &[tables::CARD_TEXTS],
    version: 1,
    title: "Тексти пошуку карток довідників",
    kind: DerivedKind::Projection(&TextsOf),
};

/// The projection behind [`DERIVED`]: one row `(card_id, type, code, name, extra)` for every card
/// (the rowid `rid` is the table's own).
#[derive(Debug)]
struct TextsOf;

impl Projection for TextsOf {
    fn source(&self) -> Source {
        Source::CatalogItems
    }

    fn object_column(&self) -> &'static str {
        "card_id"
    }

    fn project(&self, app: &App, object: Object<'_>) -> Result<Vec<Vec<SqlValue>>> {
        let Object::Card(item) = object else {
            return Ok(Vec::new());
        };
        Ok(vec![vec![
            SqlValue::Text(item.id.to_string()),
            SqlValue::Text(item.catalog_type.clone()),
            SqlValue::Text(kernel::search::fold(&item.code)),
            SqlValue::Text(kernel::search::fold(&item.name)),
            SqlValue::Text(extra_of(app, item)),
        ]])
    }
}

/// The `extra` text of the row of `item`: the `searchBy` requisites of its type other than the
/// code, the name and the references, folded, one per line, blank ones left out.
fn extra_of(app: &App, item: &CatalogItem) -> String {
    let Some(meta) = app.catalog_meta(&item.catalog_type) else {
        return String::new();
    };
    own_requisites(meta)
        .filter_map(|(name, kind)| {
            let value = item.data.get(name)?;
            let text = if kind == FieldKind::Composite {
                // A composite value (an address) by its one line; an old string as it is.
                value
                    .get(crate::typed::composite::PRESENTATION)
                    .and_then(scalar_text)
                    .or_else(|| scalar_text(value))
            } else {
                scalar_text(value)
            }?;
            let folded = kernel::search::fold(&text);
            (!folded.trim().is_empty()).then(|| folded.replace(['\n', '\r'], " "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A scalar value as the text a search reads: a number as its text, a flag as `1` or `0` (as SQLite
/// gives it). `None` for null, an object or a list.
fn scalar_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "1" } else { "0" }.to_string()),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// The `searchBy` requisites of `meta` that are projected into a card's row, each with its kind:
/// all of them except the code, the name and the references.
pub(crate) fn own_requisites(meta: &CatalogTypeMeta) -> impl Iterator<Item = (&str, FieldKind)> {
    meta.search_by
        .iter()
        .filter(|f| *f != "code" && *f != "name")
        .filter_map(|f| {
            // Every `searchBy` requisite is a field of the type (`meta::relations` rejects anything
            // else when the application is built).
            let kind = meta.fields.iter().find(|x| x.name == *f)?.kind;
            (kind != FieldKind::Ref).then_some((f.as_str(), kind))
        })
}

/// The `searchBy` references of `meta` as `(field, referenced catalog)`.
pub(crate) fn referenced_requisites(meta: &CatalogTypeMeta) -> Vec<(&str, &str)> {
    meta.search_by
        .iter()
        .filter_map(|f| {
            let field = meta.fields.iter().find(|x| x.name == *f)?;
            (field.kind == FieldKind::Ref)
                .then_some(())
                .and(field.ref_type.as_deref())
                .map(|t| (f.as_str(), t))
        })
        .collect()
}

/// How the indexes find one word of a search: the index and its FTS5 query. `None` for a word of
/// 1–2 characters without a letter or a digit: no word index holds it, so it narrows nothing.
/// `column` limits the query to one column (`name`).
fn probe(word: &str, column: Option<&str>) -> Option<(String, String)> {
    // `CARD_TEXTS` declares its text search (`table!` checks the rowid alias when it compiles)
    let search = tables::CARD_TEXTS.text_search()?;
    // FTS5 reads the query as a C string, so a NUL would end the phrase there («unterminated
    // string»). The keyboard does not type one and no index term contains one, so it is dropped
    // from the word rather than rejected
    let folded = kernel::search::fold(word).replace('\0', "");
    // An FTS5 phrase: the text in double quotes, with inner quotes doubled.
    let phrase = format!("\"{}\"", folded.replace('"', "\"\""));
    let filter = match column {
        Some(c) => format!("{c} : "),
        None => String::new(),
    };
    if folded.chars().count() >= 3 {
        Some((search.substrings(), format!("{filter}{phrase}")))
    } else if folded.chars().any(char::is_alphanumeric) {
        Some((search.words(), format!("{filter}{phrase}*")))
    } else {
        None
    }
}

/// Builds `SELECT card_id …` for the cards whose texts contain `word` ([`probe`]). `type_ph` is a
/// placeholder for the catalog; with `None` every catalog is searched. `column`, when given, limits
/// the search to that column. Returns `None` if the word narrows nothing.
pub(crate) fn cards_with_sql(
    word: &str,
    column: Option<&str>,
    type_ph: Option<&str>,
    p: &mut crate::platform::sql::SqlParams,
) -> Option<Sql> {
    let (index, query) = probe(word, column)?;
    let query = p.push(query);
    let of_type = match type_ph {
        // sql-text: a placeholder of `p` the caller pushed (the catalog type)
        Some(t) => format!(" AND t.type = {t}"),
        None => String::new(),
    };
    Some(crate::sql!(
        // sql-text: the index is the one `CARD_TEXTS` declares (`store::table::TextSearch`); the
        // placeholders come from `p`
        "SELECT t.card_id FROM {index} JOIN drv_core_card_texts t ON t.rid = {index}.rowid \
         WHERE {index} MATCH {query}{of_type}"
    ))
}

/// SQL for the `extra` text of the card in the current `pri_core_catalog_items` row (the `searchBy`
/// requisites, one per line): search ranking compares it.
pub(crate) fn extra_of_row_sql() -> Sql {
    Sql::lit(
        "COALESCE((SELECT t.extra FROM drv_core_card_texts t \
         WHERE t.card_id = pri_core_catalog_items.id), '')",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_of_three_characters_is_a_substring_and_a_shorter_one_a_prefix_of_a_word() {
        let (index, query) = probe("Банк", None).unwrap();
        assert_eq!(index, "drv_core_card_texts__fts_substr");
        assert_eq!(query, "\"банк\"");
        let (index, query) = probe("М.", Some("name")).unwrap();
        assert_eq!(index, "drv_core_card_texts__fts_words");
        assert_eq!(query, "name : \"м.\"*");
        assert_eq!(probe("№", None), None);
        // A quote in the text is part of the phrase, not its end.
        assert_eq!(probe("a\"b", None).unwrap().1, "\"a\"\"b\"");
    }

    #[test]
    fn a_nul_of_the_word_does_not_end_the_phrase() {
        assert_eq!(probe("a\0b", None).unwrap().1, "\"ab\"*");
        assert_eq!(probe("бан\0к", None).unwrap().1, "\"банк\"");
        assert_eq!(probe("\0", None), None);
    }
}
