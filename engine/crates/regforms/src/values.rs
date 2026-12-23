//! Values of form fields and their formatting by field type.

use chrono::NaiveDate;
use kernel::{Amount, Price, Qty};
use rust_decimal::Decimal;
use serde::{Serialize, Serializer};

use crate::xsd::{FieldKind, Schema, TypeRef};

/// A value a module puts into a field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldValue {
    Text(String),
    Number(Decimal),
    Date(NaiveDate),
    /// A mark (`DGchk`): `true` writes `1`, `false` leaves the field out.
    Flag(bool),
}

impl FieldValue {
    /// The value as a number (text is parsed; a mark is 1/0; a date is not a number).
    pub fn as_decimal(&self) -> Option<Decimal> {
        match self {
            FieldValue::Number(d) => Some(*d),
            // saturate: a text of a field that is not a number has no numeric value
            FieldValue::Text(s) => s.trim().parse().ok(),
            FieldValue::Flag(b) => Some(if *b { Decimal::ONE } else { Decimal::ZERO }),
            FieldValue::Date(_) => None,
        }
    }

    /// Nothing to write: empty text, `false` mark.
    pub fn is_empty(&self) -> bool {
        match self {
            FieldValue::Text(s) => s.is_empty(),
            FieldValue::Flag(b) => !b,
            FieldValue::Number(_) | FieldValue::Date(_) => false,
        }
    }
}

impl schemars::JsonSchema for FieldValue {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "RegformFieldValue".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "Значення поля форми: текст, число рядком із крапкою, дата «РРРР-ММ-ДД» або позначка (true)",
            "type": ["string", "boolean"],
        })
    }
}

impl Serialize for FieldValue {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            FieldValue::Text(t) => s.serialize_str(t),
            FieldValue::Number(d) => s.serialize_str(&d.to_string()),
            FieldValue::Date(d) => s.serialize_str(&d.format("%Y-%m-%d").to_string()),
            FieldValue::Flag(b) => s.serialize_bool(*b),
        }
    }
}

macro_rules! from_num {
    ($($t:ty),*) => {$(
        impl From<$t> for FieldValue {
            fn from(v: $t) -> Self {
                FieldValue::Number(Decimal::from(v))
            }
        }
    )*};
}
from_num!(i32, i64, u32, u64, usize);

impl From<Decimal> for FieldValue {
    fn from(v: Decimal) -> Self {
        FieldValue::Number(v)
    }
}
impl From<Amount> for FieldValue {
    fn from(v: Amount) -> Self {
        FieldValue::Number(v.decimal())
    }
}
impl From<Qty> for FieldValue {
    fn from(v: Qty) -> Self {
        FieldValue::Number(v.decimal())
    }
}
impl From<Price> for FieldValue {
    fn from(v: Price) -> Self {
        FieldValue::Number(v.decimal())
    }
}
impl From<NaiveDate> for FieldValue {
    fn from(v: NaiveDate) -> Self {
        FieldValue::Date(v)
    }
}
impl From<bool> for FieldValue {
    fn from(v: bool) -> Self {
        FieldValue::Flag(v)
    }
}
impl From<&str> for FieldValue {
    fn from(v: &str) -> Self {
        FieldValue::Text(v.to_string())
    }
}
impl From<String> for FieldValue {
    fn from(v: String) -> Self {
        FieldValue::Text(v)
    }
}
impl From<&String> for FieldValue {
    fn from(v: &String) -> Self {
        FieldValue::Text(v.clone())
    }
}

/// How a value is written. By default the type follows from the XSD type of the field
/// (`DGdecimal0` → [`FieldType::IntUah`], …); a form package may override it per field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE", tag = "kind")]
#[schemars(rename = "RegformFieldType")]
pub enum FieldType {
    /// Whole hryvnias (`DGdecimal0`: VAT and profit tax declarations). A value with kopecks is
    /// an error: the module rounds (`round_uah`), regforms does not.
    IntUah,
    /// Hryvnias with kopecks, always two decimals (`DGdecimal2`, `DGdecimal2_P`).
    Kop,
    /// Thousands of hryvnias with one decimal (`DGdecimal1`: forms 1-м, 2-м, 1-мс, 2-мс).
    Thousand1,
    /// Whole thousands of hryvnias (`DGdecimal0` of forms 1–5).
    Thousand0,
    /// A decimal written with at least `min_scale` and at most `max_scale` decimals (quantity,
    /// price, rate); trailing zeros beyond `min_scale` are dropped.
    Decimal { min_scale: u32, max_scale: u32 },
    /// An integer (codes, counts, numbers).
    Integer,
    /// A date `ддммрррр`.
    Date,
    /// A mark: `1` or nothing.
    Chk,
    /// Text as is.
    Text,
}

impl FieldType {
    /// Numbers whose zero value is not written unless the field is required.
    pub fn is_amount(self) -> bool {
        matches!(
            self,
            FieldType::IntUah | FieldType::Kop | FieldType::Thousand1 | FieldType::Thousand0
        )
    }

