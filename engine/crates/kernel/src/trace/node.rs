//! The tree of a formula: operations over operands, sums of table columns and nested traces.

use std::borrow::Cow;
use std::sync::Arc;

use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};

use super::value::Num;
use super::{Source, Unit, Value};

/// The rounding rule of a `ROUND` node. The default is the rounding of the whole engine
/// ([`crate::ROUNDING`], half away from zero); the others exist for norms that say otherwise
/// (rounding up to whole days, truncation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Rounding {
    /// Half away from zero: `2.675` → `2.68`, `-1.005` → `-1.01` (`Amount::new`).
    #[default]
    HalfUp,
    /// Half to the even digit (`Decimal::round_dp`).
    HalfEven,
    /// Away from zero.
    Up,
    /// Towards zero: the extra digits are dropped.
    Down,
    /// Towards +∞.
    Ceil,
    /// Towards −∞.
    Floor,
}

impl Rounding {
    /// Every rule, in the order of the JSON Schema.
    pub const ALL: [Rounding; 6] = [
        Rounding::HalfUp,
        Rounding::HalfEven,
        Rounding::Up,
        Rounding::Down,
        Rounding::Ceil,
        Rounding::Floor,
    ];

    /// The code of the rule in JSON (`HALF_UP`).
    pub fn code(self) -> &'static str {
        match self {
            Rounding::HalfUp => "HALF_UP",
            Rounding::HalfEven => "HALF_EVEN",
            Rounding::Up => "UP",
            Rounding::Down => "DOWN",
            Rounding::Ceil => "CEIL",
            Rounding::Floor => "FLOOR",
        }
    }

    pub(crate) fn strategy(self) -> RoundingStrategy {
        match self {
            Rounding::HalfUp => RoundingStrategy::MidpointAwayFromZero,
            Rounding::HalfEven => RoundingStrategy::MidpointNearestEven,
            Rounding::Up => RoundingStrategy::AwayFromZero,
            Rounding::Down => RoundingStrategy::ToZero,
            Rounding::Ceil => RoundingStrategy::ToPositiveInfinity,
            Rounding::Floor => RoundingStrategy::ToNegativeInfinity,
        }
    }

    /// The name of the rounding in the text of a formula (`round2(…)`).
    fn function(self) -> &'static str {
        match self {
            Rounding::HalfUp => "round",
            Rounding::HalfEven => "roundEven",
            Rounding::Up => "roundUp",
            Rounding::Down => "trunc",
            Rounding::Ceil => "ceil",
            Rounding::Floor => "floor",
        }
    }
}

/// The operation of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    /// `args[0] + args[1]`.
    Add,
    /// `args[0] − args[1]`.
    Sub,
    /// `args[0] × args[1]`.
    Mul,
    /// `args[0] / args[1]`.
    Div,
    /// The smallest of one or more arguments (the first of equal ones).
    Min,
    /// The largest of one or more arguments (the first of equal ones).
    Max,
    /// `−args[0]`.
    Neg,
    /// The sum of any number of arguments; zero for none.
    Sum,
    /// `args[0]` rounded to `scale` decimals by `mode`; the result has exactly `scale` decimals.
    Round { scale: u32, mode: Rounding },
    /// The share number `index` (from zero) of `args[0]` distributed proportionally to the weights
    /// `args[1..]`, as `Amount::allocate` does: every share is cut to `scale` decimals, and the
    /// units left over go to the shares with the largest cut-off remainders.
    Allocate { index: usize, scale: u32 },
}

/// The code of an operation in JSON without its parameters (`ROUND` of [`Op::Round`]): the closed
/// list the reader of a formula matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OpCode {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
    Neg,
    Sum,
    Round,
    Allocate,
}

impl OpCode {
    /// Every code, in the order of the JSON Schema.
    pub const ALL: [OpCode; 10] = [
        OpCode::Add,
        OpCode::Sub,
        OpCode::Mul,
        OpCode::Div,
        OpCode::Min,
        OpCode::Max,
        OpCode::Neg,
        OpCode::Sum,
        OpCode::Round,
        OpCode::Allocate,
    ];

