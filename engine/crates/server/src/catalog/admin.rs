//! The server administrator password in the catalog: the table `pri_server_admins` (one row: the
//! argon2id hash, a PHC string with its salt, and when and how it was set) and
//! `sys_server_auth_failures` (the failed attempts by network, /24 or /64, and those of every
//! network in an hour, one count for every process of the data directory). The password itself is
//! never stored here or in the journal, only its hash. `crate::server_admin` makes decisions based
//! on them.

use engine::Error;
use rusqlite::{Connection, OptionalExtension, params};

/// How the password came into the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum SetVia {
    /// The program: the first start or «Змінити пароль адміністратора програми».
    #[value(code = "UI")]
    Ui,
    /// `ledgerd server set-admin-password` on the machine.
    #[value(code = "CONSOLE")]
    Console,
}

/// The row of `pri_server_admins`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub password_hash: String,
    pub set_at: String,
    /// `UI` or `CONSOLE`.
    pub set_via: String,
}

/// The password stored in the catalog, if one was set.
pub fn stored(conn: &Connection) -> Result<Option<Stored>, Error> {
    Ok(conn
        .query_row(
            "SELECT password_hash, set_at, set_via FROM pri_server_admins WHERE id = 1",
            [],
            |r| {
                Ok(Stored {
                    password_hash: r.get(0)?,
                    set_at: r.get(1)?,
                    set_via: r.get(2)?,
                })
            },
        )
        .optional()?)
}

