//! `contract` and the choice helpers of contract and counterparty fields shared by the
//! modules.

use crate::meta::Condition;
use chrono::NaiveDate;
use kernel::NetAmount;
use serde_json::json;

use super::cash_flow_item::CashFlowActivity;
use super::checks::data_error;
use super::declarative::Currency;
use crate::catalog::{CatalogItem, CatalogType};
use crate::error::{FieldError, Result};
use crate::kinds::{BankAccount, Contract, Counterparty, Organization};
use crate::meta::{CatalogTypeMeta, ChoiceParam, FieldMeta, FieldSemantic};
use crate::notice::{EngineRecordNotice, Notice};
use crate::posting::PostingReads;
use crate::typed::{
    CardDraft, CatalogFields, CatalogInvariants, FieldEnum, FieldSet, Kind, Ref, TypedRow,
};

// Re-exports the contract kinds of each side and their error text, which are data of the
// settlements service (an open registry, `crate::accounting::settlements::kinds`), so the paths
// through this module keep working.
pub use crate::accounting::settlements::kinds::{
    CUSTOMER_SIDE, PURCHASE_CONTRACTS, SALE_CONTRACTS, SUPPLIER_SIDE, contract_kind_message,
};

/// Item kinds kept in stock (`item.kind` except `service`).
pub const STOCK_ITEM_KINDS: &[&str] = &["GOODS", "MATERIAL", "LOW_VALUE", "SEMI", "PRODUCT"];
/// Item kinds of own production (`item.kind`): finished product and semi-finished.
pub const PRODUCT_KINDS: &[&str] = &["PRODUCT", "SEMI"];

/// A `contract` field bound to the counterparty field `cp_field` of the same form and to the
/// contract kinds `kinds` (strict), filled in when exactly one contract fits (`autoFill`). The
/// organization condition is implicit. A contract is an agreement between its parties (ЦКУ
/// ст. 626), so a contract of another counterparty cannot be chosen. Add `.required()` where the
/// document needs it.
pub fn contract_ref(name: &str, label: &str, cp_field: &str, kinds: &[&str]) -> FieldMeta {
    let f = <ContractData as FieldSet>::F;
    FieldMeta::reference(name, label, <Contract as Kind>::CODE)
        .choice(
            ChoiceParam::field(f.counterparty.name(), cp_field)
                .message("Договір «{value}» укладено з іншим контрагентом"),
        )
        .choice(ChoiceParam::values(f.kind.name(), kinds).message(&contract_kind_message(kinds)))
        .auto_fill()
}

/// A `counterparty` field that, while blank, is filled from the counterparty of the contract chosen
/// in `contract_field`.
pub fn counterparty_ref(name: &str, label: &str, contract_field: &str) -> FieldMeta {
    FieldMeta::reference(name, label, <Counterparty as Kind>::CODE).fill_from(
        contract_field,
        <ContractData as FieldSet>::F.counterparty.name(),
    )
}

/// The prices of a contract and its VAT (`contract.vatMode`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContractVatMode {
    #[value(code = "INCLUDED", label = "Ціни включають ПДВ")]
    Included,
    #[value(code = "EXCLUDED", label = "ПДВ зверху ціни")]
    Excluded,
    #[value(code = "NONE", label = "Без ПДВ")]
    None,
    #[value(
        code = "EXPORT",
        label = "Експорт: ставка 0 %, податкова накладна на дату митної декларації"
    )]
    Export,
}

impl ContractVatMode {
    /// Export of goods. This is the single owner of «the contract is an export», which depends on
    /// the contract mode, not on the buyer's residence: goods rows are taxed at 0 % (пп. 195.1.1
    /// ПКУ), an advance is not a first event (п. 187.11 ПКУ), and the tax invoice is of type 07 on
    /// the date of the customs declaration.
    pub fn is_export(self) -> bool {
        self == ContractVatMode::Export
    }

    /// No VAT: the supplies of the contract are exempt (ст. 197, підрозд. 2 розд. XX ПКУ).
    pub fn is_exempt(self) -> bool {
        self == ContractVatMode::None
    }
}

/// The «Ціни» mode of a contract card (`None` if it is blank or the card is not a contract).
pub fn vat_mode_of(item: &CatalogItem) -> Result<Option<ContractVatMode>> {
    if item.catalog_type != <Contract as Kind>::CODE {
        return Ok(None);
    }
    item.data.read(<ContractData as FieldSet>::F.vat_mode)
}

/// The «Ціни» mode of the contract `contract` ([`vat_mode_of`]; `None` if there is no such card).
pub fn contract_vat_mode(
    ctx: &dyn crate::posting::BoundedReads,
    contract: &kernel::Id,
) -> Result<Option<ContractVatMode>> {
    match ctx.catalog_item_opt(contract)? {
        Some(item) => vat_mode_of(&item),
        None => Ok(None),
    }
}

