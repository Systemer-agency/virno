//! `closing.doubtful_debts_reserve` (46): the reserve for doubtful debts on the balance date
//! (НП(С)БО 10 «Дебіторська заборгованість», п. 7–10; Інструкція 291, рахунок 38).
//!
//! * The base: the current receivables that are financial assets (НП(С)БО 10 п. 7), that is 34, 36,
//!   37 but 371, 378, 379 (`crate::domain::receivables`), on the accounts of the policy. The policy
//!   rejects 378 and 379, and the step leaves out their rows.
//! * The reserve required on the balance date is estimated by the method of the accounting policy
//!   (`closing.doubtfulDebts.method`, НП(С)БО 10 п. 8):
//!   - `absolute`: the absolute sum of the doubtful debt from the latest posted act «Оцінка
//!     сумнівної дебіторської заборгованості» of the reviewed period;
//!   - `aging`: the coefficient of doubtfulness by groups of the term of non-payment
//!     (`agingBuckets`) applied to the receivables aged by the core (`engine::settlements::aging`).
//! * The reserve is kept on 38 by debtor and by the article of the receivable
//!   (`acc::DOUBTFUL_DEBTS_PROVISION`, its subconto in the type: a counterparty and an item of
//!   «Статті дебіторської заборгованості»): the article gives the line of the balance the reserve
//!   reduces (1120 / 1125 / 1140 / 1155 of form № 1, the rules of the editions). A blank article (a
//!   manual entry, an earlier base) is the article `trade`; the editions show it in the same line.
//!   A base whose 38 had entries before the article was added keeps one article
//!   (`engine.chart_matches_program` tells why).
//! * The debtor of a receivable is typed by the analytics of its account
//!   (`engine::settlements::aging::Debtor`). An employee (an accountable person on 372, which the
//!   policy may list) is reserved by the employee, the third analytics of 38 (the accepted method:
//!   the reserve on 372 «в аналітиці по конкретному боржнику», if the policy names the account).
//!   The term of non-payment counts from the end of the term of the advance report, and for the
//!   opening balances from their date ([`overdue_days`]). Every base has that analytics: a base of
//!   an older format epoch is rejected (`store::FORMAT_EPOCH` 9). A debtor of another kind of
//!   analytics (a sub-account of the user under 37 with its own analytics) has no place on 38: the
//!   step warns and tells the accountant how to reserve such a debt by hand, and keeps the reserve
//!   without a counterparty while the policy covers such debtors.
//! * An increase is an operating expense: Дт 944 «Сумнівні та безнадійні борги» Кт 38 (НП(С)БО 10
//!   п. 10, НП(С)БО 16 п. 21). A reserve larger than required is released: Дт 38 Кт 719 «Інші
//!   доходи від операційної діяльності». The expense and the income are the net change of a
//!   debtor's reserve; a reserve that only moves between articles is Дт 38 Кт 38
//!   (`crate::domain::receivables::reserve_moves`).
//! * Review: on the annual balance date, or every quarter by the policy (`period`).
//! * Without a method that creates the reserve (not chosen, or «не створювати», the right of a
//!   micro-enterprise or a non-entrepreneurial society, НП(С)БО 25 розд. I п. 7) the step posts
//!   nothing, but never silently. A posted act of assessment of the reviewed period gives a warning
//!   that leads to the option of the policy (`Link::Policy`); otherwise the step says why it
//!   skipped, and at the year end it reminds about receivables unpaid for more than a year.

use std::collections::{BTreeMap, BTreeSet};

use crate::rules::notices::ClosingNotice;
use engine::acc;
use engine::core_catalogs::{IncomeItem, RECEIVABLE_ITEM, ReceivableItem};
use engine::kinds::{Counterparty, Employee, ExpenseItem};
use engine::notice::{Notice, NoticeCatalog};
use engine::platform::closing::StepKind;
use engine::prelude::*;
use engine::typed::{Kind, Ref};
use kernel::{Exact, Rounding};

use crate::documents::{assessed_amounts, latest_assessment};
use crate::domain::format::{money, period_title};
use crate::domain::receivables::{ReserveArticle, ReserveMove, reserve_moves};
use crate::model::policy::{ClosingPolicy, DOUBTFUL_METHOD_OPTION, DoubtfulMethod, ReviewPeriod};
use engine::closing::gl::end_of;
use engine::settlements::aging::{Debtor, Receivable, aged_receivables};

