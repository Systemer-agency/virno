//! The predefined items of the application («Предопределенные» of 1С): the
//! registry the core and the modules fill (`ModuleBuilder::predefined`), the seeders
//! (`engine::seeding::ensure_catalog_item`) and the save of a card (`catalog.save`) read.

use std::collections::{BTreeMap, BTreeSet};

/// The application's predefined items («Предопределенные» of 1С): `catalog → codes`, declared by
/// the core and the modules (`ModuleBuilder::predefined`). Postings and reports find such an item
/// by its code (an expense item, a tax, a currency). So the accountant cannot change the code
/// (`catalog.save`), and a seeder creates only declared items
/// (`engine::seeding::ensure_catalog_item`), which makes the list complete by construction.
#[derive(Debug, Default)]
pub(crate) struct PredefinedItems(BTreeMap<String, BTreeSet<String>>);

impl PredefinedItems {
    pub(crate) fn add<'c>(&mut self, catalog: &str, codes: impl IntoIterator<Item = &'c str>) {
        self.0
            .entry(catalog.to_string())
            .or_default()
            .extend(codes.into_iter().map(str::to_string));
    }
}

/// Whether the item `code` of `catalog` is predefined. That is a declared item
/// ([`PredefinedItems`]) or any item of a catalog the accountant does not create items in
/// (`CatalogTypeMeta::not_creatable`): the classifiers of chekchek (КВЕД, КЗЕП, the tax offices),
/// where every card belongs to chekchek and is found by its code.
pub(crate) fn is_predefined(app: &crate::App, catalog: &str, code: &str) -> bool {
    app.catalog_meta(catalog).is_some_and(|m| !m.creatable)
        || app
            .slot::<PredefinedItems>()
            .and_then(|p| p.0.get(catalog))
            .is_some_and(|codes| codes.contains(code))
}

/// Whether the item code is an internal program identifier («Неплатник» is `retail_nonpayer`): a
/// predefined item whose code is an identifier, not a detail such as `UAH` or `804`. Responses mark
/// such an item (`internalCode` of `CatalogItem`), and a client shows no code for it; a list of a
/// whole catalog of such codes shows none either (`internal_codes`).
pub(crate) fn has_internal_code(app: &crate::App, catalog: &str, code: &str) -> bool {
    is_program_word(code) && is_predefined(app, catalog, code)
}

/// A word in lower case Latin letters, of parts joined by `_` and `.` (`retail.sales`).
fn is_program_word(code: &str) -> bool {
    code.starts_with(|c: char| c.is_ascii_lowercase())
        && code
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.'))
}

/// The error for changing the code of the predefined item `name` (`code`) in the catalog
/// `catalog_label` (its plural label). Analytics kinds need no such error: filling their card keeps
/// the stored code for every type (`internal_codes`).
pub(crate) fn code_kept(name: &str, catalog_label: &str, code: &str) -> crate::error::FieldError {
    crate::error::FieldError::new(
        "code",
        format!(
            "«{name}» — наперед заданий елемент довідника «{catalog_label}»: його код «{code}» не \
             змінюють, бо за ним програма знаходить елемент у проведеннях і звітах. Назву й інші \
             поля змінювати можна"
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::is_program_word;

    #[test]
    fn a_word_of_the_program_is_not_a_requisite() {
        for code in ["pfu", "retail_nonpayer", "retail.sales", "esv_22"] {
            assert!(is_program_word(code), "{code}");
        }
        for code in ["", "UAH", "804", "00001", "46.90", "Т-1", "склад"] {
            assert!(!is_program_word(code), "{code}");
        }
    }
}
