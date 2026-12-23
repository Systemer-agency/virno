//! Report `assets.movement`, «Рух необоротних активів»: the movement of intangible assets and fixed
//! assets for a period by the lines of sections I and II of form № 5 «Примітки до річної фінансової
//! звітності» (НП(С)БО 1, додаток 5: the data that the statements module reads for form № 5).
//!
//! Lines (accounts of Наказ 291 → line of form № 5; codes other than 080 and 260 are
//! **(unverified)**):
//! * розділ I «Нематеріальні активи»: 121 → 010, 122 → 020, 123 → 030, 124 → 040, 125 → 050, 127 →
//!   070, total 080;
//! * розділ II «Основні засоби»: 101 → 100, 100 → 105, 102 → 110, 103 → 120, 104 → 130, 105 → 140,
//!   106 → 150, 107 → 160, 108 → 170, 109 → 180, 111 → 190, 112 → 200, 113 → 210, 114 → 220, 115 →
//!   230, 116 → 240, 117 → 250, total 260.
//!
//! Columns (графи form № 5): balance at the start (cost 3, depreciation 4), received 5, disposed
//! (cost 8, depreciation 9), depreciation accrued 10, other changes (cost 12, depreciation 13:
//! opening balances entered within the period), balance at the end (cost 14, depreciation 15). The
//! module does not keep revaluation (6, 7) and impairment (11): a revaluation entered by a manual
//! operation (against 411 / 975 / 746) appears in the other changes (12, 13), not as received or
//! disposed assets or as accrued depreciation (columns 6, 7: **(unverified)**).
//!
//! The cost side comes from the asset accounts, the depreciation side from 131/132/133 by the asset
//! subconto mapped to the account of its card. Every amount drills down to the account card.

use std::collections::{BTreeMap, BTreeSet};

use engine::acc;
use engine::prelude::*;
use engine::report::std_params;
use engine::typed::{FieldSet, ReportRow, ReportRowValues};
use serde::Serialize;

use super::{PeriodParams, read_params};
use crate::model::groups::asset_class;
use crate::model::{AssetCard, CATALOG};

/// The columns of the report: the line of form № 5, its label and the графи 3–5, 8–10, 12–15. A
/// balance at the start or the end is a state, shown even at zero; the movements between them are
/// flows. The row builders write the cells.
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct MovementRow {
    #[column(label = "Код рядка")]
    pub line: String,
    #[column(label = "Група необоротних активів")]
    pub name: String,
    #[column(label = "Залишок на початок: первісна вартість (гр. 3)", state)]
    pub open_cost: Amount,
    #[column(label = "Залишок на початок: знос (гр. 4)", state)]
    pub open_depreciation: Amount,
    #[column(label = "Надійшло (гр. 5)")]
    pub received: Amount,
    #[column(label = "Вибуло: первісна вартість (гр. 8)")]
    pub disposed_cost: Amount,
    #[column(label = "Вибуло: знос (гр. 9)")]
    pub disposed_depreciation: Amount,
    #[column(label = "Нараховано амортизації (гр. 10)")]
    pub depreciation: Amount,
    #[column(label = "Інші зміни: первісна вартість (гр. 12)")]
    pub other_cost: Amount,
    #[column(label = "Інші зміни: знос (гр. 13)")]
    pub other_depreciation: Amount,
    #[column(label = "Залишок на кінець: первісна вартість (гр. 14)", state)]
    pub close_cost: Amount,
    #[column(label = "Залишок на кінець: знос (гр. 15)", state)]
    pub close_depreciation: Amount,
}

/// The parameter of the drill to «Картка рахунку»: the account.
#[derive(Serialize)]
struct AccountCardDrill<'a> {
    account: &'a str,
}

/// Report code.
pub const ASSET_MOVEMENT: &str = "assets.movement";

