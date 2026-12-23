//! The VAT treatment of an operation: one rule for every module, on two independent axes.
//!
//! * (а) **the VAT status of the seller on the date of the operation**: the organization's for
//!   sales and customer payments ([`crate::accounting::tax_profile`], `ctx.is_vat_payer`), the
//!   counterparty's for purchases and supplier payments (dated card data,
//!   [`counterparty_vat_payer_on`]). A person not registered as a VAT payer charges no VAT and
//!   draws up no tax invoice (ст. 180, п. 201.1 ПКУ): the operation is [`VAT_NON_PAYER`], a status
//!   of the **person**, not of the operation;
//! * (б) **the regime of the operation** while the seller is a payer: a contract without VAT is
//!   exempt ([`VAT_EXEMPT`], ст. 197, підрозд. 2 розд. XX ПКУ, with its basis
//!   `contract.vatExemptBasis`), an export bears the zero rate (пп. 195.1.1 ПКУ), services supplied
//!   abroad are not an object of VAT ([`super::VAT_NOT_OBJECT`], п. 186.3 ПКУ); otherwise the rate
//!   of the document applies (20 % by default).
//!
//! [`vat_treatment`] gives the code, whether the user has a choice (`forced`: the field is
//! read-only) and why (the reason in Ukrainian, with the norm); [`vat_clause`] gives the single
//! phrase for print forms and payment purposes («у т. ч. ПДВ 20 % — 333,33 грн», «без ПДВ», «без
//! ПДВ (звільнено від оподаткування ПДВ, пп. 197.1.2 ПКУ)», …).

use kernel::Amount;

use crate::accounting::catalogs::counterparty_vat_payer_on;
use crate::accounting::chart::acc::{Contract, Counterparty};
use crate::accounting::settlements::Side;
use crate::accounting::tax_profile::TaxProfileReadExt;
use crate::document::Document;
use crate::error::Result;
use crate::fields::Fields;
use crate::typed::Kind;
use crate::typed::TypedRow;

use super::rates::{
    VAT_NOT_OBJECT, VAT_ZERO_DOMESTIC, VAT_ZERO_EXPORT, VatRate, has_percent, is_zero_vat_rate,
    services_supplied_abroad,
};

/// Rate code of an operation exempt from VAT (ст. 197, підрозд. 2 розд. XX ПКУ; код 903 of the
/// tax invoice): a status of the **operation** of a VAT payer.
pub const VAT_EXEMPT: &str = "EXEMPT";

/// Rate code for an operation of a seller who is not a VAT payer on its date (ст. 180, п. 201.1
/// ПКУ): no VAT, no tax invoice, no tax credit. It is a status of the **person**: the rate of a
/// money document and of every line of a document whose seller is not a VAT payer
/// ([`line_vat_treatment`], [`super::apply_line_rates`]), never a property of an item.
pub const VAT_NON_PAYER: &str = "NON_PAYER";

/// The conditional code of a VAT benefit not yet in the handbooks of the ДПС (Порядок № 1307,
/// п. 16 пп. 7; Порядок № 21, розд. V-1 п. 2).
pub const VAT_BENEFIT_CONDITIONAL: &str = "99999999";

/// Whether `code` is the VAT benefit code of a supply: a code from the ДПС handbooks of tax
/// benefits (Довідник податкових пільг, що є втратами доходів бюджету, і Довідник інших податкових
/// пільг; the VAT benefits of supplies are the group `1406…`) or the conditional
/// [`VAT_BENEFIT_CONDITIONAL`]. Графа 9 of the tax invoice (Порядок № 1307, п. 16 пп. 7: «код
/// відповідної пільги з податку на додану вартість згідно з Довідниками податкових пільг») and
/// графа 3 of table 2 of the annex Д4 (Порядок № 21, розд. V-1 п. 2; the type `DGCodPilg1406` of
/// the XSD J0299326: `((1406\d{4})|(9{8}))`) take the same code.
pub fn is_vat_benefit_code(code: &str) -> bool {
    code.len() == 8
        && code.bytes().all(|b| b.is_ascii_digit())
        && (code.starts_with("1406") || code == VAT_BENEFIT_CONDITIONAL)
}

/// The error message for a VAT benefit code that fails [`is_vat_benefit_code`].
pub const VAT_BENEFIT_CODE_TEXT: &str = "код пільги з ПДВ — 8 цифр з Довідника податкових пільг ДПС (група 1406…) або умовний 99999999 (Порядок № 1307, п. 16 пп. 7)";