    /// Ukrainian description for messages.
    pub fn describe(self) -> &'static str {
        match self {
            FieldType::IntUah => "ціле число гривень без копійок",
            FieldType::Kop => "сума в гривнях з копійками",
            FieldType::Thousand1 => "тисячі гривень з одним десятковим знаком",
            FieldType::Thousand0 => "цілі тисячі гривень",
            FieldType::Decimal { .. } => "число",
            FieldType::Integer => "ціле число",
            FieldType::Date => "дата",
            FieldType::Chk => "відмітка",
            FieldType::Text => "текст",
        }
    }

    /// The type that the XSD type of a field implies.
    pub fn infer(schema: &Schema, ty: &TypeRef) -> FieldType {
        FieldType::from(FieldKind::of(schema, ty))
    }
}

impl From<FieldKind> for FieldType {
    fn from(kind: FieldKind) -> Self {
        match kind {
            FieldKind::Decimal0 => FieldType::IntUah,
            FieldKind::Decimal1 => FieldType::Thousand1,
            FieldKind::Decimal2 => FieldType::Kop,
            FieldKind::Fixed(n) => FieldType::Decimal {
                min_scale: n,
                max_scale: n,
            },
            FieldKind::Decimal => FieldType::Decimal {
                min_scale: 0,
                max_scale: 12,
            },
            FieldKind::Integer => FieldType::Integer,
            FieldKind::Date => FieldType::Date,
            FieldKind::Chk => FieldType::Chk,
            FieldKind::Text => FieldType::Text,
        }
    }
}

/// Why a value cannot be written into a field of its type.
#[derive(Debug, Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct FormatProblem(pub String);

fn fixed(d: Decimal, scale: u32) -> String {
    let mut v = d;
    v.rescale(scale);
    v.to_string()
}

fn scale_of(d: Decimal) -> u32 {
    d.normalize().scale()
}

/// Formats `value` for a field of type `ty`. `None` = the field is not written (a `false`
/// mark, empty text).
pub fn format(value: &FieldValue, ty: FieldType) -> Result<Option<String>, FormatProblem> {
    if value.is_empty() {
        return Ok(None);
    }
    let number = |what: &str| -> Result<Decimal, FormatProblem> {
        value.as_decimal().ok_or_else(|| {
            FormatProblem(format!(
                "очікувалося число ({what}), а передано «{}»",
                show(value)
            ))
        })
    };
    // Codes typed as integers in the XSD (ZIP «01001», КОАТУУ) keep their digits verbatim.
    if ty == FieldType::Integer
        && let FieldValue::Text(t) = value
    {
        let t = t.trim();
        // saturate: a number is written with or without its sign
        let digits = t.strip_prefix('-').unwrap_or(t);
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(Some(t.to_string()));
        }
    }
    // A whole number; `hint` — how to make it whole.
    let whole = |hint: &str| -> Result<String, FormatProblem> {
        let d = number(ty.describe())?;
        if scale_of(d) > 0 {
            return Err(FormatProblem(format!(
                "{} — значення {d} має дробову частину{hint}",
                ty.describe()
            )));
        }
        Ok(fixed(d, 0))
    };
    Ok(Some(match ty {
        FieldType::IntUah => whole(" — округліть до гривні")?,
        FieldType::Thousand0 => whole(" — округліть до цілих тисяч")?,
        FieldType::Integer => whole("")?,
        FieldType::Kop => {
            let d = number(ty.describe())?;
            if scale_of(d) > 2 {
                return Err(FormatProblem(format!(
                    "сума в гривнях з копійками — значення {d} має більше двох знаків після крапки"
                )));
            }
            fixed(d, 2)
        }
        FieldType::Thousand1 => {
            let d = number(ty.describe())?;
            if scale_of(d) > 1 {
                return Err(FormatProblem(format!(
                    "тисячі гривень з одним десятковим знаком — значення {d} має більше одного знака після крапки (крок 0,1 тис. грн рахує модуль звітності)"
                )));
            }
            fixed(d, 1)
        }
        FieldType::Decimal {
            min_scale,
            max_scale,
        } => {
            let d = number("число")?;
            let s = scale_of(d);
            if s > max_scale {
                return Err(FormatProblem(format!(
                    "число {d} має більше {max_scale} знаків після крапки"
                )));
            }
            fixed(d, s.max(min_scale))
        }
        FieldType::Date => match value {
            FieldValue::Date(d) => d.format("%d%m%Y").to_string(),
            FieldValue::Text(s) if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) => {
                s.clone()
            }
            other @ (FieldValue::Text(_) | FieldValue::Number(_) | FieldValue::Flag(_)) => {
                return Err(FormatProblem(format!(
                    "очікувалася дата, а передано «{}»",
                    show(other)
                )));
            }
        },
        FieldType::Chk => match value {
            FieldValue::Flag(true) => "1".into(),
            FieldValue::Number(d) if *d == Decimal::ONE => "1".into(),
            FieldValue::Text(s) if s == "1" => "1".into(),
            other @ (FieldValue::Flag(false)
            | FieldValue::Number(_)
            | FieldValue::Text(_)
            | FieldValue::Date(_)) => {
                return Err(FormatProblem(format!(
                    "відмітка має значення 1, а передано «{}»",
                    show(other)
                )));
            }
        },
        FieldType::Text => match value {
            FieldValue::Text(s) => s.clone(),
            FieldValue::Number(d) => d.normalize().to_string(),
            FieldValue::Date(d) => d.format("%d%m%Y").to_string(),
            FieldValue::Flag(_) => "1".into(),
        },
    }))
}

