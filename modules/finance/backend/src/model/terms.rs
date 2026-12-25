//! A contract's financial terms: contract kind (`finKind`), account, principal, rate, day count,
//! dates and schedule method. The same terms come from the contract card (`contract.data`, error
//! paths `data.<field>`) and from `finance.schedule.calculate {terms}` (paths `terms.<field>`), so
//! one parser checks both.

use crate::model::settings::RATE_MAX_PERCENT;
use chrono::{Datelike, Months, NaiveDate};
use engine::analytics::CostAddress;
use engine::assets::FixedAsset;
use engine::kinds::{BankAccount, ExpenseItem};
use engine::prelude::*;
use engine::typed::{Currencies, FieldSet, Ref};
use kernel::{CurAmount, Currency, Exact, Percent, Rounding};

use super::accounts::{LOAN_ACCOUNTS_FX, LOAN_ACCOUNTS_UAH};
use super::contract::currency_code;
use super::fin_kind::{FinKind, Term};
use crate::domain::annuity::{annuity_payment, present_value};
use crate::domain::dates::{self, PayDay};
use crate::domain::interest::{DayCount, InterestMethod};
use crate::domain::schedule::{
    self, Plan, PrincipalRule, Row as SchedRow, ScheduleMethod, equal_part,
};
use crate::extensions::contract::ContractTerms;

/// A contract term's classification as of its start ([`Terms::class`]): whether it is long-term
/// (the long-term accounts) and, for a deposit, whether it is a cash equivalent (313).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TermClass {
    pub term: Term,
    pub short_deposit: bool,
}

/// The parsed terms. The principal, fair value and lease payment are in the contract currency
/// ([`Terms::currency`]; [`Terms::principal_cur`] gives the typed amount); the value of an
/// operating lease's object is in hryvnias.
#[derive(Debug, Clone)]
pub struct Terms {
    pub kind: Option<FinKind>,
    pub account: String,
    /// Currency of the contract (the hryvnia for a hryvnia contract).
    pub currency: Currency,
    pub principal: Amount,
    /// The rate, % a year.
    pub rate: Percent,
    pub overdue_rate: Option<Percent>,
    pub day_count: DayCount,
    pub interest_method: InterestMethod,
    pub start: Option<NaiveDate>,
    pub maturity: Option<NaiveDate>,
    pub method: Option<ScheduleMethod>,
    pub payments_count: Option<u32>,
    pub payment_day: Option<PayDay>,
    pub first_payment: Option<NaiveDate>,
    pub deposit_account: Option<Ref<BankAccount>>,
    pub asset: Option<Ref<FixedAsset>>,
    pub fair_value: Option<Amount>,
    pub payment_amount: Option<Amount>,
    pub ownership_transfer: bool,
    /// Hryvnias (the off-balance account 01).
    pub object_value: Amount,
    /// The cost address of an operating lease the organization takes; blank means 92 and the item
    /// «Оренда».
    pub expense: Option<CostAddress>,
    pub income_account: String,
    pub interest_expense_item: Option<Ref<ExpenseItem>>,
}

fn p(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}.{name}")
    }
}

fn date_ua(d: NaiveDate) -> String {
    kernel::format_date_ua(d)
}

/// The error text for a malformed value of a terms field (the card's texts, in the order they are
/// reported); the text for a code quotes the raw value.
fn malformed(name: &str, raw: &str) -> Option<String> {
    let f = ContractTerms::F;
    let text = if [
        f.principal.name(),
        f.fair_value.name(),
        f.payment_amount.name(),
        f.object_value.name(),
    ]
    .contains(&name)
    {
        "Некоректна сума".to_string()
    } else if [f.rate.name(), f.overdue_rate.name()].contains(&name) {
        "Некоректне число".to_string()
    } else if name == f.fin_kind.name() {
        format!("Невідомий вид фінансового договору «{raw}»")
    } else if name == f.day_count.name() {
        format!(
            "Невідома база нарахування «{raw}»: оберіть факт/факт, факт/365, факт/360 або 30/360"
        )
    } else if name == f.interest_method.name() {
        format!("Невідомий спосіб нарахування відсотків «{raw}»")
    } else if [
        f.start_date.name(),
        f.maturity_date.name(),
        f.first_payment_date.name(),
    ]
    .contains(&name)
    {
        "Некоректна дата (очікується РРРР-ММ-ДД)".to_string()
    } else if name == f.schedule_method.name() {
        format!("Невідомий спосіб погашення «{raw}»")
    } else if name == f.payments_count.name() {
        "Кількість платежів має бути цілим числом".to_string()
    } else if name == f.payment_day.name() {
        "День платежу — число від 1 до 31 або «останній день місяця»".to_string()
    } else {
        // A reference that is not an id reads as blank; the card's generic check reports it.
        return None;
    };
    Some(text)
}

