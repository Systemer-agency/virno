//! Closing step 14 `finance.lease_straight_line`: for operating leases, the payments of the term
//! are recognized evenly by months (НП(С)БО 14 розд. II, III: прямолінійний метод), incomplete
//! months by days: Дт 92/93/91/23 Кт 685 (lessee), Дт 377 Кт 713 (lessor). It runs before the cost
//! calculation (32) and the closing to 79 (70).
//!
//! For a contract in a foreign currency, the month's share is in the currency of the contract. Its
//! hryvnias come first from the advance paid under the contract, at the rates of the advances in
//! their sequence (НП(С)БО 21 п. 6 абз. 1, for the lessor абз. 2, [`take_oldest`]); the rest is at
//! the NBU rate of the last day of the month, the date on which the expense (income) is recognized
//! (п. 5). The entry carries the amount in the currency on the settlement account (685 / 377 are
//! currency accounts, Інструкція № 291 вступ до класу 3). The remaining debt is a monetary item:
//! the step `fx_revaluation` revalues it at the balance date, and a payment settles it with its
//! exchange difference (п. 7 «а», п. 8). The advance is not revalued (п. 7 «б»). A contract in a
//! currency on a non-currency account, or without the rate of the day, is an error of the step:
//! dollars are never posted as hryvnias.

use chrono::NaiveDate;
use engine::acc;
use engine::analytics::Analytics;
use engine::core_catalogs::IncomeItem;
use engine::format;
use engine::fx::fx_rate_on;
use engine::kinds::ExpenseItem;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::Kind;
use kernel::{CurAmount, FxRate, Valued};

use crate::domain::advance::take_oldest;
use crate::domain::straight_line::straight_line_through;
use crate::model::at::At;
use crate::model::contract::{self, FinContract};
use crate::model::fin_kind::FinKind;
use crate::queries::lease_settlement::{LeaseParty, advance_layers, position};
use crate::queries::timeline::Timeline;
use crate::rules::notices::FinanceNotice;

/// Code of the step.
pub const LEASE_STEP: &str = "finance.lease_straight_line";

pub struct LeaseStep;

impl ClosingStep for LeaseStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        LEASE_STEP
    }
    fn label(&self) -> &str {
        "Операційна оренда: рівномірне визнання витрат і доходів"
    }
    fn order(&self) -> u32 {
        14
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn posts_to(&self) -> &[&str] {
        const {
            &[
                acc::PRODUCTION.code(),
                acc::OVERHEADS.code(),
                acc::ADMINISTRATIVE_EXPENSES.code(),
                acc::SELLING_EXPENSES.code(),
                acc::OTHER_OPERATING_EXPENSES.code(),
                acc::OTHER_CREDITORS.code(),
                acc::OTHER_DEBTORS.code(),
                acc::OPERATING_LEASE_INCOME.code(),
            ]
        }
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let date = period.last_day();
        let at = At::end_of(date);
        let chart = read.chart()?;
        let mut out = StepOutcome::default();
        for c in contract::of_org(&read, org)? {
            if !c.kind.is_operating_lease() {
                continue;
            }
            let (Some(start), Some(end)) = (c.terms.start, c.terms.maturity) else {
                continue;
            };
            if date < start || period.first_day() > end {
                continue;
            }
            let tl = Timeline::load(&read, &c, at)?;
            let total: Amount = tl.rows.iter().map(|r| r.principal).sum();
            let now = straight_line_through(total, start, end, date);
            let before = if period.first_day() <= start {
                Amount::ZERO
            } else {
                straight_line_through(
                    total,
                    start,
                    end,
                    kernel::dates::prev_day(period.first_day()),
                )
            };
            let amount = now - before;
            if amount.is_zero() {
                continue;
            }
            if !c.is_foreign() {
                let part = Part {
                    value: Valued::in_uah(amount),
                    basis: Basis::Hryvnia,
                };
                out.movements
                    .entry(lease_entry(&read, &chart, &c, &part, date)?);
                continue;
            }
            match foreign_parts(&read, &chart, &c, c.cur(amount), date)? {
                Ok(parts) => {
                    for part in &parts {
                        out.movements
                            .entry(lease_entry(&read, &chart, &c, part, date)?);
                    }
                }
                Err(d) => out.diagnostics.push(d),
            }
        }
        out.skipped = out.movements.is_empty() && out.diagnostics.is_empty();
        Ok(out)
    }
}

