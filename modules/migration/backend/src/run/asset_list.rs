//! Rows of the fixed asset list: the core's card and the depreciation fields that the assets module
//! adds; the amounts go to `assets.opening` ([`super::AssetInfo`]).

use engine::accounting::assets::{FixedAsset, FixedAssetData};
use engine::kinds::Division;
use engine::prelude::*;
use engine::typed::{Account as AccountCode, Kind};

use crate::report::MigrationNotice as N;

use super::catalog::Desired;
use super::lists::{DEFAULT_EXPENSE_ACCOUNT, Seen, ext, place, text_of};
use super::{AssetInfo, Run};
use crate::dict::dict;
use crate::model::AssetMethodValue;
use crate::read::values;
use crate::report::Place;
use crate::run::catalog::UpsertAt;
use crate::sheet::fields::fixed_assets as af;
use crate::sheet::{DataRow, Sheet};

impl Run<'_> {
    pub(super) fn asset_row(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        s: &Sheet,
        r: &DataRow,
        seen: &mut Seen,
    ) -> Result<()> {
        let f = FixedAssetData::F;
        let p = place(s, r);
        let Some(name) = self.required_name(&p, r, af::NAME) else {
            return Ok(());
        };
        let Some(inventory) = r.text(af::INVENTORY_NUMBER) else {
            self.report.error(p.at(
                "inventory_missing",
                "не заповнено інвентарний номер — рядок не переноситься",
            ));
            return Ok(());
        };
        let account_text = r
            .text(af::ACCOUNT)
            .unwrap_or_else(|| engine::acc::MACHINERY.code().into());
        let account = match self.map_simple(&account_text) {
            Some(a) => a,
            None => {
                self.report.error(p.at(
                    "unknown_account",
                    format!("рахунку {account_text} немає в плані рахунків — вкажіть відповідність на кроці «Рахунки»"),
                ));
                return Ok(());
            }
        };
        let Some(commissioned) = self.date_field(&p, r, s, af::COMMISSIONED_ON) else {
            return Ok(());
        };
        let mut amounts = [None; 7];
        for (i, field) in [
            af::COST,
            af::ACCUMULATED,
            af::TAX_COST,
            af::TAX_ACCUMULATED,
            af::RESIDUAL_VALUE,
            af::PRIOR_WRITEDOWNS,
            af::PRIOR_IMPAIRMENT,
        ]
        .into_iter()
        .enumerate()
        {
            match self.amount_field(&p, r, s, field) {
                Some(a) => amounts[i] = a,
                None => return Ok(()),
            }
        }
        let [
            cost,
            accumulated,
            tax_cost,
            tax_accumulated,
            residual,
            prior_writedowns,
            prior_impairment,
        ] = amounts;
        let mut d = Desired::named(name.clone());
        d.set(f.inventory_number, inventory.clone());
        d.set(f.account, AccountCode::new(account.clone()));
        // The cost address of the depreciation: the account of the file (92 without one) and the
        // division below.
        let expense_account = match r
            .text(af::EXPENSE_ACCOUNT)
            .and_then(|t| values::account_code(&t))
        {
            Some(a) => AccountCode::new(a),
            None => {
                self.report.notice(p.notice_at(
                    N::AssetExpenseAccountDefault,
                    "рахунку витрат на амортизацію у файлі немає — указано 92",
                ));
                DEFAULT_EXPENSE_ACCOUNT.account()
            }
        };
        if let Some(m) = r.text(af::METHOD) {
            match dict().asset_methods.get(&m) {
                Some(AssetMethodValue::Unsupported) | None => {
                    self.report.error(p.at(
                        "asset_method_unsupported",
                        format!("метод амортизації «{m}» не підтримується — виберіть метод у файлі (прямолінійний, зменшення залишкової вартості, кумулятивний, виробничий)"),
                    ));
                    return Ok(());
                }
                Some(AssetMethodValue::Method(code)) => d.set_ext(ext::METHOD, json!(code)),
            }
        }
        let life = match (r.text(af::USEFUL_LIFE), r.text(af::USEFUL_LIFE_YEARS)) {
            // saturate: a useful life that is not a number is none: the line is reported
            (Some(m), _) => m.parse::<i64>().ok(),
            // saturate: a useful life that is not a number is none: the line is reported
            (None, Some(y)) => y.parse::<i64>().ok().map(|y| y * 12),
            _ => None,
        };
        if let Some(l) = life {
            d.set_ext(ext::USEFUL_LIFE, json!(l));
        }
        if let Some(a) = residual {
            d.set_ext(ext::RESIDUAL_VALUE, json!(a.to_string()));
        }
        // The tax useful life of a fixed asset does not come from the file: ПКУ пп. 138.3.3 fixes
        // it (the accounting one, but not less than the minimum of the group), and the card fills
        // it in and refuses any other (mod-assets). A BAS term other than the lawful one does not
        // stop the transfer: the card gets the lawful one and the row a warning
        // (`lawful_tax_life_warning`). The other cards (intangible assets, п. 138.3.4, and
        // low-value assets) keep the file's.
        let bas_tax_life = r
            .text(af::TAX_USEFUL_LIFE)
            // saturate: a tax useful life that is not a number is none: the accounting one is taken
            .and_then(|t| t.parse::<i64>().ok());
        let tax_life_by_card = card_fills_tax_life(&account);
        if let Some(t) = bas_tax_life
            && !tax_life_by_card
        {
            d.set_ext(ext::TAX_USEFUL_LIFE, json!(t));
        }
        d.set_opt(f.serial_number, r.text(af::SERIAL_NUMBER));
        // The tax group: «4», «Група 4», «4.1»; if empty, it comes from the account (ПКУ
        // пп. 138.3.3, п. 138.3.4).
        let group = r.text(af::TAX_GROUP).map(|g| {
            let g = g.to_lowercase().replace("група", "").replace(',', ".");
            g.trim().to_string()
        });
        match group.filter(|g| !g.is_empty()) {
            Some(g) => d.set_ext(ext::TAX_GROUP, json!(g)),
            None => match dict().tax_groups_by_account.get(&account) {
                Some(g) => {
                    d.set_ext(ext::TAX_GROUP, json!(g));
                    self.report.notice(p.notice_at(N::TaxGroupDerived,
                        format!("податкової групи у файлі немає — визначено за рахунком {account}: група {g} (ПКУ пп. 138.3.3)"),
                    ));
                }
                None => {
                    self.report.error(p.at(
                        "tax_group_missing",
                        format!("для рахунку {account} податкову групу не визначити автоматично — вкажіть її у файлі"),
                    ));
                    return Ok(());
                }
            },
        }
        let division = match r.text(af::DIVISION) {
            Some(div) => self.named(ctx, Division::CODE, &p, &div),
            None => None,
        };
        d.set(
            f.expense,
            engine::analytics::CostAddress::by_kind(expense_account, [(Division::CODE, division)])?,
        );
        let key = format!("inv:{inventory}");
        if let Some(first) = seen.get(&key).cloned() {
            self.duplicate(FixedAsset::CODE, &p, &name, &d, &first);
            return Ok(());
        }
        let rctx = ctx.read();
        let mut found = self
            .linked(&rctx, FixedAsset::CODE, &key)?
            .map(|id| (id, "link".to_string()));
        if found.is_none() {
            found = self
                .find_by(&rctx, FixedAsset::CODE, |a| {
                    Ok(text_of(&a.data, f.inventory_number)?.trim() == inventory)
                })?
                .first()
                .map(|id| (*id, "inv".to_string()));
        }
        if found.is_none()
            && let [one] = self.by_name(&rctx, FixedAsset::CODE, &name)?.as_slice()
        {
            found = Some((*one, "name".to_string()));
        }
        let (id, rec) = self.upsert(
            ctx,
            UpsertAt {
                ty: FixedAsset::CODE,
                place: &p,
                text: &name,
            },
            d.clone(),
            found,
            Some(&key),
        );
        self.report.item(rec);
        if let (Some(id), Some(bas), true) = (id, bas_tax_life, tax_life_by_card) {
            self.lawful_tax_life_warning(ctx, &p, id, bas)?;
        }
        if let Some(id) = id {
            self.assets.insert(
                id,
                AssetInfo {
                    place: p.clone(),
                    commissioned_on: commissioned,
                    cost,
                    accumulated,
                    tax_cost,
                    tax_accumulated,
                    prior_writedowns,
                    prior_impairment,
                },
            );
        }
        seen.insert(key, (r.num, d, id));
        Ok(())
    }
}