/// Whether the contract `contract` is an export contract ([`ContractVatMode::is_export`]): the one
/// predicate that every module uses.
pub fn is_export_contract(
    ctx: &dyn crate::posting::BoundedReads,
    contract: &kernel::Id,
) -> Result<bool> {
    Ok(contract_vat_mode(ctx, contract)?.is_some_and(ContractVatMode::is_export))
}

/// The built-in contract kinds (`contract.kind`). The enumeration is open (a module adds its own
/// kind to the settlements registry, `crate::accounting::settlements::kinds`), so the field is a
/// code, not a closed enum.
pub const CONTRACT_KIND_SALE: &str = "SALE";
pub const CONTRACT_KIND_PURCHASE: &str = "PURCHASE";
pub const CONTRACT_KIND_OTHER: &str = "OTHER";

/// The card of a contract (`contract.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
// The flags of a stored contract card (main, a defence state contract, the place of supply abroad,
// the confirmed VAT mode) are independent form checkboxes read by name; two of them are tri-state
// (blank means not answered).
pub struct ContractData {
    #[field(closing_input, label = "Організація")]
    pub org: Ref<Organization>,
    #[field(key, closing_input, label = "Контрагент", summary)]
    pub counterparty: Ref<Counterparty>,
    /// Derived ([`super::contract_defaults`]): the side that the modules derive from their fields
    /// («Вид фінансового договору»: the build adds them to the sources), else «З покупцем»; a card
    /// created from a field takes the side of that field (its condition).
    #[field(key, closing_input,
        label = "Вид договору",
        ctor = enumeration(&[
            (CONTRACT_KIND_SALE, "З покупцем"),
            (CONTRACT_KIND_PURCHASE, "З постачальником"),
            (CONTRACT_KIND_OTHER, "Інший"),
        ]),
        derived(super::contract_defaults::RULE_KIND, &["counterparty"]),
        affects_posting
    )]
    pub kind: String,
    /// The program puts this contract into a document whose contract is left blank: the
    /// counterparty's «без окремого договору» on that side. It is a flag, not a name: the wizard,
    /// the transfer from BAS and the documents find it by the flag
    /// (`crate::accounting::settlements::main_contract`). It is in hryvnias only, one per
    /// organization, counterparty and kind (see the invariants below).
    #[field(protected,
        label = "Основний",
        default_value(json!(false)),
        hint = "Програма підставляє його в документ, де договір не вказано. Лише в гривні; у контрагента — один основний договір з покупцем і один з постачальником"
    )]
    pub main: bool,
    /// Derived ([`super::contract_defaults`]): the hryvnia for a resident, «Валюта розрахунків»
    /// from the card for a nonresident.
    #[field(closing_input, label = "Валюта",
        derived(super::contract_defaults::RULE_CURRENCY, &["counterparty", "main"]),
        affects_posting
    )]
    pub currency: Option<Ref<Currency>>,
    /// The currency the price is fixed in while the contract and the payments are in hryvnias
    /// (ЦКУ ст. 524, 533): it only measures the obligation, the debt stays a hryvnia one and is not
    /// revalued. «Коригування реалізації» reads it for the difference of the payment.
    #[field(protected,
        label = "Валюта еквівалента ціни",
        hint = "Договір і оплата — у гривні, а ціну визначено в еквіваленті валюти (ЦКУ ст. 524, 533). Борг лишається гривневим, без переоцінки; різницю за курсом дня оплати відображає «Коригування реалізації» з позначкою «Різниця курсу еквівалента ціни»",
        visible_when(Condition::field_in(Self::F.kind, &[CONTRACT_KIND_SALE]))
    )]
    pub price_currency: Option<Ref<Currency>>,
    /// The default bank account for documents of a contract with a buyer (or of the kind «Інший»),
    /// in the contract currency. The field comes from the money service.
    #[field(protected,
        label = "Рахунок для отримання коштів",
        meta = |_| crate::accounting::cash::receiving::contract_receiving_account_field()
            .visible_when(Condition::field_in(Self::F.kind, &[CONTRACT_KIND_SALE, CONTRACT_KIND_OTHER]))
    )]
    pub bank_account: Option<Ref<BankAccount>>,
    #[field(protected, label = "Номер", summary)]
    pub number: Option<String>,
    #[field(protected, label = "Дата", summary)]
    pub date: Option<NaiveDate>,
    #[field(protected, label = "Строк оплати, днів", default_value(json!(0)))]
    pub payment_days: Option<i64>,
    /// The total contract price without VAT, in the contract currency. The `closing.services_cost`
    /// step of the closing module writes off to 903 a share of the contract's costs on 23 equal to
    /// the share of this price already recognized as revenue, cumulatively. Optional: for a
    /// contract without a price (a framework contract, «час і матеріали»), the whole remainder is
    /// written off in a month with revenue, with a warning.
    #[field(closing_input,
        label = "Ціна договору",
        hint = "Без ПДВ, у валюті договору: закриття списує на собівартість частку витрат проєкту за часткою доходу",
        visible_when(Condition::field_in(Self::F.kind, &[CONTRACT_KIND_SALE]))
    )]
    pub contract_price: Option<NetAmount>,
    /// The derived mode ([`super::contract_defaults`]): «Без ПДВ» for a nonresident supplier. For a
    /// nonresident buyer nothing is derived, because «Експорт» or an ordinary mode is the
    /// accountant's choice: the residence of the buyer does not tell whether the goods are exported
    /// ([`needs_explicit_vat_mode`]). An organization known not to be a VAT payer has no such
    /// choice and gets «Ціни включають ПДВ». The main contract gets nothing (the prices follow the
    /// document), any other contract «Ціни включають ПДВ».
    #[field(
        closing_input,
        derived(super::contract_defaults::RULE_VAT_MODE, &["counterparty", "kind", "main", "org"]),
        affects_posting,
        label = "Ціни",
        hint = "«Експорт» — товар вивозиться за митною декларацією: ставка 0 %, аванс не є першою подією (п. 187.11 ПКУ). Товар, переданий в Україні, і послуги з місцем постачання в Україні — звичайний режим і для нерезидента: аванс — перша подія (пп. «а» п. 187.1 ПКУ)"
    )]
    pub vat_mode: Option<ContractVatMode>,
    /// The exemption basis of a contract without VAT, printed in the VAT clause («без ПДВ
    /// (звільнено від оподаткування ПДВ, пп. 197.1.2 ПКУ)»).
    #[field(protected,
        label = "Підстава звільнення від ПДВ",
        hint = "Норма звільнення операцій договору, наприклад «пп. 197.1.2 ПКУ»: її друкують у призначенні платежу, рахунку й акті (ст. 197, підрозд. 2 розд. XX ПКУ)",
        visible_when(Condition::field_in(Self::F.vat_mode, &[ContractVatMode::None.code()]))
    )]
    pub vat_exempt_basis: Option<String>,
    /// The VAT benefit code for operations under a contract without VAT (the ДПС handbooks of tax
    /// benefits; графа 9 of the tax invoice). If the law excludes a benefit from п. 198.5 ПКУ,
    /// goods sold under it charge no compensating liabilities (`crate::accounting::vat::benefits`).
    #[field(closing_input,
        label = "Код пільги з ПДВ",
        hint = "8 цифр за Довідником податкових пільг ДПС; друкується в графі 9 ПН. За пільгою, до якої закон не застосовує п. 198.5 ПКУ, ПЗ не нараховуються",
        semantic(FieldSemantic::Code),
        pattern(r"^\d{8}$"),
        visible_when(Condition::field_in(Self::F.vat_mode, &[ContractVatMode::None.code()]))
    )]
    pub vat_benefit_code: Option<String>,
    /// The contract's supplies are made under a state defence procurement contract. From 03.05.2023
    /// to 25.12.2025, only such supplies of defence goods (пп. 4 і 5 п. 32 підрозд. 2 розд. XX ПКУ,
    /// Закон № 3019-IX) were excluded from п. 198.5 and ст. 199 ПКУ (the `defenceContractOnly`
    /// condition of `crate::accounting::vat::benefits`).
    #[field(closing_input,
        label = "Державний контракт з оборонних закупівель",
        hint = "До 26.12.2025 пп. 4, 5 п. 32 підрозд. 2 розд. XX ПКУ без ПЗ за п. 198.5 — лише за таким контрактом",
        visible_when(Condition::field_in(Self::F.vat_mode, &[ContractVatMode::None.code()]))
    )]
    pub defence_state_contract: Option<bool>,
    /// A temporary rule of the program.
    /// Rows of services of a nonresident get the rate `NOT_OBJECT` ([`services_supplied_abroad`](crate::accounting::vat::services_supplied_abroad)).
    #[field(closing_input,
        label = "Місце постачання послуг — за межами України",
        default_value(json!(false)),
        hint = "П. 186.2–186.3 ПКУ: послуги нерезиденту, місце постачання яких — місце реєстрації отримувача, не є об'єктом оподаткування ПДВ (пп. «б» п. 185.1 ПКУ)"
    )]
    pub supply_place_abroad: bool,
    /// `false` if the program itself set the mode «Експорт» for this contract with a nonresident
    /// buyer (the transfer from BAS or the wizard's opening balances, which treat every sale to a
    /// nonresident as an export) and the accountant has not confirmed it yet. The card then warns
    /// and «Перевірка обліку» lists the contract (`engine.nonresident_contract_mode_confirmed`).
    /// Blank or `true`: nothing to confirm.
    #[field(protected,
        label = "Режим «Експорт» перевірено",
        hint = "Програма встановила режим «Експорт» сама під час перенесення даних чи введення залишків: договір продажу з нерезидентом вона заводить як експорт. Якщо товар вивозиться за митною декларацією — залиште «Експорт» і поставте позначку; якщо товар передається в Україні чи послуги постачаються в Україні — оберіть звичайний режим «Ціни» (аванс — перша подія, пп. «а» п. 187.1 ПКУ). У договорі з проведеними документами режим не змінюється — для нових умов новий договір",
        visible_when(Condition::field_in(Self::F.vat_mode, &[ContractVatMode::Export.code()]))
    )]
    pub vat_mode_confirmed: Option<bool>,
    /// Derived ([`super::contract_defaults`]): the activity the modules derive from their fields
    /// («Вид фінансового договору»: the build adds them to the sources), else «Операційна».
    #[field(closing_input,
        label = "Вид діяльності (для звіту про рух грошових коштів і курсових різниць)",
        derived(super::contract_defaults::RULE_ACTIVITY, &["kind"]),
        hint = "Інвестиційна — придбання або продаж необоротних активів, фінансових інвестицій; фінансова — позики, внески до капіталу. Визначає розділ звіту про рух грошових коштів і рахунок курсових різниць боргу у валюті за договором: інвестиційна і фінансова — 744 / 974, операційна — 714 / 945 (НП(С)БО 21 п. 8); борг покупця за проданий необоротний актив — за обліковою політикою (п. 1.7)"
    )]
    pub activity: Option<CashFlowActivity>,
    /// The default language of the contract's forms.
    #[field(protected,
        label = "Мова документів",
        ctor = enumeration(crate::accounting::print_party::DOCUMENT_LANGUAGES),
        hint = "Мова рахунків, актів і акта звірки за договором. Порожньо — як у контрагента"
    )]
    pub document_language: Option<String>,
    /// Names the contract in the English part of a bilingual form, as `nameEn` does on the
    /// counterparty and item cards. Without it the form keeps «Contract No. … dated …» or the name.
    #[field(
        protected,
        label = "Назва англійською",
        hint = "Для рахунків, актів і акта звірки англійською, наприклад «Service Agreement»: друкується з номером і датою договору («Service Agreement No. 5 dated 01.10.2026»). Порожньо — «Contract No. … dated …», без номера — назва договору"
    )]
    pub name_en: Option<String>,
}

