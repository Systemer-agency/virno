//! Periodic information registers (`pri_core_info_records`): exchange rates, the record of the accounting
//! policy and any module data with a validity date (e.g. HR data). Values are JSON. The typed
//! accounting policy is [`crate::accounting::policy`].

use chrono::NaiveDate;
use kernel::{Amount, CurAmount, Currency, FxRate, Id, Rate};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};

use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::integrity::LockedRow;
use crate::platform::ledger::columns::InfoRecordRow;
use crate::platform::meta::info_meta::Overlap;
use crate::platform::sql::{self, Sql};
use crate::typed::{AnyDocRef, BookColumns};

/// Register of exchange rates: `d1` = currency code, value `{"rate": "41.2500"}`.
pub const EXCHANGE_RATES: &str = "exchange_rate";
/// Register of accounting policies per organization.
pub const ACCOUNTING_POLICY: &str = "accounting_policy";

/// The core API registers that are not in `meta.infoRegisters`: each record is a whole typed object
/// of the core (the accounting policy, [`crate::accounting::policy`]), written and read only
/// through that API (`set_policy`, `ReadCtx::policy`), not dimensions and values for the report
/// builder. They are declared here so that D11 does not reject their records
/// ([`undeclared_info_text`]).
const CORE_API_REGISTERS: &[&str] = &[ACCOUNTING_POLICY];

/// The refusal of a new record of an information register no module of the application declares
/// (D11): «Регістр відомостей «…» не оголошує жоден модуль програми: запис не
/// виконано».
pub fn undeclared_info_text(register: &str) -> String {
    format!("Регістр відомостей «{register}» не оголошує жоден модуль програми: запис не виконано")
}
/// National currency code.
pub const UAH: &str = "UAH";

/// The database's exchange rates (the register [`EXCHANGE_RATES`]; НП(С)БО 21 п. 4–5: an operation
/// in a currency is valued at the NBU rate on its date) as [`FxRate`]: an amount in a currency
/// becomes hryvnias only at that currency's rate, and a rate is never zero.
///
/// ```no_run
/// # fn f(ctx: &engine::ReadCtx<'_>, date: chrono::NaiveDate) -> engine::Result<()> {
/// use kernel::{Amount, CurAmount, Currency};
/// let uah = ctx.rates().to_uah(CurAmount::new(Amount::from_int(100), Currency::USD), date)?;
/// # let _ = uah; Ok(()) }
/// ```
#[derive(Clone, Copy)]
pub struct Rates<'r> {
    ctx: &'r ReadCtx<'r>,
}

impl Rates<'_> {
    /// The rate of `currency` in force on `date` (1 for the hryvnia), or `None` if no rate is set.
    /// A record without a positive rate is an error.
    pub fn opt(&self, currency: Currency, date: NaiveDate) -> Result<Option<FxRate>> {
        if currency.is_uah() {
            return Ok(Some(FxRate::uah()));
        }
        currency_in_use(currency, date)?;
        match self
            .ctx
            .slice_last(EXCHANGE_RATES, None, date, &[currency.as_str()])?
        {
            None => Ok(None),
            Some(rec) => rate_of_record(currency.as_str(), &rec).map(Some),
        }
    }

    /// The rate of `currency` in force on `date`; without one, the error «Курс валюти … не
    /// встановлено» ([`ReadCtx::rate`]).
    pub fn on(&self, currency: Currency, date: NaiveDate) -> Result<FxRate> {
        self.opt(currency, date)?.ok_or_else(|| {
            Error::business(format!(
                "Курс валюти {currency} на {} не встановлено",
                kernel::format_date_ua(date)
            ))
        })
    }

    /// The hryvnias of an amount in a currency at the rate of its currency on `date`, to the
    /// kopeck ([`FxRate::convert`]); the hryvnia as it is.
    pub fn to_uah(&self, cur: CurAmount, date: NaiveDate) -> Result<Amount> {
        let rate = self.on(cur.currency(), date)?;
        Ok(FxRate::convert(rate, cur)?)
    }

    /// [`Rates::to_uah`] at a rate already read (by its code: the old [`ReadCtx::rate`]).
    fn in_uah_at(&self, cur: CurAmount, rate: Rate) -> Result<Amount> {
        let rate =
            FxRate::entered(cur.currency(), rate).map_err(|e| Error::business(e.to_string()))?;
        Ok(FxRate::convert(rate, cur)?)
    }
}

/// A currency withdrawn before `date` (ISO 4217 List Three, [`Currency::in_use_on`]: the kuna since
/// 02.2023) has no rate on that date: it is an error, not the last rate it had, because an amount
/// in it on that date is not a currency amount. Every rate read goes through this one check
/// ([`Rates::opt`], [`ReadCtx::rate_opt`], `fx::rate_on`).
pub(crate) fn currency_in_use(currency: Currency, date: NaiveDate) -> Result<()> {
    match currency.withdrawn() {
        Some(since) if !currency.in_use_on(date) => Err(Error::business(format!(
            "Валюту «{currency}» вилучено з обігу в {since} (ISO 4217, перелік вилучених валют): \
             курсу НБУ на {} немає. Залишки й розрахунки в ній переведіть у валюту, що її замінила",
            kernel::format_date_ua(date)
        ))),
        Some(_) | None => Ok(()),
    }
}

/// [`currency_in_use`] for a code from the old string API: a code that is not in ISO 4217 is left
/// to the rate read (which finds no record and says so).
pub(crate) fn code_in_use(currency: &str, date: NaiveDate) -> Result<()> {
    if let Ok(c) = Currency::parse(currency.trim()) {
        currency_in_use(c, date)?;
    }
    Ok(())
}

/// The rate in an [`EXCHANGE_RATES`] record: positive, or an error naming the record's currency and
/// date (НП(С)БО 21 п. 5: hryvnias are the currency amount times the rate, so a record without a
/// rate gives none, not zero).
fn rate_of_record(currency: &str, rec: &InfoRecord) -> Result<FxRate> {
    let text = match rec.value.get("rate") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    };
    let code = Currency::parse(currency).map_err(|e| Error::business(e.to_string()))?;
    FxRate::parse(code, &text, Some(rec.period)).map_err(|_| {
        Error::business(format!(
            "Запис курсу валюти {currency} від {} не має додатного курсу («{text}»): \
             встановіть курс на цю дату",
            kernel::format_date_ua(rec.period)
        ))
    })
}

