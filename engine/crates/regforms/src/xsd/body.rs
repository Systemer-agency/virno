//! The flattened content model of `DECLAR/DECLARHEAD` and `DECLAR/DECLARBODY` of a DPS or
//! Derzhstat form: the elements in XSD order, each with «required» and «column of a table».
//!
//! Pure: it depends only on the schema model, so the serializer ([`crate::document::render`])
//! and the build script (`build.rs`, the generated form structures [`crate::forms`]) see the
//! same fields with the same flags.

use super::model::{ElementDecl, Max, Particle, Resolved, Schema};

/// One element of the flattened model.
#[derive(Debug, Clone, Copy)]
pub struct Slot<'a> {
    pub decl: &'a ElementDecl,
    /// The element must be present (`minOccurs ≥ 1` along the whole path, not in a choice).
    pub required: bool,
    /// Table column (`ROWNUM` attribute).
    pub column: bool,
    /// The element is an alternative of an `xs:choice` (the marks `HZ` / `HZN` / `HZU`).
    pub in_choice: bool,
}

fn has_rownum(schema: &Schema, decl: &ElementDecl) -> bool {
    match schema.resolve(&decl.ty) {
        Some(Resolved::Complex(c)) => c.attributes.iter().any(|a| a.name == "ROWNUM"),
        _ => false,
    }
}

/// A particle's position in the body: whether its group is required and whether it is inside a
/// choice (named flags of the recursion).
#[derive(Clone, Copy)]
struct Within {
    required: bool,
    in_choice: bool,
}

fn flatten<'a>(
    schema: &'a Schema,
    p: &'a Particle,
    within: Within,
    out: &mut Vec<Slot<'a>>,
) -> Result<(), String> {
    let Within {
        required,
        in_choice,
    } = within;
    match p {
        Particle::Element(e) => out.push(Slot {
            decl: e,
            required: required && e.min >= 1,
            column: has_rownum(schema, e),
            in_choice,
        }),
        Particle::Sequence { items, min, max } => {
            if !matches!(max, Max::Bounded(1)) {
                return Err("повторювана група елементів у тілі форми не підтримується".into());
            }
            for i in items {
                let required = required && *min >= 1;
                flatten(
                    schema,
                    i,
                    Within {
                        required,
                        in_choice,
                    },
                    out,
                )?;
            }
        }
        Particle::Choice { items, max, .. } => {
            if !matches!(max, Max::Bounded(1)) {
                return Err("повторюваний вибір елементів у тілі форми не підтримується".into());
            }
            for i in items {
                let within = Within {
                    required: false,
                    in_choice: true,
                };
                flatten(schema, i, within, out)?;
            }
        }
    }
    Ok(())
}

/// Flattened children of `DECLAR/<part>` (`DECLARHEAD`, `DECLARBODY`).
pub fn slots<'a>(schema: &'a Schema, part: &str) -> Result<Vec<Slot<'a>>, String> {
    let decl = schema
        .decl_at(&["DECLAR", part])
        .ok_or_else(|| format!("XSD {} не має елемента {part}", schema.code))?;
    let mut out = Vec::new();
    if let Some(p) = schema.particle_of(decl) {
        let within = Within {
            required: true,
            in_choice: false,
        };
        flatten(schema, p, within, &mut out)?;
    }
    Ok(out)
}
