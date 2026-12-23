//! Notes to the annual statements (form № 5, наказ Мінфіну від 29.11.2000 № 302). The sections
//! built from the general ledger:
//!
//! * I «Нематеріальні активи» and II «Основні засоби»: balances and turnovers of the groups (12x /
//!   10x, 11x) and of the accumulated depreciation (133 / 131, 132, 135) by the asset card
//!   (subconto `fixed_asset`, field `account` of the card): received, revalued, disposed,
//!   depreciation, impairment, other changes;
//! * III «Капітальні інвестиції»: debit turnover of 15x for the year and its balance;
//! * VI «Грошові кошти»: the cash accounts of line 1165;
//! * VII «Забезпечення і резерви»: 47x and the bad debt allowance 38;
//! * V «Доходи і витрати»: turnovers of the sub-accounts of 71–74, 76 and 94–97 (без закриття на
//!   79);
//! * VIII «Запаси»: the inventory lines of the balance sheet by account, write-downs to net
//!   realisable value and their reversal;
//! * IX «Дебіторська заборгованість»: receivables by the age of the unpaid amounts (the payments
//!   cover the oldest debts first) and the bad debts written off;
//! * X «Нестачі і втрати від псування цінностей»: 947, 375 and the off-balance account 072;
//! * XII «Податок на прибуток»: current tax, deferred tax assets and liabilities;
//! * XIII «Використання амортизаційних відрахувань»: depreciation accrued.

use engine::acc;
use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use engine::assets::card::FixedAssetData;
use engine::prelude::*;
use engine::year_frame::is_opening_entry;

use crate::domain::table::TableValues;
use crate::model::edition::Edition;
use crate::model::forms::notes::Section;
use crate::queries::compute::StatementColumn;
use engine::format::money;
use engine::notice::Notice;

use crate::rules::notices::StatementsNotice as N;

/// Row of section II by the account of the group (Наказ 291 → form 5).
const FIXED_ASSET_ROWS: &[(&str, &str)] = &[
    ("100", "105"),
    ("101", "100"),
    ("102", "110"),
    ("103", "120"),
    ("104", "130"),
    ("105", "140"),
    ("106", "150"),
    ("107", "160"),
    ("108", "170"),
    ("109", "180"),
    ("111", "190"),
    ("112", "200"),
    ("113", "210"),
    ("114", "220"),
    ("115", "230"),
    ("116", "240"),
    ("117", "250"),
];

/// Row of section I by the account of the group.
const INTANGIBLE_ROWS: &[(&str, &str)] = &[
    ("121", "010"),
    ("122", "020"),
    ("123", "030"),
    ("124", "040"),
    ("125", "050"),
    ("127", "070"),
];

fn row_of(table: &[(&str, &'static str)], account: &str) -> Option<&'static str> {
    table
        .iter()
        .filter(|(p, _)| account.starts_with(p))
        .max_by_key(|(p, _)| p.len())
        .map(|(_, r)| *r)
}

fn under(account: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| account.starts_with(p))
}

/// Inputs of form 5.
pub struct NotesInputs<'a> {
    pub entries: &'a [StoredGlEntry],
    pub period: (NaiveDate, NaiveDate),
    pub end: &'a StatementColumn,
    /// The edition of form 1 whose mapping classifies the balances (and so the turnovers of
    /// section VIII).
    pub balance: &'a Edition,
    /// The date of the state «на початок року», the same as in column 3 of form 1: the day before
    /// the period, or the day of the opening balances in the first year when the books do not start
    /// on 1 January and there are no comparatives. The opening entries of that day are the
    /// beginning of the year, not a movement.
    pub begin: NaiveDate,
}

/// A cell of form 5 that the control relations of наказ Мінфіну від 11.04.2013 № 476 tie to a line
/// of form 1 or 2: the cell equals the sum of `lines` of `form` in `column` (`begin` / `end` of the
/// balance sheet, `current` of the income statement). This single definition serves both the
/// presented value of the cell (the cell takes the presented value of that form; a line of form 1
/// may absorb a rounding difference, as 1002 «інший» does in 1000) and the controls X8, X9.
#[derive(Debug, Clone, Copy)]
pub struct Link {
    pub table: &'static str,
    pub row: &'static str,
    pub col: &'static str,
    pub form: &'static str,
    pub column: &'static str,
    pub lines: &'static [&'static str],
}

const fn link(
    table: &'static str,
    row: &'static str,
    col: &'static str,
    form: &'static str,
    column: &'static str,
    lines: &'static [&'static str],
) -> Link {
    Link {
        table,
        row,
        col,
        form,
        column,
        lines,
    }
}