engine::closing_step_kind!(
    /// The step `closing.doubtful_debts_reserve` (46).
    pub DoubtfulDebtsReserveStep = "closing.doubtful_debts_reserve"
);

/// Reserve account.
pub const RESERVE: &str = acc::DOUBTFUL_DEBTS_PROVISION.code();
/// Expense account of the reserve.
pub const EXPENSE: &str = acc::BAD_DEBTS.code();
/// Income account of the release of an excess reserve.
pub const RELEASE: &str = acc::OTHER_OPERATING_INCOME_ITEMS.code();
/// Expense item of the reserve (seeded by the module).
pub const EXPENSE_ITEM: &str = "doubtful_debts";
/// Income item of the release (seeded by the module).
pub const INCOME_ITEM: &str = "doubtful_debts_release";

pub struct DoubtfulDebtsReserve;

/// The warning about a quarter skipped because the policy says «на річну дату балансу», while the
/// organization has interim balance dates (`closing.doubtful_debts_year_period_without_right`): the
/// policy of an older base keeps a value that `policy.set` now rejects.
fn year_period_without_right() -> Diagnostic {
    Diagnostic::from(Notice::new(ClosingNotice::DoubtfulDebtsYearPeriodWithoutRight,
        "Резерв сумнівних боргів на квартальну дату балансу не обчислено: в обліковій політиці — «На річну дату балансу», а підприємство складає проміжний баланс"))
    .cause(crate::model::policy::PERIOD_YEAR_REFUSED)
    .link(Link::Policy {
        option: crate::model::policy::DOUBTFUL_PERIOD_OPTION.to_string(),
    })
}

/// The warning about a posted act of assessment while the policy creates no reserve: the act is not
/// passed over silently, so the warning names it and leads to the option of the policy.
fn act_without_method(act: &Document, total: Amount, method: Option<DoubtfulMethod>) -> Diagnostic {
    let chosen = match method {
        Some(DoubtfulMethod::None) => "обрано «Не створювати»",
        Some(DoubtfulMethod::Absolute | DoubtfulMethod::Aging) | None => "метод не обрано",
    };
    Diagnostic::from(Notice::new(ClosingNotice::DoubtfulDebtsActWithoutMethod,
        format!(
            "Проведено акт оцінки сумнівної дебіторської заборгованості № {} від {} на {}, але резерв не нараховано: в обліковій політиці {chosen}",
            act.number,
            kernel::format_date_ua(act.date),
            money(total)
        )))
    .cause("Резерв сумнівних боргів визначається методом облікової політики (НП(С)БО 10 п. 8); не створювати його мають право лише мікропідприємства й непідприємницькі товариства (НП(С)БО 25 розд. I п. 7)")
    .link(Link::Policy {
        option: DOUBTFUL_METHOD_OPTION.to_string(),
    })
}

/// Start of the reviewed period ending with `period`.
fn review_start(period: Period, review: ReviewPeriod) -> Date {
    match review {
        ReviewPeriod::Year => period.year_start().first_day(),
        ReviewPeriod::Quarter => period.quarter_start().first_day(),
    }
}

/// The debtor of a reserve on 38: a counterparty (the first analytics), an employee (the third)
/// or none (a reserve entered without a debtor).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Holder {
    None,
    Counterparty(Ref<Counterparty>),
    Employee(Ref<Employee>),
}

impl Holder {
    fn counterparty(self) -> Option<Ref<Counterparty>> {
        match self {
            Holder::Counterparty(c) => Some(c),
            Holder::Employee(_) | Holder::None => None,
        }
    }

    fn employee(self) -> Option<Ref<Employee>> {
        match self {
            Holder::Employee(e) => Some(e),
            Holder::Counterparty(_) | Holder::None => None,
        }
    }

    fn id(self) -> Option<Id> {
        match self {
            Holder::Counterparty(c) => Some(c.id()),
            Holder::Employee(e) => Some(e.id()),
            Holder::None => None,
        }
    }
}

/// A key of the reserve on 38: the debtor and the article.
type Key = (Holder, ReserveArticle);

