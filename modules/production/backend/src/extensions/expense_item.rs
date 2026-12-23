//! The attributes of a cost article on the core's expense item card (`expense_item`, the extension
//! `Of<ExpenseItem>`): the fields `costArticle`, `overheadBehavior` and `element` of the expense
//! item.
//!
//! A blank field means the typical attribute for the item code
//! (`crate::model::articles::default_attrs`); the accountant changes them on the card or in the
//! processing «Статті калькуляції» (`production.costArticle.set`).
//!
//! A card with one of the module's codes (`crate::model::articles::code`) has the typical
//! attributes as derived fields ([`TYPICAL_RULE`]), whoever creates it (the module's seeder, the
//! inventory seeder (`production_materials`, `overhead_materials`) or the accountant restoring a
//! predefined item) and in whichever order the modules are registered (D12 §9). A field the
//! accountant changed stays; a cleared one is typical again.
//!
//! * НП(С)БО 16 п. 11–14 and МР 373 п. 305: the costing articles;
//! * НП(С)БО 16 п. 16: variable and fixed overhead;
//! * НП(С)БО 16 п. 21–26: elements of operating costs (form 2, lines 2500–2520).

use engine::extension::{Extension, Of};
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{CatalogFields, NoTables, TypedRow};

use crate::model::articles::{Behavior, CostArticle, Element, is_module_code, typical_of};

/// The production fields on an expense item card; each may be blank (then the typical attribute for
/// the code applies).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct ArticleAttrsOfExpenseItem {
    #[field(
        label = "Стаття калькуляції",
        hint = "Виробництво: група витрат у калькуляції собівартості (МР 373, п. 305); порожньо — типова за кодом статті",
        derived(TYPICAL_RULE, &["costElement"])
    )]
    pub cost_article: Option<CostArticle>,
    #[field(
        label = "Поведінка ЗВВ",
        hint = "Виробництво: змінні чи постійні загальновиробничі витрати (НП(С)БО 16, п. 16); порожньо — типова за кодом статті",
        derived(TYPICAL_RULE, &["costElement"])
    )]
    pub overhead_behavior: Option<Behavior>,
    #[field(
        label = "Елемент операційних витрат",
        hint = "Виробництво: елемент витрат форми № 2, рядки 2500–2520 (НП(С)БО 16, п. 21–26); порожньо — типовий за кодом статті",
        derived(TYPICAL_RULE, &["costElement"])
    )]
    pub element: Option<Element>,
}

/// The fields at the end of an expense item card (the card itself checks the enumerations); their
/// typical values are derived ([`derive_typical`]).
impl Extension for ArticleAttrsOfExpenseItem {
    type On = Of<ExpenseItem>;
    type Fields = Self;
    type Tables = NoTables;
}

/// The rule for the cost article attributes of a card with one of the module's codes (production.md
/// §4.3): the typical attribute for the code, with the element taken from the class 8 element that
/// the card names (`costElement`, `crate::model::articles::typical_of`), until the accountant
/// changes it; a cleared field is typical again. A card with another code derives nothing (a blank
/// field reads as the typical attribute, `crate::model::articles::of_item`).
pub const TYPICAL_RULE: &str = "production.typicalArticleAttr";

/// Applies [`TYPICAL_RULE`] to the card field of `scope`.
pub(crate) fn derive_typical(
    _ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let Some(code) = scope.code.filter(|c| is_module_code(c)) else {
        return Ok(None);
    };
    let element = scope.get("costElement").and_then(Value::as_str);
    let typical = typical_of(code, element);
    let f = ArticleAttrsOfExpenseItem::F;
    let mut r = Row::new();
    if scope.field == f.cost_article.name() {
        r.write(f.cost_article, typical.cost_article);
    } else if scope.field == f.overhead_behavior.name() {
        r.write(f.overhead_behavior, typical.overhead_behavior);
    } else if scope.field == f.element.name() {
        r.write(f.element, typical.element);
    }
    Ok(r.remove(scope.field))
}
