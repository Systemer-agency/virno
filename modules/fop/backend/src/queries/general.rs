//! A FOP on the general system (ст. 177 ПКУ): the net income of a range, ПДФО 18 %
//! and the military levy 5 % from 1 January to the end of a quarter.

use crate::model::rates::{EsvExpenseBasis, FOP_GENERAL_ESV_EXPENSE_BASIS};
use crate::model::status::RateClass;
use engine::acc;
use engine::norms::keys as norms;
use engine::prelude::*;
use engine::typed::RegisterRecord;
use kernel::OnDate;
use kernel::Rounding;
use kernel::Year;
use serde::Serialize;

use crate::domain::calendar::jan1;
use crate::domain::esv;
use crate::model::status::{System, Timeline};
use crate::queries::esv::{esv_month, esv_month_with};
use crate::queries::income;
use crate::registers::EXPENSE;
use crate::registers::fop_expense::ExpenseRecord;
use std::collections::VecDeque;

/// The net income of a FOP on the general system within a range (п. 177.2 ПКУ): income minus the
/// paid expenses. With `with_esv`, ЄСВ за себе is an expense too (пп. 177.4.3 ПКУ: «суми єдиного
/// внеску … у розмірах і порядку, встановлених законом»): the contribution **paid** within the
/// range ([`esv_expense`]). `with_esv = false` gives the net income before the contribution, from
/// which the ЄСВ chain takes the base of a month ([`esv_chain`]).
pub fn general_net(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    from: Date,
    to: Date,
    with_esv: bool,
) -> Result<Amount> {
    let mut income = Amount::ZERO;
    for m in income::income_rows(ctx, org, from, to)? {
        let r = income::record(&m)?;
        if r.rate_class == Some(RateClass::General) {
            income += income::signed(&r);
        }
    }
    let mut expense = Amount::ZERO;
    for m in ctx.movements_of_period(EXPENSE, org, from, to, &DimFilter::new())? {
        expense += ExpenseRecord::from_movement(&m)?.amount;
    }
    if with_esv {
        expense += esv_expense(ctx, org, from, to)?;
    }
    Ok(income - expense)
}

/// Whether ЄСВ за себе of a FOP on the general system is an expense when paid on `date`: the norm
/// choice `fop.general_esv_expense_basis` (the version PAID from 01.01.2026). chekchek computed
/// earlier years with the contribution accrued for their months, and they were declared that way,
/// so they stay as they are.
pub(crate) fn paid_basis(ctx: &dyn engine::BoundedReads, date: Date) -> Result<bool> {
    Ok(match FOP_GENERAL_ESV_EXPENSE_BASIS.on(ctx, date)? {
        EsvExpenseBasis::Paid => true,
        EsvExpenseBasis::Accrued => false,
    })
}

