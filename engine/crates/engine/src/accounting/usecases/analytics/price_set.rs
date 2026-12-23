//! `analytics.price.set {org, validFrom, costObject, price?}` sets «Ціна об'єкта витрат» from a
//! date: the total revenue of the object without VAT, or, if `price` is omitted, no price from that
//! date. The closing reads only this price. «Розподілити рядок», which splits a row of revenue
//! between stages, takes the prices of the stages at the date of the document (situation Ґ). The
//! checks are in `crate::platform::analytics::prices::set`.

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::kinds::Organization;
use crate::platform::analytics::prices;
use crate::typed::{AnyItemRef, Kind};
use crate::usecase::Command;

use super::price_list::{PriceListOutput, prices_of};

crate::input! {
    #[derive(Debug)]
    pub struct PriceSetInput {
        org: ["required", "uuid"],
        validFrom: ["required", "date"],
        costObject: ["required", "uuid"],
        price: "amount",
    }
}

crate::receipt! {
    /// What `analytics.price.set` wrote: the price of the object from the date.
    pub struct PriceWritten {
        pub org: kernel::Id,
        pub cost_object: kernel::Id,
    }
}

pub struct PriceSet;

impl Command for PriceSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const NAME: &'static str = "analytics.price.set";
    const API_ONLY: Option<&'static str> = Some(
        "Екрана ціни об'єкта витрат ще немає: ціну з дати задають помічник, агент або інтеграція; перелік цін — analytics.price.list",
    );
    /// Requires `EDIT` on «Об'єкти аналітики», the same as the object's card (the group «Об'єкт
    /// витрат» shows and edits the price). A missing object is an error on the field `costObject`.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::owner(
        crate::usecase::OwnerAction::Edit,
        crate::usecase::Target::Id("costObject"),
    );
    const DESCRIPTION: &'static str = "Ціна об'єкта витрат з дати";
    const DETAILS: &'static str = "Ціна об'єкта витрат без ПДВ з дати: загальний дохід за договором, для етапу — ціна етапу. Додаткова угода змінює ціну з її дати — минулі місяці не перераховуються. Без ціни — з дати ціни немає.";
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
    ];
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("validFrom", "Діє з"),
        ("costObject", "Об'єкт витрат"),
        ("price", "Ціна без ПДВ"),
    ];
    type Input = PriceSetInput;
    type Output = PriceWritten;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<PriceListOutput>()
    }

    /// The prices of the object, as `analytics.price.list` returns them.
    fn respond(
        &self,
        done: &PriceWritten,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(prices_of(
            ctx,
            &done.org,
            AnyItemRef(done.cost_object),
        )?)?)
    }

    fn execute(&self, input: PriceSetInput, ctx: &mut WriteCtx<'_>) -> Result<PriceWritten> {
        // A record for an organization that is not in the database is error 1004.
        ctx.read().catalog_item_of(Organization::CODE, &input.org)?;
        prices::set(
            ctx,
            &input.org,
            *input.valid_from,
            AnyItemRef(*input.cost_object),
            input.price.map(|p| *p),
        )?;
        Ok(PriceWritten {
            org: *input.org,
            cost_object: *input.cost_object,
        })
    }
}