/// Which records [`WriteCtx::delete_info_records`] removes by their writer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoSource {
    /// Every record.
    Any,
    /// The records written by a recorder (a document, a closing step on its document).
    Recorded,
    /// The records set by hand (without a recorder).
    Manual,
}

/// A stored information record.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoRecord {
    pub register: String,
    pub org: Option<Id>,
    /// Validity start date.
    pub period: NaiveDate,
    pub dims: [Option<String>; 3],
    pub value: Value,
    pub recorder: Option<Id>,
}

fn dims3(dims: &[&str]) -> [Option<String>; 3] {
    let mut out: [Option<String>; 3] = Default::default();
    for (i, d) in dims.iter().take(3).enumerate() {
        out[i] = if d.is_empty() {
            None
        } else {
            Some(d.to_string())
        };
    }
    out
}

/// How many leading dimensions `d` fixes. Conditions on them use the key index
/// `pri_core_info_records__ix_key` (register, organization, `d1`, `d2`, `d3`, period).
/// `(?n IS NULL OR dN = ?n)` alone uses the index only for the register and the organization and
/// reads every record of the register (1 375 readings of 5 700 prices in a re-closing of a retail
/// database). A given dimension is not empty ([`dims3`]), so `coalesce(dN, '') = ?n` is then the
/// same condition. The query text depends on this count, not on the values.
fn leading(d: &[Option<String>; 3]) -> usize {
    d.iter().take_while(|v| v.is_some()).count()
}

/// The positions of a record's columns in a row read with the `SELECT` generated from its
/// declaration ([`InfoRecordRow`], [`crate::platform::ledger::columns::column_at`]), computed at
/// compile time.
mod place {
    use crate::platform::ledger::columns::{BookColumns, InfoRecordRow, column_at};

    const fn at(name: &str) -> usize {
        column_at(<InfoRecordRow<'static> as BookColumns>::COLUMNS, name)
    }

    pub const REGISTER: usize = at("register");
    pub const ORG: usize = at("org_id");
    pub const PERIOD: usize = at("period");
    /// The three dimensions `d1…d3`.
    pub const DIMS: [usize; 3] = [at("d1"), at("d2"), at("d3")];
    pub const VALUE: usize = at("value");
    pub const RECORDER: usize = at("recorder_id");

    /// The name of the column at `place`.
    pub fn name(place: usize) -> &'static str {
        <InfoRecordRow<'static> as BookColumns>::COLUMNS[place].name
    }
}

/// A record from a row read with [`COLS`] ([`place`]).
fn row_to_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<InfoRecord> {
    let value: String = r.get(place::VALUE)?;
    Ok(InfoRecord {
        register: r.get(place::REGISTER)?,
        org: r.get(place::ORG)?,
        period: r.get(place::PERIOD)?,
        dims: [
            r.get(place::DIMS[0])?,
            r.get(place::DIMS[1])?,
            r.get(place::DIMS[2])?,
        ],
        // A value that is not JSON means a damaged record, never a record without a value: a norm,
        // a price or a policy would read as blank.
        value: serde_json::from_str(&value).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(
                place::VALUE,
                rusqlite::types::Type::Text,
                Box::new(e),
            )
        })?,
        recorder: r.get(place::RECORDER)?,
    })
}

/// Every column of the record declaration, as read by [`row_to_record`].
const COLS: &str = <InfoRecordRow<'static> as BookColumns>::SELECT;

/// Conditions on the dimensions passed as parameters from `?first` (`dims3`: `NULL` means not
/// given). A given dimension must be equal; the `leading` ones ([`leading`]) are also matched
/// through the key index, with `coalesce(dN, '') = ?n`, the same condition for a non-empty
/// dimension.
fn dims_cond(first: usize, leading: usize) -> Sql {
    let mut conds = Vec::new();
    for (i, &d) in place::DIMS.iter().enumerate() {
        conds.push(crate::sql!(
            "({ph} IS NULL OR {d} = {ph})",
            ph = sql::ph(first + i),
            d = sql::col(place::name(d)),
        ));
    }
    for (i, &d) in place::DIMS.iter().enumerate().take(leading) {
        conds.push(crate::sql!(
            "{} = {}",
            sql::index_key(place::name(d)),
            sql::ph(first + i)
        ));
    }
    Sql::join(conds, " AND ")
}

/// A record's key: the unique index `pri_core_info_records__ix_key` without the recorder, with
/// register ?1, organization ?2, period ?3 and dimensions ?4…?6 (a null is `''`).
fn key_cond() -> &'static Sql {
    static SQL: std::sync::OnceLock<Sql> = std::sync::OnceLock::new();
    SQL.get_or_init(|| {
        let mut conds = vec![
            Sql::lit("register = ?1"),
            crate::sql!(
                "{} = COALESCE(?2,'')",
                sql::index_key(place::name(place::ORG))
            ),
            Sql::lit("period = ?3"),
        ];
        for (i, &d) in place::DIMS.iter().enumerate() {
            conds.push(crate::sql!(
                "{} = COALESCE({},'')",
                sql::index_key(place::name(d)),
                sql::ph(4 + i)
            ));
        }
        Sql::join(conds, " AND ")
    })
}

