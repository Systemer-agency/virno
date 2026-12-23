//! One movement of the core register `vat_events` (`crate::accounting::registers`): a VAT event of
//! a document (a shipment, a payment, a return, the minimum base, a conditional supply …). The VAT
//! accounting of `mod-vat` builds the tax invoices and the return from these events. Every module
//! that writes the register uses this one builder of the movement, so the dimensions and the
//! resources are always named and ordered the same way.
//!
//! ```
//! # use engine::vat::VatEvent;
//! # use kernel::{Amount, Id};
//! let (customer, contract) = (Id::new(), Id::new());
//! let m = VatEvent::out("SHIPMENT")
//!     .party(customer, contract)
//!     .amounts(Amount::from_int(120), Amount::from_int(20))
//!     .rate_bp(2000)
//!     .movement();
//! assert_eq!(m.register, "vat_events");
//! ```

use super::attrs::VatEventAttrs;
use super::rates::{VatRate, VatRates};
use crate::accounting::registers::vat_events::VatEventKind;
use crate::platform::ledger::attrs::to_value;
use crate::platform::ledger::registers::RegMovement;
use kernel::{Amount, Id};

/// Code of the register.
pub const VAT_EVENTS: &str = "vat_events";
/// `direction` of tax liabilities (a supply).
pub const OUT: &str = "OUT";
/// `direction` of a tax credit (a purchase).
pub const IN: &str = "IN";

/// `event` of an increase in the compensation for a supply already made (п. 192.1 ПКУ: a
/// calculation of adjustment of the tax liabilities follows): the adjustment of a sale
/// (`mod-trade`), or a sale by an agent above the price of the transfer (`mod-consignment`). It is
/// the code of [`VatEventKind::PriceIncrease`]. The cover of a contract and the VAT of a payment
/// count it as a shipment.
pub const PRICE_INCREASE: &str = VatEventKind::PriceIncrease.code();

/// A VAT event under construction; [`VatEvent::movement`] gives the register movement.
#[derive(Debug, Clone, PartialEq)]
pub struct VatEvent {
    sign: i8,
    counterparty: Option<Id>,
    contract: Option<Id>,
    direction: String,
    event: String,
    gross: Amount,
    vat: Amount,
    rate_bp: i64,
    /// The rate code given to [`VatEvent::rate`].
    code: Option<String>,
    attrs: Option<VatEventAttrs>,
}

impl VatEvent {
    /// An event (`sign = +1`) of a direction ([`OUT`], [`IN`]) and an event code (`SHIPMENT`,
    /// `PAYMENT`, `RETURN`, `MIN_BASE`, `CONDITIONAL`, …: the values of the dimension `event`).
    pub fn new(direction: &str, event: &str) -> Self {
        VatEvent {
            sign: 1,
            counterparty: None,
            contract: None,
            direction: direction.to_string(),
            event: event.to_string(),
            gross: Amount::ZERO,
            vat: Amount::ZERO,
            rate_bp: 0,
            code: None,
            attrs: None,
        }
    }

    /// An event of tax liabilities (`direction = OUT`).
    pub fn out(event: &str) -> Self {
        Self::new(OUT, event)
    }

    /// An event of a tax credit (`direction = IN`).
    pub fn credit(event: &str) -> Self {
        Self::new(IN, event)
    }

    /// Sets the sign of the movement: −1 reverses the event, e.g. for a return of a supply that is
    /// not an object of VAT, or for a negative turnover of a Z-report.
    pub fn sign(mut self, sign: i8) -> Self {
        self.sign = sign;
        self
    }

    /// Sets the counterparty and, when known, the contract (the `counterparty` and `contract`
    /// dimensions). An event without a counterparty, such as the consolidated tax invoice where the
    /// payer itself is the recipient (п. 198.5 ПКУ), leaves them out.
    pub fn party(mut self, counterparty: Id, contract: impl Into<Option<Id>>) -> Self {
        self.counterparty = Some(counterparty);
        self.contract = contract.into();
        self
    }

    /// The amount with VAT (`amountWithVat`) and the VAT (`vatAmount`).
    pub fn amounts(mut self, gross: Amount, vat: Amount) -> Self {
        self.gross = gross;
        self.vat = vat;
        self
    }

    /// Sets the rate of the event by its code: `rateBp` is the basis points of the code in the list
    /// of the rates ([`VatRates::bp_of`]). A code without VAT (a zero rate, an exemption, a supply
    /// that is not an object of VAT) also goes to `attrs.vatRate` if the attributes do not have it
    /// ([`VatEvent::movement`]), because its basis points are zero and do not say which of these it
    /// is (ст. 195–197 ПКУ). A code that bears VAT goes there only when the caller puts it there
    /// ([`VatEvent::attrs`]).
    pub fn rate(mut self, rates: &VatRates, code: &str) -> Self {
        self.code = Some(code.to_string());
        self.rate_bp(rates.bp_of(code))
    }

    /// Sets the rate in basis points (`rateBp`), for a producer that knows only the number: a rate
    /// that bears VAT (use [`VatEvent::rate`] for a code without VAT).
    pub fn rate_bp(mut self, bp: i64) -> Self {
        self.rate_bp = bp;
        self
    }

    /// Sets the attributes of the movement (`{vatRate, docType, base, …}`). Every writer and reader
    /// of the register shares one structure ([`VatEventAttrs`]), so a key that the VAT does not
    /// read cannot be written.
    pub fn attrs(mut self, attrs: VatEventAttrs) -> Self {
        self.attrs = Some(attrs);
        self
    }

