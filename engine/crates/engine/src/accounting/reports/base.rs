//! Base GL reports of the engine: trial balance (ОСВ), account card, account analysis,
//! subconto analysis and card, chess sheet, entries journal and document movements («Результат
//! проведення»). Drill-down chain: trial_balance → account_card → document.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use kernel::{Amount, Id, MomentBound};
use serde_json::{Value, json};

use super::columns::{self as col, Cells};
use super::params::{PeriodParams, read};
use super::{
    Column, Drill, Report, ReportResult, ReportRow, RowStyle, period_subtitle, put_balance,
    split_net, std_params,
};
use crate::accounts::Chart;
use crate::catalog::Names;
use crate::ctx::ReadCtx;
use crate::error::{Error, FieldError, Result};
use crate::fields::Fields;
use crate::gl::{AccountQuery, EntryQuery, StoredGlEntry, SubcontoDetail, split_balance};
use crate::meta::ReportMeta;
use crate::platform::ledger::analytics_read::AllocationPairs;
use crate::platform::ledger::saldo::AccountSaldo;
use crate::typed::{Account, AnyDocRef, FieldSet, Ref, ReportParams, SubcontoValue};

/// Opening balance, turnovers and closing balance.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Saldo {
    pub(super) open_dr: Amount,
    pub(super) open_cr: Amount,
    pub(super) turn_dr: Amount,
    pub(super) turn_cr: Amount,
    pub(super) close_dr: Amount,
    pub(super) close_cr: Amount,
}

impl Saldo {
    pub(super) fn is_zero(&self) -> bool {
        [
            self.open_dr,
            self.open_cr,
            self.turn_dr,
            self.turn_cr,
            self.close_dr,
            self.close_cr,
        ]
        .iter()
        .all(|a| a.is_zero())
    }

    fn add(&mut self, o: &Saldo) {
        self.open_dr += o.open_dr;
        self.open_cr += o.open_cr;
        self.turn_dr += o.turn_dr;
        self.turn_cr += o.turn_cr;
        self.close_dr += o.close_dr;
        self.close_cr += o.close_cr;
    }

    /// The cells of a row: the balances are states (`0,00` when zero), the
    /// turnovers flows.
    fn cells(&self, row: ReportRow) -> ReportRow {
        row.pair(&col::OPEN_DR, &col::OPEN_CR, self.open_dr, self.open_cr)
            .sum(&col::TURN_DR, self.turn_dr)
            .sum(&col::TURN_CR, self.turn_cr)
            .pair(&col::CLOSE_DR, &col::CLOSE_CR, self.close_dr, self.close_cr)
    }

    fn totals(&self) -> serde_json::Map<String, Value> {
        let mut m = serde_json::Map::new();
        put_balance(
            &mut m,
            col::OPEN_DR.key(),
            col::OPEN_CR.key(),
            self.open_dr,
            self.open_cr,
        );
        m.put(col::TURN_DR.key(), self.turn_dr);
        m.put(col::TURN_CR.key(), self.turn_cr);
        put_balance(
            &mut m,
            col::CLOSE_DR.key(),
            col::CLOSE_CR.key(),
            self.close_dr,
            self.close_cr,
        );
        m
    }
}

impl Saldo {
    /// The cells of a row in the row's currency («Валютна сума» of the ОСВ): the same pairs under
    /// the currency keys. With `flow`, the turnovers only.
    fn cur_cells(&self, row: ReportRow, flow: bool) -> ReportRow {
        let row = if flow {
            row
        } else {
            row.pair(
                &col::OPEN_CUR_DR,
                &col::OPEN_CUR_CR,
                self.open_dr,
                self.open_cr,
            )
        };
        let row = row
            .sum(&col::TURN_CUR_DR, self.turn_dr)
            .sum(&col::TURN_CUR_CR, self.turn_cr);
        if flow {
            row
        } else {
            row.pair(
                &col::CLOSE_CUR_DR,
                &col::CLOSE_CUR_CR,
                self.close_dr,
                self.close_cr,
            )
        }
    }
}

impl From<AccountSaldo> for Saldo {
    fn from(s: AccountSaldo) -> Self {
        Saldo {
            open_dr: s.open_dr,
            open_cr: s.open_cr,
            turn_dr: s.turn_dr,
            turn_cr: s.turn_cr,
            close_dr: s.close_dr,
            close_cr: s.close_cr,
        }
    }
}

/// The balance and turnover columns of a row of the ОСВ.
fn saldo_keys() -> [&'static str; 6] {
    [
        col::OPEN_DR.key(),
        col::OPEN_CR.key(),
        col::TURN_DR.key(),
        col::TURN_CR.key(),
        col::CLOSE_DR.key(),
        col::CLOSE_CR.key(),
    ]
}

/// The balance and turnover columns in a currency of the ОСВ with «Валютна сума».
fn cur_saldo_keys() -> [&'static str; 6] {
    [
        col::OPEN_CUR_DR.key(),
        col::OPEN_CUR_CR.key(),
        col::TURN_CUR_DR.key(),
        col::TURN_CUR_CR.key(),
        col::CLOSE_CUR_DR.key(),
        col::CLOSE_CUR_CR.key(),
    ]
}

/// «Валюта» and the balances and turnovers in it, before the hryvnia columns: the amount in a
/// currency follows its currency (`ReportResult::arrange`).
fn currency_columns() -> [Column; 7] {
    let cur = |c: Column| c.currency_of(&col::CURRENCY);
    [
        col::CURRENCY.column("Валюта"),
        cur(col::OPEN_CUR_DR.column("Сальдо на початок у валюті, Дт")),
        cur(col::OPEN_CUR_CR.column("Сальдо на початок у валюті, Кт")),
        cur(col::TURN_CUR_DR.column("Обороти у валюті, Дт")),
        cur(col::TURN_CUR_CR.column("Обороти у валюті, Кт")),
        cur(col::CLOSE_CUR_DR.column("Сальдо на кінець у валюті, Дт")),
        cur(col::CLOSE_CUR_CR.column("Сальдо на кінець у валюті, Кт")),
    ]
}

fn saldo_columns(first: Vec<Column>) -> Vec<Column> {
    let mut c = first;
    c.extend([
        col::OPEN_DR.column("Сальдо на початок, Дт").state(),
        col::OPEN_CR.column("Сальдо на початок, Кт").state(),
        col::TURN_DR.column("Обороти, Дт"),
        col::TURN_CR.column("Обороти, Кт"),
        col::CLOSE_DR.column("Сальдо на кінець, Дт").state(),
        col::CLOSE_CR.column("Сальдо на кінець, Кт").state(),
    ]);
    c
}

pub(super) type SaldoMap = BTreeMap<(String, [Option<String>; 3]), Saldo>;

fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(ao), Value::Object(bo)) = (a.as_object_mut(), b) {
        for (k, v) in bo {
            ao.insert(k, v);
        }
    }
    a
}

// ---------------------------------------------------------------------------------------------
// «Деталізація»: the subconto levels of a report by account

/// The hint of «Деталізація 1» (the first level under the account).
pub(super) const DETAIL1_HINT: &str =
    "Вид аналітики рахунку: перший рівень під рахунком. Порожньо — без аналітики";
/// The hint of «Деталізація 2».
pub(super) const DETAIL2_HINT: &str = "Вид аналітики рівня 2 під рівнем 1";
/// The hint of «Деталізація 3».
pub(super) const DETAIL3_HINT: &str = "Вид аналітики рівня 3 під рівнем 2";

/// The «Деталізація 1–3» params of a report: the analytic types of the account in field `account`,
/// in level order (BAS «Налаштування → Деталізація»): its subconto kinds and the types of the
/// analytics R that its sides carry.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct DetailParams {
    #[field(label = "Деталізація 1", ctor = analytic_detail("account"), hint = DETAIL1_HINT)]
    pub detail1: Option<String>,
    #[field(label = "Деталізація 2", ctor = analytic_detail("account"), hint = DETAIL2_HINT)]
    pub detail2: Option<String>,
    #[field(label = "Деталізація 3", ctor = analytic_detail("account"), hint = DETAIL3_HINT)]
    pub detail3: Option<String>,
}

impl DetailParams {
    /// The kind of each level with the name of its field.
    pub(super) fn levels(&self) -> [(&'static str, Option<&str>); 3] {
        let f = Self::F;
        [
            (f.detail1.name(), self.detail1.as_deref()),
            (f.detail2.name(), self.detail2.as_deref()),
            (f.detail3.name(), self.detail3.as_deref()),
        ]
    }
}

/// The hint of the old «Рівнів субконто» param (the first N subconto of every account in its own
/// order). The param is kept for saved variants, drill-downs and the API but not shown on the form.
/// It has no default value, because the client would send it with every run and show it as a filter
/// chip; the report applies its own default instead (see [`subconto_detail`]).
pub(super) const BY_SUBCONTO_HINT: &str = "Застарілий параметр: замість нього — «Деталізація 1–3»";

/// The subconto filter of a report (`sub1…sub3`), as stored.
fn sub_texts(subs: [&Option<SubcontoValue>; 3]) -> [Option<String>; 3] {
    subs.map(|v| v.as_ref().map(SubcontoValue::text))
}

/// The subconto kinds of an account and of its sub-accounts, in the order of the chart.
fn kinds_under(chart: &Chart, account: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in chart.subtree(account) {
        for k in &a.subconto {
            if !out.contains(k) {
                out.push(k.clone());
            }
        }
    }
    out
}

/// The detail of a report from `detail1…detail3`, or else from the old `bySubconto` (clamped to
/// `0..=3`, `default` when absent). Reports all field errors together: a kind unknown to the
/// application, a kind that the account (with its sub-accounts) does not have, a kind chosen twice.
/// With `types` (the trial balance), a level may be any analytic type that a side of the account
/// may carry (its subconto, or a ceiling with the analytics R, see
/// [`super::by_analytics::may_carry`]). Otherwise only the subconto kinds of the account are
/// allowed (the forms of Наказ № 356 have no dimensions).
pub(super) fn subconto_detail(
    ctx: &ReadCtx<'_>,
    levels: [(&'static str, Option<&str>); 3],
    by_subconto: Option<i64>,
    account: Option<&str>,
    chart: &Chart,
    default: i64,
    types: bool,
) -> Result<SubcontoDetail> {
    let app = ctx.app();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for (_, kind) in levels {
        let Some(kind) = kind else { continue };
        let name = match app.subconto_kind(kind) {
            Some(d) => Some(d.label.clone()),
            None if types && crate::platform::analytics::AnalyticTypeCode::parse(kind).is_ok() => {
                crate::accounting::analytics::types::type_item(ctx, kind)?.map(|i| i.name)
            }
            None => None,
        };
        if let Some(n) = name {
            names.insert(kind.to_string(), n);
        }
    }
    // saturate: a dimension the register does not declare is named by its code
    let label = |k: &str| names.get(k).cloned().unwrap_or_else(|| k.to_string());
    let own = account.map(|a| kinds_under(chart, a));
    let mut kinds: Vec<String> = Vec::new();
    let mut errors = Vec::new();
    let mut chosen_at: BTreeMap<String, usize> = BTreeMap::new();
    for (i, (field, kind)) in levels.into_iter().enumerate() {
        let i = i + 1;
        let Some(kind) = kind.map(str::to_string) else {
            continue;
        };
        if !names.contains_key(&kind) {
            errors.push(FieldError::new(
                field,
                format!("Невідомий вид аналітики «{kind}»"),
            ));
            continue;
        }
        let carried = match (account, &own) {
            (Some(a), _) if types => super::by_analytics::may_carry_under(chart, a, &kind),
            (Some(_), Some(own)) => own.contains(&kind),
            _ => true,
        };
        if let (Some(a), false) = (account, carried) {
            errors.push(FieldError::new(
                field,
                format!("Рахунок {a} не має аналітики «{}»", label(&kind)),
            ));
            continue;
        }
        if let Some(first) = chosen_at.get(&kind) {
            errors.push(FieldError::new(
                field,
                format!("«{}» уже обрано в «Деталізація {first}»", label(&kind)),
            ));
            continue;
        }
        chosen_at.insert(kind.clone(), i);
        kinds.push(kind);
    }
    Error::check(errors)?;
    if !chosen_at.is_empty() {
        return Ok(SubcontoDetail::Kinds(kinds));
    }
    // saturate: if no subconto levels are asked for, the default of the report applies
    let levels = by_subconto.unwrap_or(default);
    // An account has at most three subconto: a greater number is all of them, a negative none.
    let levels = match levels {
        i64::MIN..=0 => 0,
        1 => 1,
        2 => 2,
        3..=i64::MAX => 3,
    };
    Ok(SubcontoDetail::Levels(levels))
}

/// A level of the detail of one leaf account: a subconto of the account (its position, 0-based), or
/// a type of the analytics read by one expression (`Expr::Analytic`: the cost object, the set, the
/// derived value) on an account that has no slot for the kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Level {
    Slot(usize),
    Type(String),
}

/// The detail of one leaf account: its levels and the level (0-based) from which only turnovers
/// are shown (the first turnover-only kind).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AccountDetail {
    pub(super) levels: Vec<Level>,
    pub(super) flow_from: usize,
}

impl AccountDetail {
    /// The detail by the subconto positions of the account ([`SubcontoDetail::positions`]).
    fn of(ctx: &ReadCtx<'_>, chart: &Chart, detail: &SubcontoDetail, account: &str) -> Self {
        let kinds = chart
            .get(account)
            .map(|a| a.subconto.clone())
            // saturate: a report without the column has none to show
            .unwrap_or_default();
        let positions = detail.positions(&kinds);
        let flow_from = positions
            .iter()
            .position(|p| ctx.app().is_turnover_only(&kinds[*p]))
            // saturate: without a turnover-only kind, this is the index after every position
            .unwrap_or(positions.len());
        AccountDetail {
            levels: positions.into_iter().map(Level::Slot).collect(),
            flow_from,
        }
    }