impl ReadCtx<'_> {
    /// Latest record with `period <= at` (spec `slice_last`). `dims` filter positions `d1..d3`
    /// (a shorter slice leaves the remaining dimensions unfiltered).
    pub fn slice_last(
        &self,
        register: &str,
        org: Option<&Id>,
        at: NaiveDate,
        dims: &[&str],
    ) -> Result<Option<InfoRecord>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "slice_last");
        crate::platform::verdict::capture::note_info(self.capture_key(), register, org);
        let d = dims3(dims);
        // A superseding register keeps records of several documents under one key, and the latest
        // document wins (by its date, then its place in the day; a record entered by hand comes
        // before every document). An exclusive register has one record per key, so there is no tie
        // to break.
        let superseding = match self.app().info_register_def(register).map(|d| d.overlap) {
            Some(Overlap::SupersededByLater) => true,
            Some(Overlap::Exclusive) | None => false,
        };
        let n = leading(&d);
        // The whole key: the caller fixes every dimension the register declares, so the dimensions
        // after them are empty in every record of the register. Told this, the key index gives the
        // key's periods in order, and the latest one is a single index step rather than a walk over
        // every version of the key (otherwise a form reading a currency rate would slow down with
        // every day of rates).
        let whole = n < 3
            && self
                .app()
                .info_register_def(register)
                .is_some_and(|def| def.dims.len() == n);
        // The text by the leading dimensions, the whole key and the tie-break: made once each.
        static SQL: [std::sync::OnceLock<String>; 16] = [const { std::sync::OnceLock::new() }; 16];
        let sql = SQL[(usize::from(superseding) * 4 + n) * 2 + usize::from(whole)].get_or_init(|| {
            // The shared order of records under one key and date: needed only where a key holds
            // several documents.
            let later = if superseding { LATEST_FIRST } else { "" };
            let mut conds = vec![dims_cond(4, n)];
            if whole {
                for &dim in place::DIMS.iter().skip(n) {
                    conds.push(crate::sql!("{} = ''", sql::index_key(place::name(dim))));
                }
            }
            format!(
                "SELECT {COLS} FROM pri_core_info_records WHERE register = ?1 AND {org_key} = COALESCE(?2,'') AND period <= ?3
                 AND {dims}
                 ORDER BY period DESC{later} LIMIT 1",
                org_key = sql::index_key("org_id"),
                dims = Sql::join(conds, " AND ").sql_text(),
            )
        });
        let org_s = org.map(|o| o.to_string());
        Ok(self
            .conn()
            .prepare_cached(sql)?
            .query_row(
                params![register, org_s, at, d[0], d[1], d[2]],
                row_to_record,
            )
            .optional()?)
    }

    /// All records of a register (optionally for an organization and dimension prefix),
    /// ordered by period.
    pub fn info_history(
        &self,
        register: &str,
        org: Option<&Id>,
        dims: &[&str],
    ) -> Result<Vec<InfoRecord>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "info_history");
        crate::platform::verdict::capture::note_info(self.capture_key(), register, org);
        let d = dims3(dims);
        // The text by the leading dimensions: made once each.
        static SQL: [std::sync::OnceLock<String>; 4] = [const { std::sync::OnceLock::new() }; 4];
        let n = leading(&d);
        let sql = SQL[n].get_or_init(|| {
            let order = Sql::join(
                std::iter::once(place::PERIOD)
                    .chain(place::DIMS)
                    .map(|c| Sql::lit(place::name(c))),
                ", ",
            );
            format!(
                "SELECT {COLS} FROM pri_core_info_records WHERE register = ?1 AND {org_key} = COALESCE(?2,'')
                 AND {dims}
                 ORDER BY {order}{EARLIEST_FIRST}",
                org_key = sql::index_key("org_id"),
                dims = dims_cond(3, n).sql_text(),
                order = order.sql_text(),
            )
        });
        let org_s = org.map(|o| o.to_string());
        let mut stmt = self.conn().prepare_cached(sql)?;
        let rows = stmt.query_map(params![register, org_s, d[0], d[1], d[2]], row_to_record)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Exchange rate of a currency on a date (UAH → 1). Fails when no rate is set.
    pub fn rate(&self, currency: &str, date: NaiveDate) -> Result<Rate> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "rate");
        self.rate_opt(currency, date)?.ok_or_else(|| {
            Error::business(format!(
                "Курс валюти {currency} на {} не встановлено",
                kernel::format_date_ua(date)
            ))
        })
    }

    /// The exchange rate, if set. A rate record without a positive rate is an error, not a zero
    /// rate that would silently give zero hryvnias ([`Rates::opt`]).
    pub fn rate_opt(&self, currency: &str, date: NaiveDate) -> Result<Option<Rate>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "rate_opt");
        if currency.is_empty() || currency == UAH {
            return Ok(Some(Rate::from_int(1)));
        }
        code_in_use(currency, date)?;
        let Some(rec) = self.slice_last(EXCHANGE_RATES, None, date, &[currency])? else {
            return Ok(None);
        };
        rate_of_record(currency, &rec).map(|r| Some(r.rate()))
    }

    /// Converts an amount in `currency` into UAH at the rate on `date` (the old form of
    /// [`Rates::to_uah`], kept until its callers move to [`CurAmount`]).
    pub fn to_uah(&self, currency: &str, amount: Amount, date: NaiveDate) -> Result<Amount> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "to_uah");
        if currency.is_empty() || currency == UAH {
            return Ok(amount);
        }
        let rate = self.rate(currency, date)?;
        match Currency::parse(currency) {
            Ok(c) => self.rates().in_uah_at(CurAmount::new(amount, c), rate),
            // A code that is not ISO 4217 has no rate either: `rate` above failed already; kept for
            // the shape of the function.
            Err(e) => Err(Error::business(e.to_string())),
        }
    }

    /// Typed access to the database's exchange rates ([`Rates`]): `ctx.rates().to_uah(cur, date)`.
    pub fn rates(&self) -> Rates<'_> {
        Rates { ctx: self }
    }

    /// The rate of `currency` recorded exactly from `date`, which a new rate from that day replaces
    /// (not the rate in force, which may date from an earlier day).
    pub fn rate_recorded_on(&self, currency: &str, date: NaiveDate) -> Result<Option<Rate>> {
        Ok(self
            .slice_last(EXCHANGE_RATES, None, date, &[currency])?
            .filter(|r| r.period == date)
            .and_then(|r| r.value.get("rate").cloned())
            .map(serde_json::from_value)
            .transpose()?)
    }

    /// What setting the rate `rate` of `currency` from `date` changes: the rate recorded from that
    /// day that it replaces, and a warning (field `date`) for each organization whose period is
    /// locked on that day. Rates are shared by the whole database, and month closing depends on
    /// them (the fingerprint of a closed month takes the `pri_core_info_records` records without an
    /// organization, `feed_ledger_inputs`). So a new rate in a closed period leaves the closed
    /// months from that day «потребує перезакриття» (the revaluation of currency items changes
    /// there), while documents of the closed period keep the entries posted at the old rate until
    /// the lock date is moved back (1002 on reposting). The rate is set anyway, like other
    /// reference data of a closed period (the organization's card, a regulatory parameter): a wrong
    /// rate must be correctable, and the correction needs a reclosing. A `rate` equal to the
    /// recorded one changes nothing and gives no warning; `None` gives the effects of any new
    /// value.
    pub fn rate_change(
        &self,
        currency: &str,
        date: NaiveDate,
        rate: Option<Rate>,
    ) -> Result<RateChange> {
        let before = self.rate_recorded_on(currency, date)?;
        if rate.is_some() && before == rate {
            return Ok(RateChange {
                before,
                warnings: crate::notice::Notices::default(),
            });
        }
        let locks: Vec<(Id, NaiveDate)> = {
            let mut stmt = self.conn().prepare_cached(
                "SELECT org_id, lock_date FROM pri_core_period_locks WHERE lock_date >= ?1 ORDER BY org_id",
            )?;
            let rows = stmt.query_map([date], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut warnings = crate::notice::Notices::default();
        for (org, lock) in locks {
            let name = self
                .catalog_item_opt(&org)?
                .map(|o| o.name)
                .unwrap_or_default();
            warnings.put(crate::platform::notice::Notice::new(
                crate::platform::notices::PlatformNotice::RateInClosedPeriod,
                format!(
                    "Курс {currency} з {} діє в закритому періоді організації «{name}» (дата заборони змін {}): закриті місяці з {} по {} потребуватимуть перезакриття — зміниться переоцінка валютних статей. Документи закритого періоду лишаються проведеними за попереднім курсом: перепровести їх можна лише після перенесення дати заборони змін",
                    kernel::format_date_ua(date),
                    kernel::format_date_ua(lock),
                    kernel::format_date_ua(date),
                    kernel::format_date_ua(lock),
                ),
            )
            .at("date"));
        }
        Ok(RateChange { before, warnings })
    }
}

/// What a new exchange rate changes ([`ReadCtx::rate_change`]).
#[derive(Debug, Clone, PartialEq)]
pub struct RateChange {
    /// The rate recorded from the same day, which the new one replaces; `None` if the date is new.
    pub before: Option<Rate>,
    /// The closed periods the rate falls into (the rate is set anyway).
    pub warnings: crate::notice::Notices,
}

/// `engine.info_written_by_owner`: only the module that registered a periodic information register
/// writes its records («записи похідних джерел обмежено»: `set_info` — лише власник info-регістру).
pub const INFO_WRITTEN_BY_OWNER: &str = "engine.info_written_by_owner";

/// Who writes an information record: the module whose code writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum InfoWriter {
    /// A module's code (that of the RPC method, calculator or step); `""` for the accounting core.
    Module(String),
    /// The posting of a document of the module (its movement set): the owner of a register may
    /// let documents of a capability record it through its port
    /// ([`AppBuilder::document_records_info`]).
    Document { module: String, doc_type: String },
    /// Unknown (a write outside a module call: a test, a database seeder) or a trial pass: not
    /// judged.
    Unknown,
}

