//! The XSD subset used by the DPS schemas as an in-memory model.
//!
//! Supported: global `xs:element`, named and anonymous `xs:complexType` with `xs:sequence` /
//! `xs:choice` (nested, with `minOccurs`/`maxOccurs`), `xs:simpleContent` + `xs:extension` with
//! attributes, `xs:attribute` (`use`, `fixed`), `xs:simpleType` + `xs:restriction` with the
//! facets `pattern`, `enumeration`, `minInclusive`, `maxInclusive`, `minExclusive`,
//! `maxExclusive`, `length`, `minLength`, `maxLength`, `totalDigits`, `fractionDigits`, elements
//! with `nillable` and `fixed`, `xs:unique` with a child-name selector and an attribute field,
//! `xs:include` (resolved from memory). Anything else in a schema is a load error: the
//! validator never silently accepts what it does not understand.

use std::collections::HashMap;
use std::sync::OnceLock;

use regex::Regex;

/// Built-in XSD types that the DPS schemas use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    String,
    Decimal,
    Integer,
    Int,
    Long,
    NonNegativeInteger,
    PositiveInteger,
    UnsignedLong,
    UnsignedInt,
    Boolean,
    Date,
    Time,
    Base64Binary,
    /// `xs:anyType` (an element without a type): any content is allowed.
    AnyType,
    /// `xs:anySimpleType`: any text.
    AnySimple,
}

impl Builtin {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "string" | "normalizedString" | "token" => Builtin::String,
            "decimal" => Builtin::Decimal,
            "integer" => Builtin::Integer,
            "int" => Builtin::Int,
            "long" => Builtin::Long,
            "nonNegativeInteger" => Builtin::NonNegativeInteger,
            "positiveInteger" => Builtin::PositiveInteger,
            "unsignedLong" => Builtin::UnsignedLong,
            "unsignedInt" => Builtin::UnsignedInt,
            "boolean" => Builtin::Boolean,
            "date" => Builtin::Date,
            "time" => Builtin::Time,
            "base64Binary" => Builtin::Base64Binary,
            "anyType" => Builtin::AnyType,
            "anySimpleType" => Builtin::AnySimple,
            _ => return None,
        })
    }

    /// `xs:` name, for messages.
    pub fn name(self) -> &'static str {
        match self {
            Builtin::String => "string",
            Builtin::Decimal => "decimal",
            Builtin::Integer => "integer",
            Builtin::Int => "int",
            Builtin::Long => "long",
            Builtin::NonNegativeInteger => "nonNegativeInteger",
            Builtin::PositiveInteger => "positiveInteger",
            Builtin::UnsignedLong => "unsignedLong",
            Builtin::UnsignedInt => "unsignedInt",
            Builtin::Boolean => "boolean",
            Builtin::Date => "date",
            Builtin::Time => "time",
            Builtin::Base64Binary => "base64Binary",
            Builtin::AnyType => "anyType",
            Builtin::AnySimple => "anySimpleType",
        }
    }

    /// Numeric types compare enumerations and bounds by value.
    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            Builtin::Decimal
                | Builtin::Integer
                | Builtin::Int
                | Builtin::Long
                | Builtin::NonNegativeInteger
                | Builtin::PositiveInteger
                | Builtin::UnsignedLong
                | Builtin::UnsignedInt
        )
    }

    /// `whiteSpace = preserve` only for strings; every other type collapses whitespace.
    pub fn preserves_whitespace(self) -> bool {
        matches!(
            self,
            Builtin::String | Builtin::AnySimple | Builtin::AnyType
        )
    }
}

/// A reference to a type: built-in, named (resolved through [`Schema::types`]) or anonymous.
#[derive(Debug, Clone)]
pub enum TypeRef {
    Builtin(Builtin),
    Named(String),
    Simple(Box<SimpleType>),
    Complex(Box<ComplexType>),
}

/// Facets of one `xs:restriction` step.
#[derive(Debug, Default)]
pub struct Facets {
    /// Source patterns of this step; any one of them must match (XSD: patterns of one step are
    /// ORed, steps of a derivation chain are ANDed).
    pub patterns: Vec<String>,
    pub enumerations: Vec<String>,
    pub min_inclusive: Option<String>,
    pub max_inclusive: Option<String>,
    pub min_exclusive: Option<String>,
    pub max_exclusive: Option<String>,
    pub length: Option<usize>,
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
    pub total_digits: Option<usize>,
    pub fraction_digits: Option<usize>,
    /// Compiled `patterns`, built on first use: a schema has thousands of types and a form
    /// uses a few dozen of them.
    pub(crate) compiled: OnceLock<Result<Vec<Regex>, String>>,
}

