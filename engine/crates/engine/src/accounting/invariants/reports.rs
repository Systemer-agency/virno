//! Rules that the ledger reports agree with each other. They run the reports the accountant sees
//! (the trial balance, the account card, the journal-order of Наказ № 356) rather than computing
//! their own sums, so a defect in a report shows up:
//!
//! * `engine.trial_balance_chain`: the trial balance of the area and of its two parts (the head up
//!   to the start of the last month, and the last month): on every row the closing balance is the
//!   opening balance plus the turnovers; the closing balance of the head is the opening balance of
//!   the last month; the turnovers of the parts add up to those of the area, the opening balance of
//!   the area is that of the head and its closing balance that of the last month (наказ № 356
//!   п. 13, 14: обороти й сальдо регістрів синтетичного обліку перевіряються підрахунком). Two
//!   parts prove the chain at any boundary at the cost of three reports, however long the area is;
//! * `engine.ledger_reports_consistent`: over the area, the trial balance by subconto has the same
//!   turnovers and balances of every account as the trial balance, and the journal-order of every
//!   synthetic account (built by the same builder as the registers of Наказ № 356) has those of its
//!   row; the account card of every synthetic account (it lists every entry, so it is run for the
//!   last month of the area) has the turnovers and the balances of its row in the trial balance of
//!   that month (наказ № 356 п. 7: регістри аналітичного й синтетичного обліку тотожні; п. 13, 14).
//!   The card shows one collapsed balance, so only its net is compared.
//!
//! **Two modes**. The journal-order of Наказ № 356 has every turnover, including the internal
//! turnovers of an allocation (Дт 23 Кт 23), so it is compared with the reports run with «Показати
//! внутрішні обороти розподілу». The accountant runs them without that flag: the trial balance
//! leaves the internal turnovers out of an account by the fold and out of a detail row by the
//! pairs, and the card and «Аналіз рахунку» leave them out by the entries, three readings that must
//! agree. So the chain is checked in both modes, and in the mode without the flag the trial balance
//! by subconto, the card and «Аналіз рахунку» of every synthetic account are compared with the
//! trial balance by account (the same values, with the internal turnovers left out in the same
//! way).

use serde::Serialize;

use super::links::value;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use chrono::NaiveDate;
use kernel::{Amount, Id, Period};
use serde_json::{Value, json};

use super::SINCE_WAVE8;
use crate::accounting::reports::{BalanceMode, JournalSpec, SideCols, build_journal};
use crate::error::Result;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use crate::platform::report::{ReportResult, std_params};

/// The version of Наказ № 356 that the rules were checked against.
const R356: kernel::trace::Redaction = (2023, 11, 6);

/// The six values of a trial balance row: opening Дт / Кт, turnovers Дт / Кт, closing Дт / Кт.
type Saldo = [Amount; 6];
const KEYS: [&str; 6] = ["openDr", "openCr", "turnDr", "turnCr", "closeDr", "closeCr"];

fn net(s: &Saldo, open: bool) -> Amount {
    if open { s[0] - s[1] } else { s[4] - s[5] }
}

/// The account rows of a trial balance (every level: synthetic accounts, sub-accounts, leaves; not
/// the subconto rows).
fn rows_of(r: &ReportResult) -> BTreeMap<String, Saldo> {
    let mut out = BTreeMap::new();
    for row in r.all_rows() {
        let account = row
            .cells
            .get("account")
            .and_then(Value::as_str)
            // saturate: a report without rows has none to compare
            .unwrap_or_default();
        if account.is_empty() {
            continue;
        }
        out.insert(account.to_string(), KEYS.map(|k| row.amount_of(k)));
    }
    out
}

