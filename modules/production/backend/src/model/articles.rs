//! Cost articles (статті калькуляції): the attributes of the core's expense items that production
//! needs, namely the costing article, the behaviour of an overhead item (variable / fixed) and the
//! element of operating costs.
//!
//! The expense item catalog belongs to the core; the module keeps the attributes in the fields of
//! its card extension (`crate::extensions::expense_item`). A blank field takes the typical
//! attribute for the item code ([`default_attrs`]); the accountant may change any value on the card
//! or by `production.costArticle.set`.
//!
//! * НП(С)БО 16 п. 11–14: direct material costs, direct labour, other direct costs, overhead;
//! * НП(С)БО 16 п. 16: variable and fixed overhead (the fixed part is allocated within the normal
//!   capacity);
//! * НП(С)БО 16 п. 21–26: elements of operating costs (form 2, section II, lines 2500–2520).

use std::collections::HashMap;

use engine::core_catalogs::ExpenseItemData;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{FieldEnum, Kind, TypedRow};

use crate::extensions::expense_item::ArticleAttrsOfExpenseItem;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Costing article of an expense item (МР 373, п. 305: статті калькулювання).
#[derive(
    FieldEnum,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CostArticle {
    #[value(code = "MATERIALS", label = "Сировина й матеріали")]
    Materials,
    #[value(
        code = "PURCHASED_SEMIS",
        label = "Купівельні напівфабрикати та комплектуючі"
    )]
    PurchasedSemis,
    #[value(code = "SEMIS_OWN", label = "Напівфабрикати власного виробництва")]
    SemisOwn,
    #[value(code = "FUEL_ENERGY", label = "Паливо й енергія на технологічні цілі")]
    FuelEnergy,
    #[value(code = "WAGES", label = "Основна заробітна плата")]
    Wages,
    #[value(code = "SOCIAL", label = "Відрахування на соціальні заходи")]
    Social,
    #[value(code = "OTHER_DIRECT", label = "Інші прямі витрати")]
    OtherDirect,
    #[value(code = "AUX_SERVICES", label = "Послуги допоміжних виробництв")]
    AuxServices,
    #[value(code = "OVERHEAD_VARIABLE", label = "Змінні загальновиробничі витрати")]
    OverheadVariable,
    #[value(
        code = "OVERHEAD_FIXED",
        label = "Постійні розподілені загальновиробничі витрати"
    )]
    OverheadFixed,
    #[value(code = "DEFECTS", label = "Втрати від браку")]
    Defects,
}

impl CostArticle {
    /// Material articles (materials, purchased semi-finished products, own semi-finished products):
    /// they make up the `direct_materials` base and are the materials of the WIP methods.
    pub fn is_material(self) -> bool {
        matches!(
            self,
            CostArticle::Materials | CostArticle::PurchasedSemis | CostArticle::SemisOwn
        )
    }

    /// Articles valued by the method `direct_planned` of the WIP (МР 373 п. 578, method 2:
    /// direct costs only).
    pub fn is_direct(self) -> bool {
        matches!(
            self,
            CostArticle::Materials
                | CostArticle::PurchasedSemis
                | CostArticle::SemisOwn
                | CostArticle::FuelEnergy
                | CostArticle::Wages
                | CostArticle::Social
                | CostArticle::OtherDirect
        )
    }

    /// Articles in the `direct_costs` base of the overhead: every direct article, that is, all but
    /// the distributed overhead and the losses from defects.
    pub fn in_direct_costs_base(self) -> bool {
        !matches!(
            self,
            CostArticle::OverheadVariable | CostArticle::OverheadFixed | CostArticle::Defects
        )
    }
}

// The label is that of the register `production.overhead` («Змінні», «Постійні»); `Behavior::text`
// is the word of the texts (the doc comment below is the description of the JSON schema).
/// Behaviour of an overhead item (НП(С)БО 16 п. 16).
#[derive(
    FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Behavior {
    #[value(code = "VARIABLE", label = "Змінні")]
    Variable,
    #[value(code = "FIXED", label = "Постійні")]
    Fixed,
}

