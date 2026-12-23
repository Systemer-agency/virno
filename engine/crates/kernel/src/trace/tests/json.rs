//! The JSON of a trace: the fixed order of the fields, equal bytes for equal traces, the round
//! trip without a loss and the texts that are not accepted.

use pretty_assertions::assert_eq;
use rust_decimal::Decimal;

use super::super::{
    Calc, DocRef, Reason, Rounding, Source, Trace, TraceError, TraceTable, Unit, Val, Value,
};
use super::{a, d, date, id, period, run};
use crate::Qty;

/// A trace with every kind of node, every optional field and every kind of source.
fn everything(c: &mut Calc) -> Val {
    let doc = || DocRef::new(id(7), "payroll.sick_leave", "ЛН-000001", date(2026, 2, 20));
    let table = c.table(|| {
        TraceTable::new("months")
            .column("period", Unit::Period)
            .column("days", Unit::Days)
            .column("note", Unit::Text)
            .row([period("2026-01").into(), 31.into(), "повний".into()])
            .row([period("2026-02").into(), 28.into(), None::<&str>.into()])
            .total("note", "разом")
    });
    let mut n = c.nested();
    let x = n.amount("x", a("10.00"), Source::Input);
    let nested = n.finish("test.nested", &x);

    let sources = [
        Source::norm(
            "min_wage",
            date(2026, 1, 1),
            "Закон про Держбюджет-2026, ст. 8",
        ),
        Source::norm("flag", date(2026, 1, 1), ""),
        Source::policy("payroll", "indexationPartialMonth", Some(date(2026, 1, 1))),
        Source::policy("payroll", "retroDepth", None),
        Source::field("taxes/0/pdfoBase"),
        Source::document(doc()),
        Source::document_field(doc().version(3), "amount"),
        Source::catalog("employee", id(8), "sickPercent"),
        Source::catalog("employee", id(8), ""),
        Source::rows("accruals", 2)
            .filter("employee", id(8))
            .filter("actionPeriod", period("2026-03")),
        Source::rows("accruals", 0),
        Source::register("payroll.taxes")
            .filter("tax", "esv")
            .through(date(2026, 3, 31))
            .documents([doc().version(1), doc()]),
        Source::register("payroll.taxes"),
        Source::table("months", "days"),
        Source::calendar(date(2026, 3, 1), date(2026, 3, 31)),
        Source::setting("template.term_reminder_days", "7"),
        Source::Constant,
        Source::Input,
    ];
    let mut items: Vec<Val> = sources
        .into_iter()
        .map(|source| c.amount("part", a("1.00"), source))
        .collect();
    items.push(c.child("nested", nested, x));
    items.push(c.column_sum(&table, "days", Value::days(59)).unwrap());
    let sum = c.sum(&items);
    let sum = c.because(sum, || {
        Reason::new("SUMMED")
            .param("b", Value::text("текст"))
            .param("a", a("1.00"))
    });
    let shares = c.allocate(&sum, &items[..3]).unwrap();
    let rounded = c.round_with(&shares[2], 0, Rounding::Ceil);
    let negated = c.neg(&rounded);
    let low = c.min(&negated, &shares[0]);
    let high = c.max(&low, &shares[1]);
    let quotient = c.div(&high, &items[0]).unwrap();
    let product = c.mul(&quotient, &items[1]);
    let difference = c.sub(&product, &items[2]);
    let total = c.add(&difference, &sum);
    c.money(&total)
}

#[test]
fn every_kind_of_node_and_source_survives_the_round_trip() {
    let (_, trace) = run("test.everything", everything);
    let json = trace.to_json();
    for kind in Source::KINDS {
        assert!(json.contains(&format!("\"kind\":\"{kind}\"")), "{kind}");
    }
    for op in super::super::Op::CODES {
        assert!(json.contains(&format!("\"op\":\"{op}\"")), "{op}");
    }
    for key in [
        "\"sumOf\":",
        "\"child\":",
        "\"operand\":",
        "\"mode\":\"CEIL\"",
        "\"index\":2",
    ] {
        assert!(json.contains(key), "{key}");
    }
    // Sources of all kinds read back as they were.
    let sources: Vec<&Source> = trace
        .operands()
        .iter()
        .map(|o| o.operand().unwrap().1)
        .collect();
    assert!(sources.contains(&&Source::Norm {
        code: "flag".to_string(),
        valid_from: date(2026, 1, 1),
        basis: None,
    }));
    assert!(sources.contains(&&Source::Catalog {
        catalog: "employee".to_string(),
        id: id(8),
        field: None,
    }));
}