crate::typed_catalog!(Contract => ContractData);

pub(super) struct ContractCatalog;

impl CatalogType for ContractCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = <ContractData as FieldSet>::F;
        CatalogTypeMeta::of(<Contract as Kind>::CODE, "Договір", "Договори")
            .owner(f.counterparty.name(), &[<Counterparty as Kind>::CODE])
            .search_by(&["code", "name", f.number.name()])
            .org_scoped()
            .data_of::<ContractData>()
            // Semantic groups of fields (`FieldMeta::facet`, see «Групи реквізитів і позначки
            // полів» in the module guide). These are the core fields; modules that add fields to
            // the contract (`CatalogExtension`) put them into these groups or their own.
            .facet(
                "Розрахунки",
                &[
                    f.main.name(),
                    f.currency.name(),
                    f.price_currency.name(),
                    f.bank_account.name(),
                    f.payment_days.name(),
                ],
            )
            .facet(
                "Податки",
                &[
                    f.vat_mode.name(),
                    f.vat_exempt_basis.name(),
                    f.vat_benefit_code.name(),
                    f.defence_state_contract.name(),
                    f.supply_place_abroad.name(),
                    f.vat_mode_confirmed.name(),
                ],
            )
            .facet("Облік", &[f.activity.name()])
            .facet(
                "Документи англійською",
                &[f.document_language.name(), f.name_en.name()],
            )
            // The scan of the signed contract is stored with it and shows in every document of the
            // contract («з договору»).
            .attachments(Some("з договору"))
    }

    /// «Валюта», «Ціни», «Вид договору» and «Вид діяльності» of a card are derived fields
    /// ([`super::contract_defaults`]): the platform derives them before this fill.
    fn fill(&self, _r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = <ContractData as FieldSet>::F;
        // The accountant chose another mode than the «Експорт» the program had set, so the choice
        // is made and nothing is left to confirm (the mark is shown for «Експорт» only).
        // saturate(input): `fill` reads the input of a form, a card or a draft before its save; the
        // generic check of the save names a malformed field.
        if item.data_draft::<ContractData>().value.vat_mode != Some(ContractVatMode::Export) {
            item.data.unset(f.vat_mode_confirmed);
        }
        Ok(())
    }

    /// The warning of a contract with a supplier who is not a VAT payer (plan it-diia).
    fn check(
        &self,
        r: &dyn crate::posting::BoundedReads,
        item: &CatalogItem,
        phase: crate::catalog::Phase,
        out: &mut crate::catalog::CardChecks,
    ) -> Result<()> {
        if phase == crate::catalog::Phase::Edit
            && let Some(w) = non_payer_supplier_warning(r, item)?
        {
            out.notice(Notice::on(
                EngineRecordNotice::ContractNonPayerSupplierVat,
                w,
            ));
        }
        if phase == crate::catalog::Phase::Edit
            // saturate(input): `check` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            && item.data_draft::<ContractData>().value.vat_mode_confirmed == Some(false)
        {
            out.notice(Notice::on(
                EngineRecordNotice::ContractExportUnconfirmed,
                data_error(
                    <ContractData as FieldSet>::F.vat_mode,
                    UNCONFIRMED_EXPORT_TEXT,
                ),
            ));
        }
        Ok(())
    }
}

