//! Register `production.issues` «Витрати матеріалів у виробництво».

use engine::kinds::{Division, Item};
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

use crate::documents::production_order::ProductionOrder;

/// Materials issued to production (for «Витрати матеріалів проти норм»).
pub const ISSUES: &str = IssueRecord::CODE;

/// The reference type of a dimension of a production order: a document (the report builder
/// offers any document there).
pub(crate) const ORDER_DIM: Option<&str> = Some("document");

/// A record of `production.issues`: a material issued to a division for a product (and its order).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "production.issues",
    label = "Витрати матеріалів у виробництво",
    turnover
)]
pub struct IssueRecord {
    #[dim(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[dim(label = "Продукт")]
    pub product: Option<Ref<Item>>,
    #[dim(label = "Виробниче замовлення", ctor = new(ORDER_DIM))]
    pub order: Option<Ref<ProductionOrder>>,
    #[dim(label = "Матеріал")]
    pub item: Option<Ref<Item>>,
    #[resource(label = "Кількість")]
    pub qty: Qty,
}

pub fn def() -> RegisterDef {
    IssueRecord::register_def()
}
