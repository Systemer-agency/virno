//! `counterparty` and its VAT payer status on a date ([`counterparty_vat_payer_on`]). The card is
//! the structure [`CounterpartyData`] (`#[derive(CatalogFields)]`): its metadata, the typed reading
//! of the hooks below and of the modules (`item.data_draft::<CounterpartyData>()`).

use crate::meta::Condition;
use chrono::NaiveDate;
use kernel::{Address, Bic, Edrpou, EdrpouOrRnokpp, Rnokpp};
use serde_json::json;

use super::checks::{branch_code_errors, data_error};
use super::country::{CountryCatalog, UKRAINE};
use crate::accounting::people::person::Person;
use crate::catalog::{CardChecks, CatalogItem, CatalogType, Phase};
use crate::error::{FieldError, Result};
use crate::fields::Row;
use crate::kinds::Counterparty as CounterpartyKindMarker;
use crate::meta::{CatalogTypeMeta, FieldCheck, FieldSemantic};
use crate::notice::{EngineRecordNotice, Notice};
use crate::posting::PostingReads;
use crate::typed::{
    CardDraft, CatalogFields, CatalogInvariants, Code, FieldEnum, FieldSet, Ref, TypedRow,
};

/// The kind of a counterparty (`counterparty.kind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CounterpartyKind {
    #[value(code = "LEGAL", label = "Юридична особа")]
    Legal,
    #[value(code = "FOP", label = "ФОП")]
    Fop,
    #[value(code = "PERSON", label = "Фізична особа")]
    Person,
    #[value(code = "NONRESIDENT", label = "Нерезидент")]
    Nonresident,
}

impl CounterpartyKind {
    /// A natural person: a ФОП or an individual, with a 10-digit РНОКПП and an individual's card.
    pub fn is_natural_person(self) -> bool {
        match self {
            CounterpartyKind::Fop | CounterpartyKind::Person => true,
            CounterpartyKind::Legal | CounterpartyKind::Nonresident => false,
        }
    }

    /// A nonresident: not registered as a VAT payer in Ukraine (п. 201.1 ПКУ), its debts on the
    /// sub-accounts of foreign parties 362 / 632 (Інструкція № 291).
    pub fn is_nonresident(self) -> bool {
        match self {
            CounterpartyKind::Nonresident => true,
            CounterpartyKind::Legal | CounterpartyKind::Fop | CounterpartyKind::Person => false,
        }
    }

    /// The kind of the counterparty card `card`, read strictly: `None` for a card from another
    /// catalog (an employee, a bank in a subconto) or a blank kind. A stored code that is not a
    /// kind is an error naming the card, never a silent «юридична особа».
    pub fn of(card: &CatalogItem) -> Result<Option<CounterpartyKind>> {
        if card.catalog_type != <CounterpartyKindMarker as crate::typed::Kind>::CODE {
            return Ok(None);
        }
        card.data.read(FIELDS.kind).map_err(|e| {
            crate::error::Error::validation(format!(
                "Картка контрагента «{}»: {e}. Виправте вид контрагента в картці",
                card.name
            ))
        })
    }

    /// Whether the card `card` is a counterparty of the kind [`CounterpartyKind::Nonresident`]
    /// ([`CounterpartyKind::of`]: a card of another catalog is not one, an unknown stored kind
    /// is an error naming the card).
    pub fn nonresident(card: &CatalogItem) -> Result<bool> {
        Ok(Self::of(card)?.is_some_and(Self::is_nonresident))
    }
}

/// Whether a nonresident counterparty (`counterparty.nonresidentKind`) is a «фізична особа» under
/// п. 3 пп. 19 розд. I Положення НБУ № 148 («громадянин України, іноземець, особа без громадянства,
/// яка не здійснює підприємницької діяльності») or a business. Blank means a business, so cards
/// stored before the field existed keep their meaning.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NonresidentKind {
    #[value(code = "LEGAL", label = "Юридична особа")]
    Legal,
    #[value(code = "PERSON", label = "Фізична особа")]
    Person,
}

/// The tax system of a counterparty as the accountant knows it (`counterparty.taxSystem`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CounterpartyTaxSystem {
    #[value(code = "UNKNOWN", label = "Не відомо")]
    Unknown,
    #[value(code = "GENERAL", label = "Загальна")]
    General,
    #[value(code = "SINGLE_1", label = "Єдиний податок, група 1")]
    Single1,
    #[value(code = "SINGLE_2", label = "Єдиний податок, група 2")]
    Single2,
    #[value(code = "SINGLE_3", label = "Єдиний податок, група 3")]
    Single3,
    #[value(code = "SINGLE_4", label = "Єдиний податок, група 4")]
    Single4,
}

