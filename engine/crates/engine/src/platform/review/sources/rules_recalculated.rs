//! `engine.rules_recalculated`: the rules of the books that the light review leaves out, in the
//! heavy review only: those with a dry run, the heavy ones, the state rules for defects of the
//! program and the quarterly rules when `to` does not end a quarter. It verifies every calculator
//! against its full recalculation (`<код калькулятора>.incremental_equals_full`), the closed months
//! against a dry run of their closing and the documents against a dry run of their repost. A
//! calculator recalculates the whole history of the organization whatever the month, so the heavy
//! review runs this adapter once, as its first step. Its form and keys are those of `engine.rules`
//! (`rules.rs`); its remarks are not markable.

use crate::error::Result;
use crate::platform::integrity::RuleMeta;
use crate::platform::review::{
    Identity, MarkRule, Remark, Review, ReviewCtx, ReviewMeta, ReviewScope, Source,
};

use super::rules::{SINCE, run_rules};

/// Adapter code.
pub(crate) const CODE: &str = "engine.rules_recalculated";

/// The adapter `engine.rules_recalculated` (heavy).
pub(crate) struct RulesRecalculated;

impl Review for RulesRecalculated {
    fn meta(&self) -> ReviewMeta {
        ReviewMeta::new(
            CODE,
            "Правила цілісності з перерахунком",
            "Розбіжності записаних рухів калькуляторів, закриття закритих місяців і проведення документів з їх перерахунком без запису, а також звірки обліку із самим собою за всю історію (регістри й рахунки, звіти й рахунки)",
            Identity::PerPeriod,
            MarkRule::Same,
            // The source is `integrity.start`, seen with `special:audit`.
            Source::audit(),
        )
        .recalculation()
        .area("Цілісність обліку")
        .norm(crate::platform::integrity::Basis::new("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2"))
        .since(SINCE)
        // The drift of a calculator is a defect of the program: the public API cannot make it.
        .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_calculator_whose_stored_rows_drifted_is_reported")
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        // This check takes the rules that the light review leaves to the recorded findings
        // (`rules::light`): those with a dry run, the heavy ones, the state rules for defects of
        // the program and the quarterly rules outside a quarter end.
        let heavy = &crate::platform::review::ReviewRegistry::of(ctx.read().app()).heavy_rules;
        let wants = |m: &RuleMeta| !super::rules::light(m, scope.to, heavy) && ctx.wants(&m.code);
        // The recorded findings of these rules are the light review's.
        run_rules(ctx, scope, &wants, &|_| false, out)
    }
}
