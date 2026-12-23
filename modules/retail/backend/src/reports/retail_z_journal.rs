//! «Журнал Z-звітів» `retail.z_journal`: the internal counterpart of the book of settlement
//! operations. It lists the Z-reports of a period with the payments, the VAT by rate and the daily
//! tax invoices of «Неплатник» with their ЄРПН status.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::report::{ColumnKey, period_subtitle};
use engine::typed::{DocFields, FieldSet, ReportParams};

use super::{StorePeriodParams, stores_of};
use crate::documents::codes::RETAIL_SALES_REPORT;
use crate::documents::retail_sales_report::{LineKind, Payments, ZReportHeader, compute};

/// Code of «Журнал Z-звітів».
pub const Z_JOURNAL: &str = "retail.z_journal";

/// «Журнал Z-звітів».
pub struct ZJournal;

const DATE: ColumnKey<Date> = ColumnKey::flow("date");
const STORE: ColumnKey<String> = ColumnKey::flow("store");
const PRRO: ColumnKey<String> = ColumnKey::flow("prro");
const Z: ColumnKey<String> = ColumnKey::flow("z");
const SHIFT: ColumnKey<String> = ColumnKey::flow("shift");
const CASH: ColumnKey<Amount> = ColumnKey::flow("cash");
const CARD: ColumnKey<Amount> = ColumnKey::flow("card");
const OTHER: ColumnKey<Amount> = ColumnKey::flow("other");
const RETURNS: ColumnKey<Amount> = ColumnKey::flow("returns");
const TAX_INVOICE: ColumnKey<String> = ColumnKey::flow("taxInvoice");
const STATUS: ColumnKey<String> = ColumnKey::flow("status");

/// The totals of the payments of the Z-reports.
#[derive(DocFields, Debug, Clone, Default, PartialEq)]
struct JournalTotals {
    #[field(no_meta)]
    cash: Option<Amount>,
    #[field(no_meta)]
    card: Option<Amount>,
    #[field(no_meta)]
    other: Option<Amount>,
    #[field(no_meta)]
    returns: Option<Amount>,
}

impl JournalTotals {
    fn add(&mut self, pay: &Payments) {
        for (t, v) in [
            (&mut self.cash, pay.sales_cash),
            (&mut self.card, pay.sales_card),
            (&mut self.other, pay.sales_other),
            (&mut self.returns, pay.returns()),
        ] {
            // saturate: the first value of a column starts its total
            *t = Some(t.unwrap_or_default() + v);
        }
    }
}

/// The VAT column for a rate (one per rate found in the Z-reports of the period).
fn vat_column(rate: engine::vat::VatRate) -> ColumnKey<Amount> {
    ColumnKey::dynamic(format!("vat_{}", rate.code()))
}