fn show(v: &FieldValue) -> String {
    match v {
        FieldValue::Text(s) => s.clone(),
        FieldValue::Number(d) => d.to_string(),
        FieldValue::Date(d) => d.format("%d.%m.%Y").to_string(),
        FieldValue::Flag(b) => b.to_string(),
    }
}

/// Is the value zero (for the zero-skipping rule)?
pub fn is_zero(value: &FieldValue) -> bool {
    matches!(value, FieldValue::Number(d) if d.is_zero())
}

/// Escapes text for element content (`& < > " '`).
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn apostrophe_survives_escape_encoding_and_parsing() {
        // Д5 гр. 17 (`T1RXXXXG17S`, xs:string): the ASCII apostrophe of «зв'язку» is written as
        // `&apos;`, U+02BC becomes the ASCII one (no CP1251 counterpart), U+2019 is CP1251 0x92
        for (text, expected) in [
            ("у зв'язку", "у зв'язку"),
            ("у зв\u{02BC}язку", "у зв'язку"),
            ("у зв\u{2019}язку", "у зв\u{2019}язку"),
        ] {
            let prepared = crate::cp1251::prepare(text).unwrap();
            let xml = format!("<A>{}</A>", escape(&prepared));
            let bytes = crate::cp1251::encode(&xml);
            let (decoded, _) = crate::xml::decode(&bytes).unwrap();
            let doc = crate::xml::parse(&decoded).unwrap();
            assert_eq!(doc.root.text, expected, "{text}");
        }
        assert_eq!(escape("зв'язку"), "зв&apos;язку");
    }

    fn f(v: impl Into<FieldValue>, t: FieldType) -> Result<Option<String>, FormatProblem> {
        format(&v.into(), t)
    }

    #[test]
    fn amounts() {
        assert_eq!(f(dec!(4477), FieldType::IntUah).unwrap().unwrap(), "4477");
        assert_eq!(f(dec!(-48.00), FieldType::IntUah).unwrap().unwrap(), "-48");
        assert!(
            f(dec!(20024.69), FieldType::IntUah)
                .unwrap_err()
                .0
                .contains("округліть до гривні")
        );
        assert_eq!(f(dec!(2040), FieldType::Kop).unwrap().unwrap(), "2040.00");
        assert_eq!(
            f(Amount::new(dec!(-48)), FieldType::Kop).unwrap().unwrap(),
            "-48.00"
        );
        assert!(f(dec!(1.005), FieldType::Kop).is_err());
        assert_eq!(
            f(dec!(850.5), FieldType::Thousand1).unwrap().unwrap(),
            "850.5"
        );
        assert_eq!(
            f(dec!(120), FieldType::Thousand1).unwrap().unwrap(),
            "120.0"
        );
        assert!(f(dec!(850.52), FieldType::Thousand1).is_err());
        assert_eq!(f(dec!(651), FieldType::Thousand0).unwrap().unwrap(), "651");
    }

    #[test]
    fn other_types() {
        let qty = FieldType::Decimal {
            min_scale: 0,
            max_scale: 12,
        };
        let price = FieldType::Decimal {
            min_scale: 2,
            max_scale: 12,
        };
        assert_eq!(f(Qty::new(dec!(10)), qty).unwrap().unwrap(), "10");
        assert_eq!(f(Price::new(dec!(120)), price).unwrap().unwrap(), "120.00");
        assert_eq!(f(dec!(0.123456), price).unwrap().unwrap(), "0.123456");
        let d = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
        assert_eq!(f(d, FieldType::Date).unwrap().unwrap(), "15102026");
        assert_eq!(f(true, FieldType::Chk).unwrap().unwrap(), "1");
        assert_eq!(f(false, FieldType::Chk).unwrap(), None);
        assert_eq!(f("", FieldType::Text).unwrap(), None);
        assert!(f("abc", FieldType::Kop).is_err());
        assert_eq!(f(15, FieldType::Integer).unwrap().unwrap(), "15");
        assert_eq!(f("01001", FieldType::Integer).unwrap().unwrap(), "01001");
        assert!(f("01001a", FieldType::Integer).is_err());
    }

    #[test]
    fn escaping() {
        assert_eq!(
            escape(r#"ТОВ "А&Б" <x> Комп'ютер"#),
            "ТОВ &quot;А&amp;Б&quot; &lt;x&gt; Комп&apos;ютер"
        );
    }
}
