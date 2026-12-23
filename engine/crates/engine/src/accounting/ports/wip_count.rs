//! The port of the work in progress recorded by an inventory count (НП(С)БО 9 «Запаси» п. 6: the
//! work in progress of services is the costs of the unfinished services for which the enterprise
//! has not recognized revenue yet), and the key of a cost object on 23.
//!
//! The closing step `closing.services_cost` of the closing module writes off to 903 the costs on 23
//! of the services whose revenue is recognized (НП(С)БО 16 п. 7, 11). The amount that an inventory
//! count says stays on 23 takes priority over the step's own calculation, even when it is 0,00. The
//! counts come through this port: the closing module contributes its document «Інвентаризація
//! незавершених послуг» (for an organization without the production module), and the production
//! module its «Інвентаризація незавершеного виробництва». The arity is `Many`: the step sums the
//! contributions and names no module.
//!
//! **The key of a cost object.** One place says how the costs of 23 and 24, the revenue of 70x and
//! a row of a count are matched: [`cost_object_key`] (a side of 23, 24), [`revenue_object_key`] (a
//! side of 70x) and [`counted_object_key`] (a row of a count). They read a side
//! ([`crate::gl::SideRead`]) in one order: **the cost object** (`*_carrier`, an item of «Об'єкти
//! аналітики» of a type that may be a cost object) → **the item** of the subconto «Номенклатура»
//! (the kind of the product or the service, an analytics of the account by the norm) → **the pool**
//! «без об'єкта». Two types that may be cost objects are not told apart, and the set of a side is
//! never read. The constructor of [`CostObjectKey`] is private: only these three functions make a
//! key.
//!
//! ```
//! use engine::gl::SideRead;
//! use engine::ports::{cost_object_key, counted_object_key};
//! let row = [Some("salary".to_string()), None, None];
//! assert_eq!(cost_object_key(&SideRead::slots(&row)), counted_object_key(None, None));
//! ```
//!
//! A key built around the functions does not compile: see the seal
//! `engine-seal/tests/seal_ui/cost_object_key_forged.rs` (the rule `witness-types`).

use kernel::{Amount, Date, Id};

use crate::accounting::analytics::object::AnalyticObject;
use crate::error::Result;
use crate::gl::SideRead;
use crate::kinds::Item;
use crate::posting::PostingReads;
use crate::typed::Ref;

/// What a key is made of, in the order of the closing (condition 6).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum KeyOf {
    /// The cost object of the side (`*_carrier`).
    CostObject(Id),
    /// The item of the subconto «Номенклатура» (a service, a product), without a cost object.
    Item(String),
    /// Neither: the pool «без об'єкта».
    Pool,
}

/// The object of costs of a side: its cost object, else its item, else the pool «без об'єкта».
/// Made only by [`cost_object_key`], [`revenue_object_key`] and [`counted_object_key`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CostObjectKey {
    of: KeyOf,
}

/// What a key names, for reading only (never for building one); see [`CostObjectKey::of`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRef<'a> {
    /// A cost object: its card holds the contract and the price.
    CostObject(&'a Id),
    /// An item (service, project) of the subconto «Номенклатура» of an organization without a
    /// cost object on the side.
    Item(&'a str),
    /// The pool «без об'єкта».
    Pool,
}

impl CostObjectKey {
    /// What the key names.
    pub fn of(&self) -> KeyRef<'_> {
        match &self.of {
            KeyOf::CostObject(id) => KeyRef::CostObject(id),
            KeyOf::Item(item) => KeyRef::Item(item),
            KeyOf::Pool => KeyRef::Pool,
        }
    }

    /// The cost object of the key.
    pub fn cost_object(&self) -> Option<&Id> {
        match &self.of {
            KeyOf::CostObject(id) => Some(id),
            KeyOf::Item(_) | KeyOf::Pool => None,
        }
    }

    /// The item (service, project) of a key without a cost object.
    pub fn item(&self) -> Option<&str> {
        match &self.of {
            KeyOf::Item(item) => Some(item),
            KeyOf::CostObject(_) | KeyOf::Pool => None,
        }
    }

    /// Whether the key names an object (not the pool «без об'єкта»).
    pub fn is_assigned(&self) -> bool {
        !matches!(self.of, KeyOf::Pool)
    }
}

/// The index of the subconto «Номенклатура» of 23 and 24 (Інструкція № 291; the chart: «Стаття
/// витрат · Підрозділ · Номенклатура»).
const PRODUCTION_ITEM: usize = 2;
/// The index of the subconto «Номенклатура» of 70, 701–703 (the only subconto of revenue).
const REVENUE_ITEM: usize = 0;

/// The key of a side of 23 or 24 (`[стаття витрат, підрозділ, номенклатура]`, the cost object).
pub fn cost_object_key(side: &SideRead<'_>) -> CostObjectKey {
    of_side(side.carrier, side.sub[PRODUCTION_ITEM].as_deref())
}