/// What the hryvnias of a part of the month are measured by.
#[derive(Debug, Clone, Copy)]
enum Basis {
    /// A hryvnia contract.
    Hryvnia,
    /// The advance paid under the contract, at the rates of the advances (НП(С)БО 21 п. 6).
    Advance,
    /// The NBU rate of the last day of the month (п. 5).
    Rate(FxRate),
}

/// Part of a month's straight-line amount with its hryvnias.
#[derive(Debug, Clone, Copy)]
struct Part {
    value: Valued,
    basis: Basis,
}

/// The parts of a currency contract's share `month`: the advance first, at its rates, then the rest
/// at the rate of `date`. `Err` holds the diagnostic that stops the closing instead (the account is
/// not a currency one, or there is no rate).
fn foreign_parts(
    ctx: &ReadCtx<'_>,
    chart: &Chart,
    c: &FinContract,
    month: CurAmount,
    date: NaiveDate,
) -> Result<std::result::Result<Vec<Part>, Diagnostic>> {
    let currency = c.currency();
    let account = c.account();
    let party = LeaseParty::of(c.kind)
        .ok_or_else(|| Error::internal(format!("{} — не операційна оренда", c.title())))?;
    if !chart.get(&account).is_some_and(|a| a.currency) {
        let fix = match party {
            LeaseParty::Lessee => {
                "Оберіть у договорі рахунок розрахунків 685 (у плані рахунків програми він валютний) або 632. Якщо 685 у цій базі не валютний, бо вже має проводки, створіть нову базу (екран входу → «Керування базами…» → «Створити базу…») і введіть залишки документом «Введення залишків»"
            }
            LeaseParty::Lessor => {
                "Оберіть у договорі рахунок розрахунків 377 (у плані рахунків програми він валютний) або 362. Якщо 377 у цій базі не валютний, бо вже має проводки, створіть нову базу (екран входу → «Керування базами…» → «Створити базу…») і введіть залишки документом «Введення залишків»"
            }
        };
        return Ok(Err(Notice::new(
            FinanceNotice::LeaseAccountNotCurrency,
            format!(
                "За договором {} у {currency} рахунок розрахунків {account} у плані рахунків бази не валютний — орендну плату в іноземній валюті не можна визнати в гривні за курсом",
                c.title()
            ),
        )
        .cause(format!(
            "Розрахунки в іноземній валюті ведуться на рахунку з валютним обліком — у гривні й одночасно у валюті розрахунків (Інструкція № 291, вступ до класу 3; НП(С)БО 21 п. 5, 6). Рахунок {account} у цій базі такої ознаки не має. {fix}"
        ))
        .into()));
    }
    let Some(rate) = fx_rate_on(ctx, currency, date)? else {
        return Ok(Err(Notice::new(
            FinanceNotice::FxRateMissing,
            format!(
                "Немає курсу {currency} на {}: орендну плату за договором {} не визнано",
                format::date(date),
                c.title()
            ),
        )
        .cause(format!(
            "Витрати (дохід) оренди в іноземній валюті визнаються в гривні за курсом НБУ на дату визнання — останній день місяця (НП(С)БО 21 п. 5); для {currency} не встановлено жодного курсу"
        ))
        .into()));
    };
    let mut parts = Vec::new();
    let mut rest = month;
    if month.is_positive() {
        let pos = position(ctx, c, party, At::end_of(date).bound)?;
        if pos.advance.owed().is_positive() {
            let take = month.min_of(pos.advance.owed())?;
            let layers = advance_layers(ctx, c, party, date)?;
            let uah = take_oldest(pos.advance.owed(), pos.advance.book(), &layers, take)?;
            let value = Valued::new(take, uah).ok_or_else(|| {
                Error::internal(format!(
                    "аванс у гривні за валютним договором {}",
                    c.title()
                ))
            })?;
            parts.push(Part {
                value,
                basis: Basis::Advance,
            });
            rest = month.checked_sub(take)?;
        }
    }
    if !rest.is_zero() {
        parts.push(Part {
            value: Valued::at(rest, &rate)?,
            basis: Basis::Rate(rate),
        });
    }
    Ok(Ok(parts))
}

