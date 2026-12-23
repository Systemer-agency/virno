//! `newtype-transparent` («нульова вартість — формально»): a value type with one field (a struct
//! over a primitive or over another value type) is `#[repr(transparent)]`, so its zero cost is
//! guaranteed by the compiler (it has the layout and the ABI of the field), not left to the hope of
//! the optimizer. In the gate everywhere.
//!
//! A **newtype** is a tuple struct with one field (`struct Amount(Decimal);`), or a struct whose
//! fields are all `PhantomData` but one (`struct Ref<T> { id: Id, _t: PhantomData<…> }`); a struct
//! with named fields and no `PhantomData` is a record, not a newtype. A struct defined inside a
//! `macro_rules!` body (`pub struct $name(Amount);`) is a newtype of every type that the macro
//! makes, so the attribute is written once there.
//!
//! The field is a **value** when its type (its last path segment, generics dropped) is a primitive
//! (an integer, a float, `bool`, `char`, `str`, `String`, `Decimal`, `Uuid`, a date of `chrono`),
//! or is itself a newtype over a value (found over the whole workspace, to the fixed point), or one
//! of the fixed-scale decimals of `kernel` that a macro names (`Amount`, `Qty`, `Price`, `Rate`).
//! Reads the production code of every workspace crate (`#[cfg(test)]` dropped).

use std::collections::BTreeSet;

use super::{Gate, Rule, Violation, attrs_before, attrs_mention, before_visibility, close_of};
use crate::lexer::{Tok, Token};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "newtype-transparent",
    guarantee: "T-MONEY, T-REF",
    about: "A newtype over a primitive or another value type (a tuple struct of one field, or \
            one field besides PhantomData) without #[repr(transparent)]. Every workspace crate; \
            a struct of a macro_rules! body counts once.",
    run,
    gate: Gate::Everywhere,
};

const PRIMITIVES: &[&str] = &[
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "isize",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "usize",
    "f32",
    "f64",
    "bool",
    "char",
    "str",
    "String",
    "Decimal",
    "Uuid",
    "NaiveDate",
    "NaiveDateTime",
    "NaiveTime",
    "Date",
];

/// The fixed-scale decimals of `kernel` made by the macro `fixed_decimal!` (their names are
/// arguments of the macro, not of a `struct` the lexer sees).
const MACRO_VALUES: &[&str] = &["Amount", "Qty", "Price", "Rate"];

/// A newtype found in the sources.
#[derive(Debug, Clone)]
pub struct Newtype {
    pub path: String,
    pub line: u32,
    /// The name (`$name` in a macro body).
    pub name: String,
    /// The last path segment of the field type (`Decimal`, `Id`).
    pub inner: String,
    pub transparent: bool,
}

/// The newtypes of a file.
pub fn newtypes(path: &str, toks: &[Token]) -> Vec<Newtype> {
    let mut out = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        if !t.is_ident("struct") {
            continue;
        }
        // The name: `Name` or `$name`.
        let (name, mut j) = match (toks.get(i + 1), toks.get(i + 2)) {
            (Some(d), Some(n)) if d.is_punct('$') => match n.ident() {
                Some(n) => (format!("${n}"), i + 3),
                None => continue,
            },
            (Some(n), _) => match n.ident() {
                Some(n) => (n.to_string(), i + 2),
                None => continue,
            },
            _ => continue,
        };
        if toks.get(j).is_some_and(|t| t.is_punct('<')) {
            j = close_of(toks, j) + 1;
        }
        let (fields, tuple) = match toks.get(j) {
            Some(t) if t.is_punct('(') => (fields_of(toks, j, true), true),
            Some(t) if t.is_punct('{') => (fields_of(toks, j, false), false),
            Some(t) if t.is_ident("where") => {
                // `struct X<T> where … { … }`
                let mut k = j;
                while toks
                    .get(k)
                    .is_some_and(|t| !t.is_punct('{') && !t.is_punct(';'))
                {
                    k += 1;
                }
                if toks.get(k).is_some_and(|t| t.is_punct('{')) {
                    (fields_of(toks, k, false), false)
                } else {
                    continue;
                }
            }
            _ => continue,
        };
        let phantom = fields.iter().filter(|f| f.phantom).count();
        let real: Vec<&Field> = fields.iter().filter(|f| !f.phantom).collect();
        let [field] = real.as_slice() else {
            continue;
        };
        if !tuple && phantom == 0 {
            continue;
        }
        let attrs = attrs_before(toks, before_visibility(toks, i));
        out.push(Newtype {
            path: path.to_string(),
            line: t.line,
            name,
            inner: field.last.clone(),
            transparent: attrs_mention(toks, &attrs, &["repr", "transparent"]),
        });
    }
    out
}

struct Field {
    phantom: bool,
    /// The last path segment of the type, generics dropped.
    last: String,
}

