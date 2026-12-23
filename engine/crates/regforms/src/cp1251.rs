//! windows-1251 encoding of DPS files (наказ № 729: «кодування windows-1251»).
//!
//! A character that CP1251 cannot represent is never replaced with «?» silently. Typographic
//! characters with an unambiguous ASCII or CP1251 counterpart are replaced by it (the Ukrainian
//! apostrophe `ʼ` U+02BC → `'`, the minus sign U+2212 → `-`, thin spaces → space); for anything
//! else the caller gets an error that names the field and the character, so the accountant can fix
//! the source text.

/// Replacement of characters outside CP1251 that have a safe counterpart. `None` = no
/// counterpart (error); `Some("")` = drop the character (zero-width characters).
pub fn substitute(c: char) -> Option<&'static str> {
    Some(match c {
        // Apostrophes and primes: the Ukrainian apostrophe is U+02BC in good typography.
        '\u{02BC}' | '\u{02B9}' | '\u{02BB}' | '\u{2032}' | '\u{FF07}' => "'",
        '\u{2033}' => "\"",
        // Hyphens and minus signs (– U+2013 and — U+2014 are in CP1251).
        '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2043}' | '\u{2212}' | '\u{FE63}'
        | '\u{FF0D}' => "-",
        '\u{2015}' => "\u{2014}",
        // Spaces (U+00A0 is in CP1251).
        '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => " ",
        // invisible characters
        '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{00AD}' => "",
        // Control characters: in CP1251, and in no XML document.
        c if forbidden_in_xml(c) => "",
        // other quotation marks
        '\u{201F}' | '\u{2E42}' | '\u{FF02}' => "\"",
        '\u{201B}' => "'",
        // Letters of Ukrainian look-alikes typed with a Latin layout are not touched: they are in
        // CP1251 anyway; ґ/Ґ are in CP1251 as well.
        _ => return None,
    })
}

/// A character that cannot be written in windows-1251.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unencodable {
    pub ch: char,
    /// Position of the character in the text (in characters).
    pub index: usize,
}

impl Unencodable {
    /// For messages: «символ «€» (U+20AC)».
    pub fn describe(&self) -> String {
        format!("символ «{}» (U+{:04X})", self.ch, u32::from(self.ch))
    }
}

/// Whether an XML document may not hold `c` in any form (XML 1.0, § 2.2 `Char`): control characters
/// other than tab and line breaks. They come with text pasted from another program.
pub fn forbidden_in_xml(c: char) -> bool {
    c < ' ' && !matches!(c, '\t' | '\n' | '\r')
}

fn encodable(c: char) -> bool {
    if forbidden_in_xml(c) {
        return false;
    }
    let mut buf = [0u8; 4];
    let s = c.encode_utf8(&mut buf);
    let (_, _, had_errors) = encoding_rs::WINDOWS_1251.encode(s);
    !had_errors
}

/// Applies [`substitute`] and checks that the text can be encoded. Returns the text to write
/// or every character without a counterpart.
pub fn prepare(text: &str) -> Result<String, Vec<Unencodable>> {
    let mut out = String::with_capacity(text.len());
    let mut bad = Vec::new();
    for (index, c) in text.chars().enumerate() {
        if encodable(c) {
            out.push(c);
        } else if let Some(s) = substitute(c) {
            out.push_str(s);
        } else {
            bad.push(Unencodable { ch: c, index });
        }
    }
    if bad.is_empty() { Ok(out) } else { Err(bad) }
}

/// Encodes text that went through [`prepare`] (every character encodable).
pub fn encode(text: &str) -> Vec<u8> {
    let (bytes, _, _) = encoding_rs::WINDOWS_1251.encode(text);
    bytes.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ukrainian_text_and_typography_are_encodable() {
        let s = "Ґанок «Їжак» — №5, Комп’ютер € …";
        assert_eq!(prepare(s).unwrap(), s);
        assert_eq!(encode("ІЇЄҐ"), vec![0xB2, 0xAF, 0xAA, 0xA5]);
    }

    #[test]
    fn substitutes_safe_counterparts() {
        assert_eq!(prepare("Комп\u{02BC}ютер").unwrap(), "Комп'ютер");
        assert_eq!(prepare("\u{2212}48").unwrap(), "-48");
        assert_eq!(prepare("1\u{2009}000").unwrap(), "1 000");
        assert_eq!(prepare("a\u{200B}b").unwrap(), "ab");
        // No XML document holds a control character.
        assert_eq!(prepare("a\u{1}\u{1F}b\u{0}").unwrap(), "ab");
        assert_eq!(prepare("a\tb\r\nc").unwrap(), "a\tb\r\nc");
    }

    #[test]
    fn reports_characters_without_counterpart() {
        let e = prepare("Café 😀").unwrap_err();
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].ch, 'é');
        assert_eq!(e[0].index, 3);
        assert_eq!(e[1].describe(), "символ «😀» (U+1F600)");
    }
}
