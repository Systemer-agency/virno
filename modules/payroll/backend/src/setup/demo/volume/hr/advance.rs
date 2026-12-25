//! The advance for the first half of a month and the dismissals on its day (`super`: the Day part
//! of the volume people): the first-half accrual for the whole staff on [`advance_day`]; its
//! payouts (to the people leaving that day, to the others on [`advance_pay_day`]); the kopecks of
//! the month's rounding kept back from the payouts of the separate accruals and paid with the wages
//! of the 5th ([`pay_kept`]); and the taxes that the payroll of the whole month adds to the share
//! of the advance payouts ([`advance_taxes`]).

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use engine::acc;
use engine::demo::{Demo, id_of};
use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref, TypedRow};
use kernel::{Days, Rounding};
use serde::Serialize;

use super::{
    Advance, Due, Kept, STATE, State, Who, employed, month_rounding, of_employee, pay, unused_days,
    update, working_days,
};
use crate::hr::documents::dismissal::Dismissal;
use crate::payroll::documents::salary_advance::{
    AdvanceAccrualLine, FIRST_HALF_LAST_DAY, SalaryAdvance, SalaryAdvanceHeader,
    SalaryAdvanceTables,
};
use crate::payroll::documents::salary_payment::{
    PaymentAccount, PaymentLine, SalaryPayment, SalaryPaymentTables,
};
use crate::setup::demo::volume::Profile;
use crate::setup::demo::{dismissal_header, get_doc, stored, tax, tax_rows};

/// The last working day of `p` not after its day `day` (the day itself, when it is a working day).
fn working_day_by(p: Period, day: u32) -> Result<NaiveDate> {
    let none = || {
        Error::internal(format!(
            "{}: немає робочого дня до {day} числа",
            p.label_ua()
        ))
    };
    let to = p.first_day().with_day(day).ok_or_else(none)?;
    working_days(p.first_day(), to)
        .last()
        .copied()
        .ok_or_else(none)
}

/// The day when the advance of `p` is accrued and the month's dismissals take place: the last
/// working day of the first half (1st–15th, `FIRST_HALF_LAST_DAY` of the accrual). The accrual is
/// dated on it, the 15th itself when that is a working day; when the 15th is on a weekend, it is
/// the Friday before, because the first half has no working day after it.
pub(super) fn advance_day(p: Period) -> Result<NaiveDate> {
    working_day_by(p, FIRST_HALF_LAST_DAY)
}

/// The day of the month on which the demo companies pay the advance, by their policy (like the 5th
/// for the previous month's wages, `super::super::WAGES_DAY`): the 20th, 15 days after the 5th and
/// at most 16 before the next 5th (ч. 1 ст. 24 Закону «Про оплату праці»).
pub(crate) const ADVANCE_PAY_DAY: u32 = 20;

/// The day the advance of `p` is paid: [`ADVANCE_PAY_DAY`], or the working day before it when it
/// is a day off («напередодні», ч. 3 ст. 24 Закону «Про оплату праці»).
pub(super) fn advance_pay_day(p: Period) -> Result<NaiveDate> {
    working_day_by(p, ADVANCE_PAY_DAY)
}