/// The key of a side of revenue (70, 701–703): the cost object, else the item sold.
pub fn revenue_object_key(side: &SideRead<'_>) -> CostObjectKey {
    of_side(side.carrier, side.sub[REVENUE_ITEM].as_deref())
}

/// The key of a row of an inventory count: its «Об'єкт витрат», else its «Продукція, послуга», else
/// the pool «без об'єкта».
pub fn counted_object_key(
    object: Option<Ref<AnalyticObject>>,
    item: Option<Ref<Item>>,
) -> CostObjectKey {
    let object = object.map(|o| o.id());
    let item = item.map(|i| i.id().to_string());
    of_side(object.as_ref(), item.as_deref())
}

fn of_side(carrier: Option<&Id>, item: Option<&str>) -> CostObjectKey {
    let of = match (carrier, item.filter(|s| !s.is_empty())) {
        (Some(id), _) => KeyOf::CostObject(*id),
        (None, Some(item)) => KeyOf::Item(item.to_string()),
        (None, None) => KeyOf::Pool,
    };
    CostObjectKey { of }
}

/// Why a count writes off all of an object's work in progress to the cost of sales, regardless of
/// the month's revenue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WipWriteOff {
    /// The contract is completed and its revenue was recognized earlier, so the costs that arrived
    /// after it (a subcontractor's act of the next month) are matched with that revenue (НП(С)БО 16
    /// п. 7).
    Completed,
    /// The recovery of the costs is not probable: «дохід не визнається, а зазнані витрати
    /// визнаються витратами звітного періоду» (НП(С)БО 15 п. 14).
    Unrecoverable,
}

/// The work in progress of one object by a posted count.
#[derive(Debug, Clone, PartialEq)]
pub struct CountedWip {
    pub key: CostObjectKey,
    /// The amount that stays on 23 (not negative). In a month with revenue the step writes off the
    /// rest of the object.
    pub amount: Amount,
    /// The count writes off the whole work in progress of the object instead.
    pub write_off: Option<WipWriteOff>,
}

/// A source of work-in-progress counts.
#[engine_macros::scoped]
pub trait WipCount: Send + Sync {
    /// The work in progress of `org` by the counts posted within `from..=to` (the month being
    /// closed): for each object, the latest posted count of the period that names it.
    fn counted(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<Vec<CountedWip>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> Id {
        Id::parse(&format!("00000000-0000-4000-8000-0000000000{n:02}")).unwrap()
    }

    #[test]
    fn the_key_is_the_item_of_23_and_of_the_revenue() {
        let item = "a3f1".to_string();
        let row23 = [
            Some("salary".to_string()),
            Some("dev".to_string()),
            Some(item.clone()),
        ];
        let row703 = [Some(item.clone()), None, None];
        let key = cost_object_key(&SideRead::slots(&row23));
        assert_eq!(key, revenue_object_key(&SideRead::slots(&row703)));
        assert!(key.is_assigned());
        assert_eq!(key.item(), Some("a3f1"));
        assert_eq!(key.of(), KeyRef::Item("a3f1"));
    }

    #[test]
    fn a_row_without_an_item_is_the_pool() {
        let row23 = [Some("salary".to_string()), Some("dev".to_string()), None];
        let empty = [None, None, Some(String::new())];
        let key = cost_object_key(&SideRead::slots(&row23));
        assert!(!key.is_assigned());
        assert_eq!(key, cost_object_key(&SideRead::slots(&empty)));
        assert_eq!(key, counted_object_key(None, None));
    }

    /// The order: the cost object comes first, whatever the item; two sides with one cost object
    /// and different items give one key.
    #[test]
    fn the_cost_object_comes_before_the_item() {
        let project = id(1);
        let a = [None, None, Some("service-a".to_string())];
        let b = [None, None, Some("service-b".to_string())];
        let side_a = SideRead {
            sub: &a,
            carrier: Some(&project),
        };
        let side_b = SideRead {
            sub: &b,
            carrier: Some(&project),
        };
        assert_eq!(cost_object_key(&side_a), cost_object_key(&side_b));
        assert_eq!(cost_object_key(&side_a).cost_object(), Some(&project));
        assert_eq!(cost_object_key(&side_a).item(), None);
        let rev = [Some("service-a".to_string()), None, None];
        let revenue = SideRead {
            sub: &rev,
            carrier: Some(&project),
        };
        assert_eq!(revenue_object_key(&revenue), cost_object_key(&side_a));
        let item = Id::parse("00000000-0000-4000-8000-000000000099").unwrap();
        assert_eq!(
            counted_object_key(Some(Ref::new(project)), Some(Ref::new(item))),
            cost_object_key(&side_a)
        );
    }
}
