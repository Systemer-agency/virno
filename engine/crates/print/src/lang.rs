//! Forms printed in Ukrainian, English or both (`PrintFormMeta::multilingual`). This module gives a
//! form its texts in the language of [`PrintCtx::language`]: titles, frames, file names, amounts in
//! words, dates and signatures.
//!
//! **Law.** Primary documents are drawn up in Ukrainian; a document in a foreign language needs an
//! ordered authentic translation into Ukrainian (Положення про документальне забезпечення записів у
//! бухгалтерському обліку, наказ МФУ від 24.05.1995 № 88, п. 1.4,
//! <https://zakon.rada.gov.ua/laws/show/z0168-95>). A bilingual form holds the Ukrainian text, with
//! every mandatory detail of Art. 9 of Law 996-XIV, and its English translation in one document,
//! which satisfies п. 1.4. An English-only copy of a primary document is an additional copy for the
//! counterparty and is marked as such ([`ADDITIONAL_COPY`]). A reconciliation act and an invoice
//! are not primary documents, so they may be printed in English freely.
//!
//! In a bilingual form, short labels are joined by « / » («Постачальник / Supplier»), and long
//! texts are paragraphs that the template lays out side by side (`texts` of `lib.typ`).

use chrono::{Datelike, NaiveDate};
use engine::{Document, Party, PrintCtx, PrintLanguage};
use kernel::{Amount, CurAmount, Month, SignatoryName};
use serde_json::{Value, json};

use crate::{data, format, words};

/// The mark of an English-only copy of a primary document (Положення № 88 п. 1.4).
pub const ADDITIONAL_COPY: &str = "ADDITIONAL COPY (translation). The primary document is the Ukrainian or bilingual copy: \
     Regulation No. 88 of the Ministry of Finance of Ukraine, paragraph 1.4";

/// A short label in the language: `uk`, `en` or `uk / en`.
pub fn t(l: PrintLanguage, uk: &str, en: &str) -> String {
    match l {
        PrintLanguage::Uk => uk.to_string(),
        PrintLanguage::En => en.to_string(),
        PrintLanguage::UkEn if uk == en => uk.to_string(),
        PrintLanguage::UkEn => format!("{uk} / {en}"),
    }
}

/// A value that has an English variant: two lines (`uk\nen`) in a bilingual form, one of the two
/// otherwise. An empty English variant falls back to the Ukrainian one.
pub fn lines(l: PrintLanguage, uk: &str, en: &str) -> String {
    let en = if en.trim().is_empty() { uk } else { en };
    match l {
        PrintLanguage::Uk => uk.to_string(),
        PrintLanguage::En => en.to_string(),
        PrintLanguage::UkEn if uk == en => uk.to_string(),
        PrintLanguage::UkEn => format!("{uk}\n{en}"),
    }
}

/// The paragraphs of a long text: `[uk]`, `[en]` or `[uk, en]`.
pub fn paragraphs(l: PrintLanguage, uk: String, en: String) -> Vec<String> {
    match l {
        PrintLanguage::Uk => vec![uk],
        PrintLanguage::En => vec![en],
        PrintLanguage::UkEn => vec![uk, en],
    }
}

const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A date for English titles: `15 October 2026`.
pub fn date_long_en(d: NaiveDate) -> String {
    format!(
        "{} {} {}",
        d.day(),
        MONTHS_EN[usize::from(Month::of(d).index0())],
        d.year()
    )
}

/// A document or contract number for an English text: the Cyrillic prefix is transliterated into
/// Latin letters («РП-000001» → «RP-000001», постанова КМУ № 55), so a foreign reader can read and
/// quote it. The Ukrainian text keeps the number as it is.
pub fn number_en(number: &str) -> String {
    kernel::translit::latin(number)
}

/// An amount in the form's language: `21,000.00` in an English form, `21 000,00` otherwise. A
/// bilingual form has a single table, the Ukrainian one, so its English sentences call
/// [`format::amount_en`] themselves.
pub fn amount(l: PrintLanguage, a: Amount) -> String {
    match l {
        PrintLanguage::En => format::amount_en(a),
        PrintLanguage::Uk | PrintLanguage::UkEn => format::amount(a),
    }
}

/// [`amount`], or an empty string for zero.
pub fn amount_or_blank(l: PrintLanguage, a: Amount) -> String {
    if a.is_zero() {
        String::new()
    } else {
        amount(l, a)
    }
}

/// A quantity in the language of a form ([`amount`]).
pub fn qty(l: PrintLanguage, q: kernel::Qty) -> String {
    match l {
        PrintLanguage::En => format::qty_en(q),
        PrintLanguage::Uk | PrintLanguage::UkEn => format::qty(q),
    }
}

/// A price in the language of a form ([`amount`]).
pub fn price(l: PrintLanguage, p: kernel::Price) -> String {
    match l {
        PrintLanguage::En => format::price_en(p),
        PrintLanguage::Uk | PrintLanguage::UkEn => format::price(p),
    }
}

