//! Validation of an instance document against a [`Schema`].
//!
//! The semantics follow XML Schema 1.0 for the supported subset, so the result agrees with
//! `xmllint --schema` on the DPS schemas (checked by `tests/it/xsd_samples.rs` against every
//! sample of `engine/crates/regforms/xsd`). Every violation is reported, not only the first: a structural error
//! of a parent (missing or misplaced element) is reported once per parent, and every child that
//! the schema declares is still checked by value.

use std::collections::HashMap;

use serde::Serialize;

use super::model::*;
use super::value::{self, Failure};
use crate::xml::{Node, XSI_NS};

/// Kind of a violation (machine code for clients and tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformViolationKind")]
pub enum ViolationKind {
    /// The root element is not the one the schema declares.
    Root,
    /// A required element is missing.
    Missing,
    /// An element is not declared at this place.
    Unexpected,
    /// The element is declared but is in the wrong order.
    Order,
    /// Two alternatives of `xs:choice` are filled.
    Choice,
    /// More occurrences than `maxOccurs`.
    TooMany,
    /// The value does not match the type.
    Value,
    /// The value differs from `fixed`.
    Fixed,
    /// `xsi:nil` on an element that is not nillable, or nil with content.
    Nil,
    /// Unknown, missing or invalid attribute.
    Attribute,
    /// Duplicate key of `xs:unique` (`ROWNUM` of a table column).
    Unique,
    /// Text where only elements are allowed, or child elements in a simple field.
    Content,
}

/// One violation with a message for the accountant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformViolation")]
pub struct Violation {
    pub kind: ViolationKind,
    /// Path of the element: `DECLARBODY/R11GB`.
    pub path: String,
    /// Tag of the field the message is about (`R11GB`).
    pub field: String,
    /// `ROWNUM` of a table cell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<String>,
    pub message: String,
    /// For [`ViolationKind::Missing`]: the element names the schema expected at that place
    /// (lets the caller replace the message with a hint about where the value comes from).
    #[serde(skip)]
    pub expected: Vec<String>,
}

struct Ctx<'a> {
    schema: &'a Schema,
    out: Vec<Violation>,
}

/// Validates the document tree `root` against `schema`.
pub fn validate(schema: &Schema, root: &Node) -> Vec<Violation> {
    let mut ctx = Ctx {
        schema,
        out: Vec::new(),
    };
    match schema.elements.get(&root.name) {
        Some(decl) if root.ns.is_empty() => ctx.element(decl, root, &root.name),
        _ => {
            // saturate: a schema without a root declaration expects DECLAR (наказ № 729)
            let expected = schema.root().map(|d| d.name.as_str()).unwrap_or("DECLAR");
            ctx.push(
                ViolationKind::Root,
                &root.name,
                root,
                format!(
                    "Кореневий елемент має бути {expected}, а у файлі — {}",
                    if root.prefix.is_empty() {
                        root.name.clone()
                    } else {
                        format!("{}:{}", root.prefix, root.name)
                    }
                ),
            );
        }
    }
    ctx.out
}

fn field_label(node: &Node) -> String {
    match node.attr("ROWNUM") {
        Some(r) => format!("Поле {}, рядок {r}", node.name),
        None => format!("Поле {}", node.name),
    }
}

impl<'a> Ctx<'a> {
    fn push(&mut self, kind: ViolationKind, path: &str, node: &Node, message: String) {
        self.out.push(Violation {
            kind,
            path: path.to_string(),
            field: node.name.clone(),
            row: node.attr("ROWNUM").map(str::to_string),
            message,
            expected: Vec::new(),
        });
    }

