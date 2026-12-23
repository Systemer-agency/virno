//! Validation of a text value against a simple type, and human descriptions of types.

use std::cmp::Ordering;

use super::model::*;

/// An exact decimal number parsed from its lexical form (no precision limit: XSD bounds such as
/// `99999999999999999999` must compare exactly).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Num {
    neg: bool,
    /// Integer digits without leading zeros.
    int: String,
    /// Fraction digits without trailing zeros.
    frac: String,
}

impl Num {
    /// Parses `[+-]?(\d+(\.\d*)?|\.\d+)`.
    pub fn parse(s: &str) -> Option<Num> {
        if s.is_empty() {
            return None;
        }
        let (neg, body) = match (s.strip_prefix('-'), s.strip_prefix('+')) {
            (Some(rest), _) => (true, rest),
            (None, Some(rest)) => (false, rest),
            (None, None) => (false, s),
        };
        let (i, f) = match body.split_once('.') {
            Some((i, f)) => (i, f),
            None => (body, ""),
        };
        if (i.is_empty() && f.is_empty())
            || !i.bytes().all(|b| b.is_ascii_digit())
            || !f.bytes().all(|b| b.is_ascii_digit())
            || (i.is_empty() && !body.contains('.'))
        {
            return None;
        }
        let int = i.trim_start_matches('0').to_string();
        let frac = f.trim_end_matches('0').to_string();
        let zero = int.is_empty() && frac.is_empty();
        Some(Num {
            neg: neg && !zero,
            int,
            frac,
        })
    }

    pub fn is_integer(&self) -> bool {
        self.frac.is_empty()
    }

    pub fn is_negative(&self) -> bool {
        self.neg
    }

    pub fn total_digits(&self) -> usize {
        (self.int.len() + self.frac.len()).max(1)
    }

    pub fn fraction_digits(&self) -> usize {
        self.frac.len()
    }

    fn cmp_abs(&self, other: &Num) -> Ordering {
        self.int
            .len()
            .cmp(&other.int.len())
            .then_with(|| self.int.cmp(&other.int))
            .then_with(|| self.frac.cmp(&other.frac))
    }
}

impl PartialOrd for Num {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Num {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.neg, other.neg) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => self.cmp_abs(other),
            (true, true) => other.cmp_abs(self),
        }
    }
}