    /// Builds the `vat_events` movement: the dimensions `counterparty`, `contract`, `direction`,
    /// `event`, the resources `amountWithVat`, `vatAmount`, `rateBp`, then the attributes, with
    /// `vatRate` of a code without VAT ([`VatEvent::rate`]) added if they do not have it.
    /// Attributes without any key count as no attributes.
    pub fn movement(self) -> RegMovement {
        let mut attrs = self.attrs;
        let untaxed = self
            .code
            .as_deref()
            .and_then(VatRate::parse)
            .filter(|r| !r.is_taxed());
        if let Some(rate) = untaxed {
            attrs
                .get_or_insert_with(VatEventAttrs::default)
                .vat_rate
                .get_or_insert(rate);
        }
        let m = RegMovement::new(VAT_EVENTS, self.sign)
            .dim_opt("counterparty", self.counterparty)
            .dim_opt("contract", self.contract)
            .dim("direction", &self.direction)
            .dim("event", &self.event)
            .amount("amountWithVat", self.gross)
            .amount("vatAmount", self.vat)
            .int("rateBp", self.rate_bp);
        match attrs.filter(|a| *a != VatEventAttrs::default()) {
            Some(attrs) => m.attrs(to_value(&attrs)),
            None => m,
        }
    }
}

impl From<VatEvent> for RegMovement {
    fn from(e: VatEvent) -> Self {
        e.movement()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rate(rate: VatRate) -> VatEventAttrs {
        VatEventAttrs {
            vat_rate: Some(rate),
            ..VatEventAttrs::default()
        }
    }

    /// The builder must give the movement that the modules would build by hand.
    #[test]
    fn the_movement_of_the_register() {
        let (cp, c) = (Id::from_u128(1), Id::from_u128(2));
        let by_hand = RegMovement::receipt("vat_events")
            .dim("counterparty", cp)
            .dim("contract", c)
            .dim("direction", "OUT")
            .dim("event", "SHIPMENT")
            .amount("amountWithVat", Amount::from_int(120))
            .amount("vatAmount", Amount::from_int(20))
            .int("rateBp", 2000)
            .attrs(serde_json::json!({"vatRate": "20"}));
        let built = VatEvent::out("SHIPMENT")
            .party(cp, c)
            .amounts(Amount::from_int(120), Amount::from_int(20))
            .rate(
                &crate::accounting::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
                "20",
            )
            .attrs(rate(VatRate::Twenty))
            .movement();
        assert_eq!(built, by_hand);
        // Without a contract, a counterparty or attributes; a reversal.
        let by_hand = RegMovement::new("vat_events", -1)
            .dim("counterparty", cp)
            .dim_opt("contract", None::<Id>)
            .dim("direction", "IN")
            .dim("event", "PAYMENT")
            .amount("amountWithVat", Amount::from_int(7))
            .amount("vatAmount", Amount::ZERO)
            .int("rateBp", 0);
        let built = VatEvent::credit("PAYMENT")
            .sign(-1)
            .party(cp, None)
            .amounts(Amount::from_int(7), Amount::ZERO)
            .movement();
        assert_eq!(built, by_hand);
        let by_hand = RegMovement::receipt("vat_events")
            .dim("direction", "OUT")
            .dim("event", "CONDITIONAL")
            .amount("amountWithVat", Amount::from_int(720))
            .amount("vatAmount", Amount::from_int(120))
            .int("rateBp", 2000);
        let built: RegMovement = VatEvent::out("CONDITIONAL")
            .amounts(Amount::from_int(720), Amount::from_int(120))
            .rate_bp(2000)
            .into();
        assert_eq!(built, by_hand);
    }

    /// A code without VAT is written in `attrs.vatRate` (its basis points are zero), never over a
    /// `vatRate` the producer gave; a code that bears VAT is not.
    #[test]
    fn a_code_without_vat_is_written() {
        let rates = crate::accounting::testing::vat_rates_on(kernel::date!(2026, 1, 1));
        let gross = Amount::from_int(1000);
        let text = |m: RegMovement| serde_json::to_string(&m.attrs).unwrap();
        let attrs = |code: &str| {
            text(
                VatEvent::out("SHIPMENT")
                    .amounts(gross, Amount::ZERO)
                    .rate(&rates, code)
                    .movement(),
            )
        };
        for code in [
            "0_export",
            "0_domestic",
            "EXEMPT",
            "NOT_OBJECT",
            "NON_PAYER",
        ] {
            assert_eq!(attrs(code), format!(r#"{{"vatRate":"{code}"}}"#));
        }
        assert_eq!(attrs("20"), "null");
        assert_eq!(attrs(""), "null");
        let m = VatEvent::out("SHIPMENT")
            .rate(&rates, "0_export")
            .attrs(VatEventAttrs {
                doc_type: Some("assets.asset_disposal".into()),
                ..VatEventAttrs::default()
            })
            .movement();
        assert_eq!(
            text(m),
            r#"{"vatRate":"0_export","docType":"assets.asset_disposal"}"#
        );
        // A rate the producer gave is kept.
        let m = VatEvent::out("SHIPMENT")
            .rate(&rates, "0_export")
            .attrs(rate(VatRate::Exempt))
            .movement();
        assert_eq!(text(m), r#"{"vatRate":"EXEMPT"}"#);
        // Attributes without a key are none.
        let m = VatEvent::out("SHIPMENT")
            .rate(&rates, "20")
            .attrs(VatEventAttrs::default())
            .movement();
        assert_eq!(text(m), "null");
    }
}