/// Why a contract with a nonresident buyer has no default mode (the refusal of a save without it).
pub const NONRESIDENT_MODE_REQUIRED_TEXT: &str = "Договір з покупцем-нерезидентом: оберіть режим «Ціни». «Експорт» — товар вивозиться за митною декларацією: ставка 0 %, аванс не є першою подією (п. 187.11 ПКУ). Звичайний режим («Ціни включають ПДВ», «ПДВ зверху ціни», «Без ПДВ») — товар передається в Україні чи послуги постачаються в Україні: аванс — перша подія, як від резидента (пп. «а» п. 187.1 ПКУ)";

/// The warning of a contract whose mode «Експорт» was set by the program, not by the accountant: by
/// the transfer of data or by the opening balances ([`ContractData::vat_mode_confirmed`]).
pub const UNCONFIRMED_EXPORT_TEXT: &str = "Режим «Експорт» встановила програма під час перенесення даних чи введення залишків: договір продажу з нерезидентом вона заводить як експорт. Перевірте: товар вивозиться за митною декларацією — залиште «Експорт» і поставте позначку «Режим «Експорт» перевірено»; товар передається в Україні чи послуги постачаються в Україні — оберіть звичайний режим (аванс — перша подія, пп. «а» п. 187.1 ПКУ). Якщо за договором уже проведено документи, режим не змінюється: для нових умов заведіть новий договір, а режим, обраний помилково від початку, змініть після скасування проведення документів договору";