/// The bytes of a trace are fixed: the field order of every object, what is left out, and the
/// compact form. Changing this text changes the content hash of every stored explanation.
#[test]
fn the_bytes_of_a_trace_are_fixed() {
    let (_, trace) = run("test.bytes", |c| {
        let table = c.table(|| {
            TraceTable::new("rows")
                .column("month", Unit::Period)
                .column("amount", Unit::Money)
                .row([period("2026-01").into(), a("100").into()])
                .row([period("2026-02").into(), a("50.5").into()])
                .total("month", period("2026-02"))
        });
        let mut n = c.nested();
        let base = n.amount("base", a("1000"), || {
            Source::rows("accruals", 2)
                .filter("kind", "salary")
                .filter("employee", id(1))
        });
        let limit = n.amount("limit", a("900"), || {
            Source::norm("limit", date(2026, 1, 1), "ст. 1")
        });
        let capped = n.min(&base, &limit);
        let capped = n.because(capped, || {
            Reason::new("CAPPED")
                .param("limit", a("900"))
                .param("base", a("1000"))
        });
        let nested = n.finish("test.base", &capped);
        let base = c.child("base", nested, capped);
        let extra = c.column_sum(&table, "amount", a("150.50")).unwrap();
        let rate = c.rate("rate", d("0.015"), || {
            Source::document_field(
                DocRef::new(id(2), "order", "Н-1", date(2026, 1, 5)).version(4),
                "rate",
            )
        });
        let weights = [
            c.coef("w", d("1"), Source::Constant),
            c.coef("w", d("3"), Source::Input),
        ];
        let sum = c.add(&base, &extra);
        let tax = c.mul(&sum, &rate);
        let tax = c.round_with(&tax, 1, Rounding::Down);
        let shares = c.allocate(&tax, &weights).unwrap();
        shares[1].clone()
    });
    assert_eq!(
        trace.to_json(),
        concat!(
            r#"{"rule":"test.bytes","result":{"unit":"MONEY","value":"11.77"},"#,
            r#""formula":{"op":"ALLOCATE","index":1,"scale":2,"value":{"unit":"MONEY","value":"11.77"},"args":["#,
            r#"{"op":"ROUND","scale":1,"mode":"DOWN","value":{"unit":"MONEY","value":"15.70"},"args":["#,
            r#"{"op":"MUL","value":{"unit":"MONEY_EXACT","value":"15.75750"},"args":["#,
            r#"{"op":"ADD","value":{"unit":"MONEY","value":"1050.50"},"args":["#,
            r#"{"child":"base","value":{"unit":"MONEY","value":"900.00"}},"#,
            r#"{"sumOf":{"table":"rows","column":"amount"},"value":{"unit":"MONEY","value":"150.50"}}]},"#,
            r#"{"operand":"rate","value":{"unit":"RATE","value":"0.015"},"source":{"kind":"DOCUMENT","#,
            r#""id":"00000000-0000-0000-0000-000000000002","type":"order","number":"Н-1","date":"2026-01-05","version":4,"path":"rate"}}]}]},"#,
            r#"{"operand":"w","value":{"unit":"COEF","value":"1"},"source":{"kind":"CONSTANT"}},"#,
            r#"{"operand":"w","value":{"unit":"COEF","value":"3"},"source":{"kind":"INPUT"}}]},"#,
            r#""reasons":[],"#,
            r#""tables":[{"code":"rows","columns":[{"key":"month","unit":"PERIOD"},{"key":"amount","unit":"MONEY"}],"#,
            r#""rows":[["2026-01","100.00"],["2026-02","50.50"]],"totals":{"month":"2026-02","amount":"150.50"}}],"#,
            r#""children":[{"key":"base","rule":"test.base","result":{"unit":"MONEY","value":"900.00"},"#,
            r#""formula":{"op":"MIN","value":{"unit":"MONEY","value":"900.00"},"reason":"CAPPED","args":["#,
            r#"{"operand":"base","value":{"unit":"MONEY","value":"1000.00"},"source":{"kind":"ROWS","table":"accruals","#,
            r#""filter":{"employee":"00000000-0000-0000-0000-000000000001","kind":"salary"},"count":2}},"#,
            r#"{"operand":"limit","value":{"unit":"MONEY","value":"900.00"},"source":{"kind":"NORM","code":"limit","#,
            r#""validFrom":"2026-01-01","legalRef":"ст. 1"}}]},"#,
            r#""reasons":[{"code":"CAPPED","params":{"base":{"unit":"MONEY","value":"1000.00"},"limit":{"unit":"MONEY","value":"900.00"}}}],"#,
            r#""tables":[],"children":[]}]}"#,
        )
    );
}

