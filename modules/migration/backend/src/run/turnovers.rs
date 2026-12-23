//! The turnovers of the income and expense accounts from 1 January. A migration in the middle of
//! the year takes the income and expense turnovers since the start of the year. Without them, the
//! annual financial statements and the profit tax of a payer who comes from BAS in the middle of
//! the year are incomplete.
//!
//! On a date inside the year, the balances of BAS hold the result of the earlier months in 79 (or
//! 44), not the income and expenses themselves, while the income statement and the profit tax
//! return are cumulative from 1 January (ч. 1 ст. 13 Закону № 996-XIV; пп. 134.1.1 ПКУ). A sheet of
//! the kind `turnovers` (`dict/columns.yaml`) supplies them: the account of classes 7–9 (not 79),
//! its subconto, and the Дт and Кт turnovers of the period without the closing entries against 79.
//! They become the tab «Доходи й витрати» of the core document «Обороти до початку обліку»
//! (`engine::core_docs::PreStartTurnovers`), dated like the balances (the day before the start).
//! They are data, not entries, so closing 79 does not double the result (the document itself checks
//! Σ income − Σ expenses against the opening 79).
//!
//! The accounts and the subconto go through the same account map and matching as the balances
//! ([`Run::line`]), each side of a row separately, so a row with turnovers on both sides keeps
//! both. A second migration merges by account, as the balances do (`documents::merge`, «Замінити
//! залишки»).
//!
//! Without such a sheet, a migration on a date inside the year warns (`mid_year_turnovers`) unless
//! the document already exists. An entrepreneur keeps no income statement: the entrepreneur's
//! income from 1 January goes into «Вступні дані єдиного податку» (`run/fop.rs`), and the sheet is
//! not taken.

use engine::acc;
use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use engine::core_docs::{PreStartTurnovers, TurnoverLine};
use engine::prelude::*;

use crate::report::{MigrationNotice as N, Noticed};
use engine::typed::{Account as AccountCode, Kind, SubcontoValue, TypedRow};

use super::Run;
use super::balances::Subs;
use super::chart::Mapped;
use super::documents::{DocRow, DocTable};
use crate::report::{Issue, Place};
use crate::sheet::fields::SheetKind;
use crate::sheet::{BalanceRow, Sheet};

/// The account that income and expenses are closed to. Its turnovers are the closing, not income or
/// expenses (Інструкція № 291, рах. 79).
const RESULT: &str = acc::FINANCIAL_RESULTS.code();

