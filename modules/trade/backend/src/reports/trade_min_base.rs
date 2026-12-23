//! «Продажі нижче ціни придбання (п. 188.1 ПКУ)» (`trade.min_base`): the goods sold below their
//! purchase price in the period, line by line, with the base difference and the tax liabilities on
//! it (the reason-15 tax invoice), and drill-down to the sale.
//!
//! The figures come from the calculator `trade.min_base`, which compares the purchase price with
//! the tax base of the line kept in its costing request. The purchase price is the cost written off
//! by the `inventory.costing` calculator together with the write-down to net realisable value that
//! the units carried. Lines with an exemption chosen in the row are listed with the exemption and
//! no liability, so the accountant sees every sale below cost.

use std::collections::BTreeMap;

use engine::accounting::reports::PeriodParams;
use engine::accounting::reports::params::read;
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::report::period_subtitle;
use engine::stock::COSTING;
use engine::stock::register::{STOCK, StockRecord};
use engine::typed::{
    FieldSet, Ref, RegisterRecord, ReportParams, ReportRow, ReportRowValues, ReportTotals,
};

use crate::documents::codes::SALES_INVOICE;
use engine::vat::min_base::{
    EXEMPT_REASONS, carried_writedown, line_liability, line_of as sale_line,
};

pub const MIN_BASE_REPORT: &str = "trade.min_base";

pub struct MinBaseReport;

/// The report parameters: the period and the buyer (blank for all buyers).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct MinBaseParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Покупець")]
    pub counterparty: Option<Ref<Counterparty>>,
}

/// A row of the report: a sale (the group: its title and its totals) or a line of it below the
/// purchase price.
#[derive(ReportRow, Debug, Default, Clone)]
struct MinBaseRow {
    #[column(label = "Документ / номенклатура")]
    name: String,
    #[column(label = "Кількість")]
    qty: Option<Qty>,
    #[column(label = "База ПДВ (ціна продажу без ПДВ)")]
    base: Option<Amount>,
    #[column(label = "Ціна придбання (без уцінки)")]
    cost: Option<Amount>,
    #[column(label = "Різниця бази")]
    diff: Option<Amount>,
    #[column(label = "Ставка ПДВ")]
    rate: Option<String>,
    #[column(label = "ПЗ на різницю")]
    vat: Option<Amount>,
    #[column(label = "Виняток")]
    exempt: Option<String>,
}

/// The report totals: the base difference and its VAT (excluding exempt lines).
#[derive(ReportTotals, Debug, Default, Clone)]
#[totals(of = MinBaseRow)]
struct MinBaseTotals {
    diff: Option<Amount>,
    vat: Option<Amount>,
}

/// A turnover cell: a zero is blank.
fn flow(a: Amount) -> Option<Amount> {
    (!a.is_zero()).then_some(a)
}

impl Report for MinBaseReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            MIN_BASE_REPORT,
            "Продажі нижче ціни придбання (п. 188.1 ПКУ)",
        )
        .params(MinBaseParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: MinBaseParams = read(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let docs = ctx.all_documents(&DocFilter {
            org: Some(org),
            types: Some(vec![SALES_INVOICE.into()]),
            from: Some(from),
            to: Some(to),
            status: Some(DocStatus::Posted),
            counterparty: p.counterparty.map(|c| c.id()),
            ascending: true,
            ..Default::default()
        })?;
        let names = ctx.names();
        let mut result = ReportResult::new(
            "Продажі нижче ціни придбання (п. 188.1 ПКУ)",
            period_subtitle(from, to),
            MinBaseRow::columns(),
        );
        let f = MinBaseRow::F;
        // A document row leads to its document from these cells too, but only the name looks like a
        // link.
        let drilled = [f.diff.name(), f.vat.name()];
        let (mut total_diff, mut total_vat) = (Amount::ZERO, Amount::ZERO);
        for doc in docs {
            let requests = ctx.recorder_costing_requests(&doc.id)?;
            let rates = engine::vat::VatRates::on(ctx, doc.date)?;
            let mut cost_by_line: BTreeMap<i64, Amount> = BTreeMap::new();
            for m in ctx.recorder_movements(&doc.id)? {
                if m.register == STOCK && m.sign < 0 && m.source == COSTING {
                    // The purchase price: the cost plus the write-down to NRV carried.
                    *cost_by_line.entry(m.line_no).or_insert(Amount::ZERO) +=
                        StockRecord::from_movement(&m)?.amount
                            + carried_writedown(m.attrs.as_ref())?;
                }
            }
            let mut children = Vec::new();
            let (mut doc_diff, mut doc_vat) = (Amount::ZERO, Amount::ZERO);
            for r in requests {
                let Some(line) = sale_line(&r.request)? else {
                    continue;
                };
                let Some(cost) = cost_by_line.get(&r.request.line_no).copied() else {
                    continue;
                };
                let diff = cost - line.net;
                if !diff.is_positive() || !line.rate.is_taxed() {
                    continue;
                }
                let vat = line_liability(&rates, &line, cost)
                    .map(|(_, v)| v)
                    // saturate: no liability above the minimum base for the line (`line_liability` gives none): zero
                    .unwrap_or_default();
                let exempt = EXEMPT_REASONS
                    .iter()
                    .find(|(c, _)| *c == line.exempt)
                    .map(|(_, l)| (*l).to_string())
                    // saturate: a code that is not an exemption reason means no exemption (blank)
                    .unwrap_or_default();
                if exempt.is_empty() {
                    doc_diff += diff;
                    doc_vat += vat;
                }
                let row = MinBaseRow {
                    name: names.get(&r.request.item.to_string()),
                    qty: (!r.request.qty.is_zero()).then_some(r.request.qty),
                    base: flow(line.net),
                    cost: flow(cost),
                    diff: flow(diff),
                    rate: Some(format!("{} %", line.rate.code())),
                    vat: flow(vat),
                    exempt: Some(exempt),
                };
                children.push(ReportRow::of(1, &row).drill_row(
                    f.name.name(),
                    &drilled,
                    &Drill::document(doc.id),
                ));
            }
            if children.is_empty() {
                continue;
            }
            total_diff += doc_diff;
            total_vat += doc_vat;
            let title = ctx
                .document_title(&doc.id)?
                .unwrap_or_else(|| doc.number.clone());
            let group = MinBaseRow {
                name: title,
                diff: flow(doc_diff),
                vat: flow(doc_vat),
                ..MinBaseRow::default()
            };
            let mut row = ReportRow::of(0, &group).style(RowStyle::Group).drill_row(
                f.name.name(),
                &drilled,
                &Drill::document(doc.id),
            );
            row.children = children;
            result.rows.push(row);
        }
        // The report totals keep their zeros.
        result.set_totals(&MinBaseTotals {
            diff: Some(total_diff),
            vat: Some(total_vat),
        });
        Ok(result)
    }
}

/// The places of the report in the menu, in order, registered with it as `Menu::place` (the
/// metadata do not place the type). The tax base of п. 188.1 ПКУ concerns a VAT payer, so in
/// «Продаж» only a payer sees the report, as with the section «ПДВ».
pub(crate) fn placements() -> [Placement; 2] {
    [
        Placement::new("sales", "reports", 40)
            .visible(Visibility::flag(engine::ProfileFlag::VatPayer)),
        Placement::new("vat", "reports", 90),
    ]
}
