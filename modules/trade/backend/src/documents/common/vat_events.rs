//! The VAT events of a trade document, accumulated per rate and written as movements of the
//! core register `vat_events` (`engine::vat::VatEvent`).

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::vat::attrs::VatEventAttrs;
use engine::vat::{VAT_EVENT_NOT_OBJECT, VAT_NOT_OBJECT, VatEvent};

use super::Deal;

/// Accumulates VAT events per rate: the base and the VAT in UAH.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VatEvents {
    by_rate: BTreeMap<String, (Amount, Amount)>,
}

impl VatEvents {
    /// Adds the base (без ПДВ) and the VAT of a row in UAH. The base is passed explicitly, not as
    /// «the total less the VAT»: for a foreign-currency row the debt at the rate and the base + VAT
    /// differ by kopecks, and the event (and with it the tax invoice, графа 10) carries the base.
    pub fn add(&mut self, rate: &str, base_uah: Amount, vat_uah: Amount) {
        let e = self
            .by_rate
            .entry(rate.to_string())
            .or_insert((Amount::ZERO, Amount::ZERO));
        e.0 += base_uah;
        e.1 += vat_uah;
    }

    /// The rates that [`Self::emit_with`] books an event for, as `(rate, base, VAT)`; a rate with
    /// nothing is skipped.
    fn booked(&self) -> impl Iterator<Item = (&str, Amount, Amount)> {
        self.by_rate
            .iter()
            .filter(|(_, (base, vat))| !((*base + *vat).is_zero() && vat.is_zero()))
            .map(|(rate, (base, vat))| (rate.as_str(), *base, *vat))
    }

    /// The base and VAT in hryvnias of the supply events that [`Self::emit_with`] books (a rate «Не
    /// є об'єктом оподаткування» books `NOT_OBJECT`, not the supply): the «База, грн» and «ПДВ,
    /// грн» of a document in the currency of its contract (`super::put_uah_vat`). `None` if it
    /// books none.
    pub fn supply_totals(&self) -> Option<(Amount, Amount)> {
        let mut out: Option<(Amount, Amount)> = None;
        for (rate, base, vat) in self.booked() {
            if rate == VAT_NOT_OBJECT {
                continue;
            }
            let (b, v) = out.get_or_insert((Amount::ZERO, Amount::ZERO));
            *b += base;
            *v += vat;
        }
        out
    }

    /// Adds the events of `other` to these, by rate.
    pub fn merged(mut self, other: &VatEvents) -> VatEvents {
        for (rate, (base, vat)) in &other.by_rate {
            self.add(rate, *base, *vat);
        }
        self
    }

    /// Writes one `vat_events` movement per rate (positive amounts; the event kind is a
    /// dimension). `attrs.vatRate` keeps the rate code to tell `0` from `exempt`.
    pub fn emit(
        self,
        rates: &engine::vat::VatRates,
        set: &mut MovementSet,
        deal: &Deal,
        direction: &str,
        event: &str,
        doc_type: &str,
    ) -> Result<()> {
        self.emit_with(
            rates,
            set,
            deal,
            direction,
            event,
            doc_type,
            VatEventAttrs::default(),
        )
    }

    /// [`VatEvents::emit`] with further attributes on every movement (`vatRate` and `docType` are
    /// added when `extra` has none). A row rate that is not a code gives error 1008.
    #[expect(
        clippy::too_many_arguments,
        reason = "the rates of VAT of the date joined the inputs of the movement; a builder is a separate refactor"
    )]
    pub fn emit_with(
        self,
        rates: &engine::vat::VatRates,
        set: &mut MovementSet,
        deal: &Deal,
        direction: &str,
        event: &str,
        doc_type: &str,
        extra: VatEventAttrs,
    ) -> Result<()> {
        for (rate, base, vat) in self.booked() {
            let total = base + vat;
            // A supply that is not an object of VAT (ст. 196, пп. «б» п. 185.1 ПКУ) is not a first
            // event (п. 187.1 ПКУ) and needs no tax invoice (п. 201.1 ПКУ). It is written as the
            // event `NOT_OBJECT` (a return or a decrease is written as its expense), which only
            // line 5 of the VAT return reads.
            let not_object = rate == VAT_NOT_OBJECT;
            let sign = if not_object && event == "RETURN" {
                -1
            } else {
                1
            };
            let event = if not_object {
                VAT_EVENT_NOT_OBJECT
            } else {
                event
            };
            let mut attrs = extra.clone();
            if attrs.vat_rate.is_none() {
                attrs.vat_rate = VatEventAttrs::rate_of(rate)?;
            }
            attrs.doc_type.get_or_insert_with(|| doc_type.to_string());
            set.movement(
                VatEvent::new(direction, event)
                    .sign(sign)
                    .party(deal.counterparty, deal.contract)
                    .amounts(total, vat)
                    .rate(rates, rate)
                    .attrs(attrs)
                    .movement(),
            );
        }
        Ok(())
    }
}
