//! `statements.shareEvents.set {org, events:[{date, kind, qty, note?}], year?, potential?,
//! preferred?}`: replaces the share capital events (opening number, issue, buyback, resale,
//! cancellation, split, consolidation), as well as the potential ordinary shares and the dividends
//! on preferred shares of `year`, for section IV of form 2 (П(С)БО 24).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use serde::Serialize;

use crate::domain::eps::{ShareEvent, ShareEventKind};
use crate::queries::store::{self, ShareEventRow, ShareSettings};

engine::input! {
    #[derive(Debug)]
    pub struct SetShareEventsInput {
        org: ["required", "uuid"],
        events: ["required", {"list_of_objects": {
            date: ["required", "date"],
            kind: ["required", {"one_of": ShareEventKind}],
            qty: ["required", "positive_integer"],
            note: ["trim", "string"],
        }}],
        year: ["integer"],
        potential: [{"min_number": 0}, "integer"],
        preferred: ["amount"],
    }
}

/// The share capital events of the organization after the change.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsShareEventsSaved")]
pub struct SetShareEventsOutput {
    pub events: Vec<ShareEventRow>,
}

pub struct ShareEventsSet;

impl Command for ShareEventsSet {
    const NAME: &'static str = "statements.shareEvents.set";
    /// A method of the screen «Фінансова звітність: комплект і затвердження» that writes, so it
    /// needs `RUN` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::Run);
    /// Why there is no screen (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Подій акціонерного капіталу на екрані ще немає (обмеження довідки «Фінансова звітність»); поки — через API",
    );
    const DESCRIPTION: &'static str =
        "Записати події акціонерного капіталу і дані розділу IV форми № 2";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("events", "Події"),
        ("events.date", "Дата"),
        ("events.kind", "Вид події"),
        ("events.qty", "Кількість акцій (коефіцієнт)"),
        ("events.note", "Примітка"),
        ("year", "Рік"),
        ("potential", "Потенційні прості акції"),
        ("preferred", "Дивіденди за привілейованими акціями"),
    ];
    /// The journal group: a setting of the statements.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    /// It replaces the events of the share capital (and the data of section IV of a year).
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    type Input = SetShareEventsInput;
    /// The organization whose events were written; the response holds the events read back.
    type Output = Id;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<SetShareEventsOutput>()
    }

    fn respond(&self, org: &Id, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(SetShareEventsOutput {
            events: store::share_events(ctx, org)?,
        })?)
    }

    fn execute(&self, input: SetShareEventsInput, ctx: &mut WriteCtx<'_>) -> Result<Id> {
        super::require_legal_org(ctx, &input.org)?;
        let mut rows = Vec::new();
        for e in &input.events {
            let kind = e.kind.get();
            rows.push(ShareEventRow {
                event: ShareEvent {
                    date: *e.date,
                    kind,
                    qty: e.qty,
                },
                // saturate: a missing note becomes an empty one
                note: e.note.clone().unwrap_or_default(),
            });
        }
        store::set_share_events(ctx, &input.org, &rows)?;
        if let Some(y) = input.year {
            let year = super::check_year(y)?;
            store::set_share_settings(
                ctx,
                &input.org,
                year,
                ShareSettings {
                    // saturate: potential shares not entered count as none
                    potential: input.potential.unwrap_or(0),
                    // saturate: preferred dividends not entered count as none
                    preferred: input.preferred.map(|a| *a).unwrap_or_default(),
                },
            )?;
        }
        Ok(*input.org)
    }
}