/// The work of [`advance_day`]: the dismissals of the month by the employees' own wish, then the
/// accrual of the first half of the month for the whole staff (`payroll.preview {firstHalf}`, the
/// program's own calculation: the working days of the 1st–15th without the absences; the people
/// dismissed today — the days to the dismissal). Everything due to the people leaving is paid
/// today (ст. 116 КЗпП): their row of the accrual and the compensation of all the unused days of
/// the vacation, as the program counts them ([`unused_days`]; ст. 83 КЗпП, ст. 24 Закону «Про
/// відпустки»: «за всі не використані ним дні»); the others are paid on [`advance_pay_day`].
pub(super) fn advance(
    demo: &mut Demo<'_, '_>,
    profile: &Profile,
    state: &mut State,
    today: NaiveDate,
    employees: &[Id],
) -> Result<()> {
    let mut orders = Vec::new();
    for &employee in employees {
        if employed(demo, employee, today)?.is_none() {
            continue;
        }
        let unused = unused_days(demo, employee, today)?.max(0);
        let order = demo.post(
            Dismissal::CODE,
            today,
            dismissal_header(employee, today, Days::new(unused)).into(),
            Body::new().into(),
        )?;
        update(demo, employee, |s| s.dismissed = Some(today))?;
        state.busy.remove(&employee);
        state.used.remove(&employee);
        orders.push((employee, id_of(&order)?));
        crate::setup::demo::hand_over_warehouses(demo, employee, today)?;
    }
    // Notifies the ТЦК of the dismissals of the employees on the military registration.
    crate::setup::demo::military::notify_tck(demo, today)?;
    let gone: Vec<Id> = orders.iter().map(|(e, _)| *e).collect();
    let mut pays = Vec::new();
    if let Some(first) = first_half(demo, today)? {
        // The monthly payroll taxes the whole month's income at once. What its rounding adds to the
        // taxes of a person's two accruals is kept from the salary paid today, so the month is
        // settled to the kopeck on the day of dismissal (ст. 116 КЗпП); what the payroll does not
        // take is paid with the month's wages ([`pay_kept`]).
        let mut less = Vec::new();
        for (employee, order) in &orders {
            let order_doc = get_doc(demo, *order)?;
            let l = month_rounding(
                profile.taxes,
                &of_employee(&first, *employee)?,
                &of_employee(&order_doc, *employee)?,
            )?;
            if !l.is_zero() {
                less.push((*employee, l));
                state.kept.push(Kept {
                    employee: *employee,
                    period: Period::of(today),
                    amount: l,
                });
            }
        }
        if !gone.is_empty() {
            pays.push((first.id, less, Who::only(gone.clone())));
        }
        state.advance = Some(Advance {
            doc: first.id,
            paid: gone,
        });
    }
    pays.extend(orders.iter().map(|(_, o)| (*o, Vec::new(), Who::default())));
    for (doc, less, who) in pays {
        if !pay(demo, doc, today, &less, &who)? {
            state.due.push(Due {
                doc,
                date: today,
                less,
                who,
            });
        }
    }
    Ok(())
}

/// The first-half accrual for the month of `today` for the staff, dated `today`, with the rows of
/// `payroll.preview {firstHalf}` (none if the month already has one: a database made by an earlier
/// build). In the month whose wages the story's bank statement pays (January of the trading year,
/// paid by the file of February), the story's people are left out, because the file transfers them
/// the month's whole net, computed by hand.
fn first_half(demo: &mut Demo<'_, '_>, today: NaiveDate) -> Result<Option<Document>> {
    let month = Period::of(today);
    if first_half_posted(demo, month)? {
        return Ok(None);
    }
    let preview = demo.call(
        "payroll.preview",
        serde_json::to_value(FirstHalf {
            org: demo.org,
            period: month,
            first_half: true,
        })?,
    )?;
    let accruals = SalaryAdvanceTables::F.accruals.name();
    let mut rows = preview["tables"][accruals]
        .as_array()
        .cloned()
        .ok_or_else(|| Error::internal("payroll.preview: немає нарахувань першої половини"))?;
    let by_statement = month.year() == demo.story_year()
        && demo.get(STATEMENT_MONTH).and_then(Value::as_u64) == Some(u64::from(month.month()) + 1);
    if by_statement {
        let volume = crate::setup::demo::volume_people(demo)?;
        let mut kept = Vec::new();
        for r in rows {
            let employee = match r.as_object() {
                Some(o) => o.read(AdvanceAccrualLine::F.employee)?.map(|e| e.id()),
                None => None,
            };
            if employee.is_some_and(|e| volume.contains(&e)) {
                kept.push(r);
            }
        }
        rows = kept;
    }
    if rows.is_empty() {
        return Ok(None);
    }
    let mut header = Row::new();
    header.write(SalaryAdvanceHeader::F.period, month);
    let mut tables = Row::new();
    tables.insert(accruals.into(), Value::Array(rows));
    let doc = stored(&demo.post_commented(
        SalaryAdvance::CODE,
        today,
        "Аванс: заробітна плата за відпрацьований час першої половини місяця",
        Value::Object(header),
        Value::Object(tables),
    )?)?;
    Ok(Some(doc))
}