impl Behavior {
    /// The word used in texts and in the list of articles: «змінні», «постійні».
    pub fn text(self) -> &'static str {
        match self {
            Behavior::Variable => "змінні",
            Behavior::Fixed => "постійні",
        }
    }
}

/// Element of operating costs (НП(С)БО 16 п. 21–26; form 2, lines 2500–2520).
#[derive(
    FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Element {
    #[value(code = "MATERIAL", label = "Матеріальні затрати")]
    Material,
    #[value(code = "LABOR", label = "Витрати на оплату праці")]
    Labor,
    #[value(code = "SOCIAL", label = "Відрахування на соціальні заходи")]
    Social,
    #[value(code = "DEPRECIATION", label = "Амортизація")]
    Depreciation,
    #[value(code = "OTHER", label = "Інші операційні витрати")]
    Other,
}

impl Element {
    /// The element of a class 8 account (`expense_item.costElement`, Інструкція № 291, клас 8): 80
    /// is матеріальні затрати, 81 оплата праці, 82 соціальні заходи, 83 амортизація, 84 інші
    /// операційні витрати; anything else has none.
    pub fn of_class8(account: &str) -> Option<Element> {
        [
            (engine::acc::MATERIAL_COSTS.any(), Element::Material),
            (engine::acc::LABOR_COSTS.any(), Element::Labor),
            (engine::acc::SOCIAL_CONTRIBUTIONS.any(), Element::Social),
            (engine::acc::AMORTIZATION.any(), Element::Depreciation),
            (engine::acc::OTHER_OPERATING_COSTS.any(), Element::Other),
        ]
        .into_iter()
        .find(|(class, _)| account.starts_with(class.code()))
        .map(|(_, element)| element)
    }
}

/// Attributes of an expense item as a cost article.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArticleAttrs {
    pub cost_article: CostArticle,
    pub overhead_behavior: Behavior,
    pub element: Element,
}

impl ArticleAttrs {
    const fn new(cost_article: CostArticle, overhead_behavior: Behavior, element: Element) -> Self {
        ArticleAttrs {
            cost_article,
            overhead_behavior,
            element,
        }
    }
}

/// Codes of the expense items the module uses in its postings.
pub mod code {
    pub const PRODUCTION_MATERIALS: &str = "production_materials";
    pub const OVERHEAD_MATERIALS: &str = "overhead_materials";
    pub const SEMIS_OWN: &str = "semis_own";
    pub const PURCHASED_SEMIS: &str = "purchased_semis";
    pub const FUEL_ENERGY: &str = "fuel_energy";
    pub const AUX_SERVICES: &str = "aux_services";
    pub const OVERHEAD_VARIABLE: &str = "overhead_variable";
    pub const OVERHEAD_FIXED: &str = "overhead_fixed";
    pub const DEFECTS: &str = "defects";

    /// Every code of the module: a new card with one of them gets its typical attributes.
    pub const ALL: &[&str] = &[
        PRODUCTION_MATERIALS,
        OVERHEAD_MATERIALS,
        SEMIS_OWN,
        PURCHASED_SEMIS,
        FUEL_ENERGY,
        AUX_SERVICES,
        OVERHEAD_VARIABLE,
        OVERHEAD_FIXED,
        DEFECTS,
    ];
}

/// Whether an expense item code is one of the module's ([`code::ALL`]). The core's items (`salary`,
/// `materials` …) are not; the module's seeder saves the attributes of the mapped ones
/// (`crate::setup::seed`).
pub fn is_module_code(c: &str) -> bool {
    code::ALL.contains(&c)
}

