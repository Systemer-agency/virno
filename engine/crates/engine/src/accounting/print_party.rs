//! Details of the parties to a document for print forms (Art. 9 of Law 996-XIV: name, codes,
//! address, bank account, tax status, signatories): [`Party`], the readers
//! [`PrintCtx::organization`] / [`PrintCtx::party`] over the catalogs of the accounting core, bank
//! lookup by the МФО of a Ukrainian IBAN and the tax status line of an organization.

use chrono::NaiveDate;
use kernel::Id;
use serde::{Deserialize, Serialize};

use crate::accounting::cash::BankAccountData;
use crate::accounting::cash::receiving::{account_to_print, receiving_accounts};
use crate::accounting::catalogs::{
    ContractData, CounterpartyData, CounterpartyKind, CounterpartyTaxSystem, OrganizationData,
};
use crate::accounting::tax_profile::status::TaxSystem;
use crate::catalog::CatalogItem;
use crate::core_catalogs::OrgKind;
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::Result;
use crate::fields::{Fields, Row};
use crate::platform::print::{PrintCtx, PrintLanguage};
use crate::typed::TypedRow;
use kernel::SignatoryName;
use kernel::translit;

/// Details of a party to a document (organization, counterparty, employee) for print forms (Art. 9
/// of Law 996-XIV: name, codes, address, bank account).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Party {
    pub id: Option<Id>,
    /// Short name (`ТОВ «Альфа»`).
    pub name: String,
    /// Full name; falls back to the short name.
    pub full_name: String,
    /// Where the party comes from and, for a counterparty, its kind ([`PartyKind`]). Templates
    /// receive it as a code string (`organization`, `LEGAL`, `FOP`, `PERSON`, `NONRESIDENT`, the
    /// code of another catalog); the program compares only the typed value.
    pub kind: PartyKind,
    /// The party's status in law ([`PartyPerson`]: `legal` / `entrepreneur` / `person` /
    /// `nonresident`), set together with its code by [`Party::identify`]; `None` for a party from
    /// another catalog. Templates test this, not the kind of the catalog.
    #[serde(default)]
    pub person: Option<PartyPerson>,
    /// ЄДРПОУ (legal entities) or РНОКПП (individuals).
    pub code: String,
    /// The kind of the code ([`PartyCode`]), serialized as the templates read it: `"ЄДРПОУ"`,
    /// `"РНОКПП"`, `"Реєстраційний номер"`, empty without a code.
    pub code_label: PartyCode,
    /// The caption of the code among the details on a form (the templates' helper
    /// `org-identity(p)`): «код за ЄДРПОУ» for a legal entity, «РНОКПП» for a natural person (a ФОП
    /// has no ЄДРПОУ: Положення про ЄДРПОУ п. 2, ПКУ п. 70.12), «реєстраційний номер» for a
    /// nonresident; blank if there is no code. Set together with the code ([`Party::identify`]).
    #[serde(default)]
    pub code_caption: String,
    /// The caption of the name among the details on a form: «найменування підприємства» for a legal
    /// entity, «прізвище, ім'я, по батькові ФОП» for an entrepreneur, «прізвище, ім'я, по батькові»
    /// for any other natural person, «найменування» for a nonresident; blank for any other party.
    #[serde(default)]
    pub name_caption: String,
    /// ІПН of a VAT payer.
    pub ipn: String,
    /// Number of a VAT payer's branch that draws up its own tax invoices (`branchCode` in the
    /// catalog; «номер філії» / «код філії» on the tax invoice).
    pub branch: String,
    pub vat_payer: bool,
    /// Tax status line: «платник ПДВ», «не є платником ПДВ», «платник єдиного податку 3 групи».
    pub tax_status: String,
    pub address: String,
    pub iban: String,
    /// Bank of the IBAN (account catalog, else known by the MFO in the IBAN).
    pub bank: String,
    /// МФО (bank code, digits 5–10 of a Ukrainian IBAN).
    pub mfo: String,
    pub phone: String,
    pub email: String,
    /// Director (organizations only): the full name «Прізвище Ім'я По батькові»; for an individual
    /// entrepreneur, the entrepreneur.
    pub director: String,
    /// Chief accountant (organizations), full name.
    pub accountant: String,
    /// Director for signatures, «Власне ім'я ПРІЗВИЩЕ» ([`SignatoryName`]).
    #[serde(default)]
    pub director_name: SignatoryName,
    /// Chief accountant for signatures, «Власне ім'я ПРІЗВИЩЕ».
    #[serde(default)]
    pub accountant_name: SignatoryName,
    /// The line under the signature of the head: «Власне ім'я ПРІЗВИЩЕ» of the director, or
    /// «ФОП Власне ім'я ПРІЗВИЩЕ» for an individual entrepreneur.
    #[serde(default)]
    pub signatory: String,
    /// English details for forms printed in English: the name (the card field «Найменування
    /// англійською»; otherwise a nonresident's name, which is already foreign; otherwise the
    /// transliterated name), the address, the tax status and the bank.
    #[serde(default)]
    pub name_en: String,
    #[serde(default)]
    pub address_en: String,
    #[serde(default)]
    pub tax_status_en: String,
    /// The director and the chief accountant for signatures in Latin letters («Andrii KRAVETS»):
    /// the card fields, else transliterated by the official table (постанова КМУ від 27.01.2010
    /// № 55).
    #[serde(default)]
    pub director_name_en: SignatoryName,
    #[serde(default)]
    pub accountant_name_en: SignatoryName,
    /// The bank of the account in English («Demo Bank JSC»).
    #[serde(default)]
    pub bank_en: String,
    /// SWIFT (BIC) of the account's bank.
    #[serde(default)]
    pub swift: String,
    /// The intermediary (correspondent) bank of a foreign currency payment, its SWIFT and the
    /// beneficiary bank's account with it.
    #[serde(default)]
    pub intermediary_bank: String,
    #[serde(default)]
    pub intermediary_swift: String,
    #[serde(default)]
    pub intermediary_account: String,
    /// The country of registration of a nonresident (the card field «Країна реєстрації», ПК КС):
    /// its name and its English name, printed when the address does not name it (otherwise
    /// «Замовник» in a bilingual act would lack the country that the card has). Blank for a
    /// resident and for a nonresident without a country.
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub country_en: String,
}