/// `contract.vatExemptBasis`: the norm that exempts the operations of a contract without VAT
/// («пп. 197.1.2 ПКУ»), printed in the VAT clause.
pub const VAT_EXEMPT_BASIS: &str = "vatExemptBasis";

/// Why the rate of an operation under an export contract is forced: exported goods are taxed at the
/// zero rate, and an advance is no first event (п. 187.11 ПКУ: an advance for goods that are
/// exported changes no tax liabilities; ЗІР 101.09 № 27911).
pub const EXPORT_REASON: &str = "Експорт: ставка ПДВ 0 % (пп. 195.1.1 ПКУ); аванс за товар, що вивозиться, не є першою подією — податкові зобов'язання виникають на дату митної декларації (п. 187.1, 187.11 ПКУ)";

/// The VAT treatment of an operation ([`vat_treatment`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Treatment {
    /// The rate code: [`VAT_NON_PAYER`], [`VAT_EXEMPT`], [`super::VAT_NOT_OBJECT`], a zero rate,
    /// or the rate of the document (`"20"` by default; `""` for several rates in one document).
    pub code: String,
    /// The user has no choice: the field of the rate is read-only.
    pub forced: bool,
    /// Why the code is forced, in Ukrainian, with the norm.
    pub reason: Option<String>,
    /// The basis of an exemption (`contract.vatExemptBasis`).
    pub basis: Option<String>,
}

impl Treatment {
    /// A rate the user chooses (not forced).
    pub fn rate(code: impl Into<String>) -> Self {
        Treatment {
            code: code.into(),
            forced: false,
            reason: None,
            basis: None,
        }
    }

    fn forced(code: &str, reason: String) -> Self {
        Treatment {
            code: code.to_string(),
            forced: true,
            reason: Some(reason),
            basis: None,
        }
    }

    /// The same treatment, with the rate that the document carries if the user had the choice.
    pub fn with_rate(mut self, code: &str) -> Self {
        if !self.forced && !code.is_empty() {
            self.code = code.to_string();
        }
        self
    }

    /// The seller is not a VAT payer ([`VAT_NON_PAYER`]).
    pub fn is_non_payer(&self) -> bool {
        self.code == VAT_NON_PAYER
    }

    /// The operation bears VAT at a positive rate.
    pub fn is_taxed(&self) -> bool {
        self.code.is_empty() || VatRate::parse(&self.code).is_some_and(VatRate::is_taxed)
    }
}

/// Whether the counterparty of the document (its deal party: `party.settles`) is a
/// VAT payer on the date of the document ([`counterparty_vat_payer_on`]); `None` without a
/// counterparty.
pub fn counterparty_vat_payer(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
) -> Result<Option<bool>> {
    let Some(id) = crate::document::party::deal_party_id(ctx.app(), doc)? else {
        return Ok(None);
    };
    ctx.catalog_item_opt(&id)?
        .filter(|c| c.catalog_type == Counterparty::CODE)
        .map(|c| counterparty_vat_payer_on(&c.data, doc.date))
        .transpose()
}

/// Axis (а): whether the seller of the operation is a VAT payer on the document date: the
/// organization on the customer side, the counterparty on the supplier side (`None` while the
/// counterparty is not chosen).
pub fn seller_vat_payer(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    side: Side,
) -> Result<Option<bool>> {
    match side {
        Side::Customer => Ok(Some(ctx.is_vat_payer(&doc.org, doc.date)?)),
        Side::Supplier => counterparty_vat_payer(ctx, doc),
    }
}

/// The counterparty of the document (its deal party: `party.settles`), when it is a
/// counterparty card.
fn document_counterparty(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
) -> Result<Option<crate::platform::catalog::CatalogItem>> {
    Ok(
        match crate::document::party::deal_party_id(ctx.app(), doc)? {
            Some(id) => ctx
                .catalog_item_opt(&id)?
                .filter(|c| c.catalog_type == Counterparty::CODE),
            None => None,
        },
    )
}

/// A seller who is not a VAT payer on the date of the document (axis (а)).
struct NonPayerSeller {
    treatment: Treatment,
    /// The seller is a nonresident supplier: it charges no Ukrainian VAT, but the operation is
    /// still taxed in Ukraine, at customs for goods (п. 187.8, ст. 206 ПКУ) and by the buyer for
    /// services supplied in Ukraine (п. 208.2 ПКУ).
    nonresident: bool,
}

