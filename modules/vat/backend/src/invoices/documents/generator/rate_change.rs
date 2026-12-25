//! The adjustment calculation with the reason code 104 «зміна номенклатури» is for a shipment that
//! offsets an advance whose tax invoice bears another rate than the goods shipped (an advance of
//! 6 000,00 at 20 % gives ПН 5 000,00 / 1 000,00; medicines shipped at 7 % give 5 607,48 / 392,52).
//! The tax invoice on the advance was right on its date, since the goods were not known then, so
//! this is not an error but a change of the nomenclature after the supply. The seller draws up the
//! adjustment to the tax invoice on the advance, dated with the shipment, as one group of
//! correction (Порядок № 1307 п. 21, 23): the row of the invoice with «−» and the new rows for the
//! goods shipped at their rate (ЗІР 101.15 № 38041, № 41052, № 37884 — позиція ДПС, допоміжне
//! джерело). The sign of its VAT decides who registers it (a provisional decision;
//! `tax_adjustment::effect`).
//!
//! The lots of the core (`engine::vat::advance_lots`) tell which advances, at which rates, the
//! shipment takes. The shipment's own entries read the same lots, so the adjustment and the entry
//! Дт 643 «Зменшення, що чекає реєстрації РК» Кт 643 «ПДВ авансу» agree to the kopeck.

use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Kind, TypedRow};
use engine::vat::VatRate;
use engine::vat::advance_lots::{self, Change, Taken};
use kernel::{GrossAmount, NetAmount, Share};

use super::lookup::{existing_for, kept, reason_type_for};
use super::rows::build_rows_share;
use super::templates::supply_templates;
use super::{Generator, Skipped};

use crate::invoices::documents::rows::{self as doc_rows, AdjustmentRow, InvoiceRow, ROWS};
use crate::invoices::documents::tax_adjustment::{TaxAdjustmentHeader, groups, is_no_change};
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::documents::{TAX_ADJUSTMENT, TAX_INVOICE};
use crate::invoices::queries::first_event::{ContractKey, EventKind, Step};
use crate::invoices::queries::previous;
use crate::model::codes::{AdjustmentKind, AdjustmentReason, FirstEvent, RowReason};
use crate::model::rates::{money, ua_date};
use crate::model::sources::is_retail_report;
use crate::rules::VatRunNotice;
use engine::core_docs::OpeningBalance;

/// The descriptive fields a «−» row takes from the row of the tax invoice it corrects.
fn descriptive() -> [engine::typed::FieldName; 6] {
    let r = InvoiceRow::F;
    [
        r.item.erased(),
        r.description.erased(),
        r.uktzed.erased(),
        r.unit.erased(),
        r.vat_rate.erased(),
        r.benefit_code.erased(),
    ]
}

/// A shipment step of the month that offsets an advance ([`Generator::rate_change`]): the rates
/// of its date, its lines by rate, the part of it the advance covers and the lots of the advance
/// before it.
pub(super) struct Offsetting {
    rates: engine::vat::VatRates,
    lines: Vec<(VatRate, Amount)>,
    covered: Amount,
    lots: advance_lots::Lots,
}

