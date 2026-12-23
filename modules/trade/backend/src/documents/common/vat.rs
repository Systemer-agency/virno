//! VAT of trade documents: the VAT mode of the prices (`vatMode`), who bears VAT (the organization,
//! the supplier of a purchase, an export contract, a nonresident supplier) and the warnings about
//! it. The VAT payer status of the organization comes from its tax profile (`ctx.is_vat_payer`).

use engine::core_catalogs::{ContractData, services_supplied_abroad};
use engine::kinds::Contract;
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::Kind as _;
use engine::typed::{Ref, TypedRow};

use super::rows::{CONTRACT, contract_of};
use super::{GOODS, SERVICES};
use crate::documents::model::PricesFields;
use crate::rules::TradeNotice;
use engine::notice::Notice;

pub use crate::documents::model::VatMode;

/// The code of the rule that derives «Ціни» (`vatMode`) of a trade document ([`derive_vat_mode`]).
pub const VAT_MODE_RULE: &str = "trade.vatMode";

/// Hidden header field: the `vatMode` of the contract as of when the document took it
/// (`recalc_tables`). The mode of a document is fixed once its contract is chosen, so a later
/// change of the contract does not change it, and [`contract_terms_warnings`] says so
/// ([`mode_taken`]).
pub const VAT_MODE_CONTRACT: &str = "vatModeContract";

/// Hidden header flag: the organization of the document is a VAT payer (`recalc_tables`).
pub const ORG_VAT_PAYER: &str = "orgVatPayer";

/// Enum values of the `vatMode` header field.
pub const VAT_MODES: &[(&str, &str)] = VatMode::OPTIONS;

/// Whether the VAT of a document type is a tax credit of the organization: purchases and returns to
/// suppliers (`Cap::VatSide(Side::Supplier)`). A tax credit arises only from a tax invoice of a
/// registered VAT payer (п. 198.6 ПКУ), so documents of a supplier who is not a VAT payer carry no
/// VAT.
pub fn is_purchase_side(app: &App, doc_type: &str) -> bool {
    app.document_has(doc_type, Cap::VatSide(engine::caps::VatSide::SUPPLIER))
}

