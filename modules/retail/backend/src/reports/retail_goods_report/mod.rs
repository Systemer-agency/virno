//! «Товарний звіт» `retail.goods_report`: the opening balance of a store at sale prices, the
//! receipts and issues by document, the closing balance (a primary document of the store's own
//! form, ст. 9 Закону № 996-XIV; Положення № 88).

/// Print forms of the report.
pub mod print {
    pub mod retail_goods_report_form;
}

use std::collections::BTreeMap;

use engine::acc;
use engine::prelude::*;
use engine::report::{ColumnKey, period_subtitle};
use engine::typed::{DocFields, FieldSet, Kind, RegisterRecord, ReportParams};

use super::{OneStorePeriodParams, account_card, sub};
use crate::documents::retail_sales_report::{RetailSalesReport, ZReportHeader};
use crate::documents::retail_transfer_in::{RetailTransferIn, TransferInHeader};
use crate::documents::retail_transfer_out::{RetailTransferOut, TransferOutHeader};
use crate::model::catalogs::Store;
use crate::model::policy::RetailPolicy;
use crate::model::scope::Scope;
use crate::queries::markup::{markup_on_hand, stock_value};
use crate::registers::RetailStockRecord;

/// Code of «Товарний звіт».
pub const GOODS_REPORT: &str = "retail.goods_report";

/// Registers the report and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(GoodsReport)
        .place("retail", 10)
        .print(print::retail_goods_report_form::GoodsReportForm);
}

/// «Товарний звіт».
pub struct GoodsReport;

pub(super) const DATE: ColumnKey<Date> = ColumnKey::flow("date");
pub(super) const DOCUMENT: ColumnKey<String> = ColumnKey::flow("document");
pub(super) const PARTNER: ColumnKey<String> = ColumnKey::flow("partner");
pub(super) const AMOUNT: ColumnKey<Amount> = ColumnKey::flow("amount");
/// The balance of a «Залишок» row: shown even when zero.
const AMOUNT_STATE: ColumnKey<Amount> = ColumnKey::state("amount");
pub(super) const MARKUP: ColumnKey<Amount> = ColumnKey::flow("markup");
const MARKUP_STATE: ColumnKey<Amount> = ColumnKey::state("markup");

/// The totals of the report (read by its print form).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub(super) struct GoodsReportTotals {
    #[field(no_meta)]
    pub opening: Option<Amount>,
    #[field(no_meta)]
    pub receipts: Option<Amount>,
    #[field(no_meta)]
    pub issues: Option<Amount>,
    #[field(no_meta)]
    pub closing: Option<Amount>,
    #[field(no_meta)]
    pub closing_markup: Option<Amount>,
    #[field(no_meta)]
    pub closing_cost: Option<Amount>,
}

/// What a document moving goods of a store is, for the goods report.
fn partner_text(ctx: &ReadCtx<'_>, doc: &Document) -> Result<String> {
    let r = |id: Option<Id>| -> Result<String> {
        Ok(match id {
            Some(i) => ctx.repr(&i.to_string())?,
            None => String::new(),
        })
    };
    Ok(match doc.doc_type.as_str() {
        RetailTransferIn::CODE => {
            let h = TransferInHeader::read_draft(&doc.header).strict()?;
            format!("зі складу {}", r(h.warehouse_from.map(|w| w.id()))?)
        }
        RetailTransferOut::CODE => {
            let h = TransferOutHeader::read_draft(&doc.header).strict()?;
            format!("на {}", r(h.warehouse_to.map(|w| w.id()))?)
        }
        RetailSalesReport::CODE => {
            let h = ZReportHeader::read_draft(&doc.header).strict()?;
            format!(
                "ПРРО {}, Z № {}",
                // saturate: a Z-report without the fiscal numbers shows them blank
                h.prro_fiscal_number.unwrap_or_default(),
                // saturate: a Z-report without the fiscal numbers shows them blank
                h.z_fiscal_number.unwrap_or_default()
            )
        }
        // A document of another module (a supplier's receipt straight into the store): its deal
        // party by the role.
        _ => r(engine::document::party::deal_party_id(ctx.app(), doc)?)?,
    })
}

