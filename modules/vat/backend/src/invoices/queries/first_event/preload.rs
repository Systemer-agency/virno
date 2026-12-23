//! The movements of the first event of one organization and direction, read once for a pass that
//! calls [`super::load`] for many months and contracts ([`Preload::enter`]).

use super::*;

/// The movements of the first event of one organization and direction, read once for a pass that
/// calls [`load`] for many months and contracts ([`Preload::enter`]).
struct Preloaded {
    org: Id,
    direction: Direction,
    through: Moment,
    movements: Vec<StoredMovement>,
}

thread_local! {
    static PRELOADED: std::cell::RefCell<Option<std::rc::Rc<Preloaded>>> =
        const { std::cell::RefCell::new(None) };
}

/// The scope of a pass that reads the first event of `org` in `direction` through one moment many
/// times: «ПН не складено» calls [`load`] for every month of three years and every contract of
/// them. The movements are read once, and [`load`] through an earlier moment, of one contract or of
/// all, takes its part of them. Those are the same rows in the same order as the statement would
/// give (by moment, then id), so the events are the same. Nothing outlives the scope (results are
/// not cached). The first scope of a thread owns the movements, and a nested one changes nothing.
pub(crate) struct Preload {
    owner: bool,
}

impl Preload {
    /// Reads the movements of `org` in `direction` through the end of `through` for the scope.
    pub(crate) fn enter(
        ctx: &dyn PostingReads,
        org: &Id,
        direction: Direction,
        through: Date,
    ) -> Result<Preload> {
        if PRELOADED.with(|p| p.borrow().is_some()) {
            return Ok(Preload { owner: false });
        }
        let bound = MomentBound::end_of_day(through);
        let movements = ctx.movements(
            &MovementQuery::new(EVENTS, *org)
                .filter(DimFilter::new().eq(E.direction.name(), direction.code()))
                .through(bound),
        )?;
        let preloaded = Preloaded {
            org: *org,
            direction,
            through: bound.moment(),
            movements,
        };
        PRELOADED.with(|p| *p.borrow_mut() = Some(std::rc::Rc::new(preloaded)));
        Ok(Preload { owner: true })
    }
}

impl Drop for Preload {
    fn drop(&mut self) {
        if self.owner {
            PRELOADED.with(|p| *p.borrow_mut() = None);
        }
    }
}

/// The part of the preloaded movements that [`load_raw`] asks for; `None` if no scope holds them.
pub(super) fn preloaded(
    org: &Id,
    direction: Direction,
    through: MomentBound,
    only: Option<ContractKey>,
) -> Option<Vec<StoredMovement>> {
    let pre = PRELOADED.with(|p| p.borrow().clone())?;
    if pre.org != *org || pre.direction != direction || through.moment() > pre.through {
        return None;
    }
    // Matches the dimension filter of the statement: with `eq_opt`, a missing value adds no
    // condition.
    let same = |m: &StoredMovement, dim: &str, v: Option<Id>| {
        v.is_none_or(|v| m.row.dim(dim) == Some(v.to_string().as_str()))
    };
    Some(
        pre.movements
            .iter()
            .filter(|m| through.includes(m.moment))
            .filter(|m| match only {
                Some(k) => {
                    same(m, E.counterparty.name(), k.counterparty)
                        && same(m, E.contract.name(), k.contract)
                }
                None => true,
            })
            .cloned()
            .collect(),
    )
}
