//! The valuation storage of the stock service: what the provider of the costing protocol
//! ([`super::CostingProvider`], today `mod-inventory`) reads from the tables of the core to value
//! the keys of every valued register ([`super::ValuedRegister`]). That is the stored movements of a
//! key, the movements and entries it derived itself per request line (its source
//! [`super::COSTING`]), the derived rows whose request is gone, the keys and the earliest moment of
//! the data. The provider keeps only its policy (the method, the checkpoints in its separate table)
//! and the algorithm; the SQL over `led_core_reg_movements`, `led_core_gl_entries` and
//! `led_core_costing_requests` is here.
//!
//! The hot path of the costing calculator is here: one prepared statement per call, the column
//! numbers of `led_core_reg_movements` (`d1..d6`, `r1..r4`) taken from the register definitions
//! ([`Layouts`]), and rows read straight into the types the provider diffs ([`MovRow`],
//! [`EntryRow`]).

use std::collections::{BTreeSet, HashMap};

use chrono::NaiveDate;
use kernel::{Amount, Id, Moment, MomentBound, Qty};
use rusqlite::params;
use serde_json::Value;

use super::costing::{ARRIVED, COSTING, WRITEDOWN};
use super::key::StockKey;
use super::register::STOCK;
use super::valued::{ValuedLayout, valued_registers};
use crate::App;
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::gl::GlEntry;
use crate::platform::document::Loc;
use crate::platform::ledger::accounts::Account;
use crate::platform::ledger::columns::{BookColumns, GlEntryRow, RegMovementRow, column_at};
use crate::platform::ledger::registers::RegisterDef;
use crate::platform::sql::{self, SqlParams};

/// The layouts of the valued registers of the application (`stock` and those of the modules), with
/// their definitions: the column numbers of `led_core_reg_movements` (`d1..d6`, `r1..r4`) come from
/// the register definitions rather than being hard-coded.
#[derive(Debug, Clone)]
pub struct Layouts {
    list: Vec<(ValuedLayout, RegisterDef)>,
}

impl Layouts {
    pub fn of(app: &App) -> Result<Layouts> {
        let mut list = Vec::new();
        for v in valued_registers(app) {
            let def = app.register_def(v.register)?.clone();
            list.push((ValuedLayout::of_def(v, &def)?, def));
        }
        Ok(Layouts { list })
    }

    /// The layout of a valued register.
    pub fn get(&self, register: &str) -> Result<&ValuedLayout> {
        self.list
            .iter()
            .find(|(l, _)| l.register == register)
            .map(|(l, _)| l)
            .ok_or_else(|| Error::internal(format!("регістр «{register}» не є оцінюваним")))
    }

    /// The layout and the definition of a valued register (`None` if the register is not valued).
    pub fn with_def(&self, register: &str) -> Option<(&ValuedLayout, &RegisterDef)> {
        self.list
            .iter()
            .find(|(l, _)| l.register == register)
            .map(|(l, d)| (l, d))
    }

    /// Every layout, in declaration order (`stock` first).
    pub fn all(&self) -> impl Iterator<Item = &ValuedLayout> {
        self.list.iter().map(|(l, _)| l)
    }

    /// The key of a stored movement (`None` if the register is not valued or the key is
    /// incomplete).
    pub fn key_of(&self, m: &MovRow) -> Result<Option<StockKey>> {
        let Some((layout, _)) = self.with_def(&m.register) else {
            return Ok(None);
        };
        m.key(layout)
    }
}

/// The arrival moment and carried write-down of a transfer receipt (from its attributes
/// [`ARRIVED`], [`WRITEDOWN`]). A movement without the attributes has neither; an unreadable
/// attribute means a damaged row and returns the read error, never a lot without its write-down.
pub fn lot_attrs(attrs: Option<&Value>) -> serde_json::Result<(Option<Moment>, Amount)> {
    let get = |name: &str| {
        attrs
            .and_then(|a| a.get(name))
            .filter(|v| !v.is_null())
            .cloned()
    };
    let arrived = get(ARRIVED).map(serde_json::from_value).transpose()?;
    let writedown = get(WRITEDOWN)
        .map(serde_json::from_value::<Amount>)
        .transpose()?
        // saturate: a receipt without the attribute carries no write-down
        .unwrap_or(Amount::ZERO);
    Ok((arrived, writedown))
}

