//! The typed attributes that the VAT of the core reads, and the rule over them:
//!
//! * [`VatEventAttrs`]: the attributes of a movement of `vat_events` as one structure, the union of
//!   the keys every writer puts (`deny_unknown_fields`). Writers build it
//!   ([`super::VatEvent::attrs`] takes only it), and readers read it
//!   ([`crate::registers::StoredMovement::attrs_as`]) rather than a key with a silent fallback. It
//!   is written in the order of its fields, without the keys that have no value (an old database's
//!   `"vatRate": ""` and `null` read as none);
//! * the marks of a costing request ([`super::conditional::Mark`], [`super::min_base::TradeSale`])
//!   and of a movement ([`crate::accounting::stock::Writedown`],
//!   [`crate::accounting::stock::Arrived`], [`crate::accounting::settlements::FirstEventVat`]) are
//!   separate structures under their keys;
//! * `engine.attrs_read` ([`AttrsRead`]): the second line, for databases written before the
//!   structures and for attributes under a key that a writer sets as JSON. It checks that every
//!   typed attribute of a posted document reads into its structure, before the commit (1008) and,
//!   over the whole database, in `integrity.start`.

use chrono::NaiveDate;
use kernel::{Amount, Id};

use super::rates::VatRate;
use crate::error::Result;
use crate::platform::integrity::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};
use crate::platform::ledger::attrs::{
    ATTRS_READ, ATTRS_READ_LABEL, ATTRS_READ_NORM, RegisterAttrs, attr_in,
};

/// A rate as databases keep it in the attributes of a movement whose writers put the code of a row:
/// the rate code, or `""` for none (a blank rate of a row, which is how every reader treated it
/// before the typed reading). Any other text is not a rate and does not read. With
/// `#[serde(with = "blank_rate")]` on an `Option<VatRate>`, none is written back as `""`, so the
/// text does not change.
pub mod blank_rate {
    use super::VatRate;

    pub fn serialize<S: serde::Serializer>(
        rate: &Option<VatRate>,
        s: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        // saturate: no rate is written as `""`, the text that old databases keep for a row without
        // one
        s.serialize_str(rate.map_or("", VatRate::code))
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<Option<VatRate>, D::Error> {
        use serde::Deserialize;
        let code = Option::<std::borrow::Cow<'de, str>>::deserialize(d)?;
        match code.as_deref() {
            None | Some("") => Ok(None),
            Some(code) => VatRate::parse(code)
                .map(Some)
                .ok_or_else(|| serde::de::Error::custom(format!("невідома ставка ПДВ «{code}»"))),
        }
    }
}

/// The adjustment reason (`adjustmentReason`) that the `vat_events` movement of a price change
/// carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AdjustmentReason {
    /// A `RETURN` that lowers the price of a supply already made, not its quantity: the calculation
    /// of adjustment changes the price (код причини 101, Порядок № 1307 п. 23). It covers
    /// «Коригування реалізації» and a sale by an agent below the price of the transfer.
    Price,
    /// A `RETURN` that decreases the quantity (the volume of services) of a supply already made
    /// (код причини 102, Порядок № 1307 п. 23).
    Qty,
}

