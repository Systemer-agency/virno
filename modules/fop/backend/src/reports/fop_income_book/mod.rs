//! «Книга обліку доходів» `fop.income_book`: the free form of пп. 296.1.1 ПКУ with the columns of
//! the former form of наказ № 579, by day, month or document, with monthly, quarterly and annual
//! totals and the limit of the group.

pub mod print {
    pub mod fop_income_book_form;
}

use std::collections::BTreeMap;

use engine::app::{ItemRef, Menu};
use engine::prelude::*;
use engine::typed::{FieldSet, ReportRow as TypedRow, ReportRowValues};

use super::params::{BookMode, IncomeBookParams, YearParams, value_of};
use super::{in_order, nz, payer_line, read_year, year_range};
use crate::model::rates::YearRates;
use crate::model::status::{RateClass, Timeline};
use crate::model::visibility::for_single_tax;
use crate::queries::{income, limit};
use crate::registers::fop_income::IncomeKind;

/// Registers the report and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(IncomeBook);
    m.menu(Menu::place(
        ItemRef::report(IncomeBook::CODE),
        Placement::new("reporting", "regulatory", 30)
            .label("Книга обліку доходів")
            // A legal entity keeps its income in the accounting, not in the book of a ФОП (абз. 5
            // п. 296.1 ПКУ).
            .label_when(
                crate::model::visibility::for_legal_single(),
                "Облік доходів платника єдиного податку",
            )
            .visible(for_single_tax()),
    ));
    print::fop_income_book_form::register(m);
}

/// «Книга обліку доходів»: the free form of пп. 296.1.1 ПКУ with the columns of
/// the former form of наказ № 579.
pub struct IncomeBook;

impl IncomeBook {
    /// Report code.
    pub const CODE: &'static str = "fop.income_book";
}

/// A row of the book: the columns of the former form of наказ № 579.
#[derive(TypedRow, Debug, Clone, Default, PartialEq)]
struct BookRow {
    #[column(label = "Дата")]
    date: Option<String>,
    #[column(label = "Сума доходу, грн")]
    income: Option<Amount>,
    #[column(label = "Повернення коштів (передоплати), грн")]
    refund: Option<Amount>,
    #[column(label = "Дохід за ставкою 15 %, грн")]
    excess: Option<Amount>,
    #[column(label = "Усього дохід, грн")]
    total: Option<Amount>,
    #[column(label = "Первинні документи", kind = "text")]
    documents: Option<String>,
    #[column(label = "Контрагент")]
    counterparty: Option<String>,
    #[column(label = "Довідково: пасивні доходи, грн")]
    passive: Option<Amount>,
}

impl BookRow {
    /// Labels the row with a date.
    fn dated(mut self, date: impl Into<String>) -> Self {
        self.date = Some(date.into());
        self
    }
}

/// A row of the book with its cells in the order of the book before the structures: the
/// amounts, then the date, the documents and the counterparty.
fn typed_row(level: u32, line: &BookRow) -> ReportRow {
    let f = BookRow::F;
    in_order(
        super::typed_row(level, line),
        &[
            f.income.name(),
            f.refund.name(),
            f.excess.name(),
            f.total.name(),
            f.passive.name(),
            f.date.name(),
            f.documents.name(),
            f.counterparty.name(),
        ],
    )
}

/// The cells of a row of the book that lead to its document; the documents cell is the one marked
/// as a link.
fn drill_columns() -> [&'static str; 5] {
    let f = BookRow::F;
    [
        f.income.name(),
        f.refund.name(),
        f.excess.name(),
        f.total.name(),
        f.documents.name(),
    ]
}

#[derive(Default, Clone)]
struct BookSums {
    income: Amount,
    refund: Amount,
    excess: Amount,
    passive: Amount,
}

