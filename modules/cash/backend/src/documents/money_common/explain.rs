//! Explanations in the money documents: the hryvnia equivalent of an amount in a foreign currency
//! (`amountUah`, «Сума, грн»), such as «100,00 USD × 41,25 = 4 125,00 грн», which is the amount of
//! the document in the currency of its bank account or cash desk times the NBU rate on its date
//! (НП(С)БО 21 п. 5). The recalculation ([`super::recalc`]) builds the trace with the same
//! arithmetic that writes the field ([`kernel::trace::Calc::to_uah`], the formula of
//! [`kernel::FxRate::convert`]). A document in hryvnias has no explanation of `amountUah`, since it
//! is the amount itself.
//!
//! The norm is НП(С)БО 21 п. 5 as amended on 05.11.2024 (наказ Мінфіну № 460 від 24.09.2024), read
//! from zakon.rada.gov.ua: «Операції в іноземній валюті під час первісного визнання відображаються
//! у валюті звітності шляхом перерахунку суми в іноземній валюті із застосуванням валютного курсу
//! на початок дня, дати здійснення господарської операції …».

use engine::Basis;
use engine::explain::CalcRule;
use engine::prelude::*;
use kernel::trace::Unit;

use crate::documents::MONEY_DOCS;

/// The hryvnia equivalent of the amount of a money document in a foreign currency.
pub const AMOUNT_UAH: &str = "cash.amount_uah";

/// The calculation rules of the money documents.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let mut rule = CalcRule::new(AMOUNT_UAH, "Сума в гривнях за курсом НБУ")
        // The amount in the currency times the rate on the date of the operation.
        .norm(Basis::verified("НП(С)БО 21", "п. 5", 2024, 11, 5))
        .operand("amount", "Сума у валюті рахунку чи каси", Unit::Money)
        .operand("rate", "Курс НБУ на дату документа", Unit::FxRate)
        .help("cash", "doc-cash.bank_receipt")
        .since("0.13.1");
    for spec in MONEY_DOCS {
        rule = rule.subject(spec.code, "field:amountUah");
    }
    m.contribute::<engine::explain::CalcRules>(rule);
}
