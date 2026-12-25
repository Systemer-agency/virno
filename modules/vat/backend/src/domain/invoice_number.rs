//! The number of a tax invoice or of an adjustment as ЄРПН writes it: «порядковий номер … містить
//! лише цифрові значення (не повинен містити літер чи інших символів) та складається з двох
//! частин», «не може починатись на "0"» (п. 6 Порядку № 1307) — the sequential number (`HNUM`, up
//! to 7 digits) and after the fraction the code of the operation (`HNUM1`). An accountant types it
//! from a paper of the supplier, often with a prefix or zeros («ВН-00807»), so two numbers are
//! compared by what the register keeps of them and never as texts.

/// What ЄРПН keeps of a number: with the supplier, the kind of the document and its date it is one
/// document («не допускається складання … за однією датою податкових накладних з однаковим
/// порядковим номером», п. 6 Порядку № 1307).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct InvoiceNumber {
    /// The digits of the sequential number without the zeros in front.
    sequence: String,
    /// The part after the fraction («5» of «807/5»), blank — none: 807 and 807/5 are two
    /// documents.
    code: String,
    /// The text has nothing but the digits before the fraction.
    digits_only: bool,
}

/// How two numbers name one document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SameNumber {
    /// Digits only, equal but for the zeros in front: one document.
    Exact,
    /// The digits are equal, one of the texts has letters or another prefix («ВН-00807» and
    /// «807»): most likely one document — no number of the register has them.
    Alike,
}

impl InvoiceNumber {
    /// Reads a number as typed: the last group of digits before the fraction is the sequential
    /// number. `None`: no digits.
    pub fn read(text: &str) -> Option<InvoiceNumber> {
        let text = text.trim();
        let (head, code) = match text.split_once('/') {
            Some((head, code)) => (head.trim(), code.trim()),
            None => (text, ""),
        };
        let digits = |c: char| c.is_ascii_digit();
        let group = head
            .rsplit(|c: char| !digits(c))
            .find(|part| !part.is_empty())?;
        let sequence = group.trim_start_matches('0');
        if sequence.is_empty() {
            return None;
        }
        Some(InvoiceNumber {
            sequence: sequence.to_string(),
            code: code.trim_start_matches('0').to_lowercase(),
            digits_only: head.chars().all(digits),
        })
    }

    /// Whether the text is a number the register can have: 1…9 999 999 without zeros in front and
    /// a code of one digit 2…7 after the fraction (`HNUM`, `HNUM1` of J1201016; п. 6 Порядку
    /// № 1307 names 5, 6 and 7, the older codes stay in the schema).
    pub fn is_of_register(text: &str) -> bool {
        let (head, code) = match text.trim().split_once('/') {
            Some((head, code)) => (head, Some(code)),
            None => (text.trim(), None),
        };
        (1..=7).contains(&head.len())
            && head.bytes().all(|b| b.is_ascii_digit())
            && !head.starts_with('0')
            && code.is_none_or(|c| matches!(c.as_bytes(), [b'2'..=b'7']))
    }

    /// How this number and `other` name one document (`None`: two documents).
    pub fn same(&self, other: &InvoiceNumber) -> Option<SameNumber> {
        if self.sequence != other.sequence || self.code != other.code {
            return None;
        }
        Some(if self.digits_only && other.digits_only {
            SameNumber::Exact
        } else {
            SameNumber::Alike
        })
    }

    /// [`InvoiceNumber::same`] of two texts; two equal texts are one number whatever they hold.
    pub fn compare(a: &str, b: &str) -> Option<SameNumber> {
        if a.trim() == b.trim() {
            return Some(SameNumber::Exact);
        }
        InvoiceNumber::read(a)?.same(&InvoiceNumber::read(b)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_compared_by_what_the_register_keeps() {
        use SameNumber::{Alike, Exact};
        for (a, b, expected) in [
            ("807", "807", Some(Exact)),
            ("807", "0807", Some(Exact)),
            ("807", " 807 ", Some(Exact)),
            ("807", "ВН-00807", Some(Alike)),
            ("ВН-00807", "вн 807", Some(Alike)),
            ("ВН-00807", "ВН-00807", Some(Exact)),
            ("807/5", "ВН-00807/5", Some(Alike)),
            // The code after the fraction is a part of the number.
            ("807", "807/5", None),
            ("807/6", "807/5", None),
            ("8071", "807/1", None),
            ("807", "808", None),
            // No digits: only the same text.
            ("б/н", "б/н", Some(Exact)),
            ("б/н", "807", None),
            ("", "807", None),
        ] {
            assert_eq!(InvoiceNumber::compare(a, b), expected, "«{a}» і «{b}»");
            assert_eq!(InvoiceNumber::compare(b, a), expected, "«{b}» і «{a}»");
        }
    }

    #[test]
    fn a_number_of_the_register_is_digits_and_a_code() {
        for good in ["1", "807", "9999999", "807/5", "12/7"] {
            assert!(InvoiceNumber::is_of_register(good), "{good}");
        }
        for bad in [
            "",
            "0",
            "0807",
            "ВН-00807",
            "10000000",
            "807/",
            "807/1",
            "807/55",
            "б/н",
        ] {
            assert!(!InvoiceNumber::is_of_register(bad), "{bad}");
        }
    }
}
