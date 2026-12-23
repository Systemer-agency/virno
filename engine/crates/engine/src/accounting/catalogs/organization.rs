//! `organization`: the organization with its kind, tax system, profile and details, and its kinds
//! of economic activity: the `activities` table of `kved` classifier classes (ДК 009:2010), one of
//! them the main one. The card's «КВЕД» and «Вид економічної діяльності» (`kved`, `kvedName`) are
//! derived from the main row, and the headers of the statements and of the ДПС XML read them.

use chrono::NaiveDate;
use kernel::{Address, Edrpou, IpnVat, Katottg, PostalCode, Rnokpp};
use serde::Serialize;
use serde_json::{Value, json};

use super::checks::{
    branch_code_errors, data_error, data_rows, digits, digits_n, email_ok, phone_ok,
};
use super::kved::{KVED, kved_in_force, kved_validity};
use super::names::official_name_ok;
use super::tax_office::TaxOfficeCatalog;
use crate::accounting::tax_profile::{
    ProfileDraft, ProfileField, ProfileNorms, ProfileRules, TaxSystem,
};
use crate::catalog::{CardChecks, CatalogItem, CatalogType, Phase};
use crate::error::{FieldError, Result};
use crate::fields::Row;
use crate::kinds::{Kved, Organization};
use crate::meta::sections::Visibility;
use crate::meta::{CatalogTypeMeta, FieldCheck, FieldSemantic, TableMeta};
use crate::notice::{EngineNotice, EngineRecordNotice, Notice};
use crate::posting::PostingReads;
use crate::typed::{
    CardDraft, CatalogFields, CatalogInvariants, DocFields, FieldEnum, FieldSet, Ref, TypedRow,
};

/// An organization's tax system (`organization.taxSystem`). For a single tax payer the source of
/// truth is the `fop.tax_status` register, and this field mirrors its state «today».
///
/// The program does not support the 4th group (agricultural producers, пп. 4 п. 291.4 ПКУ) as an
/// organization's system: it has no status document, no rates and no return for it. A counterparty
/// can have it (`CounterpartyTaxSystem::Single4`), because what the supplier is matters for the
/// buyer's books.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrgTaxSystem {
    #[value(code = "GENERAL", label = "Загальна")]
    General,
    #[value(code = "SINGLE_1", label = "Єдиний податок, група 1")]
    Single1,
    #[value(code = "SINGLE_2", label = "Єдиний податок, група 2")]
    Single2,
    #[value(code = "SINGLE_3", label = "Єдиний податок, група 3")]
    Single3,
}

impl OrgTaxSystem {
    /// The tax profile's system ([`TaxSystem`]).
    pub fn tax_system(self) -> TaxSystem {
        match self {
            OrgTaxSystem::General => TaxSystem::General,
            OrgTaxSystem::Single1 => TaxSystem::SingleTax { group: 1 },
            OrgTaxSystem::Single2 => TaxSystem::SingleTax { group: 2 },
            OrgTaxSystem::Single3 => TaxSystem::SingleTax { group: 3 },
        }
    }

    /// The single tax of the 1st or 2nd group: a ФОП only (пп. 1, 2 п. 291.4 ПКУ), not a VAT
    /// payer (пп. 297.1.3 ПКУ (unverified)).
    pub fn is_single_1_2(self) -> bool {
        match self {
            OrgTaxSystem::Single1 | OrgTaxSystem::Single2 => true,
            OrgTaxSystem::General | OrgTaxSystem::Single3 => false,
        }
    }
}

/// Tax systems of an organization (`organization.taxSystem`): the values of [`OrgTaxSystem`].
pub const ORG_TAX_SYSTEMS: &[(&str, &str)] = OrgTaxSystem::OPTIONS;

/// Kinds of ESV payer (ознака платника ЄСВ, J0500111 `R081G3`…`R085G3`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EsvPayerKind {
    #[value(code = "EMPLOYER", label = "Роботодавець")]
    Employer,
    #[value(code = "BUDGET", label = "Бюджетна установа")]
    Budget,
    #[value(
        code = "UTOG_UTOS",
        label = "Підприємство УТОГ або УТОС (ч. 13 ст. 8 Закону № 2464-VI)"
    )]
    UtogUtos,
    #[value(
        code = "DISABLED_NGO",
        label = "Підприємство громадської організації осіб з інвалідністю"
    )]
    DisabledNgo,
    // «Резидент Дія Сіті» is not a value of this field: a resident's ЄСВ payer kind (J0500111 рядок
    // 085) follows from the `diia_city_status` status (one fact, one source).
}

/// Kinds of ESV payer: the values of [`EsvPayerKind`].
pub const ESV_PAYER_KINDS: &[(&str, &str)] = EsvPayerKind::OPTIONS;

/// Categories of enterprises (Закон № 996-XIV, ч. 2 ст. 2).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EnterpriseCategory {
    #[value(code = "MICRO", label = "Мікропідприємство")]
    Micro,
    #[value(code = "SMALL", label = "Мале підприємство")]
    Small,
    #[value(code = "MEDIUM", label = "Середнє підприємство")]
    Medium,
    #[value(code = "LARGE", label = "Велике підприємство")]
    Large,
}

/// The set of the financial statements (НП(С)БО 25 і 1; ст. 11 Закону № 996-XIV).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReportingFramework {
    #[value(code = "MICRO", label = "Мікро: форми № 1-мс, № 2-мс")]
    Micro,
    #[value(code = "SMALL", label = "Мале: форми № 1-м, № 2-м")]
    Small,
    #[value(code = "FULL", label = "Повна: форми № 1–5")]
    Full,
}

impl ReportingFramework {
    /// Закон № 996-XIV, ст. 11: середні та великі підприємства складають повну звітність; мале і
    /// мікро можуть обрати повнішу форму, але не простішу. Without a category, any set is allowed.
    pub fn allowed_for(self, category: Option<EnterpriseCategory>) -> bool {
        match category {
            Some(EnterpriseCategory::Micro) | None => true,
            Some(EnterpriseCategory::Small) => match self {
                ReportingFramework::Small | ReportingFramework::Full => true,
                ReportingFramework::Micro => false,
            },
            Some(EnterpriseCategory::Medium | EnterpriseCategory::Large) => {
                self == ReportingFramework::Full
            }
        }
    }
}

