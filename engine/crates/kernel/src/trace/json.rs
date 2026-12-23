//! The JSON form of a trace. Serialization writes the fields in a fixed order and omits empty ones
//! by a single rule, so equal traces give equal bytes; deserialization accepts only that form
//! (unknown fields and values that are not canonical are errors).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use serde::de::Error as _;
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::value::Num;
use super::{
    Child, Column, Node, NodeKind, Op, OpCode, Reason, Rounding, Source, Trace, TraceError,
    TraceTable, Unit, Value,
};
use crate::Currency;

impl Trace {
    /// The canonical JSON of the trace: compact, the fields in a fixed order. Equal traces give
    /// equal texts, so the text can be hashed and compared.
    #[expect(
        clippy::expect_used,
        reason = "the serialization cannot fail: every map has string keys and every value is \
                  a string, a number or a structure of them (no float, no fallible `Serialize`)"
    )]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a trace serializes: string keys, no fallible value")
    }

    /// Reads a trace from the JSON of [`Trace::to_json`]. It checks the structure and the form of
    /// every value; [`Trace::verify`] checks whether the values follow from each other.
    pub fn from_json(json: &str) -> Result<Trace, TraceError> {
        serde_json::from_str(json).map_err(|e| TraceError::Json {
            message: e.to_string(),
        })
    }
}

// ---- values ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawValue {
    unit: Unit,
    value: String,
    /// The currency letter code of an amount or a rate, as [`write_value`] writes it: three capital
    /// letters, never `UAH` (an amount in hryvnias has no `currency`).
    #[serde(default)]
    currency: Option<String>,
}

impl RawValue {
    fn value(self) -> Result<Value, TraceError> {
        let currency = match &self.currency {
            None => None,
            Some(code) => Some(
                Currency::parse(code)
                    // saturate: a code that is not a currency is refused below with its text
                    .ok()
                    .filter(|c| c.as_str() == code)
                    .ok_or_else(|| TraceError::InvalidValue {
                        unit: self.unit.code(),
                        text: format!("{} {code}", self.value),
                    })?,
            ),
        };
        Value::parse_in(self.unit, &self.value, currency)
    }

    /// The value of a node or of a result: a number.
    fn num(self) -> Result<Num, TraceError> {
        let invalid = TraceError::InvalidValue {
            unit: self.unit.code(),
            text: self.value.clone(),
        };
        self.value()?.num().ok_or(invalid)
    }
}

/// Writes `unit`, `value` and, for an amount or a rate in a foreign currency, `currency`; it comes
/// last so that a value in hryvnias is written as it was before currencies existed.
fn write_value<M: SerializeMap>(
    map: &mut M,
    unit: Unit,
    text: &str,
    currency: Option<Currency>,
) -> Result<(), M::Error> {
    map.serialize_entry("unit", &unit)?;
    map.serialize_entry("value", text)?;
    if let Some(c) = currency {
        map.serialize_entry("currency", c.as_str())?;
    }
    Ok(())
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        write_value(&mut map, self.unit(), &self.to_string(), self.currency())?;
        map.end()
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        RawValue::deserialize(deserializer)?
            .value()
            .map_err(D::Error::custom)
    }
}

impl Serialize for Num {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        write_value(&mut map, self.unit, &self.to_string(), self.cur)?;
        map.end()
    }
}

// ---- nodes ----

/// The arguments of an operation as a JSON array.
struct Args<'a>(&'a [Arc<Node>]);

impl Serialize for Args<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(|node| &**node))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SumOf<'a> {
    table: Cow<'a, str>,
    column: Cow<'a, str>,
}