/// The kind of a party's code: a closed list, never compared as a string. The captions on a form
/// follow it ([`PartyCode::caption`]). Serialized as the label that templates read (`codeLabel`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PartyCode {
    /// No code in the card.
    #[default]
    #[serde(rename = "")]
    None,
    /// The code of a legal entity in ЄДРПОУ (Положення про ЄДРПОУ, постанова КМУ № 118, п. 2 —
    /// юридичні особи та відокремлені підрозділи).
    #[serde(rename = "ЄДРПОУ")]
    Edrpou,
    /// The registration number of a natural person's taxpayer card (ПКУ п. 70.12): for a ФОП and
    /// for any other natural person.
    #[serde(rename = "РНОКПП")]
    Rnokpp,
    /// The registration number of a nonresident in its country (neither ЄДРПОУ nor РНОКПП).
    #[serde(rename = "Реєстраційний номер")]
    Registration,
}

impl PartyCode {
    /// The code kind of an organization of `kind` with `code` (none if blank).
    pub fn of_organization(kind: OrgKind, code: &str) -> Self {
        PartyPerson::of_organization(kind).code_of(code)
    }

    /// The label (`codeLabel` of the templates): «ЄДРПОУ», «РНОКПП», «Реєстраційний номер».
    pub fn label(self) -> &'static str {
        match self {
            PartyCode::None => "",
            PartyCode::Edrpou => "ЄДРПОУ",
            PartyCode::Rnokpp => "РНОКПП",
            PartyCode::Registration => "Реєстраційний номер",
        }
    }

    /// The caption of the code in a text: «код за ЄДРПОУ», «РНОКПП», «реєстраційний номер».
    pub fn caption(self) -> &'static str {
        match self {
            PartyCode::None => "",
            PartyCode::Edrpou => "код за ЄДРПОУ",
            PartyCode::Rnokpp => "РНОКПП",
            PartyCode::Registration => "реєстраційний номер",
        }
    }

    /// The caption in the line «Підприємство: …» of a printed register: «код ЄДРПОУ» (the
    /// wording of the registers).
    pub fn register_caption(self) -> &'static str {
        match self {
            PartyCode::Edrpou => "код ЄДРПОУ",
            PartyCode::None | PartyCode::Rnokpp | PartyCode::Registration => self.caption(),
        }
    }

    /// [`PartyCode::caption`] in English.
    pub fn caption_en(self) -> &'static str {
        match self {
            PartyCode::None => "",
            PartyCode::Edrpou => "EDRPOU code",
            PartyCode::Rnokpp => "taxpayer ID (RNOKPP)",
            PartyCode::Registration => "registration number",
        }
    }
}

impl std::fmt::Display for PartyCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// What a party is in law, for the caption of its name ([`Party::name_caption`]) and the flags that
/// templates test ([`Party::person`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PartyPerson {
    /// A legal entity (an organization or a counterparty).
    Legal,
    /// A natural person who is an entrepreneur.
    Entrepreneur,
    /// A natural person who is not an entrepreneur.
    Person,
    /// A nonresident.
    Nonresident,
}

impl PartyPerson {
    /// The status in law of an organization of `kind`.
    pub fn of_organization(kind: OrgKind) -> Self {
        match kind {
            OrgKind::Fop => PartyPerson::Entrepreneur,
            OrgKind::Legal => PartyPerson::Legal,
        }
    }