/// The trial balance of `org` for `from..=to` (with `bySubconto` levels), run as the accountant
/// runs it. With `internal`, it includes the internal turnovers of an allocation («Показати
/// внутрішні обороти розподілу»: the registers agree in their full turnovers, since a journal-order
/// holds every entry, Наказ Мінфіну № 356 п. 7, 13, 14); without it, they are left out, which is
/// the default mode of the reports.
fn trial_balance(
    ctx: &CheckCtx<'_>,
    org: &Id,
    (from, to): (NaiveDate, NaiveDate),
    by_subconto: u8,
    internal: bool,
) -> Result<ReportResult> {
    ctx.read.app().report("trial_balance")?.run(
        &ctx.read,
        &std_params(
            org,
            from,
            to,
            json!({"bySubconto": by_subconto, "showInternal": internal}),
        ),
    )
}

/// The two modes of the reports: with the internal turnovers of an allocation and without them,
/// with the words a finding names the mode by.
const MODES: [(bool, &str); 2] = [(true, ""), (false, " (без внутрішніх оборотів розподілу)")];

/// The rows of a trial balance by account.
type Rows = BTreeMap<String, Saldo>;

/// The trial balances of a check by (organization, from, to, with the internal turnovers).
type TrialBalances = RefCell<HashMap<(Id, NaiveDate, NaiveDate, bool), Rc<Rows>>>;

/// The trial balance rows of the area, shared by both rules in a check run (the report runs once
/// for every period and mode, and the rows are kept as they are, without a round trip through
/// JSON).
fn area_rows(
    ctx: &CheckCtx<'_>,
    org: &Id,
    (from, to): (NaiveDate, NaiveDate),
    internal: bool,
) -> Result<Rc<Rows>> {
    let memo = ctx.shared_typed::<TrialBalances>("engine.trial_balance_rows", Default::default);
    let key = (*org, from, to, internal);
    if let Some(rows) = memo.borrow().get(&key) {
        return Ok(Rc::clone(rows));
    }
    let rows = Rc::new(rows_of(&trial_balance(ctx, org, (from, to), 0, internal)?));
    memo.borrow_mut().insert(key, Rc::clone(&rows));
    Ok(rows)
}

/// The date range of an organization's area: the bounds of the area, or else the first and the last
/// entry.
fn span(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Option<(NaiveDate, NaiveDate)>> {
    let (first, last) = ctx.read.entries_span(org)?;
    let (Some(first), Some(last)) = (first, last) else {
        return Ok(None);
    };
    // saturate: an area without a start begins with the books
    let from = area.from.unwrap_or(first);
    // saturate: an area without an end ends with the books
    let to = area.to.unwrap_or(last);
    Ok((from <= to).then_some((from, to)))
}

fn money(a: Amount) -> String {
    kernel::format_amount_ua(a)
}

/// The parts of `from..=to` that the chain compares: the head up to the end of the month before the
/// last one, and the last month; a single part if the area lies within one month.
fn parts(from: NaiveDate, to: NaiveDate) -> Vec<(NaiveDate, NaiveDate)> {
    let last = Period::of(to).first_day().max(from);
    if last <= from {
        vec![(from, to)]
    } else {
        vec![(from, last - chrono::Duration::days(1)), (last, to)]
    }
}

/// `engine.trial_balance_chain`.
pub struct TrialBalanceChain;

impl Invariant for TrialBalanceChain {
    fn code(&self) -> &str {
        "engine.trial_balance_chain"
    }

    fn label(&self) -> &str {
        "Сальдо на кінець місяця — сальдо на початок наступного, обороти місяців додаються"
    }

    fn norm(&self) -> &str {
        "Наказ Мінфіну № 356 п. 13, 14 (правильність записів перевіряють підрахунком оборотів і сальдо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Наказ Мінфіну № 356",
                "п. 13, 14",
                R356.0,
                R356.1,
                R356.2,
            ))
            .area("balance")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE_WAVE8)
            .cost(Cost::PerOrgPeriod)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let Some((from, to)) = span(ctx, org, area)? else {
            return Ok(());
        };
        for (internal, mode) in MODES {
            chain(ctx, org, (from, to), internal, mode, out)?;
        }
        Ok(())
    }
}