/// A derived movement in canonical form (for diffs): the register, the sign, the values of its
/// dimensions `d1..dN` in the order of the register (empty is `None`), the quantity and the amount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MovRow {
    pub register: String,
    pub sign: i64,
    pub dims: Vec<Option<String>>,
    pub qty: Qty,
    pub amount: Amount,
    pub moment: Moment,
    /// Arrival at the enterprise and write-down carried by a transfer receipt.
    pub arrived: Option<Moment>,
    pub writedown: Amount,
    /// A correction of the cost of an issue on the issue's own key ([`COVER_OF`](super::COVER_OF)):
    /// a result of the issue's request, never an event of a key.
    pub cover_of: bool,
    /// What the provider records about the provisional units of the movement
    /// ([`chain_attrs`](super::chain_attrs)):
    /// a change of it alone is a change of the row.
    pub chain: Option<Value>,
}

impl MovRow {
    /// The key of the valued register the movement belongs to.
    pub fn key(&self, layout: &ValuedLayout) -> Result<Option<StockKey>> {
        layout.key_of_dims(&self.dims)
    }

    /// The value of the dimension in a column of the layout (1-based).
    pub fn dim(&self, column: usize) -> Option<&str> {
        self.dims
            .get(column.checked_sub(1)?)
            .and_then(|d| d.as_deref())
    }
}

/// A derived GL entry in canonical form (for diffs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRow {
    pub dr: String,
    pub cr: String,
    pub amount: Amount,
    pub dr_sub: [Option<String>; 3],
    pub cr_sub: [Option<String>; 3],
    pub dr_qty: Option<Qty>,
    pub cr_qty: Option<Qty>,
    pub content: String,
    pub moment: Moment,
}

impl EntryRow {
    pub fn of(e: &GlEntry, moment: Moment) -> Self {
        EntryRow {
            dr: e.dr.to_string(),
            cr: e.cr.to_string(),
            amount: e.amount,
            dr_sub: e.dr_sub.clone(),
            cr_sub: e.cr_sub.clone(),
            dr_qty: e.dr_qty,
            cr_qty: e.cr_qty,
            content: e.content.clone(),
            moment,
        }
    }
}

/// The subconto values of an account for a key: the item and the location dimensions go into the
/// subconto of their kinds, in the order of the account (`item`, `warehouse` of 281; `item`,
/// `counterparty`, `contract` of 283).
pub fn stock_subs(
    layout: &ValuedLayout,
    account: Option<&Account>,
    key: &StockKey,
) -> [Option<String>; 3] {
    layout.subs(account, key)
}

/// Bounds of the dates the system works with (stored as `YYYY-MM-DD` text, so the bounds must
/// keep four-digit years to compare correctly).
fn first_date() -> NaiveDate {
    kernel::dates::OPEN_START
}

fn last_date() -> NaiveDate {
    kernel::dates::OPEN_END
}

fn parse_id(s: &str, what: &str) -> Result<Id> {
    Id::parse(s).map_err(|_| Error::internal(format!("некоректний ідентифікатор {what}: «{s}»")))
}

/// A stored movement of a key ([`key_movements`]): its row id, recorder, line, the part that wrote
/// it, moment, sign, attributes, batch, quantity and amount (without the sign).
#[derive(Debug, Clone)]
pub struct KeyMovement {
    pub id: i64,
    pub recorder: Id,
    pub line: i64,
    /// The code of the program part that wrote the movement (`movements.source`: the posting of the
    /// recorder, [`super::COSTING`]), not a document.
    pub written_by: String,
    pub moment: Moment,
    pub sign: i64,
    pub attrs: Option<Value>,
    /// The batch (`None` if empty).
    pub batch: Option<String>,
    pub qty: Qty,
    pub amount: Amount,
}

impl KeyMovement {
    /// A non-null attribute.
    pub fn attr(&self, name: &str) -> Option<&Value> {
        self.attrs
            .as_ref()
            .and_then(|a| a.get(name))
            .filter(|v| !v.is_null())
    }
}

