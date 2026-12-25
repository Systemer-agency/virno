//! The state of a supplier's tax invoice in ЄРПН. Only an invoice registered there gives the tax
//! credit (п. 198.6, 201.10 ПКУ), so an invoice still waiting for the registration is posted without
//! movements: its VAT stays on 644, it is not in the return, and the closing step `vat.control`
//! follows the terms ([`waiting`]).

use engine::meta::derived::{DeriveScope, blank};
use engine::prelude::*;
use engine::typed::{FieldEnum, TypedRow};

use super::{H, INCOMING, drawn_on, final_credit_day, source_of};
use crate::domain::rules::DeadlineRules;
use crate::invoices::documents::rows::InvoiceTotals;
use crate::model::rates::{money, ua_date};

/// The state of a supplier's tax invoice in ЄРПН («Стан в ЄРПН»). It goes with the date of the
/// registration: a registered invoice has one, and an invoice in another state has none.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegistrationState {
    #[value(code = "NOT_REGISTERED", label = "Не зареєстровано")]
    NotRegistered,
    #[value(code = "REGISTERED", label = "Зареєстровано")]
    Registered,
    /// The registration is suspended (п. 201.16 ПКУ): the term of the credit does not run.
    #[value(code = "SUSPENDED", label = "Реєстрацію зупинено")]
    Suspended,
    /// The commission refused the registration. The supplier may appeal, so the VAT stays on 644.
    #[value(code = "REFUSED", label = "У реєстрації відмовлено")]
    Refused,
}

/// The state of `doc`. A document of chekchek 0.23.0 has no state: the program gave every one of
/// them a date of the registration, so it is registered.
pub fn state_of(doc: &Document) -> Result<RegistrationState> {
    Ok(match doc.header.read(H.registration_state)? {
        Some(state) => state,
        None => RegistrationState::Registered,
    })
}

/// Whether `doc` is a supplier's tax invoice not registered in ЄРПН yet, which gives no credit.
pub fn awaits(doc: &Document) -> Result<bool> {
    Ok(doc.doc_type == INCOMING && state_of(doc)? != RegistrationState::Registered)
}

/// The rule of the state of a form: a date of the registration means «Зареєстровано», no date
/// means «Не зареєстровано». A stored document without either (before the field appeared) stays
/// registered, and the check of the document asks for its date, so its credit is not lost silently.
pub(crate) fn derive_state(
    ctx: &dyn engine::BoundedReads,
    s: &DeriveScope<'_>,
) -> Result<Option<Value>> {
    let dated = |header: &Row| -> Result<bool> { Ok(header.read(H.registration_date)?.is_some()) };
    let state = if dated(s.header)? {
        RegistrationState::Registered
    } else {
        let stored = match s.id {
            Some(id) => ctx.document_opt(&id)?,
            None => None,
        };
        let before_the_field = match stored {
            Some(d) => {
                d.is_posted()
                    && !dated(&d.header)?
                    && d.header.read(H.registration_state)?.is_none()
            }
            None => false,
        };
        if before_the_field {
            RegistrationState::Registered
        } else {
            RegistrationState::NotRegistered
        }
    };
    Ok(Some(engine::typed::FieldValue::write_value(&state)))
}

/// Keeps the state and the date together while the accountant edits the form: an entered date gives
/// the state back to its rule («Зареєстровано»), and another chosen state clears the date.
pub(super) fn follow(doc: &mut Document, changed: &[String]) -> Result<()> {
    let (date, state) = (H.registration_date.name(), H.registration_state.name());
    if changed.iter().any(|c| c == date) {
        if doc.header.get(date).is_some_and(|v| !blank(v)) {
            engine::meta::derived::set_manual(&mut doc.header, state, false);
            doc.header.remove(state);
        }
    } else if changed.iter().any(|c| c == state)
        && doc
            .header
            .read(H.registration_state)?
            .is_some_and(|s| s != RegistrationState::Registered)
    {
        doc.header.remove(date);
    }
    Ok(())
}

/// Removes the registration of a copied invoice, so its state is derived anew.
pub(super) fn clear(doc: &mut Document) {
    let state = H.registration_state.name();
    engine::meta::derived::set_manual(&mut doc.header, state, false);
    for field in [state, H.registration_date.name(), H.suspended_from.name()] {
        doc.header.remove(field);
    }
}

/// The errors of a state that contradicts the date, and of a suspension without its date.
pub(super) fn check(
    state: Option<RegistrationState>,
    registered: Option<Date>,
    suspended_from: Option<Date>,
    errors: &mut Vec<FieldError>,
) {
    match (state, registered) {
        (Some(RegistrationState::Registered), None) => errors.push(H.registration_date.error(
            "Вкажіть дату реєстрації в ЄРПН (з квитанції чи витягу з реєстру) або змініть стан на «Не зареєстровано»",
        )),
        (Some(s), Some(_)) if s != RegistrationState::Registered => {
            errors.push(H.registration_state.error(format!(
                "Дата реєстрації в ЄРПН є, а стан — «{}»: для зареєстрованої накладної виберіть «Зареєстровано», для інших приберіть дату",
                s.label()
            )));
        }
        _ => {}
    }
    if state == Some(RegistrationState::Suspended) && suspended_from.is_none() {
        errors.push(H.suspended_from.error(
            "Вкажіть дату, з якої зупинено реєстрацію (з квитанції): на ці дні подовжується строк права на податковий кредит (п. 198.6 ПКУ)",
        ));
    }
}