impl ClosingStep for DoubtfulDebtsReserve {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        DoubtfulDebtsReserveStep::CODE
    }

    fn label(&self) -> &str {
        "Резерв сумнівних боргів"
    }

    fn order(&self) -> u32 {
        46
    }

    fn posts_to(&self) -> &[&str] {
        &[EXPENSE, RELEASE, RESERVE]
    }

    fn scope(&self) -> StepScope {
        StepScope::QuarterEnd
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let date = period.last_day();
        let policy = ClosingPolicy::for_org(&read, org, date)?.doubtful_debts;
        if policy.period == ReviewPeriod::Year && !period.is_year_end() {
            let mut out = StepOutcome::skipped();
            // A value stored before `policy.set` refused it: never passed over silently.
            if !engine::year_frame::category::annual_balance_only(
                &read,
                org,
                kernel::Year::of(date),
            )? {
                out.diagnostics.push(year_period_without_right());
            }
            return Ok(out);
        }
        let names = read.names();
        let chart = read.chart()?;
        let mut out = StepOutcome::default();
        // The reserve of an employee (an accountable person on 372) is kept on 38 by the employee,
        // in the third analytics of 38. A database of an older format epoch is rejected before it
        // opens (`store::FORMAT_EPOCH` 9), so a 38 without this analytics is a defect of the chart,
        // not a state of the data.
        if !chart
            .get(RESERVE)
            .is_some_and(|a| a.subconto_index(Employee::CODE) == Some(2))
        {
            return Err(Error::internal(
                "рахунок 38 без третьої аналітики «Працівники»",
            ));
        }
        let accounts = policy.account_codes();
        let target: BTreeMap<Key, Amount> = match policy.reserving_method() {
            None | Some(DoubtfulMethod::None) => {
                // A posted act is never passed over silently.
                let from = review_start(period, policy.period);
                if let Some(act) = latest_assessment(&read, org, from, date)? {
                    let total: Amount = assessed_amounts(&act)?.values().copied().sum();
                    out.diagnostics
                        .push(act_without_method(&act, total, policy.method));
                }
                if period.is_year_end() {
                    // Finds the receivables not paid within the horizon of the current receivables,
                    // counted from the balance date (НП(С)БО 10 п. 4: «протягом дванадцяти місяців
                    // з дати балансу», counted in months, not 365 days).
                    let months = engine::norms::keys::CURRENT_RECEIVABLE_MONTHS.on(&read, date)?;
                    let back = i32::try_from(months).map_err(|_| {
                        Error::internal(format!(
                            "норма current_receivable_months: {months} місяців"
                        ))
                    })?;
                    let horizon = kernel::dates::add_months(date, -back);
                    let old: Vec<_> = reserve_base(&read, org, &accounts, date)?
                        .into_iter()
                        .filter(|(r, _)| r.parts.iter().any(|p| p.since < horizon))
                        .collect();
                    if !old.is_empty() {
                        let total: Amount = old.iter().map(|(r, _)| r.balance).sum();
                        out.diagnostics.push(
                            Diagnostic::from(Notice::new(ClosingNotice::DoubtfulDebtsNotConfigured,
                                format!(
                                    "Дебіторська заборгованість {} ({}) не погашена понад рік; резерв сумнівних боргів обліковою політикою не передбачено",
                                    money(total),
                                    kernel::words::counted(
                                        old.len(),
                                        ["дебітор", "дебітори", "дебіторів"]
                                    )
                                )))
                            .cause("НП(С)БО 10 п. 7–8: поточна дебіторська заборгованість відображається за чистою реалізаційною вартістю, тобто за вирахуванням резерву сумнівних боргів"),
                        );
                    }
                }
                if out.diagnostics.is_empty() {
                    return Ok(StepOutcome::skipped_because(
                        "Резерв сумнівних боргів обліковою політикою не передбачено: метод резерву не обрано або обрано «Не створювати»",
                    ));
                }
                // A warning about a posted act is the result of the step, not a skip.
                out.skipped = !out
                    .diagnostics
                    .iter()
                    .any(|d| d.code() == ClosingNotice::DoubtfulDebtsActWithoutMethod.code());
                return Ok(out);
            }
            Some(DoubtfulMethod::Absolute) => {
                let from = review_start(period, policy.period);
                match latest_assessment(&read, org, from, date)? {
                    Some(doc) => {
                        out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::DoubtfulDebtsAssessment,
                            format!(
                                "Резерв визначено за актом оцінки сумнівної заборгованості № {} від {}",
                                doc.number,
                                kernel::format_date_ua(doc.date)
                            ))));
                        assessed_amounts(&doc)?
                            .into_iter()
                            .map(|((cp, article), v)| ((Holder::Counterparty(cp), article), v))
                            .collect()
                    }
                    None => {
                        out.diagnostics.push(
                            Diagnostic::from(Notice::new(ClosingNotice::DoubtfulDebtsAssessmentMissing,
                                format!(
                                    "Резерв сумнівних боргів на {} не переглянуто: немає проведеного акта оцінки сумнівної дебіторської заборгованості з {}",
                                    kernel::format_date_ua(date),
                                    kernel::format_date_ua(from)
                                )))
                            .cause("Облікова політика встановлює метод абсолютної суми сумнівної заборгованості (НП(С)БО 10 п. 8): суму оцінює комісія за кожним дебітором"),
                        );
                        out.skipped = true;
                        return Ok(out);
                    }
                }
            }
            Some(DoubtfulMethod::Aging) => {
                let mut t: BTreeMap<Key, Amount> = BTreeMap::new();
                // Debtors the reserve cannot name: (name, doubtful part).
                let mut others: BTreeMap<String, Amount> = BTreeMap::new();
                // Maps each account to the doubtful part of its receivables without a debtor (blank
                // analytics).
                let mut without: BTreeMap<String, Amount> = BTreeMap::new();
                let opened = opening_date(&read, org, date)?;
                // The deadlines of the advance reports come from the money module.
                let deadlines = report_deadlines(&read, org, date)?;
                for (r, article) in reserve_base(&read, org, &accounts, date)? {
                    // Each part takes the coefficient of its group, and the sum of a debtor is
                    // rounded to the kopeck once (НП(С)БО 10 п. 8).
                    let employee = match r.debtor {
                        Debtor::Employee(e) => Some(e.id()),
                        Debtor::Counterparty(_) | Debtor::Other { .. } | Debtor::None => None,
                    };
                    let reserve: Exact = r
                        .parts
                        .iter()
                        .map(|p| {
                            let days = match employee {
                                Some(e) => overdue_days(
                                    p.since,
                                    date,
                                    opened,
                                    deadlines.get(&(e, p.since)).copied(),
                                ),
                                None => p.days,
                            };
                            p.amount.exact() * policy.rate_for(days)
                        })
                        .sum();
                    let reserve = reserve.round(Rounding::Kopeck);
                    match &r.debtor {
                        Debtor::Counterparty(cp) => {
                            *t.entry((Holder::Counterparty(*cp), article)).or_default() += reserve;
                        }
                        // The reserve of an accountable person is recorded under the employee.
                        Debtor::Employee(e) => {
                            *t.entry((Holder::Employee(*e), article)).or_default() += reserve;
                        }
                        // Another kind of analytics: 38 has no place for that debtor.
                        Debtor::Other { .. } => {
                            *others.entry(debtor_name(&names, &r)).or_default() += reserve;
                        }
                        // A receivable without its debtor (the analytics left blank) is named in a
                        // warning, not silently left out.
                        Debtor::None => {
                            *without.entry(r.account.clone()).or_default() += reserve;
                        }
                    }
                }
                others.retain(|_, v| v.is_positive());
                if !others.is_empty() {
                    out.diagnostics.push(not_counterparty(&others));
                }
                without.retain(|_, v| v.is_positive());
                if !without.is_empty() {
                    out.diagnostics.push(without_debtor(&without));
                }
                t.retain(|_, v| !v.is_zero());
                t
            }
        };

        // 38 keeps the article when the chart of the database has it (the second analytics); a
        // database whose 38 had entries before the article was added keeps one article for all.
        let by_article = chart
            .get(RESERVE)
            .is_some_and(|a| a.subconto_index(RECEIVABLE_ITEM) == Some(1));
        let mut items: BTreeMap<ReserveArticle, Ref<ReceivableItem>> = BTreeMap::new();
        if by_article {
            for article in ReserveArticle::ALL {
                if let Some(i) = read.catalog_by_code(RECEIVABLE_ITEM, article.code())? {
                    items.insert(article, Ref::new(i.id));
                }
            }
        }
        let article_of = |id: Option<&str>| -> Result<ReserveArticle> {
            let id = engine::stored_id(
                id,
                "аналітика «Стаття дебіторської заборгованості» рахунку 38",
            )?;
            Ok(id
                .and_then(|id| items.iter().find(|(_, r)| r.id() == id).map(|(a, _)| *a))
                // saturate: blank: shown in the line of `trade` by every edition
                .unwrap_or(ReserveArticle::Trade))
        };
        let kept = |a: ReserveArticle| if by_article { a } else { ReserveArticle::Trade };

        // Reserve already on 38 by debtor and article (credit balance).
        let mut current: BTreeMap<Key, Amount> = BTreeMap::new();
        if read.account(RESERVE)?.is_some() {
            for row in read.account_balance(
                org,
                &AccountQuery::new(RESERVE).by_subconto(3),
                end_of(period),
            )? {
                let holder = match (
                    debtor(row.sub[2].as_deref())?,
                    debtor(row.sub[0].as_deref())?,
                ) {
                    (Some(e), _) => Holder::Employee(Ref::new(e.id())),
                    (None, Some(cp)) => Holder::Counterparty(cp),
                    (None, None) => Holder::None,
                };
                let article = kept(article_of(row.sub[1].as_deref())?);
                *current.entry((holder, article)).or_default() -= row.net();
            }
        }
        // While the policy covers debtors that 38 cannot name (a sub-account of the user with
        // another analytics), the reserve without a debtor is the accountant's reserve for them
        // (the step does not reserve them) and stays unchanged. Otherwise the step moves it to the
        // employees it reserves (below) and releases the rest, which belongs to no debtor of the
        // policy.
        if covers_other_debtors(&chart, &accounts) {
            let without: Amount = current
                .iter()
                .filter(|((h, _), _)| *h == Holder::None)
                .map(|(_, v)| *v)
                .sum();
            current.retain(|(h, _), _| *h != Holder::None);
            if !without.is_zero() {
                out.diagnostics.push(
                    Diagnostic::from(Notice::new(ClosingNotice::DoubtfulDebtsKeptWithoutDebtor,
                        format!(
                            "Резерв сумнівних боргів без контрагента {} (рахунок 38) крок не змінює",
                            money(without)
                        )))
                    .cause("Облікова політика називає рахунки резерву, дебітор яких не контрагент (рахунок 372 — працівник): резерв на таку заборгованість бухгалтер нараховує й зменшує ручною операцією без контрагента"),
                );
            }
        }
        let mut need: BTreeMap<Holder, BTreeMap<ReserveArticle, Amount>> = BTreeMap::new();
        for ((h, article), v) in &target {
            *need
                .entry(*h)
                .or_default()
                .entry(kept(*article))
                .or_default() += *v;
        }
        let mut have: BTreeMap<Holder, BTreeMap<ReserveArticle, Amount>> = BTreeMap::new();
        for ((h, article), v) in &current {
            *have.entry(*h).or_default().entry(*article).or_default() += *v;
        }
        let item = |a: ReserveArticle| items.get(&a).copied();
        // A reserve kept without a debtor (entered by hand before the reserve by employee) first
        // moves to the employees that the step reserves, article by article (Дт 38 [—] Кт 38
        // [працівник]). НП(С)БО 10 п. 8 sets the balance of the reserve, so the part already there
        // is neither released to income nor charged again.
        if let Some(mut spare) = have.remove(&Holder::None) {
            for (h, wants) in &need {
                let Some(emp) = h.employee() else {
                    continue;
                };
                let who = names.get(&emp.id().to_string());
                for (article, wanted) in wants {
                    // saturate: an employee without a reserve on 38 yet has none
                    let got = have
                        .get(h)
                        // saturate: no reserve on the debtor yet — zero
                        .map_or(Amount::ZERO, |m| reserve_in(m, *article));
                    let free = reserve_in(&spare, *article);
                    let take = (*wanted - got).min_of(free);
                    if !take.is_positive() {
                        continue;
                    }
                    out.movements.entry(
                        acc::entry(
                            acc::DOUBTFUL_DEBTS_PROVISION.with((None, item(*article), None)),
                            acc::DOUBTFUL_DEBTS_PROVISION.with((None, item(*article), Some(emp))),
                            take,
                        )
                        .content(format!(
                            "Резерв сумнівних боргів без дебітора — за працівником: {who}"
                        )),
                    );
                    *have.entry(*h).or_default().entry(*article).or_default() += take;
                    *spare.entry(*article).or_default() -= take;
                }
            }
            spare.retain(|_, v| !v.is_zero());
            if !spare.is_empty() {
                have.insert(Holder::None, spare);
            }
        }
        let debtors: BTreeSet<Holder> = need.keys().chain(have.keys()).copied().collect();
        let (expense, income) = (expense_item(&read)?, income_item(&read)?);
        let empty = BTreeMap::new();
        let (mut created, mut released) = (Amount::ZERO, Amount::ZERO);
        for h in debtors {
            let who = names.opt(h.id().map(|i| i.to_string()).as_deref());
            let (cp, emp) = (h.counterparty(), h.employee());
            let moves = reserve_moves(
                // saturate: nothing needed for the debtor — no reserve
                need.get(&h).unwrap_or(&empty),
                // saturate: nothing kept for the debtor means no reserve yet
                have.get(&h).unwrap_or(&empty),
            );
            for m in moves {
                match m {
                    ReserveMove::Create(a, amount) => {
                        created += amount;
                        out.movements.entry(
                            acc::entry(
                                acc::BAD_DEBTS.with(expense),
                                acc::DOUBTFUL_DEBTS_PROVISION.with((cp, item(a), emp)),
                                amount,
                            )
                            .content(format!("Нарахування резерву сумнівних боргів: {who}")),
                        );
                    }
                    ReserveMove::Release(a, amount) => {
                        released += amount;
                        out.movements.entry(
                            acc::entry(
                                acc::DOUBTFUL_DEBTS_PROVISION.with((cp, item(a), emp)),
                                acc::OTHER_OPERATING_INCOME_ITEMS.with(income),
                                amount,
                            )
                            .content(format!("Зменшення резерву сумнівних боргів: {who}")),
                        );
                    }
                    ReserveMove::Reclass { from, to, amount } => {
                        out.movements.entry(
                            acc::entry(
                                acc::DOUBTFUL_DEBTS_PROVISION.with((cp, item(from), emp)),
                                acc::DOUBTFUL_DEBTS_PROVISION.with((cp, item(to), emp)),
                                amount,
                            )
                            .content(format!(
                                "Резерв сумнівних боргів за статтею «{}» замість «{}»: {who}",
                                to.label(),
                                from.label()
                            )),
                        );
                    }
                }
            }
        }
        let total_need: Amount = target.values().copied().sum();
        out.diagnostics.push(Diagnostic::from(Notice::new(
            ClosingNotice::DoubtfulDebtsReserved,
            format!(
                "Резерв сумнівних боргів на кінець {}: {} (нараховано {}, зменшено {})",
                period_title(period).to_lowercase(),
                money(total_need),
                money(created),
                money(released)
            ),
        )));
        if out.movements.is_empty() {
            out.skipped = true;
        }
        Ok(out)
    }
}