impl CounterpartyTaxSystem {
    /// The single tax of the 1st or 2nd group: a ФОП only (пп. 1, 2 п. 291.4 ПКУ).
    pub fn is_single_1_2(self) -> bool {
        match self {
            CounterpartyTaxSystem::Single1 | CounterpartyTaxSystem::Single2 => true,
            CounterpartyTaxSystem::Unknown
            | CounterpartyTaxSystem::General
            | CounterpartyTaxSystem::Single3
            | CounterpartyTaxSystem::Single4 => false,
        }
    }

    /// The single tax group (1–4, п. 291.4 ПКУ); `None` if the counterparty is not on the
    /// simplified system or this is not known.
    pub fn single_tax_group(self) -> Option<u8> {
        match self {
            CounterpartyTaxSystem::Single1 => Some(1),
            CounterpartyTaxSystem::Single2 => Some(2),
            CounterpartyTaxSystem::Single3 => Some(3),
            CounterpartyTaxSystem::Single4 => Some(4),
            CounterpartyTaxSystem::Unknown | CounterpartyTaxSystem::General => None,
        }
    }
}

/// The card of a counterparty (`counterparty.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct CounterpartyData {
    /// Decides the postings (a nonresident goes to 362 / 632) and the VAT of its supplies.
    #[field(key, label = "Вид", default_value(json!("LEGAL")), affects_posting)]
    pub kind: CounterpartyKind,
    #[field(label = "Повне найменування")]
    pub full_name: Option<String>,
    /// No length limit, because a nonresident keeps its foreign tax number here. A legal entity
    /// keeps the ЄДРПОУ ([`Edrpou`]), a ФОП or an individual the РНОКПП ([`Rnokpp`]), checked
    /// according to the kind ([`CounterpartyData::code`]). Its only index is the unique key of the
    /// core [`COUNTERPARTY_EDRPOU`](crate::platform::storage::tables::COUNTERPARTY_EDRPOU), with no
    /// search key over the same expression, because the application rejects a second index. It is a
    /// column of the list (`summary`), so the server can order a list by it
    /// (`catalog.list {orderBy}`).
    #[field(label = "ЄДРПОУ / РНОКПП", check(FieldCheck::EdrpouOrRnokpp), summary)]
    pub edrpou: Option<String>,
    /// A nonresident's country of registration (for the customs declaration and the form 9-ЗЕЗ
    /// гр. В/Г; Роз'яснення Держстату щодо форми № 9-ЗЕЗ від 09.06.2025, розд. II п. 4): the
    /// alpha-2 code from the «Перелік кодів країн світу для статистичних цілей» (ПК КС, наказ
    /// Держстату від 08.01.2020 № 32), held in the `country` catalog. A resident is in Ukraine
    /// ([`super::country::counterparty_country`]).
    #[field(
        label = "Країна реєстрації",
        max_length(3),
        affects_posting,
        hint = "Код країни за Переліком кодів країн світу (ПК КС): F4 — вибір і пошук за назвою; US — США, PL — Польща, DE — Німеччина",
        visible_when(Condition::field_in(Self::F.kind, &[CounterpartyKind::Nonresident.code()]))
    )]
    pub country: Option<Code<CountryCatalog>>,
    /// Marks a nonresident individual (the 50 000 грн cash limit with an individual, розд. II п. 6
    /// Положення НБУ № 148, `mod-cash` `limits::is_individual`). Blank means a business; there is
    /// no default, so cards stored before the field existed keep their meaning.
    #[field(
        label = "Вид нерезидента",
        visible_when(Condition::field_in(Self::F.kind, &[CounterpartyKind::Nonresident.code()]))
    )]
    pub nonresident_kind: Option<NonresidentKind>,
    /// The currency a nonresident settles in, used for a new contract with it
    /// ([`super::contract_defaults`]). A resident settles in hryvnias.
    #[field(
        label = "Валюта розрахунків",
        hint = "Валюта нових договорів з нерезидентом. Порожньо — валюту договору обирають у договорі",
        visible_when(Condition::field_in(Self::F.kind, &[CounterpartyKind::Nonresident.code()]))
    )]
    pub currency: Option<Ref<super::declarative::Currency>>,
    /// ІПН платника ПДВ: at most 12 digits (Положення про реєстр платників ПДВ, наказ МФУ № 1130
    /// (unverified)). A wrong length gives a warning.
    #[field(
        label = "ІПН платника ПДВ",
        check(FieldCheck::Ipn),
        max_length(12),
        affects_posting
    )]
    pub ipn: Option<String>,
    #[field(
        label = "Платник ПДВ",
        derived(VAT_PAYER_BY_IPN, &["ipn", "vatPayerUntil"]),
        affects_posting,
        hint = "Зареєстрований платником ПДВ зараз. Дати реєстрації й анулювання задають статус на дату операції"
    )]
    pub vat_payer: bool,
    /// The VAT payer status is dated data (п. 183.9, ст. 184 ПКУ (unverified)): the documents
    /// read it on their date ([`counterparty_vat_payer_on`]).
    #[field(
        label = "Платник ПДВ з",
        hint = "Дата реєстрації платником ПДВ (запис у реєстрі платників ПДВ, п. 183.9 ПКУ). Порожньо — платник на будь-яку дату",
        visible_when(Condition::field_in(Self::F.vat_payer, &["true"]))
    )]
    pub vat_payer_from: Option<NaiveDate>,
    #[field(
        label = "Реєстрацію платника ПДВ анульовано з",
        hint = "Для колишнього платника ПДВ: до цієї дати операції з ним — з ПДВ, з цієї дати — без ПДВ (ст. 184 ПКУ)",
        visible_when(Condition::field_in(Self::F.vat_payer, &["", "false"]))
    )]
    pub vat_payer_until: Option<NaiveDate>,
    #[field(
        label = "Система оподаткування",
        default_value(json!("UNKNOWN")),
        hint = "Потрібна для контролю продажу ФОП групи 2 (пп. 2 п. 291.4 ПКУ)"
    )]
    pub tax_system: Option<CounterpartyTaxSystem>,
    /// П. 177.8 ПКУ: the tax agent does not withhold ПДФО from the income of a ФОП «якщо фізичною
    /// особою — підприємцем … надано копію документу, що підтверджує її державну реєстрацію». This
    /// is the ЄДР extract the ФОП provided.
    #[field(
        label = "Підтвердження державної реєстрації ФОП",
        hint = "Номер витягу з Єдиного державного реєстру (копія документа про державну реєстрацію ФОП). Без неї з доходу ФОП утримують ПДФО і військовий збір (п. 177.8 ПКУ)",
        visible_when(Condition::field_in(Self::F.kind, &[CounterpartyKind::Fop.code()]))
    )]
    pub fop_registry: Option<String>,
    #[field(
        label = "Дата витягу з ЄДР",
        hint = "Дата документа, що підтверджує державну реєстрацію ФОП: з неї доходи в 4ДФ (ознака 157) — без утримання податків",
        visible_when(Condition::field_in(Self::F.kind, &[CounterpartyKind::Fop.code()]))
    )]
    pub fop_registry_date: Option<NaiveDate>,
    #[field(
        label = "Фізична особа",
        hint = "Картка фізичної особи (для виконавців за ЦПХ, стягувачів аліментів)"
    )]
    pub person: Option<Ref<Person>>,
    #[field(
        label = "Номер філії платника ПДВ",
        hint = "Якщо податкові накладні отримує філія покупця"
    )]
    pub branch_code: Option<String>,
    #[field(label = "IBAN")]
    pub iban: Option<String>,
    /// The bank of the IBAN, printed as the payee's payment service provider (Інструкція НБУ № 163,
    /// п. 37; Положення НБУ № 216, п. 14 пп. 8: «найменування надавача платіжних послуг
    /// отримувача»). Blank means the bank identified by the МФО of a Ukrainian IBAN.
    #[field(
        label = "Банк",
        hint = "Назва банку, у якому відкрито рахунок. Порожньо — за МФО українського IBAN; для іноземного банку заповніть"
    )]
    pub bank_name: Option<String>,
    /// The SWIFT code of the account's bank, as required in a payment instruction in a foreign
    /// currency (Положення НБУ № 216, п. 14 пп. 8: «для банку — SWIFT-код/(BIC) або інший
    /// ідентифікатор банку отримувача»).
    #[field(
        label = "SWIFT (BIC) банку",
        hint = "Для платежів у валюті: 8 або 11 знаків (ISO 9362), наприклад COBADEFFXXX. Порожньо — SWIFT вписують на бланку вручну",
        semantic(FieldSemantic::Code),
        pattern(crate::accounting::cash::catalogs::SWIFT_PATTERN)
    )]
    pub swift: Option<Bic>,
    #[field(label = "Адреса")]
    pub address: Option<Address>,
    #[field(label = "Телефон")]
    pub phone: Option<String>,
    #[field(label = "Email")]
    pub email: Option<String>,
    #[field(label = "Ризиковий платник", default_value(json!(false)))]
    pub risky: bool,
    /// The language and details of the print forms made for this counterparty.
    #[field(
        label = "Мова документів",
        ctor = enumeration(crate::accounting::print_party::DOCUMENT_LANGUAGES),
        hint = "Мова рахунків, актів і актів звірки. Порожньо — для нерезидента «Українська + English», для інших «Українська». Первинний документ (акт, накладна) лише англійською друкується як додатковий примірник: обліку потрібен український текст (Положення № 88, п. 1.4)"
    )]
    pub document_language: Option<String>,
    #[field(
        label = "Найменування англійською",
        hint = "Для документів англійською. Порожньо — для нерезидента його найменування, для інших — латиницею (транслітерація)"
    )]
    pub name_en: Option<String>,
    #[field(
        label = "Адреса англійською",
        ctor = text,
        hint = "Порожньо — для нерезидента його адреса"
    )]
    pub address_en: Option<String>,
}

