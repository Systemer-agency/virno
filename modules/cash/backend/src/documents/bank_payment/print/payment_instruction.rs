//! «Платіжна інструкція» — the default form of «Списання з банківського рахунку»
//! (`cash.bank_payment`).
//!
//! Source: п. 37 розділу II Інструкції про безготівкові розрахунки в національній валюті
//! користувачів платіжних послуг (постанова Правління НБУ від 29.07.2022 № 163) and the «Указівки
//! щодо особливостей заповнення реквізитів платіжної інструкції» (додаток до неї). Mandatory
//! details: the number and date of drawing up; the payer (name, code, account); the payer's payment
//! service provider; the amount in figures and in words; the purpose of the payment; the payer's
//! signatures; the payee (name, code, account) and the payee's payment service provider. The value
//! date and the provider's marks are left to be filled in.
//!
//! The payee depends on the operation: the counterparty (supplier payments, refunds, loans, taxes
//! paid to a counterparty), the Treasury (ДПС) account of the tax from the `tax` catalog (taxes
//! without a counterparty, [`crate::documents::bank_payment::tax_payee`]), the employee (salary,
//! accountable sums), the organization itself (VAT account top-up, transfers between own accounts,
//! cash withdrawal) or the bank (bank fees). The payee's account is the one entered in the document
//! («Рахунок контрагента») or the one in the counterparty's catalog item. A non-resident payee with
//! no code assigned is printed with nine zeros as the code (указівки, п. 12).

use engine::typed::{FieldSet, TypedRow};

use crate::documents::bank_payment::model::{BankPaymentHeader, BankPaymentOp};
use engine::prelude::*;
use print::{data, format, words};

use crate::documents::BANK_PAYMENT;
use crate::documents::bank_payment::analytics_payee::{AnalyticsPayee, analytics_payee};
use crate::documents::bank_payment::purpose::purpose_vat_clause;
use crate::documents::money_common::model::BankRequisites;
use crate::documents::money_common::shared::{MoneyShared, amount_of};
use crate::documents::money_common::{payment_vat_treatment, vat_in_amount, vat_parts_in_amount};
use crate::model::ops::Op;
use crate::print::common::{bank_account, employee, expect_document, first_of};
use crate::rules::notices::CashNotice;
use engine::cash::normalize_iban;
use engine::cash::{Holder, HolderKind};
use engine::notice::Notice;
use engine::vat::Treatment;
use engine::vat::payment::RatePart;
use kernel::{CurAmount, Currency};

/// Code of the form.
pub const PAYMENT_INSTRUCTION: &str = "cash.payment_instruction";

const TEMPLATE: &str = include_str!("../../../../templates/payment_instruction.typ");

/// «Платіжна інструкція».
pub struct PaymentInstruction;

/// Code of a payee to whom no code is assigned (a non-resident).
const NO_CODE: &str = "000000000";

/// A party to the payment, as printed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Side {
    pub name: String,
    pub code: String,
    pub iban: String,
    pub bank: String,
    /// The bank's SWIFT (BIC), printed only on a payment instruction in a foreign currency
    /// ([`ForeignRequisites`]) and left out of the data of a hryvnia one.
    pub swift: String,
}

/// A party in the template data: the details of a hryvnia instruction (the SWIFT of a currency one
/// is in [`ForeignRequisites`]).
#[derive(serde::Serialize)]
struct SideData<'a> {
    name: &'a str,
    code: &'a str,
    iban: &'a str,
    bank: &'a str,
}

impl<'a> SideData<'a> {
    fn of(s: &'a Side) -> Self {
        SideData {
            name: &s.name,
            code: &s.code,
            iban: &s.iban,
            bank: &s.bank,
        }
    }
}