/// Whether the card is a contract with a nonresident buyer (`kind` «З покупцем», the counterparty a
/// nonresident) of an organization that is a VAT payer (on the contract date, else today). For such
/// a contract the mode «Ціни» is the accountant's choice and has no default: whether «Експорт»
/// (п. 187.11 ПКУ) or an ordinary mode (пп. «а» п. 187.1 ПКУ) applies depends on whether the goods
/// are exported, which the buyer's residence does not tell. An organization that is not a VAT payer
/// charges no VAT in any mode.
pub fn needs_explicit_vat_mode(r: &dyn PostingReads, item: &CatalogItem) -> Result<bool> {
    let card = item.data_draft::<ContractData>().strict()?;
    if item.is_group || !matches!(card.kind.as_deref(), None | Some(CONTRACT_KIND_SALE)) {
        return Ok(false);
    }
    let nonresident = match card.counterparty {
        Some(cp) => match r.catalog_item_opt(&cp.id())? {
            Some(c) => {
                c.data_draft::<super::CounterpartyData>().strict()?.kind
                    == Some(super::CounterpartyKind::Nonresident)
            }
            None => false,
        },
        None => false,
    };
    if !nonresident {
        return Ok(false);
    }
    match card.org {
        Some(org) => {
            use crate::accounting::tax_profile::TaxProfileReadExt;
            // now: a contract without a date is judged at the time its card is saved, so the
            // organization's VAT status today decides whether the mode must be chosen.
            let date = card.date.unwrap_or_else(|| r.app().today());
            r.is_vat_payer(&org.id(), date)
        }
        None => Ok(true),
    }
}

/// Warns about a contract with a supplier who is not a VAT payer (a resident: a ФОП on the single
/// tax, an individual) whose prices are «Ціни включають ПДВ» or «ПДВ зверху ціни». For example, a
/// contract created from an act gets «Ціни включають ПДВ» by default, so every act of that
/// contractor would warn. Such a supplier charges no VAT (п. 180.1, 201.1 ПКУ), so the documents of
/// the contract book none and warn each time; the card says it once, where it can be fixed. The
/// mode is not changed automatically: a supplier registered later (`vatPayerFrom`) makes it right
/// again, and the accountant may keep it for that.
fn non_payer_supplier_warning(
    r: &dyn crate::posting::BoundedReads,
    item: &CatalogItem,
) -> Result<Option<FieldError>> {
    let f = <ContractData as FieldSet>::F;
    // saturate(input): `non_payer_supplier_warning` reads the input of a form, card or draft before
    // it is saved; the generic save check names a malformed field
    let card = item.data_draft::<ContractData>().value;
    if item.is_group
        || card.kind.as_deref() != Some(CONTRACT_KIND_PURCHASE)
        || !matches!(
            card.vat_mode,
            Some(ContractVatMode::Included | ContractVatMode::Excluded)
        )
    {
        return Ok(None);
    }
    let Some(cp) = card
        .counterparty
        .map(|c| r.catalog_item_opt(&c.id()))
        .transpose()?
        .flatten()
    else {
        return Ok(None);
    };
    // saturate(input): `non_payer_supplier_warning` reads the input of a form, card or draft before
    // it is saved; the generic save check names a malformed field
    let supplier = cp.data_draft::<super::CounterpartyData>().value;
    // If the supplier is a payer now or is registered from a date (the card's dated data), the mode
    // may be right.
    if supplier.kind == Some(super::CounterpartyKind::Nonresident)
        || supplier.vat_payer == Some(true)
        || supplier.vat_payer_from.is_some()
    {
        return Ok(None);
    }
    Ok(Some(super::checks::data_error(
        f.vat_mode,
        format!(
            "Постачальник «{}» не є платником ПДВ: документи за договором ПДВ не виділяють і щоразу попереджають про ціни з ПДВ. Якщо він не платник і надалі — оберіть «Без ПДВ» (п. 180.1, 201.1 ПКУ)",
            cp.name
        ),
    )))
}

