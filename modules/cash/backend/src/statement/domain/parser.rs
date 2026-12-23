//! Parser of the `1CClientBankExchange` exchange format (обмін з клієнт-банком).
//!
//! The file is a list of `Key=Value` lines:
//!
//! ```text
//! 1CClientBankExchange
//! ВерсияФормата=1.02
//! Кодировка=Windows
//! РасчСчет=UA…
//! СекцияРасчСчет
//! НачальныйОстаток=…
//! КонецРасчСчет
//! СекцияДокумент=Платежное поручение
//! Номер=…
//! Дата=05.03.2026
//! Сумма=1200.00
//! ПлательщикСчет=UA…
//! …
//! КонецДокумента
//! КонецФайла
//! ```
//!
//! Encodings: UTF-8 (with or without BOM), Windows-1251 (`Кодировка=Windows`) and CP866
//! (`Кодировка=DOS`). Key aliases used by Ukrainian banks (`…ОКПО`, `…ЄДРПОУ`, `Платник…`,
//! `Отримувач…`) are accepted.

use std::collections::{HashMap, HashSet};

use engine::core_catalogs::BankAccountRef;
use engine::prelude::*;

/// A party of a payment (payer or payee).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Party {
    pub name: String,
    /// ЄДРПОУ / РНОКПП.
    pub code: String,
    pub iban: String,
    pub bank: String,
    pub bank_code: String,
}

impl Party {
    /// The party's account as payment details: a checked IBAN (`kernel::Iban`: ISO 13616, MOD
    /// 97-10). A blank or wrong IBAN gives `None`: what the bank wrote there is not evidence of who
    /// the party is (a mistyped digit could name another account).
    pub fn account(&self) -> Option<BankAccountRef> {
        // saturate: an account in the file that does not parse counts as none
        BankAccountRef::parse(&self.iban, Some(&self.bank)).ok()
    }

    /// Whether the line names an account that is not a right IBAN.
    pub fn wrong_iban(&self) -> bool {
        !self.iban.trim().is_empty() && self.account().is_none()
    }
}

/// A payment document of the statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementDoc {
    /// 1-based index of the document in the file.
    pub index: usize,
    /// Line of `СекцияДокумент` in the file (1-based).
    pub line: usize,
    /// Document kind (`Платежное поручение`, `Банковский ордер`, …).
    pub kind: String,
    pub number: String,
    pub date: Date,
    pub amount: Amount,
    pub payer: Party,
    pub payee: Party,
    pub purpose: String,
    pub debited: Option<Date>,
    pub credited: Option<Date>,
}

/// `СекцияРасчСчет`: balances and turnovers of an account for the period.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountSection {
    pub iban: String,
    pub from: Option<Date>,
    pub to: Option<Date>,
    pub opening: Option<Amount>,
    pub total_in: Option<Amount>,
    pub total_out: Option<Amount>,
    pub closing: Option<Amount>,
}

/// A parsed statement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Statement {
    /// Detected encoding: `UTF-8`, `windows-1251` or `IBM866`.
    pub encoding: String,
    pub version: String,
    pub sender: String,
    pub from: Option<Date>,
    pub to: Option<Date>,
    /// Accounts listed in the header (`РасчСчет=`).
    pub accounts: Vec<String>,
    pub sections: Vec<AccountSection>,
    pub documents: Vec<StatementDoc>,
    /// Non-fatal remarks of the file: the analysis shows each as a check of the catalogue
    /// `cash` (`crate::statement::analysis`).
    pub warnings: Vec<FileRemark>,
}

/// A non-fatal remark of a statement file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileRemark {
    /// The file does not end with `КонецФайла`: it may be cut off.
    Unfinished,
    /// Lines after `КонецФайла` (the number of the first one): they are skipped.
    AfterEnd { line: usize },
}

impl FileRemark {
    /// The text for the accountant.
    pub fn message(self) -> String {
        match self {
            FileRemark::Unfinished => {
                "Файл не завершено рядком «КонецФайла»; можливо, його обрізано".into()
            }
            FileRemark::AfterEnd { line } => {
                format!("Рядок {line}: дані після «КонецФайла» пропущено")
            }
        }
    }
}