crate::typed_catalog!(CounterpartyKindMarker => CounterpartyData);

/// The rule of «Платник ПДВ»: a card with «ІПН платника ПДВ» and no annulment date is a VAT payer,
/// because registration in the register of VAT payers is what gives a payer its individual tax
/// number (п. 183.9, ст. 180 ПКУ (unverified)). Without an ІПН it is not a payer. The accountant
/// may change it (the dated status is «Платник ПДВ з»).
pub const VAT_PAYER_BY_IPN: &str = "counterparty.vatPayer";

/// Registers the derived-field rules of the counterparty card.
pub(super) fn register_rules(app: &mut crate::app::CoreBuilder<'_>) {
    app.derive_rule(
        VAT_PAYER_BY_IPN,
        crate::meta::derived::or_gone(
            |_ctx: &crate::ctx::ReadCtx<'_>, scope: &crate::meta::derived::DeriveScope<'_>| {
                let f = FIELDS;
                let ipn = scope.value(f.ipn).is_some();
                let annulled = scope.value(f.vat_payer_until).is_some();
                Ok(Some(serde_json::Value::Bool(ipn && !annulled)))
            },
        ),
    );
}

type F = <CounterpartyData as FieldSet>::Ids;
const FIELDS: F = <CounterpartyData as FieldSet>::F;

