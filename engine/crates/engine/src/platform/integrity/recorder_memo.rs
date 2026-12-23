//! Data about a recorder that the document rules of one check would otherwise read more than once:
//! the costing requests of a recorder are read once per check and shared
//! (`engine.costing_requests_valued` judges every recorder, `inventory.return_cost_from_sale` every
//! recorder and the sale a return names). The rules of a check only read the database, so the
//! requests stay valid for the whole check.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use kernel::Id;

use super::CheckCtx;
use crate::error::Result;
use crate::platform::document::StoredCostingRequest;

/// The costing requests of a check by recorder.
type Requests = RefCell<HashMap<Id, Rc<Vec<StoredCostingRequest>>>>;

impl CheckCtx<'_> {
    /// [`crate::ctx::ReadCtx::recorder_costing_requests`] read once per check and recorder.
    pub fn recorder_costing_requests(
        &self,
        recorder: &Id,
    ) -> Result<Rc<Vec<StoredCostingRequest>>> {
        let memo =
            self.shared_typed::<Requests>("engine.recorder_costing_requests", Default::default);
        if let Some(r) = memo.borrow().get(recorder) {
            return Ok(Rc::clone(r));
        }
        let requests = Rc::new(self.read.recorder_costing_requests(recorder)?);
        memo.borrow_mut().insert(*recorder, Rc::clone(&requests));
        Ok(requests)
    }
}