/// Typical attributes by the code of the expense item, for the seeder of the module and for the
/// mapping of the core items (`salary`, `esv`, `depreciation`, `utilities`, `rent` and the others
/// named here). Every other item is «інші прямі витрати», fixed.
pub fn default_attrs(code: &str) -> ArticleAttrs {
    use Behavior::{Fixed, Variable};
    use CostArticle as A;
    use Element as E;
    match code {
        code::PRODUCTION_MATERIALS | "materials" => {
            ArticleAttrs::new(A::Materials, Variable, E::Material)
        }
        code::SEMIS_OWN => ArticleAttrs::new(A::SemisOwn, Variable, E::Material),
        code::PURCHASED_SEMIS => ArticleAttrs::new(A::PurchasedSemis, Variable, E::Material),
        code::FUEL_ENERGY => ArticleAttrs::new(A::FuelEnergy, Variable, E::Material),
        code::AUX_SERVICES => ArticleAttrs::new(A::AuxServices, Variable, E::Other),
        code::OVERHEAD_VARIABLE => ArticleAttrs::new(A::OverheadVariable, Variable, E::Other),
        code::OVERHEAD_FIXED => ArticleAttrs::new(A::OverheadFixed, Fixed, E::Other),
        code::DEFECTS => ArticleAttrs::new(A::Defects, Fixed, E::Other),
        code::OVERHEAD_MATERIALS => ArticleAttrs::new(A::OtherDirect, Variable, E::Material),
        "salary" => ArticleAttrs::new(A::Wages, Fixed, E::Labor),
        "esv" => ArticleAttrs::new(A::Social, Fixed, E::Social),
        "depreciation" => ArticleAttrs::new(A::OtherDirect, Fixed, E::Depreciation),
        "utilities" => ArticleAttrs::new(A::OtherDirect, Variable, E::Other),
        _ => ArticleAttrs::new(A::OtherDirect, Fixed, E::Other),
    }
}

/// Writes the attributes into the data of an expense item card (the fields of the extension).
pub(crate) fn write(data: &mut Row, a: ArticleAttrs) {
    let f = ArticleAttrsOfExpenseItem::F;
    data.write(f.cost_article, a.cost_article);
    data.write(f.overhead_behavior, a.overhead_behavior);
    data.write(f.element, a.element);
}

/// The typical attributes of an expense item card are those of its code ([`default_attrs`]), except
/// that the element comes from the class 8 element that the core card names (`costElement`), when
/// it names one, so the element is declared once, on the card. For example, «Паливно-мастильні
/// матеріали» of the fuel module names 803, so here it is «Матеріальні затрати», not the «Інші» of
/// an unknown code.
pub(crate) fn typical(item: &CatalogItem) -> Result<ArticleAttrs> {
    let core = item.data_draft::<ExpenseItemData>().strict()?.cost_element;
    Ok(typical_of(&item.code, core.as_ref().map(|acc| acc.code())))
}

/// [`typical`] of a card of the code `code` naming the element of class 8 `cost_element`.
pub(crate) fn typical_of(code: &str, cost_element: Option<&str>) -> ArticleAttrs {
    let mut a = default_attrs(code);
    if let Some(e) = cost_element.and_then(Element::of_class8) {
        a.element = e;
    }
    a
}

/// Returns the attributes of an expense item card, with the typical attribute ([`typical`]) in each
/// blank field; the accompanying `true` means that every field is blank (nothing was set).
fn of_item(item: &CatalogItem) -> Result<(ArticleAttrs, bool)> {
    let set = item.data_draft::<ArticleAttrsOfExpenseItem>().strict()?;
    let typical = typical(item)?;
    let blank =
        set.cost_article.is_none() && set.overhead_behavior.is_none() && set.element.is_none();
    let a = ArticleAttrs {
        cost_article: match set.cost_article {
            Some(v) => v,
            None => typical.cost_article,
        },
        overhead_behavior: match set.overhead_behavior {
            Some(v) => v,
            None => typical.overhead_behavior,
        },
        element: match set.element {
            Some(v) => v,
            None => typical.element,
        },
    };
    Ok((a, blank))
}

/// The attributes of an expense item: the fields of its card, otherwise the typical ones for its
/// code (for an unknown item, those of «інші прямі витрати»).
pub fn attrs_of(ctx: &dyn engine::BoundedReads, expense_item: &Id) -> Result<ArticleAttrs> {
    Ok(match ctx.catalog_item_opt(expense_item)? {
        Some(item) => of_item(&item)?.0,
        None => default_attrs(""),
    })
}

