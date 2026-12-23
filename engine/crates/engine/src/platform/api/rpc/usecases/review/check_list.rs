//! `review.check.list {org?}` — the «Перевірка обліку» catalog: every check and deadline source
//! with its owner, what it looks for, its method (light or heavy), who sees it, its thresholds (the
//! value in force today, unit, basis, version history), its norms, its cost, whether it is in the
//! default set and on the panel, and how a mark behaves. With `org`, it also says whether it
//! applies to the organization today, and if not, why. Only a build with the explanations reports
//! whether a norm was checked against the primary source (`norm.verified`;
//! `explain::present_norm`).

use serde::Serialize;
use serde_json::{Value, json};

use crate::error::Result;
use crate::platform::review::run::not_applicable;
use crate::platform::review::{ReviewMeta, ReviewRegistry, ThresholdVersion};
use crate::usecase::{ErrorCode, Query};

crate::input! {
    #[derive(Debug)]
    pub struct ReviewCheckListInput {
        org: "uuid",
    }
}

/// A check threshold: the value in force today and its history.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewThreshold")]
pub struct ThresholdInfo {
    pub code: String,
    pub label: String,
    pub unit: crate::platform::review::ThresholdUnit,
    /// In force today; absent if there is no version today.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    pub versions: Vec<ThresholdVersion>,
}

/// A check or a source of deadlines.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewCheckInfo")]
pub struct ReviewCheckInfo {
    pub code: String,
    pub label: String,
    /// `REVIEW` for a data check; `DEADLINES` for a source of the panel's deadlines.
    pub kind: &'static str,
    pub owner: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub looks_for: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub area: String,
    /// `LIGHT` is run by `review.check`, `HEAVY` by `review.recalculation.start`; `PANEL` is a
    /// source of deadlines.
    pub method: &'static str,
    /// The permissions any of which shows its remarks.
    pub subjects: Vec<String>,
    /// The caller has any of them.
    pub visible: bool,
    /// In the default set of `review.check`.
    pub default_on: bool,
    pub on_panel: bool,
    /// Its remarks may be marked «це нормально» (`GROWS`, `SAME`, `DATES`); absent means never.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity: Option<crate::platform::review::Identity>,
    #[schemars(with = "Option<String>")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<crate::platform::integrity::Cost>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub since: String,
    /// The main norm.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Value>")]
    pub norm: Option<Value>,
    /// The codes of the legal norms it reads, including the switch.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub norms: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub thresholds: Vec<ThresholdInfo>,
    /// With `org`: why it does not apply to the organization today; absent if it applies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_applicable: Option<String>,
    /// The Rust tests that give a remark of the check where no accounting scenario can
    /// (`<file>.rs::<test>`); the accounting scenarios of a check are not part of the program.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ReviewCheckList")]
pub struct ReviewCheckListOutput {
    pub checks: Vec<ReviewCheckInfo>,
}

fn info(
    ctx: &dyn crate::InteractiveReads,
    meta: &ReviewMeta,
    org: Option<&kernel::Id>,
) -> Result<ReviewCheckInfo> {
    let registry = ReviewRegistry::of(ctx.app());
    let today = ctx.today();
    let thresholds = meta
        .thresholds
        .iter()
        .map(|t| {
            let versions = match registry.thresholds.get(t.code) {
                Some(v) => v.versions.clone(),
                None => Vec::new(),
            };
            ThresholdInfo {
                code: t.code.to_string(),
                label: t.label.to_string(),
                unit: t.unit,
                value: registry
                    .threshold_on(t.code, today)
                    .map(|v| v.value.clone()),
                versions,
            }
        })
        .collect();
    let not_applicable = match org {
        Some(o) => not_applicable(ctx, meta, o, today)?,
        None => None,
    };
    let mark = (!meta.is_recalculation()).then_some(meta.mark_rule().code());
    Ok(ReviewCheckInfo {
        code: meta.code.clone(),
        label: meta.label.clone(),
        kind: "REVIEW",
        owner: meta.owner().to_string(),
        looks_for: meta.looks_for.clone(),
        area: meta.area.clone(),
        method: if meta.is_recalculation() {
            "HEAVY"
        } else {
            "LIGHT"
        },
        subjects: meta.subject_texts(),
        visible: crate::platform::review::filter::sees_check(ctx.access(), &meta.subjects),
        default_on: meta.default_on,
        on_panel: meta.on_panel,
        mark,
        identity: Some(meta.identity),
        cost: Some(meta.cost),
        since: meta.since.clone(),
        norm: (!meta.norm.act.is_empty()).then(|| {
            let mut norm = json!(meta.norm);
            crate::platform::explain::present_norm(ctx.app(), &mut norm);
            norm
        }),
        norms: meta
            .norms
            .iter()
            .chain(meta.in_force.iter())
            .map(|n| n.code.to_string())
            .collect(),
        thresholds,
        not_applicable,
        tests: meta.tests.clone(),
    })
}

pub struct ReviewCheckList;

impl Query for ReviewCheckList {
    const NAME: &'static str = "review.check.list";
    /// Program metadata; `visible` says whether the caller sees a check's remarks.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Перелік перевірок";
    const DETAILS: &'static str = "Кожна перевірка й джерело строків панелі: власник, що шукає, легка вона чи з перерахунком, права, пороги з історією версій, норми, типовий набір. З організацією — чи застосовна до неї сьогодні й чому ні.";
    const SINCE: &'static str = crate::usecase::API_NEXT;
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = crate::usecase::Fast;
    type Input = ReviewCheckListInput;
    type Output = ReviewCheckListOutput;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ReviewCheckListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<ReviewCheckListOutput> {
        let org = input.org.map(|o| *o);
        if let Some(o) = &org {
            ctx.catalog_item_of("organization", o)?;
        }
        let registry = ReviewRegistry::of(ctx.app());
        let mut checks = Vec::new();
        for e in &registry.reviews {
            checks.push(info(ctx, &e.meta, org.as_ref())?);
        }
        for d in &registry.deadlines {
            let m = &d.meta;
            checks.push(ReviewCheckInfo {
                code: m.code.clone(),
                label: m.label.clone(),
                kind: "DEADLINES",
                owner: m.owner().to_string(),
                looks_for: String::new(),
                area: String::new(),
                method: "PANEL",
                subjects: m.subjects.texts(),
                visible: crate::platform::review::filter::sees_check(ctx.access(), &m.subjects),
                default_on: false,
                on_panel: true,
                mark: None,
                identity: None,
                cost: None,
                since: String::new(),
                norm: None,
                norms: m
                    .norms
                    .iter()
                    .chain(m.in_force.iter())
                    .map(|n| n.code.to_string())
                    .collect(),
                thresholds: Vec::new(),
                not_applicable: None,
                tests: Vec::new(),
            });
        }
        Ok(ReviewCheckListOutput { checks })
    }
}