/// The expense item of the reserve (seeded by the module).
fn expense_item(read: &ReadCtx<'_>) -> Result<Option<Ref<ExpenseItem>>> {
    Ok(read
        .catalog_by_code(ExpenseItem::CODE, EXPENSE_ITEM)?
        .map(|i| Ref::new(i.id)))
}

/// The income item of the release (seeded by the module).
fn income_item(read: &ReadCtx<'_>) -> Result<Option<Ref<IncomeItem>>> {
    Ok(read
        .catalog_by_code(IncomeItem::CODE, INCOME_ITEM)?
        .map(|i| Ref::new(i.id)))
}

/// The aged receivables of the accounts of the policy that are a base of the reserve, with their
/// article. A group (37) gives its sub-accounts; 371 (advances paid, not a financial asset, НП(С)БО
/// 10 п. 7) is left out.
pub(crate) fn reserve_base(
    read: &ReadCtx<'_>,
    org: &Id,
    accounts: &[String],
    date: Date,
) -> Result<Vec<(Receivable, ReserveArticle)>> {
    // The budget money owed to the employer through a body of the Pension Fund (the Chornobyl
    // leave, Дт 377 [орган ПФУ] Кт 718) arises from the law (ст. 63 Закону № 796-XII), not from a
    // contract, so it is not a financial asset, like 378 (НП(С)БО 10 п. 7, НП(С)БО 13 п. 4).
    let pfu = read.catalog_by_code("counterparty", "pfu")?.map(|c| c.id);
    Ok(aged_receivables(read, org, accounts, date)?
        .into_iter()
        .filter(|r| {
            !(r.account.starts_with(engine::acc::OTHER_DEBTORS.code())
                && matches!(&r.debtor, Debtor::Counterparty(cp) if Some(cp.id()) == pfu))
        })
        .filter_map(|r| {
            let article = ReserveArticle::of(&r.account).ok()?;
            Some((r, article))
        })
        .collect())
}

