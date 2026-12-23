//! `payroll.act_paid_to_performer`: an act the program counts as paid is paid to its performer. The
//! program counts it by the rows of the posted payments that pay it (each row's own `act`, or the
//! header's act when there is a single row; the second-payment check and «на підставі» read the
//! same rows). Such a row debits 663 (685) for its own employee, so a row for another employee
//! leaves the debt to the performer on 663 while the act counts as paid. The analytics of 66 are
//! kept for each employee (Інструкція № 291, рахунок 66) and equal the synthetic accounts (Закон
//! № 996-XIV ст. 9 ч. 3): the register of paid acts agrees with that person's settlement analytics.
//!
//! Saving rejects a payment «на підставі» an act that is made out to another employee, and a row
//! that chooses another performer's act. So the rule guards the books against any writer: it
//! reports data written around the API (kept as a guard, like `engine.base_date`).
//!
//! `payroll.act_paid_within_act`: the posted payments that pay an act (the same rows) pay no more
//! than its «До виплати» less the advance it takes, by the same definition that saving uses
//! (`payroll.salary_payment::Settled`). A second payment «на підставі» would pay the act again,
//! with its PDFO and military levy (Інструкція № 291, рахунок 66: a debit balance on 663 is an
//! overpayment). Saving rejects a payment above what remains of the act (the payments of an act
//! never total more than the act), so the rule guards the books: it reports an overpaid act written
//! around the API (kept as a guard).

use engine::RuleMeta;
use engine::prelude::*;
use engine::typed::TypedRow;
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome,
};
use serde_json::json;

use crate::domain::text::fmt_amount;
use crate::payroll::documents::gph_act::advance::Allocations;
use crate::payroll::documents::gph_act::{GPH_ACT, GphActHeader};
use crate::payroll::documents::salary_payment::{
    PAYMENT_DOC, Paid, Settled, T_PAYMENTS, paid_by_acts, row_act,
};

/// Code of `payroll.act_paid_to_performer`.
pub const ACT_PAID_TO_PERFORMER: &str = "payroll.act_paid_to_performer";

/// The version the rule appears in.
const SINCE: &str = "0.13.1";

/// The code of `payroll.act_paid_within_act`.
pub const ACT_PAID_WITHIN_ACT: &str = "payroll.act_paid_within_act";

/// A row of a posted payment with the act it pays (if any) and the performer of that act.
struct PaidRow {
    payment: Document,
    index: usize,
    employee: Id,
    /// The net, the PDFO and the military levy of the row: what it debits 663 (685) with.
    paid: Amount,
    /// The act the program counts the row against and its performer.
    act: Option<(Document, Option<Id>)>,
}

/// The rows of the posted payments of `org` dated within the area (`None`: all dates).
fn paid_rows(ctx: &CheckCtx<'_>, org: &Id, area: Option<&Area>) -> Result<Vec<PaidRow>> {
    let payments = ctx.read.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![PAYMENT_DOC.into()]),
        status: Some(DocStatus::Posted),
        from: area.and_then(|a| a.from),
        to: area.and_then(|a| a.to),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for p in payments {
        for (i, row) in p.rows(T_PAYMENTS).iter().enumerate() {
            let Some(employee) = row.get_id("employee")? else {
                continue;
            };
            let act = match row_act(&ctx.read, &p, row)? {
                Some(id) => match ctx
                    .read
                    .document_opt(&id)?
                    .filter(|a| a.doc_type == GPH_ACT)
                {
                    Some(a) => {
                        let performer = a.header.read(GphActHeader::F.employee)?.map(|e| e.id());
                        Some((a, performer))
                    }
                    None => None,
                },
                None => None,
            };
            out.push(PaidRow {
                index: i,
                employee,
                paid: row.get_amount("amount")?
                    + row.get_amount("pdfo")?
                    + row.get_amount("militaryLevy")?,
                act,
                payment: p.clone(),
            });
        }
    }
    Ok(out)
}

fn title(ctx: &CheckCtx<'_>, d: &Document) -> Result<String> {
    Ok(ctx
        .read
        .document_title(&d.id)?
        .unwrap_or_else(|| d.number.clone()))
}

/// `payroll.act_paid_to_performer`.
pub struct ActPaidToPerformer;

impl Invariant for ActPaidToPerformer {
    fn code(&self) -> &str {
        ACT_PAID_TO_PERFORMER
    }