    /// Whether the level `k` (1-based) shows only turnovers.
    fn flow(&self, k: usize) -> bool {
        k > self.flow_from
    }

    /// The params of a card of the account narrowed by the key of the first `k` levels: `subN` for
    /// a subconto, the pair «вид аналітики — значення» for a type. The card takes one pair, that of
    /// the deepest type level.
    pub(super) fn sub_params(&self, key: &[Option<String>]) -> Value {
        let mut v = json!({});
        for (level, s) in self.levels.iter().zip(key) {
            let Some(s) = s else { continue };
            match level {
                Level::Slot(p) => v[format!("sub{}", p + 1)] = json!(s),
                Level::Type(code) => {
                    let f = AccountCardParams::F;
                    v[f.analytic_type.name()] = json!(code);
                    v[f.analytic_value.name()] = json!(s);
                }
            }
        }
        v
    }
}

/// The subconto key of level `k` of `detail` for the entries of a leaf account; `None` if the
/// account has fewer levels, or if `currency_only` is set and the account keeps no amounts in a
/// currency.
fn level_key<'a>(
    chart: &'a Chart,
    detail: &'a SubcontoDetail,
    k: usize,
    currency_only: bool,
) -> impl Fn(&str, &[Option<String>; 3]) -> Option<[Option<String>; 3]> + 'a {
    let positions: std::cell::RefCell<BTreeMap<String, Option<Vec<usize>>>> = Default::default();
    move |account, sub| {
        let mut cache = positions.borrow_mut();
        let pos = cache.entry(account.to_string()).or_insert_with(|| {
            let acc = chart.get(account)?;
            (!currency_only || acc.currency).then(|| detail.positions(&acc.subconto))
        });
        let pos = pos.as_ref()?;
        (pos.len() >= k).then(|| SubcontoDetail::key(pos, k, sub))
    }
}

/// Opening/turnover/closing per (leaf account, subconto key of level `k` of `detail`). With
/// `internal`, a row leaves out the internal turnovers of an allocation whose two sides fall into
/// it ([`leave_out_internal`]).
#[expect(
    clippy::too_many_arguments,
    reason = "the reading of a level: the base, the period, the chart, the detail and its level, the internal turnovers"
)]
fn detail_saldo_map(
    ctx: &ReadCtx<'_>,
    org: &Id,
    q: &AccountQuery,
    (from, to): (kernel::Date, kernel::Date),
    chart: &Chart,
    detail: &SubcontoDetail,
    k: usize,
    internal: Option<&AllocationPairs>,
) -> Result<SaldoMap> {
    let key = level_key(chart, detail, k, false);
    let mut m: SaldoMap = BTreeMap::new();
    for r in ctx.account_balance_by(org, q, MomentBound::start_of_day(from), chart, &key)? {
        let s = m.entry((r.account, r.sub)).or_default();
        s.open_dr += r.dr;
        s.open_cr += r.cr;
    }
    for r in ctx.account_turnovers_by(org, q, from, to, chart, &key)? {
        let s = m.entry((r.account, r.sub)).or_default();
        s.turn_dr += r.dr;
        s.turn_cr += r.cr;
    }
    for r in ctx.account_balance_by(org, q, MomentBound::end_of_day(to), chart, &key)? {
        let s = m.entry((r.account, r.sub)).or_default();
        s.close_dr += r.dr;
        s.close_cr += r.cr;
    }
    if let Some(pairs) = internal {
        leave_out_internal(&mut m, pairs, &key);
    }
    Ok(m)
}

/// The subconto key of a level of a leaf account from its full subconto ([`level_key`]).
type SubKeyFn<'a> = dyn Fn(&str, &[Option<String>; 3]) -> Option<[Option<String>; 3]> + 'a;

/// Removes from the rows of `m` the internal turnovers of an allocation (`EntryKind::Allocation`,
/// Дт 23 Кт 23 between the keys of the sides) whose two sides fall into the same row by `key`,
/// because a move inside a row does not turn it over. A pair whose sides fall into two rows stays
/// in both: it moves the balance from one row to the other, and without its turnovers the rows
/// would not satisfy «opening + turnovers = closing». Only rows of `m` change; a row that its
/// filter left out is not created.
fn leave_out_internal(m: &mut SaldoMap, pairs: &AllocationPairs, key: &SubKeyFn<'_>) {
    for ((account, dr, cr), amount) in pairs {
        let (Some(a), Some(b)) = (key(account, dr), key(account, cr)) else {
            continue;
        };
        if a != b {
            continue;
        }
        if let Some(s) = m.get_mut(&(account.clone(), a)) {
            s.turn_dr -= Amount::from_scaled(*amount);
            s.turn_cr -= Amount::from_scaled(*amount);
        }
    }
}

/// One currency of a row of the ОСВ with «Валютна сума»: the saldo in hryvnias and
/// in the currency.
#[derive(Debug, Clone, Copy, Default)]
struct CurSaldo {
    uah: Saldo,
    cur: Saldo,
}

impl CurSaldo {
    fn is_zero(&self) -> bool {
        self.uah.is_zero() && self.cur.is_zero()
    }

    fn turnovers(&self) -> CurSaldo {
        CurSaldo {
            uah: self.uah.turnovers(),
            cur: self.cur.turnovers(),
        }
    }
}

/// The balance by currency per (leaf currency account, subconto key of a level). The key `None` is
/// the part in hryvnias (the entries without a currency or in UAH).
type CurrencyMap = BTreeMap<(String, [Option<String>; 3]), BTreeMap<Option<String>, CurSaldo>>;

/// [`detail_saldo_map`] of the currency accounts by currency (level 0 is the account itself). The
/// balances are read by the full detail of an account (its subconto, except the turnover-only
/// kinds, plus the currency: the key by which the ОСВ expands an active-passive account,
/// [`ReadCtx::account_balance_by`]) and added up to the key of the level. The currency amount of
/// every such key is split by the kind of the account as its hryvnia amount is, so an advance and a
/// debt of one counterparty stay apart in the currency too. The amounts of different currencies are
/// never added.
fn currency_saldo_map(
    ctx: &ReadCtx<'_>,
    org: &Id,
    q: &AccountQuery,
    (from, to): (kernel::Date, kernel::Date),
    chart: &Chart,
    detail: &SubcontoDetail,
    k: usize,
) -> Result<CurrencyMap> {
    fn slot<'m>(
        m: &'m mut CurrencyMap,
        account: &str,
        sub: &[Option<String>; 3],
        currency: Option<&str>,
    ) -> &'m mut CurSaldo {
        m.entry((account.to_string(), sub.clone()))
            .or_default()
            .entry(foreign(currency))
            .or_default()
    }
    let q = q.clone().by_currency();
    let key = level_key(chart, detail, k, true);
    let full = |account: &str, sub: &[Option<String>; 3]| {
        let acc = chart.get(account).filter(|a| a.currency)?;
        let mut out = sub.clone();
        for (i, kind) in acc.subconto.iter().enumerate().take(3) {
            if ctx.app().is_turnover_only(kind) {
                out[i] = None;
            }
        }
        Some(out)
    };
    let mut m = CurrencyMap::new();
    for (at, opening) in [
        (MomentBound::start_of_day(from), true),
        (MomentBound::end_of_day(to), false),
    ] {
        for r in ctx.account_balance_by(org, &q, at, chart, &full)? {
            // `full` lets through only the currency accounts of the chart
            let (Some(group), Some(acc)) = (key(&r.account, &r.sub), chart.get(&r.account)) else {
                continue;
            };
            // A row in hryvnias has no amount in a currency: only its hryvnias are added.
            let cur = r.cur().map(|c| split_balance(acc.kind, c.amount()));
            let s = slot(&mut m, &r.account, &group, r.currency.as_deref());
            if opening {
                s.uah.open_dr += r.dr;
                s.uah.open_cr += r.cr;
                if let Some((dr, cr)) = cur {
                    s.cur.open_dr += dr;
                    s.cur.open_cr += cr;
                }
            } else {
                s.uah.close_dr += r.dr;
                s.uah.close_cr += r.cr;
                if let Some((dr, cr)) = cur {
                    s.cur.close_dr += dr;
                    s.cur.close_cr += cr;
                }
            }
        }
    }
    for r in ctx.account_turnovers_by(org, &q, from, to, chart, &key)? {
        let s = slot(&mut m, &r.account, &r.sub, r.currency.as_deref());
        s.uah.turn_dr += r.dr;
        s.uah.turn_cr += r.cr;
        if let (Some(dr), Some(cr)) = (r.cur_debit(), r.cur_credit()) {
            s.cur.turn_dr += dr.amount();
            s.cur.turn_cr += cr.amount();
        }
    }
    Ok(m)
}

impl Saldo {
    /// The turnovers only: a row of a turnover-only subconto has no balance.
    fn turnovers(&self) -> Saldo {
        Saldo {
            turn_dr: self.turn_dr,
            turn_cr: self.turn_cr,
            ..Default::default()
        }
    }

    /// The cells of a row of a turnover-only subconto: the turnovers, no balance cells.
    fn flow_cells(&self, row: ReportRow) -> ReportRow {
        row.sum(&col::TURN_DR, self.turn_dr)
            .sum(&col::TURN_CR, self.turn_cr)
    }
}

// ---------------------------------------------------------------------------------------------
// trial_balance

/// Оборотно-сальдова відомість.
pub struct TrialBalance;

impl TrialBalance {
    /// Report code.
    pub const CODE: &'static str = "trial_balance";
}

struct TbCtx<'a, 'c> {
    ctx: &'a ReadCtx<'c>,
    chart: &'a Chart,
    /// The accounts at index 0, level `k` (1-based) of the detail at index `k`.
    levels: Vec<SaldoMap>,
    detail: SubcontoDetail,
    /// The levels of every leaf account in a detail by types ([`super::by_analytics`]); `None` if
    /// the levels follow the subconto positions of the account ([`AccountDetail::of`]).
    details: Option<BTreeMap<String, AccountDetail>>,
    /// «Валютна сума»: the currency accounts by currency, with the accounts themselves at index 0
    /// and level `k` of the detail at index `k`; empty if the indicator is off.
    currency: Vec<CurrencyMap>,
    show_sub: bool,
    org: Id,
    from: kernel::Date,
    to: kernel::Date,
    names: &'a Names<'a>,
}

impl TbCtx<'_, '_> {
    /// The levels of the detail of the leaf account `code`.
    fn detail_of(&self, code: &str) -> AccountDetail {
        match &self.details {
            // saturate: an account the detail did not read has no levels
            Some(m) => m.get(code).cloned().unwrap_or(AccountDetail {
                levels: Vec::new(),
                flow_from: 0,
            }),
            None => AccountDetail::of(self.ctx, self.chart, &self.detail, code),
        }
    }