/// A cache of attributes for one calculation (the closing steps and reports read many).
pub struct Attrs<'c, 'a> {
    ctx: &'c (dyn engine::BoundedReads + 'a),
    cache: HashMap<Option<String>, ArticleAttrs>,
}

impl<'c, 'a> Attrs<'c, 'a> {
    pub fn new(ctx: &'c (dyn engine::BoundedReads + 'a)) -> Self {
        Attrs {
            ctx,
            cache: HashMap::new(),
        }
    }

    /// The attributes of an article given as a subconto value; `None` is an entry without an
    /// expense item, treated as «інші прямі витрати», fixed.
    pub fn of(&mut self, article: Option<&str>) -> Result<ArticleAttrs> {
        let key = article.map(str::to_string);
        if let Some(a) = self.cache.get(&key) {
            return Ok(*a);
        }
        let what = "аналітика «Стаття витрат» проводки";
        let a = match engine::stored_id(article, what)? {
            Some(id) => attrs_of(self.ctx, &id)?,
            None => default_attrs(""),
        };
        self.cache.insert(key, a);
        Ok(a)
    }
}

/// An expense item with its attributes (`production.costArticle.list`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ArticleRow {
    #[schemars(with = "String")]
    pub expense_item: Id,
    pub code: String,
    pub name: String,
    pub account: String,
    pub cost_article: CostArticle,
    #[serde(rename = "costArticle$")]
    pub cost_article_label: &'static str,
    pub overhead_behavior: Behavior,
    #[serde(rename = "overheadBehavior$")]
    pub overhead_behavior_label: &'static str,
    pub element: Element,
    #[serde(rename = "element$")]
    pub element_label: &'static str,
    // «No row» below means that no field of the card is set; the doc comment is the description in
    // the JSON schema (`rpc.discover`).
    /// The attributes are the typical ones of the code (no row was stored).
    pub typical: bool,
}

/// Every expense item (not groups) with its attributes, ordered by code.
pub fn list(ctx: &engine::ReadCtx<'_>) -> Result<Vec<ArticleRow>> {
    let mut items = ctx.catalog_items(ExpenseItem::CODE, None)?;
    items.retain(|i| !i.is_group);
    items.sort_by(|a, b| a.code.cmp(&b.code));
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        let (a, typical) = of_item(&i)?;
        out.push(ArticleRow {
            expense_item: i.id,
            account: i
                .data
                .read(ExpenseItemData::F.account)?
                .map_or_else(String::new, |a| a.code().to_string()),
            code: i.code,
            name: i.name,
            cost_article: a.cost_article,
            cost_article_label: a.cost_article.label(),
            overhead_behavior: a.overhead_behavior,
            overhead_behavior_label: a.overhead_behavior.text(),
            element: a.element,
            element_label: a.element.label(),
            typical,
        });
    }
    Ok(out)
}

/// One change of `production.costArticle.set`.
#[derive(Debug, Clone)]
pub struct ArticleChange {
    pub expense_item: Id,
    pub cost_article: CostArticle,
    pub overhead_behavior: Behavior,
    pub element: Element,
}