const SIGNATURE: &str = "1CClientBankExchange";

/// Decodes the raw bytes of a statement: UTF-8 when the bytes are valid UTF-8, otherwise CP866
/// when the file declares `Кодировка=DOS`, otherwise Windows-1251.
pub fn decode(bytes: &[u8]) -> (String, &'static str) {
    // not-a-norm: technical: the signature of a file, the BOM of UTF-8
    // saturate: a file without the byte order mark stays as is
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(s) = std::str::from_utf8(bytes) {
        return (s.to_string(), "UTF-8");
    }
    let (dos, _) = encoding_rs::IBM866.decode_without_bom_handling(bytes);
    if dos
        .lines()
        .take(40)
        .any(|l| l.trim().eq_ignore_ascii_case("Кодировка=DOS"))
    {
        return (dos.into_owned(), "IBM866");
    }
    let (text, _) = encoding_rs::WINDOWS_1251.decode_without_bom_handling(bytes);
    (text.into_owned(), "windows-1251")
}

fn parse_date(value: &str, line: usize, key: &str) -> Result<Option<Date>> {
    let v = value.trim();
    if v.is_empty() {
        return Ok(None);
    }
    for fmt in ["%d.%m.%Y", "%Y-%m-%d", "%d.%m.%y"] {
        if let Ok(d) = Date::parse_from_str(v, fmt) {
            return Ok(Some(d));
        }
    }
    Err(Error::validation(format!(
        "Рядок {line}: некоректна дата «{v}» у полі «{key}» (очікується ДД.ММ.РРРР)"
    )))
}

fn parse_amount(value: &str, line: usize, key: &str) -> Result<Option<Amount>> {
    let v = value.trim();
    if v.is_empty() {
        return Ok(None);
    }
    v.parse::<Amount>().map(Some).map_err(|_| {
        Error::validation(format!(
            "Рядок {line}: некоректна сума «{v}» у полі «{key}»"
        ))
    })
}

/// Key aliases of party attributes; `{}` is replaced by the role prefix.
const NAME_KEYS: &[&str] = &["{}", "{}1", "{}Наименование", "{}Найменування"];
const CODE_KEYS: &[&str] = &[
    "{}ИНН",
    "{}ОКПО",
    "{}ЕДРПОУ",
    "{}ЄДРПОУ",
    "{}Код",
    "{}КодЄДРПОУ",
];
const IBAN_KEYS: &[&str] = &[
    "{}Счет",
    "{}РасчСчет",
    "{}IBAN",
    "{}Рахунок",
    "{}РозрахРахунок",
];
const BANK_KEYS: &[&str] = &["{}Банк1", "{}Банк"];
const BANK_CODE_KEYS: &[&str] = &["{}БИК", "{}МФО"];

fn first(map: &HashMap<String, String>, prefixes: &[&str], keys: &[&str]) -> String {
    for p in prefixes {
        for k in keys {
            let key = k.replace("{}", p);
            if let Some(v) = map.get(&key)
                && !v.trim().is_empty()
            {
                return v.trim().to_string();
            }
        }
    }
    String::new()
}

fn party(map: &HashMap<String, String>, prefixes: &[&str]) -> Party {
    Party {
        name: first(map, prefixes, NAME_KEYS),
        code: first(map, prefixes, CODE_KEYS),
        iban: first(map, prefixes, IBAN_KEYS)
            .replace(' ', "")
            .to_uppercase(),
        bank: first(map, prefixes, BANK_KEYS),
        bank_code: first(map, prefixes, BANK_CODE_KEYS),
    }
}

fn get<'a>(map: &'a HashMap<String, String>, keys: &[&str]) -> &'a str {
    keys.iter()
        .filter_map(|k| map.get(*k))
        .map(|v| v.trim())
        .find(|v| !v.is_empty())
        // saturate: a field with none of the listed keys in the file is blank
        .unwrap_or("")
}

