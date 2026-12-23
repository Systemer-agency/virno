//! «Об'єкти аналітики», the core catalog `analytic_object`: the values of a type that has its own
//! list (a project, an order, a line of business). The type of an object is the column
//! `pri_core_catalog_items.subtype` (`CatalogItem::subtype`), not a field of `data`; it is set when
//! the object is created and does not change after the object is first used
//! (`engine.analytic_object_subtype_frozen`). The hierarchy (a project → its stages) stays within
//! one type.
//!
//! The «Об'єкт витрат» group belongs to the core and is regulated: the closing reads it. It is
//! filled in for an object of a type with «Може бути об'єктом витрат». Its three dated values (the
//! price, the revenue recognition method and the expected total costs) are records of the registers
//! `cost_object_prices`, `cost_object_revenue_methods` and `cost_object_estimates`
//! (`crate::platform::analytics::registers`), not fields of the card.

use chrono::NaiveDate;
use serde_json::json;

use super::types::{ANALYTIC_TYPE, AnalyticTypeData, ValueSource};
use crate::catalog::{CardChecks, CatalogItem, CatalogType, Phase};
use crate::error::{FieldError, Result};
use crate::kinds::{Contract, Counterparty, Organization};
use crate::meta::{CatalogTypeMeta, Condition, ValueOutcome};
use crate::platform::analytics::registers::ORG_REQUIRED;
use crate::platform::integrity::{Basis, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta};
use crate::posting::PostingReads;
use crate::typed::{CatalogFields, FieldEnum, FieldSet, Kind, Ref, TypedRow};

/// The catalog code.
pub const ANALYTIC_OBJECT: &str = crate::platform::analytics::regulated::ANALYTIC_OBJECT;

/// The code of `engine.analytic_object_subtype_frozen`.
pub const ANALYTIC_OBJECT_SUBTYPE_FROZEN: &str = "engine.analytic_object_subtype_frozen";

/// The state of an object.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectState {
    #[value(code = "ACTIVE", label = "Діє")]
    Active,
    #[value(code = "FINISHED", label = "Завершено")]
    Finished,
}

/// How the closing treats a cost object. There is no «internal» mode: a shop, an internal project
/// or a course without a customer are dimensions on the account of the function, with no work in
/// progress there.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClosingMode {
    /// A contract with a customer: the costs go to the cost of sales with the revenue they earned
    /// (НП(С)БО 16 п. 7; НП(С)БО 9 п. 6).
    #[value(code = "CLIENT_CONTRACT", label = "Договір із замовником")]
    ClientContract,
    /// The costs are capitalized into an object of the capital investments (НП(С)БО 8 п. 7–9, 17).
    #[value(code = "CAPITALIZED", label = "Капіталізується")]
    Capitalized,
}

/// The card of an object (`analytic_object.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct AnalyticObjectData {
    #[field(closing_input, label = "Організація")]
    pub org: Ref<Organization>,
    /// «діє / завершено»: from the month of the completion the stage of completion is 1.
    #[field(
        closing_input,
        label = "Стан",
        default_value(json!("ACTIVE")),
        outcomes(&[
            (ObjectState::Active.code(), ValueOutcome::Pending),
            (ObjectState::Finished.code(), ValueOutcome::Done),
        ]),
        summary
    )]
    pub state: ObjectState,
    #[field(protected, label = "Дата початку")]
    pub start_date: Option<NaiveDate>,
    #[field(closing_input, label = "Дата завершення")]
    pub completed_on: Option<NaiveDate>,
    /// The group «Об'єкт витрат»: the mode of the closing.
    #[field(closing_input, label = "Режим закриття")]
    pub closing_mode: Option<ClosingMode>,
    #[field(closing_input, label = "Замовник")]
    pub customer: Option<Ref<Counterparty>>,
    /// The contract with the customer: one of the customer's own contracts, for a sale or of
    /// another kind (ЦКУ ст. 626: a contract is between its parties).
    #[field(
        closing_input,
        label = "Договір",
        ctor = crate::accounting::catalogs::contract_ref(
            Self::F.customer.name(),
            crate::accounting::catalogs::SALE_CONTRACTS
        )
    )]
    pub contract: Option<Ref<Contract>>,
    /// The analytics of Кт 703 for the accrued revenue step (Інструкція № 291, рах. 70).
    #[field(closing_input, label = "Послуга нарахованого доходу")]
    pub accrued_revenue_item: Option<Ref<crate::accounting::catalogs::Item>>,
    /// `CAPITALIZED`: the capital investment object, that is, the analytics of 15x (Інструкція
    /// № 291, рах. 15; НП(С)БО 8 п. 17).
    #[field(closing_input,
        label = "Об'єкт капітальних інвестицій",
        visible_when(Condition::field_in(Self::F.closing_mode, &["CAPITALIZED"]))
    )]
    pub asset: Option<Ref<crate::accounting::assets::FixedAsset>>,
    /// `CAPITALIZED`: the date the criteria of НП(С)БО 8 п. 7 are met (no capitalization before).
    #[field(closing_input,
        label = "Дата виконання критеріїв",
        visible_when(Condition::field_in(Self::F.closing_mode, &["CAPITALIZED"]))
    )]
    pub criteria_date: Option<NaiveDate>,
    #[field(closing_input,
        label = "Підстава (наказ)",
        visible_when(Condition::field_in(Self::F.closing_mode, &["CAPITALIZED"]))
    )]
    pub criteria_basis: Option<String>,
}