/// Stores the attributes of expense items in their cards through the catalog API, which validates
/// the card and gives it a new version. Every item must exist and not be a group; all problems are
/// reported at once (paths `items[i].expenseItem`; the messages for a card that cannot be saved
/// carry the item name), and then nothing is written. Returns the expense items whose cards got a
/// new version (an item that already holds the values is not saved again).
pub fn set(ctx: &mut WriteCtx<'_>, changes: &[ArticleChange]) -> Result<Vec<Id>> {
    let mut errors = Vec::new();
    let mut items = Vec::with_capacity(changes.len());
    for (i, c) in changes.iter().enumerate() {
        match ctx.read().catalog_item_opt(&c.expense_item)? {
            Some(it) if it.catalog_type == ExpenseItem::CODE && !it.is_group => items.push(it),
            Some(it) if it.catalog_type == ExpenseItem::CODE => errors.push(FieldError::new(
                format!("items[{i}].expenseItem"),
                format!(
                    "Статті, рядок {}: «{}» — група статей витрат, оберіть статтю",
                    i + 1,
                    it.name
                ),
            )),
            _ => errors.push(FieldError::new(
                format!("items[{i}].expenseItem"),
                format!("Статті, рядок {}: статтю витрат не знайдено", i + 1),
            )),
        }
    }
    Error::check(errors)?;
    ctx.savepoint(|ctx| {
        let mut errors = Vec::new();
        let mut changed = Vec::new();
        for (i, (c, item)) in changes.iter().zip(items).enumerate() {
            let mut data = item.data.clone();
            write(
                &mut data,
                ArticleAttrs::new(c.cost_article, c.overhead_behavior, c.element),
            );
            if data == item.data {
                // The card already holds these values, so it gets no new version.
                continue;
            }
            let input = CatalogItemInput {
                id: Some(item.id),
                data: Some(data),
                ..CatalogItemInput::default()
            };
            match ctx.save_catalog_item(ExpenseItem::CODE, input) {
                Ok(_) => changed.push(item.id),
                Err(Error::Validation { messages }) => {
                    errors.extend(messages.into_iter().map(|m| {
                        FieldError::new(
                            format!("items[{i}].expenseItem"),
                            format!(
                                "Статті, рядок {}: картку «{}» не записано: {}",
                                i + 1,
                                item.name,
                                m.message
                            ),
                        )
                    }));
                }
                Err(e) => return Err(e),
            }
        }
        Error::check(errors)?;
        Ok(changed)
    })
}

/// Id of a seeded expense item the postings of the module need.
pub fn required_item(ctx: &dyn PostingReads, code: &str) -> Result<Id> {
    match ctx.catalog_by_code(ExpenseItem::CODE, code)? {
        Some(i) => Ok(i.id),
        None => Err(Error::business(format!(
            "Не знайдено статтю витрат з кодом «{code}». Її створює програма; відновіть статтю в довіднику «Статті витрат» з цим кодом"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typical_attributes_follow_the_spec_table() {
        // Salary → wages/fixed, esv → social/fixed, depreciation → other_direct/fixed, utilities →
        // other_direct/variable, rent → other_direct/fixed.
        let a = default_attrs("salary");
        assert_eq!(
            (a.cost_article, a.overhead_behavior),
            (CostArticle::Wages, Behavior::Fixed)
        );
        let a = default_attrs("esv");
        assert_eq!(
            (a.cost_article, a.overhead_behavior),
            (CostArticle::Social, Behavior::Fixed)
        );
        let a = default_attrs("utilities");
        assert_eq!(
            (a.cost_article, a.overhead_behavior),
            (CostArticle::OtherDirect, Behavior::Variable)
        );
        assert_eq!(default_attrs("depreciation").element, Element::Depreciation);
        assert_eq!(default_attrs("rent").overhead_behavior, Behavior::Fixed);
        assert_eq!(
            default_attrs("whatever").cost_article,
            CostArticle::OtherDirect
        );
        assert_eq!(
            default_attrs(code::AUX_SERVICES).overhead_behavior,
            Behavior::Variable
        );
        assert!(default_attrs(code::SEMIS_OWN).cost_article.is_material());
        assert!(!CostArticle::Defects.in_direct_costs_base());
        assert!(CostArticle::Social.is_direct());
        assert!(!CostArticle::AuxServices.is_direct());
        for &a in CostArticle::ALL {
            assert_eq!(CostArticle::parse(a.code()), Some(a));
        }
        for &e in Element::ALL {
            assert_eq!(Element::parse(e.code()), Some(e));
        }
        assert_eq!(Element::of_class8("803"), Some(Element::Material));
        assert_eq!(Element::of_class8("811"), Some(Element::Labor));
        assert_eq!(Element::of_class8("84"), Some(Element::Other));
        assert_eq!(Element::of_class8("92"), None);
        assert_eq!(Element::of_class8("8"), None);
    }
}