impl BookSums {
    fn add(&mut self, m: &StoredMovement) -> Result<()> {
        let r = income::record(m)?;
        let a = r.amount;
        if r.kind == IncomeKind::Passive {
            self.passive += a;
        } else if r.kind == IncomeKind::Refund {
            // The returned advance is shown in its column without a sign and subtracted in
            // «Усього» (the book is a free form of п. 296.1 абз. 1 ПКУ; the returned
            // advance is no income, пп. 5 п. 292.11).
            self.refund += a;
        } else if r.kind.is_income() {
            if r.rate_class.is_some_and(RateClass::is_excess) {
                self.excess += a;
            } else {
                self.income += a;
            }
        }
        Ok(())
    }

    fn plus(&mut self, o: &BookSums) {
        self.income += o.income;
        self.refund += o.refund;
        self.excess += o.excess;
        self.passive += o.passive;
    }

    fn total(&self) -> Amount {
        self.income - self.refund + self.excess
    }

    fn line(&self) -> BookRow {
        BookRow {
            income: nz(self.income),
            refund: nz(self.refund),
            excess: nz(self.excess),
            total: nz(self.total()),
            passive: nz(self.passive),
            ..Default::default()
        }
    }

    fn row(&self, level: u32) -> ReportRow {
        typed_row(level, &self.line())
    }
}