    /// The code in JSON (`ROUND`).
    pub const fn code(self) -> &'static str {
        match self {
            OpCode::Add => "ADD",
            OpCode::Sub => "SUB",
            OpCode::Mul => "MUL",
            OpCode::Div => "DIV",
            OpCode::Min => "MIN",
            OpCode::Max => "MAX",
            OpCode::Neg => "NEG",
            OpCode::Sum => "SUM",
            OpCode::Round => "ROUND",
            OpCode::Allocate => "ALLOCATE",
        }
    }

    /// The operation for a JSON code; `None` if there is no such operation.
    pub fn parse(code: &str) -> Option<OpCode> {
        OpCode::ALL.into_iter().find(|c| c.code() == code)
    }
}

impl Op {
    /// Every code of an operation, in the order of the JSON Schema.
    pub const CODES: [&'static str; 10] = [
        OpCode::Add.code(),
        OpCode::Sub.code(),
        OpCode::Mul.code(),
        OpCode::Div.code(),
        OpCode::Min.code(),
        OpCode::Max.code(),
        OpCode::Neg.code(),
        OpCode::Sum.code(),
        OpCode::Round.code(),
        OpCode::Allocate.code(),
    ];

    /// The code of the operation without its parameters.
    pub fn op_code(&self) -> OpCode {
        match self {
            Op::Add => OpCode::Add,
            Op::Sub => OpCode::Sub,
            Op::Mul => OpCode::Mul,
            Op::Div => OpCode::Div,
            Op::Min => OpCode::Min,
            Op::Max => OpCode::Max,
            Op::Neg => OpCode::Neg,
            Op::Sum => OpCode::Sum,
            Op::Round { .. } => OpCode::Round,
            Op::Allocate { .. } => OpCode::Allocate,
        }
    }

    /// The code of the operation in JSON (`ROUND`).
    pub fn code(&self) -> &'static str {
        self.op_code().code()
    }
}

/// What a node is.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    /// An operation over the values of `args`.
    Op { op: Op, args: Vec<Arc<Node>> },
    /// A value that came from outside the formula: the code of its role in the rule (`income`,
    /// `rate`) and where it was read.
    Operand {
        code: Cow<'static, str>,
        source: Source,
    },
    /// The sum of a column in a table of the same trace.
    SumOf {
        table: Cow<'static, str>,
        column: Cow<'static, str>,
    },
    /// The result of the nested trace `key` of the same trace.
    Child { key: Cow<'static, str> },
}

/// A node of a formula with the value the calculation got at it. Nodes are made only by
/// [`super::Calc`] (the value is computed by the call that makes the node) and by reading a
/// stored trace; [`super::Trace::verify`] tells whether the values of a stored tree still follow
/// from its leaves.
#[derive(Debug, Clone)]
pub struct Node {
    pub(crate) kind: NodeKind,
    pub(crate) num: Num,
    pub(crate) reason: Option<Cow<'static, str>>,
    /// The number of tree levels from this node down (1 for a leaf).
    pub(crate) depth: usize,
}

impl PartialEq for Node {
    fn eq(&self, other: &Node) -> bool {
        self.num.same(&other.num) && self.reason == other.reason && self.kind == other.kind
    }
}

impl Node {
    pub(crate) fn leaf(kind: NodeKind, num: Num) -> Node {
        Node {
            kind,
            num,
            reason: None,
            depth: 1,
        }
    }

    pub(crate) fn new_operand(code: Cow<'static, str>, num: Num, source: Source) -> Node {
        Node::leaf(NodeKind::Operand { code, source }, num)
    }

    pub(crate) fn new_op(op: Op, num: Num, args: Vec<Arc<Node>>) -> Node {
        // saturate: a node without arguments is a leaf: depth 1
        let depth = 1 + args.iter().map(|a| a.depth).max().unwrap_or(0);
        Node {
            kind: NodeKind::Op { op, args },
            num,
            reason: None,
            depth,
        }
    }

    pub fn kind(&self) -> &NodeKind {
        &self.kind
    }

    /// The value the calculation got at the node.
    pub fn value(&self) -> Value {
        Value::from_num(self.num)
    }