impl Report for GoodsReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(GOODS_REPORT, "Товарний звіт").params(OneStorePeriodParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = OneStorePeriodParams::from_params(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let store_field = OneStorePeriodParams::F.store.name();
        let store = Store::load(ctx, &org, &p.store, store_field)?;
        let scope = Scope::store(store.warehouse);
        let start = MomentBound::start_of_day(from);
        let end = MomentBound::end_of_day(to);
        let mut r = ReportResult::new(
            "Товарний звіт",
            format!("{} — {}", store.name, period_subtitle(from, to)),
            vec![
                DATE.column("Дата"),
                DOCUMENT.column("Документ"),
                PARTNER.column("Від кого / кому"),
                AMOUNT.column("Сума в цінах продажу"),
                MARKUP.column("У т. ч. торгова націнка"),
            ],
        );
        let card282 = account_card(
            &org,
            from,
            to,
            acc::GOODS_IN_RETAIL.code(),
            sub(2, &store.warehouse),
        );
        let card285 = account_card(
            &org,
            from,
            to,
            acc::TRADE_MARKUP.code(),
            sub(1, &store.warehouse),
        );
        // The «у т. ч. торгова націнка» of a balance is the markup of the goods on hand: inside an
        // unclosed month the 285 balance still holds the markup of the goods sold.
        let rounding = RetailPolicy::for_org(ctx, &org, to)?.avg_percent_rounding;
        let opening = stock_value(ctx, &org, &scope, start)?;
        let opening_markup = markup_on_hand(
            ctx,
            &org,
            &scope,
            kernel::dates::prev_day(from),
            start,
            rounding,
        )?;
        r.rows.push(
            ReportRow::new(0)
                .style(RowStyle::Total)
                .put(&DOCUMENT, &"Залишок на початок".to_string())
                // A balance row: its amounts are shown at zero too.
                .put(&AMOUNT_STATE, &opening)
                .put(&MARKUP_STATE, &opening_markup)
                .drill(AMOUNT.key(), card282.clone())
                .drill(MARKUP.key(), card285.clone()),
        );
        // Groups the movements of the period by document and direction.
        let movements = ctx.movements(
            &MovementQuery::new(RetailStockRecord::CODE, org)
                .filter(DimFilter::new().dim(RetailStockRecord::F.warehouse, &store.warehouse))
                .after(start)
                .through(end),
        )?;
        let mut by_doc: BTreeMap<(Moment, Id, i8), Amount> = BTreeMap::new();
        for m in movements {
            let sale = RetailStockRecord::from_reg_row(&m.row)?.sale;
            *by_doc.entry((m.moment, m.recorder_id, m.sign)).or_default() += sale;
        }
        let mut sections: [(String, Vec<ReportRow>, Amount); 2] = [
            ("Надходження".into(), Vec::new(), Amount::ZERO),
            ("Вибуття".into(), Vec::new(), Amount::ZERO),
        ];
        for ((moment, recorder, sign), amount) in by_doc {
            let doc = ctx.document_opt(&recorder)?;
            let (title, partner) = match &doc {
                Some(d) => (
                    ctx.document_title(&d.id)?
                        .unwrap_or_else(|| d.number.clone()),
                    partner_text(ctx, d)?,
                ),
                None => (recorder.to_string(), String::new()),
            };
            let partner = match (&doc, sign) {
                (Some(d), 1) if d.doc_type == RetailSalesReport::CODE => {
                    format!("повернення покупців, {partner}")
                }
                _ => partner,
            };
            let idx = if sign > 0 { 0 } else { 1 };
            sections[idx].2 += amount;
            sections[idx].1.push(
                ReportRow::new(1)
                    .put(&DATE, &moment.date)
                    .put(&DOCUMENT, &title)
                    .put(&PARTNER, &partner)
                    .put(&AMOUNT, &amount)
                    .drill_row(DOCUMENT.key(), &[AMOUNT.key()], &Drill::document(recorder)),
            );
        }
        let (receipts, issues) = (sections[0].2, sections[1].2);
        for (i, (label, rows, total)) in sections.into_iter().enumerate() {
            let mut group = ReportRow::new(0)
                .style(RowStyle::Group)
                .put(&DOCUMENT, &label)
                .put(&AMOUNT, &total);
            for row in rows {
                group = group.child(row);
            }
            r.rows.push(group);
            if i == 0 {
                r.rows.push(
                    ReportRow::new(0)
                        .style(RowStyle::Total)
                        .put(&DOCUMENT, &"Разом із залишком".to_string())
                        .put(&AMOUNT, &(opening + receipts)),
                );
            }
        }
        let closing = stock_value(ctx, &org, &scope, end)?;
        let closing_markup = markup_on_hand(ctx, &org, &scope, to, end, rounding)?;
        r.rows.push(
            ReportRow::new(0)
                .style(RowStyle::Total)
                .put(&DOCUMENT, &"Залишок на кінець".to_string())
                .put(&AMOUNT_STATE, &closing)
                .put(&MARKUP_STATE, &closing_markup)
                .drill(AMOUNT.key(), card282)
                .drill(MARKUP.key(), card285),
        );
        GoodsReportTotals {
            opening: Some(opening),
            receipts: Some(receipts),
            issues: Some(issues),
            closing: Some(closing),
            closing_markup: Some(closing_markup),
            closing_cost: Some(closing - closing_markup),
        }
        .write(&mut r.totals);
        Ok(r)
    }
}
