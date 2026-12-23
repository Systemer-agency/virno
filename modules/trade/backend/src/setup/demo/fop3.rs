//! `demo_fop3`: the service acts of the sole proprietor and the coworking act (the timeline is in
//! `mod-demo/src/templates/fop3.rs`).
//!
//! In volume modes the coworking repeats every month of every year (at the month end, as with the
//! volume off). The story has its own acts, in the story year only; later years get their acts from
//! the volume layer (`volume.rs`).

use engine::acc;
use engine::analytics::CostAddress;
use engine::demo::{Demo, DemoPart, id_of};
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref};

use super::{one, price_of, service_row};
use crate::documents::purchase_receipt::model::{
    PurchaseReceipt, PurchaseReceiptHeader, PurchaseReceiptTables, ReceiptServiceRow,
};
use crate::documents::sales_invoice::model::{
    SalesInvoice, SalesInvoiceHeader, SalesInvoiceTables,
};

const T: &str = "demo_fop3";

/// Monthly rent of the workplace in the coworking (not a VAT payer).
const RENT: i64 = 4000;

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::month(T, 30, "Акт коворкінгу", coworking).multi_year())
        .demo(DemoPart::month(T, 60, "Акти наданих послуг", acts).multi_year());
}

/// The coworking: the act on the 1st (paid on the 3rd by the cash module).
fn coworking(demo: &mut Demo<'_, '_>) -> Result<()> {
    let m = demo.month;
    let (cp, contract, rent) = (
        demo.r("cp.cowork")?,
        demo.r("contract.cowork")?,
        demo.r("item.rent")?,
    );
    let d1 = demo.day(1)?;
    let expense = demo.by_code(ExpenseItem::CODE, "rent")?;
    let f = PurchaseReceiptHeader::F;
    let header = Body::new()
        .set(f.counterparty, Ref::new(cp))
        .set(f.contract, Ref::new(contract))
        .set(f.supplier_number, format!("А-{m:02}"))
        .set(f.supplier_date, d1);
    let row = service_row(rent, one(), Price::from_int(RENT)).set(
        ReceiptServiceRow::F.expense,
        CostAddress::by_kind(
            acc::ADMINISTRATIVE_EXPENSES.account(),
            [(ExpenseItem::CODE, expense)],
        )?,
    );
    let receipt = demo.post_new(
        PurchaseReceipt::CODE,
        d1,
        header.into(),
        Body::new()
            .table(PurchaseReceiptTables::F.services, [row])
            .into(),
    )?;
    // The amount as text (`"4000"`): the cash part pays it in the form it is left in.
    demo.put(
        "payable.cowork",
        json!({"doc": id_of(&receipt)?, "amount": RENT.to_string()}),
    )
}

/// An act of services rendered to a customer.
struct Act {
    month: u32,
    day: u32,
    /// The role of the customer (`cp.<party>`, `contract.<party>`).
    party: &'static str,
    price: &'static str,
}

const ACTS: &[Act] = &[
    Act {
        month: 1,
        day: 31,
        party: "alfa",
        price: "33000",
    },
    Act {
        month: 2,
        day: 3,
        party: "beta",
        price: "12345.67",
    },
    Act {
        month: 3,
        day: 20,
        party: "client",
        price: "1000",
    },
    Act {
        month: 3,
        day: 31,
        party: "beta",
        price: "150000",
    },
    Act {
        month: 6,
        day: 30,
        party: "beta",
        price: "7654.33",
    },
    Act {
        month: 7,
        day: 31,
        party: "beta",
        price: "60000",
    },
    Act {
        month: 8,
        day: 31,
        party: "client",
        price: "2000",
    },
    Act {
        month: 9,
        day: 30,
        party: "beta",
        price: "90000",
    },
    Act {
        month: 11,
        day: 30,
        party: "beta",
        price: "120000",
    },
];

fn acts(demo: &mut Demo<'_, '_>) -> Result<()> {
    let development = demo.r("item.development")?;
    let acts: Vec<&Act> = ACTS.iter().filter(|a| demo.once(a.month)).collect();
    for act in acts {
        let cp = demo.r(&format!("cp.{}", act.party))?;
        let contract = demo.r(&format!("contract.{}", act.party))?;
        let date = demo.day(act.day)?;
        let f = SalesInvoiceHeader::F;
        let header = Body::new()
            .set(f.counterparty, Ref::new(cp))
            .set(f.contract, Ref::new(contract));
        let row = service_row(development, one(), price_of(act.price)?);
        let tables = Body::new().table(SalesInvoiceTables::F.services, [row]);
        demo.post_new(SalesInvoice::CODE, date, header.into(), tables.into())?;
    }
    Ok(())
}