/// The attributes of a movement of `vat_events`: the union of the keys of its writers (the core,
/// trade, assets, money, retail, commission, the VAT module). A key that the structure does not
/// know, or a value of another type, does not read (error 1008): an event of a writer that VAT does
/// not understand is not an event without the attribute.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VatEventAttrs {
    /// The rate code (`""` in an old database means none, [`blank_rate`]).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "blank_rate::deserialize"
    )]
    pub vat_rate: Option<VatRate>,
    /// The type of the document that wrote the event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_type: Option<String>,
    /// The event's base (the conditional supplies, the minimum base, the credit by a document of
    /// п. 201.11 ПКУ).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<Amount>,
    /// The sale that a return, an adjustment, a minimum base or a transfer on commission belongs
    /// to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sale: Option<Id>,
    /// The fixed asset of a compensating or a liquidation event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<Id>,
    /// The receipts of the asset whose credit a compensating event compensates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipts: Option<Vec<Id>>,
    /// The tax invoice for the acquisition of the asset (its number, as entered).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acquisition_invoice: Option<String>,
    /// The assignment of a claim for which this event is the charge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignment: Option<Id>,
    /// The store of a retail sale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store: Option<Id>,
    /// The day of the retail sale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sale_date: Option<NaiveDate>,
    /// The reason of an adjustment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjustment_reason: Option<AdjustmentReason>,
    /// A decrease of the price (commission).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_decrease: Option<bool>,
    /// A return of goods paid in advance: the credit goes to the advance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit_as_advance: Option<bool>,
    /// A buyer's supply (a return to the supplier, the VAT of a buyer).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub buyer_supply: Option<bool>,
    /// A free supply (the minimum base of п. 188.1 ПКУ with the recipient).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free: Option<bool>,
    /// The operation not an object of VAT (графа 2 of table 1 of Д4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_object_operation: Option<String>,
    /// The norm for an operation that is not an object of VAT (графа 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_object_norm: Option<String>,
    /// The reason type of the tax invoice (`05` for a liquidation; `09` for an exempt use stored by
    /// an earlier release, only read).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_type: Option<String>,
    /// The tax number of the recipient of a liquidation's tax invoice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipient_ipn: Option<String>,
    /// The share of the taxable supplies in percent (`"75"`) the compensating liabilities were
    /// computed by ([`VatEventAttrs::share`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_percent: Option<String>,
    /// The kind of document behind the credit of п. 201.11 ПКУ (an advance report).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vat_document: Option<String>,
    /// Its number (`null` if not entered).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_number: Option<String>,
    /// Its date.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doc_date: Option<NaiveDate>,
    /// What was bought.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The fiscal number of the cash receipt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fiscal_number: Option<String>,
}

impl RegisterAttrs for VatEventAttrs {
    const REGISTER: &'static str = super::VAT_EVENTS;
}

impl VatEventAttrs {
    /// The rate for the attributes from the code of a row that a writer keeps as text: `""` means
    /// none (a row without a rate, as [`blank_rate`] reads it), a code gives its rate, and any
    /// other text is error 1008, as the reader would take it.
    pub fn rate_of(code: &str) -> Result<Option<VatRate>> {
        match code {
            "" => Ok(None),
            code => VatRate::parse(code).map(Some).ok_or_else(|| {
                crate::platform::ledger::attrs::unreadable(
                    "vatRate",
                    &serde_json::Value::String(code.to_string()),
                    &"не код ставки ПДВ",
                )
            }),
        }
    }

    /// The share of the taxable supplies the event was computed by (`sharePercent`); one that is
    /// not a share is the error 1008.
    pub fn share(&self) -> Result<Option<kernel::VatCreditCoef>> {
        self.share_percent
            .as_deref()
            .map(|s| {
                s.parse::<kernel::VatCreditCoef>().ok().ok_or_else(|| {
                    crate::platform::ledger::attrs::unreadable(
                        "sharePercent",
                        &serde_json::Value::String(s.to_string()),
                        &"частка не є відсотком від 0 до 100",
                    )
                })
            })
            .transpose()
    }
}

/// `engine.attrs_read`: every typed attribute of a recorder reads into its structure: the
/// attributes of its `vat_events` movements ([`VatEventAttrs`]), the write-down and the arrival of
/// its `stock` movements, the first-event VAT of its `settlements` movements and the marks of its
/// costing requests (the conditional supply, the minimum base).
pub struct AttrsRead;

impl Invariant for AttrsRead {
    fn code(&self) -> &str {
        ATTRS_READ
    }

    fn label(&self) -> &str {
        ATTRS_READ_LABEL
    }