/// The card of an organization (`organization.data`; its kinds of activity are [`ActivityRow`]).
/// Codes are stored as entered and parsed by the rules of their types when the card is saved
/// ([`kernel::Edrpou`], [`kernel::Rnokpp`], [`kernel::IpnVat`], [`kernel::PostalCode`],
/// [`kernel::Katottg`]); the typed accessors return them parsed.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
// Every field declares whether the month closing reads it. The `closing_input` fields (the closing
// fingerprint reads only these, `accounting::closing::fingerprint::ClosingInputs`) are the kind,
// the tax system and VAT status (the fallback for the dated history, `tax_profile::status`), the
// category and the set of statements (the deferred tax, the vacation reserve), the start of
// accounting, and the flags that the payroll and production steps read. The code (ЄДРПОУ / РНОКПП)
// is `posting_input`, because a posting finds the entrepreneur of a ФОП by it. The details for
// forms and printing, the registry codes, ІПН, the English names, the number of employees and the
// flags only the screen reads are `protected`; the mirrors of the activities table are `technical`.
#[fields(classified)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the yes/no answers of the card of an organization (a VAT payer, has stock, production, retail, employees, currency, assets): independent fields of the stored card, each a checkbox of the form and a key of the profile, read by name — not a state"
)]
pub struct OrganizationData {
    #[field(
        closing_input,
        label = "Вид суб'єкта",
        hint = "Якщо не вибрано: 10-значний код — ФОП, інакше — юридична особа",
        derived(ORG_KIND_BY_CODE, &["edrpou"])
    )]
    pub kind: OrgKind,
    #[field(protected, label = "Повне найменування")]
    pub full_name: Option<String>,
    /// ЄДРПОУ: 8 digits (Положення про ЄДРПОУ, постанова КМУ № 118 від 22.01.1996 (unverified)).
    /// РНОКПП: 10 digits (п. 70.2 ПКУ; наказ МФУ № 822 (unverified)). The type's rules give a
    /// message specific to the kind of organization.
    ///
    /// `posting_input`: the code of a ФОП is the entrepreneur's РНОКПП (п. 70.12 ПКУ (unverified)).
    /// The posting of a document whose person may be the entrepreneur himself finds him by it
    /// (`people::entrepreneur_person`: the person who checked the military registration) and
    /// rejects another person, so changing the code changes what posting decides. A full repost of
    /// the demo database of a ФОП proves this (golden `card_classes`).
    #[field(
        posting_input,
        label = "Код ЄДРПОУ / РНОКПП",
        hint = "Юридична особа — 8 цифр (ЄДРПОУ), ФОП — 10 цифр (РНОКПП)",
        // A ФОП has no ЄДРПОУ (Положення про ЄДРПОУ п. 2; ПКУ п. 70.12): the card and the wizard
        // say the code of the kind.
        meta = |f: crate::meta::FieldMeta| f
            .worded(Visibility::fop(), Some("РНОКПП"), Some("10 цифр"))
            .worded(Visibility::legal_entity(), Some("Код ЄДРПОУ"), Some("8 цифр")),
        check(FieldCheck::EdrpouOrRnokpp),
        max_length(10),
        pattern(r"^(\d{8}|\d{10})$"),
        summary
    )]
    pub edrpou: String,
    /// ІПН платника ПДВ: 12 digits of a legal entity, the 10-digit РНОКПП of a ФОП (Положення
    /// про реєстр платників ПДВ, наказ МФУ № 1130 (unverified)).
    #[field(
        protected,
        label = "ІПН платника ПДВ",
        hint = "Юридична особа — 12 цифр, ФОП — 10 цифр (збігається з РНОКПП)",
        meta = |f: crate::meta::FieldMeta| f
            .worded(Visibility::fop(), None, Some("10 цифр (збігається з РНОКПП)"))
            .worded(Visibility::legal_entity(), None, Some("12 цифр")),
        check(FieldCheck::Ipn),
        max_length(12),
        pattern(r"^(\d{10}|\d{12})$")
    )]
    pub ipn: Option<String>,
    #[field(closing_input, label = "Платник ПДВ", default_value(json!(false)))]
    pub vat_payer: bool,
    #[field(
        closing_input,
        label = "Система оподаткування",
        default_value(json!("GENERAL")),
        hint = "Стан на сьогодні; для платника ЄП історію веде документ «Податковий статус»"
    )]
    pub tax_system: OrgTaxSystem,
    #[field(protected, label = "Контролюючий орган (ДПІ)")]
    pub tax_office: Option<Ref<TaxOfficeCatalog>>,
    /// A ФОП has no «місцезнаходження»: his tax address is the place of residence (ПКУ п. 45.2).
    #[field(
        protected,
        label = "Адреса",
        meta = |f: crate::meta::FieldMeta| f
            .worded(Visibility::fop(), Some("Податкова адреса (місце проживання)"), None)
            .worded(Visibility::legal_entity(), Some("Місцезнаходження"), None)
    )]
    pub address: Option<Address>,
    #[field(
        protected,
        label = "Поштовий індекс",
        hint = "5 цифр",
        semantic(FieldSemantic::Code),
        pattern(r"^\d{5}$")
    )]
    pub zip: Option<String>,
    #[field(protected, label = "Телефон")]
    pub phone: Option<String>,
    #[field(protected, label = "Електронна пошта")]
    pub email: Option<String>,
    #[field(protected, label = "Керівник (прізвище, ім'я, по батькові)")]
    pub director: Option<String>,
    #[field(
        protected,
        label = "Керівник для підпису",
        hint = "Формат «Власне ім'я ПРІЗВИЩЕ», наприклад «Олег БОНДАРЕНКО»",
        derived(SIGNATURE_NAME, &["director"]),
        // an entrepreneur signs himself
        meta = |f: crate::meta::FieldMeta| f.worded(Visibility::fop(), Some("ПІБ підприємця для підпису"), None)
    )]
    pub director_name: Option<String>,
    #[field(
        protected,
        label = "РНОКПП керівника",
        check(FieldCheck::Rnokpp),
        max_length(10),
        pattern(r"^\d{10}$")
    )]
    pub director_rnokpp: Option<String>,
    #[field(protected, label = "Головний бухгалтер (прізвище, ім'я, по батькові)")]
    pub accountant: Option<String>,
    #[field(
        protected,
        label = "Головний бухгалтер для підпису",
        hint = "Формат «Власне ім'я ПРІЗВИЩЕ»",
        derived(SIGNATURE_NAME, &["accountant"])
    )]
    pub accountant_name: Option<String>,
    #[field(
        protected,
        label = "РНОКПП головного бухгалтера",
        check(FieldCheck::Rnokpp),
        max_length(10),
        pattern(r"^\d{10}$")
    )]
    pub accountant_rnokpp: Option<String>,
    /// Codes for the headers of the financial statements (НП(С)БО 25, forms № 1-м, № 2-м), the
    /// payroll report (р. 032, 4ДФ) and Держстат. Use the lowest level: the settlement, and for
    /// Київ and Кривий Ріг the city district. The payroll report requires it (ЗІР № 44733) and
    /// Держстат requires the district of Київ, so a code of the whole city of Київ suits neither.
    #[field(
        protected,
        label = "Код за КАТОТТГ",
        hint = "UA і 17 цифр: населений пункт, для Києва й Кривого Рогу — район міста, напр. UA80000000000719633 (Подільський р-н Києва)",
        semantic(FieldSemantic::Code),
        // The format is that of the code type (`kernel::Katottg`), whose message appears when the
        // card is saved.
        xml_tag = "HKATOTTG"
    )]
    pub katottg: Option<Katottg>,
    #[field(
        protected,
        label = "Код за КОАТУУ (застарілий)",
        hint = KOATUU_HINT,
        semantic(FieldSemantic::Code),
        pattern(r"^\d{9,10}$")
    )]
    pub koatuu: Option<String>,
    #[field(protected, label = "Територія (населений пункт, громада)")]
    pub territory: Option<String>,
    #[field(
        protected,
        label = "Код за КОПФГ",
        hint = "3 цифри, наприклад 240",
        semantic(FieldSemantic::Code),
        pattern(r"^\d{3}$")
    )]
    pub kopfg: Option<String>,
    #[field(protected, label = "Організаційно-правова форма господарювання")]
    pub legal_form: Option<String>,
    /// Derived from the main row of «Види діяльності» (for an API caller that gives only the code,
    /// `before_save` creates the row from it).
    #[field(
        technical,
        label = "Код за КВЕД (основний)",
        read_only,
        computed,
        hint = "Заповнюється з основного рядка таблиці «Види діяльності», щойно його обрано",
        semantic(FieldSemantic::Code)
    )]
    pub kved: Option<String>,
    #[field(
        technical,
        label = "Вид економічної діяльності (основний)",
        read_only,
        computed,
        hint = "Заповнюється назвою класу КВЕД з основного рядка таблиці «Види діяльності», щойно його обрано"
    )]
    pub kved_name: Option<String>,
    // A header detail of the annual statements (НП(С)БО 1, додаток 1, примітка 2, as ordered by the
    // statistics body: Інструкція № 286 п. 3.1). The category of the enterprise takes the number
    // from the personnel records when there are any.
    #[field(
        protected,
        label = "Середня кількість працівників",
        hint = "За рік: штатні + зовнішні сумісники + працюючі за цивільно-правовими договорами (Інструкція № 286, п. 3.1). Друкується в шапці балансу; якщо ведеться кадровий облік, категорію підприємства визначає число з кадрових даних, а баланс попереджає про розбіжність"
    )]
    pub employees: Option<i64>,
    #[field(
        protected,
        label = "Номер філії платника ПДВ",
        hint = "Лише для філії, що складає податкові накладні від імені платника"
    )]
    pub branch_code: Option<String>,
    #[field(
        closing_input,
        label = "Категорія підприємства (ручне визначення)",
        hint = "Порожньо — категорія розраховується за показниками попереднього року"
    )]
    pub enterprise_category: Option<EnterpriseCategory>,
    #[field(closing_input, label = "Склад фінансової звітності")]
    pub reporting_framework: Option<ReportingFramework>,
    #[field(protected, label = "Ознака платника ЄСВ", default_value(json!("EMPLOYER")))]
    pub esv_payer_kind: Option<EsvPayerKind>,
    #[field(
        closing_input,
        label = "Дата початку обліку",
        hint = "Перше число місяця; залишки вводяться останнім днем попереднього місяця"
    )]
    pub accounting_start_date: Option<NaiveDate>,
    /// The legal entity's state registration date (ЄДР). A legal entity is «новостворена» in the
    /// year it is registered: пп. 140.5.17 абз. 2 and пп. 135.2.1.15 абз. 2 ПКУ measure its
    /// purchases from (payments to) the payers of the single tax against the expenses of the
    /// current year, not of the previous one.
    #[field(
        closing_input,
        label = "Дата державної реєстрації",
        hint = "Дата запису в ЄДР. Для резидента Дія Сіті, зареєстрованого в поточному році, межу 20 % для придбань у платників єдиного податку програма рахує від витрат поточного року (пп. 140.5.17, пп. 135.2.1.15 ПКУ)"
    )]
    pub state_registration_date: Option<NaiveDate>,
    /// Details for the forms printed in English (an invoice, an act, a reconciliation act for a
    /// nonresident or an auditor).
    #[field(
        protected,
        label = "Найменування англійською",
        hint = "Повне найменування для документів англійською, наприклад «Pryklad Soft LLC». Порожньо — повне найменування латиницею (транслітерація)"
    )]
    pub name_en: Option<String>,
    #[field(
        protected,
        label = "Адреса англійською",
        ctor = text,
        hint = "Наприклад «21 Prykladna St., office 5, Kyiv, 01001, Ukraine»"
    )]
    pub address_en: Option<String>,
    #[field(
        protected,
        label = "Керівник для підпису латиницею",
        hint = "Наприклад «Oleh BONDARENKO». Порожньо — транслітерація за постановою КМУ від 27.01.2010 № 55"
    )]
    pub director_name_en: Option<String>,
    #[field(
        protected,
        label = "Головний бухгалтер для підпису латиницею",
        hint = "Порожньо — транслітерація за постановою КМУ від 27.01.2010 № 55"
    )]
    pub accountant_name_en: Option<String>,
    /// The profile flags ([`ORG_PROFILE_FLAGS`]).
    #[field(protected, label = "Є запаси і товари", default_value(json!(true)))]
    pub has_inventory: bool,
    #[field(closing_input, label = "Є власне виробництво", default_value(json!(false)))]
    pub has_production: bool,
    #[field(protected, label = "Є роздрібна торгівля", default_value(json!(false)))]
    pub has_retail: bool,
    /// Derived from the organization's kind ([`profile_flag_default`]): off for a ФОП until it says
    /// so.
    #[field(
        closing_input,
        label = "Є наймані працівники",
        derived(ORG_FLAG_BY_KIND, &["kind"])
    )]
    pub has_employees: bool,
    #[field(protected, label = "Є операції в іноземній валюті", default_value(json!(false)))]
    pub has_foreign_currency: bool,
    /// Derived from the organization's kind ([`profile_flag_default`]).
    #[field(
        protected,
        label = "Є основні засоби і НМА",
        derived(ORG_FLAG_BY_KIND, &["kind"])
    )]
    pub has_fixed_assets: bool,
    /// «Транспорт і ПММ»: a separate flag, not «є запаси». It has no default value: a card written
    /// without it (a database created before the flag, a call of the API) keeps the transport the
    /// modules offered it (`tax_profile::profile::PROFILE_DEFAULTS`). The card form and the wizard
    /// write it.
    #[field(protected, label = "Є транспорт")]
    pub has_transport: Option<bool>,
    /// «Комісія і переробка» (only in the card, not in the wizard); no default value, as
    /// [`Self::has_transport`].
    #[field(protected, label = "Є комісія або давальницька сировина")]
    pub has_consignment: Option<bool>,
}

