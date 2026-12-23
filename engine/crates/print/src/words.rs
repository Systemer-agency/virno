//! Amounts in words («сума прописом»): `Одна тисяча двісті гривень 50 копійок`, with Ukrainian
//! grammatical gender and number agreement (одна/дві гривні, один/два мільйони,
//! тисяча/тисячі/тисяч, 11–19), zero, negative amounts (returns) and the currencies UAH, USD and
//! EUR; also in English ([`words_en`]: `Two thousand US dollars and 00 cents`).
//!
//! **The amount carries its currency**: [`words`] takes a [`CurAmount`] (the amount and its
//! currency as one value), and [`words_uah`] an [`Amount`], which is hryvnias by definition. A
//! separate pair of an amount and a currency code from elsewhere could print hryvnias as dollars
//! («у т. ч. ПДВ 8 250 USD» for VAT computed in hryvnias) or add amounts in several currencies
//! under one word; with the typed forms the words are always in the currency of the amount. For
//! totals in several currencies there is [`crate::totals::CurrencyTotals`], with a line in words
//! per currency.
//!
//! | typed | words |
//! |---|---|
//! | [`words`] / [`words_uah`] | `Одна тисяча двісті гривень 50 копійок` |
//! | [`words_lower`] / [`words_uah_lower`] | `одна тисяча … ` inside a sentence |
//! | [`vat_words`] / [`vat_words_uah`] | `у т. ч. ПДВ: двісті гривень 00 копійок` |
//! | [`words_en`], [`words_en_lower`], [`vat_words_en`] (and `_uah`) | `Two thousand US dollars and 00 cents` |
//!
//! There are no public string forms (an amount and a currency code apart). Only the generic
//! document form takes a code, inside this crate ([`words_of_code`], [`vat_words_of_code`]),
//! because its currency is the code of its catalog item ([`engine::fx::document_currency`]; the
//! catalog does not check the code, and an unknown one is printed as it is).

use kernel::{Amount, CurAmount, Currency};

/// Grammatical gender of a counted noun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gender {
    Masculine,
    Feminine,
    Neuter,
}

const ONES_MASCULINE: [&str; 10] = [
    "",
    "один",
    "два",
    "три",
    "чотири",
    "п'ять",
    "шість",
    "сім",
    "вісім",
    "дев'ять",
];
const TEENS: [&str; 10] = [
    "десять",
    "одинадцять",
    "дванадцять",
    "тринадцять",
    "чотирнадцять",
    "п'ятнадцять",
    "шістнадцять",
    "сімнадцять",
    "вісімнадцять",
    "дев'ятнадцять",
];
const TENS: [&str; 10] = [
    "",
    "",
    "двадцять",
    "тридцять",
    "сорок",
    "п'ятдесят",
    "шістдесят",
    "сімдесят",
    "вісімдесят",
    "дев'яносто",
];
const HUNDREDS: [&str; 10] = [
    "",
    "сто",
    "двісті",
    "триста",
    "чотириста",
    "п'ятсот",
    "шістсот",
    "сімсот",
    "вісімсот",
    "дев'ятсот",
];

/// Scale words above units: value, forms (one / two–four / many), gender.
// not-a-norm: algorithm: an amount in words — the scales of a number (thousand, million, billion, trillion), a computation, not a value of a norm
const SCALES: [(u64, [&str; 3], Gender); 4] = [
    (
        1_000_000_000_000,
        ["трильйон", "трильйони", "трильйонів"],
        Gender::Masculine,
    ),
    (
        1_000_000_000,
        ["мільярд", "мільярди", "мільярдів"],
        Gender::Masculine,
    ),
    (
        1_000_000,
        ["мільйон", "мільйони", "мільйонів"],
        Gender::Masculine,
    ),
    (1_000, ["тисяча", "тисячі", "тисяч"], Gender::Feminine),
];

/// The form a noun takes after the number `n`, from the program's single rule, [`kernel::words`].
pub use kernel::words::{counted, plural};

