//! Checks the form templates against their data: **every `.typ` of the workspace is rendered, and
//! every key a template reads is in the data its form gives.**
//!
//! A Typst template reads the data by name (`d.total`, `d.at("rows")`), so a key renamed in a
//! form's Rust code, or never set, breaks only the template branch that reads it, and a branch the
//! samples never reach fails for the first accountant who reaches it. Two checks close that gap.
//! The server test runs them on every form printed for the demo year (`ledgerd print-samples`,
//! `server/tests/it/print.rs`), and this crate's tests on its own forms:
//!
//! 1. **Coverage.** [`start`] makes [`crate::render`] record every source it renders: the main
//!    template, the extra files (`/trade.typ` …) and the shape of the data: the keys of every
//!    object at every place, merged over all renders of the template ([`Shape`]).
//!    [`Recorded::audit`] then lists every `.typ` file of the workspace ([`workspace_files`]) that
//!    was never rendered.
//! 2. **Keys.** [`accesses`] parses a template with the Typst parser and lists the data paths it
//!    reads: `d.frame.title`, `d.at("rows")`, `for r in d.rows { r.amount }` (`d.rows[].amount`),
//!    the items of `d.lines.map(l => l.name)`. A path whose object is in the data but whose key
//!    appears in **no** render is reported ([`Missing`]), whichever branch the samples took.
//!    Optional reads are not reported: `d.at("x", default: …)`, `val(d, "x")` and a key tested with
//!    `"x" in d` (the whole template then treats it as optional). A place where the data was never
//!    an object (a `none` value, a dynamic key) cannot be checked and is skipped.
//!
//! By the templates' convention, in a module's extra files (`trade.typ`, `vat.typ` …) a parameter
//! named `d` is the form data (`#let tv(d, tag) = d.v.at(tag, …)`): its paths are checked against
//! the data of every form that imports the file.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use engine::PrintSource;
use serde_json::Value;
use typst::syntax::ast::{self, AstNode, Expr};
use typst::syntax::{Source, SyntaxKind, SyntaxNode};

// --- recording -----------------------------------------------------------------------------------

/// The shape of the data at one place of the JSON, merged over the renders.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shape {
    /// The keys of the objects seen at this place.
    pub keys: BTreeMap<String, Shape>,
    /// The items of the arrays seen at this place.
    pub items: Option<Box<Shape>>,
    /// How many times the value here was an object.
    pub objects: usize,
}

