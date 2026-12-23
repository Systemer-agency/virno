//! «Оцінка утримуваних для продажу»: the valuation of the non-current assets held for sale (286) at
//! the balance sheet date.
//!
//! НП(С)БО 27 «Необоротні активи, утримувані для продажу, та припинена діяльність», розд. II п. 9:
//! «відображаються в бухгалтерському обліку та фінансовій звітності на дату балансу за найменшою з
//! двох величин - балансовою вартістю або чистою вартістю реалізації» (an asset held for
//! distribution to the owners is shown at the lower of the carrying amount and the fair value less
//! the costs to distribute, абз. 2). Under п. 10 the adjustment is another operating expense
//! (income). Under п. 11 a later increase of the net realizable value is income «в сумі, не
//! більшій, ніж визнані витрати від його попередніх уцінок». For every asset of the document:
//! * the net realizable value = the expected price of the sale without VAT − the costs to sell
//!   (розд. I п. 4);
//! * if it is below the carrying amount (the balance of the asset on 286): Dt 946 Ct 286 by the
//!   difference (Інструкція № 291: 946 — «уцінка … відповідно до НП(С)БО 27»);
//! * if it is above: Dt 286 Ct 719 by the difference, not more than the markdowns of the earlier
//!   valuations less the recoveries since (п. 11; 719 is other operating income, as for
//!   inventories);
//! * otherwise nothing.
//!
//! The profit tax: no differences, because the markdown and the recovery are operations of НП(С)БО
//! 27, not a revaluation of a fixed asset (ПКУ п. 138.2 абз. 3). The residual values fall in the
//! month of the disposal from 286, the book one as moved to 286.

pub mod print {
    pub mod valuation_calc;
}

use engine::acc;
use engine::assets::FixedAsset;
use engine::document::Phase;
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, Kind, NoFields, Ref, Remainder, Taken, TypedRow,
};

use super::common::{check_rows, display_bound, draft_card, path, row_card, row_error, row_msg};
use super::{ASSETS_LABEL, AssetHeldForSale};
use crate::domain::text::fmt_uah;
use crate::model::AssetCard;
use crate::model::accounts::HELD_ACCOUNT;
use crate::model::choice::{AssetState, asset_choices};
use crate::queries::state;
use crate::rules::notices::AssetsNotice;
use engine::notice::Notice;

engine::document_kind!(
    /// «Оцінка утримуваних для продажу».
    pub AssetHeldForSaleValuation = "assets.held_for_sale_valuation"
);
engine::typed_document!(
    AssetHeldForSaleValuation => header = ValuationHeader, tables = ValuationTables, totals = NoFields
);

/// Code of the document type.
pub const HELD_FOR_SALE_VALUATION: &str = AssetHeldForSaleValuation::CODE;

/// The account of the markdown (Інструкція № 291: 946 — уцінка активів за НП(С)БО 27).
pub const MARKDOWN_ACCOUNT: acc::AnyAccount = acc::INVENTORY_IMPAIRMENT.any();
/// The account of the recovery of an earlier markdown: other operating income (НП(С)БО 27 розд. II
/// п. 10, 11; 719, as for inventories).
pub const RECOVERY_ACCOUNT: acc::AnyAccount = acc::OTHER_OPERATING_INCOME_ITEMS.any();

/// The header: the basis of the valuation.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ValuationHeader {
    #[field(label = "Підстава", hint = "Наприклад, комерційна пропозиція покупця")]
    pub reason: Option<String>,
}

/// A row: the asset, its expected price and the costs to sell; the rest is computed.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ValuationLine {
    #[field(
        label = "Необоротний актив",
        meta = |f| asset_choices(
            f,
            &[AssetState::Held],
            "Необоротний актив «{value}» не утримується для продажу",
        )
    )]
    pub asset: Ref<FixedAsset>,
    #[field(
        label = "Очікувана ціна продажу без ПДВ",
        hint = "Для розподілу між власниками — справедлива вартість"
    )]
    pub expected_price: Amount,
    #[field(
        label = "Витрати на продаж",
        hint = "Крім фінансових витрат і податку на прибуток (НП(С)БО 27 розд. I п. 4)"
    )]
    pub costs_to_sell: Option<Amount>,
    #[field(label = "Балансова вартість", read_only)]
    pub book_value: Option<Amount>,
    #[field(label = "Чиста вартість реалізації", read_only)]
    pub net_realizable_value: Option<Amount>,
    #[field(
        label = "Попередні уцінки",
        read_only,
        hint = "Межа відновлення (НП(С)БО 27 розд. II п. 11)"
    )]
    pub markdowns: Option<Amount>,
    #[field(
        label = "Уцінка (−) / відновлення (+)",
        read_only,
        hint = "Дт 946 Кт 286 / Дт 286 Кт 719"
    )]
    pub adjustment: Option<Amount>,
}

