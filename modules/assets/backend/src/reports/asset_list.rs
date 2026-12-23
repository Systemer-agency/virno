//! Report `assets.list` «Відомість необоротних активів»: the assets on a date, by account, with the
//! initial cost, the accumulated depreciation and the carrying amount in accounting and tax
//! accounting. Capital investments not commissioned appear under 15x, assets held for sale under
//! 286 (П(С)БО 27).

use std::collections::BTreeMap;

use engine::acc;
use engine::assets::FixedAsset;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::report::std_params;
use engine::typed::{Account, FieldSet, Ref, ReportParams, ReportRow, ReportRowValues};
use serde::Serialize;

use super::asset_card::ASSET_CARD;
use super::depreciation_sheet::DEPRECIATION_SHEET;
use super::{account_label, add, put_amounts, read_params, year_start};
use crate::domain::accrual::Balances;
use crate::model::accounts::HELD_ACCOUNT;
use crate::model::{AssetCard, CATALOG};
use crate::queries::capital_waiting;
use crate::queries::state::{self, Standing};
use crate::review::NOT_COMMISSIONED_DAYS;

/// Code of the report.
pub const ASSET_LIST: &str = "assets.list";

/// Відомість необоротних активів на дату: первісна вартість, знос, залишкова вартість у
/// бухгалтерському і податковому обліку.
pub struct AssetList;

/// A group account is allowed (10 means all fixed assets), so there is no `$leaf`; the default is
/// the accounts of non-current assets.
fn asset_accounts(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values(
            "$account",
            &[
                acc::FIXED_ASSETS.code(),
                acc::OTHER_TANGIBLE_ASSETS.code(),
                acc::INTANGIBLE_ASSETS.code(),
                acc::CAPITAL_INVESTMENTS.code(),
                acc::ASSETS_HELD_FOR_SALE.code(),
            ],
        )
        .soft()
        .message("Рахунок {value} не є рахунком необоротних активів"),
    )
}

/// The parameters of «Відомість необоротних активів».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct ListParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "На дату")]
    pub date: Date,
    #[field(
        label = "Рахунок обліку",
        hint = "Наприклад, 10 — усі основні засоби; порожньо — усі необоротні активи",
        meta = asset_accounts
    )]
    pub account: Option<Account>,
    #[field(
        label = "Лише не введені в експлуатацію довше, ніж задано в налаштуваннях",
        hint = "Капітальні інвестиції на 152, 153, 154 довше, ніж «Не введено в експлуатацію: днів на капітальних інвестиціях» у налаштуваннях програми, — ті самі об'єкти, що показник «Не введено в експлуатацію»"
    )]
    pub not_commissioned_only: bool,
}

/// The columns of the list, for an account (group) or an asset (the row builders write the cells:
/// an amount column is blank for zero).
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct ListRow {
    #[column(label = "Необоротний актив")]
    pub name: String,
    #[column(label = "Інв. №")]
    pub inventory_number: String,
    #[column(label = "Введено в експлуатацію")]
    pub commissioned_on: Date,
    #[column(label = "Метод амортизації")]
    pub method: String,
    #[column(label = "Строк, міс.")]
    pub useful_life: i64,
    #[column(label = "Первісна вартість")]
    pub cost: Amount,
    #[column(label = "Знос")]
    pub depreciation: Amount,
    #[column(label = "Залишкова вартість")]
    pub book_value: Amount,
    #[column(label = "Вартість (податковий облік)")]
    pub tax_cost: Amount,
    #[column(label = "Амортизація (податковий облік)")]
    pub tax_depreciation: Amount,
    #[column(label = "Залишкова вартість (податковий облік)")]
    pub tax_book_value: Amount,
}

/// The parameters of the drill to «Картка рахунку»: the account and the asset as its first
/// subconto.
#[derive(Serialize)]
struct AccountCardDrill<'a> {
    account: &'a str,
    sub1: Ref<FixedAsset>,
}

/// The parameters of the drill to «Картка необоротного активу» (`AssetCardParams`): the asset
/// on the date of the list.
#[derive(Serialize)]
struct CardDrill {
    org: Id,
    asset: Ref<FixedAsset>,
    date: Date,
}

/// The parameter of the drill to «Відомість нарахування амортизації»: the asset.
#[derive(Serialize)]
struct SheetDrill {
    asset: Ref<FixedAsset>,
}

struct ListLine {
    group: String,
    card: AssetCard,
    usage: state::Usage,
    b: Balances,
    commissioned: bool,
    /// Held for sale (П(С)БО 27): shown under 286 at its carrying amount.
    held: bool,
}