/// The order the malformed values are reported in.
fn order(name: &str) -> usize {
    let f = ContractTerms::F;
    [
        f.principal.name(),
        f.fair_value.name(),
        f.payment_amount.name(),
        f.object_value.name(),
        f.rate.name(),
        f.overdue_rate.name(),
        f.fin_kind.name(),
        f.day_count.name(),
        f.interest_method.name(),
        f.start_date.name(),
        f.maturity_date.name(),
        f.first_payment_date.name(),
        f.schedule_method.name(),
        f.payments_count.name(),
        f.payment_day.name(),
    ]
    .iter()
    .position(|n| *n == name)
    // saturate: a field outside the order sorts last
    .unwrap_or(usize::MAX)
}

impl Terms {
    /// Parses the terms in `row` (fields [`ContractTerms`]; amounts are in the currency of its
    /// «Валюта» field, `currency`). Malformed values are reported to `errors` under
    /// `prefix.<field>` and replaced by defaults.
    pub fn parse(
        currencies: &Currencies<'_>,
        row: &Row,
        currency: Currency,
        prefix: &str,
        errors: &mut Vec<FieldError>,
    ) -> Terms {
        let drafted = ContractTerms::read_draft_in(row, currencies);
        let mut problems = drafted.problems;
        problems.sort_by_key(|e| order(&e.field));
        for e in &problems {
            // A value that is not text keeps the type's problem text: its error, which names the
            // label, is the problem itself.
            let raw =
                match engine::fields::value::text(&e.field, &e.field, row.get(e.field.as_str())) {
                    Ok(Some(raw)) => raw,
                    Ok(None) => String::new(),
                    Err(_) => {
                        errors.push(FieldError::new(p(prefix, &e.field), e.message.clone()));
                        continue;
                    }
                };
            if let Some(text) = malformed(&e.field, &raw) {
                errors.push(FieldError::new(p(prefix, &e.field), text));
            }
        }
        let d = drafted.value;
        let number = |a: Option<CurAmount>| a.map(CurAmount::amount);
        let kind = d.fin_kind;
        let interest_method = match d.interest_method {
            // Blank means the constant periodic rate for a finance lease, otherwise daily.
            None if kind == Some(FinKind::LeaseInFinance) => InterestMethod::Periodic,
            None => InterestMethod::Daily,
            Some(m) => m,
        };
        let payments_count = match d.payments_count.map(u32::try_from) {
            Some(Ok(n)) if (1..=600).contains(&n) => Some(n),
            Some(Ok(_) | Err(_)) => {
                errors.push(FieldError::new(
                    p(prefix, ContractTerms::F.payments_count.name()),
                    "Кількість платежів має бути від 1 до 600",
                ));
                None
            }
            None => None,
        };
        let text = |a: Option<engine::typed::Account>| {
            // saturate: a blank part of the text is left out
            a.map(|a| a.as_ref().trim().to_string()).unwrap_or_default()
        };
        Terms {
            kind,
            account: text(d.account),
            currency,
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            principal: number(d.principal).unwrap_or(Amount::ZERO),
            // saturate: a blank contract rate means no interest (an interest-free loan)
            rate: d.rate.unwrap_or(Percent::ZERO),
            overdue_rate: d.overdue_rate,
            day_count: DayCount::or_default(d.day_count),
            interest_method,
            start: d.start_date,
            maturity: d.maturity_date,
            method: d.schedule_method,
            payments_count,
            payment_day: d.payment_day,
            first_payment: d.first_payment_date,
            deposit_account: d.deposit_account,
            asset: d.asset,
            fair_value: number(d.fair_value),
            payment_amount: number(d.payment_amount),
            ownership_transfer: d.ownership_transfer == Some(true),
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            object_value: d.object_value.unwrap_or(Amount::ZERO),
            expense: d.expense,
            income_account: text(d.income_account),
            interest_expense_item: d.interest_expense_item,
        }
    }