/// A kind of economic activity of an organization (`organization.activities`): a class of the
/// `kved` classifier (ДК 009:2010). One of them is the main one.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ActivityRow {
    #[field(label = "Вид діяльності (КВЕД)")]
    pub kved: Ref<Kved>,
    #[field(
        label = "Основний",
        default_value(json!(false)),
        exclusive,
        hint = "Один вид діяльності організації — основний (ЄДР): позначка в рядку знімає її з інших"
    )]
    pub main: bool,
}

/// The profile flags of an organization with their defaults for a new one, for a legal entity and
/// for a ФОП (declared once; a ФОП has no staff and no fixed assets until it says so). A flag with
/// the same default for both has it in the card metadata; the others are filled by kind
/// ([`profile_flag_default`]).
pub const ORG_PROFILE_FLAGS: &[(&str, &str, bool, bool)] = &[
    (FIELDS.has_inventory.name(), "Є запаси і товари", true, true),
    (
        FIELDS.has_production.name(),
        "Є власне виробництво",
        false,
        false,
    ),
    (
        FIELDS.has_retail.name(),
        "Є роздрібна торгівля",
        false,
        false,
    ),
    (
        FIELDS.has_employees.name(),
        "Є наймані працівники",
        true,
        false,
    ),
    (
        FIELDS.has_foreign_currency.name(),
        "Є операції в іноземній валюті",
        false,
        false,
    ),
    (
        FIELDS.has_fixed_assets.name(),
        "Є основні засоби і НМА",
        true,
        false,
    ),
    // «Є транспорт» and «Є комісія або давальницька сировина» have no default value of the
    // field: a card without them keeps the modules (`tax_profile::profile::PROFILE_DEFAULTS`)
];