/// Axis (а): the forced [`VAT_NON_PAYER`] treatment, with its reason, when the seller of the
/// document is not a VAT payer on its date (the organization on the customer side, the counterparty
/// on the supplier side). `None` if the seller is a payer (or is not chosen yet).
fn seller_not_payer(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    side: Side,
) -> Result<Option<NonPayerSeller>> {
    let date = kernel::format_date_ua(doc.date);
    match side {
        Side::Customer if !ctx.is_vat_payer(&doc.org, doc.date)? => Ok(Some(NonPayerSeller {
            treatment: Treatment::forced(
                VAT_NON_PAYER,
                format!(
                    "Організація не є платником ПДВ на {date}: ПДВ не нараховується й не виділяється, податкова накладна не складається (ст. 180, п. 201.1 ПКУ)"
                ),
            ),
            nonresident: false,
        })),
        Side::Customer => Ok(None),
        Side::Supplier => {
            let Some(c) = document_counterparty(ctx, doc)? else {
                return Ok(None);
            };
            if counterparty_vat_payer_on(&c.data, doc.date)? {
                return Ok(None);
            }
            let nonresident = crate::accounting::catalogs::CounterpartyKind::nonresident(&c)?;
            let reason = if nonresident {
                format!(
                    "Постачальник «{}» — нерезидент, не є платником ПДВ в Україні: ПДВ у його рахунку не виділяється (п. 201.1 ПКУ). ПДВ при ввезенні товарів сплачується на митниці, на послуги нерезидента ПДВ нараховує отримувач (п. 208.2 ПКУ)",
                    c.name
                )
            } else {
                format!(
                    "Постачальник «{}» не є платником ПДВ на {date} (картка контрагента): ПДВ не виділяється, податкового кредиту немає (ст. 180, п. 198.6, 201.1 ПКУ)",
                    c.name
                )
            };
            Ok(Some(NonPayerSeller {
                treatment: Treatment::forced(VAT_NON_PAYER, reason),
                nonresident,
            }))
        }
    }
}

/// The treatment of the **lines** of a document on `side`: the forced [`VAT_NON_PAYER`] while the
/// seller is not a VAT payer on the date of the document. This is the same axis (а) as in
/// [`vat_treatment`] of the header, so a line never contradicts the header and the amounts (no VAT,
/// no tax invoice, no tax credit: ст. 180, п. 198.6, 201.1 ПКУ). A nonresident supplier is the
/// exception: its lines keep their rates, because the operation is still taxed in Ukraine and the
/// rate of the line is the rate of that tax: that of the customs declaration for goods (п. 187.8,
/// ст. 206 ПКУ), that of the buyer's tax invoice for services supplied in Ukraine (п. 208.2 ПКУ),
/// or «не є об'єктом» for services supplied abroad (п. 186.3 ПКУ). `None` means the lines keep
/// their rates.
pub fn line_vat_treatment(
    ctx: &dyn engine::posting::BoundedReads,
    doc: &Document,
    side: Side,
) -> Result<Option<Treatment>> {
    Ok(seller_not_payer(ctx, doc, side)?
        .filter(|s| !s.nonresident)
        .map(|s| s.treatment))
}