/// The [`Offsetting`] of every step of `steps` in `period` that ships and offsets an advance (the
/// steps [`Generator::rate_change`] is called for), by the index of the step. The lots before all
/// of them come from one walk of the contract per run of steps with the same list of rates
/// ([`advance_lots::replay_before_each`]) instead of a walk from the start for each step.
pub(super) fn offsetting(
    ctx: &dyn PostingReads,
    org: &Id,
    key: ContractKey,
    steps: &[Step],
    period: Period,
) -> Result<Vec<Option<Offsetting>>> {
    let mut out: Vec<Option<Offsetting>> = Vec::with_capacity(steps.len());
    out.resize_with(steps.len(), || None);
    let (Some(counterparty), Some(contract)) = (key.counterparty, key.contract) else {
        return Ok(out);
    };
    // Collects the steps that offset an advance, by their index; the walk below finds their lots.
    let mut found: Vec<(usize, Offsetting)> = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let date = step.group.moment.date;
        if !period.contains(date)
            || step.delta().is_negative()
            || !step.group.has(EventKind::Shipment)
        {
            continue;
        }
        let lines = advance_lots::supply_lines(
            step.group
                .events
                .iter()
                .filter(|e| e.kind == EventKind::Shipment)
                .map(|e| (e.rate, e.gross)),
        )?;
        let shipped: Amount = lines.iter().map(|l| l.1).sum();
        let covered = shipped - step.delta().max_of(Amount::ZERO);
        if !covered.is_positive() {
            continue;
        }
        let rates = match found.last() {
            Some((j, f)) if steps[*j].group.moment.date == date => f.rates.clone(),
            _ => engine::vat::VatRates::on(ctx, date)?,
        };
        found.push((
            i,
            Offsetting {
                rates,
                lines,
                covered,
                lots: advance_lots::Lots::default(),
            },
        ));
    }
    for run in found.chunk_by_mut(|a, b| a.1.rates == b.1.rates) {
        let points: Vec<Moment> = run.iter().map(|(i, _)| steps[*i].group.moment).collect();
        let lots = advance_lots::replay_before_each(
            ctx,
            org,
            engine::vat::OUT,
            (
                &counterparty,
                &contract,
                engine::settlements::DealKey::Contract,
            ),
            &points,
            &run[0].1.rates,
        )?;
        for ((_, f), lots) in run.iter_mut().zip(lots) {
            f.lots = lots;
        }
    }
    for (i, f) in found {
        out[i] = Some(f);
    }
    Ok(out)
}

impl Generator<'_, '_> {
    /// Draws up the adjustments with the code 104 for a shipment step that offsets advances at
    /// another rate (one per tax invoice on such an advance). `offsetting` is the step's
    /// [`Offsetting`] (`None`: a shipment the advance does not cover). Nothing is drawn up for an
    /// advance at the rate of the goods or for a Z-report. A contract in a foreign currency is
    /// taken in the hryvnias of its events: the advance at the exchange rate of its payment, the
    /// rest of the shipment at the exchange rate of its date (п. 187.1, 188.1 ПКУ; П(С)БО 21 п. 6).
    pub(super) fn rate_change(
        &mut self,
        key: ContractKey,
        step: &Step,
        offsetting: Option<Offsetting>,
    ) -> Result<()> {
        let Some(Offsetting {
            rates,
            lines,
            covered,
            mut lots,
        }) = offsetting
        else {
            return Ok(());
        };
        let Some(contract) = key.contract else {
            return Ok(());
        };
        let source_id = step.group.recorder;
        let Some(source) = self.ctx.document_opt(&source_id)? else {
            return Ok(());
        };
        if is_retail_report(self.ctx.app(), &source.doc_type) {
            return Ok(());
        }
        let all = lots.take_for_supply(&lines, covered)?;
        // For an advance of the opening balances without a rate (the row of «Введення залишків»
        // gives neither the rate nor a VAT of a rate), it is unknown whether its tax invoice of the
        // previous program needs an adjustment, so the run warns instead of silently doing nothing.
        self.unknown_rate_warning(&source, &contract, &all)?;
        let taken: Vec<Taken> = all.into_iter().filter(Taken::changes_rate).collect();
        if taken.is_empty() {
            return Ok(());
        }
        // The adjustment that only names the units of the advance ([`super::advance_units`])
        // changes no rate.
        let existing = kept(
            existing_for(self.ctx, &self.org, TAX_ADJUSTMENT, &AnyDocRef(source_id))?,
            |d| Ok(!is_no_change(d)?),
        )?;
        if let Some(first) = existing.first() {
            self.result.skipped.push(Skipped {
                reason: format!(
                    "Розрахунок коригування {} з кодом 104 (зміна номенклатури авансу) уже складено",
                    first.number
                ),
                source_document: source_id,
                doc_id: Some(first.id),
            });
            return Ok(());
        }
        // The payments, in the order the lots were taken.
        let mut payments: Vec<Id> = Vec::new();
        for t in &taken {
            if !payments.contains(&t.recorder) {
                payments.push(t.recorder);
            }
        }
        // Another rate of the same regime takes the code 104; another regime («Без ПДВ» against a
        // rate with VAT) takes the code 103 and a new tax invoice.
        for payment in payments {
            for change in [Change::Rate, Change::Regime] {
                let parts: Vec<&Taken> = taken
                    .iter()
                    .filter(|t| t.recorder == payment && t.change() == Some(change))
                    .collect();
                if !parts.is_empty() {
                    self.rate_change_of(key, step, &source, payment, change, &parts, &rates)?;
                }
            }
        }
        // Under a contract in a foreign currency the new rows take the hryvnias of the advance (its
        // rate, п. 187.1 ПКУ, П(С)БО 21 п. 6); ДПС advises otherwise.
        if crate::invoices::documents::contract_currency(self.ctx, Some(contract))?
            != engine::fx::UAH
            && taken.iter().any(|t| t.change() == Some(Change::Rate))
        {
            self.result.warnings.put(Notice::new(VatRunNotice::RateChangeCurrencyAdvance, format!(
                "Відвантаження «{}» за договором у валюті зараховує аванс за іншою ставкою: нові рядки розрахунку коригування з кодом 104 програма рахує з гривневої суми авансу — за курсом НБУ на дату його отримання (п. 187.1 ПКУ; тимчасове рішення, правило уточнюється). ДПС у ЗІР 101.15 № 44305 радить для такого РК курс дати його складання — перевірте суми перед реєстрацією",
                self.ctx.read().repr(&source.id.to_string())?
            )));
        }
        Ok(())
    }