    /// «найменування підприємства», «прізвище, ім'я, по батькові ФОП», …
    pub fn name_caption(self) -> &'static str {
        match self {
            PartyPerson::Legal => "найменування підприємства",
            PartyPerson::Entrepreneur => "прізвище, ім'я, по батькові ФОП",
            PartyPerson::Person => "прізвище, ім'я, по батькові",
            PartyPerson::Nonresident => "найменування",
        }
    }

    /// The code kind for a party of this status with `code`: a 10-digit code of a legal entity is
    /// the РНОКПП of an individual whose card wrongly says it is a legal entity.
    fn code_of(self, code: &str) -> PartyCode {
        if code.is_empty() {
            return PartyCode::None;
        }
        match self {
            PartyPerson::Entrepreneur | PartyPerson::Person => PartyCode::Rnokpp,
            PartyPerson::Nonresident => PartyCode::Registration,
            PartyPerson::Legal if code.len() == 10 => PartyCode::Rnokpp,
            PartyPerson::Legal => PartyCode::Edrpou,
        }
    }
}

/// Where a party on a print form comes from ([`Party::kind`]): an organization, a counterparty of a
/// given kind, or an item of another catalog (an employee, an individual). Templates read its code
/// string (`organization`, the code of [`CounterpartyKind`], the code of the catalog); the program
/// compares the variants, never the string.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", from = "String")]
pub enum PartyKind {
    /// Not known (an empty party; a counterparty without a kind in its card).
    #[default]
    Unknown,
    /// An organization of the database.
    Organization,
    /// A counterparty of a given kind.
    Counterparty(CounterpartyKind),
    /// An item of another catalog, identified by the code of the catalog.
    Other(String),
}

/// The code of [`PartyKind::Organization`].
const ORGANIZATION: &str = "organization";

impl From<PartyKind> for String {
    fn from(k: PartyKind) -> String {
        match k {
            PartyKind::Unknown => String::new(),
            PartyKind::Organization => ORGANIZATION.to_string(),
            PartyKind::Counterparty(c) => c.code().to_string(),
            PartyKind::Other(code) => code,
        }
    }
}

impl From<&str> for PartyKind {
    fn from(code: &str) -> PartyKind {
        PartyKind::from(code.to_string())
    }
}

impl From<String> for PartyKind {
    fn from(code: String) -> PartyKind {
        match code.as_str() {
            "" => PartyKind::Unknown,
            ORGANIZATION => PartyKind::Organization,
            // saturate: a code that is no kind of a counterparty is the code of another catalog
            c => CounterpartyKind::parse(c).map_or(PartyKind::Other(code), PartyKind::Counterparty),
        }
    }
}

impl Party {
    /// A nonresident ([`PartyPerson::Nonresident`]).
    pub fn is_nonresident(&self) -> bool {
        self.person == Some(PartyPerson::Nonresident)
    }

    /// An individual entrepreneur: a counterparty of kind ФОП or an organization of kind ФОП
    /// ([`PartyPerson::Entrepreneur`]).
    pub fn is_entrepreneur(&self) -> bool {
        self.person == Some(PartyPerson::Entrepreneur)
    }
}

impl Party {
    /// Sets the code of a party of status `person` and the captions of its code and name. This is
    /// the only place that sets them.
    pub fn identify(&mut self, person: PartyPerson, code: String) {
        self.person = Some(person);
        self.code_label = person.code_of(&code);
        self.code_caption = self.code_label.caption().to_string();
        self.name_caption = person.name_caption().to_string();
        self.code = code;
    }

    /// The caption of the party's code in a text: «код за ЄДРПОУ» for a legal entity, «РНОКПП» for
    /// an individual (a ФОП has no ЄДРПОУ), «реєстраційний номер» for a nonresident.
    pub fn code_caption(&self) -> &'static str {
        self.code_label.caption()
    }

    /// The caption of the code in the line «Підприємство: …» of a printed register: «код ЄДРПОУ»
    /// for a legal entity (the wording of the registers), «РНОКПП» for an individual.
    pub fn register_code_caption(&self) -> &'static str {
        self.code_label.register_caption()
    }

    /// [`Party::code_caption`] in English.
    pub fn code_caption_en(&self) -> &'static str {
        self.code_label.caption_en()
    }
}

/// «Мова документів» of a contract and a counterparty: the default language of the
/// forms printed for it.
pub const DOCUMENT_LANGUAGE: &str = "documentLanguage";

/// The values of «Мова документів».
pub const DOCUMENT_LANGUAGES: &[(&str, &str)] = &[
    ("UK", "Українська"),
    ("UK_EN", "Українська + English"),
    ("EN", "English"),
];