/// The documents whose issue cost has a correction ([`COVER_OF`](super::COVER_OF)) on `key` from
/// `from` on: the corrections that a receipt made by covering their shortage on its own date. They
/// change the documents' liabilities on that date (the minimum base, п. 198.5 ПКУ), and a costing
/// pass from `from` may rewrite them. One indexed read of the key
/// (`led_core_reg_movements__ix_key`) that returns only the recorders.
pub fn cover_recorders(
    ctx: &dyn crate::posting::BoundedReads,
    layouts: &Layouts,
    org: &Id,
    key: &StockKey,
    from: Moment,
) -> Result<BTreeSet<Id>> {
    let ctx = crate::posting::bounded_read_ctx(ctx);
    let layout = layouts.get(key.register)?;
    let mut p = SqlParams::new();
    let register = p.push(key.register.to_string());
    let org_ph = p.push(org.to_string());
    let mut conds = Vec::new();
    for ((_, col), v) in layout.location.iter().zip(key.location.values()) {
        let ph = p.push(v.clone());
        conds.push(format!("{} = {ph}", sql::dim(*col)));
    }
    let ph = p.push(key.item.to_string());
    conds.push(format!("{} = {ph}", sql::dim(layout.item)));
    let (date, seq) = (p.push(from.date.to_string()), p.push(from.seq));
    let source = p.push(COSTING);
    // `+date`, `+source` and no `DISTINCT` (the set below deduplicates): the query uses the key
    // index, as in [`key_movements`], not an index of the recorders, which reads the whole
    // register. A correction has no quantity and is marked by the column of the keyed attribute of
    // a valued register (`attr_key` = [`COVER_OF`](super::COVER_OF), `valued::build_errors`), not
    // by the JSON of the attributes (the work of SQLite is budgeted: `DEMO_VOLUME_BUDGET_SQL_OPS`).
    let sql = format!(
        "SELECT recorder_id FROM led_core_reg_movements
         WHERE register = {register} AND org_id = {org_ph} AND {}
           AND (+date, seq) >= ({date}, {seq}) AND +source = {source} AND {} = 0
           AND attr_key IS NOT NULL",
        conds.join(" AND "),
        sql::res(layout.qty),
    );
    let mut stmt = ctx.conn().prepare_cached(&sql)?;
    let rows = stmt.query_map(p.refs().as_slice(), |r| r.get::<_, String>(0))?;
    let mut out = BTreeSet::new();
    for row in rows {
        let id = row?;
        out.insert(Id::parse(&id).map_err(|e| {
            Error::internal(format!("документ виправлення собівартості «{id}»: {e}"))
        })?);
    }
    Ok(out)
}

/// [`cover_recorders`], read once for the calculators of one call (`DerivedTx::memo_recorders`):
/// the minimum base, п. 198.5 ПКУ and the costing run itself ask for the same keys of one posting.
pub fn cover_recorders_shared(
    tx: &mut crate::platform::ledger::derived::DerivedTx<'_, '_>,
    layouts: &Layouts,
    org: &Id,
    key: &StockKey,
    from: Moment,
) -> Result<BTreeSet<Id>> {
    let memo = format!(
        "coverRecorders|{org}|{}|{:?}|{}|{}|{}",
        key.register,
        key.location.values(),
        key.item,
        from.date,
        from.seq
    );
    tx.memo_recorders(COSTING, memo, |ctx| {
        cover_recorders(ctx, layouts, org, key, from)
    })
}

