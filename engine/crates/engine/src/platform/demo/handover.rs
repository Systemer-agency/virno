//! Values that one part of a demo template leaves for a part of another module (`Demo::leave`,
//! `Demo::take_handover`, `Demo::push_handover`, `Demo::take_handovers`). The key and the shape of
//! each are declared once, here, so the module that leaves a value and the module that takes it
//! agree through the type, not through a string key of the other module (xtask `coupling`).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::{Amount, Id};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// A value a part leaves for a later part of another module.
pub trait Handover: Serialize + DeserializeOwned {
    /// The key of the value among the values of the run.
    const KEY: &'static str;
}

/// A receipt whose supplier's tax invoice the VAT part registers. These form a list: every part of
/// the template that receives goods or services with VAT leaves one.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct IncomingInvoice {
    /// The receipt (a document of another module).
    pub doc: Id,
    /// The role of the receipt in the template's story (`goods`, `rent`, `shop`, `vol`, …); the VAT
    /// part numbers and dates its invoice by it.
    pub kind: String,
    /// The number of the supplier's tax invoice, if the part that left the value gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    /// The date of the supplier's tax invoice, if the part that left the value gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<NaiveDate>,
}

impl Handover for IncomingInvoice {
    const KEY: &'static str = "handover.incoming_invoices";
}

/// A receipt of a nonresident's services, on which the VAT part charges VAT by a tax invoice of
/// type 14 (п. 208.2 ПКУ).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct ReverseChargeReceipt(pub Id);

impl Handover for ReverseChargeReceipt {
    const KEY: &'static str = "handover.reverse_charge_receipt";
}

/// The act to a Ukrainian customer the VAT part draws up the tax invoice of.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct InvoiceOfAct(pub Id);

impl Handover for InvoiceOfAct {
    const KEY: &'static str = "handover.invoice_of_act";
}

/// The VAT payable that the VAT part leaves for the cash part to top up СЕА.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VatTopup {
    pub amount: Amount,
}

impl Handover for VatTopup {
    const KEY: &'static str = "handover.vat_topup";
}

/// The claim of a sick leave to the Pension Fund the payroll part files (the day it is filed and
/// the amount the Fund finances), for the financing the cash part books.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PfuClaim {
    pub date: NaiveDate,
    pub amount: Amount,
}

impl Handover for PfuClaim {
    const KEY: &'static str = "handover.pfu_claim";
}

/// The month of the demo year whose current account statement is imported from the client-bank file
/// (the cash part of `demo_trade`): the parts of the other modules enter that month's payments
/// through the import, not by hand. Sessions saved earlier hold the value under the same key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(transparent)]
pub struct StatementMonth(pub u32);

impl Handover for StatementMonth {
    const KEY: &'static str = "bank.statement_month";
}

/// The kind of the employee card that the template saves next ([`super::Demo::catalog`]). The
/// personnel records module takes it in its card filler (`DemoCard`) and writes its own kind of
/// employment, so the templates do not see that module's codes (xtask `coupling-enum-code`).
impl Handover for super::vol::StaffKind {
    const KEY: &'static str = "handover.staff_kind";
}

/// The key a hand-over value had before values were typed. The module that left the value under its
/// own key declares it ([`crate::app::ModuleBuilder::demo_former_key`]), so a session saved back
/// then still gives the value to the part that takes it. The shapes are the same, so the value
/// moves as is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormerKey {
    pub former: &'static str,
    pub now: &'static str,
}

/// The extension slot with the declared former keys.
#[derive(Default)]
struct FormerKeys(Vec<FormerKey>);

impl crate::app::ModuleBuilder<'_> {
    /// The key `former` the module left the value `T` under before it was typed.
    // surface: the verb demo_former_key — a module declares the key under which it left a demo
    // hand-over value before hand-overs were typed, so a session saved back then still gives the
    // value (the core holds no other module's key)
    pub fn demo_former_key<T: Handover>(&mut self, former: &'static str) -> &mut Self {
        self.app().slot_mut::<FormerKeys>().0.push(FormerKey {
            former,
            now: T::KEY,
        });
        self
    }
}

impl crate::app::App {
    /// The former keys of the hand-over values the modules declared.
    pub fn demo_former_keys(&self) -> Vec<FormerKey> {
        match self.slot::<FormerKeys>() {
            Some(keys) => keys.0.clone(),
            // no module declared one
            None => Vec::new(),
        }
    }
}

