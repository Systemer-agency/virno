//! «Акт приймання-передачі основних засобів» to the buyer is the print form of «Вибуття необоротних
//! активів» (`assets.disposal`) of the kind «Продаж»: the default form of such a document
//! ([`super::oz3::Oz3`] does not apply to a sale).
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the title with the number and the date, the seller
//! (the organization) and the buyer with codes, tax status, addresses and bank accounts, the
//! contract, the objects with inventory and serial numbers, units, quantities, prices and amounts
//! without VAT, VAT and the total, the total in words with the VAT line, the statement of the
//! parties, positions and names of the responsible persons with places to sign.

use engine::prelude::*;
use engine::typed::{FieldSet, TypedRow};
use engine::vat::VatRate;
use print::data::{self, Align, Col, Signature, Table};
use print::{format, words};
use serde::Serialize;

use super::oz3::rows;
use crate::documents::DISPOSAL;
use crate::documents::asset_disposal::{DisposalHeader, DisposalOp};
use crate::print::common::{
    ASSETS_TYP, ASSETS_TYP_PATH, Obj, expect_document, is_sale, number_or_blank,
};

/// The data of the act (`asset_sale_act.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SaleActData {
    frame: Value,
    title: &'static str,
    number: String,
    date: String,
    seller: engine::Party,
    buyer: Option<engine::Party>,
    contract: String,
    reason: String,
    intro: String,
    lines: Table,
    count: usize,
    totals: Vec<[String; 2]>,
    words: String,
    vat_words: String,
    statement: &'static str,
    signatures: [Value; 4],
    footnote: &'static str,
    comment: String,
}

/// Code of the form.
pub const ASSET_SALE_ACT: &str = "assets.sale_act";

const TEMPLATE: &str = include_str!("../../../../templates/asset_sale_act.typ");
const TITLE: &str = "Акт приймання-передачі основних засобів";
const LABEL: &str = "Акт приймання-передачі ОЗ покупцю";

/// «Акт приймання-передачі основних засобів» to the buyer.
pub struct AssetSaleAct;

impl PrintForm for AssetSaleAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(ASSET_SALE_ACT, LABEL).document(DISPOSAL)
    }

    /// Only a disposal by sale is handed over to a buyer.
    fn applies(&self, _ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
        is_sale(doc)
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        build(ctx, expect_document(input, LABEL)?)
    }
}

/// The contract as printed: «Договір № … від …» by its number and date
/// (`engine::core_catalogs::contract_caption`).
fn contract_text(ctx: &PrintCtx<'_>, doc: &Document) -> Result<String> {
    let Some(contract) = doc.header.read(DisposalOp::F.contract)? else {
        return Ok(String::new());
    };
    let item = ctx.catalog_item(&contract.id())?;
    // «Основний договір» without a number and a date is no document to refer to
    if !engine::settlements::main_contract::printed(&item)? {
        return Ok(String::new());
    }
    engine::core_catalogs::contract_caption_of(&item)
}