/// Whitespace normalization of the type (`collapse` for everything but strings).
pub fn normalize(builtin: Builtin, raw: &str) -> String {
    if builtin.preserves_whitespace() {
        raw.to_string()
    } else {
        raw.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// Whether `v` is an integer literal (no fraction) within the bounds `lo..=hi` (`None`: unbounded).
fn integer_ok(v: &str, lo: Option<&str>, hi: Option<&str>) -> bool {
    if v.contains('.') {
        return false;
    }
    let Some(n) = Num::parse(v) else {
        return false;
    };
    lo.and_then(Num::parse).is_none_or(|lo| n >= lo)
        && hi.and_then(Num::parse).is_none_or(|hi| n <= hi)
}

fn builtin_ok(b: Builtin, v: &str) -> bool {
    match b {
        Builtin::String | Builtin::AnySimple | Builtin::AnyType => true,
        Builtin::Decimal => Num::parse(v).is_some(),
        Builtin::Integer => integer_ok(v, None, None),
        Builtin::Int => integer_ok(v, Some("-2147483648"), Some("2147483647")),
        Builtin::Long => integer_ok(v, Some("-9223372036854775808"), Some("9223372036854775807")),
        Builtin::NonNegativeInteger => integer_ok(v, Some("0"), None),
        Builtin::PositiveInteger => integer_ok(v, Some("1"), None),
        Builtin::UnsignedLong => integer_ok(v, Some("0"), Some("18446744073709551615")),
        Builtin::UnsignedInt => integer_ok(v, Some("0"), Some("4294967295")),
        Builtin::Boolean => matches!(v, "true" | "false" | "1" | "0"),
        Builtin::Date => {
            // saturate: a date shorter than 10 characters is checked as it is (and fails)
            chrono::NaiveDate::parse_from_str(v.get(..10).unwrap_or(v), "%Y-%m-%d").is_ok()
        }
        Builtin::Time => time_ok(v),
        Builtin::Base64Binary => base64_ok(v),
    }
}

/// Lexical space of `xs:base64Binary` (whitespace removed, groups of 4, `=` padding at the end).
fn base64_ok(v: &str) -> bool {
    let s: Vec<u8> = v.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !s.len().is_multiple_of(4) {
        return false;
    }
    let pad = s.iter().rev().take_while(|&&b| b == b'=').count();
    pad <= 2
        && s[..s.len() - pad]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/')
}

fn time_ok(v: &str) -> bool {
    // The zone sign is searched for after `hh:mm:ss`; a text whose 9th byte falls inside a
    // character is not a time anyway, and the digit check below rejects it.
    let sign = v
        .get(8..)
        .and_then(|tail| tail.find(['+', '-']))
        .map(|p| p + 8);
    let main = if let Some(s) = v.strip_suffix('Z') {
        s
    } else if let Some(at) = sign {
        let Some((main, zone)) = v
            .split_at_checked(at)
            .and_then(|(main, signed)| Some((main, signed.strip_prefix(['+', '-'])?)))
        else {
            return false;
        };
        let part = |range: std::ops::Range<usize>, max: u32| {
            zone.get(range)
                .is_some_and(|p| p.parse::<u32>().is_ok_and(|n| n <= max))
        };
        let ok = zone.len() == 5 && zone.as_bytes()[2] == b':' && part(0..2, 14) && part(3..5, 59);
        if !ok {
            return false;
        }
        main
    } else {
        v
    };
    // saturate: a time without fractions of a second has none
    let (hms, frac) = main.split_once('.').unwrap_or((main, "0"));
    if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let parts: Vec<&str> = hms.split(':').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.bytes().all(|b| b.is_ascii_digit()))
        && parts[0].parse::<u32>().is_ok_and(|h| h <= 23)
        && parts[1].parse::<u32>().is_ok_and(|m| m <= 59)
        && parts[2].parse::<u32>().is_ok_and(|s| s <= 59)
}

/// What exactly failed (used to make the message more precise).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// The value is not a lexical form of the built-in type.
    Builtin,
    Pattern,
    Enumeration,
    Range,
    Length,
    TotalDigits,
    FractionDigits,
    /// The schema itself is unusable (a pattern that does not compile).
    Schema(String),
}

/// Checks `raw` against the simple type `ty`. `Ok` or the failed facet.
pub fn check(schema: &Schema, ty: &TypeRef, raw: &str) -> Result<(), Failure> {
    let Some((builtin, steps)) = schema.simple_chain(ty) else {
        return Err(Failure::Schema("тип не є простим".into()));
    };
    let v = normalize(builtin, raw);
    if !builtin_ok(builtin, &v) {
        return Err(Failure::Builtin);
    }
    let num = if builtin.is_numeric() {
        Num::parse(&v)
    } else {
        None
    };
    for step in steps {
        let f = &step.facets;
        if !f.patterns.is_empty() {
            let regexes = f.regexes().map_err(|e| Failure::Schema(e.to_string()))?;
            if !regexes.iter().any(|r| r.is_match(&v)) {
                return Err(Failure::Pattern);
            }
        }
        if !f.enumerations.is_empty() {
            let hit = f.enumerations.iter().any(|e| match (&num, Num::parse(e)) {
                (Some(n), Some(en)) => *n == en,
                _ => normalize(builtin, e) == v,
            });
            if !hit {
                return Err(Failure::Enumeration);
            }
        }
        if let Some(n) = &num {
            let ge = |b: &Option<String>| b.as_deref().and_then(Num::parse).is_none_or(|b| *n >= b);
            let le = |b: &Option<String>| b.as_deref().and_then(Num::parse).is_none_or(|b| *n <= b);
            let gt = |b: &Option<String>| b.as_deref().and_then(Num::parse).is_none_or(|b| *n > b);
            let lt = |b: &Option<String>| b.as_deref().and_then(Num::parse).is_none_or(|b| *n < b);
            if !(ge(&f.min_inclusive)
                && le(&f.max_inclusive)
                && gt(&f.min_exclusive)
                && lt(&f.max_exclusive))
            {
                return Err(Failure::Range);
            }
            if f.total_digits.is_some_and(|t| n.total_digits() > t) {
                return Err(Failure::TotalDigits);
            }
            if f.fraction_digits.is_some_and(|t| n.fraction_digits() > t) {
                return Err(Failure::FractionDigits);
            }
        }
        let len = v.chars().count();
        if f.length.is_some_and(|l| len != l)
            || f.min_length.is_some_and(|l| len < l)
            || f.max_length.is_some_and(|l| len > l)
        {
            return Err(Failure::Length);
        }
    }
    Ok(())
}