/// The VAT treatment of a document on `side` with the contract in `contract_field`. Axis (а) comes
/// first (a seller who is not a VAT payer gives [`VAT_NON_PAYER`]), then axis (б): a contract
/// without VAT gives [`VAT_EXEMPT`], services supplied abroad are not an object, an export contract
/// gives `0_export`, and a nonresident customer under a contract of an ordinary mode is taxed as a
/// resident. Otherwise it is the basic rate on the date of the document (the row «основна» of the
/// list of rates, [`super::VatRates::standard`]), which the user may change.
pub fn vat_treatment(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    side: Side,
    contract_field: &str,
) -> Result<Treatment> {
    let seller = seller_not_payer(ctx, doc, side)?;
    if let Some(s) = seller {
        return Ok(s.treatment);
    }
    // axis (б): the operation
    let contract = match doc.header.get_id(contract_field) {
        Ok(Some(id)) => ctx
            .catalog_item_opt(&id)?
            .filter(|c| c.catalog_type == Contract::CODE),
        _ => None,
    };
    let mode = match &contract {
        Some(c) => crate::accounting::catalogs::vat_mode_of(c)?,
        None => None,
    };
    if side == Side::Customer && services_supplied_abroad(ctx, doc, contract_field)? {
        return Ok(Treatment::forced(
            VAT_NOT_OBJECT,
            "Місце постачання послуг за договором — за межами України: операція не є об'єктом оподаткування ПДВ (пп. «б» п. 185.1, п. 186.3 ПКУ)".into(),
        ));
    }
    if mode.is_some_and(|m| m.is_exempt())
        && let Some(c) = &contract
    {
        let basis = c
            .data
            .read_or_default(crate::core_catalogs::ContractData::F.vat_exempt_basis)?
            .trim()
            .to_string();
        let mut t = Treatment::forced(
            VAT_EXEMPT,
            format!(
                "Договір «{}» укладено без ПДВ: операція звільнена від оподаткування ПДВ ({}). Підставу звільнення вказують у договорі",
                c.name,
                if basis.is_empty() {
                    "ст. 197, підрозд. 2 розд. XX ПКУ".to_string()
                } else {
                    basis.clone()
                }
            ),
        );
        t.basis = Some(basis).filter(|b| !b.is_empty());
        return Ok(t);
    }
    // The contract mode decides, not the residence of the buyer: a nonresident under a contract of
    // an ordinary mode buys goods handed over in Ukraine or services supplied in Ukraine, which are
    // taxed as for a resident (пп. «а», «б» п. 185.1, п. 186.1, 186.2 ПКУ), and its advance is a
    // first event (пп. «а» п. 187.1).
    if mode.is_some_and(|m| m.is_export()) {
        return Ok(Treatment::forced(VAT_ZERO_EXPORT, EXPORT_REASON.into()));
    }
    Ok(Treatment::rate(
        super::VatRates::on(ctx, doc.date)?.standard()?.code(),
    ))
}

/// The phrase for a document without VAT, by the cause: «без ПДВ» (the seller is not a VAT payer),
/// «без ПДВ (звільнено від оподаткування ПДВ, <basis>)» (an exempt operation), «без ПДВ (не є
/// об'єктом оподаткування, п. 186.3 ПКУ)» (services supplied abroad); `None` for a rate (zero rates
/// included).
pub fn no_vat_text(t: &Treatment) -> Option<String> {
    match VatRate::parse(&t.code)? {
        VatRate::NonPayer => Some("без ПДВ".into()),
        VatRate::Exempt => Some(match &t.basis {
            Some(b) => format!("без ПДВ (звільнено від оподаткування ПДВ, {b})"),
            None => "без ПДВ (звільнено від оподаткування ПДВ)".into(),
        }),
        VatRate::NotObject => Some("без ПДВ (не є об'єктом оподаткування, п. 186.3 ПКУ)".into()),
        // For a supply rate, the clause names the rate.
        VatRate::Twenty
        | VatRate::Fourteen
        | VatRate::Seven
        | VatRate::ZeroExport
        | VatRate::ZeroDomestic => None,
    }
}

/// The single VAT clause for print forms and payment purposes:
///
/// * a rate: «у т. ч. ПДВ 20 % — 333,33 грн» (`""` means several rates: «у т. ч. ПДВ — 333,33
///   грн»);
/// * a zero rate: «ПДВ 0 % (експорт)», «ПДВ 0 %»;
/// * no VAT: [`no_vat_text`].
///
/// The law does not prescribe the wording of a payment purpose (unverified: Інструкція НБУ № 163
/// про безготівкові розрахунки); the clause follows the business practice that accountants know
/// from BAS, and says why there is no VAT.
pub fn vat_clause(t: &Treatment, vat: Amount, currency: &str) -> String {
    if let Some(text) = no_vat_text(t) {
        return text;
    }
    let code = t.code.as_str();
    if is_zero_vat_rate(code) {
        return match code {
            VAT_ZERO_EXPORT => "ПДВ 0 % (експорт)".into(),
            VAT_ZERO_DOMESTIC => "ПДВ 0 %".into(),
            _ => "ПДВ 0 %".into(),
        };
    }
    let cur = if currency.is_empty() || currency == "UAH" {
        "грн"
    } else {
        currency
    };
    let amount = crate::accounting::format::amount(vat);
    if code.is_empty() || !has_percent(code) {
        format!("у т. ч. ПДВ — {amount} {cur}")
    } else {
        format!("у т. ч. ПДВ {code} % — {amount} {cur}")
    }
}

