//! Primary register `fop.income_src` «Записи книги обліку доходів (вручну)»: the records of the
//! document «Запис книги обліку доходів» and of the calculator `fop.commission_income` (the income
//! from a commission agent that no money shows) the calculator `fop.income` reads.

use engine::kinds::{Counterparty, Kved};
use engine::prelude::*;
use engine::typed::{FieldEnum, Ref, RegisterRecord};

use super::fop_income::IncomeKind;

/// Primary register of manual income records (document «Запис книги обліку доходів»).
pub const INCOME_SRC: &str = IncomeSrcRecord::CODE;

/// Marks income in violation of the conditions of the single tax (п. 293.4, 293.5 ПКУ); blank
/// otherwise.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViolationMark {
    #[value(code = "1", label = "Так")]
    Yes,
}

/// A manual record of the income book.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "fop.income_src", label = "Записи доходу (вручну)", turnover)]
pub struct IncomeSrcRecord {
    #[dim(label = "Вид")]
    pub kind: IncomeKind,
    #[dim(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
    #[dim(label = "КВЕД")]
    pub kved: Option<Ref<Kved>>,
    #[dim(label = "За ставкою 15 %")]
    pub violation: Option<ViolationMark>,
    #[resource(label = "Сума, грн")]
    pub amount: Amount,
    #[resource(label = "ПДВ, грн")]
    pub vat: Amount,
}

pub fn def() -> RegisterDef {
    IncomeSrcRecord::register_def()
}
