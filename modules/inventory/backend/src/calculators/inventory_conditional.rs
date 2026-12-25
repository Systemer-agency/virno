//! VAT liabilities of a conditional supply of written-off stock.
//!
//! **Basis.** п. 198.5 ПКУ, пп. «г»: a VAT payer who used goods outside its business activity after
//! including their input VAT in the tax credit charges tax liabilities as on a supply and draws up
//! a consolidated tax invoice by the end of the month (reason type 13, the recipient is the payer
//! itself; Порядок заповнення ПН, наказ МФУ від 31.12.2015 № 1307). The base is not lower than the
//! purchase price of the goods (п. 189.1 ПКУ). The tax service treats a shortage beyond the norms
//! of natural loss that is not confirmed by documents of destruction, theft or force majeure as
//! such use (ЗІР, категорія 101.04 «об'єкт оподаткування», the consultation on write-offs within
//! and beyond the norms of natural loss, checked on zir.tax.gov.ua in 11.2026; the category 101.07
//! cited before is (unverified)).
//!
//! **What the calculator does.** The calculator is the conditional supply of the core
//! (`engine::vat::conditional::ConditionalSupply`) on `stock` under the code of this module. For
//! every posted `inventory.stock_writeoff` with «Нараховувати ПЗ (п. 198.5 ПКУ)» (its costing
//! requests carry [`attrs`]), it reads, row by row, the cost `inventory.costing` wrote off and
//! books per row:
//!
//! * Dt <the expense account of the row> (with the subconto of the row: expense item, division,
//!   product) Ct 643 «Податкові зобов'язання»: the VAT on `max(cost, the base entered in the row)`
//!   at the VAT rate of the item;
//!
//! and, per VAT rate, a `vat_events` movement `direction = out`, `event = conditional` with
//! `amountWithVat` = base + VAT, `vatAmount`, `rateBp`, `attrs = {vatRate, docType, base}`, without
//! a counterparty or contract. This is the event of the consolidated tax invoice of type 13 that
//! `mod-vat` draws up on the last day of the month (its registration books Dt 643 Ct 641, line 4.1
//! of the VAT return). Items at the zero rate or exempt from VAT carry no liabilities. The same
//! mechanism serves the shortage at a processor of `mod-consignment`, and the calculator of
//! `mod-fuel` shares it.

use engine::stock::register::StockRecord;
use engine::vat::conditional::ConditionalSupply;
pub use engine::vat::conditional::{ATTR, ConditionalLine, EVENT, attrs, liability, line_of};

/// Source code of the calculator's entries and movements.
pub const CODE: &str = "inventory.conditional";

/// The module's calculator: the core's conditional supply on `stock`.
pub const CALCULATOR: ConditionalSupply = ConditionalSupply {
    code: CODE,
    registers: &[StockRecord::CODE],
    // The classes its runs read (`Calculator::reads`, checked by the run).
    reads: engine::Reads {
        info: &[
            "accounting_policy",
            engine::rule_start::RULE_START,
            "tax_status",
        ],
        // The organization, and the contracts of the supplies of a month (a service supplied abroad
        // is not an object of VAT, `supplyPlaceAbroad`). The ст. 199 ПКУ share computed from the
        // books reads them across the documents (`supply_figures`; a classified catalog, so a
        // change of a field the books read replays every key of the organization).
        cards: &["contract", "organization"],
        posted_cards: &["counterparty", "tax"],
        // The ЄРПН registrations of the organization's decreasing adjustments (a table of the
        // module `vat`, when it is in the build). The ст. 199 ПКУ share of a «Частково…» purchase
        // reads them across the documents (`TaxInvoicesPort::purchase_credit` → `taxable_share` →
        // `supply_figures`).
        tables: &["pri_vat_erpn_statuses"],
        document_tables: &[],
    },
};

#[cfg(test)]
mod tests {
    use super::*;
    use engine::prelude::*;
    use engine::testing::amount;

    #[test]
    fn attributes_round_trip() {
        let req = CostingRequest::new(
            engine::typed::Ref::new(Id::new()),
            engine::typed::Ref::new(Id::new()),
            Qty::from_int(1),
            "947",
        )
        .with(&attrs(engine::vat::VatRate::Twenty, Some(amount("600"))));
        assert_eq!(
            line_of(&req).unwrap(),
            Some(ConditionalLine {
                rate: engine::vat::VatRate::Twenty,
                min_base: Some(amount("600"))
            })
        );
        let plain = CostingRequest::new(
            engine::typed::Ref::new(Id::new()),
            engine::typed::Ref::new(Id::new()),
            Qty::from_int(1),
            "947",
        );
        assert_eq!(line_of(&plain).unwrap(), None);
        assert_eq!(ATTR, "conditionalSupply");
        assert_eq!(EVENT, "CONDITIONAL");
        let rates = engine::testing::vat_rates_on(kernel::date!(2026, 1, 1));
        assert!(liability(&rates, &line_of(&req).unwrap().unwrap(), amount("1")).is_some());
    }
}
