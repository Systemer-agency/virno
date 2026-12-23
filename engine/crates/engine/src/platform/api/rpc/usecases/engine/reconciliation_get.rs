//! `integrity.reconciliation.get {org, date, differencesOnly?}` — «Звірка регістрів з рахунками»:
//! compares, by key, the balance of every register that declares a ledger mirror (settlements,
//! money, stock, accountable persons and the registers of the modules) with the balances of its
//! accounts at the end of a day and reports the differences (Закон № 996-XIV ст. 9 ч. 3 абз. 2: the
//! data of the analytical accounts match the synthetic ones; наказ № 356 п. 7). Read-only; the
//! report `register_reconciliation` shows the same rows.

use chrono::NaiveDate;
use kernel::{Decimal, Id};
use serde::Serialize;
use serde_json::Value;

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::integrity::{Measure, mirror};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct ReconcileInput {
        org: ["required", "uuid"],
        date: ["required", "date"],
        differencesOnly: "boolean",
    }
}

/// One key of one register: the balance of a resource in the register and on its accounts.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReconciliationRow")]
pub struct ReconcileRow {
    /// The register (`settlements`, `consignment.stock_at_agents`, …).
    pub register: String,
    /// Its name.
    pub register_label: String,
    /// The compared resource (`amount`, `qty`, `curAmount`).
    pub resource: String,
    /// Its name.
    pub resource_label: String,
    /// `AMOUNT`, `QTY` or `CURRENCY` (the currency amount).
    pub measure: String,
    /// The accounts of the key's group.
    pub accounts: Vec<String>,
    /// The key as the user reads it (`Контрагент: …; Договір: …`).
    pub key: String,
    /// The values of the key dimensions.
    #[schemars(with = "Value")]
    pub key_values: serde_json::Map<String, Value>,
    /// The register balance (an amount with 2 decimals, a quantity with 3).
    pub register_value: String,
    /// The balance of the accounts.
    pub ledger_value: String,
    /// The register less the accounts.
    pub difference: String,
    /// The three values as numbers (for the report).
    #[serde(skip)]
    #[schemars(skip)]
    pub values: [Decimal; 3],
}

impl ReconcileRow {
    /// Whether the register and the accounts differ.
    pub fn differs(&self) -> bool {
        !self.values[2].is_zero()
    }
}

/// A value as the measure keeps it: a quantity with 3 decimals, an amount with 2.
fn text(measure: Measure, v: Decimal) -> String {
    match measure {
        Measure::Qty => kernel::Qty::new(v).to_string(),
        Measure::Amount | Measure::Currency => kernel::Amount::new(v).to_string(),
    }
}

/// The reconciliation at the end of a day.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "Reconciliation")]
pub struct ReconcileOutput {
    #[schemars(with = "String")]
    pub date: NaiveDate,
    /// The registers compared (with a mirror that applies), in declaration order.
    pub registers: Vec<String>,
    /// The keys, by register in declaration order, then by resource.
    pub rows: Vec<ReconcileRow>,
    /// No key differs.
    pub ok: bool,
}

pub struct IntegrityReconciliationGet;

impl Query for IntegrityReconciliationGet {
    const NAME: &'static str = "integrity.reconciliation.get";
    /// The API form of the report «Звірка регістрів з рахунками» (`gl_reports`).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::report_of(
        crate::platform::report::reconciliation::REGISTER_RECONCILIATION,
    );
    const DESCRIPTION: &'static str = "Звірка на дату: регістри-дзеркала проти сальдо рахунків";
    const SINCE: &'static str = crate::usecase::API_NEXT;
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("date", "На дату"), ("differencesOnly", "Лише розбіжності")];
    type Speed = crate::usecase::SlowOnLargeData;
    type Input = ReconcileInput;
    type Output = ReconcileOutput;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ReconcileInput,
        ctx: &crate::ctx::ReadCtx<'_>,
    ) -> Result<ReconcileOutput> {
        ctx.catalog_item_of("organization", &input.org)?;
        reconcile(
            ctx,
            &input.org,
            *input.date,
            // saturate: an optional parameter: every row unless only the differences are asked for
            input.differences_only.unwrap_or(false),
        )
    }
}

fn measure_code(m: Measure) -> &'static str {
    match m {
        Measure::Amount => "AMOUNT",
        Measure::Qty => "QTY",
        Measure::Currency => "CURRENCY",
    }
}

/// Reconciles every ledger mirror of the application for `org` at the end of `on`.
pub fn reconcile(
    ctx: &ReadCtx<'_>,
    org: &Id,
    on: NaiveDate,
    differences_only: bool,
) -> Result<ReconcileOutput> {
    let app = ctx.app();
    let check = crate::platform::integrity::CheckCtx::new(*ctx)?;
    let skipped = mirror::skipped_recorders(ctx, org)?;
    let mut entries = ctx.gl_entries(&crate::gl::EntryQuery {
        org: Some(*org),
        to: Some(on),
        ..Default::default()
    })?;
    entries.retain(|e| !skipped.contains(&e.recorder_id));
    entries.sort_by_key(|e| e.moment);
    let mut registers = Vec::new();
    let mut rows = Vec::new();
    for m in app.mirrors() {
        if !m.applies(app) {
            continue;
        }
        if !registers.iter().any(|r| r == m.register) {
            registers.push(m.register.to_string());
        }
        // saturate: a register the build does not declare is shown by its code
        let def = app.register_def(m.register).ok();
        // saturate: a register the build does not declare is shown by its code
        let register_label = def.map_or(m.register.to_string(), |d| d.label.clone());
        for r in m.reconcile(&check, org, on, &entries, &skipped)? {
            let difference = r.difference();
            if differences_only && difference.is_zero() {
                continue;
            }
            let resource_label = def
                .and_then(|d| d.resources.iter().find(|x| x.name == r.resource))
                // saturate: a resource the register does not declare is shown by its name
                .map_or(r.resource.to_string(), |x| x.label.clone());
            rows.push(ReconcileRow {
                register: r.register.to_string(),
                register_label: register_label.clone(),
                resource: r.resource.to_string(),
                resource_label,
                measure: measure_code(r.measure).to_string(),
                accounts: r.accounts,
                key: r.key,
                key_values: r.key_values,
                register_value: text(r.measure, r.register_value.decimal()),
                ledger_value: text(r.measure, r.ledger_value.decimal()),
                difference: text(r.measure, difference.decimal()),
                values: [
                    r.register_value.decimal(),
                    r.ledger_value.decimal(),
                    difference.decimal(),
                ],
            });
        }
    }
    let ok = !rows.iter().any(ReconcileRow::differs);
    Ok(ReconcileOutput {
        date: on,
        registers,
        rows,
        ok,
    })
}