/// The cells of form 5 that are lines of forms 1 and 2 (МР № 476: розд. I ряд. 080 = 1001 / 1002,
/// розд. II ряд. 260 − 105 = 1011 / 1012 and 105 = 1016 / 1017 — гр. 3, 4 на початок, гр. 14, 15 на
/// кінець; розд. VI ряд. 690 = 1165; розд. VIII ряд. 870 = 1110, 920 − 870 = 1100; розд. XII ряд.
/// 1240 = 2300). The work in progress of section III (340 гр. 4 ≈ 1005) is not one of them, because
/// the advances make the two differ.
pub const LINKS: &[Link] = &[
    link("I", "080", "3", "1", "begin", &["1001"]),
    link("I", "080", "4", "1", "begin", &["1002"]),
    link("I", "080", "14", "1", "end", &["1001"]),
    link("I", "080", "15", "1", "end", &["1002"]),
    link("II", "105", "3", "1", "begin", &["1016"]),
    link("II", "105", "4", "1", "begin", &["1017"]),
    link("II", "105", "14", "1", "end", &["1016"]),
    link("II", "105", "15", "1", "end", &["1017"]),
    link("II", "260", "3", "1", "begin", &["1011", "1016"]),
    link("II", "260", "4", "1", "begin", &["1012", "1017"]),
    link("II", "260", "14", "1", "end", &["1011", "1016"]),
    link("II", "260", "15", "1", "end", &["1012", "1017"]),
    link("VI", "690", "3", "1", "end", &["1165"]),
    link("VIII", "870", "3", "1", "end", &["1110"]),
    link("VIII", "920", "3", "1", "end", &["1100", "1110"]),
    link("XII", "1240", "3", "2", "current", &["2300"]),
];

/// Group account of an asset card (`fixed_asset.data.account`), cached.
#[derive(Default)]
struct Cards {
    by_id: HashMap<String, Option<String>>,
}

impl Cards {
    /// The account on the card of the fixed asset that a subconto value refers to. Returns `None`
    /// if the card has no account; a failed read is an error.
    fn account(&mut self, ctx: &ReadCtx<'_>, id: &str) -> Result<Option<String>> {
        if let Some(a) = self.by_id.get(id) {
            return Ok(a.clone());
        }
        let a = match ctx.catalog_item_opt(&Id::parse(id)?)? {
            Some(c) => c.data_draft::<FixedAssetData>().strict()?.account,
            None => None,
        }
        .map(|a| a.code().to_string())
        .filter(|s| !s.is_empty());
        self.by_id.insert(id.to_string(), a.clone());
        Ok(a)
    }
}

/// Sections I and II: the row of a cost or a wear entry side.
struct Assets<'a> {
    rows: &'a [(&'a str, &'static str)],
    cost: &'a [&'a str],
    wear: &'a [&'a str],
    /// Row of the wear without an asset card.
    wear_default: &'static str,
}

fn asset_row(
    ctx: &ReadCtx<'_>,
    chart: &Chart,
    cards: &mut Cards,
    spec: &Assets<'_>,
    account: &str,
    sub: &[Option<String>; 3],
) -> Result<Option<(&'static str, bool)>> {
    if under(account, spec.cost) {
        return Ok(row_of(spec.rows, account).map(|r| (r, true)));
    }
    if under(account, spec.wear) {
        if account.starts_with(engine::acc::INVESTMENT_PROPERTY_DEPRECIATION.code()) {
            return Ok(Some(("105", false)));
        }
        let card = match chart
            .get(account)
            .and_then(|a| a.subconto_index(engine::assets::FIXED_ASSET))
            .and_then(|i| sub.get(i).cloned().flatten())
        {
            Some(id) => cards.account(ctx, &id)?,
            None => None,
        };
        let row = card
            .and_then(|a| row_of(spec.rows, &a))
            // saturate: the accumulated depreciation of an asset without its card (or of an account
            // with no row) goes to the default depreciation row of the section
            .unwrap_or(spec.wear_default);
        return Ok(Some((row, false)));
    }
    Ok(None)
}

