//! «Акт на списання основних засобів», форма № ОЗ-3 за зразком типової (Наказ Мінстату України від
//! 29.12.1995 № 352 втратив чинність, наказ Держстату від 22.10.2021 № 266, п. 2), is the default
//! print form of «Вибуття необоротних активів» (`assets.disposal`).
//!
//! One document type covers both kinds of disposal. The act of write-off applies to a liquidation
//! only ([`PrintForm::applies`]); a sale is printed as the act of transfer to the buyer
//! ([`super::asset_sale_act::AssetSaleAct`]), which is what an accountant draws up for a sale.
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the title with the number and the date, the
//! enterprise with its ЄДРПОУ code and «ЗАТВЕРДЖУЮ» of the director, the reason for the write-off,
//! the objects with inventory and serial numbers, commissioning dates and accounts, the initial
//! value, the accumulated depreciation and the residual value written off (columns 1–8), the
//! residual value in words, the conclusion of the commission, the materials received from the
//! liquidation (to fill in), the signatures of the commission, of the materially responsible person
//! and of the chief accountant.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::{FieldSet, Ref};
use print::data::{self, Align, Col, Signature, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::asset_commissioning::print::na1::is_intangible;
use crate::documents::asset_disposal::{
    DisposalHeader, DisposalHeaderDraft, DisposalLineDraft, DisposalTables, VatExemption,
};

use crate::documents::asset_disposal::DisposalOpKind;
use crate::documents::common::display_bound;
use crate::documents::{AssetDisposal, DISPOSAL, residual_account_of};
use crate::model::accounts::HELD_ACCOUNT;
use crate::model::groups;
use crate::print::common::{
    ASSETS_TYP, ASSETS_TYP_PATH, Approve, COMMISSION_ORDER, Obj, account_of, account_text, approve,
    commission_signatures, expect_document, form_ref, is_sale, number_or_blank,
};
use crate::queries::state;

/// Code of the form.
pub const OZ3: &str = "assets.oz3";

const TEMPLATE: &str = include_str!("../../../../templates/oz3.typ");
const TITLE: &str = "Акт на списання основних засобів";
const LABEL: &str = "Акт списання необоротних активів";

/// «Акт на списання основних засобів» (ОЗ-3).
pub struct Oz3;

/// The data of the form (`oz3.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Oz3Data {
    frame: Value,
    form_ref: Value,
    org: engine::Party,
    approve: Approve,
    number: String,
    date: String,
    what: &'static str,
    info: [[String; 2]; 4],
    intro: String,
    objects: Table,
    count: usize,
    totals: [[String; 2]; 3],
    month_note: String,
    words: String,
    conclusion: String,
    vat_basis: String,
    results_title: &'static str,
    results_header: [&'static str; 6],
    results_note: &'static str,
    commission: Vec<Value>,
    responsible: [Value; 1],
    accounting_note: &'static str,
    accounting: [Value; 1],
    comment: String,
}

/// The rows of the document as a draft (a draft may be printed).
pub(crate) fn rows(doc: &Document) -> Result<Vec<DisposalLineDraft>> {
    doc.table_draft(DisposalTables::F.assets).strict()
}

/// What the document writes off for one asset.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct WrittenOff {
    /// Initial value credited from the asset account (for an asset held for sale — its
    /// carrying amount on 286).
    pub cost: Amount,
    /// Accumulated depreciation written off (with the depreciation of the month of disposal).
    pub accumulated: Amount,
    /// Residual value written off.
    pub residual: Amount,
    /// Depreciation accrued for the month of disposal.
    pub month: Amount,
}

/// The GL entries of a disposal: stored for a posted document, planned by `post` for a draft;
/// `None` when a draft cannot be posted yet.
fn disposal_entries(ctx: &PrintCtx<'_>, doc: &Document) -> Result<Option<Vec<GlEntry>>> {
    if doc.status == DocStatus::Posted {
        return Ok(Some(
            ctx.recorder_entries(&doc.id)?
                .into_iter()
                .map(|e| e.entry)
                .collect(),
        ));
    }
    match PostingCtx::new(ctx.read(), doc).build(&AssetDisposal) {
        Ok(set) => Ok(Some(set.gl)),
        Err(Error::Internal(e)) => Err(Error::Internal(e)),
        // saturate: a draft that does not post yet prints without its entries; an internal error is still an error
        Err(_) => Ok(None),
    }
}

