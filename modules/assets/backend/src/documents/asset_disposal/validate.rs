//! Checks of «Вибуття необоротних активів» before posting: the buyer and the contract of a sale (in
//! any currency), the prices and rates of the rows and the account of the residual value. Warnings:
//! the debt on 377, the activity of the contract (form № 3) and a price below the minimum VAT base
//! (п. 188.1 ПКУ).

use engine::core_catalogs::{CashFlowActivity, ContractData};
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, FieldSet, Kind};
use engine::vat::VatRate;

use super::min_base::{min_base_applies, vat_floor};
use super::{
    AssetDisposal, DisposalHeader, DisposalLine, DisposalOp, DisposalOpDraft, DisposalTables,
    VatExemption,
};
use super::{liquidation_vat, non_business};
use crate::documents::common::{
    check_contract, check_rows, display_bound, draft_card, operating_currency_contract, path,
    row_msg,
};
use crate::domain::text::fmt_uah;
use crate::rules::notices::AssetsNotice;
use engine::notice::Notice;

/// The invariants of the document (`engine::typed::DocInvariants`).
impl DocInvariants for AssetDisposal {
    type Reading = DocDraft<AssetDisposal>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (h, lines) = (&doc.header, &doc.tables.assets);
        check_rows(lines.iter().map(|l| l.asset), errors);
        let payer = ctx.is_vat_payer(&doc.doc.org, doc.doc.date)?;
        let op = DisposalOp::F;
        let sale = match &h.kind {
            Some(DisposalOpDraft::Sale { contract }) => {
                let counterparty = &h.counterparty;
                if counterparty.is_none() {
                    errors.push(FieldError::new(
                        DisposalHeader::F.counterparty.name(),
                        "Для продажу вкажіть покупця",
                    ));
                }
                if contract.is_none() {
                    errors.push(FieldError::new(
                        op.contract.name(),
                        "Для продажу вкажіть договір",
                    ));
                }
                if let (Some(cp), Some(contract)) = (*counterparty, *contract) {
                    let contract_field = op.contract.name();
                    check_contract(ctx, &doc.doc.org, cp, contract, contract_field, errors)?;
                }
                true
            }
            Some(DisposalOpDraft::Liquidation) | None => false,
        };
        // ПКУ п. 189.9 абз. 2: the document filed with the tax authority is identified by its date
        // and number (УПК № 673: the act of the write-off, or a document in a free form).
        if !sale
            && h.vat_exemption == Some(VatExemption::DismantlingDoc)
            && (h.exemption_doc_date.is_none()
                || h.exemption_doc_number
                    .as_deref()
                    .is_none_or(|n| n.trim().is_empty()))
        {
            errors.push(FieldError::new(
                DisposalHeader::F.exemption_doc_date.name(),
                format!(
                    "Для підстави «{}» вкажіть дату й номер документа (п. 189.9 абз. 2 ПКУ)",
                    VatExemption::DismantlingDoc.label()
                ),
            ));
        }
        let f = DisposalLine::F;
        for (i, row) in lines.iter().enumerate() {
            if row.liquidation_price.is_some_and(Amount::is_negative) {
                errors.push(FieldError::new(
                    path(i, f.liquidation_price.name()),
                    row_msg(i, "звичайна ціна не може бути від'ємною"),
                ));
            }
            if row.amount.is_some_and(|v| v.is_negative()) {
                errors.push(FieldError::new(
                    path(i, f.amount.name()),
                    row_msg(i, "ціна продажу не може бути від'ємною"),
                ));
            }
            if super::compensating::share_out_of_range(row.credit_share) {
                errors.push(FieldError::new(
                    path(i, f.credit_share.name()),
                    row_msg(i, super::compensating::SHARE_RANGE),
                ));
            }
            if sale && payer && row.vat_rate.is_none() {
                errors.push(FieldError::new(
                    path(i, f.vat_rate.name()),
                    row_msg(i, "вкажіть ставку ПДВ"),
                ));
            }
        }
        if let Some(address) = &h.expense {
            let account = address.account.code();
            let ok = account.starts_with('9')
                && ctx.chart()?.is_leaf(account)
                && ctx.account(account)?.is_some_and(|a| {
                    a.subconto.first().map(String::as_str) == Some(ExpenseItem::CODE)
                });
            if !ok {
                errors.push(FieldError::new(
                format!("{}.account", DisposalHeader::F.expense.name()),
                format!(
                    "Рахунок {account} не підходить для списання залишкової вартості: потрібен субрахунок класу 9 зі статтями витрат (наприклад, 943 або 976)"
                ),
            ));
            }
        }
        Ok(())
    }
}