/// The data of the template `payment_instruction.typ`.
#[derive(serde::Serialize)]
struct InstructionData<'a> {
    frame: Value,
    title: &'a str,
    number: &'a str,
    date: String,
    currency: &'a str,
    payer: SideData<'a>,
    payee: SideData<'a>,
    amount: String,
    words: String,
    purpose: &'a str,
    signatures: [[&'a str; 2]; 2],
    /// For a currency account, the details of Положення НБУ № 216 (the data of a hryvnia
    /// instruction stay unchanged).
    #[serde(skip_serializing_if = "Option::is_none")]
    foreign: Option<ForeignRequisites>,
}

/// A detail of the document's payment instruction (blank if not filled in). The header was checked
/// against its structure when saved.
fn requisite(doc: &Document, field: engine::typed::FieldId<String, impl Sized>) -> Result<String> {
    // saturate: a detail that is not filled in prints blank
    Ok(doc.header.read(field)?.unwrap_or_default())
}

fn payee(ctx: &PrintCtx<'_>, doc: &Document, op: Option<Op>, payer: &Side) -> Result<Side> {
    // The banks of the database by МФО (the Treasury and the banks of the set `engine.banks`).
    let banks = engine::core_catalogs::bank::BankNames::load(ctx)?;
    let bank_of_iban =
        |iban: &str| crate::documents::bank_payment::tax_payee::bank_of_iban(&banks, iban);
    let entered_iban = requisite(doc, BankRequisites::F.counterparty_iban)?;
    // The IBAN entered in the document is another account than that of the card: its bank by its
    // МФО, the bank and the SWIFT of the card do not apply to it.
    let with_iban = |mut s: Side| {
        let entered = normalize_iban(&entered_iban);
        if !entered.is_empty() && entered != normalize_iban(&s.iban) {
            s.bank = bank_of_iban(&entered_iban);
            s.iban = entered_iban.clone();
            s.swift = String::new();
        }
        s
    };
    let own = || -> Result<Side> {
        let org = ctx.organization(&doc.org, doc.date)?;
        Ok(Side {
            name: org.full_name,
            code: org.code,
            ..Default::default()
        })
    };
    match op {
        Some(Op::VatAccountTopup | Op::OwnTransfer) => {
            let mut s = own()?;
            if let Some(r) = doc.header.read(BankPaymentOp::F.target_bank_account)? {
                let (iban, bank, _) = bank_account(ctx, &r.id())?;
                s.iban = iban;
                s.bank = bank;
                s.swift = card_of(ctx, &r.id())?.swift;
            }
            return Ok(with_iban(s));
        }
        Some(Op::CashWithdrawal) => {
            // The cash is drawn from the payer's own account.
            let mut s = own()?;
            s.iban = payer.iban.clone();
            s.bank = payer.bank.clone();
            s.swift = payer.swift.clone();
            return Ok(s);
        }
        Some(Op::BankFee) => {
            // The payee is the bank of the account itself.
            return Ok(with_iban(Side {
                name: payer.bank.clone(),
                swift: payer.swift.clone(),
                ..Default::default()
            }));
        }
        Some(Op::TaxPayment) => {
            // The Treasury (ДПС) account of the tax: for a local tax, the community's account,
            // otherwise the one on the card of the `tax` catalog on the date.
            let own = match crate::documents::bank_payment::tax_payee::tax_of(ctx, doc)? {
                Some(tax) => crate::documents::bank_payment::tax_payee::own_payee(ctx, doc, &tax)?,
                None => None,
            };
            let side = |p: crate::documents::bank_payment::tax_payee::TaxPayee| Side {
                bank: bank_of_iban(&p.iban),
                name: p.name,
                code: p.code,
                iban: p.iban,
                swift: String::new(),
            };
            if doc.header.blank_at(BankPaymentOp::F.counterparty) {
                // saturate: with no known payee it is left blank (posting asks for one,
                // `check_payee`)
                return Ok(with_iban(own.map(side).unwrap_or_default()));
            }
            // The account in the document is the tax's own (the counterparty's account belonged to
            // another tax, `purpose::tax_payee_iban`): use the payee of this account, with its name
            // and code, not the counterparty's.
            let entered = normalize_iban(&entered_iban);
            if let Some(p) = own
                && !entered.is_empty()
                && entered == normalize_iban(&p.iban)
            {
                return Ok(side(p));
            }
        }
        _ => {}
    }
    if let Some(r) = doc.header.read(BankPaymentOp::F.counterparty)? {
        return Ok(with_iban(counterparty_side(ctx, r.id(), doc.date)?));
    }
    // «Інше списання»: the counterparty or the employee from the analytics of the corresponding
    // account (for example a refund of money credited by mistake, Дт 685).
    let employee_ref = match op {
        Some(Op::OtherExpense) => match analytics_payee(ctx, doc)? {
            Some(AnalyticsPayee::Counterparty(r)) => {
                return Ok(with_iban(counterparty_side(ctx, r.id(), doc.date)?));
            }
            Some(AnalyticsPayee::Employee(r)) => Some(r),
            None => None,
        },
        _ => MoneyShared::of(doc)?.employee,
    };
    let person = employee(ctx, employee_ref)?;
    Ok(with_iban(Side {
        name: person.name,
        code: person.rnokpp,
        ..Default::default()
    }))
}

/// A counterparty as the payee, with the details from its card (`PrintCtx::party`): the full name,
/// the code by the kind of person (ЄДРПОУ of a legal entity, РНОКПП of an individual; nine zeros
/// for a non-resident without one, указівки, п. 12), the IBAN and the bank from the card, otherwise
/// the bank by the МФО of the IBAN.
fn counterparty_side(ctx: &PrintCtx<'_>, id: Id, date: chrono::NaiveDate) -> Result<Side> {
    let p = ctx.party(&id, date)?;
    let code = if p.code.is_empty() && p.is_nonresident() {
        NO_CODE.to_string()
    } else {
        p.code.clone()
    };
    let bank = if p.bank.is_empty() {
        // The banks of the database by МФО (the Treasury and the banks of the set `engine.banks`).
        let banks = engine::core_catalogs::bank::BankNames::load(ctx)?;
        crate::documents::bank_payment::tax_payee::bank_of_iban(&banks, &p.iban)
    } else {
        p.bank
    };
    Ok(Side {
        name: p.full_name,
        code,
        iban: p.iban,
        bank,
        swift: p.swift,
    })
}

/// The print invariant: a payment instruction names its payee (Інструкція НБУ № 163, розд. II п. 37
/// пп. 7, ред. від 21.10.2026, прочитано на zakon.rada.gov.ua: «унікальний ідентифікатор отримувача
/// або найменування/прізвище, власне ім'я, по батькові (за наявності)», the code and the account of
/// the payee), and the bank refuses an instruction without them. An unknown payee is the error
/// `cash.payment_payee_missing` on the field that names the payee for the operation, saying what to
/// fill in, instead of a form with blank lines.
fn check_payee(op: Option<Op>, payee: &Side) -> Result<()> {
    if !payee.name.trim().is_empty() {
        return Ok(());
    }
    let f = BankPaymentOp::F;
    let (field, what) = match op {
        Some(Op::OtherExpense) => (
            f.corr_sub1.name(),
            "укажіть в аналітиці кореспондуючого рахунку контрагента чи працівника, якому \
             перераховуються кошти (рахунок з аналітикою «Контрагенти» чи «Працівники»), або \
             оберіть вид операції з отримувачем",
        ),
        Some(Op::TaxPayment) => (
            f.counterparty.name(),
            "оберіть контрагента (орган Казначейства чи ДПС) або заповніть найменування, код і \
             рахунок отримувача в картці податку",
        ),
        Some(Op::SalaryPayment | Op::AccountableIssue) => (f.employee.name(), "оберіть працівника"),
        Some(Op::BankFee) => (
            BankPaymentHeader::F.bank_account.name(),
            "укажіть банк у картці банківського рахунку",
        ),
        _ => (f.counterparty.name(), "оберіть контрагента"),
    };
    Error::check(vec![
        Notice::on(
            CashNotice::PaymentPayeeMissing,
            engine::error::FieldError::new(
                field,
                format!("Платіжна інструкція без отримувача — банк її не прийме: {what}"),
            ),
        )
        .into_field_error(),
    ])
}

/// The purpose to print. If its text does not mention VAT, appends the VAT clause that the form's
/// purpose uses ([`crate::documents::bank_payment::purpose::purpose_vat_clause`]): «…, у т. ч. ПДВ
/// 20 % — 200,00 грн» for a payment with VAT, «…, у т. ч. ПДВ 20 % — 10,00 грн, 7 % — 3,50 грн» for
/// goods of several rates, «…, без ПДВ» to a seller who is not a VAT payer, «…, без ПДВ (звільнено
/// від оподаткування ПДВ, <basis>)» under a contract without VAT.
///
/// `treatment` is the VAT treatment of an operation with counterparty settlements (`None` for the
/// other operations, which get no clause); `vat` is the VAT included in the instruction amount, in
/// its `currency` ([`vat_in_print`]); `parts` splits that VAT by rate for goods of several rates
/// (`vat_parts_in_amount`, empty otherwise).
pub(crate) fn purpose_text(
    doc: &Document,
    treatment: Option<&Treatment>,
    vat: CurAmount,
    parts: &[RatePart],
) -> Result<String> {
    let purpose = requisite(doc, BankRequisites::F.purpose)?
        .trim()
        .to_string();
    if purpose.to_uppercase().contains("ПДВ") {
        return Ok(purpose);
    }
    let Some(t) = treatment else {
        return Ok(purpose);
    };
    let t = t.clone().with_rate(
        doc.header
            .read(BankPaymentOp::F.vat_rate)?
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            .map_or("", |r| r.code()),
    );
    if t.is_taxed() && !vat.is_positive() {
        return Ok(purpose);
    }
    let clause = purpose_vat_clause(&t, vat, parts);
    Ok(if purpose.is_empty() {
        clause
    } else {
        format!("{}, {clause}", purpose.trim_end_matches(['.', ',', ';']))
    })
}

/// The VAT included in the instruction `amount`, in its `currency`. For a hryvnia account it is the
/// document's hryvnia `vatAmount`; for a currency account it is the VAT of the currency amount, by
/// the same rule. Taking the hryvnia VAT would print «у т. ч. ПДВ 20 % — 8 250,00 USD» for 1 200
/// USD at 41,25 (the hryvnia VAT under the currency code) instead of 200,00 USD, which the purpose
/// on the form already shows (`cash.bank_payment::purpose`).
fn vat_in_print(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    op: Option<Op>,
    amount: CurAmount,
) -> Result<CurAmount> {
    if amount.currency().is_uah() {
        return Ok(CurAmount::uah(
            // saturate: a draft with a blank VAT prints «без ПДВ»
            MoneyShared::of(doc)?.vat_amount.unwrap_or(Amount::ZERO),
        ));
    }
    vat_in_amount(ctx, doc, op, amount)
}

/// The details that a payment instruction in a foreign currency has beyond those of a hryvnia one
/// (Положення НБУ № 216, п. 14, редакція від 01.08.2026): the payer's address (пп. 3), the country
/// and city of the payer's payment service provider (пп. 4: «зазначаються назви країни і міста»),
/// the SWIFT/BIC of the payee's provider (пп. 8; the payer's is not required and is printed if the
/// account card has it), the charges DEBT / CRED / SHAR (пп. 9) and the payee's country code
/// (пп. 11).
///
/// They are printed from the catalogs and the document: the organization's address; the country of
/// its bank from the country code of the IBAN, and the city from the account card («Місто банку»);
/// the SWIFT from the account card; the SWIFT of the counterparty's bank from the counterparty
/// card; the charges from the document («Комісії»); the counterparty's country. An unfilled value
/// prints as a line to fill in by hand on the form. This is not an error: the form is filled in
/// before it goes to the bank.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ForeignRequisites {
    payer_address: String,
    payer_bank_country: String,
    // Blank extra details are omitted, so the data does not change for forms whose cards and
    // document do not have them.
    #[serde(skip_serializing_if = "String::is_empty")]
    payer_bank_city: String,
    payer_swift: String,
    payee_country: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    payee_swift: String,
    /// The charges code (`DEBT`, `CRED`, `SHAR`); if blank, it is marked by hand.
    #[serde(skip_serializing_if = "String::is_empty")]
    charges: String,
}

