//! Retail (п. 201.4 ПКУ, п. 12, 14, 17 Порядку № 1307): one tax invoice of type 11 per day for the
//! Z-reports of the day; returns of earlier days are adjusted against the invoice of their sale
//! day.

use chrono::NaiveDate;
use engine::notice::Notice;
use engine::prelude::*;
use kernel::Rounding;
use kernel::values::unit_codes::UnitCodes;

use super::lookup::existing_for;
use super::rows::set_sums;
use super::{Generator, Skipped};

use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::rows::{self as doc_rows, InvoiceRow, ROWS};
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::queries::first_event::{self, ContractKey, EventKind, Step};
use crate::model::codes::FirstEvent;
use crate::model::rates::{money, ua_date};
use crate::model::reasons::ReasonType;
use crate::rules::VatRunNotice;
use engine::typed::{AnyDocRef, Ref};
use engine::vat::VatRate;

/// A day's group of Z-reports for one tax invoice of type 11.
pub(super) type RetailKey = (ContractKey, NaiveDate, String);

impl Generator<'_, '_> {
    /// Tax invoices of type 11 for the Z-reports of a group (one day): the taxed rows and, in a
    /// separate invoice, the exempt ones (п. 17 Порядку № 1307). Sources that already have a tax
    /// invoice are skipped.
    pub(super) fn retail_invoices(
        &mut self,
        key: ContractKey,
        date: NaiveDate,
        steps: &[Step],
    ) -> Result<()> {
        let rates = engine::vat::VatRates::on(self.ctx, date)?;
        let mut fresh: Vec<&Step> = Vec::new();
        for step in steps {
            let id = step.group.recorder;
            // A Z-report of a shift that crosses the end of a day books the checks of each day on
            // that day (п. 187.1 «б» ПКУ). It has a tax invoice for each day of its checks, so a
            // tax invoice for another day of the same report does not cover this one. A tax invoice
            // dated before the report is the invoice of such an earlier day.
            let src_date = self.ctx.document(&id)?.date;
            let existing: Vec<Document> =
                existing_for(self.ctx, &self.org, TAX_INVOICE, &AnyDocRef(id))?
                    .into_iter()
                    .filter(|d| d.date == date || (date >= src_date && d.date >= src_date))
                    .collect();
            if existing.is_empty() {
                fresh.push(step);
            } else {
                let numbers: Vec<String> = existing.iter().map(|d| d.number.clone()).collect();
                self.result.skipped.push(Skipped {
                    reason: format!(
                        "Z-звіт уже включено до податкової накладної за щоденними підсумками {}",
                        numbers.join(", ")
                    ),
                    source_document: id,
                    doc_id: existing.first().map(|d| d.id),
                });
            }
        }
        if fresh.is_empty() {
            return Ok(());
        }
        let mut sources = Vec::new();
        for step in &fresh {
            sources.push(self.ctx.document(&step.group.recorder)?);
        }
        // Splits the day's increase of the first event into exempt and taxed parts, the taxed part
        // by rate (sales less the same-day returns of each rate).
        let mut exempt_gross = Amount::ZERO;
        let mut taxed_gross = Amount::ZERO;
        let mut taxed_vat = Amount::ZERO;
        let mut by_rate: Vec<(&'static str, Amount, Amount)> = Vec::new();
        for step in &fresh {
            let parts = step.delta_by_rate();
            let ex: Amount = parts
                .iter()
                .filter(|(r, _, _)| *r == "EXEMPT")
                .map(|(_, g, _)| *g)
                .sum();
            exempt_gross += ex;
            taxed_gross += step.delta() - ex;
            taxed_vat += step.delta_vat();
            for (rate, gross, vat) in parts.into_iter().filter(|(r, _, _)| *r != "EXEMPT") {
                match by_rate.iter_mut().find(|(r, _, _)| *r == rate) {
                    Some(e) => {
                        e.1 += gross;
                        e.2 += vat;
                    }
                    None => by_rate.push((rate, gross, vat)),
                }
            }
        }
        // Takes the lines of the day as the Z-reports give them: the goods at the price of the
        // check less the same-day returns, with the quantity, the price without VAT and the VAT
        // that the posting booked (`engine::vat::daily_invoice`).
        let mut lines: Vec<engine::vat::supply::SupplyLine> = Vec::new();
        for src in &sources {
            let own = super::templates::supply_lines_of(self.ctx, src)?;
            lines.extend(own.into_iter().filter(|l| {
                l.change == engine::vat::supply::LineChange::Supply
                    // saturate: a line without its own date takes the date of its document
                    && l.date.unwrap_or(src.date) == date
            }));
        }
        // The same goods at the same price in several Z-reports of the day make one row.
        let mut merged: Vec<engine::vat::supply::SupplyLine> = Vec::new();
        // The units of each merged row: those each Z-report sold and took back.
        let mut units: Vec<Vec<(UnitCodes, UnitCodes)>> = Vec::new();
        for l in lines {
            let own = (l.unit_codes.clone(), l.returned_codes.clone());
            let same = merged.iter_mut().zip(&mut units).find(|(m, _)| {
                m.item == l.item
                    && m.description == l.description
                    && m.code == l.code
                    && m.rate == l.rate
                    && m.net_price == l.net_price
                    && m.net_price.is_some()
            });
            match same {
                Some((m, of_row)) => {
                    m.qty += l.qty;
                    m.weight += l.weight;
                    m.vat = m.vat.zip(l.vat).map(|(a, b)| a + b);
                    of_row.push(own);
                    m.unit_codes_confirmed |= l.unit_codes_confirmed;
                }
                None => {
                    merged.push(l);
                    units.push(vec![own]);
                }
            }
        }
        // The units of the same goods in the Z-reports of the day less those taken back the same
        // day, by whichever of the reports; a unit returned and sold again is one unit.
        for (m, of_row) in merged.iter_mut().zip(&units) {
            m.unit_codes =
                engine::vat::supply::units_of_day(of_row.iter().map(|(sold, back)| (sold, back)));
        }
        // Distributes the VAT of each rate over the merged rows again: the VATs of the same goods
        // from several Z-reports, each within a kopeck of its amount, may add up to more than a
        // kopeck off the VAT of the merged row, and the tax invoice would then recompute that row.
        day_line_vats(&rates, &mut merged);
        let (exempt_l, taxed_l): (Vec<_>, Vec<_>) =
            merged.into_iter().partition(|l| l.rate == "EXEMPT");
        let parts = [
            (taxed_l, taxed_gross, taxed_vat),
            (exempt_l, exempt_gross, Amount::ZERO),
        ];
        for (lines, gross, vat) in parts {
            if !gross.is_positive() {
                continue;
            }
            let rows = if lines.is_empty() {
                let rate = if vat.is_zero() {
                    VatRate::Exempt
                } else {
                    VatRate::Twenty
                };
                let mut row = Row::new();
                doc_rows::set_taken(
                    &mut row,
                    InvoiceRow::F.description,
                    "Роздрібна торгівля за щоденними підсумками операцій".to_string(),
                );
                set_sums(&mut row, rate.code(), gross - vat, vat);
                self.result.warnings.put(Notice::new(VatRunNotice::GeneratedWithoutGoods, format!(
                    "ПН за щоденними підсумками від {} складено без номенклатури: заповніть товари й коди УКТ ЗЕД перед реєстрацією",
                    ua_date(date)
                )));
                vec![row]
            } else if let Some(rows) = day_rows(&lines, &by_rate, gross, vat) {
                rows
            } else {
                // The lines of the Z-reports are the lines of their postings
                // (`engine::vat::daily_invoice`), so lines that do not add up to the events of the
                // day mean an inconsistency of the program. They never become an invoice without
                // quantities (posting such an invoice is rejected, `daily_totals_mismatch`).
                return Err(Error::internal(format!(
                    "товари Z-звітів за {} не збігаються з їхніми сумами й ПДВ ({} / {}): податкову накладну за щоденними підсумками не складено",
                    ua_date(date),
                    money(gross),
                    money(vat)
                )));
            };
            let h = TaxInvoiceHeader::F;
            let mut doc = Document::new(TAX_INVOICE, self.org, date);
            if let Some(cp) = key.counterparty {
                doc_rows::set(&mut doc.header, h.counterparty, Ref::new(cp));
            }
            if let Some(c) = key.contract {
                doc_rows::set(&mut doc.header, h.contract, Ref::new(c));
            }
            doc_rows::set(&mut doc.header, h.first_event, FirstEvent::Shipment);
            doc_rows::set_taken(&mut doc.header, h.reason_type, ReasonType::DailyTotals);
            doc_rows::set(
                &mut doc.header,
                h.source_document,
                engine::typed::Link::new(sources[0].id),
            );
            doc_rows::set(
                &mut doc.header,
                h.source_documents,
                sources
                    .iter()
                    .map(|d| engine::typed::Link::new(d.id))
                    .collect(),
            );
            // Makes the invoice «на підставі» a Z-report of the day. For the checks of an earlier
            // day in a Z-report of a night shift, the invoice is not «на підставі» that report,
            // which is dated later than its first event of that day (a base document is bound to
            // its date); the invoice keeps only the source documents.
            doc.based_on = sources.iter().find(|d| d.date <= date).map(|d| d.id);
            let names: Vec<String> = sources.iter().map(|d| d.number.clone()).collect();
            doc.comment = format!(
                "Складено за щоденними підсумками операцій {} (п. 201.4 ПКУ): {}",
                ua_date(date),
                names.join(", ")
            );
            *doc.rows_mut(ROWS) = rows;
            self.save(doc)?;
        }
        Ok(())
    }
}

/// Distributes the VAT of every rate over the lines of a day with
/// `engine::vat::daily_invoice::line_vats`, the rule for the lines of one Z-report, keeping the VAT
/// of the rate that the Z-reports booked. A rate whose lines do not all state their VAT is left as
/// it is ([`day_rows`] then rejects the lines).
fn day_line_vats(rates: &engine::vat::VatRates, lines: &mut [engine::vat::supply::SupplyLine]) {
    let mut codes: Vec<String> = lines.iter().map(|l| l.rate.clone()).collect();
    codes.sort();
    codes.dedup();
    for code in codes {
        let Some(rate) = VatRate::parse(&code) else {
            continue;
        };
        let idx: Vec<usize> = (0..lines.len())
            .filter(|&i| lines[i].rate == code)
            .collect();
        let Some(vat) = idx.iter().map(|&i| lines[i].vat).sum::<Option<Amount>>() else {
            continue;
        };
        let grosses: Vec<Amount> = idx
            .iter()
            .map(|&i| lines[i].weight.round(Rounding::Kopeck))
            .collect();
        let vats = engine::vat::daily_invoice::line_vats(rates, rate, &grosses, vat);
        for (i, v) in idx.into_iter().zip(vats) {
            lines[i].vat = Some(v);
        }
    }
}

/// Builds the rows of a day's tax invoice straight from the lines of its Z-reports (п. 201.4 ПКУ;
/// Порядок № 1307 п. 14, 16): every line with its quantity, its price without VAT, its amount and
/// its VAT, provided the lines state their VAT and add up to the events of the day for every rate.
/// Returns `None` otherwise.
fn day_rows(
    lines: &[engine::vat::supply::SupplyLine],
    by_rate: &[(&'static str, Amount, Amount)],
    gross: Amount,
    vat: Amount,
) -> Option<Vec<Row>> {
    let sums = |rate: Option<&str>| -> Option<(Amount, Amount)> {
        let mut g = Amount::ZERO;
        let mut v = Amount::ZERO;
        for l in lines.iter().filter(|l| rate.is_none_or(|r| l.rate == r)) {
            g += l.weight.round(Rounding::Kopeck);
            v += l.vat?;
        }
        Some((g, v))
    };
    if sums(None)? != (gross, vat) {
        return None;
    }
    for (rate, g, v) in by_rate {
        if lines.iter().any(|l| l.rate == *rate) && sums(Some(rate))? != (*g, *v) {
            return None;
        }
    }
    let f = InvoiceRow::F;
    let mut rows = Vec::new();
    for l in lines {
        let line_vat = l.vat?;
        let mut row = Row::new();
        if let Some(i) = l.item {
            doc_rows::set(&mut row, f.item, Ref::new(i));
        }
        doc_rows::set_taken(&mut row, f.description, l.description.clone());
        doc_rows::set_taken(&mut row, f.uktzed, l.code.clone());
        if let Some(u) = l.unit {
            doc_rows::set_taken(&mut row, f.unit, Ref::new(u));
        }
        if l.qty.is_positive() {
            doc_rows::set(&mut row, f.qty, doc_rows::InvoiceQty::of_qty(l.qty));
            // The price in графа 7 is the one that gives the volume of the line (графа 10 is never
            // changed to match the product): 5 000 шт на 83 333,33 gives 16,666666, not 20,00 / 1,2
            // = 16,6667.
            let qty = doc_rows::InvoiceQty::of_qty(l.qty);
            let net = l.weight.round(Rounding::Kopeck) - line_vat;
            if let Some(p) =
                doc_rows::unit_price(net, qty, l.net_price.map(doc_rows::InvoicePrice::of_price))
            {
                doc_rows::set(&mut row, f.price, p);
            }
        }
        set_sums(
            &mut row,
            &l.rate,
            l.weight.round(Rounding::Kopeck) - line_vat,
            line_vat,
        );
        // The VIN codes or IMEI of the units (пп. «е» п. 201.1 ПКУ), in графа 2 of the file.
        if !l.unit_codes.is_empty() {
            doc_rows::set(&mut row, f.unit_codes, l.unit_codes.clone());
            if l.unit_codes_confirmed {
                doc_rows::set(&mut row, f.unit_codes_confirmed, true);
            }
        }
        rows.push(row);
    }
    Some(rows)
}

/// Splits a Z-report with the sales of the day and the returns of earlier days into two steps: the
/// sales raise the first event (a tax invoice of the day), and the returns lower it (adjustments of
/// the invoices of their sale days). Returns `None` if the report has only one side or its events
/// do not move the cover by «sales − returns».
pub(super) fn split_retail(step: &Step) -> Option<(Step, Step)> {
    let positive = |e: &first_event::Event| {
        (e.kind == EventKind::Shipment || e.kind == EventKind::Payment) && e.gross.is_positive()
    };
    let (sales, returns): (Vec<_>, Vec<_>) = step.group.events.iter().cloned().partition(positive);
    let sold: Amount = sales
        .iter()
        .filter(|e| e.kind == EventKind::Shipment)
        .map(|e| e.gross)
        .sum();
    let returned: Amount = returns
        .iter()
        .filter(|e| e.kind == EventKind::Return)
        .map(|e| -e.gross)
        .sum();
    if !sold.is_positive() || !returned.is_positive() || step.before + sold - returned != step.after
    {
        return None;
    }
    let mid = step.before + sold;
    let sale = Step {
        group: first_event::Group {
            recorder: step.group.recorder,
            moment: step.group.moment,
            events: sales,
        },
        shipments: step.shipments + returned,
        payments: step.payments + returned,
        before: step.before,
        after: mid,
        shift: Amount::ZERO,
        released: step.released,
    };
    let ret = Step {
        group: first_event::Group {
            recorder: step.group.recorder,
            moment: step.group.moment,
            events: returns,
        },
        shipments: step.shipments,
        payments: step.payments,
        before: mid,
        after: step.after,
        shift: Amount::ZERO,
        released: step.released,
    };
    Some((sale, ret))
}
