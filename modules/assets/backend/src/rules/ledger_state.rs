//! The asset accounts against the state of the asset (a gate of the month closing, `Cl·Warn`):
//!
//! * `assets.card_register_ledger_agree`: an asset has a debit balance of 10–12 if and only if it
//!   is in use (`assets.in_use` = 1). The rule covers both directions: a balance entered by a
//!   manual operation or the general opening balances for an asset that is not in use (so it is not
//!   depreciated), and an asset in use without its cost;
//! * `assets.capital_investment_cleared`: an asset in use has no capital investments of 152 / 153 /
//!   154 left, because the document «Поліпшення» adds the costs of its improvement to its cost.
//!   Investments of an asset not in use yet are the normal state before commissioning (Інструкція
//!   № 291 рах. 15): the closing step, not a rule, reminds about them (`capital_not_commissioned`,
//!   [`not_commissioned`]).
//!
//! The step `assets.depreciation` asks the registry for the month it closes
//! (`WriteCtx::check_rules`), and the preview of the depreciation shows the same findings
//! ([`findings`]).

use crate::rules::notices::AssetsNotice;
use engine::acc;
use engine::assets::FixedAsset;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::Ref;
use engine::{Area, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome};
use engine::{Basis, RuleMeta};
use serde::Serialize;

use super::{SINCE, i291, moment, np7};
use crate::domain::text::fmt_uah;
use crate::model::CATALOG;
use crate::queries::state;

/// The accounts of the capital investments of the classes: 152, 153, 154 (Інструкція № 291
/// рах. 15).
const CAPITAL_ACCOUNTS: [&str; 3] = [
    acc::FIXED_ASSET_ACQUISITION.code(),
    acc::OTHER_TANGIBLE_ASSET_ACQUISITION.code(),
    acc::INTANGIBLE_ASSET_ACQUISITION.code(),
];

/// The accounts of the cost of the assets: 10, 11, 12.
const COST_ACCOUNTS: [&str; 3] = [
    acc::FIXED_ASSETS.code(),
    acc::OTHER_TANGIBLE_ASSETS.code(),
    acc::INTANGIBLE_ASSETS.code(),
];

/// The key of a finding on a balance of an account under an asset.
#[derive(Serialize)]
struct BalanceKey<'a> {
    asset: Ref<FixedAsset>,
    account: &'a str,
}

/// The details of a finding on a balance: the key and the balance.
#[derive(Serialize)]
struct BalanceDetails<'a> {
    asset: Ref<FixedAsset>,
    account: &'a str,
    balance: Amount,
}

/// The key (and the details) of an asset in use without its cost.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InUseKey {
    asset: Ref<FixedAsset>,
    in_use: bool,
}

/// The JSON of a key or of the details of a finding.
fn json_of(v: impl Serialize) -> Value {
    // saturate: a structure of ids, dates and texts always serializes
    serde_json::to_value(v).unwrap_or_default()
}

/// The asset of the first subconto of a balance row.
fn row_asset(sub: &[Option<String>; 3]) -> Result<Option<Ref<FixedAsset>>> {
    Ok(engine::stored_id(sub[0].as_deref(), "аналітика «Основний засіб» рахунку")?.map(Ref::new))
}

/// Code of the rule «10–12 ⇔ in use».
pub const CARD_REGISTER_LEDGER_AGREE: &str = "assets.card_register_ledger_agree";
/// Code of the rule «15 cleared by the commissioning».
pub const CAPITAL_INVESTMENT_CLEARED: &str = "assets.capital_investment_cleared";

fn catalog_link(asset: Ref<FixedAsset>) -> Link {
    Link::Catalog {
        catalog_type: CATALOG.to_string(),
        id: asset.id(),
    }
}