impl Clone for Facets {
    fn clone(&self) -> Self {
        Facets {
            patterns: self.patterns.clone(),
            enumerations: self.enumerations.clone(),
            min_inclusive: self.min_inclusive.clone(),
            max_inclusive: self.max_inclusive.clone(),
            min_exclusive: self.min_exclusive.clone(),
            max_exclusive: self.max_exclusive.clone(),
            length: self.length,
            min_length: self.min_length,
            max_length: self.max_length,
            total_digits: self.total_digits,
            fraction_digits: self.fraction_digits,
            compiled: OnceLock::new(),
        }
    }
}

impl Facets {
    pub fn is_empty(&self) -> bool {
        self.patterns.is_empty()
            && self.enumerations.is_empty()
            && self.min_inclusive.is_none()
            && self.max_inclusive.is_none()
            && self.min_exclusive.is_none()
            && self.max_exclusive.is_none()
            && self.length.is_none()
            && self.min_length.is_none()
            && self.max_length.is_none()
            && self.total_digits.is_none()
            && self.fraction_digits.is_none()
    }

    pub(crate) fn regexes(&self) -> Result<&[Regex], &str> {
        self.compiled
            .get_or_init(|| {
                self.patterns
                    .iter()
                    .map(|p| super::pattern::compile(p))
                    .collect()
            })
            .as_deref()
            .map_err(String::as_str)
    }
}

/// `xs:simpleType` with `xs:restriction`.
#[derive(Debug, Clone)]
pub struct SimpleType {
    pub name: Option<String>,
    pub base: TypeRef,
    pub facets: Facets,
    /// `xs:documentation` of the type, used in messages.
    pub doc: Option<String>,
}

/// `xs:attribute`.
#[derive(Debug, Clone)]
pub struct AttrDecl {
    pub name: String,
    pub ty: TypeRef,
    pub required: bool,
    pub fixed: Option<String>,
}

/// Content of a complex type.
#[derive(Debug, Clone)]
pub enum Content {
    /// Text of a simple type plus attributes (`xs:simpleContent`).
    Simple(TypeRef),
    /// Child elements only.
    Elements(Option<Particle>),
}

/// `xs:complexType`.
#[derive(Debug, Clone)]
pub struct ComplexType {
    pub name: Option<String>,
    pub content: Content,
    pub attributes: Vec<AttrDecl>,
}

/// `xs:unique` with `selector xpath="CHILD"` and `field xpath="@ATTR"`.
#[derive(Debug, Clone)]
pub struct Unique {
    pub name: String,
    pub selector: String,
    pub attribute: String,
}

/// Upper bound of occurrences.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Max {
    Bounded(u32),
    Unbounded,
}

impl Max {
    pub fn allows(self, count: u32) -> bool {
        match self {
            Max::Bounded(m) => count <= m,
            Max::Unbounded => true,
        }
    }
}

/// `xs:element` (global or local).
#[derive(Debug, Clone)]
pub struct ElementDecl {
    pub name: String,
    pub ty: TypeRef,
    pub min: u32,
    pub max: Max,
    pub nillable: bool,
    pub fixed: Option<String>,
    pub uniques: Vec<Unique>,
    pub doc: Option<String>,
}

/// A particle of a content model.
#[derive(Debug, Clone)]
pub enum Particle {
    Element(ElementDecl),
    Sequence {
        items: Vec<Particle>,
        min: u32,
        max: Max,
    },
    Choice {
        items: Vec<Particle>,
        min: u32,
        max: Max,
    },
}

impl Particle {
    pub fn min(&self) -> u32 {
        match self {
            Particle::Element(e) => e.min,
            Particle::Sequence { min, .. } | Particle::Choice { min, .. } => *min,
        }
    }

    pub fn max(&self) -> Max {
        match self {
            Particle::Element(e) => e.max,
            Particle::Sequence { max, .. } | Particle::Choice { max, .. } => *max,
        }
    }

    /// Can match the empty sequence of children.
    pub fn nullable(&self) -> bool {
        if self.min() == 0 {
            return true;
        }
        match self {
            Particle::Element(_) => false,
            Particle::Sequence { items, .. } => items.iter().all(Particle::nullable),
            Particle::Choice { items, .. } => items.iter().any(Particle::nullable),
        }
    }

    /// Names of the elements that can start this particle.
    pub fn first(&self, out: &mut Vec<String>) {
        match self {
            Particle::Element(e) => {
                if !out.contains(&e.name) {
                    out.push(e.name.clone());
                }
            }
            Particle::Sequence { items, .. } => {
                for item in items {
                    item.first(out);
                    if !item.nullable() {
                        break;
                    }
                }
            }
            Particle::Choice { items, .. } => {
                for item in items {
                    item.first(out);
                }
            }
        }
    }

    pub fn starts_with(&self, name: &str) -> bool {
        let mut f = Vec::new();
        self.first(&mut f);
        f.iter().any(|n| n == name)
    }