impl Serialize for Node {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        // The key that identifies the kind comes first, then the value, the reason and the rest.
        match &self.kind {
            NodeKind::Op { op, .. } => {
                map.serialize_entry("op", op.code())?;
                match op {
                    Op::Round { scale, mode } => {
                        map.serialize_entry("scale", scale)?;
                        if *mode != Rounding::default() {
                            map.serialize_entry("mode", mode)?;
                        }
                    }
                    Op::Allocate { index, scale } => {
                        map.serialize_entry("index", index)?;
                        map.serialize_entry("scale", scale)?;
                    }
                    Op::Add
                    | Op::Sub
                    | Op::Mul
                    | Op::Div
                    | Op::Min
                    | Op::Max
                    | Op::Neg
                    | Op::Sum => {}
                }
            }
            NodeKind::Operand { code, .. } => map.serialize_entry("operand", code)?,
            NodeKind::SumOf { table, column } => map.serialize_entry(
                "sumOf",
                &SumOf {
                    table: Cow::Borrowed(table),
                    column: Cow::Borrowed(column),
                },
            )?,
            NodeKind::Child { key } => map.serialize_entry("child", key)?,
        }
        map.serialize_entry("value", &self.num)?;
        if let Some(reason) = &self.reason {
            map.serialize_entry("reason", reason)?;
        }
        match &self.kind {
            NodeKind::Op { args, .. } => map.serialize_entry("args", &Args(args))?,
            NodeKind::Operand { source, .. } => map.serialize_entry("source", source)?,
            NodeKind::SumOf { .. } | NodeKind::Child { .. } => {}
        }
        map.end()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawNode {
    op: Option<String>,
    scale: Option<u32>,
    mode: Option<Rounding>,
    index: Option<usize>,
    operand: Option<String>,
    sum_of: Option<SumOf<'static>>,
    child: Option<String>,
    value: RawValue,
    reason: Option<String>,
    args: Option<Vec<RawNode>>,
    source: Option<Source>,
}

/// A node structure error.
fn malformed(what: &str) -> TraceError {
    TraceError::Json {
        message: format!("вузол формули: {what}"),
    }
}

impl RawNode {
    fn op(
        code: &str,
        scale: Option<u32>,
        mode: Option<Rounding>,
        index: Option<usize>,
    ) -> Result<Op, TraceError> {
        let plain = |op: Op| match (scale, mode, index) {
            (None, None, None) => Ok(op),
            _ => Err(malformed(
                "scale, mode та index мають лише ROUND і ALLOCATE",
            )),
        };
        let scale_of = || {
            scale
                .filter(|s| *s <= rust_decimal::Decimal::MAX_SCALE)
                .ok_or_else(|| malformed("потрібен scale від 0 до 28"))
        };
        let Some(op) = OpCode::parse(code) else {
            return Err(malformed(&format!("невідома операція «{code}»")));
        };
        match op {
            OpCode::Add => plain(Op::Add),
            OpCode::Sub => plain(Op::Sub),
            OpCode::Mul => plain(Op::Mul),
            OpCode::Div => plain(Op::Div),
            OpCode::Min => plain(Op::Min),
            OpCode::Max => plain(Op::Max),
            OpCode::Neg => plain(Op::Neg),
            OpCode::Sum => plain(Op::Sum),
            OpCode::Round if index.is_none() => Ok(Op::Round {
                scale: scale_of()?,
                // saturate: a ROUND without `mode` rounds half away from zero (the default of the
                // format)
                mode: mode.unwrap_or_default(),
            }),
            OpCode::Round => Err(malformed("index має лише ALLOCATE")),
            OpCode::Allocate => match (mode, index) {
                (None, Some(index)) => Ok(Op::Allocate {
                    index,
                    scale: scale_of()?,
                }),
                _ => Err(malformed("ALLOCATE має index і scale без mode")),
            },
        }
    }

    fn node(self) -> Result<Node, TraceError> {
        let RawNode {
            op,
            scale,
            mode,
            index,
            operand,
            sum_of,
            child,
            value,
            reason,
            args,
            source,
        } = self;
        let num = value.num()?;
        let kinds = [
            op.is_some(),
            operand.is_some(),
            sum_of.is_some(),
            child.is_some(),
        ];
        if kinds.iter().filter(|present| **present).count() != 1 {
            return Err(malformed(
                "потрібен рівно один з ключів op, operand, sumOf, child",
            ));
        }
        let of_operation = scale.is_some() || mode.is_some() || index.is_some() || args.is_some();
        let node = match (op, operand, sum_of, child) {
            (Some(code), None, None, None) => {
                if source.is_some() {
                    return Err(malformed("source має лише операнд"));
                }
                let op = Self::op(&code, scale, mode, index)?;
                let args = args
                    .ok_or_else(|| malformed("операція без args"))?
                    .into_iter()
                    .map(|arg| arg.node().map(Arc::new))
                    .collect::<Result<Vec<_>, _>>()?;
                Node::new_op(op, num, args)
            }
            _ if of_operation => {
                return Err(malformed("args, scale, mode та index має лише операція"));
            }
            (None, Some(code), None, None) => {
                let source = source.ok_or_else(|| malformed("операнд без source"))?;
                Node::new_operand(Cow::Owned(code), num, source)
            }
            _ if source.is_some() => return Err(malformed("source має лише операнд")),
            (None, None, Some(sum_of), None) => Node::leaf(
                NodeKind::SumOf {
                    table: Cow::Owned(sum_of.table.into_owned()),
                    column: Cow::Owned(sum_of.column.into_owned()),
                },
                num,
            ),
            (None, None, None, Some(key)) => Node::leaf(
                NodeKind::Child {
                    key: Cow::Owned(key),
                },
                num,
            ),
            // Exactly one of the four keys is present.
            _ => return Err(malformed("вузол без виду")),
        };
        Ok(Node {
            reason: reason.map(Cow::Owned),
            ..node
        })
    }
}

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        RawNode::deserialize(deserializer)?
            .node()
            .map_err(D::Error::custom)
    }
}