crate::catalog_kind!(
    /// «Об'єкти аналітики».
    pub AnalyticObject = ANALYTIC_OBJECT
);
crate::typed_catalog!(AnalyticObject => AnalyticObjectData);

/// The name of the card's «Об'єкт витрат» group.
pub const COST_OBJECT_GROUP: &str = "Об'єкт витрат";

/// The fields of the «Об'єкт витрат» group, in card order.
fn cost_object_fields() -> Vec<&'static str> {
    let f = AnalyticObjectData::F;
    vec![
        f.closing_mode.name(),
        f.customer.name(),
        f.contract.name(),
        f.accrued_revenue_item.name(),
        f.asset.name(),
        f.criteria_date.name(),
        f.criteria_basis.name(),
    ]
}

pub(crate) struct AnalyticObjectCatalog;

impl CatalogType for AnalyticObjectCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = <AnalyticObjectData as FieldSet>::F;
        CatalogTypeMeta::of(ANALYTIC_OBJECT, "Об'єкт аналітики", "Об'єкти аналітики")
            .owner(f.org.name(), &[<Organization as Kind>::CODE])
            .org_scoped()
            .hierarchical()
            .subtyped(ANALYTIC_TYPE)
            // The analytics R lives on the accounts of the books, which a legal entity
            // keeps (Закон № 996-XIV ст. 2; a ФОП keeps no chart of accounts, as «План рахунків»)
            .applies(crate::platform::meta::sections::Visibility::legal_entity())
            .data_of::<AnalyticObjectData>()
            // The group of the core, shown for a type that may be a cost object
            // ([`CatalogType::view`] hides it for the others).
            .facet(COST_OBJECT_GROUP, &cost_object_fields())
    }

    /// The «Об'єкт витрат» group describes a cost object, so a type that cannot be one
    /// (`mayBeCostObject` on its card) shows none of its fields (`check_books` rejects them there
    /// anyway). An item without a type (a new card before «Вид») shows the group.
    fn view(
        &self,
        r: &dyn crate::posting::BoundedReads,
        item: &CatalogItem,
        out: &mut crate::catalog::CardView,
    ) -> Result<()> {
        let Some(code) = item.subtype.as_deref().filter(|c| !c.is_empty()) else {
            return Ok(());
        };
        let may_be = match r.catalog_by_code(ANALYTIC_TYPE, code)? {
            Some(ty) => ty.data.read(AnalyticTypeData::F.may_be_cost_object)? == Some(true),
            None => false,
        };
        if !may_be {
            out.states(
                cost_object_fields()
                    .into_iter()
                    .map(|f| (f.to_string(), crate::field_states::FieldState::hidden())),
            );
        }
        Ok(())
    }

    fn check_books(
        &self,
        r: &dyn PostingReads,
        item: &CatalogItem,
        phase: Phase,
        out: &mut CardChecks,
    ) -> Result<()> {
        if phase != Phase::Commit {
            return Ok(());
        }
        let stored = r.catalog_item_opt(&item.id)?;
        let Some(code) = item.subtype.as_deref().filter(|c| !c.is_empty()) else {
            out.error(FieldError::new("subtype", "Укажіть вид аналітики об'єкта"));
            return Ok(());
        };
        // The type must exist in the database and have its own list.
        let Some(ty) = r.catalog_by_code(ANALYTIC_TYPE, code)? else {
            out.error(FieldError::new(
                "subtype",
                format!("Виду аналітики «{code}» у базі немає"),
            ));
            return Ok(());
        };
        let tf = AnalyticTypeData::F;
        // «Значення» defaults to the type's own list.
        if ty.data.read(tf.values)? == Some(ValueSource::Catalog) {
            out.error(FieldError::new(
                "subtype",
                format!(
                    "Значення виду «{}» беруться з довідника: власних об'єктів у нього немає",
                    ty.name
                ),
            ));
        }
        let cost_object = ty.data.read(tf.may_be_cost_object)? == Some(true);
        let f = AnalyticObjectData::F;
        if !cost_object {
            for (key, label) in [
                (f.closing_mode.name(), "Режим закриття"),
                (f.accrued_revenue_item.name(), "Послуга нарахованого доходу"),
                (f.asset.name(), "Об'єкт капітальних інвестицій"),
            ] {
                if item.data.get(key).is_some_and(|v| !v.is_null()) {
                    out.error(FieldError::new(
                        format!("data.{key}"),
                        format!(
                            "«{label}» — поле групи «Об'єкт витрат»: вид «{}» не може бути об'єктом витрат",
                            ty.name
                        ),
                    ));
                }
            }
        }
        if item.data.read(f.closing_mode)? == Some(ClosingMode::Capitalized) {
            for (key, text) in [
                (
                    f.asset.name(),
                    "Укажіть об'єкт капітальних інвестицій, на який капіталізуються витрати (НП(С)БО 8 п. 17)",
                ),
                (
                    f.criteria_date.name(),
                    "Укажіть дату виконання критеріїв капіталізації (НП(С)БО 8 п. 7)",
                ),
            ] {
                if item.data.get(key).is_none_or(|v| v.is_null()) {
                    out.error(FieldError::new(format!("data.{key}"), text));
                }
            }
        }
        // The hierarchy stays within one type (a project → its stages).
        if let Some(parent) = item.parent
            && let Some(p) = r.catalog_item_opt(&parent)?
            && p.subtype.as_deref() != Some(code)
        {
            out.error(FieldError::new(
                "parent",
                "Батьківський об'єкт — того самого виду аналітики",
            ));
        }
        // `engine.analytic_object_subtype_frozen`
        if let Some(old) = stored
            && old.subtype != item.subtype
            && object_used(r, &old)?
        {
            out.error(FieldError::new(
                "subtype",
                format!(
                    "Об'єкт «{}» уже вжито в обліку: його вид аналітики не змінюється",
                    old.name
                ),
            ));
        }
        Ok(())
    }
}

