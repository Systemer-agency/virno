//! What several print forms of the module share. A form lives in the folder of its document or
//! report and is registered there:
//!
//! * `assets.oz1` ([`crate::documents::asset_commissioning::print::oz1`]): «Акт приймання-передачі
//!   (внутрішнього переміщення) основних засобів» (типова форма № ОЗ-1), the default form of
//!   «Введення в експлуатацію»;
//! * `assets.oz3` ([`crate::documents::asset_disposal::print::oz3`]): «Акт на списання основних
//!   засобів» (типова форма № ОЗ-3), the default form of «Вибуття необоротних активів» by
//!   liquidation (it does not apply to a sale);
//! * `assets.sale_act` ([`crate::documents::asset_disposal::print::asset_sale_act`]): «Акт
//!   приймання-передачі основних засобів» to the buyer, the only specific form (thus the default
//!   one) of a disposal by sale;
//! * `assets.na1` ([`crate::documents::asset_commissioning::print::na1`]): «Акт введення в
//!   господарський оборот об'єкта права інтелектуальної власності у складі нематеріальних активів»
//!   (типова форма № НА-1, наказ Мінфіну від 22.11.2004 № 732) for the intangible assets of
//!   «Введення в експлуатацію»; ОЗ-1 prints the tangible ones, and each form applies only to a
//!   document that has such assets;
//! * `assets.oz2` ([`crate::documents::asset_improvement::print::oz2`]): «Акт приймання-здавання
//!   відремонтованих, реконструйованих та модернізованих об'єктів» (типова форма № ОЗ-2) of
//!   «Поліпшення (модернізація) необоротних активів»;
//! * `assets.card` ([`crate::reports::asset_card::print::asset_card`]): «Інвентарна картка обліку
//!   основних засобів» (типова форма № ОЗ-6), the default form of the report `assets.card`; for an
//!   intangible asset it is «Інвентарна картка обліку об'єкта права інтелектуальної власності у
//!   складі нематеріальних активів» (типова форма № НА-2).
//!
//! The structure, titles and column names follow the standard forms of the order of Мінстат України
//! of 29.12.1995 № 352 «Про затвердження типових форм первинного обліку об'єктів основних засобів».
//! The order has lost force: наказ Держстату від 22.10.2021 № 266, п. 2
//! (zakon.rada.gov.ua/laws/show/v0266832-21). The forms stay in use as forms that the enterprise
//! develops itself after the sample of the standard ones, with the mandatory details of ст. 9
//! Закону № 996-XIV and Положення № 88, п. 2.3, 2.6, so their corner reads «Форма № ОЗ-1 (за
//! зразком типової форми)» without the order (the forms of Наказ Мінфіну № 818 of 13.09.2016 are
//! binding for the public sector only).

use crate::domain::method::MnmaMethod;
use engine::assets::FixedAssetData;
use engine::prelude::*;
use engine::typed::{FieldSet, Operation};
use serde::Serialize;

use crate::documents::asset_disposal::{DisposalHeader, DisposalOp, DisposalOpKind};
use crate::model::groups;
use crate::model::{AssetCard, CATALOG};

/// The head of the organization's «ЗАТВЕРДЖУЮ» (the block `approve` of the templates).
#[derive(Serialize)]
pub(crate) struct Approve {
    pub position: String,
    pub name: engine::kernel::SignatoryName,
}

/// Shared blocks of the templates (`#import "/assets.typ": *`).
pub(crate) const ASSETS_TYP: &str = include_str!("../../templates/assets.typ");
/// Path of [`ASSETS_TYP`] in the virtual file system of a form.
pub(crate) const ASSETS_TYP_PATH: &str = "/assets.typ";

/// The reference to a form after the sample of the standard form of Наказ Мінстату № 352, for
/// `form-ref`: the order lost force (наказ Держстату від 22.10.2021 № 266, п. 2), so there is no
/// «Затверджено наказом…» mark (see the module documentation).
pub(crate) fn form_ref(code: &str) -> Value {
    json!([format!("Форма № {code}"), "(за зразком типової форми)"])
}

/// Reference of the standard forms НА-1 and НА-2: the order of Мінфін від 22.11.2004 № 732
/// (z1580-04, in force, ред. від 23.02.2024; the issuer is Мінфін, not Держкомстат).
pub(crate) fn na_form_ref(code: &str) -> Value {
    json!([
        format!("Типова форма № {code}"),
        "Затверджено наказом Міністерства фінансів України",
        "від 22 листопада 2004 р. № 732",
    ])
}