impl CounterpartyData {
    /// The card's ЄДРПОУ / РНОКПП by its kind: the ЄДРПОУ for a legal entity, the РНОКПП for a ФОП
    /// or an individual. `None` if it is blank or malformed, or if the counterparty is a
    /// nonresident (we have no format for a foreign tax number).
    pub fn code(&self) -> Option<EdrpouOrRnokpp> {
        let code = self.edrpou.as_deref()?;
        match self.kind {
            // saturate: a code that does not parse is not an ЄДРПОУ (the field check reports it)
            CounterpartyKind::Legal => Edrpou::parse(code).ok().map(EdrpouOrRnokpp::Edrpou),
            CounterpartyKind::Fop | CounterpartyKind::Person => {
                // saturate: a code that does not parse is not a РНОКПП (the field check reports it)
                Rnokpp::parse(code).ok().map(EdrpouOrRnokpp::Rnokpp)
            }
            CounterpartyKind::Nonresident => None,
        }
    }
}

/// The catalog type `counterparty`.
pub(super) struct CounterpartyCatalog;

impl CatalogType for CounterpartyCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = FIELDS;
        CatalogTypeMeta::of("counterparty", "Контрагент", "Контрагенти")
            .search_by(&[
                "code",
                "name",
                f.full_name.name(),
                f.edrpou.name(),
                f.ipn.name(),
                f.iban.name(),
            ])
            .hierarchical()
            .data_of::<CounterpartyData>()
            // Fields that decide the postings («Вид», «Країна реєстрації», «ІПН платника ПДВ»,
            // «Платник ПДВ»; `affects_posting`) are in the quick card by rule: without «Платник
            // ПДВ», a supplier created from a picker would silently become a non-payer and its rows
            // would go «Без ПДВ». Below are semantic groups of fields (`FieldMeta::facet`). A field
            // without a group belongs to the object itself, and the client decides how to lay out
            // the groups. The IBAN, its bank and the bank's SWIFT are «Розрахунки», since they are
            // a different kind of detail from taxes.
            .facet(
                "Податки",
                &[
                    f.ipn.name(),
                    f.vat_payer.name(),
                    f.vat_payer_from.name(),
                    f.vat_payer_until.name(),
                    f.tax_system.name(),
                    f.branch_code.name(),
                    f.risky.name(),
                ],
            )
            // The copy of the state registration document of a ФОП (п. 177.8 ПКУ).
            .facet(
                "Підстава",
                &[f.fop_registry.name(), f.fop_registry_date.name()],
            )
            .facet(
                "Розрахунки",
                &[
                    f.currency.name(),
                    f.iban.name(),
                    f.bank_name.name(),
                    f.swift.name(),
                ],
            )
            .facet(
                "Контакти",
                &[f.address.name(), f.phone.name(), f.email.name()],
            )
            .facet(
                "Документи англійською",
                &[
                    f.document_language.name(),
                    f.name_en.name(),
                    f.address_en.name(),
                ],
            )
    }

    fn fill(&self, r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = FIELDS;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let d = item.data_draft::<CounterpartyData>().value;
        if let Some(country) = &d.country {
            let upper = country.code().trim().to_uppercase();
            item.data.write(f.country, Code::new(upper));
        }
        // IBANs have one form: no spaces, capital letters (as `kernel::Iban` writes it).
        if let Some(iban) = &d.iban {
            let normalized: String = iban
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_uppercase();
            item.data.write(f.iban, normalized);
        }
        // A SWIFT code in capitals without spaces (ISO 9362, `kernel::Bic`).
        crate::accounting::cash::catalogs::write_bic(&mut item.data, f.swift)?;
        // A nonresident's address given in parts is in its country of registration, because a blank
        // country in the parts would read as Ukraine (`kernel::Address`). An old single-line
        // address has no parts and stays as typed; a malformed address is left for the card check
        // to report.
        if d.kind == Some(CounterpartyKind::Nonresident)
            && let Some(country) = super::country::counterparty_country(&item.data)?
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
            // check on save reports a malformed field
            && let Ok(Some(kernel::Address::Parts(mut parts))) = item.data.read(f.address)
            && parts.country.is_none()
            && let Ok(country) = kernel::Country::parse(&country)
        {
            parts.country = Some(country);
            item.data.write(f.address, kernel::Address::Parts(parts));
        }
        // The RNOKPP of a linked individual fills a blank code.
        if d.edrpou.is_none()
            && d.kind.is_some_and(CounterpartyKind::is_natural_person)
            && let Some(person) = d.person
            && let Some(p) = r.catalog_item_opt(&person.id())?
            && p.catalog_type == crate::accounting::people::PERSON
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
            // check on save reports a malformed field
            && let Some(code) = p.data_draft::<super::PersonData>().value.rnokpp
        {
            item.data.write(f.edrpou, code);
        }
        Ok(())
    }

    /// Warns about a nonresident without a country of registration (the form 9-ЗЕЗ and the customs
    /// declaration need it) or registered in Ukraine (804 is never a country of 9-ЗЕЗ: Роз'яснення,
    /// розд. II п. 4). It is a warning, not an error, because cards saved before the field existed
    /// are still valid.
    fn check(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        item: &CatalogItem,
        phase: Phase,
        out: &mut CardChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let kind = item.data_draft::<CounterpartyData>().value.kind;
        if item.is_group || kind != Some(CounterpartyKind::Nonresident) {
            return Ok(());
        }
        let field = FIELDS.country;
        match super::country::counterparty_country(&item.data)?.as_deref() {
            None => {
                out.notice(Notice::on(EngineRecordNotice::NonresidentCountryMissing, data_error(
                    field,
                    "Вкажіть країну реєстрації нерезидента: без неї операції з ним не потраплять у звіт № 9-ЗЕЗ «Експорт-імпорт послуг» (гр. В, Г)",
                )));
            }
            Some(UKRAINE) => {
                out.notice(Notice::on(EngineRecordNotice::NonresidentCountryUkraine, data_error(
                    field,
                    "Нерезидента зареєстровано в Україні? У звіті № 9-ЗЕЗ країна «Україна» (804) не допускається: перевірте країну реєстрації або вид контрагента",
                )));
            }
            Some(_) => {}
        }
        Ok(())
    }
}