impl Report for ZJournal {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(Z_JOURNAL, "Журнал Z-звітів").params(StorePeriodParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = StorePeriodParams::from_params(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let stores = stores_of(ctx, &org, p.store)?;
        // The VAT columns appear when the organization is a VAT payer at the end of the period or
        // on the day of any Z-report (the dated tax profile); the VAT of each Z-report follows the
        // status on its day.
        let mut payer = ctx.tax_profile(&org, to)?.vat_payer;
        let docs = ctx.all_documents(&DocFilter {
            org: Some(org),
            types: Some(vec![RETAIL_SALES_REPORT.into()]),
            from: Some(from),
            to: Some(to),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        // Tax invoices of «Неплатник» by date (type 11 is made per day) with the ЄРПН status (the
        // VAT module through the port `engine::ports::IssuedTaxInvoices`).
        let nonpayer = crate::model::nonpayer::nonpayer_id(ctx)?;
        let mut invoices: BTreeMap<Date, Vec<(String, Id)>> = BTreeMap::new();
        let mut statuses: BTreeMap<String, String> = BTreeMap::new();
        if let Some(vat) = ctx.port::<dyn engine::ports::IssuedTaxInvoices>() {
            for inv in vat.tax_invoices(ctx, &org, from, to)? {
                if let Some(status) = &inv.erpn_status {
                    statuses.insert(inv.id.to_string(), status.clone());
                }
                if nonpayer.is_some() && inv.counterparty == nonpayer {
                    invoices
                        .entry(inv.date)
                        .or_default()
                        .push((inv.number.clone(), inv.id));
                }
            }
        }
        let mut rates: Vec<engine::vat::VatRate> = Vec::new();
        let mut rows: Vec<(Document, Payments, BTreeMap<engine::vat::VatRate, Amount>)> =
            Vec::new();
        for d in docs {
            let store_ref = ZReportHeader::read_draft(&d.header).strict()?.store.store;
            let Some(store) = stores.iter().find(|s| store_ref == Some(s.id)) else {
                continue;
            };
            let mut vat: BTreeMap<engine::vat::VatRate, Amount> = BTreeMap::new();
            let day_payer = ctx.is_vat_payer(&org, d.date)?;
            payer |= day_payer;
            for l in compute(ctx, &d, Some(store), day_payer)? {
                let key = l.rate;
                let v = vat.entry(key).or_default();
                if l.kind == LineKind::Sale {
                    *v += l.vat;
                } else {
                    *v -= l.vat;
                }
                if !rates.contains(&key) {
                    rates.push(key);
                }
            }
            rows.push((d.clone(), Payments::of(&d)?, vat));
        }
        rates.sort();
        let mut columns = vec![
            DATE.column("Дата"),
            STORE.column("Магазин"),
            PRRO.column("ПРРО"),
            Z.column("Z №"),
            SHIFT.column("Зміна"),
            CASH.column("Готівка"),
            CARD.column("Картка"),
            OTHER.column("Інше"),
            RETURNS.column("Повернення"),
        ];
        if payer {
            for rate in &rates {
                // The label of the rate from the tax groups; a rate that is not one of them shows
                // its code.
                let code = rate.code();
                let label = engine::core_catalogs::VAT_RATES
                    .iter()
                    .find(|(c, _)| *c == code)
                    .map(|(_, l)| *l)
                    // saturate: a rate that is not one of the tax groups shows its code
                    .unwrap_or(code);
                columns.push(vat_column(*rate).column(&format!("ПДВ {label}")));
            }
            columns.push(TAX_INVOICE.column("Податкова накладна"));
        }
        columns.push(STATUS.column("Стан документа"));
        let mut r = ReportResult::new("Журнал Z-звітів", period_subtitle(from, to), columns);
        let mut totals = JournalTotals::default();
        let mut vat_totals: BTreeMap<engine::vat::VatRate, Amount> = BTreeMap::new();
        for (d, pay, vat) in rows {
            let h = ZReportHeader::read_draft(&d.header).strict()?;
            // saturate: a Z-report without a store shows a blank store
            let store_name = ctx.repr(&h.store.store.map(|s| s.to_string()).unwrap_or_default())?;
            let status = if d.is_posted() {
                "проведено"
            } else {
                "чернетка"
            };
            let mut row = ReportRow::new(0)
                .put(&DATE, &d.date)
                .put(&STORE, &store_name)
                // saturate: a Z-report without the fiscal numbers shows them blank
                .put(&PRRO, &h.prro_fiscal_number.unwrap_or_default())
                // saturate: a Z-report without the fiscal numbers shows them blank
                .put(&Z, &h.z_fiscal_number.unwrap_or_default())
                .put(
                    &SHIFT,
                    // saturate: a Z-report without a shift number shows it blank
                    &h.shift_number.map(|n| n.to_string()).unwrap_or_default(),
                )
                .put(&CASH, &pay.sales_cash)
                .put(&CARD, &pay.sales_card)
                .put(&OTHER, &pay.sales_other)
                .put(&RETURNS, &pay.returns())
                .put(&STATUS, &status.to_string())
                .drill_row(
                    Z.key(),
                    &[
                        DATE.key(),
                        CASH.key(),
                        CARD.key(),
                        OTHER.key(),
                        RETURNS.key(),
                    ],
                    &Drill::document(d.id),
                );
            totals.add(&pay);
            if payer {
                for (rate, v) in &vat {
                    row = row.put(&vat_column(*rate), v);
                    *vat_totals.entry(*rate).or_default() += *v;
                }
                if let Some(list) = invoices.get(&d.date) {
                    let text: Vec<String> = list
                        .iter()
                        .map(|(n, id)| match statuses.get(&id.to_string()) {
                            Some(s) => format!("{n} ({s})"),
                            None => n.clone(),
                        })
                        .collect();
                    row = row.put(&TAX_INVOICE, &text.join(", "));
                    if let Some((_, id)) = list.first() {
                        row = row.drill(TAX_INVOICE.key(), Drill::document(*id));
                    }
                }
            }
            r.rows.push(row);
        }
        // The totals in the order of their keys: the VAT columns of the rates before the forms of
        // payment.
        let mut keyed: BTreeMap<String, Amount> = vat_totals
            .into_iter()
            .map(|(rate, v)| (vat_column(rate).key().to_string(), v))
            .collect();
        let mut row = Row::new();
        totals.write(&mut row);
        for (k, v) in row {
            if let Ok(a) = serde_json::from_value::<Amount>(v) {
                keyed.insert(k, a);
            }
        }
        for (k, v) in keyed {
            r.totals.insert(k, serde_json::to_value(v)?);
        }
        Ok(r)
    }
}
