//! «Ціна об'єкта витрат» with its dates: the records of the register `cost_object_prices`
//! ([`super::registers::COST_OBJECT_PRICES`]). The key is (the organization, the cost object in
//! `d1`), the value is a [`PriceRecord`], and the period is the date the price applies from. An
//! additional agreement changes the price from its date; this is a change in an estimate, so past
//! months are not recomputed (НП(С)БО 6 п. 6–8). The price is the object's total revenue without
//! VAT (НП(С)БО 15 п. 5, 10): the closing reads only it, and a revenue row split between stages
//! with «Розподілити рядок» takes the stage prices at the document date. Dates work as for the
//! rules: the period lock rejects a record in a closed period.

use chrono::NaiveDate;
use kernel::{Amount, Id};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::registers::COST_OBJECT_PRICES;
use crate::error::{Error, FieldError, Result};
use crate::typed::AnyItemRef;

/// The value of a `cost_object_prices` record: the price without VAT from the date, or `None` if
/// from that date the object has no price («без ціни»). Its key is the value field of the register
/// declaration ([`COST_OBJECT_PRICE`], test `the_key_of_a_record_is_that_of_the_declaration`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PriceRecord {
    #[serde(rename = "costObjectPrice")]
    #[schemars(with = "Option<String>")]
    pub price: Option<Amount>,
}

/// The price of cost object `object` in `org` on `date`. `None` if there is no record up to that
/// date, or the record in force gives none. This is the only read of the price: the closing and
/// «Розподілити рядок» by stage prices use it.
pub fn price_at(
    r: &dyn crate::posting::BoundedReads,
    org: &Id,
    object: AnyItemRef,
    date: NaiveDate,
) -> Result<Option<Amount>> {
    let key = object.to_string();
    let Some(rec) = r.slice_last(COST_OBJECT_PRICES, Some(org), date, &[&key])? else {
        return Ok(None);
    };
    Ok(record(&key, rec.value)?.price)
}

/// A `cost_object_prices` record as the history returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriceFrom {
    pub from: NaiveDate,
    pub price: Option<Amount>,
}

/// The prices of `object` in `org`, by date.
pub fn history(
    r: &dyn crate::posting::BoundedReads,
    org: &Id,
    object: AnyItemRef,
) -> Result<Vec<PriceFrom>> {
    let key = object.to_string();
    let mut out = Vec::new();
    for rec in r.info_history(COST_OBJECT_PRICES, Some(org), &[&key])? {
        out.push(PriceFrom {
            from: rec.period,
            price: record(&key, rec.value)?.price,
        });
    }
    out.sort_by_key(|p| p.from);
    Ok(out)
}

fn record(object: &str, value: serde_json::Value) -> Result<PriceRecord> {
    serde_json::from_value(value)
        .map_err(|e| Error::internal(format!("ціна об'єкта витрат {object}: {e}")))
}

/// Writes the price of `object` in `org` effective from `from` (`None` means no price from that
/// date; the period lock rejects a closed date). The object must be an analytic object of a type
/// that may be a cost object, not a group and not of another organization, and the price must be
/// above zero. Errors of the fields `costObject` and `price` are returned together (1001).
pub(crate) fn set(
    ctx: &mut crate::ctx::WriteCtx<'_>,
    org: &Id,
    from: NaiveDate,
    object: AnyItemRef,
    price: Option<Amount>,
) -> Result<()> {
    let Some(port) = super::resolve::port_of(ctx.app()).copied() else {
        return Err(Error::internal(
            "ціна об'єкта витрат: облікове ядро не зареєструвало аналітику",
        ));
    };
    let mut errors = Vec::new();
    {
        let read = ctx.read();
        match read.catalog_item_opt(&object.id())? {
            None => errors.push(FieldError::new("costObject", "Немає такого об'єкта витрат")),
            Some(item) if item.catalog_type != port.object_catalog => errors.push(FieldError::new(
                "costObject",
                format!(
                    "«{}» — не об'єкт аналітики: ціну задають об'єктам витрат",
                    item.name
                ),
            )),
            Some(item) if item.org.is_some_and(|o| o != *org) => errors.push(FieldError::new(
                "costObject",
                "Об'єкт витрат належить іншій організації",
            )),
            Some(item) if item.is_group => errors.push(FieldError::new(
                "costObject",
                format!("«{}» — група об'єктів: оберіть об'єкт", item.name),
            )),
            Some(item) => {
                let facts = match item.subtype.as_deref() {
                    Some(code) => {
                        let ty = super::AnalyticTypeCode::parse(code).map_err(Error::internal)?;
                        (port.type_facts)(&read, &ty)?
                    }
                    None => None,
                };
                if !facts.is_some_and(|f| f.may_be_cost_object) {
                    errors.push(FieldError::new(
                        "costObject",
                        format!(
                            "«{}» — значення виду, що не є об'єктом витрат: ціну задають лише об'єктам виду з ознакою «Може бути об'єктом витрат»",
                            item.name
                        ),
                    ));
                }
            }
        }
    }
    if price.is_some_and(|p| !p.is_positive()) {
        errors.push(FieldError::new(
            "price",
            "Ціна об'єкта витрат — сума без ПДВ, більша за нуль; без ціни — не вказуйте її",
        ));
    }
    Error::check(errors)?;
    let body = serde_json::to_value(PriceRecord { price })?;
    ctx.set_core_info(
        COST_OBJECT_PRICES,
        Some(org),
        from,
        &[&object.to_string()],
        body,
    )
}

#[cfg(test)]
mod tests {
    use super::super::registers::COST_OBJECT_PRICE;
    use super::*;

    /// The writer and the readers (the closing, «Розподілити рядок») use one key for the price, the
    /// one in the register declaration.
    #[test]
    fn the_key_of_a_record_is_that_of_the_declaration() {
        let body = serde_json::to_value(PriceRecord {
            price: Some(Amount::new(kernel::Decimal::new(30000000, 2))),
        })
        .unwrap();
        let keys: Vec<&String> = body.as_object().unwrap().keys().collect();
        assert_eq!(keys, vec![COST_OBJECT_PRICE]);
        assert_eq!(body[COST_OBJECT_PRICE], "300000.00");
        let back: PriceRecord = serde_json::from_value(body).unwrap();
        assert_eq!(
            back.price,
            Some(Amount::new(kernel::Decimal::new(30000000, 2)))
        );
    }
}
