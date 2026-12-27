//! The rules of the payment: which page a client pays on, until when they have paid and which
//! databases are closed.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Months};

use crate::access::List;
use crate::bank::{Bank, BankError, PAGE_LIFE, Report};
use crate::packages::{Package, Place};
use crate::store::{Client, State, Store, Subscription};
use crate::{DAY, HOUR, Moment, date_text};

/// A page that ends sooner is not offered: the client may not have the time to pay.
const PAGE_REST: Moment = 5 * 60;
/// A page is asked about this long after its end: a payment may still be on its way.
const PAGE_AFTER: Moment = 10 * 60;
/// Orders of the website nobody paid are forgotten after this.
const FORGET: Moment = 30 * DAY;

/// Why something was not done.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The text is for the person.
    Told(String),
    /// Not their fault; the text is for the log.
    Broken(String),
}

impl From<String> for Refusal {
    fn from(e: String) -> Refusal {
        Refusal::Broken(e)
    }
}

impl From<BankError> for Refusal {
    fn from(e: BankError) -> Refusal {
        Refusal::Broken(e.to_string())
    }
}

/// What the page of a client shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Nothing was paid and nothing is free.
    Unpaid,
    /// The free time goes on.
    Free,
    /// A page of the bank is open.
    Waiting,
    /// Paid, and the bank charges every month.
    Active,
    /// Paid; no more charges.
    Cancelled,
    /// The paid time is over and the bank has not charged.
    Overdue,
}

impl Standing {
    pub fn code(self) -> &'static str {
        match self {
            Standing::Unpaid => "unpaid",
            Standing::Free => "free",
            Standing::Waiting => "waiting",
            Standing::Active => "active",
            Standing::Cancelled => "cancelled",
            Standing::Overdue => "overdue",
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Standing::Unpaid => "не оплачено",
            Standing::Free => "безкоштовний строк",
            Standing::Waiting => "відкрито сторінку оплати",
            Standing::Active => "оплачено",
            Standing::Cancelled => "оплачено, підписку скасовано",
            Standing::Overdue => "списання не пройшло",
        }
    }

    pub fn of(c: &Client, subs: &[Subscription], now: Moment) -> Standing {
        let has = |state| subs.iter().any(|s| s.state == state);
        let paid = c.paid_until.is_some_and(|t| t > now);
        if has(State::Active) {
            // the first charge may come with the next answer of the bank
            return if paid || c.paid_until.is_none() {
                Standing::Active
            } else {
                Standing::Overdue
            };
        }
        if has(State::Pending) {
            return Standing::Waiting;
        }
        if paid {
            return Standing::Cancelled;
        }
        if c.free_until.is_some_and(|t| t > now) {
            return Standing::Free;
        }
        Standing::Unpaid
    }
}

pub struct Desk {
    store: Mutex<Store>,
    bank: Bank,
    /// `https://virno.com.ua`
    site: String,
    /// How long a database stays open after the end of the paid time.
    grace: Moment,
    /// One payment or cancellation at a time: two presses of a button open one page.
    turn: Mutex<()>,
}

/// A month after `t`: the same day of the next month, or its last day.
fn month_after(t: Moment) -> Moment {
    DateTime::from_timestamp(t, 0)
        .and_then(|t| t.checked_add_months(Months::new(1)))
        .map_or(t, |t| t.timestamp())
}

impl Desk {
    pub fn new(store: Store, bank: Bank, site: &str, grace: Moment) -> Desk {
        Desk {
            store: Mutex::new(store),
            bank,
            site: site.trim_end_matches('/').to_string(),
            grace,
            turn: Mutex::new(()),
        }
    }

    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The subscriptions of `c`; the database is free again while the bank is asked about them.
    fn subscriptions(&self, c: &Client) -> Result<Vec<Subscription>, String> {
        self.store().subscriptions(c.number)
    }