    fn element(&mut self, decl: &'a ElementDecl, node: &Node, path: &str) {
        let schema = self.schema;
        let resolved = schema.resolve(&decl.ty);
        let (attrs, content): (&[AttrDecl], Option<&Content>) = match resolved {
            Some(Resolved::Complex(c)) => (&c.attributes, Some(&c.content)),
            _ => (&[], None),
        };
        // attributes
        let mut nil = false;
        for a in &node.attrs {
            if a.prefix == "xmlns" || (a.prefix.is_empty() && a.name == "xmlns") {
                continue;
            }
            if a.ns == XSI_NS {
                match a.name.as_str() {
                    "nil" => nil = matches!(a.value.trim(), "true" | "1"),
                    "noNamespaceSchemaLocation" | "schemaLocation" => {}
                    other => self.push(
                        ViolationKind::Attribute,
                        path,
                        node,
                        format!(
                            "{}: атрибут xsi:{other} не підтримується",
                            field_label(node)
                        ),
                    ),
                }
                continue;
            }
            if matches!(resolved, Some(Resolved::Builtin(Builtin::AnyType))) {
                continue;
            }
            match attrs
                .iter()
                .find(|d| a.prefix.is_empty() && d.name == a.name)
            {
                None => self.push(
                    ViolationKind::Attribute,
                    path,
                    node,
                    format!(
                        "{}: атрибут {} не передбачений схемою",
                        field_label(node),
                        if a.prefix.is_empty() {
                            a.name.clone()
                        } else {
                            format!("{}:{}", a.prefix, a.name)
                        }
                    ),
                ),
                Some(d) => {
                    if value::check(schema, &d.ty, &a.value).is_err() {
                        self.push(
                            ViolationKind::Attribute,
                            path,
                            node,
                            format!(
                                "{}: атрибут {}=«{}» — має бути {}",
                                field_label(node),
                                d.name,
                                a.value,
                                value::describe(schema, &d.ty)
                            ),
                        );
                    } else if let Some(f) = &d.fixed
                        && f != &a.value
                    {
                        self.push(
                            ViolationKind::Attribute,
                            path,
                            node,
                            format!(
                                "{}: атрибут {} має дорівнювати «{f}»",
                                field_label(node),
                                d.name
                            ),
                        );
                    }
                }
            }
        }
        for d in attrs.iter().filter(|d| d.required) {
            if node.attr(&d.name).is_none() {
                self.push(
                    ViolationKind::Attribute,
                    path,
                    node,
                    format!(
                        "Поле {}: бракує обов'язкового атрибута {}",
                        node.name, d.name
                    ),
                );
            }
        }
        if nil {
            if !decl.nillable {
                self.push(
                    ViolationKind::Nil,
                    path,
                    node,
                    format!(
                        "{}: поле обов'язкове, позначка «порожньо» (xsi:nil) не допускається",
                        field_label(node)
                    ),
                );
            } else if !node.children.is_empty() || !node.text.is_empty() {
                self.push(
                    ViolationKind::Nil,
                    path,
                    node,
                    format!(
                        "{}: поле з позначкою «порожньо» (xsi:nil) має бути без значення",
                        field_label(node)
                    ),
                );
            }
            return;
        }
        match (resolved, content) {
            (Some(Resolved::Builtin(Builtin::AnyType)), _) => {}
            (Some(Resolved::Complex(_)), Some(Content::Elements(particle))) => {
                if !node.text.trim().is_empty() {
                    self.push(
                        ViolationKind::Content,
                        path,
                        node,
                        format!("Елемент {} містить текст поза полями", node.name),
                    );
                }
                self.children(decl, particle.as_ref(), node, path);
            }
            (Some(_), _) => {
                // Simple type or simple content.
                let ty = match content {
                    Some(Content::Simple(t)) => t,
                    _ => &decl.ty,
                };
                if !node.children.is_empty() {
                    self.push(
                        ViolationKind::Content,
                        path,
                        node,
                        format!(
                            "{}: поле не може містити вкладених елементів",
                            field_label(node)
                        ),
                    );
                    return;
                }
                self.simple_value(decl, ty, node, path);
            }
            (None, _) => self.push(
                ViolationKind::Value,
                path,
                node,
                format!("{}: тип поля не визначено у схемі", field_label(node)),
            ),
        }
    }

