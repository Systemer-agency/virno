//! The module's legal norms in force on a date, one of each form (`model::norms`), as
//! `template.terms.get` shows them. Each one is read by its key, as its type, with the branching
//! its form requires: «не задано» makes the read fail, «не діє» gives an empty value, and a switch
//! without a version is «ні».

use engine::prelude::*;
use serde::Serialize;

use crate::model::norms::{
    FEE_CAP, NOTICE_DAYS, RETURN_ORDER, ReturnOrder, TERM_MOVES, VALUE_CLASSES,
};

/// A class of values and its longest term of storage (a row of [`VALUE_CLASSES`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TermsClass {
    pub code: String,
    pub max_days: u32,
}

/// The storage terms on a date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Terms {
    /// The period for giving notice of damage, in days.
    pub notice_days: i64,
    /// The maximum fee per day, in грн; absent if the norm is not in force on the date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fee_cap: Option<String>,
    /// Whether a term that ends on a day off moves to the next working day.
    pub term_moves_to_working_day: bool,
    /// `ON_DEMAND` or `BY_TERM`.
    pub return_order: &'static str,
    pub value_classes: Vec<TermsClass>,
}

/// The terms in force on `date`.
pub fn terms(ctx: &dyn engine::BoundedReads, date: Date) -> Result<Terms> {
    let return_order = match RETURN_ORDER.on(ctx, date)? {
        ReturnOrder::OnDemand => "ON_DEMAND",
        ReturnOrder::ByTerm => "BY_TERM",
    };
    Ok(Terms {
        notice_days: NOTICE_DAYS.on(ctx, date)?.get(),
        fee_cap: FEE_CAP.on(ctx, date)?.map(|a| a.to_string()),
        term_moves_to_working_day: TERM_MOVES.in_force(ctx, date)?,
        return_order,
        value_classes: VALUE_CLASSES
            .on(ctx, date)?
            .into_iter()
            .map(|c| TermsClass {
                code: c.code,
                max_days: c.max_days,
            })
            .collect(),
    })
}
