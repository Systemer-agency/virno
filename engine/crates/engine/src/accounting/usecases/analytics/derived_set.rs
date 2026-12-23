//! `analytics.derived.set {org, validFrom, sourceItem, analyticType, value?}` sets, from a date,
//! the value of a type derived from a catalog item; if `value` is omitted, the item gives none from
//! that date. At input, a document takes the value derived from the cost object of its block. The
//! checks are in `crate::platform::analytics::derived::set`.

use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::kinds::Organization;
use crate::platform::analytics::{AnalyticTypeCode, derived};
use crate::typed::Kind;
use crate::usecase::Command;

use super::derived_list::{DerivedListOutput, derived_of};

crate::input! {
    #[derive(Debug)]
    pub struct DerivedSetInput {
        org: ["required", "uuid"],
        validFrom: ["required", "date"],
        sourceItem: ["required", "uuid"],
        analyticType: ["required", "analytic_type_code"],
        value: "uuid",
    }
}

crate::receipt! {
    /// What `analytics.derived.set` wrote: a value derived from the item from the date.
    pub struct DerivedWritten {
        pub org: kernel::Id,
        pub source_item: kernel::Id,
    }
}

pub struct DerivedSet;

impl Command for DerivedSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const NAME: &'static str = "analytics.derived.set";
    const API_ONLY: Option<&'static str> = Some(
        "Екрана похідних значень виду аналітики ще немає: значення з дати задають помічник, агент або інтеграція; перелік — analytics.derived.list",
    );
    /// Requires `EDIT` on the catalog of the source item, the same as its card (the value derived
    /// from a cost object is data of «Об'єкти аналітики»: the card shows and edits it). A missing
    /// item is an error on the field `sourceItem`.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::owner(
        crate::usecase::OwnerAction::Edit,
        crate::usecase::Target::Id("sourceItem"),
    );
    const DESCRIPTION: &'static str = "Похідне значення виду аналітики від елемента з дати";
    const DETAILS: &'static str = "Значення виду, похідне від елемента довідника (проєкт «Альфа» → «Напрям» = «Мобільні») з дати; без значення — з дати елемент значення не дає. Документ бере значення від об'єкта витрат свого блоку «Аналітика» на свою дату, коли правило виду каже «похідний від об'єкта витрат».";
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
    ];
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("validFrom", "Діє з"),
        ("sourceItem", "Елемент-джерело"),
        ("analyticType", "Вид аналітики"),
        ("value", "Значення"),
    ];
    type Input = DerivedSetInput;
    type Output = DerivedWritten;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<DerivedListOutput>()
    }

    /// The values derived from the item, as `analytics.derived.list` returns them.
    fn respond(
        &self,
        done: &DerivedWritten,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(derived_of(
            ctx,
            &done.org,
            crate::typed::AnyItemRef(done.source_item),
        )?)?)
    }

    fn execute(&self, input: DerivedSetInput, ctx: &mut WriteCtx<'_>) -> Result<DerivedWritten> {
        // The livr rule `analytic_type_code` checks the syntax of the code.
        let ty = AnalyticTypeCode::parse(input.analytic_type.as_str()).map_err(Error::internal)?;
        // A record for an organization that is not in the database is error 1004.
        ctx.read().catalog_item_of(Organization::CODE, &input.org)?;
        derived::set(
            ctx,
            &input.org,
            *input.valid_from,
            crate::typed::AnyItemRef(*input.source_item),
            &ty,
            input.value.map(|v| crate::typed::AnyItemRef(*v)),
        )?;
        Ok(DerivedWritten {
            org: *input.org,
            source_item: *input.source_item,
        })
    }
}