    fn simple_value(&mut self, decl: &ElementDecl, ty: &'a TypeRef, node: &Node, path: &str) {
        let schema = self.schema;
        let raw = node.text.as_str();
        match value::check(schema, ty, raw) {
            Ok(()) => {
                if let Some(f) = &decl.fixed {
                    let builtin = schema
                        .simple_chain(ty)
                        .map(|(b, _)| b)
                        // saturate: a type without a simple chain checks as a string
                        .unwrap_or(Builtin::String);
                    if value::normalize(builtin, raw) != value::normalize(builtin, f) {
                        self.push(
                            ViolationKind::Fixed,
                            path,
                            node,
                            format!(
                                "{}: значення має бути «{f}», а не «{raw}» (код форми за XSD)",
                                field_label(node)
                            ),
                        );
                    }
                }
            }
            Err(Failure::Schema(e)) => self.push(
                ViolationKind::Value,
                path,
                node,
                format!("{}: схему не вдалося застосувати ({e})", field_label(node)),
            ),
            Err(failure) => {
                let what = value::describe(schema, ty);
                let shown = if raw.is_empty() {
                    "порожнє значення".to_string()
                } else {
                    let s: String = raw.chars().take(60).collect();
                    let ell = if raw.chars().count() > 60 { "…" } else { "" };
                    format!("значення «{s}{ell}»")
                };
                let extra = match failure {
                    Failure::Length => ", неприпустима довжина",
                    Failure::Range => ", поза допустимими межами",
                    Failure::TotalDigits => ", забагато цифр",
                    Failure::FractionDigits => ", забагато знаків після крапки",
                    // The expected type named in the message is enough (a schema failure is
                    // reported above).
                    Failure::Builtin
                    | Failure::Pattern
                    | Failure::Enumeration
                    | Failure::Schema(_) => "",
                };
                let type_name = schema
                    .simple_type_name(ty)
                    .map(|n| format!(" [тип {n}]"))
                    // saturate: an anonymous type has no name to show
                    .unwrap_or_default();
                self.push(
                    ViolationKind::Value,
                    path,
                    node,
                    format!(
                        "{}: {what}; у файлі {shown}{extra}{type_name}",
                        field_label(node)
                    ),
                );
            }
        }
    }

    fn children(
        &mut self,
        decl: &'a ElementDecl,
        particle: Option<&'a Particle>,
        node: &Node,
        path: &str,
    ) {
        let schema = self.schema;
        let mut decls: HashMap<&str, &'a ElementDecl> = HashMap::new();
        if let Some(p) = particle {
            let mut all = Vec::new();
            p.elements(&mut all);
            for d in all {
                decls.insert(d.name.as_str(), d);
            }
        }
        // structure
        if let Some(v) = structure(particle, node, &decls, path, &schema.code) {
            self.out.push(v);
        }
        // children by value
        for child in &node.children {
            if !child.ns.is_empty() || !child.prefix.is_empty() {
                continue;
            }
            if let Some(d) = decls.get(child.name.as_str()) {
                let child_path = format!("{path}/{}", child.name);
                self.element(d, child, &child_path);
            }
        }
        // identity constraints
        for u in &decl.uniques {
            let mut seen: HashMap<String, usize> = HashMap::new();
            for child in node.children_named(&u.selector) {
                if let Some(v) = child.attr(&u.attribute) {
                    let key = v.trim().to_string();
                    let n = seen.entry(key.clone()).or_insert(0);
                    *n += 1;
                    if *n == 2 {
                        self.push(
                            ViolationKind::Unique,
                            &format!("{path}/{}", child.name),
                            child,
                            format!(
                                "Поле {}: {}=«{key}» повторюється — номер рядка в колонці має бути унікальним",
                                child.name, u.attribute
                            ),
                        );
                    }
                }
            }
        }
    }
}

/// Greedy matcher over a deterministic content model (the DPS schemas satisfy the Unique
/// Particle Attribution rule of XSD, so the next child always decides which particle it
/// belongs to).
struct Matcher<'n> {
    names: Vec<&'n str>,
    pos: usize,
    /// Position and expected element names of the first failure.
    fail: Option<(usize, Vec<String>)>,
}

