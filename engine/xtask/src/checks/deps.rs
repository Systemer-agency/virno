//! `deps`: the Cargo graph follows the layers of the architecture.
//!
//! L0 kernel → L1 store → L3 engine → print, regforms, report-builder → L4 `mod-*` (only engine,
//! print, regforms and the kernel value types; never another `mod-*`, never `report-builder`);
//! server, golden-tests sit on the engine → L5 the editions `edition-*`. Every kind of dependency
//! counts: a dev-dependency between modules couples them as much as a normal one.
//!
//! **The engine knows no module**: the list of modules is an edition, a crate `edition-*` with the
//! binary `ledgerd` (`edition-community`); `server` registers what it is given
//! (`server::Composition::of`). No crate of the engine depends on a module or an edition in
//! `[dependencies]` or `[build-dependencies]` (`<from> -> <to> <kind>`): `cargo build -p server`
//! builds no module. The tests of the whole application still live in `server` and `golden-tests`
//! and take the edition, and the modules they name, as dev-dependencies ([`ENGINE_TESTED_WHOLE`]);
//! an edition may depend on anything. A dev-dependency of a crate on itself
//! (`engine = { path = ".", features = ["test-stubs"] }`: a feature for its own integration tests)
//! crosses no layer and is not a finding. `xtask` itself depends on no workspace crate, so it
//! builds in seconds.
//!
//! The channels: the contract `channel` depends on no workspace crate, a channel `channel-*` only
//! on `channel` (and the leaf `mcp-protocol`), and neither depends on SQLite (`rusqlite`,
//! `libsqlite3-sys`) with any kind of dependency. Without `engine`, `store` and SQLite a channel
//! cannot reach the database except through the `Session` it is given. Only `server` and the test
//! crates may depend on them: a `mod-*` → `channel` edge is a finding like any other edge out of a
//! layer.
//!
//! The MCP protocol: `mcp-protocol` holds the MCP wire types for the channel `channel-mcp` and for
//! the MCP client of the assistant service, a separate workspace that takes it by path. It is a
//! leaf: no workspace crate and, with any kind of dependency, no crate outside the workspace except
//! those of [`leaves::LEAF_EXTERNAL`] (`mcp-protocol -> <crate> <kind>`), so the service gets
//! nothing of the program with it. A channel may depend on it. [`leaves`] checks what the graph
//! does not show (the features and the source of the allowed entries, a build script, a file of
//! another crate, the words of the program) under the same name, `deps`.
//!
//! The report builder: `report-builder` depends only on `engine` and `kernel`, not on `store` or,
//! with any kind of dependency, on SQLite, so a query of the builder can only be a plan of the
//! reading API of the engine (`ReadCtx::query`): Cargo itself makes SQL impossible there. Only
//! `server` and `golden-tests` depend on it.
//!
//! The use case kit: `rpc-kit` depends on no workspace crate except the word agreement crate
//! `uk-words`, which depends on none, and the kit depends on neither SQLite nor `tokio`
//! ([`KIT_FORBIDDEN`]): it knows nothing of the books and does no I/O. Both are shared leaves:
//! outside the workspace they may use only the crates of [`leaves::LEAF_EXTERNAL`] (none for
//! `uk-words`), and [`leaves`] checks what they reach, through any crate, when built alone.
//! `kernel` re-exports `uk-words` as `kernel::words`; the engine, `server` and a service are built
//! on the kit.
//!
//! Over-ledger modules: the contract `module-sdk` depends only on `kernel` and, with any kind of
//! dependency, on neither SQLite nor `tokio`, so it can move to a separate repository; its host
//! side `module-host` depends on `kernel`, `engine` and the contract. A crate of the tier
//! `extension` (`[package.metadata.oblik] tier`, [`Tier`]) has `module-sdk` as its only normal
//! dependency, so no engine type is within its reach, and in its tests it may also depend on
//! `server` and `golden-tests` (the edition it is tested in: the gate A/B lives in the module). It
//! is never named `mod-*` (the checks of the regulated modules select by that prefix). No crate
//! depends on an over-ledger module (`<from> -> <module> <kind>`), so the open build is green
//! without any of them by construction. A module outside the workspace is checked by the same rules
//! with `cargo xtask check-deps --module <folder>` ([`extension`]).
//!
//! Test features: the harness `engine::testing`, the render helpers built on it in `print::testing`
//! and the stubs that skip a rule of the books exist only with the feature [`TEST_FEATURE`]. Only a
//! `[dev-dependencies]` entry may turn it on (`<from> -> <to> <kind> feature test-stubs`), and
//! nothing in the graph of the normal dependencies of the release binary (an edition,
//! [`is_product`]) does: no default feature and no feature of a crate that forwards it
//! (`edition-community normal graph: <crate>/test-stubs`). The graph is resolved from
//! `cargo metadata --no-deps` the way Cargo's resolver 2 unifies the features of one build: normal
//! and build edges, without the dev ones.

