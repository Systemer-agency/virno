//! `engine.depreciation_subaccount` («Елемент витрат за природою»): depreciation written to a
//! sub-account of 83 «Амортизація» must match the wear account it credits: Дт 831 з Кт 131, Дт 832
//! з Кт 132, Дт 833 з Кт 133, and Дт 831 з Кт 134, 135 (Інструкція № 291, рахунок 83: субрахунки
//! 831 «Амортизація основних засобів», 832 «Амортизація інших необоротних матеріальних активів»,
//! 833 «Амортизація нематеріальних активів»; [`super::element::depreciation_leaf`]). The tables of
//! the Instruction are typical, not exhaustive (розд. I: «кореспонденції рахунків, що не наведена в
//! Інструкції, встановлюється підприємством»), so any other pair is only a warning of
//! `integrity.start` and blocks nothing.

use crate::acc;
use std::collections::BTreeMap;

use serde::Serialize;

use super::element::depreciation_leaf;
use crate::error::Result;
use crate::platform::integrity::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

/// A finding's account pair, used as its key.
#[derive(Serialize)]
struct Pair<'a> {
    dr: &'a str,
    cr: &'a str,
}

/// The details of a finding.
#[derive(Serialize)]
struct Details<'a> {
    #[serde(flatten)]
    pair: Pair<'a>,
    expected: &'a str,
    entries: usize,
    amount: kernel::Amount,
}

/// Converts a key or details to JSON.
fn value_of<T: Serialize>(t: &T) -> Result<serde_json::Value> {
    serde_json::to_value(t).map_err(|e| crate::error::Error::internal(e.to_string()))
}

pub const DEPRECIATION_SUBACCOUNT: &str = "engine.depreciation_subaccount";

/// The redaction of Інструкція № 291 the rule was checked against.
const R291: kernel::trace::Redaction = (2025, 10, 31);

/// `engine.depreciation_subaccount`.
pub struct DepreciationSubaccount;

impl Invariant for DepreciationSubaccount {
    fn code(&self) -> &str {
        DEPRECIATION_SUBACCOUNT
    }

    fn label(&self) -> &str {
        "Субрахунок амортизації 83 — за рахунком зносу"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291, рахунок 83 «Амортизація»: 831 — основних засобів (знос 131), 832 — інших необоротних матеріальних активів (знос 132), 833 — нематеріальних активів (133)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Інструкція № 291",
                "рахунок 83 «Амортизація», субрахунки 831–833",
                R291.0,
                R291.1,
                R291.2,
            ))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.22.0")
            .cost(Cost::PerRecorder)
            .accounts(&[acc::AMORTIZATION.code()])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let chart = &ctx.chart;
        let mut pairs: BTreeMap<(String, String), (&'static str, usize, kernel::Amount)> =
            BTreeMap::new();
        for e in &doc.entries {
            let (dr, cr) = (e.entry.dr.as_str(), e.entry.cr.as_str());
            if dr.is_empty() || !chart.is_under(dr, crate::acc::AMORTIZATION.code()) {
                continue;
            }
            let Some(expected) = depreciation_leaf(cr) else {
                continue;
            };
            // A chart that keeps 83 without the sub-account has nothing to compare.
            if dr == expected || chart.get(expected).is_none() || !chart.is_leaf(dr) {
                continue;
            }
            let p = pairs.entry((dr.to_string(), cr.to_string())).or_insert((
                expected,
                0,
                kernel::Amount::ZERO,
            ));
            p.1 += 1;
            p.2 += e.entry.amount;
        }
        for ((dr, cr), (expected, rows, amount)) in pairs {
            out.push(
                Finding::new(format!(
                    "Амортизацію зі зносу {cr} записано на {dr}, а не на {expected} ({rows} пров., {})",
                    kernel::format_amount_ua(amount)
                ))
                .key(value_of(&Pair { dr: &dr, cr: &cr })?)
                .details(value_of(&Details {
                    pair: Pair { dr: &dr, cr: &cr },
                    expected,
                    entries: rows,
                    amount,
                })?)
                .cause("Інструкція № 291: субрахунок рахунку 83 відповідає виду активу — 831 основні засоби (131), 832 інші необоротні матеріальні активи (132), 833 нематеріальні активи (133)")
                .fix(format!("Перевірте субрахунок амортизації: для зносу {cr} — {expected}; якщо інше передбачено обліковою політикою, попередження можна не враховувати")),
            );
        }
        Ok(())
    }
}
