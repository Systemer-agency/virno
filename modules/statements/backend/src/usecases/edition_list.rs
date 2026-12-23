//! `statements.edition.list`: the editions of the financial statement forms built into the program
//! (forms as data): lines, mapping, controls, validity periods, presentation step, remarks.

use engine::prelude::*;
use engine::usecase::Access;
use serde::Serialize;

use crate::model::edition::{self, Edition};

/// Every edition of every form.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsEditions")]
pub struct EditionsOutput {
    pub editions: &'static [Edition],
}

pub struct EditionList;

impl Query for EditionList {
    const NAME: &'static str = "statements.edition.list";
    /// The editions of the forms: a schema, anyone who has logged in (the baseline of the access
    /// plan).
    const ACCESS: Access = Access::Public;
    const DESCRIPTION: &'static str = "Видання форм фінансової звітності: рядки, мапа рахунків, контролі, періоди дії, крок подання";
    type Speed = engine::usecase::Fast;
    type Input = NoInput;
    type Output = EditionsOutput;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        _input: NoInput,
        _ctx: &dyn engine::InteractiveReads,
    ) -> Result<EditionsOutput> {
        Ok(EditionsOutput {
            editions: edition::all(),
        })
    }
}