/// The default of a profile flag for a new organization of the given kind ([`ORG_PROFILE_FLAGS`];
/// `None` if it is not a profile flag).
pub fn profile_flag_default(kind: OrgKind, flag: &str) -> Option<bool> {
    ORG_PROFILE_FLAGS
        .iter()
        .find(|(name, ..)| *name == flag)
        .map(|(_, _, legal, fop)| match kind {
            OrgKind::Legal => *legal,
            OrgKind::Fop => *fop,
        })
}

/// Kind of a business entity (`organization.kind`): a legal entity or a ФОП.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrgKind {
    #[value(code = "LEGAL", label = "Юридична особа")]
    Legal,
    #[value(code = "FOP", label = "Фізична особа — підприємець")]
    Fop,
}

impl OrgKind {
    /// The kind of an organization card. Saving fills a blank kind (`infer_org_kind`), so a stored
    /// card has one: a blank, damaged or unknown kind is an error naming «Вид суб'єкта», not a
    /// legal entity (a ФОП read as a legal entity gets a company's profit tax, statements and
    /// forms).
    pub fn of(org: &CatalogItem) -> Result<Self> {
        org.data.read_req(FIELDS.kind)
    }
}

crate::typed_catalog!(Organization => OrganizationData);

/// Registers the field classes of the card. The closing fingerprint reads the `closing_input`
/// fields of the card and of its extensions ([`crate::App::card_field_classes`]); changing the
/// others leaves closed months as they are.
pub(crate) fn register_field_classes(app: &mut crate::app::AppBuilder) {
    const { assert!(<OrganizationData as FieldSet>::CLASSIFIED) };
    let mut classes = Vec::new();
    <OrganizationData as FieldSet>::field_classes(&mut classes);
    app.card_field_classes(
        <Organization as crate::typed::Kind>::CODE,
        "engine",
        classes,
    );
}

type Ids = <OrganizationData as FieldSet>::Ids;
const FIELDS: Ids = <OrganizationData as FieldSet>::F;

/// The rule of «Вид суб'єкта»: inferred from the code ([`infer_org_kind`]).
pub const ORG_KIND_BY_CODE: &str = "organization.kind";
/// The rule of the profile flags whose default depends on the kind of the organization: «Є наймані
/// працівники», «Є основні засоби і НМА» ([`profile_flag_default`]).
pub const ORG_FLAG_BY_KIND: &str = "organization.flagByKind";
/// The rule of «Керівник для підпису» and «Головний бухгалтер для підпису»: the signature
/// «Власне ім'я ПРІЗВИЩЕ» of the full name of the field it is derived from
/// (`kernel::SignatoryName::of`).
pub const SIGNATURE_NAME: &str = "organization.signatureName";

/// Registers the derived-field rules of the organization card.
pub(crate) fn register_rules(app: &mut crate::app::CoreBuilder<'_>) {
    use serde_json::Value;
    app.derive_rule(
        ORG_KIND_BY_CODE,
        crate::meta::derived::or_gone(
            |_ctx: &crate::ctx::ReadCtx<'_>, scope: &crate::meta::derived::DeriveScope<'_>| {
                Ok(scope
                    .value(FIELDS.edrpou)
                    .and_then(Value::as_str)
                    .map(|code| Value::String(infer_org_kind(code).to_string())))
            },
        ),
    );
    app.derive_rule(
        ORG_FLAG_BY_KIND,
        crate::meta::derived::or_gone(
            |_ctx: &crate::ctx::ReadCtx<'_>, scope: &crate::meta::derived::DeriveScope<'_>| {
                // A ФОП by its code `FOP`, everything else a legal entity (as `OrgKind::of`).
                let kind = match scope.value(FIELDS.kind).and_then(Value::as_str) {
                    Some("FOP") => OrgKind::Fop,
                    _ => OrgKind::Legal,
                };
                Ok(profile_flag_default(kind, scope.field).map(Value::Bool))
            },
        ),
    );
    app.derive_rule(
        SIGNATURE_NAME,
        crate::meta::derived::or_gone(
            |_ctx: &crate::ctx::ReadCtx<'_>, scope: &crate::meta::derived::DeriveScope<'_>| {
                let full = if scope.field == FIELDS.director_name.name() {
                    FIELDS.director.name()
                } else {
                    FIELDS.accountant.name()
                };
                Ok(scope
                    .get(full)
                    .and_then(Value::as_str)
                    .map(|name| Value::String(kernel::SignatoryName::of(name).to_string())))
            },
        ),
    );
}

/// Kind of a new organization when the caller did not choose one: a 10-digit code is the
/// РНОКПП of an individual entrepreneur, everything else is a legal entity.
pub(crate) fn infer_org_kind(edrpou: &str) -> &'static str {
    // A РНОКПП (`kernel::Rnokpp`: 10 digits) is the code of a ФОП.
    if Rnokpp::parse(edrpou.trim()).is_ok() {
        OrgKind::Fop.code()
    } else {
        OrgKind::Legal.code()
    }
}

/// An organization's table of kinds of economic activity.
pub const ACTIVITIES: &str = "activities";