/// The warnings of the document (`DocumentType::check`, `Phase::Edit`).
pub(super) fn warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    // saturate(input): `warnings` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    let h = DisposalHeader::read_draft(&doc.header).value;
    let contract = match &h.kind {
        Some(DisposalOpDraft::Sale { contract }) => Some(*contract),
        Some(DisposalOpDraft::Liquidation) | None => None,
    };
    if let Some(DisposalOpDraft::Liquidation) = &h.kind {
        liquidation_warnings(ctx, doc, &h, &mut out, None)?;
    }
    let Some(contract) = contract else {
        return Ok(out);
    };
    if let Some(contract) = contract
        && let Some(item) = ctx.catalog_item_opt(&contract.id())?
        // saturate(input): `warnings` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        && item.data_draft::<ContractData>().value.activity != Some(CashFlowActivity::Investing)
    {
        // НП(С)БО 1, форма № 3: the proceeds from the sale of non-current assets are an inflow of
        // investing activity, and the cash module classifies the payment by the activity of the
        // contract. The exchange differences of the buyer's debt in a currency go to 714 / 945 with
        // the income of the sale (712), unless the policy sends them by the activity of the
        // contract too (`fxSoldAssetDebt`).
        let by_contract = engine::fx::FxPolicy::on(ctx, &doc.org, doc.date)?.sold_asset_debt
            == engine::fx::SoldAssetDebt::ByContract;
        let fx = if by_contract && operating_currency_contract(ctx, Some(contract))?.is_some() {
            "; курсові різниці боргу покупця у валюті — до інших операційних доходів і витрат (714 / 945), а не до інших доходів і витрат (744 / 974), як обрано в обліковій політиці. Вид діяльності змінюють у картці договору"
        } else {
            ""
        };
        out.push(Notice::on(
            AssetsNotice::SaleContractNotInvesting,
            FieldError::new(
                DisposalOp::F.contract.name(),
                format!(
                    "У договорі «{}» не вказано вид діяльності «Інвестиційна»: оплату покупця буде віднесено до операційної діяльності, а не до статті «Надходження від реалізації необоротних активів» (форма № 3){fx}",
                    item.name
                ),
            ),
        ));
    }
    // The warnings that read the purchases of the assets: `books_warnings` (posting).
    if min_base_applies(ctx, &doc.org, doc.date)? {
        let f = DisposalLine::F;
        let lines = doc.table_draft(DisposalTables::F.assets).strict()?;
        for (i, row) in lines.iter().enumerate() {
            if !row.vat_rate.is_some_and(VatRate::is_taxed) {
                continue;
            }
            let Some(card) = draft_card(ctx, row.asset)? else {
                continue;
            };
            let floor = vat_floor(ctx, &doc.org, &card, doc.date, display_bound(doc))?;
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            let net = row.amount.unwrap_or(Amount::ZERO);
            if net < floor {
                out.push(Notice::on(
                    AssetsNotice::SaleBelowBookValue,
                    FieldError::new(
                    path(i, f.amount.name()),
                    row_msg(
                        i,
                        format!(
                            "ціна без ПДВ {} нижча за балансову (залишкову) вартість {} на початок місяця: податкові зобов'язання нараховуються і на різницю {} (п. 188.1 ПКУ) — податкова накладна з типом причини 15",
                            fmt_uah(net),
                            fmt_uah(floor),
                            fmt_uah(floor - net)
                        ),
                    ),
                )));
            }
        }
    }
    Ok(out)
}