/// Whether the accounts of the policy cover receivables whose debtor 38 cannot name: neither a
/// counterparty nor an employee (a sub-account of the user with another analytics or none). The
/// step does not reserve them, so the accountant does, without a debtor.
fn covers_other_debtors(chart: &engine::accounts::Chart, accounts: &[String]) -> bool {
    accounts.iter().any(|a| {
        chart.leaves(a).iter().any(|leaf| {
            ReserveArticle::of(&leaf.code).is_ok()
                && !matches!(
                    leaf.subconto.first().map(String::as_str),
                    Some(Counterparty::CODE | Employee::CODE)
                )
        })
    })
}

/// The name of the debtor of a receivable, with its account.
fn debtor_name(names: &engine::catalog::Names<'_>, r: &Receivable) -> String {
    let id = r.debtor.id().map(|i| i.to_string());
    format!("{} (рахунок {})", names.opt(id.as_deref()), r.account)
}

/// The warning about the receivables of debtors that the reserve cannot name: a sub-account of the
/// user whose analytics is neither a counterparty nor an employee. The step tells the accountant
/// how to reserve them by hand, and it keeps such a reserve without a debtor.
fn not_counterparty(others: &BTreeMap<String, Amount>) -> Diagnostic {
    let total: Amount = others.values().copied().sum();
    let list = others
        .iter()
        .map(|(who, a)| format!("{who} — {}", money(*a)))
        .collect::<Vec<_>>()
        .join("; ");
    Diagnostic::from(Notice::new(ClosingNotice::DoubtfulDebtsNotCounterparty,
        format!(
            "Сумнівну частину заборгованості дебіторів, які не є контрагентами, {} до резерву сумнівних боргів не включено: {list}",
            money(total)
        )))
    .cause("Рахунок 38 ведеться за контрагентами й працівниками, а дебітора цих рахунків названо іншою аналітикою: резерв на таку заборгованість (НП(С)БО 10 п. 7–8) крок не нараховує. Нарахуйте його ручною операцією Дт 944 Кт 38 без контрагента — крок такий резерв не змінює")
}