/// Moves the values that a session saved before the keys were renamed holds under the former keys
/// to their keys
/// now ([`super::Demo::restore`]). Otherwise `demo.extend` of such a database would not see a value
/// left and not yet taken, and would skip the СЕА top-up or the Pension Fund financing once. A
/// value under the current key wins over one under the former key.
pub(super) fn carry_renamed(values: &mut BTreeMap<String, Value>, renamed: &[FormerKey]) {
    for k in renamed {
        if let Some(v) = values.remove(k.former) {
            values.entry(k.now.to_string()).or_insert(v);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        reason = "test code: a failed step stops the test"
    )]

    use super::*;
    use serde_json::json;

    #[test]
    fn the_values_keep_the_shapes_the_parts_left_before_they_were_typed() {
        let doc = Id::new();
        let incoming: Vec<IncomingInvoice> = serde_json::from_value(json!([
            {"doc": doc, "kind": "goods"},
            {"doc": doc, "kind": "vol", "number": "17", "date": "2026-03-16"}
        ]))
        .unwrap();
        assert_eq!(
            incoming,
            [
                IncomingInvoice {
                    doc,
                    kind: "goods".into(),
                    number: None,
                    date: None
                },
                IncomingInvoice {
                    doc,
                    kind: "vol".into(),
                    number: Some("17".into()),
                    date: NaiveDate::from_ymd_opt(2026, 3, 16),
                },
            ]
        );
        // An id alone, as `vat.reverse_charge` and `vat.invoice_of` kept it.
        let rc: ReverseChargeReceipt = serde_json::from_value(json!(doc)).unwrap();
        assert_eq!(rc, ReverseChargeReceipt(doc));
        assert_eq!(serde_json::to_value(InvoiceOfAct(doc)).unwrap(), json!(doc));
    }

    /// The former keys mod-vat and mod-payroll declare.
    const RENAMED: [FormerKey; 2] = [
        FormerKey {
            former: "vat.topup",
            now: VatTopup::KEY,
        },
        FormerKey {
            former: "payroll.pfu_claim",
            now: PfuClaim::KEY,
        },
    ];

    fn take<T: Handover>(values: &mut BTreeMap<String, Value>) -> Option<T> {
        values
            .remove(T::KEY)
            .map(|v| serde_json::from_value(v).unwrap())
    }

    #[test]
    fn values_of_a_session_saved_under_the_old_keys_are_taken_by_the_typed_keys() {
        let mut values = BTreeMap::from([
            ("vat.topup".to_string(), json!({"amount": "1250.40"})),
            (
                "payroll.pfu_claim".to_string(),
                json!({"date": "2026-03-16", "amount": "3120.00"}),
            ),
            ("payroll.accrual".to_string(), json!(7)),
        ]);
        carry_renamed(&mut values, &RENAMED);
        assert_eq!(
            take::<VatTopup>(&mut values),
            Some(VatTopup {
                amount: "1250.40".parse().unwrap()
            })
        );
        assert_eq!(
            take::<PfuClaim>(&mut values),
            Some(PfuClaim {
                date: NaiveDate::from_ymd_opt(2026, 3, 16).unwrap(),
                amount: "3120.00".parse().unwrap(),
            })
        );
        // The other values stay as they were, and nothing is left under an old key.
        assert_eq!(
            values,
            BTreeMap::from([("payroll.accrual".to_string(), json!(7))])
        );
    }

    #[test]
    fn a_value_under_the_key_now_wins_over_the_old_one() {
        let mut values = BTreeMap::from([
            ("vat.topup".to_string(), json!({"amount": "1.00"})),
            (VatTopup::KEY.to_string(), json!({"amount": "2.00"})),
        ]);
        carry_renamed(&mut values, &RENAMED);
        assert_eq!(
            values,
            BTreeMap::from([(VatTopup::KEY.to_string(), json!({"amount": "2.00"}))])
        );
    }

    #[test]
    fn the_staff_of_a_session_saved_with_the_codes_of_the_card_reads_as_the_kinds() {
        use super::super::vol::StaffKind;
        let kinds: Vec<StaffKind> = serde_json::from_value(json!(["MAIN", "GIG", "GPH"])).unwrap();
        assert_eq!(
            kinds,
            [StaffKind::Staff, StaffKind::Gig, StaffKind::Contractor]
        );
        assert_eq!(
            serde_json::to_value(kinds).unwrap(),
            json!(["STAFF", "GIG", "CONTRACTOR"])
        );
    }

    #[test]
    fn a_session_without_old_keys_is_not_changed() {
        let mut values = BTreeMap::from([(PfuClaim::KEY.to_string(), json!(1))]);
        let before = values.clone();
        carry_renamed(&mut values, &RENAMED);
        assert_eq!(values, before);
    }
}
