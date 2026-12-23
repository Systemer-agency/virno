//! «Реєстр митних декларацій» (`trade.customs_declarations`): customs declarations of a period from the
//! register `trade.customs_vat` — customs value, duty, VAT base and VAT (the tax credit of line 11 of
//! the VAT return), with a drill-down to the declaration.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::report::{Params, params_object, period_params, period_subtitle};
use engine::typed::{Ref, ReportRow, ReportRowValues, ReportTotals};

use crate::registers::CUSTOMS_REGISTER;
use crate::registers::customs_vat::CustomsVatMove;

/// Report code.
pub const CUSTOMS_DECLARATIONS: &str = "trade.customs_declarations";

pub struct CustomsDeclarationsReport;

/// A row of the register: one declaration document, or the total («Разом»: no date, no
/// customs office).
#[derive(ReportRow, Debug, Default, Clone)]
struct DeclarationRow {
    #[column(label = "Дата")]
    date: Option<NaiveDate>,
    #[column(label = "Номер МД")]
    number: String,
    #[column(label = "Митниця")]
    customs: Option<String>,
    #[column(label = "Митна вартість")]
    customs_value: Option<Amount>,
    #[column(label = "Мито")]
    duty: Option<Amount>,
    #[column(label = "База ПДВ")]
    base: Option<Amount>,
    #[column(label = "ПДВ (податковий кредит)")]
    vat: Option<Amount>,
}

/// A turnover cell: a zero is blank.
fn flow(a: Amount) -> Option<Amount> {
    (!a.is_zero()).then_some(a)
}

/// The register totals.
#[derive(ReportTotals, Debug, Default, Clone)]
#[totals(of = DeclarationRow)]
struct DeclarationTotals {
    customs_value: Option<Amount>,
    duty: Option<Amount>,
    base: Option<Amount>,
    vat: Option<Amount>,
}

/// Totals of one declaration document.
#[derive(Debug, Default, Clone)]
struct Line {
    number: String,
    customs: Option<Ref<Counterparty>>,
    customs_value: Amount,
    duty: Amount,
    base: Amount,
    vat: Amount,
}

impl Report for CustomsDeclarationsReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(CUSTOMS_DECLARATIONS, "Реєстр митних декларацій").params(period_params())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = params_object(params)?;
        let org = Params(&p).org()?;
        let (from, to) = Params(&p).range()?;
        let movements = ctx.movements_of::<CustomsVatMove>(
            MovementQuery::new(CUSTOMS_REGISTER, org)
                .after(MomentBound::start_of_day(from))
                .through(MomentBound::end_of_day(to)),
        )?;
        let mut docs: BTreeMap<(Moment, Id), Line> = BTreeMap::new();
        for (m, r) in movements {
            let line = docs.entry((m.moment, m.recorder_id)).or_default();
            let signed = |v: Amount| if m.sign < 0 { -v } else { v };
            line.number = r.declaration;
            line.customs = Some(r.customs);
            line.customs_value += signed(r.customs_value);
            line.duty += signed(r.duty);
            line.base += signed(r.base);
            line.vat += signed(r.vat);
        }
        let names = ctx.names();
        let mut result = ReportResult::new(
            "Реєстр митних декларацій",
            period_subtitle(from, to),
            DeclarationRow::columns(),
        );
        let mut total = Line::default();
        let f = DeclarationRow::F;
        for ((moment, id), line) in docs {
            total.customs_value += line.customs_value;
            total.duty += line.duty;
            total.base += line.base;
            total.vat += line.vat;
            let drill = Drill::document(id);
            let row = DeclarationRow {
                date: Some(moment.date),
                number: line.number,
                customs: Some(
                    line.customs
                        .map(|c| names.get(&c.id().to_string()))
                        // saturate: a counterparty with no name in the read map shows as blank
                        .unwrap_or_default(),
                ),
                customs_value: flow(line.customs_value),
                duty: flow(line.duty),
                base: flow(line.base),
                vat: flow(line.vat),
            };
            result.rows.push(ReportRow::of(0, &row).drill_row(
                f.number.name(),
                &[f.date.name(), f.vat.name()],
                &drill,
            ));
        }
        let total_row = DeclarationRow {
            number: "Разом".to_string(),
            customs_value: flow(total.customs_value),
            duty: flow(total.duty),
            base: flow(total.base),
            vat: flow(total.vat),
            ..DeclarationRow::default()
        };
        result
            .rows
            .push(ReportRow::of(0, &total_row).style(RowStyle::Total));
        // The report totals keep their zeros.
        result.set_totals(&DeclarationTotals {
            customs_value: Some(total.customs_value),
            duty: Some(total.duty),
            base: Some(total.base),
            vat: Some(total.vat),
        });
        Ok(result)
    }
}