/// The fields of the group opened at `toks[open]` (`(…)` of a tuple struct, `{…}` of a struct).
fn fields_of(toks: &[Token], open: usize, tuple: bool) -> Vec<Field> {
    let close = close_of(toks, open);
    let mut out = Vec::new();
    for r in super::split_commas(toks, open + 1, close) {
        let mut k = r.start;
        // attributes of the field
        while toks.get(k).is_some_and(|t| t.is_punct('#')) && k + 1 < r.end {
            k = close_of(toks, k + 1) + 1;
        }
        if toks.get(k).is_some_and(|t| t.is_ident("pub")) {
            k += 1;
            if toks.get(k).is_some_and(|t| t.is_punct('(')) {
                k = close_of(toks, k) + 1;
            }
        }
        if !tuple {
            // `name :`
            while k < r.end && !toks[k].is_punct(':') {
                k += 1;
            }
            k += 1;
        }
        if k >= r.end {
            continue;
        }
        let ty = &toks[k..r.end];
        let phantom = ty.iter().any(|t| t.is_ident("PhantomData"));
        out.push(Field {
            phantom,
            last: last_segment(ty),
        });
    }
    out
}

/// The last path segment of a type before its generics (`kernel::Exact` → `Exact`,
/// `&'static str` → `str`, `Option<Id>` → `Option`).
fn last_segment(ty: &[Token]) -> String {
    // An array `[u8; N]`: its element.
    if ty.first().is_some_and(|t| t.is_punct('[')) {
        return ty
            .get(1..)
            .map_or(String::new(), last_segment_until_semicolon);
    }
    let mut last = String::new();
    for t in ty {
        match &t.tok {
            Tok::Punct('<') => break,
            Tok::Ident(w) if w != "mut" && w != "dyn" => last = w.clone(),
            _ => {}
        }
    }
    last
}

fn last_segment_until_semicolon(ty: &[Token]) -> String {
    let end = ty.iter().position(|t| t.is_punct(';')).unwrap_or(ty.len());
    last_segment(&ty[..end])
}

pub fn run(input: &Input) -> Vec<Violation> {
    let all: Vec<Newtype> = super::units(input, |_| true)
        .flat_map(|(_, u)| newtypes(&u.path, &u.code))
        .collect();
    let mut values: BTreeSet<String> = PRIMITIVES
        .iter()
        .chain(MACRO_VALUES)
        .map(|s| s.to_string())
        .collect();
    loop {
        let before = values.len();
        for n in &all {
            if values.contains(&n.inner) && !n.name.starts_with('$') {
                values.insert(n.name.clone());
            }
        }
        if values.len() == before {
            break;
        }
    }
    all.into_iter()
        .filter(|n| !n.transparent && values.contains(&n.inner))
        .map(|n| {
            Violation::new(
                &n.path,
                n.line,
                format!("{}({}) without #[repr(transparent)]", n.name, n.inner),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::found;

    #[test]
    fn a_newtype_of_a_value_needs_the_attribute() {
        let src = r#"
            /// docs
            #[derive(Clone, Copy)]
            pub struct Kopecks(i64);
            #[derive(Clone)]
            #[repr(transparent)]
            pub(crate) struct Fine(i64);
            pub struct OverKopecks(pub Kopecks);
            struct Typed<T> { id: kernel::Id, _t: std::marker::PhantomData<T> }
            pub struct Id(uuid::Uuid);
            macro_rules! code { ($name:ident, $len:expr) => { pub struct $name([u8; $len]); }; }
            macro_rules! side {
                ($name:ident) => {
                    #[derive(Clone)]
                    pub struct $name(Amount);
                };
            }
        "#;
        let mut got = found(run, "kernel", "engine/crates/kernel/src/x.rs", src);
        got.sort();
        assert_eq!(
            got,
            vec![
                "10 Id(Uuid) without #[repr(transparent)]",
                "11 $name(u8) without #[repr(transparent)]",
                "15 $name(Amount) without #[repr(transparent)]",
                "4 Kopecks(i64) without #[repr(transparent)]",
                "8 OverKopecks(Kopecks) without #[repr(transparent)]",
                "9 Typed(Id) without #[repr(transparent)]",
            ]
        );
    }

    #[test]
    fn records_and_wrappers_of_collections_are_not_newtypes() {
        let src = r#"
            pub struct Input { id: Id }
            pub struct Lines(Vec<Amount>);
            pub struct Two(i64, i64);
            pub struct Holder<T>(T);
            #[cfg(test)]
            struct Probe(i64);
            #[repr(transparent)]
            pub struct Ok(Decimal);
            #[repr(transparent)]
            pub struct Typed<T: ?Sized> where T: Send { id: Id, _t: PhantomData<fn() -> T> }
        "#;
        assert!(found(run, "engine", "engine/crates/engine/src/x.rs", src).is_empty());
    }
}