/// The findings of both rules for an organization at `at`: (rule code, finding), in the order
/// of the accounts (152, 153, 154, then 10, 11, 12) as the step showed its warnings.
pub fn findings(
    ctx: &ReadCtx<'_>,
    org: &Id,
    at: MomentBound,
) -> Result<Vec<(&'static str, Finding)>> {
    let names = ctx.names();
    let in_use = state::assets_in_use(ctx, org, at)?;
    let mut out = Vec::new();
    for account in CAPITAL_ACCOUNTS {
        for row in ctx.account_balance(org, &AccountQuery::new(account).by_subconto(1), at)? {
            let Some(asset) = row_asset(&row.sub)? else {
                continue;
            };
            if !row.net().is_positive() {
                continue;
            }
            // Capital investments of an asset not in use yet are the normal state before
            // commissioning (Інструкція № 291 рах. 15): the step reminds about them
            // (`capital_not_commissioned`, [`not_commissioned`]); the rule covers only assets in
            // use.
            if !in_use.contains(&asset) {
                continue;
            }
            let name = names.get(&asset.to_string());
            // Costs of an improvement of an asset in use (П(С)БО 7 п. 14).
            let f = Finding::new(format!(
                "На рахунку {account} обліковується {} витрат на поліпшення «{name}», що вже в експлуатації",
                fmt_uah(row.net())
            ))
            .cause("Витрати на поліпшення збільшують первісну вартість лише після документа «Поліпшення (модернізація) необоротних активів»; до того вони не амортизуються")
            .fix("Проведіть «Поліпшення (модернізація) необоротних активів», коли роботи завершено; витрати на підтримання об'єкта в робочому стані списуйте на витрати (НП(С)БО 7 п. 15)");
            out.push((
                CAPITAL_INVESTMENT_CLEARED,
                f.link(catalog_link(asset))
                    .key(json_of(BalanceKey { asset, account }))
                    .details(json_of(BalanceDetails {
                        asset,
                        account,
                        balance: row.net(),
                    })),
            ));
        }
    }
    let mut with_cost: Vec<Ref<FixedAsset>> = Vec::new();
    for root in COST_ACCOUNTS {
        for row in ctx.account_balance(org, &AccountQuery::new(root).by_subconto(1), at)? {
            let Some(asset) = row_asset(&row.sub)? else {
                continue;
            };
            if !row.net().is_positive() {
                continue;
            }
            with_cost.push(asset);
            if in_use.contains(&asset) {
                continue;
            }
            out.push((
                CARD_REGISTER_LEDGER_AGREE,
                Finding::new(format!(
                    "«{}» має залишок {} на рахунку {}, але не обліковується як введений в експлуатацію; амортизація не нараховується",
                    names.get(&asset.to_string()),
                    fmt_uah(row.net()),
                    row.account
                ))
                .cause("Залишок введено ручною операцією або загальним документом «Введення залишків»")
                .fix("Сторнуйте цей залишок і введіть його документом «Введення залишків необоротних активів» з датою введення в експлуатацію і накопиченим зносом")
                .link(catalog_link(asset))
                .key(json_of(BalanceKey {
                    asset,
                    account: &row.account,
                }))
                .details(json_of(BalanceDetails {
                    asset,
                    account: &row.account,
                    balance: row.net(),
                })),
            ));
        }
    }
    for asset in &in_use {
        if with_cost.contains(asset) {
            continue;
        }
        out.push((
            CARD_REGISTER_LEDGER_AGREE,
            Finding::new(format!(
                "«{}» обліковується як введений в експлуатацію, але не має первісної вартості на рахунках 10–12",
                names.get(&asset.to_string())
            ))
            .cause("Первісну вартість об'єкта списано з рахунку активу ручною операцією або іншим документом, а не документом вибуття")
            .fix("Перевірте картку рахунку активу за об'єктом; якщо об'єкт вибув — оформіть «Вибуття необоротних активів», інакше сторнуйте помилковий запис")
            .link(catalog_link(*asset))
            .key(json_of(InUseKey {
                asset: *asset,
                in_use: true,
            }))
            .details(json_of(InUseKey {
                asset: *asset,
                in_use: true,
            })),
        ));
    }
    Ok(out)
}

/// The reminder of the step `assets.depreciation` (not a rule: a legal state before the commissioning,
/// Інструкція № 291 рах. 15): capital investments of 152 / 153 / 154 under an asset not in use.
pub fn not_commissioned(ctx: &ReadCtx<'_>, org: &Id, at: MomentBound) -> Result<Vec<Diagnostic>> {
    let names = ctx.names();
    let in_use = state::assets_in_use(ctx, org, at)?;
    let mut out = Vec::new();
    for account in CAPITAL_ACCOUNTS {
        for row in ctx.account_balance(org, &AccountQuery::new(account).by_subconto(1), at)? {
            let Some(asset) = row_asset(&row.sub)? else {
                continue;
            };
            if !row.net().is_positive() || in_use.contains(&asset) {
                continue;
            }
            out.push(
                Notice::new(
                    AssetsNotice::CapitalNotCommissioned,
                    format!(
                        "На рахунку {account} обліковується {} за «{}», не введених в експлуатацію",
                        fmt_uah(row.net()),
                        names.get(&asset.to_string())
                    ),
                )
                .cause(
                    "Капітальні інвестиції не амортизуються, доки об'єкт не введено в експлуатацію",
                )
                .link(catalog_link(asset))
                .into(),
            );
        }
    }
    Ok(out)
}

/// The rule of [`findings`] with the code `code`.
pub struct LedgerState {
    code: &'static str,
}

impl Invariant for LedgerState {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        if self.code == CARD_REGISTER_LEDGER_AGREE {
            "Залишок на рахунках необоротних активів (10–12) є лише в об'єкта, введеного в експлуатацію, і навпаки"
        } else {
            "Об'єкт в експлуатації не має капітальних інвестицій (152–154): витрати на поліпшення додано до первісної вартості"
        }
    }

    fn norm(&self) -> &str {
        if self.code == CARD_REGISTER_LEDGER_AGREE {
            "Інструкція № 291 рах. 10, 11, 12 (первісна вартість об'єктів, введених в експлуатацію); НП(С)БО 7 п. 33–34 (припинення визнання)"
        } else {
            "Інструкція № 291 рах. 15 (капітальні інвестиції до введення в експлуатацію) (абзац ще звіряємо); НП(С)БО 7 п. 14 (поліпшення збільшує первісну вартість)"
        }
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let m = RuleMeta::of(self);
        let m = if self.code == CARD_REGISTER_LEDGER_AGREE {
            m.norm(i291("рах. 10, 11, 12")).also(np7("п. 33–34"))
        } else {
            m.norm(Basis::new("Інструкція № 291", "рах. 15"))
                .also(np7("п. 14"))
        };
        m.area("assets")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[engine::closing::MONTH_CLOSING])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let at = moment(area);
        out.extend(
            findings(&ctx.read, org, at)?
                .into_iter()
                .filter(|(code, _)| *code == self.code)
                .map(|(_, f)| f),
        );
        Ok(())
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(LedgerState {
        code: CARD_REGISTER_LEDGER_AGREE,
    });
    m.rule(LedgerState {
        code: CAPITAL_INVESTMENT_CLEARED,
    });
}
