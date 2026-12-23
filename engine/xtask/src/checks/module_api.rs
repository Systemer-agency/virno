//! `module-api`: counts uses of the old registration API in the modules. A module registers through
//! its `ModuleBuilder`; until the old API is removed, the old functions of `AppBuilder` stay
//! reachable through `m.legacy()` and through the helpers that take `&mut AppBuilder`. A module
//! reaches the old API only through a value of the type `AppBuilder`, so «no `AppBuilder` and no
//! `.legacy(` in the module» means «no old API»: each module is brought to zero, then `legacy()` is
//! removed.
//!
//! Counted in the code of every `mod-*` crate compiled outside tests (the ratchet):
//!
//! * `AppBuilder`: every occurrence of the identifier (a signature `&mut AppBuilder`, a
//!   `use engine::AppBuilder`, a type parameter);
//! * `legacy`: every call `.legacy(` and the path forms `ModuleBuilder::legacy(m)`,
//!   `<ModuleBuilder<'_>>::legacy` (a call by path would otherwise reach the old API unseen);
//! * `old-port`: the old declarations of the manifest `requires_port` / `optional_port`, which
//!   bypass the arity the compiler checks on `requires` / `uses` / `gathers`;
//! * `Meta::new`: the constructors of metadata that take the module, `DocumentTypeMeta::new`,
//!   `ReportMeta::new`, and `CatalogTypeMeta::new` of the same family: a module writes `::of`, and
//!   the verb fills in the module.
//!
//! Forbidden outright (a failure that no allowlist accepts): `.core(` and its path forms
//! (`ModuleBuilder::core(m)`, `X::core(`), the name `CoreBuilder` (the registrations of the core
//! belong to the core and the platform) and `impl Registry for` (a registry of the platform is not
//! a module's). Also `WriteCtx::new`, `WriteCtx::with_actor` and `ReadCtx::new` (a separate context
//! around the transaction of the call bypasses its accounting), however the path is spelled
//! (`WriteCtx::<'_>::new`, `<WriteCtx>::new`), and another name for the type
//! (`use … WriteCtx as …`, `type … = WriteCtx`), which would call it unseen. Also `cap_kind!` (the
//! markers of a capability with its view belong to the core) and a module's own connection or
//! thread (`Connection::open…` of `rusqlite`, `std::thread` / `rayon`): the guard of the tables
//! (`engine::platform::write_guard`) and the rejection of the root API in module code
//! (`engine::platform::acting`) judge module code by the thread that runs it and by the connection
//! of the application, so a module's own connection or thread escapes both. Also test registrations
//! in a module (`Manifest::of_tests`, `engine::testing`, `test_module`, `TestApp`), which lift D03
//! of the codes and D13 of `build`, and the hidden constructor of the identifiers of the derives,
//! `FieldId::of_derive` / `TableId::of_derive` (a field whose owner the module chooses itself, such
//! as another structure, would get past the «only its own fields» rule of `Extension`; a field made
//! by hand is `FieldId::new`, with no owner). Today there are none.
//!
//! Key: `<AppBuilder|legacy|old-port|Meta::new> <file>`, count, by module and file, so that the
//! work on one module lowers its lines without touching another's.

use crate::lexer::{Tok, Token};
use crate::ratchet::{Findings, count};
use crate::workspace::{Input, is_module_crate};

/// The environment variable that lets `--write-allowlists` add a key or raise a count (its value
/// says why); otherwise the rewrite only lowers the list.
pub const GROWTH_ENV: &str = "MODULE_API_ALLOW_GROWTH";