use std::collections::{BTreeMap, BTreeSet};

use super::leaves;
use crate::ratchet::{Findings, flag};
use crate::workspace::{
    Crate, CrateFeatures, DepKind, FeatureDep, Input, Tier, is_channel_crate, is_edition_crate,
    is_module_crate,
};

/// The contract of an over-ledger module.
pub const SDK: &str = "module-sdk";
/// What a crate of the tier `extension` may depend on in its tests besides [`SDK`]: the edition
/// it is tested in (also any crate `edition-*`).
pub const EXTENSION_DEV: &[&str] = &[SDK, "server", "golden-tests"];
/// Crates that neither the contract nor an over-ledger module depends on, with any kind of
/// dependency: the database and the runtime belong to the host.
pub const EXTENSION_FORBIDDEN: &[&str] = &["rusqlite", "libsqlite3-sys", "tokio"];

/// The feature of the test harness and of the stubs that skip a rule (`engine/test-stubs`,
/// `print/test-stubs`): only the tests turn it on.
pub const TEST_FEATURE: &str = "test-stubs";

/// Engine crates whose tests run on a whole edition: they may name an edition and modules in
/// `[dev-dependencies]`, but in neither their normal nor their build graph.
pub const ENGINE_TESTED_WHOLE: &[&str] = &["server", "golden-tests"];

/// The crates of the release binary `ledgerd`: the editions ([`is_edition_crate`]); the normal
/// graph of each is the product.
fn is_product(name: &str) -> bool {
    is_edition_crate(name)
}

/// The crates outside the workspace that a channel may not depend on: the database.
pub const CHANNEL_FORBIDDEN: &[&str] = &["rusqlite", "libsqlite3-sys"];

/// The crates outside the workspace that the kit of use cases may not depend on: the database
/// and the asynchronous runtime (the kit does no I/O).
pub const KIT_FORBIDDEN: &[&str] = &["rusqlite", "libsqlite3-sys", "tokio"];

/// The use case kit.
pub const KIT: &str = "rpc-kit";

/// The crates that may not depend on the database outside the workspace ([`CHANNEL_FORBIDDEN`]):
/// the channels and the report builder.
fn without_sqlite(name: &str) -> bool {
    name == "channel" || is_channel_crate(name) || name == "report-builder"
}

/// The workspace crates a crate may depend on; `None` for the application crates (any).
fn allowed(name: &str) -> Result<Option<&'static [&'static str]>, String> {
    Ok(Some(match name {
        // engine-macros: the derive macros of the domain model, used by the engine and
        // re-exported by it
        "xtask" | "engine-macros" | "uk-words" => &[],
        // The tools over the private sources are built on the checks of the lint and depend on
        // nothing of the program.
        "xtask-private" => &["xtask"],
        // The word agreement is re-exported as `kernel::words`.
        "kernel" => &["uk-words"],
        // The use case kit knows nothing of the books.
        "rpc-kit" => &["uk-words"],
        "store" => &["kernel"],
        "engine" => &["kernel", "store", "engine-macros", "rpc-kit"],
        "print" => &["kernel", "store", "engine"],
        "regforms" => &["kernel", "store", "engine", "print"],
        // The report builder reads through the query API of the engine: no store.
        "report-builder" => &["kernel", "engine"],
        // Enterprise modules on top of the engine: the seeded roles and their writes, and the
        // calculation explanations, which also bring help pages (the server). Their tests run on
        // the open program plus the module.
        "ee-roles" => &[
            "kernel",
            "engine",
            "server",
            "edition-community",
            "golden-tests",
            "mod-template",
        ],
        "ee-explanations" => &[
            "kernel",
            "engine",
            "server",
            "edition-community",
            "golden-tests",
            "ee-explanations",
        ],
        // `ledgerd mcp` is a client of the API of a running ledgerd over HTTP.
        "mcp-stdio" => &["server", "channel-mcp"],
        // The helper of the program: an extension of the server (`server::extension`). It reaches
        // the program through the server alone; its tests read the API of the open build.
        "helper" => &["engine", "server", "edition-community"],
        // The channel contract.
        "channel" => &[],
        // MCP wire types shared with the assistant service: a leaf.
        "mcp-protocol" => &[],
        // The compile-fail cases of the closed surface of the engine.
        "engine-seal" => &["engine"],
        // The contract of an over-ledger module and its host side.
        "module-sdk" => &["kernel"],
        "module-host" => &["kernel", "engine", "module-sdk"],
        // The editions: the composition roots.
        n if is_edition_crate(n) => return Ok(None),
        // The engine's crates of the whole application: anything but a module or an edition in
        // their normal graph ([`ENGINE_TESTED_WHOLE`], checked in `run`).
        "server" | "golden-tests" => return Ok(None),
        n if is_module_crate(n) => &["kernel", "engine", "print", "regforms"],
        n if is_channel_crate(n) => &["channel", "mcp-protocol"],
        n => {
            return Err(format!(
                "crate `{n}` has no layer: add it to `allowed` in ce/engine/xtask/src/checks/deps.rs"
            ));
        }
    }))
}