/// The information registers documents of other modules record through a port of the owner
/// ([`AppBuilder::document_records_info`]): (capability, register, the declaring module).
#[derive(Debug, Default)]
pub(crate) struct InfoRecorders(Vec<(crate::meta::capabilities::Capability, String, String)>);

impl crate::app::AppBuilder {
    /// Lets the postings of document types with `cap` (from any module) record the current module's
    /// information registers `registers`. The owner writes them into such a document's movement set
    /// through its port (the retail price of a shop set by a purchase received into it,
    /// `RetailPricing::record_price`), as [`AppBuilder::document_moves`] does for an accumulation
    /// register. Only the module that registered a register can let others record it
    /// (`engine.info_written_by_owner`).
    pub(crate) fn document_records_info(
        &mut self,
        cap: impl Into<crate::meta::capabilities::Capability>,
        registers: &[&str],
    ) -> &mut Self {
        let cap = cap.into();
        let module = self.current_module().to_string();
        let list = &mut self.slot_mut::<InfoRecorders>().0;
        for r in registers {
            list.push((cap.clone(), r.to_string(), module.clone()));
        }
        self
    }
}

/// The shared order of an information register's records under one key and date
/// ([`Overlap::SupersededByLater`]): by the recorder document's date, then its place in the day; a
/// record entered by hand comes before every document. It is appended to the `ORDER BY` of every
/// read of the records (the last record of a key, in [`WriteCtx::slice_last`]-like reads; the query
/// API, `ledger::query`: the slice and the history; the history, [`ReadCtx::info_history`]), so
/// that all of them take the same one of two records under one key. `recorder_id` is a column of
/// the query's table: the subqueries read only `pri_core_documents`.
pub(crate) const LATEST_FIRST: &str = ", (SELECT d.date FROM pri_core_documents d WHERE d.id = recorder_id) DESC NULLS LAST, (SELECT d.seq FROM pri_core_documents d WHERE d.id = recorder_id) DESC NULLS LAST";

/// [`ReadCtx::slice_last`] as a correlated subquery of a read (`ledger::query`: the derived value
/// of an analytic type on a report date): the value at a path in the latest record of a register
/// under an organization and dimensions with `period <= at` (without `at`, any record), taking the
/// latest document first ([`LATEST_FIRST`]). The parameters (register, path, date, in this order)
/// go into the query once, and [`LatestValue::subquery`] gives a subquery per key. The column names
/// are those of the declaration ([`InfoRecordRow`]).
pub(crate) struct LatestValue {
    register: Sql,
    value: Sql,
    at: Option<Sql>,
}

impl LatestValue {
    /// The alias of the records in the subquery.
    const ALIAS: &str = "r";
    /// The value column of the declaration (`place::VALUE`), qualified by [`Self::ALIAS`]: what
    /// the caller reads its `value` from.
    pub(crate) const VALUE: &str = "r.value";

    /// `value` is the caller's expression over [`Self::VALUE`], given the parameters that follow
    /// the register's: the part of the value that the subquery returns (the query layer reads a key
    /// of it).
    pub(crate) fn new(
        p: &mut crate::platform::ledger::registers::SqlParams,
        register: &str,
        value: impl FnOnce(&mut crate::platform::ledger::registers::SqlParams) -> Sql,
        at: Option<NaiveDate>,
    ) -> Self {
        debug_assert_eq!(
            format!("{}.{}", Self::ALIAS, place::name(place::VALUE)),
            Self::VALUE
        );
        let register_ph = p.push(register.to_string());
        let value = value(p);
        Self {
            register: crate::sql!("{register_ph}"),
            value,
            at: at.map(|d| crate::sql!("{}", p.push(d.format("%Y-%m-%d").to_string()))),
        }
    }