/// Counterparty card invariants, checked on its data read as a draft (the platform runs them with
/// the generic card checks, leaving out the values those checks reject): the code by kind, the VAT
/// status, the tax system, the linked individual, the registration of a ФОП, the country and the
/// branch code.
impl CatalogInvariants for CounterpartyKindMarker {
    type Reading = CardDraft<CounterpartyKindMarker>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        if item.is_group {
            return Ok(());
        }
        let f = FIELDS;
        let d = &card.data;
        if let Some(code) = d.edrpou.as_deref() {
            // The format by the kind: the type parses it (`kernel::Edrpou`, `kernel::Rnokpp`).
            let problem = match d.kind {
                Some(CounterpartyKind::Legal) => Edrpou::parse(code)
                    .err()
                    .map(|_| "Код ЄДРПОУ юридичної особи має містити 8 цифр"),
                Some(CounterpartyKind::Fop | CounterpartyKind::Person) => Rnokpp::parse(code)
                    .err()
                    .map(|_| "РНОКПП фізичної особи має містити 10 цифр"),
                Some(CounterpartyKind::Nonresident) | None => None,
            };
            if let Some(message) = problem {
                errors.push(data_error(f.edrpou, message));
            } else {
                // The core reads its own table, read-only (`own_tables().core()`).
                let dup: Option<String> = rusqlite::OptionalExtension::optional(
                    ctx.own_tables()
                        .core()
                        // Looks up by the key of form A, with the same text as its index.
                        .prepare_cached(EDRPOU_DUPLICATE)?
                        .query_row(rusqlite::params![item.id, code], |r| r.get::<_, String>(0)),
                )?;
                if let Some(name) = dup {
                    errors.push(data_error(
                        f.edrpou,
                        format!("Контрагент з кодом {code} уже існує: «{name}»"),
                    ));
                }
            }
        }
        // `iban`: the platform's single IBAN policy applies (the field has the IBAN semantic)
        // saturate: a blank «Платник ПДВ» on the card means not a payer
        if (d.vat_payer.unwrap_or(false) || d.vat_payer_until.is_some()) && d.ipn.is_none() {
            errors.push(data_error(f.ipn, "Для платника ПДВ потрібно вказати ІПН"));
        }
        vat_status_errors(&item.data, errors);
        if matches!(
            d.kind,
            Some(CounterpartyKind::Legal | CounterpartyKind::Nonresident)
        ) && d
            .tax_system
            .is_some_and(CounterpartyTaxSystem::is_single_1_2)
        {
            errors.push(data_error(
                f.tax_system,
                "Єдиний податок 1 і 2 груп застосовують лише фізичні особи — підприємці \
                 (пп. 1, 2 п. 291.4 ПКУ)",
            ));
        }
        if !item.data.blank_at(f.person) && !d.kind.is_some_and(CounterpartyKind::is_natural_person)
        {
            errors.push(data_error(
                f.person,
                "Картку фізичної особи можна вказати лише для контрагента-фізичної особи або ФОП",
            ));
        }
        if d.kind != Some(CounterpartyKind::Fop) && !item.data.blank_at(f.fop_registry_date) {
            errors.push(data_error(
                f.fop_registry_date,
                "Підтвердження державної реєстрації вказують лише для контрагента-ФОП (п. 177.8 ПКУ)",
            ));
        }
        if let Some(country) = &d.country
            && ctx
                .catalog_by_code(super::country::COUNTRY_CATALOG, country.code())?
                .is_none()
        {
            let country = country.code();
            errors.push(data_error(
                f.country,
                format!(
                    "Вкажіть код країни з двох латинських літер за Переліком кодів країн світу (ПК КС, ISO 3166-1), наприклад TR, PL, DE: коду «{country}» у переліку немає"
                ),
            ));
        }
        branch_code_errors(item, errors);
        Ok(())
    }
}

