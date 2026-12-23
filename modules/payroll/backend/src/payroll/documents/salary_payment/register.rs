//! The salary project register of a bank payment («Відомість на виплату зарплати в банк» → «Реєстр
//! для зарплатного проєкту» in BAS). It holds the organization and its account, the bank and the
//! salary project contract (from the bank account card,
//! [`crate::payroll::extensions::salary_project`]), and one line per employee of the document: the
//! full name, the РНОКПП, the employee's card account (the field «Поточний рахунок (IBAN)» of the
//! employee card) and the total of the employee's rows. The printed register
//! ([`super::print::bank_register`]) and the file (`payroll.bankRegister.export`) read the same
//! data.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::FieldSet;

// The card of the employee through the facade the document already reads (`super`).
use super::{Employee, PAYMENTS, PaymentMethod, SalaryPaymentHeader};
use crate::payroll::domain::salary_register::RegisterLine;
use crate::payroll::extensions::salary_project::salary_project;

/// The register of a payment.
#[derive(Debug, Clone)]
pub struct BankRegister {
    /// The organization with the details of the payment's account.
    pub org: Party,
    /// The name of the payment's bank account.
    pub account_name: String,
    pub contract_number: String,
    pub contract_date: Option<Date>,
    /// The file template from the account card (blank: the general format).
    pub template: String,
    pub period: Option<Period>,
    pub lines: Vec<RegisterLine>,
    pub total: Amount,
    /// The employees whose card has no account or an invalid one, as «ПІБ» or «ПІБ (IBAN … …)».
    pub without_account: Vec<String>,
}

impl BankRegister {
    /// The error of a register with employees without an account: the bank does not credit a
    /// line without a card account, so the file is not made.
    pub fn require_accounts(&self) -> Result<()> {
        if self.without_account.is_empty() {
            return Ok(());
        }
        Err(Error::business(format!(
            "Не заповнено або хибний поточний рахунок (IBAN) у картці працівника: {}. Заповніть поле «Поточний рахунок (IBAN)» на вкладці «Розрахунки» картки або виплатіть цим працівникам окремо",
            self.without_account.join("; ")
        )))
    }
}

/// The register of the salary payment `doc` (a payment through the bank with a bank account).
pub fn bank_register(ctx: &PrintCtx<'_>, doc: &Document) -> Result<BankRegister> {
    let h = SalaryPaymentHeader::read_draft(&doc.header).strict()?;
    if h.method != Some(PaymentMethod::Bank) {
        return Err(Error::business(
            "Реєстр зарплатного проєкту складається для виплати «Через банк»; виплата з каси друкує платіжну відомість",
        ));
    }
    let Some(account) = h.bank_account else {
        return Err(Error::field(
            SalaryPaymentHeader::F.bank_account.name(),
            "Оберіть банківський рахунок, з якого виплачується зарплата: реєстр складається для банку цього рахунку",
        ));
    };
    let account = ctx.catalog_item(&account.id())?;
    let org = ctx.organization_with_account(&doc.org, doc.date, &account)?;
    let project = salary_project(&account)?;
    // One line per employee in the order of the document (661, 663 and 685 together), like the
    // payment sheet.
    let mut order: Vec<Id> = Vec::new();
    let mut amounts: BTreeMap<Id, Amount> = BTreeMap::new();
    for r in doc.table_draft(PAYMENTS).strict()? {
        let Some(emp) = r.employee.map(|e| e.id()) else {
            continue;
        };
        if !amounts.contains_key(&emp) {
            order.push(emp);
        }
        // saturate: a row without a sum adds nothing (posting rejects such a row anyway)
        *amounts.entry(emp).or_insert(Amount::ZERO) += r.amount.unwrap_or_default();
    }
    let mut lines = Vec::new();
    let mut total = Amount::ZERO;
    let mut without_account = Vec::new();
    for id in &order {
        let amount = amounts[id];
        if !amount.is_positive() {
            continue;
        }
        let emp = Employee::load(ctx, id)?;
        if emp.iban.is_empty() {
            without_account.push(emp.name.clone());
        } else if kernel::requisites::check_iban(&emp.iban).is_err() {
            without_account.push(format!("{} (IBAN {} хибний)", emp.name, emp.iban));
        }
        total += amount;
        lines.push(RegisterLine {
            number: lines.len() + 1,
            tab_number: emp.code.clone(),
            name: emp.name.clone(),
            rnokpp: emp.rnokpp.clone(),
            iban: emp.iban.clone(),
            amount,
        });
    }
    if lines.is_empty() {
        return Err(Error::business(
            "У виплаті немає рядків із сумою: реєстр для банку порожній",
        ));
    }
    Ok(BankRegister {
        org,
        account_name: account.name,
        contract_number: project.number,
        contract_date: project.date,
        template: project.template,
        period: h.period,
        lines,
        total,
        without_account,
    })
}