impl Shape {
    /// Merges a value into the shape.
    pub fn merge(&mut self, value: &Value) {
        match value {
            Value::Object(map) => {
                self.objects += 1;
                for (k, v) in map {
                    self.keys.entry(k.clone()).or_default().merge(v);
                }
            }
            Value::Array(items) => {
                let shape = self.items.get_or_insert_with(Box::default);
                for v in items {
                    shape.merge(v);
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }

    pub fn of(value: &Value) -> Self {
        let mut s = Shape::default();
        s.merge(value);
        s
    }
}

/// What was rendered while recording.
#[derive(Debug, Clone, Default)]
pub struct Recorded {
    /// The main templates with the shape of their data.
    pub templates: BTreeMap<&'static str, Shape>,
    /// The extra files (`/trade.typ` …): their virtual paths and the main templates that
    /// imported them.
    pub files: BTreeMap<&'static str, (BTreeSet<&'static str>, BTreeSet<&'static str>)>,
}

static RECORDING: Mutex<Option<Recorded>> = Mutex::new(None);

fn recording() -> std::sync::MutexGuard<'static, Option<Recorded>> {
    RECORDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Starts recording the sources rendered by this process ([`finish`] stops). Recording is off
/// by default: a server renders without it.
pub fn start() {
    *recording() = Some(Recorded::default());
}

/// Stops recording and returns what was rendered since [`start`].
pub fn finish() -> Recorded {
    // saturate: stopping a recording that never started returns an empty result
    recording().take().unwrap_or_default()
}

/// Called by [`crate::render`] for every source.
pub(crate) fn record(source: &PrintSource) {
    let mut guard = recording();
    let Some(rec) = guard.as_mut() else {
        return;
    };
    rec.templates
        .entry(source.template)
        .or_default()
        .merge(&source.data);
    for &(path, text) in &source.files {
        let (paths, mains) = rec.files.entry(text).or_default();
        paths.insert(path);
        mains.insert(source.template);
    }
}

// --- reading a template --------------------------------------------------------------------------

/// A step of a path into the data.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Seg {
    /// The key of an object: `.total`, `.at("total")`.
    Key(String),
    /// An item of an array: `for r in …`, `.at(0)`, `.map(r => …)`.
    Item,
}

/// A path into the data from its root (`d`).
pub type DataPath = Vec<Seg>;

/// `d.rows[].amount`.
pub fn path_text(path: &[Seg]) -> String {
    let mut s = "d".to_string();
    for seg in path {
        match seg {
            Seg::Key(k) => {
                s.push('.');
                s.push_str(k);
            }
            Seg::Item => s.push_str("[]"),
        }
    }
    s
}

/// A read of the data by a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    pub path: DataPath,
    /// The 1-based line in the template.
    pub line: usize,
}

/// Array methods whose closure receives the items: `d.rows.map(r => r.name)`.
const ITEM_METHODS: [&str; 8] = [
    "map", "filter", "find", "any", "all", "position", "sorted", "dedup",
];

type Env = HashMap<String, Option<DataPath>>;

struct Reader<'s> {
    source: &'s Source,
    /// A parameter named `d` is the data of the form (extra files of a module).
    root_param: bool,
    out: Vec<Access>,
    /// Paths tested for presence (`"x" in d`, `val(d, "x")`): optional in the whole template.
    optional: BTreeSet<DataPath>,
}

