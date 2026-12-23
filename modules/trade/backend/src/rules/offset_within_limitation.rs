//! `trade.offset_within_limitation` (template Т4 `Bounded`, a document rule): a «Взаємозалік
//! заборгованостей» does not offset a debt whose limitation period has expired.
//!
//! **Basis.** ЦКУ ст. 602 ч. 1 п. 4: «Не допускається зарахування зустрічних вимог … за вимогами,
//! щодо яких спливла позовна давність»; under ст. 257 the general limitation period is three years
//! (the parameter [`LIMITATION_YEARS`] with its date); under ст. 261 ч. 5, for an obligation with a
//! term of performance the period runs from the end of that term (the due date of the debt:
//! `dueDate` of the document, otherwise its date plus `paymentDays` of the contract). The periods
//! «продовжуються на строк дії» quarantine (п. 12 Прикінцевих та перехідних положень, Закон
//! № 540-IX from 02.04.2020; quarantine was lifted at 24:00 30.06.2023, ПКМУ № 651) and of martial
//! law (п. 19, ред. Закону № 2120-IX; from 30.01.2024 «перебіг … зупиняється», Закон № 3450-IX;
//! п. 19 was excluded by Закон № 4434-IX from 04.09.2025). The parameter [`NOT_RUNNING`] holds
//! this: the dated interval 02.04.2020–03.09.2025 in which the period does not expire. The policy
//! option `trade.limitationCounting` ([`LimitationCounting`]) decides how the rest of the period is
//! counted after it:
//! * `SUSPENSION`, the default, following the way the Supreme Court reads «продовжуються» (КГС ВС,
//!   01.12.2025, справа № 906/1674/23, п. 136–139: «законодавець мав на увазі саме "зупинення"»):
//!   the time of the interval does not count ([`expiry`]). A period that had not expired by the
//!   start of the interval runs on with the days that were left (ст. 263 ч. 3), and a debt due
//!   within it gets the whole three years with 04.09.2025 as their first day (ЦКУ ст. 253, 254: due
//!   on 01.07.2021 → the last day 03.09.2028);
//! * `STRICT`: up to 29.01.2024 the period was only extended, and its running was suspended only
//!   from 30.01.2024 ([`SUSPENDED`], [`expiry_strict`]). The warning about a debt that has expired
//!   only by this counting says that the Supreme Court counts otherwise.
//!
//! The limitation applies only at the request of a party (ст. 267 ч. 3), so this is a warning
//! (`Cm·Warn`): the offset posts, and the accountant checks the basis.
//!
//! **What is judged.** For each side of the offset (the customer's debt to us, our debt to the
//! supplier), the debt under the contract just before the document is split by the due dates of the
//! movements that made it ([`engine::settlements::aging::age_balance`]: what was paid off is the
//! oldest); the offset takes the oldest part first. The finding is the part taken whose limitation
//! period ([`expiry`]) ended before the date of the document.

use std::collections::BTreeMap;

use chrono::Days;
use engine::core_catalogs::ContractData;
use engine::invariants::templates::bounded::{Key, Scope};
use engine::invariants::{Aggregate, Bound, BoundBreach, Bounded, CheckCtx};
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::settlements::aging::{Debit, age_balance};
use engine::settlements::{SettlementRecord, Side};
use engine::typed::{FieldSet, Ref, TypedRow};
use engine::{Basis, Cost, Finding, Gate, Level, Outcome, RuleMeta};

use crate::documents::codes::DEBT_OFFSET;
use crate::documents::debt_offset::model::DebtOffsetHeader;
use crate::documents::sales_invoice::SalesInvoiceHeader;
use crate::model::policy::LimitationCounting;
use engine::norms::keys::{Norm, NotInForce, def};
use engine::norms::{NormKind, NormOn};

/// Code of the rule.
pub const CODE: &str = "trade.offset_within_limitation";

/// Norm of the legislation: the general limitation period in years (ЦКУ ст. 257).
pub const LIMITATION_YEARS: Norm<u32> = Norm::whole(def(
    "trade.civil_limitation_years",
    "Загальна позовна давність, років",
    NormKind::Integer,
    None,
));