impl Report for IncomeBook {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(Self::CODE, "Книга обліку доходів")
            .params(IncomeBookParams::field_metas())
            // Chronological entries of the book (пп. 296.1.1 ПКУ): rows are not sorted.
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let (org, year) = read_year(params)?;
        // A blank or unknown mode means by day.
        let mode = match engine::report::params_object(params) {
            Ok(p) => IncomeBookParams::read_draft(&p).strict()?.mode,
            // saturate: params that are not an object choose no mode, so by day
            Err(_) => None,
        }
        // saturate: a blank mode is by day (the comment above)
        .unwrap_or(BookMode::Daily);
        let t = Timeline::load(ctx, &org)?;
        let mut r = ReportResult::new(
            "Книга обліку доходів",
            payer_line(ctx, &org, &t, year)?,
            BookRow::columns(),
        );
        let (from, to) = year_range(year);
        r.notices(crate::queries::commission_twice::notices(
            ctx, &org, from, to,
        )?);
        let rows = income::income_rows(ctx, &org, from, to)?;
        let names = ctx.names();
        let mut year_sum = BookSums::default();
        let mut quarter_sum = BookSums::default();
        // The income before the start of accounting in the program (document «Вступні дані ФОП»):
        // one line in the quarter it belongs to.
        let opening = crate::queries::opening::of_year(ctx, &org, year)?;
        for period in year.first_period().through(year.last_period()) {
            let in_month: Vec<&StoredMovement> = rows
                .iter()
                .filter(|m| period.contains(m.moment.date))
                .collect();
            let mut month_sum = BookSums::default();
            // Group by the key of the mode.
            let mut groups: BTreeMap<(Date, i64, String), Vec<&StoredMovement>> = BTreeMap::new();
            for m in &in_month {
                let key = match mode {
                    BookMode::Documents => (m.moment.date, m.moment.seq, m.recorder_id.to_string()),
                    BookMode::Monthly => (period.first_day(), 0, String::new()),
                    BookMode::Daily => (m.moment.date, 0, String::new()),
                };
                groups.entry(key).or_default().push(m);
            }
            for ((date, _, _), list) in &groups {
                let mut s = BookSums::default();
                let mut docs: Vec<Id> = Vec::new();
                let mut cps: Vec<String> = Vec::new();
                for m in list {
                    s.add(m)?;
                    if !docs.contains(&m.recorder_id) {
                        docs.push(m.recorder_id);
                    }
                    if let Some(cp) = income::record(m)?.counterparty {
                        let n = names.get(&cp.id().to_string());
                        if !cps.contains(&n) {
                            cps.push(n);
                        }
                    }
                }
                month_sum.plus(&s);
                let mut titles = Vec::new();
                for d in &docs {
                    // saturate: a document without a title (deleted) shows blank
                    titles.push(ctx.document_title(d)?.unwrap_or_default());
                }
                let date_text = if mode == BookMode::Monthly {
                    period.label_ua()
                } else {
                    date.format("%d.%m.%Y").to_string()
                };
                let line = BookRow {
                    documents: Some(titles.join("; ")),
                    counterparty: Some(cps.join("; ")),
                    ..s.line().dated(date_text)
                };
                let mut row = typed_row(0, &line);
                if docs.len() == 1 {
                    row = row.drill_row(
                        BookRow::F.documents.name(),
                        &drill_columns(),
                        &Drill::document(docs[0]),
                    );
                } else {
                    for (d, title) in docs.iter().zip(&titles) {
                        let mut ds = BookSums::default();
                        let mut cp = String::new();
                        for m in list.iter().filter(|m| m.recorder_id == *d) {
                            ds.add(m)?;
                            if let Some(c) = income::record(m)?.counterparty {
                                cp = names.get(&c.id().to_string());
                            }
                        }
                        let line = BookRow {
                            documents: Some(title.clone()),
                            counterparty: Some(cp),
                            ..ds.line()
                        };
                        row = row.child(typed_row(1, &line).drill_row(
                            BookRow::F.documents.name(),
                            &drill_columns(),
                            &Drill::document(*d),
                        ));
                    }
                }
                r.rows.push(row);
            }
            if !in_month.is_empty() {
                let line = month_sum
                    .line()
                    .dated(format!("Разом за {}", period.label_ua()));
                r.rows.push(typed_row(0, &line).style(RowStyle::Total));
            }
            quarter_sum.plus(&month_sum);
            year_sum.plus(&month_sum);
            if let Some(o) = &opening {
                for q in o.quarters.iter().filter(|q| period.contains(q.as_of)) {
                    let s = BookSums {
                        income: q.income,
                        excess: q.excess,
                        ..Default::default()
                    };
                    let line = BookRow {
                        documents: Some(format!(
                            "Вступні дані єдиного податку {} від {}",
                            o.number,
                            o.start.format("%d.%m.%Y")
                        )),
                        ..s.line().dated(format!(
                            "Дохід {} кварталу до початку обліку в програмі",
                            q.quarter
                        ))
                    };
                    let f = BookRow::F;
                    r.rows.push(typed_row(0, &line).drill_row(
                        f.documents.name(),
                        &[f.income.name(), f.excess.name(), f.total.name()],
                        &Drill::document(o.doc),
                    ));
                    quarter_sum.plus(&s);
                    year_sum.plus(&s);
                }
            }
            if period.is_quarter_end() && !year_sum.total().is_zero() {
                let line = quarter_sum
                    .line()
                    .dated(format!("Разом за {} квартал", period.quarter()));
                r.rows.push(typed_row(0, &line).style(RowStyle::Total));
                let line = year_sum
                    .line()
                    .dated("Наростаючим підсумком з початку року");
                r.rows.push(typed_row(0, &line).style(RowStyle::Total));
            }
            if period.is_quarter_end() {
                quarter_sum = BookSums::default();
            }
        }
        let line = year_sum.line().dated("Разом за рік");
        r.rows.push(typed_row(0, &line).style(RowStyle::Total));
        let rates = YearRates::load(ctx, year)?;
        let st = limit::limit_state(ctx, &org, &t, &rates, year, to)?;
        if let (Some(limit), Some(g)) = (st.limit, st.group) {
            let line = BookRow {
                income: nz(limit),
                total: nz(limit - st.income),
                ..BookRow::default().dated(format!("Ліміт групи {g} / залишок ліміту"))
            };
            r.rows.push(
                in_order(super::typed_row(0, &line), &[BookRow::F.date.name()])
                    .style(RowStyle::Total)
                    .drill(
                        BookRow::F.income.name(),
                        Drill::report(
                            super::LimitMonitor::CODE,
                            value_of(&YearParams::of(org, year)),
                        ),
                    ),
            );
        }
        r.totals = year_sum.row(0).cells;
        Ok(r)
    }
}