/// Folders next to the program whose crates follow the layers of the program.
const LAYERED_SIBLINGS: &[&str] = &["../ee/", "../qa/"];

/// Whether the folder of a crate (relative to `ce/`) is outside the program and outside
/// [`LAYERED_SIBLINGS`].
fn outside_the_program(dir: &str) -> bool {
    dir.starts_with("../") && !LAYERED_SIBLINGS.iter().any(|s| dir.starts_with(s))
}

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    let over: Vec<&str> = input
        .crates
        .iter()
        .filter(|c| c.tier == Tier::Extension)
        .map(|c| c.name.as_str())
        .collect();
    for c in &input.crates {
        // Nothing may depend on an over-ledger module, with any kind of dependency (the open build
        // is green without them by construction), except the tests of an edition: the composition
        // root runs the gate A/B of the over-ledger modules
        // (`ee/edition/tests/modules_ab_gate.rs`), and a dev-dependency is in no binary build.
        for d in &c.deps {
            let gate = is_edition_crate(&c.name) && d.kind == DepKind::Dev;
            if over.contains(&d.name.as_str()) && d.name != c.name && !gate {
                flag(
                    &mut out,
                    format!("{} -> {} {}", c.name, d.name, d.kind.as_str()),
                    format!("{}/Cargo.toml", c.dir),
                );
            }
        }
        if c.tier == Tier::Extension {
            extension(c, &mut out);
            continue;
        }
        // The engine knows no module: only the tests of the whole application may use a module or
        // an edition.
        if ENGINE_TESTED_WHOLE.contains(&c.name.as_str()) {
            for d in &c.deps {
                let named = is_module_crate(&d.name) || is_edition_crate(&d.name);
                if named && d.kind != DepKind::Dev {
                    flag(
                        &mut out,
                        format!("{} -> {} {}", c.name, d.name, d.kind.as_str()),
                        format!("{}/Cargo.toml", c.dir),
                    );
                }
            }
        }
        // A crate of a build on top of the private one, outside the program and its layered
        // siblings (the hosted build), has its layers tested by the layer test of the private
        // workspace, not by the program's.
        if outside_the_program(&c.dir) {
            continue;
        }
        let Some(allowed) = allowed(&c.name)? else {
            continue;
        };
        for d in &c.deps {
            let own_tests = d.name == c.name && matches!(d.kind, crate::workspace::DepKind::Dev);
            if !own_tests && !allowed.contains(&d.name.as_str()) {
                flag(
                    &mut out,
                    format!("{} -> {} {}", c.name, d.name, d.kind.as_str()),
                    format!("{}/Cargo.toml", c.dir),
                );
            }
        }
        let forbidden = if c.name == KIT {
            KIT_FORBIDDEN
        } else if c.name == SDK {
            EXTENSION_FORBIDDEN
        } else if without_sqlite(&c.name) {
            CHANNEL_FORBIDDEN
        } else {
            &[]
        };
        for d in &c.external {
            if forbidden.contains(&d.name.as_str()) {
                flag(
                    &mut out,
                    format!("{} -> {} {}", c.name, d.name, d.kind.as_str()),
                    format!("{}/Cargo.toml", c.dir),
                );
            }
        }
        if let Some(allowed) = leaves::allowed_external(&c.name) {
            for d in &c.external {
                if !allowed.iter().any(|a| a.name == d.name) {
                    flag(
                        &mut out,
                        format!("{} -> {} {}", c.name, d.name, d.kind.as_str()),
                        format!("{}/Cargo.toml", c.dir),
                    );
                }
            }
        }
    }
    leaves::run(input, &mut out);
    test_features(input, &mut out);
    Ok(out)
}

/// Findings for a crate of the tier `extension`: a workspace dependency other than [`SDK`] (in its
/// tests also [`EXTENSION_DEV`]), a dependency in [`EXTENSION_FORBIDDEN`], or a `mod-*` name.
/// `c.deps` holds the dependencies on crates of the program (of `ce/`), `c.external` the rest; for
/// a module outside the workspace the caller sorts them this way.
pub fn extension(c: &Crate, out: &mut Findings) {
    let manifest = format!("{}/Cargo.toml", c.dir);
    for d in &c.deps {
        let allowed: &[&str] = match d.kind {
            DepKind::Dev => EXTENSION_DEV,
            DepKind::Normal | DepKind::Build => &[SDK],
        };
        let edition = d.kind == DepKind::Dev && is_edition_crate(&d.name);
        if d.name != c.name && !allowed.contains(&d.name.as_str()) && !edition {
            flag(
                out,
                format!("{} -> {} {}", c.name, d.name, d.kind.as_str()),
                manifest.clone(),
            );
        }
    }
    for d in &c.external {
        if EXTENSION_FORBIDDEN.contains(&d.name.as_str()) {
            flag(
                out,
                format!("{} -> {} {}", c.name, d.name, d.kind.as_str()),
                manifest.clone(),
            );
        }
    }
    if is_module_crate(&c.name) {
        flag(
            out,
            format!(
                "{} name: a module over the books is not named mod-*",
                c.name
            ),
            manifest,
        );
    }
}

