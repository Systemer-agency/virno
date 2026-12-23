//! Re-evaluation of a stored trace: computes the tree again from its leaves and checks that every
//! value written in it follows from the values below it.

use rust_decimal::Decimal;

use super::arith::{self, ArithError};
use super::value::{Num, derive};
use super::{Node, NodeKind, Source, Trace, TraceError, TraceTable, Unit, Value};

/// Where a node is, for the message of an error: `children[average].formula.args[0]`.
#[derive(Default)]
struct Path(Vec<Step>);

enum Step {
    Child(String),
    Arg(usize),
}

impl Path {
    fn render(&self) -> String {
        let mut out = String::new();
        let mut in_formula = false;
        for step in &self.0 {
            match step {
                Step::Child(key) => {
                    if !out.is_empty() {
                        out.push('.');
                    }
                    out.push_str(&format!("children[{key}]"));
                    in_formula = false;
                }
                Step::Arg(i) => {
                    if !in_formula {
                        if !out.is_empty() {
                            out.push('.');
                        }
                        out.push_str("formula");
                        in_formula = true;
                    }
                    out.push_str(&format!(".args[{i}]"));
                }
            }
        }
        if !in_formula {
            if !out.is_empty() {
                out.push('.');
            }
            out.push_str("formula");
        }
        out
    }

    /// The path of the trace itself, not of a node of its formula.
    fn render_trace(&self) -> String {
        let keys: Vec<String> = self
            .0
            .iter()
            .filter_map(|s| match s {
                Step::Child(key) => Some(format!("children[{key}]")),
                Step::Arg(_) => None,
            })
            .collect();
        if keys.is_empty() {
            "trace".to_string()
        } else {
            keys.join(".")
        }
    }

    fn arith(&self, node: &Node, e: ArithError) -> TraceError {
        let path = self.render();
        match e {
            ArithError::DivisionByZero => TraceError::DivisionByZero { path },
            ArithError::Overflow => TraceError::Overflow { path },
            ArithError::ZeroWeights => TraceError::ZeroWeights { path },
            ArithError::Arity => TraceError::Arity {
                path,
                // saturate: a node that is not an operation has no operation code
                op: node.op().map_or("", |op| op.code()),
                found: node.args().len(),
            },
        }
    }
}

impl Trace {
    /// Computes the formula again from its leaves (the operands, the columns of the tables and the
    /// results of the nested traces, themselves computed again) with the arithmetic the builder
    /// used. For a trace made by [`super::Calc`] this is the number of [`Trace::result`], digit for
    /// digit, also after the trace went through JSON.
    ///
    /// The numbers written in the nodes above the leaves are not trusted: each is computed again,
    /// and a tampered one does not change the result ([`Trace::verify`] is the check that names
    /// it). Only the trailing zeros of a written number are kept while the number is the same.
    pub fn eval(&self) -> Result<Decimal, TraceError> {
        eval_node(self, &self.formula, &mut Path::default())
    }

    /// Checks that the trace is consistent:
    ///
    /// * the value of every operation follows from the values of its arguments, and the result of
    ///   the trace is the value of the formula's root;
    /// * a nested-trace node names a nested trace and carries its result; a column-sum node names a
    ///   column and carries the sum of its cells (for a truncated table, its total);
    /// * a reason of a node is among the reasons of the trace; an operand read from a table of the
    ///   trace names a column of it;
    /// * the tables are well-formed: unique codes and keys, a cell per column, every cell and total
    ///   written the way the unit of the column writes it;
    /// * every nested trace is consistent in the same way.
    ///
    /// The first discrepancy is returned with the position of the node.
    pub fn verify(&self) -> Result<(), TraceError> {
        verify_trace(self, &mut Path::default())
    }
}

/// The value of the operation of `node` applied to `args`.
fn apply(node: &Node, args: &[Decimal], path: &Path) -> Result<Decimal, TraceError> {
    let NodeKind::Op { op, .. } = &node.kind else {
        return Ok(node.num.v);
    };
    arith::apply(op, args).map_err(|e| path.arith(node, e))
}