fn asset_section(
    ctx: &ReadCtx<'_>,
    org: &Id,
    inp: &NotesInputs<'_>,
    spec: &Assets<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Result<TableValues> {
    let chart = ctx.chart()?;
    let mut cards = Cards::default();
    let mut t = TableValues::default();
    let to = inp.period.1;
    let before = inp.begin;
    let mut unassigned = Amount::ZERO;
    for (date, cost_col, wear_col) in [(before, "3", "4"), (to, "14", "15")] {
        let at = MomentBound::end_of_day(date);
        for prefix in spec.cost.iter().chain(spec.wear) {
            if ctx.account(prefix)?.is_none() {
                continue;
            }
            for r in ctx.account_balance(org, &AccountQuery::new(prefix).by_subconto(1), at)? {
                let Some((row, is_cost)) =
                    asset_row(ctx, &chart, &mut cards, spec, &r.account, &r.sub)?
                else {
                    continue;
                };
                if is_cost {
                    t.add(row, cost_col, r.dr - r.cr);
                } else {
                    t.add(row, wear_col, r.cr - r.dr);
                    if date == to && row == spec.wear_default && r.sub[0].is_none() {
                        unassigned += r.cr - r.dr;
                    }
                }
            }
        }
    }
    for e in inp.entries {
        let g = &e.entry;
        if g.dr.starts_with(engine::acc::FINANCIAL_RESULTS.code())
            || g.cr.starts_with(engine::acc::FINANCIAL_RESULTS.code())
            || is_opening_entry(g)
        {
            continue;
        }
        let dr = asset_row(ctx, &chart, &mut cards, spec, &g.dr, &g.dr_sub)?;
        let cr = asset_row(ctx, &chart, &mut cards, spec, &g.cr, &g.cr_sub)?;
        let revaluation_dr = g.cr.starts_with(engine::acc::REVALUATION_CAPITAL.code());
        let revaluation_cr = g.dr.starts_with(engine::acc::REVALUATION_CAPITAL.code());
        // debit side
        if let Some((row, is_cost)) = dr {
            if is_cost {
                if revaluation_dr {
                    t.add(row, "6", g.amount);
                } else if under(&g.cr, spec.cost) {
                    t.add(row, "12", g.amount);
                } else {
                    t.add(row, "5", g.amount);
                }
            } else if revaluation_dr {
                t.add(row, "7", -g.amount);
            } else if under(&g.cr, spec.cost) {
                t.add(row, "9", g.amount);
            } else if under(&g.cr, spec.wear) {
                t.add(row, "13", -g.amount);
            } else {
                // A debit of the wear against anything else (red storno of depreciation is a
                // negative credit): other changes.
                t.add(row, "13", -g.amount);
            }
        }
        // credit side
        if let Some((row, is_cost)) = cr {
            if is_cost {
                if revaluation_cr {
                    t.add(row, "6", -g.amount);
                } else if under(&g.dr, spec.cost) {
                    t.add(row, "12", -g.amount);
                } else {
                    t.add(row, "8", g.amount);
                }
            } else if revaluation_cr {
                t.add(row, "7", g.amount);
            } else if under(&g.dr, spec.wear) {
                t.add(row, "13", g.amount);
            } else if g.dr.starts_with(engine::acc::IMPAIRMENT_LOSSES.code()) {
                t.add(row, "11", g.amount);
            } else if !under(&g.dr, spec.cost) {
                t.add(row, "10", g.amount);
            }
        }
    }
    if !unassigned.is_zero() {
        diagnostics.push(
            Notice::new(
                N::NotesWearWithoutCard,
                format!(
                    "Знос {} без картки необоротного активу показано в рядку {} форми № 5",
                    money(unassigned),
                    spec.wear_default
                ),
            )
            .into(),
        );
    }
    Ok(t)
}

/// Months between the date of a debt and the date of the balance sheet (full months).
fn age_months(debt: NaiveDate, at: NaiveDate) -> i32 {
    let month = |d: NaiveDate| i32::from(kernel::Month::of(d).index0());
    let m = (at.year() - debt.year()) * 12 + month(at) - month(debt);
    if at.day() < debt.day() { m - 1 } else { m }
}

/// Section IX: debit balances by the age of the debit turnovers that formed them, newest first. The
/// turnovers are read from the start of the history: a debt older than the oldest column bound
/// lands in the last column whether or not its turnover is found (the part formed before the
/// history), so the search depth is not a separate constant.
fn receivables(ctx: &ReadCtx<'_>, org: &Id, to: NaiveDate, t: &mut TableValues) -> Result<()> {
    for (row, prefix) in [("940", "36"), ("950", "37")] {
        if ctx.account(prefix)?.is_none() {
            continue;
        }
        let balances = ctx.account_balance(
            org,
            &AccountQuery::new(prefix).by_subconto(3),
            MomentBound::end_of_day(to),
        )?;
        let debits = ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            from: None,
            to: Some(to),
            dr: Some(prefix.to_string()),
            ..Default::default()
        })?;
        for b in balances.iter().filter(|b| b.dr > b.cr) {
            let mut left = b.dr - b.cr;
            t.add(row, "3", left);
            let mut own: Vec<&StoredGlEntry> = debits
                .iter()
                .filter(|e| e.entry.dr == b.account && e.entry.dr_sub == b.sub)
                .collect();
            own.sort_by_key(|a| std::cmp::Reverse(a.moment));
            for e in own {
                if !left.is_positive() {
                    break;
                }
                if !e.entry.amount.is_positive() {
                    continue;
                }
                let part = e.entry.amount.min_of(left);
                left -= part;
                let col = match age_months(e.moment.date, to) {
                    m if m < 12 => "4",
                    m if m < 18 => "5",
                    _ => "6",
                };
                t.add(row, col, part);
            }
            if left.is_positive() {
                // Formed before the history kept in the program.
                t.add(row, "6", left);
            }
        }
    }
    Ok(())
}