/// Runs [`TrialBalanceChain`] in one mode of the reports (`internal`; `mode` is the wording of the
/// mode in a finding).
fn chain(
    ctx: &CheckCtx<'_>,
    org: &Id,
    (from, to): (NaiveDate, NaiveDate),
    internal: bool,
    mode: &str,
    out: &mut Vec<Finding>,
) -> Result<()> {
    let whole = area_rows(ctx, org, (from, to), internal)?;
    // Splits the area at the start of its last month into the head and the last month (one part for
    // an area within a month). This checks the chain across any two adjacent periods at the cost of
    // two more reports, however long the area is.
    let mut months: Vec<(NaiveDate, NaiveDate, Rc<Rows>)> = Vec::new();
    for (a, b) in parts(from, to) {
        months.push((a, b, area_rows(ctx, org, (a, b), internal)?));
    }
    let mut push = |account: &str, at: NaiveDate, what: String, diff: Amount| {
        out.push(
            Finding::new(format!(
                "Оборотно-сальдова відомість{mode}, рахунок {account}, {}: {what}",
                kernel::format_date_ua(at)
            ))
            .key(value(&AccountDateKey {
                account,
                date: at,
                without_internal: !internal,
            }))
            .magnitude(diff.decimal().abs())
            .at(at)
            .details(value(&AccountDateFigures {
                account,
                date: at,
                difference: diff,
            })),
        );
    };
    // On every row of every month, close = open + turnovers.
    for (_, b, rows) in &months {
        for (account, s) in rows.iter() {
            let expected = net(s, true) + s[2] - s[3];
            if net(s, false) != expected {
                push(
                    account,
                    *b,
                    format!(
                        "сальдо на кінець {} ≠ сальдо на початок + обороти {}",
                        money(net(s, false)),
                        money(expected)
                    ),
                    net(s, false) - expected,
                );
            }
        }
    }
    // The closing balance of a month is the opening balance of the next one.
    for pair in months.windows(2) {
        let (prev, next) = (&pair[0], &pair[1]);
        let accounts: std::collections::BTreeSet<&String> =
            prev.2.keys().chain(next.2.keys()).collect();
        for account in accounts {
            let zero = Saldo::default();
            let (a, b) = (
                // saturate: an account without a balance before is zero (no movement)
                prev.2.get(account).unwrap_or(&zero),
                // saturate: an account without a balance after is zero (no movement)
                next.2.get(account).unwrap_or(&zero),
            );
            if (a[4], a[5]) != (b[0], b[1]) {
                push(
                    account,
                    next.0,
                    format!(
                        "сальдо на початок (Дт {}, Кт {}) ≠ сальдо на кінець попереднього періоду (Дт {}, Кт {})",
                        money(b[0]),
                        money(b[1]),
                        money(a[4]),
                        money(a[5])
                    ),
                    net(b, true) - net(a, false),
                );
            }
        }
    }
    // The months add up to the area.
    let zero = Saldo::default();
    let mut sums: BTreeMap<&String, (Amount, Amount)> = BTreeMap::new();
    for (_, _, rows) in &months {
        for (account, s) in rows.iter() {
            let e = sums.entry(account).or_default();
            e.0 += s[2];
            e.1 += s[3];
        }
    }
    for (account, s) in whole.iter() {
        // saturate: an account without turnovers is zero (no movement)
        let (dr, cr) = sums.get(account).copied().unwrap_or_default();
        if (dr, cr) != (s[2], s[3]) {
            push(
                account,
                to,
                format!(
                    "обороти періоду (Дт {}, Кт {}) ≠ сумі оборотів його частин (Дт {}, Кт {})",
                    money(s[2]),
                    money(s[3]),
                    money(dr),
                    money(cr)
                ),
                (s[2] - s[3]) - (dr - cr),
            );
        }
        let first = months
            .first()
            .and_then(|m| m.2.get(account))
            // saturate: an account without a balance is zero (no movement)
            .unwrap_or(&zero);
        let last = months
            .last()
            .and_then(|m| m.2.get(account))
            // saturate: an account without a balance is zero (no movement)
            .unwrap_or(&zero);
        if (first[0], first[1]) != (s[0], s[1]) || (last[4], last[5]) != (s[4], s[5]) {
            push(
                account,
                to,
                "сальдо періоду не збігається із сальдо його першої й останньої частин".to_string(),
                (net(s, true) - net(first, true)).abs() + (net(s, false) - net(last, false)).abs(),
            );
        }
    }
    for (account, _) in sums.iter().filter(|(a, _)| !whole.contains_key(**a)) {
        push(
            account,
            to,
            "рахунок є у відомостях частин періоду, але не у відомості періоду".to_string(),
            Amount::ZERO,
        );
    }
    Ok(())
}

