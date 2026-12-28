//! The limits of the visitors and who holds which copy: memory of the process only, like the copies
//! themselves, which a start of the server deletes.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use engine::Error;
use engine::kernel::Id;
use serde_json::Value;

use crate::companies::{Company, Story};

/// How much one visitor and all of them together may take.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Copies at once.
    pub copies: usize,
    /// Copies of one address in [`Limits::day`].
    pub copies_of_address: usize,
    /// Entries of one address in [`Limits::day`], the shared sample included.
    pub entries_of_address: usize,
    pub day: Duration,
    /// A copy is deleted this long after the last action in it.
    pub idle: Duration,
    /// A copy is deleted at this age in any case.
    pub age: Duration,
    /// New documents of one copy.
    pub documents: u32,
    /// Writes of one copy, new documents included.
    pub writes: u32,
    /// How much the file of a copy may grow.
    pub growth: u64,
    /// Calls of one address in a minute. The client makes a few dozen when it opens a page.
    pub calls: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            copies: 100,
            copies_of_address: 10,
            entries_of_address: 60,
            day: Duration::from_secs(24 * 60 * 60),
            idle: Duration::from_secs(2 * 60 * 60),
            age: Duration::from_secs(24 * 60 * 60),
            documents: 100,
            writes: 1000,
            growth: 40 * 1024 * 1024,
            calls: 1200,
        }
    }
}

/// The key of a session: the digest of its token, so the memory holds no token.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Token(String);

impl Token {
    pub fn of(token: &str) -> Token {
        Token(server::auth::sha256_hex(token))
    }
}

/// The address the limits count: one IPv4 address, the /64 of an IPv6 one, which a provider gives
/// to one household.
pub fn address(peer: &str) -> String {
    match peer.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V6(v6)) if v6.to_ipv4_mapped().is_none() => {
            server::auth::peer_network(peer)
        }
        Ok(_) | Err(_) => peer.to_string(),
    }
}

/// A call the window makes by itself, which does not keep a copy alive: a tab left open would hold
/// it for good.
pub fn is_background(method: &str, params: &Value) -> bool {
    params.get("background").and_then(Value::as_bool) == Some(true)
        || matches!(method, "changes.since" | "presence.set" | "auth.status.get")
}

/// Whether the call creates a document: `doc.new` and `doc.copy` give a draft its id at once, and a
/// version it gets with its first save.
pub fn is_new_document(method: &str, params: &Value) -> bool {
    method == "doc.save"
        && params["doc"]["version"]
            .as_u64()
            .is_none_or(|version| version == 0)
}

/// A prepared sample company.
#[derive(Debug, Clone)]
pub struct Sample {
    /// The months it is filled with.
    pub story: Story,
    /// Its database, which everybody may look at.
    pub base: String,
    /// The user of the shared sample, with the role «Лише перегляд».
    pub viewer: Id,
    /// The user of a copy, its administrator: only they may close a month. What an administrator
    /// could do to the server is closed for every visitor ([`crate::Guests`]).
    pub owner: Id,
    /// The file the copies are made from.
    pub file: PathBuf,
    pub size: u64,
}

/// A copy of one visitor.
#[derive(Debug, Clone)]
struct Copy {
    base: String,
    /// The file and the size it may reach.
    file: PathBuf,
    most: u64,
    made: Instant,
    seen: Instant,
    documents: u32,
    writes: u32,
    /// The visitor pressed «Вийти».
    left: bool,
}

#[derive(Debug, Default)]
struct Visits {
    copies: VecDeque<Instant>,
    entries: VecDeque<Instant>,
    /// The minute being counted and the calls in it.
    minute: Option<Instant>,
    calls: u32,
}

/// What the server knows of its visitors.
#[derive(Debug, Default)]
pub struct Desk {
    samples: HashMap<Company, Sample>,
    copies: HashMap<Token, Copy>,
    /// Copies being made: they already count among [`Limits::copies`].
    making: usize,
    visits: HashMap<String, Visits>,
    /// The number of the next copy.
    number: u64,
}

const MINUTE: Duration = Duration::from_secs(60);

impl Desk {
    pub fn sample(&self, company: Company) -> Option<&Sample> {
        self.samples.get(&company)
    }

    pub fn prepared(&mut self, company: Company, sample: Sample) {
        self.samples.insert(company, sample);
    }

    /// Counts a call of `address`.
    pub fn count_call(&mut self, address: &str, now: Instant) {
        let v = self.visits.entry(address.to_string()).or_default();
        if v.minute.is_none_or(|m| now.duration_since(m) >= MINUTE) {
            v.minute = Some(now);
            v.calls = 0;
        }
        v.calls = v.calls.saturating_add(1);
    }

