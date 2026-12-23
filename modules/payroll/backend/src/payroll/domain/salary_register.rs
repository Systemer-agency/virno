//! The register file of a salary project (like «Відомість на виплату зарплати в банк» → «Реєстр для
//! зарплатного проєкту» in BAS): a CSV with the separator `;` and a line per employee (the number,
//! the full name, the РНОКПП, the card (current) account and the amount). No norm sets the file
//! format: every bank of a salary project takes its own, so the columns and their headers come from
//! a template on the bank account card ([`parse_template`]); a blank template is the general format
//! ([`RegisterColumn::GENERAL`]). Pure functions with unit tests.

use engine::prelude::*;

/// A line of the register: one employee.
#[derive(Debug, Clone, PartialEq)]
pub struct RegisterLine {
    /// The line number, starting at 1.
    pub number: usize,
    /// The tab number of the card.
    pub tab_number: String,
    /// «Прізвище Ім'я По батькові».
    pub name: String,
    pub rnokpp: String,
    /// The card (current) account of the employee, IBAN.
    pub iban: String,
    pub amount: Amount,
}

/// A column of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterColumn {
    Number,
    TabNumber,
    FullName,
    Surname,
    GivenName,
    Patronymic,
    Rnokpp,
    Iban,
    Amount,
}

impl RegisterColumn {
    /// Every column a template may name.
    pub const ALL: [RegisterColumn; 9] = [
        RegisterColumn::Number,
        RegisterColumn::TabNumber,
        RegisterColumn::FullName,
        RegisterColumn::Surname,
        RegisterColumn::GivenName,
        RegisterColumn::Patronymic,
        RegisterColumn::Rnokpp,
        RegisterColumn::Iban,
        RegisterColumn::Amount,
    ];

    /// The columns of the general format (a blank template): the details of the printed register.
    pub const GENERAL: [RegisterColumn; 5] = [
        RegisterColumn::Number,
        RegisterColumn::FullName,
        RegisterColumn::Rnokpp,
        RegisterColumn::Iban,
        RegisterColumn::Amount,
    ];

    /// The column's name in a template and, by default, in the file header.
    pub const fn name(self) -> &'static str {
        match self {
            RegisterColumn::Number => "Номер",
            RegisterColumn::TabNumber => "ТабельнийНомер",
            RegisterColumn::FullName => "ПІБ",
            RegisterColumn::Surname => "Прізвище",
            RegisterColumn::GivenName => "Ім'я",
            RegisterColumn::Patronymic => "ПоБатькові",
            RegisterColumn::Rnokpp => "РНОКПП",
            RegisterColumn::Iban => "IBAN",
            RegisterColumn::Amount => "Сума",
        }
    }

    fn value(self, l: &RegisterLine) -> String {
        let part = |i: usize| {
            let mut words = l.name.split_whitespace();
            match i {
                // saturate: a one-word name has no given name, so the column is blank
                0 | 1 => words.nth(i).unwrap_or_default().to_string(),
                // A two-word patronymic stays whole.
                _ => words.skip(2).collect::<Vec<_>>().join(" "),
            }
        };
        match self {
            RegisterColumn::Number => l.number.to_string(),
            RegisterColumn::TabNumber => l.tab_number.clone(),
            RegisterColumn::FullName => l.name.clone(),
            RegisterColumn::Surname => part(0),
            RegisterColumn::GivenName => part(1),
            RegisterColumn::Patronymic => part(2),
            RegisterColumn::Rnokpp => l.rnokpp.clone(),
            RegisterColumn::Iban => l.iban.clone(),
            // Hryvnias with kopecks after a point: a bank that reads digits without a point as
            // kopecks reads the same sum.
            RegisterColumn::Amount => l.amount.to_string(),
        }
    }
}

/// A column of a template with the header the bank reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateColumn {
    pub column: RegisterColumn,
    pub header: String,
}

/// The list of the column names, for the messages and the hint of the template.
pub fn column_names() -> String {
    RegisterColumn::ALL
        .iter()
        .map(|c| c.name())
        .collect::<Vec<_>>()
        .join(";")
}