impl Run<'_> {
    /// The rows of «Обороти до початку обліку» from the `turnovers` sheets on the date of the
    /// balances `date`; the warnings of a migration inside the year without them.
    pub(super) fn turnover_rows(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        sheets: &[Sheet],
        date: NaiveDate,
    ) -> Result<Vec<DocRow>> {
        let rows: Vec<BalanceRow> = sheets
            .iter()
            .filter(|s| s.kind == Some(SheetKind::Turnovers))
            .flat_map(|s| s.balances.clone())
            .collect();
        let year_end = date.month() == 12 && date.day() == 31;
        if rows.is_empty() {
            let balances = sheets.iter().any(Sheet::is_balances);
            if balances && !year_end && !self.org_fop() && !self.turnovers_entered(ctx, date)? {
                self.report.notice(Noticed::of(N::MidYearTurnovers, Issue {
                    message: format!(
                        "Залишки на {}: обороти доходів і витрат з 1 січня {} року до цієї дати в залишках BAS не містяться — додайте аркуш «Обороти доходів і витрат з 1 січня» (рахунок, «Оборот Дт», «Оборот Кт») або введіть їх документом «Обороти до початку обліку», інакше {} лише місяці обліку в програмі",
                        kernel::format_date_ua(date),
                        date.year(),
                        // The profit tax return on the general system only (п. 297.1 ПКУ).
                        engine::core_docs::year_reports_cover(date.year(), self.org_general)
                    ),
                    ..Default::default()
                }));
            }
            return Ok(Vec::new());
        }
        if self.org_fop() {
            self.report.notice(Noticed::of(N::TurnoversFop, Issue {
                message: "Обороти доходів і витрат не перенесено: підприємець не складає фінансової звітності — дохід з 1 січня введіть документом «Вступні дані єдиного податку»".into(),
                ..Default::default()
            }));
            return Ok(Vec::new());
        }
        if year_end {
            self.report.notice(Noticed::of(N::TurnoversYearEnd, Issue {
                message: format!(
                    "Обороти доходів і витрат не перенесено: дата залишків {} — кінець року, рік закрито в BAS, оборотів з 1 січня наступного року ще немає",
                    kernel::format_date_ua(date)
                ),
                ..Default::default()
            }));
            return Ok(Vec::new());
        }
        // The turnovers collect their own account map, separate from the one of the balances.
        let mut map = BTreeMap::new();
        let mut order = Vec::new();
        let mut sums: Vec<((String, Subs), Amount, Amount, Place)> = Vec::new();
        for row in &rows {
            if let Mapped::To(to, _) = self.map_account(&row.account)
                && !self.income_or_expense(&to)
            {
                let mut e = Place {
                    file: row.file.clone(),
                    sheet: row.sheet,
                    row: row.row,
                }
                .at(
                    "turnovers_account",
                    format!(
                        "рахунок {to} — не рахунок доходів чи витрат: в аркуші оборотів з 1 січня — лише рахунки класів 7–9, крім 79 (залишки інших рахунків — у залишках на дату)"
                    ),
                );
                e.account = Some(to);
                self.report.error(e);
                continue;
            }
            for (dr, cr) in [(row.dr, Amount::ZERO), (Amount::ZERO, row.cr)] {
                if dr.is_zero() && cr.is_zero() {
                    continue;
                }
                let side = BalanceRow {
                    dr,
                    cr,
                    ..row.clone()
                };
                let Some(line) = self.line(ctx, &side, date, &mut map, &mut order)? else {
                    continue;
                };
                let key = (line.account.clone(), line.subs);
                match sums.iter_mut().find(|s| s.0 == key) {
                    Some(s) => {
                        s.1 += dr;
                        s.2 += cr;
                    }
                    None => sums.push((key, dr, cr, line.place.clone())),
                }
            }
        }
        let f = TurnoverLine::F;
        Ok(sums
            .into_iter()
            .filter(|(_, dr, cr, _)| !(dr.is_zero() && cr.is_zero()))
            .map(|((account, subs), dr, cr, place)| {
                let mut row = Row::new();
                row.write(f.account, AccountCode::new(account.clone()));
                for (field, s) in [f.sub1, f.sub2, f.sub3].into_iter().zip(subs) {
                    row.write_opt(field, s.map(SubcontoValue::Ref));
                }
                row.write(f.dr, dr);
                row.write(f.cr, cr);
                DocRow::new(DocTable::Turnovers, &account, row, place)
            })
            .collect())
    }

    /// Whether `code` is an income or expense account: classes 7–9 of the chart, not 79.
    fn income_or_expense(&self, code: &str) -> bool {
        matches!(code.chars().next(), Some('7' | '8' | '9')) && !self.chart.is_under(code, RESULT)
    }

    /// Whether the organization already has «Обороти до початку обліку» for the year of `date`,
    /// dated up to `date` (entered by hand or by an earlier migration).
    pub(super) fn turnovers_entered(&self, ctx: &WriteCtx<'_>, date: NaiveDate) -> Result<bool> {
        let from = kernel::Year::of(date).first_day();
        Ok(!ctx
            .read()
            .all_documents(&DocFilter {
                org: Some(self.org_id),
                types: Some(vec![PreStartTurnovers::CODE.to_string()]),
                from: Some(from),
                to: Some(date),
                status: Some(DocStatus::Posted),
                ..Default::default()
            })?
            .is_empty())
    }
}