/// Legal norm: the intervals in which the limitation period does not run out (ЦКУ п. 12, 19
/// Прикінцевих та перехідних положень), one version per interval, with its «діє з» and «діє по».
/// «Не діє» outside the interval 02.04.2020–03.09.2025 (Закон № 540-IX, п. 19 виключено Законом
/// № 4434-IX з 04.09.2025): there the period runs out by the general rule (ЦКУ ст. 257). Only the
/// versions in force are read ([`pauses`]).
pub const NOT_RUNNING: Norm<u32, NotInForce> = Norm::whole(def(
    "trade.civil_limitation_not_running",
    "Позовна давність не спливає (карантин, воєнний стан)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// Legal norm: the intervals in which the running of the limitation period was suspended, not only
/// extended (п. 19 у ред. Закону № 3450-IX: «перебіг … зупиняється», from 30.01.2024). It serves
/// the strict counting (`trade.limitationCounting = STRICT`). «Не діє» outside
/// 30.01.2024–03.09.2025: no suspension.
pub const SUSPENDED: Norm<u32, NotInForce> = Norm::whole(def(
    "trade.civil_limitation_suspended",
    "Перебіг позовної давності зупинено (воєнний стан)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// The norms of the limitation period, in the group «Торгівля» (`m.norms`: a whole number; a
/// norm no module declares is not written).
pub const NORM_DEFS: &[engine::norms::NormDef] = &engine::norms::in_group(
    engine::norms::NormGroup::Trade,
    [LIMITATION_YEARS.def(), NOT_RUNNING.def(), SUSPENDED.def()],
);

/// The last day of the limitation period of a debt due on `due`: `years` after that date, not
/// counting the intervals in which the period does not run out (`pauses`, ascending, inclusive).
/// This is `trade.limitationCounting = SUSPENSION`.
pub fn expiry(due: Date, years: u32, pauses: &[(Date, Date)]) -> Option<Date> {
    let mut start = due;
    let mut end = kernel::dates::checked_add_years(due, years)?;
    for (from, to) in pauses {
        let after = to.checked_add_days(Days::new(1))?;
        if end < *from {
            break;
        }
        if start >= after {
            continue;
        }
        if start < *from {
            // The period had not run out when the interval began, so it is extended by the length
            // of the interval. `after` is the day after `to >= from`, so that length is at least
            // one day and the fallback to zero is unreachable.
            end = end.checked_add_days(Days::new(
                // saturate: `after` is not before `from` here: a negative count does not occur
                u64::try_from((after - *from).num_days()).unwrap_or(0),
            ))?;
        } else {
            // A debt due within the interval gets the whole period, its first day the day after the
            // interval (ЦКУ ст. 253, 254), as if it were due on the last day of the interval.
            end = kernel::dates::checked_add_years(*to, years)?;
        }
        start = after;
    }
    Some(end)
}

/// The last day of the limitation period of a debt due on `due` by the strict counting
/// (`trade.limitationCounting = STRICT`). Within an interval of `pauses` the period is only
/// extended until the interval's part of `suspended` (the intervals ending with it) begins, and
/// only that part does not count:
/// * a period that would end before the suspension ends with the interval (it could not end while
///   extended, and nothing is left of it when the extension ends);
/// * a period that was running when the suspension began runs on after the interval with the days
///   that were left (ЦКУ ст. 263 ч. 3);
/// * a period that would begin to run within the suspension runs in full, its first day the day
///   after the interval.
pub fn expiry_strict(
    due: Date,
    years: u32,
    pauses: &[(Date, Date)],
    suspended: &[(Date, Date)],
) -> Option<Date> {
    let mut start = due;
    let mut end = kernel::dates::checked_add_years(due, years)?;
    for (from, to) in pauses {
        let after = to.checked_add_days(Days::new(1))?;
        if end < *from {
            break;
        }
        if start >= after {
            continue;
        }
        // The suspension that ends with this interval; without one, the interval only extends.
        let stop = suspended
            .iter()
            .filter(|(s, t)| s >= from && t == to)
            .map(|(s, _)| *s)
            .min()
            // saturate: no later stop: the period runs to `after`
            .unwrap_or(after);
        let first = start.checked_add_days(Days::new(1))?;
        if end < stop {
            end = *to;
        } else if first >= stop {
            end = kernel::dates::checked_add_years(*to, years)?;
        } else {
            // This branch has `end >= stop`: the days left are at least one, the fallback to zero
            // is unreachable
            // saturate: zero is unreachable (the comment above).
            let left = u64::try_from((end - stop).num_days() + 1).unwrap_or(0);
            end = to.checked_add_days(Days::new(left))?;
        }
        start = *to;
    }
    Some(end)
}

/// The intervals in which the norm ([`NOT_RUNNING`], [`SUSPENDED`]) is in force, ascending. Outside
/// them the norm is «не діє», and the period runs by the general rule.
fn pauses(read: &ReadCtx<'_>, norm: Norm<u32, NotInForce>) -> Result<Vec<(Date, Date)>> {
    let mut out: Vec<(Date, Date)> = norm
        .versions(read)?
        .into_iter()
        .filter(|p| p.status.applies())
        .filter_map(|p| p.valid_to.map(|to| (p.valid_from, to)))
        .collect();
    out.sort_unstable();
    Ok(out)
}

/// The due date of a settlement debit, taken from the document that made it (ЦКУ ст. 261 ч. 5).
fn due_of(
    read: &dyn engine::BoundedReads,
    recorder: &Id,
    date: Date,
    payment_days: PaymentDays,
) -> Result<Date> {
    let explicit = match read.document_opt(recorder)? {
        // The due date of a trade document (`dueDate` of a sale, a receipt or an invoice; a damaged
        // value is an error of the field). A document of another module has no such field and is
        // due by the payment days of its contract.
        Some(d)
            if d.doc_type
                .split_once('.')
                .is_some_and(|(module, _)| module == crate::model::MODULE) =>
        {
            d.header.read(SalesInvoiceHeader::F.due_date)?
        }
        Some(_) | None => None,
    };
    Ok(explicit.unwrap_or_else(|| payment_days.due(date)))
}

/// The payment days of a contract (`paymentDays` of its card). They are never negative: the card
/// rejects a negative number (`engine::core_catalogs` contract validation), so a negative one read
/// from the books is a data error, not zero days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
struct PaymentDays(u64);

impl PaymentDays {
    /// The payment days of the contract `contract`; zero if the card has none (due on the date of
    /// the document).
    fn of(read: &dyn engine::BoundedReads, contract: &Id) -> Result<Self> {
        let card = read.catalog_item(contract)?;
        // saturate: a contract without days of payment is due on the day of the sale
        let days = card.data.read(ContractData::F.payment_days)?.unwrap_or(0);
        // An error of the card the accountant fixes: the runner of the rules makes it the finding
        // «Перевірку … не виконано».
        u64::try_from(days).map(PaymentDays).map_err(|_| {
            Error::business(format!(
                "Договір «{}»: від'ємна кількість днів оплати ({days}) — виправте картку договору",
                card.name
            ))
        })
    }

    /// The due date of a debit made on `date` (ЦКУ ст. 261 ч. 5). A date beyond the calendar stays
    /// [`Date::MAX`] (`kernel::dates::add_days`, unreachable for the days of a card).
    fn due(self, date: Date) -> Date {
        date.checked_add_days(Days::new(self.0))
            // saturate: a date past the calendar never expires
            .unwrap_or(Date::MAX)
    }
}

/// The parts of the debt of `side` with `counterparty` under `contract` just before `doc` (its own
/// movements left out), the oldest due first; what was paid off is the oldest debt. Each part has
/// its due date (ЦКУ ст. 261 ч. 5: `dueDate` of the document that made it, otherwise its date plus
/// the payment days of the contract). The unilateral offset reads it (ЦКУ ст. 601 ч. 1: only claims
/// whose term of performance has come, `crate::documents::debt_offset`).
pub(crate) fn due_parts(
    read: &dyn engine::PostingReads,
    doc: &Document,
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    side: Side,
) -> Result<Vec<(Date, Amount)>> {
    let f = SettlementRecord::F;
    let filter = DimFilter::new()
        .eq(f.counterparty.name(), counterparty)
        .eq(f.contract.name(), contract)
        .eq(f.side.name(), side.code());
    let at = MomentBound::Before(doc.moment());
    let debt = read
        .balance_total_excluding(
            SettlementRecord::CODE,
            &doc.org,
            at,
            &filter,
            &Exclude::recorder(doc.id),
        )?
        .amount(f.amount.name())?;
    let payment_days = PaymentDays::of(read, &contract.id())?;
    let mut items = Vec::new();
    let currencies = engine::typed::Currencies::of(read);
    let moves = read.movements(
        &MovementQuery::new(SettlementRecord::CODE, doc.org)
            .filter(filter)
            .through(at),
    )?;
    for m in moves {
        let r =
            <SettlementRecord as engine::typed::RegisterRecord>::from_movement_in(&m, &currencies)?;
        if m.sign <= 0 || m.recorder_id == doc.id {
            continue;
        }
        items.push((
            (m.moment, m.id),
            r.amount,
            due_of(read, &m.recorder_id, m.moment.date, payment_days)?,
        ));
    }
    let mut parts = engine::settlements::aging::cover_latest(debt, items, doc.date);
    parts.sort_by_key(|p| p.0);
    Ok(parts)
}

/// The parts of one side's debt in the offset whose limitation period has expired.
fn expired(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    let Scope::Document { doc } = scope else {
        return Ok(BTreeMap::new());
    };
    let mut out = BTreeMap::new();
    if doc.doc_type != DEBT_OFFSET {
        return Ok(out);
    }
    let read = &ctx.read;
    let Some(document) = read.document_opt(&doc.id)? else {
        return Ok(out);
    };
    // The period is a norm with a date of effect. For a date without it, the check gives the
    // finding Т11 «не задано» and the offset is not judged; a value that is not a whole number of
    // years is an error of the parameter.
    let years = match ctx.norm(LIMITATION_YEARS, doc.date)? {
        NormOn::InForce(v) => v.into_value(),
        NormOn::Unset(_) | NormOn::NotInForce(_) => return Ok(out),
    };
    let pauses_all = pauses(read, NOT_RUNNING)?;
    let strict =
        LimitationCounting::of(&read.policy(&doc.org, doc.date)?)? == LimitationCounting::Strict;
    let suspended = if strict {
        pauses(read, SUSPENDED)?
    } else {
        Vec::new()
    };
    // Computes the last day of the period by the counting of the policy and by the Supreme Court's
    // counting.
    let court = |since: Date| expiry(since, years, &pauses_all);
    let end_of = |since: Date| {
        if strict {
            expiry_strict(since, years, &pauses_all, &suspended)
        } else {
            court(since)
        }
    };
    let header = DebtOffsetHeader::read_draft(&document.header).strict()?;
    // saturate: a blank amount of a draft offsets nothing
    let amount = header.amount.unwrap_or_default();
    let Some(cp) = header.counterparty else {
        return Ok(out);
    };
    let f = SettlementRecord::F;
    for (side, contract) in [
        (Side::Customer, header.customer_contract),
        (Side::Supplier, header.supplier_contract),
    ] {
        let Some(contract) = contract else {
            continue;
        };
        let filter = DimFilter::new()
            .dim(f.counterparty, &cp)
            .dim(f.contract, &contract)
            .dim(f.side, &side);
        let at = MomentBound::Before(document.moment());
        let debt = read
            .balance_total_excluding(
                SettlementRecord::CODE,
                &doc.org,
                at,
                &filter,
                &Exclude::recorder(doc.id),
            )?
            .amount(f.amount.name())?;
        if !debt.is_positive() {
            continue;
        }
        let payment_days = PaymentDays::of(read, &contract.id())?;
        let mut debits: Vec<Debit> = Vec::new();
        for (m, r) in read.movements_of::<SettlementRecord>(
            MovementQuery::new(SettlementRecord::CODE, doc.org)
                .filter(filter)
                .through(at),
        )? {
            if m.sign <= 0 || m.recorder_id == doc.id {
                continue;
            }
            debits.push(Debit {
                date: due_of(read, &m.recorder_id, m.moment.date, payment_days)?,
                amount: r.amount,
                cur: None,
            });
        }
        let mut parts = age_balance(debt, &debits, doc.date);
        parts.sort_by_key(|p| p.since);
        // The offset takes the oldest part of the debt first.
        let mut left = amount;
        let mut old = Amount::ZERO;
        let mut oldest: Option<Date> = None;
        for p in parts {
            if !left.is_positive() {
                break;
            }
            let take = left.min_of(p.amount);
            left -= take;
            if end_of(p.since).is_some_and(|e| e < doc.date) {
                old += take;
                // saturate: the first portion starts the oldest date
                oldest = Some(oldest.map_or(p.since, |o: Date| o.min(p.since)));
            }
        }
        if let Some(since) = oldest
            && old.is_positive()
        {
            // `oldest` is a `since` whose `end_of` was `Some`: the fallback is unreachable
            // saturate: unreachable (the comment above)
            let expired = end_of(since).unwrap_or(since);
            let mut key = vec![
                side.code().to_string(),
                contract.id().to_string(),
                since.to_string(),
                expired.to_string(),
            ];
            // Expired only by the strict counting: the Supreme Court's last day.
            if let Some(c) = court(since).filter(|c| strict && *c >= doc.date) {
                key.push(c.to_string());
            }
            out.insert(key, old.decimal());
        }
    }
    Ok(out)
}

/// Nothing older than the limitation period.
fn nothing(_ctx: &CheckCtx<'_>, _scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    Ok(BTreeMap::new())
}

fn message(b: &BoundBreach<'_>) -> String {
    // The key is built by `expired`: side, contract, two dates and maybe a third, so the empty
    // fallbacks of its parts are unreachable.
    // saturate: unreachable (the comment above): the key has its parts
    let part = |i: usize| b.key.get(i).map(|k| k.value.clone()).unwrap_or_default();
    let whose = if part(0) == Side::Supplier.code() {
        "нашої заборгованості постачальнику"
    } else {
        "заборгованості покупця"
    };
    // saturate: the key has its contract part; blank otherwise
    let contract = b.key.get(1).map(|k| k.name.clone()).unwrap_or_default();
    let date = |i: usize| {
        part(i)
            .parse::<Date>()
            .map(kernel::format_date_ua)
            // saturate: no date of expiry: the text names none
            .unwrap_or_default()
    };
    let text = format!(
        "Взаємозалік зараховує {} {whose} за договором «{contract}» зі строком оплати {}: позовна давність (три роки) могла сплинути {}",
        engine::format::money(Amount::new(b.subject.decimal())),
        date(2),
        date(3)
    );
    if b.key.len() > 4 {
        // Only by the strict counting of the policy.
        format!(
            "{text} за суворим відліком (облікова політика: перебіг зупинено лише з 30.01.2024). Верховний Суд рахує інакше: з 02.04.2020 по 03.09.2025 давність не спливала, за його відліком — до {} (постанова КГС ВС від 01.12.2025 у справі № 906/1674/23)",
            date(4)
        )
    } else {
        text
    }
}

/// Adds the key (сторона, договір) and the figures, by name, to the finding.
fn finish(f: Finding, b: &BoundBreach<'_>) -> Finding {
    // saturate: the key has its parts; blank otherwise
    let part = |i: usize| b.key.get(i).map(|k| k.value.clone()).unwrap_or_default();
    let key = json!({"side": part(0), "contract": part(1)});
    let mut details = json!({
        "key": key,
        "since": part(2),
        "limitationEnd": part(3),
        "expired": Amount::new(b.subject.decimal()),
    });
    if b.key.len() > 4 {
        details["courtLimitationEnd"] = json!(part(4));
    }
    f.key(key.clone()).details(details)
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Цивільний кодекс України",
        "ст. 602 ч. 1 п. 4, ст. 257",
        2026,
        11,
        8,
    ))
    .also(Basis::new(
        "Цивільний кодекс України",
        "ст. 261 ч. 5, ст. 267 ч. 3; п. 12, 19 Прикінцевих та перехідних положень",
    ))
    .area("trade")
    .reads_norms(&[LIMITATION_YEARS.code()])
    .level(Level::L2)
    .gate(Gate::Commit)
    .outcome(Outcome::Warn)
    .since("0.8.0")
    .cost(Cost::PerRecorder)
    .registers(&["settlements"])
    .legal_paths(&[DEBT_OFFSET])
}

/// The rule declaration (see the module documentation).
pub const OFFSET_WITHIN_LIMITATION: Bounded = Bounded::per_document(
    CODE,
    "Взаємозалік не зараховує вимог, щодо яких спливла позовна давність",
    "ЦКУ ст. 602 ч. 1 п. 4 (не допускається зарахування вимог, щодо яких спливла позовна давність), ст. 257 (загальна позовна давність — три роки), ст. 261 ч. 5 (перебіг — зі спливом строку виконання), п. 12, 19 Прикінцевих та перехідних положень (з 02.04.2020 по 03.09.2025 давність не спливала — як читає Верховний Суд, справа № 906/1674/23; суворий відлік — опція облікової політики)",
)
.bounds(&[Bound::at_most(Aggregate::Custom(expired), Aggregate::Custom(nothing))
    .named("заборгованість понад строк давності", "0")])
.message(message)
.cause("Зарахування зустрічних вимог не допускається за вимогами, щодо яких спливла позовна давність (ст. 602 ч. 1 п. 4 ЦКУ); загальна позовна давність — три роки від строку оплати (ст. 257, 261 ч. 5), з 02.04.2020 по 03.09.2025 вона не спливала (п. 12, 19 Прикінцевих та перехідних положень); її застосовують за заявою сторони (ст. 267 ч. 3)")
.fix("Перевірте, чи переривався перебіг позовної давності (визнання боргу, акт звірки — ст. 264 ЦКУ); інакше зарахуйте лише вимоги в межах давності")
.finish(finish)
.meta(meta);

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().expect("date")
    }

    /// ЦКУ ст. 257, п. 12, 19 Прикінцевих та перехідних положень: the interval
    /// 02.04.2020–03.09.2025 (1 981 days) does not count.
    #[test]
    fn the_limitation_period_with_the_quarantine_and_martial_law() {
        let pauses = [(d("2020-04-02"), d("2025-09-03"))];
        // Ran out before the interval.
        assert_eq!(expiry(d("2016-12-31"), 3, &pauses), Some(d("2019-12-31")));
        // Not run out when it began: 01.07.2020 + 1 981 days = 03.12.2025.
        assert_eq!(expiry(d("2017-07-01"), 3, &pauses), Some(d("2025-12-03")));
        // Due within it: three years, 04.09.2025 their first day (ЦКУ ст. 253, 254).
        assert_eq!(expiry(d("2022-12-31"), 3, &pauses), Some(d("2028-09-03")));
        assert_eq!(expiry(d("2021-07-01"), 3, &pauses), Some(d("2028-09-03")));
        // due after it
        assert_eq!(expiry(d("2025-11-01"), 3, &pauses), Some(d("2028-11-01")));
        // without intervals
        assert_eq!(expiry(d("2022-12-31"), 3, &[]), Some(d("2025-12-31")));
    }

    /// The strict counting: extended up to 29.01.2024, suspended 30.01.2024–03.09.2025.
    #[test]
    fn the_strict_counting_of_the_limitation_period() {
        let pauses = [(d("2020-04-02"), d("2025-09-03"))];
        let suspended = [(d("2024-01-30"), d("2025-09-03"))];
        let e = |due: &str| expiry_strict(d(due), 3, &pauses, &suspended);
        // Ran out before the interval.
        assert_eq!(e("2016-12-31"), Some(d("2019-12-31")));
        // Would end while only extended: ends with the interval.
        assert_eq!(e("2017-07-01"), Some(d("2025-09-03")));
        // Running when the suspension began: 154 days left (30.01–01.07.2024) → 04.02.2026.
        assert_eq!(e("2021-07-01"), Some(d("2026-02-04")));
        // 702 days left (30.01.2024–31.12.2025) → 06.08.2027
        assert_eq!(e("2022-12-31"), Some(d("2027-08-06")));
        // Would begin to run within the suspension: three years from 04.09.2025.
        assert_eq!(e("2024-03-15"), Some(d("2028-09-03")));
        // due after it
        assert_eq!(e("2025-11-01"), Some(d("2028-11-01")));
        // Without a suspension the strict counting only extends.
        assert_eq!(
            expiry_strict(d("2021-07-01"), 3, &pauses, &[]),
            Some(d("2025-09-03"))
        );
    }
}