/// Returns `Some(false)` if the counterparty of the document is known and is not a VAT payer on the
/// date of the document, `Some(true)` for a payer and `None` without a counterparty, using the
/// core's dated status (`engine::vat::counterparty_vat_payer_on`).
///
/// A nonresident (`kind = NONRESIDENT`) is never a payer, even with `vatPayer` ticked by mistake:
/// it does not issue tax invoices (п. 201.1 ПКУ); VAT on its goods is paid at customs (п. 187.8,
/// 198.2 ПКУ), and on its services the buyer charges it (п. 208.2 ПКУ). Otherwise the flag would
/// separate out VAT and give a false tax credit.
pub fn counterparty_vat_payer(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<bool>> {
    engine::vat::counterparty_vat_payer(ctx, doc)
}

/// The VAT side of a trade document: in a purchase or a return to a supplier the supplier is the
/// seller; in the others it is the organization.
pub fn vat_side(app: &App, doc_type: &str) -> Side {
    if is_purchase_side(app, doc_type) {
        Side::Supplier
    } else {
        Side::Customer
    }
}

/// Whether the VAT of the document is forced to «Без ПДВ»: the organization is not a VAT payer (it
/// has no VAT itself, ст. 180 ПКУ), or the seller, here the supplier of a purchase, is not a VAT
/// payer on the date of the document (п. 198.6 ПКУ; axis (а) of `engine::vat::vat_treatment`).
pub fn vat_forced_none(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    if !ctx.is_vat_payer(&doc.org, doc.date)? {
        return Ok(true);
    }
    let seller = engine::vat::seller_vat_payer(ctx, doc, vat_side(ctx.app(), &doc.doc_type))?;
    Ok(seller == Some(false))
}

/// Document types of the customer side (`engine::vat::supply::SellerCap::Sells`): their VAT is a tax
/// liability of the organization.
pub fn is_sales_side(app: &App, doc_type: &str) -> bool {
    engine::vat::supply::sells(app, doc_type)
}

/// Whether a customer-side document is an export of goods, that is, its contract has
/// `vatMode = EXPORT`: the same test that `mod-vat` applies to the first event (п. 187.1, 187.11
/// ПКУ: the goods that are exported). The goods rows of such documents bear the zero rate
/// `0_export` (пп. 195.1.1 ПКУ), while the service rows keep their own rate. A nonresident buyer
/// under a contract with an ordinary mode is not an export: goods handed over in Ukraine without
/// export are taxed at the rate of the item (пп. «а» п. 185.1, пп. «а», «б» п. 186.1 ПКУ).
pub fn is_export_sale(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    if !is_sales_side(ctx.app(), &doc.doc_type) {
        return Ok(false);
    }
    match contract_of(doc)? {
        Some(c) => engine::core_catalogs::is_export_contract(ctx, &c.id()),
        None => Ok(false),
    }
}

/// The registration number of a customs declaration: one check for the import and the export
/// (наказ Мінфіну № 651, розд. II гл. 4, графа A; `engine::vat::customs`).
pub use engine::vat::{CUSTOMS_NUMBER_FORMAT, customs_number_ok};

/// The VAT mode of a document: forced to `none` for a non-payer (the organization, or the supplier
/// of a purchase), otherwise the header value.
pub fn doc_vat_mode(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<VatMode> {
    if vat_forced_none(ctx, doc)? {
        return Ok(VatMode::None);
    }
    Ok(match doc.header.read(super::TradeHeader::F.vat_mode)? {
        Some(m) => m,
        // saturate: a contract without its VAT mode: VAT is in the price («ПДВ у сумі»), the default of the contracts
        None => contract_vat_mode(ctx, doc)?.unwrap_or(VatMode::Included),
    })
}

/// The rule `trade.vatMode`, which derives «Ціни» of a trade document (the accountant may change
/// it, and `manualFields` keeps their choice):
///
/// * the organization or the seller is not a VAT payer on the date: «Без ПДВ» (ст. 180, п. 198.6,
///   201.1 ПКУ; a nonresident supplier too: VAT on its goods is paid at customs, and on its
///   services the recipient charges it, п. 187.8, 208.2 ПКУ);
/// * an export of goods (a contract «Експорт»): «ПДВ зверху ціни»; export prices bear no VAT, and
///   the goods rows are at 0 % (пп. 195.1.1 ПКУ);
/// * no contract: «Ціни включають ПДВ» (the default of contracts, ЦКУ ст. 632);
/// * the contract of a written document: the «Ціни» the document took from it ([`mode_taken`]: a
///   later change of the contract card does not change a written document, ЦКУ ст. 632 ч. 3,
///   ст. 653 ч. 3; [`contract_terms_warnings`] says so);
/// * a contract chosen now: its «Ціни».
pub fn derive_vat_mode(
    ctx: &engine::ReadCtx<'_>,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<serde_json::Value>> {
    let (Some(org), Some(date)) = (s.org, s.date) else {
        return Ok(None);
    };
    let mut doc = Document::new(s.form, org, date);
    doc.header = s.header.clone();
    let mode = |m: VatMode| Ok(Some(serde_json::Value::String(m.code().to_string())));
    if vat_forced_none(ctx, &doc)? {
        return mode(VatMode::None);
    }
    if is_export_sale(ctx, &doc)? {
        return mode(VatMode::Excluded);
    }
    let Some(contract) = contract_of(&doc)? else {
        return mode(VatMode::Included);
    };
    if let Some(taken) = mode_taken(ctx, s.id, contract)? {
        return mode(taken);
    }
    // saturate: a contract without its VAT mode: VAT is in the price («ПДВ у сумі»), the default of the contracts
    mode(contract_vat_mode(ctx, &doc)?.unwrap_or(VatMode::Included))
}

/// The price mode that the stored version of the document `id` took from `contract`
/// ([`VAT_MODE_CONTRACT`]). `None` if the document is not written yet or was written with another
/// contract (a copy carries the stamp of its original, a form that of the contract it had). A
/// stored value that cannot be read (a damaged version, which the accountant is repairing with this
/// very save) is not a mode taken either.
fn mode_taken(
    ctx: &engine::ReadCtx<'_>,
    id: Option<kernel::Id>,
    contract: Ref<Contract>,
) -> Result<Option<VatMode>> {
    let Some(stored) = id.map(|id| ctx.document_opt(&id)).transpose()?.flatten() else {
        return Ok(None);
    };
    let taken = || {
        if contract_of(&stored)? != Some(contract) {
            return Ok(None);
        }
        stored.header.read(PricesFields::F.vat_mode_contract)
    };
    match engine::document::damage::split(taken())? {
        Ok(mode) => Ok(mode),
        // The save checks every field and names the damaged one.
        Err(_damage) => Ok(None),
    }
}

/// The forced value of «Ціни» of a trade document (`derive_force` of [`VAT_MODE_RULE`]): «Без ПДВ»
/// while the organization or the seller is not a VAT payer on the date (ст. 180, п. 198.6, 201.1
/// ПКУ), whatever the accountant chose; `None` means the mode follows [`derive_vat_mode`].
pub fn force_vat_mode(
    ctx: &engine::ReadCtx<'_>,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<serde_json::Value>> {
    let (Some(org), Some(date)) = (s.org, s.date) else {
        return Ok(None);
    };
    let mut doc = Document::new(s.form, org, date);
    doc.header = s.header.clone();
    Ok(vat_forced_none(ctx, &doc)?
        .then(|| serde_json::Value::String(VatMode::None.code().to_string())))
}

/// Whether the counterparty of the document is a nonresident (`counterparty.kind`).
pub fn counterparty_is_nonresident(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    let Some(cp) = doc.header.read(super::TradeHeader::F.counterparty)? else {
        return Ok(false);
    };
    Ok(match ctx.catalog_item_opt(&cp.id())? {
        Some(c) => {
            c.catalog_type == engine::kinds::Counterparty::CODE
                && c.data
                    .read(engine::core_catalogs::CounterpartyData::F.kind)?
                    == Some(engine::core_catalogs::CounterpartyKind::Nonresident)
        }
        None => false,
    })
}

// The rule «services supplied outside Ukraine» (`contract.supplyPlaceAbroad` + a nonresident,
// п. 186.2–186.3 ПКУ) and the event code `NOT_OBJECT` live in `engine::core_catalogs`, shared
// with `mod-vat`: neither module depends on the other.

/// A warning on a purchase from a supplier who is not a VAT payer, explaining why the VAT of the
/// document is 0 ([`vat_forced_none`]), when the organization is a VAT payer.
///
/// * A nonresident, whatever the VAT mode of the contract: VAT on imported goods is paid at
///   customs, and the tax credit comes from the customs declaration, not from the supplier's
///   invoice (ПКУ пп. «в» п. 185.1, п. 187.8, 190.1, 198.2, 201.12, ст. 206); for services the
///   buyer charges VAT itself (п. 208.2 ПКУ), which the warning says only when the document has
///   service rows.
/// * A resident non-payer under a contract with VAT: no tax credit without a registered tax invoice
///   of a VAT payer (п. 198.6 ПКУ).
pub fn non_payer_supplier_warning(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<Notice>> {
    if !is_purchase_side(ctx.app(), &doc.doc_type)
        || !ctx.is_vat_payer(&doc.org, doc.date)?
        || counterparty_vat_payer(ctx, doc)? != Some(false)
    {
        return Ok(Vec::new());
    }
    let cp = super::required_counterparty(&doc.header, "Постачальник")?.id();
    let name = ctx.repr(&cp.to_string())?;
    if counterparty_is_nonresident(ctx, doc)? {
        return Ok(vec![Notice::on(
            TradeNotice::NonresidentSupplierNoVat,
            FieldError::new(
                "vatMode",
                nonresident_supplier_message(
                    doc,
                    &name,
                    services_supplied_abroad(ctx, doc, CONTRACT.name())?,
                ),
            ),
        )]);
    }
    let contract_mode = contract_vat_mode(ctx, doc)?;
    if !matches!(
        contract_mode,
        Some(VatMode::Included) | Some(VatMode::Excluded)
    ) {
        return Ok(Vec::new());
    }
    Ok(vec![Notice::on(
        TradeNotice::NonPayerSupplierVatContract,
        FieldError::new(
            "vatMode",
            format!(
                "Постачальник «{name}» не є платником ПДВ на {} (картка контрагента), тому ПДВ не виділено, а податкового кредиту немає: його дає лише зареєстрована податкова накладна платника ПДВ (п. 198.6 ПКУ). Договір передбачає ціни з ПДВ — якщо постачальник зареєстрований платником ПДВ, позначте це в його картці",
                kernel::format_date_ua(doc.date)
            ),
        ),
    )])
}

/// Whether this is a purchase of services of a nonresident with the place of supply in Ukraine by
/// an organization on the single tax of groups 1–3 that is not a VAT payer: ПКУ п. 208.2 makes
/// «отримувач послуг» charge VAT (the ДПС: ЗІР 101.01, № 41990), but пп. 3 п. 297.1 frees a single
/// tax payer from VAT on supplies with the place of supply in Ukraine (the Supreme Court, case
/// № 520/32392/24, 23.07.2025: no obligation).
pub fn single_tax_nonresident_services(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<bool> {
    if !is_purchase_side(ctx.app(), &doc.doc_type) || doc.rows(SERVICES).is_empty() {
        return Ok(false);
    }
    let profile = ctx.tax_profile(&doc.org, doc.date)?;
    let single = matches!(profile.tax_system, engine::TaxSystem::SingleTax { group } if (1..=3).contains(&group));
    Ok(!profile.vat_payer
        && single
        && counterparty_is_nonresident(ctx, doc)?
        && !services_supplied_abroad(ctx, doc, CONTRACT.name())?)
}

/// Whether the purchase charges VAT as the recipient of a nonresident's services (the option
/// `vat.singleTaxNonresidentServices` = `RECIPIENT_VAT` on the date of the document, read by the
/// VAT module through `engine::ports::PurchaseTaxInvoices`): Дт the account of the services Кт 641
/// at the basic rate (п. 208.2 ПКУ).
pub fn charges_recipient_vat(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    if !single_tax_nonresident_services(ctx, doc)? {
        return Ok(false);
    }
    // The option of the VAT module, read by its owner through the port; without the module the
    // program charges no VAT of the recipient (the default of the option).
    match ctx.port::<dyn engine::ports::PurchaseTaxInvoices>() {
        Some(vat) => vat.recipient_vat_on_nonresident_services(ctx, &doc.org, doc.date),
        None => Ok(false),
    }
}

/// The deadlines of a month's calculation of the liabilities of a recipient of a nonresident's
/// services (п. 208.4 ПКУ; Порядок № 21 розд. III п. 9; ЗІР 101.20 № 37020). It is filed within the
/// number of days set for a monthly declaration (пп. 49.18.1 ПКУ), with the deadline moved off a
/// day off (п. 49.20), and paid within the days of п. 57.1 after that, by the single core rule
/// ([`engine::calendar::NormCalendar::declaration_deadlines`], by the policy).
pub fn recipient_calculation_deadlines(
    cal: &engine::calendar::NormCalendar,
    date: Date,
    count: engine::calendar::PaymentCount,
) -> Result<(Date, Date)> {
    let end = Period::of(date).last_day();
    let d = cal.declaration_deadlines(engine::calendar::FilingPeriod::Month, end, count)?;
    Ok((d.submit, d.pay))
}

/// The warning for a purchase of services of a nonresident with the place of supply in Ukraine by a
/// single tax payer of groups 1–3 that is not a VAT payer ([`single_tax_nonresident_services`]). By
/// default the program charges no VAT and warns prominently: the position rests on a decision of a
/// panel of judges of the Supreme Court, which does not exempt from the penalty (пп. 112.8.2,
/// 112.8.3 ПКУ), and the ДПС thinks otherwise. Under the option «нараховувати ПДВ отримувача» it
/// reminds the accountant of the calculation and its deadlines. It is a warning, not a block.
pub fn single_tax_nonresident_services_warning(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<Notice>> {
    if !single_tax_nonresident_services(ctx, doc)? {
        return Ok(Vec::new());
    }
    if charges_recipient_vat(ctx, doc)? {
        let cal = engine::calendar::NormCalendar::load(ctx)?;
        let count = engine::calendar::PaymentCount::of_policy(&ctx.policy(&doc.org, doc.date)?)?;
        let (filing, payment) = recipient_calculation_deadlines(&cal, doc.date, count)?;
        return Ok(vec![Notice::on(
            TradeNotice::RecipientVatCalculationDue,
            FieldError::new(
                "counterparty",
                format!(
                    "ПДВ отримувача послуг нерезидента нараховано за обліковою політикою (п. 208.2 ПКУ, позиція ДПС — ЗІР 101.01 № 41990): подайте розрахунок податкових зобов'язань за {} до {} і сплатіть податок до {} (п. 208.4 ПКУ; ЗІР 101.20 № 37020). Податкового кредиту неплатник ПДВ не має; програма розрахунок для ДПС не формує — його подають через M.E.Doc чи Електронний кабінет",
                    Period::of(doc.date).label_ua(),
                    kernel::format_date_ua(filing),
                    kernel::format_date_ua(payment)
                ),
            ),
        )]);
    }
    // The option of the VAT module and its notice, through the port of the owner: without the
    // module the program charges no VAT and has no option to point to.
    let Some(vat) = ctx.port::<dyn engine::ports::PurchaseTaxInvoices>() else {
        return Ok(Vec::new());
    };
    Ok(vat
        .nonresident_services_without_vat(ctx, &doc.org, doc.date)?
        .map(|n| n.at("counterparty"))
        .into_iter()
        .collect())
}

/// Why the VAT mode of a purchase from a non-payer is read-only (`fieldStates.vatMode.hint`).
const NON_PAYER_SUPPLIER_HINT: &str = "Постачальник не є платником ПДВ на дату документа: ПДВ не виділяється, податкового кредиту немає (п. 198.6 ПКУ)";

/// Why the VAT mode of a purchase from a nonresident is read-only. The reason is not п. 198.6 ПКУ
/// (a resident non-payer): VAT on imported goods is paid at customs and the tax credit comes from
/// the customs declaration (пп. «в» п. 185.1, ст. 206, п. 187.8, 201.12 ПКУ), and the services of a
/// nonresident are taxed by the recipient (п. 208.2 ПКУ). The texts of the warning
/// ([`nonresident_supplier_message`]) and the hint agree.
const NONRESIDENT_SUPPLIER_HINT: &str = "Нерезидент: ПДВ у документі не виділяється — ПДВ при ввезенні товарів сплачується на митниці, податковий кредит — з митної декларації (пп. «в» п. 185.1, п. 187.8, 201.12, ст. 206 ПКУ); на послуги нерезидента — податкова накладна типу 14 (п. 208.2 ПКУ). Ставка в рядках — ставка ПДВ при ввезенні";

/// `fieldStates` of a purchase whose VAT the supplier forces to «Без ПДВ» ([`vat_forced_none`],
/// with an organization that is a VAT payer): `vatMode` is read-only, and the warning of
/// [`non_payer_supplier_warning`] explains why.
pub fn forced_vat_mode_states(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<(String, engine::field_states::FieldState)>> {
    if is_purchase_side(ctx.app(), &doc.doc_type)
        && ctx.is_vat_payer(&doc.org, doc.date)?
        && counterparty_vat_payer(ctx, doc)? == Some(false)
    {
        let hint = if counterparty_is_nonresident(ctx, doc)? {
            NONRESIDENT_SUPPLIER_HINT
        } else {
            NON_PAYER_SUPPLIER_HINT
        };
        return Ok(vec![(
            "vatMode".to_string(),
            engine::field_states::FieldState::read_only().with_hint(hint),
        )]);
    }
    Ok(Vec::new())
}

/// The posting warning on the table of services of a purchase (or a return) of services of a
/// nonresident with the place of supply in Ukraine: whether to draw up a tax invoice of type 14 «на
/// підставі» this document. It takes the answer of the VAT module's «На підставі» menu
/// (`engine::ports::ReverseChargeStatus`), so that it never tells the user to draw up a tax invoice
/// that the menu rejects (an act within a prepayment taxed by a tax invoice of type 14, that is, an
/// act whose first event was an earlier payment). The answer reads the other documents of the
/// contract (a scan), so this is a warning of the posting, not of the form; the form states the
/// rule in [`non_payer_supplier_warning`]. `None` if it is not such a document.
pub fn reverse_charge_warning(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<Notice>> {
    if doc.rows(SERVICES).is_empty()
        || !is_purchase_side(ctx.app(), &doc.doc_type)
        || !ctx.is_vat_payer(&doc.org, doc.date)?
        || !counterparty_is_nonresident(ctx, doc)?
        || services_supplied_abroad(ctx, doc, CONTRACT.name())?
    {
        return Ok(None);
    }
    let refusal = match ctx.app().port::<dyn engine::ports::ReverseChargeStatus>() {
        Some(status) => status.refusal(ctx, doc)?,
        None => None,
    };
    let text = match refusal {
        // The same answer as the «На підставі» menu gives (п. 187.1 ПКУ: one tax invoice per first
        // event).
        Some(mut reason) => {
            if !reason.ends_with('.') {
                reason.push('.');
            }
            reason
        }
        // ПКУ п. 186.3, 208.2
        None => "На послуги нерезидента з місцем постачання в Україні ПДВ нараховує отримувач: складіть податкову накладну типу 14 на підставі цього документа (п. 208.2 ПКУ).".to_string(),
    };
    Ok(Some(Notice::on(
        TradeNotice::ReverseChargeInvoice,
        FieldError::new(SERVICES, text),
    )))
}

/// The warning text for a nonresident supplier: the goods part if the document has goods rows, the
/// services part if it has service rows, and both in brief while it has no rows. Whether to draw up
/// a tax invoice of type 14 on the services is left to the posting warning
/// ([`reverse_charge_warning`], which reads the other documents of the contract).
fn nonresident_supplier_message(doc: &Document, name: &str, abroad: bool) -> String {
    let has_services = !doc.rows(SERVICES).is_empty();
    let has_goods = !doc.rows(GOODS).is_empty();
    let mut out = format!(
        "Постачальник «{name}» — нерезидент, тому ПДВ у документі не виділяється (0,00), а податкового кредиту за цим документом немає."
    );
    if !has_goods && !has_services {
        // With no rows yet, it is not known whether these are goods or services, so the text covers
        // both briefly rather than only the import of goods (a SaaS contract must not read
        // «ввезення товарів»).
        let services = if abroad {
            "послуги з місцем постачання за межами України не є об'єктом ПДВ (п. 186.3 ПКУ)"
        } else {
            "на послуги з місцем постачання в Україні ПДВ нараховує отримувач — податкова накладна типу 14 на підставі цього документа (п. 208.2 ПКУ)"
        };
        out.push_str(&format!(
            " Для товарів ПДВ сплачується на митниці при ввезенні, а податковий кредит дає «Митна декларація (імпорт)» (п. 187.8, 201.12, ст. 206 ПКУ); {services}."
        ));
        return out;
    }
    if has_goods {
        // ПКУ пп. «в» п. 185.1 (import is an object of VAT), п. 190.1 (the base is the customs
        // value), ст. 206 (payment on import), п. 187.8, 198.2 (the date of ПЗ and ПК is the date
        // of the customs declaration), п. 201.12 (the МД, not a ПН, is the basis of ПК).
        out.push_str(" ПДВ при ввезенні товарів сплачується на митниці з митної вартості, а податковий кредит дає митна декларація: створіть «Митна декларація (імпорт)» на підставі цього документа (пп. «в» п. 185.1, п. 187.8, 190.1, 198.2, 201.12, ст. 206 ПКУ). Ставка ПДВ у рядках товарів — ставка ввезення, за якою митна декларація нарахує ПДВ (ст. 193 ПКУ).");
    }
    if has_services && abroad {
        // ПКУ пп. «б» п. 185.1, п. 186.3: the place of supply is outside Ukraine, so it is not an
        // object of VAT.
        out.push_str(" Місце постачання послуг за договором — за межами України (п. 186.2–186.3 ПКУ): операція не є об'єктом оподаткування ПДВ, податкова накладна типу 14 не складається (пп. «б» п. 185.1, п. 201.1 ПКУ).");
    } else if has_services {
        // ПКУ п. 186.3, 208.2.
        out.push_str(
            " На послуги нерезидента з місцем постачання в Україні ПДВ нараховує отримувач — податковою накладною типу 14 (п. 208.2 ПКУ); чи складати її на підставі цього документа, скаже проведення.",
        );
    }
    out
}

/// The code of the contract's «Ціни» (`EXPORT` included); `None` without a contract or a mode.
fn contract_vat_mode_code(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<&'static str>> {
    let Some(contract) = contract_of(doc)? else {
        return Ok(None);
    };
    let Some(c) = ctx.catalog_item_opt(&contract.id())? else {
        return Ok(None);
    };
    Ok(c.data.read(ContractData::F.vat_mode)?.map(|m| m.code()))
}

/// The price mode of the document's contract (an export contract has none).
pub(crate) fn contract_vat_mode(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<VatMode>> {
    Ok(contract_vat_mode_code(ctx, doc)?.and_then(VatMode::parse))
}

/// Warnings about contract terms that the document no longer follows: the screen must not show one
/// thing and post another.
///
/// * The price mode of a document is fixed when its contract is chosen ([`VAT_MODE_CONTRACT`]).
///   After the contract changes its «Ціни», the document keeps its own mode and is posted with it,
///   and the warning names both.
/// * The rates that the contract sets itself (`NOT_OBJECT` of the services under «місце постачання
///   за межами України», `0_export`, `engine::vat::derive_line_rate`) follow the contract on every
///   recalculation. The form does not compare a saved draft with its recalculation (the
///   recalculation reads the books); saving or posting recalculates the draft.
pub fn contract_terms_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    let Some(contract) = contract_of(doc)? else {
        return Ok(out);
    };
    // The currency of the contract without an NBU rate on the date: posting will refuse.
    out.extend(super::currency_rate_warning(ctx, doc)?);
    let name = ctx
        .catalog_item_opt(&contract.id())?
        .map(|c| c.name)
        // saturate: a contract that is not found is named blank in the warning
        .unwrap_or_default();
    let h = PricesFields::F;
    let stamp = doc.header.read(h.vat_mode_contract)?;
    let own = doc.header.read(h.vat_mode)?;
    if let Some(now) = contract_vat_mode(ctx, doc)?
        && let Some(stamp) = stamp
        && own == Some(stamp)
        && now != stamp
    {
        out.push(Notice::on(TradeNotice::ContractVatModeChanged, FieldError::new(
            h.vat_mode.name(),
            format!(
                "У договорі «{name}» тепер «{}», а документ записано з «{}», як було в договорі: суми пораховано й буде проведено за режимом документа. Якщо умови договору змінилися й для цього документа, змініть поле «Ціни»",
                now.label(),
                stamp.label()
            ),
        )));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn modes_round_trip() {
        for m in [VatMode::Included, VatMode::Excluded, VatMode::None] {
            assert_eq!(VatMode::parse(m.code()), Some(m));
        }
        assert_eq!(VatMode::parse("x"), None);
    }
}