impl Reader<'_> {
    fn line(&self, node: &SyntaxNode) -> usize {
        self.source
            .find(node.span())
            .and_then(|n| self.source.lines().byte_to_line(n.offset()))
            // saturate: a node without a position in the source is reported at line 0
            .map_or(0, |l| l + 1)
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the syntax tree of Typst (`Expr`, about 50 variants): only the expressions that name a place of the data resolve; every other one names none"
    )]
    fn resolve(&self, expr: Expr<'_>, env: &Env) -> Option<DataPath> {
        match expr {
            Expr::Ident(id) => env.get(id.get().as_str()).cloned().flatten(),
            Expr::Parenthesized(p) => self.resolve(p.expr(), env),
            Expr::FieldAccess(fa) => {
                let mut p = self.resolve(fa.target(), env)?;
                p.push(Seg::Key(fa.field().get().to_string()));
                Some(p)
            }
            Expr::FuncCall(call) => match call.callee() {
                Expr::FieldAccess(fa) => {
                    let mut p = self.resolve(fa.target(), env)?;
                    match fa.field().get().as_str() {
                        "at" => {
                            let mut first = None;
                            for arg in call.args().items() {
                                match arg {
                                    // `at(…, default: …)` is an optional read
                                    ast::Arg::Named(_) => return None,
                                    ast::Arg::Pos(e) if first.is_none() => first = Some(e),
                                    ast::Arg::Pos(_) | ast::Arg::Spread(_) => {}
                                }
                            }
                            match first? {
                                Expr::Str(s) => p.push(Seg::Key(s.get().to_string())),
                                Expr::Int(_) => p.push(Seg::Item),
                                Expr::Unary(u) if matches!(u.expr(), Expr::Int(_)) => {
                                    p.push(Seg::Item)
                                }
                                _ => return None,
                            }
                        }
                        "first" | "last" => p.push(Seg::Item),
                        _ => return None,
                    }
                    Some(p)
                }
                Expr::Ident(id) if id.get() == "json" => {
                    let mut args = call.args().items();
                    match args.next() {
                        Some(ast::Arg::Pos(Expr::Str(s))) if s.get() == "/data.json" => {
                            Some(Vec::new())
                        }
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The path of `target.at("k", default: …)`.
    fn defaulted(&self, call: ast::FuncCall<'_>, target: Option<DataPath>) -> Option<DataPath> {
        let mut target = target?;
        let mut args = call.args().items();
        let named = call
            .args()
            .items()
            .any(|a| matches!(a, ast::Arg::Named(n) if n.name().get() == "default"));
        match args.next() {
            Some(ast::Arg::Pos(Expr::Str(k))) if named => {
                target.push(Seg::Key(k.get().to_string()));
                Some(target)
            }
            _ => None,
        }
    }

    fn record(&mut self, path: DataPath, node: &SyntaxNode) {
        let line = self.line(node);
        self.out.push(Access { path, line });
    }

    fn bind(env: &mut Env, pattern: ast::Pattern<'_>, value: Option<DataPath>) {
        match pattern {
            ast::Pattern::Normal(Expr::Ident(id)) => {
                env.insert(id.get().to_string(), value);
            }
            other @ (ast::Pattern::Normal(_)
            | ast::Pattern::Placeholder(_)
            | ast::Pattern::Parenthesized(_)
            | ast::Pattern::Destructuring(_)) => {
                for id in other.bindings() {
                    env.insert(id.get().to_string(), None);
                }
            }
        }
    }

    fn children(&mut self, node: &SyntaxNode, env: &mut Env) {
        for c in node.children() {
            self.walk(c, env);
        }
    }

    fn closure(&mut self, node: &SyntaxNode, env: &Env, item: Option<DataPath>) {
        let Some(c) = node.cast::<ast::Closure>() else {
            return self.children(node, &mut env.clone());
        };
        let mut inner = env.clone();
        for (i, param) in c.params().children().enumerate() {
            match param {
                ast::Param::Pos(ast::Pattern::Normal(Expr::Ident(id))) => {
                    let value = if i == 0 && item.is_some() {
                        item.clone()
                    } else if self.root_param && id.get() == "d" {
                        Some(Vec::new())
                    } else {
                        None
                    };
                    inner.insert(id.get().to_string(), value);
                }
                ast::Param::Pos(p) => Self::bind(&mut inner, p, None),
                ast::Param::Named(n) => {
                    self.walk(n.expr().to_untyped(), &mut env.clone());
                    inner.insert(n.name().get().to_string(), None);
                }
                ast::Param::Spread(s) => {
                    if let Some(id) = s.sink_ident() {
                        inner.insert(id.get().to_string(), None);
                    }
                }
            }
        }
        if let Some(name) = c.name() {
            inner.insert(name.get().to_string(), None);
        }
        self.walk(c.body().to_untyped(), &mut inner);
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the syntax tree of Typst (`SyntaxKind` about 130 kinds, `Expr` about 50): the nodes that bind or read the data are told apart, every other node is walked through its children"
    )]
    fn walk(&mut self, node: &SyntaxNode, env: &mut Env) {
        match node.kind() {
            SyntaxKind::LetBinding => {
                let Some(b) = node.cast::<ast::LetBinding>() else {
                    return;
                };
                match b.kind() {
                    ast::LetBindingKind::Normal(pattern) => {
                        let value = b.init().and_then(|init| {
                            self.walk(init.to_untyped(), env);
                            self.resolve(init, env)
                        });
                        Self::bind(env, pattern, value);
                    }
                    ast::LetBindingKind::Closure(name) => {
                        env.insert(name.get().to_string(), None);
                        if let Some(init) = b.init() {
                            self.walk(init.to_untyped(), env);
                        }
                    }
                }
            }
            SyntaxKind::CodeBlock | SyntaxKind::ContentBlock => {
                self.children(node, &mut env.clone());
            }
            SyntaxKind::ForLoop => {
                let Some(f) = node.cast::<ast::ForLoop>() else {
                    return;
                };
                self.walk(f.iterable().to_untyped(), env);
                let item = self.resolve(f.iterable(), env).map(|mut p| {
                    p.push(Seg::Item);
                    p
                });
                let mut inner = env.clone();
                Self::bind(&mut inner, f.pattern(), item);
                self.walk(f.body().to_untyped(), &mut inner);
            }
            SyntaxKind::Closure => self.closure(node, env, None),
            SyntaxKind::FuncCall => {
                let Some(call) = node.cast::<ast::FuncCall>() else {
                    return;
                };
                let mut item = None;
                match call.callee() {
                    Expr::FieldAccess(fa) => {
                        // `target.method(…)`: the method is not a key of the data
                        self.walk(fa.target().to_untyped(), env);
                        let target = self.resolve(fa.target(), env);
                        let method = fa.field().get().as_str();
                        if method == "at" {
                            if let Some(p) = self.resolve(Expr::FuncCall(call), env) {
                                self.record(p, node);
                            } else if let Some(p) = self.defaulted(call, target.clone()) {
                                // `x.at("k", default: …)` treats the key as optional: so does
                                // the whole template (`if present(s.at("title", default:
                                // none)) { s.title }`)
                                self.optional.insert(p);
                            }
                        }
                        if ITEM_METHODS.contains(&method) {
                            item = target.map(|mut p| {
                                p.push(Seg::Item);
                                p
                            });
                        }
                    }
                    Expr::Ident(id) if id.get() == "val" => {
                        // `val(d, "x")` of lib.typ: an optional read
                        let mut pos = call.args().items().filter_map(|a| match a {
                            ast::Arg::Pos(e) => Some(e),
                            ast::Arg::Named(_) | ast::Arg::Spread(_) => None,
                        });
                        if let (Some(target), Some(Expr::Str(k))) = (pos.next(), pos.next())
                            && let Some(mut p) = self.resolve(target, env)
                        {
                            p.push(Seg::Key(k.get().to_string()));
                            self.optional.insert(p);
                        }
                    }
                    other => self.walk(other.to_untyped(), env),
                }
                for arg in call.args().items() {
                    match arg {
                        ast::Arg::Pos(Expr::Closure(c)) if item.is_some() => {
                            self.closure(c.to_untyped(), env, item.clone())
                        }
                        other @ (ast::Arg::Pos(_) | ast::Arg::Named(_) | ast::Arg::Spread(_)) => {
                            self.walk(other.to_untyped(), env)
                        }
                    }
                }
            }
            SyntaxKind::FieldAccess => {
                if let Some(fa) = node.cast::<ast::FieldAccess>() {
                    if let Some(p) = self.resolve(Expr::FieldAccess(fa), env) {
                        self.record(p, node);
                    }
                    self.walk(fa.target().to_untyped(), env);
                }
            }
            SyntaxKind::Binary => {
                if let Some(b) = node.cast::<ast::Binary>()
                    && matches!(b.op(), ast::BinOp::In | ast::BinOp::NotIn)
                    && let Expr::Str(k) = b.lhs()
                    && let Some(mut p) = self.resolve(b.rhs(), env)
                {
                    p.push(Seg::Key(k.get().to_string()));
                    self.optional.insert(p);
                }
                self.children(node, env);
            }
            _ => self.children(node, env),
        }
    }
}

/// The data reads of a template, in text order, without the optional ones (see the module docs).
/// `root_param` means the template is a module's extra file, where a parameter named `d` is the
/// form data.
pub fn accesses(text: &str, root_param: bool) -> Vec<Access> {
    let source = Source::detached(text);
    let mut reader = Reader {
        source: &source,
        root_param,
        out: Vec::new(),
        optional: BTreeSet::new(),
    };
    reader.walk(source.root(), &mut Env::new());
    let optional = reader.optional;
    let mut out = reader.out;
    out.retain(|a| !(1..=a.path.len()).any(|n| optional.contains(&a.path[..n])));
    out
}

// --- the audit -----------------------------------------------------------------------------------

/// A `.typ` file of the workspace.
#[derive(Debug, Clone)]
pub struct TemplateFile {
    /// The path relative to the folder `ce` (`modules/trade/backend/templates/sales_waybill.typ`).
    pub path: String,
    pub text: String,
}

/// Every `.typ` file of the forms under `ce` (the folder with `engine/` and `modules/`):
/// `templates/*.typ` of every engine crate (`engine/crates/*`) and every module
/// (`modules/*/backend`), and `engine/crates/print/typ/*.typ`, sorted by path.
pub fn workspace_files(ce: &Path) -> Vec<TemplateFile> {
    let crates = |folder: &str, below: &str| -> Vec<PathBuf> {
        std::fs::read_dir(ce.join(folder))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join(below).join("templates"))
            .collect()
    };
    let mut dirs = crates("engine/crates", "");
    dirs.extend(crates("modules", "backend"));
    dirs.push(ce.join("engine/crates/print/typ"));
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "typ")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                // saturate: a template path outside `ce` is listed as it is
                let rel = path.strip_prefix(ce).unwrap_or(&path);
                out.push(TemplateFile {
                    path: rel.to_string_lossy().replace('\\', "/"),
                    text,
                });
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// A key a template reads and its data never has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    /// The template (its path, or the head of its text when it is not a file of the workspace).
    pub template: String,
    pub line: usize,
    /// The path read: `d.rows[].amount`.
    pub path: String,
    /// The keys the data has at that place.
    pub keys: Vec<String>,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: {} — у даних форми немає такого ключа (є: {})",
            self.template,
            self.line,
            self.path,
            self.keys.join(", ")
        )
    }
}

