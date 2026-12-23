//! Turns an «Оборотно-сальдова відомість по рахунку» of BAS / 1С, saved as XLSX, into flat balance
//! rows.
//!
//! The supported layout (as the generator of the test files of the cases writes it; a real BAS file
//! is (unverified)):
//! * rows before the header: the organization, «Оборотно-сальдова відомість по рахунку 361 …»,
//!   «Період: 01.12.2025 - 31.12.2025» (Russian texts too);
//! * header row 1: «Рахунок», optionally «Показники», «Сальдо на початок періоду», «Оборот за
//!   період», «Сальдо на кінець періоду»; row 2: the kind of level 1 in column A, and «Дебет» /
//!   «Кредит»; the following rows: the kinds of levels 2 and 3 in column A;
//! * data: the account (level 0) or a subconto value (level = `outlineLevel` of the row), with the
//!   indicator in «Показники» («БО» means amounts, «Кіл.» quantity, «Вал.» currency amount); an
//!   indicator row with an empty column A belongs to the previous object; «Разом» ends the data.
//!
//! Only the leaf rows (the lowest level of each branch) and only the closing balance are taken. The
//! rows of the higher levels are compared with the sum of their children.

use std::sync::LazyLock;

use kernel::{Amount, Qty};
use regex::Regex;

use super::{BalanceRow, OsvInfo, OsvPeriod, Sheet, SheetOverride};
use crate::dict::{dict, normalize_header};
use crate::model::{FileCurAmount, Indicator};
use crate::read::{Cell, RawRow, RawSheet, values};
use crate::report::MigrationNotice as N;

fn norm(c: &Cell) -> String {
    normalize_header(&c.text())
}

fn is_title(text: &str) -> bool {
    text.contains("оборотно-сальдова відомість") || text.contains("оборотно-сальдовая ведомость")
}

fn is_close_header(text: &str) -> bool {
    text.contains("сальдо на кінець")
        || text.contains("сальдо на конец")
        || text.contains("кінцеве сальдо")
        || text.contains("конечное сальдо")
}

/// The header row: column A «Рахунок» / «Счет» and a «Сальдо на кінець …» cell.
fn header_index(raw: &RawSheet) -> Option<usize> {
    raw.rows.iter().take(40).position(|r| {
        matches!(
            norm(r.cell(0)).as_str(),
            "рахунок" | "счет" | "субрахунок" | "субсчет"
        ) && r.cells.iter().any(|c| is_close_header(&norm(c)))
    })
}

/// Whether a sheet is an ОСВ of 1С.
pub fn looks_like_osv(raw: &RawSheet) -> bool {
    let titled = raw
        .rows
        .iter()
        .take(30)
        .any(|r| r.cells.iter().any(|c| is_title(&norm(c))));
    titled || header_index(raw).is_some()
}

fn is_account(text: &str) -> bool {
    (2..=6).contains(&text.len()) && text.chars().all(|c| c.is_ascii_digit())
}

/// An object of the ОСВ: the account (level 0) or a value of a level.
#[derive(Debug, Clone)]
struct Obj {
    row: usize,
    level: usize,
    name: String,
    dr: Amount,
    cr: Amount,
    qty_dr: Qty,
    qty_cr: Qty,
    /// The «Вал.» amounts in the currency (the run finds the currency from the indicator or from
    /// the row); `None` if the cell gives none.
    cur_dr: Option<FileCurAmount>,
    cur_cr: Option<FileCurAmount>,
    currency: Option<String>,
    bad: Option<String>,
}

