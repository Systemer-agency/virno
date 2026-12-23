//! Loading an XSD (with `xs:include`) into [`Schema`].

use std::collections::HashMap;

use super::model::*;
use crate::xml::{self, Node, XS_NS};

/// Error in a schema file (a schema we cannot load must never be used for validation).
#[derive(Debug, Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct SchemaLoadError(pub String);

impl std::fmt::Display for SchemaLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "схема XSD: {}", self.0)
    }
}

impl std::error::Error for SchemaLoadError {}

type R<T> = std::result::Result<T, SchemaLoadError>;

fn err<T>(msg: impl Into<String>) -> R<T> {
    Err(SchemaLoadError(msg.into()))
}

/// Loads the schema `main` (bytes of the `.xsd` file) named `code`; `include` returns the bytes
/// of an included file by its `schemaLocation`.
pub fn load(code: &str, main: &[u8], include: &dyn Fn(&str) -> Option<&'static [u8]>) -> R<Schema> {
    let mut schema = Schema {
        code: code.to_string(),
        elements: HashMap::new(),
        simple_types: HashMap::new(),
        complex_types: HashMap::new(),
    };
    let mut seen = Vec::new();
    load_file(
        &mut schema,
        &format!("{code}.xsd"),
        main,
        include,
        &mut seen,
    )?;
    check_references(&schema)?;
    Ok(schema)
}

fn load_file(
    schema: &mut Schema,
    file: &str,
    bytes: &[u8],
    include: &dyn Fn(&str) -> Option<&'static [u8]>,
    seen: &mut Vec<String>,
) -> R<()> {
    if seen.iter().any(|s| s == file) {
        return Ok(());
    }
    seen.push(file.to_string());
    let (text, _) = xml::decode(bytes).map_err(|e| SchemaLoadError(format!("{file}: {e}")))?;
    let doc = xml::parse(&text).map_err(|e| SchemaLoadError(format!("{file}: {e}")))?;
    let root = &doc.root;
    if root.name != "schema" || root.ns != XS_NS {
        return err(format!("{file}: кореневий елемент не xs:schema"));
    }
    if root.attr("targetNamespace").is_some() {
        return err(format!("{file}: targetNamespace не підтримується"));
    }
    for node in &root.children {
        check_xs(node, file)?;
        match node.name.as_str() {
            "annotation" => {}
            "include" => {
                let loc = node.attr("schemaLocation").ok_or_else(|| {
                    SchemaLoadError(format!("{file}: include без schemaLocation"))
                })?;
                let bytes = include(loc).ok_or_else(|| {
                    SchemaLoadError(format!("{file}: не знайдено файл «{loc}» для xs:include"))
                })?;
                load_file(schema, loc, bytes, include, seen)?;
            }
            "element" => {
                let decl = element(node, file, true)?;
                schema.elements.insert(decl.name.clone(), decl);
            }
            "simpleType" => {
                let st = simple_type(node, file)?;
                let name = st.name.clone().ok_or_else(|| {
                    SchemaLoadError(format!("{file}: глобальний simpleType без імені"))
                })?;
                schema.simple_types.insert(name, st);
            }
            "complexType" => {
                let ct = complex_type(node, file)?;
                let name = ct.name.clone().ok_or_else(|| {
                    SchemaLoadError(format!("{file}: глобальний complexType без імені"))
                })?;
                schema.complex_types.insert(name, ct);
            }
            other => return err(format!("{file}: елемент xs:{other} не підтримується")),
        }
    }
    Ok(())
}

fn check_xs(node: &Node, file: &str) -> R<()> {
    if node.ns != XS_NS {
        return err(format!(
            "{file}: елемент {} поза простором імен XSD",
            node.name
        ));
    }
    Ok(())
}

fn documentation(node: &Node) -> Option<String> {
    let ann = node.child("annotation")?;
    let text: Vec<String> = ann
        .children_named("documentation")
        .map(|d| d.text.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| !t.is_empty())
        .collect();
    if text.is_empty() {
        None
    } else {
        Some(text.join(" "))
    }
}