/// What a place is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The identifier `AppBuilder` (counted).
    AppBuilder,
    /// A call `.legacy(` or `…::legacy` (counted).
    Legacy,
    /// `requires_port` / `optional_port` of the manifest (counted).
    OldPort,
    /// `DocumentTypeMeta::new(`, `ReportMeta::new(`, `CatalogTypeMeta::new(` (counted).
    MetaNew,
    /// A call `.core(` or `…::core`, the name `CoreBuilder` (forbidden).
    Core,
    /// `impl … Registry for` (forbidden).
    Registry,
    /// `WriteCtx::new`, `WriteCtx::with_actor`, `ReadCtx::new` (forbidden).
    Context,
    /// `cap_kind!` (forbidden).
    CapMarker,
    /// `Connection::open…`, `std::thread`, `rayon` (forbidden).
    Escape,
    /// `of_tests`, `engine::testing`, `test_module`, `TestApp` (forbidden).
    TestOnly,
    /// `FieldId::of_derive`, `TableId::of_derive` (forbidden).
    DeriveOnly,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::AppBuilder => "AppBuilder",
            Kind::Legacy => "legacy",
            Kind::OldPort => "old-port",
            Kind::MetaNew => "Meta::new",
            Kind::Core => "core",
            Kind::Registry => "Registry",
            Kind::Context => "context",
            Kind::CapMarker => "cap_kind",
            Kind::Escape => "escape",
            Kind::TestOnly => "test-only",
            Kind::DeriveOnly => "derive-only",
        }
    }

    /// Counted by the ratchet; the others fail with no allowlist.
    pub fn counted(self) -> bool {
        match self {
            Kind::AppBuilder | Kind::Legacy | Kind::OldPort | Kind::MetaNew => true,
            Kind::Core
            | Kind::Registry
            | Kind::Context
            | Kind::CapMarker
            | Kind::Escape
            | Kind::TestOnly
            | Kind::DeriveOnly => false,
        }
    }
}

/// One place of the old API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub krate: String,
    pub path: String,
    pub line: u32,
    pub kind: Kind,
    /// What is written there (`.legacy(`, `WriteCtx::new`).
    pub what: String,
}

fn ident(toks: &[Token], i: usize, name: &str) -> bool {
    toks.get(i).is_some_and(|t| t.is_ident(name))
}

fn punct(toks: &[Token], i: usize, c: char) -> bool {
    toks.get(i).is_some_and(|t| t.is_punct(c))
}

/// `.name(` at `toks[i]` (the `.`).
fn method_call(toks: &[Token], i: usize, name: &str) -> bool {
    punct(toks, i, '.') && ident(toks, i + 1, name) && punct(toks, i + 2, '(')
}

/// Whether `…::name` at `toks[i]` (the name) is a path to a function or a method: a call
/// `X::name(`, or `ModuleBuilder::name` / `AppBuilder::name` / `<…>::name` without a call (a
/// reference to the method). `::core::fmt` (the crate `core`) is neither.
fn path_member(toks: &[Token], i: usize, name: &str) -> bool {
    if !ident(toks, i, name) || i < 2 || !(punct(toks, i - 1, ':') && punct(toks, i - 2, ':')) {
        return false;
    }
    if punct(toks, i + 1, '(') {
        return true;
    }
    i >= 3
        && (ident(toks, i - 3, "ModuleBuilder")
            || ident(toks, i - 3, "AppBuilder")
            || punct(toks, i - 3, '>'))
}

/// The metadata whose constructor `new` takes the module (or is the old twin of `of`).
const META_WITH_MODULE: &[&str] = &["DocumentTypeMeta", "ReportMeta", "CatalogTypeMeta"];

/// `Meta::new(` at `toks[i]` (the type): `DocumentTypeMeta::new(`, also with a path before it.
fn meta_new(toks: &[Token], i: usize) -> Option<&'static str> {
    let ty = META_WITH_MODULE.iter().find(|m| ident(toks, i, m))?;
    (punct(toks, i + 1, ':')
        && punct(toks, i + 2, ':')
        && ident(toks, i + 3, "new")
        && punct(toks, i + 4, '('))
    .then_some(*ty)
}

/// The constructor that a path from a context type at `toks[i]` (`WriteCtx`, `ReadCtx`) reaches,
/// however the path is spelled: `WriteCtx::new`, with lifetimes (`WriteCtx::<'_>::new`) or
/// qualified (`<WriteCtx>::new`, `<engine::WriteCtx<'_>>::new`).
fn context_ctor(toks: &[Token], i: usize) -> Option<&'static str> {
    let mut j = i + 1;
    // the turbofish `::<…>`
    if punct(toks, j, ':') && punct(toks, j + 1, ':') && punct(toks, j + 2, '<') {
        j += 2;
    }
    // the arguments `<…>`
    if punct(toks, j, '<') {
        let mut depth = 0usize;
        while j < toks.len() {
            if punct(toks, j, '<') {
                depth += 1;
            } else if punct(toks, j, '>') {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    j += 1;
                    break;
                }
            }
            j += 1;
        }
    }
    // The end of a qualified path `<WriteCtx>::`.
    if punct(toks, j, '>') {
        j += 1;
    }
    if !(punct(toks, j, ':') && punct(toks, j + 1, ':')) {
        return None;
    }
    ["new", "with_actor"]
        .into_iter()
        .find(|name| ident(toks, j + 2, name))
}