/// `engine.ledger_reports_consistent`.
pub struct LedgerReportsConsistent;

impl Invariant for LedgerReportsConsistent {
    fn code(&self) -> &str {
        "engine.ledger_reports_consistent"
    }

    fn label(&self) -> &str {
        "Картка рахунку, оборотно-сальдова відомість (і за аналітикою) та журнали-ордери мають однакові обороти й сальдо"
    }

    fn norm(&self) -> &str {
        "Наказ Мінфіну № 356 п. 7 (тотожність регістрів аналітичного й синтетичного обліку), п. 13, 14"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Наказ Мінфіну № 356",
                "п. 7, 13, 14",
                R356.0,
                R356.1,
                R356.2,
            ))
            .area("balance")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE_WAVE8)
            .cost(Cost::PerOrgPeriod)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let Some((from, to)) = span(ctx, org, area)? else {
            return Ok(());
        };
        let whole = area_rows(ctx, org, (from, to), true)?;
        let mut push = |report: &str, account: &str, what: String, diff: Amount| {
            out.push(
                Finding::new(format!(
                    "{report}, рахунок {account}, {}: {what}",
                    crate::accounting::reports::journal::register_period(from, to)
                ))
                .key(value(&ReportKey { report, account }))
                .magnitude(diff.decimal().abs())
                .at(to)
                .details(value(&ReportFigures {
                    report,
                    account,
                    from,
                    to,
                    difference: diff,
                })),
            );
        };
        let chart = &ctx.chart;
        let synthetic = |a: &String| chart.get(a).is_some_and(|acc| acc.parent_code.is_none());
        let card = ctx.read.app().report("account_card")?;
        let analysis = ctx.read.app().report("account_analysis")?;
        let card_from = Period::of(to).first_day().max(from);
        for (internal, mode) in MODES {
            // The trial balance by subconto has the same account rows.
            let rows = area_rows(ctx, org, (from, to), internal)?;
            let by_sub = rows_of(&trial_balance(ctx, org, (from, to), 3, internal)?);
            for (account, diff) in differ(&rows, &by_sub) {
                push(
                    &format!("Оборотно-сальдова відомість за аналітикою{mode}"),
                    account,
                    "обороти чи сальдо не збігаються з оборотно-сальдовою відомістю".to_string(),
                    diff,
                );
            }
            // Compares the account card of every synthetic account for the last month of the area
            // with the trial balance of that month (the card lists every entry, so its cost grows
            // with the number of entries; one month keeps it bounded). Without the flag, «Аналіз
            // рахунку» is compared too: it leaves the internal turnovers out by the fold, as the
            // trial balance does, while the card does by its entries.
            let mut reports = vec![("Картка рахунку", &card)];
            if !internal {
                reports.push(("Аналіз рахунку", &analysis));
            }
            for (account, s) in area_rows(ctx, org, (card_from, to), internal)?
                .iter()
                .filter(|(a, _)| synthetic(a))
            {
                for (name, report) in &reports {
                    let c = report.run(
                        &ctx.read,
                        &std_params(
                            org,
                            card_from,
                            to,
                            json!({"account": account, "showInternal": internal}),
                        ),
                    )?;
                    let (open, close) = (
                        c.total("openDr") - c.total("openCr"),
                        c.total("closeDr") - c.total("closeCr"),
                    );
                    if (c.total("debit"), c.total("credit")) != (s[2], s[3])
                        || open != net(s, true)
                        || close != net(s, false)
                    {
                        push(
                            &format!("{name}{mode}"),
                            account,
                            format!(
                                "за {}: обороти Дт {}, Кт {}, сальдо на кінець {} ≠ оборотно-сальдовій відомості (Дт {}, Кт {}, сальдо {})",
                                crate::accounting::reports::journal::register_period(card_from, to),
                                money(c.total("debit")),
                                money(c.total("credit")),
                                money(close),
                                money(s[2]),
                                money(s[3]),
                                money(net(s, false))
                            ),
                            (c.total("debit") - s[2]).abs()
                                + (c.total("credit") - s[3]).abs()
                                + (open - net(s, true)).abs()
                                + (close - net(s, false)).abs(),
                        );
                    }
                }
            }
        }
        // The journal-order of Наказ № 356 has every turnover, so it is compared with the full
        // trial balance.
        for (account, s) in whole.iter().filter(|(a, _)| synthetic(a)) {
            let spec = JournalSpec::new(format!("Журнал-ордер {account}"), &[account.as_str()])
                .debit(SideCols::Total)
                .credit(SideCols::Total)
                .balance(BalanceMode::Columns);
            let j = build_journal(&ctx.read, org, from, to, &spec)?;
            let got: Saldo = [
                j.total("openDr"),
                j.total("openCr"),
                j.total("drTotal"),
                j.total("crTotal"),
                j.total("closeDr"),
                j.total("closeCr"),
            ];
            if got != *s {
                push(
                    "Журнал-ордер і відомість за рахунком",
                    account,
                    format!(
                        "сальдо на початок Дт {}, Кт {}, обороти Дт {}, Кт {}, сальдо на кінець Дт {}, Кт {} ≠ оборотно-сальдовій відомості (Дт {}, Кт {}; Дт {}, Кт {}; Дт {}, Кт {})",
                        money(got[0]),
                        money(got[1]),
                        money(got[2]),
                        money(got[3]),
                        money(got[4]),
                        money(got[5]),
                        money(s[0]),
                        money(s[1]),
                        money(s[2]),
                        money(s[3]),
                        money(s[4]),
                        money(s[5])
                    ),
                    (0..6).map(|i| (got[i] - s[i]).abs()).sum::<Amount>(),
                );
            }
        }
        Ok(())
    }
}