/// A card's kinds of activity as drafts (a malformed value is blank).
fn activity_rows(data: &Row) -> Vec<<ActivityRow as FieldSet>::Draft> {
    data_rows(data, ACTIVITIES)
        .iter()
        // saturate(input): reads the kinds of activity of the card being saved before it is
        // validated; the table check names a malformed row
        .map(|r| ActivityRow::read_draft(r).value)
        .collect()
}

/// Maintains the kinds of activity and the main КВЕД derived from them:
/// * a caller that gives only `kved`, without the table (a code: the API, the demo templates), gets
///   a table made from it, with the classifier class of this code as the main one; an empty table,
///   if given, is taken as the answer (a card whose rows were removed): there is no main КВЕД;
/// * the only row of the table is the main one;
/// * `kved` / `kvedName` are the code and the name of the main row's class.
///
/// A code outside the classifier stays as it is, and [`activity_errors`] reports it.
fn derive_main_activity(ctx: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
    let f = FIELDS;
    let row = <ActivityRow as FieldSet>::F;
    let mut rows = data_rows(&item.data, ACTIVITIES);
    let code = item
        .data_draft::<OrganizationData>()
        // saturate(input): the card being saved derives its main КВЕД before validation; the
        // generic save check names a malformed field along with the other errors
        .value
        .kved
        .map(|c| c.trim().to_string())
        // saturate: an organization without activities has none to check
        .unwrap_or_default();
    if !item.data.contains_key(ACTIVITIES) && !code.is_empty() {
        let Some(class) = ctx.catalog_by_code(KVED, &code)? else {
            return Ok(());
        };
        let mut r = Row::new();
        ActivityRow {
            kved: Ref::new(class.id),
            main: true,
        }
        .write(&mut r);
        rows.push(r);
    }
    // saturate(input): a damaged «Основний» of the only activity counts as not set, so it is set
    // here: the only activity is the main one.
    if rows.len() == 1 && !rows[0].read(row.main).ok().flatten().unwrap_or(false) {
        rows[0].write(row.main, true);
    }
    if rows.is_empty() {
        if item.data.contains_key(ACTIVITIES) {
            item.data.remove(ACTIVITIES);
            item.data.unset(f.kved);
            item.data.unset(f.kved_name);
        }
        return Ok(());
    }
    let main = rows
        .iter()
        // saturate(input): the card being saved derives its main КВЕД before validation; the table
        // check names a malformed row
        .map(|r| ActivityRow::read_draft(r).value)
        // saturate: an activity with a blank «Основний» is not marked
        .filter(|r| r.main.unwrap_or(false))
        .find_map(|r| r.kved);
    item.data.insert(
        ACTIVITIES.to_string(),
        Value::Array(rows.into_iter().map(Value::Object).collect()),
    );
    match main
        .map(|r| ctx.catalog_item_opt(&r.id()))
        .transpose()?
        .flatten()
    {
        Some(class) if class.catalog_type == KVED => {
            item.data.write(f.kved, class.code);
            item.data.write(f.kved_name, class.name);
        }
        _ => {
            item.data.unset(f.kved);
            item.data.unset(f.kved_name);
        }
    }
    Ok(())
}

/// Errors in the kinds of activity: there must be one main row and no class twice, and a `kved`
/// code must not be outside the classifier ДК 009:2010.
fn activity_errors(item: &CatalogItem, errors: &mut Vec<FieldError>) {
    let row = <ActivityRow as FieldSet>::F;
    let rows = activity_rows(&item.data);
    if rows.is_empty() {
        // saturate(input): `activity_errors` reads the input of a form, card or draft before it is
        // saved; the generic save check names a malformed field
        if let Some(code) = item.data_draft::<OrganizationData>().value.kved {
            errors.push(data_error(
                FIELDS.kved,
                format!(
                    "Код КВЕД «{}» відсутній у класифікаторі ДК 009:2010: оберіть клас \
                     (NN.NN) з довідника «Класифікатор видів економічної діяльності»",
                    code.trim()
                ),
            ));
        }
        return;
    }
    let mains: Vec<usize> = (0..rows.len())
        // saturate: an activity with a blank «Основний» is not marked
        .filter(|&i| rows[i].main.unwrap_or(false))
        .collect();
    if mains.is_empty() {
        errors.push(FieldError::new(
            format!("data.{ACTIVITIES}"),
            "Види діяльності: позначте основний вид діяльності",
        ));
    }
    for &i in mains.iter().skip(1) {
        errors.push(FieldError::new(
            format!("data.{ACTIVITIES}[{i}].{}", row.main.name()),
            format!(
                "Види діяльності, рядок {}: основний вид діяльності лише один — у рядку {}",
                i + 1,
                mains[0] + 1
            ),
        ));
    }
    let mut seen: Vec<(Ref<Kved>, usize)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let Some(kved) = r.kved else {
            continue;
        };
        if let Some((_, first)) = seen.iter().find(|(k, _)| *k == kved) {
            errors.push(FieldError::new(
                format!("data.{ACTIVITIES}[{i}].{}", row.kved.name()),
                format!(
                    "Види діяльності, рядок {}: цей вид діяльності вже є в рядку {}",
                    i + 1,
                    first + 1
                ),
            ));
        } else {
            seen.push((kved, i));
        }
    }
}

/// Which code goes to `HKOATUU` for an organization registered with a КАТОТТГ code. The electronic
/// forms of the financial statements J0901107, J0901301 still require the code by КОАТУУ
/// (`DGKOATUU`, 9–10 digits), although the form itself names the КАТОТТГ. Use the code by КОАТУУ of
/// the same territory: of the settlement, or in a city with districts, of the city district
/// (**unverified**: the level of the code; the transition table «КОАТУУ — КАТОТТГ» is not read, so
/// it is not named). The program never fills in a placeholder code. The card warning and the error
/// of the forms (`regforms`) say the same.
pub const KOATUU_HINT: &str = "Електронна форма ДПС досі вимагає код за КОАТУУ (9–10 цифр), хоча на бланку зазначено КАТОТТГ: укажіть код за КОАТУУ тієї самої території — населеного пункту, а в місті з районами — району міста";