    fn label(&self) -> &str {
        "Акт ЦПХ чи гіг-контракту, який програма вважає виплаченим, погашено на 663 (685) за його виконавцем"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 рах. 66 (аналітичний облік розрахунків — за кожним працівником); Закон № 996-XIV ст. 9 ч. 3 (аналітика тотожна синтетиці)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Інструкція № 291", "рах. 66", 2025, 12, 23))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3", 2026, 4, 1))
            .area("payroll")
            .level(Level::L3)
            // The save refuses the payment «на підставі» an act to another employee.
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[PAYMENT_DOC])
            .violation_scenario(
                "payroll/a-payment-of-an-act-made-out-to-another-employee-is-reported",
            )
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for r in paid_rows(ctx, org, Some(area))? {
            let Some((act, Some(performer))) = &r.act else {
                continue;
            };
            if *performer == r.employee {
                continue;
            }
            let paid = r.paid;
            out.push(
                Finding::new(format!(
                    "{} ({}) програма вважає виплаченим рядком {} документа {} на {}, але виплату записано на розрахунки з працівником {}: борг виконавцеві за актом не погашено",
                    title(ctx, act)?,
                    ctx.name(&performer.to_string()),
                    r.index + 1,
                    title(ctx, &r.payment)?,
                    fmt_amount(paid),
                    ctx.name(&r.employee.to_string()),
                ))
                .document(r.payment.id)
                .key(json!({"payment": r.payment.id, "row": r.index, "act": act.id}))
                .magnitude(paid.decimal())
                .cause("Рядок виплати погашає акт іншого виконавця: контроль повторної виплати і «на підставі» бачать акт виплаченим, а Дт 663 (685) записано на іншого працівника")
                .fix("Скасуйте проведення виплати; виплату виконавцю введіть на підставі акта, іншому працівникові — окремим документом без підстави")
                .details(json!({
                    "act": act.id,
                    "performer": performer,
                    "employee": r.employee,
                    "row": r.index,
                    "amount": paid,
                })),
            );
        }
        Ok(())
    }
}

/// `payroll.act_paid_within_act`.
pub struct ActPaidWithinAct;

impl Invariant for ActPaidWithinAct {
    fn code(&self) -> &str {
        ACT_PAID_WITHIN_ACT
    }

    fn label(&self) -> &str {
        "Виплати за актом ЦПХ чи гіг-контракту не перевищують суми акта до виплати"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 рах. 66 (дебетове сальдо — переплата працівникові); ПКУ пп. 168.1.1, 168.1.2 (податок утримується з нарахованого доходу один раз)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Інструкція № 291", "рах. 66", 2025, 12, 23))
            .area("payroll")
            .level(Level::L3)
            // The save refuses a payment beyond the rest of the act: the accountant cancels the
            // extra payment written around it.
            .gate(Gate::Integrity)
            .outcome(Outcome::Business)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[PAYMENT_DOC])
            .violation_scenario("payroll/an-act-paid-beyond-its-rest-is-reported")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // Payments of any date pay an act, so all of them are summed (the same rows and amounts
        // that saving a payment checks, `payroll.salary_payment::Settled`); the act is reported in
        // the area of its last payment.
        let paid = paid_by_acts(&ctx.read, org, None)?;
        let mut advances = Allocations::default();
        let mut acts: Vec<(Document, &Paid)> = Vec::new();
        for (id, p) in &paid {
            if let Some(act) = ctx.read.document_opt(id)?.filter(|a| a.doc_type == GPH_ACT) {
                acts.push((act, p));
            }
        }
        acts.sort_by(|a, b| (a.0.date, &a.0.number).cmp(&(b.0.date, &b.0.number)));
        for (act, p) in acts {
            let settled = Settled::of(&ctx.read, &act, Some(p), &mut advances)?;
            let over = -settled.rest();
            if !over.is_positive() {
                continue;
            }
            let Some(last) =
                p.by.iter()
                    .max_by_key(|b| (b.doc.date, b.doc.number.clone()))
            else {
                continue;
            };
            if area.from.is_some_and(|f| last.doc.date < f)
                || area.to.is_some_and(|t| last.doc.date > t)
            {
                continue;
            }
            let mut numbers = Vec::new();
            for b in &p.by {
                numbers.push(
                    ctx.read
                        .document_title(&b.doc.id)?
                        .unwrap_or_else(|| b.doc.number.clone()),
                );
            }
            let due = settled.to_pay - settled.advance;
            let advance = if settled.advance.is_positive() {
                format!(
                    " (зараховано аванс до акта {})",
                    fmt_amount(settled.advance)
                )
            } else {
                String::new()
            };
            out.push(
                Finding::new(format!(
                    "{} ({}): до виплати {}{advance}, а виплачено {} — переплата {} ({})",
                    title(ctx, &act)?,
                    ctx.name(&act.header.text_at(GphActHeader::F.employee)?),
                    fmt_amount(due),
                    fmt_amount(settled.paid),
                    fmt_amount(over),
                    numbers.join(", "),
                ))
                .document(last.doc.id)
                .key(json!({"act": act.id}))
                .magnitude(over.decimal())
                .cause("Акт виплачено понад суму до виплати: повторна виплата на підставі акта, виплата понад залишок акта чи з повторним утриманням ПДФО і ВЗ, записана в обхід перевірки проведення")
                .fix("Скасуйте проведення зайвої виплати (або позначте на вилучення); переплачене виконавцеві — повернення або утримання за ст. 127 КЗпП / договором")
                .details(json!({
                    "act": act.id,
                    "toPay": settled.to_pay,
                    "advance": settled.advance,
                    "paid": settled.paid,
                    "payments": p.by.iter().map(|b| b.doc.id).collect::<Vec<_>>(),
                })),
            );
        }
        Ok(())
    }
}
