//! Invariants of «Надходження на банківський рахунок» on its structure
//! (`engine::typed::DocInvariants`). They cover what only this type has beyond the checks shared by
//! the four money documents (`money_common::validate`): the amounts of «Відшкодування за
//! еквайрингом» (the bank reimburses the card sales held on 333 less its commission, Дт 311 Кт 333,
//! Дт 92 Кт 333). On posting the pipeline runs them right after those checks and reports all errors
//! together (1001).

use engine::cash::{Holder, HolderKind};
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants};

use super::model::{BankReceipt, BankReceiptHeader, BankReceiptOp, BankReceiptOpDraft};

/// The document is read as a draft, so a blank amount of card operations counts as zero and is
/// reported together with the generic errors.
impl DocInvariants for BankReceipt {
    type Reading = DocDraft<BankReceipt>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let Some(BankReceiptOpDraft::AcquiringSettlement {
            gross_amount,
            fee,
            period_from,
            period_to,
            ..
        }) = &doc.header.operation
        else {
            return Ok(());
        };
        let f = BankReceiptOp::F;
        // The money in transit from card sales is in hryvnias on 333, so the account must be a
        // hryvnia one (the shared checks report a holder that does not load).
        if let Some(account) = doc.header.bank_account {
            let holder = match Holder::load(
                ctx,
                HolderKind::Bank,
                &doc.doc.org,
                engine::cash::HolderRef::new(account.id()),
            ) {
                Ok(h) => Some(h),
                Err(Error::Validation { .. }) => None,
                Err(e) => return Err(e),
            };
            if holder.as_ref().is_some_and(Holder::is_foreign) {
                errors.push(BankReceiptHeader::F.bank_account.error("Відшкодування за еквайрингом зараховується на гривневий рахунок (кошти в дорозі — рахунок 333)"));
            }
        }
        // A blank amount counts as zero.
        let gross = gross_amount.filter(|g| g.is_positive());
        if gross.is_none() {
            errors.push(
                f.gross_amount
                    .error("Вкажіть суму операцій за платіжними картками (більшу за нуль)"),
            );
        }
        if fee.is_some_and(|x| x.is_negative()) {
            errors.push(f.fee.error("Комісія банку не може бути від'ємною"));
        } else if let (Some(gross), Some(fee)) = (gross, fee)
            && *fee >= gross
        {
            errors.push(
                f.fee
                    .error("Комісія банку має бути меншою за суму операцій за картками"),
            );
        }
        if let (Some(from), Some(to)) = (period_from, period_to) {
            if to < from {
                errors.push(
                    f.period_to
                        .error("Кінець періоду операцій раніший за початок"),
                );
            }
            if *to > doc.doc.date {
                errors.push(f.period_to.error(
                    "Період операцій за картками не може закінчуватися пізніше за дату зарахування",
                ));
            }
        }
        Ok(())
    }
}