fn finish_document(
    map: &HashMap<String, String>,
    kind: String,
    start: usize,
    index: usize,
) -> Result<StatementDoc> {
    let date_raw = get(map, &["Дата"]);
    let date = parse_date(date_raw, start, "Дата")?.ok_or_else(|| {
        Error::validation(format!(
            "Документ №{index} (рядок {start}): не заповнено поле «Дата»"
        ))
    })?;
    let amount = parse_amount(get(map, &["Сумма", "Сума"]), start, "Сумма")?.ok_or_else(|| {
        Error::validation(format!(
            "Документ №{index} (рядок {start}): не заповнено поле «Сумма»"
        ))
    })?;
    if !amount.is_positive() {
        return Err(Error::validation(format!(
            "Документ №{index} (рядок {start}): сума має бути більшою за нуль"
        )));
    }
    Ok(StatementDoc {
        index,
        line: start,
        kind,
        number: get(map, &["Номер"]).to_string(),
        date,
        amount,
        payer: party(map, &["Плательщик", "Платник"]),
        payee: party(map, &["Получатель", "Отримувач"]),
        purpose: get(
            map,
            &[
                "НазначениеПлатежа",
                "ПризначенняПлатежу",
                "НазначениеПлатежа1",
            ],
        )
        .to_string(),
        debited: parse_date(
            get(map, &["ДатаСписано", "ДатаСписання"]),
            start,
            "ДатаСписано",
        )?,
        credited: parse_date(
            get(
                map,
                &["ДатаПоступило", "ДатаЗарахування", "ДатаНадходження"],
            ),
            start,
            "ДатаПоступило",
        )?,
    })
}

fn finish_section(map: &HashMap<String, String>, start: usize) -> Result<AccountSection> {
    Ok(AccountSection {
        iban: get(map, &["РасчСчет", "Рахунок"])
            .replace(' ', "")
            .to_uppercase(),
        from: parse_date(get(map, &["ДатаНачала"]), start, "ДатаНачала")?,
        to: parse_date(get(map, &["ДатаКонца"]), start, "ДатаКонца")?,
        opening: parse_amount(get(map, &["НачальныйОстаток"]), start, "НачальныйОстаток")?,
        total_in: parse_amount(get(map, &["ВсегоПоступило"]), start, "ВсегоПоступило")?,
        total_out: parse_amount(get(map, &["ВсегоСписано"]), start, "ВсегоСписано")?,
        closing: parse_amount(get(map, &["КонечныйОстаток"]), start, "КонечныйОстаток")?,
    })
}

enum State {
    Header,
    Section(usize, HashMap<String, String>),
    Document(usize, String, HashMap<String, String>),
}

