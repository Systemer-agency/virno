//! `assets.card.get {asset, date?}` — the state of a fixed or intangible asset at the end of a day:
//! cost, accumulated depreciation, book value, tax data.

use engine::access::CatAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;
use engine::usecase::Target;

use crate::queries::card_state::{CardState, card_state};

engine::input! {
    /// `{asset, date?}` of the asset methods.
    #[derive(Debug)]
    pub struct AssetDateInput {
        asset: ["required", "uuid"],
        date: "date",
    }
}

pub struct CardGet;

impl Query for CardGet {
    const NAME: &'static str = "assets.card.get";
    /// Reading the state of an asset card needs `READ` on the card (`fixed_asset`, the catalog of
    /// the core).
    const ACCESS: Access = Access::catalog(CatAction::Read, Target::Id("asset"));
    const DESCRIPTION: &'static str =
        "Стан необоротного активу на дату: вартість, знос, податкові дані";
    /// No such asset (1004); the card has no organization (1006).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    /// A fast read: the card, the movements of the asset by its key, the balances of its
    /// accounts by the first subconto from the folds.
    type Speed = engine::usecase::Fast;
    type Input = AssetDateInput;
    type Output = CardState;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: AssetDateInput,
        ctx: &dyn engine::InteractiveReads,
    ) -> Result<CardState> {
        card_state(ctx, &input.asset, input.date.map(Valid::into_inner))
    }
}