    /// The number of [`Node::value`]; for `DATE` and `PERIOD` it is the number of the day and of
    /// the month.
    pub fn decimal(&self) -> Decimal {
        self.num.v
    }

    pub fn unit(&self) -> Unit {
        self.num.unit
    }

    /// The code of the reason this branch was taken for; the reason itself is in
    /// [`super::Trace::reasons`].
    pub fn reason(&self) -> Option<&str> {
        self.reason.as_deref()
    }

    /// The arguments of an operation; empty for the other kinds.
    pub fn args(&self) -> &[Arc<Node>] {
        match &self.kind {
            NodeKind::Op { args, .. } => args,
            NodeKind::Operand { .. } | NodeKind::SumOf { .. } | NodeKind::Child { .. } => &[],
        }
    }

    /// The operation of the node, if it is one.
    pub fn op(&self) -> Option<Op> {
        match &self.kind {
            NodeKind::Op { op, .. } => Some(*op),
            NodeKind::Operand { .. } | NodeKind::SumOf { .. } | NodeKind::Child { .. } => None,
        }
    }

    /// The code and the source of an operand.
    pub fn operand(&self) -> Option<(&str, &Source)> {
        match &self.kind {
            NodeKind::Operand { code, source } => Some((code, source)),
            NodeKind::Op { .. } | NodeKind::SumOf { .. } | NodeKind::Child { .. } => None,
        }
    }

    /// Calls `visit` for the node and every node below it, parents first.
    pub fn walk<'a>(&'a self, visit: &mut dyn FnMut(&'a Node)) {
        visit(self);
        for arg in self.args() {
            arg.walk(visit);
        }
    }

    /// The number of nodes of the tree.
    pub fn count(&self) -> usize {
        let mut n = 0;
        self.walk(&mut |_| n += 1);
        n
    }

    /// The number of levels in the tree (1 for a leaf).
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// The formula on one line in terms of the codes of its operands, in calculation order:
    /// `round2((income − psp) × rate)`. Operations of equal precedence go left to right without
    /// brackets, so `a − (b − c)` keeps them; a nested trace is written as its key, and a column
    /// sum as `sum(table.column)`.
    pub fn infix(&self) -> String {
        let mut out = String::new();
        self.write_infix(&mut out, 0);
        out
    }

    /// Writes the node; `min` is the lowest precedence that needs no brackets here.
    fn write_infix(&self, out: &mut String, min: u8) {
        let (op, args) = match &self.kind {
            NodeKind::Operand { code, .. } => return out.push_str(code),
            NodeKind::Child { key } => return out.push_str(key),
            NodeKind::SumOf { table, column } => {
                return out.push_str(&format!("sum({table}.{column})"));
            }
            NodeKind::Op { op, args } => (*op, args),
        };
        let binary = |out: &mut String, sign: &str, level: u8| {
            let brackets = level < min;
            if brackets {
                out.push('(');
            }
            for (i, arg) in args.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                    out.push_str(sign);
                    out.push(' ');
                }
                arg.write_infix(out, if i == 0 { level } else { level + 1 });
            }
            if brackets {
                out.push(')');
            }
        };
        let call = |out: &mut String, name: &str| {
            out.push_str(name);
            out.push('(');
            for (i, arg) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                arg.write_infix(out, 0);
            }
            out.push(')');
        };
        match op {
            Op::Add => binary(out, "+", 1),
            Op::Sub => binary(out, "−", 1),
            Op::Mul => binary(out, "×", 2),
            Op::Div => binary(out, "/", 2),
            Op::Neg => {
                out.push('−');
                for arg in args {
                    arg.write_infix(out, 3);
                }
            }
            Op::Min => call(out, "min"),
            Op::Max => call(out, "max"),
            Op::Sum => call(out, "sum"),
            Op::Round { scale, mode } => call(out, &format!("{}{scale}", mode.function())),
            Op::Allocate { index, scale } => {
                out.push_str(&format!("allocate{scale}[{index}]("));
                for (i, arg) in args.iter().enumerate() {
                    match i {
                        0 => {}
                        1 => out.push_str("; "),
                        _ => out.push_str(", "),
                    }
                    arg.write_infix(out, 0);
                }
                out.push(')');
            }
        }
    }
}
