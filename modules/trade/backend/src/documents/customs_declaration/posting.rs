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

/// Where the duty and the excise of the rows of a receipt go: the warehouse of its batch.
struct Place {
    warehouse: Id,
    /// The currency of the contract of the receipt — one for the declaration.
    currency: String,
    /// The duty and the excise join the cost of the batch when both the goods and the declaration
    /// are there — on the date of the receipt when the declaration is earlier, for each receipt
    /// of the declaration its own (the tax credit stays on the date of the declaration, п. 187.8,
    /// 198.2 ПКУ).
    capitalized_at: Option<Moment>,
}

impl Place {
    fn of(ctx: &PostingCtx<'_>, doc: &Document, receipt: &Id, field: &str) -> Result<Place> {
        let b = basis(ctx, ctx.document(receipt)?)?;
        let warehouse = b
            .warehouse
            .map(|w| w.id())
            .ok_or_else(|| Error::field(field, "У документі надходження не вказано склад"))?;
        let at = b.receipt.moment();
        Ok(Place {
            warehouse,
            currency: b.currency,
            capitalized_at: (at > doc.moment()).then_some(at),
        })
    }
}

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let typed = doc_in::<CustomsDeclaration>(doc.clone(), &Currencies::of(ctx))?;
    // The receipts of the rows: the goods of several of one foreign contract (the invariants).
    let mut places: BTreeMap<Id, Place> = BTreeMap::new();
    for (i, row) in typed.tables.goods.iter().enumerate() {
        let id = row.receipt.id();
        if let std::collections::btree_map::Entry::Vacant(slot) = places.entry(id) {
            let field = format!("{GOODS}[{i}].{}", CustomsGoodsRow::F.receipt.name());
            slot.insert(Place::of(ctx, doc, &id, &field)?);
        }
    }
    let currency = typed
        .tables
        .goods
        .first()
        .and_then(|r| places.get(&r.receipt.id()))
        .map(|p| p.currency.clone())
        .ok_or_else(|| Error::field(GOODS, "Додайте рядок товарів"))?;
    // With no rate at all, this is the error of the field «Курс» (the invariants report it first,
    // with the other errors of the declaration).
    let rate = fx_rate(ctx, &currency, doc.date)?.ok_or_else(|| {
        Error::field(
            CustomsDeclarationHeader::F.rate.name(),
            missing_rate_text(&currency, doc.date),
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
    let mut set = MovementSet::new();
    let mut by_rate: BTreeMap<String, CustomsAmounts> = BTreeMap::new();
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    for (i, row) in typed.tables.goods.iter().enumerate() {
        let item = row.item.id();
        let receipt = row.receipt.id();
        let Place {
            warehouse,
            capitalized_at,
            ..
        } = &places[&receipt];
        let vat_rate = row_vat_rate(&rates, row.vat_rate)?;
        let a = row_amounts(&rates, RowValues::of_row(row), rate, &vat_rate)?;
        // The duty joins the cost of the batch on the stock account of the item's kind.
        let stock = match res.accounts(ctx, &item)?.stock {
            Some(code) => Account::parse(&code, &chart)?,
            None => acc.goods_stock.clone(),
        };
        let to_inventory = |sum: Amount, what: &str| {
            let e = GlEntry::between(stock.clone(), account.clone(), sum)
                .dr_by_kind(&chart, [("item", item), ("warehouse", *warehouse)])
                .cr_subs(parties)
                .content(format!("{what}, МД {number}"));
            match capitalized_at {
                Some(m) => e.at(*m),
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
                .dim("warehouse", *warehouse)
                .dim("item", item)
                .dim("batch", receipt)
                .amount("amount", capitalized)
                .line(line_no(i));
            set.movement(match capitalized_at {
                Some(m) => mv.at(*m),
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
