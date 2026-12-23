//! `engine.reconciliation`: reconciles the registers with their accounts at the end of the period.
//! A row with a difference is a defect of the program, because one posting writes both the register
//! and its accounts. The rows are the same as in `integrity.reconciliation.get` and the report
//! «Звірка регістрів з рахунками».

use chrono::NaiveDate;
use serde_json::json;

use crate::error::Result;
use crate::platform::api::rpc::usecases::engine::{ReconcileRow, reconcile_mirrors};
use crate::platform::closing::Link;
use crate::platform::report::reconciliation::REGISTER_RECONCILIATION;
use crate::platform::review::remark::{Remark, RemarkObject};
use crate::platform::review::run::month_of;
use crate::platform::review::{
    Identity, MarkRule, Review, ReviewCtx, ReviewMeta, ReviewScope, Source,
};

use super::rules::SINCE;

/// Adapter code.
pub(crate) const CODE: &str = "engine.reconciliation";

/// Turns a reconciliation row with a difference into a remark.
pub(crate) fn remark_of(row: &ReconcileRow, org: kernel::Id, on: NaiveDate) -> Remark {
    let ReconcileRow {
        register,
        register_label,
        resource,
        resource_label,
        measure,
        accounts,
        key,
        key_values,
        register_value,
        ledger_value,
        difference,
        values,
    } = row;
    let [_, _, diff] = values;
    let what = format!(
        "«{register_label}», {resource_label}: залишок регістру {register_value} не дорівнює сальдо рахунків {} ({ledger_value}), різниця {difference}",
        accounts.join(", ")
    );
    Remark::of(crate::platform::closing::Severity::Error, CODE, what)
        .label_as("Звірка регістрів з рахунками")
        .org_of(Some(org))
        .object(RemarkObject::register_key(
            register,
            format!("{register_label}: {key}"),
        ))
        .key(json!({
            "register": register,
            "resource": resource,
            "measure": measure,
            "key": key,
            "period": month_of(on),
        }))
        .details(json!({
            "register": register,
            "registerLabel": register_label,
            "resource": resource,
            "resourceLabel": resource_label,
            "measure": measure,
            "accounts": accounts,
            "key": key,
            "keyValues": key_values,
            "registerValue": register_value,
            "ledgerValue": ledger_value,
            "difference": difference,
        }))
        .magnitude(*diff)
        .at(on)
        .why("Регістр і його рахунки записує одне проведення: розбіжність — помилка програми")
        .fix("Повідомте про помилку програми (Ctrl+Shift+B)")
        .link(Link::Report {
            code: REGISTER_RECONCILIATION.to_string(),
            params: json!({"org": org, "date": on}),
        })
        .defect(true)
}

/// The adapter `engine.reconciliation` (light).
pub(crate) struct Reconciliation;

impl Review for Reconciliation {
    fn meta(&self) -> ReviewMeta {
        ReviewMeta::new(
            CODE,
            "Звірка регістрів з рахунками",
            "Ключі регістрів, залишок яких на кінець періоду не дорівнює сальдо їхніх рахунків",
            Identity::PerPeriod,
            MarkRule::Same,
            // The source is `integrity.reconciliation.get`, the reconciliation report.
            Source::report(REGISTER_RECONCILIATION),
        )
        .area("Цілісність обліку")
        .norm(crate::platform::integrity::Basis::new("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2"))
        .since(SINCE)
        .default_on(true)
        // A difference is a defect of the program: the public API cannot make it.
        .violation_test("engine/crates/engine/src/platform/review/sources/tests.rs::every_field_of_a_row_of_the_reconciliation_is_in_the_remark")
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        let read = ctx.read();
        let rec = reconcile_mirrors(&read, &scope.org, scope.to, true)?;
        for row in rec.rows.iter().filter(|r| r.differs()) {
            out.push(remark_of(row, scope.org, scope.to));
        }
        Ok(())
    }
}
