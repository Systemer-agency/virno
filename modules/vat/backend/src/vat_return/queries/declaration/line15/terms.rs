//! The term of registration of an adjustment to the supplier's tax invoices a decrease of line 15
//! corrects (п. 192.1 абз. 2 ПКУ), for the notes of the return, the closing control and the warnings
//! of a refund and a return.

use engine::prelude::*;

use super::{Decrease, ReturnCredit, Share, outstanding, return_credit, shares, supplier_label};
use crate::invoices::queries::first_event::ContractKey;

/// A supplier's tax invoice a decrease of line 15 corrects, with the term of registration of an
/// adjustment to it: «Розрахунок коригування до податкової накладної не може бути зареєстрований
/// в Єдиному реєстрі податкових накладних пізніше 1095 календарних днів з дати складання
/// податкової накладної» (п. 192.1 абз. 2 ПКУ; the term — the parameter
/// `vat_registration_max_days` on the date of the invoice,
/// [`DeadlineRules::final_registration_day`](crate::domain::rules::DeadlineRules::final_registration_day)).
///
/// The norm forbids the registration only; the duty of the buyer to reduce the credit (пп. «б»
/// пп. 192.1.1 ПКУ) has no term, so line 15 stays as it is: a return of goods —
/// тимчасово (the tax authority reads it as a supply of the buyer with his own tax invoice,
/// ЗІР 101.15 № 44888, № 40043); a refund of a prepayment — the policy option
/// `vat.refundPastAdjustmentTerm`: by default the liabilities by the mechanism of п. 198.5 ПКУ (ЗІР
/// 101.15 № 41571; [`SelfInvoiced`](super::SelfInvoiced), [`Self::self_invoice`]), or line 15 by the norm (Порядок № 21
/// розд. V п. 4 пп. 4). The program says so in the warning of the refund, the notes of the return
/// and the closing control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceTerm {
    /// The registration of the supplier's tax invoice.
    pub registration: Id,
    /// The supplier's number of the tax invoice.
    pub number: String,
    /// The day the supplier drew it up.
    pub drawn: Date,
    /// The last day an adjustment to it can be registered.
    pub last_day: Date,
    /// The term (1095 days); `None`: no limit on the date of the tax invoice (before 2017).
    pub max_days: Option<kernel::Days>,
    /// The day of the (latest) return or refund that corrects it.
    pub returned_on: Date,
    /// The ordinary deadline of registration of an adjustment drawn up on the day of the return
    /// (п. 201.10 ПКУ; п. 89 підрозд. 2 розд. XX).
    pub ordinary_deadline: Date,
    /// What corrects it: of several decreases — a return of goods if there is one, else a
    /// decrease of the price (the positions of the tax authority differ).
    pub what: Decrease,
    /// The refund past the term is compensated by the liabilities by the mechanism of п. 198.5
    /// ПКУ, not by line 15 (`SELF_INVOICE`).
    pub self_invoice: bool,
}

impl InvoiceTerm {
    /// A refund of a prepayment compensated by the liabilities of п. 198.5 ПКУ, not by line 15.
    pub fn compensated(&self) -> bool {
        self.what == Decrease::Refund && self.self_invoice
    }

    /// The return or the refund came after the last day of registration of an adjustment: the
    /// adjustment can never be registered.
    pub fn late(&self) -> bool {
        self.returned_on > self.last_day
    }

    /// The return came within the term, but the ordinary deadline of the adjustment is past its
    /// last day: the adjustment must be registered by that day.
    pub fn short(&self) -> bool {
        !self.late() && self.last_day < self.ordinary_deadline
    }

    /// The term as the text of a warning: the number of days (a warning on the term is given only
    /// when the term exists — [`Self::late`] is false without it).
    pub fn max_days_text(&self) -> String {
        self.max_days.map_or_else(
            || "без граничного строку".to_string(),
            |d| d.get().to_string(),
        )
    }

    /// «ПН № 7 від 02.10.2023».
    pub fn label(&self) -> String {
        format!(
            "ПН № {} від {}",
            self.number,
            crate::model::rates::ua_date(self.drawn)
        )
    }