/// Warnings for the rows of a sale abroad: the text of the core
/// (`engine::vat::conditional::goods_abroad_warning`), used as the warning of the form as it is.
pub(super) fn goods_abroad_warnings(doc: &Document) -> Result<Vec<engine::notice::Notice>> {
    let mut out = Vec::new();
    // Warns of a sale only, as `warnings` does.
    //
    // saturate(input): the warnings of the form read the draft being typed; the generic check of
    // the save names a malformed field
    let kind = DisposalHeader::read_draft(&doc.header).value.kind;
    if !matches!(kind, Some(DisposalOpDraft::Sale { .. })) {
        return Ok(out);
    }
    // A sale of an asset abroad is not shown in the VAT return (ЗІР 101.24 № 42881, № 43591), but
    // its compensating liabilities stay, and the accountant is told
    // (`engine::vat::conditional::goods_abroad_warning`).
    for (i, row) in doc
        .table_draft(DisposalTables::F.assets)
        .strict()?
        .iter()
        .enumerate()
    {
        if row.vat_rate == Some(VatRate::NotObject) {
            out.push(engine::vat::conditional::goods_abroad_warning(
                engine::vat::conditional::GoodsAbroad::Asset,
                |w| FieldError::new(path(i, DisposalLine::F.vat_rate.name()), row_msg(i, w)),
            ));
        }
    }
    Ok(out)
}

/// The warning of a liquidation that a VAT payer decided on (ПКУ п. 189.9): the document books the
/// liabilities and the event of the tax invoice of type 05, and it is the accountant who chooses a
/// ground without them. `books` gives the reads of a posting, and then the warnings also cover
/// liabilities charged before (other documents); `None` means the form.
fn liquidation_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    h: &super::DisposalHeaderDraft,
    out: &mut Vec<Notice>,
    books: Option<&dyn PostingReads>,
) -> Result<()> {
    let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    non_business_warnings(ctx, doc, h, payer, out, books)?;
    if h.expense
        .as_ref()
        .is_some_and(|a| liquidation_vat::is_shortage(a.account.code()))
    {
        return Ok(());
    }
    // saturate: blank means no ground, the default of the field
    if !liquidation_vat::liable(payer, h.vat_exemption.unwrap_or_default()) {
        return Ok(());
    }
    let mut fixed_assets = false;
    for row in doc.table_draft(DisposalTables::F.assets).strict()? {
        if let Some(card) = draft_card(ctx, row.asset)? {
            fixed_assets |= liquidation_vat::is_fixed_asset(&card);
        }
    }
    if fixed_assets {
        out.push(Notice::on(
            AssetsNotice::LiquidationVat1899,
            FieldError::new(
            DisposalHeader::F.vat_exemption.name(),
            format!(
                "Ліквідація основного засобу за рішенням платника — постачання для ПДВ (п. 189.9 ПКУ): документ нараховує податкові зобов'язання від звичайної ціни, але не нижче балансової вартості (Дт 976 Кт 641), і створює подію податкової накладної з типом причини {} (умовний ІПН {}). Якщо об'єкт розібрано чи знищено і документ подано до ДПС — оберіть підставу без податкових зобов'язань",
                liquidation_vat::REASON_TYPE,
                liquidation_vat::CONDITIONAL_IPN
            ),
        )));
    }
    Ok(())
}