    /// Adds «Валютна сума» to a row of the leaf account `code` at level `k` (0 is the account row)
    /// with the subconto key `key`. A row in one foreign currency shows that currency with its
    /// balances and turnovers. A row of several currencies (or of a currency and hryvnias) at the
    /// bottom of the report gets a row per currency under it, with the hryvnias and the amounts of
    /// that currency; a higher row is split by its children instead. A row only in hryvnias is
    /// unchanged.
    fn with_currency(
        &self,
        mut row: ReportRow,
        code: &str,
        (k, key): (usize, &[Option<String>; 3]),
        flow: bool,
        drill: &Drill,
    ) -> ReportRow {
        let Some(groups) = self
            .currency
            .get(k)
            .and_then(|m| m.get(&(code.to_string(), key.clone())))
        else {
            return row;
        };
        let groups: Vec<(&Option<String>, CurSaldo)> = groups
            .iter()
            .map(|(c, s)| (c, if flow { s.turnovers() } else { *s }))
            .filter(|(_, s)| !s.is_zero())
            .collect();
        match groups.as_slice() {
            [(Some(c), s)] => s
                .cur
                .cur_cells(row.text(&col::CURRENCY, c), flow)
                .drill_cells(&cur_saldo_keys(), drill),
            [_, _, ..] if row.children.is_empty() => {
                let level = row.level + 1;
                row.children = groups
                    .iter()
                    .map(|(c, s)| {
                        let code = match c {
                            Some(c) => c.as_str(),
                            // The key `None` of a [`CurrencyMap`] is the part in hryvnias.
                            None => crate::platform::ledger::info::UAH,
                        };
                        let r = ReportRow::new(level)
                            .text(&col::ACCOUNT, "")
                            .text(&col::NAME, code)
                            .text(&col::CURRENCY, code);
                        let r = if flow {
                            s.uah.flow_cells(r)
                        } else {
                            s.uah.cells(r)
                        };
                        let r = match c {
                            Some(_) => s.cur.cur_cells(r, flow),
                            None => r,
                        };
                        r.drill_cells(&[col::NAME.key()], drill)
                            .drill_cells(&saldo_keys(), drill)
                            .drill_cells(&cur_saldo_keys(), drill)
                    })
                    .collect();
                row
            }
            _ => row,
        }
    }

    fn drill(&self, account: &str, subs: Value) -> Drill {
        Drill::report(
            AccountCard::CODE,
            std_params(
                &self.org,
                self.from,
                self.to,
                merge(json!({"account": account}), subs),
            ),
        )
    }

    fn sub_rows(
        &self,
        code: &str,
        d: &AccountDetail,
        k: usize,
        prefix: &[Option<String>],
        level: u32,
    ) -> Vec<ReportRow> {
        let Some(map) = self.levels.get(k) else {
            return Vec::new();
        };
        let flow = d.flow(k);
        let mut out = Vec::new();
        for ((acc, sub), s) in map {
            if acc != code || sub[..k - 1] != *prefix {
                continue;
            }
            let s = if flow { s.turnovers() } else { *s };
            if s.is_zero() {
                continue;
            }
            let value = sub[k - 1].clone();
            // Entries without a value at the level (23 without an item, 92 without a division in
            // the set) get a separate row, named «<не вказано>».
            let name = self.names.of_value(value.as_deref());
            let mut row = ReportRow::new(level)
                .text(&col::ACCOUNT, "")
                .text(&col::NAME, &name);
            if let Some(v) = &value {
                row = row.text(&col::SUBCONTO, v);
            }
            row = if flow {
                s.flow_cells(row)
            } else {
                s.cells(row)
            };
            let drill = self.drill(code, d.sub_params(&sub[..k]));
            row = row
                .drill_cells(&[col::NAME.key()], &drill)
                .drill_cells(&saldo_keys(), &drill);
            if k < d.levels.len() {
                row.children = self.sub_rows(code, d, k + 1, &sub[..k], level + 1);
            }
            row = self.with_currency(row, code, (k, sub), flow, &drill);
            out.push(((value.is_none(), crate::catalog::uk_sort_key(&name)), row));
        }
        // As BAS: the values of a level by their names; the entries without a value last, as the
        // journal-order puts them.
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out.into_iter().map(|(_, r)| r).collect()
    }

    fn node(&self, code: &str, level: u32) -> Option<(ReportRow, Saldo)> {
        let acc = self.chart.get(code)?;
        let leaf = self.chart.is_leaf(code);
        let (saldo, children) = if leaf {
            let s = self.levels[0]
                .get(&(code.to_string(), Default::default()))
                .copied()
                // saturate: a row without the value shows it blank
                .unwrap_or_default();
            let d = self.detail_of(code);
            let children = if d.levels.is_empty() {
                Vec::new()
            } else {
                self.sub_rows(code, &d, 1, &[], level + 1)
            };
            (s, children)
        } else {
            let mut s = Saldo::default();
            let mut children = Vec::new();
            for ch in self.chart.children(code) {
                if let Some((row, cs)) = self.node(ch, level + 1) {
                    s.add(&cs);
                    children.push(row);
                }
            }
            (s, children)
        };
        if saldo.is_zero() && children.is_empty() {
            return None;
        }
        let drill = self.drill(code, json!({}));
        let mut row = ReportRow::new(level)
            .text(&col::ACCOUNT, code)
            .text(&col::NAME, &acc.name)
            .drill_cells(&[col::ACCOUNT.key(), col::NAME.key()], &drill)
            .drill_cells(&saldo_keys(), &drill);
        row = saldo.cells(row);
        let has_sub_accounts = !leaf;
        if has_sub_accounts {
            row = row.style(RowStyle::Group);
        }
        if !has_sub_accounts || self.show_sub || !self.detail.is_empty() {
            row.children = children;
        }
        if leaf {
            row = self.with_currency(row, code, (0, &Default::default()), false, &drill);
        }
        Some((row, saldo))
    }
}

/// The parameters of «Оборотно-сальдова відомість».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct TrialBalanceParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Рахунок", hint = "Порожньо — усі рахунки")]
    pub account: Option<Account>,
    #[field(flatten)]
    pub detail: DetailParams,
    #[field(label = "Рівнів аналітики (0–3)", hint = BY_SUBCONTO_HINT, hidden)]
    pub by_subconto: Option<i64>,
    /// If missing, the report is by sub-accounts.
    #[field(label = "За субрахунками", default_value(json!(true)))]
    pub show_subaccounts: Option<bool>,
    /// BAS «Показники: Валютна сума».
    #[field(label = "Валютна сума", hint = CURRENCY_HINT)]
    pub show_currency: Option<bool>,
    /// If missing, the turnovers of the accounts leave out the internal turnovers of an allocation.
    #[field(label = "Показати внутрішні обороти розподілу", hint = INTERNAL_HINT)]
    pub show_internal: Option<bool>,
}

/// The hint of «Показати внутрішні обороти розподілу».
pub(super) const INTERNAL_HINT: &str = "Обороти Дт 23 Кт 23 (24) між об'єктами витрат під час розподілу витрат закриттям чи документом; без позначки обороти рахунку їх не містять";

/// Removes the internal turnovers of an allocation (`EntryKind::Allocation`: Дт 23 Кт 23 between
/// the keys of the sides) from the turnovers of the accounts of `level` (the rows of the accounts,
/// the key without a subconto), so that the allocation does not double the turnovers of the trial
/// balance by account (Інструкція № 291, рах. 23: the costs of the production, not their moves
/// inside it). The balance does not change, because both sides are on the same account.
///
/// Returns the accounts that have such turnovers in the period. Only their detail rows are worth
/// reading the pairs for (an allocation is of 23 and 24 only, `engine.allocation_kind`).
fn without_internal(
    ctx: &ReadCtx<'_>,
    org: &Id,
    (from, to): (kernel::Date, kernel::Date),
    level: &mut SaldoMap,
) -> Result<Vec<String>> {
    let accounts: Vec<String> = level.keys().map(|(a, _)| a.clone()).collect();
    let internal = internal_turnovers(ctx, org, &accounts, (from, to))?;
    for (account, (dr, cr)) in &internal {
        if let Some(s) = level.get_mut(&(account.clone(), Default::default())) {
            s.turn_dr -= *dr;
            s.turn_cr -= *cr;
        }
    }
    Ok(internal.into_keys().collect())
}

/// The internal turnovers of an allocation, as `(debit, credit)`, for each of `accounts` dated
/// `from..=to`, read from the fold `BY_ANALYTICS`. Accounts without them are left out.
fn internal_turnovers(
    ctx: &ReadCtx<'_>,
    org: &Id,
    accounts: &[String],
    (from, to): (kernel::Date, kernel::Date),
) -> Result<BTreeMap<String, (Amount, Amount)>> {
    let mut out: BTreeMap<String, (Amount, Amount)> = BTreeMap::new();
    for ((account, _), f) in ctx.cost_object_figures(org, accounts, from, to)? {
        if f.alloc_dr != 0 || f.alloc_cr != 0 {
            let e = out.entry(account).or_default();
            e.0 += Amount::from_scaled(f.alloc_dr);
            e.1 += Amount::from_scaled(f.alloc_cr);
        }
    }
    Ok(out)
}

/// Whether an entry is an internal turnover of an allocation (`EntryKind::Allocation`).
fn is_internal(e: &StoredGlEntry) -> bool {
    e.entry.kind == Some(crate::platform::ledger::gl::EntryKind::Allocation)
}

/// The hint of «Валютна сума» of the ОСВ.
const CURRENCY_HINT: &str = "Сальдо й обороти у валюті для валютних рахунків, за валютами";

impl Report for TrialBalance {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(TrialBalance::CODE, "Оборотно-сальдова відомість")
            .keywords(&["ОСВ", "сальдо рахунку", "обороти рахунку"])
            .params(TrialBalanceParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: TrialBalanceParams = read(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let account = p.account.as_ref().map(|a| a.code().to_string());
        // saturate: if the parameter is not given, the report shows the subaccounts (its default)
        let show_sub = p.show_subaccounts.unwrap_or(true);
        // saturate: if the parameter is not given, the report has no «Валютна сума»
        let show_currency = p.show_currency.unwrap_or(false);
        let chart = ctx.chart()?;
        if let Some(a) = &account {
            chart.require(a)?;
        }
        let detail = subconto_detail(
            ctx,
            p.detail.levels(),
            p.by_subconto,
            account.as_deref(),
            &chart,
            0,
            true,
        )?;
        // saturate: if no account is asked for, every account is taken
        let acct = account.clone().unwrap_or_default();
        // The accounts come from the monthly totals (`platform::ledger::saldo`); the subconto
        // levels come from the entries, by the detail of every account.
        let mut levels = vec![
            ctx.account_saldo(&org, &acct, from, to, &chart)?
                .into_iter()
                .map(|(account, s)| ((account, Default::default()), Saldo::from(s)))
                .collect::<SaldoMap>(),
        ];
        // saturate: the option is not given, so the default report is built, without the internal
        // turnovers of an allocation
        let show_internal = p.show_internal.unwrap_or(false);
        // The accounts with an internal turnover of an allocation in the period (from the fold).
        let internal_accounts = if show_internal {
            Vec::new()
        } else {
            without_internal(ctx, &org, (from, to), &mut levels[0])?
        };
        let depth = match &detail {
            SubcontoDetail::Levels(n) => *n,
            SubcontoDetail::Kinds(k) => k.len(),
        };
        let q = AccountQuery::new(&acct);
        let mut details = None;
        match &detail {
            // «Деталізація» by types is grouped by one expression of the analytics (a subconto of
            // the account, the cost object, a set, a derived value).
            SubcontoDetail::Kinds(kinds) if !kinds.is_empty() => {
                // The leaf accounts of the account filter, or of the whole chart.
                let leaves: Vec<String> = match &account {
                    Some(a) => chart.subtree(a),
                    None => chart.all().collect(),
                }
                .into_iter()
                .filter(|a| chart.is_leaf(&a.code))
                .map(|a| a.code.clone())
                .collect();
                let v = super::by_analytics::value_detail(
                    ctx,
                    &org,
                    &leaves,
                    kinds,
                    &[],
                    (from, to),
                    !show_internal,
                )?;
                levels.extend(v.levels);
                details = Some(v.details);
            }
            // The old «Рівнів аналітики» takes the first subconto of every account by its
            // positions.
            SubcontoDetail::Kinds(_) | SubcontoDetail::Levels(_) => {
                let internal = if show_internal {
                    None
                } else {
                    Some(ctx.allocation_pairs(&org, &internal_accounts, from, to)?)
                };
                for k in 1..=depth.min(3) {
                    levels.push(detail_saldo_map(
                        ctx,
                        &org,
                        &q,
                        (from, to),
                        &chart,
                        &detail,
                        k,
                        internal.as_ref(),
                    )?);
                }
            }
        }
        let currency = if show_currency {
            (0..=depth.min(3))
                .map(|k| currency_saldo_map(ctx, &org, &q, (from, to), &chart, &detail, k))
                .collect::<Result<Vec<_>>>()?
        } else {
            Vec::new()
        };
        let names = ctx.names();
        let tb = TbCtx {
            ctx,
            chart: &chart,
            levels,
            detail,
            details,
            currency,
            show_sub,
            org,
            from,
            to,
            names: &names,
        };
        let roots: Vec<String> = match &account {
            Some(a) => vec![a.clone()],
            None => chart.roots().iter().map(|a| a.code.clone()).collect(),
        };
        let org_name = ctx.repr(&org.to_string())?;
        let title = match &account {
            Some(a) => format!("Оборотно-сальдова відомість за рахунком {a}"),
            None => "Оборотно-сальдова відомість".to_string(),
        };
        let mut first = vec![
            col::ACCOUNT.column("Рахунок"),
            col::NAME.column("Найменування"),
        ];
        if show_currency {
            first.extend(currency_columns());
        }
        let mut result = ReportResult::new(
            title,
            format!("{org_name}, {}", period_subtitle(from, to)),
            saldo_columns(first),
        );
        let mut total = Saldo::default();
        let mut off_rows = Vec::new();
        for code in roots {
            if let Some((row, s)) = tb.node(&code, 0) {
                if chart.get(&code).is_some_and(|a| a.off_balance) {
                    off_rows.push(row);
                } else {
                    total.add(&s);
                    result.rows.push(row);
                }
            }
        }
        result.rows.extend(off_rows);
        result.totals = total.totals();
        Ok(result)
    }
}

// ---------------------------------------------------------------------------------------------
// account_card

/// Картка рахунку з наростаючим сальдо.
pub struct AccountCard;

impl AccountCard {
    /// Report code.
    pub const CODE: &'static str = "account_card";
}

/// The group of the running-balance columns of the account card.
const RUNNING_BALANCE: &str = "Поточне сальдо";
/// The group of the running balance in the currency of the row (a currency account).
const RUNNING_BALANCE_CUR: &str = "Поточне сальдо у валюті";

/// A foreign currency code of an entry side (`None` for the hryvnia or no currency).
fn foreign(code: Option<&str>) -> Option<String> {
    // saturate: a missing code is read as a blank one, which is rejected below
    let c = code.unwrap_or("").trim();
    (!c.is_empty() && c != crate::platform::ledger::info::UAH).then(|| c.to_string())
}

/// The currency part of the account card of a currency account: the amount in a currency is the
/// primary value and the hryvnia its translation (П(С)БО 21 п. 5–6), so the card shows «Валюта →
/// Дебет / Кредит у валюті → Поточне сальдо у валюті» before the hryvnia columns
/// ([`ReportResult::arrange`]). The running balance in a currency is kept per currency: a row shows
/// the balance of its own currency.
#[derive(Default)]
struct CurrencyCard {
    /// Net balance (Dt − Kt) in each currency of the card.
    balance: BTreeMap<String, Amount>,
}

impl CurrencyCard {
    fn columns() -> [Column; 5] {
        [
            col::CURRENCY.column("Валюта"),
            col::CUR_DEBIT
                .column("Дебет у валюті")
                .currency_of(&col::CURRENCY),
            col::CUR_CREDIT
                .column("Кредит у валюті")
                .currency_of(&col::CURRENCY),
            col::CUR_BAL_DR
                .column("Дт")
                .group(RUNNING_BALANCE_CUR)
                .state()
                .currency_of(&col::CURRENCY),
            col::CUR_BAL_CR
                .column("Кт")
                .group(RUNNING_BALANCE_CUR)
                .state()
                .currency_of(&col::CURRENCY),
        ]
    }