/// Section V, column «Доходи»: the row of an income sub-account (Інструкція 291, рахунки 71–74,
/// 76 → наказ № 302, розділ V; the longest prefix wins).
const INCOME_ROWS: &[(&str, &str)] = &[
    ("71", "490"),
    ("711", "460"),
    ("712", "460"),
    ("713", "440"),
    ("714", "450"),
    ("715", "470"),
    ("72", "500"),
    ("721", "500"),
    ("722", "520"),
    ("723", "510"),
    ("73", "560"),
    ("731", "530"),
    ("74", "630"),
    ("741", "570"),
    ("742", "590"),
    ("744", "600"),
    ("745", "610"),
    ("76", "630"),
];

/// Section V, column «Витрати»: the row of an expense sub-account (рахунки 94–97).
const EXPENSE_ROWS: &[(&str, &str)] = &[
    ("94", "490"),
    ("942", "460"),
    ("943", "460"),
    ("945", "450"),
    ("948", "470"),
    ("95", "560"),
    ("951", "540"),
    ("96", "500"),
    ("961", "500"),
    ("962", "520"),
    ("963", "510"),
    ("97", "630"),
    ("971", "570"),
    ("972", "590"),
    ("974", "600"),
    ("976", "620"),
];

/// Section VIII: the row of each inventory account (Інструкція 291, клас 2 → наказ № 302, розділ
/// VIII). 206 (передані в переробку) and 209 (інші матеріали) are raw materials; 23–25 are work in
/// progress, as in line 1102 of the balance sheet; 284 and the trade margin 285 stay with the
/// goods, as in line 1104.
const INVENTORY_ROWS: &[(&str, &str)] = &[
    ("20", "800"),
    ("202", "810"),
    ("203", "820"),
    ("204", "830"),
    ("205", "840"),
    ("207", "850"),
    ("208", "860"),
    ("21", "870"),
    ("22", "880"),
    ("23", "890"),
    ("24", "890"),
    ("25", "890"),
    ("26", "900"),
    ("27", "900"),
    ("28", "910"),
];

/// Balance sheet lines of the inventories (form 1): the carrying amounts of section VIII.
const INVENTORY_LINES: &[&str] = &["1101", "1102", "1103", "1104", "1110"];

/// The row of section VIII for an amount of a balance sheet line. Work in progress, finished
/// products and goods are placed by the line of form 1, so both forms use one classification
/// (finished products at a commission agent, 283 of the kind «Готова продукція», are line 1103 and
/// row 900, not row 910 «Товари»). Raw materials, fuel, containers … of line 1101 are placed by
/// account.
fn inventory_row(line: &str, account: &str) -> Option<&'static str> {
    match line {
        "1102" => Some("890"),
        "1103" => Some("900"),
        "1104" => Some("910"),
        _ => row_of(INVENTORY_ROWS, account),
    }
}

/// The row of section VIII for a turnover of an inventory account with its subconto: the line of
/// form 1 that its balance goes to (the mapping of the balance sheet, [`Edition::map_rule`]) and
/// then the row of that line ([`inventory_row`]). A turnover thus goes to the row of its balance
/// (finished products at a commission agent, 283 of the kind «Готова продукція», → 1103 → 900).
fn inventory_turnover_row(
    ctx: &dyn PostingReads,
    balance: &Edition,
    chart: &Chart,
    codes: &mut crate::queries::compute::SubCodes,
    account: &str,
    sub: &[Option<String>; 3],
) -> Result<Option<&'static str>> {
    let Some(rule) =
        balance.try_map_rule(account, |kind| codes.of(ctx, chart, account, sub, kind))?
    else {
        return Ok(None);
    };
    Ok(INVENTORY_LINES
        .contains(&rule.dr_line.as_str())
        .then(|| inventory_row(&rule.dr_line, account))
        .flatten())
}