/// Lines of form № 5: (line, label, account, section). Section 1 — intangible assets, 2 — fixed
/// assets.
// not-a-norm: form: the rows of form № 5 «Примітки» (наказ Мінфіну № 302) and the accounts that fill
// them — the structure of the form
pub const LINES: &[(&str, &str, &str, u8)] = &[
    ("010", "Права користування природними ресурсами", "121", 1),
    ("020", "Права користування майном", "122", 1),
    ("030", "Права на комерційні позначення", "123", 1),
    ("040", "Права на об'єкти промислової власності", "124", 1),
    ("050", "Авторське право та суміжні з ним права", "125", 1),
    ("070", "Інші нематеріальні активи", "127", 1),
    ("100", "Земельні ділянки", "101", 2),
    ("105", "Інвестиційна нерухомість", "100", 2),
    ("110", "Капітальні витрати на поліпшення земель", "102", 2),
    ("120", "Будинки, споруди та передавальні пристрої", "103", 2),
    ("130", "Машини та обладнання", "104", 2),
    ("140", "Транспортні засоби", "105", 2),
    ("150", "Інструменти, прилади, інвентар (меблі)", "106", 2),
    ("160", "Тварини", "107", 2),
    ("170", "Багаторічні насадження", "108", 2),
    ("180", "Інші основні засоби", "109", 2),
    ("190", "Бібліотечні фонди", "111", 2),
    ("200", "Малоцінні необоротні матеріальні активи", "112", 2),
    ("210", "Тимчасові (нетитульні) споруди", "113", 2),
    ("220", "Природні ресурси", "114", 2),
    ("230", "Інвентарна тара", "115", 2),
    ("240", "Предмети прокату", "116", 2),
    ("250", "Інші необоротні матеріальні активи", "117", 2),
];

/// A column of the balance at the start or at the end of the period (гр. 3–4, 14–15): a state,
/// shown at zero too; the movements between them are flows.
fn is_balance(key: &str) -> bool {
    let c = MovementRow::F;
    [
        c.open_cost.name(),
        c.open_depreciation.name(),
        c.close_cost.name(),
        c.close_depreciation.name(),
    ]
    .contains(&key)
}

/// The cell of `key`: a balance as a state, a movement as a flow.
fn put_value(row: ReportRow, key: &str, value: Amount) -> ReportRow {
    if is_balance(key) {
        row.state(key, value)
    } else {
        row.amount(key, value)
    }
}

/// Values of one line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MovementLine {
    pub open_cost: Amount,
    pub open_depreciation: Amount,
    pub received: Amount,
    pub disposed_cost: Amount,
    pub disposed_depreciation: Amount,
    pub depreciation: Amount,
    pub other_cost: Amount,
    pub other_depreciation: Amount,
    pub close_cost: Amount,
    pub close_depreciation: Amount,
}

impl MovementLine {
    fn values(&self) -> [(&'static str, Amount); 10] {
        let c = MovementRow::F;
        [
            (c.open_cost.name(), self.open_cost),
            (c.open_depreciation.name(), self.open_depreciation),
            (c.received.name(), self.received),
            (c.disposed_cost.name(), self.disposed_cost),
            (c.disposed_depreciation.name(), self.disposed_depreciation),
            (c.depreciation.name(), self.depreciation),
            (c.other_cost.name(), self.other_cost),
            (c.other_depreciation.name(), self.other_depreciation),
            (c.close_cost.name(), self.close_cost),
            (c.close_depreciation.name(), self.close_depreciation),
        ]
    }

    fn add(&mut self, o: &MovementLine) {
        self.open_cost += o.open_cost;
        self.open_depreciation += o.open_depreciation;
        self.received += o.received;
        self.disposed_cost += o.disposed_cost;
        self.disposed_depreciation += o.disposed_depreciation;
        self.depreciation += o.depreciation;
        self.other_cost += o.other_cost;
        self.other_depreciation += o.other_depreciation;
        self.close_cost += o.close_cost;
        self.close_depreciation += o.close_depreciation;
    }

    fn is_zero(&self) -> bool {
        self.values().iter().all(|(_, v)| v.is_zero())
    }
}

/// The line of an account (`None` if the account is not on form № 5).
pub fn line_of(account: &str) -> Option<&'static str> {
    LINES.iter().find(|l| l.2 == account).map(|l| l.0)
}

/// Default line of accumulated depreciation of an asset without a card.
fn default_line(depreciation_account: &str) -> &'static str {
    if acc::INTANGIBLE_ASSET_AMORTIZATION.is(depreciation_account) {
        "070"
    } else if acc::OTHER_TANGIBLE_ASSET_DEPRECIATION.is(depreciation_account) {
        "250"
    } else {
        "180"
    }
}