/// The stored movements of a key with `lower <= moment < upper` (both optional), excluding the
/// movements of `exclude` (a document being edited), in the order of the moments and the rows.
pub fn key_movements(
    ctx: &dyn crate::posting::BoundedReads,
    layouts: &Layouts,
    org: &Id,
    key: &StockKey,
    lower: Option<Moment>,
    upper: Option<Moment>,
    exclude: Option<crate::typed::AnyDocRef>,
) -> Result<Vec<KeyMovement>> {
    let exclude = exclude.map(|r| r.id());
    let exclude = exclude.as_ref();
    let ctx = crate::posting::bounded_read_ctx(ctx);
    let layout = layouts.get(key.register)?;
    // saturate: no lower bound: the first date of the books
    let lo = lower.unwrap_or(Moment::start_of(first_date()));
    // saturate: no upper bound: the last date of the books
    let hi = upper.unwrap_or(Moment::end_of(last_date()));
    // ?1 the register, ?2 the organization, then the key `d<loc…> = ? AND d<item> = ?`, then
    // the bounds
    let mut p = SqlParams::new();
    p.push(key.register.to_string());
    p.push(org.to_string());
    let mut conds = Vec::new();
    for ((_, col), v) in layout.location.iter().zip(key.location.values()) {
        let ph = p.push(v.clone());
        conds.push(format!("{} = {ph}", sql::dim(*col)));
    }
    let ph = p.push(key.item.to_string());
    conds.push(format!("{} = {ph}", sql::dim(layout.item)));
    let (lo_date, lo_seq) = (p.push(lo.date.to_string()), p.push(lo.seq));
    let (hi_date, hi_seq) = (p.push(hi.date.to_string()), p.push(hi.seq));
    // `+date` keeps SQLite on the key index (`led_core_reg_movements__ix_key`: the register, the
    // organization, the location, the item), not the index of the dates. Without `ANALYZE` SQLite
    // would pick the index of the dates for its order and read every register movement of the
    // organization from the bound on for each key, so a recalculation of the cost from the start of
    // the books would read the whole register per item. The conditions and the order are the same,
    // and so are the rows.
    let sql = format!(
        "SELECT id, recorder_id, line_no, source, date, seq, sign, attrs, {}, {}, {}
         FROM led_core_reg_movements
         WHERE register = ?1 AND org_id = ?2 AND {}
           AND (+date, seq) >= ({lo_date}, {lo_seq}) AND (+date, seq) < ({hi_date}, {hi_seq})
         ORDER BY +date, seq, id",
        sql::dim(layout.batch),
        sql::res(layout.qty),
        sql::res(layout.amount),
        conds.join(" AND "),
    );
    let mut stmt = ctx.conn().prepare_cached(&sql)?;
    let rows = stmt.query_map(p.refs().as_slice(), |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            Moment::new(r.get(4)?, r.get(5)?),
            r.get::<_, i64>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?,
            r.get::<_, i64>(9)?,
            r.get::<_, i64>(10)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, recorder, line, source, moment, sign, attrs, batch, qty, amount) = row?;
        let recorder = parse_id(&recorder, "документа")?;
        if exclude == Some(&recorder) {
            continue;
        }
        out.push(KeyMovement {
            id,
            recorder,
            line,
            written_by: source,
            moment,
            sign,
            attrs: attrs
                .map(|a| serde_json::from_str(&a))
                .transpose()
                .map_err(|e| {
                    Error::internal(format!(
                        "рух {id} регістру запасів: реквізити не читаються ({e})"
                    ))
                })?,
            batch: batch.filter(|b| !b.is_empty()),
            qty: Qty::from_scaled(qty),
            amount: Amount::from_scaled(amount),
        });
    }
    Ok(out)
}

/// The position of a column of the GL entries in a row read with [`GlEntryRow::SELECT`] (a name
/// that the declaration does not have does not compile).
const fn gl(name: &str) -> usize {
    column_at(GlEntryRow::COLUMNS, name)
}

/// The place of a column of the register movements in a row read with
/// [`RegMovementRow::SELECT`].
const fn mv(name: &str) -> usize {
    column_at(RegMovementRow::COLUMNS, name)
}

const GL_RECORDER: usize = gl("recorder_id");
const GL_LINE: usize = gl("line_no");
const GL_DR: usize = gl("dr_account");
const GL_CR: usize = gl("cr_account");
const GL_AMOUNT: usize = gl("amount");
const GL_DR_SUB: [usize; 3] = [gl("dr_sub1"), gl("dr_sub2"), gl("dr_sub3")];
const GL_CR_SUB: [usize; 3] = [gl("cr_sub1"), gl("cr_sub2"), gl("cr_sub3")];
const GL_DR_QTY: usize = gl("dr_qty");
const GL_CR_QTY: usize = gl("cr_qty");
const GL_CONTENT: usize = gl("content");
const GL_DATE: usize = gl("date");
const GL_SEQ: usize = gl("seq");
const GL_ORIGIN: usize = gl("origin_account");
const GL_ORIGIN_SUB: [usize; 3] = [gl("origin_sub1"), gl("origin_sub2"), gl("origin_sub3")];

