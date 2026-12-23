//! «Звірка регістрів з рахунками» (`register_reconciliation`): the rows of
//! `integrity.reconciliation.get` as a report of the framework, register → resource → key, with the
//! balance of the register, the balance of the accounts and the difference at the end of a day
//! (Закон № 996-XIV ст. 9 ч. 3 абз. 2, наказ № 356 п. 7). A key row opens the card of the first
//! account of its group.

use chrono::Datelike;
use kernel::{Amount, Decimal, Qty};
use serde_json::{Value, json};

use super::{Column, Drill, Report, ReportResult, ReportRow, RowStyle, std_params};
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::meta::{FieldMeta, ReportMeta};
use crate::rpc::usecases::engine::{
    IntegrityReconciliationGet, ReconcileInput, ReconcileRow, reconcile_mirrors as reconcile,
};

/// Code of the report.
pub const REGISTER_RECONCILIATION: &str = "register_reconciliation";

/// «Звірка регістрів з рахунками».
pub struct RegisterReconciliation;

fn put(row: ReportRow, r: &ReconcileRow, keys: [&str; 3]) -> ReportRow {
    keys.iter().zip(r.values).fold(row, |row, (k, v)| {
        if r.measure == "QTY" {
            row.qty(k, Qty::new(v))
        } else {
            row.amount(k, Amount::new(v))
        }
    })
}

/// The synthetic accounts of a group (`201, 203, 281` → `20, 28`): the sub-accounts of the policy
/// make the list long; the API keeps them all.
fn synthetic(accounts: &[String]) -> String {
    let mut out: Vec<&str> = Vec::new();
    for a in accounts {
        // saturate: an account code shorter than 2 characters is its own group
        let s = a.get(..2).unwrap_or(a);
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out.join(", ")
}

/// The keys of one resource of a register: `(resource, its label, the rows)`.
type ResourceRows<'a> = (String, String, Vec<&'a ReconcileRow>);
/// One register: `(register, its label, its resources)`.
type Group<'a> = (String, String, Vec<ResourceRows<'a>>);

const AMOUNT_KEYS: [&str; 3] = ["register", "ledger", "difference"];
const QTY_KEYS: [&str; 3] = ["registerQty", "ledgerQty", "differenceQty"];

impl Report for RegisterReconciliation {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(REGISTER_RECONCILIATION, "Звірка регістрів з рахунками")
            .param(FieldMeta::reference("org", "Організація", "organization").required())
            .param(FieldMeta::date("to", "На дату").required())
            .param(FieldMeta::boolean("differencesOnly", "Лише розбіжності"))
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let mut p = super::params_object(params)?;
        p.retain(|_, v| !v.is_null() && !(v.is_string() && v.as_str() == Some("")));
        // The report date is the end of the working period of the client (`to`).
        if let Some(to) = p.remove("to") {
            p.insert("date".into(), to);
        }
        p.retain(|k, _| matches!(k.as_str(), "org" | "date" | "differencesOnly"));
        let input: ReconcileInput = crate::usecase::validate_read_input::<
            IntegrityReconciliationGet,
        >(ctx.app(), Value::Object(p))?;
        let on = *input.date;
        // saturate: optional parameter: all rows unless only the differences are requested
        let out = reconcile(ctx, &input.org, on, input.differences_only.unwrap_or(false))?;
        let mut result = ReportResult::new(
            "Звірка регістрів з рахунками",
            format!("на {}", kernel::format_date_ua(on)),
            vec![
                Column::new("name", "Регістр / ресурс / ключ", "string"),
                Column::new("accounts", "Рахунки", "string"),
                Column::new("register", "Регістр", "amount").group("Сума"),
                Column::new("ledger", "Рахунки", "amount").group("Сума"),
                Column::new("difference", "Різниця", "amount").group("Сума"),
                Column::new("registerQty", "Регістр", "qty").group("Кількість"),
                Column::new("ledgerQty", "Рахунки", "qty").group("Кількість"),
                Column::new("differenceQty", "Різниця", "qty").group("Кількість"),
            ],
        );
        // Register → resource → keys, in the order of the rows.
        let mut differences = 0usize;
        let mut groups: Vec<Group<'_>> = Vec::new();
        for r in &out.rows {
            if r.differs() {
                differences += 1;
            }
            let resources = match groups.last_mut() {
                Some(g) if g.0 == r.register => &mut g.2,
                _ => {
                    &mut groups
                        .push_mut((r.register.clone(), r.register_label.clone(), Vec::new()))
                        .2
                }
            };
            let keys = match resources.last_mut() {
                Some(g) if g.0 == r.resource => &mut g.2,
                _ => {
                    &mut resources
                        .push_mut((r.resource.clone(), r.resource_label.clone(), Vec::new()))
                        .2
                }
            };
            keys.push(r);
        }
        for (_, label, resources) in groups {
            let mut reg_row = ReportRow::new(0).style(RowStyle::Group).cell("name", label);
            let mut reg_sum = [Decimal::ZERO; 3];
            for (_, res_label, keys) in resources {
                // saturate: a resource without keys is an amount
                let measure = keys.first().map_or("AMOUNT", |r| r.measure.as_str());
                let mut sum = [Decimal::ZERO; 3];
                let mut res_row = ReportRow::new(1)
                    .style(RowStyle::Group)
                    .cell("name", res_label);
                for r in keys {
                    for (s, v) in sum.iter_mut().zip(r.values) {
                        *s += v;
                    }
                    let name = if r.key.is_empty() {
                        "—".to_string()
                    } else {
                        r.key.clone()
                    };
                    let mut row = ReportRow::new(2)
                        .cell("name", name)
                        .cell("accounts", synthetic(&r.accounts));
                    row = put(
                        row,
                        r,
                        if r.measure == "QTY" {
                            QTY_KEYS
                        } else {
                            AMOUNT_KEYS
                        },
                    );
                    if let Some(account) = r.accounts.first() {
                        row = row.drill(
                            "name",
                            Drill::report(
                                "account_card",
                                std_params(
                                    &input.org,
                                    // saturate: the first day of a month always exists
                                    on.with_day(1).unwrap_or(on),
                                    on,
                                    json!({"account": account}),
                                ),
                            ),
                        );
                    }
                    res_row = res_row.child(row);
                }
                // The sums of a resource in hryvnias (a quantity or a currency is not summed over
                // the register).
                if measure == "AMOUNT" {
                    res_row = res_row
                        .amount("register", Amount::new(sum[0]))
                        .amount("ledger", Amount::new(sum[1]))
                        .amount("difference", Amount::new(sum[2]));
                    for (r, v) in reg_sum.iter_mut().zip(sum) {
                        *r += v;
                    }
                    reg_row = reg_row
                        .amount("register", Amount::new(reg_sum[0]))
                        .amount("ledger", Amount::new(reg_sum[1]))
                        .amount("difference", Amount::new(reg_sum[2]));
                }
                reg_row = reg_row.child(res_row);
            }
            result.rows.push(reg_row);
        }
        result
            .totals
            .insert("differences".into(), json!(differences));
        Ok(result)
    }
}