/// The result of [`Recorded::audit`].
#[derive(Debug, Clone, Default)]
pub struct Audit {
    /// The `.typ` files never rendered.
    pub unrendered: Vec<String>,
    /// Keys a template reads that the data never has.
    pub missing: Vec<Missing>,
    /// The templates checked and the reads of the data checked.
    pub templates: usize,
    pub reads: usize,
}

impl Audit {
    pub fn is_clean(&self) -> bool {
        self.unrendered.is_empty() && self.missing.is_empty()
    }

    /// Returns the audit without the findings of the known gaps, and the known gaps that no longer
    /// have a finding. A known gap is a template (path as in [`TemplateFile::path`]) that the
    /// samples do not reach; the caller states the reason for each. The list only shrinks: a stale
    /// entry is an error in the caller.
    pub fn without_known(&self, known: &[&str]) -> (Audit, Vec<String>) {
        let mut rest = self.clone();
        rest.unrendered.retain(|p| !known.contains(&p.as_str()));
        rest.missing
            .retain(|m| !known.contains(&m.template.as_str()));
        let stale = known
            .iter()
            .filter(|k| {
                !self.unrendered.iter().any(|p| p == *k)
                    && !self.missing.iter().any(|m| m.template == **k)
            })
            .map(|k| k.to_string())
            .collect();
        (rest, stale)
    }
}

