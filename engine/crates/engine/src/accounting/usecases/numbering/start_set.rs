//! `numbering.start.set {org, type, year, start}` sets «Початковий номер» of a document type's
//! numbering in an organization for a year. An accountant who moves from BAS in the middle of a
//! year continues its numbering: the next new document gets `start` (`ПКО-000458`), and the gap
//! check (`engine.document_numbering_continuous`) counts from it, since the numbers below were
//! given by the program the books came from. `start` is above every number of the sequence already
//! held in the year (by a document of the type, or by a cash order number that another module
//! reserved): the program never gives a number twice. The change log records it, before and after.

use super::{NumberingNumbers, NumberingRow, numbered, numbers, row_of};
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::kinds::Organization;
use crate::typed::Kind;
use crate::usecase::Command;

/// The largest start: the numbers of the program have 6 digits (`ПКО-000001`).
const MAX_START: i64 = 999_999;

crate::input! {
    #[derive(Debug)]
    pub struct NumberingStartSetInput {
        org: ["required", "uuid"],
        "type": ["trim", "required", "string"],
        year: ["required", "positive_integer", {"min_number": 2000}, {"max_number": 2100}],
        start: ["required", "positive_integer", {"max_number": 999999}],
    }
}

pub struct NumberingStartSet;

impl Command for NumberingStartSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "numbering.start.set";
    /// The transfer from BAS / 1С is a part of the accounting setup (`special:setup`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::SETUP);
    const DESCRIPTION: &'static str = "Початковий номер нумерації";
    const DETAILS: &'static str = "Наступний новий документ виду отримає номер start; перевірка пропусків у нумерації рахує від нього. start — більший за кожен номер послідовності, який уже має документ цього року; 1 — нумерація з початку.";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("org", "Організація"),
        ("type", "Вид документа"),
        ("year", "Рік"),
        ("start", "Початковий номер"),
    ];
    type Input = NumberingStartSetInput;
    type Output = NumberingNumbers;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<NumberingRow>()
    }

    /// The row of `numbering.list` of the type: the numbers the write computed, the names of the
    /// type read again.
    fn respond(
        &self,
        done: &NumberingNumbers,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        let meta = ctx
            .app()
            .document_meta(done.doc_type.as_str())
            .ok_or_else(|| Error::internal("вид документа без опису"))?;
        Ok(serde_json::to_value(row_of(meta, done))?)
    }

    fn execute(
        &self,
        input: NumberingStartSetInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<NumberingNumbers> {
        let org = *input.org;
        let organization = ctx.catalog_item_of(Organization::CODE, &org)?;
        let ty = input.r#type.trim().to_string();
        let year = i32::try_from(input.year)
            .map_err(|_| Error::field("year", "Рік поза межами 2000–2100"))?;
        let start = input.start;
        if !(1..=MAX_START).contains(&start) {
            return Err(Error::field("start", "Початковий номер — від 1 до 999999"));
        }
        let meta = ctx
            .app()
            .document_meta(&ty)
            .filter(|m| numbered(m))
            .cloned()
            .ok_or_else(|| {
                Error::field(
                    "type",
                    format!("Вид документа «{ty}» не має нумерації, яку веде програма"),
                )
            })?;
        let read = ctx.read();
        if let Some(held) =
            crate::accounting::invariants::numbering::largest_held(&read, &org, &ty, year)?
            && start <= held
        {
            return Err(Error::field(
                "start",
                format!(
                    "Номер {}{held:06} уже має документ «{}» за {year} рік. Початковий номер має бути більшим за {held}: програма не дає номер двічі",
                    meta.number_prefix, meta.label
                ),
            ));
        }
        let before = read.numbering_of(&org, &ty, year)?.start;
        ctx.set_numbering_start(&org, &ty, year, start)?;
        ctx.audit_entry(crate::audit::AuditEntry {
            action: "SET_NUMBERING_START",
            entity: crate::audit::AuditEntity::Organization.into(),
            entity_id: org.to_string(),
            object_type: ty.clone(),
            label: format!(
                "Нумерація «{}» за {year} рік ({})",
                meta.label_plural, organization.name
            ),
            org: Some(org),
            version: None,
            details: serde_json::to_value(StartRecord {
                doc_type: ty.clone(),
                year,
                before,
                after: start,
            })?,
        })?;
        numbers(&ctx.read(), &org, &meta, year)
    }
}

/// The details of a record `SET_NUMBERING_START` of the journal: the start before and after.
#[derive(serde::Serialize)]
struct StartRecord {
    #[serde(rename = "type")]
    doc_type: String,
    year: i32,
    before: Option<i64>,
    after: i64,
}