    pub fn bank(&self) -> &Bank {
        &self.bank
    }

    /// When the database of a client closes if they pay nothing.
    pub fn closes(&self, c: &Client) -> Option<Moment> {
        c.until().map(|t| t + self.grace)
    }

    /// Asks the bank about `s` and writes down what changed.
    pub fn refresh(&self, s: &Subscription, now: Moment) -> Result<Subscription, Refusal> {
        // Two cycles back are enough: an older charge no longer pays for anything.
        let from = (s.created - DAY).max(now - 62 * DAY);
        let report = match self.bank.report(&s.id, from) {
            Ok(report) => report,
            Err(e) => {
                let mut later = s.clone();
                // A page that ended and that the bank forgot was never paid.
                if e == BankError::NotFound
                    && s.state == State::Pending
                    && now >= s.page_until + PAGE_AFTER
                {
                    later.state = State::Dropped;
                    later.due = None;
                    self.store().save(&later)?;
                    return Ok(later);
                }
                later.due = Some(now + PAGE_AFTER);
                self.store().save(&later)?;
                return Err(e.into());
            }
        };
        let mut next = s.clone();
        next.state = state_after(s, &report, now);
        next.paid = report.paid;
        next.failed = report.failed;
        next.checked = Some(now);
        let store = self.store();
        if let Some(charged) = report.last_paid {
            store.paid(s.client, month_after(charged))?;
        }
        let paid_until = store.client(s.client)?.and_then(|c| c.paid_until);
        next.due = match next.state {
            State::Pending => Some((now + 2 * 60).min((s.page_until + PAGE_AFTER).max(now + 60))),
            State::Active => Some(match paid_until {
                Some(t) if t > now => (now + 6 * HOUR).min(t + HOUR),
                Some(_) => now + HOUR,
                None => now + 5 * 60,
            }),
            State::Cancelled | State::Dropped => None,
        };
        store.save(&next)?;
        if next.state != s.state || next.failed != s.failed {
            tracing::info!(
                client = s.client,
                state = next.state.code(),
                paid = next.paid,
                failed = next.failed,
                "підписка змінилася"
            );
        }
        Ok(next)
    }

    /// Asks about every subscription whose time has come. A bank that does not answer is left alone
    /// until the next round.
    pub fn round(&self, now: Moment) -> Result<(), String> {
        loop {
            let Some(s) = self.store().next_due(now)? else {
                break;
            };
            match self.refresh(&s, now) {
                Ok(_) => {}
                Err(Refusal::Told(e) | Refusal::Broken(e)) => {
                    tracing::warn!(client = s.client, "стан підписки не прочитано: {e}");
                    break;
                }
            }
        }
        self.store().forget_unpaid(now - FORGET)
    }

    /// The bank says something changed for the client of `key`: every subscription is asked about.
    pub fn told_of(&self, c: &Client, now: Moment) -> Result<(), Refusal> {
        for s in self.subscriptions(c)? {
            // also a page that is over: it was paid at its last moment
            self.refresh(&s, now)?;
        }
        Ok(())
    }

    /// The client of `key` with the subscriptions, a fresh answer for an open page.
    pub fn look(
        &self,
        key: &str,
        now: Moment,
    ) -> Result<Option<(Client, Vec<Subscription>)>, Refusal> {
        let Some(c) = self.store().client_of_key(key)? else {
            return Ok(None);
        };
        let subs = self.subscriptions(&c)?;
        for s in subs.iter().filter(|s| s.state == State::Pending) {
            if s.checked.is_none_or(|t| now - t >= 10)
                && let Err(Refusal::Told(e) | Refusal::Broken(e)) = self.refresh(s, now)
            {
                tracing::warn!(client = c.number, "стан оплати не прочитано: {e}");
            }
        }
        let store = self.store();
        let Some(c) = store.client(c.number)? else {
            return Ok(None);
        };
        let subs = store.subscriptions(c.number)?;
        Ok(Some((c, subs)))
    }