/// What the payment instruction reads from the card of a bank account of the organization: the
/// SWIFT and the city of the bank.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct AccountCard {
    swift: String,
    city: String,
}

/// [`AccountCard`] of the bank account `id`.
fn card_of(ctx: &PrintCtx<'_>, id: &Id) -> Result<AccountCard> {
    let card = ctx
        .catalog_item(id)?
        .data_draft::<engine::cash::BankAccountData>()
        .strict()?;
    // saturate: if the card has no city, the line is filled in by hand
    let city = card.bank_city.unwrap_or_default();
    Ok(AccountCard {
        // saturate: if the card has no SWIFT, the line is filled in by hand
        swift: card.swift.map(|b| b.to_string()).unwrap_or_default(),
        city: city.trim().to_string(),
    })
}

/// [`ForeignRequisites`] of a payment from an account in `currency`; `None` for the hryvnia.
fn foreign_requisites(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    org: &Party,
    payer: &Side,
    payee: &Side,
    payer_city: String,
    currency: &str,
) -> Result<Option<ForeignRequisites>> {
    if currency == engine::info::UAH {
        return Ok(None);
    }
    // saturate: an IBAN shorter than its country code prints no country
    let country_of_iban = payer.iban.get(..2).unwrap_or_default().to_uppercase();
    let payer_bank_country = engine::core_catalogs::country_card(ctx, &country_of_iban)?
        .map(|c| c.name)
        // saturate: a country code outside the catalog (or the set of the countries not loaded)
        // prints as the code of the IBAN
        .unwrap_or(country_of_iban);
    let payee_country = match doc.header.read(BankPaymentOp::F.counterparty)? {
        Some(r) => match ctx.catalog_item_opt(&r.id())? {
            Some(c) => engine::core_catalogs::counterparty_country(&c.data)?,
            None => None,
        }
        // saturate: a counterparty without a country (or no longer in the catalog) prints blank, to
        // fill in by hand
        .unwrap_or_default(),
        None => String::new(),
    };
    let charges = match doc.header.read(BankPaymentHeader::F.charges)? {
        Some(c) => c.code().to_string(),
        None => String::new(),
    };
    Ok(Some(ForeignRequisites {
        payer_address: org.address.clone(),
        payer_bank_country,
        payer_bank_city: payer_city,
        payer_swift: payer.swift.clone(),
        payee_country,
        payee_swift: payee.swift.clone(),
        charges,
    }))
}