#[test]
fn equal_traces_give_equal_bytes_whatever_the_order_of_building() {
    let build = |swap: bool| {
        let mut c = Calc::on();
        let source = || {
            let rows = Source::rows("accruals", 1);
            if swap {
                rows.filter("b", 2).filter("a", 1)
            } else {
                rows.filter("a", 1).filter("b", 2)
            }
        };
        let x = c.amount("x", a("5.00"), source);
        let x = c.because(x, || {
            let reason = Reason::new("WHY");
            if swap {
                reason.param("second", a("2")).param("first", a("1"))
            } else {
                reason.param("first", a("1")).param("second", a("2"))
            }
        });
        c.finish("test.order", &x).unwrap()
    };
    let (first, second) = (build(false), build(true));
    assert_eq!(first, second);
    assert_eq!(first.to_json(), second.to_json());
    // A different number of decimals is a different trace.
    let mut c = Calc::on();
    let x = c.operand("x", d("5.000"), Unit::Coef, Source::Input);
    let longer = c.finish("test.order", &x).unwrap();
    let mut c = Calc::on();
    let x = c.operand("x", d("5"), Unit::Coef, Source::Input);
    let shorter = c.finish("test.order", &x).unwrap();
    assert_ne!(longer, shorter);
    assert_ne!(longer.to_json(), shorter.to_json());
    assert_eq!(longer.eval(), shorter.eval());
}

#[test]
fn values_have_one_text() {
    let cases = [
        (Unit::Money, "1234.50"),
        (Unit::Money, "-0.05"),
        (Unit::Money, "0.00"),
        (Unit::MoneyExact, "510.4800"),
        (Unit::MoneyExact, "657.5342465753424657534246575"),
        (Unit::Rate, "0.18"),
        (Unit::Percent, "101.0"),
        (Unit::Qty, "2.000"),
        (Unit::Days, "15"),
        (Unit::Hours, "7.5"),
        (Unit::Months, "12"),
        (Unit::Count, "3"),
        (Unit::Coef, "20"),
        (Unit::Date, "2026-03-31"),
        (Unit::Date, "0001-01-01"),
        (Unit::Date, "9999-12-31"),
        (Unit::Period, "2026-03"),
        (Unit::Text, "будь-що, 1,5"),
    ];
    for (unit, text) in cases {
        let value = Value::parse(unit, text).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(value.unit(), unit);
        assert_eq!(value.to_string(), text);
        let json = serde_json::to_string(&value).unwrap();
        assert_eq!(
            json,
            format!(
                "{{\"unit\":\"{}\",\"value\":{}}}",
                unit.code(),
                serde_json::json!(text)
            )
        );
        assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), value);
        assert_eq!(Unit::from_code(unit.code()), Some(unit));
    }
    for (unit, text) in [
        (Unit::Money, "1234.5"),
        (Unit::Money, "1234.500"),
        (Unit::Money, "1234"),
        (Unit::Money, "-0.00"),
        (Unit::Coef, "1,5"),
        (Unit::Coef, "1 000"),
        (Unit::Coef, "+1"),
        (Unit::Coef, ".5"),
        (Unit::Coef, "1e3"),
        (Unit::Coef, ""),
        (Unit::Coef, "-0"),
        (Unit::Days, "x"),
        (Unit::Date, "2026-3-31"),
        (Unit::Date, "2026-02-30"),
        (Unit::Date, "31.03.2026"),
        (Unit::Date, "739000"),
        (Unit::Period, "2026-13"),
        (Unit::Period, "2026-3"),
        (Unit::Period, "24315"),
    ] {
        let error = Value::parse(unit, text).unwrap_err();
        assert_eq!(
            error,
            TraceError::InvalidValue {
                unit: unit.code(),
                text: text.to_string()
            },
            "{unit} {text}"
        );
    }
    assert_eq!(
        Value::parse(Unit::Money, "1,5").unwrap_err().to_string(),
        "Слід розрахунку: «1,5» не є канонічним записом значення одиниці MONEY"
    );
}