/// The accounts whose rows differ between two trial balances, with the sum of the differences.
fn differ<'r>(a: &'r Rows, b: &'r Rows) -> Vec<(&'r String, Amount)> {
    let zero = Saldo::default();
    let accounts: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    accounts
        .into_iter()
        .filter_map(|account| {
            let (x, y) = (
                // saturate: an account without a balance is zero (no movement)
                a.get(account).unwrap_or(&zero),
                // saturate: an account without a balance is zero (no movement)
                b.get(account).unwrap_or(&zero),
            );
            (x != y).then(|| (account, (0..6).map(|i| (x[i] - y[i]).abs()).sum::<Amount>()))
        })
        .collect()
}

/// The key of a trial balance chain finding.
#[derive(Serialize)]
struct AccountDateKey<'a> {
    account: &'a str,
    date: NaiveDate,
    /// The mode without the internal turnovers of an allocation. The field is absent in the mode
    /// with them, so those keys match the keys of the findings from before there were two modes.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    without_internal: bool,
}

/// The details of a trial balance chain finding.
#[derive(Serialize)]
struct AccountDateFigures<'a> {
    account: &'a str,
    date: NaiveDate,
    difference: Amount,
}

/// The key of a ledger report consistency finding.
#[derive(Serialize)]
struct ReportKey<'a> {
    report: &'a str,
    account: &'a str,
}

/// The details of a ledger report consistency finding.
#[derive(Serialize)]
struct ReportFigures<'a> {
    report: &'a str,
    account: &'a str,
    from: NaiveDate,
    to: NaiveDate,
    difference: Amount,
}
