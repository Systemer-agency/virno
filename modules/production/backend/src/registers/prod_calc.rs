//! Register `production.calc` «Калькуляція фактичної собівартості».

use engine::kinds::{Division, ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

/// Results of the closing calculation by articles (written by the level steps).
pub const CALC: &str = CalcRecord::CODE;

/// A record of `production.calc`: the calculation of a division's product for one cost article: the
/// WIP at the end of the month, the actual cost of the output, the output at the planned cost and
/// the correction to the actual one.
#[derive(RegisterRecord, Debug, Clone, PartialEq, Default)]
#[register(
    code = "production.calc",
    label = "Калькуляція фактичної собівартості",
    turnover
)]
pub struct CalcRecord {
    #[dim(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[dim(label = "Продукт")]
    pub product: Option<Ref<Item>>,
    #[dim(label = "Стаття калькуляції")]
    pub article: Option<Ref<ExpenseItem>>,
    #[resource(label = "НЗВ на кінець місяця")]
    pub wip: Amount,
    #[resource(label = "Фактична собівартість випуску")]
    pub actual: Amount,
    #[resource(label = "Випуск за плановою собівартістю")]
    pub planned: Amount,
    #[resource(label = "Коригування до фактичної")]
    pub correction: Amount,
}

pub fn def() -> RegisterDef {
    CalcRecord::register_def()
}