/// Parses decoded statement text.
pub fn parse_text(text: &str, encoding: &str) -> Result<Statement> {
    let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l.trim()));
    let first_line = lines.by_ref().find(|(_, l)| !l.is_empty());
    match first_line {
        Some((_, l)) if l.trim_start_matches('\u{feff}') == SIGNATURE => {}
        _ => {
            return Err(Error::validation(
                "Файл не є випискою у форматі 1CClientBankExchange: перший рядок має бути «1CClientBankExchange»",
            ));
        }
    }
    let mut st = Statement {
        encoding: encoding.to_string(),
        ..Default::default()
    };
    let mut state = State::Header;
    let mut finished = false;
    let mut header: HashMap<String, String> = HashMap::new();
    let mut listed: HashSet<String> = HashSet::new();
    for (no, line) in lines {
        if line.is_empty() {
            continue;
        }
        if finished {
            st.warnings.push(FileRemark::AfterEnd { line: no });
            break;
        }
        let (key, value) = match line.split_once('=') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => (line, ""),
        };
        state = match state {
            State::Header => match key {
                "СекцияРасчСчет" => State::Section(no, HashMap::new()),
                "СекцияДокумент" => {
                    State::Document(no, value.to_string(), HashMap::new())
                }
                "КонецФайла" => {
                    finished = true;
                    State::Header
                }
                "РасчСчет" => {
                    let iban = value.replace(' ', "").to_uppercase();
                    if !iban.is_empty() && listed.insert(iban.clone()) {
                        st.accounts.push(iban);
                    }
                    State::Header
                }
                "КонецДокумента" | "КонецРасчСчет" => {
                    return Err(Error::validation(format!(
                        "Рядок {no}: «{key}» без початку секції"
                    )));
                }
                _ => {
                    header.insert(key.to_string(), value.to_string());
                    State::Header
                }
            },
            State::Section(start, mut map) => match key {
                "КонецРасчСчет" => {
                    st.sections.push(finish_section(&map, start)?);
                    State::Header
                }
                "СекцияДокумент" | "СекцияРасчСчет" | "КонецФайла" =>
                {
                    return Err(Error::validation(format!(
                        "Рядок {start}: секцію рахунку не завершено рядком «КонецРасчСчет»"
                    )));
                }
                _ => {
                    map.insert(key.to_string(), value.to_string());
                    State::Section(start, map)
                }
            },
            State::Document(start, kind, mut map) => match key {
                "КонецДокумента" => {
                    let index = st.documents.len() + 1;
                    st.documents
                        .push(finish_document(&map, kind, start, index)?);
                    State::Header
                }
                "СекцияДокумент" | "СекцияРасчСчет" | "КонецФайла" =>
                {
                    return Err(Error::validation(format!(
                        "Рядок {start}: документ не завершено рядком «КонецДокумента»"
                    )));
                }
                _ => {
                    // Multi-line purposes repeat the key; keep the parts together.
                    match map.get_mut(key) {
                        Some(existing) if key.starts_with("Назначение") => {
                            existing.push(' ');
                            existing.push_str(value);
                        }
                        _ => {
                            map.insert(key.to_string(), value.to_string());
                        }
                    }
                    State::Document(start, kind, map)
                }
            },
        };
    }
    match state {
        State::Header => {}
        State::Section(start, _) => {
            return Err(Error::validation(format!(
                "Рядок {start}: секцію рахунку не завершено рядком «КонецРасчСчет»"
            )));
        }
        State::Document(start, _, _) => {
            return Err(Error::validation(format!(
                "Рядок {start}: документ не завершено рядком «КонецДокумента»"
            )));
        }
    }
    if !finished {
        st.warnings.push(FileRemark::Unfinished);
    }
    st.version = get(&header, &["ВерсияФормата"]).to_string();
    st.sender = get(&header, &["Отправитель"]).to_string();
    st.from = parse_date(get(&header, &["ДатаНачала"]), 0, "ДатаНачала")?;
    st.to = parse_date(get(&header, &["ДатаКонца"]), 0, "ДатаКонца")?;
    Ok(st)
}