impl Report for AssetList {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(ASSET_LIST, "Відомість необоротних активів")
            .params(ListParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: ListParams = read_params(params)?;
        let (org, date) = (p.org.id(), p.date);
        let filter = p.account.map(|a| a.code().to_string());
        let at = MomentBound::end_of_day(date);
        let from = year_start(date);
        // «Лише не введені в експлуатацію довше, ніж задано в налаштуваннях» shows the objects of
        // the signal «Не введено в експлуатацію» on the date of the list, chosen by the same rule.
        let waiting: Option<Vec<Ref<FixedAsset>>> = if p.not_commissioned_only {
            let days = NOT_COMMISSIONED_DAYS.get(ctx)?;
            Some(
                capital_waiting::waiting(ctx, &org, date, days)?
                    .into_iter()
                    .map(|w| w.asset)
                    .collect(),
            )
        } else {
            None
        };
        let mut lines: Vec<ListLine> = Vec::new();
        for item in ctx.catalog_items(CATALOG, Some(&org))? {
            // The error names a card that cannot be read: a list without the asset would give a
            // wrong total.
            let card = AssetCard::parse(&item)?;
            if let Some(only) = &waiting
                && !only.contains(&card.id)
            {
                continue;
            }
            let b = state::balances(ctx, &org, &card, at)?;
            let usage = state::usage(ctx, &org, card.id, at)?;
            let standing = state::standing(&usage, &b);
            let held = standing == Standing::Held;
            let commissioned = standing == Standing::Commissioned;
            if standing == Standing::Gone {
                continue;
            }
            let group = if held {
                HELD_ACCOUNT.code().to_string()
            } else if commissioned {
                card.account.code().to_string()
            } else {
                card.class.capital_account.code().to_string()
            };
            if let Some(f) = &filter
                && !group.starts_with(f.as_str())
            {
                continue;
            }
            lines.push(ListLine {
                group,
                card,
                usage,
                b,
                commissioned,
                held,
            });
        }
        lines.sort_by_cached_key(|l| {
            (
                l.group.clone(),
                l.card.inventory_number.clone(),
                engine::catalog::uk_sort_key(&l.card.name),
            )
        });
        let mut result = ReportResult::new(
            "Відомість необоротних активів",
            format!("на {}", kernel::format_date_ua(date)),
            ListRow::columns(),
        );
        let c = ListRow::F;
        let mut grand: BTreeMap<&'static str, Amount> = BTreeMap::new();
        let mut i = 0;
        while i < lines.len() {
            let group = lines[i].group.clone();
            let mut group_totals: BTreeMap<&'static str, Amount> = BTreeMap::new();
            let mut children = Vec::new();
            while i < lines.len() && lines[i].group == group {
                let l = &lines[i];
                let cost = if l.held {
                    l.b.held_for_sale
                } else if l.commissioned {
                    l.b.cost
                } else {
                    l.b.capital
                };
                let values: BTreeMap<&'static str, Amount> = [
                    (c.cost.name(), cost),
                    (c.depreciation.name(), l.b.accumulated),
                    (c.book_value.name(), cost - l.b.accumulated),
                    (c.tax_cost.name(), l.b.tax_cost),
                    (c.tax_depreciation.name(), l.b.tax_accumulated),
                    (c.tax_book_value.name(), l.b.tax_book_value()),
                ]
                .into_iter()
                .collect();
                for (k, v) in &values {
                    add(&mut group_totals, k, *v);
                }
                let mut row = ReportRow::new(1)
                    .cell(c.name.name(), &l.card.name)
                    .cell(c.inventory_number.name(), l.card.inventory_number.trim());
                if l.held {
                    if let Some(d) = l.usage.commissioned_on {
                        row = row.cell(c.commissioned_on.name(), d);
                    }
                    row = row.cell(
                        c.method.name(),
                        "Не амортизується (утримується для продажу)",
                    );
                } else if l.commissioned {
                    if let Some(d) = l.usage.commissioned_on {
                        row = row.cell(c.commissioned_on.name(), d);
                    }
                    if l.card.class.one_off {
                        row = row.cell(c.method.name(), "Одноразово при введенні / вибутті");
                    } else {
                        row = row
                            .cell(c.method.name(), l.card.method.label())
                            .cell(c.useful_life.name(), l.card.life);
                    }
                }
                row = put_amounts(row, &values);
                let card_drill = |account: &str| {
                    Drill::report(
                        "account_card",
                        std_params(
                            &org,
                            from,
                            date,
                            serde_json::to_value(AccountCardDrill {
                                account,
                                sub1: l.card.id,
                            })
                            // saturate: a structure of ids, dates and texts always serializes
                            .unwrap_or_default(),
                        ),
                    )
                };
                row = row.drill(
                    c.cost.name(),
                    card_drill(if l.held {
                        HELD_ACCOUNT.code()
                    } else if l.commissioned {
                        l.card.account.code()
                    } else {
                        l.card.class.capital_account.code()
                    }),
                );
                row = row.drill(
                    c.depreciation.name(),
                    card_drill(l.card.class.depreciation_account.code()),
                );
                let sheet = Drill::report(
                    DEPRECIATION_SHEET,
                    std_params(
                        &org,
                        from,
                        date,
                        // saturate: a structure of ids, dates and texts always serializes
                        serde_json::to_value(SheetDrill { asset: l.card.id }).unwrap_or_default(),
                    ),
                );
                row = row.drill(c.tax_depreciation.name(), sheet);
                // The name of an object leads to the object itself (its «Картка необоротного
                // активу» on the date of the list), never to a document that holds several objects;
                // the date of commissioning leads to its document.
                row = row.drill(
                    c.name.name(),
                    Drill::report(
                        ASSET_CARD,
                        serde_json::to_value(CardDrill {
                            org,
                            asset: l.card.id,
                            date,
                        })?,
                    ),
                );
                if let Some(doc) = l.usage.commissioned_by
                    && l.usage.commissioned_on.is_some()
                {
                    row = row.drill(c.commissioned_on.name(), Drill::document(doc));
                }
                children.push(row);
                i += 1;
            }
            for (k, v) in &group_totals {
                add(&mut grand, k, *v);
            }
            let label = if group.starts_with(acc::CAPITAL_INVESTMENTS.code()) {
                format!(
                    "{} (не введені в експлуатацію)",
                    account_label(ctx, &group)?
                )
            } else {
                account_label(ctx, &group)?
            };
            let mut g = put_amounts(
                ReportRow::new(0)
                    .style(RowStyle::Group)
                    .cell(c.name.name(), label),
                &group_totals,
            );
            g.children = children;
            result.rows.push(g);
        }
        for (k, v) in &grand {
            result.totals.put(k, *v);
        }
        Ok(result)
    }
}
