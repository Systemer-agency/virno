//! The communities of the objects, loaded once per calculation.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use engine::prelude::*;
use engine::typed::Ref;

use crate::model::catalogs::TerritorialCommunity;
use crate::model::objects::Community;

/// Communities by id, loaded once per run.
#[derive(Default)]
pub struct Communities(HashMap<Id, Community>);

impl Communities {
    pub fn get(
        &mut self,
        ctx: &dyn PostingReads,
        r: Ref<TerritorialCommunity>,
    ) -> Result<&Community> {
        let id = r.id();
        Ok(match self.0.entry(id) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(Community::load(ctx, &id)?),
        })
    }
}