const MV_REGISTER: usize = mv("register");
const MV_RECORDER: usize = mv("recorder_id");
const MV_LINE: usize = mv("line_no");
const MV_SIGN: usize = mv("sign");
const MV_DIMS: [usize; 6] = [mv("d1"), mv("d2"), mv("d3"), mv("d4"), mv("d5"), mv("d6")];
const MV_RES: [usize; 4] = [mv("r1"), mv("r2"), mv("r3"), mv("r4")];
const MV_DATE: usize = mv("date");
const MV_SEQ: usize = mv("seq");
const MV_ATTRS: usize = mv("attrs");

/// A derived entry as its writer built it, from a whole row of the GL entries: an expense that the
/// scheme «класи 8 і 9» wrote on class 8 is read with its function account and subconto
/// (`origin_*`, [`crate::gl::GlEntry::origin`]), so the calculator compares it with what it would
/// write now.
fn entry_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<EntryRow> {
    let subs = |places: [usize; 3]| -> rusqlite::Result<[Option<String>; 3]> {
        Ok([r.get(places[0])?, r.get(places[1])?, r.get(places[2])?])
    };
    let (dr, dr_sub) = match r.get::<_, Option<String>>(GL_ORIGIN)? {
        Some(origin) => (origin, subs(GL_ORIGIN_SUB)?),
        // saturate: a one-sided entry has no account on one side: it reads as the empty code of
        // `Account::NONE`, as `EntryRow::of` writes it
        None => (
            // saturate: a one-sided entry has no account on one side: it reads as the empty code of
            // `Account::NONE`
            r.get::<_, Option<String>>(GL_DR)?.unwrap_or_default(),
            subs(GL_DR_SUB)?,
        ),
    };
    Ok(EntryRow {
        dr,
        // saturate: the empty code of `Account::NONE` (above)
        cr: r.get::<_, Option<String>>(GL_CR)?.unwrap_or_default(),
        amount: Amount::from_scaled(r.get(GL_AMOUNT)?),
        dr_sub,
        cr_sub: subs(GL_CR_SUB)?,
        dr_qty: r.get::<_, Option<i64>>(GL_DR_QTY)?.map(Qty::from_scaled),
        cr_qty: r.get::<_, Option<i64>>(GL_CR_QTY)?.map(Qty::from_scaled),
        content: r.get(GL_CONTENT)?,
        moment: Moment::new(r.get(GL_DATE)?, r.get(GL_SEQ)?),
    })
}

/// A derived movement of a valued register in canonical form, from a whole row of the movements
/// (`None` if the register is not valued).
fn mov_row(layouts: &Layouts, r: &rusqlite::Row<'_>) -> rusqlite::Result<Option<MovRow>> {
    let register: String = r.get(MV_REGISTER)?;
    let Some((layout, def)) = layouts.with_def(&register) else {
        return Ok(None);
    };
    let mut dims = Vec::with_capacity(def.dims.len());
    for place in MV_DIMS.iter().take(def.dims.len()) {
        dims.push(
            r.get::<_, Option<String>>(*place)?
                .filter(|v| !v.is_empty()),
        );
    }
    // The resource `col` of the layout (1-based, `r1`…`r4`).
    let res = |col: usize| -> rusqlite::Result<i64> {
        let place = col
            .checked_sub(1)
            .and_then(|i| MV_RES.get(i))
            .ok_or(rusqlite::Error::InvalidColumnIndex(col))?;
        r.get(*place)
    };
    let damaged = |e: serde_json::Error| {
        rusqlite::Error::FromSqlConversionFailure(
            MV_ATTRS,
            rusqlite::types::Type::Text,
            Box::new(e),
        )
    };
    let attrs: Option<Value> = r
        .get::<_, Option<String>>(MV_ATTRS)?
        .map(|a| serde_json::from_str(&a))
        .transpose()
        .map_err(damaged)?;
    let (arrived, writedown) = lot_attrs(attrs.as_ref()).map_err(damaged)?;
    Ok(Some(MovRow {
        register,
        sign: r.get(MV_SIGN)?,
        dims,
        qty: Qty::from_scaled(res(layout.qty)?),
        amount: Amount::from_scaled(res(layout.amount)?),
        moment: Moment::new(r.get(MV_DATE)?, r.get(MV_SEQ)?),
        arrived,
        writedown,
        cover_of: attrs
            .as_ref()
            .is_some_and(|a| a.get(super::COVER_OF).is_some()),
        chain: super::costing::chain_attrs(attrs.as_ref()),
    }))
}

