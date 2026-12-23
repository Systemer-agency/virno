//! `payroll.bankRegister.export {doc, encoding?}`: the register file for the salary project of a
//! «Виплата зарплати» through the bank (BAS: «Відомість на виплату зарплати в банк» → «Реєстр для
//! зарплатного проєкту»). It is a `;`-separated CSV that follows the template on the bank account
//! card (if blank, the general format «Номер;ПІБ;РНОКПП;IBAN;Сума»), in windows-1251 (default) or
//! UTF-8. Employees without a card account cause an error that names all of them: the bank does not
//! credit a line without an account.

use base64::Engine as _;
use engine::access::DocAction;
use engine::platform::encoding::FileEncoding;
use engine::prelude::*;
use engine::usecase::{Access, ErrorCode};
use schemars::JsonSchema;
use serde::Serialize;

use crate::payroll::documents::salary_payment::register::bank_register;
use crate::payroll::documents::salary_payment::{PAYMENT_DOC, SalaryPayment};
use crate::payroll::domain::salary_register::{csv, parse_template, windows_1251};

engine::input! {
    #[derive(Debug)]
    pub struct BankRegisterExportInput {
        doc: ["required", "uuid"],
        encoding: ["trim", {"one_of": FileEncoding}],
    }
}

/// A line of the register.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BankRegisterLine {
    pub number: usize,
    pub name: String,
    pub rnokpp: String,
    pub iban: String,
    pub amount: Amount,
}

/// The register file.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BankRegisterFile {
    /// `windows-1251` or `UTF-8`.
    pub encoding: String,
    /// The name to save the file under.
    pub file_name: String,
    /// The file's bytes in its encoding, as base64.
    pub content: String,
    /// The text of the file.
    pub text: String,
    /// The number of employees.
    pub count: usize,
    pub total: Amount,
    pub lines: Vec<BankRegisterLine>,
}

pub struct BankRegisterExport;

impl Query for BankRegisterExport {
    const NAME: &'static str = "payroll.bankRegister.export";
    const DESCRIPTION: &'static str =
        "Файл реєстру зарплатного проєкту для банку з виплати зарплати через банк: CSV за шаблоном";
    /// The file holds what the form «Реєстр на зарахування коштів на картрахунки працівників»
    /// prints, so it needs the print access of «Виплата зарплати» (the treasurer prints the payment
    /// and exports the register).
    const ACCESS: Access = Access::doc::<SalaryPayment>(DocAction::Print);
    /// Not a payment through the bank, no rows with an amount, employees without a card account, a
    /// wrong template on the account card, or a character outside windows-1251.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::Business, ErrorCode::NotFound];
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("doc", "Виплата зарплати"), ("encoding", "Кодування файла")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = BankRegisterExportInput;
    type Output = BankRegisterFile;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: BankRegisterExportInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<BankRegisterFile> {
        let doc = ctx.document(&input.doc)?;
        if doc.doc_type != PAYMENT_DOC {
            return Err(Error::field(
                "doc",
                "Реєстр зарплатного проєкту вивантажується з документа «Виплата зарплати»",
            ));
        }
        let encoding = input.encoding.map(|e| e.get());
        // saturate: no encoding means windows-1251, the default of Ukrainian banks (`encoding?`)
        let encoding = encoding.unwrap_or(FileEncoding::Windows1251);
        let print = PrintCtx::new(*ctx);
        let register = bank_register(&print, &doc)?;
        register.require_accounts()?;
        let columns = parse_template(&register.template).map_err(|e| {
            Error::business(format!(
                "Картка рахунку «{}», поле «Шаблон файла реєстру зарплатного проєкту»: {e}",
                register.account_name
            ))
        })?;
        let text = csv(&columns, &register.lines);
        let bytes = match encoding {
            FileEncoding::Utf8 => text.as_bytes().to_vec(),
            FileEncoding::Windows1251 => windows_1251(&text).map_err(|c| {
                Error::business(format!(
                    "Символ «{c}» не можна записати в кодуванні windows-1251: виправте ПІБ у картці працівника або оберіть кодування UTF-8"
                ))
            })?,
        };
        let digits: String = doc
            .number
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        Ok(BankRegisterFile {
            encoding: encoding.code().to_string(),
            file_name: format!("salary_register_{}_{digits}.csv", doc.date),
            content: base64::engine::general_purpose::STANDARD.encode(&bytes),
            text,
            count: register.lines.len(),
            total: register.total,
            lines: register
                .lines
                .into_iter()
                .map(|l| BankRegisterLine {
                    number: l.number,
                    name: l.name,
                    rnokpp: l.rnokpp,
                    iban: l.iban,
                    amount: l.amount,
                })
                .collect(),
        })
    }
}