/// Decodes and parses a statement file.
pub fn parse(bytes: &[u8]) -> Result<Statement> {
    let (text, encoding) = decode(bytes);
    parse_text(&text, encoding)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "1CClientBankExchange
ВерсияФормата=1.02
Кодировка=Windows
ДатаНачала=01.03.2026
ДатаКонца=31.03.2026
РасчСчет=UA213223130000026007233566001
СекцияРасчСчет
ДатаНачала=01.03.2026
ДатаКонца=31.03.2026
РасчСчет=UA213223130000026007233566001
НачальныйОстаток=1000.00
ВсегоПоступило=1500.00
ВсегоСписано=0.00
КонечныйОстаток=2500.00
КонецРасчСчет
СекцияДокумент=Платежное поручение
Номер=15
Дата=05.03.2026
Сумма=1500,00
ПлательщикСчет=UA903052992990004149123456789
Плательщик=ТОВ «Альфа»
ПлательщикОКПО=12345678
ПолучательСчет=UA213223130000026007233566001
Получатель=ТОВ «Тест»
НазначениеПлатежа=Оплата за товар
НазначениеПлатежа=згідно рах. №12
ДатаПоступило=05.03.2026
КонецДокумента
КонецФайла
";

    #[test]
    fn parses_sections_and_documents() {
        let st = parse_text(SAMPLE, "UTF-8").unwrap();
        assert_eq!(st.version, "1.02");
        assert_eq!(st.accounts, vec!["UA213223130000026007233566001"]);
        assert_eq!(st.sections.len(), 1);
        let s = &st.sections[0];
        assert_eq!(s.opening, Some(Amount::from_int(1000)));
        assert_eq!(s.closing, Some(Amount::from_int(2500)));
        assert_eq!(st.documents.len(), 1);
        let d = &st.documents[0];
        assert_eq!(d.number, "15");
        assert_eq!(d.amount, Amount::from_int(1500));
        assert_eq!(d.payer.code, "12345678");
        assert_eq!(d.payer.name, "ТОВ «Альфа»");
        assert_eq!(d.payee.iban, "UA213223130000026007233566001");
        assert_eq!(d.purpose, "Оплата за товар згідно рах. №12");
        assert_eq!(d.credited, Some(Date::from_ymd_opt(2026, 3, 5).unwrap()));
        assert!(st.warnings.is_empty());
    }

    #[test]
    fn rejects_foreign_files_and_broken_sections() {
        let e = parse_text("hello\nworld", "UTF-8").unwrap_err();
        assert!(e.to_string().contains("1CClientBankExchange"));
        let broken =
            "1CClientBankExchange\nСекцияДокумент=Платежное поручение\nНомер=1\nКонецФайла\n";
        let e = parse_text(broken, "UTF-8").unwrap_err();
        assert!(e.to_string().contains("КонецДокумента"), "{e}");
        let bad_amount =
            "1CClientBankExchange\nСекцияДокумент=x\nДата=01.03.2026\nСумма=12x\nКонецДокумента\n";
        let e = parse_text(bad_amount, "UTF-8").unwrap_err();
        assert!(e.to_string().contains("некоректна сума «12x»"), "{e}");
        let no_date = "1CClientBankExchange\nСекцияДокумент=x\nСумма=12\nКонецДокумента\n";
        let e = parse_text(no_date, "UTF-8").unwrap_err();
        assert!(e.to_string().contains("«Дата»"), "{e}");
        let orphan = "1CClientBankExchange\nКонецДокумента\n";
        assert!(parse_text(orphan, "UTF-8").is_err());
    }

    #[test]
    fn warns_about_truncated_file() {
        let text =
            "1CClientBankExchange\nСекцияДокумент=x\nДата=01.03.2026\nСумма=12\nКонецДокумента\n";
        let st = parse_text(text, "UTF-8").unwrap();
        assert_eq!(st.documents.len(), 1);
        assert_eq!(st.warnings.len(), 1);
    }

    #[test]
    fn decodes_windows_1251_and_dos() {
        let (bytes, _, _) = encoding_rs::WINDOWS_1251.encode(SAMPLE);
        assert!(std::str::from_utf8(&bytes).is_err());
        let (text, enc) = decode(&bytes);
        assert_eq!(enc, "windows-1251");
        assert_eq!(text, SAMPLE);
        // CP866 has no «», nor the Ukrainian «і»: the DOS sample avoids them.
        let dos_text = SAMPLE
            .replace("Кодировка=Windows", "Кодировка=DOS")
            .replace(['«', '»'], "\"")
            .replace('і', "и");
        let (bytes, _, unmappable) = encoding_rs::IBM866.encode(&dos_text);
        assert!(!unmappable);
        let (text, enc) = decode(&bytes);
        assert_eq!(enc, "IBM866");
        assert_eq!(text, dos_text);
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(SAMPLE.as_bytes());
        assert_eq!(decode(&bom), (SAMPLE.to_string(), "UTF-8"));
    }

    #[test]
    fn ukrainian_key_aliases() {
        let text = "1CClientBankExchange
СекцияДокумент=Платіжна інструкція
Номер=7
Дата=2026-03-02
Сума=10.5
ПлатникРахунок=UA11
Платник=ФОП Іваненко
ПлатникЄДРПОУ=1234567890
ОтримувачРахунок=UA22
ПризначенняПлатежу=Оплата
КонецДокумента
КонецФайла";
        let st = parse_text(text, "UTF-8").unwrap();
        let d = &st.documents[0];
        assert_eq!(d.amount, "10.50".parse().unwrap());
        assert_eq!(d.payer.code, "1234567890");
        assert_eq!(d.payer.iban, "UA11");
        assert_eq!(d.payee.iban, "UA22");
        assert_eq!(d.purpose, "Оплата");
    }
}