/// Whether another name is given to a context type at `toks[i]`, as in `use engine::WriteCtx as Tx`
/// or `type Tx<'a> = WriteCtx<'a>`: the constructor would then be called by a name the check does
/// not see.
fn context_alias(toks: &[Token], i: usize) -> bool {
    if ident(toks, i + 1, "as") {
        return true;
    }
    // In `= engine::WriteCtx`, only the path of the type stands between `=` and it (a function type
    // that takes a context, `type F = fn(&mut WriteCtx<'_>)`, is not another name for it).
    let mut j = i;
    while j > 0 && (toks[j - 1].ident().is_some() || toks[j - 1].is_punct(':')) {
        j -= 1;
    }
    if j == 0 || !toks[j - 1].is_punct('=') {
        return false;
    }
    for t in toks[..j - 1].iter().rev() {
        match &t.tok {
            Tok::Ident(w) if w == "type" => return true,
            Tok::Punct(';' | '{' | '}') => return false,
            _ => {}
        }
    }
    false
}

/// Whether `Registry` at `toks[i]` is in `impl … Registry for`: `for` right after it and an `impl`
/// before it in the same item (no `;`, `{` or `}` between).
fn registry_impl(toks: &[Token], i: usize) -> bool {
    if !(ident(toks, i, "Registry") && ident(toks, i + 1, "for")) {
        return false;
    }
    for t in toks[..i].iter().rev() {
        match &t.tok {
            Tok::Ident(w) if w == "impl" => return true,
            Tok::Punct(';' | '{' | '}') => return false,
            _ => {}
        }
    }
    false
}

/// `a::b` at `toks[i]` (`a`): the path segment `a` followed by `::` and `b`.
fn path_to(toks: &[Token], i: usize, a: &str, b: &str) -> bool {
    ident(toks, i, a) && punct(toks, i + 1, ':') && punct(toks, i + 2, ':') && ident(toks, i + 3, b)
}

/// A connection or a thread of the module's own at `toks[i]`: `Connection::open…`,
/// `thread::…` (`std::thread::spawn`, `use std::thread`), `rayon`.
fn escape(toks: &[Token], i: usize) -> Option<String> {
    if ident(toks, i, "Connection")
        && punct(toks, i + 1, ':')
        && punct(toks, i + 2, ':')
        && toks
            .get(i + 3)
            .and_then(|t| t.ident())
            .is_some_and(|w| w.starts_with("open"))
    {
        return Some("Connection::open".to_string());
    }
    if path_to(toks, i, "std", "thread")
        || (ident(toks, i, "thread")
            && punct(toks, i + 1, ':')
            && punct(toks, i + 2, ':')
            && !(i >= 2 && punct(toks, i - 1, ':') && punct(toks, i - 2, ':')))
    {
        return Some("std::thread".to_string());
    }
    if ident(toks, i, "rayon") {
        return Some("rayon".to_string());
    }
    None
}

/// The registrations of a test at `toks[i]`: `of_tests`, `engine::testing`, `test_module`,
/// `TestApp`, `TestAppBuilder`.
fn test_only(toks: &[Token], i: usize) -> Option<String> {
    for name in ["of_tests", "test_module", "TestApp", "TestAppBuilder"] {
        if ident(toks, i, name) {
            return Some(name.to_string());
        }
    }
    path_to(toks, i, "engine", "testing").then(|| "engine::testing".to_string())
}

