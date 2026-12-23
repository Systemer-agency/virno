//! JSON Schema (draft-07) of the value types, for the OpenRPC document of the API: what a client
//! must send and what the server returns.
//!
//! The schemas describe the **canonical** form: decimals as strings with a dot, identifiers as UUID
//! strings, months as `YYYY-MM`. The server accepts more on input (numbers instead of strings, a
//! comma, spaces between thousands), but that leniency belongs to the LIVR rules, not to the
//! schemas. Every type is a named schema (`$ref` to `#/components/schemas/<Name>` in the OpenRPC
//! document), so a client that has seen `Amount` once recognizes it everywhere.
//!
//! The patterns follow the kernel limits: [`Amount::MAX_UNITS`] (±10¹³, 14 digits),
//! [`Qty::MAX_UNITS`] (±10⁹, 10 digits), [`Price::MAX_UNITS`] (±10¹², 13 digits),
//! [`Rate::MAX_UNITS`] (10⁶, 7 digits) with at most [`Amount::SCALE`] … decimals.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

use crate::{Amount, Id, Moment, Period, Price, Qty, Rate};

/// The pattern of a fixed-scale decimal with at most `digits` whole digits and `scale` decimals.
fn decimal_pattern(digits: usize, scale: u32) -> String {
    format!("^-?\\d{{1,{digits}}}(\\.\\d{{1,{scale}}})?$")
}

/// The number of decimal digits of `10^n` (the whole part of the largest accepted value).
const fn digits_of(max_units: i64) -> usize {
    let mut n = max_units;
    let mut d = 0;
    while n > 0 {
        n /= 10;
        d += 1;
    }
    d
}

macro_rules! decimal_schema {
    ($name:ident, $title:expr, $example:expr) => {
        impl JsonSchema for $name {
            fn schema_name() -> Cow<'static, str> {
                stringify!($name).into()
            }

            fn schema_id() -> Cow<'static, str> {
                concat!("kernel::", stringify!($name)).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({
                    "type": "string",
                    "title": $title,
                    "description": concat!(
                        $title,
                        ": десяткове число рядком із крапкою; сервер приймає й число, кому та пробіли між розрядами, а повертає рівно ",
                        stringify!($name),
                        "::SCALE знаків"
                    ),
                    "pattern": decimal_pattern(digits_of($name::MAX_UNITS), $name::SCALE),
                    "x-scale": $name::MIN_SHOWN,
                    "x-maxUnits": $name::MAX_UNITS,
                    "examples": [$example],
                })
            }
        }
    };
}

decimal_schema!(Amount, "Сума", "1200.50");
decimal_schema!(Qty, "Кількість", "2.000");
decimal_schema!(Price, "Ціна", "55.0000");
decimal_schema!(Rate, "Курс або ставка", "41.2500");

impl JsonSchema for Id {
    fn schema_name() -> Cow<'static, str> {
        "Id".into()
    }

    fn schema_id() -> Cow<'static, str> {
        "kernel::Id".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "title": "Ідентифікатор",
            "description": "Ідентифікатор об'єкта: UUID (RFC 9562) рядком; сервер видає UUIDv7 малими літерами",
            "format": "uuid",
            "pattern": "^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$",
            "examples": ["0190a000-0000-7000-8000-000000000001"],
        })
    }
}

impl JsonSchema for Period {
    fn schema_name() -> Cow<'static, str> {
        "Period".into()
    }

    fn schema_id() -> Cow<'static, str> {
        "kernel::Period".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "string",
            "title": "Місяць",
            "description": "Місяць «РРРР-ММ»",
            "pattern": "^\\d{4}-(0[1-9]|1[0-2])$",
            "examples": ["2026-03"],
        })
    }
}

impl JsonSchema for Moment {
    fn schema_name() -> Cow<'static, str> {
        "Moment".into()
    }

    fn schema_id() -> Cow<'static, str> {
        "kernel::Moment".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "object",
            "title": "Момент часу документа",
            "description": "Місце документа на часовій осі: дата і порядковий номер у межах дня",
            "required": ["date", "seq"],
            "properties": {
                "date": {"type": "string", "format": "date"},
                "seq": {"type": "integer"},
            },
            "additionalProperties": false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use schemars::generate::SchemaSettings;
    use serde_json::{Value, json};

    fn schema<T: JsonSchema>() -> Value {
        let s = SchemaSettings::draft07()
            .into_generator()
            .into_root_schema_for::<T>();
        serde_json::to_value(s).unwrap()
    }

    fn matches(pattern: &Value, text: &str) -> bool {
        // A tiny matcher for the patterns above: ^-?\d{1,N}(\.\d{1,S})?$
        let p = pattern.as_str().unwrap();
        let nums: Vec<usize> = p
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().unwrap())
            .collect();
        let (max_whole, max_scale) = (nums[1], nums[3]);
        let t = text.strip_prefix('-').unwrap_or(text);
        let (whole, frac) = t.split_once('.').map_or((t, None), |(w, f)| (w, Some(f)));
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        digits(whole)
            && whole.len() <= max_whole
            && frac.is_none_or(|f| digits(f) && f.len() <= max_scale)
    }

    /// What the kernel serializes passes the schema of its type: the extremes and zero.
    #[test]
    fn serialized_values_match_their_patterns() {
        let cases: Vec<(Value, Vec<String>)> = vec![
            (
                schema::<Amount>(),
                vec![
                    Amount::max_value().to_string(),
                    (-Amount::max_value()).to_string(),
                    Amount::ZERO.to_string(),
                ],
            ),
            (
                schema::<Qty>(),
                vec![Qty::max_value().to_string(), Qty::ZERO.to_string()],
            ),
            (
                schema::<Price>(),
                vec![Price::max_value().to_string(), Price::ZERO.to_string()],
            ),
            (
                schema::<Rate>(),
                vec![
                    Rate::max_value().to_string(),
                    "0.12345678".parse::<Rate>().unwrap().to_string(),
                ],
            ),
        ];
        for (s, values) in cases {
            for v in values {
                assert!(matches(&s["pattern"], &v), "{v} ∉ {}", s["pattern"]);
            }
        }
        assert_eq!(schema::<Amount>()["x-scale"], json!(2));
        assert_eq!(schema::<Rate>()["x-scale"], json!(4));
    }

    #[test]
    fn identifiers_and_months() {
        let id = schema::<Id>();
        assert_eq!(id["format"], "uuid");
        assert_eq!(schema::<Period>()["pattern"], "^\\d{4}-(0[1-9]|1[0-2])$");
        assert_eq!(schema::<Moment>()["required"], json!(["date", "seq"]));
        // A type used twice is one definition referenced by name.
        #[derive(JsonSchema)]
        #[expect(
            dead_code,
            reason = "the fields are read only by the derive of the schema"
        )]
        struct Pair {
            a: Amount,
            b: Amount,
        }
        let pair = schema::<Pair>();
        assert_eq!(
            pair["properties"]["a"]["$ref"],
            json!("#/definitions/Amount")
        );
        assert!(pair["definitions"]["Amount"].is_object());
    }
}
