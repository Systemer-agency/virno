//! The format of a form field implied by its XSD type: `DGdecimal2` is hryvnias with kopecks,
//! `DGDate` a `ддммрррр` date, `DGchk` a check mark, and so on.
//!
//! Pure: it depends only on the schema model, so the build script (`build.rs`) types the fields of
//! the generated form structures ([`crate::forms`]) with the same code that
//! [`crate::values::FieldType::infer`] uses to format them at run time.

use super::model::{Builtin, Content, ElementDecl, Resolved, Schema, TypeRef};

/// The format of a field by its XSD type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// `DGdecimal0`: a whole number (whole hryvnias of the tax returns).
    Decimal0,
    /// `DGdecimal1`: one decimal (thousands of hryvnias of forms 1-м, 2-м, 1-мс, 2-мс).
    Decimal1,
    /// `DGdecimal2`, `DGdecimal2_P`: hryvnias with kopecks.
    Decimal2,
    /// Exactly `n` decimals: `DGdecimal3` … `DGdecimal8` of `common_types.xsd`
    /// (`\-{0,1}[0-9]+\.[0-9]{n}`), `DGpercentAlloc` (2).
    Fixed(u32),
    /// `xs:decimal` without a format of `common_types.xsd`: up to 12 decimals.
    Decimal,
    /// An integer built-in (`xs:integer`, `xs:nonNegativeInteger` …): codes, counts, numbers.
    Integer,
    /// `DGDate`.
    Date,
    /// `DGchk`: a check mark, `1` or nothing.
    Chk,
    /// Anything else: text as is.
    Text,
}

impl FieldKind {
    /// The format of the simple type `ty`: decided by the most derived named type of
    /// `common_types.xsd` that has a format, otherwise by the built-in base.
    pub fn of(schema: &Schema, ty: &TypeRef) -> FieldKind {
        for n in schema.simple_type_names(ty) {
            match n {
                "DGdecimal0" => return FieldKind::Decimal0,
                "DGdecimal1" => return FieldKind::Decimal1,
                "DGdecimal2" | "DGdecimal2_P" => return FieldKind::Decimal2,
                "DGDate" => return FieldKind::Date,
                "DGchk" => return FieldKind::Chk,
                "DGpercentAlloc" => return FieldKind::Fixed(2),
                // `\-{0,1}[0-9]+\.[0-9]{n}` in common_types.xsd: exactly n decimals (areas in
                // hectares, fractions of a month, local tax rates: J0602008, J0312208)
                "DGdecimal3" => return FieldKind::Fixed(3),
                "DGdecimal4" => return FieldKind::Fixed(4),
                "DGdecimal5" => return FieldKind::Fixed(5),
                "DGdecimal6" => return FieldKind::Fixed(6),
                "DGdecimal8" => return FieldKind::Fixed(8),
                _ => {}
            }
        }
        match schema.simple_chain(ty).map(|(b, _)| b) {
            Some(
                Builtin::Integer
                | Builtin::Int
                | Builtin::Long
                | Builtin::NonNegativeInteger
                | Builtin::PositiveInteger
                | Builtin::UnsignedLong
                | Builtin::UnsignedInt,
            ) => FieldKind::Integer,
            Some(Builtin::Decimal) => FieldKind::Decimal,
            _ => FieldKind::Text,
        }
    }

    /// The format of the element `decl`: the text type of a column (`xs:simpleContent` with the
    /// attribute `ROWNUM`) or the simple type of a single field.
    pub fn of_element(schema: &Schema, decl: &ElementDecl) -> FieldKind {
        let ty = match schema.resolve(&decl.ty) {
            Some(Resolved::Complex(c)) => match &c.content {
                Content::Simple(t) => t,
                Content::Elements(_) => &decl.ty,
            },
            _ => &decl.ty,
        };
        FieldKind::of(schema, ty)
    }
}