    /// Refuses a message of an address that made too many calls in this minute.
    pub fn admit(&self, address: &str, now: Instant, limits: &Limits) -> Result<(), Error> {
        let over = self.visits.get(address).is_some_and(|v| {
            v.calls >= limits.calls && v.minute.is_some_and(|m| now.duration_since(m) < MINUTE)
        });
        if over {
            return Err(Error::business(
                "Забагато запитів до демо з вашої адреси. Зачекайте хвилину",
            ));
        }
        Ok(())
    }

    /// Counts an entry of `address`; an error when it had too many today.
    pub fn enter(&mut self, address: &str, now: Instant, limits: &Limits) -> Result<(), Error> {
        let v = self.visits.entry(address.to_string()).or_default();
        forget(&mut v.entries, now, limits.day);
        if v.entries.len() >= limits.entries_of_address {
            return Err(Error::business(
                "З вашої адреси демо сьогодні вже відкривали багато разів. Спробуйте завтра або напишіть нам",
            ));
        }
        v.entries.push_back(now);
        Ok(())
    }

    /// Takes a place for a new copy of `address` and gives its number; `None` when there is no
    /// place or the address had its copies. The place is given back by [`Desk::made`] or
    /// [`Desk::not_made`].
    pub fn take_place(&mut self, address: &str, now: Instant, limits: &Limits) -> Option<u64> {
        if self.copies.len() + self.making >= limits.copies {
            return None;
        }
        let v = self.visits.entry(address.to_string()).or_default();
        forget(&mut v.copies, now, limits.day);
        if v.copies.len() >= limits.copies_of_address {
            return None;
        }
        v.copies.push_back(now);
        self.making += 1;
        self.number += 1;
        Some(self.number)
    }

    pub fn not_made(&mut self, address: &str) {
        self.making = self.making.saturating_sub(1);
        if let Some(v) = self.visits.get_mut(address) {
            v.copies.pop_back();
        }
    }

    pub fn made(&mut self, token: Token, base: String, file: PathBuf, most: u64, now: Instant) {
        self.making = self.making.saturating_sub(1);
        self.copies.insert(
            token,
            Copy {
                base,
                file,
                most,
                made: now,
                seen: now,
                documents: 0,
                writes: 0,
                left: false,
            },
        );
    }

    /// Whether the session works in a copy of its own.
    pub fn holds(&self, token: &Token) -> bool {
        self.copies.contains_key(token)
    }

    /// The visitor did something.
    pub fn touch(&mut self, token: &Token, now: Instant) {
        if let Some(c) = self.copies.get_mut(token) {
            c.seen = now;
        }
    }

    /// The visitor signs out: the copy is not needed any more.
    pub fn leave(&mut self, token: &Token) {
        if let Some(c) = self.copies.get_mut(token) {
            c.left = true;
        }
    }

    /// Counts a write in the copy of `token`; an error when the copy is used up.
    pub fn write(
        &mut self,
        token: &Token,
        new_document: bool,
        limits: &Limits,
    ) -> Result<(), Error> {
        let Some(c) = self.copies.get_mut(token) else {
            return Ok(());
        };
        if new_document && c.documents >= limits.documents {
            return Err(Error::business(format!(
                "У демо можна створити до {} документів. Щоб почати знову, вийдіть і відкрийте нову копію",
                limits.documents
            )));
        }
        let grown = std::fs::metadata(&c.file).is_ok_and(|m| m.len() > c.most);
        if c.writes >= limits.writes || grown {
            return Err(Error::business(
                "Цю копію демо вичерпано. Щоб почати знову, вийдіть і відкрийте нову копію",
            ));
        }
        c.writes += 1;
        if new_document {
            c.documents += 1;
        }
        Ok(())
    }

    /// Takes away the copies nobody works in and gives their databases to delete; forgets the
    /// addresses of yesterday.
    pub fn expired(&mut self, now: Instant, limits: &Limits) -> Vec<String> {
        let mut out = Vec::new();
        self.copies.retain(|_, c| {
            let keep = !c.left
                && now.duration_since(c.seen) < limits.idle
                && now.duration_since(c.made) < limits.age;
            if !keep {
                out.push(c.base.clone());
            }
            keep
        });
        self.visits.retain(|_, v| {
            forget(&mut v.copies, now, limits.day);
            forget(&mut v.entries, now, limits.day);
            !v.copies.is_empty()
                || !v.entries.is_empty()
                || v.minute.is_some_and(|m| now.duration_since(m) < MINUTE)
        });
        out
    }
}