impl<'n> Matcher<'n> {
    fn next(&self) -> Option<&'n str> {
        self.names.get(self.pos).copied()
    }

    fn particle(&mut self, p: &Particle) -> bool {
        let mut count = 0u32;
        loop {
            if !p.max().allows(count + 1) {
                return true;
            }
            if count >= p.min() {
                match self.next() {
                    Some(n) if p.starts_with(n) => {}
                    _ => return true,
                }
            }
            let before = self.pos;
            if !self.once(p) {
                return false;
            }
            count += 1;
            if self.pos == before && count >= p.min() {
                return true;
            }
        }
    }

    fn once(&mut self, p: &Particle) -> bool {
        match p {
            Particle::Element(e) => {
                if self.next() == Some(e.name.as_str()) {
                    self.pos += 1;
                    true
                } else {
                    self.fail = Some((self.pos, vec![e.name.clone()]));
                    false
                }
            }
            Particle::Sequence { items, .. } => items.iter().all(|i| self.particle(i)),
            Particle::Choice { items, .. } => {
                if let Some(n) = self.next()
                    && let Some(alt) = items.iter().find(|i| i.starts_with(n))
                {
                    return self.particle(alt);
                }
                if items.iter().any(Particle::nullable) {
                    return true;
                }
                let mut expected = Vec::new();
                p.first(&mut expected);
                self.fail = Some((self.pos, expected));
                false
            }
        }
    }
}

fn list(names: &[String]) -> String {
    match names {
        [one] => one.clone(),
        many => format!("одного з: {}", many.join(", ")),
    }
}

/// Order index of every element name in the model (document order of declarations).
fn order(particle: &Particle) -> HashMap<String, usize> {
    let mut all = Vec::new();
    particle.elements(&mut all);
    all.iter()
        .enumerate()
        .map(|(i, d)| (d.name.clone(), i))
        .collect()
}

/// Whether `a` and `b` are alternatives of the same `xs:choice`.
fn in_conflict(p: &Particle, a: &str, b: &str) -> bool {
    match p {
        Particle::Element(_) => false,
        Particle::Sequence { items, .. } => items.iter().any(|i| in_conflict(i, a, b)),
        Particle::Choice { items, .. } => {
            let has = |i: &Particle, n: &str| {
                let mut all = Vec::new();
                i.elements(&mut all);
                all.iter().any(|d| d.name == n)
            };
            let ia = items.iter().position(|i| has(i, a));
            let ib = items.iter().position(|i| has(i, b));
            matches!((ia, ib), (Some(x), Some(y)) if x != y)
                || items.iter().any(|i| in_conflict(i, a, b))
        }
    }
}

