//! «Заява на купівлю (продаж) іноземної валюти», the default print form of «Купівля валюти»
//! (`cash.currency_purchase`) and «Продаж валюти» (`cash.currency_sale`).
//!
//! Since 2019 each bank sets its own application form (Положення про заходи захисту та визначення
//! порядку здійснення окремих операцій в іноземній валюті, постанова Правління НБУ від 02.01.2019
//! № 2). This form has the details that banks require: the applicant (name, ЄДРПОУ, address,
//! phone), the bank, the currency (letter and numeric code, name), the amount in figures and in
//! words, the rate limit (not above / not below), the hryvnia equivalent, the purpose, the account
//! to debit and the account to credit, the bank commission, the signatures of the director and the
//! chief accountant, and the bank's marks.

use engine::cash::BankAccountData;
use engine::core_catalogs::CurrencyData;
use engine::kinds::BankAccount;
use engine::prelude::*;
use engine::typed::{Currencies, Kind, Ref, TypedRow};
use serde::Serialize;

/// The data of the application template.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ApplicationData<'a> {
    frame: Value,
    purchase: bool,
    title: &'a str,
    number: &'a str,
    date: String,
    bank: String,
    applicant: &'a Party,
    currency_code: String,
    currency_numeric: String,
    currency_name: String,
    amount: String,
    words: String,
    rate: String,
    uah_amount: String,
    uah_words: String,
    commission: String,
    purpose: String,
    debit_iban: String,
    debit_bank: String,
    credit_iban: String,
    credit_bank: String,
    fee_iban: String,
    signatures: [[&'a str; 2]; 2],
}
use kernel::CurAmount;
use print::{data, format, words};

use crate::documents::currency_exchange::Entered;
use crate::documents::currency_purchase::model::CurrencyPurchase;
use crate::documents::currency_sale::model::CurrencySale;

use crate::print::common::{bank_account, date_quoted, expect_document};

/// Code of the form.
pub const CURRENCY_APPLICATION: &str = "cash.currency_application";

const TEMPLATE: &str = include_str!("../../../../templates/currency_application.typ");

/// «Заява на купівлю (продаж) іноземної валюти».
pub struct CurrencyApplication;

/// An account line: «UA… у АТ «…», МФО …».
fn account_text(ctx: &PrintCtx<'_>, account: Option<Ref<BankAccount>>) -> Result<(String, String)> {
    let Some(account) = account else {
        return Ok((String::new(), String::new()));
    };
    let (iban, bank, mfo) = bank_account(ctx, &account.id())?;
    let mut bank_line = bank.clone();
    if !mfo.is_empty() {
        bank_line = if bank_line.is_empty() {
            format!("МФО {mfo}")
        } else {
            format!("{bank_line}, МФО {mfo}")
        };
    }
    Ok((iban, bank_line))
}

/// The payment purpose of the exchange; empty if blank.
fn purpose_of(ctx: &PrintCtx<'_>, doc: &Document) -> Result<String> {
    use engine::typed::FieldSet;
    let currencies = Currencies::of(ctx);
    let purpose = if doc.doc_type == CurrencySale::CODE {
        crate::documents::currency_sale::model::CurrencySaleHeader::read_draft_in(
            &doc.header,
            &currencies,
        )
        .strict()?
        .purpose
    } else {
        crate::documents::currency_purchase::model::CurrencyPurchaseHeader::read_draft_in(
            &doc.header,
            &currencies,
        )
        .strict()?
        .purpose
    };
    // saturate: a blank text field of a draft prints blank, to be filled in by hand
    Ok(purpose.unwrap_or_default())
}

impl PrintForm for CurrencyApplication {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            CURRENCY_APPLICATION,
            "Заява на купівлю (продаж) іноземної валюти",
        )
        .document(CurrencyPurchase::CODE)
        .document(CurrencySale::CODE)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Заява на купівлю (продаж) іноземної валюти")?;
        let purchase = doc.doc_type == CurrencyPurchase::CODE;
        let title = if purchase {
            "Заява на купівлю іноземної валюти"
        } else {
            "Заява на продаж іноземної валюти"
        };
        let org = ctx.organization(&doc.org, doc.date)?;
        // The amounts as entered (a draft prints too), the currency amount in the currency of the
        // currency account.
        let e = Entered::of(ctx, doc)?;
        let currency_account = e.currency_account;
        let uah_account = e.bank_account;
        let (code, numeric, cur_name) = match currency_account {
            Some(a) => match ctx
                .catalog_item(&a.id())?
                .data
                .read(BankAccountData::F.currency)?
            {
                Some(c) => {
                    let item = ctx.catalog_item(&c.id())?;
                    let card = CurrencyData::F;
                    // saturate: a currency without its numeric code prints the line blank
                    let numeric = item.data.read(card.numeric_code)?.unwrap_or_default();
                    let name = match item.data.read(card.full_name)? {
                        Some(name) if !name.is_empty() => name,
                        _ => item.name.clone(),
                    };
                    (item.code.clone(), numeric, name)
                }
                None => Default::default(),
            },
            None => Default::default(),
        };
        let (cur_iban, cur_bank) = account_text(ctx, currency_account)?;
        let (uah_iban, uah_bank) = account_text(ctx, uah_account)?;
        // The bank executing the operation: the bank of the currency account.
        let bank = match currency_account.or(uah_account) {
            Some(a) => bank_account(ctx, &a.id())?.1,
            None => String::new(),
        };
        let amount: CurAmount = e.cur;
        let (rate, uah, commission) = (e.rate, e.uah, e.commission);
        // The bank commission is debited from the hryvnia account.
        let fee_iban = uah_iban.clone();
        let (debit, credit) = if purchase {
            ((uah_iban, uah_bank), (cur_iban, cur_bank))
        } else {
            ((cur_iban, cur_bank), (uah_iban, uah_bank))
        };
        let director = org.director_name.to_string();
        let accountant = org.accountant_name.to_string();
        let data = ApplicationData {
            frame: data::document_frame(ctx, doc, title),
            purchase,
            title,
            number: &doc.number,
            date: date_quoted(doc.date),
            bank,
            applicant: &org,
            currency_code: code,
            currency_numeric: numeric,
            currency_name: cur_name,
            amount: format::amount(amount.amount()),
            words: words::words(amount),
            rate: format::rate(rate),
            uah_amount: format::amount(uah),
            uah_words: words::words_uah(uah),
            commission: format::amount_or_blank(commission),
            purpose: purpose_of(ctx, doc)?,
            debit_iban: debit.0,
            debit_bank: debit.1,
            credit_iban: credit.0,
            credit_bank: credit.1,
            fee_iban,
            signatures: [["Керівник", &director], ["Головний бухгалтер", &accountant]],
        };
        Ok(PrintSource::new(
            TEMPLATE,
            serde_json::to_value(&data)?,
            data::document_file_name(title, doc),
        )
        .with_file("/cash.typ", crate::print::common::CASH_TYP))
    }
}
