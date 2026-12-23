//! The figures that the accounting core provides for the tree of related documents (the extension
//! point [`crate::platform::links::figures::RelatedFigures`]): the payment of an invoice for
//! payment through the port [`InvoicePayments`], with the same convention as the signal and the
//! report «Рахунки покупцям без оплати», and the documents that settled a document's debt in the
//! order of settlement within the contract ([`crate::settlements::allocation`]).

use kernel::Amount;

use crate::accounting::caps::Cap;
use crate::accounting::ports::InvoicePayments;
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::Result;
use crate::platform::links::figures::{RelatedFigures, Settled, SettledCache};

/// The core's provider of these figures.
pub(crate) struct AccountingFigures;

impl RelatedFigures for AccountingFigures {
    fn paid(&self, ctx: &ReadCtx<'_>, doc: &Document) -> Result<Option<Amount>> {
        if !ctx
            .app()
            .document_has(&doc.doc_type, Cap::InvoiceForPayment)
        {
            return Ok(None);
        }
        // If there is no provider, the build has no payment documents, so nothing is paid.
        Ok(Some(match ctx.port::<dyn InvoicePayments>() {
            Some(p) => p.paid_for(ctx, doc)?,
            None => Amount::ZERO,
        }))
    }

    fn settlements(
        &self,
        ctx: &ReadCtx<'_>,
        doc: &Document,
        cache: &mut SettledCache,
    ) -> Result<Vec<Settled>> {
        use crate::settlements::allocation::{keys_of, of_key};
        let mut out = Vec::new();
        for dims in keys_of(ctx, doc)? {
            let key = format!("{}|{dims:?}", doc.org);
            let pairs = match cache.get(&key) {
                Some(p) => p,
                None => {
                    let pairs = of_key(ctx, &doc.org, &dims)?
                        .into_iter()
                        .map(|s| Settled {
                            debt: s.debt,
                            by: s.by,
                            amount: s.amount,
                        })
                        .collect();
                    cache.put(key, pairs)
                }
            };
            out.extend(
                pairs
                    .iter()
                    .filter(|s| s.debt == doc.id || s.by == doc.id)
                    .cloned(),
            );
        }
        Ok(out)
    }
}

/// Declares the point (the core owns it) and provides it.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.app().core().point::<dyn RelatedFigures>();
    app.contribute::<dyn RelatedFigures>(AccountingFigures);
}
