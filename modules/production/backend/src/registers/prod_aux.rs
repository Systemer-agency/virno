//! Register `production.aux` «Послуги допоміжних виробництв».

use engine::assets::FixedAsset;
use engine::kinds::{Division, ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

/// Services of auxiliary divisions by consumers.
pub const AUX: &str = AuxRecord::CODE;

/// A record of `production.aux`: an auxiliary division's service to one consumer (the consumer's
/// account, division and product, and the expense item of its debit), in quantity and at the
/// planned cost. The two divisions of the record are two roles: the division that renders the
/// service and the division that consumes it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "production.aux",
    label = "Послуги допоміжних виробництв",
    turnover
)]
pub struct AuxRecord {
    #[dim(label = "Допоміжний підрозділ")]
    pub aux_division: Option<Ref<Division>>,
    #[dim(label = "Послуга")]
    pub service: Option<Ref<Item>>,
    /// The debited account of the consumer (23, 24, 91, 92, 93, 151–153, 949 or a sub-account of
    /// the organization).
    #[dim(label = "Рахунок споживача", ctor = code(DimFormat::Account))]
    pub consumer_account: Option<String>,
    #[dim(label = "Підрозділ-споживач")]
    pub consumer_division: Option<Ref<Division>>,
    #[dim(label = "Продукт споживача")]
    pub consumer_product: Option<Ref<Item>>,
    #[dim(label = "Стаття витрат")]
    pub expense_item: Option<Ref<ExpenseItem>>,
    /// A consumer's object of capital investments on 151–153. It is an attribute of the movement,
    /// not a dimension (a register has at most six), and the closing and the report read it from
    /// the movements.
    #[attr(rename = "asset")]
    pub asset: Option<Ref<FixedAsset>>,
    #[resource(label = "Кількість")]
    pub qty: Qty,
    #[resource(label = "Сума за плановою собівартістю")]
    pub planned_amount: Amount,
}

pub fn def() -> RegisterDef {
    AuxRecord::register_def()
}