/// The field «Мова документів»; `hint` says what a blank value means for this catalog.
pub fn document_language_field(hint: &str) -> crate::meta::FieldMeta {
    crate::meta::FieldMeta::enumeration(DOCUMENT_LANGUAGE, "Мова документів", DOCUMENT_LANGUAGES)
        .hint(hint)
}

/// The default language of the forms printed for a counterparty under a contract: «Мова документів»
/// of the contract, otherwise of the counterparty, otherwise bilingual for a nonresident and
/// Ukrainian for others. A primary document is never English only by default
/// ([`crate::PrintFormMeta::default_language_of`], Положення № 88 п. 1.4).
pub fn document_language(
    ctx: &ReadCtx<'_>,
    counterparty: Option<crate::typed::Ref<crate::kinds::Counterparty>>,
    contract: Option<crate::typed::Ref<crate::kinds::Contract>>,
) -> Result<PrintLanguage> {
    let mut cp = counterparty.map(|r| r.id());
    if let Some(id) = contract
        && let Some(c) = ctx.catalog_item_opt(&id.id())?
    {
        let language = c.data.read_or_default(ContractData::F.document_language)?;
        if let Some(l) = PrintLanguage::parse(&language) {
            return Ok(l);
        }
        if cp.is_none() {
            cp = c.data.get_id("counterparty")?;
        }
    }
    let Some(id) = cp else {
        return Ok(PrintLanguage::Uk);
    };
    let Some(item) = ctx.catalog_item_opt(&id)? else {
        return Ok(PrintLanguage::Uk);
    };
    let cf = CounterpartyData::F;
    if let Some(l) = PrintLanguage::parse(&item.data.read_or_default(cf.document_language)?) {
        return Ok(l);
    }
    // The kind of the card read strictly: a card of another catalog is not a nonresident, an
    // unknown stored kind is an error naming the card.
    Ok(if CounterpartyKind::nonresident(&item)? {
        PrintLanguage::UkEn
    } else {
        PrintLanguage::Uk
    })
}

/// The МФО of a Ukrainian IBAN (`UAkk` + 6 digits of the bank code + account), taken only from an
/// IBAN that passes the shared IBAN policy ([`kernel::Iban`]) and read from its bytes
/// ([`kernel::Iban::mfo`]).
pub fn iban_mfo(iban: &str) -> Option<String> {
    let iban = kernel::Iban::parse(iban).ok()?;
    iban.mfo().map(|mfo| mfo.as_str().to_string())
}

/// Name of a Ukrainian bank by its МФО (the set `engine.banks` of the reference data pack).
pub use crate::accounting::catalogs::bank::bank_by_mfo;

/// Details of the parties on a print form (`ctx.organization(org, date)`, `ctx.party(id, date)`):
/// an extension of the platform's [`PrintCtx`], in `engine::prelude`.
pub trait PrintPartyExt {
    /// An organization's details on a date, with its main hryvnia current account.
    fn organization(&self, org: &Id, date: NaiveDate) -> Result<Party>;

    /// An organization's details with its first current account in `currency` (a code) that is open
    /// on `date`; if there is none, no bank account (never an account in another currency).
    fn organization_in(&self, org: &Id, date: NaiveDate, currency: &str) -> Result<Party>;

    /// Details of the organization of `doc` as the payee in `currency`, with the bank account of
    /// the document (`bankAccount`) or else the default one: the account of the contract in
    /// `contract_field`, otherwise the only (or first) suitable one
    /// ([`crate::accounting::cash::receiving::account_to_print`]). For the forms that give the
    /// buyer the payment details: an invoice, a waybill, an act.
    fn payee(&self, doc: &Document, contract_field: &str, currency: &str) -> Result<Party>;

    /// An organization's details on a date with the bank account `account` (the account of a
    /// contract, printed by a reconciliation act).
    fn organization_with_account(
        &self,
        org: &Id,
        date: NaiveDate,
        account: &CatalogItem,
    ) -> Result<Party>;

    /// Details of a counterparty (or of an organization or any catalog item by id: the kind comes
    /// from the catalog type).
    fn party(&self, id: &Id, date: NaiveDate) -> Result<Party>;
}