    /// The principal of the contract in its currency.
    pub fn principal_cur(&self) -> CurAmount {
        CurAmount::new(self.principal, self.currency)
    }

    pub fn is_foreign(&self) -> bool {
        self.currency.is_foreign()
    }

    /// Whether the term is longer than `months` (long-term accounts); `months` is the current-part
    /// horizon of the contract's side ([`Terms::class`]).
    pub fn is_long_term(&self, months: u32) -> bool {
        match (self.start, self.maturity_date()) {
            (Some(s), Some(m)) => s
                .checked_add_months(Months::new(months))
                .is_some_and(|y| m > y),
            _ => false,
        }
    }

    /// A deposit of up to `months` (the policy option `finance.cashEquivalentMonths`) is a cash
    /// equivalent kept on a deposit bank account (313).
    pub fn is_short_deposit(&self, months: u32) -> bool {
        match (self.start, self.maturity) {
            (Some(s), Some(m)) => s
                .checked_add_months(Months::new(months))
                .is_some_and(|q| m <= q),
            _ => false,
        }
    }

    /// Classifies the term as of its start. Long-term is decided by the norm of the contract's
    /// side: `current_liability_months` for a liability (НП(С)БО 11 п. 4),
    /// `current_receivable_months` for a loan issued or a deposit (НП(С)БО 10 п. 4). Cash
    /// equivalent is decided by `org`'s policy option `finance.cashEquivalentMonths`. Terms without
    /// a start are neither.
    pub fn class(&self, ctx: &dyn engine::BoundedReads, org: Option<&Id>) -> Result<TermClass> {
        let Some(start) = self.start else {
            return Ok(TermClass::default());
        };
        let current = if self.kind.is_some_and(FinKind::is_liability) {
            engine::norms::keys::CURRENT_LIABILITY_MONTHS
        } else {
            engine::norms::keys::CURRENT_RECEIVABLE_MONTHS
        };
        let cash_equivalent = match org {
            Some(org) => super::policy::cash_equivalent_months(&ctx.policy(org, start)?)?,
            None => super::policy::cash_equivalent_months_default()?,
        };
        Ok(TermClass {
            term: if self.is_long_term(current.on(ctx, start)?) {
                Term::LongTerm
            } else {
                Term::Current
            },
            short_deposit: self.is_short_deposit(cash_equivalent),
        })
    }

    /// The settlement account: the card's, otherwise the default for the contract kind and term
    /// classification.
    pub fn account(&self, class: TermClass) -> String {
        if !self.account.is_empty() {
            return self.account.clone();
        }
        match self.kind {
            Some(FinKind::Deposit) if class.short_deposit => {
                engine::acc::OTHER_BANK_UAH.code().into()
            }
            Some(k) => k.default_account(self.is_foreign(), class.term).to_string(),
            None => String::new(),
        }
    }

    /// Payment day: the one given, otherwise the day of the first payment or of the start.
    pub fn pay_day(&self) -> PayDay {
        if let Some(d) = self.payment_day {
            return d;
        }
        match self.first_payment.or(self.start) {
            Some(d) if dates::is_last_day(d) && d.day() >= 28 && d.day() != 30 => PayDay::Last,
            Some(d) => PayDay::Day(d.day()),
            None => PayDay::Day(1),
        }
    }

    /// First payment date: the one given, otherwise the first payment day after the start.
    pub fn first_payment_date(&self) -> Option<NaiveDate> {
        if let Some(d) = self.first_payment {
            return Some(d);
        }
        let start = self.start?;
        let day = self.pay_day();
        let same = day.in_month(Period::of(start));
        if same > start {
            Some(same)
        } else {
            Some(dates::next_month_date(start, day))
        }
    }

