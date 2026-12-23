//! The file of payment instructions for a client-bank, the reverse of the statement import
//! (`crate::statement::parser`). No norm sets the format of the file; the payment instruction
//! itself has its required details (Інструкція НБУ № 163, розд. II п. 37: the number and the date,
//! the payer and its account, the amount, the purpose, the payee, its code and its account). There
//! are two formats: «1С — Клієнт банку» (`1CClientBankExchange`, text in windows-1251) by default,
//! and CSV by the template of the bank.
//!
//! This module is pure: `crate::queries::client_bank` reads the documents into [`PaymentOrder`].

use kernel::{Amount, Date};

/// The signature of the first line of a `1CClientBankExchange` file.
pub const SIGNATURE: &str = "1CClientBankExchange";

/// The kind of the document section of a payment instruction in `1CClientBankExchange`.
pub const SECTION: &str = "Платежное поручение";

/// A party of a payment instruction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Party {
    pub name: String,
    /// ЄДРПОУ / РНОКПП.
    pub code: String,
    pub iban: String,
    pub bank: String,
}

impl Party {
    /// The МФО of the bank from a Ukrainian IBAN (`UA` + 2 check digits + 6 digits of the bank);
    /// blank for any other IBAN.
    pub fn mfo(&self) -> String {
        let iban: String = self.iban.chars().filter(|c| !c.is_whitespace()).collect();
        match (iban.get(..2), iban.get(4..10)) {
            (Some(country), Some(mfo))
                if country.eq_ignore_ascii_case("UA")
                    && mfo.chars().all(|c| c.is_ascii_digit()) =>
            {
                mfo.to_string()
            }
            _ => String::new(),
        }
    }
}

/// A payment instruction as it goes into the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentOrder {
    pub number: String,
    pub date: Date,
    pub amount: Amount,
    pub payer: Party,
    pub payee: Party,
    pub purpose: String,
}

/// The header of a `1CClientBankExchange` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHeader {
    /// The program that wrote the file.
    pub sender: String,
    /// The day the file is written.
    pub created: Date,
    pub from: Date,
    pub to: Date,
    /// The account the payments are made from.
    pub account: String,
}

fn date(d: Date) -> String {
    d.format("%d.%m.%Y").to_string()
}