/// Contract invariants, checked on its data read as a draft (the platform runs them with the
/// generic card checks, leaving out the values those checks reject): the currency of a contract
/// with movements cannot change, the payment term is not negative, and the export mode is only for
/// a contract with a customer.
impl CatalogInvariants for Contract {
    type Reading = CardDraft<Contract>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        let f = <ContractData as FieldSet>::F;
        let currency = currency_change_error(ctx, item)?;
        let export_mode = export_mode_change_error(ctx, item)?;
        // A malformed term refuses as the strict reading did (`read(…)?`).
        card.strict_problems()?;
        errors.extend(currency);
        errors.extend(export_mode);
        let d = &card.data;
        if d.payment_days.is_some_and(|days| days < 0) {
            errors.push(data_error(
                f.payment_days,
                "Строк оплати не може бути від'ємним",
            ));
        }
        if let Some(code) = d.vat_benefit_code.as_deref().map(str::trim)
            && !code.is_empty()
        {
            if !crate::accounting::vat::is_vat_benefit_code(code) {
                errors.push(data_error(
                    f.vat_benefit_code,
                    crate::accounting::vat::VAT_BENEFIT_CODE_TEXT,
                ));
            } else if d.vat_mode != Some(ContractVatMode::None) {
                errors.push(data_error(
                    f.vat_benefit_code,
                    "Код пільги з ПДВ вказують лише в договорі без ПДВ (звільнені операції)",
                ));
            }
        }
        if d.defence_state_contract == Some(true) && d.vat_mode != Some(ContractVatMode::None) {
            errors.push(data_error(
                f.defence_state_contract,
                "Позначку «Державний контракт з оборонних закупівель» ставлять лише в договорі без ПДВ (звільнені операції)",
            ));
        }
        if let Some(equivalent) = &d.price_currency {
            let code =
                |r: Option<&Ref<Currency>>| crate::accounting::fx::currency(ctx, r.map(Ref::id));
            if !code(d.currency.as_ref())?.is_uah() {
                errors.push(data_error(
                    f.price_currency,
                    "Валюту еквівалента ціни вказують лише в договорі в гривні: борг за договором у валюті й так ведеться у валюті",
                ));
            } else if code(Some(equivalent))?.is_uah() {
                errors.push(data_error(
                    f.price_currency,
                    "Валюта еквівалента ціни — іноземна; для звичайного договору в гривні залиште поле порожнім",
                ));
            }
        }
        if d.main == Some(true) {
            errors.extend(crate::accounting::settlements::main_contract::card_errors(
                ctx, item,
            )?);
        }
        if d.vat_mode.is_none() && needs_explicit_vat_mode(ctx, item)? {
            errors.push(data_error(f.vat_mode, NONRESIDENT_MODE_REQUIRED_TEXT));
        }
        if d.vat_mode == Some(ContractVatMode::Export)
            && d.kind.as_deref() == Some(CONTRACT_KIND_PURCHASE)
        {
            errors.push(data_error(
                f.vat_mode,
                "Режим «Експорт» застосовується лише до договорів з покупцем",
            ));
        }
        Ok(())
    }
}