/// The quantity and amount of `item` that the costing calculator wrote off from `stock` by the
/// document `recorder` (its derived expenses) before `before`: the cost from which a customer
/// return of that sale takes its share at the moment of the return. Corrections of the sale's cost
/// that a receipt made by covering its shortage ([`COVER_OF`](super::COVER_OF)) count from their
/// own date: an additional charge is an expense, a reversal is a receipt without quantity. A
/// correction that the return itself makes (it covers the sale's own shortage) is dated at the
/// return and does not count, so the return never depends on itself.
///
/// `except_lines` are the lines of the sale whose rows the caller holds itself (a costing pass that
/// writes the rows of an issue with an open shortage once, at its end): their stored rows are stale
/// and are not read.
pub fn issued_cost(
    ctx: &dyn crate::posting::BoundedReads,
    layouts: &Layouts,
    recorder: crate::typed::AnyDocRef,
    item: crate::typed::Ref<crate::kinds::Item>,
    before: Moment,
    except_lines: &[i64],
) -> Result<(Qty, Amount)> {
    let recorder = &recorder.id();
    let item = &item.id();
    let ctx = crate::posting::bounded_read_ctx(ctx);
    let layout = layouts.get(STOCK)?;
    let mut p = SqlParams::new();
    let recorder_ph = p.push(*recorder);
    let source = p.push(COSTING);
    let register = p.push(STOCK);
    let item_ph = p.push(item.to_string());
    let (date, seq) = (p.push(before.date), p.push(before.seq));
    // A correction of an issue's cost is marked in the keyed attribute column of a valued register
    // (`attr_key` = [`COVER_OF`](super::COVER_OF)).
    let lines: Vec<Value> = except_lines.iter().map(|l| Value::from(*l)).collect();
    let except = p.json_in("line_no", &lines, true);
    let sql = format!(
        "SELECT COALESCE(SUM(CASE WHEN sign < 0 THEN {q} ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN sign < 0 THEN {a} ELSE -{a} END), 0)
         FROM led_core_reg_movements
         WHERE recorder_id = {recorder_ph} AND source = {source} AND register = {register}
           AND {i} = {item_ph} AND (sign < 0 OR attr_key IS NOT NULL)
           AND (date, seq) < ({date}, {seq}) AND {except}",
        q = sql::res(layout.qty),
        a = sql::res(layout.amount),
        i = sql::dim(layout.item),
    );
    let (qty, amount): (i64, i64) = ctx
        .conn()
        .prepare_cached(&sql)?
        .query_row(p.refs().as_slice(), |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok((Qty::from_scaled(qty), Amount::from_scaled(amount)))
}

/// Customer-return requests ([`super::costing::RETURN_OF`], the column `return_of`) of an organization by the document they return
/// goods of: the key and the moment of each.
pub fn returns_by_issue(
    ctx: &ReadCtx<'_>,
    org: &Id,
) -> Result<HashMap<Id, Vec<(StockKey, Moment)>>> {
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT warehouse, item, date, seq, return_of FROM led_core_costing_requests
          WHERE org_id = ?1 AND register = ?2 AND return_of IS NOT NULL",
    )?;
    let rows = stmt.query_map(params![org, STOCK], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            Moment::new(r.get(2)?, r.get(3)?),
            r.get::<_, Option<String>>(4)?,
        ))
    })?;
    let mut out: HashMap<Id, Vec<(StockKey, Moment)>> = HashMap::new();
    for row in rows {
        let (w, i, moment, of) = row?;
        let (Ok(i), Some(Ok(of))) = (Id::parse(&i), of.map(|s| Id::parse(&s))) else {
            continue;
        };
        out.entry(of)
            .or_default()
            .push((StockKey::at(STOCK, Loc::decode(&w), i), moment));
    }
    Ok(out)
}