    /// The payment page for `c`: the one already open, or a new one. A client never has two pages
    /// or two subscriptions that can charge them.
    pub fn pay(&self, c: &Client, now: Moment) -> Result<String, Refusal> {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        for s in self.subscriptions(c)? {
            match s.state {
                State::Pending => {
                    let s = self.refresh(&s, now)?;
                    match s.state {
                        State::Pending if now < s.page_until - PAGE_REST => return Ok(s.page),
                        State::Pending => self.withdraw(s, now)?,
                        State::Active => return Err(already_paid()),
                        State::Cancelled | State::Dropped => {}
                    }
                }
                State::Active => {
                    let s = self.refresh(&s, now)?;
                    let paid = self.store().client(c.number)?.and_then(|c| c.paid_until);
                    if s.state == State::Active {
                        if paid.is_none_or(|t| t > now) {
                            return Err(already_paid());
                        }
                        // The card no longer pays: the old subscription must not charge later.
                        self.stop(s, now)?;
                    }
                }
                State::Cancelled | State::Dropped => {}
            }
        }
        if let Some(until) = self.store().client(c.number)?.and_then(|c| c.paid_until)
            && until > now
        {
            return Err(Refusal::Told(format!(
                "Уже оплачено до {0}. Нову підписку можна оформити після {0}.",
                date_text(until)
            )));
        }
        let page = self.bank.create(c.amount, &self.site, &c.key)?;
        self.store().save(&Subscription {
            id: page.subscription,
            client: c.number,
            page: page.address.clone(),
            page_until: now + PAGE_LIFE,
            state: State::Pending,
            paid: 0,
            failed: 0,
            created: now,
            checked: None,
            due: Some(now + 60),
        })?;
        tracing::info!(
            client = c.number,
            amount = c.amount,
            "відкрито сторінку оплати"
        );
        Ok(page.address)
    }

    /// Withdraws a page that ends soon, so a new one can be opened.
    fn withdraw(&self, mut s: Subscription, now: Moment) -> Result<(), Refusal> {
        if let Err(e) = self.bank.remove(&s.id)
            && now < s.page_until + PAGE_AFTER
        {
            tracing::warn!(client = s.client, "сторінку оплати не відкликано: {e}");
            return Err(Refusal::Told(
                "Попередня сторінка оплати ще закривається. Спробуйте за 15 хвилин.".into(),
            ));
        }
        s.state = State::Dropped;
        s.due = None;
        Ok(self.store().save(&s)?)
    }

    /// Stops the charges of a subscription.
    fn stop(&self, mut s: Subscription, now: Moment) -> Result<(), Refusal> {
        if let Err(e) = self.bank.cancel(&s.id) {
            // Perhaps it is cancelled already, at the bank itself.
            if self.refresh(&s, now)?.state == State::Cancelled {
                return Ok(());
            }
            return Err(e.into());
        }
        s.state = State::Cancelled;
        s.due = None;
        self.store().save(&s)?;
        tracing::info!(client = s.client, "підписку скасовано");
        Ok(())
    }

    /// Cancels what may still charge `c`. The paid time stays.
    pub fn cancel(&self, c: &Client, now: Moment) -> Result<(), Refusal> {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        for s in self.subscriptions(c)? {
            match s.state {
                State::Pending => {
                    let s = self.refresh(&s, now)?;
                    match s.state {
                        State::Pending => self.withdraw(s, now)?,
                        State::Active => self.stop(s, now)?,
                        State::Cancelled | State::Dropped => {}
                    }
                }
                State::Active => self.stop(s, now)?,
                State::Cancelled | State::Dropped => {}
            }
        }
        Ok(())
    }

