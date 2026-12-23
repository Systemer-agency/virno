//! Derived analytics values with their dates: the records of the register `analytics_derived`
//! ([`super::registers::ANALYTICS_DERIVED`]). The key is (the organization, the source catalog item
//! in `d1`, the type code in `d2`), the value is a [`DerivedRecord`], and the period is the date
//! from which the value applies («проєкт Альфа → Напрям = Мобільні з 01.09.2026»). Dates work as
//! for the rules: the period lock rejects a record in a closed period.
//!
//! At input, a document takes the value derived from the cost object of its block
//! ([`super::doc::fill_defaults`], a type with `derived_from_cost_object`) and keeps it in its
//! body. Reposting reads only the body, so a later record changes no past entry.

use chrono::NaiveDate;
use kernel::Id;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::AnalyticTypeCode;
use super::registers::ANALYTICS_DERIVED;
use crate::error::{Error, FieldError, Result};
use crate::typed::AnyItemRef;

/// The value of an `analytics_derived` record: the type's value from the date, or `None` if from
/// that date the source gives no value (ending an earlier one). Its key is the value field of the
/// register declaration ([`super::registers::DERIVED_VALUE`]): the report read (`Expr::Analytic` on
/// an account whose analytics is derived) takes the value by it (test
/// `the_key_of_a_record_is_that_of_the_declaration`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DerivedRecord {
    #[serde(rename = "derivedValue")]
    #[schemars(with = "Option<String>")]
    pub value: Option<Id>,
}

/// The value of type `ty` derived from item `source` in `org` on `date`. `None` if there is no
/// record up to that date, or the record in force gives none.
pub(crate) fn value_at(
    r: &dyn crate::posting::BoundedReads,
    org: &Id,
    source: AnyItemRef,
    ty: &AnalyticTypeCode,
    date: NaiveDate,
) -> Result<Option<Id>> {
    let source = source.to_string();
    let Some(rec) = r.slice_last(ANALYTICS_DERIVED, Some(org), date, &[&source, ty.as_str()])?
    else {
        return Ok(None);
    };
    let body: DerivedRecord = serde_json::from_value(rec.value).map_err(|e| {
        Error::internal(format!(
            "похідна аналітика «{}» від {source}: {e}",
            ty.as_str()
        ))
    })?;
    Ok(body.value)
}

/// An `analytics_derived` record as the history returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerivedFrom {
    pub from: NaiveDate,
    pub analytic_type: AnalyticTypeCode,
    pub value: Option<Id>,
}

/// The records of the values derived from `source` in `org`, by date then by type.
pub(crate) fn history(
    r: &dyn crate::posting::BoundedReads,
    org: &Id,
    source: AnyItemRef,
) -> Result<Vec<DerivedFrom>> {
    let source = source.to_string();
    let mut out = Vec::new();
    for rec in r.info_history(ANALYTICS_DERIVED, Some(org), &[&source])? {
        let Some(code) = rec.dims[1].as_deref() else {
            return Err(Error::internal(format!(
                "похідна аналітика від {source}: запис без виду аналітики"
            )));
        };
        let analytic_type = AnalyticTypeCode::parse(code).map_err(Error::internal)?;
        let body: DerivedRecord = serde_json::from_value(rec.value).map_err(|e| {
            Error::internal(format!("похідна аналітика «{code}» від {source}: {e}"))
        })?;
        out.push(DerivedFrom {
            from: rec.period,
            analytic_type,
            value: body.value,
        });
    }
    Ok(out)
}

/// Writes the value of type `ty` derived from `source` in `org`, effective from `from` (the period
/// lock rejects a closed date). The source must be a catalog item, not of another organization; the
/// type must be in «Види аналітики»; the value must be in the type's list. Errors of the fields
/// `sourceItem`, `analyticType` and `value` are returned together (1001).
pub(crate) fn set(
    ctx: &mut crate::ctx::WriteCtx<'_>,
    org: &Id,
    from: NaiveDate,
    source: AnyItemRef,
    ty: &AnalyticTypeCode,
    value: Option<AnyItemRef>,
) -> Result<()> {
    let Some(port) = super::resolve::port_of(ctx.app()).copied() else {
        return Err(Error::internal(
            "похідна аналітика: облікове ядро не зареєструвало аналітику",
        ));
    };
    let mut errors = Vec::new();
    {
        let read = ctx.read();
        match read.catalog_item_opt(&source.id())? {
            Some(item) if item.org.is_none_or(|o| o == *org) => {}
            Some(_) => errors.push(FieldError::new(
                "sourceItem",
                "Елемент-джерело належить іншій організації",
            )),
            None => errors.push(FieldError::new(
                "sourceItem",
                "Немає такого елемента довідника",
            )),
        }
        match (port.type_facts)(&read, ty)? {
            None => errors.push(FieldError::new(
                "analyticType",
                "Немає такого виду аналітики",
            )),
            Some(facts) => {
                if let Some(v) = value
                    && let Some(text) =
                        super::resolve::value_problem(&read, &port, Some(org), &facts, ty, v)?
                {
                    errors.push(FieldError::new("value", text));
                }
            }
        }
    }
    Error::check(errors)?;
    let body = serde_json::to_value(DerivedRecord {
        value: value.map(|v| v.id()),
    })?;
    ctx.set_core_info(
        ANALYTICS_DERIVED,
        Some(org),
        from,
        &[&source.to_string(), ty.as_str()],
        body,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The writer and the report read use one key for the value, the one in the register
    /// declaration (the read at `$.derivedValue` would never find a record `{"value": …}`).
    #[test]
    fn the_key_of_a_record_is_that_of_the_declaration() {
        let body = serde_json::to_value(DerivedRecord {
            value: Some(Id::new()),
        })
        .unwrap();
        let keys: Vec<&String> = body.as_object().unwrap().keys().collect();
        assert_eq!(keys, vec![super::super::registers::DERIVED_VALUE]);
    }
}