/// How print forms and document texts name a contract: by its number and date, as it was signed
/// («Договір № CR-2025/07 від 15.07.2025»), not by the card name, which the accountant may choose
/// for their own use («Основний договір з покупцем (USD)»). The currency supervision bank and the
/// nonresident match an act to its contract by the number; the English part of a bilingual form
/// already names it this way («Contract No. … dated …»).
///
/// * If the name already contains the number («Контракт № WL-1», «Договір поставки № П-1»): the
///   name, with « від <дата>» added when the name has none.
/// * If the name is a kind of contract without the number («Договір поставки»): the name with «
///   № <номер> від <дата>».
/// * Any other name, with a number in the card: «Договір № <номер> від <дата>».
/// * No number: the name, with « від <дата>» (a contract the card does not number).
///
/// Закон № 996-XIV ст. 9 ч. 2: «підстава для здійснення операції» is an additional detail of a
/// primary document; in print, it names the contract as it was concluded.
pub fn contract_caption(name: &str, number: &str, date: Option<NaiveDate>) -> String {
    let name = name.trim();
    let number = number.trim();
    let mut text = if number.is_empty() || name.contains(number) {
        name.to_string()
    } else if ["Договір", "Контракт"].iter().any(|w| {
        name.strip_prefix(w).is_some_and(|rest| {
            (rest.is_empty() || rest.starts_with(char::is_whitespace)) && !rest.contains('№')
        })
    }) {
        format!("{name} № {number}")
    } else {
        format!("Договір № {number}")
    };
    if let Some(d) = date
        && !text.contains(" від ")
    {
        text.push_str(&format!(" від {}", kernel::format_date_ua(d)));
    }
    text
}

/// [`contract_caption`] of a contract card (`contract`): its name, number and date.
pub fn contract_caption_of(item: &CatalogItem) -> Result<String> {
    let card = item.data_draft::<ContractData>().strict()?;
    Ok(contract_caption(
        &item.name,
        // saturate: a contract without a number is called by the name of its card
        card.number.as_deref().unwrap_or_default(),
        card.date,
    ))
}

/// A contract with movements cannot change its currency. A register stores an amount in the
/// contract currency without the currency itself (`settlements`, `finance.debt`, `finance.accrual`:
/// a resource `currency_of` a contract dimension), so after a change a posted debt of 100,00 USD
/// would read as 100,00 EUR, and the revaluation, offsets and reports would follow (Закон № 996-XIV
/// ст. 9 ч. 3: operations in a foreign currency are recorded in the currency of the settlements,
/// each currency separately; НП(С)БО 21 п. 5, 7 «а»). The warehouse of a retail store with
/// movements follows the same rule (`retail.store`). A contract whose documents are all unposted
/// has no movements and may change its currency.
fn currency_change_error(ctx: &dyn PostingReads, item: &CatalogItem) -> Result<Option<FieldError>> {
    let Some(stored) = ctx.catalog_item_opt(&item.id)? else {
        return Ok(None);
    };
    let (was, now) = (
        crate::accounting::fx::currency_of(ctx, &stored)?,
        crate::accounting::fx::currency_of(ctx, item)?,
    );
    if was == now || !has_currency_movements(ctx, item)? {
        return Ok(None);
    }
    Ok(Some(FieldError::new(
        "data.currency",
        format!(
            "Валюту договору «{}» ({was}) не можна змінити: за ним уже проведено розрахунки в цій валюті — для розрахунків у {now} створіть новий договір",
            stored.name
        ),
    )))
}

/// A contract with posted operations cannot leave the mode «Експорт», and an ordinary mode cannot
/// become «Експорт»: each payment and shipment under the contract got its VAT first event from the
/// mode at the time it was posted. An advance under «Експорт» is no first event (п. 187.11 ПКУ);
/// under an ordinary mode it is (пп. «а» п. 187.1 ПКУ). With another mode, the sale would close on
/// 643 a VAT the advance never bore (Дт 702 Кт 643 without Дт 643 Кт 641: the liabilities are
/// lost), or reposting would change the treatment of past months behind registered tax invoices.
/// The date of the liabilities when an advance changes purpose is an open question. Operations
/// under the other mode need a new contract. This applies in both directions, «Без ПДВ» included
/// (an exempt advance is a first event too); a change between ordinary modes is not covered by this
/// rule. Posted operations are the contract's movements in `settlements` (payments and their
/// refunds, shipments, returns, adjustments, opening balances) or in `vat_events`
/// ([`has_posted_operations`]; the treatment of each supply is a fact of that supply, not a
/// property of the card today). A contract whose documents are all unposted may change its mode:
/// this is how to correct a mode chosen wrongly from the start (not a change of purpose: the first
/// event is the date of the payment, пп. «а» п. 187.1 ПКУ). The card, `catalog.save`, restoring a
/// version and the transfer from BAS all save through these invariants.
fn export_mode_change_error(
    ctx: &dyn PostingReads,
    item: &CatalogItem,
) -> Result<Option<FieldError>> {
    let Some(stored) = ctx.catalog_item_opt(&item.id)? else {
        return Ok(None);
    };
    let export = |m: Option<ContractVatMode>| m.is_some_and(ContractVatMode::is_export);
    let (was, now) = (export(vat_mode_of(&stored)?), export(vat_mode_of(item)?));
    if was == now || !has_posted_operations(ctx, item)? {
        return Ok(None);
    }
    let text = if was {
        format!(
            "Режим «Експорт» договору «{}» не можна змінити: за договором уже проведено документи (оплати, відвантаження чи повернення), і їхню першу подію ПДВ і ставку визначено за режимом «Експорт» (п. 187.11, пп. 195.1.1 ПКУ). Постачання в Україні за зміненими умовами оформіть за новим договором зі звичайним режимом «Ціни». Якщо режим обрано помилково від початку — скасуйте проведення документів договору, змініть режим і проведіть їх знову",
            stored.name
        )
    } else {
        format!(
            "Режим «Ціни» договору «{}» не можна змінити на «Експорт»: за договором уже проведено документи (оплати, відвантаження чи повернення), і їхню першу подію ПДВ визначено за звичайним режимом (пп. «а» п. 187.1 ПКУ). Вивезення товару за зміненими умовами оформіть за новим договором з режимом «Експорт»",
            stored.name
        )
    };
    Ok(Some(data_error(
        <ContractData as FieldSet>::F.vat_mode,
        text,
    )))
}