/// The key that stores the month whose operations come from the bank statement (`mod-cash`, the
/// trading year of `demo_trade` and `demo_trade_retail`).
const STATEMENT_MONTH: &str = "bank.statement_month";

/// The parameters of `payroll.preview`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FirstHalf {
    org: Id,
    period: Period,
    first_half: bool,
}

/// A posted accrual of the first half of `month` exists.
fn first_half_posted(demo: &mut Demo<'_, '_>, month: Period) -> Result<bool> {
    let mut filter = DocFilter {
        org: Some(demo.org),
        types: Some(vec![SalaryAdvance::CODE.to_string()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    };
    filter.where_.push(SalaryAdvanceHeader::K.period.eq(&month));
    demo.ctx.read().document_exists(&filter)
}

/// [`advance_pay_day`]: the accrual of the first half paid to the staff it has not paid yet.
pub(super) fn pay_advance(
    demo: &mut Demo<'_, '_>,
    profile: &Profile,
    state: &mut State,
    today: NaiveDate,
) -> Result<()> {
    let Some(advance) = state.advance.take() else {
        return Ok(());
    };
    let doc = get_doc(demo, advance.doc)?;
    let mut paid = Vec::new();
    for t in tax_rows(&doc)? {
        if let Some(e) = t.employee.map(|e| e.id())
            && !advance.paid.contains(&e)
            && !paid.contains(&e)
        {
            paid.push(e);
        }
    }
    let less = kept_back(demo, profile, state, Period::of(doc.date), &paid)?;
    let who = Who::except(advance.paid);
    if !pay(demo, advance.doc, today, &less, &who)? {
        state.due.push(Due {
            doc: advance.doc,
            date: today,
            less,
            who,
        });
    }
    Ok(())
}

/// Returns what to keep back from a payout of a separate accrual of `month` to each of `employees`:
/// the kopeck of ПДФО or ВЗ that the monthly payroll adds because it taxes the income of all the
/// person's separate accruals of the month together ([`month_rounding`]: the accrual of the first
/// half and the vacation pay), less what has already been kept for that person and month. The
/// amount is remembered ([`Kept`]), and whatever the payroll does not take is paid with the wages
/// of the month ([`pay_kept`]). Without this, a person on vacation for the second half of the month
/// would be paid a kopeck more than the month accrued: the payroll itself would have no income left
/// to withhold the kopeck from (`payroll.no_overpayment` of 0,01–0,02 in the full trade, retail and
/// IT databases).
pub(super) fn kept_back(
    demo: &mut Demo<'_, '_>,
    profile: &Profile,
    state: &mut State,
    month: Period,
    employees: &[Id],
) -> Result<Vec<(Id, Amount)>> {
    let docs = demo.ctx.read().all_documents(&DocFilter {
        org: Some(demo.org),
        types: Some(
            crate::payroll::documents::interim::INTERIM_TYPES
                .iter()
                .map(|t| (*t).to_string())
                .collect(),
        ),
        from: Some(month.first_day()),
        to: Some(month.last_day()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for &employee in employees {
        let mut rows = Vec::new();
        for d in &docs {
            rows.extend(of_employee(d, employee)?);
        }
        let predicted = month_rounding(profile.taxes, &rows, &[])?;
        let already = state
            .kept
            .iter()
            .filter(|k| k.employee == employee && k.period == month)
            .fold(Amount::ZERO, |sum, k| sum + k.amount);
        let more = predicted - already;
        if more.is_positive() {
            state.kept.push(Kept {
                employee,
                period: month,
                amount: more,
            });
            out.push((employee, more));
        }
    }
    Ok(out)
}

/// The volume layer's Month part, run after the payroll of a whole month. It takes the ПДФО and ВЗ
/// that the rule `payroll.payout_taxes_paid` attributes to the payouts of the month's advance
/// beyond what the accrual of the first half withheld and its payouts left due, and leaves this
/// difference due on the day of each payout. The mod-cash part «Обсяг: податки виплат місяця,
/// донараховані відомістю» pays these taxes at the end of the month, dated those days, as the
/// story's «Сплата податків» of a whole month does. The rule shares an employee's tax for the month
/// between the payouts by the part of the net that each one paid. A tax of the month with no net
/// pay behind it (the tax on the per diem above the norm, п. 170.9.1 ПКУ, withheld by the monthly
/// payroll) therefore also falls on the advance paid before it (September of the trading year:
/// 83,77 of ПДФО of ВП-000034 of 19.09.2025). The share is calculated as the rule does it: the
/// employee's tax for the month × the paid net ÷ the net of the month (the month's entries on 661,
/// excluding the payouts), to the kopeck.
pub(in crate::setup::demo::volume) fn advance_taxes(demo: &mut Demo<'_, '_>) -> Result<()> {
    let month = demo.running_period()?;
    let (first, last) = (month.first_day(), month.last_day());
    let read = demo.ctx.read();
    let mut filter = DocFilter {
        org: Some(demo.org),
        types: Some(vec![SalaryAdvance::CODE.to_string()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    };
    filter.where_.push(SalaryAdvanceHeader::K.period.eq(&month));
    let Some(advance) = read.first_document(&filter)? else {
        return Ok(());
    };
    let payments = read.all_documents(&DocFilter {
        org: Some(demo.org),
        types: Some(vec![SalaryPayment::CODE.to_string()]),
        from: Some(first),
        to: Some(last),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })?;
    let paid_by: Vec<&Document> = payments
        .iter()
        .filter(|p| p.based_on == Some(advance.id))
        .collect();
    if paid_by.is_empty() {
        return Ok(());
    }
    let skip: Vec<Id> = payments.iter().map(|p| p.id).collect();
    let (pdfo_item, levy_item) = (
        tax(demo, Tax::PDFO)?.to_string(),
        tax(demo, Tax::MILITARY_LEVY)?.to_string(),
    );
    // Per employee: the net of the month, its ПДФО and ВЗ.
    let mut month_of: BTreeMap<String, (Amount, Amount, Amount)> = BTreeMap::new();
    for e in read.gl_entries(&EntryQuery {
        org: Some(demo.org),
        from: Some(first),
        to: Some(last),
        account: Some(acc::WAGES.code().to_string()),
        ..Default::default()
    })? {
        if skip.contains(&e.recorder_id) {
            continue;
        }
        let g = &e.entry;
        let wages = acc::WAGES.code();
        if g.cr.starts_with(wages)
            && let Some(emp) = g.cr_sub[0].clone()
        {
            month_of.entry(emp).or_default().0 += g.amount;
        }
        if g.dr.starts_with(wages)
            && let Some(emp) = g.dr_sub[0].clone()
        {
            let m = month_of.entry(emp).or_default();
            m.0 -= g.amount;
            if g.cr_sub[0].as_deref() == Some(pdfo_item.as_str()) {
                m.1 += g.amount;
            } else if g.cr_sub[0].as_deref() == Some(levy_item.as_str()) {
                m.2 += g.amount;
            }
        }
    }
    let withheld = tax_rows(&advance)?;
    let f = PaymentLine::F;
    let mut dues = Vec::new();
    for payment in paid_by {
        let (mut pdfo, mut levy) = (Amount::ZERO, Amount::ZERO);
        for row in payment.rows(SalaryPaymentTables::F.payments.name()) {
            let (Some(employee), Some(PaymentAccount::Wages)) =
                (row.read(f.employee)?.map(|e| e.id()), row.read(f.account)?)
            else {
                continue;
            };
            let Some(&(net, t_pdfo, t_levy)) = month_of.get(&employee.to_string()) else {
                continue;
            };
            if !net.is_positive() {
                continue;
            }
            // The part of the net that this row paid, capped at the whole net.
            let paid = row.read_req(f.amount)?.min_of(net);
            let own = withheld
                .iter()
                .filter(|w| w.employee.map(|e| e.id()) == Some(employee))
                .fold((Amount::ZERO, Amount::ZERO), |(p, l), w| {
                    (p + w.pdfo, l + w.military_levy)
                });
            let attributed = |t: Amount| -> Result<Amount> {
                (t.exact() * paid.exact())
                    .checked_div(net.exact())
                    .map(|x| x.round(Rounding::Kopeck))
                    .ok_or_else(|| Error::internal("частка виплати: ділення на нуль"))
            };
            pdfo += (attributed(t_pdfo)? - own.0).max_of(Amount::ZERO);
            levy += (attributed(t_levy)? - own.1).max_of(Amount::ZERO);
        }
        if pdfo.is_positive() || levy.is_positive() {
            dues.push((payment.date, pdfo, levy));
        }
    }
    let bank = demo.r("bank.current")?;
    for (date, pdfo, levy) in dues {
        if pdfo.is_positive() {
            demo.owe(engine::demo::TaxDue::new(
                date,
                bank,
                tax(demo, Tax::PDFO)?,
                pdfo,
            )?);
        }
        if levy.is_positive() {
            demo.owe(engine::demo::TaxDue::new(
                date,
                bank,
                tax(demo, Tax::MILITARY_LEVY)?,
                levy,
            )?);
        }
    }
    Ok(())
}

/// Pays the kopecks that the final settlements kept back from the salary of `period` ([`advance`],
/// [`month_rounding`]) and that the payroll did not take as tax (the payroll taxes the month's
/// income with the mandatory indexation, which the final settlement does not compute, and its own
/// rounding absorbs the kopeck). The kopecks are added to the person's row in the `payment` «на
/// підставі» the payroll of `period` (the story's parts «Зарплата попереднього місяця»), so nothing
/// of the month stays on 661. Otherwise 0,01–0,04 per person would stay there for good (in the
/// bakery's full database, ВП-000097 of 05.10.2026 paid 48,91 of the 48,92 owed). The person's row
/// pays what 661 owes the person (its credit balance before the payment), at most the document's
/// net plus the kept kopecks. Does nothing with the volume off.
pub(crate) fn pay_kept(demo: &mut Demo<'_, '_>, period: Period, payment: &mut Value) -> Result<()> {
    if !demo.volume().is_on() {
        return Ok(());
    }
    let mut state = State::load(demo)?;
    if !state.kept.iter().any(|k| k.period == period) {
        return Ok(());
    }
    let (now, rest): (Vec<Kept>, Vec<Kept>) = std::mem::take(&mut state.kept)
        .into_iter()
        .partition(|k| k.period == period);
    state.kept = rest;
    let date: NaiveDate = serde_json::from_value(payment["date"].clone())?;
    let payments = SalaryPaymentTables::F.payments.name();
    let f = PaymentLine::F;
    for k in now {
        let owed = -demo.ctx.read().account_net(
            &demo.org,
            &AccountQuery::new(acc::WAGES.code()).sub(0, k.employee),
            MomentBound::end_of_day(date),
        )?;
        let rows = payment["tables"][payments].as_array_mut();
        let Some(rows) = rows else {
            continue;
        };
        let mut row = None;
        for r in rows.iter_mut().filter_map(Value::as_object_mut) {
            if r.read(f.employee)?.map(|e| e.id()) == Some(k.employee)
                && r.read(f.account)? == Some(PaymentAccount::Wages)
            {
                row = Some(r);
                break;
            }
        }
        match row {
            Some(row) => {
                let amount = row.read_req(f.amount)?;
                let more = (owed - amount).min_of(k.amount);
                if more.is_positive() {
                    row.write(f.amount, amount + more);
                }
            }
            None => {
                let more = owed.min_of(k.amount);
                if more.is_positive() {
                    rows.push(crate::setup::demo::row_of(&PaymentLine {
                        employee: Ref::new(k.employee),
                        account: PaymentAccount::Wages,
                        amount: more,
                        pdfo: None,
                        military_levy: None,
                        contract: None,
                        act: None,
                    }));
                }
            }
        }
    }
    demo.put(STATE, &state)
}