    /// The subquery for one key: the organization `org` and the dimensions `dims`
    /// (`(place, piece)`: the dimension `d1…d3` at `place` equals the piece). The pieces are the
    /// caller's SQL (columns of the outer row, parameters). The organization and dimensions are
    /// compared the way the key index `pri_core_info_records__ix_key` stores them,
    /// `coalesce(…, '')`, with the piece stripped of its column's affinity (`+piece`; a `NULL`
    /// piece matches no record, as with equality). A plain `r.d1 = …`, or an outer-row column with
    /// `TEXT` affinity compared against the index expression, which has none, would use the index
    /// only for the register and read all of its records for every outer row ([`leading`]; 32,7 s →
    /// 0,08 s on 17 thousand sides of a demo database and 3 thousand records).
    pub(crate) fn subquery(&self, org: &Sql, dims: &[(usize, &Sql)]) -> Sql {
        let r = Self::ALIAS;
        let key = |at: usize, piece: &Sql| {
            crate::sql!(
                "coalesce({r}.{}, '') = +{}",
                sql::col(place::name(at)),
                piece.sql_text()
            )
        };
        let mut conds = vec![
            crate::sql!(
                "{r}.{} = {}",
                sql::col(place::name(place::REGISTER)),
                self.register.sql_text()
            ),
            key(place::ORG, org),
        ];
        for &(d, piece) in dims {
            conds.push(key(place::DIMS[d], piece));
        }
        let period = sql::col(place::name(place::PERIOD));
        if let Some(at) = &self.at {
            conds.push(crate::sql!("{r}.{period} <= {}", at.sql_text()));
        }
        crate::sql!(
            "(SELECT {} FROM pri_core_info_records {r} WHERE {} ORDER BY {r}.{period} DESC{LATEST_FIRST} LIMIT 1)",
            self.value.sql_text(),
            Sql::join(conds, " AND ").sql_text()
        )
    }
}

/// [`LATEST_FIRST`] the other way round: the earliest first (a history in its order).
pub(crate) const EARLIEST_FIRST: &str = ", (SELECT d.date FROM pri_core_documents d WHERE d.id = recorder_id) ASC NULLS FIRST, (SELECT d.seq FROM pri_core_documents d WHERE d.id = recorder_id) ASC NULLS FIRST";

/// An information register record to write: its key (register, organization, period and dimensions)
/// and who writes it, a document (`recorder`, the only holder of the key in an exclusive register,
/// [`Overlap`]) or the core API or a manual entry (`None`). It is the only argument of
/// [`WriteCtx::write_info`], so a key cannot be passed without its writer.
pub(crate) struct InfoWrite<'a> {
    pub(crate) register: &'a str,
    pub(crate) org: Option<&'a Id>,
    pub(crate) period: NaiveDate,
    pub(crate) dims: &'a [&'a str],
    pub(crate) recorder: Option<AnyDocRef>,
    /// The version of the module that writes it ([`super::writer::author`]).
    pub(crate) author: super::writer::Author,
    /// Whether the calculators that read the register replay their keys; `false` if the caller has
    /// compared the records and the calculators read the same from the new one as from the one in
    /// force.
    pub(crate) replays: bool,
}

impl<'a> WriteCtx<'a> {
    /// Runs `f` as code of `module` (the module of the RPC method the dispatcher or
    /// [`WriteCtx::call_method`] calls): a direct [`WriteCtx::set_info`] inside is written by
    /// that module ([`INFO_WRITTEN_BY_OWNER`]).
    pub(crate) fn as_module<R>(
        &mut self,
        module: &str,
        f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
    ) -> Result<R> {
        self.integrity_state()
            .ledger
            .modules
            .push(module.to_string());
        // Raw SQL inside also runs as the module's (the guard of module tables).
        let acting = self.app().acting_of(module);
        let result = crate::platform::acting::enter(acting, || f(self));
        self.integrity_state().ledger.modules.pop();
        result
    }

    /// The writer of a direct `set_info`: the derived writer currently open (a calculator, a
    /// closing step), otherwise the module of the call.
    fn direct_info_writer(&mut self) -> InfoWriter {
        use crate::platform::ledger::derived::DerivedWriter;
        let app = self.app();
        let scope = self.integrity_state().ledger.scopes.last().cloned();
        match scope {
            Some(DerivedWriter::Trial) => InfoWriter::Unknown,
            Some(DerivedWriter::Calculator { code, .. }) => app
                .calculator_module(&code)
                .map_or(InfoWriter::Unknown, |m| InfoWriter::Module(m.to_string())),
            Some(DerivedWriter::Step { code, .. }) => app
                .closing_step_module(&code)
                .map_or(InfoWriter::Unknown, |m| InfoWriter::Module(m.to_string())),
            // `Extension::after` records the registers of the extension's module
            Some(DerivedWriter::After { module, .. }) => InfoWriter::Module(module),
            None => self
                .integrity_state()
                .ledger
                .modules
                .last()
                .cloned()
                .map_or(InfoWriter::Unknown, InfoWriter::Module),
        }
    }

    /// The writer of the records in a movement set written for `recorder` with `source`: the
    /// calculator or closing step of the source, otherwise the module of the recorder's document
    /// type.
    pub(crate) fn movement_info_writer(&self, recorder: &Id, source: &str) -> Result<InfoWriter> {
        let app = self.app();
        if let Some(m) = app.calculator_module(source) {
            return Ok(InfoWriter::Module(m.to_string()));
        }
        if let Some(m) = app.closing_step_module(source) {
            return Ok(InfoWriter::Module(m.to_string()));
        }
        let ty: Option<String> = self
            .conn()
            .prepare_cached("SELECT type FROM pri_core_documents WHERE id = ?1")?
            .query_row([recorder], |r| r.get(0))
            .optional()?;
        Ok(ty
            .and_then(|t| app.document_meta(&t).map(|m| (m.module.clone(), t)))
            .map_or(InfoWriter::Unknown, |(module, doc_type)| {
                InfoWriter::Document { module, doc_type }
            }))
    }