    /// The balance cells of `currency` on a row.
    fn balance_cells(&self, row: ReportRow, currency: &str) -> ReportRow {
        // saturate: a currency without a balance is zero (no movement)
        let net = self.balance.get(currency).copied().unwrap_or(Amount::ZERO);
        row.text(&col::CURRENCY, currency)
            .net_pair(&col::CUR_BAL_DR, &col::CUR_BAL_CR, net)
    }

    /// The rows «Сальдо на початок / на кінець» in the currencies: on the hryvnia row itself
    /// when the card has one currency, otherwise a row per currency after it.
    fn balance_rows(&self, row: ReportRow, label: &str) -> Vec<ReportRow> {
        match self.balance.keys().collect::<Vec<_>>().as_slice() {
            [] => vec![row],
            [one] => vec![self.balance_cells(row, one)],
            many => {
                let mut out = vec![row];
                for c in many {
                    out.push(
                        self.balance_cells(
                            ReportRow::new(0)
                                .style(RowStyle::Total)
                                .text(&col::DOCUMENT, format!("{label}, {c}")),
                            c,
                        ),
                    );
                }
                out
            }
        }
    }
}

/// «Картка рахунку» of `account` for `period`, by its typed parameters (a key cannot be
/// misspelt).
fn account_card_drill(period: &PeriodParams, account: &str) -> Drill {
    let mut row = crate::fields::Row::new();
    AccountCardParams {
        period: period.clone(),
        // The code of a row of the report: an account of the books, checked when it was posted.
        account: Account::stored(account),
        sub1: None,
        sub2: None,
        sub3: None,
        analytic_type: None,
        analytic_value: None,
        cost_object: None,
        show_internal: None,
    }
    .write(&mut row);
    Drill::report(AccountCard::CODE, Value::Object(row))
}

/// The titles of the documents of the entries of a report, each read once.
#[derive(Default)]
struct DocTitles(BTreeMap<Id, String>);

impl DocTitles {
    /// The title of the document `id` (the recorder of an entry); a recorder without a title gives
    /// an empty cell.
    fn of(&mut self, ctx: &ReadCtx<'_>, id: Id) -> Result<String> {
        if let Some(t) = self.0.get(&id) {
            return Ok(t.clone());
        }
        // saturate: a document without a title gets an empty name
        let t = ctx.document_title(&id)?.unwrap_or_default();
        self.0.insert(id, t.clone());
        Ok(t)
    }
}

fn subs_match(entry_subs: &[Option<String>; 3], filter: &[Option<String>; 3]) -> bool {
    entry_subs
        .iter()
        .zip(filter)
        .all(|(e, f)| f.is_none() || e == f)
}

fn subs_text(names: &Names<'_>, subs: &[Option<String>; 3]) -> String {
    subs.iter()
        .flatten()
        .map(|s| names.get(s))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The parameters of «Картка рахунку».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct AccountCardParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Рахунок")]
    pub account: Account,
    #[field(label = "Аналітика 1", ctor = subconto(Self::F.account, 1))]
    pub sub1: Option<SubcontoValue>,
    #[field(label = "Аналітика 2", ctor = subconto(Self::F.account, 2))]
    pub sub2: Option<SubcontoValue>,
    #[field(label = "Аналітика 3", ctor = subconto(Self::F.account, 3))]
    pub sub3: Option<SubcontoValue>,
    /// A type of the analytics R (a slot, the cost object, a dimension of the entries;
    /// the drill from a row of «Проводки»).
    #[field(label = "Вид аналітики", ctor = analytic_type, hint = ANALYTIC_FILTER_HINT)]
    pub analytic_type: Option<String>,
    #[field(label = "Значення аналітики", ctor = subconto_value(Self::F.analytic_type.name()))]
    pub analytic_value: Option<SubcontoValue>,
    #[field(
        label = "Об'єкт витрат",
        hint = "Лише сторони рахунку з цим об'єктом витрат"
    )]
    pub cost_object: Option<Ref<crate::accounting::analytics::AnalyticObject>>,
    /// If missing, the card leaves out the entries of an internal turnover of an allocation that
    /// have both sides in the card.
    #[field(label = "Показати внутрішні обороти розподілу", hint = INTERNAL_HINT)]
    pub show_internal: Option<bool>,
}

/// The hint of the filter of a card by a type of the analytics.
const ANALYTIC_FILTER_HINT: &str = "Лише сторони рахунку з цим значенням аналітики — в аналітиці рахунку, в об'єкті витрат чи в аналітиці проводки";

/// The filters of a card by the analytics R: the pair «type — value» and the cost object. Field
/// errors: a value without its type, an unknown code.
fn analytic_filters(
    f: (&'static str, &'static str),
    ty: Option<&str>,
    value: Option<&SubcontoValue>,
    cost_object: Option<&Ref<crate::accounting::analytics::AnalyticObject>>,
) -> Result<Vec<crate::platform::ledger::analytics_read::SideHas>> {
    use crate::platform::ledger::analytics_read::SideHas;
    let mut out = Vec::new();
    match (ty, value) {
        (Some(t), Some(v)) => {
            let code = crate::platform::analytics::AnalyticTypeCode::parse(t)
                .map_err(|e| Error::field(f.0, e))?;
            out.push(SideHas::Analytic(code, v.text()));
        }
        (None, Some(_)) => return Err(Error::field(f.0, "Укажіть вид аналітики значення")),
        (_, None) => {}
    }
    if let Some(c) = cost_object {
        out.push(SideHas::CostObject(c.id()));
    }
    Ok(out)
}