/// The head of the organization's «ЗАТВЕРДЖУЮ»: «Директор», or «Фізична особа — підприємець» for an
/// individual entrepreneur (`print::data::head_position`).
pub(crate) fn approve(org: &engine::Party) -> Approve {
    Approve {
        position: print::data::head_position(org).to_string(),
        name: org.director_name.clone(),
    }
}

/// Blank signature lines of the commission: the chair and two members.
pub(crate) fn commission_signatures() -> Vec<Value> {
    vec![
        print::data::signature("Голова комісії", "", &engine::kernel::SignatoryName::BLANK),
        print::data::signature("Член комісії", "", &engine::kernel::SignatoryName::BLANK),
        print::data::signature("Член комісії", "", &engine::kernel::SignatoryName::BLANK),
    ]
}

/// The order that appoints the commission, with blanks to fill in by hand.
pub(crate) const COMMISSION_ORDER: &str =
    "наказом (розпорядженням) від «____» ______________ 20____ р. № ________";

/// An asset of a row as printed: catalog values with graceful fallbacks for a card that does
/// not pass validation (a draft may refer to one).
pub(crate) struct Obj {
    pub name: String,
    pub inventory: String,
    pub serial: String,
    pub account: String,
    pub card: Option<AssetCard>,
}

/// The account of an asset card as stored (`""` if none).
pub(crate) fn account_of(item: &CatalogItem) -> Result<String> {
    Ok(FixedAssetData::read_draft(&item.data)
        .strict()?
        .account
        .map_or_else(String::new, |a| a.code().to_string()))
}

impl Obj {
    pub fn load(ctx: &ReadCtx<'_>, id: &Id) -> Result<Obj> {
        let item = ctx.catalog_item_of(CATALOG, id)?;
        let data = FixedAssetData::read_draft(&item.data).strict()?;
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        let text = |v: Option<String>| v.unwrap_or_default().trim().to_string();
        Ok(Obj {
            name: item.name.clone(),
            inventory: text(data.inventory_number),
            serial: text(data.serial_number),
            account: account_of(&item)?,
            // saturate: a card that does not parse yet (an incomplete draft) has no accounting data
            card: AssetCard::parse(&item).ok(),
        })
    }

    /// Whether the asset is depreciated at once (low-value assets 112, library funds 111).
    pub fn one_off(&self) -> bool {
        groups::asset_class(&self.account).is_some_and(|c| c.one_off)
    }
}

/// The depreciation method as printed; low-value assets by the accounting policy.
pub(crate) fn method_text(card: &AssetCard, mnma: MnmaMethod) -> String {
    if card.class.one_off {
        one_off_text(mnma).to_string()
    } else {
        card.method.label().to_string()
    }
}

/// Depreciation of low-value assets by the policy (П(С)БО 7 п. 27).
pub(crate) fn one_off_text(mnma: MnmaMethod) -> &'static str {
    match mnma {
        MnmaMethod::Full => "100 % у першому місяці використання",
        MnmaMethod::Half => {
            "50 % у першому місяці використання, 50 % у місяці вилучення з активів (списання з балансу)"
        }
    }
}

/// The tax depreciation method as printed.
pub(crate) fn tax_method_text(card: &AssetCard, mnma: MnmaMethod) -> String {
    if card.tax_one_off() {
        one_off_text(mnma).to_string()
    } else {
        card.tax_method.label().to_string()
    }
}

/// «104 Машини та обладнання».
pub(crate) fn account_text(ctx: &ReadCtx<'_>, code: &str) -> Result<String> {
    if code.is_empty() {
        return Ok(String::new());
    }
    Ok(match ctx.account(code)? {
        Some(a) => format!("{} {}", a.code, a.name),
        None => code.to_string(),
    })
}

/// A document number or a blank to fill in.
pub(crate) fn number_or_blank(doc: &Document) -> String {
    if doc.number.trim().is_empty() {
        String::new()
    } else {
        doc.number.clone()
    }
}

/// Whether a disposal is a sale (`kind = sale`), printed as the act to the buyer.
pub(crate) fn is_sale(doc: &Document) -> Result<bool> {
    Ok(DisposalHeader::read_draft(&doc.header)
        .strict()?
        .kind
        .as_ref()
        .map(DisposalOp::draft_kind)
        == Some(DisposalOpKind::Sale))
}

/// `Some(document)` of a print input or an internal error naming the form.
pub(crate) fn expect_document<'a>(input: PrintInput<'a>, label: &str) -> Result<&'a Document> {
    match input {
        PrintInput::Document(doc) => Ok(doc),
        PrintInput::Report { .. } | PrintInput::CatalogItem(_) => {
            Err(Error::internal(format!("«{label}» друкується з документа")))
        }
    }
}