    /// [`INFO_WRITTEN_BY_OWNER`]: the writer must be the module that registered the register (`AppBuilder::info_register`) or the posting of a document whose capability the owner lets record it ([`AppBuilder::document_records_info`]). A register that nobody registered has no owner to protect and is not judged here: D11 rejects a new record of it ([`WriteCtx::write_info`]), and records that an older program left in a database may still be deleted.
    pub(crate) fn judge_info_writer(
        &mut self,
        register: &str,
        org: Option<&Id>,
        period: NaiveDate,
        recorder: Option<&Id>,
        writer: &InfoWriter,
    ) -> Result<()> {
        let app = self.app();
        if CORE_API_REGISTERS.contains(&register) {
            // The core API writes them through `set_core_info`, which is not judged, so any writer
            // judged here (a module, a calculator, a step, a posting, a context without a module)
            // writes around that API.
            return self.core_api_register_written(register, org, period, recorder, writer);
        }
        let Some(owner) = app.info_register_module(register) else {
            return Ok(());
        };
        let writer = match writer {
            InfoWriter::Unknown => return Ok(()),
            InfoWriter::Module(m) => m,
            InfoWriter::Document { module, doc_type } => {
                let let_record = app.slot::<InfoRecorders>().is_some_and(|l| {
                    l.0.iter().any(|(cap, r, by)| {
                        r == register && by == owner && app.document_has(doc_type, cap.clone())
                    })
                });
                if let_record {
                    return Ok(());
                }
                module
            }
        };
        if owner == writer.as_str() {
            return Ok(());
        }
        let name = |m: &str| -> String {
            if m.is_empty() {
                "ядро обліку".to_string()
            } else {
                app.modules().iter().find(|i| i.code == m).map_or_else(
                    || format!("модуль «{m}»"),
                    |i| format!("модуль «{}»", i.label),
                )
            }
        };
        let label = app
            .info_register_def(register)
            .map_or_else(|| register.to_string(), |d| d.label.clone());
        let text = format!(
            "Запис регістру відомостей «{label}» робить {}, а регістр веде {}",
            name(writer),
            name(owner)
        );
        let mut finding = crate::platform::integrity::Finding::new(text)
            .at(period)
            .key(json!({"register": register, "writer": writer}))
            .details(json!({"register": register, "writer": writer, "owner": owner}));
        if let Some(o) = org {
            finding = finding.org(*o);
        }
        if let Some(r) = recorder {
            finding = finding.document(*r);
        }
        self.write_rule_violation(
            INFO_WRITTEN_BY_OWNER,
            finding,
            Error::internal(format!(
                "регістр відомостей «{register}» пише не його власник (`{writer}`)"
            )),
        )
    }

    /// [`INFO_WRITTEN_BY_OWNER`] for a core API register ([`CORE_API_REGISTERS`]): its record is a
    /// whole typed object (the accounting policy) that the API checks and that recalculations
    /// depend on (`set_policy` invalidates the cost), so a bare `set_info`, `delete_info_records`
    /// or a posting's `set.info` is a defect in the program.
    fn core_api_register_written(
        &mut self,
        register: &str,
        org: Option<&Id>,
        period: NaiveDate,
        recorder: Option<&Id>,
        writer: &InfoWriter,
    ) -> Result<()> {
        let who = match writer {
            InfoWriter::Module(m) | InfoWriter::Document { module: m, .. } => {
                format!("модуль «{m}»")
            }
            InfoWriter::Unknown => "код без модуля".to_string(),
        };
        let text = format!(
            "Регістр відомостей «{register}» веде API ядра: облікову політику пише лише API ядра \
             (`policy.set`, `set_policy`), а запис напряму робить {who}"
        );
        let mut finding = crate::platform::integrity::Finding::new(text.clone())
            .at(period)
            .key(json!({"register": register, "writer": who}))
            .details(json!({"register": register, "writer": who, "owner": "engine"}));
        if let Some(o) = org {
            finding = finding.org(*o);
        }
        if let Some(r) = recorder {
            finding = finding.document(*r);
        }
        self.write_rule_violation(INFO_WRITTEN_BY_OWNER, finding, Error::internal(text))
    }

    /// Inserts or replaces the record for (register, org, dims, period). Only the module that
    /// registered the register writes it ([`INFO_WRITTEN_BY_OWNER`]), that is, the module of the
    /// RPC method, calculator or closing step that is writing now.
    pub fn set_info(
        &mut self,
        register: &str,
        org: Option<&Id>,
        period: NaiveDate,
        dims: &[&str],
        value: Value,
        recorder: Option<&Id>,
    ) -> Result<()> {
        let writer = self.direct_info_writer();
        self.judge_info_writer(register, org, period, recorder, &writer)?;
        let author = self.info_author(&writer)?;
        self.write_info(
            InfoWrite {
                register,
                org,
                period,
                dims,
                recorder: recorder.copied().map(AnyDocRef),
                author,
                replays: true,
            },
            value,
        )
    }

    /// [`WriteCtx::set_info`] of a register of the accounting core by the API of the core
    /// itself (the accounting policy, the exchange rates, the status of Дія Сіті), whichever
    /// module calls that API.
    pub(crate) fn set_core_info(
        &mut self,
        register: &str,
        org: Option<&Id>,
        period: NaiveDate,
        dims: &[&str],
        value: Value,
    ) -> Result<()> {
        self.write_core_info(register, org, period, dims, value, true)
    }

    /// [`WriteCtx::set_core_info`] for a record that gives the books nothing new (the details of
    /// the order on the accounting policy): the caller has compared what the accounting reads from
    /// it with the record in force, so no calculator replays its keys. Otherwise saving a policy
    /// from 1 January in a full database would replay the cost of every item of the year for
    /// minutes, whatever was changed in it.
    pub(crate) fn restate_core_info(
        &mut self,
        register: &str,
        org: Option<&Id>,
        period: NaiveDate,
        dims: &[&str],
        value: Value,
    ) -> Result<()> {
        self.write_core_info(register, org, period, dims, value, false)
    }

    fn write_core_info(
        &mut self,
        register: &str,
        org: Option<&Id>,
        period: NaiveDate,
        dims: &[&str],
        value: Value,
        replays: bool,
    ) -> Result<()> {
        // The core API writes it, regardless of which module calls it.
        let author = self.author_of("")?;
        self.write_info(
            InfoWrite {
                register,
                org,
                period,
                dims,
                recorder: None,
                author,
                replays,
            },
            value,
        )
    }