/// Warnings of an organization card (the card is saved, and the API returns `warnings`). A legal
/// entity without a code by КОАТУУ cannot file the financial statements with ДПС, because the XSDs
/// of J0900108, J0901107, J0901205 and J0901301 require `HKOATUU`, while a new organization has
/// only its КАТОТТГ. The warning says which code to enter ([`KOATUU_HINT`]).
pub(super) fn organization_warnings(
    ctx: &crate::ctx::ReadCtx<'_>,
    item: &CatalogItem,
) -> Result<Vec<FieldError>> {
    let f = FIELDS;
    let mut out = Vec::new();
    if item.is_group {
        return Ok(out);
    }
    // saturate(input): `organization_warnings` reads the input of a form, card or draft before it
    // is saved; the generic save check names a malformed field
    let katottg = item.data_draft::<OrganizationData>().value.katottg;
    if let Some(name) = katottg
        .as_ref()
        .and_then(|k| city_without_district(k.as_str()))
    {
        out.push(Notice::on(EngineNotice::OrgKatottgWholeCity, data_error(
            f.katottg,
            format!(
                "Код за КАТОТТГ — це код міста {name} в цілому: для звітності до Держстату \
                 (1-ПВ, 3-борг, 9-ЗЕЗ) і звіту з ЄСВ та ПДФО потрібен код району міста, у якому \
                 організація розташована, наприклад UA80000000000719633 — Подільський район м. Києва"
            ),
        )).into());
    }
    if let Some(n) = kyiv_tax_payees(ctx, item)? {
        out.push(n.into());
    }
    // The name may be entered in full, as in ЄДР; the forms build the signature «Власне ім'я
    // ПРІЗВИЩЕ» themselves (`SignatoryName`), and a warning names it.
    // saturate(input): `organization_warnings` reads the input of a form, a card or a draft before
    // its save; the generic check of the save names a malformed field.
    let data = item.data_draft::<OrganizationData>().value;
    for (field, value) in [
        (f.director_name, &data.director_name),
        (f.accountant_name, &data.accountant_name),
    ] {
        if let Some(v) = value.as_deref().map(str::trim).filter(|v| !v.is_empty())
            && !official_name_ok(v)
        {
            let label = field.label();
            out.push(
                Notice::on(
                    EngineNotice::OrgSignatoryNameAsEdr,
                    data_error(
                        field,
                        format!(
                            "«{label}» записано не у форматі підпису: у підписах друкованих форм буде «{}»",
                            kernel::SignatoryName::of(v)
                        ),
                    ),
                )
                .into(),
            );
        }
    }
    if OrgKind::of(item)? == OrgKind::Legal && item.data.blank_at(f.koatuu) {
        out.push(Notice::on(EngineNotice::OrgKoatuuMissing, data_error(
            f.koatuu,
            format!(
                "Не заповнено код за КОАТУУ: без нього фінансова звітність до ДПС (форми № 1, 2, \
                 1-м, 2-м, 1-мс, 2-мс) не пройде перевірку — поле HKOATUU у ній обов'язкове. \
                 {KOATUU_HINT}"
            ),
        )).into());
    }
    Ok(out)
}

/// Finds the tax cards that hold a Treasury account in м. Київ while the organization is in another
/// community (Обмеження 0.21.0 п. 8). A new database seeds the accounts of the city as a whole into
/// the cards (the military levy, the VAT, an employer's ЄСВ; the `mod-cash` seeder
/// `cash.tax_payees`), while an organization outside м. Київ pays to the accounts opened for its
/// own community's budget (Бюджетний кодекс, ст. 64 — доходи бюджетів територіальних громад; that
/// the accounts follow the payer's tax address is unverified). The program does not substitute the
/// accounts of another community, because a Treasury account is a setting of a tax card and must
/// not be invented; it names the cards instead. `None` if the organization is in Київ, its code by
/// КАТОТТГ is unknown, or no card holds an account of Київ.
fn kyiv_tax_payees(ctx: &crate::ctx::ReadCtx<'_>, item: &CatalogItem) -> Result<Option<Notice>> {
    use crate::accounting::cash::treasury;
    let Some(katottg) = treasury::community_outside_kyiv(item)? else {
        return Ok(None);
    };
    // Without the set of Treasury accounts, no account is known to be one of Київ.
    let accounts = treasury::accounts(ctx)?;
    let mut cards: Vec<String> = Vec::new();
    for tax in ctx.catalog_items(<crate::kinds::Tax as crate::typed::Kind>::CODE, None)? {
        let card = tax.data_draft::<super::TaxData>().strict()?;
        // saturate: an unfilled detail is blank, so it is not an account of Київ
        let code = card.payee_code.unwrap_or_default();
        // saturate: an unfilled detail is blank, so it is not an account of Київ
        let iban = card.payee_iban.unwrap_or_default();
        if treasury::is_kyiv_payee(&accounts, &code, &iban) {
            cards.push(format!("«{}» ({})", tax.name, iban.trim()));
        }
    }
    if cards.is_empty() {
        return Ok(None);
    }
    Ok(Some(Notice::on(
        EngineNotice::OrgTaxPayeesOfKyiv,
        data_error(
            FIELDS.katottg,
            format!(
                "Організація — у громаді поза м. Києвом (код за КАТОТТГ {}), а в картках податків \
                 рахунки Казначейства у м. Києві: {}. Податки сплачуються на рахунки бюджету \
                 громади за податковою адресою: укажіть у цих картках найменування, код і рахунок \
                 отримувача з переліку рахунків ГУ ДПС своєї області — програма не підставляє \
                 рахунків інших громад",
                katottg.as_str(),
                cards.join(", ")
            ),
        ),
    )))
}

/// The name of the city when the КАТОТТГ code names the whole city without a district: Київ
/// (`UA80…`) or Севастополь (`UA85…`) with `00` in the digits of the city district (Кодифікатор,
/// наказ Мінрегіону від 26.11.2020 № 290, unverified). Держстат and the payroll report want a
/// district of Київ (`regforms::derzhstat::territory` rejects such a code when the report is
/// generated, so the card warns earlier).
fn city_without_district(katottg: &str) -> Option<&'static str> {
    let digits = katottg.trim().strip_prefix("UA")?.as_bytes();
    if digits.len() != 17 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let name = match digits.get(..2)? {
        b"80" => "Києва",
        b"85" => "Севастополя",
        _ => return None,
    };
    (digits.get(10..12)? == b"00").then_some(name)
}

pub(super) struct OrganizationCatalog;

