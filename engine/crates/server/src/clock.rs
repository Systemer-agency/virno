//! The clocks of the server process (rule `disallowed-methods`). This is the only place that reads
//! the machine clock for anything that is not an operation on a database: the time of a session, a
//! key or a log line ([`now`], through `engine::Stamp::now`) and the wall clock in the machine's
//! own time zone ([`local_now`]: the names of backups and log files, as the machine's administrator
//! reads them). An operation on a database takes the clock of its application (`App::now`), which a
//! test can stop.

use chrono::{DateTime, Local, Utc};

/// The current time (UTC) by the machine clock.
pub fn now() -> DateTime<Utc> {
    engine::Stamp::now().moment()
}

/// The machine's wall clock in its own time zone, not the Kyiv business time zone: backups and log
/// lines are named with the time the machine shows.
pub fn local_now() -> DateTime<Local> {
    Local::now()
}
