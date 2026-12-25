//! «Ліміт доходу платника єдиного податку» `fop.limit_monitor` (п. 291.4 ПКУ): the cumulative
//! income by month against the limit of the group, the date of the excess.

use engine::prelude::*;
use engine::typed::{FieldSet, ReportRow as TypedRow, ReportRowValues};

use super::params::{BookMode, IncomeBookParams, YearParams, value_of};
use super::{nz, payer_line, read_year, typed_row, year_range};
use crate::model::rates::YearRates;
use crate::model::settings::INCOME_LIMIT_WARNING_PERCENT;
use crate::model::status::Timeline;
use crate::model::visibility::for_single_tax;
use crate::queries::{income, limit};

/// A month of «Ліміт доходу».
#[derive(TypedRow, Debug, Clone, Default, PartialEq)]
struct LimitRow {
    #[column(label = "Місяць")]
    month: Option<String>,
    #[column(label = "Група")]
    group: Option<String>,
    #[column(label = "Дохід за місяць, грн")]
    income: Option<Amount>,
    #[column(label = "Дохід з початку року, грн")]
    cumulative: Option<Amount>,
    #[column(label = "Ліміт, грн")]
    limit: Option<Amount>,
    /// What is left of the limit at the end of the month: a state, 0,00 when used up.
    #[column(label = "Залишок ліміту, грн", state)]
    remaining: Option<Amount>,
    #[column(label = "Використано, %")]
    share: Option<String>,
    #[column(label = "Примітка")]
    note: Option<String>,
}

/// «Ліміт доходу» (п. 291.4 ПКУ): cumulative income by month against the limit of the group.
pub struct LimitMonitor;

impl LimitMonitor {
    /// Report code.
    pub const CODE: &'static str = "fop.limit_monitor";
}

impl Report for LimitMonitor {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(Self::CODE, "Ліміт доходу платника єдиного податку")
            .keywords(&[
                "ліміт доходу",
                "дохід ФОП",
                "дохід з початку року",
                "залишок ліміту",
            ])
            .params(YearParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let (org, year) = read_year(params)?;
        let t = Timeline::load(ctx, &org)?;
        let rates = YearRates::load(ctx, year)?;
        let mut r = ReportResult::new(
            "Ліміт доходу платника єдиного податку",
            payer_line(ctx, &org, &t, year)?,
            LimitRow::columns(),
        );
        let f = LimitRow::F;
        let mut cum = Amount::ZERO;
        let (from, to) = year_range(year);
        let rows = income::income_rows(ctx, &org, from, to)?;
        let mut warned = false;
        let warn_from = INCOME_LIMIT_WARNING_PERCENT.get(ctx)?;
        // The income before the start of accounting (document «Вступні дані єдиного податку»).
        let opening = crate::queries::opening::of_year(ctx, &org, year)?;
        for period in year.first_period().through(year.last_period()) {
            let status = t
                .single_on(period.last_day())
                .or(t.single_on(period.first_day()))
                .or_else(|| {
                    opening
                        .as_ref()
                        .filter(|o| o.start > period.last_day())
                        .and_then(|o| t.single_on(o.start))
                });
            let mut income_m = Amount::ZERO;
            for m in rows.iter().filter(|m| period.contains(m.moment.date)) {
                // Under пп. 9-1.4.1 п. 9-1 підрозд. 8 розд. XX ПКУ the income of the 2 % regime
                // does not count toward the limit.
                if income::record(m)?.rate_class == Some(crate::model::status::RateClass::R2) {
                    continue;
                }
                // A refund of an advance of an earlier year does not count in this year.
                income_m += income::year_signed_income(m, year)?;
            }
            let income_m = income_m
                // saturate: with no opening data, there is nothing before the books
                + opening.as_ref().map_or(Amount::ZERO, |o| {
                    o.income_between(period.first_day(), period.last_day())
                });
            cum += income_m;
            // The limit of the year (in 2023, after the 2 % regime, it is proportional,
            // пп. 9-1.4.3).
            let limit = match status.and_then(|s| s.value().group) {
                Some(g) => crate::queries::limit::group_limit(ctx, &org, &t, &rates, g, year)?,
                None => None,
            };
            let mut line = LimitRow {
                month: Some(period.label_ua()),
                group: Some(
                    status
                        .and_then(|s| s.value().group)
                        .map(|g| g.number().to_string())
                        // saturate: a month without a status shows blank
                        .unwrap_or_default(),
                ),
                income: nz(income_m),
                cumulative: nz(cum),
                ..Default::default()
            };
            if let Some(l) = limit {
                let share = limit::share_of(cum, l);
                line.limit = nz(l);
                line.remaining = Some(l - cum);
                line.share = Some(share.value().to_string().replace('.', ","));
                if cum > l {
                    line.note = Some("ліміт перевищено (п. 293.4 ПКУ)".into());
                } else if share >= warn_from && !warned {
                    warned = true;
                    line.note = Some(format!(
                        "використано понад {} %",
                        warn_from.value().normalize()
                    ));
                }
            }
            let book = IncomeBookParams {
                year: YearParams::of(org, year),
                mode: Some(BookMode::Daily),
            };
            r.rows.push(typed_row(0, &line).drill(
                f.income.name(),
                Drill::report(super::IncomeBook::CODE, value_of(&book)),
            ));
        }
        let st = limit::limit_state(ctx, &org, &t, &rates, year, to)?;
        if st.limit.is_some() {
            r.notices(limit::platform_income_notice(ctx, &org, to)?);
        }
        if let Some(d) = st.exceeded_on {
            let line = LimitRow {
                month: Some("Дата перевищення".into()),
                note: Some(format!(
                    "{}; обов'язковий перехід з {}",
                    d.format("%d.%m.%Y"),
                    st.transition_on
                        .map(|t| t.format("%d.%m.%Y").to_string())
                        // saturate: no transition shows blank
                        .unwrap_or_default()
                )),
                ..Default::default()
            };
            r.rows.push(typed_row(0, &line).style(RowStyle::Total));
        }
        r.totals = typed_row(
            0,
            &LimitRow {
                cumulative: Some(cum),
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
    [Placement::new("main", "reports", 60)
        .label("Ліміт доходу")
        .visible(for_single_tax())]
}