impl CatalogType for OrganizationCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = FIELDS;
        // An organization is set up with its policy and opening data (`org.create`, «Нова
        // організація»), not from a picker of a document field.
        let mut meta = CatalogTypeMeta::of("organization", "Організація", "Організації")
            .search_by(&[
                "code",
                "name",
                f.full_name.name(),
                f.edrpou.name(),
                f.ipn.name(),
            ])
            .data_of::<OrganizationData>()
            // Semantic groups of fields (`FieldMeta::facet`, see «Групи реквізитів і позначки
            // полів» in the module guide). A field without a group belongs to the object itself,
            // and the client decides how to lay out the groups.
            .facet(
                "Податки",
                &[
                    f.ipn.name(),
                    f.vat_payer.name(),
                    f.tax_system.name(),
                    f.tax_office.name(),
                    f.branch_code.name(),
                    f.esv_payer_kind.name(),
                ],
            )
            .facet(
                "Контакти",
                &[
                    f.address.name(),
                    f.zip.name(),
                    f.phone.name(),
                    f.email.name(),
                ],
            )
            .facet(
                "Документи англійською",
                &[
                    f.name_en.name(),
                    f.address_en.name(),
                    f.director_name_en.name(),
                    f.accountant_name_en.name(),
                ],
            )
            .facet(
                "Керівництво",
                &[
                    f.director.name(),
                    f.director_name.name(),
                    f.director_rnokpp.name(),
                    f.accountant.name(),
                    f.accountant_name.name(),
                    f.accountant_rnokpp.name(),
                ],
            )
            .facet(
                "Коди статистики",
                &[
                    f.katottg.name(),
                    f.koatuu.name(),
                    f.territory.name(),
                    f.kopfg.name(),
                    f.legal_form.name(),
                    f.kved.name(),
                    f.kved_name.name(),
                ],
            )
            // The average number of employees is a criterion of the enterprise category (ст. 2
            // Закону № 996-XIV).
            .facet(
                "Звітність",
                &[
                    f.employees.name(),
                    f.enterprise_category.name(),
                    f.reporting_framework.name(),
                ],
            )
            .facet(
                "Облік",
                &[
                    f.accounting_start_date.name(),
                    f.has_foreign_currency.name(),
                ],
            )
            // Flags for the areas of accounting: what the organization does.
            .facet(
                "Ділянки обліку",
                &[
                    f.has_inventory.name(),
                    f.has_production.name(),
                    f.has_retail.name(),
                    f.has_employees.name(),
                    f.has_fixed_assets.name(),
                    f.has_transport.name(),
                    f.has_consignment.name(),
                ],
            )
            .table(TableMeta::new(
                ACTIVITIES,
                "Види діяльності (КВЕД)",
                ActivityRow::field_metas(),
            ))
            .not_creatable();
        // A flag a card may lack (cards created before «Є транспорт» or «Є комісія…» existed) shows
        // the value the server reads for the missing key (`PROFILE_DEFAULTS`), so the card and the
        // applicability rules agree, and unchecking a box is a change the card saves.
        for field in meta.fields.iter_mut() {
            if [f.has_transport.name(), f.has_consignment.name()].contains(&field.name.as_str())
                && let Some((_, v)) = crate::accounting::tax_profile::profile::PROFILE_DEFAULTS
                    .iter()
                    .find(|(name, _)| *name == field.name)
            {
                field.default = Some(serde_json::Value::Bool(*v));
            }
        }
        meta
    }

    fn fill(&self, r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = FIELDS;
        derive_main_activity(r, item)?;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let d = item.data_draft::<OrganizationData>().value;
        // The codes without spaces (the types parse them so: `kernel::Edrpou`, `IpnVat`, …)
        for (field, value) in [
            (f.edrpou, &d.edrpou),
            (f.ipn, &d.ipn),
            (f.director_rnokpp, &d.director_rnokpp),
            (f.accountant_rnokpp, &d.accountant_rnokpp),
            (f.zip, &d.zip),
            (f.koatuu, &d.koatuu),
        ] {
            if let Some(v) = value {
                let trimmed: String = v.chars().filter(|c| !c.is_whitespace()).collect();
                if trimmed != *v {
                    item.data.write(field, trimmed);
                }
            }
        }
        Ok(())
    }

    /// Warns about a kind of activity whose classifier edition is not in force at the start of
    /// accounting (ДК 009:2010 applies from 01.01.2012 and has no end date yet), so that the
    /// accountant chooses a class of the edition in force.
    fn check(
        &self,
        r: &dyn crate::posting::BoundedReads,
        item: &CatalogItem,
        phase: Phase,
        out: &mut CardChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let row = <ActivityRow as FieldSet>::F;
        let Some(start) = item
            .data_draft::<OrganizationData>()
            // saturate(input): `check` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .value
            .accounting_start_date
        else {
            return Ok(());
        };
        for (i, activity) in activity_rows(&item.data).iter().enumerate() {
            let Some(id) = activity.kved else {
                continue;
            };
            let Some(class) = r.catalog_item_opt(&id.id())? else {
                continue;
            };
            if !kved_in_force(&class, start)? {
                let (from, to) = kved_validity(&class)?;
                let span = match (
                    from.map(kernel::format_date_ua),
                    to.map(kernel::format_date_ua),
                ) {
                    (Some(f), Some(t)) => format!("діє з {f} до {t}"),
                    (Some(f), None) => format!("діє з {f}"),
                    (None, Some(t)) => format!("діє до {t}"),
                    (None, None) => "не діє".to_string(),
                };
                out.notice(
                    Notice::new(
                        EngineRecordNotice::OrgKvedNotInForce,
                        format!(
                            "Види діяльності, рядок {}: клас {} {} не діє на дату початку обліку \
                         {} (редакція класифікатора {span}) — перевірте код за чинною \
                         редакцією",
                            i + 1,
                            class.code,
                            class.name,
                            kernel::format_date_ua(start),
                        ),
                    )
                    .at(format!("data.{ACTIVITIES}[{i}].{}", row.kved.name())),
                );
            }
        }
        Ok(())
    }
}

