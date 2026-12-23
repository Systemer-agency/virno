//! `meta.policyOptions {core?}` — the accounting policy options for the policy form. Each option is
//! a field of the generated form, and its value lives in the policy under the module code
//! (`policy.<module>.<name>`). With `core`, the options of the accounting core are included too
//! (`flat: true`); their values are the top-level keys of the policy (`policy.<name>`). A numbered
//! option carries its clause of the accounting policy order (`clause.number`, `clause.norm`) and
//! what the order adds to a value (`clause.valueNotes`).
//!
//! Only a build with the explanations reports whether a clause's norm was checked against the
//! primary source (`clause.norm.verified`; `explain::present_norm`).
//!
//! `core` defaults to `true`, and the client passes `{core: true}`; `{core: false}` returns only
//! the module sections, the way older clients read them.

use crate::app::App;
use crate::error::Result;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::platform::policy::PolicyOption;

crate::input! {
    #[derive(Debug)]
    pub struct MetaPolicyOptionsInput {
        core: [{"default": true}, "boolean"],
    }
}

pub struct MetaPolicyOptions;

impl Artifact for MetaPolicyOptions {
    const NAME: &'static str = "meta.policyOptions";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Опції облікової політики";
    const DETAILS: &'static str = "[{module, moduleLabel, field, clause?}], значення — policy.<module>.<field>; опції ядра (flat: true) — policy.<field>; core: false — лише модулі. clause.number — сталий номер пункту наказу; clause.valueNotes [{value — JSON-текст значення, note, tone: WARNING?}]. Реквізити наказу — опції engine без clause.";
    const LABELS: &'static [(&'static str, &'static str)] = &[("core", "З опціями ядра обліку")];
    type Input = MetaPolicyOptionsInput;
    type Output = Vec<serde_json::Value>;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Vec<PolicyOption>>()
    }

    fn build(&self, input: MetaPolicyOptionsInput, app: &App) -> Result<Vec<serde_json::Value>> {
        app.policy_options()
            .filter(|o| input.core || !o.flat)
            .map(|o| {
                let mut v = serde_json::to_value(o)
                    .map_err(|e| crate::error::Error::internal(e.to_string()))?;
                present_option(app, &mut v);
                Ok(v)
            })
            .collect()
    }
}

/// Presents a policy option, already in JSON, as the build `app` serves it (`meta.policyOptions`,
/// `meta.model`): the norm of its clause goes through [`crate::platform::explain::present_norm`].
pub fn present_option(app: &App, option: &mut serde_json::Value) {
    if let Some(norm) = option.get_mut("clause").and_then(|c| c.get_mut("norm")) {
        crate::platform::explain::present_norm(app, norm);
    }
}
