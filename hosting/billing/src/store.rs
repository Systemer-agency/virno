//! The database of the payment service: who pays for what, and the subscriptions at the bank. The
//! service and its commands open the same file at once.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::Moment;
use crate::packages::Place;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS client (
    number INTEGER PRIMARY KEY AUTOINCREMENT,
    key TEXT NOT NULL UNIQUE,
    base TEXT,
    title TEXT NOT NULL,
    contact TEXT NOT NULL,
    package TEXT,
    place TEXT NOT NULL,
    amount INTEGER NOT NULL CHECK (amount > 0),
    free_until INTEGER,
    paid_until INTEGER,
    ordered INTEGER NOT NULL,
    created INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS subscription (
    id TEXT PRIMARY KEY,
    client INTEGER NOT NULL REFERENCES client (number) ON DELETE CASCADE,
    page TEXT NOT NULL,
    page_until INTEGER NOT NULL,
    state TEXT NOT NULL,
    paid INTEGER NOT NULL DEFAULT 0,
    failed INTEGER NOT NULL DEFAULT 0,
    created INTEGER NOT NULL,
    checked INTEGER,
    due INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS subscription_client ON subscription (client);
CREATE INDEX IF NOT EXISTS subscription_due ON subscription (due);
";

/// Who pays: one line of the list of the operator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub number: i64,
    /// The secret part of the address of their page: whoever has it may pay and cancel.
    pub key: String,
    /// The id of the database on our server that is closed without a payment.
    pub base: Option<String>,
    /// The name of the database or of the company.
    pub title: String,
    pub contact: String,
    /// The code of the package; none when the operator named the amount.
    pub package: Option<String>,
    pub place: Place,
    /// Kopecks a month.
    pub amount: i64,
    pub free_until: Option<Moment>,
    pub paid_until: Option<Moment>,
    /// Came from the page of the website, not from the operator.
    pub ordered: bool,
    pub created: Moment,
}

impl Client {
    /// Until when they may work without another payment; `None`: nothing was agreed yet.
    pub fn until(&self) -> Option<Moment> {
        self.free_until.max(self.paid_until)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// The page is open, nothing is paid.
    Pending,
    /// Paid at least once; the bank goes on charging.
    Active,
    /// Paid at least once; no more charges.
    Cancelled,
    /// Never paid, and cannot be any more.
    Dropped,
}

impl State {
    const ALL: [State; 4] = [
        State::Pending,
        State::Active,
        State::Cancelled,
        State::Dropped,
    ];

    pub fn code(self) -> &'static str {
        match self {
            State::Pending => "pending",
            State::Active => "active",
            State::Cancelled => "cancelled",
            State::Dropped => "dropped",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subscription {
    pub id: String,
    pub client: i64,
    pub page: String,
    pub page_until: Moment,
    pub state: State,
    pub paid: i64,
    pub failed: i64,
    pub created: Moment,
    /// When the bank answered about it last.
    pub checked: Option<Moment>,
    /// When to ask the bank again; `None`: no need.
    pub due: Option<Moment>,
}

pub struct Store {
    conn: Connection,
}

type Got<T> = Result<T, String>;

fn told(e: rusqlite::Error) -> String {
    format!("база оплат: {e}")
}

fn client(row: &Row<'_>) -> rusqlite::Result<Client> {
    let place: String = row.get("place")?;
    Ok(Client {
        number: row.get("number")?,
        key: row.get("key")?,
        base: row.get("base")?,
        title: row.get("title")?,
        contact: row.get("contact")?,
        package: row.get("package")?,
        place: Place::of(&place).ok_or_else(|| unknown(&place))?,
        amount: row.get("amount")?,
        free_until: row.get("free_until")?,
        paid_until: row.get("paid_until")?,
        ordered: row.get("ordered")?,
        created: row.get("created")?,
    })
}

fn subscription(row: &Row<'_>) -> rusqlite::Result<Subscription> {
    let state: String = row.get("state")?;
    Ok(Subscription {
        id: row.get("id")?,
        client: row.get("client")?,
        page: row.get("page")?,
        page_until: row.get("page_until")?,
        state: State::ALL
            .into_iter()
            .find(|s| s.code() == state)
            .ok_or_else(|| unknown(&state))?,
        paid: row.get("paid")?,
        failed: row.get("failed")?,
        created: row.get("created")?,
        checked: row.get("checked")?,
        due: row.get("due")?,
    })
}

fn unknown(value: &str) -> rusqlite::Error {
    rusqlite::Error::InvalidColumnName(format!("невідоме значення {value}"))
}

impl Store {
    pub fn open(file: &Path) -> Got<Store> {
        let conn = Connection::open(file).map_err(told)?;
        conn.busy_timeout(Duration::from_secs(10)).map_err(told)?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(told)?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(told)?;
        conn.execute_batch(SCHEMA).map_err(told)?;
        Ok(Store { conn })
    }

    fn clients_where(&self, filter: &str, value: &dyn rusqlite::ToSql) -> Got<Vec<Client>> {
        let mut found = self
            .conn
            .prepare_cached(&format!(
                "SELECT * FROM client WHERE {filter} ORDER BY number"
            ))
            .map_err(told)?;
        let rows = found.query_map([value], client).map_err(told)?;
        rows.collect::<Result<_, _>>().map_err(told)
    }

    pub fn clients(&self) -> Got<Vec<Client>> {
        self.clients_where("number > ?1", &0)
    }

    pub fn client(&self, number: i64) -> Got<Option<Client>> {
        Ok(self.clients_where("number = ?1", &number)?.pop())
    }

    pub fn client_of_key(&self, key: &str) -> Got<Option<Client>> {
        Ok(self.clients_where("key = ?1", &key)?.pop())
    }

    /// Adds a client; its `number` is given here.
    pub fn add(&self, c: &Client) -> Got<i64> {
        self.conn
            .execute(
                "INSERT INTO client (key, base, title, contact, package, place, amount, free_until,
                 paid_until, ordered, created) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    c.key,
                    c.base,
                    c.title,
                    c.contact,
                    c.package,
                    c.place.code(),
                    c.amount,
                    c.free_until,
                    c.paid_until,
                    c.ordered,
                    c.created
                ],
            )
            .map_err(told)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn link(
        &self,
        number: i64,
        base: &str,
        title: &str,
        free_until: Option<Moment>,
    ) -> Got<()> {
        self.change(
            "UPDATE client SET base = ?2, title = ?3, free_until = ?4 WHERE number = ?1",
            params![number, base, title, free_until],
        )
    }

    pub fn free(&self, number: i64, until: Moment) -> Got<()> {
        self.change(
            "UPDATE client SET free_until = ?2 WHERE number = ?1",
            params![number, until],
        )
    }

    /// Prolongs the paid time; it never gets shorter.
    pub fn paid(&self, number: i64, until: Moment) -> Got<()> {
        self.change(
            "UPDATE client SET paid_until = max(coalesce(paid_until, ?2), ?2) WHERE number = ?1",
            params![number, until],
        )
    }

    pub fn forget(&self, number: i64) -> Got<()> {
        self.change("DELETE FROM client WHERE number = ?1", params![number])
    }

    /// Deletes the orders of the website nobody paid: the names and contacts in them are of no use.
    pub fn forget_unpaid(&self, before: Moment) -> Got<()> {
        self.change(
            "DELETE FROM client WHERE ordered AND base IS NULL AND paid_until IS NULL
             AND created < ?1 AND NOT EXISTS (SELECT 1 FROM subscription s
             WHERE s.client = client.number AND s.state <> 'dropped')",
            params![before],
        )
    }

    fn change(&self, sql: &str, values: impl rusqlite::Params) -> Got<()> {
        self.conn.execute(sql, values).map(|_| ()).map_err(told)
    }

    pub fn subscriptions(&self, client: i64) -> Got<Vec<Subscription>> {
        let mut found = self
            .conn
            .prepare_cached("SELECT * FROM subscription WHERE client = ?1 ORDER BY created, id")
            .map_err(told)?;
        let rows = found.query_map([client], subscription).map_err(told)?;
        rows.collect::<Result<_, _>>().map_err(told)
    }

    /// The subscription the bank has to be asked about first.
    pub fn next_due(&self, now: Moment) -> Got<Option<Subscription>> {
        self.conn
            .query_row(
                "SELECT * FROM subscription WHERE due <= ?1 ORDER BY due LIMIT 1",
                [now],
                subscription,
            )
            .optional()
            .map_err(told)
    }

    pub fn save(&self, s: &Subscription) -> Got<()> {
        self.change(
            "INSERT INTO subscription (id, client, page, page_until, state, paid, failed, created,
             checked, due) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (id) DO UPDATE SET state = excluded.state, paid = excluded.paid,
             failed = excluded.failed, checked = excluded.checked, due = excluded.due",
            params![
                s.id,
                s.client,
                s.page,
                s.page_until,
                s.state.code(),
                s.paid,
                s.failed,
                s.created,
                s.checked,
                s.due
            ],
        )
    }
}
