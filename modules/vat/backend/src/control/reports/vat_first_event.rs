//! Report `vat.first_event`: the timeline of the first event of a contract.

use engine::accounting::reports::PeriodParams;
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::report::{ColumnKey, period_subtitle};
use engine::typed::{FieldEnum, FieldSet, Ref, ReportParams};

use crate::control::queries::ratios::key_label;
use crate::invoices::queries::first_event::{self, ContractKey, Direction, EventKind};

pub struct FirstEventReport;

const CONTRACT: ColumnKey<String> = ColumnKey::flow("contract");
const DATE: ColumnKey<Date> = ColumnKey::flow("date");
const DOCUMENT: ColumnKey<String> = ColumnKey::flow("document");
const EVENTS: ColumnKey<String> = ColumnKey::flow("events");
const SHIPMENTS: ColumnKey<Amount> = ColumnKey::flow("shipments");
const PAYMENTS: ColumnKey<Amount> = ColumnKey::flow("payments");
const COVER: ColumnKey<Amount> = ColumnKey::flow("cover");
const DELTA: ColumnKey<Amount> = ColumnKey::flow("delta");

/// The contract side that the report shows (`direction`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Side {
    #[default]
    #[value(code = "OUT", label = "Продаж (зобов'язання)")]
    Out,
    #[value(code = "IN", label = "Закупівля (кредит)")]
    In,
}

impl Side {
    fn direction(self) -> Direction {
        match self {
            Side::Out => Direction::Out,
            Side::In => Direction::In,
        }
    }
}

/// The parameters: the period, a counterparty and its contract, the side.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct FirstEventParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
    // A contract of the chosen counterparty.
    #[field(label = "Договір", meta = contract_choice, auto_fill)]
    pub contract: Option<Ref<Contract>>,
    #[field(label = "Напрям", default_value(json!(Side::Out.code())))]
    pub direction: Option<Side>,
}

/// The contract of the chosen counterparty.
fn contract_choice(f: FieldMeta) -> FieldMeta {
    let p = FirstEventParams::F;
    f.choice(
        ChoiceParam::field(p.counterparty.name(), p.counterparty)
            .message("Договір «{value}» укладено з іншим контрагентом"),
    )
}

impl Report for FirstEventReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("vat.first_event", "Перша подія з ПДВ за договорами")
            .params(FirstEventParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = FirstEventParams::from_params(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        // saturate: the parameter `direction` is optional; blank means the sales side (`Side::Out`,
        // the default of the report)
        let direction = p.direction.unwrap_or_default().direction();
        let only = p.counterparty.map(|cp| ContractKey {
            counterparty: Some(cp.id()),
            contract: p.contract.map(|c| c.id()),
        });
        let mut r = ReportResult::new(
            "Перша подія з ПДВ за договорами",
            period_subtitle(from, to),
            vec![
                CONTRACT.column("Контрагент / договір"),
                DATE.column("Дата"),
                DOCUMENT.column("Документ"),
                EVENTS.column("Подія"),
                SHIPMENTS.column("Відвантаження наростаючим підсумком"),
                PAYMENTS.column("Оплати наростаючим підсумком"),
                COVER.column("Перша подія наростаючим підсумком"),
                DELTA.column("База ПН / РК"),
            ],
        );
        let mut total = Amount::ZERO;
        let events = first_event::load(ctx, &org, direction, MomentBound::end_of_day(to), only)?;
        for (key, list) in events {
            let steps = first_event::walk(list);
            let mut group = ReportRow::new(0)
                .style(RowStyle::Group)
                .put(&CONTRACT, &key_label(ctx, key)?);
            let mut sum = Amount::ZERO;
            for s in steps.iter().filter(|s| s.group.moment.date >= from) {
                let mut kinds: Vec<&str> = s.group.events.iter().map(|e| e.kind.label()).collect();
                kinds.sort();
                kinds.dedup();
                let delta = s.delta();
                sum += delta;
                let drill = Drill::document(s.group.recorder);
                let mut row = ReportRow::new(1)
                    .put(&DATE, &s.group.moment.date)
                    .put(&DOCUMENT, &ctx.repr(&s.group.recorder.to_string())?)
                    .put(&EVENTS, &kinds.join(", "))
                    .put(&SHIPMENTS, &s.shipments)
                    .put(&PAYMENTS, &s.payments)
                    .put(&COVER, &s.after)
                    .put(&DELTA, &delta)
                    .drill_row(DOCUMENT.key(), &[DELTA.key()], &drill);
                if s.group.has(EventKind::Return) && delta.is_negative() {
                    row = row.put(&EVENTS, &format!("{} (потрібен РК)", kinds.join(", ")));
                }
                group = group.child(row);
            }
            if group.children.is_empty() {
                continue;
            }
            total += sum;
            r.rows.push(group.put(&DELTA, &sum));
        }
        r.totals.put(DELTA.key(), total);
        Ok(r)
    }
}