// ---- tables ----

impl Serialize for Column {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("key", &self.key)?;
        map.serialize_entry("unit", &self.unit)?;
        map.end()
    }
}

/// The totals of a table as a JSON object, in column order.
struct Totals<'a>(&'a TraceTable);

impl Serialize for Totals<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.totals())
    }
}

impl Serialize for TraceTable {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("code", &self.code)?;
        map.serialize_entry("columns", &self.columns)?;
        map.serialize_entry("rows", &self.rows)?;
        if !self.totals.is_empty() {
            map.serialize_entry("totals", &Totals(self))?;
        }
        if self.truncated {
            map.serialize_entry("truncated", &true)?;
        }
        map.end()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawColumn {
    key: String,
    unit: Unit,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTable {
    code: String,
    columns: Vec<RawColumn>,
    rows: Vec<Vec<Option<String>>>,
    #[serde(default)]
    totals: Option<BTreeMap<String, String>>,
    #[serde(default)]
    truncated: Option<bool>,
}

impl RawTable {
    fn table(self) -> Result<TraceTable, TraceError> {
        let RawTable {
            code,
            columns,
            rows,
            totals,
            truncated,
        } = self;
        let malformed = |what: String| TraceError::Json {
            message: format!("таблиця «{code}»: {what}"),
        };
        if let Some(row) = rows.iter().position(|r| r.len() != columns.len()) {
            return Err(malformed(format!(
                "рядок {row} має не стільки клітинок, скільки стовпців"
            )));
        }
        let mut table = TraceTable {
            code: Cow::Owned(code.clone()),
            columns: columns
                .into_iter()
                .map(|c| Column {
                    key: Cow::Owned(c.key),
                    unit: c.unit,
                })
                .collect(),
            rows,
            totals: Vec::new(),
            // saturate: a trace without the key is not truncated (the default of the format)
            truncated: truncated.unwrap_or(false),
        };
        // saturate: a table without the key has no totals
        for (key, text) in totals.unwrap_or_default() {
            let index = table
                .index(&key)
                .ok_or_else(|| malformed(format!("підсумок стовпця «{key}», якого немає")))?;
            table.set_total(index, text);
        }
        Ok(table)
    }
}

impl<'de> Deserialize<'de> for TraceTable {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        RawTable::deserialize(deserializer)?
            .table()
            .map_err(D::Error::custom)
    }
}

// ---- traces ----

impl Trace {
    fn write_fields<M: SerializeMap>(&self, map: &mut M) -> Result<(), M::Error> {
        map.serialize_entry("rule", &self.rule)?;
        map.serialize_entry("result", &self.result)?;
        map.serialize_entry("formula", &*self.formula)?;
        map.serialize_entry("reasons", &self.reasons)?;
        map.serialize_entry("tables", &self.tables)?;
        map.serialize_entry("children", &self.children)
    }
}

impl Serialize for Trace {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(6))?;
        self.write_fields(&mut map)?;
        map.end()
    }
}

impl Serialize for Child {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(7))?;
        map.serialize_entry("key", &self.key)?;
        self.trace.write_fields(&mut map)?;
        map.end()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTrace {
    key: Option<String>,
    rule: String,
    result: RawValue,
    formula: Node,
    reasons: Vec<Reason>,
    tables: Vec<TraceTable>,
    children: Vec<RawTrace>,
}

impl RawTrace {
    fn trace(self) -> Result<Trace, TraceError> {
        Ok(Trace {
            rule: Cow::Owned(self.rule),
            result: self.result.num()?,
            formula: Arc::new(self.formula),
            reasons: self.reasons,
            tables: self.tables,
            children: self
                .children
                .into_iter()
                .map(RawTrace::child)
                .collect::<Result<_, _>>()?,
        })
    }

    fn child(mut self) -> Result<Child, TraceError> {
        let key = self.key.take().ok_or_else(|| TraceError::Json {
            message: "вкладений слід без key".to_string(),
        })?;
        Ok(Child {
            key: Cow::Owned(key),
            trace: self.trace()?,
        })
    }
}

impl<'de> Deserialize<'de> for Trace {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawTrace::deserialize(deserializer)?;
        if raw.key.is_some() {
            return Err(D::Error::custom("key має лише вкладений слід"));
        }
        raw.trace().map_err(D::Error::custom)
    }
}