/// A document's payment instruction details as the form prints them (п. 37 розд. II Інструкції НБУ
/// № 163). The client-bank file gets the same details (`crate::queries::client_bank`).
pub(crate) struct Instruction {
    /// The number of the instruction: the number in the bank, else the document number.
    pub number: String,
    /// The currency of the account paid from.
    pub currency: String,
    pub payer: Side,
    pub payee: Side,
    pub amount: CurAmount,
    /// The purpose with the VAT clause ([`purpose_text`]).
    pub purpose: String,
    /// The city of the paying account's bank (for a currency instruction).
    pub payer_city: String,
    /// The operation of the document.
    pub op: Option<Op>,
}

/// [`Instruction`] of the document `doc`.
pub(crate) fn instruction(ctx: &PrintCtx<'_>, doc: &Document) -> Result<Instruction> {
    let org = ctx.organization(&doc.org, doc.date)?;
    let mut payer = Side {
        name: org.full_name.clone(),
        code: org.code.clone(),
        iban: org.iban.clone(),
        bank: org.bank.clone(),
        swift: String::new(),
    };
    let mut currency = engine::info::UAH.to_string();
    let mut payer_city = String::new();
    let h = BankPaymentHeader::F;
    if let Some(r) = doc.header.read(h.bank_account)? {
        let (iban, bank, _) = bank_account(ctx, &r.id())?;
        payer.iban = iban;
        payer.bank = bank;
        currency = Holder::of_doc(ctx, HolderKind::Bank, doc)?.currency;
        let card = card_of(ctx, &r.id())?;
        payer.swift = card.swift;
        payer_city = card.city;
    }
    let op = BankPaymentHeader::read_draft_in(&doc.header, &engine::typed::Currencies::of(ctx))
        .strict()?
        .operation
        .map(|d| d.kind().op());
    let payee = payee(ctx, doc, op, &payer)?;
    let treatment = match op {
        Some(o) if o.side().is_some() => Some(payment_vat_treatment(ctx, doc, op)?),
        _ => None,
    };
    let amount = amount_of(ctx, &BANK_PAYMENT, doc)?
        // saturate: a draft without an amount prints a zero amount in its currency (hryvnia for a malformed code)
        .unwrap_or_else(|| CurAmount::zero(Currency::parse(&currency).unwrap_or(Currency::UAH)));
    // Splits the VAT by rate for goods of several rates, into the same parts as the form's purpose.
    let parts = match treatment {
        Some(_) => vat_parts_in_amount(ctx, doc, op, amount)?,
        None => Vec::new(),
    };
    let number = first_of([
        requisite(doc, BankRequisites::F.ext_number)?,
        doc.number.clone(),
    ]);
    let purpose = purpose_text(
        doc,
        treatment.as_ref(),
        vat_in_print(ctx, doc, op, amount)?,
        &parts,
    )?;
    Ok(Instruction {
        number,
        currency,
        payer,
        payee,
        amount,
        purpose,
        payer_city,
        op,
    })
}