fn type_name(raw: &str) -> TypeRef {
    // saturate: a type name without a prefix is local (XML Schema)
    let (prefix, local) = raw.split_once(':').unwrap_or(("", raw));
    if (prefix == "xs" || prefix == "xsd")
        && let Some(b) = Builtin::from_name(local)
    {
        return TypeRef::Builtin(b);
    }
    if prefix == "xs" || prefix == "xsd" {
        // An unknown built-in surfaces in `check_references`.
        return TypeRef::Named(format!("xs:{local}"));
    }
    TypeRef::Named(local.to_string())
}

fn occurs(node: &Node, file: &str) -> R<(u32, Max)> {
    let min = match node.attr("minOccurs") {
        None => 1,
        Some(v) => v
            .trim()
            .parse()
            .map_err(|_| SchemaLoadError(format!("{file}: minOccurs=«{v}»")))?,
    };
    let max = match node.attr("maxOccurs") {
        None => Max::Bounded(1),
        Some("unbounded") => Max::Unbounded,
        Some(v) => Max::Bounded(
            v.trim()
                .parse()
                .map_err(|_| SchemaLoadError(format!("{file}: maxOccurs=«{v}»")))?,
        ),
    };
    Ok((min, max))
}

fn element(node: &Node, file: &str, global: bool) -> R<ElementDecl> {
    if node.attr("ref").is_some() {
        return err(format!("{file}: xs:element ref= не підтримується"));
    }
    let name = node
        .attr("name")
        .ok_or_else(|| SchemaLoadError(format!("{file}: xs:element без імені")))?
        .to_string();
    let (min, max) = if global {
        (1, Max::Bounded(1))
    } else {
        occurs(node, file)?
    };
    let mut ty = node.attr("type").map(type_name);
    let mut uniques = Vec::new();
    for c in &node.children {
        check_xs(c, file)?;
        match c.name.as_str() {
            "annotation" => {}
            "complexType" => ty = Some(TypeRef::Complex(Box::new(complex_type(c, file)?))),
            "simpleType" => ty = Some(TypeRef::Simple(Box::new(simple_type(c, file)?))),
            "unique" => uniques.push(unique(c, file)?),
            other => return err(format!("{file}: у {name} xs:{other} не підтримується")),
        }
    }
    Ok(ElementDecl {
        name,
        // saturate: an element without a type is xs:anyType (XML Schema)
        ty: ty.unwrap_or(TypeRef::Builtin(Builtin::AnyType)),
        min,
        max,
        nillable: node.attr("nillable") == Some("true"),
        fixed: node.attr("fixed").map(str::to_string),
        uniques,
        doc: documentation(node),
    })
}

fn unique(node: &Node, file: &str) -> R<Unique> {
    // saturate: an xs:unique without a name is reported by its field (the name is only a label)
    let name = node.attr("name").unwrap_or_default().to_string();
    let selector = node
        .child("selector")
        .and_then(|s| s.attr("xpath"))
        .ok_or_else(|| SchemaLoadError(format!("{file}: xs:unique {name} без selector")))?;
    let fields: Vec<&Node> = node.children_named("field").collect();
    if fields.len() != 1 {
        return err(format!("{file}: xs:unique {name}: підтримується одне поле"));
    }
    // saturate: an xs:field without xpath matches nothing and is reported by the validator
    let field = fields[0].attr("xpath").unwrap_or_default();
    let Some(attribute) = field.strip_prefix('@') else {
        return err(format!(
            "{file}: xs:unique {name}: поле «{field}» не атрибут"
        ));
    };
    if selector.contains(['/', '|', '*', '.']) {
        return err(format!(
            "{file}: xs:unique {name}: селектор «{selector}» не підтримується"
        ));
    }
    Ok(Unique {
        name,
        selector: selector.to_string(),
        attribute: attribute.to_string(),
    })
}

