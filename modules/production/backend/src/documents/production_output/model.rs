//! «Звіт виробництва» as structs: the header [`ProductionOutputHeader`], the rows of products,
//! services, materials written off by the norms and returnable waste, and the totals. The form
//! metadata is generated from them.

use engine::kinds::{Division, Employee, ExpenseItem, Item, Warehouse};
use engine::links::Executes;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, DocTotals, Link, Ref};

use crate::documents::common::order_choices;
use crate::documents::production_order::ProductionOrder;
use crate::model::catalogs::prod_bom::{Bom, BomData};
use crate::model::fields;

engine::document_kind!(
    /// «Звіт виробництва (випуск продукції)».
    pub ProductionOutput = "production.output"
);
engine::typed_document!(
    ProductionOutput => header = ProductionOutputHeader, tables = ProductionOutputTables,
    totals = ProductionOutputTotals
);

/// The header of «Звіт виробництва».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ProductionOutputHeader {
    #[field(
        label = "Підрозділ-виробник",
        derived(crate::documents::derived::DIVISION, &["date", "order"]),
        meta = fields::division_choices
    )]
    pub division: Ref<Division>,
    #[field(
        label = "Склад продукції",
        hint = "Склад готової продукції або напівфабрикатів; обов'язковий для продукції й відходів"
    )]
    pub warehouse: Option<Ref<Warehouse>>,
    #[field(label = "Зміна")]
    pub shift: Option<String>,
    /// The master who hands the products over and the storekeeper who accepts them: employee
    /// records working on the date of the report (Закон № 996-XIV ст. 9 ч. 2: the positions and
    /// names of the persons responsible for the operation).
    #[field(label = "Майстер (здав)", facet = "Керівництво", meta = engine::people::signer)]
    pub master: Option<Ref<Employee>>,
    #[field(label = "Комірник (прийняв)", facet = "Керівництво", meta = engine::people::signer)]
    pub storekeeper: Option<Ref<Employee>>,
    /// The inspector of the quality control who accepts the products: an employee record working on
    /// the report date.
    #[field(label = "Контролер ВТК", facet = "Керівництво", meta = engine::people::signer)]
    pub inspector: Option<Ref<Employee>>,
    #[field(
        label = "Виробниче замовлення",
        facet = "Підстава",
        meta = |f| order_choices(f, ProductionOutputHeader::F.division)
    )]
    pub order: Option<Link<Executes, ProductionOrder>>,
    #[field(
        label = "Списати матеріали за нормами в цьому документі",
        default_value(json!(false)),
        facet = "Облік"
    )]
    pub backflush: bool,
    #[field(
        label = "Склад матеріалів",
        facet = "Облік",
        derived(crate::documents::derived::MATERIALS_WAREHOUSE, &["division"])
    )]
    pub materials_warehouse: Option<Ref<Warehouse>>,
}

/// A row of «Продукція»: a product or semi-finished product received into stock, or a by-product.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ProductLine {
    #[field(label = "Продукт", meta = product_of_line)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(
        label = "Специфікація",
        choice(
            ChoiceParam::field(BomData::F.product.name(), Self::F.item)
                .message("специфікація «{value}» складена для іншого продукту")
        ),
        auto_fill
    )]
    pub bom: Option<Ref<Bom>>,
    #[field(
        label = "Облікова (планова) ціна",
        read_only,
        hint = "Планова собівартість одиниці на дату документа; 0 — планової немає, випуск оцінить закриття місяця"
    )]
    pub planned_price: Option<Price>,
    #[field(label = "Сума за плановою", read_only)]
    pub planned_amount: Option<Amount>,
    #[field(label = "Супутня продукція", default_value(json!(false)))]
    pub by_product: bool,
    #[field(
        label = "Оцінка супутньої продукції",
        hint = "Справедлива вартість або вартість можливого використання; зменшує собівартість основного продукту"
    )]
    pub by_product_value: Option<Amount>,
    #[field(
        label = "Основний продукт",
        hint = "Для супутньої продукції: собівартість якого продукту вона зменшує; порожньо — єдиний основний продукт документа"
    )]
    pub main_product: Option<Ref<Item>>,
}

/// The product of a row: a product or a semi; a by-product may also be a material or a
/// low-value item (НП(С)БО 16 п. 11).
fn product_of_line(f: FieldMeta) -> FieldMeta {
    let by = ProductLine::F.by_product;
    f.choice(fields::not_group_item())
        .choice(
            fields::kind_in(fields::PRODUCT_KINDS).when(Condition::field_in(by, &["false", ""])),
        )
        .choice(fields::kind_in(fields::BYPRODUCT_KINDS).when(Condition::field_in(by, &["true"])))
}

/// A row of «Роботи, послуги».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ServiceLine {
    #[field(label = "Послуга", meta = fields::service_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
}

/// A row of «Списано матеріалів за нормами» (the backflush).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct BackflushLine {
    #[field(label = "Матеріал", meta = fields::material_choices)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(label = "Продукт", meta = fields::output_product_soft)]
    pub product: Option<Ref<Item>>,
    #[field(label = "Стаття калькуляції", meta = fields::article_choices)]
    pub expense_item: Option<Ref<ExpenseItem>>,
    #[field(
        label = "Сума",
        read_only,
        hint = "У проведеному документі — собівартість за проводками, у чернетці — орієнтовна"
    )]
    pub amount_estimate: Option<Amount>,
}

/// A row of «Зворотні відходи».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WasteLine {
    #[field(label = "Відходи", meta = fields::waste_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    /// The price of possible use, derived from the specification of the row's product
    /// (`documents::derived::WASTE_BY_SPEC`, НП(С)БО 16 п. 12) until the accountant changes it.
    #[field(
        label = "Ціна можливого використання",
        derived(crate::documents::derived::WASTE_BY_SPEC, &["item", "product"])
    )]
    pub price: Price,
    /// The product whose specification gives the waste: derived when exactly one main product
    /// of the document gives this item (`documents::derived::WASTE_BY_SPEC`).
    #[field(
        label = "Від продукту",
        meta = fields::stock_product_soft,
        derived(crate::documents::derived::WASTE_BY_SPEC, &["item"])
    )]
    pub product: Option<Ref<Item>>,
    #[field(label = "Сума", read_only)]
    pub amount: Option<Amount>,
}

/// The table parts of «Звіт виробництва».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ProductionOutputTables {
    #[table(label = "Продукція")]
    pub products: Vec<ProductLine>,
    #[table(label = "Роботи, послуги")]
    pub services: Vec<ServiceLine>,
    #[table(label = "Списано матеріалів за нормами")]
    pub materials: Vec<BackflushLine>,
    #[table(label = "Зворотні відходи")]
    pub waste: Vec<WasteLine>,
}

/// The totals: the planned value of the output (the sum of its lines).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ProductionOutputTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}