impl Report for AccountCard {
    fn meta(&self) -> ReportMeta {
        // chronological: the running balance makes no sense in another order
        ReportMeta::of(AccountCard::CODE, "Картка рахунку")
            .keywords(&["сальдо рахунку", "проводки рахунку"])
            .sortable(false)
            .params(AccountCardParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: AccountCardParams = read(params)?;
        // saturate: the option is not given, so the default report is built, without the internal
        // turnovers of an allocation
        let show_internal = p.show_internal.unwrap_or(false);
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let account = p.account.code().to_string();
        let chart = ctx.chart()?;
        let acc = chart.require(&account)?.clone();
        let subs = sub_texts([&p.sub1, &p.sub2, &p.sub3]);
        // With a filter by a turnover-only subconto (a cash flow item), the card has no balance,
        // only the turnovers of the item.
        let flow = subs
            .iter()
            .zip(&acc.subconto)
            .any(|(v, kind)| v.is_some() && ctx.app().is_turnover_only(kind));
        let mut q = AccountQuery::new(&account);
        q.sub_filter = subs.clone();
        let fp = AccountCardParams::F;
        let mut narrow = analytic_filters(
            (fp.analytic_type.name(), fp.analytic_value.name()),
            p.analytic_type.as_deref(),
            p.analytic_value.as_ref(),
            p.cost_object.as_ref(),
        )?;
        if !narrow.is_empty() {
            for (i, v) in subs.iter().enumerate() {
                if let Some(v) = v {
                    narrow.push(crate::platform::ledger::analytics_read::SideHas::Slot(
                        i,
                        v.clone(),
                    ));
                }
            }
        }
        // The sides of the account that carry the analytics of the filter (`Expr::Analytic`) and
        // their balance before the period (from the fold where it serves).
        let narrowed = if narrow.is_empty() {
            None
        } else {
            let codes: Vec<String> = chart
                .subtree(&account)
                .into_iter()
                .map(|a| a.code.clone())
                .collect();
            Some((
                ctx.analytic_sides(&org, Some(&codes), &narrow, from, to)?,
                narrowed_open(ctx, &org, &codes, &narrow, (from, to))?,
            ))
        };
        let open = if flow {
            Amount::ZERO
        } else if let Some((_, open)) = &narrowed {
            *open
        } else {
            ctx.account_net(&org, &q, MomentBound::start_of_day(from))?
        };
        let narrowed = narrowed.map(|(sides, _)| sides);
        let entries = ctx.gl_entries(&EntryQuery {
            org: Some(org),
            from: Some(from),
            to: Some(to),
            account: Some(account.clone()),
            sub_filter: subs.clone(),
            ..Default::default()
        })?;
        let set: HashSet<String> = chart
            .subtree(&account)
            .into_iter()
            .map(|a| a.code.clone())
            .collect();
        // The entries of the card: (entry, debit side in the account, credit side in it).
        let entries: Vec<(&StoredGlEntry, bool, bool)> = entries
            .iter()
            .map(|e| {
                let kept = |debit: bool| {
                    narrowed
                        .as_ref()
                        .is_none_or(|n| n.sides.contains(&(e.id, debit)))
                };
                let dr_in = set.contains(e.entry.dr.as_str())
                    && subs_match(&e.entry.dr_sub, &subs)
                    && kept(true);
                let cr_in = set.contains(e.entry.cr.as_str())
                    && subs_match(&e.entry.cr_sub, &subs)
                    && kept(false);
                (e, dr_in, cr_in)
            })
            .filter(|(_, d, c)| *d || *c)
            // An internal turnover of an allocation with both sides in the card does not turn it
            // over (the balance stays), so it is left out; one with a single side in the card moves
            // its balance and stays.
            .filter(|(e, d, c)| show_internal || !(*d && *c && is_internal(e)))
            .collect();
        // The currencies of the card come from the opening balance and from the entries in the
        // account (a currency account of the chart, or a settlement in the currency of a contract).
        let mut cur = CurrencyCard::default();
        let cq = q.clone().by_subconto(3).by_currency();
        // The currency balance of a card narrowed by the analytics R is not read by key (the sets
        // are not in the detail of the balance): its hryvnia balance only.
        if !flow && narrowed.is_none() {
            for r in ctx.account_balance(&org, &cq, MomentBound::start_of_day(from))? {
                if let Some(c) = foreign(r.currency.as_deref())
                    && let Some(amount) = r.cur()
                {
                    *cur.balance.entry(c).or_default() += amount.amount();
                }
            }
        }
        for (e, dr_in, cr_in) in &entries {
            for (side_in, code) in [
                (dr_in, &e.entry.dr_currency_code()),
                (cr_in, &e.entry.cr_currency_code()),
            ] {
                if let (true, Some(c)) = (*side_in, foreign(code.as_deref())) {
                    cur.balance.entry(c).or_default();
                }
            }
        }
        let currency_card = !cur.balance.is_empty();
        // An entry of an expense by element (class 8) carries the function account it belongs to
        // (23 / 91–94), where the closing writes it off.
        let with_origin = entries.iter().any(|(e, _, _)| e.entry.origin.is_some());
        let names = ctx.names();
        let mut subtitle = format!(
            "{}, {}",
            ctx.repr(&org.to_string())?,
            period_subtitle(from, to)
        );
        let sub_names: Vec<String> = subs.iter().flatten().map(|s| names.get(s)).collect();
        if !sub_names.is_empty() {
            subtitle.push_str(&format!("; {}", sub_names.join(", ")));
        }
        let mut columns = vec![
            col::DATE.column("Дата"),
            col::DOCUMENT.column("Документ"),
            col::CONTENT.column("Зміст"),
            col::DR.column("Дт"),
            col::DR_SUB.column("Аналітика Дт"),
            col::CR.column("Кт"),
            col::CR_SUB.column("Аналітика Кт"),
        ];
        if with_origin {
            columns.push(col::ORIGIN.column("Рахунок витрат"));
        }
        if currency_card {
            let mut c = CurrencyCard::columns().to_vec();
            if flow {
                c.retain(|c| c.key != col::CUR_BAL_DR.key() && c.key != col::CUR_BAL_CR.key());
            }
            columns.extend(c);
        }
        columns.extend([col::DEBIT.column("Дебет"), col::CREDIT.column("Кредит")]);
        if !flow {
            columns.extend([
                // The running balance after each entry: a state under «Поточне сальдо», as in BAS,
                // not a «Сальдо Дт» read as a remainder.
                col::BAL_DR.column("Дт").group(RUNNING_BALANCE).state(),
                col::BAL_CR.column("Кт").group(RUNNING_BALANCE).state(),
            ]);
        }
        let mut result = ReportResult::new(
            format!("Картка рахунку {} «{}»", acc.code, acc.name),
            subtitle,
            columns,
        );
        let (odr, ocr) = split_net(open);
        if !flow {
            let opening = ReportRow::new(0)
                .style(RowStyle::Total)
                .text(&col::DOCUMENT, "Сальдо на початок")
                .pair(&col::BAL_DR, &col::BAL_CR, odr, ocr);
            result
                .rows
                .extend(cur.balance_rows(opening, "Сальдо на початок"));
        }
        let mut balance = open;
        let mut debit_total = Amount::ZERO;
        let mut credit_total = Amount::ZERO;
        let (mut cur_debit, mut cur_credit) = (Amount::ZERO, Amount::ZERO);
        let mut titles = DocTitles::default();
        for &(e, dr_in, cr_in) in &entries {
            let debit = if dr_in { e.entry.amount } else { Amount::ZERO };
            let credit = if cr_in { e.entry.amount } else { Amount::ZERO };
            balance = balance + debit - credit;
            debit_total += debit;
            credit_total += credit;
            let title = titles.of(ctx, e.recorder_id)?;
            let (bdr, bcr) = split_net(balance);
            let drill = Drill::document(e.recorder_id);
            let mut row = ReportRow::new(0)
                .day(&col::DATE, e.moment.date)
                .text(&col::DOCUMENT, title)
                .text(&col::CONTENT, &e.entry.content)
                .text(&col::DR, &e.entry.dr)
                .text(&col::DR_SUB, subs_text(&names, &e.entry.dr_sub))
                .text(&col::CR, &e.entry.cr)
                .text(&col::CR_SUB, subs_text(&names, &e.entry.cr_sub))
                .sum(&col::DEBIT, debit)
                .sum(&col::CREDIT, credit);
            if let Some(o) = &e.entry.origin {
                row = row.text(&col::ORIGIN, o.account.as_str());
            }
            if !flow {
                row = row.pair(&col::BAL_DR, &col::BAL_CR, bdr, bcr);
            }
            row = row.text(&col::RECORDER, e.recorder_id).drill_row(
                col::DOCUMENT.key(),
                &[
                    col::DATE.key(),
                    col::CONTENT.key(),
                    col::DR.key(),
                    col::CR.key(),
                    col::DEBIT.key(),
                    col::CREDIT.key(),
                ],
                &drill,
            );
            if currency_card {
                let dr_cur = foreign(e.entry.dr_currency_code().as_deref()).filter(|_| dr_in);
                let cr_cur = foreign(e.entry.cr_currency_code().as_deref()).filter(|_| cr_in);
                // saturate: an entry without a currency amount of the debit moves no currency
                let dr_amount = e.entry.dr_cur_amount().unwrap_or(Amount::ZERO);
                // saturate: an entry without a currency amount of the credit moves no currency
                let cr_amount = e.entry.cr_cur_amount().unwrap_or(Amount::ZERO);
                if let Some(c) = &dr_cur {
                    *cur.balance.entry(c.clone()).or_default() += dr_amount;
                }
                if let Some(c) = &cr_cur {
                    *cur.balance.entry(c.clone()).or_default() -= cr_amount;
                }
                // The row currency: of its side in the account (of the debit when both sides are in
                // it).
                if let Some(c) = dr_cur.clone().or(cr_cur.clone()) {
                    if dr_cur.as_ref() == Some(&c) {
                        row = row.sum(&col::CUR_DEBIT, dr_amount);
                        cur_debit += dr_amount;
                    }
                    if cr_cur.as_ref() == Some(&c) {
                        row = row.sum(&col::CUR_CREDIT, cr_amount);
                        cur_credit += cr_amount;
                    }
                    row = if flow {
                        row.text(&col::CURRENCY, c.as_str())
                    } else {
                        cur.balance_cells(row, &c)
                    }
                    .drill_row(
                        col::DOCUMENT.key(),
                        &[col::CUR_DEBIT.key(), col::CUR_CREDIT.key()],
                        &drill,
                    );
                }
            }
            result.rows.push(row);
        }
        let (cdr, ccr) = split_net(balance);
        let mut turnovers = ReportRow::new(0)
            .style(RowStyle::Total)
            .text(&col::DOCUMENT, "Обороти за період")
            .sum(&col::DEBIT, debit_total)
            .sum(&col::CREDIT, credit_total);
        // The turnovers in a currency add up only in one currency.
        if let [one] = cur.balance.keys().collect::<Vec<_>>().as_slice() {
            turnovers = turnovers
                .text(&col::CURRENCY, one.as_str())
                .sum(&col::CUR_DEBIT, cur_debit)
                .sum(&col::CUR_CREDIT, cur_credit);
            result.totals.put(col::CUR_DEBIT.key(), cur_debit);
            result.totals.put(col::CUR_CREDIT.key(), cur_credit);
        }
        result.rows.push(turnovers);
        if flow {
            result.totals.put(col::DEBIT.key(), debit_total);
            result.totals.put(col::CREDIT.key(), credit_total);
            return Ok(result);
        }
        let closing = ReportRow::new(0)
            .style(RowStyle::Total)
            .text(&col::DOCUMENT, "Сальдо на кінець")
            .pair(&col::BAL_DR, &col::BAL_CR, cdr, ccr);
        result
            .rows
            .extend(cur.balance_rows(closing, "Сальдо на кінець"));
        put_balance(
            &mut result.totals,
            col::OPEN_DR.key(),
            col::OPEN_CR.key(),
            odr,
            ocr,
        );
        result.totals.put(col::DEBIT.key(), debit_total);
        result.totals.put(col::CREDIT.key(), credit_total);
        put_balance(
            &mut result.totals,
            col::CLOSE_DR.key(),
            col::CLOSE_CR.key(),
            cdr,
            ccr,
        );
        Ok(result)
    }
}

// ---------------------------------------------------------------------------------------------
// account_analysis

/// Аналіз рахунку: обороти з кореспондуючими рахунками.
pub struct AccountAnalysis;

impl AccountAnalysis {
    /// Report code.
    pub const CODE: &'static str = "account_analysis";
}

/// The hint of «За субрахунками» of «Аналіз рахунку».
const ANALYSIS_SUBACCOUNTS_HINT: &str = "Обороти кожного субрахунку окремо, під ним — кор. рахунки";

/// The parameters of «Аналіз рахунку».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct AccountAnalysisParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Рахунок")]
    pub account: Account,
    /// If missing, the report is by sub-accounts, as with «За субрахунками» of the trial balance.
    #[field(
        label = "За субрахунками",
        default_value(json!(true)),
        hint = ANALYSIS_SUBACCOUNTS_HINT
    )]
    pub show_subaccounts: Option<bool>,
    /// If missing, the internal turnovers of an allocation (the account against itself) are left
    /// out.
    #[field(label = "Показати внутрішні обороти розподілу", hint = INTERNAL_HINT)]
    pub show_internal: Option<bool>,
    /// A type of the analytics R and its value, as in «Картка рахунку».
    #[field(label = "Вид аналітики", ctor = analytic_type, hint = ANALYTIC_FILTER_HINT)]
    pub analytic_type: Option<String>,
    #[field(label = "Значення аналітики", ctor = subconto_value(Self::F.analytic_type.name()))]
    pub analytic_value: Option<SubcontoValue>,
    #[field(
        label = "Об'єкт витрат",
        hint = "Лише сторони рахунку з цим об'єктом витрат"
    )]
    pub cost_object: Option<Ref<crate::accounting::analytics::AnalyticObject>>,
}

/// Turnovers `(debit, credit)` by own leaf account and corresponding account.
type CorrTurnovers = BTreeMap<String, BTreeMap<String, (Amount, Amount)>>;

/// The turnovers of the sides of an account subtree narrowed by the analytics R
/// ([`ReadCtx::analytic_sides`]) by (own leaf account, corresponding account), and the net balance
/// of those sides before the period: «Аналіз рахунку» with a filter by a type. An internal turnover
/// of an allocation with both sides kept is left out unless `show_internal` (the account against
/// itself).
fn narrowed_corr(
    ctx: &ReadCtx<'_>,
    org: &Id,
    (account, codes): (&str, &[String]),
    narrow: &[crate::platform::ledger::analytics_read::SideHas],
    (from, to): (chrono::NaiveDate, chrono::NaiveDate),
    show_internal: bool,
) -> Result<(Amount, CorrTurnovers)> {
    let sides = ctx.analytic_sides(org, Some(codes), narrow, from, to)?;
    let open = narrowed_open(ctx, org, codes, narrow, (from, to))?;
    let entries = ctx.gl_entries(&EntryQuery {
        org: Some(*org),
        from: Some(from),
        to: Some(to),
        account: Some(account.to_string()),
        ..Default::default()
    })?;
    let mut out = CorrTurnovers::new();
    for e in &entries {
        let dr_in = sides.sides.contains(&(e.id, true));
        let cr_in = sides.sides.contains(&(e.id, false));
        if dr_in && cr_in && !show_internal && is_internal(e) {
            continue;
        }
        if dr_in {
            out.entry(e.entry.dr.as_str().to_string())
                .or_default()
                .entry(e.entry.cr.as_str().to_string())
                .or_default()
                .0 += e.entry.amount;
        }
        if cr_in {
            out.entry(e.entry.cr.as_str().to_string())
                .or_default()
                .entry(e.entry.dr.as_str().to_string())
                .or_default()
                .1 += e.entry.amount;
        }
    }
    Ok((open, out))
}