    /// Adds a warning for a shipment `source` that takes an advance of the opening balances whose
    /// rate is unknown ([`advance_lots::AdvanceRate::Unknown`]).
    fn unknown_rate_warning(
        &mut self,
        source: &Document,
        contract: &Id,
        taken: &[Taken],
    ) -> Result<()> {
        let mut unknown = Amount::ZERO;
        for t in taken
            .iter()
            .filter(|t| t.from == advance_lots::AdvanceRate::Unknown)
        {
            if self
                .ctx
                .document_opt(&t.recorder)?
                .is_some_and(|d| d.doc_type == OpeningBalance::CODE)
            {
                unknown += t.gross;
            }
        }
        if !unknown.is_positive() {
            return Ok(());
        }
        let read = self.ctx.read();
        let name = read
            .catalog_item_of(
                <engine::kinds::Contract as engine::typed::Kind>::CODE,
                contract,
            )?
            .name;
        self.result.warnings.put(Notice::new(VatRunNotice::OpeningAdvanceRateUnknown, format!(
            "Відвантаження «{}» зараховує аванс із вхідних залишків за договором «{name}» на {} без ставки ПДВ: якщо ставка ПН на аванс у попередній програмі інша, ніж ставка товару, потрібен розрахунок коригування (п. 192.1 ПКУ) — вкажіть «Ставку ПДВ авансу» (і реквізити ПН на аванс) в рядку «Введення залишків» і сформуйте ПН ще раз",
            read.repr(&source.id.to_string())?,
            money(unknown)
        )));
        Ok(())
    }

