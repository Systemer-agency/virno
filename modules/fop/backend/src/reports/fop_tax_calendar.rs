//! «Податковий календар платника єдиного податку» `fop.tax_calendar`: the deadlines, accrued,
//! paid and the balance of the year (`queries::obligations`).

use engine::prelude::*;
use engine::report::std_params;
use engine::typed::{FieldSet, ReportRow as TypedRow, ReportRowValues};

use super::params::{DeclarationParams, YearParams, value_of};
use super::{in_order, nz, payer_line, read_year, typed_row, year_range};
use crate::domain::decl_period::DeclPeriod;
use crate::model::status::Timeline;
use crate::model::visibility::for_single_tax;
use crate::queries::obligations::{self, ObligationKind};

/// An obligation of the calendar.
#[derive(TypedRow, Debug, Clone, Default, PartialEq)]
struct CalendarRow {
    #[column(label = "Строк")]
    due: Option<Date>,
    #[column(label = "Що")]
    label: Option<String>,
    #[column(label = "Період")]
    period: Option<String>,
    #[column(label = "Нараховано, грн")]
    accrued: Option<Amount>,
    #[column(label = "Сплачено, грн")]
    paid: Option<Amount>,
    /// What is left to pay: a state, 0,00 when paid.
    #[column(label = "Залишок, грн", state)]
    balance: Option<Amount>,
    #[column(label = "Стан")]
    status: Option<String>,
}

/// «Податковий календар ФОП»: deadlines, accrued, paid, balance.
pub struct TaxCalendar;

impl TaxCalendar {
    /// Report code.
    pub const CODE: &'static str = "fop.tax_calendar";
}

impl Report for TaxCalendar {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(Self::CODE, "Податковий календар платника єдиного податку")
            .params(YearParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let (org, year) = read_year(params)?;
        let t = Timeline::load(ctx, &org)?;
        let mut r = ReportResult::new(
            "Податковий календар",
            payer_line(ctx, &org, &t, year)?,
            CalendarRow::columns(),
        );
        let f = CalendarRow::F;
        let mut tot = [Amount::ZERO; 3];
        for o in obligations::calendar(ctx, &org, year)? {
            tot[0] += o.accrued;
            tot[1] += o.paid;
            tot[2] += o.balance;
            let line = CalendarRow {
                due: Some(o.due),
                label: Some(o.label.clone()),
                period: Some(o.period.clone()),
                accrued: nz(o.accrued),
                paid: nz(o.paid),
                // A declaration is a deadline, not a debt: it has no balance to show.
                balance: (o.kind != ObligationKind::Declaration).then_some(o.balance),
                status: Some(o.status.label().to_string()),
            };
            // The calendar keeps its established order of cells, with the balance last.
            let mut row = in_order(
                typed_row(0, &line),
                &[
                    f.due.name(),
                    f.label.name(),
                    f.period.name(),
                    f.accrued.name(),
                    f.paid.name(),
                    f.status.name(),
                ],
            );
            if let Some(t) = o.tax
                && let Some(tax) = t.find(ctx)?
            {
                row = row.drill_cells(
                    &[f.accrued.name(), f.paid.name(), f.balance.name()],
                    &Drill::report(
                        "account_card",
                        std_params(
                            &org,
                            year_range(year).0,
                            // 31 December of the next year
                            kernel::dates::add_years(year.last_day(), 1),
                            super::account_card_params(&engine::core_catalogs::settlement_of(
                                &tax,
                            )?),
                        ),
                    ),
                );
            } else if o.kind == ObligationKind::Declaration {
                let preview = DeclarationParams {
                    year: YearParams::of(org, year),
                    period: DeclPeriod::Year,
                };
                row = row.drill(
                    f.label.name(),
                    Drill::report(super::DeclarationPreview::CODE, value_of(&preview)),
                );
            }
            r.rows.push(row);
        }
        r.totals = typed_row(
            0,
            &CalendarRow {
                accrued: Some(tot[0]),
                paid: Some(tot[1]),
                balance: Some(tot[2]),
                ..Default::default()
            },
        )
        .cells;
        Ok(r)
    }
}

/// Where the report appears in the menu, in order. Registered with the report as `Menu::place`: the
/// metadata do not place the type.
pub(crate) fn placements() -> [Placement; 1] {
    [Placement::new("main", "reports", 61)
        .label("Податки й платежі")
        .visible(for_single_tax())]
}