    /// Payment dates by the terms.
    pub fn payment_dates(&self) -> Vec<NaiveDate> {
        let Some(first) = self.first_payment_date() else {
            return Vec::new();
        };
        let day = self.pay_day();
        match (self.kind, self.method) {
            (Some(FinKind::LeaseInFinance), _)
            | (_, Some(ScheduleMethod::Annuity | ScheduleMethod::Differentiated)) => {
                // saturate: a blank payment count gives no dates; the contract check rejects it
                dates::monthly_dates(first, day, self.payments_count.unwrap_or(0))
            }
            (_, Some(ScheduleMethod::Bullet)) => match self.maturity {
                Some(m) if m >= first => dates::dates_until(first, day, m),
                Some(m) => vec![m],
                None => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// Maturity: the one given, otherwise the last payment date.
    pub fn maturity_date(&self) -> Option<NaiveDate> {
        self.maturity
            .or_else(|| self.payment_dates().last().copied())
    }

    /// Rate on the overdue principal.
    pub fn overdue_rate(&self) -> Percent {
        // saturate: a blank overdue rate means the contract rate
        self.overdue_rate.unwrap_or(self.rate)
    }

    /// Minimum lease payments of a finance lease (`paymentsCount × paymentAmount`).
    pub fn minimum_payments(&self) -> Amount {
        let count = Exact::from(Amount::from_int(i64::from(
            // saturate: a blank payment count gives no payments; the contract check rejects it
            self.payments_count.unwrap_or(0),
        )));
        // saturate: a blank lease payment counts as none; the contract check rejects it
        (Exact::from(self.payment_amount.unwrap_or(Amount::ZERO)) * count).round(Rounding::Kopeck)
    }

    /// Present value of the minimum lease payments.
    pub fn present_value(&self) -> Amount {
        present_value(
            // saturate: a blank lease payment counts as none; the contract check rejects it
            self.payment_amount.unwrap_or(Amount::ZERO),
            self.rate,
            // saturate: a blank payment count gives no payments; the contract check rejects it
            self.payments_count.unwrap_or(0),
        )
    }

    /// Amount recognized for a finance lease: the lesser of the fair value and the present
    /// value of the minimum lease payments (НП(С)БО 14 розд. II п. 1).
    pub fn lease_recognized(&self) -> Amount {
        let pv = self.present_value();
        match self.fair_value {
            Some(fv) if fv.is_positive() => fv.min_of(pv),
            _ => pv,
        }
    }

    /// Principal of the schedule built from the terms.
    pub fn schedule_principal(&self) -> Amount {
        if self.kind == Some(FinKind::LeaseInFinance) {
            self.lease_recognized()
        } else {
            self.principal
        }
    }

    /// The first day of the interest by the terms. A loan accrues interest from the day it is
    /// received; a bank deposit «від дня, наступного за днем надходження вкладу у банк» (ЦКУ
    /// ст. 1061 ч. 5, a rule without «якщо інше не встановлено договором»).
    pub fn interest_start(&self) -> Option<NaiveDate> {
        let start = self.start?;
        Some(if self.kind == Some(FinKind::Deposit) {
            kernel::dates::next_day(start)
        } else {
            start
        })
    }

    /// The schedule plan from the terms, for `principal` from the start.
    pub fn plan(&self, principal: Amount) -> Option<Plan> {
        let start = self.interest_start()?;
        let dates = self.payment_dates();
        if dates.is_empty() {
            return None;
        }
        let n = dates::count(&dates);
        let rule = match (self.kind, self.method) {
            (Some(FinKind::LeaseInFinance), _) => {
                // saturate: a blank lease payment counts as none; the contract check rejects it
                PrincipalRule::Lease(self.payment_amount.unwrap_or(Amount::ZERO))
            }
            (_, Some(ScheduleMethod::Annuity)) => {
                PrincipalRule::Annuity(annuity_payment(principal, self.rate, n))
            }
            (_, Some(ScheduleMethod::Differentiated)) => {
                PrincipalRule::Equal(equal_part(principal, n))
            }
            _ => PrincipalRule::Bullet,
        };
        let mut plan = Plan::new(start, principal, dates, rule);
        plan.rate = self.rate;
        plan.day_count = self.day_count;
        plan.method = self.interest_method;
        Some(plan)
    }

    /// The schedule by the terms (empty for a custom schedule and for operating leases).
    pub fn schedule(&self) -> Vec<SchedRow> {
        match self.plan(self.schedule_principal()) {
            Some(plan) => schedule::build(&plan),
            None => Vec::new(),
        }
    }

    /// Checks the terms. `card`: the terms are from a contract card (the kind is known and the
    /// account is checked), otherwise from a schedule preview. `max_rate`: the maximum annual rate
    /// (the setting `finance.rate_max_percent`, a plausibility bound on the input).
    pub fn check(&self, prefix: &str, card: bool, max_rate: Percent, errors: &mut Vec<FieldError>) {
        let has = |errors: &Vec<FieldError>, name: &str| {
            let path = p(prefix, name);
            errors.iter().any(|e| e.field == path)
        };
        let push = |errors: &mut Vec<FieldError>, name: &str, text: String| {
            if !has(errors, name) {
                errors.push(FieldError::new(p(prefix, name), text));
            }
        };
        let kind = self.kind;
        let principal_needed = match kind {
            Some(k) => k.has_principal() && k != FinKind::LeaseInFinance,
            None => true,
        };
        if principal_needed && !self.principal.is_positive() {
            push(
                errors,
                "principal",
                "Сума договору має бути більшою за нуль".into(),
            );
        }
        if self.rate.is_negative() {
            push(
                errors,
                "rate",
                "Процентна ставка не може бути від'ємною".into(),
            );
        } else if kind.is_some_and(FinKind::is_aid) && !self.rate.is_zero() {
            push(
                errors,
                "rate",
                "Поворотна фінансова допомога надається без нарахування процентів (пп. 14.1.257 ПКУ); для процентної позики оберіть вид «Кредит (позика) отримана»".into(),
            );
        } else if self.rate > max_rate {
            push(
                errors,
                "rate",
                format!(
                    "Ставка — відсотки річних, не більше {}",
                    max_rate.value().normalize()
                ),
            );
        }
        if let Some(r) = self.overdue_rate
            && r.is_negative()
        {
            push(
                errors,
                "overdueRate",
                "Ставка прострочення не може бути від'ємною".into(),
            );
        }
        let Some(start) = self.start else {
            push(
                errors,
                "startDate",
                "Вкажіть дату видачі (початку договору)".into(),
            );
            return;
        };
        if let Some(m) = self.maturity
            && m < start
        {
            push(
                errors,
                "maturityDate",
                format!(
                    "Дата погашення {} раніша за дату видачі {}",
                    date_ua(m),
                    date_ua(start)
                ),
            );
        }
        if let Some(f) = self.first_payment {
            if f < start {
                push(
                    errors,
                    "firstPaymentDate",
                    format!(
                        "Дата першого платежу {} раніша за дату видачі {}",
                        date_ua(f),
                        date_ua(start)
                    ),
                );
            } else if f == start {
                push(
                    errors,
                    "firstPaymentDate",
                    format!(
                        "Дата першого платежу {} збігається з датою видачі: перший платіж — пізніше",
                        date_ua(f)
                    ),
                );
            }
        }
        let lease = kind == Some(FinKind::LeaseInFinance);
        match self.method {
            Some(ScheduleMethod::Annuity | ScheduleMethod::Differentiated)
                if self.payments_count.is_none() =>
            {
                push(
                    errors,
                    "paymentsCount",
                    "Для ануїтетного або диференційованого графіка вкажіть кількість платежів"
                        .into(),
                );
            }
            Some(ScheduleMethod::Bullet) if self.maturity.is_none() => {
                push(
                    errors,
                    "maturityDate",
                    "Для погашення тіла в кінці строку вкажіть дату погашення".into(),
                );
            }
            None if card && kind.is_some_and(|k| k.has_principal() && !lease) => {
                push(
                    errors,
                    "scheduleMethod",
                    "Оберіть спосіб погашення: ануїтетний, диференційований, тіло в кінці або довільний графік".into(),
                );
            }
            None if !card => {
                push(
                    errors,
                    "scheduleMethod",
                    "Оберіть спосіб погашення: ануїтетний, диференційований або тіло в кінці"
                        .into(),
                );
            }
            Some(ScheduleMethod::Custom) if !card => {
                push(
                    errors,
                    "scheduleMethod",
                    "Довільний графік задається рядками документа «Графік платежів», а не розраховується".into(),
                );
            }
            _ => {}
        }
        if lease {
            if self.payments_count.is_none() {
                push(
                    errors,
                    "paymentsCount",
                    "Вкажіть кількість орендних платежів".into(),
                );
            }
            if !self.payment_amount.is_some_and(Amount::is_positive) {
                push(
                    errors,
                    "paymentAmount",
                    "Вкажіть суму орендного платежу (більшу за нуль)".into(),
                );
            }
            if self.asset.is_none() {
                push(
                    errors,
                    "asset",
                    "Для фінансової оренди вкажіть об'єкт (основний засіб), отриманий в оренду"
                        .into(),
                );
            }
        }
        if kind.is_some_and(FinKind::is_operating_lease) && self.maturity.is_none() {
            push(
                errors,
                "maturityDate",
                "Вкажіть дату закінчення строку оренди".into(),
            );
        }
        if card {
            self.check_account(prefix, errors);
        }
    }

    fn check_account(&self, prefix: &str, errors: &mut Vec<FieldError>) {
        let Some(kind) = self.kind else { return };
        let acc = self.account.as_str();
        let mut err = |text: String| errors.push(FieldError::new(p(prefix, "account"), text));
        match kind {
            FinKind::LoanReceived => {
                if acc.is_empty() {
                    return;
                }
                let uah = LOAN_ACCOUNTS_UAH.contains(&acc);
                let fx = LOAN_ACCOUNTS_FX.contains(&acc);
                if !uah && !fx {
                    err(format!(
                        "Для кредиту (позики) отриманого оберіть рахунок 501–506 або 601–604, а не {acc}"
                    ));
                } else if self.is_foreign() && uah {
                    err(format!(
                        "Кредит в іноземній валюті обліковується на валютному рахунку 502, 504, 506, 602 або 604, а не {acc} (НП(С)БО 21, п. 5)"
                    ));
                } else if !self.is_foreign() && fx {
                    err(format!(
                        "Кредит у гривні обліковується на рахунку 501, 503, 505, 601 або 603, а не валютному {acc}"
                    ));
                }
            }
            FinKind::AidReceived => {
                if !acc.is_empty()
                    && acc != engine::acc::OTHER_CREDITORS.code()
                    && acc != engine::acc::OTHER_LONG_TERM_LIABILITIES.code()
                {
                    err(format!(
                        "Поворотна фінансова допомога отримана обліковується на 685 (до 12 місяців) або 55 (понад 12 місяців), а не {acc}"
                    ));
                }
            }
            FinKind::LoanIssued | FinKind::AidIssued => {
                if !acc.is_empty()
                    && acc != engine::acc::OTHER_DEBTORS.code()
                    && acc != engine::acc::OTHER_LONG_TERM_RECEIVABLES.code()
                {
                    err(format!(
                        "Позика видана обліковується на 377 (поточна) або 183 (довгострокова), а не {acc}"
                    ));
                }
            }
            FinKind::Deposit => {
                if !acc.is_empty()
                    && ![
                        engine::acc::OTHER_BANK_UAH.code(),
                        engine::acc::OTHER_BANK_FOREIGN.code(),
                        engine::acc::OTHER_CURRENT_INVESTMENTS.code(),
                        engine::acc::UNRELATED_INVESTMENTS.code(),
                    ]
                    .contains(&acc)
                {
                    err(format!(
                        "Депозит обліковується на 313/314 (до 3 місяців), 352 (до 12 місяців) або 143 (понад 12 місяців), а не {acc}"
                    ));
                }
            }
            FinKind::LeaseInFinance => {
                if !acc.is_empty() && acc != engine::acc::FINANCE_LEASE_LIABILITIES.code() {
                    err(format!(
                        "Зобов'язання з фінансової оренди обліковується на 531, а не {acc}"
                    ));
                }
            }
            FinKind::LeaseInOperating => {
                if !acc.is_empty()
                    && !acc.starts_with(engine::acc::OTHER_SETTLEMENTS.code())
                    && !acc.starts_with(engine::acc::SUPPLIERS_GROUP.code())
                {
                    err(format!(
                        "Розрахунки з орендодавцем ведуться на 685 або 631, а не {acc}"
                    ));
                }
            }
            FinKind::LeaseOutOperating => {
                if !acc.is_empty()
                    && acc != engine::acc::OTHER_DEBTORS.code()
                    && !acc.starts_with(engine::acc::CUSTOMERS.code())
                {
                    err(format!(
                        "Розрахунки з орендарем ведуться на 377 або 361, а не {acc}"
                    ));
                }
            }
        }
    }
}

/// Parses and checks the terms passed to a method, reporting all errors together under
/// `terms.<field>` paths.
pub fn from_params(ctx: &engine::ReadCtx<'_>, row: &Row) -> Result<Terms> {
    let mut errors = Vec::new();
    let currency = currency_code(
        ctx,
        engine::typed::TypedRow::read(row, engine::core_catalogs::ContractData::F.currency)?,
    )?;
    let t = Terms::parse(&Currencies::of(ctx), row, currency, "terms", &mut errors);
    t.check("terms", false, RATE_MAX_PERCENT.get(ctx)?, &mut errors);
    Error::check(errors)?;
    Ok(t)
}

/// The JSON Schema of `terms` in `finance.*.calculate`: the contract card's finance fields, as
/// [`from_params`] reads them.
pub struct TermsSchema;

impl engine::usecase::SchemaByMetadata for TermsSchema {
    const WHY: &'static str =
        "поля картки договору за метаданими довідника contract (схема тіла — catalog:contract)";
}

impl schemars::JsonSchema for TermsSchema {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ContractTerms".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "object",
            "title": "Умови договору",
            "description": "Поля фінансових умов картки договору (вид, сума, ставка, дата початку, день платежу, спосіб графіка, кількість платежів, валюта) — як у data договору; схема — api.schema {ref: \"catalog:contract\"}",
            (engine::platform::api::openrpc::extensions::Ext::BodyRef.key()): "catalog:contract",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(v: Value) -> (Terms, Vec<FieldError>) {
        let mut errors = Vec::new();
        let row = v.as_object().unwrap().clone();
        let t = Terms::parse(
            &Currencies::none(),
            &row,
            Currency::UAH,
            "terms",
            &mut errors,
        );
        t.check("terms", false, Percent::from_int(1000), &mut errors);
        (t, errors)
    }

    #[test]
    fn default_first_payment_is_the_next_payment_day() {
        let (t, e) = terms(
            json!({"principal": 100, "startDate": "2026-01-02", "paymentDay": "LAST",
            "scheduleMethod": "DIFFERENTIATED", "paymentsCount": 2}),
        );
        assert!(e.is_empty(), "{e:?}");
        assert_eq!(
            t.first_payment_date(),
            kernel::parse_date("2026-01-31").ok()
        );
        let (t, _) = terms(
            json!({"principal": 100, "startDate": "2026-03-02", "paymentDay": 1,
            "scheduleMethod": "DIFFERENTIATED", "paymentsCount": 2}),
        );
        assert_eq!(
            t.first_payment_date(),
            kernel::parse_date("2026-04-01").ok()
        );
    }

    #[test]
    fn all_errors_at_once() {
        let (_, e) = terms(json!({"principal": 0, "rate": -1, "dayCount": "act_999",
            "startDate": "2026-03-16", "scheduleMethod": "ANNUITY", "paymentDay": 1,
            "firstPaymentDate": "2026-03-01"}));
        let fields: Vec<&str> = e.iter().map(|e| e.field.as_str()).collect();
        assert_eq!(
            fields,
            vec![
                "terms.dayCount",
                "terms.principal",
                "terms.rate",
                "terms.firstPaymentDate",
                "terms.paymentsCount"
            ]
        );
    }
}