impl PrintPartyExt for PrintCtx<'_> {
    fn organization(&self, org: &Id, date: NaiveDate) -> Result<Party> {
        self.organization_in(org, date, "UAH")
    }

    fn organization_in(&self, org: &Id, date: NaiveDate, currency: &str) -> Result<Party> {
        let mut p = organization_party(self, org, date)?;
        if let Some(acc) = receiving_accounts(self, org, date, currency)?.first() {
            put_account(self, &mut p, acc)?;
        }
        Ok(p)
    }

    fn payee(&self, doc: &Document, contract_field: &str, currency: &str) -> Result<Party> {
        let mut p = organization_party(self, &doc.org, doc.date)?;
        if let Some(acc) = account_to_print(self, doc, contract_field, currency)? {
            put_account(self, &mut p, &acc)?;
        }
        Ok(p)
    }

    fn organization_with_account(
        &self,
        org: &Id,
        date: NaiveDate,
        account: &CatalogItem,
    ) -> Result<Party> {
        let mut p = organization_party(self, org, date)?;
        put_account(self, &mut p, account)?;
        Ok(p)
    }

    fn party(&self, id: &Id, date: NaiveDate) -> Result<Party> {
        let item = self.catalog_item(id)?;
        match item.catalog_type.as_str() {
            "organization" => self.organization(id, date),
            "counterparty" => counterparty_party(self, &item, date),
            other => {
                let mut p = base_party(&item, CardParty::counterparty(&item.data)?);
                p.kind = PartyKind::Other(other.to_string());
                Ok(p)
            }
        }
    }
}

/// Puts the bank details of `acc` on the party: the IBAN, the bank (from the catalog, otherwise
/// identified by the МФО of a Ukrainian IBAN) and the МФО.
fn put_account(
    ctx: &dyn crate::posting::PostingReads,
    p: &mut Party,
    acc: &CatalogItem,
) -> Result<()> {
    let f = BankAccountData::F;
    let d = &acc.data;
    p.iban = d.read_or_default(f.iban)?;
    p.bank = d.read_or_default(f.bank_name)?;
    p.mfo = d.read_or_default(f.bank_code)?;
    if p.mfo.is_empty() {
        // saturate: an IBAN that is no Ukrainian one has no МФО
        p.mfo = iban_mfo(&p.iban).unwrap_or_default();
    }
    if p.bank.is_empty() {
        // saturate: an МФО the set of the banks has not names no bank
        p.bank = bank_by_mfo(ctx, &p.mfo)?.unwrap_or_default();
    }
    p.bank_en = d.read_or_default(f.bank_name_en)?.trim().to_string();
    if p.bank_en.is_empty() {
        p.bank_en = translit::latin(&p.bank);
    }
    p.swift = text_of(d.read(f.swift)?);
    p.intermediary_bank = d.read_or_default(f.intermediary_bank)?.trim().to_string();
    p.intermediary_swift = text_of(d.read(f.intermediary_swift)?);
    p.intermediary_account = d
        .read_or_default(f.intermediary_account)?
        .trim()
        .to_string();
    Ok(())
}

/// The text of an optional card value; empty if blank.
fn text_of(v: Option<impl std::fmt::Display>) -> String {
    match v {
        Some(v) => v.to_string().trim().to_string(),
        None => String::new(),
    }
}

/// An organization's details on a date, without a bank account.
fn organization_party(ctx: &PrintCtx<'_>, org: &Id, date: NaiveDate) -> Result<Party> {
    let of = OrganizationData::F;
    let mut item = ctx.catalog_item_of("organization", org)?;
    // The tax status on the date of the form (the dated history, else the card).
    let status =
        crate::accounting::tax_profile::history::with_status_on(ctx, org, date, &mut item.data)?;
    let mut card = CardParty::organization(&item.data)?;
    // ІПН платника ПДВ — фізичної особи збігається з РНОКПП (as the card sync of the status
    // document writes it). This sets the detail in print only; the card is not changed.
    if status.is_some_and(|s| s.vat_payer)
        && card.ipn.trim().is_empty()
        && item.data.read(of.kind)? == Some(OrgKind::Fop)
    {
        card.ipn = item.data.read_or_default(of.edrpou)?;
    }
    let mut p = base_party(&item, card);
    p.kind = PartyKind::Organization;
    // A card without a kind is a legal entity, the default of the field.
    let org_kind = match item.data.read(of.kind)? {
        Some(kind) => kind,
        None => OrgKind::Legal,
    };
    let fop = org_kind == OrgKind::Fop;
    // Go by the kind on the card, not the length of the code.
    p.identify(
        PartyPerson::of_organization(org_kind),
        item.data.read_or_default(of.edrpou)?,
    );
    // The code as it is stored, read the way the dated status reads it (`DatedTaxStatus::of_card`:
    // blank means the general system, and the 4th group of an old database keeps its meaning).
    let system = TaxSystem::parse(
        &item
            .data
            .text_of(of.tax_system.name(), of.tax_system.label())?,
    );
    let kind = if fop { OrgKind::Fop } else { OrgKind::Legal };
    p.tax_status = org_tax_status(system, VatPayer::of(p.vat_payer), kind);
    p.director = item.data.read_or_default(of.director)?;
    p.accountant = item.data.read_or_default(of.accountant)?;
    if fop {
        // The entrepreneur signs personally: the name has no quotes, «ФОП <ПІБ>».
        let person = fop_person_name(&item)?;
        p.name = format!("ФОП {person}");
        if p.full_name.trim().is_empty() || p.full_name == item.name {
            p.full_name = format!("фізична особа — підприємець {person}");
        }
        if p.director.trim().is_empty() {
            p.director = person.clone();
        }
    }
    // Art. 9 of Law 996-XIV requires the signatory's surname. The setup wizard fills only the
    // signature names («Власне ім'я ПРІЗВИЩЕ»), so this copies it for forms that read the full
    // name.
    if p.director.trim().is_empty() {
        p.director = item
            .data
            .read_or_default(of.director_name)?
            .trim()
            .to_string();
    }
    if p.accountant.trim().is_empty() {
        p.accountant = item
            .data
            .read_or_default(of.accountant_name)?
            .trim()
            .to_string();
    }
    p.director_name = signature_name(item.data.read_or_default(of.director_name)?, &p.director);
    p.accountant_name = signature_name(
        item.data.read_or_default(of.accountant_name)?,
        &p.accountant,
    );
    p.signatory = if fop {
        format!("ФОП {}", p.director_name).trim().to_string()
    } else {
        p.director_name.to_string()
    };
    p.director_name_en = latin_name(
        item.data.read_or_default(of.director_name_en)?,
        p.director_name.as_str(),
    );
    p.accountant_name_en = latin_name(
        item.data.read_or_default(of.accountant_name_en)?,
        p.accountant_name.as_str(),
    );
    p.tax_status_en = org_tax_status_en(system, VatPayer::of(p.vat_payer), kind);
    if p.name_en.is_empty() {
        p.name_en = translit::latin_organization(&p.full_name);
    }
    // An address without its English form is printed in Latin letters (постанова КМУ № 55).
    if p.address_en.is_empty() {
        p.address_en = translit::latin(&p.address);
    }
    Ok(p)
}

