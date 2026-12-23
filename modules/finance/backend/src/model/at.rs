//! The moment at which a contract's state is read: a bound on the timeline and an excluded
//! recorder, the document being previewed or posted.

use chrono::NaiveDate;
use engine::prelude::*;

/// The moment a state is read at, and a recorder left out (the document being previewed).
#[derive(Debug, Clone, Copy)]
pub struct At {
    pub bound: MomentBound,
    pub exclude: Option<Id>,
}

impl At {
    pub fn end_of(date: NaiveDate) -> At {
        At {
            bound: MomentBound::end_of_day(date),
            exclude: None,
        }
    }

    pub fn new(bound: MomentBound, exclude: Option<Id>) -> At {
        At { bound, exclude }
    }

    pub(crate) fn exclude(&self) -> Exclude {
        match self.exclude {
            Some(id) => Exclude::recorder(id),
            None => Exclude::none(),
        }
    }
}
