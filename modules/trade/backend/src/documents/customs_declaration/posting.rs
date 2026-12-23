//! Posting of «Митна декларація (імпорт)»: the duty and excise (and, for a non-payer, the VAT) go
//! into the cost of the receipt's batch; for a VAT payer the import VAT is Dt 641 Ct 377 with its
//! movements of `trade.customs_vat` by rate (see the documentation of the type).

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::{Account, Currencies, Ref, RegisterRecord, doc_in};

use super::model::{CustomsDeclaration, CustomsDeclarationHeader, CustomsGoodsRow};
use super::{
    RowValues, basis, customs_account, fx_rate, missing_rate_text, row_amounts, row_vat_rate,
};
use crate::documents::common::{GOODS, Side, line_no, load_deal};
use crate::domain::customs::CustomsAmounts;
use crate::model::accounts::TradeAccounts;
use crate::model::items::Resolver;
use crate::registers::customs_vat::CustomsVatMove;

/// Code of the VAT in the `tax` catalog (subconto of 641).
const VAT_TAX: &str = "vat";

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let typed = doc_in::<CustomsDeclaration>(doc.clone(), &Currencies::of(ctx))?;
    // The rows name one receipt per declaration (the invariants reject others).
    let receipt_field = format!("{GOODS}[0].{}", CustomsGoodsRow::F.receipt.name());
    let receipt_id = typed
        .tables
        .goods
        .first()
        .map(|r| r.receipt.id())
        .ok_or_else(|| Error::field(GOODS, "Додайте рядок товарів"))?;
    let b = basis(ctx, ctx.document(&receipt_id)?)?;
    let warehouse = b.warehouse.map(|w| w.id()).ok_or_else(|| {
        Error::field(
            receipt_field.as_str(),
            "У документі надходження не вказано склад",
        )
    })?;
    // With no rate at all, this is the error of the field «Курс» (the invariants report it first,
    // with the other errors of the declaration).
    let rate = fx_rate(ctx, &b.currency, doc.date)?.ok_or_else(|| {
        Error::field(
            CustomsDeclarationHeader::F.rate.name(),
            missing_rate_text(&b.currency, doc.date),
        )
    })?;
    let deal = load_deal(
        ctx,
        doc,
        Side::Supplier,
        CustomsDeclarationHeader::F.counterparty.name(),
        "contract",
    )?;
    let res = Resolver::for_posting(ctx)?;
    let acc: &TradeAccounts = res.trade();
    let chart = ctx.chart()?;
    let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    let account = customs_account(typed.header.customs_account.as_ref());
    let number = typed.header.declaration_number.trim().to_string();
    let parties = [deal.counterparty, deal.contract];
    // The duty and excise join the cost of the batch once both the goods and the declaration are
    // there, that is, on the date of the receipt when the declaration is earlier (the tax credit
    // stays on the date of the declaration, п. 187.8, 198.2 ПКУ).
    let receipt_doc = ctx.document(&receipt_id)?;
    let capitalized_at = (receipt_doc.moment() > doc.moment()).then(|| receipt_doc.moment());
    let mut set = MovementSet::new();
    let mut by_rate: BTreeMap<String, CustomsAmounts> = BTreeMap::new();
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    for (i, row) in typed.tables.goods.iter().enumerate() {
        let item = row.item.id();
        let vat_rate = row_vat_rate(&rates, row.vat_rate)?;
        let a = row_amounts(&rates, RowValues::of_row(row), rate, &vat_rate)?;
        // The duty joins the cost of the batch on the stock account of the item's kind.
        let stock = match res.accounts(ctx, &item)?.stock {
            Some(code) => Account::parse(&code, &chart)?,
            None => acc.goods_stock.clone(),
        };
        let to_inventory = |sum: Amount, what: &str| {
            let e = GlEntry::between(stock.clone(), account.clone(), sum)
                .dr_by_kind(&chart, [("item", item), ("warehouse", warehouse)])
                .cr_subs(parties)
                .content(format!("{what}, МД {number}"));
            match capitalized_at {
                Some(m) => e.at(m),
                None => e,
            }
        };
        let mut capitalized = a.duty + a.excise;
        set.entry(to_inventory(a.duty, "Ввізне мито"));
        set.entry(to_inventory(
            a.excise,
            "Акцизний податок при ввезенні товарів",
        ));
        if !payer {
            set.entry(to_inventory(
                a.vat,
                "ПДВ при ввезенні товарів (неплатник ПДВ — у собівартість)",
            ));
            capitalized += a.vat;
        }
        if !capitalized.is_zero() {
            let mv = RegMovement::receipt("stock")
                .dim("warehouse", warehouse)
                .dim("item", item)
                .dim("batch", b.receipt.id)
                .amount("amount", capitalized)
                .line(line_no(i));
            set.movement(match capitalized_at {
                Some(m) => mv.at(m),
                None => mv,
            });
        }
        let total = by_rate.entry(vat_rate).or_default();
        total.customs_value += a.customs_value;
        total.duty += a.duty;
        total.excise += a.excise;
        total.base += a.base;
        total.vat += a.vat;
    }
    if payer {
        let vat_tax = ctx.require_catalog_by_code("tax", VAT_TAX)?;
        for (rate_code, a) in &by_rate {
            set.entry(
                GlEntry::between(engine::acc::TAXES.account(), account.clone(), a.vat)
                    .dr_subs([vat_tax.id])
                    .cr_subs(parties)
                    .content(format!("ПДВ при ввезенні товарів, МД {number}")),
            );
            set.movement(
                CustomsVatMove {
                    customs: Ref::new(deal.counterparty),
                    declaration: number.to_string(),
                    rate: rate_code.to_string(),
                    customs_value: a.customs_value,
                    duty: a.duty,
                    base: a.base,
                    vat: a.vat,
                }
                .receipt(),
            );
        }
    }
    Ok(set)
}