/// Whether the contract has posted operations whose VAT first event its mode decided: movements in
/// its settlements (`settlements`: payments, shipments, offsets) or in its first events
/// (`vat_events`, which also covers a sale settled on 377).
fn has_posted_operations(ctx: &dyn PostingReads, item: &CatalogItem) -> Result<bool> {
    let id = item.id.to_string();
    for code in [
        crate::accounting::settlements::REGISTER,
        crate::accounting::vat::VAT_EVENTS,
    ] {
        let def = ctx.app().register_def(code)?;
        let Some(pos) = def
            .dims
            .iter()
            .position(|d| d.ref_type.as_deref() == Some(<Contract as Kind>::CODE))
        else {
            continue;
        };
        if ctx.has_movements_with_dim(&[code], pos + 1, &id)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether the contract has movements in a register that keeps a currency amount in the currency of
/// its contract dimension (a `RegisterDef` resource `currency_of` a dimension of `contract`).
fn has_currency_movements(ctx: &dyn PostingReads, item: &CatalogItem) -> Result<bool> {
    let id = item.id.to_string();
    for def in ctx.app().register_defs() {
        for res in &def.resources {
            let Some(dim) = &res.currency_of else {
                continue;
            };
            let Some(pos) = def.dims.iter().position(|d| {
                d.name == *dim && d.ref_type.as_deref() == Some(<Contract as Kind>::CODE)
            }) else {
                continue;
            };
            if ctx.has_movements_with_dim(&[def.code.as_str()], pos + 1, &id)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Registers the field classes of the contract card. The fields the closing reads are
/// `closing_input`: the price and its currency for the cost of services (step 41), the terms of
/// loans and leases, and the VAT flags the closing control reads. So the `cards:contract` section
/// of the closing fingerprint holds them for the contracts that the month's entries refer to. The
/// details used by forms and printing are `protected`.
pub(crate) fn register_field_classes(app: &mut crate::app::AppBuilder) {
    const { assert!(<ContractData as FieldSet>::CLASSIFIED) };
    let mut classes = Vec::new();
    <ContractData as FieldSet>::field_classes(&mut classes);
    app.card_field_classes(<Contract as crate::typed::Kind>::CODE, "engine", classes);
}

#[cfg(test)]
mod tests {
    use super::contract_caption;
    use chrono::NaiveDate;

    fn d(y: i32, m: u32, day: u32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(y, m, day)
    }

    /// The card name does not identify the contract; its number and date do.
    #[test]
    fn an_internal_name_is_replaced_by_the_number_and_the_date() {
        assert_eq!(
            contract_caption(
                "Основний договір з покупцем (USD)",
                "CR-2025/07",
                d(2025, 7, 15)
            ),
            "Договір № CR-2025/07 від 15.07.2025"
        );
    }

    #[test]
    fn a_name_with_the_number_is_kept() {
        assert_eq!(
            contract_caption("Контракт № WL-1", "WL-1", d(2026, 1, 10)),
            "Контракт № WL-1 від 10.01.2026"
        );
        assert_eq!(
            contract_caption(
                "Договір поставки № П-1 від 15.12.2025",
                "П-1",
                d(2025, 12, 15)
            ),
            "Договір поставки № П-1 від 15.12.2025"
        );
    }

    #[test]
    fn a_kind_of_contract_gets_the_number() {
        assert_eq!(
            contract_caption("Договір поставки", "П-7", d(2026, 2, 1)),
            "Договір поставки № П-7 від 01.02.2026"
        );
        assert_eq!(contract_caption("Договір", "12", None), "Договір № 12");
        // A word that only starts like the kind is a name.
        assert_eq!(contract_caption("Договірна ціна", "3", None), "Договір № 3");
    }

    #[test]
    fn without_a_number_the_name_with_the_date() {
        assert_eq!(
            contract_caption("Основний договір", "", d(2026, 3, 1)),
            "Основний договір від 01.03.2026"
        );
        assert_eq!(
            contract_caption("Основний договір", " ", None),
            "Основний договір"
        );
    }
}
