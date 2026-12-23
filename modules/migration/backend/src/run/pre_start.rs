//! The cash flows and the changes in equity from 1 January. The classes 7–9 are not enough for the
//! forms № 3 and № 4 of the year: these need their own data from before the books start.
//!
//! The turnovers of classes 7–9 (`run/turnovers.rs`) complete the year's income statement, but not
//! the cash flow statement (form № 3: the cash received and paid, by cash flow item) or the
//! statement of changes in equity (form № 4: dividends, contributions and revaluation, by its
//! columns). The reporting period of both is the calendar year (ч. 1 ст. 13 Закону № 996-XIV). Two
//! sheets supply them:
//! - `cash_flows` «Рух грошових коштів з 1 січня»: the cash flow item (from the catalog «Статті
//!   руху грошових коштів», by name or code; its card gives the lines of form № 3), the cash
//!   received and paid → the tab «Рух коштів» of «Обороти до початку обліку»;
//! - `equity` «Зміни власного капіталу з 1 січня»: the line and the column of form № 4 and the
//!   change → the tab «Власний капітал» of the same document.
//!
//! Both are dated like the balances (the day before the start) and merged like the turnovers: by
//! item, or by line and column. A migration inside the year that has the turnovers but not the cash
//! flows warns (`mid_year_cash_flows`). The changes in equity are optional (a year without them has
//! none to enter). Neither is taken for an entrepreneur (no financial statements) or on 31 December
//! (the year is closed in BAS).

use chrono::{Datelike, NaiveDate};
use engine::core_catalogs::{CashFlowItemData, CashFlowKind};
use engine::core_docs::{CashFlowLine, EquityChangeLine, EquityLine};
use engine::kinds::CashFlowItem;
use engine::prelude::*;

use crate::report::{MigrationNotice as N, Noticed};
use engine::typed::{Kind, TypedRow};

use super::Run;
use super::documents::{DocRow, DocTable, cash_flow_key, equity_key};
use crate::dict::{dict, normalize_name};
use crate::read::values;
use crate::report::{Issue, Place};
use crate::sheet::fields::{SheetKind, cash_flows as cf, equity as eq};
use crate::sheet::{DataRow, Sheet};