/// Section V: income (credit turnover) and expenses (debit turnover) of classes 7 and 9 by
/// sub-account, without the closing entries on 79 — the same turnovers as lines 2120–2270 of
/// form 2.
fn income_expenses(
    ctx: &ReadCtx<'_>,
    org: &Id,
    (from, to): (NaiveDate, NaiveDate),
    t: &mut TableValues,
) -> Result<()> {
    let chart = ctx.chart()?;
    for (prefixes, rows, col) in [
        (&["71", "72", "73", "74", "76"][..], INCOME_ROWS, "3"),
        (&["94", "95", "96", "97"][..], EXPENSE_ROWS, "4"),
    ] {
        for prefix in prefixes {
            if ctx.account(prefix)?.is_none() {
                continue;
            }
            let account = engine::typed::Account::parse(prefix, &chart)?;
            for r in ctx.movement_turnovers(org, &account, from, to)? {
                if r.corr().starts_with(engine::acc::FINANCIAL_RESULTS.code()) {
                    continue;
                }
                let amount = if col == "3" {
                    r.cr() - r.dr()
                } else {
                    r.dr() - r.cr()
                };
                let Some(row) = row_of(rows, r.account()) else {
                    continue;
                };
                t.add(row, col, amount);
                if col == "4" {
                    if r.account().starts_with(engine::acc::BAD_DEBTS.code()) {
                        t.add("491", col, amount);
                    } else if r
                        .account()
                        .starts_with(engine::acc::SHORTAGES_AND_SPOILAGE.code())
                    {
                        t.add("492", col, amount);
                    }
                }
            }
        }
    }
    for account in LEASE_INTEREST_ACCOUNTS {
        let lease = finance_lease_interest(ctx, org, account, (from, to))?;
        if lease.is_zero() {
            continue;
        }
        // Take the interest out of the row of its sub-account: 540 (951) or 560 (952).
        if let Some(row) = row_of(EXPENSE_ROWS, account) {
            t.add(row, "4", -lease);
        }
        t.add("550", "4", lease);
    }
    Ok(())
}

/// The sub-accounts that the lessee's interest of a finance lease is posted to: 952 by Інструкція
/// № 291, рахунок 95 («нарахуванням відсотків за договорами ... фінансової оренди»), and 951, where
/// earlier versions of mod-finance posted it and a manual entry may still post it.
const LEASE_INTEREST_ACCOUNTS: [&str; 2] = ["951", "952"];

/// Code of the expense item of the lessee's interest of a finance lease (seeded by mod-finance).
pub const LEASE_INTEREST_ITEM: &str = "lease_interest";

/// Section V, line 550 «Фінансова оренда активів», column «Витрати»: the lessee's interest of
/// finance leases, that is, the debit of `account` (951 or 952) with the expense item
/// `lease_interest`. It is split out of the row of the sub-account; this is (unverified) against
/// the instruction to form № 5, наказ Мінфіну № 302.
fn finance_lease_interest(
    ctx: &ReadCtx<'_>,
    org: &Id,
    account: &str,
    (from, to): (NaiveDate, NaiveDate),
) -> Result<Amount> {
    let Some(item) = ctx.catalog_by_code("expense_item", LEASE_INTEREST_ITEM)? else {
        return Ok(Amount::ZERO);
    };
    if ctx.account(account)?.is_none() {
        return Ok(Amount::ZERO);
    }
    let item = item.id.to_string();
    let mut total = Amount::ZERO;
    // The movements of the period: an opening entry against 00 is no interest of the year.
    for e in ctx.movement_entries(&EntryQuery {
        org: Some(*org),
        from: Some(from),
        to: Some(to),
        account: Some(account.into()),
        ..Default::default()
    })? {
        let e = &e.entry;
        if e.cr.starts_with(engine::acc::FINANCIAL_RESULTS.code())
            || e.dr.starts_with(engine::acc::FINANCIAL_RESULTS.code())
        {
            continue;
        }
        if e.dr.starts_with(account) && e.dr_sub[0].as_deref() == Some(item.as_str()) {
            total += e.amount;
        }
        if e.cr.starts_with(account) && e.cr_sub[0].as_deref() == Some(item.as_str()) {
            total -= e.amount;
        }
    }
    Ok(total)
}

/// The source of the restoration entries: the calculator `inventory.costing` of the inventory
/// module.
const RESTORATION_SOURCE: &str = engine::stock::COSTING;