/// The wording of the entry content that says how the hryvnias of a part were measured.
fn measured(part: &Part, date: NaiveDate) -> String {
    let cur = part.value.cur().format_ua();
    match part.basis {
        Basis::Hryvnia => String::new(),
        Basis::Advance => format!(": {cur} за курсом сплаченого авансу"),
        Basis::Rate(rate) => format!(
            ": {cur} за курсом НБУ {} на {}",
            format::rate(rate.rate()),
            format::date(date)
        ),
    }
}

/// The straight-line entry of a month (of a part of it, for a currency contract).
fn lease_entry(
    ctx: &ReadCtx<'_>,
    chart: &Chart,
    c: &FinContract,
    part: &Part,
    date: NaiveDate,
) -> Result<GlEntry> {
    let account = c.account();
    let amount = part.value.uah();
    let foreign = c.is_foreign();
    Ok(match c.kind {
        FinKind::LeaseInOperating => {
            // The contract's cost address, or 92 if it has none; a blank item is «Оренда».
            let (expense, mut analytics) = match &c.terms.expense {
                Some(a) => (a.account.code().to_string(), a.analytics.clone()),
                None => (
                    acc::ADMINISTRATIVE_EXPENSES.code().to_string(),
                    Analytics::default(),
                ),
            };
            if analytics.get(ExpenseItem::CODE).is_none()
                && let Some(rent) = ctx.catalog_by_code(ExpenseItem::CODE, "rent")?
            {
                analytics = Analytics::of([(ExpenseItem::CODE, rent.id)])?.over(&analytics);
            }
            let mut e = GlEntry::between(
                engine::typed::Account::parse(&expense, chart)?,
                engine::typed::Account::parse(&account, chart)?,
                amount,
            )
            .dr_analytics(chart, &analytics)
            .cr_subs(c.subs(chart, &account));
            if foreign {
                e = e.cr_cur(part.value.cur());
            }
            e.content(format!(
                "Витрати на операційну оренду за договором {} (прямолінійний метод){}",
                c.title(),
                measured(part, date)
            ))
        }
        // The lessor (the step takes only operating leases); the other kinds never reach this
        // branch.
        FinKind::LeaseOutOperating
        | FinKind::LoanReceived
        | FinKind::AidReceived
        | FinKind::LoanIssued
        | FinKind::AidIssued
        | FinKind::Deposit
        | FinKind::LeaseInFinance => {
            let income = if c.terms.income_account.is_empty() {
                acc::OPERATING_LEASE_INCOME.code().to_string()
            } else {
                c.terms.income_account.clone()
            };
            let item = ctx
                .catalog_by_code(IncomeItem::CODE, "other")?
                .map(|i| i.id);
            let mut e = GlEntry::between(
                engine::typed::Account::parse(&account, chart)?,
                engine::typed::Account::parse(&income, chart)?,
                amount,
            )
            .dr_subs(c.subs(chart, &account))
            .cr_subs(
                engine::analytics::resolve::slots_of(chart, &income, &[(IncomeItem::CODE, item)])
                    .map(Option::unwrap_or_default)
                    .to_vec(),
            );
            if foreign {
                e = e.dr_cur(part.value.cur());
            }
            e.content(format!(
                "Дохід від операційної оренди за договором {} (прямолінійний метод){}",
                c.title(),
                measured(part, date)
            ))
        }
    })
}
