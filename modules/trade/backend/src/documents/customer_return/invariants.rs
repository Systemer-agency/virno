//! The invariants of «Повернення товарів від покупця», checked on its structure
//! (`engine::typed::DocInvariants`): the rows and their cost, a shop at sale prices, the buyer's
//! contract and the sale whose goods it returns. The pipeline runs them on posting together with
//! the generic checks and reports all errors at once (1001).

use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants};

use super::model::{
    CustomerReturn, CustomerReturnGoodsRow, CustomerReturnGoodsRowDraft, CustomerReturnHeader,
    CustomerReturnTables,
};
use crate::documents::codes::CUSTOMER_RETURN;
use crate::documents::common::{
    Side, check_base, check_lines, collect, line_draft, load_deal, no_rows, refuse_free_rows,
};
use crate::ports::retail_pricing::refuse_sale_store;

line_draft!(CustomerReturnGoodsRowDraft);

/// The hint for a goods row of a customer return priced at 0,00.
pub const FREE_RETURN_HINT: &str = "повернення без ціни не проводиться: вкажіть ціну, за якою товар продано (з документа реалізації). Якщо покупець повертає товар, отриманий безоплатно (бонус, переданий документом «Безоплатна передача запасів»), це не повернення проданого: доходу за ним не було. Оприбуткуйте його документом «Безоплатне отримання запасів» за справедливою вартістю (НП(С)БО 9, п. 12). Податкові зобов'язання з ПДВ, нараховані під час передачі, той документ не зменшує: розрахунки коригування до податкових накладних (п. 192.1 ПКУ) складіть окремо";

/// Read as a draft: its errors are reported together with the generic ones.
impl DocInvariants for CustomerReturn {
    type Reading = DocDraft<CustomerReturn>;

    // Invariants run when the document is saved or posted (Phase::Commit), with posting reads.
    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (h, goods) = (CustomerReturnHeader::F, CustomerReturnTables::F.goods);
        let rows = &doc.tables.goods;
        if rows.is_empty() {
            errors.push(no_rows(goods, false));
        }
        check_lines(ctx, doc.doc.date, goods, rows, errors)?;
        // A sale at 0,00 is not posted, so a return at 0,00 is either a missed price or a return of
        // bonus goods, which were never sold (НП(С)БО 15 п. 7; the form of such a return is
        // provisionally the mirror free document).
        refuse_free_rows(goods, rows, FREE_RETURN_HINT, errors);
        for (i, row) in rows.iter().enumerate() {
            if row.cost.is_some_and(Amount::is_negative) {
                errors.push(goods.row_error(
                    i,
                    CustomerReturnGoodsRow::F.cost,
                    "собівартість не може бути від'ємною",
                ));
            }
        }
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
                Side::Customer,
                h.counterparty.name(),
                h.contract.name(),
            ),
        )?;
        if let Some(sale) = doc.header.sale {
            let sale = ctx.document(&sale.id())?;
            check_base(
                ctx,
                &doc.doc,
                &sale,
                h.sale.name(),
                "реалізації",
                CUSTOMER_RETURN,
                errors,
            )?;
        }
        Ok(())
    }
}
