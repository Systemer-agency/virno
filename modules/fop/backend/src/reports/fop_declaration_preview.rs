//! «Декларація платника єдиного податку: розрахунок» `fop.declaration_preview`: the rows of the
//! declaration with a drill into the income book; printed by the form of the declaration
//! document (`documents::fop_declaration::print::fop_declaration_form`).

use engine::format;
use engine::prelude::*;
use engine::typed::{FieldSet, ReportRow as TypedRow, ReportRowValues};

use super::params::{BookMode, DeclarationParams, IncomeBookParams, YearParams, value_of};
use super::{nz, payer_line, read_year, typed_row};
use crate::domain::declaration::Meaning;
use crate::model::declaration_rows::fop;
use crate::model::status::Timeline;
use crate::model::visibility::for_single_tax;
use crate::queries::declaration;

/// «Декларація платника єдиного податку: попередній розрахунок» — rows of the declaration with a
/// drill into the income book.
pub struct DeclarationPreview;

/// A row of the preview: the form line, its content and the amount.
#[derive(TypedRow, Debug, Clone, Default, PartialEq)]
struct PreviewRow {
    #[column(label = "Рядок")]
    line: Option<String>,
    #[column(label = "Показник")]
    label: Option<String>,
    #[column(label = "Сума, грн")]
    value: Option<Amount>,
}

impl PreviewRow {
    fn of(line: impl Into<String>, label: impl Into<String>) -> Self {
        PreviewRow {
            line: Some(line.into()),
            label: Some(label.into()),
            value: None,
        }
    }
}

impl DeclarationPreview {
    /// Report code.
    pub const CODE: &'static str = "fop.declaration_preview";
}

impl Report for DeclarationPreview {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            Self::CODE,
            "Декларація платника єдиного податку: розрахунок",
        )
        .params(DeclarationParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let (org, year) = read_year(params)?;
        let period_field = DeclarationParams::F.period;
        let period = match engine::report::params_object(params) {
            Ok(p) => DeclarationParams::read_draft(&p).strict()?.period,
            // saturate: params that are not an object choose no period — the error below names it
            Err(_) => None,
        }
        .ok_or_else(|| Error::field(period_field.name(), "Оберіть звітний період"))?;
        let d = declaration::declaration(ctx, &org, year, period)?;
        let t = Timeline::load(ctx, &org)?;
        let mut r = ReportResult::new(
            format!(
                "Декларація платника єдиного податку ({}) за {}",
                d.form.code(),
                d.period_label
            ),
            payer_line(ctx, &org, &t, year)?,
            PreviewRow::columns(),
        );
        let f = PreviewRow::F;
        let book = Drill::report(
            super::IncomeBook::CODE,
            value_of(&IncomeBookParams {
                year: YearParams::of(org, year),
                mode: Some(BookMode::Documents),
            }),
        );
        let esv_line = fop::R21;
        for l in d.rows.lines() {
            let mut row = typed_row(
                0,
                &PreviewRow {
                    value: nz(l.value),
                    ..PreviewRow::of(l.number, l.label)
                },
            );
            // Income rows: 01–08 in F0103309, 01–05 in J0103509.
            if l.income {
                row = row.drill(f.value.name(), book.clone());
            }
            if !d.legal && l.code == esv_line.as_str() {
                for e in &d.esv {
                    let line = PreviewRow {
                        value: nz(e.esv),
                        ..PreviewRow::of(
                            e.period.to_string(),
                            format!(
                                "{}: база {} грн",
                                e.period.label_ua(),
                                format::amount(e.base)
                            ),
                        )
                    };
                    row = row.child(typed_row(1, &line));
                }
            }
            r.rows.push(row);
        }
        // The rows of розд. II / III of the form: the monthly single tax advances of group 1 / 2 by
        // quarter (графи 1–4; R02G1…G4, R03G1…G4 in the XML), as accrued, whether paid or not.
        for a in &d.advances {
            let line = PreviewRow {
                value: nz(a.amount),
                ..PreviewRow::of(
                    if a.group == 1 { "II" } else { "III" },
                    format!(
                        "Щомісячні авансові внески єдиного податку групи {}, {} квартал",
                        a.group,
                        match a.quarter {
                            0 | 1 => "I",
                            2 => "II",
                            3 => "III",
                            _ => "IV",
                        }
                    ),
                )
            };
            r.rows.push(typed_row(0, &line));
        }
        if !d.ml_months.is_empty() {
            let line = PreviewRow::of(
                "22",
                format!(
                    "Місяці, за які нараховано військовий збір: {}",
                    d.ml_months
                        .iter()
                        .map(u32::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
            r.rows.push(typed_row(0, &line));
        }
        let kveds: Vec<String> = d
            .kveds
            .iter()
            .map(|(c, n, m)| format!("{c} {n}{}", if *m { " (основний)" } else { "" }))
            .collect();
        // The КВЕД: row 10 of the service part in F0103309, row 4 of розд. I in J0103509.
        let line = PreviewRow::of(
            if d.legal { "4" } else { "10" },
            format!("Види діяльності: {}", kveds.join("; ")),
        );
        r.rows.push(typed_row(0, &line));
        if !d.legal {
            let line = PreviewRow::of(
                "9",
                format!("Кількість найманих працівників: {}", d.employees),
            );
            r.rows.push(typed_row(0, &line));
        }
        let line = PreviewRow::of(
            "",
            format!(
                "Подати до {}, сплатити до {}",
                d.submit.format("%d.%m.%Y"),
                d.pay.format("%d.%m.%Y")
            ),
        );
        r.rows.push(typed_row(0, &line).drill(
            f.label.name(),
            Drill::report(
                super::TaxCalendar::CODE,
                value_of(&YearParams::of(org, year)),
            ),
        ));
        r.totals = typed_row(
            0,
            &PreviewRow {
                value: Some(d.get(Meaning::TaxPayable)),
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
    [Placement::new("reporting", "regulatory", 42)
        .label("Декларація ЄП: попередній розрахунок")
        .visible(for_single_tax())]
}