    /// An order from the website: a client nobody has met yet. It opens no database and closes
    /// none; the operator links it to one.
    pub fn order(
        &self,
        package: &Package,
        place: Place,
        title: &str,
        contact: &str,
        now: Moment,
    ) -> Result<(String, String), Refusal> {
        let mut c = Client {
            number: 0,
            key: new_key()?,
            base: None,
            title: title.to_string(),
            contact: contact.to_string(),
            package: Some(package.code.clone()),
            place,
            amount: package.price(place),
            free_until: None,
            paid_until: None,
            ordered: true,
            created: now,
        };
        c.number = self.store().add(&c)?;
        match self.pay(&c, now) {
            Ok(page) => Ok((c.key, page)),
            Err(e) => {
                self.store().forget(c.number)?;
                Err(e)
            }
        }
    }

    /// The databases nobody has paid for. A database of several clients is open while one of them
    /// has paid.
    pub fn closed(&self, now: Moment) -> Result<List, String> {
        let store = self.store();
        let mut open: BTreeMap<String, bool> = BTreeMap::new();
        for c in store.clients()? {
            let Some(base) = c.base.clone() else {
                continue;
            };
            let over = match self.closes(&c) {
                Some(end) if end <= now => store.subscriptions(c.number)?.iter().all(|s| {
                    match s.state {
                        // Only an answer the bank gave after the end proves there was no charge.
                        State::Active | State::Pending => s.checked.is_some_and(|t| t >= end),
                        State::Cancelled | State::Dropped => true,
                    }
                }),
                Some(_) | None => false,
            };
            *open.entry(base).or_default() |= !over;
        }
        let closed: BTreeSet<String> = open
            .into_iter()
            .filter(|(_, open)| !open)
            .map(|(base, _)| base)
            .collect();
        Ok(List { closed })
    }
}

fn already_paid() -> Refusal {
    Refusal::Told("Підписку вже оформлено, гроші списуються щомісяця.".into())
}

/// A key of a page nobody can guess.
pub fn new_key() -> Result<String, String> {
    crate::random_text(&mut [0; 16])
}

fn state_after(s: &Subscription, report: &Report, now: Moment) -> State {
    let paid = report.paid > 0 || report.last_paid.is_some() || s.paid > 0;
    match (paid, report.cancelled) {
        (true, true) => State::Cancelled,
        (true, false) => State::Active,
        (false, true) => State::Dropped,
        (false, false) if now >= s.page_until + PAGE_AFTER => State::Dropped,
        (false, false) => State::Pending,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_ends_on_the_same_day_or_the_last_one() {
        let at = |t: &str| DateTime::parse_from_rfc3339(t).unwrap().timestamp();
        assert_eq!(
            month_after(at("2027-01-15T10:00:00Z")),
            at("2027-02-15T10:00:00Z")
        );
        assert_eq!(
            month_after(at("2027-01-31T10:00:00Z")),
            at("2027-02-28T10:00:00Z")
        );
    }

    #[test]
    fn every_answer_of_the_bank_has_its_state() {
        let s = Subscription {
            id: "s2".into(),
            client: 1,
            page: String::new(),
            page_until: 10_000,
            state: State::Pending,
            paid: 0,
            failed: 0,
            created: 0,
            checked: None,
            due: None,
        };
        let report = |cancelled, paid| Report {
            cancelled,
            paid,
            failed: 0,
            last_paid: None,
        };
        // the documentation does not say what the state of an unpaid page is: only a charge makes
        // a subscription active
        assert_eq!(state_after(&s, &report(false, 0), 9_000), State::Pending);
        assert_eq!(state_after(&s, &report(false, 0), 10_100), State::Pending);
        assert_eq!(state_after(&s, &report(false, 0), 11_000), State::Dropped);
        assert_eq!(state_after(&s, &report(true, 0), 9_000), State::Dropped);
        assert_eq!(state_after(&s, &report(false, 1), 9_000), State::Active);
        assert_eq!(state_after(&s, &report(true, 2), 9_000), State::Cancelled);
    }
}
