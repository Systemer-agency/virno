//! A document type's automatic number prefix is unique in the application: «ПВ-000001» names one
//! kind of document, so a message like «уже оформлено документом ПВ-000001», a journal of all
//! documents and a search by number are unambiguous. Without this, «ПВ-000001» could be both a
//! return to a supplier and a single tax exemption, and «НА-000001» both a receipt of a machine
//! tool and the first half of a month.
//!
//! Each type declares its prefix on its own (`DocumentTypeMeta::number_prefix`), so the check runs
//! over the assembled application: [`findings`] is run by [`crate::build_app`] (the server does not
//! start with a repeated prefix) and by the full-set test below. Numbers already assigned keep
//! their prefixes, because the prefix is read when a new number is assigned.

use std::collections::BTreeMap;

/// The document types in `app` that share a number prefix, one line per prefix naming every type
/// (`code` «label»). Types without a prefix (numbers without letters) are ignored.
pub fn findings(app: &engine::App) -> Vec<String> {
    let mut by_prefix: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for meta in app.document_metas() {
        if meta.number_prefix.is_empty() {
            continue;
        }
        by_prefix
            .entry(meta.number_prefix.as_str())
            .or_default()
            .push(format!("{} «{}»", meta.code, meta.label));
    }
    by_prefix
        .into_iter()
        .filter(|(_, types)| types.len() > 1)
        .map(|(prefix, mut types)| {
            types.sort();
            format!(
                "префікс номера «{prefix}» мають кілька видів документів: {}",
                types.join(", ")
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    /// Every document type in the full application has its own prefix: the same check as on
    /// assembly ([`crate::build_app`]), listing any repeats.
    #[test]
    fn number_prefixes_unique() {
        let app = crate::app_builder_of(&edition_community::EDITION)
            .build()
            .expect("the full set builds");
        let found = super::findings(&app);
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
}