    /// Writes the record (the caller checks the owner). D11: a register that no module declares
    /// (`AppBuilder::info_register`) and that is not a core API register ([`CORE_API_REGISTERS`])
    /// is rejected (1006, [`undeclared_info_text`]). Every path of a new record comes through here:
    /// `set_info`, the core API and the movement set of a posting, a calculator or a closing step.
    /// Reading and deleting records already in a database are not rejected.
    pub(crate) fn write_info(&mut self, write: InfoWrite<'_>, value: Value) -> Result<()> {
        // The decomposition of the sides reads the rules of the analytics once per transaction: a
        // new rule is seen by the next entry.
        if write.register == crate::platform::analytics::registers::ANALYTICS_RULES {
            self.integrity_state().ledger.analytics.clear();
        }
        let InfoWrite {
            register,
            org,
            period,
            dims,
            recorder,
            author,
            replays,
        } = write;
        let recorder: Option<&Id> = recorder.as_ref().map(|r| &r.0);
        if self.app().info_register_module(register).is_none()
            && !CORE_API_REGISTERS.contains(&register)
        {
            return Err(Error::refused(
                undeclared_info_text(register),
                json!({"kind": "UNDECLARED_INFO_REGISTER", "register": register}),
            ));
        }
        if crate::platform::analytics::registers::ORG_REQUIRED.contains(&register) && org.is_none()
        {
            let label = self
                .app()
                .info_register_def(register)
                // saturate: a register that no module declares has no label, so the message names
                // its code
                .map_or(register, |d| d.label.as_str())
                .to_string();
            let text = format!(
                "Відомість «{label}» ведеться за організацією: запис без організації потрапив би до кожної організації бази"
            );
            let finding = crate::platform::integrity::Finding::new(text.clone())
                .at(period)
                .key(json!({"register": register, "period": period}))
                .details(json!({"register": register, "period": period}));
            self.write_rule_violation(
                crate::platform::analytics::rules::ANALYTICS_REGISTER_ORG,
                finding,
                Error::validation(text),
            )?;
        }
        self.check_json_integers(register, org, &value.to_string())?;
        let d = dims3(dims);
        let org_s = org.map(|o| o.to_string());
        // `engine.period_lock_movements` (Закон № 996-XIV ст. 9 ч. 5, 7): a record of an
        // organization valid from a locked day
        if let Some(o) = org {
            self.guard_locked_info(o, period, recorder.copied().map(AnyDocRef))?;
        }
        if let Some(r) = recorder {
            self.integrity_before_write(r)?;
        }
        let key = key_cond();
        // A record under this key written by another document belongs to that document: an
        // exclusive register rejects the write instead of silently replacing it (April's staffing
        // order does not remove the March order's record). A record entered by hand (no recorder)
        // and the document's own record are replaced.
        let holder: Option<Id> = self
            .conn()
            .prepare_cached(&format!(
                "SELECT recorder_id FROM pri_core_info_records WHERE {} AND recorder_id IS NOT NULL",
                key.sql_text()
            ))?
            .query_row(params![register, org_s, period, d[0], d[1], d[2]], |r| r.get(0))
            .optional()?;
        let overlap = match self.app().info_register_def(register) {
            Some(def) => def.overlap,
            // A core API register that no module declares ([`CORE_API_REGISTERS`]): one record per
            // key, as [`ReadCtx::slice_last`] reads it.
            None => Overlap::Exclusive,
        };
        if let Some(holder) = holder.filter(|h| Some(h) != recorder) {
            match overlap {
                Overlap::Exclusive => return Err(self.info_key_taken(register, period, &holder)?),
                // Both records are kept: reads take the later document ([`Self::slice_last`]).
                Overlap::SupersededByLater => {}
            }
        }
        // The record this one replaces: the document's own or one entered by hand (a superseding
        // register keeps the records of other documents).
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                &format!(
                    "DELETE FROM pri_core_info_records WHERE {}
             AND (recorder_id IS NULL OR recorder_id IS ?7)",
                    key.sql_text()
                ),
                params![register, org_s, period, d[0], d[1], d[2], recorder],
            )
        })?;
        // The row of the books' column declaration.
        let text = value.to_string();
        let row = InfoRecordRow {
            register,
            org_id: org_s.as_deref(),
            period,
            d1: d[0].as_deref(),
            d2: d[1].as_deref(),
            d3: d[2].as_deref(),
            value: &text,
            recorder_id: recorder.copied(),
            author,
        };
        super::columns::insert_row::<InfoRecordRow<'_>>(self.conn(), &row.insert_params())?;
        if let Some(r) = recorder {
            // The journal seals the records of a document with its rows (`digest::INFO_SOURCE`).
            self.touch(r);
        }
        self.note_info(register, org, period, recorder, replays)?;
        Ok(())
    }

    /// Notes the `Info(register)` change of the organization (`None`: of the database) from
    /// `min(date of effect, date of the recorder)`: a record written by a document changes what is
    /// read from the earlier of the two.
    fn note_info(
        &mut self,
        register: &str,
        org: Option<&Id>,
        period: NaiveDate,
        recorder: Option<&Id>,
        replays: bool,
    ) -> Result<()> {
        let recorded: Option<NaiveDate> = match recorder {
            Some(r) => self
                .conn()
                .prepare_cached("SELECT date FROM pri_core_documents WHERE id = ?1")?
                .query_row([r], |row| row.get(0))
                .optional()?,
            None => None,
        };
        let from = match recorded {
            Some(d) => d.min(period),
            None => period,
        };
        self.tx_changes_mut().note(
            super::writer::Scope::of(org),
            super::writer::InputClass::Info(register.to_string()),
            from.into(),
        );
        if !replays {
            return Ok(());
        }
        // Calculators that read the register replay their keys from the same day (`calc_reads`: a
        // back-dated rate revalues the claim from a return that exceeds the debt).
        self.dirty_info_readers(register, org, from)
    }

    /// `engine.ledger_json_integers`: the numbers in the books' JSON (the attributes of a
    /// `register` movement, the value of a record) are integers within `i64`; the core's decimals
    /// are strings (`kernel::number`). A fraction or an exponent would have no canonical form in
    /// the journal seal.
    pub(crate) fn check_json_integers(
        &mut self,
        register: &str,
        org: Option<&Id>,
        json: &str,
    ) -> Result<()> {
        let Err(why) = crate::platform::ledger::canonical::json_integers_only(json) else {
            return Ok(());
        };
        let text = format!("Регістр «{register}»: {why}");
        let mut finding = crate::platform::integrity::Finding::new(text.clone())
            .key(json!({"register": register}))
            .details(json!({"register": register}));
        if let Some(o) = org {
            finding = finding.org(*o);
        }
        self.write_rule_violation(
            crate::platform::analytics::rules::LEDGER_JSON_INTEGERS,
            finding,
            Error::internal(text),
        )
    }

    /// 1006 `INFO_KEY_TAKEN`, «На {дату} уже діє {документ}»: another document holds the key of a
    /// record in an exclusive register.
    fn info_key_taken(&self, register: &str, period: NaiveDate, holder: &Id) -> Result<Error> {
        let title = self
            .read()
            .document_title(holder)?
            .unwrap_or_else(|| holder.to_string());
        let label = self
            .app()
            .info_register_def(register)
            // saturate: a register that no module declares has no label, so the message names its
            // code
            .map_or(register, |d| d.label.as_str())
            .to_string();
        Ok(Error::refused(
            format!(
                "На {} уже діє {title} (регістр «{label}»): запис іншого документа з тим самим ключем не замінюють — змініть дату або виправте той документ",
                kernel::format_date_ua(period)
            ),
            json!({"kind": "INFO_KEY_TAKEN", "register": register, "period": period, "holder": holder}),
        ))
    }

    /// Deletes an organization's register records (`None`: the records without an organization)
    /// that take effect from `period` and were written by `source`, for all dimensions. Returns the
    /// number deleted. Only the register's owner may delete them ([`INFO_WRITTEN_BY_OWNER`]).
    pub fn delete_info_records(
        &mut self,
        register: &str,
        org: Option<&Id>,
        period: NaiveDate,
        source: InfoSource,
    ) -> Result<usize> {
        // Only the owner of the register removes its records, as it writes them.
        let writer = self.direct_info_writer();
        self.judge_info_writer(register, org, period, None, &writer)?;
        let recorder = match source {
            InfoSource::Any => "",
            InfoSource::Recorded => " AND recorder_id IS NOT NULL",
            InfoSource::Manual => " AND recorder_id IS NULL",
        };
        let org_s = org.map(|o| o.to_string());
        // `engine.period_lock_movements`
        if let Some(o) = org {
            let exists: bool = self
                .conn()
                .prepare_cached(&format!(
                    "SELECT EXISTS(SELECT 1 FROM pri_core_info_records WHERE register = ?1 AND org_id = ?2
                     AND period = ?3{recorder})"
                ))?
                .query_row(params![register, org_s, period], |r| r.get(0))?;
            if exists {
                self.guard_locked_period(o, period, None, LockedRow::InfoRecord)?;
            }
        }
        let org_key = sql::index_key("org_id");
        let gone = crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                &format!(
                    "DELETE FROM pri_core_info_records WHERE register = ?1 AND {org_key} = COALESCE(?2,'')
                     AND period = ?3{recorder}"
                ),
                params![register, org_s, period],
            )
        })?;
        if gone > 0 {
            self.tx_changes_mut().note(
                super::writer::Scope::of(org),
                super::writer::InputClass::Info(register.to_string()),
                period.into(),
            );
        }
        Ok(gone)
    }

    /// Deletes info records written by a recorder document.
    pub(crate) fn delete_info_by_recorder(&mut self, recorder: &Id) -> Result<usize> {
        // `engine.period_lock_movements`: the periods of the records about to go
        if self.period_locks_exist()? {
            let rows: Vec<(Id, NaiveDate)> = {
                let mut stmt = self.conn().prepare_cached(
                    "SELECT org_id, MIN(period) FROM pri_core_info_records
                     WHERE recorder_id = ?1 AND org_id IS NOT NULL GROUP BY org_id",
                )?;
                let rows = stmt.query_map([recorder], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for (org, period) in rows {
                self.guard_locked_info(&org, period, Some(AnyDocRef(*recorder)))?;
            }
        }
        // Records of a module that the build lacks are kept (the «модуль відсутній» mode).
        self.guard_absent_authors(
            super::writer::author::AuthoredTable::Records,
            recorder,
            None,
            None,
            None,
        )?;
        self.integrity_before_write(recorder)?;
        // The registers, organizations and earliest dates of the records about to be deleted: each
        // change counts from the earlier of the record's date and the recorder's date.
        let changed: Vec<(String, Option<Id>, NaiveDate)> = {
            let mut stmt = self.conn().prepare_cached(
                "SELECT register, org_id, MIN(period) FROM pri_core_info_records
                 WHERE recorder_id = ?1 GROUP BY register, org_id",
            )?;
            let rows = stmt.query_map([recorder], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let gone = crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "DELETE FROM pri_core_info_records WHERE recorder_id = ?1",
                [recorder],
            )
        })?;
        if gone > 0 {
            self.touch(recorder);
        }
        for (register, org, period) in changed {
            self.note_info(&register, org.as_ref(), period, Some(recorder), true)?;
        }
        Ok(gone)
    }

    /// Sets an exchange rate (UAH per one unit) for a date.
    pub fn set_rate(&mut self, currency: &str, date: NaiveDate, rate: Rate) -> Result<()> {
        if currency == UAH {
            return Err(Error::validation(
                "Курс національної валюти завжди дорівнює 1",
            ));
        }
        if !rate.is_positive() {
            return Err(Error::field("rate", "Курс має бути більшим за нуль"));
        }
        if self.catalog_by_code("currency", currency)?.is_none() {
            return Err(Error::field(
                "currency",
                format!("Валюту «{currency}» не знайдено в довіднику"),
            ));
        }
        // The rate recorded exactly from `date`, as stored ([`Self::rate_recorded_on`]).
        let before: Option<String> = self
            .slice_last(EXCHANGE_RATES, None, date, &[currency])?
            .filter(|r| r.period == date)
            .and_then(|r| {
                r.value
                    .get("rate")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            });
        self.set_core_info(
            EXCHANGE_RATES,
            None,
            date,
            &[currency],
            json!({"rate": rate}),
        )?;
        self.audit_entry(crate::audit::AuditEntry {
            action: "SET",
            entity: crate::audit::AuditEntity::Rates.into(),
            entity_id: currency.to_string(),
            object_type: currency.to_string(),
            label: format!("Курс {currency}"),
            org: None,
            version: None,
            details: json!({"currency": currency, "date": date, "before": before, "after": rate}),
        })?;
        self.notify(crate::audit::AuditEntity::Rates, currency, "CHANGED");
        Ok(())
    }
}