/// Organization card invariants, checked on its data read as a draft (the platform runs them with
/// the generic card checks, leaving out the values those checks reject): the codes by kind, the VAT
/// status, the tax system, the classifiers, the kinds of activity, the contacts, the signatures,
/// the start of accounting, the reporting framework and the branch code.
impl CatalogInvariants for Organization {
    type Reading = CardDraft<Organization>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        let f = FIELDS;
        let d = &card.data;
        let kind = OrgKind::of(item)?;
        // The code by the kind: the types parse it (`kernel::Edrpou`, `kernel::Rnokpp`).
        if let Some(edrpou) = d.edrpou.as_deref() {
            match kind {
                OrgKind::Legal if Edrpou::parse(edrpou).is_err() => errors.push(data_error(
                    f.edrpou,
                    "Код ЄДРПОУ юридичної особи має містити 8 цифр",
                )),
                OrgKind::Fop if Rnokpp::parse(edrpou).is_err() => errors.push(data_error(
                    f.edrpou,
                    "РНОКПП фізичної особи — підприємця має містити 10 цифр",
                )),
                OrgKind::Legal | OrgKind::Fop => {}
            }
        }
        // saturate: a blank «Платник ПДВ» on the card means not a payer
        let vat_payer = d.vat_payer.unwrap_or(false);
        if vat_payer && d.ipn.is_none() {
            errors.push(data_error(f.ipn, "Для платника ПДВ потрібно вказати ІПН"));
        }
        if let Some(ipn) = d.ipn.as_deref() {
            // `kernel::IpnVat`: 12 digits for a legal entity, the РНОКПП (10) for a ФОП
            // saturate: an ІПН that does not parse counts as missing (the field check reports it)
            let parsed = IpnVat::parse(ipn).ok();
            match kind {
                OrgKind::Legal if !parsed.is_some_and(|p| !p.is_fop()) => errors.push(data_error(
                    f.ipn,
                    "ІПН платника ПДВ — юридичної особи має містити 12 цифр",
                )),
                OrgKind::Fop if parsed.is_none_or(|p| !p.is_fop()) => errors.push(data_error(
                    f.ipn,
                    "ІПН платника ПДВ — ФОП має містити 10 цифр (РНОКПП)",
                )),
                OrgKind::Fop if d.edrpou.as_deref().is_some_and(|code| ipn != code) => errors.push(
                    data_error(f.ipn, "ІПН платника ПДВ — ФОП збігається з його РНОКПП"),
                ),
                OrgKind::Legal | OrgKind::Fop => {}
            }
        }
        // Checks the legal combinations of the profile and the lower bound of the accounting: the
        // single check that every surface uses (`tax_profile::rules`).
        let verdict = ProfileRules::check(
            &ProfileDraft {
                kind,
                // saturate: a blank system means the general one (the field's default)
                system: d.tax_system.unwrap_or(OrgTaxSystem::General),
                rate: None,
                vat_payer,
                // saturate: saving derives a blank flag from the kind (`ORG_FLAG_BY_KIND`); the
                // rule reads it as «no»
                has_employees: d.has_employees.unwrap_or(false),
                diia: None,
                date: d.accounting_start_date,
                previous: None,
                // The card has no state registration: the document «Податковий статус» has it.
                at_state_registration: false,
                forced_transition: false,
                previous_registered_on: None,
            },
            &ProfileNorms {
                floors: Some(crate::accounting::tax_profile::AccountingFloors::load(ctx)?),
                ..ProfileNorms::default()
            },
        );
        for p in verdict.errors() {
            let field = match p.fields.first() {
                Some(ProfileField::VatPayer) => f.vat_payer.name(),
                Some(ProfileField::HasEmployees) => f.has_employees.name(),
                Some(ProfileField::Date) => f.accounting_start_date.name(),
                Some(
                    ProfileField::TaxSystem
                    | ProfileField::Kind
                    | ProfileField::Rate
                    | ProfileField::DiiaResident
                    | ProfileField::DiiaStatusDate
                    | ProfileField::DiiaSpecialFrom
                    | ProfileField::Kveds,
                )
                | None => f.tax_system.name(),
            };
            errors.push(FieldError::new(format!("data.{field}"), p.message.clone()));
        }
        if let Some(koatuu) = d.koatuu.as_deref()
            && !(digits(koatuu) && (9..=10).contains(&koatuu.len()))
        {
            // The format of the XSD's `DGKOATUU`: 9–10 digits.
            errors.push(data_error(f.koatuu, "Код за КОАТУУ має містити 9–10 цифр"));
        }
        if let Some(kopfg) = d.kopfg.as_deref()
            && !digits_n(kopfg.trim(), 3)
        {
            errors.push(data_error(f.kopfg, "Код за КОПФГ має містити 3 цифри"));
        }
        activity_errors(item, errors);
        if let Some(zip) = d.zip.as_deref()
            && let Err(e) = PostalCode::parse(zip)
        {
            // The type provides the message «Поштовий індекс має містити 5 цифр».
            errors.push(data_error(f.zip, e.message()));
        }
        if let Some(phone) = d.phone.as_deref()
            && !phone_ok(phone.trim())
        {
            errors.push(data_error(
                f.phone,
                "Телефон має містити від 7 до 15 цифр (дозволено «+», пробіли, дужки, дефіси)",
            ));
        }
        if let Some(email) = d.email.as_deref()
            && !email_ok(email.trim())
        {
            errors.push(data_error(f.email, "Некоректна адреса електронної пошти"));
        }
        for (field, value, label) in [
            (f.director_rnokpp, &d.director_rnokpp, "РНОКПП керівника"),
            (
                f.accountant_rnokpp,
                &d.accountant_rnokpp,
                "РНОКПП головного бухгалтера",
            ),
        ] {
            if let Some(v) = value
                && Rnokpp::parse(v).is_err()
            {
                errors.push(data_error(field, format!("{label} має містити 10 цифр")));
            }
        }
        if d.employees.is_some_and(|n| n < 0) {
            errors.push(data_error(
                f.employees,
                "Кількість працівників не може бути від'ємною",
            ));
        }
        if let Some(start) = d.accounting_start_date
            && chrono::Datelike::day(&start) != 1
        {
            errors.push(data_error(
                f.accounting_start_date,
                "Дата початку обліку — завжди перше число місяця",
            ));
        }
        // Закон № 996-XIV, ст. 11: середні та великі підприємства складають повну звітність;
        // мале і мікро можуть обрати повнішу форму, але не простішу.
        if kind == OrgKind::Legal
            && let Some(framework) = d.reporting_framework
            && !framework.allowed_for(d.enterprise_category)
        {
            errors.push(data_error(
                f.reporting_framework,
                "Обраний склад звітності простіший, ніж дозволено для категорії підприємства \
                 (ст. 11 Закону № 996-XIV): мале підприємство — форми № 1-м, № 2-м або повна, \
                 середнє і велике — лише повна",
            ));
        }
        branch_code_errors(item, errors);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typed::FieldSet;

    /// The profile flags of the constant are the fields of the card: their labels and defaults.
    #[test]
    fn the_profile_flags_are_the_fields_of_the_card() {
        let metas = OrganizationData::field_metas();
        for (name, label, legal, fop) in ORG_PROFILE_FLAGS {
            let f = metas.iter().find(|f| f.name == *name).expect("a field");
            assert_eq!(f.label, *label);
            // A default shared by both kinds must be in the metadata; a kind-dependent one is
            // filled on save.
            assert_eq!(f.default, (legal == fop).then(|| json!(legal)), "{name}");
        }
    }

    #[test]
    fn the_framework_by_the_category() {
        use EnterpriseCategory as C;
        use ReportingFramework as R;
        assert!(R::Micro.allowed_for(None));
        assert!(R::Micro.allowed_for(Some(C::Micro)));
        assert!(!R::Micro.allowed_for(Some(C::Small)));
        assert!(R::Small.allowed_for(Some(C::Small)));
        assert!(!R::Small.allowed_for(Some(C::Medium)));
        assert!(R::Full.allowed_for(Some(C::Large)));
    }
}

#[cfg(test)]
mod city_tests {
    use super::city_without_district;

    #[test]
    fn a_code_of_the_whole_city_has_no_district() {
        assert_eq!(city_without_district("UA80000000000093317"), Some("Києва"));
        assert_eq!(city_without_district("UA80000000000719633"), None);
        assert_eq!(city_without_district("UA80000000000624772"), None);
        assert_eq!(
            city_without_district("UA85000000000065278"),
            Some("Севастополя")
        );
        assert_eq!(city_without_district("UA05020030010063857"), None);
        assert_eq!(city_without_district("UA8000"), None);
        assert_eq!(city_without_district(""), None);
    }
}