    fn norm(&self) -> &str {
        ATTRS_READ_NORM
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// L2, a defect of the program: the writers belong to the program, and the accountant cannot
    /// put an attribute. The requests are rows of a separate table, so the rule looks at every
    /// recorder (as `engine.costing_requests_valued` does).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Положення № 88", "п. 6.4"))
            .area("vat")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since("0.22.0")
            .cost(Cost::PerRecorder)
            // The documents of the core that write typed attributes (`vat_events`, the first-event
            // VAT); module documents are judged by the same structures.
            .legal_paths(&["opening_balance", "manual_operation"])
            .violation_test(
                "engine/crates/engine/src/accounting/vat/attrs.rs::a_recorder_with_an_attribute_that_does_not_read_is_found",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for m in &doc.movements {
            if let Err(e) = movement_attrs(&m.register, m.attrs.as_ref()) {
                out.push(finding(
                    &e,
                    &FindingKey::Movement {
                        register: &m.register,
                        line: m.line_no,
                    },
                )?);
            }
        }
        for r in ctx.recorder_costing_requests(&doc.id)?.iter() {
            if let Err(e) = request_attrs(r.request.attrs.as_ref()) {
                out.push(finding(
                    &e,
                    &FindingKey::Request {
                        request: r.request.line_no,
                    },
                )?);
            }
        }
        Ok(())
    }
}

/// Reads the typed attributes of a movement of `register`.
pub fn movement_attrs(register: &str, attrs: Option<&serde_json::Value>) -> Result<()> {
    use crate::accounting::stock::{Arrived, STOCK, Writedown};
    match register {
        super::VAT_EVENTS => {
            crate::platform::ledger::attrs::register_attrs::<VatEventAttrs>(attrs)?;
        }
        STOCK => {
            attr_in::<Writedown>(attrs)?;
            attr_in::<Arrived>(attrs)?;
        }
        crate::accounting::settlements::REGISTER => {
            attr_in::<crate::accounting::settlements::FirstEventVat>(attrs)?;
        }
        _ => {}
    }
    Ok(())
}

/// Reads the typed marks of a costing request.
pub fn request_attrs(attrs: Option<&serde_json::Value>) -> Result<()> {
    attr_in::<super::conditional::Mark>(attrs)?;
    attr_in::<super::min_base::TradeSale>(attrs)?;
    Ok(())
}

/// The key of an [`AttrsRead`] finding: the movement (its register and line) or the costing request
/// (its line) whose attribute does not read.
#[derive(serde::Serialize)]
#[serde(untagged)]
enum FindingKey<'a> {
    Movement { register: &'a str, line: i64 },
    Request { request: i64 },
}

/// The details of a finding whose error carries no violation: the error text.
#[derive(serde::Serialize)]
struct ErrorDetails {
    error: String,
}

/// The finding of an attribute that does not read: the text and the details of the error.
fn finding(e: &crate::error::Error, key: &FindingKey<'_>) -> Result<Finding> {
    let details = if let crate::error::Error::Integrity { violations } = e
        && let Some(v) = violations.first()
    {
        v.details.clone()
    } else {
        serde_json::to_value(ErrorDetails {
            error: e.to_string(),
        })?
    };
    Ok(Finding::new(e.to_string())
        .key(serde_json::to_value(key)?)
        .details(details))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<VatEventAttrs> {
        let v: serde_json::Value = serde_json::from_str(text).unwrap();
        crate::platform::ledger::attrs::register_attrs(Some(&v))
    }

    /// Every attribute shape that a writer of `vat_events` produces reads.
    #[test]
    fn every_form_of_the_writers_of_vat_events_reads() {
        let id = "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
        for text in [
            r#"{"vatRate":"20"}"#,
            r#"{"docType":"opening_balance","vatRate":"EXEMPT"}"#,
            r#"{"docType":"opening_balance"}"#,
            r#"{"vatRate":"20","docType":"inventory.stock_writeoff","base":"600.00"}"#,
            r#"{"vatRate":"20","docType":"inventory.free_transfer","base":"600.00","free":true}"#,
            &format!(
                r#"{{"vatRate":"20","docType":"trade.customer_return","base":"60.00","sale":"{id}"}}"#
            ),
            r#"{"vatRate":"20","docType":"trade.customer_return","creditAsAdvance":true}"#,
            r#"{"vatRate":"20","docType":"trade.supplier_return","buyerSupply":true}"#,
            &format!(
                r#"{{"vatRate":"20","docType":"trade.sales_adjustment","adjustmentReason":"QTY","sale":"{id}","creditAsAdvance":true}}"#
            ),
            r#"{"vatRate":"NOT_OBJECT","docType":"trade.claim_assignment","notObjectOperation":"Відступлення","notObjectNorm":"пп. 196.1.5 ПКУ"}"#,
            &format!(
                r#"{{"vatRate":"20","docType":"assets.asset_disposal","base":"100.00","asset":"{id}","receipts":["{id}"],"acquisitionInvoice":"12"}}"#
            ),
            &format!(
                r#"{{"vatRate":"20","docType":"assets.asset_disposal","base":"100.00","reasonType":"05","recipientIpn":"400000000000","asset":"{id}"}}"#
            ),
            &format!(
                r#"{{"vatRate":"20","docType":"retail.retail_sales_report","store":"{id}","saleDate":"2026-03-01"}}"#
            ),
            r#"{"vatRate":"20","docType":"vat.x","base":"10.00","sharePercent":"75"}"#,
            &format!(
                r#"{{"vatRate":"20","docType":"vat.incoming_tax_invoice","base":"10.00","assignment":"{id}"}}"#
            ),
            r#"{"vatRate":"20","base":"100.00","docType":"cash.advance_report","vatDocument":"CASH_RECEIPT","docNumber":null,"docDate":"2026-03-01","description":"Папір","fiscalNumber":"123"}"#,
            &format!(
                r#"{{"vatRate":"","docType":"consignment.consignment_report","priceDecrease":true,"adjustmentReason":"PRICE","sale":"{id}"}}"#
            ),
        ] {
            read(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        }
        assert_eq!(read(r#"{"vatRate":""}"#).unwrap().vat_rate, None);
        assert_eq!(
            read(r#"{"vatRate":"7"}"#).unwrap().vat_rate,
            Some(VatRate::Seven)
        );
        assert_eq!(
            read(r#"{"sharePercent":"75"}"#).unwrap().share().unwrap(),
            Some("75".parse::<kernel::VatCreditCoef>().unwrap())
        );
    }

    /// A key that no writer puts, a rate that is not a rate or a value of another type is error
    /// 1008 naming the register, never «no attribute».
    #[test]
    fn an_event_whose_attributes_do_not_read_is_the_error_1008() {
        for bad in [
            r#"{"vatRate":"двадцять"}"#,
            r#"{"vatRate":"20","unknown":1}"#,
            r#"{"creditAsAdvance":"так"}"#,
            r#"{"saleDate":"01.03.2026"}"#,
            r#"{"adjustmentReason":"OTHER"}"#,
        ] {
            let e = read(bad).expect_err(bad);
            assert_eq!(e.code(), 1008, "{bad}");
            assert!(e.to_string().contains("vat_events"), "{e}");
        }
    }

    /// The rule finds a movement or a request whose attribute does not read (the program's writers
    /// cannot make one, so the violation is the stored text, built by hand).
    #[test]
    fn a_recorder_with_an_attribute_that_does_not_read_is_found() {
        use crate::accounting::stock::{STOCK, Writedown};
        use crate::platform::ledger::attrs::{to_value, with_attr};
        let stored = |text: &str| -> serde_json::Value { serde_json::from_str(text).unwrap() };
        let twenty = to_value(&VatEventAttrs {
            vat_rate: Some(VatRate::Twenty),
            ..VatEventAttrs::default()
        });
        assert!(movement_attrs(super::super::VAT_EVENTS, Some(&twenty)).is_ok());
        let unknown = stored(r#"{"vatRate":"20","x":1}"#);
        assert!(movement_attrs(super::super::VAT_EVENTS, Some(&unknown)).is_err());
        let writedown = with_attr(None, &Writedown(Amount::from_scaled(1250)));
        assert!(movement_attrs(STOCK, Some(&writedown)).is_ok());
        let words = stored(r#"{"writedown":"багато"}"#);
        assert!(movement_attrs(STOCK, Some(&words)).is_err());
        assert!(movement_attrs("other", Some(&stored(r#"{"anything":1}"#))).is_ok());
        let mark = with_attr(
            None,
            &super::super::conditional::attrs(VatRate::Twenty, None),
        );
        assert!(request_attrs(Some(&mark)).is_ok());
        let no_rate = stored(r#"{"conditionalSupply":{"base":null}}"#);
        assert!(request_attrs(Some(&no_rate)).is_err());
        let blank_rate = stored(r#"{"tradeSale":{"net":"1.00","rate":"","exempt":""}}"#);
        assert!(request_attrs(Some(&blank_rate)).is_err());
        let e = request_attrs(Some(&stored(r#"{"tradeSale":{"net":"1.00"}}"#))).unwrap_err();
        let f = finding(&e, &FindingKey::Request { request: 1 }).unwrap();
        assert!(f.message.contains("tradeSale"), "{}", f.message);
    }
}
