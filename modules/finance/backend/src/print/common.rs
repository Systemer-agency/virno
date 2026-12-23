//! Helpers shared by several of the module's print forms: a numeric column, the accountants'
//! signatures and a financial contract's details.

use engine::prelude::*;
use print::data::{self, Align, Col, Width};
use print::format;

use crate::model::contract::FinContract;

/// A numeric column sharing the free width with the other numbers.
pub(crate) fn num(title: &str) -> Col {
    Col {
        title: title.to_string(),
        width: Width::Fr(1),
        align: Align::Right,
    }
}

/// «Склав» is the accountant, «Перевірив» the organization's chief accountant.
pub(crate) fn signatures(org: &Party) -> Value {
    json!([
        data::signature("Склав", "Бухгалтер", &engine::kernel::SignatoryName::BLANK),
        data::signature("Перевірив", "Головний бухгалтер", &org.accountant_name),
    ])
}

/// A contract's details: counterparty, name, kind, currency, rate and term.
pub(crate) fn contract_info(ctx: &PrintCtx<'_>, c: &FinContract) -> Vec<(String, String)> {
    let names = ctx.names();
    let mut v = vec![
        (
            "Контрагент".to_string(),
            names.get(&c.counterparty.to_string()),
        ),
        ("Договір".to_string(), c.name.clone()),
        ("Вид договору".to_string(), c.kind.label().to_string()),
    ];
    if c.is_foreign() {
        v.push(("Валюта".into(), c.currency().to_string()));
    }
    if !c.terms.rate.is_zero() {
        v.push((
            "Процентна ставка".into(),
            format!("{} % річних", format::decimal(c.terms.rate.value(), 0, 4)),
        ));
    }
    if let (Some(s), Some(m)) = (c.terms.start, c.terms.maturity_date()) {
        v.push(("Строк".into(), format::date_range(s, m)));
    }
    v
}
