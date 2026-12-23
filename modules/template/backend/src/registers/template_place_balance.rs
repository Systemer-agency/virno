//! Register `template.place_balance` «Цінності на відповідальному зберіганні за місцями», a balance
//! register: the quantity of every item held at every storage place.
//!
//! **Why a second register, and why a calculator writes it.** `template.balance` follows the
//! sub-account 023 exactly: its key is the subconto of the account (owner, item), so its mirror can
//! compare it with the books. The place is a fact about the warehouse, not about the account, so it
//! lives here, derived from the movements of `template.balance` and the place of the act that wrote
//! them (`crate::calculators::template_place_balance`). Because it is derived, it can never
//! disagree with the acts: the core recalculates it whenever they change (a repost, an unposting, a
//! new act in the past), and its rule `template.place_balance.incremental_equals_full` checks that
//! the incremental rows equal a full recalculation. No document moves it, and it has no mirror: the
//! account has no place.

use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

use crate::model::catalogs::TemplateItem;

/// A record of `template.place_balance`: the place and the item (the dimensions), the quantity
/// (the resource).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "template.place_balance",
    label = "Цінності на відповідальному зберіганні за місцями",
    balance
)]
pub struct TemplatePlaceRecord {
    #[dim(label = "Місце зберігання")]
    pub place: Option<Ref<TemplateItem>>,
    #[dim(label = "Цінність")]
    pub item: Option<Ref<Item>>,
    #[resource(label = "Кількість")]
    pub qty: Qty,
}
