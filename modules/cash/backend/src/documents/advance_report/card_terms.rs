//! The card terms of the report of a trip paid with a payment card. Before 01.04.2023 the report of
//! a trip in which the person received cash with a payment card is filed, and its excess returned,
//! «до закінчення третього банківського дня після завершення відрядження» (ПКУ пп. 170.9.3 «а» в
//! ред. Закону № 71-VIII, норма [`REPORT_CARD_CASH_BANKING_DAYS`]). For a trip paid with a card
//! without cash, the employer «може його продовжити до 20 банківських днів» (пп. 170.9.3 «б», норма
//! [`REPORT_CARD_EXTENSION_MAX_BANKING_DAYS`]). Without the extension, the report of a trip whose
//! every expense was paid with a card without cash is filed within 10 banking days (the same
//! пп. «б»: «строк подання … звіту … не перевищує 10 банківських днів», норма
//! [`REPORT_CARD_PAYMENT_BANKING_DAYS`]). Since 01.04.2023 (Закон № 2888-IX) none of these norms
//! has a version: the two fields of the report (`cashFromCard`, `deadlineExtendedDays`) are hidden
//! and cleared for a trip ended on or after that day, and the term is the general one of the rule
//! `cash.accountable_overdue_is_income`.

use engine::norms::{NormOn, NormSource, gather};
use engine::prelude::*;
use engine::typed::TypedRow;
use kernel::WorkingDays;

use super::model::AdvanceReportHeader;
use super::model::ExpenseLine;
use crate::setup::norms::{
    REPORT_CARD_CASH_BANKING_DAYS, REPORT_CARD_EXTENSION_MAX_BANKING_DAYS,
    REPORT_CARD_PAYMENT_BANKING_DAYS,
};

/// Whether the card terms apply to the report: a trip with its end, ended on a day the norm of
/// пп. 170.9.3 «а» has a version.
pub fn in_force<C: engine::BoundedReads + ?Sized>(ctx: &C, doc: &Document) -> Result<bool> {
    match doc.header.read(AdvanceReportHeader::F.trip_to)? {
        Some(end) => Ok(REPORT_CARD_CASH_BANKING_DAYS.on(ctx, end)?.is_some()),
        None => Ok(false),
    }
}

/// The card terms of a trip report as the report records them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CardTerms {
    /// The cash of the trip was received with a payment card (пп. 170.9.3 «а»).
    pub cash_from_card: bool,
    /// The employer extended the term up to this many banking days (пп. 170.9.3 «б»).
    pub extended: Option<WorkingDays>,
    /// Every expense of the report was paid with a card without cash (each row «Оплачено карткою»;
    /// a report without rows does not count): пп. 170.9.3 «б». A report with an expense paid in
    /// cash keeps the general term, the stricter one, because the report has a single deadline.
    pub all_by_card: bool,
}

impl CardTerms {
    /// The card terms of the report.
    pub fn of(doc: &Document) -> Result<CardTerms> {
        let h = AdvanceReportHeader::F;
        let rows = doc.rows(super::TABLE);
        let mut all_by_card = !rows.is_empty();
        for row in rows {
            all_by_card &= row.read(ExpenseLine::F.by_card)? == Some(true);
        }
        Ok(CardTerms {
            cash_from_card: doc.header.read(h.cash_from_card)? == Some(true),
            extended: doc.header.read(h.deadline_extended_days)?,
            all_by_card,
        })
    }

    /// The report term in banking days for a trip that ends on `end`: the extended term (within the
    /// norm of пп. 170.9.3 «б»), otherwise 3 days for cash received with a card (пп. 170.9.3 «а»),
    /// otherwise 10 days when every expense was paid with a card without cash (пп. 170.9.3 «б»);
    /// `None` means no card term (the general term applies). The card term norms are «не діє»
    /// outside the span of their law: a term not in force on `end` is not a gap, and the next term
    /// applies (the check still reads them).
    pub fn banking_days<S: NormSource + ?Sized>(
        self,
        src: &S,
        end: Date,
    ) -> Result<NormOn<Option<u32>>> {
        gather(src, end, |g| {
            // The card terms are «не діє» outside the span of their law: a term not in force on
            // `end` gives way to the next one, and finally to the general term.
            if let Some(days) = self.extended
                && let Ok(days) = u32::try_from(days.get())
                && days > 0
                && let Some(max) = g.maybe(REPORT_CARD_EXTENSION_MAX_BANKING_DAYS)?
            {
                return Ok(Some(days.min(max)));
            }
            if self.cash_from_card
                && let Some(days) = g.maybe(REPORT_CARD_CASH_BANKING_DAYS)?
            {
                return Ok(Some(days));
            }
            if self.all_by_card
                && let Some(days) = g.maybe(REPORT_CARD_PAYMENT_BANKING_DAYS)?
            {
                return Ok(Some(days));
            }
            Ok(None)
        })
    }
}

/// Clears the card terms of a report they do not apply to (a trip ended on or after
/// 01.04.2023, or no trip end): the fields are hidden there ([`hide`]).
pub fn clear_unused<C: engine::BoundedReads + ?Sized>(ctx: &C, doc: &mut Document) -> Result<()> {
    if !in_force(ctx, doc)? {
        let h = AdvanceReportHeader::F;
        doc.header.unset(h.cash_from_card);
        doc.header.unset(h.deadline_extended_days);
    }
    Ok(())
}

/// Hides the card terms of a report they do not apply to.
pub fn hide<C: engine::BoundedReads + ?Sized>(
    ctx: &C,
    doc: &Document,
    out: &mut DocView,
) -> Result<()> {
    if !in_force(ctx, doc)? {
        let h = AdvanceReportHeader::F;
        for f in [h.cash_from_card.name(), h.deadline_extended_days.name()] {
            out.state(f, engine::field_states::FieldState::hidden());
        }
    }
    Ok(())
}

/// Checks the extended term: it must be within the norm of пп. 170.9.3 «б» on the end of the trip,
/// and it is allowed only for a trip paid with a card without cash (a row marked «Оплачено
/// карткою»).
pub fn check<C: engine::BoundedReads + ?Sized>(
    ctx: &C,
    doc: &Document,
    paid_by_card: bool,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let h = AdvanceReportHeader::F;
    let (Some(days), Some(end)) = (
        doc.header.read(h.deadline_extended_days)?,
        doc.header.read(h.trip_to)?,
    ) else {
        return Ok(());
    };
    let Some(max) = REPORT_CARD_EXTENSION_MAX_BANKING_DAYS.on(ctx, end)? else {
        return Ok(());
    };
    let within = u32::try_from(days.get()).is_ok_and(|d| d > 0 && d <= max);
    if !within {
        errors.push(FieldError::new(
            h.deadline_extended_days.name(),
            format!(
                "Продовжити строк можна не більше ніж до {max} банківських днів (пп. 170.9.3 «б» ПКУ в ред. до 01.04.2023)"
            ),
        ));
    } else if !paid_by_card {
        errors.push(FieldError::new(
            h.deadline_extended_days.name(),
            "Продовжити строк можна лише за безготівкових розрахунків платіжною карткою: позначте «Оплачено карткою» в рядках витрат (пп. 170.9.3 «б» ПКУ в ред. до 01.04.2023)",
        ));
    }
    Ok(())
}
