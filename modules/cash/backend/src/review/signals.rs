//! The «Потребує уваги» indicators of «Банк і каса» (plan «Робоче місце ділянки»). Each counts with
//! the same function as the rule of the books or the report it stands for, so the rule lives in one
//! place for the indicator, the closing and the report:
//!
//! * **«Залишок у касі понад ліміт»**: the rule `cash.desk_limit`
//!   ([`crate::rules::desk_limit::excesses`]) computed live. The rule records its findings only at
//!   the closing of a month (`Gate::Close`), so in the middle of the month nothing is recorded, and
//!   the indicator counts the days of the open months itself, up to yesterday, because the balance
//!   at the end of today is not final. A day of a receipt is counted once the next working day of
//!   the bank has passed, since until then the excess may still be handed in (п. 54 розд. V
//!   Положення НБУ № 148). A FOP has no cash limit (п. 14 абз. 3 розд. II), so the indicator is not
//!   shown to it.
//! * **«Підзвітні суми без звіту»**: the advances without a report, by their deadline under ПКУ
//!   пп. 170.9.3 ([`crate::queries::accountable::unreported`], the deadlines of the rule
//!   `cash.accountable_overdue_is_income`); the report `cash.accountable_unreported` shows the same
//!   rows. An overdue advance stays while it is owed: it is an error until the closing of the month
//!   after the deadline records the income, and a warning after that (КЗпП ст. 127, п. 19 розд. II
//!   Положення НБУ № 148).
//! * **«Курс валюти не введено»**: the currencies in circulation without today's NBU rate
//!   ([`crate::queries::rates::rates_not_entered`], with the freshness test of the rule
//!   `engine.rate_for_currency_operation`: temporary, a record not older than the previous working
//!   day).
//!
//! The tone and the date follow the catalog: overdue is `ERROR`; within the horizon of the panel,
//! or a fact to act on, is `WARNING`; the work of the area is `INFO`.

use std::collections::BTreeMap;

use engine::Severity;
use engine::access::{Perm, ProcAction};
use engine::invariants::Area;
use engine::platform::api::target::{Settings, Target};
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::Section;

use crate::queries::accountable::unreported;
use crate::queries::rates::rates_not_entered;
use crate::reports::ACCOUNTABLE_UNREPORTED;
use crate::rules::desk_limit::excesses;
use crate::setup::norms::{ISSUE_DAYS, REPORT_BANKING_DAYS, REPORT_MONTHS, SALARY_CASH_DAYS};

/// The code of «Залишок у касі понад ліміт».
pub const DESK_OVER_LIMIT: &str = "cash.desk_over_limit";
/// The code of «Підзвітні суми без звіту».
pub const ACCOUNTABLE_UNREPORTED_SIGNAL: &str = "cash.accountable_unreported";
/// The code of «Курс валюти не введено».
pub const RATES_NOT_ENTERED: &str = "cash.rates_not_entered";

const CASH_BOOK: &str = "cash.book";
const RATES_SCREEN: &str = "cash.rates";

const DESK_SUBJECTS: &[Perm] = &[Perm::report(CASH_BOOK)];
const ACCOUNTABLE_SUBJECTS: &[Perm] = &[Perm::report(ACCOUNTABLE_UNREPORTED)];
const RATES_SUBJECTS: &[Perm] = &[Perm::processor(RATES_SCREEN, ProcAction::View)];

/// The norms the cash limit reads (the salary cash of п. 18 розд. II Положення НБУ № 148).
const DESK_NORMS: &[engine::norms::NormDef] = &[SALARY_CASH_DAYS.def()];
/// The norms the deadlines of the advances read.
const ACCOUNTABLE_NORMS: &[engine::norms::NormDef] = &[
    ISSUE_DAYS.def(),
    REPORT_MONTHS.def(),
    REPORT_BANKING_DAYS.def(),
];

/// The link to a report of the area built with `params`: the tile and the report read the same rows
/// on the same day.
fn report(code: &str, params: &[(&str, Value)]) -> Target {
    Target::Report {
        code: code.to_string(),
        params: Some(
            params
                .iter()
                .map(|(k, v)| ((*k).to_string(), v.clone()))
                .collect(),
        ),
        run: true,
    }
}

