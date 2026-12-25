//! The VAT foundation of the accounting core: everything about VAT that the modules need, in one
//! place: `engine::vat::…` (no module keeps a copy).
//!
//! * [`rates`]: the rate codes of items and rows ([`VAT_RATES`]) and the rates on a date
//!   ([`VatRates`] over the norm-list `vat_rates` of the core: which codes are in force, the basic
//!   rate, and the percent, fraction and basis points of a code, the last being the `rateBp` of
//!   `vat_events`), the codes of the zero rates and of a supply outside the object of VAT, the rule
//!   «services supplied abroad»;
//! * [`math`]: the VAT of an amount by a rate code: [`in_gross`], [`on_net`], [`is_taxed`] (the
//!   code parsed as a [`VatRate`], the rate with its kind, over `NetAmount` / `GrossAmount`);
//! * [`event`]: the movement of the core register `vat_events` ([`VatEvent`]);
//! * [`customs`]: the registration number of a customs declaration ([`customs_number_ok`]), with
//!   one check for the import, the export sale and its tax invoice;
//! * [`cover`]: the first-event cover of a contract over its events (п. 187.1, 192.1, 192.2 ПКУ): a
//!   return of paid goods lowers it, and the money becomes an advance only when credited;
//! * [`conditional`]: the conditional supply of п. 198.5 ПКУ ([`conditional::liability`],
//!   [`conditional::event`]);
//! * [`benefits`]: the VAT benefits for whose operations the law switches off п. 198.5 and / or
//!   ст. 199 ПКУ (the norm-list `vat_benefit_exclusions`, [`benefits::exclusion`]);
//! * [`compensated`]: the goods whose input VAT was compensated at the purchase: the part of an
//!   untaxed use they cover does not charge the liabilities again ([`compensated::Compensated`]);
//! * [`goods_vat`]: what a purchase says about the input VAT of the goods of one item, by the rows
//!   of that item: one source for the liabilities of п. 198.5 ПКУ and column 8 of table 2 of Д4;
//! * [`input`]: the input VAT of a document that is not a purchase of its rows (`Cap::VatInput`:
//!   the fee of a commission agent, the services of a processor);
//! * [`daily_invoice`]: which Z-reports of a day share a tax invoice of type 11
//!   (`Cap::RetailDailyReport`: the group that their module tells, [`daily_invoice_group`]);
//! * [`min_base`]: the minimum base of a supply under п. 188.1 ПКУ: the rules, the protocol of the
//!   costing requests, the liabilities on the difference and their booking, the calculator
//!   [`min_base::MinBaseSupply`] (the sales of trade, the transfers on commission);
//! * [`payment`]: whether money paid under a contract is a first event, and of which direction
//!   ([`payment::payment_direction`]): one answer for the payments, the «Інша операція» on the
//!   settlement account of a contract and the opening balances (tr-c-01);
//! * [`liability`]: where the VAT liabilities of a supply are booked (the document of the first
//!   event on 641, the VAT of advances on the debit of 643), with one switch for every module;
//! * [`balance_kind`]: «Вид залишку ПДВ», the third analytics of 643: the VAT of an advance, of a
//!   decrease waiting for its adjustment, of the goods at a commission agent;
//! * [`invariants`]: the rules of the books over `vat_events`: the events = the document totals,
//!   the rate in force on the date, the VAT = the amount × the rate;
//! * [`treatment`]: the VAT treatment of an operation, from the status of the seller on the date
//!   (`NON_PAYER` for a non-payer) and the regime of the operation (exempt, export, not an object),
//!   [`vat_treatment`], and the single VAT clause of print forms and payment purposes,
//!   [`vat_clause`];
//! * [`lines`]: the rate of the lines follows the same treatment: `NON_PAYER` on every line of a
//!   seller who is not a VAT payer ([`apply_line_rates`], a recalculation rule of every document
//!   with `Cap::VatSide`).
//!
//! The status of the organization (a VAT payer or not) is part of its tax profile
//! (`crate::accounting::tax_profile`, `ctx.tax_profile(org, date)`); the status of a counterparty
//! is dated card data ([`counterparty_vat_payer_on`]).

pub mod advance_lots;
pub mod attrs;
pub mod balance_kind;
pub mod benefits;
pub mod compensated;
pub mod conditional;
pub mod cover;
pub mod customs;
pub mod daily_invoice;
pub mod event;
pub mod goods_vat;
pub mod input;
pub mod invariants;
pub mod liability;
pub mod lines;
pub mod locked_pending;
pub mod math;
pub mod min_base;
pub mod non_credit;
pub mod payment;
pub mod rates;
pub mod role;
pub mod supply;
pub mod treatment;
pub mod unit_codes;

pub use balance_kind::{Kind643, VatBalanceKind};
pub use customs::{CUSTOMS_NUMBER_FORMAT, customs_number_ok};
pub use daily_invoice::{DailyGroup, DailyInvoiceGroups, daily_invoice_group};
pub use event::{IN, OUT, PRICE_INCREASE, VAT_EVENTS, VatEvent};

pub use lines::{LINE_RATE, LINE_RATE_RULE, apply_line_rates, derive_line_rate, force_line_rate};
pub use math::{in_gross, is_taxed, on_net};
pub use rates::{
    ITEM_VAT_RATES, LINE_VAT_RATES, PAYMENT_VAT_RATES, PaymentVatRate, VatRate, VatRateKind,
};
pub use rates::{
    ReducedService, SUPPLY_PLACE_ABROAD, VAT_EVENT_NOT_OBJECT, VAT_NOT_OBJECT, VAT_RATES,
    VAT_ZERO_DOMESTIC, VAT_ZERO_EXPORT, VatRateHistory, VatRateRow, VatRates,
    disputed_reduced_rate_warning, has_percent, is_known_rate, is_zero_vat_rate, recipient_rate,
    recipient_rate_disputed, recipient_reduced, services_supplied_abroad,
};
pub use supply::{item_rate, item_rate_of};
pub use treatment::{
    Treatment, VAT_BENEFIT_CODE_TEXT, VAT_BENEFIT_CONDITIONAL, VAT_EXEMPT, VAT_EXEMPT_BASIS,
    VAT_NON_PAYER, counterparty_vat_payer, is_vat_benefit_code, line_vat_treatment, no_vat_text,
    no_vat_text_en, seller_vat_payer, vat_clause, vat_clause_en, vat_treatment,
};
// The VAT payer status of a counterparty on a date lives with its card.
pub use crate::accounting::catalogs::counterparty_vat_payer_on;

/// Returns whether the VAT in a document's totals and settlements belongs to the first event of
/// ANOTHER document. Such a document declares only the input VAT of its rows (`Cap::VatInput`: the
/// report of a commission agent, the receipt from processing) and is not a first event of its own
/// supply. On a commission sale the liabilities arise on the transfer to the agent (ПКУ пп. «е»
/// пп. 14.1.191, п. 187.1), so the report of the agent carries the VAT of the sale in its totals
/// and in the agent's debt, while its own `vat_events` hold only the input VAT of the agent's fee.
/// The per-document rules of the VAT events skip such a document; the events of the transfer and
/// the input VAT are checked by their own rules.
pub fn vat_of_another_first_event(app: &crate::App, doc_type: &str) -> bool {
    use crate::accounting::caps::Cap;
    use crate::accounting::settlements::Side;
    app.document_has(doc_type, Cap::VatInput)
        && !app.document_has(doc_type, Cap::VatFirstEvent(Side::Customer))
        && !app.document_has(doc_type, Cap::VatFirstEvent(Side::Supplier))
}
