//! `payroll.bank_register`: «Реєстр на зарахування коштів на картрахунки працівників», for a
//! `payroll.salary_payment` document paid «Через банк» («Реєстр для зарплатного проєкту» in BAS).
//! It is the register that the organization hands to the bank of its salary project with the file
//! (`payroll.bankRegister.export`). It has the mandatory details of a primary document (ст. 9
//! Закону № 996-XIV): the name, the number and the date, the organization with its ЄДРПОУ, the
//! content (the account, the bank, the contract of the salary project, the month) and the amounts,
//! and the responsible persons with their signatures. An employee without a card account is printed
//! with a blank cell to fill in by hand and is named in a note under the table (the file rejects
//! such an employee, [`super::super::register::BankRegister::require_accounts`]).

use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Align, Col, Table};
use print::{format, words};
use serde::Serialize;

use crate::payroll::documents::salary_payment::register::bank_register;
use crate::payroll::documents::salary_payment::{PAYMENT_DOC, PaymentMethod, SalaryPaymentHeader};
use crate::print::common::{expect_document, source};

pub const BANK_REGISTER: &str = "payroll.bank_register";

const BANK_REGISTER_TYP: &str = include_str!("../../../../../templates/bank_register.typ");

/// The form title.
pub const TITLE: &str = "Реєстр на зарахування коштів на картрахунки працівників";

/// Width of the IBAN column: 29 characters in 8 pt with the insets (as the payment sheet).
const IBAN_MM: u32 = 50;

/// The data of the template.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RegisterData<'a> {
    frame: Value,
    title: &'a str,
    number: &'a str,
    date: String,
    subtitle: String,
    org: &'a Party,
    account: String,
    bank: String,
    contract: String,
    based_on: String,
    lines: Value,
    count: usize,
    total: String,
    words: String,
    /// The employees without a card account, under the table.
    missing: String,
    signatures: Vec<Value>,
    comment: &'a str,
}

/// «Реєстр на зарахування коштів на картрахунки працівників».
pub struct BankRegisterForm;

impl PrintForm for BankRegisterForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(BANK_REGISTER, TITLE).document(PAYMENT_DOC)
    }

    /// Only a payment through the bank.
    fn applies(&self, _ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
        let h = SalaryPaymentHeader::read_draft(&doc.header).strict()?;
        Ok(h.method == Some(PaymentMethod::Bank))
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, TITLE)?;
        let r = bank_register(ctx, doc)?;
        let mut table = Table::new(vec![
            Col::center("№ з/п"),
            Col::text("Прізвище, ім'я, по батькові", 1),
            Col::center("РНОКПП"),
            // Leaves room to write the 29 characters of an IBAN by hand when the card has none.
            Col::fixed("Номер картрахунку (IBAN)", IBAN_MM, Align::Center),
            Col::number("Сума, грн"),
        ]);
        for l in &r.lines {
            table.row(vec![
                l.number.to_string(),
                l.name.clone(),
                l.rnokpp.clone(),
                l.iban.clone(),
                format::amount(l.amount),
            ]);
        }
        table.bold_row(vec![
            String::new(),
            "Разом".to_string(),
            String::new(),
            String::new(),
            format::amount(r.total),
        ]);
        table.fit_width(data::PORTRAIT_WIDTH_MM);
        let subtitle = match r.period {
            Some(p) => format!("заробітна плата за {}", format::period(p)),
            None => String::new(),
        };
        let account = if r.org.iban.is_empty() {
            r.account_name.clone()
        } else {
            format!("IBAN {}", r.org.iban)
        };
        let bank = match (r.org.bank.is_empty(), r.org.mfo.is_empty()) {
            (false, false) => format!("{}, МФО {}", r.org.bank, r.org.mfo),
            (false, true) => r.org.bank.clone(),
            (true, false) => format!("МФО {}", r.org.mfo),
            (true, true) => String::new(),
        };
        let contract = match (r.contract_number.trim(), r.contract_date) {
            ("", None) => String::new(),
            (n, None) => format!("№ {n}"),
            ("", Some(d)) => format!("від {}", format::date(d)),
            (n, Some(d)) => format!("№ {n} від {}", format::date(d)),
        };
        let based_on = ctx.document_title(&doc.id)?.unwrap_or_else(|| {
            format!(
                "Виплата зарплати № {} від {}",
                doc.number,
                format::date(doc.date)
            )
        });
        let missing = if r.without_account.is_empty() {
            String::new()
        } else {
            format!(
                "Не заповнено або хибний картрахунок у картці працівника: {}. Банк не зарахує кошти без номера рахунку — заповніть картку перед вивантаженням файла.",
                r.without_account.join("; ")
            )
        };
        let org = &r.org;
        let data = RegisterData {
            frame: data::document_frame(ctx, doc, TITLE),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            subtitle,
            org,
            account,
            bank,
            contract,
            based_on,
            lines: table.to_json(),
            count: r.lines.len(),
            total: format::amount(r.total),
            words: words::words_uah(r.total),
            missing,
            signatures: vec![
                data::signature("Керівник", data::head_position(org), &org.director_name),
                data::signature("Перевірив", "Головний бухгалтер", &org.accountant_name),
                data::signature(
                    "Реєстр склав",
                    "Бухгалтер",
                    &engine::kernel::SignatoryName::BLANK,
                ),
                data::signature(
                    "Реєстр прийняв",
                    "Працівник банку",
                    &engine::kernel::SignatoryName::BLANK,
                ),
            ],
            comment: doc.comment.trim(),
        };
        let data = serde_json::to_value(&data)?;
        Ok(source(
            BANK_REGISTER_TYP,
            data,
            data::document_file_name("Реєстр зарплатного проєкту", doc),
        ))
    }
}
