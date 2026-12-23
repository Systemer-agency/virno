//! «Оборотна відомість незавершеного виробництва (рахунок 23)» (`production.wip_statement`):
//! division → product → article with the balance at the start, the debit and credit turnover and
//! the balance at the end. The balance of 23 at the end of a closed month is the WIP reported on
//! line 1102 of the balance sheet.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, ReportParams};

use super::{DivisionFilter, RangeParams, card, matches, name_of, org_range, read_params};
use crate::domain::calc::Sub;
use crate::model::divisions;
use engine::acc;

static NAME: ColumnKey<String> = ColumnKey::flow("name");
/// The balances are states, shown at zero too; the turnovers flows.
static OPEN: ColumnKey<Amount> = ColumnKey::state("open");
static DR: ColumnKey<Amount> = ColumnKey::flow("dr");
static CR: ColumnKey<Amount> = ColumnKey::flow("cr");
static CLOSE: ColumnKey<Amount> = ColumnKey::state("close");

/// The parameters: the period and the division.
#[derive(ReportParams, Debug, Clone, PartialEq)]
struct WipStatementParams {
    #[field(flatten)]
    range: RangeParams,
    #[field(flatten)]
    filter: DivisionFilter,
}

/// The cells a drill of a line opens the card of 23 from.
fn turn_cells() -> [&'static str; 4] {
    [OPEN.key(), DR.key(), CR.key(), CLOSE.key()]
}

pub struct WipStatement;

type Key = (Sub, Sub, Sub);

#[derive(Default, Clone, Copy)]
struct Turn {
    open: Amount,
    dr: Amount,
    cr: Amount,
    close: Amount,
}

impl Turn {
    fn add(&mut self, o: &Turn) {
        self.open += o.open;
        self.dr += o.dr;
        self.cr += o.cr;
        self.close += o.close;
    }

    /// The balances are states, shown at zero too; the turnovers flows.
    fn put(self, row: ReportRow) -> ReportRow {
        row.put(&OPEN, &self.open)
            .put(&DR, &self.dr)
            .put(&CR, &self.cr)
            .put(&CLOSE, &self.close)
    }
}

impl Report for WipStatement {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "production.wip_statement",
            "Оборотна відомість незавершеного виробництва (рахунок 23)",
        )
        .params(WipStatementParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: WipStatementParams = read_params(params)?;
        let (org, from, to) = org_range(&p.range)?;
        let division = p.filter.division;
        let q = AccountQuery::new(acc::PRODUCTION.code()).by_subconto(3);
        let mut lines: BTreeMap<Key, Turn> = BTreeMap::new();
        let key = |s: &[Option<String>; 3]| -> Key { (s[1].clone(), s[2].clone(), s[0].clone()) };
        for r in ctx.account_balance(&org, &q, MomentBound::start_of_day(from))? {
            lines.entry(key(&r.sub)).or_default().open += r.net();
        }
        for r in ctx.account_balance(&org, &q, MomentBound::end_of_day(to))? {
            lines.entry(key(&r.sub)).or_default().close += r.net();
        }
        for r in ctx.account_turnovers(&org, &q, from, to)? {
            let t = lines.entry(key(&r.sub)).or_default();
            t.dr += r.dr;
            t.cr += r.cr;
        }
        let names = ctx.names();
        let mut r = ReportResult::new(
            "Оборотна відомість незавершеного виробництва (рахунок 23)",
            engine::report::period_subtitle(from, to),
            vec![
                NAME.column("Підрозділ / продукт / стаття"),
                OPEN.column("Сальдо на початок"),
                DR.column("Дебет"),
                CR.column("Кредит"),
                CLOSE.column("Сальдо на кінець"),
            ],
        );
        let mut tree: BTreeMap<Sub, BTreeMap<Sub, Vec<(Sub, Turn)>>> = BTreeMap::new();
        for ((d, prod, art), t) in lines {
            if !matches(&division, &d)
                || (t.open.is_zero() && t.dr.is_zero() && t.cr.is_zero() && t.close.is_zero())
            {
                continue;
            }
            tree.entry(d)
                .or_default()
                .entry(prod)
                .or_default()
                .push((art, t));
        }
        let mut total = Turn::default();
        let divisions_seen: BTreeSet<Sub> = tree.keys().cloned().collect();
        for d in divisions_seen {
            let Some(products) = tree.get(&d) else {
                continue;
            };
            let mut dsum = Turn::default();
            let mut drow = ReportRow::new(0)
                .style(RowStyle::Group)
                .put(&NAME, &name_of(&names, &d, divisions::NO_DIVISION));
            for (prod, arts) in products {
                let mut psum = Turn::default();
                let mut prow = ReportRow::new(1)
                    .style(RowStyle::Group)
                    .put(&NAME, &name_of(&names, prod, "Без продукту"));
                for (art, t) in arts {
                    psum.add(t);
                    prow = prow.child(
                        t.put(ReportRow::new(2).put(&NAME, &name_of(&names, art, "Без статті")))
                            .drill_cells(
                                &turn_cells(),
                                &card(&org, from, to, acc::PRODUCTION.code(), &[art, &d, prod]),
                            ),
                    );
                }
                dsum.add(&psum);
                drow = drow.child(psum.put(prow).drill_cells(
                    &turn_cells(),
                    &card(&org, from, to, acc::PRODUCTION.code(), &[&None, &d, prod]),
                ));
            }
            total.add(&dsum);
            r.rows.push(dsum.put(drow));
        }
        r.totals.put(OPEN.key(), total.open);
        r.totals.put(DR.key(), total.dr);
        r.totals.put(CR.key(), total.cr);
        r.totals.put(CLOSE.key(), total.close);
        Ok(r)
    }
}
