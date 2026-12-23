//! `closing.dividend_advance_paid`: the profit tax advance accrued by a dividend payment is paid
//! «до/або одночасно з виплатою дивідендів» (ПКУ абз. 3 пп. 57.1-1.2). By the end of the payment
//! day, the advance paid (the register `closing.dividend_advance`, `PAID`: «Сплата податків і
//! зборів» of the kind «Авансовий внесок при виплаті дивідендів») covers the advance accrued
//! (`ACCRUED`), both counted from the start of the register. The finding is a warning: paying the
//! tax late means a fine and a penalty (ст. 126, 129 ПКУ), not an error in the books.

use engine::prelude::*;
use engine::typed::RegisterRecord as _;
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use super::RPKU;
use crate::domain::format::money;
use crate::registers::dividend_advance::{AdvanceOp, DIVIDEND_ADVANCE, DividendAdvanceRecord};

/// Code of the rule.
pub const CODE: &str = "closing.dividend_advance_paid";

/// See the module documentation.
pub struct DividendAdvancePaid;

impl Invariant for DividendAdvancePaid {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Авансовий внесок з податку на прибуток сплачено до або одночасно з виплатою дивідендів"
    }

    fn norm(&self) -> &str {
        "ПКУ пп. 57.1-1.2 абз. 3 (авансовий внесок вноситься до бюджету до/або одночасно з виплатою дивідендів)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Податковий кодекс України",
                "пп. 57.1-1.2",
                RPKU.0,
                RPKU.1,
                RPKU.2,
            ))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.14.0")
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let read = &ctx.read;
        let mut q = MovementQuery::new(DIVIDEND_ADVANCE, *org);
        if let Some(to) = area.to {
            q = q.through(MomentBound::end_of_day(to));
        }
        // (date, operation, amount, recorder) in the order of the moments
        let mut rows: Vec<(Date, AdvanceOp, Amount, Id)> = Vec::new();
        for m in read.movements(&q)? {
            let r = DividendAdvanceRecord::from_reg_row(&m.row)?;
            rows.push((m.moment.date, r.operation, r.amount, m.recorder_id));
        }
        let through = |day: Date, op: AdvanceOp| -> Amount {
            rows.iter()
                .filter(|(d, o, _, _)| *d <= day && *o == op)
                .map(|(_, _, a, _)| *a)
                .sum()
        };
        for (date, op, _, payment) in &rows {
            if *op != AdvanceOp::Accrued || area.from.is_some_and(|f| *date < f) {
                continue;
            }
            let accrued = through(*date, AdvanceOp::Accrued);
            let paid = through(*date, AdvanceOp::Paid);
            if paid >= accrued {
                continue;
            }
            let title = match read.document_title(payment)? {
                Some(t) => t,
                // A recorder without a title: its id.
                None => payment.to_string(),
            };
            out.push(
                Finding::new(format!(
                    "Авансовий внесок при виплаті дивідендів {} сплачено не повністю: нараховано {}, сплачено {} (пп. 57.1-1.2 ПКУ) — {title}",
                    kernel::format_date_ua(*date),
                    money(accrued),
                    money(paid)
                ))
                .key(Value::from(payment.to_string()))
                .at(*date)
                .magnitude((accrued - paid).decimal())
                .cause("Авансовий внесок з податку на прибуток вноситься до бюджету до/або одночасно з виплатою дивідендів (абз. 3 пп. 57.1-1.2 ПКУ); несплата в строк — штраф і пеня (ст. 126, 129 ПКУ)")
                .fix("Сплатіть внесок документом «Сплата податків і зборів» (податок на прибуток, вид «Авансовий внесок при виплаті дивідендів») датою виплати дивідендів або раніше")
                .document(*payment)
                .link(Link::Document { id: *payment }),
            );
        }
        Ok(())
    }
}