/// The table parts of «Оцінка утримуваних для продажу».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ValuationTables {
    #[table(label = ASSETS_LABEL)]
    pub assets: Vec<ValuationLine>,
}

/// The valuation of one asset: what the books hold and what the document makes of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Valuation {
    /// The asset's balance on 286 before the document.
    pub book_value: Amount,
    pub net_realizable_value: Amount,
    /// The markdowns by earlier valuations less the recoveries since.
    pub markdowns: Amount,
    /// Negative for a markdown, positive for a recovery, zero for nothing.
    pub adjustment: Amount,
}

/// The valuation at the lower of the carrying amount and the net realizable value
/// (НП(С)БО 27 розд. II п. 9–11): pure arithmetic.
pub fn valuation(book_value: Amount, net_realizable_value: Amount, markdowns: Amount) -> Valuation {
    let adjustment = if net_realizable_value < book_value {
        net_realizable_value - book_value
    } else {
        (net_realizable_value - book_value)
            .min_of(markdowns.max_of(Amount::ZERO))
            .max_of(Amount::ZERO)
    };
    Valuation {
        book_value,
        net_realizable_value,
        markdowns,
        adjustment,
    }
}

/// The markdowns of the asset held for sale through `at`: Dt 946 Ct 286 less Dt 286 Ct 719 of the
/// asset (from the valuations of this document type and the accountant's own entries alike).
pub fn markdowns(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    at: MomentBound,
) -> Result<Amount> {
    let id = asset.to_string();
    let mut out = Amount::ZERO;
    // Reads the entries of the asset on 286 (the asset is the first subconto there): a bounded
    // read.
    for e in ctx.key_entries(org, &SubcontoKey::new(HELD_ACCOUNT.code(), &id), None, None)? {
        if !at.includes(e.moment) {
            continue;
        }
        if e.entry.dr.code() == MARKDOWN_ACCOUNT.code()
            && HELD_ACCOUNT.is(&e.entry.cr)
            && e.entry.cr_sub[0].as_deref() == Some(id.as_str())
        {
            out += e.entry.amount;
        }
        if e.entry.cr.code() == RECOVERY_ACCOUNT.code()
            && HELD_ACCOUNT.is(&e.entry.dr)
            && e.entry.dr_sub[0].as_deref() == Some(id.as_str())
        {
            out -= e.entry.amount;
        }
    }
    Ok(out)
}

/// Values the asset of a card at `at` by the price and the costs of a row.
fn value_of(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    card: &AssetCard,
    (price, costs): (Amount, Amount),
    at: MomentBound,
) -> Result<Valuation> {
    let b = state::balances(ctx, org, card, at)?;
    Ok(valuation(
        b.held_for_sale,
        price - costs,
        markdowns(ctx, org, card.id, at)?,
    ))
}

