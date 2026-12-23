//! `meta.invariants {module?, gate?, level?}` — the catalogue of the registered book rules with
//! their metadata: code, name, norm, area, level, gate and outcome, the dates the norm is in force,
//! version, owner module, what the rule reads, the documents of its legal operations and the codes
//! of the accounting scenarios that prove it. Only a build with the explanations reports whether a
//! norm was checked against the primary source (`verified`; `explain::present_norm`).

use crate::app::App;
use crate::error::Result;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::platform::explain::present_norm;
use crate::platform::integrity::RuleMeta;
use crate::platform::integrity::{Gate, Level};

crate::input! {
    #[derive(Debug)]
    pub struct MetaInvariantsInput {
        module: "string",
        gate: {"one_of": Gate},
        level: {"one_of": Level},
    }
}

pub struct MetaInvariants;

impl Artifact for MetaInvariants {
    const NAME: &'static str = "meta.invariants";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Правила цілісності обліку з нормами й випадками-доказами";
    const DETAILS: &'static str =
        "Норма, рівень, де діє, період дії, власник, документи законних операцій, випадки-докази.";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("module", "Модуль"),
        ("gate", "Де діє правило"),
        ("level", "Рівень правила"),
    ];
    type Input = MetaInvariantsInput;
    type Output = Vec<serde_json::Value>;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Vec<RuleMeta>>()
    }

    fn build(&self, input: MetaInvariantsInput, app: &App) -> Result<Vec<serde_json::Value>> {
        app.rule_registry()
            .metas()
            .iter()
            .filter(|m| input.module.as_ref().is_none_or(|x| m.owner == *x))
            .filter(|m| input.gate.is_none_or(|g| m.gate == g.get()))
            .filter(|m| input.level.is_none_or(|l| m.level == l.get()))
            .map(|m| {
                let mut v = serde_json::to_value(m)
                    .map_err(|e| crate::error::Error::internal(e.to_string()))?;
                if let Some(norm) = v.get_mut("norm") {
                    present_norm(app, norm);
                }
                if let Some(more) = v
                    .get_mut("moreNorms")
                    .and_then(serde_json::Value::as_array_mut)
                {
                    more.iter_mut().for_each(|n| present_norm(app, n));
                }
                Ok(v)
            })
            .collect()
    }
}
