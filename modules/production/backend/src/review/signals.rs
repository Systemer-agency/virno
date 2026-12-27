//! The «Замовлення після строку» signal of «Виробництво»: the posted production orders that are not
//! closed and whose «Строк виконання» has passed while part of the plan is not produced (the same
//! lines as the «Виконання виробничих замовлень» report). It has no accounting substance, it is
//! planning: the number of orders and the oldest date.

use engine::Severity;
use engine::access::Perm;
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::SectionRef;

use crate::model::SECTION;
use crate::reports::orders_progress::order_lines;

/// The code of the signal.
pub const OVERDUE_ORDERS: &str = "production.overdue_orders";

const REPORT: &str = "production.orders_progress";
const SUBJECTS: &[Perm] = &[Perm::report(REPORT)];

/// «Замовлення після строку» (В-1).
struct OverdueOrders;

impl SignalSource for OverdueOrders {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            OVERDUE_ORDERS,
            "Замовлення після строку",
            "Проведені виробничі замовлення, не позначені виконаними, строк виконання яких минув, \
             а продукцію за планом випущено не всю",
            SUBJECTS,
        )
        .task("Завершити прострочені замовлення")
        .place(SectionRef::own(SECTION), 20)
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let mut due: Vec<Date> = order_lines(&read, &scope.org, Date::MIN, scope.today)?
            .into_iter()
            .filter(|o| o.overdue_on(scope.today))
            .filter_map(|o| o.header.due_date)
            .collect();
        due.sort();
        // saturate: a line count is shown as is; it cannot exceed u32::MAX
        let count = u32::try_from(due.len()).unwrap_or(u32::MAX);
        let text = match due.first() {
            Some(d) => format!("Найдавніший строк — {}", d.format("%d.%m.%Y")),
            None => String::new(),
        };
        let mut v = SignalValue::new(
            count,
            text,
            Severity::Warning,
            // Opens the report as of today with the filter, so it shows the same orders as the
            // count (an open order is in the report regardless of its date, so the period is the
            // current month).
            Target::Report {
                code: REPORT.to_string(),
                params: Some(
                    [
                        (
                            "from".to_string(),
                            serde_json::json!(Period::of(scope.today).first_day()),
                        ),
                        ("to".to_string(), serde_json::json!(scope.today)),
                        ("overdueOnly".to_string(), serde_json::json!(true)),
                    ]
                    .into(),
                ),
                run: true,
            },
        );
        if let Some(d) = due.first() {
            v = v.date(*d).overdue(count);
        }
        Ok(v)
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.signals(OverdueOrders);
}