/// A value of one line: the line breaks of a text become spaces (a line is a key and a value).
fn one_line(v: &str) -> String {
    v.split(['\r', '\n'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The text of a `1CClientBankExchange` file (format version 1.02) with the payment instructions.
/// It uses the keys that the statement import of chekchek reads back and that the banks of Ukraine
/// accept (`…ОКПО`, `…МФО`, `…Банк1`); lines end with CR LF.
pub fn one_c(header: &FileHeader, orders: &[PaymentOrder]) -> String {
    let mut lines: Vec<String> = vec![
        SIGNATURE.to_string(),
        "ВерсияФормата=1.02".to_string(),
        "Кодировка=Windows".to_string(),
        format!("Отправитель={}", one_line(&header.sender)),
        "Получатель=".to_string(),
        format!("ДатаСоздания={}", date(header.created)),
        format!("ДатаНачала={}", date(header.from)),
        format!("ДатаКонца={}", date(header.to)),
        format!("РасчСчет={}", one_line(&header.account)),
        format!("Документ={SECTION}"),
    ];
    for o in orders {
        lines.push(format!("СекцияДокумент={SECTION}"));
        lines.push(format!("Номер={}", one_line(&o.number)));
        lines.push(format!("Дата={}", date(o.date)));
        lines.push(format!("Сумма={}", o.amount));
        for (role, p) in [("Плательщик", &o.payer), ("Получатель", &o.payee)] {
            lines.push(format!("{role}Счет={}", one_line(&p.iban)));
            lines.push(format!("{role}={}", one_line(&p.name)));
            lines.push(format!("{role}ОКПО={}", one_line(&p.code)));
            lines.push(format!("{role}Банк1={}", one_line(&p.bank)));
            lines.push(format!("{role}МФО={}", p.mfo()));
        }
        lines.push(format!("НазначениеПлатежа={}", one_line(&o.purpose)));
        lines.push("КонецДокумента".to_string());
    }
    lines.push("КонецФайла".to_string());
    let mut text = lines.join("\r\n");
    text.push_str("\r\n");
    text
}

/// A column of the CSV file. Its name is the name in the template of the bank account card and the
/// file header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsvColumn {
    Number,
    Date,
    Amount,
    PayerName,
    PayerCode,
    PayerIban,
    PayerBank,
    PayerMfo,
    PayeeName,
    PayeeCode,
    PayeeIban,
    PayeeBank,
    PayeeMfo,
    Purpose,
}

impl CsvColumn {
    /// Every column, in the order of the default template.
    pub const ALL: [CsvColumn; 14] = [
        CsvColumn::Number,
        CsvColumn::Date,
        CsvColumn::Amount,
        CsvColumn::PayerName,
        CsvColumn::PayerCode,
        CsvColumn::PayerIban,
        CsvColumn::PayerBank,
        CsvColumn::PayerMfo,
        CsvColumn::PayeeName,
        CsvColumn::PayeeCode,
        CsvColumn::PayeeIban,
        CsvColumn::PayeeBank,
        CsvColumn::PayeeMfo,
        CsvColumn::Purpose,
    ];

    /// The name of the column in a template and in the file header.
    pub const fn name(self) -> &'static str {
        match self {
            CsvColumn::Number => "Номер",
            CsvColumn::Date => "Дата",
            CsvColumn::Amount => "Сума",
            CsvColumn::PayerName => "Платник",
            CsvColumn::PayerCode => "КодПлатника",
            CsvColumn::PayerIban => "РахунокПлатника",
            CsvColumn::PayerBank => "БанкПлатника",
            CsvColumn::PayerMfo => "МФОПлатника",
            CsvColumn::PayeeName => "Отримувач",
            CsvColumn::PayeeCode => "КодОтримувача",
            CsvColumn::PayeeIban => "РахунокОтримувача",
            CsvColumn::PayeeBank => "БанкОтримувача",
            CsvColumn::PayeeMfo => "МФООтримувача",
            CsvColumn::Purpose => "Призначення",
        }
    }

    fn value(self, o: &PaymentOrder) -> String {
        match self {
            CsvColumn::Number => o.number.clone(),
            CsvColumn::Date => date(o.date),
            CsvColumn::Amount => o.amount.to_string(),
            CsvColumn::PayerName => o.payer.name.clone(),
            CsvColumn::PayerCode => o.payer.code.clone(),
            CsvColumn::PayerIban => o.payer.iban.clone(),
            CsvColumn::PayerBank => o.payer.bank.clone(),
            CsvColumn::PayerMfo => o.payer.mfo(),
            CsvColumn::PayeeName => o.payee.name.clone(),
            CsvColumn::PayeeCode => o.payee.code.clone(),
            CsvColumn::PayeeIban => o.payee.iban.clone(),
            CsvColumn::PayeeBank => o.payee.bank.clone(),
            CsvColumn::PayeeMfo => o.payee.mfo(),
            CsvColumn::Purpose => o.purpose.clone(),
        }
    }
}

/// The list of the column names, for the messages and the hint of the template.
pub fn column_names() -> String {
    CsvColumn::ALL
        .iter()
        .map(|c| c.name())
        .collect::<Vec<_>>()
        .join(";")
}

/// The columns of a template: names separated by `;` (or `,`), in the order the bank wants. A blank
/// template means the default, every column ([`CsvColumn::ALL`]). An unknown name is an error that
/// lists the allowed names.
pub fn parse_template(template: &str) -> Result<Vec<CsvColumn>, String> {
    let names: Vec<&str> = template
        .split([';', ','])
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .collect();
    if names.is_empty() {
        return Ok(CsvColumn::ALL.to_vec());
    }
    let mut out = Vec::new();
    for n in names {
        match CsvColumn::ALL
            .iter()
            .find(|c| c.name().eq_ignore_ascii_case(n))
        {
            Some(c) => out.push(*c),
            None => {
                return Err(format!(
                    "Невідома колонка «{n}» у шаблоні CSV; можливі: {}",
                    column_names()
                ));
            }
        }
    }
    Ok(out)
}

/// A field of the CSV file: quoted when it has the separator, a quote or a line break.
fn csv_field(v: &str) -> String {
    let v = one_line(v);
    if v.contains([';', '"']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

/// The text of the CSV file: the header with the names of the columns, then a line per payment
/// instruction; the separator `;`, lines end with CR LF.
pub fn csv(columns: &[CsvColumn], orders: &[PaymentOrder]) -> String {
    let mut text = String::new();
    let header: Vec<&str> = columns.iter().map(|c| c.name()).collect();
    text.push_str(&header.join(";"));
    text.push_str("\r\n");
    for o in orders {
        let row: Vec<String> = columns.iter().map(|c| csv_field(&c.value(o))).collect();
        text.push_str(&row.join(";"));
        text.push_str("\r\n");
    }
    text
}

/// The text in windows-1251; `Err` holds the first character that the code page does not have.
pub fn windows_1251(text: &str) -> Result<Vec<u8>, char> {
    if let Some(c) = text.chars().find(|c| {
        let mut buf = [0u8; 4];
        let (_, _, unmappable) = encoding_rs::WINDOWS_1251.encode(c.encode_utf8(&mut buf));
        unmappable
    }) {
        return Err(c);
    }
    let (bytes, _, _) = encoding_rs::WINDOWS_1251.encode(text);
    Ok(bytes.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().expect("date")
    }

    fn order() -> PaymentOrder {
        PaymentOrder {
            number: "15".into(),
            date: d("2026-01-15"),
            amount: Amount::from_int(12_000),
            payer: Party {
                name: "ТОВ «Тест»".into(),
                code: "30000015".into(),
                iban: "UA933000010000026001000000001".into(),
                bank: "АТ «Демо Банк»".into(),
            },
            payee: Party {
                name: "ТОВ «Постачальник»".into(),
                code: "42000001".into(),
                iban: "UA143000030000026007000000021".into(),
                bank: String::new(),
            },
            purpose: "Оплата; у т. ч. ПДВ 20 % — 2 000,00 грн\nрядок".into(),
        }
    }

    #[test]
    fn the_mfo_is_the_bank_code_of_a_ukrainian_iban() {
        assert_eq!(order().payer.mfo(), "300001");
        let p = Party {
            iban: "DE89370400440532013000".into(),
            ..Party::default()
        };
        assert_eq!(p.mfo(), "");
    }

    #[test]
    fn the_one_c_file_has_a_section_per_instruction() {
        let header = FileHeader {
            sender: "chekchek".into(),
            created: d("2026-01-31"),
            from: d("2026-01-15"),
            to: d("2026-01-15"),
            account: "UA933000010000026001000000001".into(),
        };
        let text = one_c(&header, &[order(), order()]);
        assert!(text.starts_with("1CClientBankExchange\r\nВерсияФормата=1.02\r\n"));
        assert_eq!(
            text.matches("СекцияДокумент=Платежное поручение").count(),
            2
        );
        assert!(text.contains("\r\nСумма=12000.00\r\n"));
        assert!(text.contains("\r\nПолучательОКПО=42000001\r\n"));
        assert!(text.contains("\r\nПлательщикМФО=300001\r\n"));
        // A line break of the purpose does not break the file.
        assert!(
            text.contains(
                "\r\nНазначениеПлатежа=Оплата; у т. ч. ПДВ 20 % — 2 000,00 грн рядок\r\n"
            )
        );
        assert!(text.ends_with("КонецФайла\r\n"));
    }

    #[test]
    fn the_csv_follows_the_template() {
        let cols = parse_template("Дата; Сума ;РахунокОтримувача;Призначення").expect("template");
        let text = csv(&cols, &[order()]);
        assert_eq!(
            text,
            "Дата;Сума;РахунокОтримувача;Призначення\r\n15.01.2026;12000.00;UA143000030000026007000000021;\"Оплата; у т. ч. ПДВ 20 % — 2 000,00 грн рядок\"\r\n"
        );
        assert_eq!(parse_template("  ").expect("blank").len(), 14);
        let err = parse_template("Дата;Банк").expect_err("unknown");
        assert!(err.starts_with("Невідома колонка «Банк» у шаблоні CSV; можливі: Номер;Дата;"));
    }

    #[test]
    fn windows_1251_has_the_ukrainian_letters_but_not_everything() {
        let bytes = windows_1251("Ґанок «Їжак» — №").expect("encodable");
        assert_eq!(bytes.len(), 16);
        assert_eq!(windows_1251("ok ✓"), Err('✓'));
    }
}