/// The notice of posting an invoice that is not registered yet.
pub(super) fn posted_without_credit(ctx: &dyn PostingReads, doc: &Document) -> Result<String> {
    let drawn = drawn_on(doc)?;
    // saturate: a blank total of a saved document is zero, as the form shows it
    let vat = doc.totals.read(InvoiceTotals::F.vat)?.unwrap_or_default();
    Ok(format!(
        "Податковий кредит {} чекає реєстрації накладної в ЄРПН: до неї ПДВ залишається на рахунку 644 і в декларацію не потрапляє (п. 198.6 ПКУ). Коли постачальник зареєструє накладну (строк — до {}), відкрийте документ і вкажіть «Дата реєстрації в ЄРПН»",
        money(vat),
        ua_date(DeadlineRules::load(ctx, drawn)?.deadline(drawn)),
    ))
}

/// The state shown for a posted invoice that waits for the registration.
pub(super) fn business_state(state: RegistrationState) -> BusinessState {
    BusinessState {
        code: state.code().into(),
        label: match state {
            RegistrationState::Suspended => "Реєстрацію в ЄРПН зупинено",
            RegistrationState::Refused => "У реєстрації в ЄРПН відмовлено",
            RegistrationState::NotRegistered | RegistrationState::Registered => {
                "Чекає реєстрації в ЄРПН"
            }
        }
        .into(),
        outcome: match state {
            RegistrationState::Suspended | RegistrationState::Refused => ValueOutcome::Attention,
            RegistrationState::NotRegistered | RegistrationState::Registered => {
                ValueOutcome::Pending
            }
        },
        hint: Some(
            "Податкового кредиту ще немає: ПДВ залишається на рахунку 644, поки накладну не зареєстровано в ЄРПН (п. 198.6 ПКУ). Після реєстрації вкажіть у документі «Дата реєстрації в ЄРПН»"
                .into(),
        ),
    }
}

/// How the term of a waiting invoice stands on a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Term {
    /// The supplier still has time to register it.
    InTerm,
    /// The supplier's term has passed (long before the right to the credit ends), or the
    /// registration is suspended or refused.
    Overdue,
    /// The right to the credit is lost (п. 198.6 абз. 4, 5 ПКУ).
    Lost,
}

/// A posted invoice that waits for the registration.
#[derive(Debug, Clone)]
pub struct Waiting {
    pub doc: Document,
    pub state: RegistrationState,
    pub drawn: Date,
    /// The last day of the supplier's term of the registration (п. 201.10 ПКУ).
    pub deadline: Date,
    /// The last day of the right to the credit, with the days of a suspension.
    pub last_day: Date,
    pub gross: Amount,
    pub vat: Amount,
    pub term: Term,
}

/// The posted invoices dated through `through` that wait for the registration, with their terms on
/// `today`.
pub fn waiting(ctx: &ReadCtx<'_>, org: &Id, through: Date, today: Date) -> Result<Vec<Waiting>> {
    let mut out = Vec::new();
    for doc in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![INCOMING.into()]),
        to: Some(through),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })? {
        let state = state_of(&doc)?;
        if state == RegistrationState::Registered {
            continue;
        }
        let drawn = drawn_on(&doc)?;
        let deadline = DeadlineRules::load(ctx, drawn)?.deadline(drawn);
        // The suspension still runs, so the days until today lengthen the term.
        let last_day = final_credit_day(ctx, &doc)?
            + chrono::Duration::days(match doc.header.read(H.suspended_from)? {
                Some(from) if today > from => {
                    super::credit_month::suspended_days_until(ctx, from, today, drawn)?
                }
                Some(_) | None => 0,
            });
        let term = if today > last_day {
            Term::Lost
        } else if state != RegistrationState::NotRegistered || today > deadline {
            Term::Overdue
        } else {
            Term::InTerm
        };
        // saturate: a blank total of a saved document is zero, as the form shows it
        let gross = doc.totals.read(InvoiceTotals::F.total)?.unwrap_or_default();
        // saturate: the same
        let vat = doc.totals.read(InvoiceTotals::F.vat)?.unwrap_or_default();
        out.push(Waiting {
            state,
            drawn,
            deadline,
            last_day,
            gross,
            vat,
            term,
            doc,
        });
    }
    Ok(out)
}

/// The purchase of a waiting invoice: the document of its first event.
pub fn waiting_source(ctx: &dyn engine::BoundedReads, w: &Waiting) -> Result<Option<Id>> {
    Ok(source_of(ctx, &w.doc)?.map(|d| d.id))
}