    /// The adjustment of the tax invoice on the advance of `payment` for the parts of its lots the
    /// shipment `source` took at other rates (`change`: the code 104, or the code 103 and a new
    /// tax invoice).
    #[expect(
        clippy::too_many_arguments,
        reason = "the step, its shipment, the payment, the change and its parts of one adjustment"
    )]
    fn rate_change_of(
        &mut self,
        key: ContractKey,
        step: &Step,
        source: &Document,
        payment: Id,
        change: Change,
        parts: &[&Taken],
        rates: &engine::vat::VatRates,
    ) -> Result<()> {
        let read = self.ctx.read();
        let what = |parts: &[&Taken]| -> String {
            let gross: Amount = parts.iter().map(|t| t.gross).sum();
            money(gross)
        };
        // The tax invoice for an advance of the opening balances was drawn up in the previous
        // program, so the adjustment names it by the number and the date in the row of «Введення
        // залишків». Without them, the adjustment is drawn up as a draft to complete.
        let opening = self
            .ctx
            .document_opt(&payment)?
            .filter(|d| d.doc_type == OpeningBalance::CODE);
        if let Some(opening) = opening {
            return self.rate_change_of_opening(key, step, source, &opening, change, parts, rates);
        }
        let mut on_advance = None;
        for d in existing_for(self.ctx, &self.org, TAX_INVOICE, &AnyDocRef(payment))? {
            if d.header.read(TaxInvoiceHeader::F.first_event)? == Some(FirstEvent::Payment) {
                on_advance = Some(d);
                break;
            }
        }
        let Some(ti) = on_advance else {
            self.result.warnings.put(Notice::new(VatRunNotice::RateChangeAdvanceInvoiceMissing, format!(
                "Відвантаження «{}» зараховує аванс «{}» на {} за іншою ставкою, ніж ставка товару, а податкової накладної на цей аванс немає: розрахунок коригування з кодом 104 не складено — спершу складіть ПН на аванс (п. 187.1 ПКУ)",
                read.repr(&source.id.to_string())?,
                read.repr(&payment.to_string())?,
                what(parts)
            )));
            return Ok(());
        };
        self.rate_change_to(
            (key, step, source),
            &ti,
            Adjusts::Program,
            change,
            parts,
            rates,
        )
    }

    /// The adjustment with the code 104 of the previous program's tax invoice on the advance of the
    /// opening balances `opening`. That invoice has one row, the advance at its rate
    /// (`crate::invoices::queries::previous::invoice_of`). While the opening balances do not give
    /// its number and date, the adjustment is a draft with a warning.
    #[expect(
        clippy::too_many_arguments,
        reason = "the step, its shipment, the opening balances, the change and its parts of one adjustment"
    )]
    fn rate_change_of_opening(
        &mut self,
        key: ContractKey,
        step: &Step,
        source: &Document,
        opening: &Document,
        change: Change,
        parts: &[&Taken],
        rates: &engine::vat::VatRates,
    ) -> Result<()> {
        let read = self.ctx.read();
        let Some(contract) = key.contract else {
            return Ok(());
        };
        let Some(advance) = previous::opening_advance(opening, &contract)? else {
            return Ok(());
        };
        // All parts of an opening lot have the one rate of its event (`Taken::changes_rate`: a
        // known rate).
        let Some(rate) = parts.iter().find_map(|t| t.from.known()) else {
            return Ok(());
        };
        let name = read
            .catalog_item_of(
                <engine::kinds::Contract as engine::typed::Kind>::CODE,
                &contract,
            )?
            .name;
        let invoice = advance.invoice.clone();
        let ti = previous::invoice_of(opening, &advance, rate, invoice.as_ref(), &name)?;
        if invoice.is_none() {
            self.result.warnings.put(Notice::new(VatRunNotice::RateChangePreviousInvoiceUnknown, format!(
                "Відвантаження «{}» зараховує аванс із вхідних залишків за договором «{name}» за іншою ставкою, ніж ставка товару: розрахунок коригування до ПН на аванс складено без її реквізитів — уточніть ПН на аванс: у РК вкажіть номер і дату податкової накладної на аванс попередньої програми та графи її рядка зі знаком «−» (або заповніть їх у рядку «Введення залишків») до надсилання РК в ЄРПН (п. 192.1 ПКУ; п. 21, 23 Порядку № 1307)",
                read.repr(&source.id.to_string())?
            )));
        }
        self.rate_change_to(
            (key, step, source),
            &ti,
            Adjusts::Previous(invoice),
            change,
            parts,
            rates,
        )
    }

    /// The adjustment with the code 104 of the tax invoice `ti` on an advance for the parts of its
    /// lots that the shipment `source` took at other rates.
    ///
    /// For another regime ([`Change::Regime`]), the adjustment that decreases the invoice takes out
    /// its rows (with the code 103 on them), and the goods shipped get a new tax invoice of their
    /// regime, dated with the shipment (none for a supply that is not an object).
    fn rate_change_to(
        &mut self,
        (key, step, source): (ContractKey, &Step, &Document),
        ti: &Document,
        adjusts: Adjusts,
        change: Change,
        parts: &[&Taken],
        rates: &engine::vat::VatRates,
    ) -> Result<()> {
        let read = self.ctx.read();
        let (r, a) = (InvoiceRow::F, AdjustmentRow::F);
        let code = match change {
            Change::Rate => RowReason::Nomenclature.code(),
            Change::Regime => RowReason::Return.code(),
        };
        let (lines, _) = groups::current_lines(&read, ti, None)?;
        // The «−» rows are the rows of the invoice at the rate of the advance taken, each within
        // its amount with VAT (for a part of a row, the VAT is computed by the rate and the volume
        // is the rest).
        let mut minus: Vec<Row> = Vec::new();
        let mut named_goods: Vec<String> = Vec::new();
        let mut froms: Vec<(VatRate, Amount)> = Vec::new();
        for t in parts {
            // A part that changes the rate is of a known rate (`Taken::changes_rate`).
            let Some(from) = t.from.known() else {
                continue;
            };
            match froms.iter_mut().find(|f| f.0 == from) {
                Some(f) => f.1 += t.gross,
                None => froms.push((from, t.gross)),
            }
        }
        // A row of the invoice has one rate, so every rate of the advance takes its own rows.
        for (from, gross) in froms {
            let mut want = gross;
            for line in &lines {
                if !want.is_positive() {
                    break;
                }
                if line.read(r.vat_rate)? != Some(from) {
                    continue;
                }
                let no = line.get_i64(groups::LINE)?;
                let (amount, vat) = (groups::row_amount(line)?, groups::row_vat(line)?);
                let part = want.min_of(amount + vat);
                if !part.is_positive() {
                    continue;
                }
                let (base, part_vat) = if part == amount + vat {
                    (amount, vat)
                } else {
                    let v = advance_lots::vat_in_gross(rates, part, from)?;
                    (part - v, v)
                };
                let mut row = Row::new();
                // A tax invoice of the previous program gets its row as the opening balances give
                // it. If they do not, it is row 1 «Попередня оплата за договором …», and the
                // warning asks the accountant to check it.
                for f in descriptive() {
                    doc_rows::copy_field(line, &mut row, f);
                }
                doc_rows::mark_taken(&mut row);
                if let Some(item) = line.read(r.item)? {
                    named_goods.push(read.repr(&item.id().to_string())?);
                }
                if let Some(l) = engine::typed::LineRef::new(no) {
                    doc_rows::set(&mut row, a.invoice_line, l);
                }
                // An adjustment with the code 104 holds the rows with their signs. One with the
                // code 103 is a decrease, so its rows hold the amounts it decreases by.
                let signed = |a: Amount| match change {
                    Change::Rate => -a,
                    Change::Regime => a,
                };
                doc_rows::set(&mut row, r.amount, NetAmount::from_amount(signed(base)));
                doc_rows::set(&mut row, r.vat, signed(part_vat));
                doc_rows::set(&mut row, r.total, GrossAmount::from_amount(signed(part)));
                doc_rows::set(
                    &mut row,
                    a.reason_code,
                    match change {
                        Change::Rate => RowReason::Nomenclature,
                        Change::Regime => RowReason::Return,
                    },
                );
                minus.push(row);
                want -= part;
            }
            if want.is_positive() {
                self.result.warnings.put(Notice::new(VatRunNotice::RateChangeAdjustmentNotDrawn, format!(
                    "ПН {} від {} на аванс не має рядків за ставкою авансу на {}: розрахунок коригування з кодом {code} до неї не складено — складіть його вручну (п. 21, 23 Порядку № 1307)",
                    ti.number,
                    ua_date(ti.date),
                    money(want)
                )));
                return Ok(());
            }
        }
        // The «+» rows are the goods shipped, for every rate of the supply: the share of the
        // shipment the advance covered, with VAT computed by the rate.
        let Some(templates) = supply_templates(self.ctx, self.ctx.app(), source)? else {
            self.result.warnings.put(Notice::new(VatRunNotice::RateChangeAdjustmentNotDrawn, format!(
                "Відвантаження «{}» не дає рядків товарів: розрахунок коригування з кодом {code} до ПН {} не складено — складіть його вручну",
                read.repr(&source.id.to_string())?,
                ti.number
            )));
            return Ok(());
        };
        let mut tos: Vec<(VatRate, Amount, Amount)> = Vec::new();
        for t in parts {
            let vat = t.vat_at_supply_rate(rates)?;
            match tos.iter_mut().find(|x| x.0 == t.to) {
                Some(x) => {
                    x.1 += t.gross;
                    x.2 += vat;
                }
                None => tos.push((t.to, t.gross, vat)),
            }
        }
        // The share of the quantity the advance covered is a share of the amounts. Under a contract
        // in a foreign currency, it is a share of the currency (428 EUR of 642: 20 уп. of 30 at
        // 900,00, the remaining 10 уп. at the rate of the shipment), not of the hryvnias at two
        // rates.
        let currency_share =
            rest_currency_share(&self.ctx.read(), key, step, source)?.map(Share::complement);
        let mut plus: Vec<Row> = Vec::new();
        for (to, gross, vat) in tos {
            let of_rate: Vec<_> = templates
                .iter()
                .filter(|t| VatRate::parse(&t.rate) == Some(to))
                .cloned()
                .collect();
            let shipped: Amount = step
                .group
                .events
                .iter()
                .filter(|e| e.kind == EventKind::Shipment && VatRate::parse(e.rate) == Some(to))
                .map(|e| e.gross)
                .sum();
            if of_rate.is_empty() || !shipped.is_positive() {
                self.result.warnings.put(Notice::new(VatRunNotice::RateChangeAdjustmentNotDrawn, format!(
                    "Відвантаження «{}» не дає рядків товарів своєї ставки: розрахунок коригування з кодом {code} до ПН {} не складено — складіть його вручну",
                    read.repr(&source.id.to_string())?,
                    ti.number
                )));
                return Ok(());
            }
            let share = match currency_share {
                Some(s) => s.value(),
                None => gross.decimal() / shipped.decimal(),
            };
            plus.extend(build_rows_share(rates, of_rate, gross, vat, Some(share))?);
        }
        if change == Change::Rate {
            for row in plus.iter_mut() {
                doc_rows::set(row, a.reason_code, RowReason::Nomenclature);
            }
        }
        let h = TaxAdjustmentHeader::F;
        let mut doc = Document::new(TAX_ADJUSTMENT, self.org, step.group.moment.date);
        match &adjusts {
            Adjusts::Program => {
                doc_rows::set(
                    &mut doc.header,
                    h.tax_invoice,
                    engine::typed::Link::new(ti.id),
                );
                doc.based_on = Some(ti.id);
            }
            Adjusts::Previous(Some(p)) => {
                doc_rows::set(&mut doc.header, h.previous_invoice_number, p.number.clone());
                doc_rows::set(&mut doc.header, h.previous_invoice_date, p.date);
            }
            // The details of the tax invoice still have to be filled in: ЄРПН rejects the
            // adjustment until then (`tax_adjustment::adjusted`).
            Adjusts::Previous(None) => {}
        }
        doc_rows::set(
            &mut doc.header,
            h.kind,
            match change {
                Change::Rate => AdjustmentKind::Nomenclature,
                Change::Regime => AdjustmentKind::Decrease,
            },
        );
        doc_rows::set(&mut doc.header, h.reason, AdjustmentReason::Nomenclature);
        if let Some(cp) = key.counterparty {
            doc_rows::set(&mut doc.header, h.counterparty, engine::typed::Ref::new(cp));
        }
        if let Some(c) = key.contract {
            doc_rows::set(&mut doc.header, h.contract, engine::typed::Ref::new(c));
        }
        doc_rows::set(
            &mut doc.header,
            h.source_document,
            engine::typed::Link::new(source.id),
        );
        doc.comment = match change {
            Change::Rate => format!(
                "Сформовано за документом {}: аванс за ПН {} від {} зараховано в оплату товару за іншою ставкою ПДВ (код причини 104, п. 21, 23 Порядку № 1307)",
                read.repr(&source.id.to_string())?,
                ti.number,
                ua_date(ti.date)
            ),
            Change::Regime => format!(
                "Сформовано за документом {}: аванс за ПН {} від {} зараховано в оплату постачання в іншому режимі оподаткування — зараховану частину виведено з ПН (код причини 103), на постачання складено нову ПН (п. 201.5 ПКУ, п. 17, 21, 23 Порядку № 1307)",
                read.repr(&source.id.to_string())?,
                ti.number,
                ua_date(ti.date)
            ),
        };
        let invoice = match change {
            Change::Rate => {
                let mut rows = minus;
                rows.extend(plus);
                *doc.rows_mut(ROWS) = rows;
                None
            }
            Change::Regime => {
                *doc.rows_mut(ROWS) = minus;
                // A supply that is not an object has no tax invoice (ст. 196 ПКУ).
                (!plus.is_empty()).then(|| self.regime_invoice(key, step, source, plus))
            }
        };
        // ЗІР 101.16 № 42981 (позиція ДПС, допоміжне джерело): if a tax invoice on an advance
        // already named the goods but at a wrong rate, that is an error of the invoice. ДПС advises
        // an adjustment with the code 103 down to zero and a new tax invoice dated with the
        // advance.
        if change == Change::Rate && !named_goods.is_empty() {
            named_goods.dedup();
            self.result.warnings.put(Notice::new(VatRunNotice::AdvanceInvoiceNamesOtherRate, format!(
                "ПН {} від {} на аванс уже називає товар ({}) за іншою ставкою, ніж ставка відвантаження: програма склала розрахунок коригування з кодом 104 (зміна номенклатури). Якщо ставку в ПН на аванс зазначено помилково, ДПС радить інше — розрахунок коригування з кодом 103, що виводить ПН у нуль, і нову ПН датою авансу з правильною ставкою (ЗІР 101.16 № 42981)",
                ti.number,
                ua_date(ti.date),
                named_goods.join(", ")
            )));
        }
        self.save(doc)?;
        match invoice {
            Some(doc) => self.save(doc?),
            None => Ok(()),
        }
    }

    /// The new tax invoice of the goods shipped in another regime than the advance they take:
    /// the rows of the supply covered by the advance, dated with the shipment.
    fn regime_invoice(
        &self,
        key: ContractKey,
        step: &Step,
        source: &Document,
        rows: Vec<Row>,
    ) -> Result<Document> {
        let read = self.ctx.read();
        let h = TaxInvoiceHeader::F;
        let mut doc = Document::new(TAX_INVOICE, self.org, step.group.moment.date);
        if let Some(cp) = key.counterparty {
            doc_rows::set(&mut doc.header, h.counterparty, engine::typed::Ref::new(cp));
        }
        if let Some(c) = key.contract {
            doc_rows::set(&mut doc.header, h.contract, engine::typed::Ref::new(c));
        }
        doc_rows::set(&mut doc.header, h.first_event, FirstEvent::Shipment);
        if let Some(rt) = reason_type_for(&read, key.counterparty, doc.date)? {
            doc_rows::set_taken(&mut doc.header, h.reason_type, rt);
        }
        doc_rows::set(
            &mut doc.header,
            h.source_document,
            engine::typed::Link::new(source.id),
        );
        doc.based_on = Some(source.id);
        doc.comment = format!(
            "Постачання за документом {} в іншому режимі оподаткування, ніж аванс, який його оплатив: ПН на зараховану частину (п. 201.5 ПКУ, п. 17 Порядку № 1307)",
            read.repr(&source.id.to_string())?
        );
        *doc.rows_mut(ROWS) = rows;
        Ok(doc)
    }
}