fn unit_word(digit: u16, gender: Gender) -> &'static str {
    match (digit, gender) {
        (1, Gender::Feminine) => "одна",
        (2, Gender::Feminine) => "дві",
        (1, Gender::Neuter) => "одне",
        (d, _) => ONES_MASCULINE[usize::from(d)],
    }
}

/// `n % 1000`, the part of a number below its smallest scale word, as `u16`: a value below 1000
/// fits whole in the two low bytes.
fn below_1000(n: u64) -> u16 {
    let [low, high, ..] = (n % 1000).to_le_bytes();
    u16::from_le_bytes([low, high])
}

/// Words of a number below 1000 (empty for 0).
fn below_thousand(n: u16, gender: Gender, out: &mut Vec<&'static str>) {
    let hundreds = n / 100;
    let rest = n % 100;
    if hundreds > 0 {
        out.push(HUNDREDS[usize::from(hundreds)]);
    }
    if (10..20).contains(&rest) {
        out.push(TEENS[usize::from(rest - 10)]);
        return;
    }
    if rest >= 20 {
        out.push(TENS[usize::from(rest / 10)]);
    }
    let ones = rest % 10;
    if ones > 0 {
        out.push(unit_word(ones, gender));
    }
}

/// Appends the words of `n` (nothing for 0).
fn push_number(n: u64, gender: Gender, out: &mut Vec<&'static str>) {
    let mut rest = n;
    for (scale, forms, scale_gender) in SCALES {
        let count = rest / scale;
        if count > 0 {
            // Counts above 999 of the largest scale are spelled with the same scale word.
            push_number(count, scale_gender, out);
            out.push(plural(count, forms));
        }
        rest %= scale;
    }
    below_thousand(below_1000(rest), gender, out);
}

/// A non-negative integer in words (lowercase), agreeing with a noun of `gender`:
/// `number_in_words(21_000, Gender::Feminine)` → `двадцять одна тисяча`.
pub fn number_in_words(n: u64, gender: Gender) -> String {
    if n == 0 {
        return "нуль".to_string();
    }
    let mut words = Vec::new();
    push_number(n, gender, &mut words);
    words.join(" ")
}

/// Names of a currency for amounts in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrencyWords {
    /// Forms of the major unit: one / two–four / many.
    pub major: [String; 3],
    pub major_gender: Gender,
    /// Forms of the minor unit (empty for currencies without known names).
    pub minor: [String; 3],
}

/// A currency the print names in words: the hryvnia (also a document without a currency), the US
/// dollar, the euro. Any other code is printed by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    Uah,
    Usd,
    Eur,
}

impl Named {
    /// The named currency of an ISO 4217 code (any case, spaces around it); an empty code is the
    /// hryvnia.
    fn parse(code: &str) -> Option<Named> {
        match code.trim().to_uppercase().as_str() {
            "" | "UAH" => Some(Named::Uah),
            "USD" => Some(Named::Usd),
            "EUR" => Some(Named::Eur),
            _ => None,
        }
    }
}

impl CurrencyWords {
    /// Names for a currency code: `UAH` (гривня, копійка), `USD` (долар США, цент), `EUR` (євро,
    /// цент). Other codes use the code itself and print the minor part as `NN/100`.
    pub fn for_code(code: &str) -> Self {
        let s = |forms: [&str; 3]| forms.map(str::to_string);
        match Named::parse(code) {
            Some(Named::Uah) => CurrencyWords {
                major: s(["гривня", "гривні", "гривень"]),
                major_gender: Gender::Feminine,
                minor: s(["копійка", "копійки", "копійок"]),
            },
            Some(Named::Usd) => CurrencyWords {
                major: s(["долар США", "долари США", "доларів США"]),
                major_gender: Gender::Masculine,
                minor: s(["цент", "центи", "центів"]),
            },
            Some(Named::Eur) => CurrencyWords {
                major: s(["євро", "євро", "євро"]),
                major_gender: Gender::Masculine,
                minor: s(["цент", "центи", "центів"]),
            },
            None => CurrencyWords {
                major: [0, 1, 2].map(|_| code.trim().to_uppercase()),
                major_gender: Gender::Masculine,
                minor: [String::new(), String::new(), String::new()],
            },
        }
    }