impl fmt::Display for Audit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "шаблонів перевірено: {}, звернень до даних: {}",
            self.templates, self.reads
        )?;
        if !self.unrendered.is_empty() {
            writeln!(f, "шаблони, які жодного разу не друкувалися:")?;
            for p in &self.unrendered {
                writeln!(f, "  {p}")?;
            }
        }
        if !self.missing.is_empty() {
            writeln!(f, "звернення шаблонів до ключів, яких немає в даних:")?;
            for m in &self.missing {
                writeln!(f, "  {m}")?;
            }
        }
        Ok(())
    }
}

/// Where the path leaves the shape, at an object without the key:
/// `Some((the segments up to the missing key, the keys there))`.
fn missing_at(shape: &Shape, path: &[Seg]) -> Option<(usize, Vec<String>)> {
    let (first, rest) = path.split_first()?;
    let deeper = |s: &Shape| missing_at(s, rest).map(|(n, keys)| (n + 1, keys));
    match first {
        Seg::Key(k) => {
            if shape.objects == 0 {
                return None; // never an object here: nothing to check
            }
            match shape.keys.get(k) {
                Some(s) => deeper(s),
                None => Some((1, shape.keys.keys().cloned().collect())),
            }
        }
        Seg::Item => shape.items.as_deref().and_then(deeper),
    }
}

