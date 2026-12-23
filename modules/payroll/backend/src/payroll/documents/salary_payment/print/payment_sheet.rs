//! `payroll.payment_sheet` — «Платіжна відомість», document `payroll.salary_payment`: the amounts paid to the
//! employees with their signatures (cash desk) or their IBAN (bank).

use std::collections::BTreeMap;

use engine::cash::BankAccountData;
use engine::prelude::*;
use engine::typed::{FieldSet, TypedRow};

use crate::payroll::documents::salary_payment::{PAYMENTS, PaymentMethod, SalaryPaymentHeader};
use print::data::{self, Align, Col, Table};
use print::{format, words};

use crate::hr::Employee;
use crate::hr::Timeline;
use crate::payroll::documents::salary_payment::PAYMENT_DOC;
use crate::print::common::{expect_document, position_text, source, terms_on};

pub const PAYMENT_SHEET: &str = "payroll.payment_sheet";

const PAYMENT_SHEET_TYP: &str = include_str!("../../../../../templates/payment_sheet.typ");

/// Width of the IBAN column of a bank payment sheet: 29 characters in 8 pt with the insets.
const IBAN_MM: u32 = 50;

/// «Платіжна відомість».
pub struct PaymentSheet;

impl PrintForm for PaymentSheet {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(PAYMENT_SHEET, "Платіжна відомість")
            .document(PAYMENT_DOC)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Платіжна відомість")?;
        let title = "Платіжна відомість";
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = SalaryPaymentHeader::read_draft(&doc.header).strict()?;
        let cash = h.method == Some(PaymentMethod::Cash);
        // One line per employee in the order of the document (661 and 663 together).
        let mut order: Vec<Id> = Vec::new();
        let mut amounts: BTreeMap<Id, Amount> = BTreeMap::new();
        for r in doc.table_draft(PAYMENTS).strict()? {
            let Some(emp) = r.employee.map(|e| e.id()) else {
                continue;
            };
            if !amounts.contains_key(&emp) {
                order.push(emp);
            }
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            *amounts.entry(emp).or_insert(Amount::ZERO) += r.amount.unwrap_or_default();
        }
        let mut table = Table::new(if cash {
            vec![
                Col::center("№ з/п"),
                Col::center("Табельний номер"),
                Col::text("Прізвище, ім'я, по батькові", 1),
                Col::text("Посада", 1),
                Col::number("Сума, грн"),
                Col::fixed("Підпис про одержання", 34, Align::Left),
            ]
        } else {
            vec![
                Col::center("№ з/п"),
                Col::center("Табельний номер"),
                Col::text("Прізвище, ім'я, по батькові", 1),
                Col::center("РНОКПП"),
                // Leaves room to write the 29 characters of an IBAN by hand when the card has none.
                Col::fixed("Номер рахунку (IBAN)", IBAN_MM, Align::Center),
                Col::number("Сума, грн"),
            ]
        });
        let mut total = Amount::ZERO;
        for (i, id) in order.iter().enumerate() {
            let emp = Employee::load(ctx, id)?;
            let a = amounts[id];
            total += a;
            let mut cells = vec![(i + 1).to_string(), emp.code.clone(), emp.name.clone()];
            if cash {
                let tl = Timeline::load(ctx, &doc.org, &emp)?;
                let terms = terms_on(&tl, &emp, doc.date);
                let (position, _) = position_text(ctx, terms.position.or(emp.position))?;
                cells.extend([position, format::amount(a), String::new()]);
            } else {
                cells.extend([emp.rnokpp.clone(), emp.iban.clone(), format::amount(a)]);
            }
            table.row(cells);
        }
        let mut cells = vec![String::new(), String::new(), "Разом".to_string()];
        if cash {
            cells.extend([String::new(), format::amount(total), String::new()]);
        } else {
            cells.extend([String::new(), String::new(), format::amount(total)]);
        }
        table.bold_row(cells);
        table.fit_width(data::PORTRAIT_WIDTH_MM);

        let period = h
            .period
            .map(|p| format!("за {}", format::period(p)))
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            .unwrap_or_default();
        let (holder, holder_line) = if cash {
            let desk = match h.cash_desk {
                Some(id) => ctx.repr(&id.id().to_string())?,
                None => String::new(),
            };
            (desk, String::new())
        } else {
            match h.bank_account {
                Some(id) => {
                    let item = ctx.catalog_item(&id.id())?;
                    let iban = item.data.text_at(BankAccountData::F.iban)?;
                    let bank = item.data.text_at(BankAccountData::F.bank_name)?;
                    let mut line = String::new();
                    if !iban.is_empty() {
                        line = format!("IBAN {iban}");
                        if !bank.is_empty() {
                            line.push_str(&format!(" у {bank}"));
                        }
                    }
                    (item.name, line)
                }
                None => (String::new(), String::new()),
            }
        };
        let based_on = match doc.based_on {
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            Some(b) => ctx.document_title(&b)?.unwrap_or_default(),
            None => String::new(),
        };
        let words = words::words_uah(total);
        let signatures = if cash {
            json!([
                data::signature(
                    "Виплату здійснив",
                    "Касир",
                    &engine::kernel::SignatoryName::BLANK
                ),
                data::signature("Перевірив", "Головний бухгалтер", &org.accountant_name),
            ])
        } else {
            // An outgoing payment register: approved by the head.
            json!([
                data::signature("Керівник", data::head_position(&org), &org.director_name),
                data::signature("Перевірив", "Головний бухгалтер", &org.accountant_name),
                data::signature(
                    "Відомість склав",
                    "Бухгалтер",
                    &engine::kernel::SignatoryName::BLANK
                ),
            ])
        };
        let data = json!({
            "frame": data::document_frame(ctx, doc, title),
            "title": title,
            "number": doc.number,
            "date": format::date_long(doc.date),
            "org": org,
            "cash": cash,
            "subtitle": if cash {
                format!("на виплату заробітної плати з каси {period}")
            } else {
                format!("на перерахування заробітної плати на поточні рахунки працівників {period}")
            },
            "holder": holder,
            "holderLine": holder_line,
            "basedOn": based_on,
            "approval": [
                data::signature("", data::head_position(&org), &org.director_name),
                data::signature("", "Головний бухгалтер", &org.accountant_name),
            ],
            "lines": table.to_json(),
            "count": order.len(),
            "total": format::amount(total),
            "words": words,
            "signatures": signatures,
            "comment": doc.comment.trim(),
        });
        Ok(source(
            PAYMENT_SHEET_TYP,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