/// Descriptions of the common DPS types (`common_types.xsd`): the type name and what its value is,
/// worded as a message says it.
const COMMON_TYPES: &[(&str, &str)] = &[
    (
        "DGdecimal0",
        "ціле число без копійок (наприклад, 4477 або -48)",
    ),
    (
        "DGdecimal1",
        "число з одним або двома знаками після крапки (тис. грн з одним десятковим знаком, наприклад 850.5 або 120.0)",
    ),
    (
        "DGdecimal2",
        "сума з рівно двома знаками після крапки (наприклад, 2040.00 або -48.00)",
    ),
    (
        "DGdecimal2_P",
        "невід'ємна сума з рівно двома знаками після крапки (наприклад, 2040.00)",
    ),
    ("DGdecimal3", "число з рівно трьома знаками після крапки"),
    ("DGDate", "дата у форматі ддммрррр (наприклад, 15102026)"),
    (
        "DGchk",
        "відмітка: лише значення 1 (якщо відмітки немає, поле не заповнюють)",
    ),
    (
        "DGLong",
        "податковий номер: 5–10 цифр або серія (2 великі літери) і номер паспорта (6 цифр)",
    ),
    ("DGHNAME", "непорожній текст"),
    ("DGstring", "непорожній текст"),
    ("DGHLOC", "непорожня адреса"),
    ("DGMonth", "номер місяця від 1 до 12"),
    (
        "DGFilename",
        "ім'я файлу за стандартом (наказ № 729): 43 символи з кодом ДПІ, податковим номером, кодом форми, станом, номерами, періодом і .xml",
    ),
    (
        "DGpercentAlloc",
        "відсоток від 0.00 до 100.00 з рівно двома знаками після крапки",
    ),
    (
        "DGHIPN0",
        "ІПН покупця: 0, 6–12 цифр або серія й номер паспорта",
    ),
    (
        "DGHNPDV",
        "індивідуальний податковий номер платника ПДВ (ІПН)",
    ),
    ("DGkved", "код КВЕД у форматі NN.NN"),
    ("DGKOATUU", "код КОАТУУ: 9–10 цифр"),
    (
        "DGSTAN",
        "стан документа: 1 — звітний, 2 — звітний новий, 3 — уточнюючий",
    ),
    (
        "DGPType",
        "тип періоду: 1 — місяць, 2 — квартал, 3 — півріччя, 4 — 9 місяців, 5 — рік",
    ),
    (
        "DGc_dpi",
        "код ДПІ з довідника SPR_STI (4 цифри, наприклад 2650)",
    ),
];

/// The description of a common DPS type ([`COMMON_TYPES`]); `None` for a type defined by a form.
fn known(name: &str) -> Option<&'static str> {
    COMMON_TYPES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, text)| *text)
}

fn builtin_text(b: Builtin) -> &'static str {
    match b {
        Builtin::String | Builtin::AnySimple | Builtin::AnyType => "текст",
        Builtin::Decimal => "число (дробова частина — після крапки)",
        Builtin::Integer | Builtin::Int | Builtin::Long => "ціле число",
        Builtin::NonNegativeInteger | Builtin::UnsignedLong | Builtin::UnsignedInt => {
            "ціле невід'ємне число"
        }
        Builtin::PositiveInteger => "ціле число від 1",
        Builtin::Boolean => "true або false",
        Builtin::Date => "дата у форматі рррр-мм-дд",
        Builtin::Time => "час у форматі гг:хх:сс",
        Builtin::Base64Binary => "дані у кодуванні Base64",
    }
}