impl PrintForm for PaymentInstruction {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(PAYMENT_INSTRUCTION, "Платіжна інструкція")
            .document(BANK_PAYMENT.code)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Платіжна інструкція";
        let doc = expect_document(input, title)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let Instruction {
            number,
            currency,
            payer,
            payee,
            amount,
            purpose,
            payer_city,
            op,
        } = instruction(ctx, doc)?;
        check_payee(op, &payee)?;
        let caption = format!("{title} № {number} від {}", format::date(doc.date));
        let mut frame = data::document_frame(ctx, doc, title);
        frame["footer"] = json!(caption);
        frame["title"] = json!(caption);
        let amount_text = if amount.currency().is_uah() {
            format::amount(amount.amount())
        } else {
            format!("{} {}", format::amount(amount.amount()), amount.currency())
        };
        let foreign = foreign_requisites(ctx, doc, &org, &payer, &payee, payer_city, &currency)?;
        let director = org.director_name.to_string();
        let accountant = org.accountant_name.to_string();
        let data = InstructionData {
            frame,
            title,
            number: &number,
            date: format::date(doc.date),
            currency: &currency,
            payer: SideData::of(&payer),
            payee: SideData::of(&payee),
            amount: amount_text,
            words: words::words(amount),
            purpose: &purpose,
            signatures: [["Керівник", &director], ["Головний бухгалтер", &accountant]],
            foreign,
        };
        Ok(PrintSource::new(
            TEMPLATE,
            serde_json::to_value(&data)?,
            format!("{title} {number} від {}", format::date(doc.date)),
        )
        .with_file("/cash.typ", crate::print::common::CASH_TYP))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    /// A payment with its purpose, the VAT of its header and its rate.
    fn doc(purpose: &str, vat: Option<&str>, rate: &str) -> Document {
        use crate::documents::money_common::shared::PaymentRate;
        let mut d = Document::new(
            BANK_PAYMENT.code,
            Id::new(),
            NaiveDate::from_ymd_opt(2026, 3, 10).unwrap(),
        );
        let f = MoneyShared::F;
        d.header.write(f.purpose, purpose.to_string());
        if let Some(vat) = vat {
            d.header.write(f.vat_amount, vat.parse::<Amount>().unwrap());
        }
        d.header
            .write(f.vat_rate, PaymentRate::of_code(rate).expect("a rate"));
        d
    }