/// Whether the object is used: on an entry as the cost object, in a set of dimensions, in a record
/// of a register of the analytics.
fn object_used(r: &dyn PostingReads, item: &CatalogItem) -> Result<bool> {
    let id = item.id.to_string();
    let conn = crate::posting::read_ctx(r).conn();
    let mut used: bool = conn
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM led_core_gl_entries WHERE dr_carrier = ?1)
             OR EXISTS(SELECT 1 FROM led_core_gl_entries WHERE cr_carrier = ?1)
             OR EXISTS(SELECT 1 FROM led_core_gl_entries WHERE origin_carrier = ?1)",
        )?
        .query_row([&id], |row| row.get(0))?;
    used = used || crate::platform::analytics::usage::value_in_sets(conn, &item.id)?;
    if !used {
        for register in ORG_REQUIRED {
            used = conn
                .prepare_cached(
                    "SELECT EXISTS(SELECT 1 FROM pri_core_info_records
                      WHERE register = ?1 AND org_id = ?2 AND d1 = ?3)",
                )?
                .query_row(
                    rusqlite::params![register, item.org.map(|o| o.to_string()), id],
                    |row| row.get(0),
                )?;
            if used {
                break;
            }
        }
    }
    Ok(used)
}

/// `engine.analytic_object_subtype_frozen`: the catalog check above rejects the change; this rule
/// is its entry in the rule catalogue.
pub struct AnalyticObjectSubtypeFrozen;

impl Invariant for AnalyticObjectSubtypeFrozen {
    fn code(&self) -> &str {
        ANALYTIC_OBJECT_SUBTYPE_FROZEN
    }

    fn label(&self) -> &str {
        "Вжитий об'єкт аналітики не змінює свого виду"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 (дані аналітичних рахунків тотожні синтетичним): пари наборів і проводки не змінюють змісту"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn write_time(&self) -> bool {
        true
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Закон № 996-XIV", "ст. 9 ч. 3"))
            .area("analytics")
            .level(Level::L1)
            .gate(Gate::Commit)
            .outcome(Outcome::Business)
            .since(crate::platform::analytics::rules::SINCE)
            // To give values already in use another meaning, create a new object of the other type
            // and transfer the balances to it by an accounting certificate (Положення № 88 п. 4.6),
            // as for an account with entries (`engine.chart_attributes_frozen`).
            .legal_paths(&["manual_operation"])
    }
}

/// Registers the catalog, its field classes and the rule.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.catalog(AnalyticObjectCatalog).typed::<AnalyticObject>();
    const { assert!(<AnalyticObjectData as FieldSet>::CLASSIFIED) };
    let mut classes = Vec::new();
    <AnalyticObjectData as FieldSet>::field_classes(&mut classes);
    app.app()
        .card_field_classes(<AnalyticObject as Kind>::CODE, "engine", classes);
    app.rule(AnalyticObjectSubtypeFrozen);
}