/// Returns a line count as it is (it cannot exceed `u32::MAX`).
fn count_of(n: usize) -> u32 {
    // saturate: a count of desks or advances never reaches u32::MAX; the badge shows a number
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// «Залишок у касі понад ліміт».
struct DeskOverLimit;

/// The days of one desk over its limit.
struct DeskDays {
    name: String,
    days: Vec<Date>,
    largest: Amount,
}

impl SignalSource for DeskOverLimit {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            DESK_OVER_LIMIT,
            "Залишок у касі понад ліміт",
            "Каси в гривні й дні незакритих місяців (до вчора), на кінець яких залишок готівки \
             перевищив ліміт каси; без ліміту в картці ліміт вважається нульовим (Положення НБУ \
             № 148 розд. V п. 53). Готівку на виплати з оплати праці не враховано 5 робочих днів \
             (розд. II п. 18); день надходження не понадлімітний, якщо суму понад ліміт здано в \
             банк чи видано на потреби підприємства наступного робочого дня банку (розд. V п. 54), \
             і рахується, лише коли цей день минув. Після закриття місяця ті самі дні показує крок \
             закриття «Контроль банку і каси»",
            DESK_SUBJECTS,
        )
        .task("Перевірити ліміт каси")
        .place(Section::Cash, 20)
        // «Банкам і фізичним особам-підприємцям ліміт каси … не встановлюються» (п. 14 абз. 3
        // розд. II Положення НБУ № 148)
        .visible(Visibility::legal_entity())
        .today()
        .norms(DESK_NORMS)
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let today = scope.today;
        let org = scope.org;
        // The days up to yesterday: the balance at the end of today is not final.
        let to = kernel::dates::prev_day(today);
        let closed = engine::closing::recorded_closed_months(&read, &org)?;
        // Counts from the first open month of the accounting in the program; if the accounting has
        // no start, from the first movement of a desk.
        let from = match engine::closing::accounting_start(&read, &org)? {
            Some(start) => {
                let mut p = Period::of(start);
                while closed.contains(&p) && p.last_day() < to {
                    p = p.next();
                }
                Some(p.first_day().max(start))
            }
            None => None,
        };
        let empty = || {
            SignalValue::new(
                0,
                "",
                Severity::Warning,
                report(CASH_BOOK, &[("from", json!(today)), ("to", json!(today))]),
            )
        };
        if from.is_some_and(|f| f > to) {
            return Ok(empty());
        }
        let area = Area {
            org: Some(org),
            from,
            to: Some(to),
        };
        let found = excesses(ctx.check(), &org, &area)?;
        let Ok(by_day) = found.as_ref() else {
            return Ok(empty());
        };
        let mut desks: BTreeMap<Id, DeskDays> = BTreeMap::new();
        for (day, list) in by_day {
            // A closed month: its findings are recorded and shown by the closing step.
            if closed.contains(&Period::of(*day)) {
                continue;
            }
            for e in list {
                // Skips a day in the window of a receipt while the bank's next working day has not
                // passed: the excess may still be handed in (п. 54 розд. V).
                if e.deposit_by.is_some_and(|by| by.date() >= today) {
                    continue;
                }
                let d = desks.entry(e.desk).or_insert_with(|| DeskDays {
                    name: e.name.clone(),
                    days: Vec::new(),
                    largest: Amount::ZERO,
                });
                d.days.push(*day);
                d.largest = d.largest.max_of(e.counted - e.limit);
            }
        }
        // The link opens the cash book of the desk that has the earliest day.
        let Some((desk, first, last)) = desks
            .iter()
            .filter_map(|(id, d)| Some((*id, *d.days.first()?, *d.days.last()?)))
            .min_by_key(|(_, f, _)| *f)
        else {
            return Ok(empty());
        };
        let days: usize = desks.values().map(|d| d.days.len()).sum();
        let largest = desks
            .values()
            .map(|d| d.largest)
            .fold(Amount::ZERO, Amount::max_of);
        let who = match desks.values().next() {
            Some(d) if desks.len() == 1 => format!("Каса «{}»", d.name),
            _ => format!(
                "{} {}",
                desks.len(),
                kernel::words::plural(desks.len(), ["каса", "каси", "кас"])
            ),
        };
        let text = format!(
            "{who}: {days} {} понад ліміт з {}, найбільше перевищення — {}",
            kernel::words::plural(days, ["день", "дні", "днів"]),
            kernel::format_date_ua(first),
            engine::format::money(largest)
        );
        Ok(SignalValue::new(
            count_of(desks.len()),
            text,
            Severity::Warning,
            report(
                CASH_BOOK,
                &[
                    ("cashDesk", json!(desk)),
                    ("from", json!(first)),
                    ("to", json!(last)),
                ],
            ),
        )
        .date(first))
    }
}

/// «Підзвітні суми без звіту».
struct AccountableUnreported;