/// Movement of form № 5 lines for `from..=to`.
pub fn asset_movement(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<BTreeMap<&'static str, MovementLine>> {
    let start = MomentBound::start_of_day(from);
    let end = MomentBound::end_of_day(to);
    let mut out: BTreeMap<&'static str, MovementLine> = BTreeMap::new();
    let revaluations = revaluation_recorders(ctx, org, from, to)?;
    // Opening balances (00) and revaluations are «other changes» (графи 12, 13).
    let other_change = |r: &engine::gl::CorrDetailRow| {
        acc::OPENING_BALANCES.is(&r.corr) || r.recorder.is_some_and(|d| revaluations.contains(&d))
    };
    for (line, _, account, _) in LINES {
        if ctx.account(account)?.is_none() {
            continue;
        }
        let l = out.entry(line).or_default();
        l.open_cost = ctx.account_net(org, &AccountQuery::new(account), start)?;
        l.close_cost = ctx.account_net(org, &AccountQuery::new(account), end)?;
        for r in ctx.corr_turnovers_by_subconto(
            org,
            &engine::gl::CorrQuery::new(account, from, to).by_recorder(),
        )? {
            if other_change(&r) {
                l.other_cost += r.dr - r.cr;
            } else {
                l.received += r.dr;
                l.disposed_cost += r.cr;
            }
        }
    }
    // The depreciation of each asset goes to the account of its card.
    let mut account_of: BTreeMap<String, String> = BTreeMap::new();
    for item in ctx.catalog_items(CATALOG, Some(org))? {
        // The error names a card that cannot be read; otherwise its depreciation would drop out of
        // the movement.
        let card = AssetCard::parse(&item)?;
        account_of.insert(card.id.to_string(), card.account.code().to_string());
    }
    for depr in [
        acc::FIXED_ASSET_DEPRECIATION.code(),
        acc::OTHER_TANGIBLE_ASSET_DEPRECIATION.code(),
        acc::INTANGIBLE_ASSET_AMORTIZATION.code(),
    ] {
        if ctx.account(depr)?.is_none() {
            continue;
        }
        let line = |asset: &Option<String>| -> &'static str {
            asset
                .as_ref()
                .and_then(|a| account_of.get(a))
                .and_then(|acc| line_of(acc))
                .unwrap_or_else(|| default_line(depr))
        };
        for r in ctx.account_balance(org, &AccountQuery::new(depr).by_subconto(1), start)? {
            out.entry(line(&r.sub[0])).or_default().open_depreciation -= r.net();
        }
        for r in ctx.account_balance(org, &AccountQuery::new(depr).by_subconto(1), end)? {
            out.entry(line(&r.sub[0])).or_default().close_depreciation -= r.net();
        }
        for r in ctx.corr_turnovers_by_subconto(
            org,
            &engine::gl::CorrQuery::new(depr, from, to)
                .by_subconto(1)
                .by_recorder(),
        )? {
            let l = out.entry(line(&r.sub[0])).or_default();
            if other_change(&r) {
                l.other_depreciation += r.cr - r.dr;
            } else {
                l.depreciation += r.cr;
                l.disposed_depreciation += r.dr;
            }
        }
    }
    out.retain(|_, l| !l.is_zero());
    Ok(out)
}

/// Accounts on the other side of an entry that make a document a revaluation of non-current assets
/// (П(С)БО 7 п. 16–19; Наказ № 291): дооцінка or уцінка against equity (41x), уцінка to expenses
/// (975), дооцінка within an earlier уцінка (746).
const REVALUATION_ACCOUNTS: &[&str] = &[
    acc::REVALUATION_CAPITAL.code(),
    acc::NONCURRENT_ASSET_MARKDOWN.code(),
    acc::OTHER_INCOME_ITEMS.code(),
];