    /// Names of a currency ([`CurrencyWords::for_code`] of its code).
    pub fn of(currency: Currency) -> Self {
        Self::for_code(currency.as_str())
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn lower_with(amount: Amount, names: &CurrencyWords) -> String {
    let scaled = amount.to_scaled();
    let negative = scaled < 0;
    let abs = scaled.unsigned_abs();
    let units = abs / 100;
    let cents = abs % 100;
    let major_forms = [
        names.major[0].as_str(),
        names.major[1].as_str(),
        names.major[2].as_str(),
    ];
    let mut text = String::new();
    if negative {
        text.push_str("мінус ");
    }
    text.push_str(&number_in_words(units, names.major_gender));
    text.push(' ');
    text.push_str(plural(units, major_forms));
    if names.minor[0].is_empty() {
        text.push_str(&format!(" {cents:02}/100"));
    } else {
        let minor_forms = [
            names.minor[0].as_str(),
            names.minor[1].as_str(),
            names.minor[2].as_str(),
        ];
        text.push_str(&format!(" {cents:02} {}", plural(cents, minor_forms)));
    }
    text
}

/// An amount in words in the currency of a catalog code, capitalized. For the generic form of a
/// document, whose currency is the code of its catalog item: an empty code is the hryvnia, and a
/// currency without names here prints its code and the hundredths. Every other form takes [`words`]
/// / [`words_uah`].
pub(crate) fn words_of_code(amount: Amount, code: &str) -> String {
    capitalize(&lower_with(amount, &CurrencyWords::for_code(code)))
}

/// The VAT line in the currency of a catalog code; see [`words_of_code`].
pub(crate) fn vat_words_of_code(vat: Amount, code: &str) -> String {
    format!(
        "у т. ч. ПДВ: {}",
        lower_with(vat, &CurrencyWords::for_code(code))
    )
}

/// An amount in words in its own currency, capitalized: `Одна тисяча двісті доларів США 50
/// центів`; negative amounts start with `Мінус`.
pub fn words(amount: CurAmount) -> String {
    capitalize(&words_lower(amount))
}

/// [`words`] in lowercase, inside a sentence.
pub fn words_lower(amount: CurAmount) -> String {
    lower_with(amount.amount(), &CurrencyWords::of(amount.currency()))
}

/// Hryvnias in words, capitalized: `Одна тисяча двісті гривень 50 копійок`.
pub fn words_uah(amount: Amount) -> String {
    words(CurAmount::uah(amount))
}

/// [`words_uah`] in lowercase, inside a sentence.
pub fn words_uah_lower(amount: Amount) -> String {
    words_lower(CurAmount::uah(amount))
}

/// The VAT line under an amount in words, in the currency of the VAT: `у т. ч. ПДВ: двісті
/// доларів США 00 центів`.
pub fn vat_words(vat: CurAmount) -> String {
    format!("у т. ч. ПДВ: {}", words_lower(vat))
}

/// The VAT line of a VAT in hryvnias: `у т. ч. ПДВ: двісті гривень 00 копійок`.
pub fn vat_words_uah(vat: Amount) -> String {
    vat_words(CurAmount::uah(vat))
}

// --- English -----------------------------------------------------------------------

const ONES_EN: [&str; 20] = [
    "",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS_EN: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
/// Short scale (the English usage of financial documents): million, billion, trillion.
// not-a-norm: algorithm: an amount in words — the scales of a number (thousand, million, billion, trillion), a computation, not a value of a norm
const SCALES_EN: [(u64, &str); 4] = [
    (1_000_000_000_000, "trillion"),
    (1_000_000_000, "billion"),
    (1_000_000, "million"),
    (1_000, "thousand"),
];

/// Words of a number below 1000 in English («one hundred twenty-five»; empty for 0).
fn below_thousand_en(n: u16, out: &mut Vec<String>) {
    let hundreds = n / 100;
    let rest = n % 100;
    if hundreds > 0 {
        out.push(format!("{} hundred", ONES_EN[usize::from(hundreds)]));
    }
    if rest == 0 {
        return;
    }
    if rest < 20 {
        out.push(ONES_EN[usize::from(rest)].to_string());
    } else if rest.is_multiple_of(10) {
        out.push(TENS_EN[usize::from(rest / 10)].to_string());
    } else {
        // Compound numbers 21–99 take a hyphen: «twenty-one».
        out.push(format!(
            "{}-{}",
            TENS_EN[usize::from(rest / 10)],
            ONES_EN[usize::from(rest % 10)]
        ));
    }
}

fn push_number_en(n: u64, out: &mut Vec<String>) {
    let mut rest = n;
    for (scale, word) in SCALES_EN {
        let count = rest / scale;
        if count > 0 {
            push_number_en(count, out);
            out.push(word.to_string());
        }
        rest %= scale;
    }
    below_thousand_en(below_1000(rest), out);
}

/// A non-negative integer in English words (lowercase, no «and», as written on cheques and
/// invoices in US English): `number_in_words_en(1_250)` → `one thousand two hundred fifty`.
pub fn number_in_words_en(n: u64) -> String {
    if n == 0 {
        return "zero".to_string();
    }
    let mut words = Vec::new();
    push_number_en(n, &mut words);
    words.join(" ")
}

/// English names of a currency: the major unit (singular, plural) and the minor unit.
fn currency_words_en(code: &str) -> Option<([&'static str; 2], [&'static str; 2])> {
    Named::parse(code).map(|named| match named {
        Named::Uah => (["hryvnia", "hryvnias"], ["kopiyka", "kopiykas"]),
        Named::Usd => (["US dollar", "US dollars"], ["cent", "cents"]),
        Named::Eur => (["euro", "euros"], ["cent", "cents"]),
    })
}

/// Amount in English words in lowercase: `two thousand US dollars and 50 cents`; an unknown
/// currency prints its code and hundredths (`twelve GBP and 30/100`).
fn lower_en(amount: Amount, currency: &str) -> String {
    let scaled = amount.to_scaled();
    let negative = scaled < 0;
    let abs = scaled.unsigned_abs();
    let units = abs / 100;
    let cents = abs % 100;
    let mut text = String::new();
    if negative {
        text.push_str("minus ");
    }
    text.push_str(&number_in_words_en(units));
    match currency_words_en(currency) {
        Some((major, minor)) => {
            let m = if units == 1 { major[0] } else { major[1] };
            let c = if cents == 1 { minor[0] } else { minor[1] };
            text.push_str(&format!(" {m} and {cents:02} {c}"));
        }
        None => {
            text.push_str(&format!(
                " {} and {cents:02}/100",
                currency.trim().to_uppercase()
            ));
        }
    }
    text
}

/// An amount in English words in its own currency, capitalized: `Two thousand US dollars and
/// 00 cents`.
pub fn words_en(amount: CurAmount) -> String {
    capitalize(&words_en_lower(amount))
}

/// [`words_en`] in lowercase, inside a sentence.
pub fn words_en_lower(amount: CurAmount) -> String {
    lower_en(amount.amount(), amount.currency().as_str())
}

/// Hryvnias in English words: `Two thousand hryvnias and 00 kopiykas`.
pub fn words_uah_en(amount: Amount) -> String {
    words_en(CurAmount::uah(amount))
}

/// The VAT line under an amount in English words, in the currency of the VAT.
pub fn vat_words_en(vat: CurAmount) -> String {
    format!("including VAT: {}", words_en_lower(vat))
}

/// The English VAT line of a VAT in hryvnias.
pub fn vat_words_uah_en(vat: Amount) -> String {
    vat_words_en(CurAmount::uah(vat))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// The English amounts of an invoice, an act and a reconciliation act to a
    /// nonresident; hand-written expectations.
    #[test]
    fn english_amounts_in_words() {
        let en = |s: &str, c: &str| capitalize(&lower_en(s.parse().unwrap(), c));
        assert_eq!(en("0", "USD"), "Zero US dollars and 00 cents");
        assert_eq!(en("1", "USD"), "One US dollar and 00 cents");
        assert_eq!(en("2.01", "USD"), "Two US dollars and 01 cent");
        assert_eq!(en("15", "USD"), "Fifteen US dollars and 00 cents");
        assert_eq!(en("21", "USD"), "Twenty-one US dollars and 00 cents");
        assert_eq!(en("40", "USD"), "Forty US dollars and 00 cents");
        assert_eq!(en("100", "USD"), "One hundred US dollars and 00 cents");
        assert_eq!(
            en("105.50", "USD"),
            "One hundred five US dollars and 50 cents"
        );
        assert_eq!(en("2000", "USD"), "Two thousand US dollars and 00 cents");
        assert_eq!(
            en("15000", "USD"),
            "Fifteen thousand US dollars and 00 cents"
        );
        assert_eq!(
            en("18999.99", "USD"),
            "Eighteen thousand nine hundred ninety-nine US dollars and 99 cents"
        );
        assert_eq!(
            en("1001001.11", "EUR"),
            "One million one thousand one euros and 11 cents"
        );
        assert_eq!(en("1", "EUR"), "One euro and 00 cents");
        assert_eq!(
            en("747000", "UAH"),
            "Seven hundred forty-seven thousand hryvnias and 00 kopiykas"
        );
        assert_eq!(en("1.01", ""), "One hryvnia and 01 kopiyka");
        assert_eq!(
            en("2000000000", "USD"),
            "Two billion US dollars and 00 cents"
        );
        assert_eq!(
            en("-100", "USD"),
            "Minus one hundred US dollars and 00 cents"
        );
        assert_eq!(en("12.30", "gbp"), "Twelve GBP and 30/100");
        assert_eq!(
            vat_words_uah_en("200".parse().unwrap()),
            "including VAT: two hundred hryvnias and 00 kopiykas"
        );
        assert_eq!(
            number_in_words_en(999_999),
            "nine hundred ninety-nine thousand nine hundred ninety-nine"
        );
        assert_eq!(number_in_words_en(110), "one hundred ten");
        assert_eq!(number_in_words_en(1_000_000), "one million");
    }

    fn uah(s: &str) -> String {
        words_uah(s.parse().unwrap())
    }

    #[test]
    fn hryvnias_agree_in_number_and_gender() {
        assert_eq!(uah("0"), "Нуль гривень 00 копійок");
        assert_eq!(uah("1"), "Одна гривня 00 копійок");
        assert_eq!(uah("2"), "Дві гривні 00 копійок");
        assert_eq!(uah("5"), "П'ять гривень 00 копійок");
        assert_eq!(uah("11"), "Одинадцять гривень 00 копійок");
        assert_eq!(uah("12"), "Дванадцять гривень 00 копійок");
        assert_eq!(uah("21"), "Двадцять одна гривня 00 копійок");
        assert_eq!(uah("22"), "Двадцять дві гривні 00 копійок");
        assert_eq!(uah("101"), "Сто одна гривня 00 копійок");
        assert_eq!(uah("1000"), "Одна тисяча гривень 00 копійок");
        assert_eq!(uah("2000"), "Дві тисячі гривень 00 копійок");
        assert_eq!(uah("5000"), "П'ять тисяч гривень 00 копійок");
        assert_eq!(uah("21000"), "Двадцять одна тисяча гривень 00 копійок");
        assert_eq!(uah("1000000"), "Один мільйон гривень 00 копійок");
        assert_eq!(uah("2000000"), "Два мільйони гривень 00 копійок");
        assert_eq!(
            uah("999999999.99"),
            "Дев'ятсот дев'яносто дев'ять мільйонів дев'ятсот дев'яносто дев'ять тисяч \
             дев'ятсот дев'яносто дев'ять гривень 99 копійок"
        );
    }

    #[test]
    fn the_spec_example_and_kopecks() {
        assert_eq!(uah("1200.50"), "Одна тисяча двісті гривень 50 копійок");
        assert_eq!(uah("0.01"), "Нуль гривень 01 копійка");
        assert_eq!(uah("0.02"), "Нуль гривень 02 копійки");
        assert_eq!(uah("0.05"), "Нуль гривень 05 копійок");
        assert_eq!(uah("0.11"), "Нуль гривень 11 копійок");
        assert_eq!(uah("3.21"), "Три гривні 21 копійка");
        assert_eq!(uah("14.14"), "Чотирнадцять гривень 14 копійок");
        assert_eq!(uah("111"), "Сто одинадцять гривень 00 копійок");
        assert_eq!(
            uah("1999"),
            "Одна тисяча дев'ятсот дев'яносто дев'ять гривень 00 копійок"
        );
        assert_eq!(uah("12000"), "Дванадцять тисяч гривень 00 копійок");
        assert_eq!(uah("102003"), "Сто дві тисячі три гривні 00 копійок");
        assert_eq!(
            uah("1001001"),
            "Один мільйон одна тисяча одна гривня 00 копійок"
        );
        assert_eq!(uah("1000000000"), "Один мільярд гривень 00 копійок");
        assert_eq!(uah("5000000000000"), "П'ять трильйонів гривень 00 копійок");
    }

    #[test]
    fn negative_amounts_of_returns() {
        assert_eq!(uah("-100"), "Мінус сто гривень 00 копійок");
        assert_eq!(uah("-0.50"), "Мінус нуль гривень 50 копійок");
        assert_eq!(uah("-22.02"), "Мінус двадцять дві гривні 02 копійки");
    }

    #[test]
    fn currencies() {
        let usd = |s: &str| words_of_code(s.parse().unwrap(), "USD");
        assert_eq!(usd("1"), "Один долар США 00 центів");
        assert_eq!(usd("2.01"), "Два долари США 01 цент");
        assert_eq!(usd("5.03"), "П'ять доларів США 03 центи");
        assert_eq!(usd("21000"), "Двадцять одна тисяча доларів США 00 центів");
        assert_eq!(usd("1001.11"), "Одна тисяча один долар США 11 центів");
        let eur = |s: &str| words_of_code(s.parse().unwrap(), "EUR");
        assert_eq!(eur("1"), "Один євро 00 центів");
        assert_eq!(eur("22.50"), "Двадцять два євро 50 центів");
        assert_eq!(eur("1000000"), "Один мільйон євро 00 центів");
        // Empty code — hryvnias; unknown code — the code and hundredths.
        assert_eq!(
            words_of_code("2".parse().unwrap(), ""),
            "Дві гривні 00 копійок"
        );
        assert_eq!(
            words_of_code("12.30".parse().unwrap(), "gbp"),
            "Дванадцять GBP 30/100"
        );
    }

    /// The typed forms spell the words in the amount's own currency; the catalog-code form gives
    /// the same text for the same code.
    #[test]
    fn the_words_are_in_the_currency_of_the_amount() {
        let a = |s: &str| -> Amount { s.parse().unwrap() };
        let usd = CurAmount::new(a("1200.50"), Currency::USD);
        assert_eq!(words(usd), "Одна тисяча двісті доларів США 50 центів");
        assert_eq!(words_lower(usd), "одна тисяча двісті доларів США 50 центів");
        assert_eq!(
            words(CurAmount::new(a("22.50"), Currency::EUR)),
            "Двадцять два євро 50 центів"
        );
        assert_eq!(
            words_uah(a("21000")),
            "Двадцять одна тисяча гривень 00 копійок"
        );
        assert_eq!(words_uah_lower(a("-0.50")), "мінус нуль гривень 50 копійок");
        assert_eq!(words(CurAmount::uah(a("2"))), words_of_code(a("2"), "UAH"));
        // A VAT of 1 200,00 USD at 41,25 computed in hryvnias is 8 250,00 hryvnias, never «8 250
        // доларів США»; in the currency of the payment it is 200,00 USD.
        assert_eq!(
            vat_words_uah(a("8250")),
            "у т. ч. ПДВ: вісім тисяч двісті п'ятдесят гривень 00 копійок"
        );
        assert_eq!(
            vat_words(CurAmount::new(a("200"), Currency::USD)),
            "у т. ч. ПДВ: двісті доларів США 00 центів"
        );
        // A currency without names: the code and the hundredths.
        let gbp = CurAmount::new(a("12.30"), "GBP".parse().unwrap());
        assert_eq!(words(gbp), "Дванадцять GBP 30/100");
        assert_eq!(words(gbp), words_of_code(a("12.30"), "gbp"));
        // English
        assert_eq!(
            words_en(usd),
            "One thousand two hundred US dollars and 50 cents"
        );
        assert_eq!(words_en(gbp), "Twelve GBP and 30/100");
        assert_eq!(words_uah_en(a("1.01")), "One hryvnia and 01 kopiyka");
        assert_eq!(
            vat_words_uah_en(a("200")),
            "including VAT: two hundred hryvnias and 00 kopiykas"
        );
        assert_eq!(
            vat_words_en(CurAmount::new(a("200"), Currency::EUR)),
            "including VAT: two hundred euros and 00 cents"
        );
        for code in ["UAH", "USD", "EUR", "PLN"] {
            let c: Currency = code.parse().unwrap();
            for s in ["0", "1", "2.02", "-15.15", "1001001.11"] {
                let cur = CurAmount::new(a(s), c);
                assert_eq!(words(cur), words_of_code(a(s), code), "{s} {code}");
                assert_eq!(vat_words(cur), vat_words_of_code(a(s), code), "{s} {code}");
                assert_eq!(
                    words_en(cur),
                    capitalize(&lower_en(a(s), code)),
                    "{s} {code}"
                );
            }
        }
    }

    #[test]
    fn vat_line_is_lowercase() {
        assert_eq!(
            vat_words_of_code("200".parse().unwrap(), "UAH"),
            "у т. ч. ПДВ: двісті гривень 00 копійок"
        );
    }

    #[test]
    fn numbers_and_plural_forms() {
        assert_eq!(number_in_words(0, Gender::Masculine), "нуль");
        assert_eq!(number_in_words(1, Gender::Neuter), "одне");
        assert_eq!(number_in_words(2, Gender::Neuter), "два");
        assert_eq!(number_in_words(40, Gender::Masculine), "сорок");
        assert_eq!(number_in_words(90, Gender::Masculine), "дев'яносто");
        assert_eq!(
            number_in_words(715, Gender::Masculine),
            "сімсот п'ятнадцять"
        );
        assert_eq!(
            number_in_words(1_002_000, Gender::Masculine),
            "один мільйон дві тисячі"
        );
        let f = ["тисяча", "тисячі", "тисяч"];
        assert_eq!(plural(1, f), "тисяча");
        assert_eq!(plural(3, f), "тисячі");
        assert_eq!(plural(11, f), "тисяч");
        assert_eq!(plural(14, f), "тисяч");
        assert_eq!(plural(104, f), "тисячі");
        assert_eq!(plural(111, f), "тисяч");
        assert_eq!(plural(121, f), "тисяча");
        assert_eq!(plural(0, f), "тисяч");
    }
}
