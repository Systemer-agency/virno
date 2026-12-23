//! `payroll.vacation_days_balance` (Т3-like, written by hand): the annual main vacation an employee
//! has used since continuous employment began is at most their entitlement for the working years
//! begun by the start of each vacation, that is, the days of the completed working years plus the
//! whole vacation of the current one, which may be granted in advance (Закон «Про відпустки» ст. 6:
//! 24 к. дн. or more by the collective agreement; ст. 10 ч. 1, 5, 9: in advance; the parts
//! **(unverified)**). The register `hr.vacation_days` keeps the opening balances and the used and
//! compensated days, while the entitlement is computed from the working years (ст. 9), so a
//! register bound template (Т3) does not fit: the rule uses the same calculation by which the
//! vacation document rejects an excess.
//!
//! A document rule of the posted annual vacations, `Cm·Warn`: the document rejects a vacation
//! beyond the entitlement when it is posted; the rule warns when the entitlement shrank after
//! posting (a later hire date, a working year shifted by an excluded period, a cancelled opening
//! balance).

use engine::prelude::*;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome};
use engine::{RecorderData, RuleMeta};
use serde_json::json;

use crate::hr::VACATION_DAYS;
use crate::hr::annual_excess;
use crate::hr::doc_types;
use crate::payroll::rules::SINCE;

/// Code of the rule.
pub const VACATION_DAYS_BALANCE: &str = "payroll.vacation_days_balance";

/// `payroll.vacation_days_balance`.
pub struct VacationDaysBalance;

impl Invariant for VacationDaysBalance {
    fn code(&self) -> &str {
        VACATION_DAYS_BALANCE
    }

    fn label(&self) -> &str {
        "Використано щорічної відпустки не більше за право робочих років (з авансом поточного року)"
    }

    fn norm(&self) -> &str {
        "Закон України «Про відпустки» ст. 6 (тривалість щорічної основної відпустки), ст. 9 (стаж, що дає право), ст. 10 (черговість, відпустка до спливу шести місяців і авансом; перевірити частини)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new(
                "Закон України «Про відпустки» № 504/96-ВР",
                "ст. 6, 9, 10 (норму ще звіряємо)",
            ))
            .area("payroll")
            .level(Level::L2)
            // A warning, because the document rejects the excess itself; the findings on every
            // accounting scenario and the 5 demo templates were triaged.
            .gate(Gate::Commit)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .registers(&[VACATION_DAYS])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if doc.doc_type != doc_types::VACATION {
            return Ok(());
        }
        let Some(d) = ctx.read.document_opt(&doc.id)? else {
            return Ok(());
        };
        if d.status != DocStatus::Posted {
            return Ok(());
        }
        let Some(excess) = annual_excess(&ctx.read, &d, true)? else {
            return Ok(());
        };
        out.push(
            Finding::new(excess.message.clone())
                .document(doc.id)
                .key(json!({"employee": excess.employee}))
                .magnitude(Decimal::from(excess.used - excess.allowed))
                .field("endDate")
                .cause("Після проведення відпустки змінилися дати роботи, стаж або залишки відпусток, і право на щорічну відпустку зменшилося")
                .fix("Перевірте дату прийняття й залишки відпусток працівника; за потреби змініть дати відпустки або оформіть її іншим видом")
                .details(json!({
                    "register": VACATION_DAYS,
                    "employee": excess.employee,
                    "used": excess.used,
                    "allowed": excess.allowed,
                })),
        );
        Ok(())
    }
}