/// `counterparty.country`: the country of registration of a nonresident, the alpha-2 code of
/// ISO 3166-1.
pub const COUNTRY: &str = FIELDS.country.name();

/// `counterparty.fopRegistry`: the number of the ЄДР extract, that is, the copy of the state
/// registration document the ФОП provided (п. 177.8 ПКУ).
pub const FOP_REGISTRY: &str = FIELDS.fop_registry.name();
/// `counterparty.fopRegistryDate`: the date of that document.
pub const FOP_REGISTRY_DATE: &str = FIELDS.fop_registry_date.name();

/// Whether a ФОП had confirmed his state registration by `date`: the date of the extract is given
/// and not later than `date`. The tax agent then withholds neither ПДФО nor the military levy from
/// his income (п. 177.8 ПКУ).
pub fn fop_registration_confirmed(data: &Row, date: NaiveDate) -> Result<bool> {
    Ok(data
        .read(FIELDS.fop_registry_date)?
        .is_some_and(|d| d <= date))
}

/// `counterparty.vatPayer`: registered as a VAT payer now.
pub const VAT_PAYER: &str = FIELDS.vat_payer.name();
/// `counterparty.vatPayerFrom`: the date of registration as a VAT payer (п. 183.9 ПКУ: a person is
/// a payer from the date of the entry in the register (unverified)). Blank means a payer on any
/// date.
pub const VAT_PAYER_FROM: &str = FIELDS.vat_payer_from.name();
/// `counterparty.vatPayerUntil`: the date from which the registration is annulled (ст. 184 ПКУ: the
/// registration is valid until the date of its annulment (unverified)), for a counterparty that is
/// not a payer now. On that day itself it is already not a payer.
pub const VAT_PAYER_UNTIL: &str = FIELDS.vat_payer_until.name();

/// A date from the draft, as the card checks judge it. A malformed one counts as missing here,
/// because the field check rejects it (the documents read the stored card strictly,
/// [`counterparty_vat_payer_on`]).
fn date_of(data: &Row, field: crate::typed::FieldId<NaiveDate, impl Sized>) -> Option<NaiveDate> {
    // saturate(input): a damaged field of the draft is blank here (the form shows it, and the field
    // check rejects it)
    data.read(field).ok().flatten()
}

/// Whether the card `data` of a counterparty is a nonresident (`kind = NONRESIDENT`); a damaged
/// kind is an error naming the field, not «резидент».
pub fn nonresident_card(data: &Row) -> Result<bool> {
    Ok(data.read(FIELDS.kind)? == Some(CounterpartyKind::Nonresident))
}

/// Whether a counterparty (its card data) is a Ukrainian VAT payer on `date`. Every module uses
/// this one rule for a counterparty's status (the tax credit, «Без ПДВ» on a purchase or a payment,
/// the reason type of a tax invoice, print):
///
/// * a nonresident (`kind = NONRESIDENT`) is never a payer, whatever the flag says: it is not
///   registered under ст. 180–183 ПКУ and draws up no tax invoices (п. 201.1 ПКУ);
/// * a payer now (`vatPayer`) is a payer from the date of its registration (`vatPayerFrom`; blank
///   means any date; п. 183.9 ПКУ (unverified));
/// * one that is not a payer now was a payer only before the date of the annulment
///   (`vatPayerUntil`) and, when the registration date is given, on or after it (ст. 184 ПКУ
///   (unverified)).
///
/// If any of these four fields is damaged, the result is an error naming its label, not «не
/// платник»: a damaged flag read as «ні» would silently drop the tax credit or print «не є
/// платником ПДВ».
pub fn counterparty_vat_payer_on(data: &Row, date: NaiveDate) -> Result<bool> {
    let f = FIELDS;
    if data.read(f.kind)? == Some(CounterpartyKind::Nonresident) {
        return Ok(false);
    }
    let from_ok = data.read(f.vat_payer_from)?.is_none_or(|from| from <= date);
    if data.read_or_default(f.vat_payer)? {
        return Ok(from_ok);
    }
    Ok(from_ok && data.read(f.vat_payer_until)?.is_some_and(|u| date < u))
}