/// The title lines of a document: «Рахунок на оплату № РП-1 від 15 жовтня 2026 р.» and / or
/// «Invoice No. RP-1 dated 15 October 2026».
pub fn title_lines(
    l: PrintLanguage,
    uk: &str,
    en: &str,
    number: &str,
    date: NaiveDate,
) -> Vec<String> {
    let num = |word: &str, number: &str| {
        if number.trim().is_empty() {
            String::new()
        } else {
            format!(" {word} {number}")
        }
    };
    let ua = format!("{uk}{} від {}", num("№", number), format::date_long(date));
    let en = format!(
        "{en}{} dated {}",
        num("No.", &number_en(number)),
        date_long_en(date)
    );
    paragraphs(l, ua, en)
}

/// The English caption of a document: `Invoice No. RP-000001 dated 15.10.2026`.
pub fn caption_en(en: &str, doc: &Document) -> String {
    let mut s = en.to_string();
    if !doc.number.is_empty() {
        s.push_str(&format!(" No. {}", number_en(&doc.number)));
    }
    s.push_str(&format!(" dated {}", format::date(doc.date)));
    s
}

/// The page frame of a multilingual form: the frame of [`data::Frame`] with the language of
/// the page (`frame.lang` of `lib.typ`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Frame {
    #[serde(flatten)]
    pub frame: data::Frame,
    pub lang: &'static str,
}

/// The page frame of a multilingual document form: [`Frame`] and the mark of an English-only
/// copy of a primary document (`copyNote`, `null` for the other copies).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentFrame {
    #[serde(flatten)]
    pub frame: Frame,
    pub copy_note: Option<&'static str>,
}

impl DocumentFrame {
    /// Builds the frame: the caption and the document-state watermark in the form's language, the
    /// page language, and, for an English-only copy of a primary document (`primary`), its mark.
    pub fn new(ctx: &PrintCtx<'_>, doc: &Document, uk: &str, en: &str, primary: bool) -> Self {
        let l = ctx.language();
        let caption = match l {
            PrintLanguage::Uk => data::document_caption(uk, doc),
            PrintLanguage::En => caption_en(en, doc),
            PrintLanguage::UkEn => data::document_caption(uk, doc),
        };
        let watermark = data::watermark(ctx, doc).map(|w| match w {
            data::DRAFT_WATERMARK => t(l, w, "NOT POSTED"),
            data::DELETED_WATERMARK => t(l, w, "MARKED FOR DELETION"),
            other => other.to_string(),
        });
        DocumentFrame {
            frame: Frame {
                frame: data::Frame {
                    title: caption.clone(),
                    footer: caption,
                    watermark,
                    landscape: false,
                    paper: None,
                },
                lang: l.code(),
            },
            copy_note: (primary && l == PrintLanguage::En).then_some(ADDITIONAL_COPY),
        }
    }

    pub fn to_json(&self) -> Value {
        data::json_of(self)
    }
}

impl Frame {
    /// The frame of a multilingual report form.
    pub fn report(l: PrintLanguage, caption: &str, landscape: bool) -> Self {
        Frame {
            frame: data::Frame {
                title: caption.to_string(),
                footer: caption.to_string(),
                watermark: None,
                landscape,
                paper: None,
            },
            lang: l.code(),
        }
    }

    pub fn to_json(&self) -> Value {
        data::json_of(self)
    }
}

/// The page frame of a multilingual document form, as the JSON of [`DocumentFrame::new`]: the
/// caption and the document-state watermark in the form's language, the page language and the mark
/// of an English-only copy of a primary document (`primary`).
pub fn document_frame(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    uk: &str,
    en: &str,
    primary: bool,
) -> Value {
    DocumentFrame::new(ctx, doc, uk, en, primary).to_json()
}

/// The page frame of a multilingual report form. The JSON form of [`Frame::report`].
pub fn report_frame(l: PrintLanguage, caption: &str, landscape: bool) -> Value {
    Frame::report(l, caption, landscape).to_json()
}

/// The file name of a document form: «Рахунок на оплату РП-1 від 15.10.2026», «Invoice RP-1 dated
/// 15.10.2026», «Рахунок на оплату (Invoice) РП-1 від 15.10.2026».
pub fn document_file_name(l: PrintLanguage, uk: &str, en: &str, doc: &Document) -> String {
    match l {
        PrintLanguage::Uk => data::document_file_name(uk, doc),
        PrintLanguage::UkEn => data::document_file_name(&format!("{uk} ({en})"), doc),
        PrintLanguage::En => {
            let mut s = en.to_string();
            if !doc.number.is_empty() {
                s.push_str(&format!(" {}", number_en(&doc.number)));
            }
            s.push_str(&format!(" dated {}", format::date(doc.date)));
            s
        }
    }
}

/// Paragraphs as the JSON of the form: one string, or the array `[uk, en]` of a bilingual form
/// (`texts`, `amount-words` of `lib.typ` take both).
pub fn text_value(paragraphs: Vec<String>) -> Value {
    if paragraphs.len() == 1 {
        json!(paragraphs[0])
    } else {
        json!(paragraphs)
    }
}

