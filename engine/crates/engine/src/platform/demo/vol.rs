//! The session contract of the volume layer: the typed lists the volume parts of the modules leave
//! for each other in the session, so a part never spells another module's codes. Each type knows
//! its key ([`VolList::KEY`]); the session reads and writes them with [`Demo::vol`],
//! [`Demo::vol_push`], [`Demo::vol_set`] and [`Demo::vol_take`] — in creation order, which is the
//! order of the generators.
//!
//! | Key | Set by | Read by |
//! |---|---|---|
//! | `vol.customers` ([`VolCustomer`]) | mod-demo setup | trade, cash |
//! | `vol.suppliers` ([`VolSupplier`]) | mod-demo setup | trade, cash |
//! | `vol.items` ([`VolItem`]), `vol.services` ([`VolService`]) | mod-demo setup | trade, inventory, production, retail |
//! | `vol.recipes` ([`VolRecipe`]) | mod-demo setup (the bakery) | production (the specifications) |
//! | `vol.staff` ([`VolStaff`]) | mod-demo setup; payroll appends hires | payroll |
//! | `vol.receivables` ([`Receivable`]) | trade on a sale or invoice | cash |
//! | `vol.payables` ([`Payable`]) | trade on a receipt | cash |
//! | `vol.retail_sales` ([`ZReport`]) | retail on a Z-report of a volume shop | cash |
//! | `vol.material_demand` ([`MaterialDemand`]) | production setup (the plan of the bakery) | trade (the purchases of materials) |
//! | `opening.stock`, `opening.cash`, `opening.settlements` ([`OPENING_STOCK`] …) | mod-demo volume setup, payroll | the template's opening part |
//!
//! Roles of the volume objects (`demo.set_ref` / `demo.r`): `wh.vol.<n>`, `division.vol.<n>`,
//! `bank.second` (see [`role`]). The existing `vat.incoming` list and [`super::TaxDue`] keep their
//! meaning; in volume modes the cash part pays the dues one payment per `(date, account, tax)`
//! ([`super::aggregate_dues`]).

use chrono::NaiveDate;
use kernel::{Amount, Id, Qty};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::Demo;
use crate::error::{Error, Result};

/// A list in the volume contract, with its key in the session.
pub trait VolList: Serialize + DeserializeOwned {
    const KEY: &'static str;
}

/// Rows appended to the stock table of the story's opening document, exactly as the document
/// `opening_balance` takes them; empty in `OFF` mode.
pub const OPENING_STOCK: &str = "opening.stock";
/// Rows appended to the money table of the opening document.
pub const OPENING_CASH: &str = "opening.cash";
/// Rows appended to the settlements table of the opening document.
pub const OPENING_SETTLEMENTS: &str = "opening.settlements";

/// The role of the `n`-th volume object of a kind: `role("wh", 1)` = `wh.vol.1`.
pub fn role(kind: &str, n: u32) -> String {
    format!("{kind}.vol.{n}")
}

/// The role of the second bank account of the organization.
pub const BANK_SECOND: &str = "bank.second";

/// How a customer pays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PayProfile {
    /// On the due date (45 %).
    Prompt,
    /// 5–25 days after the due date (30 %).
    Late,
    /// In two or three instalments (15 %).
    Instalments,
    /// In advance: the first event is the payment (8 %).
    Prepay,
    /// Never (2 %): feeds the doubtful debts reserve.
    Never,
}

/// The kind of a customer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CustomerKind {
    /// ТОВ / ПП, a VAT payer.
    VatPayer,
    /// A ФОП.
    Fop,
    /// A legal entity that is not a VAT payer.
    NonPayer,
    /// A nonresident (services exported).
    Nonresident,
}

/// The kind of a supplier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SupplierKind {
    Goods,
    Services,
    Nonresident,
}

/// The kind of a person on the payroll, in the words of the templates; the personnel records module
/// turns it into the kind of employment on the employee card (a [`super::Handover`] of the card the
/// template saves next, `super::handover`).
///
/// The aliases read the `staff` of sessions saved when the templates still wrote the card's kinds
/// of employment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StaffKind {
    /// A labour contract.
    #[serde(alias = "MAIN")]
    Staff,
    /// A gig specialist of Дія Сіті.
    Gig,
    /// A civil contract (ЦПХ) or a ФОП contractor.
    #[serde(alias = "GPH")]
    Contractor,
}

/// `vol.customers`: a customer of the volume layer with its contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolCustomer {
    pub cp: Id,
    pub contract: Id,
    pub kind: CustomerKind,
    /// Days of the payment term.
    pub pay_days: u32,
    pub pay_profile: PayProfile,
    /// The customer's weight in sales (Zipf-like).
    pub weight: u32,
    /// The discount in per mille (0, 30, 50, 70).
    pub discount: u32,
}

impl VolList for VolCustomer {
    const KEY: &'static str = "vol.customers";
}

/// `vol.suppliers`: a supplier of the volume layer with its contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolSupplier {
    pub cp: Id,
    pub contract: Id,
    pub kind: SupplierKind,
    /// The item group it supplies (`VolItem::group`); empty for services.
    pub group: String,
    pub pay_days: u32,
    /// The contract currency (ISO code) for a nonresident; `None` means hryvnias.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
}