/// The net balance before `from` of the sides of `codes` (an account with its sub-accounts) that
/// carry `narrow`. It is read from the fold `BY_ANALYTICS` by months where the fold serves, not
/// from all the entries since the start of the books ([`ReadCtx::analytic_figures`]).
fn narrowed_open(
    ctx: &ReadCtx<'_>,
    org: &Id,
    codes: &[String],
    narrow: &[crate::platform::ledger::analytics_read::SideHas],
    (from, to): (chrono::NaiveDate, chrono::NaiveDate),
) -> Result<Amount> {
    let figures = ctx.analytic_figures(
        org,
        crate::platform::ledger::analytics_read::ValueRead {
            accounts: codes,
            codes: &[],
            has: narrow,
        },
        from,
        to,
    )?;
    Ok(Amount::from_scaled(figures.values().map(|f| f.open).sum()))
}

/// A row «кор. рахунок» of «Аналіз рахунку»: the turnovers of `own` (the analysed account or
/// one of its sub-accounts) against `corr`, each side drilling into the journal of its entries.
fn corr_row(
    chart: &Chart,
    period: (&Id, chrono::NaiveDate, chrono::NaiveDate),
    level: u32,
    own: &str,
    corr: &str,
    (d, c): (Amount, Amount),
) -> ReportRow {
    let (org, from, to) = period;
    // saturate: an account the chart has not is named by its code alone
    let corr_name = chart.get(corr).map(|a| a.name.clone()).unwrap_or_default();
    let mut row = ReportRow::new(level)
        .text(&col::CORR, corr)
        .text(&col::NAME, corr_name)
        .sum(&col::DEBIT, d)
        .sum(&col::CREDIT, c);
    if !d.is_zero() {
        row = row.drill(
            col::DEBIT.key(),
            Drill::report(
                EntriesJournal::CODE,
                std_params(org, from, to, json!({"dr": own, "cr": corr})),
            ),
        );
    }
    if !c.is_zero() {
        row = row.drill(
            col::CREDIT.key(),
            Drill::report(
                EntriesJournal::CODE,
                std_params(org, from, to, json!({"dr": corr, "cr": own})),
            ),
        );
    }
    row
}

impl Report for AccountAnalysis {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(AccountAnalysis::CODE, "Аналіз рахунку")
            .params(AccountAnalysisParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: AccountAnalysisParams = read(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let account = p.account.code().to_string();
        let chart = ctx.chart()?;
        let acc = chart.require(&account)?.clone();
        let fp = AccountAnalysisParams::F;
        let narrow = analytic_filters(
            (fp.analytic_type.name(), fp.analytic_value.name()),
            p.analytic_type.as_deref(),
            p.analytic_value.as_ref(),
            p.cost_object.as_ref(),
        )?;
        // «За субрахунками»: a group account shows which of its sub-accounts each turnover belongs
        // to, with the sub-account as a group row and its corresponding accounts under it.
        let by_sub = p.show_subaccounts != Some(false) && !chart.children(&account).is_empty();
        if !narrow.is_empty() {
            let codes: Vec<String> = chart
                .subtree(&account)
                .into_iter()
                .map(|a| a.code.clone())
                .collect();
            let (open, leaves) = narrowed_corr(
                ctx,
                &org,
                (&account, &codes),
                &narrow,
                (from, to),
                // saturate: the option is not given, so the default report is built, without the internal
                // turnovers of an allocation
                p.show_internal.unwrap_or(false),
            )?;
            let mut by_corr = CorrTurnovers::new();
            let mut close = open;
            for (leaf, corrs) in leaves {
                let own = if by_sub { leaf } else { account.clone() };
                for (corr, (d, c)) in corrs {
                    close = close + d - c;
                    let e = by_corr
                        .entry(own.clone())
                        .or_default()
                        .entry(corr)
                        .or_default();
                    e.0 += d;
                    e.1 += c;
                }
            }
            return analysis_result(ctx, &p, &chart, &acc, (open, close), by_corr, by_sub);
        }
        let q = AccountQuery::new(&account);
        let open = ctx.account_net(&org, &q, MomentBound::start_of_day(from))?;
        let close = ctx.account_net(&org, &q, MomentBound::end_of_day(to))?;
        let corr = ctx.corr_turnovers(&org, &account, from, to)?;
        // Own account (the analysed one, or its sub-account) -> corr -> (debit, credit).
        let mut by_corr = CorrTurnovers::new();
        for r in corr {
            let own = if by_sub { r.account } else { account.clone() };
            let e = by_corr.entry(own).or_default().entry(r.corr).or_default();
            e.0 += r.dr;
            e.1 += r.cr;
        }
        // The internal turnovers of an allocation (Дт 23 Кт 23, the leaf account against itself)
        // are on both sides of the account's row, as its own correspondent.
        // saturate: if the flag is not given, the report defaults to leaving out the internal
        // turnovers of an allocation
        if !p.show_internal.unwrap_or(false) {
            let leaves: Vec<String> = chart
                .subtree(&account)
                .into_iter()
                .map(|a| a.code.clone())
                .collect();
            // From the fold: an allocation is of 23 and 24 only (`engine.allocation_kind`).
            for (leaf, (dr, cr)) in internal_turnovers(ctx, &org, &leaves, (from, to))? {
                let own = if by_sub {
                    leaf.clone()
                } else {
                    account.clone()
                };
                let Some(corrs) = by_corr.get_mut(&own) else {
                    continue;
                };
                if let Some(e) = corrs.get_mut(&leaf) {
                    e.0 -= dr;
                    e.1 -= cr;
                    if e.0.is_zero() && e.1.is_zero() {
                        corrs.remove(&leaf);
                    }
                }
                if corrs.is_empty() {
                    by_corr.remove(&own);
                }
            }
        }
        analysis_result(ctx, &p, &chart, &acc, (open, close), by_corr, by_sub)
    }
}

/// The result of «Аналіз рахунку»: the opening balance, the turnovers against the corresponding
/// accounts (by the sub-accounts, `by_sub`), the turnovers and the closing balance.
fn analysis_result(
    ctx: &ReadCtx<'_>,
    p: &AccountAnalysisParams,
    chart: &Chart,
    acc: &crate::accounts::Account,
    (open, close): (Amount, Amount),
    by_corr: CorrTurnovers,
    by_sub: bool,
) -> Result<ReportResult> {
    let org = p.period.org();
    let (from, to) = p.period.range()?;
    let mut columns = vec![
        col::CORR.column("Кор. рахунок"),
        col::NAME.column("Найменування"),
        col::DEBIT.column("Дебет"),
        col::CREDIT.column("Кредит"),
    ];
    if by_sub {
        columns.insert(0, col::ACCOUNT.column("Субрахунок"));
    }
    let mut result = ReportResult::new(
        format!("Аналіз рахунку {} «{}»", acc.code, acc.name),
        format!(
            "{}, {}",
            ctx.repr(&org.to_string())?,
            period_subtitle(from, to)
        ),
        columns,
    );
    let (odr, ocr) = split_net(open);
    result.rows.push(
        ReportRow::new(0)
            .style(RowStyle::Total)
            .text(&col::NAME, "Сальдо на початок")
            .pair(&col::DEBIT, &col::CREDIT, odr, ocr),
    );
    let (mut td, mut tc) = (Amount::ZERO, Amount::ZERO);
    let period = (&org, from, to);
    for (own, corrs) in by_corr {
        let (mut sd, mut sc) = (Amount::ZERO, Amount::ZERO);
        let level = u32::from(by_sub);
        let mut rows = Vec::new();
        for (corr, (d, c)) in corrs {
            sd += d;
            sc += c;
            rows.push(corr_row(chart, period, level, &own, &corr, (d, c)));
        }
        td += sd;
        tc += sc;
        if !by_sub {
            result.rows.extend(rows);
            continue;
        }
        // This is a sub-account of the analysed account, so it is in the chart.
        let name = chart.require(&own)?.name.clone();
        let card = account_card_drill(&p.period, &own);
        let mut group = ReportRow::new(0)
            .style(RowStyle::Group)
            .text(&col::ACCOUNT, &own)
            .text(&col::NAME, name)
            .sum(&col::DEBIT, sd)
            .sum(&col::CREDIT, sc)
            .drill_cells(&[col::ACCOUNT.key()], &card);
        group.children = rows;
        result.rows.push(group);
    }
    result.rows.push(
        ReportRow::new(0)
            .style(RowStyle::Total)
            .text(&col::NAME, "Обороти за період")
            .sum(&col::DEBIT, td)
            .sum(&col::CREDIT, tc),
    );
    let (cdr, ccr) = split_net(close);
    result.rows.push(
        ReportRow::new(0)
            .style(RowStyle::Total)
            .text(&col::NAME, "Сальдо на кінець")
            .pair(&col::DEBIT, &col::CREDIT, cdr, ccr),
    );
    put_balance(
        &mut result.totals,
        col::OPEN_DR.key(),
        col::OPEN_CR.key(),
        odr,
        ocr,
    );
    result.totals.put(col::DEBIT.key(), td);
    result.totals.put(col::CREDIT.key(), tc);
    put_balance(
        &mut result.totals,
        col::CLOSE_DR.key(),
        col::CLOSE_CR.key(),
        cdr,
        ccr,
    );
    Ok(result)
}

// ---------------------------------------------------------------------------------------------
// subconto_analysis

/// Аналіз субконто: сальдо й обороти за значенням аналітики по всіх рахунках.
pub struct SubcontoAnalysis;

impl SubcontoAnalysis {
    /// Report code.
    pub const CODE: &'static str = "subconto_analysis";
}

/// The hint of «Деталізація 1–2» of «Аналіз субконто».
const SUBCONTO_DETAIL_HINT: &str =
    "Вид аналітики під рахунком (для рахунків, які його мають). Порожньо — без нього";

/// The parameters of «Аналіз субконто».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct SubcontoAnalysisParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Вид аналітики", ctor = analytic_type)]
    pub kind: String,
    #[field(
        label = "Значення",
        ctor = subconto_value(Self::F.kind.name()),
        hint = "Порожньо — усі значення"
    )]
    pub value: Option<SubcontoValue>,
    #[field(label = "Деталізація 1", ctor = analytic_type, hint = SUBCONTO_DETAIL_HINT)]
    pub detail1: Option<String>,
    #[field(label = "Деталізація 2", ctor = analytic_type, hint = SUBCONTO_DETAIL_HINT)]
    pub detail2: Option<String>,
    /// If missing, the internal turnovers of an allocation are left out.
    #[field(label = "Показати внутрішні обороти розподілу", hint = INTERNAL_HINT)]
    pub show_internal: Option<bool>,
}