/// Values written off per asset, from the entries of the document; the values of the rows
/// (state before the document) when the entries are not known.
pub(crate) fn written_off(ctx: &PrintCtx<'_>, doc: &Document) -> Result<BTreeMap<Id, WrittenOff>> {
    let entries = disposal_entries(ctx, doc)?;
    let mut out = BTreeMap::new();
    for row in rows(doc)? {
        let Some(id) = row.asset.map(|a| a.id()) else {
            continue;
        };
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let zero = |v: Option<Amount>| v.unwrap_or(Amount::ZERO);
        let from_rows = WrittenOff {
            cost: zero(row.cost),
            accumulated: zero(row.accumulated),
            residual: zero(row.residual),
            month: Amount::ZERO,
        };
        let obj = Obj::load(ctx, &id)?;
        let (Some(entries), Some(class)) = (&entries, groups::asset_class(&obj.account)) else {
            out.insert(id, from_rows);
            continue;
        };
        let asset = id.to_string();
        let of = |sub: &[Option<String>; 3]| sub[0].as_deref() == Some(asset.as_str());
        let mut w = WrittenOff::default();
        let mut held = Amount::ZERO;
        let mut touched = false;
        for e in entries {
            let cr_asset = e.cr.starts_with(obj.account.as_str()) && of(&e.cr_sub);
            let dep = class.depreciation_account.code();
            let dr_dep = e.dr.starts_with(dep) && of(&e.dr_sub);
            let cr_dep = e.cr.starts_with(dep) && of(&e.cr_sub);
            let cr_held = e.cr.starts_with(HELD_ACCOUNT.code()) && of(&e.cr_sub);
            let dr_held = e.dr.starts_with(HELD_ACCOUNT.code()) && of(&e.dr_sub);
            if cr_asset {
                w.cost += e.amount;
                touched = true;
            }
            if dr_dep && cr_asset {
                w.accumulated += e.amount;
            }
            if cr_dep && !e.dr.starts_with('0') && !e.dr.starts_with('1') {
                w.month += e.amount;
            }
            // 286 written off to expenses (not the reclassification Dt 286 Ct 10x of a sale)
            if cr_held && !dr_held {
                held += e.amount;
                touched = true;
            }
        }
        if !touched {
            out.insert(id, from_rows);
            continue;
        }
        if w.cost.is_zero() {
            // An asset held for sale: only its carrying amount on 286 is written off.
            w.cost = held;
        }
        w.residual = w.cost - w.accumulated;
        out.insert(id, w);
    }
    Ok(out)
}

/// The act's line about the ground for no VAT liabilities (ПКУ п. 189.9 абз. 2; УПК № 673: the act
/// confirms the destruction, the dismantling or the conversion); empty if there is no ground.
fn vat_basis(h: &DisposalHeaderDraft) -> String {
    let date = h.exemption_doc_date.map(format::date);
    let number = h.exemption_doc_number.as_deref().map(str::trim);
    let proof = h
        .exemption_proof
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty());
    match h.vat_exemption {
        Some(VatExemption::DismantlingDoc) => {
            let mut text = String::from(
                "Об'єкт розібрано (знищено, перетворено), використовуватися за первісним призначенням не може. Документ подано до ДПС",
            );
            if let Some(date) = date {
                text.push_str(&format!(": лист від {date}"));
            }
            if let Some(number) = number.filter(|n| !n.is_empty()) {
                text.push_str(&format!(" № {number}"));
            }
            text.push_str(" (п. 189.9 ПКУ).");
            text
        }
        Some(kind @ (VatExemption::ForceMajeure | VatExemption::WithoutConsent)) => match proof {
            Some(proof) => format!(
                "Підстава без податкових зобов'язань з ПДВ: {} (п. 189.9 ПКУ). Документ, що підтверджує: {proof}.",
                kind.label().to_lowercase()
            ),
            None => format!(
                "Підстава без податкових зобов'язань з ПДВ: {} (п. 189.9 ПКУ).",
                kind.label().to_lowercase()
            ),
        },
        Some(VatExemption::Liable) | None => String::new(),
    }
}