/// Human description of what the type accepts: «ціле число без копійок».
pub fn describe(schema: &Schema, ty: &TypeRef) -> String {
    let Some((builtin, steps)) = schema.simple_chain(ty) else {
        return "значення простого типу".into();
    };
    for s in &steps {
        if let Some(text) = s.name.as_deref().and_then(known) {
            return text.to_string();
        }
    }
    let mut parts: Vec<String> = Vec::new();
    let mut lo = None;
    let mut hi = None;
    for s in &steps {
        let f = &s.facets;
        if !f.enumerations.is_empty() && !parts.iter().any(|p| p.starts_with("одне зі значень"))
        {
            let shown: Vec<&str> = f.enumerations.iter().take(12).map(String::as_str).collect();
            let more = if f.enumerations.len() > 12 {
                ", …"
            } else {
                ""
            };
            parts.push(format!("одне зі значень: {}{more}", shown.join(", ")));
        }
        lo = lo.or(f.min_inclusive.clone());
        hi = hi.or(f.max_inclusive.clone());
        if let Some(l) = f.length {
            parts.push(format!("рівно {l} симв."));
        }
        match (f.min_length, f.max_length) {
            (Some(a), Some(b)) => parts.push(format!("від {a} до {b} симв.")),
            (Some(1), None) => parts.push("непорожнє".into()),
            (Some(a), None) => parts.push(format!("щонайменше {a} симв.")),
            (None, Some(b)) => parts.push(format!("не довше {b} симв.")),
            (None, None) => {}
        }
        if let Some(t) = f.total_digits {
            parts.push(format!("не більше {t} цифр"));
        }
    }
    match (lo, hi) {
        (Some(a), Some(b)) => parts.push(format!("від {a} до {b}")),
        (Some(a), None) => parts.push(format!("не менше {a}")),
        (None, Some(b)) => parts.push(format!("не більше {b}")),
        (None, None) => {}
    }
    let pattern = steps.iter().find_map(|s| s.facets.patterns.first());
    if parts.is_empty()
        && let Some(p) = pattern
    {
        let shown: String = p.chars().take(80).collect();
        let ell = if p.chars().count() > 80 { "…" } else { "" };
        parts.push(format!("за шаблоном {shown}{ell}"));
    }
    let doc = steps.iter().find_map(|s| s.doc.as_deref());
    let mut text = format!(
        "{}{}",
        builtin_text(builtin),
        if parts.is_empty() {
            String::new()
        } else {
            format!(", {}", parts.join(", "))
        }
    );
    if let Some(d) = doc {
        let short: String = d.chars().take(120).collect();
        let ell = if d.chars().count() > 120 { "…" } else { "" };
        text.push_str(&format!(" ({short}{ell})"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_compare_exactly() {
        let n = |s| Num::parse(s).unwrap();
        assert!(n("10") > n("9.99"));
        assert!(n("-1") < n("0"));
        assert!(n("-0") == n("0.00"));
        assert!(n("18446744073709551616") > n("18446744073709551615"));
        assert_eq!(n("00123.4500").total_digits(), 5);
        assert_eq!(n("0").total_digits(), 1);
        assert!(Num::parse("1e5").is_none());
        assert!(Num::parse(".").is_none());
        assert!(Num::parse("-").is_none());
        assert!(Num::parse(".5").is_some());
        assert!(Num::parse("5.").is_some());
    }

    #[test]
    fn builtins() {
        assert!(builtin_ok(Builtin::NonNegativeInteger, "0"));
        assert!(!builtin_ok(Builtin::NonNegativeInteger, "-1"));
        assert!(!builtin_ok(Builtin::Integer, "1.0"));
        assert!(builtin_ok(Builtin::UnsignedLong, "18446744073709551615"));
        assert!(!builtin_ok(Builtin::UnsignedLong, "18446744073709551616"));
        assert!(builtin_ok(Builtin::Time, "10:15:00"));
        assert!(builtin_ok(Builtin::Time, "10:15:00.5+02:00"));
        assert!(!builtin_ok(Builtin::Time, "25:00:00"));
        assert!(!builtin_ok(Builtin::Time, "10:15"));
        // A letter across the 9th byte is not a time (slicing inside the letter must not panic).
        assert!(!builtin_ok(Builtin::Time, "10:15:0Ж+02:00"));
        assert!(!builtin_ok(Builtin::Time, "10:15:00+0Ж:00"));
    }
}
