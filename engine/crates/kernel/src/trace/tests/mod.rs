//! Tests of the trace builder: the ten examples of the design, random trees, the JSON form and
//! the edges.

mod currency;
mod edges;
pub(crate) mod examples;
mod json;
pub(crate) mod props;

use rust_decimal::Decimal;
use serde_json::Value as Json;

use super::{Calc, Trace, Val};
use crate::{Amount, Date, Id, Period};

pub(crate) fn a(s: &str) -> Amount {
    s.parse().unwrap()
}

pub(crate) fn d(s: &str) -> Decimal {
    Decimal::from_str_exact(s).unwrap()
}

pub(crate) fn date(y: i32, m: u32, day: u32) -> Date {
    Date::from_ymd_opt(y, m, day).unwrap()
}

pub(crate) fn period(s: &str) -> Period {
    s.parse().unwrap()
}

/// A fictional identifier.
pub(crate) fn id(n: u128) -> Id {
    Id::from_u128(n)
}

pub(crate) fn json_of(trace: &Trace) -> Json {
    serde_json::to_value(trace).unwrap()
}

/// The number written with all its decimals: `510.48` and `510.4800` differ.
pub(crate) fn exact(v: &Val) -> String {
    v.decimal().to_string()
}

/// Runs a calculation with recording on and off and checks what must hold for every trace: both
/// runs give the same number, decimals and unit; nothing is recorded when off; re-evaluating the
/// tree gives the number; the trace is consistent; the JSON reads back equal, gives the same bytes
/// and evaluates to the same number.
pub(crate) fn run(rule: &'static str, build: impl Fn(&mut Calc) -> Val) -> (Val, Trace) {
    let mut on = Calc::on();
    let v = build(&mut on);
    let trace = on.finish(rule, &v).expect("the recording is on");

    let mut off = Calc::off();
    let w = build(&mut off);
    assert!(
        w.node.is_none(),
        "{rule}: a node was made with the recording off"
    );
    assert!(off.finish(rule, &w).is_none());
    assert_eq!(exact(&v), exact(&w), "{rule}: on and off differ");
    assert_eq!(v.unit(), w.unit(), "{rule}: on and off differ in the unit");

    assert_eq!(
        trace.eval().map(|x| x.to_string()),
        Ok(exact(&v)),
        "{rule}: eval"
    );
    assert_eq!(trace.verify(), Ok(()), "{rule}: verify");
    assert_eq!(trace.result(), v.value());
    assert_eq!(trace.rule(), rule);

    let json = trace.to_json();
    let back = Trace::from_json(&json).unwrap_or_else(|e| panic!("{rule}: {e}\n{json}"));
    assert_eq!(back, trace, "{rule}: the trace read back differs");
    assert_eq!(
        back.to_json(),
        json,
        "{rule}: the bytes differ after a round trip"
    );
    assert_eq!(back.eval(), trace.eval(), "{rule}: eval after a round trip");
    assert_eq!(back.verify(), Ok(()));
    #[cfg(feature = "schema")]
    super::schema::tests::assert_matches(&trace);
    (v, trace)
}