fn forget(times: &mut VecDeque<Instant>, now: Instant, after: Duration) {
    while times
        .front()
        .is_some_and(|t| now.duration_since(*t) >= after)
    {
        times.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn small() -> Limits {
        Limits {
            copies: 3,
            copies_of_address: 2,
            entries_of_address: 4,
            documents: 2,
            writes: 4,
            calls: 5,
            ..Limits::default()
        }
    }

    fn copy(desk: &mut Desk, token: &str, now: Instant) {
        desk.made(
            Token::of(token),
            format!("base-{token}"),
            "none".into(),
            1,
            now,
        );
    }

    #[test]
    fn places_end_for_an_address_and_for_the_server() {
        let (mut desk, l, t) = (Desk::default(), small(), Instant::now());
        assert_eq!(desk.take_place("a", t, &l), Some(1));
        assert_eq!(desk.take_place("a", t, &l), Some(2));
        assert_eq!(
            desk.take_place("a", t, &l),
            None,
            "two copies of one address"
        );
        // the places being made count already
        assert_eq!(desk.take_place("b", t, &l), Some(3));
        assert_eq!(desk.take_place("c", t, &l), None, "the server is full");
        // a copy that failed gives its place back to the server and to the address
        desk.not_made("a");
        assert_eq!(desk.take_place("a", t, &l), Some(4));
        // the next day the address has its copies again, once there is a place
        for (i, token) in ["1", "2", "3"].into_iter().enumerate() {
            assert_eq!(desk.copies.len(), i);
            copy(&mut desk, token, t);
        }
        let tomorrow = t + l.day;
        assert_eq!(desk.take_place("a", tomorrow, &l), None);
        assert_eq!(desk.expired(tomorrow, &l).len(), 3);
        assert!(desk.take_place("a", tomorrow, &l).is_some());
    }

    #[test]
    fn a_copy_lives_while_it_is_used_and_not_longer_than_its_age() {
        let (mut desk, l, t) = (Desk::default(), Limits::default(), Instant::now());
        copy(&mut desk, "x", t);
        let mut now = t;
        while now.duration_since(t) + l.idle / 2 < l.age {
            now += l.idle / 2;
            desk.touch(&Token::of("x"), now);
            assert!(desk.expired(now, &l).is_empty());
        }
        now += l.idle / 2;
        assert_eq!(desk.expired(now, &l), ["base-x"], "a day is the end");
        copy(&mut desk, "y", t);
        assert!(desk.expired(t + l.idle / 2, &l).is_empty());
        assert_eq!(desk.expired(t + l.idle, &l), ["base-y"], "nobody used it");
        copy(&mut desk, "z", t);
        desk.leave(&Token::of("z"));
        assert_eq!(desk.expired(t, &l), ["base-z"], "the visitor left");
        assert!(!desk.holds(&Token::of("z")));
    }

    #[test]
    fn documents_writes_and_bytes_of_a_copy_end() {
        let (mut desk, l, t) = (Desk::default(), small(), Instant::now());
        copy(&mut desk, "x", t);
        let x = Token::of("x");
        assert!(desk.write(&x, true, &l).is_ok());
        assert!(desk.write(&x, true, &l).is_ok());
        let refused = desk.write(&x, true, &l).unwrap_err().to_string();
        assert!(refused.contains("до 2 документів"), "{refused}");
        assert!(desk.write(&x, false, &l).is_ok(), "other writes go on");
        assert!(desk.write(&x, false, &l).is_ok());
        assert!(desk.write(&x, false, &l).is_err());
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "12345").unwrap();
        desk.made(Token::of("big"), "b".into(), file.path().into(), 4, t);
        assert!(desk.write(&Token::of("big"), false, &l).is_err());
    }

    #[test]
    fn calls_and_entries_of_an_address_are_counted() {
        let (mut desk, l, t) = (Desk::default(), small(), Instant::now());
        for _ in 0..l.calls {
            assert!(desk.admit("a", t, &l).is_ok());
            desk.count_call("a", t);
        }
        assert!(desk.admit("a", t, &l).is_err());
        assert!(desk.admit("b", t, &l).is_ok(), "another address");
        assert!(desk.admit("a", t + MINUTE, &l).is_ok(), "the next minute");
        for _ in 0..l.entries_of_address {
            assert!(desk.enter("a", t, &l).is_ok());
        }
        assert!(desk.enter("a", t, &l).is_err());
        assert!(desk.enter("a", t + l.day, &l).is_ok());
        // yesterday's addresses take no memory
        desk.expired(t + l.day * 3, &l);
        assert!(desk.visits.is_empty());
    }

    #[test]
    fn what_counts_as_an_action_and_as_a_new_document() {
        assert!(is_background("changes.since", &json!({})));
        assert!(is_background("doc.list", &json!({"background": true})));
        assert!(!is_background("doc.list", &json!({})));
        assert!(is_new_document("doc.save", &json!({"doc": {}})));
        assert!(is_new_document(
            "doc.save",
            &json!({"doc": {"id": "1", "version": 0}})
        ));
        assert!(!is_new_document(
            "doc.save",
            &json!({"doc": {"id": "1", "version": 2}})
        ));
        assert!(!is_new_document("doc.post", &json!({"id": "1"})));
    }

    #[test]
    fn a_household_is_one_address() {
        assert_eq!(address("203.0.113.7"), "203.0.113.7");
        assert_eq!(address("2001:db8:1:2:3::9"), address("2001:db8:1:2:4::1"));
        assert_ne!(address("2001:db8:1:2::1"), address("2001:db8:1:3::1"));
    }
}