    /// The warning on a return or a refund after the term ([`Self::late`]).
    pub fn late_warning(&self) -> String {
        if self.compensated() {
            // The default — «рядок 4.1; ПН за п. 198.5; тип причини 13; попередження із посиланням
            // на позицію ДПС».
            format!(
                "{} складена понад {} днів тому: розрахунок коригування до неї вже не зареєструвати (п. 192.1 ПКУ). За позицією ДПС (ЗІР 101.15 № 41571) покупець нараховує податкові зобов'язання за механізмом п. 198.5 ПКУ й реєструє податкову накладну: «Сформувати ПН» складає зведену ПН «на себе» з типом причини 13 останнім днем місяця повернення, рядок 4.1 декларації. Порядок № 21 (розд. V п. 4 пп. 4) називає для цього випадку рядок 15 — його можна вибрати в обліковій політиці («Повернення передоплати за ПН, складеною понад 1095 днів тому»)",
                self.label(),
                self.max_days_text()
            )
        } else if self.what == Decrease::Refund {
            // Line 15 is the enterprise's choice, with the position of the ДПС and the possible
            // fine.
            format!(
                "{} складена понад {} днів тому: розрахунок коригування до неї вже не зареєструвати (п. 192.1 ПКУ). Програма зменшує кредит рядком 15 (Порядок № 21, розд. V п. 4 пп. 4). ДПС радить інше: зобов'язання й податкова накладна за механізмом п. 198.5 ПКУ (ЗІР 101.15 № 41571). Якщо перевірка читатиме так само, штраф за незареєстровану накладну — 5 % обсягу без ПДВ, не більше 3 400 грн (абз. 4 п. 120-1.2 ПКУ), у найгіршому разі 50 % суми ПДВ (абз. 1)",
                self.label(),
                self.max_days_text()
            )
        } else if self.what == Decrease::Price {
            format!(
                "{} складена понад {} днів тому: розрахунок коригування до неї вже не зареєструвати (п. 192.1 ПКУ). Податковий кредит за зниженням ціни програма зменшує рядком 15 (пп. «б» пп. 192.1.1 ПКУ; норму ще звіряємо)",
                self.label(),
                self.max_days_text()
            )
        } else {
            format!(
                "{} складена понад {} днів тому: розрахунок коригування до неї вже не зареєструвати (п. 192.1 ПКУ). ДПС вважає таке повернення постачанням покупця — потрібна податкова накладна на постачальника (ЗІР 101.15 № 44888); без неї можливий штраф 50 % суми ПДВ (п. 120-1.2 ПКУ). Програма зменшує кредит рядком 15",
                self.label(),
                self.max_days_text()
            )
        }
    }

    /// The warning on a return of goods after the term under the option of the buyer's supply (a
    /// provisional decision; [`crate::queries::buyer_supply`]).
    pub fn supply_warning(&self) -> String {
        format!(
            "{} складена понад {} днів тому: розрахунок коригування до неї вже не зареєструвати (п. 192.1 ПКУ). ДПС вважає таке повернення постачанням покупця — потрібна податкова накладна на постачальника (ЗІР 101.15 № 44888): програма складає ПН покупця («Сформувати ПН»), ПДВ — Дт 631 Кт 641 і рядок 1.1 декларації, податковий кредит не коригує. Рядком 15 — за опцією облікової політики «Повернення постачальнику за ПН, складеною понад 1095 днів тому»",
            self.label(),
            self.max_days_text()
        )
    }

    /// The warning on a return within the term whose adjustment has less time than usual
    /// ([`Self::short`]).
    pub fn short_warning(&self) -> String {
        format!(
            "РК до {} можна зареєструвати лише до {}",
            self.label(),
            crate::model::rates::ua_date(self.last_day)
        )
    }

    /// The remark of the declaration next to line 15 on a late invoice.
    pub fn note(&self, supplier: &str) -> String {
        format!(
            "{} ({supplier}, {} {}, останній день реєстрації РК — {}): {}",
            if self.compensated() {
                "Рядок 4.1"
            } else {
                "Рядок 15"
            },
            if self.what == Decrease::Price {
                "зниження ціни"
            } else {
                "повернення"
            },
            crate::model::rates::ua_date(self.returned_on),
            crate::model::rates::ua_date(self.last_day),
            self.late_warning()
        )
    }
}

/// The supplier's tax invoices the decrease of line 15 `r` corrects ([`shares`]) with their term
/// of registration of an adjustment ([`InvoiceTerm`]), in the order of the shares.
pub fn invoice_terms(
    ctx: &dyn PostingReads,
    org: &Id,
    r: &ReturnCredit,
    through: Date,
) -> Result<Vec<InvoiceTerm>> {
    terms_of(ctx, &shares(ctx, org, r, through)?)
}

