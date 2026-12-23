//! `assets.tax_residual_value`: the tax residual value of an asset put into use must equal the
//! accounting one.
//!
//! **Basis.** ПКУ пп. 138.3.1 абз. 1: «Розрахунок амортизації основних засобів та нематеріальних
//! активів здійснюється відповідно до національних положень (стандартів) бухгалтерського обліку … з
//! урахуванням обмежень, встановлених підпунктом 14.1.138 …, підпунктами 138.3.2–138.3.4» (none of
//! the limits is a residual value of the Code's own); НП(С)БО 7 п. 4 («Вартість, яка амортизується,
//! — первісна або переоцінена вартість необоротних активів за вирахуванням їх ліквідаційної
//! вартості»). A low-value asset that the accounting writes off at once and that has a tax group of
//! a fixed asset has no residual value: zero (a provisional decision).
//!
//! **What is checked.** For every recorder that puts an asset into use («Введення в експлуатацію»,
//! «Введення залишків необоротних активів»: the receipt of `assets.in_use`;
//! [`super::commissioned`]), the tax residual value of the card as it is now equals the lawful one
//! (`fixed_asset::lawful_tax_residual`). The card fills it in and rejects any other value (1001),
//! the documents reject such a card, and the closing does not depreciate it
//! (`assets.tax_residual_not_lawful`). The rule finds a card stored in a database before this rule
//! (`integrity.start`). It is a warning: once the accountant saves the card again, the correction
//! applies from the first month not depreciated yet.

use serde::Serialize;

use engine::prelude::*;
use engine::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

use super::commissioned::commissioned;
use super::np7;
use crate::documents::{COMMISSIONING, OPENING};
use crate::model::catalogs::fixed_asset::estimate_history::Correction;
use crate::model::catalogs::fixed_asset::residual_problem;
use crate::registers::REG_IN_USE;

/// Code of the rule.
pub const CODE: &str = "assets.tax_residual_value";

const NORM: &str = "ПКУ пп. 138.3.1 абз. 1 (амортизація — відповідно до НП(С)БО, окремої податкової ліквідаційної вартості немає); НП(С)БО 7 п. 4 (ліквідаційна вартість, вартість, яка амортизується)";

/// The key of a finding: the asset and the date of its commissioning.
#[derive(Serialize)]
struct AssetKey {
    asset: String,
    date: Date,
}

/// The figures of a finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Figures {
    asset: String,
    commissioned_on: Date,
    residual_value: Amount,
    tax_residual_value: Amount,
    lawful_tax_residual_value: Amount,
}

fn to_value<T: Serialize>(v: &T) -> Result<Value> {
    Ok(serde_json::to_value(v)?)
}

/// See the module documentation.
pub struct TaxResidualValue;

impl Invariant for TaxResidualValue {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Ліквідаційна вартість у податковому обліку — та сама, що в бухгалтерському (пп. 138.3.1 ПКУ)"
    }

    fn norm(&self) -> &str {
        NORM
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Податковий кодекс України", "пп. 138.3.1"))
            .also(np7("п. 4"))
            .area("assets")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.21.0")
            .cost(Cost::PerRecorder)
            .registers(&[REG_IN_USE])
            .legal_paths(&[COMMISSIONING, OPENING])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for c in commissioned(&ctx.read, doc)? {
            let Some(problem) = residual_problem(&c.card) else {
                continue;
            };
            let asset = c.card.id.to_string();
            out.push(
                Finding::new(format!(
                    "{}: {}",
                    c.card.title(),
                    problem.text_on(&c.card)
                ))
                .field("assets")
                .key(to_value(&AssetKey {
                    asset: asset.clone(),
                    date: c.on,
                })?)
                .details(to_value(&Figures {
                    asset,
                    commissioned_on: c.on,
                    residual_value: c.card.residual,
                    tax_residual_value: c.card.tax_residual,
                    lawful_tax_residual_value: problem.lawful,
                })?)
                .cause("Окремої податкової ліквідаційної вартості Податковий кодекс не встановлює: податкову амортизацію розраховують за НП(С)БО з тією самою ліквідаційною вартістю, що в бухгалтерському обліку")
                .fix(format!(
                    "Відкрийте картку активу і запишіть її — податкова ліквідаційна вартість заповниться за бухгалтерською; виправлення діє з першого місяця без нарахування. {}",
                    Correction::Residual.advice()
                )),
            );
        }
        Ok(())
    }
}
