//! `numbering.list {org, year}` returns the numbering of every document type of an organization in
//! a year: the last number, «Початковий номер» and the next number. The types are those the
//! organization's menu shows (`meta.sections` by its profile): a type of a module it does not use
//! («Оприбуткування лишків у магазинах» without shops) has no numbers to continue.

use std::collections::BTreeSet;

use chrono::Datelike;
use schemars::JsonSchema;
use serde::Serialize;

use super::{NumberingRow, numbered, row};
use crate::error::Result;
use crate::kinds::Organization;
use crate::meta::DocumentTypeMeta;
use crate::typed::Kind;
use crate::usecase::Query;
use kernel::Id;

crate::input! {
    #[derive(Debug)]
    pub struct NumberingListInput {
        org: ["required", "uuid"],
        year: ["required", "positive_integer", {"min_number": 2000}, {"max_number": 2100}],
    }
}

/// `{org, year, rows}`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "NumberingList")]
pub struct NumberingListOutput {
    pub org: Id,
    pub year: i32,
    /// The document types that the program numbers and the organization's menu shows, by name.
    pub rows: Vec<NumberingRow>,
}

pub struct NumberingList;

impl Query for NumberingList {
    const NAME: &'static str = "numbering.list";
    /// Read by everyone, as the policy and the settings of the program.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Нумерація документів за рік";
    const DETAILS: &'static str = "Для кожного виду документа, який меню показує організації: останній номер, який дала програма, початковий номер (numbering.start.set) і номер наступного нового документа.";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("org", "Організація"), ("year", "Рік")];
    type Speed = crate::usecase::SlowOnLargeData;
    type Input = NumberingListInput;
    type Output = NumberingListOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: NumberingListInput,
        ctx: &crate::ctx::ReadCtx<'_>,
    ) -> Result<NumberingListOutput> {
        let organization = ctx.catalog_item_of(Organization::CODE, &input.org)?;
        let year = i32::try_from(input.year).unwrap_or_else(|_| ctx.today().year());
        // The profile on the last day of the year (the applicability on its date).
        let on = kernel::Period::new(year, 12)
            .map_err(|e| crate::error::Error::field("year", e.to_string()))?
            .last_day();
        let profile = crate::accounting::tax_profile::on::profile_on(ctx, &organization.id, on)?;
        let app = ctx.app();
        // The sections the menu of the organization shows (`meta.sections`).
        let sections: BTreeSet<&str> = app
            .sections()
            .into_iter()
            .filter(|s| s.visible.as_ref().is_none_or(|v| v.holds(&profile)))
            .map(|s| s.code.as_str())
            .collect();
        let in_menu = |m: &DocumentTypeMeta| {
            m.placements().iter().any(|p| {
                sections.contains(p.section.as_str())
                    && app.applies(
                        crate::platform::manifest::Applied::Document(&m.code),
                        p.visible.as_ref(),
                        &profile,
                    )
            })
        };
        let mut rows = Vec::new();
        for meta in app.document_metas().filter(|m| numbered(m) && in_menu(m)) {
            rows.push(row(ctx, &input.org, meta, year)?);
        }
        rows.sort_by_cached_key(|r| crate::platform::catalog::uk_sort_key(&r.label));
        Ok(NumberingListOutput {
            org: *input.org,
            year,
            rows,
        })
    }
}