impl DocumentType for AssetHeldForSaleValuation {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            HELD_FOR_SALE_VALUATION,
            "Оцінка утримуваних для продажу",
            "Оцінка утримуваних для продажу",
        )
        .number_prefix("ОУ-")
        // Posting writes entries and does not move any register.
        .writes_entries()
        .based_on_type::<AssetHeldForSale>()
        .base_date(BaseDate::consumes(
            "оцінюють на дату балансу об'єкт, переведений до утримуваних для продажу цим документом",
        ))
        .base_side_none(
            "an asset document has no side (counterparty, employee): the base only fills the assets",
        )
        .header_of::<ValuationHeader>()
        .tables_of::<ValuationTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let at = display_bound(doc);
        let org = doc.org;
        let f = ValuationLine::F;
        for row in doc.rows_mut(ValuationTables::F.assets.name()) {
            let Some(card) = draft_card(ctx, row.read(f.asset)?)? else {
                continue;
            };
            // saturate: a draft row without the price or the costs values them at zero
            let price = row.read(f.expected_price)?.unwrap_or(Amount::ZERO);
            // saturate: no costs to sell entered means none
            let costs = row.read(f.costs_to_sell)?.unwrap_or(Amount::ZERO);
            let v = value_of(ctx, &org, &card, (price, costs), at)?;
            row.write(f.book_value, v.book_value);
            row.write(f.net_realizable_value, v.net_realizable_value);
            row.write(f.markdowns, v.markdowns);
            row.write(f.adjustment, v.adjustment);
        }
        Ok(())
    }

    /// If the net realizable value is not below the carrying amount and there is no markdown to
    /// recover, there is nothing to adjust (the document still records the valuation).
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let at = display_bound(doc);
        let f = ValuationLine::F;
        for (i, row) in doc
            .table_draft(ValuationTables::F.assets)
            .strict()?
            .into_iter()
            .enumerate()
        {
            let (Some(card), Some(price)) = (draft_card(ctx, row.asset)?, row.expected_price)
            else {
                continue;
            };
            // saturate: no costs to sell entered means none
            let costs = row.costs_to_sell.unwrap_or(Amount::ZERO);
            let v = value_of(ctx, &doc.org, &card, (price, costs), at)?;
            if v.adjustment.is_zero() && v.book_value.is_positive() {
                out.notice(Notice::on(
                    AssetsNotice::HeldForSaleNoAdjustment,
                    FieldError::new(
                    path(i, f.net_realizable_value.name()),
                    row_msg(
                        i,
                        format!(
                            "чиста вартість реалізації {} не менша за балансову вартість {} — коригування немає{}",
                            fmt_uah(v.net_realizable_value),
                            fmt_uah(v.book_value),
                            if v.net_realizable_value > v.book_value {
                                " (попередніх уцінок, які можна відновити, немає — НП(С)БО 27 розд. II п. 11)"
                            } else {
                                ""
                            }
                        ),
                    ),
                )));
            }
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let org = ctx.org();
        let asset_field = ValuationLine::F.asset.name();
        let mut set = MovementSet::new();
        for (i, line) in doc.table(ValuationTables::F.assets)?.iter().enumerate() {
            let card = row_card(ctx, &org, i, line.asset)?;
            let usage = state::usage(ctx, &org, card.id, ctx.at())?;
            if usage.held_for_sale.is_none() {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{} не утримується для продажу: оцінюються лише об'єкти на рахунку 286 (НП(С)БО 27)",
                        card.title()
                    ),
                ));
            }
            // saturate: no costs to sell entered means none
            let costs = line.costs_to_sell.unwrap_or(Amount::ZERO);
            let v = value_of(ctx, &org, &card, (line.expected_price, costs), ctx.at())?;
            if v.adjustment.is_negative() {
                set.entry(
                    GlEntry::between(
                        MARKDOWN_ACCOUNT.account(),
                        HELD_ACCOUNT.account(),
                        -v.adjustment,
                    )
                    .cr_subs([card.id])
                    .content(format!(
                        "Уцінка утримуваного для продажу {} до чистої вартості реалізації",
                        card.title()
                    )),
                );
            } else if v.adjustment.is_positive() {
                set.entry(
                    GlEntry::between(HELD_ACCOUNT.account(), RECOVERY_ACCOUNT.account(), v.adjustment)
                        .dr_subs([card.id])
                        .content(format!(
                            "Відновлення вартості утримуваного для продажу {} у межах попередніх уцінок",
                            card.title()
                        )),
                );
            }
        }
        Ok(set)
    }
}

/// «Оцінка утримуваних для продажу» на підставі «Переведення до утримуваних для продажу»: its
/// assets, each once.
impl engine::typed::FromBasis<AssetHeldForSale> for AssetHeldForSaleValuation {
    fn from_basis(
        basis: &DocDraft<AssetHeldForSale>,
        taken: &Taken,
        _r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let rows = doc.rows_mut(ValuationTables::F.assets.name());
        for asset in super::common::source_assets(basis) {
            let mut r = Row::new();
            r.write(ValuationLine::F.asset, asset);
            rows.push(r);
        }
        Ok(taken.whole())
    }
}

/// The invariants of «Оцінка утримуваних для продажу» (`engine::typed::DocInvariants`): the rows of
/// assets, a price not below zero.
impl DocInvariants for AssetHeldForSaleValuation {
    type Reading = DocDraft<AssetHeldForSaleValuation>;

    fn check_reads(
        doc: &Self::Reading,
        _r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let lines = &doc.tables.assets;
        check_rows(lines.iter().map(|l| l.asset), errors);
        let f = ValuationLine::F;
        for (i, l) in lines.iter().enumerate() {
            if l.expected_price.is_some_and(Amount::is_negative) {
                errors.push(FieldError::new(
                    path(i, f.expected_price.name()),
                    row_msg(i, "очікувана ціна продажу не може бути від'ємною"),
                ));
            }
            if l.costs_to_sell.is_some_and(Amount::is_negative) {
                errors.push(FieldError::new(
                    path(i, f.costs_to_sell.name()),
                    row_msg(i, "витрати на продаж не можуть бути від'ємними"),
                ));
            }
        }
        Ok(())
    }
}

/// The assets that posted documents of this type valued on `date`: the month closing of the balance
/// sheet date asks for them.
pub fn valued_on(ctx: &dyn PostingReads, org: &Id, date: Date) -> Result<Vec<Ref<FixedAsset>>> {
    let mut out = Vec::new();
    for doc in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![HELD_FOR_SALE_VALUATION.to_string()]),
        from: Some(date),
        to: Some(date),
        status: Some(DocStatus::Posted),
        ..DocFilter::default()
    })? {
        for row in doc.table_draft(ValuationTables::F.assets).strict()? {
            if let Some(asset) = row.asset {
                out.push(asset);
            }
        }
    }
    Ok(out)
}

/// Registers the print form of the document.
pub(crate) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::valuation_calc::ValuationCalc);
}
