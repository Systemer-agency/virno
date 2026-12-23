//! Drafts of «Сформувати ПН» that the first event no longer covers. Once a sale entered back-dated
//! has settled the money, a draft left on the advance is dated on a day that is not a first event
//! (ПКУ п. 187.1, 201.1). The run marks its own stale drafts for deletion before it draws up new
//! ones (a mark, never a deletion), and warns about a draft that the first event covers only in
//! part.

use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::TypedRow;

use super::Generator;

use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::tax_invoice::{TaxInvoiceHeader, has_event_document};
use crate::invoices::queries::first_event::{self, ContractKey, Direction};
use crate::model::codes::FirstEvent;
use crate::model::rates::{money, ua_date};
use crate::rules::VatRunNotice;

impl Generator<'_, '_> {
    /// Marks for deletion the period's tax invoice drafts that were drawn up from a first-event
    /// document (`sourceDocument`) and whose amount the rises of the contract's first event through
    /// their date no longer cover at all; warns about a draft covered in part.
    pub(super) fn stale_drafts(&mut self, period: Period) -> Result<()> {
        let heads = self.ctx.all_document_heads(&DocFilter {
            org: Some(self.org),
            types: Some(vec![TAX_INVOICE.into()]),
            from: Some(period.first_day()),
            to: Some(period.last_day()),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        for head in heads {
            if head.status == DocStatus::Posted {
                continue;
            }
            let doc = self.ctx.document(&head.id)?;
            let basis = doc.header.read(TaxInvoiceHeader::F.first_event)?;
            if !has_event_document(&doc)
                || !matches!(basis, Some(FirstEvent::Shipment | FirstEvent::Payment))
            {
                continue;
            }
            // Sums the rise of the first event that the draft's own first-event document gives
            // through the date of the draft (ПКУ п. 187.1). A payment that a back-dated sale turned
            // into the settlement of a debt gives none.
            let h = TaxInvoiceHeader::F;
            let Some(source) = doc.header.read(h.source_document)?.map(|l| l.id()) else {
                continue;
            };
            let key = ContractKey {
                counterparty: doc.header.read(h.counterparty)?.map(|c| c.id()),
                contract: doc.header.read(h.contract)?.map(|c| c.id()),
            };
            let events = first_event::load(
                &self.ctx.read(),
                &self.org,
                Direction::Out,
                MomentBound::end_of_day(doc.date),
                Some(key),
            )?
            .remove(&key);
            let steps = match events {
                Some(events) => first_event::walk(events),
                None => Vec::new(),
            };
            let rise: Amount = steps
                .iter()
                .filter(|s| s.group.recorder == source)
                .map(|s| s.delta().max_of(Amount::ZERO))
                .sum();
            let own = super::lookup::total_of(&doc)?;
            if rise.is_zero() {
                self.ctx.mark_document_deleted(&doc.id, true)?;
                self.result.warnings.put(Notice::new(VatRunNotice::StaleDraftMarked, format!(
                    "Чернетку ПН {} від {} на {} позначено на вилучення: документ «{}» уже не є першою подією за договором (імовірно, аванс погасило відвантаження, введене заднім числом); ПН складається лише на дату першої події (п. 187.1, 201.1 ПКУ)",
                    doc.number,
                    ua_date(doc.date),
                    money(own),
                    self.ctx.repr(&source.to_string())?
                )));
            } else if rise < own {
                self.result.warnings.put(Notice::new(VatRunNotice::StaleDraftAboveFirstEvent, format!(
                    "Чернетка ПН {} від {} на {} перевищує першу подію свого документа на цю дату ({}): перевірте її суму перед проведенням (п. 187.1, 201.1 ПКУ)",
                    doc.number,
                    ua_date(doc.date),
                    money(own),
                    money(rise)
                )));
            }
        }
        Ok(())
    }
}