/// The data of the act for a sale.
fn build(ctx: &PrintCtx<'_>, doc: &Document) -> Result<PrintSource> {
    // The payment details come from the bank account of the document.
    let op = DisposalOp::F;
    let currency = engine::cash::receiving::payment_currency(ctx, doc, op.contract.name())?;
    let seller = ctx.payee(doc, op.contract.name(), &currency)?;
    // The prices are in the contract currency: a sale under a contract in euros is printed in
    // euros, its amount in words too.
    let money = kernel::Currency::parse(&engine::fx::document_currency(ctx, doc)?)
        .map_err(|e| Error::validation(e.to_string()))?;
    let unit = if money.is_uah() {
        "грн".to_string()
    } else {
        money.as_str().to_string()
    };
    let price_label = format!("Ціна без ПДВ, {unit}");
    let sum_label = format!("Сума без ПДВ, {unit}");
    let buyer = match doc.header.read(DisposalHeader::F.counterparty)? {
        Some(cp) => Some(ctx.party(&cp.id(), doc.date)?),
        None => None,
    };
    // Uses fixed widths (175 mm in total); the name takes the rest.
    let mut table = Table::new(vec![
        Col::fixed("№ з/п", 10, Align::Center),
        Col::text("Найменування об'єкта", 1),
        Col::fixed("Інвентарний номер", 20, Align::Center),
        Col::fixed("Заводський номер", 22, Align::Center),
        Col::fixed("Од. вим.", 12, Align::Center),
        Col::fixed("Кількість", 16, Align::Right),
        Col::fixed(&price_label, 24, Align::Right),
        Col::fixed(&sum_label, 24, Align::Right),
    ])
    .size(75);
    let (mut net, mut vat, mut total) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
    let mut rates: Vec<String> = Vec::new();
    let mut count = 0;
    for (i, row) in rows(doc)?.into_iter().enumerate() {
        let Some(asset) = row.asset else {
            continue;
        };
        let obj = Obj::load(ctx, &asset.id())?;
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let amount = row.amount.unwrap_or(Amount::ZERO);
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let row_vat = row.vat.unwrap_or(Amount::ZERO);
        net += amount;
        vat += row_vat;
        total += amount + row_vat;
        let rate = row
            .vat_rate
            .map_or_else(String::new, |r| r.code().to_string());
        if !row_vat.is_zero() && !rates.contains(&rate) {
            rates.push(rate);
        }
        count += 1;
        table.row(vec![
            (i + 1).to_string(),
            obj.name,
            obj.inventory,
            obj.serial,
            "шт.".to_string(),
            "1".to_string(),
            format::amount(amount),
            format::amount(amount),
        ]);
    }
    table.fit_width(data::PORTRAIT_WIDTH_MM);
    rates.sort();
    let vat_label = match rates.as_slice() {
        [one] if VatRate::parse(one).is_some_and(VatRate::has_percent) => {
            format!("ПДВ {one}%")
        }
        _ => "ПДВ".to_string(),
    };
    let with_vat = !vat.is_zero();
    let totals = if with_vat {
        vec![
            ["Разом без ПДВ".into(), format::amount(net)],
            [vat_label, format::amount(vat)],
            ["Усього з ПДВ".into(), format::amount(total)],
        ]
    } else {
        vec![["Усього".into(), format::amount(total)]]
    };
    // The phrase without VAT names its cause: the seller (the organization) is not a VAT payer, or
    // the operation is exempt under the contract (`engine::vat::vat_clause`).
    let vat_words = if with_vat {
        words::vat_words(kernel::CurAmount::new(vat, money))
    } else {
        let t = engine::vat::vat_treatment(
            ctx,
            doc,
            engine::settlements::Side::Customer,
            op.contract.name(),
        )?;
        engine::vat::no_vat_text(&t).unwrap_or_else(|| "без ПДВ".into())
    };
    let buyer_name = buyer
        .as_ref()
        .map(|b| b.name.clone())
        .unwrap_or_else(|| "Покупець".to_string());
    // A ФОП with no accountant in the card has no chief accountant, so blank lines are printed
    // instead.
    let seller_accountant = if data::is_entrepreneur(&seller) && seller.accountant.trim().is_empty()
    {
        Signature::new("", "", &engine::kernel::SignatoryName::BLANK)
    } else {
        Signature::new("", "Головний бухгалтер", &seller.accountant_name)
    };
    let data = SaleActData {
        frame: data::document_frame(ctx, doc, TITLE),
        title: TITLE,
        number: number_or_blank(doc),
        date: format::date_long(doc.date),
        intro: format!(
            "{} (далі — Продавець) передав, а {} (далі — Покупець) прийняв такі об'єкти основних засобів:",
            seller.name, buyer_name
        ),
        signatures: [
            Signature::head("Від Продавця*", &seller).to_json(),
            Signature::new("Від Покупця", "", &engine::kernel::SignatoryName::BLANK).to_json(),
            seller_accountant.to_json(),
            Signature::new("", "", &engine::kernel::SignatoryName::BLANK)
                .with_note("за довіреністю № ____________ від ____________________")
                .to_json(),
        ],
        seller,
        buyer,
        contract: contract_text(ctx, doc)?,
        reason: DisposalHeader::read_draft(&doc.header)
            .strict()?
            .reason
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            .unwrap_or_default(),
        lines: table,
        count,
        totals,
        words: words::words(kernel::CurAmount::new(total, money)),
        vat_words,
        statement: "Об'єкти передано в технічно справному стані, комплектно, разом з технічною документацією. Покупець оглянув об'єкти; претензій щодо їх кількості, якості та комплектності сторони одна до одної не мають.",
        footnote: "* Відповідальний за здійснення господарської операції і правильність її оформлення",
        comment: doc.comment.clone(),
    };
    Ok(
        data::source(TEMPLATE, &data, data::document_file_name(TITLE, doc))?
            .with_file(ASSETS_TYP_PATH, ASSETS_TYP),
    )
}
