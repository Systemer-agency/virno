//! `choice.links.calculate {form, id?, org?, date?, values, changed}` — field links of a catalog
//! item form or of report params: after the user changed `changed` (paths relative to `values`:
//! `org`, `materials[1].item`), fields that no longer satisfy their strict choice conditions are
//! cleared, and blank ones are filled from `fillFrom` or by the only candidate (`autoFill`).
//! Nothing is saved. Documents use `doc.recalculate {changed}` instead.
//!
//! `previous` holds the values of the changed header fields before the change (`{person: <id>}`): a
//! field still holding an attribute of the previously chosen object follows the new one, as a blank
//! field does; a value typed by hand stays. The values of a catalog item may include its standard
//! `code` and `name`; the type's `nameFillFrom` fills the name (change path `name`: the full name
//! of an employee from the chosen individual).
//!
//! The rows of a table part are the arrays `values.<table>`; a change of one row is named by its
//! path in `changed` (`materials[1].item`), so the links touch that row and the fields depending on
//! it. There is no separate `table` / `row` input because a single row without the rest of the form
//! could not be linked to the header.
//!
//! A catalog item form also receives what saving would write ([`links`]): the read-only fields the
//! type computes on save («Рахунок зносу» of a fixed asset, «МФО банку» of a bank account) as
//! changes, and `fieldStates` for the fields the links decide (the name of an employee is read-only
//! while an individual is chosen). `id` is the stored item whose card is being edited; a new card
//! has none.

use crate::choice::{ChoiceForm, ChoiceRequest, LinksResult, links};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::access::{CatAction, DocAction, PermCode};
use crate::usecase::{Query, Valid};

crate::input! {
    #[derive(Debug)]
    pub struct ChoiceLinksInput {
        form: ["required", "string"],
        id: "uuid",
        org: "uuid",
        date: "date",
        values: ["required", "object"],
        changed: ["required", {"list_of": ["required", "string"]}],
        previous: "object",
    }
    by_metadata { values: crate::usecase::refs::FormValues, previous: crate::usecase::refs::FormValues }
}

pub struct ChoiceLinksCalculate;

/// The permissions needed for the links of a form (`Resolve`): a document form needs `READ` of the
/// type, a catalog item card `READ` of its type, report params `RUN` of the report; a policy
/// section needs nothing (everyone reads the policy), and neither does an information register
/// record (its fields are references, and each list the picker reads checks its own access). For a
/// form that does not parse, the handler answers 1001.
fn form_access(_: &ReadCtx<'_>, params: &serde_json::Value) -> Result<Vec<PermCode>> {
    let form = params
        .get("form")
        .and_then(serde_json::Value::as_str)
        .and_then(ChoiceForm::parse);
    Ok(match form {
        Some(ChoiceForm::Document(t)) => vec![PermCode::document(&t, DocAction::Read)],
        Some(ChoiceForm::Catalog(t)) => vec![PermCode::catalog(&t, CatAction::Read)],
        Some(ChoiceForm::Report(c)) => vec![PermCode::report(&c)],
        Some(ChoiceForm::Policy(_) | ChoiceForm::Register(_)) | None => Vec::new(),
    })
}

impl Query for ChoiceLinksCalculate {
    const NAME: &'static str = "choice.links.calculate";
    /// The permission of the form whose links are calculated (`form_access`).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::resolve(form_access);
    const DESCRIPTION: &'static str =
        "Зв'язки полів форми довідника чи параметрів звіту після зміни поля";
    const AUDIENCE: crate::usecase::Audience = crate::usecase::Audience::Client;
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("form", "Форма"),
        ("id", "Елемент довідника"),
        ("values", "Значення форми"),
        ("changed", "Змінені поля"),
        ("previous", "Значення змінених полів до зміни"),
    ];
    type Speed = crate::usecase::Fast;
    type Input = ChoiceLinksInput;
    type Output = LinksResult;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ChoiceLinksInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<LinksResult> {
        let form = ChoiceForm::parse(&input.form).ok_or_else(|| {
            Error::field(
                "form",
                format!(
                    "Поле «Форма»: «{}» — очікується «catalog:<тип>» або «report:<код>»",
                    input.form
                ),
            )
        })?;
        let req = ChoiceRequest {
            form,
            field: String::new(),
            table: None,
            org: input.org.map(Valid::into_inner),
            date: input.date.map(Valid::into_inner),
            values: input.values,
            row: None,
        };
        links(
            ctx,
            &req,
            input.id.map(Valid::into_inner),
            &input.changed,
            // saturate: an optional parameter: by default no previous values
            &input.previous.unwrap_or_default(),
        )
    }
}