fn eval_node(trace: &Trace, node: &Node, path: &mut Path) -> Result<Decimal, TraceError> {
    let v = match &node.kind {
        NodeKind::Operand { .. } => node.num.v,
        NodeKind::Child { key } => {
            let child = trace.child(key).ok_or_else(|| TraceError::UnknownChild {
                path: path.render(),
                key: key.to_string(),
            })?;
            path.0.push(Step::Child(key.to_string()));
            let v = eval_node(child, &child.formula, path)?;
            path.0.pop();
            v
        }
        NodeKind::SumOf { table, column } => column_value(trace, table, column, path)?,
        NodeKind::Op { args, .. } => {
            let mut values = Vec::with_capacity(args.len());
            for (i, arg) in args.iter().enumerate() {
                path.0.push(Step::Arg(i));
                values.push(eval_node(trace, arg, path)?);
                path.0.pop();
            }
            apply(node, &values, path)?
        }
    };
    Ok(settle(node, v))
}

/// The recomputed number of a node with the decimals the builder kept. The builder may keep more
/// zeros than the plain result has (a `MONEY` total of no rows is `0.00`, a value renamed by
/// `Calc::as_unit` keeps the decimals of its former unit). So while the number is the one written
/// in the node, its text is taken as written, and the arguments of the next operation are exactly
/// the ones the builder had. A different number is returned in the normal form of the unit.
fn settle(node: &Node, v: Decimal) -> Decimal {
    if v == node.num.v {
        node.num.v
    } else {
        Num::new(node.num.unit, v).v
    }
}

/// The column sum that a `sumOf` node stands for: the sum of the cells, or the total if rows were
/// cut off.
fn column_value(
    trace: &Trace,
    table: &str,
    column: &str,
    path: &Path,
) -> Result<Decimal, TraceError> {
    let unknown = || TraceError::UnknownColumn {
        path: path.render(),
        table: table.to_string(),
        column: column.to_string(),
    };
    let t = trace.table(table).ok_or_else(unknown)?;
    let index = t.index(column).ok_or_else(unknown)?;
    if matches!(
        t.columns[index].unit,
        Unit::Date | Unit::Period | Unit::Text
    ) {
        return Err(unknown());
    }
    if t.is_truncated() {
        return cell_number(t, index, t.total_of(column).ok_or_else(unknown)?, None);
    }
    let mut sum = Decimal::ZERO;
    for (row, cells) in t.rows.iter().enumerate() {
        if let Some(text) = cells.get(index).and_then(|c| c.as_deref()) {
            sum = arith::add(sum, cell_number(t, index, text, Some(row))?).map_err(|_| {
                TraceError::Overflow {
                    path: path.render(),
                }
            })?;
        }
    }
    Ok(sum)
}

/// The number in a column cell (`row` is its row, `None` for the total): the text must be written
/// the way the unit of the column writes it.
fn cell_number(
    table: &TraceTable,
    column: usize,
    text: &str,
    row: Option<usize>,
) -> Result<Decimal, TraceError> {
    Value::parse(table.columns[column].unit, text)
        // saturate: a cell that is no number of its unit is the error of the cell below
        .ok()
        .and_then(|v| v.decimal())
        .ok_or_else(|| TraceError::BadCell {
            table: table.code.to_string(),
            column: table.columns[column].key.to_string(),
            row,
            text: text.to_string(),
        })
}

fn verify_trace(trace: &Trace, path: &mut Path) -> Result<(), TraceError> {
    let duplicate = |what: &'static str, key: &str| TraceError::Duplicate {
        path: path.render_trace(),
        what,
        key: key.to_string(),
    };
    for (i, table) in trace.tables.iter().enumerate() {
        if trace.tables[..i].iter().any(|t| t.code == table.code) {
            return Err(duplicate("table", &table.code));
        }
        verify_table(table).map_err(|e| {
            // A duplicate column is named with the place of its trace.
            if let TraceError::Duplicate { what, key, .. } = &e {
                duplicate(what, key)
            } else {
                e
            }
        })?;
    }
    for (i, child) in trace.children.iter().enumerate() {
        if trace.children[..i].iter().any(|c| c.key == child.key) {
            return Err(duplicate("child", &child.key));
        }
    }
    verify_node(trace, &trace.formula, path)?;
    if !trace.result.same(&trace.formula.num) {
        return Err(TraceError::Mismatch {
            path: path.render_trace(),
            stated: trace.result.describe(),
            computed: trace.formula.num.describe(),
        });
    }
    for child in &trace.children {
        path.0.push(Step::Child(child.key.to_string()));
        verify_trace(&child.trace, path)?;
        path.0.pop();
    }
    Ok(())
}