/// Section VIII: the carrying amounts of the inventory lines of the balance sheet by account, the
/// write-downs to net realisable value (Dt 946 Ct the stock account) and their restoration within
/// the earlier write-down (Dt the stock account Ct 719 — «інший операційний дохід», П(С)БО 9
/// «Запаси», п. 24–28, МР № 2 п. 5.8 абз. 2; document `inventory.writedown`). The restoration is
/// told from the other credits of 71 to the stock (a surplus found, Дт 281 Кт 719) by its source:
/// the entries of the calculator `inventory.costing` (older databases have it on 716).
fn inventories(
    ctx: &ReadCtx<'_>,
    org: &Id,
    inp: &NotesInputs<'_>,
    t: &mut TableValues,
) -> Result<()> {
    let (from, to) = inp.period;
    let chart = ctx.chart()?;
    let mut codes = crate::queries::compute::SubCodes::default();
    for line in INVENTORY_LINES {
        for c in inp.end.accounts_of(line) {
            if let Some(row) = inventory_row(line, &c.account) {
                t.add(row, "3", c.amount);
            }
            if c.account
                .starts_with(engine::acc::MATERIALS_IN_PROCESSING.code())
            {
                t.add("922", "3", c.amount);
            } else if c
                .account
                .starts_with(engine::acc::GOODS_ON_COMMISSION.code())
            {
                t.add("924", "3", c.amount);
            }
        }
    }
    for prefix in ["20", "21", "22", "23", "24", "25", "26", "27", "28"] {
        if ctx.account(prefix)?.is_none() {
            continue;
        }
        let q = CorrQuery::new(prefix, from, to)
            .corr(engine::acc::INVENTORY_IMPAIRMENT.code())
            .by_subconto(3);
        for r in ctx.movement_turnovers_by_subconto(org, &q)? {
            if let Some(row) =
                inventory_turnover_row(ctx, inp.balance, &chart, &mut codes, r.account(), r.sub())?
            {
                t.add(row, "5", r.cr() - r.dr());
            }
        }
        let q = CorrQuery::new(prefix, from, to)
            .corr(engine::acc::OTHER_OPERATING_INCOME.code())
            .only_source(RESTORATION_SOURCE)
            .by_subconto(3);
        for r in ctx.movement_turnovers_by_subconto(org, &q)? {
            if let Some(row) =
                inventory_turnover_row(ctx, inp.balance, &chart, &mut codes, r.account(), r.sub())?
            {
                t.add(row, "4", r.dr() - r.cr());
            }
        }
    }
    // Off-balance account 02 «Активи на відповідальному зберіганні».
    if ctx
        .account(engine::acc::ASSETS_IN_CUSTODY.code())?
        .is_some()
    {
        for r in ctx.account_balance(
            org,
            &AccountQuery::new(engine::acc::ASSETS_IN_CUSTODY.code()),
            MomentBound::end_of_day(to),
        )? {
            t.add("925", "3", r.dr - r.cr);
        }
    }
    Ok(())
}

/// Section X: shortages and losses written off (Dt 947), recognised as debts of the persons at
/// fault (Dt 375) and not yet decided at the end of the year (off-balance account 072).
fn shortages(
    ctx: &ReadCtx<'_>,
    org: &Id,
    (from, to): (NaiveDate, NaiveDate),
    t: &mut TableValues,
) -> Result<()> {
    if ctx
        .account(engine::acc::SHORTAGES_AND_SPOILAGE.code())?
        .is_some()
    {
        for r in ctx.movement_turnovers(
            org,
            &engine::acc::SHORTAGES_AND_SPOILAGE.account(),
            from,
            to,
        )? {
            if !r.corr().starts_with(engine::acc::FINANCIAL_RESULTS.code()) {
                t.add("960", "3", r.dr() - r.cr());
            }
        }
    }
    if ctx
        .account(engine::acc::DAMAGES_RECEIVABLE.code())?
        .is_some()
    {
        for r in
            ctx.movement_turnovers(org, &engine::acc::DAMAGES_RECEIVABLE.account(), from, to)?
        {
            t.add("970", "3", r.dr());
        }
    }
    if ctx
        .account(engine::acc::UNCOMPENSATED_SHORTAGES.code())?
        .is_some()
    {
        for r in ctx.account_balance(
            org,
            &AccountQuery::new(engine::acc::UNCOMPENSATED_SHORTAGES.code()),
            MomentBound::end_of_day(to),
        )? {
            t.add("980", "3", r.dr - r.cr);
        }
    }
    Ok(())
}

/// Section IX, row 951: receivables written off as bad during the year — credits of 36 and 37
/// against the allowance (38) or directly to expenses (944) (П(С)БО 10, п. 8–9).
fn bad_debts_written_off(
    ctx: &ReadCtx<'_>,
    org: &Id,
    (from, to): (NaiveDate, NaiveDate),
    t: &mut TableValues,
) -> Result<()> {
    let chart = ctx.chart()?;
    for prefix in ["36", "37"] {
        if ctx.account(prefix)?.is_none() {
            continue;
        }
        let account = engine::typed::Account::parse(prefix, &chart)?;
        for r in ctx.movement_turnovers(org, &account, from, to)? {
            if r.corr()
                .starts_with(engine::acc::DOUBTFUL_DEBTS_PROVISION.code())
                || r.corr().starts_with(engine::acc::BAD_DEBTS.code())
            {
                t.add("951", "3", r.cr() - r.dr());
            }
        }
    }
    Ok(())
}