/// The warning of a liquidation row that is a use outside the business activity (пп. «г» п. 198.5
/// ПКУ, [`non_business`]). It names the liabilities on the residual value at the start of the
/// month, the consolidated tax invoice of type 13 and what the norm leaves open: (a shortage:
/// пп. «г» or a supply of п. 189.9), (a low-value asset written off).
fn non_business_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    h: &super::DisposalHeaderDraft,
    payer: bool,
    out: &mut Vec<Notice>,
    books: Option<&dyn PostingReads>,
) -> Result<()> {
    let residual_account =
        super::residual_account_of(h.expense.as_ref(), super::DisposalOpKind::Liquidation);
    // saturate: blank means no ground, the default of the field
    let exemption = h.vat_exemption.unwrap_or_default();
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let lines = doc.table_draft(DisposalTables::F.assets).strict()?;
    for (i, row) in lines.iter().enumerate() {
        let Some(card) = draft_card(ctx, row.asset)? else {
            continue;
        };
        let Some(ground) = non_business::ground(&card, payer, &residual_account, exemption) else {
            // A low-value asset used in production bears no liabilities by the position of the tax
            // service (ЗІР 101.04 № 31493); the warning says so instead of hiding it.
            if payer
                && card.tax_one_off()
                && !card.is_intangible()
                && !liquidation_vat::is_shortage(&residual_account)
                && exemption == VatExemption::Liable
                && non_business::in_production_cost(&card)
            {
                out.push(Notice::on(
                    AssetsNotice::LowValueProductionNoLiability,
                    FieldError::new(
                        path(i, DisposalLine::F.input_vat.name()),
                        row_msg(i, non_business::PRODUCTION_TEXT),
                    ),
                ));
            }
            continue;
        };
        let floor = vat_floor(ctx, &doc.org, &card, doc.date, display_bound(doc))?;
        // If no rate is chosen yet (or the asset is fully depreciated, or the share is blank),
        // there are no liabilities to name.
        let vat = match choice_of(row).and_then(|c| {
            let rate = c.input.rate()?;
            super::compensating::liability(&rates, c.base(floor)?, rate)
        }) {
            Some((_, v)) => v,
            None => Amount::ZERO,
        };
        let (code, why) = match ground {
            non_business::Ground::Shortage => (AssetsNotice::ShortageOutOfBusiness, {
                "Нестача (залишкова вартість на 947) без документа про викрадення — операція поза господарською діяльністю (пп. «г» п. 198.5 ПКУ), а не ліквідація за рішенням платника (п. 189.9). Якщо викрадення підтверджено документом (витяг з ЄРДР), оберіть підставу «Ліквідація без згоди платника, зокрема викрадення» — ПЗ немає. Тимчасове рішення, правило уточнюється; інший варіант — постачання за п. 189.9 ПКУ від балансової вартості на момент ліквідації з ПН типу 05"
            }),
            non_business::Ground::LowValueWriteOff => {
                (AssetsNotice::LowValueWriteoffOutOfBusiness, {
                    "Списання малоцінного необоротного активу (податкова група 10, 11 — не основний засіб для п. 189.9 ПКУ) — операція поза господарською діяльністю (пп. «г» п. 198.5 ПКУ; так само ДПС — ЗІР, категорія 101.04, № 31493 і № 43859). Тимчасове рішення, правило уточнюється. За методом 100 % у місяці введення залишкова вартість нульова — ПЗ немає"
                })
            }
        };
        out.push(Notice::on(
            code,
            FieldError::new(
            path(i, DisposalLine::F.input_vat.name()),
            row_msg(
                i,
                format!(
                    "{why}. Залишкова вартість на початок місяця {} (п. 189.1 ПКУ), ПЗ {} за ставкою придбання — Дт {residual_account} Кт 641, зведена ПН з типом причини 13 останнім днем місяця",
                    fmt_uah(floor),
                    fmt_uah(vat)
                ),
            ),
        )));
        if let Some(books) = books {
            compensating_row_warnings(books, doc, i, &card, row, out)?;
        }
    }
    Ok(())
}

