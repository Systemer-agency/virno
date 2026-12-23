//! [`Stamp`]: a moment as the program writes it into a database, the server's catalog and the journals: RFC 3339 in UTC with milliseconds (`2026-12-07T09:30:00.125Z`), a single format whose texts sort as the moments do. The stamp of an operation comes from the application's clock ([`crate::App::stamp`], `WriteCtx::stamp`: fixed for the print samples); [`Stamp::now`] is the machine's clock for services without an application (the server's catalog).

use chrono::{DateTime, Utc};

/// A moment written as text: RFC 3339 UTC with milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp(DateTime<Utc>);

impl Stamp {
    pub const FORMAT: &'static str = "%Y-%m-%dT%H:%M:%S%.3fZ";

    pub fn at(at: DateTime<Utc>) -> Stamp {
        Stamp(at)
    }

    /// The machine's clock, for a service without an application; an operation takes the clock of
    /// its application ([`crate::App::stamp`]).
    pub fn now() -> Stamp {
        Stamp(Utc::now())
    }

    /// The moment.
    pub fn moment(self) -> DateTime<Utc> {
        self.0
    }

    /// The stamp `d` earlier.
    #[must_use]
    pub fn before(self, d: chrono::Duration) -> Stamp {
        Stamp(self.0 - d)
    }

    /// The stamp `d` later.
    #[must_use]
    pub fn after(self, d: chrono::Duration) -> Stamp {
        Stamp(self.0 + d)
    }
}

impl std::fmt::Display for Stamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.format(Stamp::FORMAT))
    }
}

impl From<Stamp> for String {
    fn from(s: Stamp) -> String {
        s.to_string()
    }
}

impl rusqlite::ToSql for Stamp {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        Ok(rusqlite::types::ToSqlOutput::from(self.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_format_that_sorts_as_the_moments() {
        let t = DateTime::parse_from_rfc3339("2026-12-07T09:30:00.125+02:00")
            .unwrap()
            .with_timezone(&Utc);
        let s = Stamp::at(t);
        assert_eq!(s.to_string(), "2026-12-07T07:30:00.125Z");
        assert_eq!(
            DateTime::parse_from_rfc3339(&s.to_string()).unwrap(),
            s.moment()
        );
        let earlier = s.before(chrono::Duration::milliseconds(126));
        assert_eq!(earlier.to_string(), "2026-12-07T07:29:59.999Z");
        assert!(earlier.to_string() < s.to_string());
        assert_eq!(earlier.after(chrono::Duration::milliseconds(126)), s);
    }
}