/// The terms of the invoices of the shares of a decrease ([`invoice_terms`]).
fn terms_of(ctx: &dyn PostingReads, shares: &[Share]) -> Result<Vec<InvoiceTerm>> {
    use crate::domain::rules::DeadlineRules;
    use crate::invoices::documents::incoming_tax_invoice::{IncomingTaxInvoiceHeader, drawn_on};
    use engine::typed::TypedRow;
    let mut out: Vec<InvoiceTerm> = Vec::new();
    for s in shares {
        let Some(id) = s.invoice else {
            continue;
        };
        if let Some(t) = out.iter_mut().find(|t| t.registration == id) {
            if s.on > t.returned_on {
                t.returned_on = s.on;
                t.ordinary_deadline = DeadlineRules::load(ctx, s.on)?.deadline(s.on);
            }
            t.what = match (t.what, s.what) {
                (Decrease::Return, _) | (_, Decrease::Return) => Decrease::Return,
                (Decrease::Price, _) | (_, Decrease::Price) => Decrease::Price,
                (Decrease::Refund, Decrease::Refund) => Decrease::Refund,
            };
            t.self_invoice &= s.self_invoice;
            continue;
        }
        let Some(doc) = ctx.document_opt(&id)? else {
            continue;
        };
        let drawn = drawn_on(&doc)?;
        let rules = DeadlineRules::load(ctx, drawn)?;
        out.push(InvoiceTerm {
            registration: id,
            // A posted registration has the number (a required field of the structure); the label
            // of a draft read here is only a text.
            number: doc
                .header
                .read(IncomingTaxInvoiceHeader::F.supplier_number)?
                // saturate: an invoice without the supplier's number shows blank
                .unwrap_or_default(),
            drawn,
            last_day: rules.final_registration_day(drawn),
            max_days: rules.max_days,
            returned_on: s.on,
            ordinary_deadline: DeadlineRules::load(ctx, s.on)?.deadline(s.on),
            what: s.what,
            self_invoice: s.self_invoice,
        });
    }
    Ok(out)
}

/// The remarks of the declaration of `period` on the tax invoices of line 15 whose adjustment
/// could no longer be registered on the day of the return ([`InvoiceTerm::note`]).
pub fn late_invoice_notes(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<Vec<engine::notice::Notice>> {
    let mut out = Vec::new();
    for r in return_credit(ctx, org, period)? {
        if !r.full_gross().is_positive() {
            continue;
        }
        let late: Vec<InvoiceTerm> = invoice_terms(ctx, org, &r, period.last_day())?
            .into_iter()
            .filter(InvoiceTerm::late)
            .collect();
        if late.is_empty() {
            continue;
        }
        let supplier = supplier_label(ctx, r.key)?;
        // The late term of the adjustment of a supplier's tax invoice: the notice of the return and
        // of the purchase return are one (`crate::ports::tax_invoices`).
        out.extend(late.iter().map(|t| {
            engine::notice::Notice::new(
                crate::rules::VatNotice::SupplierInvoiceAdjustmentTerm,
                t.note(&supplier),
            )
        }));
    }
    Ok(out)
}

/// The tax invoices whose adjustment the decreases of line 15 of a contract still wait for at the
/// end of `period` ([`outstanding`]), and whether a part of them has no tax invoice left at all.
pub fn outstanding_terms(
    ctx: &ReadCtx<'_>,
    org: &Id,
    key: ContractKey,
    period: Period,
) -> Result<(Vec<InvoiceTerm>, bool)> {
    let mut terms: Vec<InvoiceTerm> = Vec::new();
    let mut without_invoice = false;
    for (p, _) in outstanding(ctx, org, key, period)? {
        let Some(r) = return_credit(ctx, org, p)?
            .into_iter()
            .find(|r| r.key == key)
        else {
            continue;
        };
        let of_line = shares(ctx, org, &r, p.last_day())?;
        without_invoice |= of_line.iter().any(|s| s.invoice.is_none());
        for t in terms_of(ctx, &of_line)? {
            if !terms.iter().any(|x| x.registration == t.registration) {
                terms.push(t);
            }
        }
    }
    Ok((terms, without_invoice))
}