pub fn parse(s: &mut Sheet, raw: &RawSheet, over: Option<&SheetOverride>) {
    let d = dict();
    let mut info = OsvInfo::default();
    let Some(h) = header_index(raw) else {
        s.errors.push(s.issue(
            "header_not_found",
            None,
            crate::read::FileError::new("header_not_found", &s.file_name).message,
        ));
        s.osv = Some(info);
        return;
    };
    // The title rows: the organization, the account, the period.
    #[expect(
        clippy::expect_used,
        reason = "a constant pattern, compiled by the unit tests of this module"
    )]
    static ACCOUNT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:рахунку|рахунок|счету|счет|субрахунку|субсчету)\s+(\d{2,6})")
            .expect("valid regex")
    });
    #[expect(
        clippy::expect_used,
        reason = "a constant pattern, compiled by the unit tests of this module"
    )]
    static PERIOD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(\d{2}\.\d{2}\.\d{4})\s*[-–—]\s*(\d{2}\.\d{2}\.\d{4})").expect("valid regex")
    });
    for r in &raw.rows[..h] {
        for c in &r.cells {
            let text = c.text();
            if text.is_empty() {
                continue;
            }
            let lower = text.to_lowercase();
            if is_title(&normalize_header(&text)) {
                if let Some(m) = ACCOUNT.captures(&lower) {
                    info.account = Some(m[1].to_string());
                }
                if info.period.is_none()
                    && let Some(p) = PERIOD.captures(&text)
                {
                    info.period = period(&p[1], &p[2]);
                }
            } else if let Some(p) = PERIOD.captures(&text) {
                info.period = period(&p[1], &p[2]);
            } else if info.org_name.is_none() {
                info.org_name = Some(text);
            }
        }
    }
    if let Some(a) = over.and_then(|o| o.account.clone()) {
        info.account = Some(a);
    }
    let header = &raw.rows[h];
    s.header_row = header.num;
    let indicator_col = header
        .cells
        .iter()
        .position(|c| matches!(norm(c).as_str(), "показники" | "показатели"));
    let close_col = header
        .cells
        .iter()
        .position(|c| is_close_header(&norm(c)))
        // saturate: a trial balance without the header of the closing balance has it in the first column
        .unwrap_or(0);
    let second = raw.rows.get(h + 1);
    let find = |word: &str| {
        second.and_then(|r| {
            r.cells
                .iter()
                .enumerate()
                .skip(close_col)
                .find(|(_, c)| norm(c) == word)
                .map(|(i, _)| i)
        })
    };
    // saturate: a trial balance without a debit column has it at the closing one
    let dr_col = find("дебет").unwrap_or(close_col);
    // saturate: a trial balance without a credit column has it after the debit one
    let cr_col = find("кредит").unwrap_or(dr_col + 1);
    s.columns = header
        .cells
        .iter()
        .enumerate()
        .map(|(i, c)| super::Column {
            index: i + 1,
            header: c.text(),
            field: None,
            field_label: None,
        })
        .collect();
    // The names of the levels: column A of header row 2 and the next rows without numbers.
    let mut level_names = Vec::new();
    let mut i = h + 1;
    let numeric = |r: &RawRow| r.cells.iter().skip(1).any(|c| !c.is_empty() && !is_side(c));
    while let Some(r) = raw.rows.get(i) {
        let a = r.text(0);
        // saturate: a sheet without the column of the indicator has none
        let ind = indicator_col.map(|c| r.text(c)).unwrap_or_default();
        if a.is_empty() && i == h + 1 {
            i += 1;
            continue;
        }
        if a.is_empty() || is_account(&a) || !ind.is_empty() || numeric(r) {
            break;
        }
        level_names.push(a);
        i += 1;
    }
    let data_start = i;
    let given = over.and_then(|o| o.levels.clone());
    info.levels = level_names
        .iter()
        .enumerate()
        .map(|(n, name)| {
            given
                .as_ref()
                .and_then(|g| g.get(n).copied().flatten())
                .or_else(|| d.subconto_kinds.get(name))
        })
        .collect();
    info.level_names = level_names.clone();
    for (n, k) in info.levels.iter().enumerate() {
        if k.is_none() {
            s.errors.push(s.issue(
                "osv_level_unknown",
                Some(raw.rows[h].num),
                format!(
                    "{}: невідомий рівень групування «{}» — укажіть вид аналітики",
                    s.file_name, level_names[n]
                ),
            ));
        }
    }
    // objects with their indicators
    let mut objs: Vec<Obj> = Vec::new();
    let mut leveled = raw.has_levels;
    if !leveled && level_names.len() > 1 {
        s.errors.push(s.issue(
            "osv_levels_missing",
            None,
            format!(
                // term-exception: subkonto: the «Субконто 1–3» columns of the BAS format template
                // that mod-migration recognises
                "{}: у відомості немає рівнів групування рядків (структури) — збережіть її з BAS у XLSX без зміни або перенесіть залишки плоскою таблицею (рахунок, субконто 1–3, сальдо)",
                s.file_name
            ),
        ));
        leveled = false;
    }
    for r in &raw.rows[data_start..] {
        let a = r.text(0);
        let la = normalize_header(&a);
        if la.starts_with("разом") || la.starts_with("итого") || la.starts_with("всього")
        {
            break;
        }
        // saturate: a sheet without the column of the indicator has none
        let ind_text = indicator_col.map(|c| r.text(c)).unwrap_or_default();
        let ind_norm = normalize_header(&ind_text);
        // saturate: an indicator of one word is that word
        let ind_word = ind_norm.split_whitespace().next().unwrap_or("").to_string();
        let indicator = if ind_text.is_empty() {
            Indicator::Amount
        } else {
            // saturate: an indicator outside the dictionary is ignored
            d.indicators.get(&ind_word).unwrap_or(Indicator::Ignore)
        };
        if !info.indicators.contains(&indicator) && indicator != Indicator::Ignore {
            info.indicators.push(indicator);
        }
        if !a.is_empty() {
            let level = if is_account(&a) && (r.level == 0 || !leveled) {
                0
            } else if leveled {
                r.level
            } else {
                1
            };
            objs.push(Obj {
                row: r.num,
                level,
                name: a.clone(),
                dr: Amount::ZERO,
                cr: Amount::ZERO,
                qty_dr: Qty::ZERO,
                qty_cr: Qty::ZERO,
                cur_dr: None,
                cur_cr: None,
                currency: None,
                bad: None,
            });
        }
        let Some(o) = objs.last_mut() else {
            continue;
        };
        let (cd, cc) = (r.cell(dr_col), r.cell(cr_col));
        match indicator {
            Indicator::Amount => match (values::amount(cd), values::amount(cc)) {
                (Ok(x), Ok(y)) => {
                    // saturate: an empty cell of an amount is zero in the trial balance
                    o.dr = x.unwrap_or(Amount::ZERO);
                    // saturate: an empty cell of an amount is zero in the trial balance
                    o.cr = y.unwrap_or(Amount::ZERO);
                }
                _ => o.bad = Some(format!("{} / {}", cd.text(), cc.text())),
            },
            Indicator::Qty => match (values::qty(cd), values::qty(cc)) {
                (Ok(x), Ok(y)) => {
                    // saturate: an empty cell of a quantity is zero in the trial balance
                    o.qty_dr = x.unwrap_or(Qty::ZERO);
                    // saturate: an empty cell of a quantity is zero in the trial balance
                    o.qty_cr = y.unwrap_or(Qty::ZERO);
                }
                _ => o.bad = Some(format!("{} / {}", cd.text(), cc.text())),
            },
            Indicator::CurAmount => {
                // In «Вал. USD», the code follows the indicator.
                let code = ind_text.split_whitespace().nth(1).map(str::to_string);
                if code.is_some() {
                    o.currency = code;
                }
                match (values::amount(cd), values::amount(cc)) {
                    (Ok(x), Ok(y)) => {
                        o.cur_dr = x.and_then(FileCurAmount::of);
                        o.cur_cr = y.and_then(FileCurAmount::of);
                    }
                    _ => o.bad = Some(format!("{} / {}", cd.text(), cc.text())),
                }
            }
            Indicator::Ignore => {}
        }
    }
    // Turns the leaves into balance rows and checks the totals of the higher levels against their
    // children.
    let account_of_header = info.account.clone();
    let mut account = account_of_header.clone();
    let mut path: Vec<String> = Vec::new();
    for (n, o) in objs.iter().enumerate() {
        if o.level == 0 {
            account = Some(o.name.clone());
            path.clear();
        } else {
            path.truncate(o.level - 1);
            while path.len() < o.level - 1 {
                path.push(String::new());
            }
            path.push(o.name.clone());
        }
        let next_level = objs.get(n + 1).map(|x| x.level);
        let leaf = next_level.is_none_or(|l| l <= o.level);
        if !leaf {
            let children: Vec<&Obj> = objs[n + 1..]
                .iter()
                .take_while(|x| x.level > o.level)
                .filter(|x| x.level == o.level + 1)
                .collect();
            let sum: Amount = children.iter().map(|x| x.dr - x.cr).sum();
            if sum != o.dr - o.cr {
                s.warnings.push(s.notice(
                    N::OsvTotalsMismatch,
                    Some(o.row),
                    format!(
                        "{}, рядок {}: підсумок «{}» ({}) не дорівнює сумі нижчих рівнів ({})",
                        s.file_name,
                        o.row,
                        o.name,
                        kernel::format_amount_ua(o.dr - o.cr),
                        kernel::format_amount_ua(sum)
                    ),
                ));
            }
            continue;
        }
        let Some(acc) = account.clone() else {
            continue;
        };
        if let Some(bad) = &o.bad {
            let mut i = s.issue(
                "amount_format",
                Some(o.row),
                format!(
                    "{}, рядок {}: «{bad}» — некоректна сума (колонка «Сальдо на кінець періоду»)",
                    s.file_name, o.row
                ),
            );
            i.column = Some("Сальдо на кінець періоду".into());
            i.account = Some(acc);
            s.errors.push(i);
            continue;
        }
        if o.dr.is_zero() && o.cr.is_zero() {
            continue;
        }
        let qty = if o.qty_dr.is_zero() && o.qty_cr.is_zero() {
            None
        } else if o.qty_dr.is_zero() {
            Some(o.qty_cr)
        } else {
            Some(o.qty_dr)
        };
        let mut subs: Vec<Option<String>> = path
            .iter()
            .map(|v| (!v.is_empty()).then(|| v.clone()))
            .collect();
        subs.truncate(info.levels.len().max(subs.len()));
        s.balances.push(BalanceRow {
            file: s.file_name.clone(),
            sheet: s.sheet,
            row: o.row,
            account: acc,
            account_name: None,
            subs,
            kinds: Some(info.levels.clone()),
            dr: o.dr,
            cr: o.cr,
            qty,
            currency: o.currency.clone(),
            cur_amount: o.cur_dr.or(o.cur_cr),
        });
    }
    if info.account.is_none() {
        info.account = objs.iter().find(|o| o.level == 0).map(|o| o.name.clone());
    }
    s.osv = Some(info);
}

fn is_side(c: &Cell) -> bool {
    matches!(norm(c).as_str(), "дебет" | "кредит")
}

fn period(from: &str, to: &str) -> Option<OsvPeriod> {
    // saturate: a text that is not a date is none
    let p = |t: &str| chrono::NaiveDate::parse_from_str(t, "%d.%m.%Y").ok();
    Some(OsvPeriod {
        from: p(from)?,
        to: p(to)?,
    })
}
