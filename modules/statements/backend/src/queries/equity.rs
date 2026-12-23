//! Statement of changes in equity (form № 4).
//!
//! 1. It takes the entries of the year with at least one side on the equity accounts (EQUITY =
//!    40–46).
//! 2. Entries against 79 (the net result comes from form 2 into line 4100, column 7) and entries
//!    within one column (Дт 441 Кт 443 at the year closing, Дт 441 Кт 442) are left out.
//! 3. The row comes from the equity movement item (subconto `equity_movement`, field `f4Line`),
//!    otherwise from the typical correspondence; an entry with no row goes to 4290 with the warning
//!    `equity_movement_unclassified`.
//! 4. The column comes from the equity account; an increase of capital is «+» (credit of 40–44; a
//!    debit of 45, 46 increases the «brackets» of columns 8, 9). An entry between two equity
//!    accounts (Дт 443 Кт 43) gives two cells of the same row.
//! 5. Line 4000 is the balance sheet at the beginning of the year (Ф1, column 3), and line 4300 has
//!    to equal it at the end of the year (control X6).

use engine::acc;
use std::collections::{BTreeMap, HashMap};

use engine::core_catalogs::{EquityMovement, EquityMovementData};
use engine::prelude::*;
use engine::typed::Kind;
use engine::year_frame::is_opening_entry;

use crate::domain::table::TableValues;
use crate::model::edition::Edition;
use crate::queries::compute::StatementColumn;
use engine::format::money;
use engine::notice::Notice;

use crate::rules::notices::StatementsNotice as N;

/// The columns of the equity accounts (synthetic, the first two digits): the column of form 4
/// and whether an increase is a credit (`true`) or a debit.
const COLUMNS: &[(&str, &str, bool)] = &[
    (engine::acc::REGISTERED_CAPITAL.code(), "3", true),
    (engine::acc::REVALUATION_CAPITAL.code(), "4", true),
    (engine::acc::ADDITIONAL_CAPITAL.code(), "5", true),
    (engine::acc::RESERVE_CAPITAL.code(), "6", true),
    (engine::acc::RETAINED_EARNINGS.code(), "7", true),
    (engine::acc::UNPAID_CAPITAL.code(), "8", false),
    (engine::acc::WITHDRAWN_CAPITAL.code(), "9", false),
];

/// Column of an equity account and whether an increase is a credit (`true`) or a debit.
pub fn column_of(account: &str) -> Option<(&'static str, bool)> {
    let synthetic = account.get(..2)?;
    COLUMNS
        .iter()
        .find(|(code, _, _)| *code == synthetic)
        .map(|&(_, column, credit)| (column, credit))
}

/// Balance sheet lines (form 1) behind the columns. Column 3 «Зареєстрований (пайовий) капітал»
/// holds the whole account 40, including the unregistered contributions (404): the form has no
/// separate column for line 1401 (the balance sheet shows 404 as a separate line 1401 inside 1495,
/// МР № 433 п. 2.40, МР № 476 ряд. 15), so the column is compared with 1400 + 1401, the balance
/// lines of the column «з урахуванням вписуваних граф» (МР № 476 ряд. 109, 111) when there is no
/// written-in column.
pub const COLUMN_LINES: &[(&str, &[&str])] = &[
    ("3", &["1400", "1401"]),
    ("4", &["1405"]),
    ("5", &["1410"]),
    ("6", &["1415"]),
    ("7", &["1420"]),
    ("8", &["1425"]),
    ("9", &["1430"]),
];

/// The sum of the balance lines of a column.
fn lines_value(values: &StatementColumn, lines: &[&str]) -> Amount {
    lines.iter().map(|l| values.value(l)).sum()
}

fn under(account: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| account.starts_with(p))
}