/// The amount in words in its own currency: `[uk]`, `[en]` or both lines.
pub fn words(l: PrintLanguage, amount: CurAmount) -> Vec<String> {
    paragraphs(l, words::words(amount), words::words_en(amount))
}

/// The amount in words in its own currency, lowercase for use inside a sentence: (uk, en).
pub fn words_lower(amount: CurAmount) -> (String, String) {
    (words::words_lower(amount), words::words_en_lower(amount))
}

/// The English position of the head of the organization: «Director», «Individual entrepreneur».
pub fn head_position_en(party: &Party) -> &'static str {
    if data::is_entrepreneur(party) {
        "Individual entrepreneur"
    } else {
        "Director"
    }
}

/// The head of the organization signing for `role` in the language: the position and the name
/// in Ukrainian («Директор», «Андрій КРАВЕЦЬ»), in English («Director», «Andrii KRAVETS») or both.
pub fn head_signature(l: PrintLanguage, role_uk: &str, role_en: &str, party: &Party) -> Value {
    data::signature(
        &t(l, role_uk, role_en),
        &lines(l, data::head_position(party), head_position_en(party)),
        &signatory(l, &party.director_name, &party.director_name_en),
    )
}

/// The name under a signature in the form's language: «Ірина КЕЙСЕНКО», «Iryna KEISENKO» or both
/// ([`SignatoryName::with_latin`]); the Ukrainian name if the Latin one is blank.
pub fn signatory(l: PrintLanguage, uk: &SignatoryName, en: &SignatoryName) -> SignatoryName {
    match l {
        PrintLanguage::Uk => uk.clone(),
        PrintLanguage::En if en.is_empty() => uk.clone(),
        PrintLanguage::En => en.clone(),
        PrintLanguage::UkEn => uk.with_latin(en),
    }
}

/// The chief accountant signing for `role`; `None` for an individual entrepreneur without an
/// accountant (as `mod-trade` `accountant_signature`).
pub fn accountant_signature(
    l: PrintLanguage,
    role_uk: &str,
    role_en: &str,
    party: &Party,
) -> Option<Value> {
    if data::is_entrepreneur(party) && party.accountant.trim().is_empty() {
        return None;
    }
    Some(data::signature(
        &t(l, role_uk, role_en),
        &lines(l, "Головний бухгалтер", "Chief Accountant"),
        &signatory(l, &party.accountant_name, &party.accountant_name_en),
    ))
}

/// A blank signature of the other party for `role` (signed by hand).
pub fn blank_signature(l: PrintLanguage, role_uk: &str, role_en: &str) -> Value {
    data::signature(&t(l, role_uk, role_en), "", &SignatoryName::BLANK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn labels_and_titles_in_the_languages() {
        let d = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
        assert_eq!(
            t(PrintLanguage::UkEn, "Постачальник", "Supplier"),
            "Постачальник / Supplier"
        );
        assert_eq!(t(PrintLanguage::En, "Постачальник", "Supplier"), "Supplier");
        assert_eq!(t(PrintLanguage::UkEn, "IBAN", "IBAN"), "IBAN");
        assert_eq!(lines(PrintLanguage::UkEn, "послуга", ""), "послуга");
        assert_eq!(lines(PrintLanguage::En, "послуга", ""), "послуга");
        assert_eq!(
            lines(PrintLanguage::UkEn, "послуга", "service"),
            "послуга\nservice"
        );
        assert_eq!(date_long_en(d), "15 October 2026");
        assert_eq!(
            title_lines(
                PrintLanguage::UkEn,
                "Рахунок на оплату",
                "Invoice",
                "РП-000001",
                d
            ),
            vec![
                "Рахунок на оплату № РП-000001 від 15 жовтня 2026 р.".to_string(),
                "Invoice No. RP-000001 dated 15 October 2026".to_string(),
            ]
        );
        assert_eq!(number_en("РН-000002"), "RN-000002");
        assert_eq!(number_en("WL-1"), "WL-1");
        let a: Amount = "21000.5".parse().unwrap();
        assert_eq!(amount(PrintLanguage::En, a), "21,000.50");
        assert_eq!(amount(PrintLanguage::UkEn, a), "21 000,50");
        let usd = CurAmount::new("2000".parse().unwrap(), kernel::Currency::USD);
        assert_eq!(
            words(PrintLanguage::UkEn, usd),
            vec![
                "Дві тисячі доларів США 00 центів".to_string(),
                "Two thousand US dollars and 00 cents".to_string(),
            ]
        );
        assert_eq!(
            words(PrintLanguage::En, usd),
            vec!["Two thousand US dollars and 00 cents".to_string()]
        );
        assert_eq!(
            words_lower(usd),
            (
                "дві тисячі доларів США 00 центів".to_string(),
                "two thousand US dollars and 00 cents".to_string()
            )
        );
    }
}
