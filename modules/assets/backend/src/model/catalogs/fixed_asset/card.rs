//! The typed view of a `fixed_asset` item ([`AssetCard`]): the parsed and validated card with
//! the estimates in effect for a month, its depreciation plans and the kinds of depreciation of
//! its accounting class and tax group.

use engine::analytics::CostAddress;
use engine::assets::{FixedAsset, FixedAssetData};
use engine::prelude::*;
use engine::typed::{Account, FieldSet, Ref, TypedRow};

use super::expense_history::AddressRevision;
use super::validate::check_data;
use super::{CATALOG, DepreciationFields};
use crate::domain::estimates::{self, Estimates, Revision};
use crate::domain::method::{Method, Plan};
use crate::domain::term::Months;
use crate::model::groups::{self, AssetClass, GroupKind, TaxGroup};

/// Typed, validated view of a `fixed_asset` item.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetCard {
    pub id: Ref<FixedAsset>,
    pub org: Option<Id>,
    pub name: String,
    pub inventory_number: String,
    pub account: Account,
    pub class: AssetClass,
    /// The current depreciation cost address of the card (the account, the item of expenses, the
    /// division, …); [`Self::for_period`] gives the one in effect for a month.
    pub expense: CostAddress,
    pub method: Method,
    pub life: Months,
    pub residual: Amount,
    pub expected_output: Qty,
    pub tax_group: &'static TaxGroup,
    pub tax_method: Method,
    pub tax_life: Months,
    pub tax_residual: Amount,
    /// History of the estimates (`estimateHistory`): empty when they never changed after
    /// depreciation was accrued; otherwise the original estimates and every change.
    pub history: Vec<Revision>,
    /// History of the cost address (`expenseHistory`): empty when it never changed after
    /// depreciation was accrued; otherwise the original address and every change.
    pub expense_history: Vec<AddressRevision>,
}

impl AssetCard {
    /// The card with the estimates and the cost address in effect for `period` (the latest change
    /// that applies from it or earlier; the original ones before the first change).
    pub fn for_period(&self, period: Period) -> AssetCard {
        let mut card = self.clone();
        if let Some(r) = self
            .expense_history
            .iter()
            .rev()
            .find(|r| r.from.is_none_or(|from| from <= period))
        {
            card.expense = r.expense.clone();
        }
        if let Some(r) = self
            .history
            .iter()
            .rev()
            .find(|r| r.from.is_none_or(|from| from <= period))
        {
            card.set_estimates(r.estimates);
        }
        card
    }

    fn set_estimates(&mut self, e: Estimates) {
        self.method = e.method;
        self.life = e.life;
        self.residual = e.residual;
        self.expected_output = e.expected_output;
        self.tax_method = e.tax_method;
        self.tax_life = e.tax_life;
        self.tax_residual = e.tax_residual;
    }

    /// Parses a catalog item; fails with a validation error naming the card.
    pub fn parse(item: &CatalogItem) -> Result<AssetCard> {
        let invalid = |msg: &str| {
            Error::validation(format!(
                "Картка необоротного активу «{}» заповнена некоректно: {}. Відкрийте картку і виправте її",
                item.name,
                lowercase_first(msg)
            ))
        };
        if item.catalog_type != CATALOG {
            return Err(Error::validation(format!(
                "«{}» не є необоротним активом",
                item.name
            )));
        }
        if let Some(first) = check_data(&item.data).first() {
            return Err(invalid(&first.message));
        }
        let data = &item.data;
        let core = FixedAssetData::read_draft(data).strict()?;
        let dep = DepreciationFields::read_draft(data).strict()?;
        let f = DepreciationFields::F;
        // `check_data` above has refused a card without these accounts
        let account = core.account.ok_or_else(|| invalid("рахунок обліку"))?;
        let expense = core
            .expense
            .ok_or_else(|| invalid("рахунок витрат на амортизацію"))?;
        let mut class =
            groups::asset_class(account.code()).ok_or_else(|| invalid("рахунок обліку"))?;
        // Takes the account of capital investments that the card chose (151 or 152).
        if let Some(chosen) = super::DepreciationAccountField::read_draft(data)
            .strict()?
            .capital_account
        {
            class.capital_account = groups::capital_account(chosen.code())
                .ok_or_else(|| invalid("рахунок капітальних інвестицій"))?;
        }
        // Land has no method: it is never depreciated, the straight line only names it.
        let method = match dep.method {
            Some(m) => m,
            None if groups::is_land(account.code()) => Method::StraightLine,
            None => return Err(invalid("метод")),
        };
        // saturate: a blank group is no group; rejected right below with «група»
        let tax_group = groups::tax_group(dep.tax_group.as_deref().unwrap_or_default())
            .ok_or_else(|| invalid("група"))?;
        // saturate: a blank useful life is no months; the check of the card rejects it for a
        // depreciated asset
        let life = Months::of_count(dep.useful_life.unwrap_or(0));
        // A malformed amount is rejected.
        // saturate: a blank residual value is zero (НП(С)БО 7 п. 4: the residual value is what the
        // entity expects; none means zero)
        let residual = data.read(f.residual_value)?.unwrap_or(Amount::ZERO);
        // saturate: a blank tax method follows the accounting one (the field's hint)
        let tax_method = dep.tax_method.unwrap_or(if class.one_off {
            Method::StraightLine
        } else {
            method
        });
        let tax_life = dep
            .tax_useful_life
            // saturate: a blank tax useful life is the accounting one (the field's hint)
            .and_then(|l| u32::try_from(l).ok())
            // saturate: a blank tax useful life is the accounting one (the field's hint)
            .map_or(life, Months::new);
        let tax_residual = data
            .read(f.tax_residual_value)?
            // saturate: a blank tax residual value follows the accounting one (the field's hint)
            .unwrap_or(if class.one_off {
                Amount::ZERO
            } else {
                residual
            });
        Ok(AssetCard {
            id: Ref::new(item.id),
            org: item.org,
            name: item.name.clone(),
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            inventory_number: core.inventory_number.unwrap_or_default(),
            account,
            class,
            expense,
            method,
            life,
            residual,
            // saturate: with a blank expected output, the method by output is not chosen
            expected_output: data.read(f.expected_output)?.unwrap_or(Qty::ZERO),
            tax_group,
            tax_method,
            tax_life,
            tax_residual,
            history: estimates::parse_history(data)?,
            expense_history: super::expense_history::parse_history(data)?,
        })
    }

