//! `division`.

use crate::acc;
use serde_json::json;

use super::checks::data_error;
use crate::catalog::{CatalogItem, CatalogType};
use crate::error::{FieldError, Result};
use crate::kinds::{Employee, ExpenseItem, Organization};
use crate::meta::{CatalogTypeMeta, ChoiceParam};
use crate::posting::PostingReads;
use crate::typed::{
    Account, CardDraft, CatalogFields, CatalogInvariants, FieldEnum, FieldSet, Kind, Ref,
};

/// Cost accounts (Інструкція № 291): виробництво 23, адміністративні 92, збут 93, інші
/// операційні 94 (з транзитним 91 загальновиробничих).
pub const COST_ACCOUNTS: &[&str] = &[
    crate::acc::PRODUCTION.code(),
    crate::acc::OVERHEADS.code(),
    crate::acc::ADMINISTRATIVE_EXPENSES.code(),
    crate::acc::SELLING_EXPENSES.code(),
    crate::acc::OTHER_OPERATING_EXPENSES.code(),
];

/// The kind of a division (`division.kind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DivisionKind {
    #[value(code = "MAIN", label = "Основне виробництво")]
    Main,
    #[value(code = "AUXILIARY", label = "Допоміжне виробництво")]
    Auxiliary,
    #[value(code = "ADMIN", label = "Адміністрація")]
    Admin,
    #[value(code = "SALES", label = "Збут")]
    Sales,
    #[value(code = "OTHER", label = "Інше")]
    Other,
}

impl DivisionKind {
    /// The cost account of the kind (Інструкція № 291, рахунки 23, 91–93): production 23,
    /// administration 92, sales 93, other 91.
    pub fn cost_account(self) -> &'static str {
        match self {
            DivisionKind::Admin => acc::ADMINISTRATIVE_EXPENSES.code(),
            DivisionKind::Sales => acc::SELLING_EXPENSES.code(),
            DivisionKind::Other => acc::OVERHEADS.code(),
            DivisionKind::Main | DivisionKind::Auxiliary => acc::PRODUCTION.code(),
        }
    }
}

/// Kinds of divisions (`division.kind`): the values of [`DivisionKind`].
pub const DIVISION_KINDS: &[(&str, &str)] = DivisionKind::OPTIONS;

/// The code of the catalog of divisions.
pub const DIVISION: &str = "division";

crate::catalog_kind!(
    /// «Підрозділ».
    pub Division = DIVISION
);
crate::typed_catalog!(Division => DivisionData);

/// The card of a division (`division.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct DivisionData {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(key, label = "Вид", default_value(json!("MAIN")), summary)]
    pub kind: DivisionKind,
    #[field(label = "Відповідальна особа")]
    pub responsible: Option<Ref<Employee>>,
    #[field(
        label = "Типовий рахунок витрат",
        hint = "23, 91, 92 або 93; порожньо — за видом підрозділу",
        choice(ChoiceParam::value("$leaf", json!(true))),
        choice(ChoiceParam::values("$account", COST_ACCOUNTS).soft())
    )]
    pub default_cost_account: Option<Account>,
    #[field(label = "Типова стаття витрат")]
    pub default_expense_item: Option<Ref<ExpenseItem>>,
}

/// A division's cost account: the explicit `defaultCostAccount`, otherwise by kind (production 23,
/// administration 92, sales 93, other 91; Інструкція № 291, рахунки 23, 91–93).
pub fn division_cost_account(division: &CatalogItem) -> Result<String> {
    let d = division.data_draft::<DivisionData>().strict()?;
    if let Some(explicit) = d
        .default_cost_account
        .as_ref()
        .map(|a| a.code().trim())
        .filter(|a| !a.is_empty())
    {
        return Ok(explicit.to_string());
    }
    // A blank kind means production.
    Ok(d.kind
        // saturate: a division without a kind is the main production (the default of the card)
        .unwrap_or(DivisionKind::Main)
        .cost_account()
        .to_string())
}

pub(super) struct DivisionCatalog;

impl CatalogType for DivisionCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = <DivisionData as FieldSet>::F;
        CatalogTypeMeta::of(DIVISION, "Підрозділ", "Підрозділи")
            .owner(f.org.name(), &[<Organization as Kind>::CODE])
            .org_scoped()
            .hierarchical()
            .data_of::<DivisionData>()
    }
}

/// Division invariants, checked on its data read as a draft (the platform runs them with the
/// generic card checks, leaving out the values those checks reject): the default cost account and
/// the organization of the parent group.
impl CatalogInvariants for Division {
    type Reading = CardDraft<Division>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        let f = <DivisionData as FieldSet>::F;
        let d = &card.data;
        if let Some(account) = d
            .default_cost_account
            .as_ref()
            .map(|a| a.code().trim())
            .filter(|a| !a.is_empty())
        {
            let chart = ctx.chart()?;
            if chart.get(account).is_none() {
                errors.push(data_error(
                    f.default_cost_account,
                    format!("Рахунку {account} немає в плані рахунків"),
                ));
            } else if ![
                acc::PRODUCTION.code(),
                acc::OVERHEADS.code(),
                acc::ADMINISTRATIVE_EXPENSES.code(),
                acc::SELLING_EXPENSES.code(),
            ]
            .iter()
            .any(|r| chart.is_under(account, r))
            {
                errors.push(data_error(
                    f.default_cost_account,
                    "Рахунок витрат підрозділу — 23, 91, 92 або 93 (чи їхній субрахунок)",
                ));
            }
        }
        if let Some(parent) = item.parent
            && let Some(p) = ctx.catalog_item_opt(&parent)?
            && p.org.is_some()
            && p.org != item.org
        {
            errors.push(FieldError::new(
                "parent",
                "Група підрозділів належить іншій організації",
            ));
        }
        Ok(())
    }
}
