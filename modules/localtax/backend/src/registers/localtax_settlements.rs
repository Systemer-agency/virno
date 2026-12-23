//! Register `localtax.settlements` «Розрахунки з бюджетом за місцевими податками»: the balance by
//! tax and territorial community. Account 641 has a single subconto «Податок», but a local tax is
//! paid to the budget of the community where the object is (п. 266.9.1, п. 287.3, пп. 267.8.2 ПКУ),
//! so each community's debt is kept here: an accrual by the closing step is `+`, a payment by
//! `cash.bank_payment` is `−`.
//!
//! The register declares its mirror on the ledger ([`mirror`]): by tax, it equals Кт − Дт of 641 /
//! 642 with a local tax (the subconto's tax has «Місцевий податок»; ПДВ, the profit tax, the
//! environmental tax and the water rent on the same 641 are not in it). The key is the tax only,
//! because 641 has no community. The mirror gives the rule `localtax.settlements_match_ledger`, the
//! core's month-end rule and the register side of «Введення залишків» and «Ручна операція» on such
//! 641. There the community is a field of the row (`From::RowField`; the core adds the column),
//! required for a local tax: a local tax debt exists per (tax, community), and the community
//! defines the budget, the payment details and the calendar (ПКУ пп. 286.2, 287.3–287.4, 266.9.1,
//! 266.7.5, 267.6.4). «Інша операція» of a money document cannot pay a local tax, because the
//! payment of a local tax names its community.

use engine::acc;
use engine::invariants::mirror::From;
use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{Kind, Ref, RegisterRecord};
use engine::{
    Allow, Area, Basis, CheckCtx, Cost, EntryPolicy, Finding, Gate, Invariant, InvariantKind,
    Level, Measure, Mirror, Outcome, RuleDecl, RuleMeta,
};
use serde::Serialize;

use crate::extensions::bank_payment::LocalTaxOnBankPayment;
use crate::model::catalogs::{
    LAND_PLOT, LandPlotData, REAL_ESTATE, RealEstateData, TerritorialCommunity, VEHICLE,
};
use crate::model::objects;
use crate::ports::asset_usage::disposed_on;

/// A record of `localtax.settlements`: the debt to the budget of a community by a tax. An
/// accrual is its receipt (the debt grows), a payment its expense.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "localtax.settlements",
    label = "Розрахунки з бюджетом за місцевими податками",
    balance
)]
pub struct LocalTaxSettlement {
    #[dim(label = "Податок")]
    pub tax: Ref<Tax>,
    #[dim(label = "Територіальна громада")]
    pub community: Ref<TerritorialCommunity>,
    #[resource(label = "Сума")]
    pub amount: Amount,
}

/// The record of the module's movements (a short name for the code that posts them).
pub type SettlementMove = LocalTaxSettlement;

pub const REGISTER: &str = LocalTaxSettlement::CODE;

/// The accounts of the taxes and the obligatory payments (Інструкція № 291, субрах. 641, 642).
pub const ACCOUNTS: &[&str] = &[acc::TAXES.code(), acc::MANDATORY_PAYMENTS.code()];

/// The register's definition (generated from [`LocalTaxSettlement`]).
pub fn def() -> RegisterDef {
    LocalTaxSettlement::register_def()
}

/// The rule of the amount: `localtax.settlements_match_ledger`.
pub const AMOUNT_RULE: RuleDecl = RuleDecl {
    code: "localtax.settlements_match_ledger",
    label: "Розрахунки з бюджетом за місцевими податками відповідають рахунку 641",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним); Інструкція № 291 рах. 64 (аналітика — за видами податків); ПКУ п. 266.9.1, 287.3 (сплата до бюджету громади за місцезнаходженням об'єкта)",
    meta,
};

/// Whether a tax of the subconto is a local tax of the module (`local` of the catalog `tax`):
/// only those are kept per community.
fn is_local_tax(ctx: &ReadCtx<'_>, value: Option<&str>) -> Result<bool> {
    let Some(id) = engine::stored_id(value, "аналітика «Податок» проводки")?
    else {
        return Ok(false);
    };
    match ctx.catalog_item_opt(&id)? {
        Some(t) => Ok(t.catalog_type == Tax::CODE && crate::extensions::tax::is_local(&t)?),
        None => Ok(false),
    }
}

/// The mirror of `localtax.settlements` on the ledger: 641 / 642 with a local tax (Кт − Дт), by
/// tax. «Введення залишків» and «Ручна операція» move the register with the community of the row
/// (required: the budget of the debt). «Інша операція» is refused, because the payment of a local
/// tax names the budget's community.
pub fn mirror() -> Mirror {
    let f = LocalTaxSettlement::F;
    let row = LocalTaxOnBankPayment::F;
    Mirror::on(REGISTER, ACCOUNTS)
        .sign(-1)
        .dim(f.tax.name(), From::Subconto(Tax::CODE))
        .dim(
            f.community.name(),
            From::RowField {
                field: row.community.name(),
                label: row.community.label(),
                reference: TerritorialCommunity::CODE,
            },
        )
        .res(f.amount.name(), Measure::Amount, AMOUNT_RULE)
        .filter(f.tax.name(), is_local_tax)
        .entry_policy(EntryPolicy {
            opening: Allow::Any,
            manual: Allow::Any,
            money_doc: Allow::None,
            suggest: &[],
            hint: "— сплату місцевого податку оформлюйте списанням з поточного рахунку з операцією «Сплата податків і зборів», у якій обов'язкова громада бюджету (п. 266.9.1, 287.3 ПКУ)",
        })
}