/// The warnings of a row whose asset bears the liabilities of п. 198.5 ПКУ (a sale exempt or
/// outside the object, a shortage, a written-off low-value asset): the liabilities were already
/// charged by an earlier start of the use in untaxed supplies
/// ([`super::compensating::charged_before`]), or are charged now on an asset with no receipt in the
/// program and no «ПН придбання» (графа 2 of the consolidated tax invoice, п. 16 Порядку № 1307).
fn compensating_row_warnings(
    ctx: &dyn PostingReads,
    doc: &Document,
    i: usize,
    card: &crate::model::AssetCard,
    row: &super::DisposalLineDraft,
    out: &mut Vec<Notice>,
) -> Result<()> {
    let compensating = super::compensating::Acquisition::of;
    let choice = choice_of(row);
    let rate = choice.and_then(|c| c.input.rate());
    if let Some(charged) = super::compensating::charged_before(
        ctx,
        &doc.org,
        card.id,
        doc.date,
        Some(engine::typed::AnyDocRef(doc.id)),
    )? {
        let by = ctx.repr(&charged.doc.to_string())?;
        out.push(Notice::on(
            AssetsNotice::CompensatingChargedBefore,
            FieldError::new(
                path(i, DisposalLine::F.input_vat.name()),
                row_msg(
                    i,
                    super::compensating::charged_text(&by, &charged, rate.is_some()),
                ),
            ),
        ));
    }
    let (Some(rate), Some(choice)) = (rate, choice) else {
        return Ok(());
    };
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let floor = vat_floor(ctx, &doc.org, card, doc.date, display_bound(doc))?;
    if choice
        .base(floor)
        .and_then(|base| super::compensating::liability(&rates, base, rate))
        .is_some()
        && compensating(ctx, &doc.org, card.id, row.acquisition_invoice.as_deref())?.is_empty()
    {
        out.push(Notice::on(
            AssetsNotice::AcquisitionInvoiceMissing,
            FieldError::new(
                path(i, DisposalLine::F.acquisition_invoice.name()),
                row_msg(i, super::compensating::ACQUISITION_MISSING),
            ),
        ));
    }
    Ok(())
}

/// The warnings of a sale that read the purchases of its assets (other documents): an asset bought
/// before the registration as a VAT payer, and the liabilities of п. 198.5 ПКУ charged before.
/// These are warnings of the posting, not of the form.
pub(super) fn books_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    // saturate(input): `books_warnings` reads the input of a form, a card or a draft before it is
    // saved; the generic check of the save names a malformed field
    let h = DisposalHeader::read_draft(&doc.header).value;
    if let Some(DisposalOpDraft::Liquidation) = &h.kind {
        liquidation_warnings(ctx, doc, &h, &mut out, Some(ctx))?;
        return Ok(out);
    }
    let Some(DisposalOpDraft::Sale { contract }) = h.kind else {
        return Ok(out);
    };
    // An asset bought before the registration as a VAT payer and sold untaxed gets a warning; for
    // one improved after the registration with the tax credit it gives the share and both sums.
    if ctx.is_vat_payer(&doc.org, doc.date)? {
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        let lines = doc.table_draft(DisposalTables::F.assets).strict()?;
        for (i, row) in lines.iter().enumerate() {
            if super::compensating::use_of_rate(row.vat_rate).is_none() {
                continue;
            }
            let Some(card) = draft_card(ctx, row.asset)? else {
                continue;
            };
            let floor = vat_floor(ctx, &doc.org, &card, doc.date, display_bound(doc))?;
            if let Some((code, text)) = super::compensating::registration_warning(
                ctx,
                &rates,
                (&doc.org, &card, doc.date),
                floor,
                choice_of(row),
            )? {
                out.push(Notice::on(
                    code,
                    FieldError::new(path(i, DisposalLine::F.input_vat.name()), row_msg(i, text)),
                ));
            }
        }
    }
    // п. 198.5 ПКУ once per asset; графа 2 of the consolidated tax invoice
    if ctx.is_vat_payer(&doc.org, doc.date)? {
        let excluded = match contract {
            Some(contract) => {
                engine::vat::benefits::compensation_excluded(ctx, doc.date, Some(contract), None)?
                    .is_some()
            }
            None => false,
        };
        let lines = doc.table_draft(DisposalTables::F.assets).strict()?;
        for (i, row) in lines.iter().enumerate() {
            match super::compensating::use_of_rate(row.vat_rate) {
                Some(engine::vat::conditional::Use::Exempt) if excluded => continue,
                Some(_) => {}
                None => continue,
            }
            let Some(card) = draft_card(ctx, row.asset)? else {
                continue;
            };
            compensating_row_warnings(ctx, doc, i, &card, row, &mut out)?;
        }
    }
    Ok(out)
}

/// The row's «ПДВ при придбанні» with its share; `None` if blank.
fn choice_of(row: &super::DisposalLineDraft) -> Option<super::compensating::Choice> {
    row.input_vat.map(|input| super::compensating::Choice {
        input,
        share: row.credit_share,
    })
}