    #[test]
    fn purpose_gets_the_vat_clause_once() {
        let taxed = Treatment::rate("20");
        // 1 200,00 with VAT 20 %: 1 200 / 6 = 200,00
        let vat = Amount::from_int(200);
        let d = doc("Оплата за товар згідно з рах. № 5.", Some("200.00"), "20");
        assert_eq!(
            purpose_text(&d, Some(&taxed), CurAmount::new(vat, Currency::UAH), &[]).unwrap(),
            "Оплата за товар згідно з рах. № 5, у т. ч. ПДВ 20 % — 200,00 грн"
        );
        // A currency account: the VAT passed in (that of the currency amount) is printed with the
        // currency code, not the hryvnia `vatAmount` of the header (for 1 200 USD, 200,00 USD).
        assert_eq!(
            purpose_text(
                &d,
                Some(&taxed),
                CurAmount::new(Amount::from_int(150), Currency::USD),
                &[]
            )
            .unwrap(),
            "Оплата за товар згідно з рах. № 5, у т. ч. ПДВ 20 % — 150,00 USD"
        );
        let d = doc("Оплата, у т.ч. ПДВ 200,00", Some("200.00"), "20");
        assert_eq!(
            purpose_text(&d, Some(&taxed), CurAmount::new(vat, Currency::UAH), &[]).unwrap(),
            "Оплата, у т.ч. ПДВ 200,00"
        );
        // The seller is not a VAT payer: «без ПДВ»; an exempt operation names the exemption.
        let d = doc("Оплата послуг", None, "NON_PAYER");
        assert_eq!(
            purpose_text(
                &d,
                Some(&Treatment::rate("NON_PAYER")),
                CurAmount::new(Amount::ZERO, Currency::UAH),
                &[]
            )
            .unwrap(),
            "Оплата послуг, без ПДВ"
        );
        let d = doc("Оплата послуг", None, "EXEMPT");
        assert_eq!(
            purpose_text(
                &d,
                Some(&Treatment::rate("EXEMPT")),
                CurAmount::new(Amount::ZERO, Currency::UAH),
                &[]
            )
            .unwrap(),
            "Оплата послуг, без ПДВ (звільнено від оподаткування ПДВ)"
        );
        let d = doc("Комісія банку", None, "EXEMPT");
        assert_eq!(
            purpose_text(&d, None, CurAmount::new(Amount::ZERO, Currency::UAH), &[]).unwrap(),
            "Комісія банку"
        );
    }