/// The warning about the receivables without a debtor: entries whose analytics was left blank (it
/// is optional on 34 «Короткострокові векселі одержані»). The coefficient of doubtfulness applies
/// to the whole balance of a group (НП(С)БО 10 п. 8 names no debtor for it; only the absolute sum
/// rests on «аналізу платоспроможності окремих дебіторів»), so by the norm such a receivable is in
/// the base of the reserve. The step keeps the reserve on 38 by debtor, and on an account kept by
/// counterparty it releases a reserve without a debtor, so it reserves nothing for these
/// receivables. It says so, with the account and the doubtful part, instead of silently leaving
/// them out. Whether the step reserves them without a debtor is an open question of the
/// methodology.
fn without_debtor(by_account: &BTreeMap<String, Amount>) -> Diagnostic {
    let total: Amount = by_account.values().copied().sum();
    let list = by_account
        .iter()
        .map(|(account, a)| format!("рахунок {account} — {}", money(*a)))
        .collect::<Vec<_>>()
        .join("; ");
    Diagnostic::from(Notice::new(
        ClosingNotice::DoubtfulDebtsWithoutDebtor,
        format!(
            "Сумнівну частину заборгованості без дебітора {} до резерву сумнівних боргів не включено: {list}",
            money(total)
        ),
    ))
    .cause("У проводках на ці рахунки аналітику дебітора не заповнено (на рахунку 34 «Короткострокові векселі одержані» вона необов'язкова), а крок закриття веде резерв сумнівних боргів на рахунку 38 за дебітором. За методом коефіцієнта сумнівності резерв визначають на всю заборгованість групи за строком непогашення (НП(С)БО 10 п. 8), тож без дебітора резерв занижено на цю суму")
}

