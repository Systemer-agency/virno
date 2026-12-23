//! `closing.tax_differences_when_required` (L3, `Cl·Bus`): a payer whose income of the previous
//! year exceeds 40 million hryvnias adjusts the financial result by the tax differences (ПКУ
//! пп. 134.1.1 абз. 3–4). The profit tax of a quarter cannot be computed without the tax
//! depreciation data of the non-current assets (the case of an application without the assets
//! module). The step «Нарахування податку на прибуток» asks the registry about the quarter it
//! closes.

use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::{Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level};
use engine::{Outcome, RuleMeta};

use super::{RPKU, SINCE};
use crate::queries::profit_tax_regime::regime;

/// Code of the rule.
pub const TAX_DIFFERENCES_WHEN_REQUIRED: &str = "closing.tax_differences_when_required";

pub struct TaxDifferencesWhenRequired;

impl Invariant for TaxDifferencesWhenRequired {
    fn code(&self) -> &str {
        TAX_DIFFERENCES_WHEN_REQUIRED
    }

    fn label(&self) -> &str {
        "Платник з доходом понад 40 млн грн застосовує податкові різниці"
    }

    fn norm(&self) -> &str {
        "ПКУ пп. 134.1.1 (різниці обов'язкові для платника з річним доходом понад 40 млн грн за останній річний звітний період)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Податковий кодекс України",
                "пп. 134.1.1",
                RPKU.0,
                RPKU.1,
                RPKU.2,
            ))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[engine::closing::MONTH_CLOSING])
            .violation_test(
                "modules/closing/backend/src/rules/tax_differences.rs::a_payer_above_the_limit_without_the_assets_module_does_not_close_the_quarter",
            )
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let read = ctx.read;
        // The differences come from the module of the assets (the port of the core).
        if read.port::<dyn engine::ports::AssetTaxes>().is_some() {
            return Ok(());
        }
        let organization = read.catalog_item_of(Organization::CODE, org)?;
        if engine::core_catalogs::OrgKind::of(&organization)? == engine::core_catalogs::OrgKind::Fop
        {
            return Ok(());
        }
        for (period, doc) in engine::closing::closing_months_in(ctx, org, area)? {
            // The tax system at the end of the quarter (the dated tax profile).
            if !period.is_quarter_end()
                || !read
                    .tax_profile(org, period.last_day())?
                    .tax_system
                    .is_general()
                || read
                    .tax_regime(org, period.last_day())?
                    .special_conditions()
            {
                continue;
            }
            let regime = regime(&read, org, period.year())?;
            if !(regime.over_limit && regime.apply_differences) {
                continue;
            }
            let mut f = Finding::new(
                "Платник з доходом понад 40 млн грн зобов'язаний застосовувати різниці (пп. 134.1.1 ПКУ), але даних різниць за необоротними активами немає",
            )
            .cause("Модуль обліку необоротних активів, що веде податкову амортизацію, не підключено")
            .fix("Підключіть модуль ОЗ і НМА, введіть податкові дані активів і повторіть закриття")
            // saturate: a key made of plain fields always serializes
            .key(serde_json::to_value(PeriodKey { period }).unwrap_or(Value::Null))
            .at(period.last_day())
            // saturate: a key made of plain fields always serializes
            .details(serde_json::to_value(PeriodKey { period }).unwrap_or(Value::Null));
            if let Some(d) = doc {
                f = f.document(d);
            }
            out.push(f);
        }
        Ok(())
    }
}

/// Key and amounts of a finding: the quarter closed without the differences.
#[derive(serde::Serialize)]
struct PeriodKey {
    period: Period,
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(TaxDifferencesWhenRequired);
}

#[cfg(test)]
mod tests {
    use crate::ClosingModule;
    use engine::testing::TestApp;
    use serde_json::json;

    /// The violation case of `closing.tax_differences_when_required`: the income of 2025 is
    /// 45 000 000,00 > 40 000 000,00 (пп. 134.1.1 ПКУ), so the differences are mandatory, but the
    /// application has no assets module to give the tax depreciation. Closing the first quarter
    /// stops at the profit tax step with the error of the rule. The case is a Rust test because the
    /// public API of the full application always has the module.
    #[test]
    fn a_payer_above_the_limit_without_the_assets_module_does_not_close_the_quarter() {
        let mut t = TestApp::builder()
            .platform(regforms::RegformsModule)
            .module(crate::ports::income_statement::stub::Statements)
            .module(ClosingModule)
            .build();
        let org = t.org("ТОВ «Ліміт»");
        t.ok(
            "profitTax.priorYearIncome.set",
            json!({"org": org, "year": 2026, "amount": 45000000}),
        );
        for period in ["2026-01", "2026-02"] {
            let r = t.ok("closing.month.close", json!({"org": org, "period": period}));
            assert_eq!(r["closed"], true, "{r:#}");
        }
        let r = t.ok(
            "closing.month.close",
            json!({"org": org, "period": "2026-03"}),
        );
        assert_eq!(r["closed"], false, "{r:#}");
        // The step errors of a failed run come after the «політику перевизначено законом» warnings
        // (пп. 134.1.1, п. 137.5 ПКУ). The receipt names the step and the diagnostic, while
        // `closing.month.get` has the step tables.
        let d = r["notices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| {
                n["field"] == "closing.profit_tax"
                    && n["code"] == super::TAX_DIFFERENCES_WHEN_REQUIRED
            })
            .unwrap_or_else(|| panic!("{r:#}"));
        assert!(
            d["message"]
                .as_str()
                .unwrap()
                .contains("зобов'язаний застосовувати різниці"),
            "{d:#}"
        );
    }
}