#[test]
fn a_unit_that_cannot_carry_a_number_gives_the_nearest_one() {
    assert_eq!(Value::of(Unit::Money, d("1.005")).unit(), Unit::MoneyExact);
    assert_eq!(Value::of(Unit::Money, d("1.5")).to_string(), "1.50");
    assert_eq!(Value::of(Unit::Money, d("1.5000")).to_string(), "1.50");
    assert_eq!(Value::of(Unit::Date, d("0.5")).unit(), Unit::Days);
    assert_eq!(Value::of(Unit::Date, d("-1")).unit(), Unit::Days);
    assert_eq!(Value::of(Unit::Period, d("0.5")).unit(), Unit::Months);
    assert_eq!(Value::of(Unit::Text, d("1")).unit(), Unit::Coef);
    // A date in the year 10000 cannot be written with four digits.
    assert_eq!(
        Value::date(date(10000, 1, 1)).unit(),
        Unit::Days,
        "{}",
        Value::date(date(10000, 1, 1))
    );
    assert_eq!(
        Value::date(date(2026, 3, 31)).as_date(),
        Some(date(2026, 3, 31))
    );
    assert_eq!(
        Value::period(period("2026-03")).as_period(),
        Some(period("2026-03"))
    );
    assert_eq!(Value::qty(Qty::from_int(2)).decimal(), Some(d("2.000")));
    assert_eq!(Value::text("x").decimal(), None);
    assert_eq!(Value::text("x").as_date(), None);
    // Equal numbers written differently are different values.
    assert_ne!(Value::coef(d("1.0")), Value::coef(d("1")));
    assert_ne!(Value::coef(d("1")), Value::count(1));
    assert_ne!(Value::text("1"), Value::coef(d("1")));
    assert_eq!(Value::days(5), Value::of(Unit::Days, Decimal::from(5)));
}

fn error_of(json: &str) -> String {
    match Trace::from_json(json) {
        Ok(trace) => panic!("accepted: {}", trace.to_json()),
        Err(TraceError::Json { message }) => message,
        Err(other) => panic!("{other}"),
    }
}

fn trace_with(formula: &str) -> String {
    format!(
        r#"{{"rule":"test.json","result":{{"unit":"COEF","value":"1"}},"formula":{formula},"reasons":[],"tables":[],"children":[]}}"#
    )
}

const ONE: &str =
    r#"{"operand":"x","value":{"unit":"COEF","value":"1"},"source":{"kind":"INPUT"}}"#;