/// The date of the opening balances of the organization (the first posted «Введення залишків»): the
/// overdue term of an accountable sum entered with the balances counts from that day («для вступних
/// залишків — від дати введення»).
fn opening_date(read: &ReadCtx<'_>, org: &Id, to: Date) -> Result<Option<Date>> {
    Ok(
        crate::documents::common::posted(read, org, "opening_balance", to)?
            .iter()
            .map(|d| d.date)
            .min(),
    )
}

/// The deadlines of the advance reports of `org` by employee and day of issue (the port
/// `engine::ports::AccountableDeadlines` of the money module; empty without it). For advances
/// issued on the same day, the latest deadline counts.
fn report_deadlines(read: &ReadCtx<'_>, org: &Id, to: Date) -> Result<BTreeMap<(Id, Date), Date>> {
    let mut out: BTreeMap<(Id, Date), Date> = BTreeMap::new();
    if let Some(port) = read.port::<dyn engine::ports::AccountableDeadlines>() {
        for d in port.deadlines(read, org, to)? {
            let e = out.entry((d.employee, d.issued)).or_insert(d.deadline);
            *e = (*e).max(d.deadline);
        }
    }
    Ok(out)
}

/// The days that an accountable sum issued on `since` is overdue on `date` (the accepted method).
/// They count from the day after the term of the advance report, the `deadline` of the money module
/// (ПКУ пп. 170.9.3, 170.9.4 в ред. Закону № 2888-IX, з 01.04.2023: «до закінчення місяця,
/// наступного за місяцем, у якому платник податку завершує таке відрядження / виконання окремої
/// цивільно-правової дії»; the end of a trip is the one in the report that covers the advance, and
/// the end of an action is the 2nd working day of the cash for the economic needs; before
/// 01.04.2023 the term counts banking days, пп. 170.9.2). For a sum entered with the opening
/// balances, they count from the date of the balances. Without a deadline (no money module, or a
/// debit that is not an advance of the register), the term is the end of the month after the month
/// of the issue.
fn overdue_days(since: Date, date: Date, opened: Option<Date>, deadline: Option<Date>) -> i64 {
    let from = if opened == Some(since) {
        since
    } else {
        deadline.unwrap_or_else(|| Period::of(since).next().last_day())
    };
    (date - from).num_days().max(0)
}

/// The reserve of an article in a map of a debtor.
fn reserve_in(m: &BTreeMap<ReserveArticle, Amount>, article: ReserveArticle) -> Amount {
    // saturate: an article without a reserve has none — zero, not a missing value
    m.get(&article).copied().unwrap_or(Amount::ZERO)
}

/// The debtor of a stored subconto (`None` if blank). A text that is not an id means a damaged
/// database and gives an error that names it ([`engine::stored_id`]).
fn debtor(id: Option<&str>) -> Result<Option<Ref<Counterparty>>> {
    Ok(engine::stored_id(id, "аналітика «Дебітор» рахунку 38")?.map(Ref::new))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewed_period_starts_with_the_quarter_or_the_year() {
        let p = |s: &str| -> Period { s.parse().unwrap() };
        let d = |s: &str| kernel::parse_date(s).unwrap();
        assert_eq!(
            review_start(p("2026-06"), ReviewPeriod::Quarter),
            d("2026-04-01")
        );
        assert_eq!(
            review_start(p("2026-12"), ReviewPeriod::Year),
            d("2026-01-01")
        );
        assert_eq!(
            review_start(p("2026-03"), ReviewPeriod::Quarter),
            d("2026-01-01")
        );
    }
}