    #[test]
    fn purpose_names_the_vat_of_each_rate() {
        let part = |rate: &str, gross: i64, vat: &str| RatePart {
            rate: rate.into(),
            gross: Amount::from_int(gross),
            vat: vat.parse().unwrap(),
        };
        let taxed = Treatment::rate("20");
        // The header by its typed fields: the purpose and the rate are what `purpose_text` reads.
        let mut d = Document::new(
            "cash.bank_payment",
            Id::new(),
            NaiveDate::from_ymd_opt(2026, 3, 10).unwrap(),
        );
        d.header.write(
            BankRequisites::F.purpose,
            "Оплата за накладною № 15".to_string(),
        );
        d.header
            .write(BankPaymentOp::F.vat_rate, engine::vat::VatRate::Twenty);
        // 113,50 split 120 : 107 → 60,00 (20 %: 10,00) and 53,50 (7 %: 3,50). The parts come in
        // code order («20» < «7»), and 14 % is printed between them.
        let parts = [part("20", 60, "10.00"), part("7", 53, "3.50")];
        assert_eq!(
            purpose_text(
                &d,
                Some(&taxed),
                CurAmount::new("13.50".parse().unwrap(), Currency::UAH),
                &parts
            )
            .unwrap(),
            "Оплата за накладною № 15, у т. ч. ПДВ 20 % — 10,00 грн, 7 % — 3,50 грн"
        );
        let parts = [
            part("14", 57, "7.00"),
            part("20", 60, "10.00"),
            part("7", 53, "3.50"),
        ];
        assert_eq!(
            purpose_text(
                &d,
                Some(&taxed),
                CurAmount::new("20.50".parse().unwrap(), Currency::USD),
                &parts
            )
            .unwrap(),
            "Оплата за накладною № 15, у т. ч. ПДВ 20 % — 10,00 USD, 14 % — 7,00 USD, 7 % — 3,50 USD"
        );
        // One part with VAT (the other exempt): the clause of its rate, the VAT of the amount.
        let parts = [part("20", 60, "10.00"), part("EXEMPT", 50, "0")];
        assert_eq!(
            purpose_text(
                &d,
                Some(&taxed),
                CurAmount::new("10.00".parse().unwrap(), Currency::UAH),
                &parts
            )
            .unwrap(),
            "Оплата за накладною № 15, у т. ч. ПДВ 20 % — 10,00 грн"
        );
    }
}