/// A signatory in Latin letters: `explicit` of the card, otherwise the Ukrainian signature name
/// transliterated (постанова КМУ від 27.01.2010 № 55).
fn latin_name(explicit: String, uk: &str) -> SignatoryName {
    SignatoryName::of(&if explicit.trim().is_empty() {
        translit::latin(uk)
    } else {
        explicit
    })
}

/// A counterparty as printed on `date`: its VAT payer status (and with it the ІПН and the branch)
/// is the status on the date of the document (dated card data).
fn counterparty_party(
    ctx: &dyn crate::posting::PostingReads,
    item: &CatalogItem,
    date: NaiveDate,
) -> Result<Party> {
    let cf = CounterpartyData::F;
    let mut p = base_party(item, CardParty::counterparty(&item.data)?);
    if !crate::accounting::vat::counterparty_vat_payer_on(&item.data, date)? {
        p.vat_payer = false;
        p.ipn = String::new();
        p.branch = String::new();
    } else if !p.vat_payer {
        // A VAT payer on the date, although the registration is annulled now.
        p.vat_payer = true;
        p.ipn = item.data.read_or_default(cf.ipn)?;
        p.branch = item
            .data
            .read_or_default(cf.branch_code)?
            .trim()
            .to_string();
    }
    let kind = item.data.read(cf.kind)?;
    // A card without a kind — the kind is not known (identified as a legal entity below).
    p.kind = match kind {
        Some(k) => PartyKind::Counterparty(k),
        None => PartyKind::Unknown,
    };
    p.identify(
        match kind {
            Some(CounterpartyKind::Fop) => PartyPerson::Entrepreneur,
            Some(CounterpartyKind::Person) => PartyPerson::Person,
            Some(CounterpartyKind::Nonresident) => PartyPerson::Nonresident,
            Some(CounterpartyKind::Legal) | None => PartyPerson::Legal,
        },
        item.data.read_or_default(cf.edrpou)?,
    );
    let group = item
        .data
        .read(cf.tax_system)?
        .and_then(CounterpartyTaxSystem::single_tax_group);
    p.tax_status = match group {
        Some(g) => {
            if p.vat_payer {
                format!("платник єдиного податку групи {g}, платник ПДВ")
            } else {
                format!("платник єдиного податку групи {g}")
            }
        }
        None if p.vat_payer => "платник ПДВ".into(),
        None => "не є платником ПДВ".into(),
    };
    p.tax_status_en = match group {
        Some(g) => {
            if p.vat_payer {
                format!("single tax payer, group {g}, VAT payer")
            } else {
                format!("single tax payer, group {g}")
            }
        }
        // The translation of the Ukrainian line «не є платником ПДВ» of a nonresident: a bilingual
        // form printed it untranslated (Положення № 88 п. 1.4).
        None if kind == Some(CounterpartyKind::Nonresident) && !p.vat_payer => {
            "not a VAT payer in Ukraine".into()
        }
        None if p.vat_payer => "VAT payer".into(),
        None => "not a VAT payer".into(),
    };
    p.iban = item.data.read_or_default(cf.iban)?;
    // saturate: an IBAN that is no Ukrainian one has no МФО
    p.mfo = iban_mfo(&p.iban).unwrap_or_default();
    // The bank of the card (a foreign bank has no МФО), else known by the МФО of the IBAN; the
    // SWIFT of the card (Положення НБУ № 216, п. 14 пп. 8).
    p.bank = match item.data.read(cf.bank_name)? {
        Some(b) => b.trim().to_string(),
        // saturate: an МФО the set of the banks has not names no bank
        None => bank_by_mfo(ctx, &p.mfo)?.unwrap_or_default(),
    };
    // If the card has no SWIFT, the print leaves it blank to fill in by hand.
    p.swift = text_of(item.data.read(cf.swift)?);
    p.bank_en = translit::latin(&p.bank);
    if p.name_en.is_empty() {
        // A nonresident's name is already foreign.
        p.name_en = if p.is_nonresident() {
            p.full_name.clone()
        } else {
            translit::latin_organization(&p.full_name)
        };
    }
    if p.is_nonresident()
        && let Some(code) = crate::core_catalogs::counterparty_country(&item.data)?
        && let Some(c) = crate::core_catalogs::country_card(ctx, &code)?
    {
        // The address of the card may name the country itself (a foreign address of parts ends with
        // its code, a line is typed by the accountant).
        let named = |address: &str, name: &str| {
            let end = address.trim_end();
            address.contains(name)
                || end.ends_with(&format!(", {code}"))
                || (!c.alpha3.is_empty() && end.ends_with(&c.alpha3))
        };
        if !named(&p.address, &c.name) && !named(&p.address, &c.name_en) {
            p.country = c.name.clone();
        }
        let address_en = if p.address_en.is_empty() {
            &p.address
        } else {
            &p.address_en
        };
        if !named(address_en, &c.name_en) && !named(address_en, &c.name) {
            p.country_en = c.name_en.clone();
        }
    }
    if p.address_en.is_empty() {
        // A nonresident's address is already foreign; a Ukrainian one is transliterated into Latin
        // letters.
        p.address_en = if p.is_nonresident() {
            p.address.clone()
        } else {
            translit::latin(&p.address)
        };
    }
    Ok(p)
}

