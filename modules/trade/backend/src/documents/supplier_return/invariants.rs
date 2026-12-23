//! Invariants of «Повернення товарів постачальнику» over its structure
//! (`engine::typed::DocInvariants`): the rows, a shop at sale prices, the supplier's contract and
//! the receipt the goods are returned from. The pipeline runs them on posting with the generic
//! checks, reporting all errors together (1001).

use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants};

use super::model::{
    SupplierReturn, SupplierReturnGoodsRowDraft, SupplierReturnHeader, SupplierReturnTables,
};
use crate::documents::codes::SUPPLIER_RETURN;
use crate::documents::common::{
    Side, check_base, check_lines, collect, line_draft, load_deal, no_rows, refuse_free_rows,
};
use crate::ports::retail_pricing::refuse_sale_store;

line_draft!(SupplierReturnGoodsRowDraft);

/// The hint for a supplier return's goods row with the price 0,00.
pub const FREE_RETURN_HINT: &str = "повернення без ціни не проводиться: вкажіть ціну, за якою товар отримано (з документа надходження). Якщо повертаєте товар, отриманий безоплатно (бонус постачальника, оприбуткований документом «Безоплатне отримання запасів»), цим документом його не оформлюють: розрахунків з постачальником і податкового кредиту з ПДВ за ним не було. Передайте його документом «Безоплатна передача запасів» з отримувачем — постачальником: він спише товар за собівартістю на субрахунок 949 і нарахує податкові зобов'язання з ПДВ (п. 188.1 ПКУ)";

/// Read as a draft: its errors are reported together with the generic ones.
impl DocInvariants for SupplierReturn {
    type Reading = DocDraft<SupplierReturn>;

    // Invariants run when the document is saved or posted (Phase::Commit), with posting reads.
    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (h, goods) = (SupplierReturnHeader::F, SupplierReturnTables::F.goods);
        if doc.tables.goods.is_empty() {
            errors.push(no_rows(goods, false));
        }
        check_lines(ctx, doc.doc.date, goods, &doc.tables.goods, errors)?;
        // A receipt at 0,00 is not posted, so a return at 0,00 is a missed price or the return of
        // bonus goods received free, with no payable and no tax credit (НП(С)БО 9 п. 9;
        // provisionally, such a return takes the form of the mirror free document).
        refuse_free_rows(goods, &doc.tables.goods, FREE_RETURN_HINT, errors);
        refuse_sale_store(
            ctx,
            &doc.doc.org,
            &doc.doc.doc_type,
            h.warehouse,
            doc.header.warehouse,
            errors,
        )?;
        collect(
            errors,
            load_deal(
                ctx,
                &doc.doc,
                Side::Supplier,
                h.counterparty.name(),
                h.contract.name(),
            ),
        )?;
        if let Some(receipt) = doc.header.receipt {
            let receipt = ctx.document(&receipt.id())?;
            check_base(
                ctx,
                &doc.doc,
                &receipt,
                h.receipt.name(),
                "надходження",
                SUPPLIER_RETURN,
                errors,
            )?;
        }
        Ok(())
    }
}