fn structure(
    particle: Option<&Particle>,
    node: &Node,
    decls: &HashMap<&str, &ElementDecl>,
    path: &str,
    code: &str,
) -> Option<Violation> {
    let names: Vec<&str> = node.children.iter().map(|c| c.name.as_str()).collect();
    let mk = |kind, child: Option<&Node>, message: String| {
        let (p, field, row) = match child {
            Some(c) => (
                format!("{path}/{}", c.name),
                c.name.clone(),
                c.attr("ROWNUM").map(str::to_string),
            ),
            None => (path.to_string(), node.name.clone(), None),
        };
        Violation {
            kind,
            path: p,
            field,
            row,
            message,
            expected: Vec::new(),
        }
    };
    let Some(particle) = particle else {
        return node.children.first().map(|c| {
            mk(
                ViolationKind::Unexpected,
                Some(c),
                format!("Елемент {} не може містити вкладених елементів", node.name),
            )
        });
    };
    if let Some(c) = node
        .children
        .iter()
        .find(|c| !c.prefix.is_empty() || !c.ns.is_empty())
    {
        return Some(mk(
            ViolationKind::Unexpected,
            Some(c),
            format!(
                "Елемент {}:{} з простором імен не передбачений схемою {code}",
                c.prefix, c.name
            ),
        ));
    }
    let mut m = Matcher {
        names: names.clone(),
        pos: 0,
        fail: None,
    };
    let ok = m.particle(particle);
    let ord = order(particle);
    let at = if ok {
        if m.pos == names.len() {
            return None;
        }
        m.pos
    } else {
        // saturate: a match that did not fail stopped at its position
        m.fail.as_ref().map(|f| f.0).unwrap_or(m.pos)
    };
    let expected = if ok {
        Vec::new()
    } else {
        // saturate: a match that did not fail expects nothing more
        m.fail.map(|f| f.1).unwrap_or_default()
    };
    let Some(child) = node.children.get(at) else {
        let mut v = mk(
            ViolationKind::Missing,
            None,
            format!(
                "У {} бракує обов'язкового елемента {}",
                node.name,
                list(&expected)
            ),
        );
        v.expected = expected;
        return Some(v);
    };
    let name = child.name.as_str();
    if !decls.contains_key(name) {
        return Some(mk(
            ViolationKind::Unexpected,
            Some(child),
            format!(
                "Елемент {name} не передбачений схемою {code} у {}",
                node.name
            ),
        ));
    }
    let prev = at.checked_sub(1).and_then(|i| node.children.get(i));
    if let Some(prev) = prev {
        if prev.name == name {
            let max = decls
                .get(name)
                .map(|d| match d.max {
                    Max::Bounded(m) => m.to_string(),
                    Max::Unbounded => "без обмежень".into(),
                })
                // saturate: a particle without a maximum shows no bound
                .unwrap_or_default();
            return Some(mk(
                ViolationKind::TooMany,
                Some(child),
                format!("Поле {name} повторюється більше дозволеного (максимум {max})"),
            ));
        }
        if in_conflict(particle, &prev.name, name) {
            return Some(mk(
                ViolationKind::Choice,
                Some(child),
                format!(
                    "Поля {} і {name} взаємовиключні: заповніть лише одне з них",
                    prev.name
                ),
            ));
        }
        // A field from an earlier group after a later one (e.g. HZ after HZN filled elsewhere).
        let earlier = node.children[..at]
            .iter()
            .any(|c| c.name != name && in_conflict(particle, &c.name, name));
        if earlier {
            return Some(mk(
                ViolationKind::Choice,
                Some(child),
                format!("Поле {name} взаємовиключне з уже заповненим полем цієї групи"),
            ));
        }
    }
    // The expected element appears later and the current one belongs after it: the current one was
    // placed too early
    // saturate: an element outside the sequence sorts first (its own error is reported).
    let ord_name = ord.get(name).copied().unwrap_or(0);
    if let Some(e) = expected.iter().find(|e| {
        ord.get(*e).is_some_and(|&i| i < ord_name)
            && node.children[at + 1..].iter().any(|c| &c.name == *e)
    }) {
        return Some(mk(
            ViolationKind::Order,
            Some(child),
            format!(
                "Порушено порядок полів у {}: за схемою {e} має стояти перед {name} (порядок задає XSD форми {code})",
                node.name
            ),
        ));
    }
    // saturate: an element outside the sequence sorts first (its own error is reported)
    let pos_child = ord.get(name).copied().unwrap_or(0);
    let expected_pos = expected.iter().filter_map(|e| ord.get(e)).min().copied();
    let after_later = node.children[..at]
        .iter()
        .filter_map(|c| ord.get(&c.name))
        .any(|&i| i > pos_child);
    if after_later || expected_pos.is_some_and(|e| pos_child < e) || ok {
        let before = node.children[..at]
            .iter()
            .filter(|c| ord.get(&c.name).is_some_and(|&i| i > pos_child))
            .map(|c| c.name.clone())
            .next();
        let hint = match before {
            Some(b) => format!(": за схемою {name} має стояти перед {b}"),
            None => String::new(),
        };
        return Some(mk(
            ViolationKind::Order,
            Some(child),
            format!(
                "Порушено порядок полів у {}{hint} (порядок задає XSD форми {code})",
                node.name
            ),
        ));
    }
    let mut v = mk(
        ViolationKind::Missing,
        Some(child),
        format!(
            "У {} бракує обов'язкового елемента {} (перед {name})",
            node.name,
            list(&expected)
        ),
    );
    v.expected = expected;
    Some(v)
}
