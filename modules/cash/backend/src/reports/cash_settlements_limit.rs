//! «Розрахунки готівкою з контрагентами (гранична сума)» (`cash.settlements_limit`).

use engine::accounting::reports::PeriodParams;
use engine::prelude::*;
use engine::report::{ColumnKey, period_subtitle};
use engine::typed::{FieldSet, ReportParams};

static DATE: ColumnKey<Date> = ColumnKey::flow("date");
static COUNTERPARTY: ColumnKey<String> = ColumnKey::flow("counterparty");
static DIRECTION: ColumnKey<String> = ColumnKey::flow("direction");
static AMOUNT: ColumnKey<Amount> = ColumnKey::flow("amount");
static LIMIT: ColumnKey<Amount> = ColumnKey::flow("limit");
static EXCESS: ColumnKey<Amount> = ColumnKey::flow("excess");
/// The totals without a column: the groups shown and those above the limit.
static GROUPS: ColumnKey<i64> = ColumnKey::flow("groups");
static EXCEEDED: ColumnKey<i64> = ColumnKey::flow("exceeded");

/// The parameters of «Розрахунки готівкою з контрагентами».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct CashSettlementsParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Лише перевищення", default_value(json!(false)))]
    pub only_exceeded: bool,
}

/// «Розрахунки готівкою з контрагентами» (`cash.settlements_limit`): each day's cash settlements
/// per counterparty and direction against the limit of п. 6 розд. II Положення НБУ № 148 (10 000
/// грн with businesses, 50 000 грн with individuals; [`crate::domain::limits`]). Each group row
/// (day, counterparty, direction) shows the total, the limit and the excess; its children are the
/// documents, with drill-down. `onlyExceeded` keeps only the groups above the limit.
pub struct CashSettlementsReport;

/// Code of the report.
pub const CASH_SETTLEMENTS_REPORT: &str = "cash.settlements_limit";

impl Report for CashSettlementsReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            CASH_SETTLEMENTS_REPORT,
            "Розрахунки готівкою з контрагентами (гранична сума)",
        )
        .params(CashSettlementsParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = CashSettlementsParams::from_params(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let only_exceeded = p.only_exceeded;
        let columns = vec![
            DATE.column("Дата"),
            COUNTERPARTY.column("Контрагент / документ"),
            DIRECTION.column("Напрям"),
            AMOUNT.column("Сума готівкою"),
            LIMIT.column("Гранична сума"),
            EXCESS.column("Перевищення"),
        ];
        let mut r = ReportResult::new(
            "Розрахунки готівкою з контрагентами",
            format!(
                "{} — гранична сума за день: 10 000 грн із суб'єктами господарювання, 50 000 грн із фізичними особами ({})",
                period_subtitle(from, to),
                crate::domain::limits::NORM
            ),
            columns,
        );
        let (mut groups, mut exceeded, mut excess_total) = (0i64, 0i64, Amount::ZERO);
        for g in crate::queries::limits::day_groups(ctx, &org, from, to, None)? {
            if only_exceeded && !g.exceeded() {
                continue;
            }
            groups += 1;
            let excess = match g.limit {
                Some(l) if g.total > l => g.total - l,
                _ => Amount::ZERO,
            };
            if excess.is_positive() {
                exceeded += 1;
                excess_total += excess;
            }
            let mut row = ReportRow::new(0)
                .style(RowStyle::Group)
                .put(&DATE, &g.date)
                .put(&COUNTERPARTY, &g.counterparty_name)
                .put(
                    &DIRECTION,
                    &match g.direction {
                        crate::model::ops::Direction::In => "Отримано",
                        crate::model::ops::Direction::Out => "Сплачено",
                    }
                    .to_string(),
                )
                .put(&AMOUNT, &g.total)
                .put(&EXCESS, &excess)
                .put_opt(&LIMIT, g.limit.as_ref());
            for (doc_id, amount) in &g.payments {
                let doc = ctx.document(doc_id)?;
                let label = ctx
                    .app()
                    .document_meta(&doc.doc_type)
                    .map(|m| m.label.clone())
                    .unwrap_or_else(|| doc.doc_type.clone());
                let drill = Drill::document(doc.id);
                row = row.child(
                    ReportRow::new(1)
                        .put(&DATE, &doc.date)
                        .put(
                            &COUNTERPARTY,
                            &format!(
                                "{label} {} від {}",
                                doc.number,
                                kernel::format_date_ua(doc.date)
                            ),
                        )
                        .put(&AMOUNT, amount)
                        .drill_row(&COUNTERPARTY, &[&AMOUNT], &drill),
                );
            }
            r.rows.push(row);
        }
        r.rows.push(
            ReportRow::new(0)
                .style(RowStyle::Total)
                .put(&COUNTERPARTY, &"Разом перевищень".to_string())
                .put(&EXCESS, &excess_total),
        );
        r.totals.put(GROUPS.key(), groups);
        r.totals.put(EXCEEDED.key(), exceeded);
        r.totals.put(EXCESS.key(), excess_total);
        Ok(r)
    }
}
