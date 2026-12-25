//! `payroll.sick_leave_employer_days` (hand-written): the employer pays only the first days of a
//! temporary disability: five calendar days (the dated parameter `payroll.sick_employer_days`) for
//! an illness or an injury not connected with an accident at work and for a self-isolation (Закон
//! № 1105-XIV ст. 15 ч. 2: «Оплата перших п'яти днів тимчасової непрацездатності у випадках,
//! зазначених у пунктах 1 і 7 частини першої цієї статті, здійснюється за рахунок коштів
//! роботодавця»), seventeen (`payroll.sick_accident_employer_days`, since 04.04.2025) for an
//! accident at work and an occupational disease (ст. 36 ч. 3 абз. 3), and none for the other causes
//! (the Fund pays from the first day: ст. 15 ч. 3, Порядок № 1266 п. 2). The employer accrues the rest at the expense of the Pension Fund (ч. 1 і 3
//! ст. 22, ст. 26 Закону № 1105-XIV) under its own accrual kind.
//!
//! A document rule of the monthly payroll: across the rows of the kind «Лікарняні за рахунок
//! роботодавця» for one sick leave, the days do not exceed the employer's days for its cause on its
//! first day. `Cm·Bug`: the calculation takes the same days, so a violation is a defect of the
//! program that cannot be made through the public API (a Rust test covers the violation case).

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome};
use engine::{RecorderData, RuleMeta};
use serde_json::json;

use crate::hr::absence_of;
use crate::payroll::calc::{ACCRUAL_DOC, accrual_rows, doc_period};
use crate::payroll::model::catalogs::accrual_kind::{Kinds, Method};
use crate::payroll::model::rates;
use crate::payroll::registers::payroll_accruals::ACCRUALS;
use crate::payroll::rules::SINCE;

/// Code of the rule.
pub const SICK_LEAVE_EMPLOYER_DAYS: &str = "payroll.sick_leave_employer_days";

/// `payroll.sick_leave_employer_days`.
pub struct SickLeaveEmployerDays;

impl Invariant for SickLeaveEmployerDays {
    fn code(&self) -> &str {
        SICK_LEAVE_EMPLOYER_DAYS
    }

    fn label(&self) -> &str {
        "За рахунок роботодавця оплачено не більше перших днів непрацездатності, визначених законом"
    }

    fn norm(&self) -> &str {
        "Закон № 1105-XIV ст. 15 ч. 2 (перші п'ять днів хвороби, травми, самоізоляції — за рахунок роботодавця), ч. 3 (інші випадки — за рахунок Фонду з першого дня), ст. 36 ч. 3 абз. 3 (нещасний випадок на виробництві — перші сімнадцять днів за рахунок роботодавця), ст. 22, 26 (решту роботодавець нараховує коштом ПФУ); Порядок № 1266 п. 2"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 1105-XIV", "ст. 15 ч. 2, ч. 3", 2026, 9, 29))
            .also(Basis::new(
                "Порядок № 1266 (постанова КМУ від 26.09.2001)",
                "п. 2 (норму ще звіряємо)",
            ))
            .area("payroll")
            .level(Level::L2)
            // The calculation takes the same days; the findings on every accounting scenario and
            // the 5 demo templates were triaged (run as `Warn` first).
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .registers(&[ACCRUALS])
            .legal_paths(&[ACCRUAL_DOC])
            .violation_test(
                "modules/payroll/backend/tests/it/payroll/rules.rs::sick_pay_beyond_the_employer_days_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if doc.doc_type != ACCRUAL_DOC {
            return Ok(());
        }
        let Some(d) = ctx.read.document_opt(&doc.id)? else {
            return Ok(());
        };
        let Some(p) = doc_period(&d)? else {
            return Ok(());
        };
        let kinds = Kinds::load(&ctx.read)?;
        // Days of the employer's sick pay by (employee, sick leave).
        let mut days: BTreeMap<(Id, Id), i64> = BTreeMap::new();
        for r in accrual_rows(&d, p)? {
            let Some(source) = r.source else { continue };
            if kinds
                .get(&r.kind)
                .is_some_and(|k| k.method == Method::SickEmployer)
            {
                *days.entry((r.employee, source)).or_default() += r.days;
            }
        }
        for ((employee, source), n) in days {
            let Some(leave) = ctx.read.document_opt(&source)? else {
                continue;
            };
            let Some(a) = absence_of(&leave)? else {
                continue;
            };
            let allowed = rates::sick_employer_days_for(&ctx.read, a.from, &a.cause)?;
            if n <= allowed {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "{}: за рахунок роботодавця оплачено {n} дн. лікарняного {}, а за законом — не більше {allowed}",
                    ctx.name(&employee.to_string()),
                    a.number
                ))
                .document(doc.id)
                .key(json!({"employee": employee, "sickLeave": source}))
                .magnitude(Decimal::from(n - allowed))
                .cause("Дні понад перші дні непрацездатності роботодавець нараховує й виплачує коштом Пенсійного фонду, а не своїм")
                .fix("Повідомте про помилку програми (Ctrl+Shift+B); перерахуйте зарплату за місяць")
                .details(json!({
                    "employee": employee,
                    "sickLeave": source,
                    "cause": a.cause,
                    "days": n,
                    "allowed": allowed,
                })),
            );
        }
        Ok(())
    }
}