fn verify_table(table: &TraceTable) -> Result<(), TraceError> {
    for (i, column) in table.columns.iter().enumerate() {
        if table.columns[..i].iter().any(|c| c.key == column.key) {
            return Err(TraceError::Duplicate {
                path: String::new(),
                what: "column",
                key: format!("{}.{}", table.code, column.key),
            });
        }
    }
    let bad = |column: usize, row: Option<usize>, text: &str| TraceError::BadCell {
        table: table.code.to_string(),
        column: table
            .columns
            .get(column)
            .map_or_else(|| column.to_string(), |c| c.key.to_string()),
        row,
        text: text.to_string(),
    };
    for (r, cells) in table.rows.iter().enumerate() {
        if cells.len() != table.columns.len() {
            return Err(bad(cells.len().min(table.columns.len()), Some(r), ""));
        }
        for (c, cell) in cells.iter().enumerate() {
            if let Some(text) = cell {
                Value::parse(table.columns[c].unit, text).map_err(|_| bad(c, Some(r), text))?;
            }
        }
    }
    for (c, text) in &table.totals {
        let unit = table
            .columns
            .get(*c)
            .ok_or_else(|| bad(*c, None, text))?
            .unit;
        Value::parse(unit, text).map_err(|_| bad(*c, None, text))?;
    }
    Ok(())
}

fn verify_node(trace: &Trace, node: &Node, path: &mut Path) -> Result<(), TraceError> {
    if let Some(code) = node.reason()
        && !trace.reasons.iter().any(|r| r.code == code)
    {
        return Err(TraceError::UnknownReason {
            path: path.render(),
            code: code.to_string(),
        });
    }
    let mismatch = |path: &Path, computed: Num| TraceError::Mismatch {
        path: path.render(),
        stated: node.num.describe(),
        computed: Num::new_in(node.num.unit, computed.v, computed.cur).describe(),
    };
    match &node.kind {
        NodeKind::Operand { source, .. } => {
            if let Source::Table { table, column } = source
                && trace.table(table).and_then(|t| t.index(column)).is_none()
            {
                return Err(TraceError::UnknownColumn {
                    path: path.render(),
                    table: table.clone(),
                    column: column.clone(),
                });
            }
        }
        NodeKind::Child { key } => {
            let child = trace.child(key).ok_or_else(|| TraceError::UnknownChild {
                path: path.render(),
                key: key.to_string(),
            })?;
            if child.result.v != node.num.v || child.result.cur != node.num.cur {
                return Err(mismatch(path, child.result));
            }
        }
        NodeKind::SumOf { table, column } => {
            let sum = column_value(trace, table, column, path)?;
            // A column has no currency.
            if sum != node.num.v || node.num.cur.is_some() {
                return Err(mismatch(path, Num::new(node.num.unit, sum)));
            }
            // A total shown under the column must be the number the formula uses.
            if let Some(t) = trace.table(table)
                && let (Some(index), Some(total)) = (t.index(column), t.total_of(column))
            {
                let total = cell_number(t, index, total, None)?;
                if total != node.num.v {
                    return Err(mismatch(path, Num::new(node.num.unit, total)));
                }
            }
        }
        NodeKind::Op { op, args } => {
            let mut values = Vec::with_capacity(args.len());
            for (i, arg) in args.iter().enumerate() {
                path.0.push(Step::Arg(i));
                verify_node(trace, arg, path)?;
                path.0.pop();
                values.push(arg.num.v);
            }
            let computed = apply(node, &values, path)?;
            // The currency the operation yields for its arguments, kept by the unit of the node (a
            // unit renamed by `Calc::as_unit` that has no currency drops it).
            let nums: Vec<Num> = args.iter().map(|a| a.num).collect();
            let derived = derive(op, &nums, computed);
            let cur = Num::new_in(node.num.unit, node.num.v, derived.cur).cur;
            if computed != node.num.v || cur != node.num.cur {
                return Err(mismatch(
                    path,
                    Num {
                        v: computed,
                        cur,
                        ..node.num
                    },
                ));
            }
        }
    }
    Ok(())
}