/// The documents of `from..=to` that revalue non-current assets: those with an entry against
/// [`REVALUATION_ACCOUNTS`] on an asset or accumulated depreciation account. All their entries on
/// the asset accounts, including the Dt 13x Ct 10x leg of a уцінка, are «other changes» (графи 12,
/// 13; columns 6, 7 are not kept), not receipts, disposals or accrued depreciation.
fn revaluation_recorders(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<BTreeSet<Id>> {
    let mut out = BTreeSet::new();
    for corr in REVALUATION_ACCOUNTS {
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            from: Some(from),
            to: Some(to),
            account: Some((*corr).to_string()),
            ..Default::default()
        })? {
            let other = if e.entry.dr.starts_with(corr) {
                &e.entry.cr
            } else {
                &e.entry.dr
            };
            if asset_class(other).is_some() || other.starts_with(acc::DEPRECIATION.code()) {
                out.insert(e.recorder_id);
            }
        }
    }
    Ok(out)
}

pub struct AssetMovementReport;

impl Report for AssetMovementReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            ASSET_MOVEMENT,
            "Рух необоротних активів (форма № 5, розділи I–II)",
        )
        .params(PeriodParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: PeriodParams = read_params(params)?;
        let org = p.org.id();
        let (from, to) = p.range()?;
        let data = asset_movement(ctx, &org, from, to)?;
        let columns = MovementRow::columns();
        let c = MovementRow::F;
        let mut result = ReportResult::new(
            "Рух необоротних активів",
            format!(
                "з {} по {} (форма № 5, розділи I–II)",
                kernel::format_date_ua(from),
                kernel::format_date_ua(to)
            ),
            columns,
        );
        for (section, title, total_line, total_label) in [
            (1u8, "I. Нематеріальні активи", "080", "Разом"),
            (2u8, "II. Основні засоби", "260", "Разом"),
        ] {
            let mut total = MovementLine::default();
            let mut children = Vec::new();
            for (line, label, account, s) in LINES {
                if *s != section {
                    continue;
                }
                let Some(v) = data.get(line) else { continue };
                total.add(v);
                let mut row = ReportRow::new(1)
                    .cell(c.line.name(), *line)
                    .cell(c.name.name(), *label);
                for (k, a) in v.values() {
                    row = put_value(row, k, a);
                }
                let card = |acc: &str| {
                    Drill::report(
                        "account_card",
                        std_params(
                            &org,
                            from,
                            to,
                            serde_json::to_value(AccountCardDrill { account: acc })
                                // saturate: a structure of ids, dates and texts always serializes
                                .unwrap_or_default(),
                        ),
                    )
                };
                row = row.drill_cells(
                    &[
                        c.open_cost.name(),
                        c.received.name(),
                        c.disposed_cost.name(),
                        c.other_cost.name(),
                        c.close_cost.name(),
                    ],
                    &card(account),
                );
                let depr = if section == 1 {
                    acc::INTANGIBLE_ASSET_AMORTIZATION.code()
                } else if account.starts_with(acc::OTHER_TANGIBLE_ASSETS.code()) {
                    acc::OTHER_TANGIBLE_ASSET_DEPRECIATION.code()
                } else {
                    acc::FIXED_ASSET_DEPRECIATION.code()
                };
                row = row.drill_cells(
                    &[
                        c.open_depreciation.name(),
                        c.disposed_depreciation.name(),
                        c.depreciation.name(),
                        c.other_depreciation.name(),
                        c.close_depreciation.name(),
                    ],
                    &card(depr),
                );
                children.push(row);
            }
            if children.is_empty() {
                continue;
            }
            let mut g = ReportRow::new(0)
                .style(RowStyle::Group)
                .cell(c.line.name(), total_line)
                .cell(c.name.name(), format!("{title}: {total_label}"));
            for (k, a) in total.values() {
                g = put_value(g, k, a);
            }
            g.children = children;
            result.rows.push(g);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_map_to_lines_of_form_5() {
        assert_eq!(line_of("104"), Some("130"));
        assert_eq!(line_of("112"), Some("200"));
        assert_eq!(line_of("127"), Some("070"));
        assert_eq!(line_of("152"), None);
        assert_eq!(default_line("132"), "250");
        let codes: Vec<&str> = LINES.iter().map(|l| l.0).collect();
        let mut sorted = codes.clone();
        sorted.sort();
        assert_eq!(codes, sorted, "lines in the order of the form");
    }
}