fn simple_type(node: &Node, file: &str) -> R<SimpleType> {
    let name = node.attr("name").map(str::to_string);
    // saturate: a message names an anonymous type «(анонімний)»
    let label = name.clone().unwrap_or_else(|| "(анонімний)".into());
    let mut restriction = None;
    for c in &node.children {
        check_xs(c, file)?;
        match c.name.as_str() {
            "annotation" => {}
            "restriction" => restriction = Some(c),
            other => {
                return err(format!(
                    "{file}: simpleType {label}: xs:{other} не підтримується"
                ));
            }
        }
    }
    let r = restriction
        .ok_or_else(|| SchemaLoadError(format!("{file}: simpleType {label} без xs:restriction")))?;
    let (base, facets) = restriction_of(r, file, &label)?;
    Ok(SimpleType {
        name,
        base,
        facets,
        doc: documentation(node),
    })
}

fn restriction_of(r: &Node, file: &str, label: &str) -> R<(TypeRef, Facets)> {
    let mut base = r.attr("base").map(type_name);
    let mut facets = Facets::default();
    for f in &r.children {
        check_xs(f, file)?;
        let value = || {
            f.attr("value").map(str::to_string).ok_or_else(|| {
                SchemaLoadError(format!("{file}: {label}: фасет xs:{} без value", f.name))
            })
        };
        let count = || -> R<usize> {
            let v = value()?;
            v.trim()
                .parse()
                .map_err(|_| SchemaLoadError(format!("{file}: {label}: {}=«{v}»", f.name)))
        };
        match f.name.as_str() {
            "annotation" => {}
            "simpleType" => base = Some(TypeRef::Simple(Box::new(simple_type(f, file)?))),
            "pattern" => facets.patterns.push(value()?),
            "enumeration" => facets.enumerations.push(value()?),
            "minInclusive" => facets.min_inclusive = Some(value()?),
            "maxInclusive" => facets.max_inclusive = Some(value()?),
            "minExclusive" => facets.min_exclusive = Some(value()?),
            "maxExclusive" => facets.max_exclusive = Some(value()?),
            "length" => facets.length = Some(count()?),
            "minLength" => facets.min_length = Some(count()?),
            "maxLength" => facets.max_length = Some(count()?),
            "totalDigits" => facets.total_digits = Some(count()?),
            "fractionDigits" => facets.fraction_digits = Some(count()?),
            // `preserve` is the default of strings and the DPS schemas do not change it
            "whiteSpace" => {}
            other => {
                return err(format!(
                    "{file}: {label}: фасет xs:{other} не підтримується"
                ));
            }
        }
    }
    let base =
        base.ok_or_else(|| SchemaLoadError(format!("{file}: {label}: restriction без base")))?;
    Ok((base, facets))
}

fn complex_type(node: &Node, file: &str) -> R<ComplexType> {
    let name = node.attr("name").map(str::to_string);
    // saturate: a message names an anonymous type «(анонімний)»
    let label = name.clone().unwrap_or_else(|| "(анонімний)".into());
    if node.attr("mixed") == Some("true") {
        return err(format!(
            "{file}: complexType {label}: mixed не підтримується"
        ));
    }
    let mut content = Content::Elements(None);
    let mut attributes = Vec::new();
    for c in &node.children {
        check_xs(c, file)?;
        match c.name.as_str() {
            "annotation" => {}
            "sequence" | "choice" => content = Content::Elements(Some(particle(c, file)?)),
            "attribute" => attributes.push(attribute(c, file)?),
            "simpleContent" => {
                let ext = c
                    .children
                    .iter()
                    .find(|e| e.name != "annotation")
                    .ok_or_else(|| {
                        SchemaLoadError(format!("{file}: {label}: порожній simpleContent"))
                    })?;
                match ext.name.as_str() {
                    "extension" => {
                        let base = ext.attr("base").map(type_name).ok_or_else(|| {
                            SchemaLoadError(format!("{file}: {label}: extension без base"))
                        })?;
                        for a in &ext.children {
                            check_xs(a, file)?;
                            match a.name.as_str() {
                                "annotation" => {}
                                "attribute" => attributes.push(attribute(a, file)?),
                                other => {
                                    return err(format!(
                                        "{file}: {label}: xs:{other} у extension не підтримується"
                                    ));
                                }
                            }
                        }
                        content = Content::Simple(base);
                    }
                    "restriction" => {
                        let (base, facets) = restriction_of(ext, file, &label)?;
                        content = Content::Simple(TypeRef::Simple(Box::new(SimpleType {
                            name: None,
                            base,
                            facets,
                            doc: None,
                        })));
                    }
                    other => {
                        return err(format!(
                            "{file}: {label}: xs:{other} у simpleContent не підтримується"
                        ));
                    }
                }
            }
            other => {
                return err(format!(
                    "{file}: complexType {label}: xs:{other} не підтримується"
                ));
            }
        }
    }
    Ok(ComplexType {
        name,
        content,
        attributes,
    })
}