impl Run<'_> {
    /// The warning for a row whose tax useful life in BAS differs from the one the card filled in
    /// by ПКУ пп. 138.3.3: «у BAS податковий строк 24 міс. коротший за законний; застосовано 36
    /// міс. …». A shorter one could be lawful only under п. 43-1 підрозд. 4 розд. XX ПКУ, which the
    /// program does not implement yet.
    fn lawful_tax_life_warning(
        &mut self,
        ctx: &WriteCtx<'_>,
        p: &Place,
        id: Id,
        bas: i64,
    ) -> Result<()> {
        let saved = match self.get(FixedAsset::CODE, &id).cloned() {
            Some(item) => Some(item),
            None => ctx.catalog_item_opt(&id)?,
        };
        // The card writes the lawful term as a number (`mod-assets`, the `fill` of the card).
        let Some(lawful) = saved
            .as_ref()
            .and_then(|item| item.data.get(ext::TAX_USEFUL_LIFE))
            .and_then(Value::as_i64)
        else {
            return Ok(());
        };
        if lawful == bas {
            return Ok(());
        }
        let (than, tail) = if bas < lawful {
            (
                "коротший",
                ". Якщо ви застосовували п. 43-1 підрозд. 4 розд. XX ПКУ (мінімальний строк незалежно від бухгалтерського) — облік за п. 43-1 підрозд. 4 розд. XX ПКУ програма поки не веде",
            )
        } else {
            ("довший", "")
        };
        self.report.notice(p.notice_at(N::TaxUsefulLifeLawful,
            format!(
                "у BAS податковий строк {bas} міс. {than} за законний; застосовано {lawful} міс. — бухгалтерський строк, не менший за мінімальний строк податкової групи, інакше мінімальний (пп. 138.3.3 ПКУ). Податковий знос на дату залишків, якого немає у файлі, рахується за застосованим строком — звірте його з поданими деклараціями{tail}"
            ),
        ));
        Ok(())
    }
}