/// Checks of the dated VAT status: an annulment date only for a counterparty that is not a payer
/// now, and later than the registration date.
fn vat_status_errors(data: &Row, errors: &mut Vec<FieldError>) {
    let f = FIELDS;
    let from = date_of(data, f.vat_payer_from);
    let until = date_of(data, f.vat_payer_until);
    // saturate(input): a damaged «Платник ПДВ» of the draft is not a payer here (the check of the field
    // refuses it)
    if data.read(f.vat_payer).ok().flatten().unwrap_or(false) && until.is_some() {
        errors.push(data_error(
            f.vat_payer_until,
            "Дату анулювання реєстрації вказують лише для контрагента, який зараз не є платником ПДВ: зніміть позначку «Платник ПДВ» або очистіть дату анулювання",
        ));
    }
    if let (Some(from), Some(u)) = (from, until)
        && u <= from
    {
        errors.push(data_error(
            f.vat_payer_until,
            format!(
                "Дата анулювання реєстрації платника ПДВ ({}) має бути пізнішою за дату реєстрації ({})",
                kernel::format_date_ua(u),
                kernel::format_date_ua(from)
            ),
        ));
    }
}

/// Finds another counterparty with the same code: the query of the key
/// [`crate::platform::storage::tables::COUNTERPARTY_EDRPOU`], served by its index.
const EDRPOU_DUPLICATE: &str = crate::__const_concat!(
    "SELECT name FROM pri_core_catalog_items WHERE id <> ?1 AND ",
    crate::platform::storage::tables::COUNTERPARTY_EDRPOU.condition,
    " AND ",
    crate::platform::storage::tables::COUNTERPARTY_EDRPOU.expr,
    " = ?2"
);

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// A card of the given kind with the «Платник ПДВ» flag and the dates of its registration and
    /// annulment.
    fn card(
        kind: Option<CounterpartyKind>,
        payer: Option<bool>,
        from: Option<NaiveDate>,
        until: Option<NaiveDate>,
    ) -> Row {
        let f = FIELDS;
        let mut row = Row::new();
        row.write_opt(f.kind, kind);
        if let Some(payer) = payer {
            row.write_explicit(f.vat_payer, payer);
        }
        row.write_opt(f.vat_payer_from, from);
        row.write_opt(f.vat_payer_until, until);
        row
    }

    #[test]
    fn vat_payer_on_a_date() {
        use crate::accounting::testing::StoredFields;
        use CounterpartyKind::{Fop, Legal, Nonresident};
        let f = FIELDS;
        let always = card(Some(Legal), Some(true), None, None);
        assert!(counterparty_vat_payer_on(&always, d(2020, 1, 1)).unwrap());
        let never = card(Some(Legal), Some(false), None, None);
        assert!(!counterparty_vat_payer_on(&never, d(2026, 10, 20)).unwrap());
        // Registered from 15.10.2026: not a payer on 10.10, a payer on 15.10 and later.
        let from = card(Some(Legal), Some(true), Some(d(2026, 10, 15)), None);
        assert!(!counterparty_vat_payer_on(&from, d(2026, 10, 10)).unwrap());
        assert!(counterparty_vat_payer_on(&from, d(2026, 10, 15)).unwrap());
        assert!(counterparty_vat_payer_on(&from, d(2026, 10, 20)).unwrap());
        // Annulled from 01.09.2026: a payer on 31.08, not on 01.09.
        let annulled = card(Some(Fop), Some(false), None, Some(d(2026, 9, 1)));
        assert!(counterparty_vat_payer_on(&annulled, d(2026, 8, 31)).unwrap());
        assert!(!counterparty_vat_payer_on(&annulled, d(2026, 9, 1)).unwrap());
        let both = card(None, Some(false), Some(d(2025, 1, 1)), Some(d(2026, 9, 1)));
        assert!(!counterparty_vat_payer_on(&both, d(2024, 12, 31)).unwrap());
        assert!(counterparty_vat_payer_on(&both, d(2025, 6, 1)).unwrap());
        // A nonresident is never a Ukrainian VAT payer (п. 201.1 ПКУ).
        let nonresident = card(Some(Nonresident), Some(true), None, None);
        assert!(!counterparty_vat_payer_on(&nonresident, d(2026, 1, 1)).unwrap());
        // A damaged flag or date on a stored card must give an error naming the field, not «не
        // платник».
        let payer = || card(Some(Legal), Some(true), None, None);
        let mut text_mark = payer();
        text_mark.store(f.vat_payer, json!("зламано"));
        let mut object_mark = payer();
        object_mark.store(f.vat_payer, serde_json::Value::Object(Row::new()));
        let mut short_date = payer();
        short_date.store(f.vat_payer_from, json!("15.10"));
        let mut listed_kind = payer();
        listed_kind.store(f.kind, json!(["LEGAL"]));
        for (bad, label) in [
            (text_mark, "Платник ПДВ"),
            (object_mark, "Платник ПДВ"),
            (short_date, "Платник ПДВ з"),
            (listed_kind, "Вид"),
        ] {
            let e = counterparty_vat_payer_on(&bad, d(2026, 10, 20)).unwrap_err();
            assert!(e.to_string().contains(&format!("«{label}»")), "{e}");
        }
        // A blank flag means not a payer.
        assert!(
            !counterparty_vat_payer_on(&card(Some(Legal), None, None, None), d(2026, 1, 1))
                .unwrap()
        );
    }

    #[test]
    fn dated_status_checks() {
        let mut errors = Vec::new();
        vat_status_errors(
            &card(None, Some(true), None, Some(d(2026, 9, 1))),
            &mut errors,
        );
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].field, "data.vatPayerUntil");
        errors.clear();
        vat_status_errors(
            &card(None, Some(false), Some(d(2026, 9, 1)), Some(d(2026, 9, 1))),
            &mut errors,
        );
        assert_eq!(errors.len(), 1);
        assert!(
            errors[0].message.contains("має бути пізнішою"),
            "{}",
            errors[0].message
        );
        errors.clear();
        vat_status_errors(
            &card(None, Some(false), Some(d(2025, 1, 1)), Some(d(2026, 9, 1))),
            &mut errors,
        );
        assert!(errors.is_empty());
    }

    #[test]
    fn the_code_is_parsed_by_the_kind() {
        let f = FIELDS;
        let card = |kind: CounterpartyKind, code: &str| {
            let mut row = Row::new();
            row.write(f.kind, kind);
            row.write(f.edrpou, code.to_string());
            CounterpartyData::read(&row).unwrap()
        };
        assert!(matches!(
            card(CounterpartyKind::Legal, "30000016").code(),
            Some(EdrpouOrRnokpp::Edrpou(_))
        ));
        assert!(matches!(
            card(CounterpartyKind::Fop, "3000000318").code(),
            Some(EdrpouOrRnokpp::Rnokpp(_))
        ));
        assert_eq!(card(CounterpartyKind::Legal, "3000000318").code(), None);
        assert_eq!(card(CounterpartyKind::Nonresident, "DE811").code(), None);
    }

    /// A card «ТОВ «Альфа»» of the catalog with the stored `kind` (a damaged one too), or none.
    fn item(catalog: &str, kind: Option<serde_json::Value>) -> CatalogItem {
        use crate::accounting::testing::StoredFields;
        let mut item = CatalogItem::new(catalog, "ТОВ «Альфа»");
        if let Some(kind) = kind {
            item.data.store(FIELDS.kind, kind);
        }
        item
    }

    #[test]
    fn the_kind_of_a_card_is_read_strictly() {
        let cp = |kind: &str| item("counterparty", Some(json!(kind)));
        assert_eq!(
            CounterpartyKind::of(&cp("NONRESIDENT")).unwrap(),
            Some(CounterpartyKind::Nonresident)
        );
        assert!(CounterpartyKind::nonresident(&cp("NONRESIDENT")).unwrap());
        for resident in ["LEGAL", "FOP", "PERSON"] {
            assert!(!CounterpartyKind::nonresident(&cp(resident)).unwrap());
        }
        // A blank kind is no kind, and not a nonresident.
        assert_eq!(
            CounterpartyKind::of(&item("counterparty", None)).unwrap(),
            None
        );
        assert!(!CounterpartyKind::nonresident(&item("counterparty", None)).unwrap());
        // A card from another catalog has no counterparty kind, whatever its `kind` says.
        let employee = item("employee", Some(json!("NONRESIDENT")));
        assert_eq!(CounterpartyKind::of(&employee).unwrap(), None);
        let goods = item("item", Some(json!("GOODS")));
        assert!(!CounterpartyKind::nonresident(&goods).unwrap());
        // An unknown stored code is an error naming the card, not a silent resident.
        let err = CounterpartyKind::nonresident(&cp("ALIEN")).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("Картка контрагента «ТОВ «Альфа»»"), "{text}");
        assert!(text.contains("ALIEN"), "{text}");
    }

    #[test]
    fn only_a_nonresident_is_a_nonresident() {
        assert!(CounterpartyKind::Nonresident.is_nonresident());
        assert!(!CounterpartyKind::Legal.is_nonresident());
        assert!(!CounterpartyKind::Fop.is_nonresident());
        assert!(!CounterpartyKind::Person.is_nonresident());
    }
}