    /// Loads and parses a card, checking that it belongs to the organization.
    pub fn load(
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        id: Ref<FixedAsset>,
    ) -> Result<AssetCard> {
        let item = ctx.catalog_item_of(CATALOG, &id.id())?;
        let card = AssetCard::parse(&item)?;
        if card.org.is_some_and(|o| o != *org) {
            return Err(Error::validation(format!(
                "Необоротний актив «{}» належить іншій організації",
                card.name
            )));
        }
        Ok(card)
    }

    /// `«Name» (інв. № 001)` for messages.
    pub fn title(&self) -> String {
        if self.inventory_number.trim().is_empty() {
            format!("«{}»", self.name)
        } else {
            format!("«{}» (інв. № {})", self.name, self.inventory_number.trim())
        }
    }

    /// Accounting depreciation plan for an initial cost.
    pub fn accounting_plan(&self, cost: Amount) -> Plan {
        Plan {
            cost,
            residual: self.residual,
            life: self.life,
            method: self.method,
            expected_output: self.expected_output,
            reporting_from: None,
        }
    }

    /// Tax depreciation plan for a tax cost.
    pub fn tax_plan(&self, cost: Amount) -> Plan {
        Plan {
            cost,
            residual: self.tax_residual,
            life: self.tax_life,
            method: self.tax_method,
            // In tax accounting the production method depreciates the tax cost by the same output
            // (ПКУ пп. 138.3.1 абз. 1 — «відповідно до національних положень»).
            expected_output: self.expected_output,
            reporting_from: None,
        }
    }

    /// Whether accounting depreciation is one-off (100 % or 50/50) at commissioning: МНМА and
    /// library funds (111, 112).
    pub fn accounting_one_off(&self) -> bool {
        self.class.one_off
    }

    /// Whether tax depreciation is one-off (100 % or 50/50): tax groups 10 and 11 (ПКУ
    /// пп. 138.3.3), whatever the accounting account.
    pub fn tax_one_off(&self) -> bool {
        self.tax_group.kind == GroupKind::OneOff
    }

    /// Whether both depreciations are one-off, so the monthly closing step has nothing to accrue.
    pub fn fully_one_off(&self) -> bool {
        self.accounting_one_off() && self.tax_one_off()
    }

    /// Whether the asset is an intangible one.
    pub fn is_intangible(&self) -> bool {
        self.class.group_kind == GroupKind::Intangible
    }
}

fn lowercase_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn card_parses_effective_tax_values() {
        let mut item = CatalogItem::new(CATALOG, "Верстат").with_data(json!({
            "inventoryNumber": "007", "account": "104", "expense": {"account": "91"},
            "method": "CUMULATIVE", "usefulLife": 36, "residualValue": "300", "taxGroup": "4"
        }));
        item.data.put("taxUsefulLife", 60);
        let card = AssetCard::parse(&item).unwrap();
        assert_eq!(card.title(), "«Верстат» (інв. № 007)");
        assert_eq!(card.class.depreciation_account.code(), "131");
        assert_eq!(
            card.tax_method,
            Method::Cumulative,
            "falls back to accounting"
        );
        assert_eq!(card.tax_residual, Amount::from_int(300));
        assert_eq!(card.tax_life, Months::new(60));
        assert_eq!(
            card.accounting_plan(Amount::from_int(1000)).life,
            Months::new(36)
        );
        assert!(!card.is_intangible());

        let bad = CatalogItem::new(CATALOG, "Зламаний").with_data(json!({"account": "104"}));
        let err = AssetCard::parse(&bad).unwrap_err();
        assert!(
            err.to_string()
                .starts_with("Картка необоротного активу «Зламаний» заповнена некоректно")
        );
    }
}