/// The ЄСВ за себе that is an expense of a FOP on the general system within `from..=to` (whole
/// months).
///
/// The record of the income and expense book is made on the day of the payment «на підставі
/// первинних документів … про … документально підтверджені витрати» (Порядок № 261, розд. I п. 1;
/// графа 5 lists the documents «що засвідчують факт оплати», графа 8 the «сума … єдиного внеску»),
/// which is the cash basis of п. 177.2 ПКУ. So the contribution is an expense when paid: the
/// expense of a month of [`esv_chain`], one rule for ПДФО and for the base of ЄСВ itself. A range
/// that starts while the basis is the accrual takes the contribution accrued for its months.
pub fn esv_expense(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Amount> {
    let timeline = Timeline::load(ctx, org)?;
    if !paid_basis(ctx, from)? {
        let mut expense = Amount::ZERO;
        let mut p = Period::of(from);
        while p.first_day() <= to {
            if let Some(m) = esv_month(ctx, org, &timeline, p)? {
                expense += m.esv;
            }
            p = p.next();
        }
        return Ok(expense);
    }
    let (a, b) = (Period::of(from), Period::of(to));
    Ok(esv_chain(ctx, org, &timeline, b)?
        .months
        .iter()
        .filter(|m| a <= m.period && m.period <= b)
        .fold(Amount::ZERO, |sum, m| sum + m.expense))
}

/// A month of [`EsvChain`].
#[derive(Debug, Clone)]
pub(crate) struct ChainMonth {
    pub period: Period,
    /// The contribution of the month (`None` if the person is not an entrepreneur in it).
    pub esv: Option<crate::queries::esv::EsvMonth>,
    /// ЄСВ за себе that is an expense of the month on the general system.
    pub expense: Amount,
}

/// The contributions of ЄСВ за себе of a FOP month by month from the first status record, with the
/// payments that cover them (TEMPORARY, the program's reading).
#[derive(Debug, Clone, Default)]
pub(crate) struct EsvChain {
    pub months: Vec<ChainMonth>,
}

impl EsvChain {
    /// The contribution of a month of the chain.
    pub(crate) fn month(&self, period: Period) -> Option<crate::queries::esv::EsvMonth> {
        self.months
            .iter()
            .find(|m| m.period == period)
            .and_then(|m| m.esv.clone())
    }
}

/// The chain of ЄСВ за себе through `through` (a provisional decision): every hryvnia paid is an
/// expense of one month, the same for ПДФО and for the base of ЄСВ.
///
/// The payments (Дт 651 «ЄСВ за себе» Кт 30, 31, 33) cover the obligations in the order of their
/// periods: first the debt of the opening balances, then the months. The part of a payment that
/// covers the debt of the opening balances or an earlier month is an expense of the month of the
/// payment; money left over (paid ahead) is an expense of the month whose contribution it covers.
/// Only expenses of the general system count: a month on the general system whose basis is the
/// payment ([`paid_basis`]), or the opening debt of a FOP on the general system. A month of an
/// earlier year (already an expense of that year under the former rule) and a month on the single
/// tax do not count.
///
/// For a month on the general system with the payment basis, the base of ЄСВ is the net income
/// before the contribution less the expense of the month ([`esv::own_month_esv`]): п. 2 ч. 1 ст. 7
/// Закону № 2464-VI says «сума доходу …, що підлягає обкладенню податком на доходи фізичних осіб»,
/// the net income of п. 177.2 ПКУ after пп. 177.4.3 ПКУ.
pub(crate) fn esv_chain(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    timeline: &Timeline,
    through: Period,
) -> Result<EsvChain> {
    let mut chain = EsvChain::default();
    let Some(first) = timeline.records.iter().map(|r| r.valid_from).min() else {
        return Ok(chain);
    };
    let (opening, payments) = esv_flows(ctx, org, timeline, through.last_day())?;
    // The obligations not yet covered, in the order of their periods: (left, an expense when paid).
    let mut queue: VecDeque<(Amount, bool)> = opening.into();
    // Money paid beyond the obligations so far: it covers the next contributions.
    let mut credit = Amount::ZERO;
    let mut payments = payments.into_iter().peekable();
    let mut p = Period::of(first);
    while p <= through {
        let (a, b) = (p.first_day(), p.last_day());
        // Paid in the month for the opening debt and the months before.
        let mut past = Amount::ZERO;
        while let Some((date, amount)) = payments.next_if(|(d, _)| *d <= b) {
            let counted = cover(&mut queue, &mut credit, amount);
            if date >= a {
                past += counted;
            }
        }
        let by_payment = paid_basis(ctx, a)?;
        let money = credit;
        let m = esv_month_with(ctx, org, timeline, p, &mut |net, rates| {
            Ok(if by_payment {
                esv::own_month_esv(net - past, money, rates)
            } else {
                // Years on the accrual basis stay as declared («Роки до 2026»).
                esv::general_esv(net, rates)
            })
        })?;
        let counts = general_in(timeline, p) && by_payment;
        let mut expense = past;
        if let Some(e) = m.as_ref().map(|m| m.esv).filter(|e| e.is_positive()) {
            let own = credit.min_of(e);
            credit -= own;
            if counts {
                expense += own;
            }
            if e > own {
                queue.push_back((e - own, counts));
            }
        }
        chain.months.push(ChainMonth {
            period: p,
            esv: m,
            expense,
        });
        p = p.next();
    }
    Ok(chain)
}

/// Pays `amount` into the obligations in their order; the rest is `credit`. Returns the part
/// that covered obligations that are an expense.
fn cover(queue: &mut VecDeque<(Amount, bool)>, credit: &mut Amount, amount: Amount) -> Amount {
    let mut rest = amount;
    let mut counted = Amount::ZERO;
    while rest.is_positive() {
        let Some(front) = queue.front_mut() else {
            break;
        };
        let part = rest.min_of(front.0);
        if front.1 {
            counted += part;
        }
        rest -= part;
        front.0 -= part;
        if !front.0.is_positive() {
            queue.pop_front();
        }
    }
    *credit += rest;
    counted
}

/// The ЄСВ за себе debt of the opening balances (the amount, and whether it is an expense when
/// paid: the FOP is on the general system the day after) and the payments of the contribution up to
/// `to`, in date order.
type Flows = (Vec<(Amount, bool)>, Vec<(Date, Amount)>);

fn esv_flows(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    timeline: &Timeline,
    to: Date,
) -> Result<Flows> {
    let Some(tax) = crate::model::taxes::FopTax::EsvSelf.find(ctx)? else {
        return Ok((Vec::new(), Vec::new()));
    };
    let account = engine::core_catalogs::tax_account(&tax)?;
    let id = tax.id.to_string();
    // The entries of the ЄСВ account filtered by the tax, its first subconto.
    let chart = ctx.chart()?;
    let entries = ctx.key_entries(org, &SubcontoKey::new(&account, &id), None, Some(to))?;
    let mut opening = Vec::new();
    for e in &entries {
        if chart.is_under(&e.entry.dr, engine::acc::OPENING_BALANCES.code())
            && chart.is_under(&e.entry.cr, &account)
            && e.entry.cr_sub[0].as_deref() == Some(id.as_str())
            && e.entry.amount.is_positive()
        {
            let start = kernel::dates::next_day(e.moment.date);
            let general = timeline
                .on(start)
                .map(OnDate::into_value)
                .is_some_and(|s| s.system == System::General);
            opening.push((e.entry.amount, general));
        }
    }
    let mut payments: Vec<(Date, Amount)> = entries
        .iter()
        .filter(|e| {
            chart.is_under(&e.entry.dr, &account)
                && e.entry.dr_sub[0].as_deref() == Some(id.as_str())
                && [
                    acc::CASH.code(),
                    acc::BANK_ACCOUNTS.code(),
                    acc::OTHER_FUNDS.code(),
                ]
                .iter()
                .any(|m| e.entry.cr.starts_with(m))
        })
        .map(|e| (e.moment.date, e.entry.amount))
        .collect();
    payments.sort_by_key(|(d, _)| *d);
    Ok((opening, payments))
}

/// ПДФО 18 % і ВЗ 5 % FOP on the general system, cumulative from 1 January to the end of a
/// quarter (п. 177.5.1 ПКУ; п. 16¹ підрозд. 10 розд. XX ПКУ).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralTax {
    pub net_income: Amount,
    pub pdfo: Amount,
    pub military_levy: Amount,
}

