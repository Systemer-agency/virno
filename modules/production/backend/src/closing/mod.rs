//! Closing steps of production:
//!
//! | order | code | what it does |
//! |---:|---|---|
//! | 32 | `production.checks` | prerequisites and diagnostics |
//! | 33 | `production.defects` | closes 24: within the norms to 23, above them to 901/903 |
//! | 34–38 | `production.level_1` … `production.level_5` | steps A, B, C for the divisions of the level; values the defects without a planned cost at the actual cost and closes 24 for them |
//! | 39 | `production.final_check` | 91 = 0, 24 = 0, 23 = WIP |
//!
//! All entries are written on behalf of the `month_closing` document; a re-close replaces them
//! (`replace_movements`): the corrections of the batches disappear, the costing returns to the
//! planned valuation, and the step writes the new entries.

mod production_checks;
mod production_defects;
mod production_final_check;
pub mod production_level;

use engine::acc;
use engine::prelude::*;
use serde::Serialize;

use crate::domain::calc::Sub;
use crate::model::articles::{self, code};

pub use production_checks::ProductionChecks;
pub use production_defects::DefectsStep;
pub use production_final_check::FinalCheck;
pub use production_level::LevelStep;

/// Codes of the steps.
pub mod step {
    pub const CHECKS: &str = "production.checks";
    pub const DEFECTS: &str = "production.defects";
    pub const LEVELS: [&str; 5] = [
        "production.level_1",
        "production.level_2",
        "production.level_3",
        "production.level_4",
        "production.level_5",
    ];
    pub const FINAL_CHECK: &str = "production.final_check";
}

/// Registers the steps.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(ProductionChecks).closing_step(DefectsStep);
    for level in 1..=5 {
        m.closing_step(LevelStep { level });
    }
    m.closing_step(FinalCheck);
}

/// The step code of a level (1…5).
pub fn level_code(level: u8) -> &'static str {
    step::LEVELS[usize::from(level.clamp(1, 5)) - 1]
}

/// The step codes for levels `level` and above: while the step of `level` runs, their stored
/// movements belong to a previous closing.
pub fn level_codes_from(level: u8) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = (level.clamp(1, 5)..=5).map(level_code).collect();
    v.push(step::FINAL_CHECK);
    v
}

/// Ids of the articles the steps post to.
pub struct Articles {
    pub overhead_variable: Id,
    pub overhead_fixed: Id,
    pub defects: Id,
}

impl Articles {
    pub fn load(ctx: &ReadCtx<'_>) -> Result<Self> {
        Ok(Articles {
            overhead_variable: articles::required_item(ctx, code::OVERHEAD_VARIABLE)?,
            overhead_fixed: articles::required_item(ctx, code::OVERHEAD_FIXED)?,
            defects: articles::required_item(ctx, code::DEFECTS)?,
        })
    }
}

/// The parameters of the monthly account card (`account_card`) that a diagnostic's link opens;
/// `sub2` is the division of 23 or 91 (`null` for the entries without one).
#[derive(Serialize)]
pub(crate) struct CardParams<'a> {
    pub org: &'a Id,
    pub from: Date,
    pub to: Date,
    pub account: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub2: Option<&'a Sub>,
}

/// The card of an account of the month, for a division (`sub2`) or the whole account.
pub(crate) fn link_card(org: &Id, period: Period, account: &str, division: Option<&Sub>) -> Link {
    let params = CardParams {
        org,
        from: period.first_day(),
        to: period.last_day(),
        account,
        sub2: division,
    };
    Link::Report {
        code: "account_card".into(),
        // saturate: a structure of ids, dates and texts always serializes
        params: serde_json::to_value(params).unwrap_or(Value::Null),
    }
}

/// The month's card of account 23 for a division.
pub fn link_card_23(org: &Id, period: Period, division: &Sub) -> Link {
    link_card(org, period, acc::PRODUCTION.code(), Some(division))
}

/// «1 250,00 грн» (the core's format of messages).
pub use engine::format::money;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_of_the_steps_follows_the_consolidated_table() {
        // 32 checks … 39 final check, levels 34–38
        assert_eq!(level_code(1), "production.level_1");
        assert_eq!(level_code(5), "production.level_5");
        assert_eq!(LevelStep { level: 1 }.order(), 34);
        assert_eq!(LevelStep { level: 5 }.order(), 38);
        assert_eq!(ProductionChecks.order(), 32);
        assert_eq!(DefectsStep.order(), 33);
        assert_eq!(FinalCheck.order(), 39);
        assert_eq!(
            level_codes_from(4),
            vec![
                "production.level_4",
                "production.level_5",
                "production.final_check"
            ]
        );
        let steps: Vec<(String, u32, Vec<String>)> = [
            (
                DefectsStep.code().to_string(),
                DefectsStep.order(),
                DefectsStep.posts_to(),
            ),
            (
                level_code(2).to_string(),
                35,
                LevelStep { level: 2 }.posts_to(),
            ),
        ]
        .into_iter()
        .map(|(c, o, p)| (c, o, p.iter().map(|s| s.to_string()).collect()))
        .collect();
        // Every step that posts to 90x/91–93 runs before 70.
        for (c, o, posts) in steps {
            assert!(o < 70, "{c}");
            assert!(posts.iter().all(|p| !p.starts_with("98")), "{c}");
        }
    }
}