impl SignalSource for AccountableUnreported {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            ACCOUNTABLE_UNREPORTED_SIGNAL,
            "Підзвітні суми без звіту",
            "Аванси підзвітним особам, не покриті авансовим звітом чи поверненням залишку, з \
             граничним строком: до кінця місяця, наступного за місяцем завершення відрядження чи \
             дії під звіт (ПКУ пп. 170.9.3, 170.9.4); аванс на господарські потреби вважається \
             використаним в останній день строку видачі — 2-й робочий день, уключаючи день видачі \
             (Положення НБУ № 148 розд. II п. 19). Строк у горизонті панелі — попередження; після \
             строку — прострочення: не покрита сума — дохід особи (ПКУ пп. 164.2.11). Аванс видно, \
             доки його не покрито: після закриття місяця, на який припадає перший день після строку, знахідку \
             записано в закритті, а борг особи лишається попередженням (утримання із зарплати — \
             КЗпП ст. 127; нова видача під звіт — після звіту, розд. II п. 19 Положення)",
            ACCOUNTABLE_SUBJECTS,
        )
        .task("Отримати авансові звіти")
        .place(Section::Cash, 30)
        .today()
        .norms(ACCOUNTABLE_NORMS)
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let today = scope.today;
        let rows = unreported(&read, &scope.org, today)?;
        let horizon = kernel::dates::add_days(today, scope.horizon_days);
        // The rows are ordered by deadline, so the first overdue one is the oldest and the first
        // one still within its term is the nearest.
        let overdue: Vec<Date> = rows
            .iter()
            .filter(|r| r.overdue)
            .map(|r| r.deadline)
            .collect();
        // Overdue advances the closing of the month after the deadline has already recorded.
        let recorded = rows.iter().filter(|r| r.recorded.is_some()).count();
        let nearest = rows.iter().find(|r| !r.overdue).map(|r| r.deadline);
        let in_term = rows.len() - overdue.len();
        let amount = rows.iter().fold(Amount::ZERO, |a, r| a + r.uncovered);
        // An income not yet recorded by a closing is an error. If only recorded ones are left and
        // still owed, it is a warning: the debt is to be collected, and the income is already in
        // the closing.
        let severity = if overdue.len() > recorded {
            Severity::Error
        } else if !overdue.is_empty() || nearest.is_some_and(|d| d <= horizon) {
            Severity::Warning
        } else {
            Severity::Info
        };
        let mut parts = Vec::new();
        match (overdue.first(), nearest) {
            (Some(oldest), _) => {
                let mut part = format!(
                    "Прострочено — {}, найдавніший строк — {}: не покрита сума — дохід особи (пп. \
                     164.2.11 ПКУ)",
                    overdue.len(),
                    kernel::format_date_ua(*oldest)
                );
                if recorded > 0 {
                    part.push_str(&format!(", у закритті місяця вже записано — {recorded}"));
                }
                parts.push(part);
                if let Some(d) = nearest {
                    parts.push(format!(
                        "у строк — {in_term}, найближчий строк — {}",
                        kernel::format_date_ua(d)
                    ));
                }
            }
            (None, Some(d)) => parts.push(format!(
                "Найближчий строк звіту — {}",
                kernel::format_date_ua(d)
            )),
            (None, None) => {}
        }
        if !rows.is_empty() {
            parts.push(format!("на суму {}", engine::format::money(amount)));
        }
        let mut v = SignalValue::new(
            count_of(rows.len()),
            parts.join("; "),
            severity,
            report(ACCOUNTABLE_UNREPORTED, &[("date", json!(today))]),
        );
        if !rows.is_empty() {
            v = v.amount(amount).overdue(count_of(overdue.len()));
        }
        if let Some(d) = overdue.first().copied().or(nearest) {
            v = v.date(d);
        }
        Ok(v)
    }
}

/// «Курс валюти не введено».
struct RatesNotEntered;

impl SignalSource for RatesNotEntered {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            RATES_NOT_ENTERED,
            "Курс валюти не введено",
            "Валюти, у яких на банківському рахунку чи в касі є залишок або є документ банку й \
             каси з датою сьогодні, а курсу на сьогодні не введено: останній запис курсу старший \
             за попередній робочий день (так програма рахує тимчасово, правило уточнюється; за нормою в \
             робочий день діє курс, установлений напередодні, — запис з датою цього дня) або \
             курсу немає. \
             Валютну операцію оцінюють за курсом НБУ на дату операції (НП(С)БО 21 п. 5)",
            RATES_SUBJECTS,
        )
        .task("Ввести курс валюти")
        .place(Section::Cash, 40)
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let list = rates_not_entered(&read, &scope.org, scope.today)?;
        let text = list
            .iter()
            .map(|r| match r.last {
                Some(d) => format!(
                    "{} — останній курс від {}",
                    r.currency,
                    kernel::format_date_ua(d)
                ),
                None => format!("{} — курсу немає", r.currency),
            })
            .collect::<Vec<_>>()
            .join("; ");
        let currency = match list.as_slice() {
            [one] => Some(one.currency.clone()),
            _ => None,
        };
        Ok(SignalValue::new(
            count_of(list.len()),
            text,
            Severity::Warning,
            Target::Settings(Settings::Rates { currency }),
        ))
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.signals(DeskOverLimit);
    m.signals(AccountableUnreported);
    m.signals(RatesNotEntered);
}
