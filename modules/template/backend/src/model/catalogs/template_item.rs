//! Catalog `template.item` «Місце зберігання»: where the custodian keeps the owners' values (a
//! warehouse, a room, a site), with its address and the materially responsible person, who signs
//! the acceptance acts (ст. 9 Закону № 996-XIV: the positions and names of the persons responsible
//! for the operation). Each organization has its own places (`org_scoped`).
//!
//! The pattern for a catalog type with its own rules: the metadata check the format and the
//! required fields (a field without `Option`), and the invariants of the card
//! (`impl CatalogInvariants`) add what the metadata cannot express, reporting all errors together
//! (1001 with the field paths `data.<field>`, `name`). The verb
//! `m.catalog(..).typed::<TemplateItem>().invariants()` registers both (`mod.rs`).
//!
//! The type's owner has the same methods as the owner of a document or of an extension: `fill`
//! normalizes the card before its checks; `check` in a `Phase` adds the warnings of every response
//! (`Edit`), or the rules of saving (`Commit`) or of the deletion mark (`Withdraw`); `view` sets
//! the field states. All of them, and the invariants, read through `&dyn PostingReads` and cannot
//! write.

use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{Card, CatalogFields, CatalogInvariants, Kind, Ref, TypedRow};

engine::catalog_kind!(
    /// «Місце зберігання»: the marker of the catalog type, used as `Ref<TemplateItem>` in a field
    /// of the module and as `TemplateItem::CODE` wherever the code is needed.
    pub TemplateItem = "template.item"
);
engine::typed_catalog!(TemplateItem => TemplateItemData);

/// Code of the catalog type.
pub const TEMPLATE_ITEM: &str = TemplateItem::CODE;

/// The card of a place (`template_item.data`): one structure gives the field metadata, the typed
/// reading (`item.data::<TemplateItemData>()?`, `ctx.load(r)?.data`) and the writing. A field
/// without `Option` is required.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct TemplateItemData {
    /// `summary`: the address tells two places apart in the list under a reference field.
    #[field(
        label = "Адреса",
        summary,
        hint = "Де фізично зберігаються цінності: склад, приміщення, майданчик"
    )]
    pub address: String,
    /// The core's base card (`engine::kinds::Employee`): a module refers to a core card by its
    /// marker, never by a catalog code of another module.
    #[field(
        label = "Матеріально відповідальна особа",
        hint = "Підписує акти приймання-передачі від імені зберігача",
        meta = engine::people::mvo_of_card
    )]
    pub responsible: Option<Ref<Employee>>,
    /// The bound of the rule `template.place_within_capacity` (template Т4).
    #[field(
        label = "Місткість",
        hint = "Скільки одиниць цінностей вміщує місце (для однорідних цінностей); порожньо — без обмеження"
    )]
    pub capacity: Option<Qty>,
    /// The state of the place, used by the rule `template.place_open_for_receipts` (Т7).
    #[field(
        label = "Закрито з",
        hint = "З цієї дати місце не приймає цінностей; повернути поклажодавцям їхні цінності можна"
    )]
    pub closed_from: Option<Date>,
}

impl CatalogType for TemplateItem {
    fn meta(&self) -> CatalogTypeMeta {
        // `of`: the metadata name no module, since the verb `m.catalog` makes the registering
        // module the owner; `sections.rs` sets the place in the menu
        CatalogTypeMeta::of(TEMPLATE_ITEM, "Місце зберігання", "Місця зберігання")
            .org_scoped()
            // What typing in a reference field searches: the code, the name and the address the
            // storekeeper knows the place by.
            .search_by(&["code", "name", TemplateItemData::F.address.name()])
            .data_of::<TemplateItemData>()
    }

    /// Trims the extra spaces of typed text from the address, so that two cards of one place look
    /// alike in the list under a reference field. Nothing else is filled: the rules of the card are
    /// its invariants (below), and it has no warnings (`check`) and no field states beyond those of
    /// the form (`view`).
    fn fill(&self, _r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = TemplateItemData::F;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        if let Some(address) = item.data_draft::<TemplateItemData>().value.address {
            let normalized = address.split_whitespace().collect::<Vec<_>>().join(" ");
            if normalized != address {
                item.data.write(f.address, normalized);
            }
        }
        Ok(())
    }
}

/// The invariants of a place, on its card read strictly (the platform runs them with the generic
/// checks of the card, without the values they refuse): one name per organization.
impl CatalogInvariants for TemplateItem {
    type Reading = Card<TemplateItem>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        let name = item.name.trim().to_lowercase();
        if let Some(org) = &item.org {
            let same = ctx
                .catalog_items(TEMPLATE_ITEM, Some(org))?
                .into_iter()
                .any(|other| other.id != item.id && other.name.trim().to_lowercase() == name);
            if same {
                errors.push(FieldError::new(
                    "name",
                    format!(
                        "Місце зберігання «{}» в організації вже є: дайте іншу назву або виберіть наявне",
                        item.name.trim()
                    ),
                ));
            }
        }
        Ok(())
    }
}