impl PrintForm for Oz3 {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(OZ3, LABEL)
            .document(DISPOSAL)
            .default_form()
    }

    /// A sold asset is not written off by an act ОЗ-3: it is handed over to the buyer
    /// ([`super::asset_sale_act::AssetSaleAct`]). An intangible asset is written off by the act
    /// НА-3 ([`super::na3::Na3`]). So ОЗ-3 applies to a liquidation with a tangible asset.
    fn applies(&self, ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
        if is_sale(doc)? {
            return Ok(false);
        }
        for row in rows(doc)? {
            if let Some(asset) = row.asset
                && let Some(item) = ctx.catalog_item_opt(&asset.id())?
                && !is_intangible(&account_of(&item)?)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, LABEL)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let values = written_off(ctx, doc)?;
        let before = display_bound(doc);
        // Uses fixed column widths (175 mm in total); the name takes the rest.
        let mut table = Table::new(vec![
            Col::fixed("№ з/п", 10, Align::Center),
            Col::text("Найменування об'єкта, заводський номер", 1),
            Col::fixed("Інвентарний номер", 20, Align::Center),
            Col::fixed("Дата введення в експлуатацію", 21, Align::Center),
            Col::fixed("Рахунок, субрахунок", 18, Align::Center),
            Col::fixed("Первісна вартість, грн", 23, Align::Right),
            Col::fixed("Сума зносу, грн", 21, Align::Right),
            Col::fixed("Залишкова вартість, грн", 23, Align::Right),
        ])
        .size(75)
        .numbers();
        let mut t = WrittenOff::default();
        let mut count = 0;
        for (i, row) in rows(doc)?.into_iter().enumerate() {
            let Some(id) = row.asset.map(|a| a.id()) else {
                continue;
            };
            let obj = Obj::load(ctx, &id)?;
            // The intangible assets are written off by the act НА-3 (наказ Мінфіну № 732).
            if is_intangible(&obj.account) {
                continue;
            }
            // saturate: an asset without its own value prints a blank (zero) value line
            let w = values.get(&id).copied().unwrap_or_default();
            t.cost += w.cost;
            t.accumulated += w.accumulated;
            t.residual += w.residual;
            t.month += w.month;
            let commissioned = state::usage(ctx, &doc.org, Ref::new(id), before)?
                .commissioned_on
                .map(format::date)
                // saturate: a blank date in a draft prints blank
                .unwrap_or_default();
            count += 1;
            let name = if obj.serial.is_empty() {
                obj.name
            } else {
                format!("{}, зав. № {}", obj.name, obj.serial)
            };
            table.row(vec![
                (i + 1).to_string(),
                name,
                obj.inventory,
                commissioned,
                obj.account,
                format::amount(w.cost),
                format::amount(w.accumulated),
                format::amount(w.residual),
            ]);
        }
        table.bold_row(vec![
            String::new(),
            "Разом".to_string(),
            String::new(),
            String::new(),
            String::new(),
            format::amount(t.cost),
            format::amount(t.accumulated),
            format::amount(t.residual),
        ]);
        table.fit_width(data::PORTRAIT_WIDTH_MM);

        let h = DisposalHeader::read_draft(&doc.header).strict()?;
        let vat_basis = vat_basis(&h);
        let residual_account = residual_account_of(h.expense.as_ref(), DisposalOpKind::Liquidation);
        let based_on = match doc.based_on {
            // saturate: a document without a title (deleted) shows blank
            Some(b) => ctx.document_title(&b)?.unwrap_or_default(),
            None => String::new(),
        };
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        let reason = h.reason.unwrap_or_default();
        let month_note = if t.month.is_zero() {
            String::new()
        } else {
            format!(
                "У сумі зносу враховано амортизацію за місяць вибуття: {} грн.",
                format::amount(t.month)
            )
        };
        let conclusion = if reason.trim().is_empty() {
            "Висновок комісії: об'єкти непридатні для подальшого використання, відновлення їх економічно недоцільне; об'єкти підлягають списанню з балансу та ліквідації (розбиранню, демонтажу).".to_string()
        } else {
            format!(
                "Висновок комісії: об'єкти непридатні для подальшого використання, відновлення їх економічно недоцільне; об'єкти підлягають списанню з балансу та ліквідації (розбиранню, демонтажу). Причина списання: {}.",
                reason.trim().trim_end_matches('.')
            )
        };
        let data = Oz3Data {
            frame: data::document_frame(ctx, doc, TITLE),
            form_ref: form_ref("ОЗ-3"),
            approve: approve(&org),
            number: number_or_blank(doc),
            date: format::date_long(doc.date),
            what: "на списання основних засобів",
            info: [
                ["Вид вибуття".into(), "Ліквідація".into()],
                ["Підстава (причина) списання".into(), reason],
                [
                    "Рахунок списання залишкової вартості".into(),
                    account_text(ctx, &residual_account)?,
                ],
                ["Документ-підстава".into(), based_on],
            ],
            intro: format!(
                "Комісія, призначена {COMMISSION_ORDER}, провела огляд об'єктів основних засобів, що підлягають списанню, і встановила таке:"
            ),
            objects: table,
            count,
            totals: [
                ["Первісна вартість".into(), format::amount(t.cost)],
                ["Сума зносу".into(), format::amount(t.accumulated)],
                ["Залишкова вартість".into(), format::amount(t.residual)],
            ],
            month_note,
            words: words::words_uah(t.residual),
            conclusion,
            vat_basis,
            results_title: "Надійшло від списання (оприбутковано матеріальних цінностей)",
            results_header: [
                "Найменування",
                "Од. вим.",
                "Кількість",
                "Ціна, грн",
                "Сума, грн",
                "Рахунок, субрахунок",
            ],
            results_note: "Оприбутковано за прибутковим ордером № ________ від «____» ______________ 20____ р.",
            commission: commission_signatures(),
            responsible: [Signature::new(
                "Матеріально відповідальна особа",
                "",
                &engine::kernel::SignatoryName::BLANK,
            )
            .to_json()],
            accounting_note: "Відмітка бухгалтерії: в інвентарних картках вибуття об'єктів відмічено.",
            accounting: [Signature::new(
                "Головний бухгалтер",
                "Головний бухгалтер",
                &org.accountant_name,
            )
            .to_json()],
            comment: doc.comment.clone(),
            org,
        };
        Ok(
            data::source(TEMPLATE, &data, data::document_file_name(TITLE, doc))?
                .with_file(ASSETS_TYP_PATH, ASSETS_TYP),
        )
    }
}
