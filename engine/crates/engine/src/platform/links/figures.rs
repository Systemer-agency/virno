//! What the accounting core tells the tree of related documents about a document: how much of an
//! invoice for payment is paid (`payment: {paid, total}`, from the invoice payments port, by the
//! same rule as «Рахунки покупцям без оплати») and which documents settled a document's debt
//! without referring to it, by the settlement order within the contract (the group «За
//! розрахунками»). This is an extension point of the platform ([`Point`]): the platform knows no
//! accounting concepts, so the accounting core provides it (`engine::accounting`). Without a
//! provider a node has neither.

use std::sync::Arc;

use kernel::{Amount, Id};

use crate::app::{Accepts, Optional, Point};
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::Result;

/// The amounts of a node in the tree of related documents.
pub trait RelatedFigures: Send + Sync {
    /// The amount paid of `doc`, in the document currency, if it is an invoice for payment (its
    /// total is the node's total); `None` if it is not one.
    fn paid(&self, ctx: &ReadCtx<'_>, doc: &Document) -> Result<Option<Amount>>;

    /// The settlements that involve `doc` by the settlement order within the contract: the debts it
    /// closed and the documents that closed its debt. `cache` lives for one tree (one request), so
    /// the allocation of a key is computed only once for all its documents.
    fn settlements(
        &self,
        ctx: &ReadCtx<'_>,
        doc: &Document,
        cache: &mut SettledCache,
    ) -> Result<Vec<Settled>>;
}

/// The settlement allocations that a tree has read (one request): for each key the provider names
/// (the organization and the key of its register), all the pairs of that key.
#[derive(Debug, Default)]
pub struct SettledCache {
    keys: std::collections::HashMap<String, std::sync::Arc<Vec<Settled>>>,
}

impl SettledCache {
    /// The allocation of the key, if computed.
    pub fn get(&self, key: &str) -> Option<std::sync::Arc<Vec<Settled>>> {
        self.keys.get(key).cloned()
    }
    /// Keeps the allocation of the key.
    pub fn put(&mut self, key: String, pairs: Vec<Settled>) -> std::sync::Arc<Vec<Settled>> {
        let pairs = std::sync::Arc::new(pairs);
        self.keys.insert(key, pairs.clone());
        pairs
    }
}

/// A debt and the document that closed it, with the amount closed (in the contract currency).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    /// The document that raised the debt (a sale, a purchase).
    pub debt: Id,
    /// The document that closed it (a payment, an offset, a return, an advance).
    pub by: Id,
    pub amount: Amount,
}

// surface: the platform declares the extension point related_figures (the amounts of «Пов’язані
// документи»: how much of an invoice is paid, the settlements) and the accounting core fills it, so
// this is an extension point of the surface, not a crossing
impl Point for dyn RelatedFigures {
    type Item = dyn RelatedFigures;
    type Arity = Optional;
    const NAME: &'static str = "related_figures";
}

impl<T: RelatedFigures + 'static> Accepts<T> for dyn RelatedFigures {
    fn item(value: T) -> Arc<dyn RelatedFigures> {
        Arc::new(value)
    }
}