/// The metadata of `localtax.settlements_match_ledger`.
fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 2",
        2026,
        4,
        1,
    ))
    .also(Basis::verified("Інструкція № 291", "рах. 64", 2025, 12, 23))
    .also(Basis::verified("ПКУ", "п. 266.9.1, 287.3", 2026, 11, 1))
    .level(Level::L2)
    .gate(Gate::Commit)
    // No accounting scenario and none of the 5 demo templates breaks this rule (checked as Warn: 0
    // findings).
    .outcome(Outcome::Bug)
    .since("0.5.0")
    .cost(Cost::PerRecorder)
    // The core's documents. The payment from a bank account (the operation «Сплата податків і
    // зборів») is named by its capability (`super::register`).
    .legal_paths(&["opening_balance", "manual_operation", "month_closing"])
}

/// The key of a finding of `localtax.object_held`: the object.
#[derive(Serialize)]
struct HeldKey {
    object: Id,
}

/// The details of a finding of `localtax.object_held`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HeldDetails {
    object: Id,
    asset: Id,
    disposed_on: chrono::NaiveDate,
}

/// A finding's structure as JSON (it holds ids and dates, so this cannot fail).
fn json_of<T: Serialize>(v: &T) -> Value {
    // saturate: a structure of ids, dates and texts always serializes
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// Code of `localtax.object_held` (template Т7 `Lifecycle`).
pub const OBJECT_HELD: &str = "localtax.object_held";

/// `localtax.object_held`: a local tax is accrued only for the months in which the object is owned
/// or used; the previous owner pays until the beginning of the month in which the right ended
/// (пп. 266.8.1, 267.6.5, п. 286.5 ПКУ). The rule warns when the fixed asset that an object of
/// taxation is linked to was disposed of (the port `AssetUsage`) but the object's card has no end
/// of the right, so the tax keeps being accrued. The warning appears at the end of the month (the
/// closing step `localtax.local_taxes` calls the registry) and at the end of the area in the full
/// check.
pub struct ObjectHeld;

impl ObjectHeld {
    /// The findings on `on`.
    fn on(ctx: &ReadCtx<'_>, org: &Id, on: chrono::NaiveDate) -> Result<Vec<Finding>> {
        let at = MomentBound::end_of_day(on);
        let mut out = Vec::new();
        let mut check = |asset: Option<Ref<engine::assets::FixedAsset>>,
                         ended: bool,
                         catalog_type: &str,
                         id: Id,
                         name: &str,
                         end_field: &str|
         -> Result<()> {
            let Some(asset) = asset else {
                return Ok(());
            };
            if ended || ctx.catalog_item_opt(&asset.id())?.is_none() {
                return Ok(());
            }
            if let Some(date) = disposed_on(ctx, org, asset, at)? {
                out.push(
                    Finding::new(format!(
                        "Основний засіб об'єкта «{name}» вибув {}, а дату припинення права в картці об'єкта не вказано: податок нараховується далі",
                        kernel::format_date_ua(date)
                    ))
                    .key(json_of(&HeldKey { object: id }))
                    .at(on)
                    .cause("Попередній власник платить до початку місяця, в якому припинилося право (пп. 266.8.1, 267.6.5, п. 286.5 ПКУ)")
                    .fix(format!("Вкажіть у картці об'єкта поле «{end_field}» або перевірте документ вибуття"))
                    .link(Link::Catalog {
                        catalog_type: catalog_type.to_string(),
                        id,
                    })
                    .details(json_of(&HeldDetails {
                        object: id,
                        asset: asset.id(),
                        disposed_on: date,
                    })),
                );
            }
            Ok(())
        };
        for p in objects::plots(ctx, org)? {
            check(
                p.asset,
                p.right_end.is_some(),
                LAND_PLOT,
                p.id.id(),
                &p.name,
                LandPlotData::F.right_end_date.label(),
            )?;
        }
        for e in objects::estates(ctx, org)? {
            check(
                e.asset,
                e.owned_to.is_some(),
                REAL_ESTATE,
                e.id.id(),
                &e.name,
                RealEstateData::F.owned_to.label(),
            )?;
        }
        for c in objects::cars(ctx, org)? {
            check(
                c.asset,
                c.deregistered_on.is_some(),
                VEHICLE,
                c.id.id(),
                &c.name,
                "Знято з обліку",
            )?;
        }
        Ok(out)
    }
}

impl Invariant for ObjectHeld {
    fn code(&self) -> &str {
        OBJECT_HELD
    }

    fn label(&self) -> &str {
        "Місцевий податок нараховано лише за місяці володіння об'єктом"
    }

    fn norm(&self) -> &str {
        "ПКУ пп. 266.8.1, 267.6.5, п. 286.5 (попередній власник сплачує податок до початку місяця, в якому припинилося право)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("ПКУ", "пп. 266.8.1, 267.6.5, п. 286.5"))
            .area("localtax")
            .level(Level::L3)
            .gate(Gate::Close)
            // A warning: the date the right ended is the accountant's to enter.
            .outcome(Outcome::Warn)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&[REGISTER])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let on = area.to.unwrap_or_else(|| ctx.read.today());
        out.extend(Self::on(&ctx.read, org, on)?);
        Ok(())
    }
}