/// Exact values of the sections of form 5 (by table code) and the diagnostics.
pub fn notes(
    ctx: &ReadCtx<'_>,
    org: &Id,
    inp: &NotesInputs<'_>,
    ed: &Edition,
) -> Result<(BTreeMap<String, TableValues>, Vec<Diagnostic>)> {
    let (from, to) = inp.period;
    let before = inp.begin;
    let mut diagnostics = Vec::new();
    let mut out: BTreeMap<String, TableValues> = BTreeMap::new();
    let mut i = asset_section(
        ctx,
        org,
        inp,
        &Assets {
            rows: INTANGIBLE_ROWS,
            cost: &["12"],
            wear: &["133"],
            wear_default: "070",
        },
        &mut diagnostics,
    )?;
    let mut ii = asset_section(
        ctx,
        org,
        inp,
        &Assets {
            rows: FIXED_ASSET_ROWS,
            cost: &["10", "11"],
            wear: &["131", "132", "135"],
            wear_default: "180",
        },
        &mut diagnostics,
    )?;
    // III. Capital investments
    let mut iii = TableValues::default();
    // saturate: a two-digit account is its own prefix
    let cap_row = |a: &str| match a.get(..3).unwrap_or(a) {
        "151" => "280",
        "152" => "290",
        "153" => "300",
        "154" => "310",
        "155" => "320",
        _ => "330",
    };
    if ctx
        .account(engine::acc::CAPITAL_INVESTMENTS.code())?
        .is_some()
    {
        for r in
            ctx.movement_turnovers(org, &engine::acc::CAPITAL_INVESTMENTS.account(), from, to)?
        {
            if r.corr()
                .starts_with(engine::acc::CAPITAL_INVESTMENTS.code())
            {
                continue;
            }
            iii.add(cap_row(r.account()), "3", r.dr());
        }
        for r in ctx.account_balance(
            org,
            &AccountQuery::new(engine::acc::CAPITAL_INVESTMENTS.code()),
            MomentBound::end_of_day(to),
        )? {
            iii.add(cap_row(&r.account), "4", r.dr - r.cr);
        }
    }
    // VI. Cash (the accounts of line 1165 at the end of the year)
    let mut vi = TableValues::default();
    for c in inp.end.accounts_of(crate::queries::compute::CASH_LINE) {
        let row = match c.account.as_str() {
            a if a.starts_with("30") => "640",
            a if a.starts_with("311") || a.starts_with("312") || a.starts_with("335") => "650",
            a if a.starts_with("31") => "660",
            a if a.starts_with("333") || a.starts_with("334") => "670",
            _ => "680",
        };
        vi.add(row, "3", c.amount);
    }
    // VII. Provisions and the bad debt allowance
    let mut vii = TableValues::default();
    // saturate: a two-digit account is its own prefix
    let prov_row = |a: &str| match a.get(..3).unwrap_or(a) {
        "471" => "710",
        "472" => "720",
        "473" => "730",
        _ if a.starts_with("38") => "775",
        _ => "760",
    };
    for prefix in ["47", "38"] {
        if ctx.account(prefix)?.is_none() {
            continue;
        }
        for (date, col) in [(before, "3"), (to, "9")] {
            for r in ctx.account_balance(
                org,
                &AccountQuery::new(prefix),
                MomentBound::end_of_day(date),
            )? {
                vii.add(prov_row(&r.account), col, r.cr - r.dr);
            }
        }
    }
    for e in inp.entries {
        let g = &e.entry;
        // An opening entry dated on the day of the beginning (Дт 00 Кт 471) belongs to column 3.
        if is_opening_entry(g) && e.moment.date <= before {
            continue;
        }
        if under(
            &g.cr,
            &[acc::PROVISIONS.code(), acc::DOUBTFUL_DEBTS_PROVISION.code()],
        ) {
            let row = prov_row(&g.cr);
            if g.amount.is_negative() {
                // Red storno of the accrual: the unused amount reversed.
                vii.add(row, "7", -g.amount);
            } else {
                vii.add(row, "4", g.amount);
            }
        }
        if under(
            &g.dr,
            &[acc::PROVISIONS.code(), acc::DOUBTFUL_DEBTS_PROVISION.code()],
        ) {
            let row = prov_row(&g.dr);
            if g.cr.starts_with('7') {
                vii.add(row, "7", g.amount);
            } else {
                vii.add(row, "6", g.amount);
            }
        }
    }
    // IX. Receivables by age
    let mut ix = TableValues::default();
    receivables(ctx, org, to, &mut ix)?;
    bad_debts_written_off(ctx, org, inp.period, &mut ix)?;
    // V. Income and expenses
    let mut v = TableValues::default();
    income_expenses(ctx, org, inp.period, &mut v)?;
    // VIII. Inventories
    let mut viii = TableValues::default();
    inventories(ctx, org, inp, &mut viii)?;
    // X. Shortages and losses
    let mut x = TableValues::default();
    shortages(ctx, org, inp.period, &mut x)?;
    // XII. Profit tax
    let mut xii = TableValues::default();
    if ctx.account(engine::acc::INCOME_TAX.code())?.is_some() {
        for r in ctx.movement_turnovers(org, &engine::acc::INCOME_TAX.account(), from, to)? {
            let row = match r.corr() {
                c if c.starts_with(engine::acc::TAXES.code()) => "1210",
                c if c.starts_with("17") => "1220",
                c if c.starts_with("54") => "1225",
                _ => continue,
            };
            xii.add(row, "3", r.dr() - r.cr());
        }
    }
    if ctx
        .account(engine::acc::REVALUATION_CAPITAL.code())?
        .is_some()
    {
        for r in
            ctx.movement_turnovers(org, &engine::acc::REVALUATION_CAPITAL.account(), from, to)?
        {
            if r.corr()
                .starts_with(engine::acc::DEFERRED_TAX_LIABILITIES.code())
                || r.corr()
                    .starts_with(engine::acc::DEFERRED_TAX_ASSETS.code())
            {
                xii.add("1230", "3", r.dr() - r.cr());
            }
        }
    }
    // XIII. Depreciation accrued: the credit of 13 without the revaluation of accumulated
    // depreciation (41), the disposals and the impairment losses (972, П(С)БО 28), because
    // impairment belongs to column 11 of sections I–II, not to the depreciation of column 10.
    let mut xiii = TableValues::default();
    if ctx.account(engine::acc::DEPRECIATION.code())?.is_some() {
        for r in ctx.movement_turnovers(org, &engine::acc::DEPRECIATION.account(), from, to)? {
            if [
                acc::FIXED_ASSETS.code(),
                acc::OTHER_TANGIBLE_ASSETS.code(),
                acc::INTANGIBLE_ASSETS.code(),
                acc::DEPRECIATION.code(),
                acc::REVALUATION_CAPITAL.code(),
                acc::FINANCIAL_RESULTS.code(),
                acc::IMPAIRMENT_LOSSES.code(),
            ]
            .iter()
            .any(|p| r.corr().starts_with(p))
            {
                continue;
            }
            xiii.add("1300", "3", r.cr());
        }
    }
    for (code, t) in [
        (Section::Intangible.code(), &mut i),
        (Section::FixedAssets.code(), &mut ii),
        (Section::CapitalInvestments.code(), &mut iii),
        (Section::IncomeAndExpenses.code(), &mut v),
        (Section::Cash.code(), &mut vi),
        (Section::Provisions.code(), &mut vii),
        (Section::Inventories.code(), &mut viii),
        (Section::Receivables.code(), &mut ix),
        (Section::Shortages.code(), &mut x),
        (Section::ProfitTax.code(), &mut xii),
        (Section::DepreciationUse.code(), &mut xiii),
    ] {
        if let Some(def) = ed.table(code) {
            t.apply(def);
        }
        out.insert(code.to_string(), std::mem::take(t));
    }
    Ok((out, diagnostics))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_of_groups() {
        assert_eq!(row_of(FIXED_ASSET_ROWS, "104"), Some("130"));
        assert_eq!(row_of(FIXED_ASSET_ROWS, "100"), Some("105"));
        assert_eq!(row_of(FIXED_ASSET_ROWS, "1041"), Some("130"));
        assert_eq!(row_of(INTANGIBLE_ROWS, "127"), Some("070"));
        assert_eq!(row_of(FIXED_ASSET_ROWS, "121"), None);
    }

    #[test]
    fn ages_in_full_months() {
        let d = |s: &str| kernel::parse_date(s).unwrap();
        assert_eq!(age_months(d("2026-12-31"), d("2026-12-31")), 0);
        assert_eq!(age_months(d("2026-01-01"), d("2026-12-31")), 11);
        assert_eq!(age_months(d("2025-12-31"), d("2026-12-31")), 12);
        assert_eq!(age_months(d("2025-07-01"), d("2026-12-31")), 17);
        assert_eq!(age_months(d("2025-06-30"), d("2026-12-31")), 18);
    }
}