    /// All element declarations of the model, in document order.
    pub fn elements<'a>(&'a self, out: &mut Vec<&'a ElementDecl>) {
        match self {
            Particle::Element(e) => out.push(e),
            Particle::Sequence { items, .. } | Particle::Choice { items, .. } => {
                for item in items {
                    item.elements(out);
                }
            }
        }
    }
}

/// A loaded schema (the main file plus its includes).
#[derive(Debug, Clone)]
pub struct Schema {
    /// Form code: the file name of the main schema without `.xsd` (`J0200126`).
    pub code: String,
    /// Global elements by name (the DPS schemas have one: `DECLAR`).
    pub elements: HashMap<String, ElementDecl>,
    /// Named simple types.
    pub simple_types: HashMap<String, SimpleType>,
    /// Named complex types.
    pub complex_types: HashMap<String, ComplexType>,
}

/// A type resolved through named references.
#[derive(Debug, Clone, Copy)]
pub enum Resolved<'a> {
    Builtin(Builtin),
    Simple(&'a SimpleType),
    Complex(&'a ComplexType),
}

impl Schema {
    /// Resolves a type reference.
    pub fn resolve<'a>(&'a self, ty: &'a TypeRef) -> Option<Resolved<'a>> {
        match ty {
            TypeRef::Builtin(b) => Some(Resolved::Builtin(*b)),
            TypeRef::Simple(s) => Some(Resolved::Simple(s)),
            TypeRef::Complex(c) => Some(Resolved::Complex(c)),
            TypeRef::Named(n) => self
                .simple_types
                .get(n)
                .map(Resolved::Simple)
                .or_else(|| self.complex_types.get(n).map(Resolved::Complex)),
        }
    }

    /// The root element declaration (`DECLAR`).
    pub fn root(&self) -> Option<&ElementDecl> {
        self.elements
            .get("DECLAR")
            .or_else(|| self.elements.values().next())
    }

    /// The content model of an element with element-only content.
    pub fn particle_of<'a>(&'a self, decl: &'a ElementDecl) -> Option<&'a Particle> {
        match self.resolve(&decl.ty)? {
            Resolved::Complex(ComplexType {
                content: Content::Elements(p),
                ..
            }) => p.as_ref(),
            Resolved::Complex(ComplexType {
                content: Content::Simple(_),
                ..
            })
            | Resolved::Builtin(_)
            | Resolved::Simple(_) => None,
        }
    }

    /// A child element declaration of `parent` by name.
    pub fn child_decl<'a>(
        &'a self,
        parent: &'a ElementDecl,
        name: &str,
    ) -> Option<&'a ElementDecl> {
        let p = self.particle_of(parent)?;
        let mut all = Vec::new();
        p.elements(&mut all);
        all.into_iter().find(|e| e.name == name)
    }

    /// Path of declarations `DECLAR/DECLARHEAD` etc. Returns the declaration at the end.
    pub fn decl_at(&self, path: &[&str]) -> Option<&ElementDecl> {
        let (first, rest) = path.split_first()?;
        let mut cur = self.elements.get(*first)?;
        for name in rest {
            cur = self.child_decl(cur, name)?;
        }
        Some(cur)
    }

    /// The value of `fixed` of `DECLAR/DECLARHEAD/<field>` (`C_DOC`, `C_DOC_SUB`, `C_DOC_VER`).
    pub fn head_fixed(&self, field: &str) -> Option<&str> {
        self.decl_at(&["DECLAR", "DECLARHEAD", field])?
            .fixed
            .as_deref()
    }

    /// Walks the simple type chain of `ty` down to the built-in base. Returns the built-in and
    /// the restriction steps from the most derived to the base.
    pub fn simple_chain<'a>(&'a self, ty: &'a TypeRef) -> Option<(Builtin, Vec<&'a SimpleType>)> {
        let mut steps = Vec::new();
        let mut cur = ty;
        for _ in 0..64 {
            match self.resolve(cur)? {
                Resolved::Builtin(b) => return Some((b, steps)),
                Resolved::Simple(s) => {
                    steps.push(s);
                    cur = &s.base;
                }
                Resolved::Complex(c) => match &c.content {
                    Content::Simple(base) => cur = base,
                    Content::Elements(_) => return None,
                },
            }
        }
        None
    }

    /// Name of the most derived named simple type of `ty` (`DGdecimal2` for `Decimal2Column`).
    pub fn simple_type_name<'a>(&'a self, ty: &'a TypeRef) -> Option<&'a str> {
        let (b, steps) = self.simple_chain(ty)?;
        steps
            .iter()
            .find_map(|s| s.name.as_deref())
            .or(Some(b.name()))
    }

    /// The names of all simple type steps of `ty` (most derived first).
    pub fn simple_type_names<'a>(&'a self, ty: &'a TypeRef) -> Vec<&'a str> {
        match self.simple_chain(ty) {
            Some((_, steps)) => steps.iter().filter_map(|s| s.name.as_deref()).collect(),
            None => Vec::new(),
        }
    }
}