impl VolList for VolSupplier {
    const KEY: &'static str = "vol.suppliers";
}

/// `vol.items`: goods of the volume layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolItem {
    pub item: Id,
    pub group: String,
    /// The sale price without VAT at the start.
    pub price: Amount,
    /// The purchase cost without VAT at the start.
    pub cost: Amount,
    /// The pack: quantities are its multiples.
    pub pack: Qty,
    /// The item's weight in sales.
    pub weight: u32,
}

impl VolList for VolItem {
    const KEY: &'static str = "vol.items";
}

/// `vol.services`: services of the volume layer (sold or bought).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolService {
    pub item: Id,
    pub group: String,
    pub price: Amount,
    pub cost: Amount,
    pub weight: u32,
}

impl VolList for VolService {
    const KEY: &'static str = "vol.services";
}

/// `vol.staff`: a person on the payroll of the volume layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolStaff {
    pub employee: Id,
    pub person: Id,
    pub division: Id,
    pub position: Id,
    pub salary: Amount,
    pub hired: NaiveDate,
    pub kind: StaffKind,
    /// The day of dismissal, once a part dismissed the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dismissed: Option<NaiveDate>,
}

impl VolList for VolStaff {
    const KEY: &'static str = "vol.staff";
}

/// `vol.receivables`: what a customer owes for a document of the volume layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Receivable {
    pub doc: Id,
    pub cp: Id,
    pub contract: Id,
    pub amount: Amount,
    pub due: NaiveDate,
    pub profile: PayProfile,
}

impl VolList for Receivable {
    const KEY: &'static str = "vol.receivables";
}

/// `vol.payables`: what the organization owes a supplier for a document of the volume layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Payable {
    pub doc: Id,
    pub cp: Id,
    pub contract: Id,
    pub amount: Amount,
    pub due: NaiveDate,
}

impl VolList for Payable {
    const KEY: &'static str = "vol.payables";
}

/// `vol.retail_sales`: a Z-report of a volume shop. Its cash part stays in the shop's cash desk
/// until it is collected, its card part on 333 until the acquirer pays it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZReport {
    pub doc: Id,
    pub date: NaiveDate,
    pub store: Id,
    /// The shop's cash desk the cash part is in.
    pub desk: Id,
    pub cash: Amount,
    /// The card part, on 333 until the acquirer pays it.
    pub card: Amount,
}

impl VolList for ZReport {
    const KEY: &'static str = "vol.retail_sales";
}

/// `vol.material_demand`: what a volume part plans to consume of a material a month (the
/// bakery's specifications × its batches): the purchases keep that much in stock, not only what
/// was consumed (a batch is cut to the scarcest material, so the consumption alone would shrink
/// with the stock); a material of a recipe ([`VolRecipe`]) too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialDemand {
    pub item: Id,
    /// The quantity a month at the scale of the mode; in a recipe — of 100 pieces.
    pub qty: Qty,
}

impl VolList for MaterialDemand {
    const KEY: &'static str = "vol.material_demand";
}

/// `vol.recipes`: what a volume product is made of — the materials of 100 pieces, the main one
/// first (the specification of the production part).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolRecipe {
    pub product: Id,
    /// The materials with their quantities of 100 pieces, in the units of their cards.
    pub materials: Vec<MaterialDemand>,
}

impl VolList for VolRecipe {
    const KEY: &'static str = "vol.recipes";
}

impl Demo<'_, '_> {
    /// The list of `T` (empty when no part wrote it), in the order it was written.
    pub fn vol<T: VolList>(&self) -> Result<Vec<T>> {
        self.list_of(T::KEY)
    }

    /// Appends to the list of `T`.
    pub fn vol_push<T: VolList>(&mut self, value: &T) -> Result<()> {
        self.push(T::KEY, value)
    }

    /// Replaces the list of `T`.
    pub fn vol_set<T: VolList>(&mut self, values: &[T]) -> Result<()> {
        self.put(T::KEY, values)
    }

    /// Takes the list of `T` away (a part that settles some receivables takes them, pays the
    /// due ones and puts the rest back with [`Demo::vol_set`]).
    pub fn vol_take<T: VolList>(&mut self) -> Result<Vec<T>> {
        match self.take(T::KEY) {
            None => Ok(Vec::new()),
            Some(v) => serde_json::from_value(v).map_err(|e| {
                Error::internal(format!(
                    "демо-шаблон {}: список «{}» не прочитано: {e}",
                    self.template,
                    T::KEY
                ))
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_serialize_as_the_contract_names_them() {
        let r = Receivable {
            doc: Id::from_u128(1),
            cp: Id::from_u128(2),
            contract: Id::from_u128(3),
            amount: "1200.50".parse().unwrap(),
            due: NaiveDate::from_ymd_opt(2026, 3, 10).unwrap(),
            profile: PayProfile::Late,
        };
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(v["profile"], "LATE");
        assert_eq!(v["due"], "2026-03-10");
        assert_eq!(serde_json::from_value::<Receivable>(v).unwrap(), r);
        assert_eq!(<VolStaff as VolList>::KEY, "vol.staff");
        assert_eq!(role("wh", 2), "wh.vol.2");
    }
}