impl Run<'_> {
    /// Whether the data from 1 January on the sheet `what` is not taken on `date`, in which case it
    /// raises the warning `code`: for an entrepreneur (no financial statements) or at the end of
    /// the year (closed in BAS).
    fn pre_start_refused(&mut self, (fop, year_end): (N, N), what: &str, date: NaiveDate) -> bool {
        if self.org_fop() {
            self.report.notice(Noticed::new(
                fop,
                format!("{what} не перенесено: підприємець не складає фінансової звітності"),
            ));
            return true;
        }
        if date.month() == 12 && date.day() == 31 {
            self.report.notice(Noticed::new(
                year_end,
                format!(
                    "{what} не перенесено: дата залишків {} — кінець року, рік закрито в BAS",
                    kernel::format_date_ua(date)
                ),
            ));
            return true;
        }
        false
    }

    /// The rows of «Рух коштів» from the `cash_flows` sheets on `date`; the warning of a migration
    /// inside the year with the turnovers and without them.
    pub(super) fn cash_flow_rows(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        sheets: &[Sheet],
        date: NaiveDate,
        with_turnovers: bool,
    ) -> Result<Vec<DocRow>> {
        let rows = sheet_rows(sheets, SheetKind::CashFlows);
        if rows.is_empty() {
            if with_turnovers && !self.org_fop() && !(date.month() == 12 && date.day() == 31) {
                self.report.notice(Noticed::of(N::MidYearCashFlows, Issue {
                    message: format!(
                        "Обороти доходів і витрат з 1 січня {} року перенесено, а рух грошових коштів за цей час — ні: додайте аркуш «Рух грошових коштів з 1 січня» (стаття руху коштів, «Надходження», «Видаток») або внесіть його на вкладці «Рух коштів» документа «Обороти до початку обліку», інакше звіт про рух грошових коштів за {} рік охопить лише місяці обліку в програмі",
                        date.year(),
                        date.year()
                    ),
                    ..Default::default()
                }));
            }
            return Ok(Vec::new());
        }
        if self.pre_start_refused(
            (N::CashFlowsFop, N::CashFlowsYearEnd),
            "Рух грошових коштів з 1 січня",
            date,
        ) {
            return Ok(Vec::new());
        }
        let read = ctx.read();
        self.items(&read, CashFlowItem::CODE)?;
        // The sums by item, in the order of the file.
        let mut sums: Vec<(Id, Amount, Amount, Place)> = Vec::new();
        for (s, r) in rows {
            let place = Place {
                file: s.file_name.clone(),
                sheet: s.sheet,
                row: r.num,
            };
            let Some(name) = r.text(cf::ITEM) else {
                self.report
                    .error(place.at("cash_flow_item", "не вказано статтю руху коштів"));
                continue;
            };
            let (Ok(inflow), Ok(outflow)) = (
                values::amount(r.cell(cf::INFLOW)),
                values::amount(r.cell(cf::OUTFLOW)),
            ) else {
                self.report.error(place.at(
                    "cash_flow_amount",
                    "надходження чи видаток — не сума (наприклад, 1 200 000,00)",
                ));
                continue;
            };
            // A blank cell is a side with no money (the sheet has one of the two columns).
            let side = |v: Option<Amount>| match v {
                Some(a) => a,
                None => Amount::ZERO,
            };
            let (inflow, outflow) = (side(inflow), side(outflow));
            if inflow.is_negative() || outflow.is_negative() {
                self.report.error(place.at(
                    "cash_flow_amount",
                    "надходження й видаток вносяться додатними сумами",
                ));
                continue;
            }
            if inflow.is_zero() && outflow.is_zero() {
                continue;
            }
            let wanted = normalize_name(&name);
            let found = self.find(&read, CashFlowItem::CODE, |c| {
                normalize_name(&c.name) == wanted || c.code == name.trim()
            })?;
            let [id] = found.as_slice() else {
                let message = if found.is_empty() {
                    format!(
                        "статтю руху коштів «{name}» не знайдено в довіднику «Статті руху грошових коштів»: виправте назву в аркуші або додайте статтю з рядками форми № 3"
                    )
                } else {
                    format!(
                        "у довіднику «Статті руху грошових коштів» кілька статей «{name}»: вкажіть код статті"
                    )
                };
                self.report.error(place.at("cash_flow_item", message));
                continue;
            };
            let id = *id;
            let internal = match self.get(CashFlowItem::CODE, &id) {
                Some(c) => {
                    c.data_draft::<CashFlowItemData>().strict()?.kind
                        == Some(CashFlowKind::Internal)
                }
                None => false,
            };
            if internal {
                self.report.notice(place.notice_at(N::CashFlowInternal,
                    format!(
                        "стаття «{name}» — переміщення між рахунками коштів: у звіті про рух грошових коштів його немає, рядок не перенесено"
                    ),
                ));
                continue;
            }
            match sums.iter_mut().find(|s| s.0 == id) {
                Some(s) => {
                    s.1 += inflow;
                    s.2 += outflow;
                }
                None => sums.push((id, inflow, outflow, place)),
            }
        }
        let f = CashFlowLine::F;
        Ok(sums
            .into_iter()
            .map(|(id, inflow, outflow, place)| {
                let mut row = Row::new();
                row.write(
                    f.cash_flow_item,
                    engine::typed::Ref::<CashFlowItem>::new(id),
                );
                row.write(f.inflow, inflow);
                row.write(f.outflow, outflow);
                DocRow::new(DocTable::CashFlows, &cash_flow_key(&id), row, place)
            })
            .collect())
    }

    /// The rows of «Власний капітал» from the `equity` sheets on `date`.
    pub(super) fn equity_rows(&mut self, sheets: &[Sheet], date: NaiveDate) -> Result<Vec<DocRow>> {
        let rows = sheet_rows(sheets, SheetKind::Equity);
        if rows.is_empty()
            || self.pre_start_refused(
                (N::EquityFop, N::EquityYearEnd),
                "Зміни власного капіталу з 1 січня",
                date,
            )
        {
            return Ok(Vec::new());
        }
        let lines: Vec<EquityChangeLine> = EquityChangeLine::ALL.to_vec();
        let mut sums: Vec<(
            EquityChangeLine,
            engine::core_docs::EquityColumn,
            Amount,
            Place,
        )> = Vec::new();
        for (s, r) in rows {
            let place = Place {
                file: s.file_name.clone(),
                sheet: s.sheet,
                row: r.num,
            };
            let Some(code) = r.text(eq::LINE) else {
                self.report
                    .error(place.at("equity_line", "не вказано рядок звіту про власний капітал"));
                continue;
            };
            let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
            let Some(line) = lines.iter().copied().find(|l| l.line() == code) else {
                let message = if code == "4100" {
                    "рядок 4100 «Чистий прибуток (збиток) за звітний період» не вноситься: він формується з оборотів доходів і витрат з 1 січня".to_string()
                } else {
                    format!(
                        "рядок «{code}» — не зміна капіталу, яку вносять до початку обліку: {}",
                        lines
                            .iter()
                            .map(|l| l.line())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                self.report.error(place.at("equity_line", message));
                continue;
            };
            let Some(column_text) = r.text(eq::COLUMN) else {
                self.report.error(place.at(
                    "equity_column",
                    "не вказано графу звіту про власний капітал",
                ));
                continue;
            };
            let Some(column) = dict().equity_columns.get(&column_text) else {
                self.report.error(place.at(
                    "equity_column",
                    format!(
                        "графа «{column_text}» — не графа звіту про власний капітал: номер 3–9 або назва («Нерозподілений прибуток (непокритий збиток)»)"
                    ),
                ));
                continue;
            };
            let amount = match values::amount(r.cell(eq::AMOUNT)) {
                Ok(Some(a)) if !a.is_zero() => a,
                Ok(_) => continue,
                Err(_) => {
                    self.report.error(
                        place.at("equity_amount", "сума — не число (наприклад, -50 000,00)"),
                    );
                    continue;
                }
            };
            match sums.iter_mut().find(|s| s.0 == line && s.1 == column) {
                Some(s) => s.2 += amount,
                None => sums.push((line, column, amount, place)),
            }
        }
        let f = EquityLine::F;
        Ok(sums
            .into_iter()
            .filter(|s| !s.2.is_zero())
            .map(|(line, column, amount, place)| {
                let mut row = Row::new();
                row.write(f.line, line);
                row.write(f.column, column);
                row.write(f.amount, amount);
                DocRow::new(DocTable::Equity, &equity_key(line, column), row, place)
            })
            .collect())
    }
}

/// The rows of the sheets of `kind`, each paired with its sheet.
fn sheet_rows(sheets: &[Sheet], kind: SheetKind) -> Vec<(&Sheet, &DataRow)> {
    sheets
        .iter()
        .filter(|s| s.kind == Some(kind))
        .flat_map(|s| s.rows.iter().map(move |r| (s, r)))
        .collect()
}