/// The row for an entry by its typical correspondence (column «Типова кореспонденція»), or `None`
/// if it is not classified.
pub fn typical_row(dr: &str, cr: &str) -> Option<&'static str> {
    let equity = |a: &str| column_of(a).is_some();
    // Other comprehensive income: revaluation, fx differences (П(С)БО 7, 21).
    for (a, other) in [(dr, cr), (cr, dr)] {
        if under(
            a,
            &[
                acc::FIXED_ASSET_REVALUATION.code(),
                acc::INTANGIBLE_ASSET_REVALUATION.code(),
            ],
        ) && under(
            other,
            &[
                acc::FIXED_ASSETS.code(),
                acc::OTHER_TANGIBLE_ASSETS.code(),
                acc::INTANGIBLE_ASSETS.code(),
                acc::DEPRECIATION.code(),
            ],
        ) {
            return Some("4111");
        }
        if a.starts_with("413")
            && under(
                other,
                &[
                    acc::LONG_TERM_INVESTMENTS.code(),
                    acc::CURRENT_INVESTMENTS.code(),
                ],
            )
        {
            return Some("4112");
        }
        if a.starts_with("41")
            && under(
                other,
                &[
                    acc::DEFERRED_TAX_LIABILITIES.code(),
                    acc::DEFERRED_TAX_ASSETS.code(),
                ],
            )
        {
            return Some("4116");
        }
        if a.starts_with("423") && !equity(other) {
            return Some("4113");
        }
        if a.starts_with("414") && !equity(other) {
            return Some("4116");
        }
    }
    if dr.starts_with(engine::acc::REVALUATION_CAPITAL.code())
        && cr.starts_with(engine::acc::RETAINED_EARNINGS.code())
    {
        // Transfer of the revaluation surplus on disposal (П(С)БО 7, п. 21).
        return Some("4290");
    }
    if dr.starts_with(engine::acc::RETAINED_EARNINGS.code()) {
        return match cr {
            c if c.starts_with("671") => Some("4200"),
            c if c.starts_with("40") => Some("4205"),
            c if c.starts_with("43") => Some("4210"),
            c if c.starts_with("642") => Some("4215"),
            c if c.starts_with("477") || c.starts_with("66") => Some("4225"),
            c if c.starts_with("47") || c.starts_with("48") => Some("4220"),
            _ => None,
        };
    }
    if dr.starts_with(engine::acc::UNPAID_CAPITAL.code())
        && cr.starts_with(engine::acc::REGISTERED_CAPITAL.code())
    {
        return Some("4240");
    }
    if dr.starts_with(engine::acc::REGISTERED_CAPITAL.code())
        && cr.starts_with(engine::acc::WITHDRAWN_CAPITAL.code())
    {
        return Some("4270");
    }
    if dr.starts_with(engine::acc::REGISTERED_CAPITAL.code())
        && cr.starts_with(engine::acc::OTHER_PARTICIPANT_PAYMENTS.code())
    {
        return Some("4275");
    }
    if !equity(dr)
        && under(
            cr,
            &[
                acc::REGISTERED_CAPITAL.code(),
                acc::SHARE_PREMIUM.code(),
                acc::OTHER_CONTRIBUTED_CAPITAL.code(),
            ],
        )
    {
        return Some("4240");
    }
    if !equity(dr) && cr.starts_with(engine::acc::UNPAID_CAPITAL.code()) {
        return Some("4245");
    }
    if dr.starts_with(engine::acc::WITHDRAWN_CAPITAL.code()) && !equity(cr) {
        return Some("4260");
    }
    if !equity(dr) && cr.starts_with(engine::acc::WITHDRAWN_CAPITAL.code()) {
        return Some("4265");
    }
    None
}

/// Form № 4 for the year `from..=to`.
pub struct EquityInputs<'a> {
    pub entries: &'a [StoredGlEntry],
    /// Exact form 1 at the beginning (day before `from`) and at the end of the year.
    pub begin: &'a StatementColumn,
    pub end: &'a StatementColumn,
    /// Net result of form 2 (2350 − 2355), exact.
    pub net_result: Amount,
    /// The changes of the months before the start of the books `(line, column, amount)`
    /// (`Builder::pre_start_equity`).
    pub adjust: &'a [(String, String, Amount)],
}