/// [`no_vat_text`] in English for the forms printed in English: «without VAT», «without
/// VAT (exempt from VAT, <basis>)», «without VAT (not subject to VAT, paragraph 186.3 of the Tax
/// Code of Ukraine)».
pub fn no_vat_text_en(t: &Treatment) -> Option<String> {
    match VatRate::parse(&t.code)? {
        VatRate::NonPayer => Some("without VAT".into()),
        VatRate::Exempt => Some(match &t.basis {
            Some(b) => format!("without VAT (exempt from VAT, {b})"),
            None => "without VAT (exempt from VAT)".into(),
        }),
        VatRate::NotObject => Some(
            "without VAT (not subject to VAT, paragraph 186.3 of the Tax Code of Ukraine)".into(),
        ),
        // For a supply rate, the clause names the rate.
        VatRate::Twenty
        | VatRate::Fourteen
        | VatRate::Seven
        | VatRate::ZeroExport
        | VatRate::ZeroDomestic => None,
    }
}

/// [`vat_clause`] in English: «including VAT 20 % — 333.33 UAH», «VAT 0 % (export)», or
/// [`no_vat_text_en`].
pub fn vat_clause_en(t: &Treatment, vat: Amount, currency: &str) -> String {
    if let Some(text) = no_vat_text_en(t) {
        return text;
    }
    let code = t.code.as_str();
    if is_zero_vat_rate(code) {
        return match code {
            VAT_ZERO_EXPORT => "VAT 0 % (export)".into(),
            _ => "VAT 0 %".into(),
        };
    }
    let cur = if currency.is_empty() { "UAH" } else { currency };
    // The English text, the English number.
    let amount = kernel::format_amount_en(vat);
    if code.is_empty() || !has_percent(code) {
        format!("including VAT — {amount} {cur}")
    } else {
        format!("including VAT {code} % — {amount} {cur}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn amount(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn clauses() {
        // 2 000,00 with VAT 20 %: 2 000 / 6 = 333,33
        assert_eq!(
            vat_clause(&Treatment::rate("20"), amount("333.33"), "UAH"),
            "у т. ч. ПДВ 20 % — 333,33 грн"
        );
        assert_eq!(
            vat_clause(&Treatment::rate("7"), amount("70"), "USD"),
            "у т. ч. ПДВ 7 % — 70,00 USD"
        );
        assert_eq!(
            vat_clause(&Treatment::rate(""), amount("1200"), "UAH"),
            "у т. ч. ПДВ — 1 200,00 грн"
        );
        let non_payer = Treatment::forced(VAT_NON_PAYER, String::new());
        assert_eq!(vat_clause(&non_payer, Amount::ZERO, "UAH"), "без ПДВ");
        let mut exempt = Treatment::forced(VAT_EXEMPT, String::new());
        assert_eq!(
            vat_clause(&exempt, Amount::ZERO, "UAH"),
            "без ПДВ (звільнено від оподаткування ПДВ)"
        );
        exempt.basis = Some("пп. 197.1.2 ПКУ".into());
        assert_eq!(
            vat_clause(&exempt, Amount::ZERO, "UAH"),
            "без ПДВ (звільнено від оподаткування ПДВ, пп. 197.1.2 ПКУ)"
        );
        assert_eq!(
            vat_clause(&Treatment::rate(VAT_NOT_OBJECT), Amount::ZERO, "UAH"),
            "без ПДВ (не є об'єктом оподаткування, п. 186.3 ПКУ)"
        );
        assert_eq!(
            vat_clause(&Treatment::rate(VAT_ZERO_EXPORT), Amount::ZERO, "UAH"),
            "ПДВ 0 % (експорт)"
        );
    }

    #[test]
    fn a_forced_treatment_keeps_its_code() {
        let t = Treatment::forced(VAT_NON_PAYER, "x".into()).with_rate("20");
        assert!(t.is_non_payer() && !t.is_taxed());
        let t = Treatment::rate("20").with_rate("7");
        assert_eq!(t.code, "7");
        assert!(t.is_taxed());
        assert!(!Treatment::rate(VAT_ZERO_EXPORT).is_taxed());
    }
}

#[cfg(test)]
mod benefit_code_tests {
    use super::*;

    #[test]
    fn a_benefit_code_is_of_the_handbook_or_conditional() {
        for ok in ["14060512", "14060423", "99999999"] {
            assert!(is_vat_benefit_code(ok), "{ok}");
        }
        // These are not VAT benefit codes of a supply (1402… is an import; 1401… is not a code in
        // the handbooks).
        for bad in ["14010101", "14020101", "1406051", "1406051x", "123"] {
            assert!(!is_vat_benefit_code(bad), "{bad}");
        }
    }
}