/// The tax invoice that an adjustment with the code 104 adjusts: one of the program, or one of the
/// previous program, identified by its number and date (`None` while the opening balances do not
/// give them).
enum Adjusts {
    Program,
    Previous(Option<crate::invoices::documents::tax_adjustment::PreviousInvoice>),
}

/// Under a contract in a foreign currency, the share of the shipment `source` (in the currency of
/// its contract) that the advance did not cover: the hryvnias of the uncovered rest at the rate of
/// the shipment (п. 187.1 ПКУ; П(С)БО 21 п. 5) divided by the total in the currency (214 EUR of
/// 642: 9 844,00 / (46,00 × 642)). `None` for a hryvnia contract. The quantities of the tax invoice
/// on the rest and of the new rows of the advance's adjustment follow this share, not the hryvnias
/// at two rates.
pub(super) fn rest_currency_share(
    ctx: &dyn engine::BoundedReads,
    key: ContractKey,
    step: &Step,
    source: &Document,
) -> Result<Option<Share>> {
    let currency = crate::invoices::documents::contract_currency(ctx, key.contract)?;
    if currency == engine::fx::UAH {
        return Ok(None);
    }
    let total = engine::vat::supply::SupplyTotalsView::of(source)?.total;
    let rest = step.delta().max_of(Amount::ZERO);
    if !total.is_positive() || rest.is_zero() {
        return Ok(Some(Share::ZERO));
    }
    let date = step.group.moment.date;
    let Some(rate) = engine::fx::rate_on(ctx, &currency, date)? else {
        return Err(Error::validation(format!(
            "Немає курсу НБУ {currency} на {}: кількість товару податкової накладної за валютним договором не визначити",
            ua_date(date)
        )));
    };
    Share::new(rest.decimal() / (rate.rate.decimal() * total.decimal()))
        .map(Some)
        .map_err(|e| Error::internal(e.to_string()))
}