/// The places of the old API in the code of the `mod-*` crates compiled outside tests.
pub fn places(input: &Input) -> Vec<Place> {
    let mut out = Vec::new();
    for c in input.crates.iter().filter(|c| is_module_crate(&c.name)) {
        for u in input.units(&c.name) {
            let toks = &u.code;
            for (i, t) in toks.iter().enumerate() {
                let found = if t.is_ident("AppBuilder") {
                    Some((Kind::AppBuilder, "AppBuilder".to_string()))
                } else if method_call(toks, i, "legacy") {
                    Some((Kind::Legacy, ".legacy(".to_string()))
                } else if path_member(toks, i, "legacy") {
                    Some((Kind::Legacy, "::legacy".to_string()))
                } else if let Some(m) = ["requires_port", "optional_port"].into_iter().find(|m| {
                    method_call(toks, i, m)
                        || path_member(toks, i, m)
                        || (ident(toks, i, m) && punct(toks, i + 1, ':'))
                }) {
                    Some((Kind::OldPort, m.to_string()))
                } else if let Some(ty) = meta_new(toks, i) {
                    Some((Kind::MetaNew, format!("{ty}::new(")))
                } else if let Some(what) = escape(toks, i) {
                    Some((Kind::Escape, what))
                } else if let Some(what) = test_only(toks, i) {
                    Some((Kind::TestOnly, what))
                } else if t.is_ident("of_derive") {
                    Some((Kind::DeriveOnly, "of_derive".to_string()))
                } else if t.is_ident("cap_kind") && punct(toks, i + 1, '!') {
                    Some((Kind::CapMarker, "cap_kind!".to_string()))
                } else if method_call(toks, i, "core") {
                    Some((Kind::Core, ".core(".to_string()))
                } else if path_member(toks, i, "core") {
                    Some((Kind::Core, "::core".to_string()))
                } else if t.is_ident("CoreBuilder") {
                    Some((Kind::Core, "CoreBuilder".to_string()))
                } else if registry_impl(toks, i) {
                    Some((Kind::Registry, "impl Registry for".to_string()))
                } else if let Some(ctx) =
                    ["WriteCtx", "ReadCtx"].into_iter().find(|c| t.is_ident(c))
                    && let Some(what) = context_ctor(toks, i)
                        .map(|f| format!("{ctx}::{f}"))
                        .or_else(|| context_alias(toks, i).then(|| format!("{ctx} alias")))
                {
                    Some((Kind::Context, what))
                } else {
                    None
                };
                if let Some((kind, what)) = found {
                    out.push(Place {
                        krate: c.name.clone(),
                        path: u.path.clone(),
                        line: t.line,
                        kind,
                        what,
                    });
                }
            }
        }
    }
    out
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let all = places(input);
    let forbidden: Vec<String> = all
        .iter()
        .filter(|p| !p.kind.counted())
        .map(|p| format!("  {}:{} {}", p.path, p.line, p.what))
        .collect();
    if !forbidden.is_empty() {
        return Err(format!(
            "a module may not reach `CoreBuilder` (`.core(`, `ModuleBuilder::core`), implement \
             `Registry`, make its own context (`WriteCtx::new`, `WriteCtx::with_actor`, \
             `ReadCtx::new`), declare a marker of a capability (`cap_kind!`, ADR 0010 §7), open \
             a connection or a thread of its own (`Connection::open…`, `std::thread`, `rayon`: \
             the guard of the tables judges the connection and the thread of the application, \
             ADR 0010 §11), declare the registrations of a test (`of_tests`, `engine::testing`, \
             `test_module`, `TestApp`: they lift D03 and D13) or make an identifier of a field \
             with an owner (`FieldId::of_derive`, `TableId::of_derive` — the derives' own): ADR \
             0010 §4, §8, §13 п. 2; no allowlist accepts it\n{}",
            forbidden.join("\n")
        ));
    }
    let mut out = Findings::new();
    for p in all {
        count(
            &mut out,
            format!("{} {}", p.kind.as_str(), p.path),
            format!("{}:{} {}", p.path, p.line, p.what),
        );
    }
    Ok(out)
}