/// Findings for the test features: an entry outside `[dev-dependencies]` that turns
/// [`TEST_FEATURE`] on, and every crate in the normal graph of a product ([`is_product`]) that has
/// it.
fn test_features(input: &Input, out: &mut Findings) {
    let manifest = |name: &str| {
        input
            .krate(name)
            .map(|c| format!("{}/Cargo.toml", c.dir))
            .unwrap_or_else(|| format!("{name}/Cargo.toml"))
    };
    for (krate, f) in &input.features {
        for d in &f.deps {
            if d.kind != DepKind::Dev && d.features.iter().any(|x| x == TEST_FEATURE) {
                flag(
                    out,
                    format!(
                        "{krate} -> {} {} feature {TEST_FEATURE}",
                        d.name,
                        d.kind.as_str()
                    ),
                    manifest(krate),
                );
            }
        }
    }
    for product in input.features.keys().filter(|k| is_product(k)) {
        for (krate, on) in normal_features(&input.features, product) {
            if on.contains(TEST_FEATURE) {
                flag(
                    out,
                    format!("{product} normal graph: {krate}/{TEST_FEATURE}"),
                    manifest(&krate),
                );
            }
        }
    }
}

/// The features that one build of `root` turns on in each workspace crate of its normal graph:
/// default features where an entry keeps them, the features the entries name, and what the
/// `[features]` tables forward (`"x"`, `"dep:x"`, `"x/f"`, `"x?/f"`; a weak `"x?/f"` counts as if
/// `x` were on, so the check can only see more). Dev edges are not followed, and optional
/// dependencies only when a feature turns them on.
fn normal_features(
    all: &BTreeMap<String, CrateFeatures>,
    root: &str,
) -> BTreeMap<String, BTreeSet<String>> {
    // (crate, None) means the crate is built; (crate, Some(f)) means its feature `f` is on.
    let mut work: Vec<(String, Option<String>)> = vec![
        (root.to_string(), None),
        (root.to_string(), Some("default".into())),
    ];
    let mut reached = BTreeSet::new();
    let mut on: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let edge = |work: &mut Vec<(String, Option<String>)>, d: &FeatureDep| {
        work.push((d.name.clone(), None));
        if d.default_features {
            work.push((d.name.clone(), Some("default".into())));
        }
        work.extend(d.features.iter().map(|f| (d.name.clone(), Some(f.clone()))));
    };
    while let Some((krate, feature)) = work.pop() {
        let Some(f) = all.get(&krate) else {
            continue;
        };
        let normal = |key: &str| {
            f.deps
                .iter()
                .filter(move |d| d.kind != DepKind::Dev && d.key == key)
                .collect::<Vec<_>>()
        };
        let Some(feature) = feature else {
            if reached.insert(krate.clone()) {
                for d in f
                    .deps
                    .iter()
                    .filter(|d| d.kind != DepKind::Dev && !d.optional)
                {
                    edge(&mut work, d);
                }
            }
            continue;
        };
        if !on.entry(krate.clone()).or_default().insert(feature.clone()) {
            continue;
        }
        for item in f.table.get(&feature).into_iter().flatten() {
            if let Some(dep) = item.strip_prefix("dep:") {
                for d in normal(dep) {
                    edge(&mut work, d);
                }
            } else if let Some((dep, sub)) = item.split_once('/') {
                let weak = dep.ends_with('?');
                for d in normal(dep.trim_end_matches('?')) {
                    if !weak {
                        edge(&mut work, d);
                    }
                    work.push((d.name.clone(), Some(sub.to_string())));
                }
            } else if f.table.contains_key(item) {
                work.push((krate.clone(), Some(item.clone())));
            } else {
                // The implicit feature of an optional dependency.
                for d in normal(item) {
                    edge(&mut work, d);
                }
            }
        }
    }
    on.retain(|krate, _| reached.contains(krate));
    on
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake::{input, krate, with_deps};
    use crate::workspace::Crate;
    use crate::workspace::DepKind::{Build, Dev, Normal};
    use crate::workspace::{CrateFeatures, FeatureDep};

    /// A crate outside the program and its [`LAYERED_SIBLINGS`] has no layer of the program; the
    /// crates of the program and of the siblings keep theirs.
    #[test]
    fn a_crate_outside_the_program_and_its_siblings_has_no_layer_of_the_program() {
        assert!(outside_the_program("../hosted/web"));
        for sibling in LAYERED_SIBLINGS {
            assert!(!outside_the_program(&format!("{sibling}crates/x")));
        }
        assert!(!outside_the_program("engine/crates/engine"));
        let mut far = with_deps("hosted-web", &[("server", Normal)]);
        far.dir = "../hosted/web".into();
        assert!(
            run(&input(vec![far, krate("server")], &[]))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_dev_dependency_of_a_crate_on_itself_is_not_a_finding() {
        let input = input(
            vec![
                with_deps("engine", &[("kernel", Normal), ("engine", Dev)]),
                with_deps("mod-a", &[("engine", Normal), ("engine", Dev)]),
                krate("kernel"),
            ],
            &[],
        );
        assert!(run(&input).unwrap().is_empty());
    }

    #[test]
    fn module_to_module_edges_of_any_kind_are_found() {
        let input = input(
            vec![
                with_deps(
                    "mod-a",
                    &[("engine", Normal), ("mod-b", Normal), ("mod-c", Dev)],
                ),
                with_deps(
                    "mod-b",
                    &[("engine", Normal), ("print", Normal), ("kernel", Dev)],
                ),
                krate("mod-c"),
                with_deps("engine", &[("kernel", Normal), ("mod-a", Dev)]),
                with_deps("edition-x", &[("mod-a", Normal), ("mod-b", Normal)]),
                krate("kernel"),
                krate("print"),
            ],
            &[],
        );
        let found: Vec<String> = run(&input).unwrap().into_keys().collect();
        assert_eq!(
            found,
            vec![
                "engine -> mod-a dev",
                "mod-a -> mod-b normal",
                "mod-a -> mod-c dev"
            ]
        );
    }

    /// The engine knows no module. The edition lists the modules and builds the binary; `server`
    /// and `golden-tests` name an edition and modules only in their tests.
    #[test]
    fn the_engine_depends_on_no_module_and_no_edition() {
        let input = input(
            vec![
                krate("kernel"),
                with_deps("engine", &[("kernel", Normal)]),
                with_deps("mod-a", &[("engine", Normal)]),
                with_deps(
                    "edition-x",
                    &[("server", Normal), ("mod-a", Normal), ("golden-tests", Dev)],
                ),
                with_deps(
                    "server",
                    &[
                        ("engine", Normal),
                        ("edition-x", Dev),
                        ("mod-a", Dev),
                        ("mod-a", Build),
                    ],
                ),
                with_deps(
                    "golden-tests",
                    &[("server", Normal), ("edition-x", Normal), ("mod-a", Dev)],
                ),
                with_deps("module-host", &[("engine", Normal), ("edition-x", Normal)]),
            ],
            &[],
        );
        let found: Vec<String> = run(&input).unwrap().into_keys().collect();
        assert_eq!(
            found,
            vec![
                "golden-tests -> edition-x normal",
                "module-host -> edition-x normal",
                "server -> mod-a build",
            ]
        );
    }

    fn over(mut c: Crate) -> Crate {
        c.tier = crate::workspace::Tier::Extension;
        c
    }

    /// The only normal dependency of an over-ledger module is the contract; in its tests it also
    /// depends on the edition it is tested in. Nothing depends on it, and the contract is built on
    /// `kernel`.
    #[test]
    fn a_module_over_the_books_depends_on_the_contract_alone() {
        let input = input(
            vec![
                krate("kernel"),
                with_deps("engine", &[("kernel", Normal)]),
                with_deps("module-sdk", &[("kernel", Normal)]),
                with_deps(
                    "module-host",
                    &[
                        ("kernel", Normal),
                        ("engine", Normal),
                        ("module-sdk", Normal),
                    ],
                ),
                with_deps("server", &[("engine", Normal), ("module-host", Normal)]),
                krate("golden-tests"),
                over(with_deps(
                    "sample-module",
                    &[
                        ("module-sdk", Normal),
                        ("server", Dev),
                        ("golden-tests", Dev),
                        ("edition-x", Dev),
                    ],
                )),
                krate("edition-x"),
            ],
            &[],
        );
        assert!(run(&input).unwrap().is_empty());
    }

    #[test]
    fn a_module_over_the_books_reaching_the_core_or_named_mod_is_found() {
        let input = input(
            vec![
                krate("kernel"),
                with_deps("engine", &[("kernel", Normal)]),
                with_external(
                    with_deps("module-sdk", &[("kernel", Normal), ("engine", Normal)]),
                    &[("tokio", Normal)],
                ),
                with_deps("server", &[("engine", Normal), ("a-module", Normal)]),
                over(with_external(
                    with_deps(
                        "a-module",
                        &[("module-sdk", Normal), ("engine", Normal), ("kernel", Dev)],
                    ),
                    &[("serde", Normal), ("rusqlite", Dev)],
                )),
                over(with_deps(
                    "mod-b",
                    &[("module-sdk", Normal), ("a-module", Normal)],
                )),
            ],
            &[],
        );
        let found: Vec<String> = run(&input).unwrap().into_keys().collect();
        assert_eq!(
            found,
            vec![
                "a-module -> engine normal",
                "a-module -> kernel dev",
                "a-module -> rusqlite dev",
                "mod-b -> a-module normal",
                "mod-b name: a module over the books is not named mod-*",
                "module-sdk -> engine normal",
                "module-sdk -> tokio normal",
                "server -> a-module normal",
            ]
        );
    }

    fn with_external(mut c: Crate, deps: &[(&str, crate::workspace::DepKind)]) -> Crate {
        c.external = deps
            .iter()
            .map(|(n, k)| crate::workspace::Dep {
                name: n.to_string(),
                kind: *k,
            })
            .collect();
        c
    }

    /// The tree before the channels exist, and after: `channel`, `channel-mcp` on it, `server`
    /// on both.
    fn channels(extra: Vec<Crate>) -> Input {
        let mut crates = vec![
            krate("kernel"),
            with_deps("engine", &[("kernel", Normal)]),
            with_deps("mod-a", &[("engine", Normal)]),
            with_deps(
                "server",
                &[
                    ("engine", Normal),
                    ("channel", Normal),
                    ("channel-mcp", Normal),
                ],
            ),
            with_deps("edition-x", &[("server", Normal), ("mod-a", Normal)]),
        ];
        crates.extend(extra);
        input(crates, &[])
    }

    #[test]
    fn the_channels_follow_their_layer() {
        // The rules find nothing before the crates exist.
        let before = input(
            vec![
                krate("kernel"),
                with_deps("engine", &[("kernel", Normal)]),
                with_deps("server", &[("engine", Normal)]),
            ],
            &[],
        );
        assert!(run(&before).unwrap().is_empty());
        // The planned shape: no findings.
        let planned = channels(vec![
            with_external(krate("channel"), &[("http", Normal), ("sha2", Normal)]),
            with_external(
                with_deps("channel-mcp", &[("channel", Normal), ("channel", Dev)]),
                &[("serde_json", Normal)],
            ),
        ]);
        assert!(run(&planned).unwrap().is_empty());
    }

    #[test]
    fn a_channel_reaching_the_engine_or_the_base_is_found() {
        let input = channels(vec![
            with_external(
                with_deps("channel", &[("kernel", Normal)]),
                &[("libsqlite3-sys", Build)],
            ),
            with_external(
                with_deps(
                    "channel-mcp",
                    &[("channel", Normal), ("engine", Normal), ("store", Dev)],
                ),
                &[("rusqlite", Normal), ("serde_json", Normal)],
            ),
            with_deps("channel-x", &[("channel-mcp", Normal)]),
            with_deps("mod-b", &[("engine", Normal), ("channel", Normal)]),
            with_deps("engine-macros", &[("channel", Dev)]),
            krate("store"),
        ]);
        let found: Vec<String> = run(&input).unwrap().into_keys().collect();
        assert_eq!(
            found,
            vec![
                "channel -> kernel normal",
                "channel -> libsqlite3-sys build",
                "channel-mcp -> engine normal",
                "channel-mcp -> rusqlite normal",
                "channel-mcp -> store dev",
                "channel-x -> channel-mcp normal",
                "engine-macros -> channel dev",
                "mod-b -> channel normal",
            ]
        );
    }

    /// `mcp-protocol` with `serde_json` alone, `channel-mcp` on it and on `channel`: no finding;
    /// a workspace crate, another crate from outside (also a dev one), a module or the engine
    /// on the protocol: findings.
    #[test]
    fn the_protocol_of_mcp_is_a_leaf() {
        let leaf = || with_external(krate("mcp-protocol"), &[("serde_json", Normal)]);
        let planned = channels(vec![
            krate("channel"),
            leaf(),
            with_deps(
                "channel-mcp",
                &[("channel", Normal), ("mcp-protocol", Normal)],
            ),
        ]);
        assert!(run(&planned).unwrap().is_empty());
        let input = channels(vec![
            krate("channel"),
            with_external(
                with_deps(
                    "mcp-protocol",
                    &[("kernel", Normal), ("channel", Normal), ("engine", Dev)],
                ),
                &[("serde_json", Normal), ("serde", Normal), ("proptest", Dev)],
            ),
            with_deps(
                "channel-mcp",
                &[("channel", Normal), ("mcp-protocol", Normal)],
            ),
            with_deps("mod-b", &[("engine", Normal), ("mcp-protocol", Normal)]),
            with_deps("engine-macros", &[("mcp-protocol", Dev)]),
        ]);
        let found: Vec<String> = run(&input).unwrap().into_keys().collect();
        assert_eq!(
            found,
            vec![
                "engine-macros -> mcp-protocol dev",
                "mcp-protocol -> channel normal",
                "mcp-protocol -> engine dev",
                "mcp-protocol -> kernel normal",
                "mcp-protocol -> proptest dev",
                "mcp-protocol -> serde normal",
                "mod-b -> mcp-protocol normal",
            ]
        );
    }

    /// The layer of `report-builder` is `engine` and `kernel` (and the engine with its test stubs
    /// for its tests). A dependency on `store`, on SQLite of any kind or on `print`, and an edge
    /// from a module or from the print forms to the builder, are findings.
    #[test]
    fn the_report_builder_reads_without_sql() {
        let planned = input(
            vec![
                krate("kernel"),
                with_deps("engine", &[("kernel", Normal)]),
                with_external(
                    with_deps(
                        "report-builder",
                        &[("engine", Normal), ("kernel", Normal), ("engine", Dev)],
                    ),
                    &[("serde_json", Normal), ("proptest", Dev)],
                ),
                with_deps(
                    "golden-tests",
                    &[("report-builder", Normal), ("engine", Normal)],
                ),
                with_deps("server", &[("report-builder", Normal)]),
            ],
            &[],
        );
        assert!(run(&planned).unwrap().is_empty());
        let wrong = input(
            vec![
                krate("kernel"),
                krate("store"),
                with_deps("engine", &[("kernel", Normal)]),
                with_external(
                    with_deps(
                        "report-builder",
                        &[("engine", Normal), ("store", Dev), ("print", Dev)],
                    ),
                    &[("rusqlite", Normal), ("libsqlite3-sys", Build)],
                ),
                with_deps("mod-a", &[("engine", Normal), ("report-builder", Dev)]),
                with_deps("print", &[("engine", Normal), ("report-builder", Normal)]),
            ],
            &[],
        );
        let found: Vec<String> = run(&wrong).unwrap().into_keys().collect();
        assert_eq!(
            found,
            vec![
                "mod-a -> report-builder dev",
                "print -> report-builder normal",
                "report-builder -> libsqlite3-sys build",
                "report-builder -> print dev",
                "report-builder -> rusqlite normal",
                "report-builder -> store dev",
            ]
        );
    }

    fn feature_dep(name: &str, kind: DepKind, features: &[&str]) -> FeatureDep {
        FeatureDep {
            name: name.to_string(),
            key: name.to_string(),
            kind,
            features: features.iter().map(|f| f.to_string()).collect(),
            default_features: true,
            optional: false,
        }
    }

    /// The product tree with the features of its entries and tables: the edition depends on
    /// `server` and `mod-a`, `server` on `print`, and `mod-a` on `engine` and `print`; every crate
    /// has the test features in its dev-dependencies.
    fn featured(edit: impl FnOnce(&mut BTreeMap<String, CrateFeatures>)) -> Vec<String> {
        let mut features = BTreeMap::new();
        let mut put = |name: &str, table: &[(&str, &[&str])], deps: Vec<FeatureDep>| {
            features.insert(
                name.to_string(),
                CrateFeatures {
                    table: table
                        .iter()
                        .map(|(f, on)| (f.to_string(), on.iter().map(|x| x.to_string()).collect()))
                        .collect(),
                    deps,
                },
            );
        };
        put(
            "engine",
            &[("test-stubs", &[])],
            vec![
                feature_dep("kernel", Normal, &[]),
                feature_dep("engine", Dev, &["test-stubs"]),
            ],
        );
        put("kernel", &[], vec![]);
        put(
            "print",
            &[("test-stubs", &["engine/test-stubs"])],
            vec![
                feature_dep("engine", Normal, &[]),
                feature_dep("engine", Dev, &["test-stubs"]),
                feature_dep("print", Dev, &["test-stubs"]),
            ],
        );
        put(
            "mod-a",
            &[],
            vec![
                feature_dep("engine", Normal, &[]),
                feature_dep("print", Normal, &[]),
                feature_dep("engine", Dev, &["test-stubs"]),
                feature_dep("print", Dev, &["test-stubs"]),
            ],
        );
        put(
            "server",
            &[],
            vec![
                feature_dep("print", Normal, &[]),
                feature_dep("engine", Dev, &["test-stubs"]),
            ],
        );
        put(
            "edition-community",
            &[],
            vec![
                feature_dep("server", Normal, &[]),
                feature_dep("mod-a", Normal, &[]),
                feature_dep("engine", Dev, &["test-stubs"]),
            ],
        );
        put(
            "golden-tests",
            &[],
            vec![
                feature_dep("server", Normal, &[]),
                feature_dep("engine", Dev, &["test-stubs"]),
            ],
        );
        edit(&mut features);
        let mut input = input(
            vec![
                krate("kernel"),
                with_deps("engine", &[("kernel", Normal), ("engine", Dev)]),
                with_deps("print", &[("engine", Normal), ("print", Dev)]),
                with_deps("mod-a", &[("engine", Normal), ("print", Normal)]),
                with_deps("server", &[("print", Normal)]),
                with_deps(
                    "edition-community",
                    &[("server", Normal), ("mod-a", Normal)],
                ),
                with_deps("golden-tests", &[("server", Normal)]),
            ],
            &[],
        );
        input.features = features;
        run(&input).unwrap().into_keys().collect()
    }

    fn table<'a>(
        features: &'a mut BTreeMap<String, CrateFeatures>,
        krate: &str,
    ) -> &'a mut CrateFeatures {
        features.get_mut(krate).unwrap()
    }

    #[test]
    fn the_test_features_of_the_dev_dependencies_are_not_a_finding() {
        assert!(featured(|_| {}).is_empty());
    }

    #[test]
    fn a_normal_entry_that_turns_the_test_features_on_is_found() {
        let found = featured(|f| {
            table(f, "mod-a").deps[0].features = vec!["test-stubs".into()];
            // A test crate is no exception: its library builds without the dev-dependencies.
            table(f, "golden-tests")
                .deps
                .push(feature_dep("print", Build, &["test-stubs"]));
        });
        assert_eq!(
            found,
            vec![
                "edition-community normal graph: engine/test-stubs",
                "golden-tests -> print build feature test-stubs",
                "mod-a -> engine normal feature test-stubs",
            ]
        );
    }

    #[test]
    fn a_default_feature_that_forwards_the_test_features_is_found() {
        let found = featured(|f| {
            table(f, "print")
                .table
                .insert("default".into(), vec!["test-stubs".into()]);
        });
        assert_eq!(
            found,
            vec![
                "edition-community normal graph: engine/test-stubs",
                "edition-community normal graph: print/test-stubs",
            ]
        );
        // The same default is not on when the entries of the graph drop it.
        let found = featured(|f| {
            table(f, "print")
                .table
                .insert("default".into(), vec!["test-stubs".into()]);
            table(f, "mod-a").deps[1].default_features = false;
            table(f, "server").deps[0].default_features = false;
        });
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn an_optional_dependency_counts_only_when_a_feature_turns_it_on() {
        let optional = |f: &mut BTreeMap<String, CrateFeatures>| {
            let mut d = feature_dep("print", Normal, &["test-stubs"]);
            d.optional = true;
            d.key = "printing".into();
            table(f, "server").deps.push(d);
        };
        // The entry itself is a finding wherever it is not a dev-dependency.
        let found = featured(optional);
        assert_eq!(found, vec!["server -> print normal feature test-stubs"]);
        let found = featured(|f| {
            optional(f);
            table(f, "server")
                .table
                .insert("default".into(), vec!["dep:printing".into()]);
        });
        assert_eq!(
            found,
            vec![
                "edition-community normal graph: engine/test-stubs",
                "edition-community normal graph: print/test-stubs",
                "server -> print normal feature test-stubs",
            ]
        );
    }

    /// No findings for `rpc-kit` on `uk-words` and its external crates, `kernel` re-exporting
    /// `uk-words`, and the engine and `server` on the kit. The kit depending on a crate of the
    /// books, on SQLite or on `tokio`, and `uk-words` depending on anything in the workspace, are
    /// findings.
    #[test]
    fn the_kit_knows_nothing_of_the_books() {
        let planned = input(
            vec![
                krate("uk-words"),
                with_deps("kernel", &[("uk-words", Normal)]),
                with_external(
                    with_deps("rpc-kit", &[("uk-words", Normal)]),
                    &[("livr", Normal), ("serde_json", Normal), ("sha2", Normal)],
                ),
                with_deps("engine", &[("kernel", Normal), ("rpc-kit", Normal)]),
                with_deps("server", &[("engine", Normal), ("rpc-kit", Normal)]),
            ],
            &[],
        );
        assert!(run(&planned).unwrap().is_empty());
        let wrong = input(
            vec![
                with_external(
                    with_deps("uk-words", &[("kernel", Dev)]),
                    &[("tokio", Normal)],
                ),
                krate("kernel"),
                krate("store"),
                with_external(
                    with_deps(
                        "rpc-kit",
                        &[("kernel", Normal), ("engine", Dev), ("store", Normal)],
                    ),
                    &[
                        ("tokio", Normal),
                        ("rusqlite", Dev),
                        ("libsqlite3-sys", Build),
                    ],
                ),
                with_deps("engine", &[("kernel", Normal)]),
            ],
            &[],
        );
        let found: Vec<String> = run(&wrong).unwrap().into_keys().collect();
        assert_eq!(
            found,
            vec![
                "rpc-kit -> engine dev",
                "rpc-kit -> kernel normal",
                "rpc-kit -> libsqlite3-sys build",
                "rpc-kit -> rusqlite dev",
                "rpc-kit -> store normal",
                "rpc-kit -> tokio normal",
                "uk-words -> kernel dev",
                "uk-words -> tokio normal",
            ]
        );
    }

    #[test]
    fn a_crate_without_a_layer_is_an_error() {
        let input = input(vec![krate("newthing")], &[]);
        assert!(run(&input).unwrap_err().contains("newthing"));
    }
}