pub fn general_tax(ctx: &ReadCtx<'_>, org: &Id, year: Year, end: Date) -> Result<GeneralTax> {
    // ЄСВ за себе is an expense of a ФОП on the general system (пп. 177.4.3 ПКУ).
    let net = general_net(ctx, org, jan1(year), end, true)?;
    let base = net.max_of(Amount::ZERO);
    // Under п. 167.1 ПКУ the rate is 18 % from 01.01.2016; before that there were two rates, which
    // are not computed.
    let pdfo_rate = norms::PDFO_RATE
        .on(ctx, end)?
        .ok_or_else(|| Error::business(norms::PDFO_RATE_BEFORE_2016))?;
    // The military levy exists from 03.08.2014 (Закон № 1621-VII): before, no levy (B).
    let military_levy = match norms::MILITARY_LEVY_RATE.on(ctx, end)? {
        Some(rate) => base.percent(rate, Rounding::Kopeck),
        None => Amount::ZERO,
    };
    Ok(GeneralTax {
        net_income: net,
        // ПДФО 18 % і ВЗ 5 % чистого доходу (п. 177.2 ПКУ, пп. 1.2 п. 16¹ підрозд. 10 розд. XX
        // ПКУ), to the kopeck
        pdfo: base.percent(pdfo_rate, Rounding::Kopeck),
        military_levy,
    })
}

/// Whether the organization is a FOP on the general system in a month.
pub fn general_in(timeline: &Timeline, period: Period) -> bool {
    timeline
        .periods(period.first_day(), period.last_day())
        .iter()
        .any(|(_, _, s)| s.system == System::General)
}