/// The counted places by module crate: `(crate, AppBuilder, legacy)`, in name order.
pub fn by_crate(input: &Input) -> Vec<(String, u64, u64)> {
    let mut out: Vec<(String, u64, u64)> = input
        .crates
        .iter()
        .filter(|c| is_module_crate(&c.name))
        .map(|c| (c.name.clone(), 0, 0))
        .collect();
    for p in places(input) {
        let Some(row) = out.iter_mut().find(|r| r.0 == p.krate) else {
            continue;
        };
        match p.kind {
            Kind::AppBuilder => row.1 += 1,
            Kind::Legacy => row.2 += 1,
            Kind::OldPort
            | Kind::MetaNew
            | Kind::Core
            | Kind::Registry
            | Kind::Context
            | Kind::CapMarker
            | Kind::Escape
            | Kind::TestOnly
            | Kind::DeriveOnly => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate};

    #[test]
    fn the_old_api_of_the_modules_is_counted_by_file() {
        let input = input(
            vec![krate("mod-shop"), krate("engine"), krate("print")],
            &[
                (
                    "mod-shop",
                    "lib.rs",
                    "use engine::{AppBuilder, Module, ModuleBuilder};\n\
                     impl Module for Shop {\n\
                         fn register(&self, m: &mut ModuleBuilder<'_>) {\n\
                             let app = m.legacy();\n\
                             model::register(app);\n\
                             m.document(Delivery).typed::<K>();\n\
                             m.legacy().print_form(F);\n\
                             ModuleBuilder::legacy(m).print_form(G);\n\
                         }\n\
                     }\n\
                     // a comment naming AppBuilder and .legacy( is no place\n\
                     const S: &str = \"AppBuilder .legacy(\";\n\
                     #[cfg(test)] mod tests { fn t(app: &mut engine::AppBuilder) { m.legacy(); } }\n",
                ),
                (
                    "mod-shop",
                    "model/mod.rs",
                    "pub fn register(app: &mut engine::AppBuilder) { helper(app); }\n\
                     fn helper(app: &mut AppBuilder) {}\n",
                ),
                (
                    "mod-shop",
                    "meta.rs",
                    "fn manifest() -> Manifest { Manifest::new(\"shop\", \"S\").requires_port::<dyn engine::stock::CostingProvider>().optional_port::<dyn P>() }\n\
                     fn meta() -> DocumentTypeMeta { DocumentTypeMeta::new(DELIVERY, \"Доставка\", \"Доставки\", MODULE) }\n\
                     fn report() -> ReportMeta { engine::meta::ReportMeta::new(R, \"Звіт\", MODULE) }\n\
                     fn fine() { DocumentTypeMeta::of(D, \"Д\", \"Д\"); PrintFormMeta::new(F, \"Ф\"); CatalogTypeMeta::of(C, \"К\", \"К\"); }\n\
                     fn cat() { CatalogTypeMeta::new(C, \"К\", \"К\"); let m = Manifest::requires_port::<dyn P>; }\n",
                ),
                // The core and the platform are not modules: not scanned.
                (
                    "engine",
                    "lib.rs",
                    "fn f(app: &mut AppBuilder) { m.core(); }",
                ),
                (
                    "print",
                    "lib.rs",
                    "fn f(m: &mut M) { m.core().print_form(F); m.legacy(); }",
                ),
            ],
        );
        let found = run(&input).unwrap();
        let seen: Vec<(String, Option<u64>)> =
            found.iter().map(|(k, f)| (k.clone(), f.count)).collect();
        assert_eq!(
            seen,
            vec![
                (
                    "AppBuilder modules/shop/backend/src/lib.rs".to_string(),
                    Some(1)
                ),
                (
                    "AppBuilder modules/shop/backend/src/model/mod.rs".to_string(),
                    Some(2)
                ),
                (
                    "Meta::new modules/shop/backend/src/meta.rs".to_string(),
                    Some(3)
                ),
                (
                    "legacy modules/shop/backend/src/lib.rs".to_string(),
                    Some(3)
                ),
                (
                    "old-port modules/shop/backend/src/meta.rs".to_string(),
                    Some(3)
                ),
            ]
        );
        assert_eq!(by_crate(&input), vec![("mod-shop".to_string(), 3, 3)]);
    }

    #[test]
    fn the_core_a_registry_and_an_own_context_fail_with_no_allowlist() {
        for (code, what) in [
            (
                "fn f(m: &mut M) { m.core().subconto_kind(\"x\", \"X\", None); }",
                ".core(",
            ),
            (
                "fn f(m: &mut ModuleBuilder<'_>) { ModuleBuilder::core(m).build_step(s); }",
                "::core",
            ),
            (
                "fn f(m: &mut M) { engine::ModuleBuilder::core(m); }",
                "::core",
            ),
            (
                "fn f(m: &mut M) { <ModuleBuilder<'_>>::core(m); }",
                "::core",
            ),
            ("fn f() { let c = ModuleBuilder::core; }", "::core"),
            (
                "fn helper(c: &mut engine::app::CoreBuilder<'_>) {}",
                "CoreBuilder",
            ),
            ("impl engine::Registry for Forms {}", "impl Registry for"),
            ("impl<T> Registry for Slot<T> {}", "impl Registry for"),
            (
                "fn f(c: Connection) { let tx = engine::WriteCtx::new(app, &c); }",
                "WriteCtx::new",
            ),
            (
                "fn f() { WriteCtx::with_actor(app, c, a); }",
                "WriteCtx::with_actor",
            ),
            ("fn f() { let r = ReadCtx::new(app, c); }", "ReadCtx::new"),
            // The same constructor, spelled another way.
            (
                "fn f() { let tx = engine::WriteCtx::<'_>::new(app, c); }",
                "WriteCtx::new",
            ),
            (
                "fn f() { let tx = <engine::WriteCtx<'_>>::new(app, c); }",
                "WriteCtx::new",
            ),
            (
                "fn f() { <WriteCtx>::with_actor(app, c, a); }",
                "WriteCtx::with_actor",
            ),
            ("use engine::WriteCtx as Tx;", "WriteCtx alias"),
            ("use engine::{ReadCtx as R, Id};", "ReadCtx alias"),
            ("type Tx<'a> = engine::WriteCtx<'a>;", "WriteCtx alias"),
            // The markers of a capability belong to the core.
            (
                "engine::cap_kind!(pub Paid = Cap::Supply(Side::Supplier), view = V);",
                "cap_kind!",
            ),
            ("cap_kind!(pub X = Cap::InvoiceForPayment);", "cap_kind!"),
            // A connection or a thread of the module's own.
            (
                "fn f(ctx: &WriteCtx<'_>) { let c = rusqlite::Connection::open(p); }",
                "Connection::open",
            ),
            (
                "fn f() { Connection::open_in_memory(); }",
                "Connection::open",
            ),
            ("fn f() { std::thread::scope(|s| {}); }", "std::thread"),
            ("use std::thread;", "std::thread"),
            ("fn f() { thread::spawn(|| {}); }", "std::thread"),
            ("fn f() { rayon::join(a, b); }", "rayon"),
            // Test registrations and the constructor of the derives.
            (
                "fn manifest() -> Manifest { Manifest::new(C, L).of_tests() }",
                "of_tests",
            ),
            (
                "fn f() { engine::testing::test_module(|m| {}); }",
                "test_module",
            ),
            ("use engine::testing::date;", "engine::testing"),
            (
                "const F: FieldId<Amount, Card> = FieldId::of_derive(\"x\", || \"\");",
                "of_derive",
            ),
        ] {
            let input = input(
                vec![krate("mod-shop")],
                &[("mod-shop", "usecases/x.rs", code)],
            );
            let err = run(&input).unwrap_err();
            assert!(err.contains(what), "{code}: {err}");
            assert!(
                err.contains("modules/shop/backend/src/usecases/x.rs:1"),
                "{err}"
            );
        }
        // In tests, and words that only look like it, are fine.
        let input = input(
            vec![krate("mod-shop")],
            &[(
                "mod-shop",
                "lib.rs",
                "fn f() { let core = 1; x.core; Registry::default(); WriteCtx::read(t); }\n\
                 use core::fmt; fn g() { ::core::mem::drop(1); core::mem::take(&mut x); }\n\
                 #[cfg(test)] mod tests { fn t() { m.core(); WriteCtx::new(a, c); TestApp::new(); std::thread::spawn(f); } }\n\
                 impl Registry { fn for_each() {} }\n\
                 fn h(t: Thread) { ctx.conn().open; core::thread::x(); let testing = 1; }\n\
                 type Step = fn(&ReadCtx<'_>, &mut WriteCtx<'_>) -> Result<()>;\n",
            )],
        );
        assert!(run(&input).unwrap().is_empty());
    }
}