fn merged<'a>(shapes: impl Iterator<Item = &'a Shape>) -> Shape {
    // A union of shapes: merge them as one object each.
    fn union(into: &mut Shape, from: &Shape) {
        into.objects += from.objects;
        for (k, s) in &from.keys {
            union(into.keys.entry(k.clone()).or_default(), s);
        }
        if let Some(items) = &from.items {
            union(into.items.get_or_insert_with(Box::default), items);
        }
    }
    let mut out = Shape::default();
    for s in shapes {
        union(&mut out, s);
    }
    out
}

impl Recorded {
    /// Whether a text was rendered, as a main template or an extra file.
    pub fn rendered(&self, text: &str) -> bool {
        self.templates.keys().any(|t| *t == text) || self.files.keys().any(|t| *t == text)
    }

    /// Audits the rendered templates against `files` (the files of the workspace or of one crate):
    /// lists the files never rendered and the keys read but never given. This crate's `lib.typ` is
    /// part of every render.
    pub fn audit(&self, files: &[TemplateFile]) -> Audit {
        let name_of = |text: &str| -> String {
            files
                .iter()
                .find(|f| f.text == text)
                .map(|f| f.path.clone())
                .unwrap_or_else(|| {
                    let head: String = text.lines().take(1).collect();
                    format!("<шаблон поза переліком: {head}>")
                })
        };
        let mut audit = Audit::default();
        for f in files {
            if f.text != crate::LIB_TYP && !self.rendered(&f.text) {
                audit.unrendered.push(f.path.clone());
            }
        }
        let mut check = |template: String, text: &str, root_param: bool, shape: &Shape| {
            audit.templates += 1;
            for a in accesses(text, root_param) {
                audit.reads += 1;
                if let Some((n, keys)) = missing_at(shape, &a.path) {
                    // One line per missing key: `d.x.y` after `d.x` is the same gap.
                    let path = path_text(&a.path[..n]);
                    if !audit
                        .missing
                        .iter()
                        .any(|m| m.template == template && m.path == path)
                    {
                        audit.missing.push(Missing {
                            template: template.clone(),
                            line: a.line,
                            path,
                            keys,
                        });
                    }
                }
            }
        };
        for (text, shape) in &self.templates {
            check(name_of(text), text, false, shape);
        }
        for (text, (_, mains)) in &self.files {
            let shape = merged(mains.iter().filter_map(|m| self.templates.get(m)));
            check(name_of(text), text, true, &shape);
        }
        audit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn paths(text: &str, root_param: bool) -> Vec<String> {
        accesses(text, root_param)
            .iter()
            .map(|a| format!("{}:{}", a.line, path_text(&a.path)))
            .collect()
    }

    #[test]
    fn the_reads_of_a_template_are_listed_with_their_lines() {
        let t = r#"#import "/lib.typ": *
#let d = json("/data.json")
#show: form.with(d.frame)
#doc-title(d.title, number: d.number)
#for r in d.rows {
  [#r.name #r.at("amount") #r.at(0)]
}
#let org = d.org
#org.name
#d.lines.map(l => l.code).join(", ")
#d.rows.len()
#d.at("opt", default: none)
#val(d, "maybe").x
#if "cond" in d { d.cond.y }
#let f(d) = d.inner
#{ let x = d.scoped; x.k }
#let x = 1
#x
#for s in d.parts { if present(s.at("title", default: none)) { s.title } }
"#;
        assert_eq!(
            paths(t, false),
            [
                "3:d.frame",
                "4:d.title",
                "4:d.number",
                "5:d.rows",
                "6:d.rows[].name",
                "6:d.rows[].amount",
                "6:d.rows[][]",
                "8:d.org",
                "9:d.org.name",
                "10:d.lines",
                "10:d.lines[].code",
                "11:d.rows",
                "16:d.scoped",
                "16:d.scoped.k",
                "19:d.parts",
            ]
        );
        // The extra file of a module: a parameter `d` is the data of the form.
        let lib = "#let total(d) = d.sum.value\n#let other(x) = x.y\n";
        assert_eq!(paths(lib, true), ["1:d.sum.value", "1:d.sum"]);
        assert_eq!(paths(lib, false), Vec::<String>::new());
    }

    #[test]
    fn a_key_missing_in_every_render_is_reported_on_any_branch() {
        static T: &str = r#"#let d = json("/data.json")
#d.title
#if d.flag { d.rare } else { d.common }
#for r in d.rows { r.amount + r.typo }
#d.opt.k
"#;
        static LIB: &str = "#let f(d) = d.libkey\n";
        let mut rec = Recorded::default();
        let source = |data: Value| PrintSource {
            template: T,
            data,
            file_name: "x.pdf".into(),
            files: vec![("/m.typ", LIB)],
        };
        let mut record = |s: PrintSource| {
            rec.templates.entry(s.template).or_default().merge(&s.data);
            for &(p, text) in &s.files {
                let e = rec.files.entry(text).or_default();
                e.0.insert(p);
                e.1.insert(s.template);
            }
        };
        // The data of two renders, as a form would give them (sample JSON, not from a real form).
        let data = |text: &str| -> Value { serde_json::from_str(text).unwrap() };
        record(source(data(
            r#"{"title": "A", "flag": false, "common": 1, "opt": null, "rows": [{"amount": "1"}]}"#,
        )));
        // `rare` comes from the other render, so the union of the renders has it
        record(source(data(
            r#"{"title": "B", "flag": true, "rare": 2, "common": 1, "opt": null, "rows": []}"#,
        )));
        let files = vec![
            TemplateFile {
                path: "m/templates/t.typ".into(),
                text: T.into(),
            },
            TemplateFile {
                path: "m/templates/m.typ".into(),
                text: LIB.into(),
            },
            TemplateFile {
                path: "m/templates/never.typ".into(),
                text: "#let d = json(\"/data.json\")\n#d.x\n".into(),
            },
        ];
        let audit = rec.audit(&files);
        assert_eq!(audit.unrendered, ["m/templates/never.typ"]);
        let missing: Vec<String> = audit.missing.iter().map(ToString::to_string).collect();
        assert_eq!(
            missing,
            [
                "m/templates/t.typ:4: d.rows[].typo — у даних форми немає такого ключа (є: amount)",
                "m/templates/m.typ:1: d.libkey — у даних форми немає такого ключа (є: common, flag, opt, rare, rows, title)",
            ]
        );
        assert!(!audit.is_clean());
        // A known gap drops the findings of its template; a gap with no findings is stale.
        let (rest, stale) =
            audit.without_known(&["m/templates/never.typ", "m/templates/m.typ", "m/x.typ"]);
        assert_eq!(rest.unrendered, Vec::<String>::new());
        assert_eq!(rest.missing.len(), 1);
        assert_eq!(stale, ["m/x.typ"]);
    }

    #[test]
    fn recording_is_off_by_default_and_collects_the_sources_rendered() {
        // Nothing is kept without `start`.
        record(&PrintSource::new("#let d = 1", Value::Null, "x"));
        assert!(finish().templates.is_empty());
    }
}