fn attribute(node: &Node, file: &str) -> R<AttrDecl> {
    let name = node
        .attr("name")
        .ok_or_else(|| SchemaLoadError(format!("{file}: xs:attribute без імені")))?
        .to_string();
    let mut ty = node
        .attr("type")
        .map(type_name)
        // saturate: an attribute without a type is xs:anySimpleType (XML Schema)
        .unwrap_or(TypeRef::Builtin(Builtin::AnySimple));
    for c in &node.children {
        check_xs(c, file)?;
        match c.name.as_str() {
            "annotation" => {}
            "simpleType" => ty = TypeRef::Simple(Box::new(simple_type(c, file)?)),
            other => {
                return err(format!(
                    "{file}: атрибут {name}: xs:{other} не підтримується"
                ));
            }
        }
    }
    Ok(AttrDecl {
        name,
        ty,
        required: node.attr("use") == Some("required"),
        fixed: node.attr("fixed").map(str::to_string),
    })
}

fn particle(node: &Node, file: &str) -> R<Particle> {
    let (min, max) = occurs(node, file)?;
    let mut items = Vec::new();
    for c in &node.children {
        check_xs(c, file)?;
        match c.name.as_str() {
            "annotation" => {}
            "element" => items.push(Particle::Element(element(c, file, false)?)),
            "sequence" | "choice" => items.push(particle(c, file)?),
            other => {
                return err(format!(
                    "{file}: xs:{other} у моделі вмісту не підтримується"
                ));
            }
        }
    }
    Ok(match node.name.as_str() {
        "sequence" => Particle::Sequence { items, min, max },
        _ => Particle::Choice { items, min, max },
    })
}

/// Checks that every named reference resolves and that content models have unique element names
/// (the builder and the validator look child declarations up by name).
fn check_references(schema: &Schema) -> R<()> {
    fn check_ty(schema: &Schema, ty: &TypeRef, at: &str) -> R<()> {
        match ty {
            TypeRef::Builtin(_) => Ok(()),
            TypeRef::Named(n) => {
                if schema.simple_types.contains_key(n) || schema.complex_types.contains_key(n) {
                    Ok(())
                } else {
                    err(format!("{at}: тип «{n}» не визначено"))
                }
            }
            TypeRef::Simple(s) => check_ty(schema, &s.base, at),
            TypeRef::Complex(c) => check_complex(schema, c, at),
        }
    }
    fn check_complex(schema: &Schema, c: &ComplexType, at: &str) -> R<()> {
        for a in &c.attributes {
            check_ty(schema, &a.ty, at)?;
        }
        match &c.content {
            Content::Simple(t) => check_ty(schema, t, at),
            Content::Elements(Some(p)) => {
                let mut all = Vec::new();
                p.elements(&mut all);
                let mut names: Vec<&str> = all.iter().map(|e| e.name.as_str()).collect();
                names.sort_unstable();
                if let Some(w) = names.windows(2).find(|w| w[0] == w[1]) {
                    return err(format!(
                        "{at}: елемент {} оголошено в моделі вмісту двічі",
                        w[0]
                    ));
                }
                for e in all {
                    check_ty(schema, &e.ty, &e.name)?;
                }
                Ok(())
            }
            Content::Elements(None) => Ok(()),
        }
    }
    for (n, st) in &schema.simple_types {
        check_ty(schema, &st.base, n)?;
    }
    for (n, ct) in &schema.complex_types {
        check_complex(schema, ct, n)?;
    }
    for (n, e) in &schema.elements {
        check_ty(schema, &e.ty, n)?;
    }
    Ok(())
}