/// Exact values of form № 4 and its diagnostics.
pub fn equity(
    ctx: &ReadCtx<'_>,
    inp: &EquityInputs<'_>,
    ed: &Edition,
) -> Result<(TableValues, Vec<Diagnostic>)> {
    let def = ed
        .table("4")
        .ok_or_else(|| Error::internal("видання форми № 4 без таблиці «4»"))?;
    let chart = ctx.chart()?;
    let mut t = TableValues::default();
    let mut diagnostics = Vec::new();
    for (col, lines) in COLUMN_LINES {
        t.set("4000", col, lines_value(inp.begin, lines));
    }
    t.add("4100", "7", inp.net_result);
    let mut f4_lines: HashMap<String, Option<String>> = HashMap::new();
    let mut f4_line = |ctx: &ReadCtx<'_>, id: &str| -> Result<Option<String>> {
        if let Some(v) = f4_lines.get(id) {
            return Ok(v.clone());
        }
        let v = match ctx.catalog_item_opt(&Id::parse(id)?)? {
            Some(c) if c.catalog_type == EquityMovement::CODE => {
                c.data_draft::<EquityMovementData>().strict()?.f4_line
            }
            _ => None,
        }
        .filter(|s| !s.is_empty());
        f4_lines.insert(id.to_string(), v.clone());
        Ok(v)
    };
    let mut unclassified: BTreeMap<(String, String), (Amount, Id)> = BTreeMap::new();
    for e in inp.entries {
        let g = &e.entry;
        // The result comes from form 2; opening balances (00) are not changes of the year.
        if g.dr.starts_with(engine::acc::FINANCIAL_RESULTS.code())
            || g.cr.starts_with(engine::acc::FINANCIAL_RESULTS.code())
            || is_opening_entry(g)
        {
            continue;
        }
        let (dc, cc) = (column_of(&g.dr), column_of(&g.cr));
        if dc.is_none() && cc.is_none() {
            continue;
        }
        if let (Some((a, _)), Some((b, _))) = (dc, cc)
            && a == b
        {
            continue;
        }
        // Explicit item on an equity side.
        let mut row: Option<String> = None;
        for (account, sub, col) in [(&g.dr, &g.dr_sub, dc), (&g.cr, &g.cr_sub, cc)] {
            if col.is_none() || row.is_some() {
                continue;
            }
            if let Some(id) = chart
                .get(account)
                .and_then(|a| a.subconto_index("equity_movement"))
                .and_then(|i| sub.get(i).cloned().flatten())
            {
                row = f4_line(ctx, &id)?;
            }
        }
        let row = match row.or_else(|| typical_row(&g.dr, &g.cr).map(str::to_string)) {
            Some(r) => r,
            None => {
                let k = unclassified
                    .entry((g.dr.to_string(), g.cr.to_string()))
                    .or_insert((Amount::ZERO, e.recorder_id));
                k.0 += g.amount;
                "4290".to_string()
            }
        };
        if let Some((col, credit_increases)) = dc {
            // Debit of a «credit» column decreases it; debit of 45, 46 increases the brackets.
            let v = if credit_increases {
                -g.amount
            } else {
                g.amount
            };
            t.add(&row, col, v);
        }
        if let Some((col, credit_increases)) = cc {
            let v = if credit_increases {
                g.amount
            } else {
                -g.amount
            };
            t.add(&row, col, v);
        }
    }
    for (line, col, v) in inp.adjust {
        t.add(line, col, *v);
    }
    t.apply(def);
    for ((dr, cr), (amount, doc)) in unclassified {
        diagnostics.push(
            Notice::new(
                N::EquityMovementUnclassified,
                format!(
                    "Зміну капіталу Дт {dr} Кт {cr} на {} показано в рядку 4290 «Інші зміни в капіталі»: стаття руху капіталу не вказана, а кореспонденція не типова",
                    money(amount)
                ),
            )
            .link(Link::Document { id: doc })
            .into(),
        );
    }
    // X6: 4300 = form 1 at the end of the year, column by column
    for (col, lines) in COLUMN_LINES {
        let line = lines.join(" + ");
        let got = t.get("4300", col);
        let want = lines_value(inp.end, lines);
        if got != want {
            diagnostics.push(
                Notice::new(
                    N::EquityEndMismatch,
                    format!(
                        "Форма № 4, рядок 4300 графа {col}: {} не дорівнює рядку {line} балансу на кінець року {} (різниця {})",
                        money(got),
                        money(want),
                        money(got - want)
                    ),
                )
                .cause("Зміни капіталу без відображення у звіті: проводки з рахунком 79 поза закриттям року або незакритий результат попереднього року")
                .into(),
            );
        }
    }
    Ok((t, diagnostics))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typical_correspondences() {
        // Дт 443 Кт 671 → 4200, Дт 443 Кт 43 → 4210
        assert_eq!(typical_row("443", "671"), Some("4200"));
        assert_eq!(typical_row("443", "43"), Some("4210"));
        assert_eq!(typical_row("443", "401"), Some("4205"));
        assert_eq!(typical_row("443", "477"), Some("4225"));
        assert_eq!(typical_row("443", "474"), Some("4220"));
        assert_eq!(typical_row("46", "401"), Some("4240"));
        assert_eq!(typical_row("311", "401"), Some("4240"));
        assert_eq!(typical_row("311", "46"), Some("4245"));
        assert_eq!(typical_row("45", "311"), Some("4260"));
        assert_eq!(typical_row("311", "45"), Some("4265"));
        assert_eq!(typical_row("401", "45"), Some("4270"));
        assert_eq!(typical_row("401", "672"), Some("4275"));
        assert_eq!(typical_row("103", "411"), Some("4111"));
        assert_eq!(typical_row("411", "131"), Some("4111"));
        assert_eq!(typical_row("411", "54"), Some("4116"));
        assert_eq!(typical_row("411", "441"), Some("4290"));
        assert_eq!(typical_row("441", "361"), None);
        assert_eq!(column_of("443"), Some(("7", true)));
        assert_eq!(column_of("46"), Some(("8", false)));
        assert_eq!(column_of("361"), None);
    }
}