/// The card fields that every party prints, read through the structure of the card (an organization
/// or a counterparty); each damaged value is an error naming its label.
struct CardParty {
    full_name: String,
    vat_payer: bool,
    ipn: String,
    branch: String,
    phone: String,
    email: String,
    name_en: String,
    address_en: String,
}

impl CardParty {
    fn organization(d: &Row) -> Result<Self> {
        let f = OrganizationData::F;
        Ok(Self {
            full_name: d.read_or_default(f.full_name)?,
            vat_payer: d.read_or_default(f.vat_payer)?,
            ipn: d.read_or_default(f.ipn)?,
            branch: d.read_or_default(f.branch_code)?,
            phone: d.read_or_default(f.phone)?,
            email: d.read_or_default(f.email)?,
            name_en: d.read_or_default(f.name_en)?,
            address_en: d.read_or_default(f.address_en)?,
        })
    }

    /// Reads a counterparty card. For a card of another catalog (an individual, an employee), reads
    /// its fields with the same keys, using the counterparty's labels.
    fn counterparty(d: &Row) -> Result<Self> {
        let f = CounterpartyData::F;
        Ok(Self {
            full_name: d.read_or_default(f.full_name)?,
            vat_payer: d.read_or_default(f.vat_payer)?,
            ipn: d.read_or_default(f.ipn)?,
            branch: d.read_or_default(f.branch_code)?,
            phone: d.read_or_default(f.phone)?,
            email: d.read_or_default(f.email)?,
            name_en: d.read_or_default(f.name_en)?,
            address_en: d.read_or_default(f.address_en)?,
        })
    }
}

fn base_party(item: &CatalogItem, card: CardParty) -> Party {
    let vat_payer = card.vat_payer;
    Party {
        id: Some(item.id),
        name: item.name.clone(),
        full_name: if card.full_name.trim().is_empty() {
            item.name.clone()
        } else {
            card.full_name
        },
        vat_payer,
        ipn: if vat_payer { card.ipn } else { String::new() },
        branch: if vat_payer {
            card.branch.trim().to_string()
        } else {
            String::new()
        },
        // Either an object of parts or an old line (the address is a composite field).
        address: crate::accounting::catalogs::address_text(&item.data, "address"),
        phone: card.phone,
        email: card.email,
        name_en: card.name_en.trim().to_string(),
        address_en: card.address_en.trim().to_string(),
        ..Default::default()
    }
}

/// Whether a party is a VAT payer on the form date: the part «платник ПДВ» / «не є платником ПДВ»
/// of its tax status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VatPayer {
    Yes,
    No,
}