/// The columns of a template: `Колонка` or `Колонка=Заголовок` separated by `;`, in the bank's
/// order (`ПІБ=FIO;IBAN=IBAN;Сума=SUM`: the file header carries the bank's own name of the column).
/// A blank template is the general format. An unknown column or an empty header is an error that
/// lists the allowed names.
pub fn parse_template(template: &str) -> Result<Vec<TemplateColumn>, String> {
    let entries: Vec<&str> = template
        .split(';')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .collect();
    if entries.is_empty() {
        return Ok(RegisterColumn::GENERAL
            .iter()
            .map(|c| TemplateColumn {
                column: *c,
                header: c.name().to_string(),
            })
            .collect());
    }
    let mut out = Vec::new();
    for entry in entries {
        let (name, header) = match entry.split_once('=') {
            Some((n, h)) => (n.trim(), Some(h.trim())),
            None => (entry, None),
        };
        let Some(column) = RegisterColumn::ALL
            .iter()
            .find(|c| c.name().to_lowercase() == name.to_lowercase())
        else {
            return Err(format!(
                "Невідома колонка «{name}» у шаблоні реєстру; можливі: {}",
                column_names()
            ));
        };
        let header = match header {
            Some("") => {
                return Err(format!(
                    "Порожній заголовок колонки «{name}» у шаблоні реєстру: після «=» напишіть назву колонки, яку читає банк"
                ));
            }
            Some(h) => h.to_string(),
            None => column.name().to_string(),
        };
        out.push(TemplateColumn {
            column: *column,
            header,
        });
    }
    Ok(out)
}

/// A field of the CSV file: on one line, quoted when it has the separator or a quote.
fn csv_field(v: &str) -> String {
    let v = v.split_whitespace().collect::<Vec<_>>().join(" ");
    if v.contains([';', '"']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

/// The text of the CSV file: the header, then a line per employee. The separator is `;`, lines end
/// with CR LF, and there is no total line (the bank sums the lines itself).
pub fn csv(columns: &[TemplateColumn], lines: &[RegisterLine]) -> String {
    let mut text = String::new();
    let header: Vec<String> = columns.iter().map(|c| csv_field(&c.header)).collect();
    text.push_str(&header.join(";"));
    text.push_str("\r\n");
    for l in lines {
        let row: Vec<String> = columns
            .iter()
            .map(|c| csv_field(&c.column.value(l)))
            .collect();
        text.push_str(&row.join(";"));
        text.push_str("\r\n");
    }
    text
}

/// The text in windows-1251. `Err` holds the first character that the code page lacks.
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

    fn line(n: usize, name: &str, amount: i64) -> RegisterLine {
        RegisterLine {
            number: n,
            tab_number: format!("{n:05}"),
            name: name.into(),
            rnokpp: "3000000102".into(),
            iban: "UA213223130000026007233566001".into(),
            amount: Amount::from_int(amount),
        }
    }

    #[test]
    fn the_general_format() {
        let columns = parse_template("").unwrap();
        let text = csv(&columns, &[line(1, "Петренко Петро Петрович", 15_400)]);
        assert_eq!(
            text,
            "Номер;ПІБ;РНОКПП;IBAN;Сума\r\n1;Петренко Петро Петрович;3000000102;UA213223130000026007233566001;15400.00\r\n"
        );
    }

    #[test]
    fn a_template_with_the_headers_of_the_bank() {
        let columns =
            parse_template(" Прізвище ; ім'я;ПоБатькові;iban=CARD_IBAN; Сума = SUM ;").unwrap();
        assert_eq!(columns.len(), 5);
        let text = csv(&columns, &[line(1, "Огли-Заде Алі Нур Огли", 100)]);
        assert_eq!(
            text,
            "Прізвище;Ім'я;ПоБатькові;CARD_IBAN;SUM\r\nОгли-Заде;Алі;Нур Огли;UA213223130000026007233566001;100.00\r\n"
        );
    }

    #[test]
    fn unknown_columns_and_empty_headers_are_errors() {
        let e = parse_template("ПІБ;Картка").unwrap_err();
        assert!(e.starts_with("Невідома колонка «Картка» у шаблоні реєстру; можливі: Номер;"));
        let e = parse_template("Сума=").unwrap_err();
        assert!(e.starts_with("Порожній заголовок колонки «Сума»"));
    }

    #[test]
    fn fields_with_the_separator_are_quoted() {
        let columns = parse_template("ПІБ").unwrap();
        let text = csv(&columns, &[line(1, "Ім'я; \"з лапками\"", 1)]);
        assert_eq!(text, "ПІБ\r\n\"Ім'я; \"\"з лапками\"\"\"\r\n");
    }

    #[test]
    fn windows_1251_refuses_what_it_has_not() {
        assert_eq!(windows_1251("Ґанок їжак").unwrap().len(), 10);
        assert_eq!(windows_1251("Ok ✓"), Err('✓'));
    }
}