impl Report for SubcontoAnalysis {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(SubcontoAnalysis::CODE, "Аналіз аналітики")
            .params(SubcontoAnalysisParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: SubcontoAnalysisParams = read(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let kind = p.kind.clone();
        let value = p.value.as_ref().map(SubcontoValue::text);
        let app = ctx.app();
        // The name of a kind is that of the subconto kind, or else of an analytic type of the
        // database.
        let label = |k: &str| -> Result<Option<String>> {
            if let Some(d) = app.subconto_kind(k) {
                return Ok(Some(d.label.clone()));
            }
            if crate::platform::analytics::AnalyticTypeCode::parse(k).is_err() {
                return Ok(None);
            }
            Ok(crate::accounting::analytics::types::type_item(ctx, k)?.map(|i| i.name))
        };
        let kind_label = label(&kind)?.ok_or_else(|| {
            Error::field(
                SubcontoAnalysisParams::F.kind.name(),
                format!("Невідомий вид аналітики «{kind}»"),
            )
        })?;
        // «Деталізація»: the kinds under the account, after the analysed one
        let mut kinds = vec![kind.clone()];
        let mut errors = Vec::new();
        let f = SubcontoAnalysisParams::F;
        for (field, k) in [
            (f.detail1.name(), &p.detail1),
            (f.detail2.name(), &p.detail2),
        ] {
            let Some(k) = k.clone() else { continue };
            match label(&k)? {
                None => errors.push(FieldError::new(
                    field,
                    format!("Невідомий вид аналітики «{k}»"),
                )),
                Some(l) if kinds.contains(&k) => {
                    errors.push(FieldError::new(field, format!("«{l}» уже обрано вище")))
                }
                Some(_) => kinds.push(k),
            }
        }
        Error::check(errors)?;
        let detail = SubcontoDetail::Kinds(kinds.clone());
        let chart = ctx.chart()?;
        let used: BTreeSet<String> = {
            let mut stmt = ctx.conn().prepare_cached(
                "SELECT dr_account FROM led_core_gl_entries WHERE org_id = ?1 AND dr_account IS NOT NULL AND date <= ?2
                 UNION SELECT cr_account FROM led_core_gl_entries WHERE org_id = ?1 AND cr_account IS NOT NULL AND date <= ?2",
            )?;
            let rows = stmt.query_map(rusqlite::params![org, to], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        // Take the balance accounts whose sides may carry the kind, either as their subconto or as
        // a type of R on a ceiling that admits it; one expression reads both.
        let accounts: Vec<String> = chart
            .all()
            .filter(|a| {
                used.contains(&a.code)
                    && !a.off_balance
                    && super::by_analytics::may_carry(&chart, &a.code, &kind)
            })
            .map(|a| a.code.clone())
            .collect();
        let code = crate::platform::analytics::AnalyticTypeCode::parse(&kind)
            .map_err(|e| Error::field(f.kind.name(), e))?;
        let has: Vec<crate::platform::ledger::analytics_read::SideHas> = value
            .iter()
            .map(|v| {
                crate::platform::ledger::analytics_read::SideHas::Analytic(code.clone(), v.clone())
            })
            .collect();
        let read = super::by_analytics::value_detail(
            ctx,
            &org,
            &accounts,
            &kinds,
            &has,
            (from, to),
            // saturate: the option is not given, so the default report is built, without the internal
            // turnovers of an allocation
            !p.show_internal.unwrap_or(false),
        )?;
        // Level 1 is of the analysed kind only on an account that carries it.
        let first_is_kind = |a: &str| {
            read.details
                .get(a)
                .and_then(|d| d.levels.first())
                .is_some_and(|l| match l {
                    Level::Slot(p) => chart
                        .get(a)
                        .and_then(|acc| acc.subconto.get(*p))
                        .is_some_and(|k| *k == kind),
                    Level::Type(k) => *k == kind,
                })
        };
        let mut levels: Vec<SaldoMap> = vec![SaldoMap::new()];
        levels.extend(read.levels);
        // Value -> account -> saldo.
        let mut data: BTreeMap<String, BTreeMap<String, Saldo>> = BTreeMap::new();
        for ((a, sub), s) in levels.get(1).into_iter().flatten() {
            let Some(v) = sub[0].clone() else { continue };
            if !first_is_kind(a) {
                continue;
            }
            data.entry(v)
                .or_default()
                .entry(a.clone())
                .or_default()
                .add(s);
        }
        // A turnover-only kind (a cash flow item) has no balance.
        let flow = super::by_analytics::turnover_only(ctx, &kind)?;
        let shown = |s: &Saldo| if flow { s.turnovers() } else { *s };
        let cells = |s: &Saldo, row: ReportRow| {
            if flow {
                s.flow_cells(row)
            } else {
                s.cells(row)
            }
        };
        let names = ctx.names();
        let details = read.details;
        let tb = TbCtx {
            ctx,
            chart: &chart,
            levels,
            detail: detail.clone(),
            details: Some(details),
            currency: Vec::new(),
            show_sub: true,
            org,
            from,
            to,
            names: &names,
        };
        let mut result = ReportResult::new(
            format!("Аналіз аналітики «{kind_label}»"),
            format!(
                "{}, {}",
                ctx.repr(&org.to_string())?,
                period_subtitle(from, to)
            ),
            saldo_columns(vec![
                col::SUBCONTO.column("Значення"),
                col::ACCOUNT.column("Рахунок"),
            ]),
        );
        let mut total = Saldo::default();
        let mut rows: Vec<(String, ReportRow)> = Vec::new();
        for (v, accounts) in data {
            let mut vs = Saldo::default();
            let mut children = Vec::new();
            for (a, s) in accounts {
                let s = shown(&s);
                if s.is_zero() {
                    continue;
                }
                vs.add(&s);
                let d = tb.detail_of(&a);
                let drill = Drill::report(
                    AccountCard::CODE,
                    std_params(
                        &org,
                        from,
                        to,
                        merge(json!({"account": a}), d.sub_params(&[Some(v.clone())])),
                    ),
                );
                let mut row = cells(&s, ReportRow::new(1).text(&col::ACCOUNT, &a))
                    .drill_cells(&[col::ACCOUNT.key()], &drill)
                    .drill_cells(&saldo_keys(), &drill);
                if d.levels.len() > 1 {
                    row.children = tb.sub_rows(&a, &d, 2, &[Some(v.clone())], 2);
                }
                children.push(row);
            }
            if children.is_empty() {
                continue;
            }
            total.add(&vs);
            let name = names.get(&v);
            let mut row = cells(
                &vs,
                ReportRow::new(0)
                    .style(RowStyle::Group)
                    .text(&col::SUBCONTO, &name)
                    .text(&col::VALUE, &v),
            );
            row.children = children;
            rows.push((crate::catalog::uk_sort_key(&name), row));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        result.rows = rows.into_iter().map(|(_, r)| r).collect();
        result.totals = if flow {
            let mut m = serde_json::Map::new();
            m.put(col::TURN_DR.key(), total.turn_dr);
            m.put(col::TURN_CR.key(), total.turn_cr);
            m
        } else {
            total.totals()
        };
        Ok(result)
    }
}

// ---------------------------------------------------------------------------------------------
// subconto_card

/// Картка аналітики: проводки за значенням аналітики (основний засіб, контрагент, товар,
/// працівник…) по всіх рахунках, де воно стоїть — рух об'єкта обліку.
pub struct SubcontoCard;

impl SubcontoCard {
    /// Report code.
    pub const CODE: &'static str = "subconto_card";
}

/// The hint of «Рахунок» of «Картка аналітики».
const SUBCONTO_CARD_ACCOUNT_HINT: &str = "Порожньо — усі балансові рахунки з цим видом аналітики";

/// The parameters of «Картка аналітики».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct SubcontoCardParams {
    #[field(flatten)]
    pub period: PeriodParams,
    /// A subconto kind or a type of the analytics R (the code of an
    /// `analytic_type`, read by `Expr::Analytic`).
    #[field(label = "Вид аналітики", ctor = analytic_type)]
    pub kind: String,
    #[field(label = "Значення", ctor = subconto_value(Self::F.kind.name()))]
    pub value: SubcontoValue,
    #[field(label = "Рахунок", hint = SUBCONTO_CARD_ACCOUNT_HINT)]
    pub account: Option<Account>,
}

impl Report for SubcontoCard {
    fn meta(&self) -> ReportMeta {
        // Chronological, as «Журнал проводок» and «Картка рахунку».
        ReportMeta::of(SubcontoCard::CODE, "Картка аналітики")
            .keywords(&[
                "проводки за аналітикою",
                "проводки контрагента",
                "проводки основного засобу",
                "рух об'єкта",
            ])
            .sortable(false)
            .params(SubcontoCardParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: SubcontoCardParams = read(params)?;
        let f = SubcontoCardParams::F;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let chart = ctx.chart()?;
        let account = p.account.as_ref().map(|a| a.code().to_string());
        let code = crate::platform::analytics::AnalyticTypeCode::parse(&p.kind)
            .map_err(|e| Error::field(f.kind.name(), e))?;
        let kind_label = match ctx.app().subconto_kind(&p.kind) {
            Some(d) => d.label.clone(),
            None => crate::accounting::analytics::types::type_name(ctx, &p.kind)?,
        };
        // The card covers the account of the filter with its sub-accounts, or else every balance
        // account (off-balance ones are left out, as in «Аналіз аналітики»).
        let scope: Vec<String> = match &account {
            Some(a) => {
                let acc = chart.require(a)?;
                if !super::by_analytics::may_carry_under(&chart, a, &p.kind) {
                    return Err(Error::field(
                        f.account.name(),
                        format!("Рахунок {} не має аналітики «{kind_label}»", acc.code),
                    ));
                }
                chart
                    .subtree(a)
                    .into_iter()
                    .map(|s| s.code.clone())
                    .collect()
            }
            None => chart
                .all()
                .filter(|a| !a.off_balance)
                .map(|a| a.code.clone())
                .collect(),
        };
        // Find the sides that carry the value, whether in the slot of a subconto kind, on the cost
        // object, in the set of dimensions or as a derived value: one expression covers every kind.
        let value = p.value.text();
        let sides = ctx.analytic_sides(
            &org,
            Some(&scope),
            &[crate::platform::ledger::analytics_read::SideHas::Analytic(
                code,
                value.clone(),
            )],
            from,
            to,
        )?;
        let mut ids: Vec<i64> = sides.sides.iter().map(|(id, _)| *id).collect();
        ids.sort_unstable();
        ids.dedup();
        let entries = ctx.gl_entries(&EntryQuery {
            org: Some(org),
            from: Some(from),
            to: Some(to),
            ids: Some(ids),
            ..Default::default()
        })?;
        let names = ctx.names();
        let mut subtitle = format!(
            "{}, {}",
            ctx.repr(&org.to_string())?,
            period_subtitle(from, to)
        );
        if let Some(a) = &account {
            subtitle.push_str(&format!("; рахунок {a}"));
        }
        let mut result = ReportResult::new(
            format!("Картка аналітики «{kind_label}»: {}", names.get(&value)),
            subtitle,
            vec![
                col::DATE.column("Дата"),
                col::DOCUMENT.column("Документ"),
                col::CONTENT.column("Зміст"),
                col::DR.column("Дт"),
                col::DR_SUB.column("Аналітика Дт"),
                col::CR.column("Кт"),
                col::CR_SUB.column("Аналітика Кт"),
                col::DEBIT.column("Дебет"),
                col::CREDIT.column("Кредит"),
            ],
        );
        let (mut debit_total, mut credit_total) = (Amount::ZERO, Amount::ZERO);
        let mut titles = DocTitles::default();
        for e in &entries {
            // The amount goes to the side that holds the value. An entry between two accounts of
            // the value (an offset of an advance) counts it on both sides, as in «Аналіз
            // аналітики».
            let debit = if sides.sides.contains(&(e.id, true)) {
                e.entry.amount
            } else {
                Amount::ZERO
            };
            let credit = if sides.sides.contains(&(e.id, false)) {
                e.entry.amount
            } else {
                Amount::ZERO
            };
            debit_total += debit;
            credit_total += credit;
            let title = titles.of(ctx, e.recorder_id)?;
            let drill = Drill::document(e.recorder_id);
            result.rows.push(
                ReportRow::new(0)
                    .day(&col::DATE, e.moment.date)
                    .text(&col::DOCUMENT, title)
                    .text(&col::CONTENT, &e.entry.content)
                    .text(&col::DR, &e.entry.dr)
                    .text(&col::DR_SUB, subs_text(&names, &e.entry.dr_sub))
                    .text(&col::CR, &e.entry.cr)
                    .text(&col::CR_SUB, subs_text(&names, &e.entry.cr_sub))
                    .sum(&col::DEBIT, debit)
                    .sum(&col::CREDIT, credit)
                    .text(&col::RECORDER, e.recorder_id)
                    // Only the document cell is marked; the other cells open the document too,
                    // without the underline (as in the account card).
                    .drill_row(
                        col::DOCUMENT.key(),
                        &[
                            col::DATE.key(),
                            col::CONTENT.key(),
                            col::DR.key(),
                            col::CR.key(),
                            col::DEBIT.key(),
                            col::CREDIT.key(),
                        ],
                        &drill,
                    ),
            );
        }
        result.rows.push(
            ReportRow::new(0)
                .style(RowStyle::Total)
                .text(&col::DOCUMENT, "Обороти за період")
                .sum(&col::DEBIT, debit_total)
                .sum(&col::CREDIT, credit_total),
        );
        result.totals.put(col::DEBIT.key(), debit_total);
        result.totals.put(col::CREDIT.key(), credit_total);
        Ok(result)
    }
}

// ---------------------------------------------------------------------------------------------
// chess_sheet

/// Шахова відомість: обороти Дт (рядки) × Кт (колонки).
pub struct ChessSheet;

/// The column of the credited account `account` of the chess sheet (`c<рахунок>`).
fn chess_column(account: &str) -> col::Sum {
    col::turnover(format!("c{account}"))
}

impl ChessSheet {
    /// Report code.
    pub const CODE: &'static str = "chess_sheet";
}

/// The parameters of «Шахова відомість».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct ChessSheetParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "За субрахунками", default_value(json!(false)))]
    pub show_subaccounts: bool,
    /// If missing, the internal turnovers of an allocation are left out.
    #[field(label = "Показати внутрішні обороти розподілу", hint = INTERNAL_HINT)]
    pub show_internal: Option<bool>,
}

impl Report for ChessSheet {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(ChessSheet::CODE, "Шахова відомість").params(ChessSheetParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: ChessSheetParams = read(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let show_sub = p.show_subaccounts;
        let chart = ctx.chart()?;
        // The query leaves out the internal turnovers of an allocation: ?4 is the entry kind to
        // exclude, and it matches no kind when they are shown.
        // saturate: if the flag is not given, the report defaults to leaving out the internal
        // turnovers of an allocation
        let left_out = if p.show_internal.unwrap_or(false) {
            ""
        } else {
            crate::platform::ledger::gl::EntryKind::Allocation.code()
        };
        let mut stmt = ctx.conn().prepare_cached(
            "SELECT dr_account, cr_account, SUM(amount) FROM led_core_gl_entries
             WHERE org_id = ?1 AND date >= ?2 AND date <= ?3 AND dr_account IS NOT NULL AND cr_account IS NOT NULL
               AND (entry_kind IS NULL OR entry_kind <> ?4)
             GROUP BY dr_account, cr_account",
        )?;
        let rows = stmt.query_map(rusqlite::params![org, from, to, left_out], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        let level = |code: &str| -> String {
            if show_sub {
                code.to_string()
            } else {
                chart.top_level(code).to_string()
            }
        };
        let mut matrix: BTreeMap<String, BTreeMap<String, Amount>> = BTreeMap::new();
        let mut cr_accounts: BTreeSet<String> = BTreeSet::new();
        for row in rows {
            let (d, c, sum) = row?;
            let off = chart.get(&d).is_some_and(|a| a.off_balance);
            if off {
                continue;
            }
            let (d, c) = (level(&d), level(&c));
            cr_accounts.insert(c.clone());
            *matrix.entry(d).or_default().entry(c).or_default() += Amount::from_scaled(sum);
        }
        let mut columns = vec![col::ACCOUNT.column("Дт \\ Кт")];
        for c in &cr_accounts {
            columns.push(chess_column(c).column(c));
        }
        columns.push(col::TOTAL.column("Разом"));
        let mut result = ReportResult::new(
            "Шахова відомість",
            format!(
                "{}, {}",
                ctx.repr(&org.to_string())?,
                period_subtitle(from, to)
            ),
            columns,
        );
        let mut col_totals: BTreeMap<String, Amount> = BTreeMap::new();
        let mut grand = Amount::ZERO;
        for (d, cols) in matrix {
            let mut row = ReportRow::new(0).text(&col::ACCOUNT, &d);
            let mut row_total = Amount::ZERO;
            for (c, sum) in cols {
                let key = chess_column(&c);
                row = row.sum(&key, sum).drill(
                    key.key(),
                    Drill::report(
                        EntriesJournal::CODE,
                        std_params(&org, from, to, json!({"dr": d, "cr": c})),
                    ),
                );
                row_total += sum;
                *col_totals.entry(key.key().to_string()).or_default() += sum;
            }
            grand += row_total;
            result.rows.push(row.sum(&col::TOTAL, row_total));
        }
        for (k, v) in col_totals {
            result.totals.put(&k, v);
        }
        result.totals.put(col::TOTAL.key(), grand);
        Ok(result)
    }
}

// ---------------------------------------------------------------------------------------------
// entries_journal

/// Журнал проводок.
pub struct EntriesJournal;

impl EntriesJournal {
    /// Report code.
    pub const CODE: &'static str = "entries_journal";
}

/// The parameters of «Журнал проводок».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct EntriesJournalParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Рахунок (Дт або Кт)")]
    pub account: Option<Account>,
    #[field(label = "Аналітика 1", ctor = subconto(Self::F.account, 1))]
    pub sub1: Option<SubcontoValue>,
    #[field(label = "Аналітика 2", ctor = subconto(Self::F.account, 2))]
    pub sub2: Option<SubcontoValue>,
    #[field(label = "Аналітика 3", ctor = subconto(Self::F.account, 3))]
    pub sub3: Option<SubcontoValue>,
    #[field(label = "Рахунок Дт")]
    pub dr: Option<Account>,
    #[field(label = "Рахунок Кт")]
    pub cr: Option<Account>,
    #[field(label = "Документ", ctor = reference("document"))]
    pub document: Option<AnyDocRef>,
}

/// The report row of an entry; `source` is the name of what wrote it
/// ([`crate::App::document_source_label`]).
fn entry_row(names: &Names<'_>, title: String, source: String, e: &StoredGlEntry) -> ReportRow {
    let drill = Drill::document(e.recorder_id);
    ReportRow::new(0)
        .day(&col::DATE, e.moment.date)
        .text(&col::DOCUMENT, title)
        .int(&col::LINE_NO, e.line_no)
        .text(&col::SOURCE, source)
        .text(&col::DR, &e.entry.dr)
        .text(&col::DR_SUB, subs_text(names, &e.entry.dr_sub))
        .text(&col::CR, &e.entry.cr)
        .text(&col::CR_SUB, subs_text(names, &e.entry.cr_sub))
        .sum(&col::AMOUNT, e.entry.amount)
        .quantity(
            &col::QTY,
            // saturate: an entry without a quantity moves none
            e.entry.dr_qty.or(e.entry.cr_qty).unwrap_or_default(),
        )
        .text(&col::CONTENT, &e.entry.content)
        .text(&col::RECORDER, e.recorder_id)
        .drill_row(
            col::DOCUMENT.key(),
            &[
                col::DATE.key(),
                col::DR.key(),
                col::CR.key(),
                col::AMOUNT.key(),
                col::CONTENT.key(),
            ],
            &drill,
        )
}

fn entry_columns() -> Vec<Column> {
    vec![
        col::DATE.column("Дата"),
        col::DOCUMENT.column("Документ"),
        col::LINE_NO.column("№"),
        col::DR.column("Дт"),
        col::DR_SUB.column("Аналітика Дт"),
        col::CR.column("Кт"),
        col::CR_SUB.column("Аналітика Кт"),
        col::AMOUNT.column("Сума"),
        col::QTY.column("Кількість"),
        col::CONTENT.column("Зміст"),
    ]
}

impl Report for EntriesJournal {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(EntriesJournal::CODE, "Журнал проводок")
            .sortable(false)
            .params(EntriesJournalParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: EntriesJournalParams = read(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let chart = ctx.chart()?;
        let code = |a: &Option<Account>| a.as_ref().map(|a| a.code().to_string());
        for a in [&p.account, &p.dr, &p.cr].into_iter().filter_map(code) {
            chart.require(&a)?;
        }
        // The subconto filter applies to the side of `account` (drill-downs of the registers: a
        // counterparty × a corresponding account of Відомість 3.1).
        let f = EntriesJournalParams::F;
        let subs = sub_texts([&p.sub1, &p.sub2, &p.sub3]);
        if p.account.is_none()
            && let Some(i) = subs.iter().position(Option::is_some)
        {
            return Err(Error::field(
                [f.sub1.name(), f.sub2.name(), f.sub3.name()][i],
                "Аналітика задається разом з рахунком",
            ));
        }
        let entries = ctx.gl_entries(&EntryQuery {
            org: Some(org),
            from: Some(from),
            to: Some(to),
            account: code(&p.account),
            sub_filter: subs.clone(),
            dr: code(&p.dr),
            cr: code(&p.cr),
            recorder: p.document.map(|d| d.id()),
            ..Default::default()
        })?;
        let names = ctx.names();
        let mut subtitle = format!(
            "{}, {}",
            ctx.repr(&org.to_string())?,
            period_subtitle(from, to)
        );
        let sub_names: Vec<String> = subs.iter().flatten().map(|s| names.get(s)).collect();
        if !sub_names.is_empty() {
            subtitle.push_str(&format!("; {}", sub_names.join(", ")));
        }
        let mut result = ReportResult::new("Журнал проводок", subtitle, entry_columns());
        let mut total = Amount::ZERO;
        let mut titles = DocTitles::default();
        for e in &entries {
            total += e.entry.amount;
            let title = titles.of(ctx, e.recorder_id)?;
            let source = ctx.app().document_source_label(&e.source);
            result.rows.push(entry_row(&names, title, source, e));
        }
        result.totals.put(col::AMOUNT.key(), total);
        result.totals.put("count", entries.len());
        Ok(result)
    }
}

// ---------------------------------------------------------------------------------------------
// document_movements

/// Результат проведення документа: проводки і рухи регістрів.
pub struct DocumentMovements;

impl DocumentMovements {
    /// Report code.
    pub const CODE: &'static str = "document_movements";
}

/// The parameters of «Результат проведення».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct DocumentMovementsParams {
    #[field(label = "Документ", ctor = reference("document"))]
    pub id: AnyDocRef,
}

impl Report for DocumentMovements {
    fn meta(&self) -> ReportMeta {
        // Opens from a document (its movements), not from the menu.
        ReportMeta::of(DocumentMovements::CODE, "Результат проведення")
            .params(DocumentMovementsParams::field_metas())
            .drill_only()
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: DocumentMovementsParams = read(params)?;
        let id = p.id.id();
        let doc = ctx.document(&id)?;
        // saturate: a document without a title gets an empty name
        let title = ctx.document_title(&id)?.unwrap_or_default();
        let names = ctx.names();
        let mut result = ReportResult::new(
            "Результат проведення",
            title.clone(),
            vec![
                col::LINE_NO.column("№"),
                col::SOURCE.column("Джерело"),
                col::KIND.column("Вид"),
                col::DR.column("Дт"),
                col::DR_SUB.column("Аналітика Дт / виміри"),
                col::CR.column("Кт"),
                col::CR_SUB.column("Аналітика Кт"),
                col::AMOUNT.column("Сума"),
                col::QTY.column("Кількість"),
                col::CONTENT.column("Зміст / інші ресурси"),
            ],
        );
        let entries = ctx.recorder_entries(&id)?;
        let mut gl_total = Amount::ZERO;
        let mut gl_group = ReportRow::new(0)
            .style(RowStyle::Group)
            .text(&col::KIND, "Бухгалтерські проводки");
        for e in &entries {
            gl_total += e.entry.amount;
            let source = ctx.app().document_source_label(&e.source);
            let mut row = entry_row(&names, title.clone(), source, e);
            row.level = 1;
            // The report has no date/document columns: keep drill-downs on visible cells only.
            row.undrill_cells(&["date", "document"]);
            row = row.text(&col::KIND, "Проводка");
            gl_group.children.push(row);
        }
        gl_group = gl_group.sum(&col::AMOUNT, gl_total);
        result.rows.push(gl_group);
        let movements = ctx.recorder_movements(&id)?;
        let mut by_register: BTreeMap<String, Vec<_>> = BTreeMap::new();
        for m in movements {
            by_register.entry(m.register.clone()).or_default().push(m);
        }
        for (register, list) in by_register {
            let def = ctx.app().register_def(&register)?;
            let mut group = ReportRow::new(0)
                .style(RowStyle::Group)
                .text(&col::KIND, &def.label);
            for m in list {
                let dims = def
                    .dims
                    .iter()
                    .filter_map(|d| {
                        m.row.dim(&d.name).map(|v| {
                            // A reference by its name, a value of an enumeration by its label
                            // («Курсова різниця», not `FX_DIFFERENCE`).
                            let shown = if d.ref_type.is_some() {
                                names.get(v)
                            } else {
                                d.value_label(v).to_string()
                            };
                            format!("{}: {shown}", d.label)
                        })
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                let mut row = ReportRow::new(1)
                    .int(&col::LINE_NO, m.line_no)
                    .text(&col::SOURCE, ctx.app().document_source_label(&m.source))
                    .text(
                        &col::KIND,
                        if m.sign > 0 {
                            "Надходження"
                        } else {
                            "Вибуття"
                        },
                    )
                    .text(&col::DR_SUB, dims);
                let mut others = Vec::new();
                for r in &def.resources {
                    match r.name.as_str() {
                        // The resource by the name its register declares.
                        "amount" => row = row.sum(&col::AMOUNT, m.row.amount(&r.name)?),
                        "qty" => row = row.quantity(&col::QTY, m.row.qty(&r.name)?),
                        _ => {
                            let text = match r.kind {
                                crate::registers::ResourceKind::Amount => {
                                    kernel::format_amount_ua(m.row.amount(&r.name)?)
                                }
                                crate::registers::ResourceKind::Qty => {
                                    kernel::format_qty_ua(m.row.qty(&r.name)?)
                                }
                                // A rate in basis points as a percent: «20 %», not «2000».
                                crate::registers::ResourceKind::Int if r.basis_points => {
                                    kernel::format_basis_points_ua(m.row.int(&r.name)?)
                                }
                                crate::registers::ResourceKind::Int => {
                                    m.row.int(&r.name)?.to_string()
                                }
                            };
                            others.push(format!("{}: {text}", r.label));
                        }
                    }
                }
                row = row.text(&col::CONTENT, others.join("; "));
                group.children.push(row);
            }
            result.rows.push(group);
        }
        result.totals.put(col::AMOUNT.key(), gl_total);
        result.totals.put("status", doc.status);
        Ok(result)
    }
}