impl VatPayer {
    /// The VAT status for a party's flag ([`Party::vat_payer`]).
    pub fn of(payer: bool) -> Self {
        if payer { VatPayer::Yes } else { VatPayer::No }
    }
}

/// The tax status line of an organization. For an individual entrepreneur: «фізична особа —
/// підприємець, платник єдиного податку 3 групи за ставкою 5 %»; the group 3 rate is 3 % for a VAT
/// payer and 5 % otherwise (п. 293.3 ПКУ).
pub fn org_tax_status(system: TaxSystem, vat: VatPayer, kind: OrgKind) -> String {
    let vat_payer = vat == VatPayer::Yes;
    let fop = kind == OrgKind::Fop;
    let single = match system {
        TaxSystem::SingleTax { group: 3 } if fop => Some(format!(
            "платник єдиного податку групи 3 за ставкою {} %",
            if vat_payer { 3 } else { 5 }
        )),
        TaxSystem::SingleTax { group } => Some(format!("платник єдиного податку групи {group}")),
        TaxSystem::General => None,
    };
    let vat = if vat_payer {
        "платник ПДВ"
    } else {
        "не є платником ПДВ"
    };
    let status = match single {
        Some(s) if vat_payer => format!("{s}, {vat}"),
        Some(s) => s,
        None => vat.to_string(),
    };
    if fop {
        format!("фізична особа — підприємець, {status}")
    } else {
        status
    }
}

/// [`org_tax_status`] in English: «VAT payer», «not a VAT payer», «single tax payer, group 3, at
/// the rate of 5 %», «individual entrepreneur, …».
pub fn org_tax_status_en(system: TaxSystem, vat: VatPayer, kind: OrgKind) -> String {
    let vat_payer = vat == VatPayer::Yes;
    let fop = kind == OrgKind::Fop;
    let single = match system {
        TaxSystem::SingleTax { group: 3 } if fop => Some(format!(
            "single tax payer, group 3, at the rate of {} %",
            if vat_payer { 3 } else { 5 }
        )),
        TaxSystem::SingleTax { group } => Some(format!("single tax payer, group {group}")),
        TaxSystem::General => None,
    };
    let vat = if vat_payer {
        "VAT payer"
    } else {
        "not a VAT payer"
    };
    let status = match single {
        Some(s) if vat_payer => format!("{s}, {vat}"),
        Some(s) => s,
        None => vat.to_string(),
    };
    if fop {
        format!("individual entrepreneur, {status}")
    } else {
        status
    }
}

/// «Прізвище Ім'я По батькові» of an individual entrepreneur: the full name of the catalog
/// without the «ФОП» prefix and quotes, else the short name.
fn fop_person_name(item: &CatalogItem) -> Result<String> {
    let clean = |s: &str| {
        crate::accounting::catalogs::entrepreneur_person(s)
            .replace(['«', '»', '"'], "")
            .trim()
            .to_string()
    };
    let full = clean(&item.data.read_or_default(OrganizationData::F.full_name)?);
    Ok(if full.is_empty() {
        clean(&item.name)
    } else {
        full
    })
}

/// A signatory «Власне ім'я ПРІЗВИЩЕ» ([`SignatoryName::of`]), made from `explicit` of the card
/// (written for the signature or as in ЄДР), otherwise from the full name.
fn signature_name(explicit: String, full: &str) -> SignatoryName {
    SignatoryName::of(if explicit.trim().is_empty() {
        full
    } else {
        &explicit
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mfo_is_taken_from_ukrainian_ibans() {
        assert_eq!(
            iban_mfo("UA91 3052 9900 0002 6006 0000 0001 1").as_deref(),
            Some("305299")
        );
        assert_eq!(iban_mfo("DE89370400440532013000"), None);
    }
    /// The kind of a party is a type, but the templates keep reading its code string.
    #[test]
    fn the_kind_of_a_party_keeps_its_code() {
        for (code, kind) in [
            ("", PartyKind::Unknown),
            ("organization", PartyKind::Organization),
            ("FOP", PartyKind::Counterparty(CounterpartyKind::Fop)),
            (
                "NONRESIDENT",
                PartyKind::Counterparty(CounterpartyKind::Nonresident),
            ),
            ("employee", PartyKind::Other("employee".into())),
        ] {
            assert_eq!(PartyKind::from(code), kind);
            assert_eq!(String::from(kind.clone()), code);
            let p = Party {
                kind,
                ..Party::default()
            };
            assert_eq!(serde_json::to_value(&p).unwrap()["kind"], code);
        }
        let mut p = Party::default();
        p.identify(PartyPerson::Nonresident, "HRB 1".into());
        assert!(p.is_nonresident() && !p.is_entrepreneur());
        assert_eq!(serde_json::to_value(&p).unwrap()["person"], "nonresident");
    }
}