#[test]
fn what_is_not_a_trace_is_not_read() {
    assert!(Trace::from_json(&trace_with(ONE)).is_ok());
    let rejected = [
        // Not JSON, not an object, a missing field, an unknown field.
        ("", "EOF"),
        ("[]", "invalid"),
        (r#"{"rule":"x"}"#, "missing field"),
        (
            &trace_with(ONE).replace("\"reasons\"", "\"label\":\"x\",\"reasons\""),
            "unknown field `label`",
        ),
        // The top trace has no key, a nested one has.
        (
            &trace_with(ONE).replace("{\"rule\"", "{\"key\":\"k\",\"rule\""),
            "key має лише вкладений слід",
        ),
        (
            &trace_with(ONE).replace("\"children\":[]", &format!("\"children\":[{}]", trace_with(ONE))),
            "вкладений слід без key",
        ),
        // values
        (&trace_with(ONE).replace("\"COEF\"", "\"UAH\""), "unknown variant `UAH`"),
        (&trace_with(ONE).replace("\"value\":\"1\"}", "\"value\":1}"), "invalid type"),
        (&trace_with(ONE).replace("\"value\":\"1\"}", "\"value\":\"1,0\"}"), "не є канонічним записом"),
        (
            &trace_with(ONE).replace("\"unit\":\"COEF\",\"value\":\"1\"}", "\"unit\":\"TEXT\",\"value\":\"1\"}"),
            "не є канонічним записом",
        ),
        // nodes
        (&trace_with(r#"{"value":{"unit":"COEF","value":"1"}}"#), "рівно один з ключів"),
        (
            &trace_with(&ONE.replace("{\"operand\"", "{\"child\":\"c\",\"operand\"")),
            "рівно один з ключів",
        ),
        (&trace_with(&ONE.replace(",\"source\":{\"kind\":\"INPUT\"}", "")), "операнд без source"),
        (&trace_with(&ONE.replace("\"INPUT\"", "\"MEMORY\"")), "unknown variant `MEMORY`"),
        (
            &trace_with(&ONE.replace("\"kind\":\"INPUT\"", "\"kind\":\"FIELD\",\"path\":\"x\",\"code\":\"y\"")),
            "unknown field `code`",
        ),
        (
            &trace_with(&ONE.replace("\"kind\":\"INPUT\"", "\"kind\":\"FIELD\"")),
            "missing field `path`",
        ),
        (&trace_with(&ONE.replace("{\"operand\"", "{\"scale\":2,\"operand\"")), "має лише операція"),
        (
            &trace_with(r#"{"child":"c","value":{"unit":"COEF","value":"1"},"source":{"kind":"INPUT"}}"#),
            "source має лише операнд",
        ),
        (
            &trace_with(r#"{"op":"POW","value":{"unit":"COEF","value":"1"},"args":[]}"#),
            "невідома операція «POW»",
        ),
        (&trace_with(r#"{"op":"SUM","value":{"unit":"COEF","value":"1"}}"#), "операція без args"),
        (
            &trace_with(r#"{"op":"SUM","scale":2,"value":{"unit":"COEF","value":"1"},"args":[]}"#),
            "мають лише ROUND і ALLOCATE",
        ),
        (
            &trace_with(r#"{"op":"ROUND","value":{"unit":"COEF","value":"1"},"args":[]}"#),
            "потрібен scale від 0 до 28",
        ),
        (
            &trace_with(r#"{"op":"ROUND","scale":29,"value":{"unit":"COEF","value":"1"},"args":[]}"#),
            "потрібен scale від 0 до 28",
        ),
        (
            &trace_with(r#"{"op":"ROUND","scale":2,"mode":"NEAREST","value":{"unit":"COEF","value":"1"},"args":[]}"#),
            "unknown variant `NEAREST`",
        ),
        (
            &trace_with(r#"{"op":"ALLOCATE","scale":2,"value":{"unit":"COEF","value":"1"},"args":[]}"#),
            "ALLOCATE має index і scale",
        ),
        (
            &trace_with(r#"{"op":"SUM","value":{"unit":"COEF","value":"1"},"args":[],"source":{"kind":"INPUT"}}"#),
            "source має лише операнд",
        ),
        // tables
        (
            &trace_with(ONE).replace(
                "\"tables\":[]",
                r#""tables":[{"code":"t","columns":[{"key":"a","unit":"DAYS"}],"rows":[["1","2"]]}]"#,
            ),
            "рядок 0 має не стільки клітинок",
        ),
        (
            &trace_with(ONE).replace(
                "\"tables\":[]",
                r#""tables":[{"code":"t","columns":[{"key":"a","unit":"DAYS"}],"rows":[],"totals":{"b":"1"}}]"#,
            ),
            "підсумок стовпця «b», якого немає",
        ),
    ];
    for (json, expected) in rejected {
        let message = error_of(json);
        assert!(
            message.contains(expected),
            "{json}\n→ {message}\n≠ {expected}"
        );
    }
    assert!(
        TraceError::Json {
            message: "x".to_string()
        }
        .to_string()
        .starts_with("Некоректний JSON сліду розрахунку")
    );
}

#[test]
fn the_explicit_defaults_are_read_and_written_the_short_way() {
    let round = r#"{"op":"ROUND","scale":0,"mode":"HALF_UP","value":{"unit":"COEF","value":"1"},"args":[ONE]}"#
        .replace("ONE", ONE);
    let json = trace_with(&round).replace(
        "\"tables\":[]",
        r#""tables":[{"code":"t","columns":[{"key":"a","unit":"DAYS"}],"rows":[],"totals":{},"truncated":false}]"#,
    );
    let trace = Trace::from_json(&json).unwrap();
    let canonical = trace.to_json();
    assert!(!canonical.contains("mode") && !canonical.contains("totals"));
    assert!(!canonical.contains("truncated"));
    assert_eq!(Trace::from_json(&canonical).unwrap(), trace);
    assert_eq!(trace.verify(), Ok(()));
}
