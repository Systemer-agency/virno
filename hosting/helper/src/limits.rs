//! How much the helper may be asked: every question costs the owner of the server money. The
//! counts are memory of the process, so a restart begins them again.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use engine::Error;

/// The requests to the provider: a question takes one and one more for every step in which the
/// helper reads something.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Of the whole server in [`Limits::day`] (`VIRNO_HELPER_DAILY`).
    pub daily: u32,
    /// The share of one person in `daily`: one of so many.
    pub share: u32,
    pub day: Duration,
    /// Requests waiting for the provider at once. Each holds a turn of the server
    /// (`server::SERVER_JOBS`), so they are few.
    pub at_once: usize,
    /// Of them, of one person: two windows.
    pub at_once_of_person: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            daily: 1000,
            share: 3,
            day: Duration::from_secs(24 * 60 * 60),
            at_once: 8,
            at_once_of_person: 2,
        }
    }
}

impl Limits {
    /// Requests of one person in a day.
    fn of_person(&self) -> u32 {
        // saturate: a server with a small limit still lets a person ask once
        self.daily
            .checked_div(self.share)
            .unwrap_or_default()
            .max(1)
    }
}

#[derive(Debug, Default)]
struct Person {
    asked: u32,
    waiting: usize,
}

#[derive(Debug, Default)]
struct Counts {
    /// When the day being counted began.
    since: Option<Instant>,
    asked: u32,
    people: HashMap<String, Person>,
}

/// Who asked how much today and who waits now.
#[derive(Debug, Default, Clone)]
pub struct Desk(Arc<Mutex<Counts>>);

/// A request being made: its place is given back when this is dropped.
#[derive(Debug)]
pub struct Turn {
    desk: Desk,
    person: String,
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(p) = self.desk.counts().people.get_mut(&self.person) {
            p.waiting = p.waiting.saturating_sub(1);
        }
    }
}

impl Desk {
    fn counts(&self) -> MutexGuard<'_, Counts> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts a request of `person` and takes a place for it, or says why there is none.
    pub fn take(&self, person: &str, now: Instant, limits: &Limits) -> Result<Turn, Error> {
        let mut counts = self.counts();
        let c = &mut *counts;
        if c.since.is_none_or(|s| now.duration_since(s) >= limits.day) {
            c.since = Some(now);
            c.asked = 0;
            // Who waits now stays: the place is given back later.
            c.people.retain(|_, p| {
                p.asked = 0;
                p.waiting > 0
            });
        }
        if c.people.values().map(|p| p.waiting).sum::<usize>() >= limits.at_once {
            return Err(Error::business(
                "Помічник зараз відповідає іншим. Спробуйте за хвилину",
            ));
        }
        if c.asked >= limits.daily {
            return Err(Error::business(
                "На сьогодні запитання до помічника на цьому сервері вичерпано. Спробуйте завтра або зверніться до адміністратора сервера",
            ));
        }
        let p = c.people.entry(person.to_string()).or_default();
        if p.waiting >= limits.at_once_of_person {
            return Err(Error::business(
                "Помічник ще відповідає на попереднє запитання",
            ));
        }
        if p.asked >= limits.of_person() {
            return Err(Error::business(
                "На сьогодні ваші запитання до помічника вичерпано. Спробуйте завтра",
            ));
        }
        p.asked += 1;
        p.waiting += 1;
        c.asked += 1;
        Ok(Turn {
            desk: self.clone(),
            person: person.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small() -> Limits {
        Limits {
            daily: 9,
            at_once: 3,
            ..Limits::default()
        }
    }

    fn refusal(r: Result<Turn, Error>) -> String {
        r.unwrap_err().to_string()
    }

    #[test]
    fn a_person_has_a_share_and_the_next_day_has_it_again() {
        let (desk, l, t) = (Desk::default(), small(), Instant::now());
        for _ in 0..3 {
            desk.take("a", t, &l).unwrap();
        }
        assert!(refusal(desk.take("a", t, &l)).contains("ваші запитання"));
        assert!(
            desk.take("b", t, &l).is_ok(),
            "another person has their own"
        );
        assert!(desk.take("a", t + l.day, &l).is_ok());
    }

    #[test]
    fn the_server_has_a_limit_for_everybody() {
        let (desk, l, t) = (Desk::default(), small(), Instant::now());
        for person in ["a", "b", "c"] {
            for _ in 0..3 {
                desk.take(person, t, &l).unwrap();
            }
        }
        assert!(refusal(desk.take("d", t, &l)).contains("на цьому сервері"));
    }

    #[test]
    fn places_are_few_and_come_back() {
        let (desk, l, t) = (Desk::default(), small(), Instant::now());
        let first = desk.take("a", t, &l).unwrap();
        let _second = desk.take("a", t, &l).unwrap();
        assert!(refusal(desk.take("a", t, &l)).contains("попереднє"));
        let _other = desk.take("b", t, &l).unwrap();
        assert!(refusal(desk.take("c", t, &l)).contains("іншим"));
        drop(first);
        assert!(desk.take("a", t, &l).is_ok());
        // a new day does not lose the places taken before it
        assert!(
            refusal(desk.take("c", t + l.day, &l).and_then(|_held| {
                let _one = desk.take("c", t + l.day, &l)?;
                desk.take("d", t + l.day, &l)
            }))
            .contains("іншим")
        );
    }

    #[test]
    fn the_smallest_limit_still_lets_ask() {
        let one = Limits {
            daily: 1,
            ..Limits::default()
        };
        assert!(Desk::default().take("a", Instant::now(), &one).is_ok());
    }
}