/// Whether the card for the account fills in the tax useful life itself (ПКУ пп. 138.3.3,
/// `mod-assets` `fixed_asset::validate::lawful_tax_life`): a fixed asset (102–109) or another
/// non-current tangible asset with a useful life (113–117). Land (101), library collections and
/// low-value assets (111, 112, with no accounting useful life) and intangible assets (12x,
/// п. 138.3.4) keep the term of the file.
fn card_fills_tax_life(account: &str) -> bool {
    const ACCOUNTS: &[&str] = &[
        engine::acc::LAND_IMPROVEMENTS.code(),
        engine::acc::BUILDINGS.code(),
        engine::acc::MACHINERY.code(),
        engine::acc::VEHICLES.code(),
        engine::acc::TOOLS_AND_INVENTORY.code(),
        engine::acc::ANIMALS.code(),
        engine::acc::PERENNIAL_PLANTINGS.code(),
        engine::acc::OTHER_FIXED_ASSETS.code(),
        engine::acc::TEMPORARY_STRUCTURES.code(),
        engine::acc::NATURAL_RESOURCES.code(),
        engine::acc::RETURNABLE_CONTAINERS.code(),
        engine::acc::RENTAL_ITEMS.code(),
        engine::acc::OTHER_TANGIBLE_NONCURRENT_ASSETS.code(),
    ];
    ACCOUNTS.iter().any(|a| account.starts_with(a))
}