/// Derived movements of one request line (of every valued register), in insertion order.
pub fn derived_movements(
    ctx: &ReadCtx<'_>,
    layouts: &Layouts,
    recorder: &Id,
    line: i64,
) -> Result<Vec<MovRow>> {
    let sql = format!(
        "SELECT {} FROM {}
         WHERE recorder_id = ?1 AND source = ?2 AND line_no = ?3 ORDER BY id",
        RegMovementRow::SELECT,
        RegMovementRow::TABLE
    );
    let mut stmt = ctx.conn().prepare_cached(&sql)?;
    let rows = stmt.query_map(params![recorder, COSTING, line], |r| mov_row(layouts, r))?;
    let mut out = Vec::new();
    for row in rows {
        out.extend(row?);
    }
    Ok(out)
}

/// Derived entries of one request line, in insertion order.
pub fn derived_entries(ctx: &ReadCtx<'_>, recorder: &Id, line: i64) -> Result<Vec<EntryRow>> {
    let mut stmt = ctx.conn().prepare_cached(&format!(
        "SELECT {} FROM {}
         WHERE recorder_id = ?1 AND source = ?2 AND line_no = ?3 ORDER BY id",
        GlEntryRow::SELECT,
        GlEntryRow::TABLE
    ))?;
    let rows = stmt.query_map(params![recorder, COSTING, line], entry_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// All derived movements of an organization (of every valued register) by `(recorder, line)`.
pub fn all_derived_movements(
    ctx: &ReadCtx<'_>,
    layouts: &Layouts,
    org: &Id,
) -> Result<Vec<((Id, i64), MovRow)>> {
    let sql = format!(
        "SELECT {} FROM {}
         WHERE org_id = ?1 AND source = ?2 ORDER BY recorder_id, line_no, id",
        RegMovementRow::SELECT,
        RegMovementRow::TABLE
    );
    let mut stmt = ctx.conn().prepare_cached(&sql)?;
    let rows = stmt.query_map(params![org, COSTING], |r| {
        Ok((
            r.get::<_, String>(MV_RECORDER)?,
            r.get::<_, i64>(MV_LINE)?,
            mov_row(layouts, r)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (rec, line, m) = row?;
        if let Some(m) = m {
            out.push(((parse_id(&rec, "документа")?, line), m));
        }
    }
    Ok(out)
}

/// All derived entries of an organization by `(recorder, line)`.
pub fn all_derived_entries(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<((Id, i64), EntryRow)>> {
    let mut stmt = ctx.conn().prepare_cached(&format!(
        "SELECT {} FROM {}
         WHERE org_id = ?1 AND source = ?2 ORDER BY recorder_id, line_no, id",
        GlEntryRow::SELECT,
        GlEntryRow::TABLE
    ))?;
    let rows = stmt.query_map(params![org, COSTING], |r| {
        Ok((
            r.get::<_, String>(GL_RECORDER)?,
            r.get::<_, i64>(GL_LINE)?,
            entry_row(r)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (rec, line, e) = row?;
        out.push(((parse_id(&rec, "документа")?, line), e));
    }
    Ok(out)
}

/// `(recorder, line)` of derived movements or entries at or after `from` whose costing request
/// no longer exists (only possible after an interrupted or foreign change).
pub fn orphan_derived(ctx: &ReadCtx<'_>, org: &Id, from: Moment) -> Result<Vec<(Id, i64)>> {
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT recorder_id, line_no FROM led_core_reg_movements m
          WHERE org_id = ?1 AND source = ?2 AND (date, seq) >= (?3, ?4)
            AND NOT EXISTS (SELECT 1 FROM led_core_costing_requests c
                             WHERE c.recorder_id = m.recorder_id AND c.line_no = m.line_no)
         UNION
         SELECT recorder_id, line_no FROM led_core_gl_entries g
          WHERE org_id = ?1 AND source = ?2 AND (date, seq) >= (?3, ?4)
            AND NOT EXISTS (SELECT 1 FROM led_core_costing_requests c
                             WHERE c.recorder_id = g.recorder_id AND c.line_no = g.line_no)
         ORDER BY 1, 2",
    )?;
    let rows = stmt.query_map(params![org, COSTING, from.date, from.seq], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (rec, line) = row?;
        out.push((parse_id(&rec, "документа")?, line));
    }
    Ok(out)
}

/// Every key of an organization (of every valued register) that has movements or costing
/// requests. The provider adds the keys of its own state (checkpoints).
pub fn keys(ctx: &ReadCtx<'_>, layouts: &Layouts, org: &Id) -> Result<BTreeSet<StockKey>> {
    let mut out: BTreeSet<StockKey> = BTreeSet::new();
    for layout in layouts.all() {
        let cols: Vec<String> = layout
            .location
            .iter()
            .map(|(_, c)| sql::dim(*c).to_string())
            .chain([sql::dim(layout.item).to_string()])
            .collect();
        let sql = format!(
            "SELECT DISTINCT {} FROM led_core_reg_movements WHERE register = ?2 AND org_id = ?1",
            cols.join(", ")
        );
        let mut stmt = ctx.conn().prepare_cached(&sql)?;
        let n = cols.len();
        let rows = stmt.query_map(params![org, layout.register], |r| {
            (0..n)
                .map(|i| r.get::<_, Option<String>>(i))
                .collect::<rusqlite::Result<Vec<_>>>()
        })?;
        for row in rows {
            let values = row?;
            let (location, item) = values.split_at(n - 1);
            if let (Some(location), Some(Ok(item))) = (
                location.iter().cloned().collect::<Option<Vec<String>>>(),
                item[0].as_deref().map(Id::parse),
            ) {
                out.insert(StockKey::at(layout.register, Loc(location), item));
            }
        }
    }
    // Adds the keys of the costing requests (typed reads of the platform).
    for r in ctx.costing_requests(org, None, None, None)? {
        if let Ok(layout) = layouts.get(&r.request.register) {
            out.insert(StockKey::at(
                layout.register,
                r.request.location.clone(),
                r.request.item,
            ));
        }
    }
    Ok(out)
}

/// The earliest moment in an organization's valued register data.
pub fn earliest_moment(ctx: &ReadCtx<'_>, layouts: &Layouts, org: &Id) -> Result<Option<Moment>> {
    let mut earliest: Option<NaiveDate> = None;
    for layout in layouts.all() {
        let d: Option<NaiveDate> = ctx.conn().prepare_cached("SELECT MIN(d) FROM (
                SELECT MIN(date) AS d FROM led_core_reg_movements WHERE register = ?2 AND org_id = ?1
                UNION ALL SELECT MIN(date) FROM led_core_costing_requests WHERE register = ?2 AND org_id = ?1)")?
            .query_row(params![org, layout.register],
            |r| r.get(0),
        )?;
        earliest = match (earliest, d) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
    Ok(earliest.map(Moment::start_of))
}

/// The requests of a key at or after `lower` (typed reads of the platform), for the provider
/// that replays them with the movements ([`key_movements`]).
pub fn key_requests(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    key: &StockKey,
    lower: Option<Moment>,
) -> Result<Vec<crate::platform::document::StoredCostingRequest>> {
    let ctx = crate::posting::bounded_read_ctx(ctx);
    // saturate: no lower bound: the first date of the books
    let lo = lower.unwrap_or(Moment::start_of(first_date()));
    ctx.costing_requests_at(
        org,
        key.register,
        &key.location,
        crate::typed::AnyItemRef(key.item),
        Some(MomentBound::Before(lo)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_bounds_compare_as_text() {
        assert!(first_date().to_string().as_str() < "2026-01-01");
        assert!(last_date().to_string().as_str() > "2026-12-31");
    }

    #[test]
    fn the_attributes_of_a_transfer_receipt() {
        let attrs =
            serde_json::json!({ARRIVED: {"date": "2026-03-01", "seq": 2}, WRITEDOWN: "12.50"});
        let (arrived, writedown) = lot_attrs(Some(&attrs)).unwrap();
        assert_eq!(
            arrived,
            Some(Moment::new(NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(), 2))
        );
        assert_eq!(writedown, "12.50".parse::<Amount>().unwrap());
        assert_eq!(lot_attrs(None).unwrap(), (None, Amount::ZERO));
        // A damaged attribute is an error, not a lot without it.
        for broken in [
            serde_json::json!({WRITEDOWN: "багато"}),
            serde_json::json!({ARRIVED: "2026-03-01"}),
        ] {
            assert!(lot_attrs(Some(&broken)).is_err(), "{broken}");
        }
    }
}