/// Writes the hash of a new password (`from` is the caller's address: `local` for this computer,
/// none for the console). The failed attempts are forgotten: a new password starts a new count.
pub fn store(
    conn: &Connection,
    password_hash: &str,
    via: SetVia,
    from: Option<&str>,
) -> Result<(), Error> {
    conn.execute(
        "INSERT INTO pri_server_admins(id, password_hash, set_at, set_via, set_from)
         VALUES (1, ?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET password_hash = excluded.password_hash,
             set_at = excluded.set_at, set_via = excluded.set_via, set_from = excluded.set_from",
        params![password_hash, stamp(crate::clock::now()), via.code(), from],
    )?;
    conn.execute("DELETE FROM sys_server_auth_failures", [])?;
    Ok(())
}

/// Failed attempts of a network before the first pause.
pub const FAILURES_BEFORE_PAUSE: u32 = crate::auth::FAILURES_BEFORE_PAUSE;
/// A count whose last failure is older than this starts again; its row is deleted.
const WINDOW: chrono::Duration = chrono::Duration::hours(24);
/// The most failed attempts from the network within [`GLOBAL_WINDOW`], whatever the addresses: a
/// guesser with many networks (a /48 of IPv6 is 65 536 networks /64) gets no more than this many
/// guesses an hour. This computer (`local`) is not counted in it, so guessers from the network
/// cannot lock out the user at the screen of `ledgerd app`.
pub const GLOBAL_FAILURES: u32 = 50;
/// The window of [`GLOBAL_FAILURES`].
const GLOBAL_WINDOW: chrono::Duration = chrono::Duration::hours(1);
/// The row that counts the failures of all networks.
const GLOBAL: &str = "*";

/// A row of `sys_server_auth_failures`: the failures and when the count started and last grew.
struct Count {
    failures: u32,
    first: chrono::DateTime<chrono::Utc>,
    last: chrono::DateTime<chrono::Utc>,
}

/// Reserves an attempt by `peer` before its password is checked, in the caller's transaction
/// (`BEGIN IMMEDIATE` of the catalog). The attempt is refused (1006) while its network is paused or
/// once the failures of the hour from the network reach [`GLOBAL_FAILURES`]. Otherwise it is
/// counted as a failure at once, so parallel guesses from all processes cannot all pass the check
/// before the first of them fails. A count is kept per network ([`crate::auth::peer_network`]: /24
/// of IPv4, /64 of IPv6), not per exact address. The pause after the 5th failure in a row is 30 s
/// and doubles with every further failure up to 15 min (`crate::auth::pause_after`, as for user
/// logins). A right password forgets the network's count ([`forget`]). Rows of counts older than
/// their window are deleted here. Returns the network's failures including this attempt.
pub fn reserve(conn: &Connection, peer: &str) -> Result<u32, Error> {
    let now = crate::clock::now();
    let network = crate::auth::peer_network(peer);
    conn.execute(
        "DELETE FROM sys_server_auth_failures WHERE (peer = ?1 AND last_at < ?2) OR last_at < ?3",
        params![GLOBAL, stamp(now - GLOBAL_WINDOW), stamp(now - WINDOW)],
    )?;
    let row = |key: &str| -> Result<Option<Count>, Error> {
        conn.query_row(
            "SELECT failures, first_at, last_at FROM sys_server_auth_failures WHERE peer = ?1",
            [key],
            |r| {
                Ok((
                    r.get::<_, u32>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?
        .map(|(failures, first, last)| {
            Ok(Count {
                failures,
                first: parse(&first)?,
                last: parse(&last)?,
            })
        })
        .transpose()
    };
    let counted_globally = network != "local";
    let global = if counted_globally {
        row(GLOBAL)?.filter(|c| now.signed_duration_since(c.first) <= GLOBAL_WINDOW)
    } else {
        None
    };
    if let Some(c) = &global
        && c.failures >= GLOBAL_FAILURES
    {
        let left = (c.first + GLOBAL_WINDOW)
            .signed_duration_since(now)
            .num_seconds()
            .max(1);
        return Err(paused_globally(left));
    }
    let own = row(&network)?;
    let fresh = own
        .as_ref()
        .is_none_or(|c| now.signed_duration_since(c.last) > WINDOW);
    if let Some(c) = &own
        && !fresh
        && let Some(pause) = crate::auth::pause_after(c.failures)
    {
        let until = c.last
            + chrono::Duration::from_std(pause)
                .map_err(|e| Error::internal(format!("пауза спроб: {e}")))?;
        if until > now {
            let left = until.signed_duration_since(now).num_seconds().max(1);
            return Err(paused(left));
        }
    }
    let failures = match own {
        Some(c) if !fresh => c.failures.saturating_add(1),
        // The first failure of the network, or of a count a day old.
        Some(_) | None => 1,
    };
    let upsert =
        "INSERT INTO sys_server_auth_failures(peer, failures, first_at, last_at) VALUES (?1, ?2, ?3, ?3)
         ON CONFLICT(peer) DO UPDATE SET failures = excluded.failures, last_at = excluded.last_at,
             first_at = CASE WHEN excluded.failures = 1 THEN excluded.first_at ELSE first_at END";
    conn.execute(upsert, params![network, failures, stamp(now)])?;
    if counted_globally {
        let n = match &global {
            Some(c) => c.failures.saturating_add(1),
            // The first failure of the hour.
            None => 1,
        };
        conn.execute(upsert, params![GLOBAL, n, stamp(now)])?;
    }
    Ok(failures)
}

/// A right password of `peer`: the failures of its network are forgotten, and its attempt is
/// taken back from the count of the hour.
pub fn forget(conn: &Connection, peer: &str) -> Result<(), Error> {
    let network = crate::auth::peer_network(peer);
    conn.execute(
        "DELETE FROM sys_server_auth_failures WHERE peer = ?1",
        [&network],
    )?;
    if network != "local" {
        conn.execute(
            "UPDATE sys_server_auth_failures SET failures = failures - 1 WHERE peer = ?1 AND failures > 0",
            [GLOBAL],
        )?;
    }
    Ok(())
}

/// 1006 «try again in N s» when the failures of the hour from the network reached the bound.
fn paused_globally(seconds: i64) -> Error {
    Error::business(format!(
        "Забагато невдалих спроб пароля адміністратора програми з мережі. Спробуйте через {seconds} с"
    ))
}

/// 1006 «try again in N s».
fn paused(seconds: i64) -> Error {
    Error::business(format!(
        "Забагато невдалих спроб пароля адміністратора програми. Спробуйте через {seconds} с"
    ))
}

fn stamp(at: chrono::DateTime<chrono::Utc>) -> String {
    engine::Stamp::at(at).to_string()
}

/// A moment the catalog wrote ([`stamp`]). Any other text is a damaged row: an error, not «no
/// failure».
fn parse(at: &str) -> Result<chrono::DateTime<chrono::Utc>, Error> {
    chrono::DateTime::parse_from_rfc3339(at)
        .map(|t| t.with_timezone(&chrono::Utc))
        .map_err(|e| Error::internal(format!("sys_server_auth_failures: час «{at}» — {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Connection {
        let mut c = store::open_in_memory().unwrap();
        super::super::schema::migrate(&mut c).unwrap();
        c
    }

    #[test]
    fn one_row_of_the_hash() {
        let c = catalog();
        assert_eq!(stored(&c).unwrap(), None);
        store(&c, "$argon2id$first", SetVia::Ui, Some("local")).unwrap();
        store(&c, "$argon2id$second", SetVia::Console, None).unwrap();
        let s = stored(&c).unwrap().unwrap();
        assert_eq!(s.password_hash, "$argon2id$second");
        assert_eq!(s.set_via, "CONSOLE");
        let rows: i64 = c
            .query_row("SELECT count(*) FROM pri_server_admins", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }

    /// Five failures pass, the sixth attempt waits; another address is not paused; a new
    /// password forgets every count.
    #[test]
    fn failures_of_an_address_pause_it() {
        let c = catalog();
        for n in 1..=FAILURES_BEFORE_PAUSE {
            assert_eq!(reserve(&c, "192.0.2.1").unwrap(), n);
        }
        let e = reserve(&c, "192.0.2.1").unwrap_err();
        assert_eq!(e.code(), 1006);
        assert!(e.to_string().contains("Спробуйте через"), "{e}");
        assert_eq!(reserve(&c, "198.51.100.2").unwrap(), 1);
        forget(&c, "198.51.100.2").unwrap();
        assert_eq!(reserve(&c, "198.51.100.2").unwrap(), 1);
        store(&c, "$argon2id$x", SetVia::Console, None).unwrap();
        assert_eq!(reserve(&c, "192.0.2.1").unwrap(), 1);
    }

    /// 50 addresses of one /64 are one network, paused after the budget of one address, not 50
    /// budgets; another /64 is counted separately.
    #[test]
    fn the_addresses_of_one_network_share_a_count() {
        let c = catalog();
        let mut refused = 0;
        for i in 1..=50 {
            match reserve(&c, &format!("2001:db8:1:2::{i:x}")) {
                Ok(n) => assert_eq!(n, i),
                Err(e) => {
                    assert_eq!(e.code(), 1006, "{e}");
                    refused += 1;
                }
            }
        }
        assert_eq!(refused, 50 - FAILURES_BEFORE_PAUSE);
        assert_eq!(reserve(&c, "2001:db8:1:3::1").unwrap(), 1);
        for i in 1..=FAILURES_BEFORE_PAUSE {
            assert_eq!(reserve(&c, &format!("198.51.100.{i}")).unwrap(), i);
        }
        assert_eq!(
            reserve(&c, "198.51.100.77").unwrap_err().code(),
            1006,
            "the /24 is paused"
        );
    }

    /// Whatever the networks, there are at most [`GLOBAL_FAILURES`] failures an hour; they do not
    /// lock out this computer; once the hour has passed, the count starts again.
    #[test]
    fn the_failures_of_every_network_have_a_budget_an_hour() {
        let c = catalog();
        for i in 0..GLOBAL_FAILURES {
            reserve(&c, &format!("2001:db8:{i:x}::1")).unwrap();
        }
        let e = reserve(&c, "2001:db8:ffff::1").unwrap_err();
        assert_eq!(e.code(), 1006);
        assert!(e.to_string().contains("з мережі"), "{e}");
        assert_eq!(reserve(&c, "local").unwrap(), 1);
        // an hour later
        c.execute(
            "UPDATE sys_server_auth_failures SET first_at = '2020-01-01T00:00:00.000Z', last_at = '2020-01-01T00:00:00.000Z' WHERE peer = '*'",
            [],
        )
        .unwrap();
        assert_eq!(reserve(&c, "2001:db8:ffff::1").unwrap(), 1);
    }

    /// The rows of counts older than their window are deleted: the table does not grow with
    /// the addresses that ever guessed.
    #[test]
    fn old_counts_are_deleted() {
        let c = catalog();
        for peer in ["192.0.2.0/24", "198.51.100.0/24"] {
            c.execute(
                "INSERT INTO sys_server_auth_failures(peer, failures, first_at, last_at)
                 VALUES (?1, 3, '2020-01-01T00:00:00.000Z', '2020-01-01T00:00:00.000Z')",
                [peer],
            )
            .unwrap();
        }
        reserve(&c, "203.0.113.1").unwrap();
        let peers: Vec<String> = c
            .prepare("SELECT peer FROM sys_server_auth_failures ORDER BY peer")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(peers, ["*", "203.0.113.0/24"]);
    }

    /// A count whose last failure is a day old starts again.
    #[test]
    fn an_old_count_starts_again() {
        let c = catalog();
        c.execute(
            "INSERT INTO sys_server_auth_failures(peer, failures, first_at, last_at)
             VALUES ('192.0.2.0/24', 9, '2020-01-01T00:00:00.000Z', '2020-01-01T00:00:00.000Z')",
            [],
        )
        .unwrap();
        assert_eq!(reserve(&c, "192.0.2.1").unwrap(), 1);
    }
}
