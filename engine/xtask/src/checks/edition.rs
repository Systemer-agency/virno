//! `edition`: the program and its release know neither the assistant service («Релізи без SaaS»)
//! nor the Enterprise edition. Enterprise is a separate Cargo workspace in `ee/` and follows the
//! same rules, but its folder is found only as a segment of a path, because `ee` is a part of many
//! words, and its crates are found in `ce/Cargo.lock` by the names of the members of
//! `ee/Cargo.toml`. The service is a separate Cargo workspace in `assistant/`, with the client of
//! the SaaS edition in `assistant/client`. It takes only the shared leaves from `ce/engine/crates/`
//! (checked by its own `cargo xtask check-deps`, item 4), and nothing goes the other way. The rule
//! lives here so that the gate of the program runs it, also in the open edition without the
//! service.
//!
//! **By text** (every file of `ce/` except the build folders, read with bad bytes replaced; this
//! file itself, [`SELF`], is not read, because it names what it looks for):
//!
//! * `mention <file>:<line>`: a line names the folder: `assistant/`, or `assistant` as a segment of
//!   a path (between `/`, `\`, quotes, `|` or the ends of the line: `.join("assistant")`,
//!   `"/../assistant"`, `..\\assistant\\x`). A path that only contains the word
//!   (`assistant-plan/…`) and the word in prose are not mentions. The exceptions are in
//!   [`MENTIONS`], a line each, by the fingerprint of its trimmed text, with the reason. Another
//!   line with the same word is a finding, and so is an exception whose line is gone;
//! * `link <file>`: a symbolic link leads out of `ce/` or names the service;
//!
//! **By substance** (what a path built without the word still shows):
//!
//! * `outside-dep`: a path dependency of a workspace member points outside `ce/`
//!   (`cargo metadata`);
//! * `escape <file>`: a path leaves its crate (for the crate of a module, the folder of the module,
//!   `ce/modules/<code>/`) and is not in [`ESCAPES`] (each with its target and reason). The paths
//!   are those of `include!`, `include_str!`, `include_bytes!`, `#[path]`, `#[folder]` (the
//!   embedding of rust-embed) and of a string literal with `..` in a `build.rs`. The literals of
//!   the argument are joined and resolved from the folder of the file, or from the crate for
//!   `CARGO_MANIFEST_DIR` and in a build script;
//! * `lock <crate>`: `ce/Cargo.lock` has a package of the service. Its names are those of the
//!   members of `assistant/Cargo.toml`, read from their manifests, except a name that the workspace
//!   of the program has itself (`xtask`);
//!
//! **The release of Community.** The rule checks the path of Community: everything in `ce/`,
//! `make release-ce`, `release/build-ce.sh`, the CI of `ce/.github`. The private targets of the
//! repository (`make test-all`, `make release`, `release/build.sh`, the builds for the testers and
//! for the stand of Enterprise) may build Enterprise and the service:
//!
//! * `make <target>`: what `make -n` prints for [`COMMUNITY_MAKE_ROOTS`] and every `make <target>`
//!   of `release/build-ce.sh` (the closure as `make` sees it) says `assistant` or `ee`;
//! * `release-script <file>:<line>`: `release/build-ce.sh`, or a file it sources or runs as
//!   `$ROOT/….sh`, says `assistant` or `ee`. The shared `release/build.sh` is left out, because its
//!   build of Community is checked on its archives (`bundle_check.js`).
//!
//! What stays open to a deliberate effort: a path assembled at run time from pieces none of which
//! is the word (`format!("{}{}", "assi", "stant")`), an environment variable that names the folder,
//! a target of `make` named by a variable of the environment. No allowlist accepts a finding: the
//! check fails outright.

use std::collections::{BTreeMap, BTreeSet};

use crate::ratchet::Findings;
use crate::workspace::{Crate, Input};

/// The lines of `ce/` that name the folder as a word, not as knowledge of the service:
/// `(file, the fingerprint of the trimmed line — `fingerprint`, what the line is, why)`. A
/// dependency, an import or a path that is opened is never a reason to add a row here.
pub const MENTIONS: &[(&str, &str, &str, &str)] = &[
    (
        "ce/engine/xtask/src/checks/deps.rs",
        "953c643637ec6e6d",
        "`const LAYERED_SIBLINGS: &[&str] = &[\"../ee/\", \"../qa/\"];`",
        "`cargo xtask check-deps`, a tool of development and not the program, keeps the layers \
         of the program for the private crates next to it and leaves the crates of the hosted \
         build to the test of the layers of the private workspace",
    ),
    (
        "ce/engine/xtask/src/affected.rs",
        "432333d5c0dd19e3",
        "`const SERVICE: &str = \"assistant/\";`",
        "`cargo xtask affected`, a tool of development and not the program, sends a change of the \
         service to its own gate and keeps it from the checks of the program",
    ),
    (
        "ce/engine/xtask/src/affected.rs",
        "33c4441b9bf627e7",
        "`pub(crate) const SAAS_CLIENT: &str = \"assistant/client/\";`",
        "the same for the SaaS client: its change runs its own client tests only, chosen by the \
         graph of its Dart imports (`client_affected`), and `outside_reads` looks for the backend \
         tests that name its files; both take the folder from this one constant",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "95105206ee29c689",
        "`let service = member_names(&repo.join(\"assistant\"))?;`",
        "this check reads the names of the crates of the service from its manifests (`lock`)",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "1b6b4671226b863d",
        "`let enterprise = member_names(&repo.join(\"ee\"))?;`",
        "this check reads the names of the crates of the Enterprise edition from its manifests \
         (`lock`)",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "b02087cbfaf1b983",
        "`write(\"ee/Cargo.toml\", \"[workspace]\\nmembers = [\\\"y\\\"]\\n\");`",
        "a test of the reader of this check: a clone of the open repository in a folder with \
         somebody else's workspace of that name beside it, which the check must not read",
    ),
    (
        "ce/engine/xtask/src/affected.rs",
        "ff072c316e46ccec",
        "`\"ee/Cargo.toml\",`",
        "`cargo xtask affected`, a tool of development and not the program, sends a change of the private workspace to its own steps (`cd ../ee`, CE-WS); a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/affected.rs",
        "9495c46156dab12f",
        "`\"ee/Cargo.lock\",`",
        "`cargo xtask affected`, a tool of development and not the program, sends a change of the private workspace to its own steps (`cd ../ee`, CE-WS); a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/affected.rs",
        "a9cc2908b6544c49",
        "`\"ee/.cargo/\",`",
        "`cargo xtask affected`, a tool of development and not the program, sends a change of the private workspace to its own steps (`cd ../ee`, CE-WS); a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/affected.rs",
        "0346160df00e53ef",
        "`\"ee/.config/\",`",
        "`cargo xtask affected`, a tool of development and not the program, sends a change of the private workspace to its own steps (`cd ../ee`, CE-WS); a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/affected.rs",
        "4f132efac4f4a98b",
        "`// the members of the private workspace next to ce/ (`../ee/Cargo.toml`): their steps run there`",
        "`cargo xtask affected`, a tool of development and not the program, sends a change of the private workspace to its own steps (`cd ../ee`, CE-WS); a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/affected.rs",
        "5a4766543b13e0c2",
        "`// private runner lie beside it (`../ee/crates/…`, `../qa/crates/…`)`",
        "`cargo xtask affected`, a tool of development and not the program, sends a change of the private workspace to its own steps (`cd ../ee`, CE-WS); a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/affected.rs",
        "34f0b88cde4e391d",
        "`} else if f.starts_with(\"ee/\") || f.starts_with(\"qa/\") {`",
        "`cargo xtask affected`, a tool of development and not the program, sends a change of the private workspace to its own steps (`cd ../ee`, CE-WS); a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/affected.rs",
        "637126e0dbdd1304",
        "`let p = plan(&files(&[\"ee/crates/report-builder/src/run.rs\"]), &crates);`",
        "`cargo xtask affected`, a tool of development and not the program, sends a change of the private workspace to its own steps (`cd ../ee`, CE-WS); a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/affected.rs",
        "0a70ded44212f47b",
        "`let p = plan(&files(&[\"ee/crates/channel-mcp/src/handler.rs\"]), &ws);`",
        "`cargo xtask affected`, a tool of development and not the program, sends a change of the private workspace to its own steps (`cd ../ee`, CE-WS); a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/checks/layout.rs",
        "f7522aa3cc5516a8",
        "`\"Report ../ee/crates/report-builder/src/run.rs\",`",
        "a sample of the tests of the check: the key of the allowlist of a crate of the private workspace",
    ),
    (
        "ce/engine/xtask/src/checks/layout.rs",
        "149e645cddc2be29",
        "`\"lib-lines ../ee/crates/report-builder/src/lib.rs\",`",
        "a sample of the tests of the check: the key of the allowlist of a crate of the private workspace",
    ),
    (
        "ce/engine/xtask/src/checks/leaves.rs",
        "ad8f33382af55888",
        "`format!(\"../ee/crates/mcp-protocol/{path}\"),`",
        "the check of the leaves reads the leaf `mcp-protocol` of the private workspace where the repository has it; a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/checks/leaves.rs",
        "16955d475ea29d45",
        "`let dir = \"../ee/crates/mcp-protocol\";`",
        "the check of the leaves reads the leaf `mcp-protocol` of the private workspace where the repository has it; a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/checks/leaves.rs",
        "79193df40d519e82",
        "`assert!(inside(\"../ee/crates/mcp-protocol/src\", \"x.rs\", dir));`",
        "the check of the leaves reads the leaf `mcp-protocol` of the private workspace where the repository has it; a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/checks/leaves.rs",
        "b6f2a7996fd7053b",
        "`assert!(inside(\"../ee/crates/mcp-protocol/src\", \"../README.md\", dir));`",
        "the check of the leaves reads the leaf `mcp-protocol` of the private workspace where the repository has it; a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/checks/leaves.rs",
        "9d8cd35450dba03e",
        "`\"../ee/crates/mcp-protocol/src/a\",`",
        "the check of the leaves reads the leaf `mcp-protocol` of the private workspace where the repository has it; a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/checks/leaves.rs",
        "1ffd452790bda72a",
        "`\"../ee/crates/mcp-protocol/src\",`",
        "the check of the leaves reads the leaf `mcp-protocol` of the private workspace where the repository has it; a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/checks/leaves.rs",
        "9dc4f139c5b98026",
        "`assert!(!inside(\"../ee/crates/mcp-protocol/src\", \"/etc/passwd\", dir));`",
        "the check of the leaves reads the leaf `mcp-protocol` of the private workspace where the repository has it; a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/checks/leaves.rs",
        "4e0ba5b99e5f5490",
        "`assert!(!inside(\"../ee/crates/mcp-protocol/src\", \"C:/x\", dir));`",
        "the check of the leaves reads the leaf `mcp-protocol` of the private workspace where the repository has it; a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/checks/leaves.rs",
        "eb2dc0f82aaa8a2b",
        "`\"../ee/crates/mcp-protocol\",`",
        "the check of the leaves reads the leaf `mcp-protocol` of the private workspace where the repository has it; a sample of its tests",
    ),
    (
        "ce/engine/xtask/src/checks/raw_sql.rs",
        "1cb46c9cd9e45664",
        "`\"../ee/crates/report-builder/src/run.rs\",`",
        "a sample of the tests of the check: a file of a crate of the private workspace, which the checks of the tree read too (CE-WS)",
    ),
    (
        "ce/engine/xtask/src/checks/silent_fallbacks.rs",
        "0f31b90eaba57e2c",
        "`\"../ee/crates/channel-mcp/src/a.rs\",`",
        "a sample of the tests of the check: a file of a crate of the private workspace, which the checks of the tree read too (CE-WS)",
    ),
    (
        "ce/engine/xtask/src/client_affected.rs",
        "aee019892df087ee",
        "`\"ee/\",`",
        "`cargo xtask affected`, a tool of development: the folders of the private repository whose change runs no test of the client",
    ),
    (
        "ce/engine/xtask/src/lint_census.rs",
        "4ab15eb793df2e12",
        "`/// `../ee/crates/<name>/…` and `../qa/crates/<name>/…` → `<name>`, `engine/xtask/…` → `xtask`; a`",
        "the census of the lints, a tool of development, names the crate of a file of the private workspace by its folder",
    ),
    (
        "ce/engine/xtask/src/lint_census.rs",
        "ffa31fb0ef8fd869",
        "`[\"engine\", \"crates\", name, ..] | [\"..\", \"ee\" | \"qa\", \"crates\", name, ..] => {`",
        "the census of the lints, a tool of development, names the crate of a file of the private workspace by its folder",
    ),
    (
        "ce/engine/xtask/src/outside_reads.rs",
        "680371ec1b7a4df5",
        "`} else if parts.starts_with(&[\"ee\", \"crates\"]) || parts.starts_with(&[\"qa\", \"crates\"]) {`",
        "the table of the reads outside a crate (`cargo xtask affected`, a tool of development) scans the crates of the private workspace where the repository has them",
    ),
    (
        "ce/engine/xtask/src/outside_reads.rs",
        "979f336dd2a62069",
        "`(\"ee/crates\", \"\"),`",
        "the table of the reads outside a crate (`cargo xtask affected`, a tool of development) scans the crates of the private workspace where the repository has them",
    ),
    (
        "ce/engine/xtask/src/rules/mod.rs",
        "e54581bcd7cf9830",
        "`.or_else(|| p.strip_prefix(\"../ee/crates/\"))`",
        "the rules of the tree name the crate of a file of the private workspace by its folder (the checks read those crates too, CE-WS)",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "47288044619457eb",
        "`Path::new(path).starts_with(repo.join(\"ee/crates\"))`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "ef40cfdf3a638114",
        "`/// Enterprise → `../ee/crates/<x>` (`ee-roles` → `../ee/crates/roles`, `ee-explanations` → the`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "fa7a8d2b4baf5578",
        "`/// module `../ee/modules/explanations/backend`), the private tools (`golden-tests`, `xtask-private`) →`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "b8f92626372fc034",
        "`format!(\"../ee/crates/{name}\")`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "ac9893ac4f72da31",
        "`\"../ee/crates/roles\".to_string()`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "12dae62b1b752bb8",
        "`\"../ee/modules/explanations/backend\".to_string()`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "2224bfb49713f79c",
        "`/// `engine/src/a.rs`, `../ee/crates/report-builder/src/f.rs` → `report-builder/src/f.rs`;`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "29400f60234b134d",
        "`.strip_prefix(\"../ee/\")`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "d70375b6db3427c7",
        "`/// private repository, the members of the private workspace next to it (`../ee/Cargo.toml`: the`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "5450652f20330546",
        "`let private = repo.join(\"ee\");`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "1b2e033bb01bf38d",
        "`/// it (`../ee/crates/<x>`, `../qa/crates/<x>`); `None` elsewhere.`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "5de2cc16cee96de1",
        "`Some(repo) if c.dir.starts_with(\"../\") => repo.join(\"ee\"),`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/engine/xtask/src/workspace.rs",
        "55c899a97c7689ff",
        "`{\"name\": \"report-builder\", \"manifest_path\": \"/r/ee/crates/report-builder/Cargo.toml\",`",
        "the reader of the workspaces of the tools of development: the members of the private workspace next to ce/ and their folders (CE-WS), where the repository has them",
    ),
    (
        "ce/hosting/helper/src/reply.rs",
        "bc4b7a093f438a3c",
        "`pub const MODEL_ROLE: &str = \"assistant\";`",
        "the name of the model in the messages of the protocol of chat completions, which the \
         helper of the program sends to a provider: a word of that protocol and no path",
    ),
];

/// The paths of `ce/` that leave their crate on purpose: `(file, the target relative to the
/// repository, why)`.
pub const ESCAPES: &[(&str, &str, &str)] = &[
    (
        "ce/engine/xtask/src/lib.rs",
        "ce/engine/crates/store/src/table.rs",
        "the rule of the names of the tables: xtask compiles the very file of `store` \
         (`#[path]`), so the checks of the source read the rule the declarations compile against",
    ),
    (
        "ce/engine/crates/server/build.rs",
        "ce",
        "the root of the program and what lies under it: `git describe` of the version (git \
         finds the repository from it), the default web build `engine/app/build/web`, the help \
         `engine/docs/help` the release embeds, the examples of the methods \
         `engine/docs/api/examples` of the OpenRPC document",
    ),
    (
        "ce/engine/crates/server/src/web.rs",
        "ce/engine/docs/help",
        "the help «Можливості програми» embedded into ledgerd",
    ),
    (
        "ce/engine/crates/server/tests/scenarios/contract.rs",
        "ce/modules/cash/backend/tests/fixtures/statement_march_utf8.txt",
        "a test of the contract reads a fixture of the bank statements of mod-cash",
    ),
    (
        "ce/modules/statements/backend/src/regforms/import.rs",
        "ce/engine/crates/regforms/xsd",
        "a test of the import of the financial statements reads a sample XML of the tax service",
    ),
    (
        "ce/edition/tests/product/main.rs",
        "ce/engine/crates/server/tests/it/app_client.rs",
        "the tests of the binary `ledgerd` of the Community edition (CE-EDITION: they live with the \
         binary, `CARGO_BIN_EXE_ledgerd`) drive it with the HTTP client of the tests of the server, \
         one copy for both",
    ),
];

/// The `make` roots of the Community release path (see the module docs).
pub const COMMUNITY_MAKE_ROOTS: &[&str] = &["release-ce", "release-ce-plan"];

/// The Community release script (see the module docs).
pub const COMMUNITY_SCRIPT: &str = "release/build-ce.sh";

/// The script of the private releases (the testers, the Enterprise stand), which the Community
/// script runs with `OBLIK_EDITION=community`. It is not part of the rule (see the module docs).
pub const SHARED_SCRIPT: &str = "release/build.sh";

/// Words of the public site of the hosted build (saas/; the public demo and the marketing are not
/// part of the core): its server extension, the sign-in without a password and the choice of demo
/// databases, a visitor's e-mail, visitor statistics and their consent, GA4. The program and its
/// documents never contain them. A word counts only as a whole, with no letter, digit or `_` on
/// either side (`OBLIK_DEMO` is a marker, `OBLIK_DEMO_IMAGES` of the program's demo databases is
/// not).
pub const SITE_MARKERS: &[&str] = &[
    "auth.demo.enter",
    "OBLIK_DEMO",
    "OBLIK_DEMO_BASES",
    "OBLIK_DEMO_LEAD_URL",
    "OBLIK_DEMO_RESET_AT",
    "OBLIK_DEMO_DELEGATION",
    "demo_site",
    "demo-site",
    "DemoSite",
    "demo_chooser",
    "DemoChooser",
    "demoAskedBase",
    "saas_demo",
    "saas-site",
    "leadUrl",
    "lead_url",
    "client.events.push",
    "client_events",
    "analytics_consent",
    "oblik_consent",
    "oblik_ads",
    "oblik_vid",
    "googletagmanager",
    "gtag",
    "generate_lead",
    "chekchek.com.ua",
    "public demo",
    "public site",
    "публічне демо",
    "публічного демо",
    "публічному демо",
    "демо-сайт",
];

/// Files of `ce/` that may name the site: the repository's README says where to download the
/// program and where to try it. It is a document for people, not the program.
pub const SITE_DOCUMENTS: &[&str] = &["ce/README.md", "ce/README.en.md"];

/// This file: the check names what it looks for, and its tests hold the samples it must refuse.
const SELF: &str = "ce/engine/xtask/src/checks/edition.rs";

const WORD: &str = "assistant";

/// The folder of the Enterprise edition. The same rules as for the service apply, but the word
/// counts only as a path segment (it is part of many words).
const ENTERPRISE: &str = "ee";

pub fn run(input: &Input) -> Result<Findings, String> {
    let e = &input.edition;
    let mut refused = Vec::new();
    refused.extend(mentions(&e.files));
    refused.extend(site(&e.files));
    refused.extend(links(&e.links));
    refused.extend(e.outside_deps.iter().map(|d| {
        format!("  outside-dep {d}: a path dependency outside ce/ — the program takes nothing from there")
    }));
    refused.extend(escapes(&e.files, &input.crates));
    let own: BTreeSet<&str> = input.crates.iter().map(|c| c.name.as_str()).collect();
    if let Some(service) = &e.service {
        refused.extend(lock(
            &e.lock,
            service,
            &own,
            "the service (assistant/Cargo.toml)",
        ));
    }
    if let Some(enterprise) = &e.enterprise {
        refused.extend(lock(
            &e.lock,
            enterprise,
            &own,
            "the Enterprise edition (ee/Cargo.toml)",
        ));
    }
    refused.extend(make(e.make_db.as_ref(), &e.make_roots));
    refused.extend(release_script(COMMUNITY_SCRIPT, &e.release_script));
    for (path, text) in &e.release_scripts {
        refused.extend(release_script(path, text));
    }
    if refused.is_empty() {
        return Ok(Findings::new());
    }
    Err(format!(
        "the program or its release knows the assistant service, the Enterprise edition or the \
         public site of the hosted build (saas/): `assistant/`, `ee/` and `saas/` take from ce/ by path, never the other way; no allowlist accepts it\n{}",
        refused.join("\n")
    ))
}

/// FNV-1a (64 bits) of the trimmed line, as 16 hex digits: the key of a row of [`MENTIONS`].
pub fn fingerprint(line: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in line.trim().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Whether `line` names a folder: `assistant/`, or `assistant` or `ee` (the Enterprise edition)
/// as a segment of a path.
pub fn names_the_folder(line: &str) -> bool {
    line.contains("assistant/") || segment(line, WORD) || segment(line, ENTERPRISE)
}

/// Whether `word` occurs in `line` as a segment of a path: between `/`, `\`, quotes, `|` or the
/// ends of the line.
fn segment(line: &str, word: &str) -> bool {
    let edge = |c: Option<char>| c.is_none_or(|c| matches!(c, '/' | '\\' | '"' | '\'' | '|'));
    line.match_indices(word).any(|(i, w)| {
        edge(line[..i].chars().next_back()) && edge(line[i + w.len()..].chars().next())
    })
}

fn mentions(files: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen: BTreeMap<(&str, &str), bool> = MENTIONS
        .iter()
        .map(|(f, fp, _, _)| ((*f, *fp), false))
        .collect();
    for (path, text) in files.iter().filter(|(p, _)| p != SELF) {
        for (n, line) in text.lines().enumerate() {
            if !names_the_folder(line) {
                continue;
            }
            let fp = fingerprint(line);
            if let Some((f, k, _, _)) = MENTIONS.iter().find(|(f, k, _, _)| f == path && *k == fp) {
                seen.insert((f, k), true);
                continue;
            }
            out.push(format!(
                "  mention {path}:{}: `{}` (fingerprint {fp}) — the program names the folder of the \
                 service; a word that is no path — a row of MENTIONS in \
                 ce/engine/xtask/src/checks/edition.rs with the fingerprint and the reason",
                n + 1,
                line.trim()
            ));
        }
    }
    for ((f, fp), found) in seen {
        if !found {
            let what = MENTIONS
                .iter()
                .find(|(g, k, _, _)| *g == f && *k == fp)
                .map_or("", |m| m.2);
            out.push(format!(
                "  exception {f}: the line {what} (fingerprint {fp}) is gone or changed — drop or \
                 renew its row of MENTIONS (ce/engine/xtask/src/checks/edition.rs)"
            ));
        }
    }
    out
}

/// The first site marker ([`SITE_MARKERS`]) that `line` contains as a whole word.
pub fn site_marker(line: &str) -> Option<&'static str> {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    SITE_MARKERS.iter().copied().find(|m| {
        line.match_indices(m).any(|(i, w)| {
            !word(line[..i].chars().next_back()) && !word(line[i + w.len()..].chars().next())
        })
    })
}

fn site(files: &[(String, String)]) -> Vec<String> {
    let mut out = Vec::new();
    for (path, text) in files
        .iter()
        .filter(|(p, _)| p != SELF && !SITE_DOCUMENTS.contains(&p.as_str()))
    {
        for (n, line) in text.lines().enumerate() {
            if let Some(m) = site_marker(line) {
                out.push(format!(
                    "  site {path}:{}: «{m}» — the public site and the marketing live in the \
                     layer of the hosted build (saas/, assistant/client/lib/features/demo/), \
                     the program gives them only its general points of extension \
                     (server::extension, the slots of the client)",
                    n + 1
                ));
            }
        }
    }
    out
}

/// `path` with `.` and `..` resolved (`/`-separated, relative to the repository); `None` when it
/// climbs above the root.
fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

fn links(links: &[(String, String)]) -> Vec<String> {
    links
        .iter()
        .filter_map(|(path, target)| {
            let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
            let resolved = if target.starts_with('/') {
                None
            } else {
                normalize(&format!("{dir}/{target}"))
            };
            let outside = resolved.as_deref().is_none_or(|r| !r.starts_with("ce/"));
            (outside || names_the_folder(target) || target.contains(WORD)).then(|| {
                format!(
                    "  link {path} -> {target}: a symbolic link out of ce/ or into the service \
                     — the program reads nothing through it"
                )
            })
        })
        .collect()
}

/// The string literals of `s` (`"…"` with escapes, and raw `r"…"` / `r#"…"#`), in order.
fn literals(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'r' && (b.get(i + 1) == Some(&b'"') || b.get(i + 1) == Some(&b'#')) {
            let hashes = b[i + 1..].iter().take_while(|&&c| c == b'#').count();
            let open = i + 1 + hashes;
            if b.get(open) == Some(&b'"') {
                let close = format!("\"{}", "#".repeat(hashes));
                if let Some(end) = s[open + 1..].find(&close) {
                    out.push(s[open + 1..open + 1 + end].to_string());
                    i = open + 1 + end + close.len();
                    continue;
                }
            }
        }
        if b[i] == b'"' {
            let mut j = i + 1;
            let mut lit = String::new();
            while j < b.len() && b[j] != b'"' {
                if b[j] == b'\\' && j + 1 < b.len() {
                    j += 1;
                    lit.push(char::from(b[j]));
                } else {
                    lit.push(char::from(b[j]));
                }
                j += 1;
            }
            out.push(lit);
            i = j + 1;
            continue;
        }
        i += 1;
    }
    out
}

/// Whether the byte `at` of `line` is inside a string literal (an odd number of unescaped quotes
/// before it).
fn in_string(line: &str, at: usize) -> bool {
    let mut inside = false;
    let mut escaped = false;
    for c in line[..at].chars() {
        match c {
            '\\' if inside && !escaped => escaped = true,
            '"' if !escaped => inside = !inside,
            _ => escaped = false,
        }
        if c != '\\' {
            escaped = false;
        }
    }
    inside
}

/// The argument of the call whose `(` is at `open`: the text up to the matching `)`.
fn argument(s: &str, open: usize) -> &str {
    let mut depth = 0usize;
    for (k, c) in s[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &s[open + 1..open + k];
                }
            }
            _ => {}
        }
    }
    &s[open + 1..]
}

/// The paths a Rust file names for the compiler: `(line, the path relative to the folder of the
/// file, or to the crate when `from_crate`)`.
fn included(text: &str, build_script: bool) -> Vec<(usize, String, bool)> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let code = line.trim_start();
        if code.starts_with("//") {
            continue;
        }
        if build_script {
            for lit in literals(line) {
                if lit.contains("..") {
                    out.push((n + 1, lit, true));
                }
            }
            continue;
        }
        for mac in ["include!(", "include_str!(", "include_bytes!("] {
            for (i, _) in line.match_indices(mac) {
                if i > 0 && line[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                    continue;
                }
                // A call written inside a string (a sample of a test) is no call.
                if in_string(line, i) {
                    continue;
                }
                // The argument may go on over the next lines.
                let at =
                    text.lines().take(n).map(|l| l.len() + 1).sum::<usize>() + i + mac.len() - 1;
                let arg = argument(text, at);
                if arg.contains("OUT_DIR") {
                    continue;
                }
                // `env!("CARGO_MANIFEST_DIR")` stands for the crate, so its literal is not part of
                // the path.
                let joined: String =
                    literals(&arg.replace("env!(\"CARGO_MANIFEST_DIR\")", "")).concat();
                if joined.is_empty() {
                    continue;
                }
                let from_crate = arg.contains("CARGO_MANIFEST_DIR");
                out.push((n + 1, joined, from_crate));
            }
        }
        for attr in ["#[path", "#[folder"] {
            if let Some(i) = code.find(attr)
                && let Some(lit) = literals(&code[i..]).into_iter().next()
                && !lit.starts_with('$')
            {
                out.push((n + 1, lit, attr == "#[folder"));
            }
        }
    }
    out
}

fn escapes(files: &[(String, String)], crates: &[Crate]) -> Vec<String> {
    let mut out = Vec::new();
    let mut used = BTreeSet::new();
    for (path, text) in files
        .iter()
        .filter(|(p, _)| p.ends_with(".rs") && p != SELF)
    {
        // The crate of the file is the longest crate directory that contains it.
        let Some(krate) = crates
            .iter()
            .map(|c| format!("ce/{}", c.dir))
            .filter(|d| path.starts_with(&format!("{d}/")))
            .max_by_key(String::len)
        else {
            continue;
        };
        let build_script = path == &format!("{krate}/build.rs");
        let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
        for (n, lit, from_crate) in included(text, build_script) {
            let base = if from_crate { krate.as_str() } else { dir };
            let target = normalize(&format!("{base}/{}", lit.trim_start_matches('/')));
            // A module is its whole folder: its crate reads its help, its templates, its data.
            let home = krate
                .strip_suffix("/backend")
                .filter(|m| m.starts_with("ce/modules/"))
                .unwrap_or(&krate);
            let inside = target
                .as_deref()
                .is_some_and(|t| t == home || t.starts_with(&format!("{home}/")));
            if inside {
                continue;
            }
            let shown = target
                .clone()
                .unwrap_or_else(|| "<above the repository>".into());
            // An ESCAPES target covers everything under it (a data folder); the repository root
            // covers only itself.
            let allowed = ESCAPES.iter().position(|(f, t, _)| {
                f == path
                    && target.as_deref().is_some_and(|x| {
                        x == *t || (!t.is_empty() && x.starts_with(&format!("{t}/")))
                    })
            });
            if let Some(k) = allowed {
                used.insert(k);
            } else {
                out.push(format!(
                    "  escape {path}:{n}: `{lit}` leads out of its crate to `{shown}` — a path the \
                     compiler or the build script takes from outside; a legitimate one — a row of \
                     ESCAPES in ce/engine/xtask/src/checks/edition.rs with the reason"
                ));
            }
        }
    }
    // A row whose path is gone is stale, unless its file is not in the tree at all (the test
    // samples provide only some files).
    for (k, (f, t, _)) in ESCAPES.iter().enumerate() {
        if !used.contains(&k) && files.iter().any(|(p, _)| p == f) {
            out.push(format!(
                "  escape {f}: its row of ESCAPES (to `{t}`) is no longer used — drop it \
                 (ce/engine/xtask/src/checks/edition.rs)"
            ));
        }
    }
    out
}

/// The `name = "…"` of every `[[package]]` of a lock file.
fn locked(lock: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut in_package = false;
    for line in lock.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[[package]]";
            continue;
        }
        if in_package
            && let Some(rest) = line.strip_prefix("name = \"")
            && let Some(name) = rest.strip_suffix('"')
        {
            out.insert(name.to_string());
        }
    }
    out
}

/// The crates of `members` (of the workspace `whose`) found in `ce/Cargo.lock`, except the names
/// the program has itself.
fn lock(lock: &str, members: &[String], own: &BTreeSet<&str>, whose: &str) -> Vec<String> {
    let packages = locked(lock);
    members
        .iter()
        .filter(|s| !own.contains(s.as_str()) && packages.contains(*s))
        .map(|s| {
            format!(
                "  lock {s}: ce/Cargo.lock has `{s}`, a crate of {whose} — the program does \
                 not depend on it"
            )
        })
        .collect()
}

fn says_the_word(s: &str) -> bool {
    // In a shell command the folder may also sit between `/` and a space (`cd $(ROOT)/ee && …`).
    s.to_ascii_lowercase().contains(WORD) || s.split_whitespace().any(|w| segment(w, ENTERPRISE))
}

/// The targets `release/build.sh` runs with `make`, and the files it sources (`. "$ROOT/x"`,
/// `source "$ROOT/x"`) or runs (`"$ROOT/x.sh"`).
pub fn build_script_calls(text: &str) -> (Vec<String>, Vec<String>) {
    let mut targets = Vec::new();
    let mut scripts = Vec::new();
    for line in text.lines() {
        let code = line.trim_start();
        if code.starts_with('#') {
            continue;
        }
        let words: Vec<&str> = code.split_whitespace().collect();
        for (k, w) in words.iter().enumerate() {
            // `make` where a command starts (not a word of a message in quotes)
            let command = k == 0
                || matches!(
                    words[k - 1],
                    "&&" | "||" | ";" | "|" | "(" | "then" | "do" | "else"
                );
            if command && (*w == "make" || w.ends_with("/make") || *w == "$(MAKE)") {
                for t in &words[k + 1..] {
                    if matches!(*t, "&&" | "||" | ";" | "|" | ")") || t.starts_with('#') {
                        break;
                    }
                    if t.starts_with('-') || t.contains('=') || t.contains('$') || t.contains('"') {
                        continue;
                    }
                    targets.push(t.trim_end_matches(';').to_string());
                }
            }
        }
        for (i, _) in code.match_indices("\"$ROOT/") {
            let rest = &code[i + 7..];
            let Some(end) = rest.find('"') else { continue };
            let file = &rest[..end];
            let sourced = code[..i].trim_end().ends_with(['.', ' ']) && {
                let before = code[..i].trim_end();
                before.ends_with(" .") || before == "." || before.ends_with("source")
            };
            if (sourced || file.ends_with(".sh")) && !file.contains('$') {
                scripts.push(file.to_string());
            }
        }
    }
    targets.sort();
    targets.dedup();
    scripts.sort();
    scripts.dedup();
    (targets, scripts)
}

/// The rules and variables of a `make` database (`make -p`):
/// `(target → (prerequisites, recipe lines with the continuations joined), variable → value)`.
type Db = (
    BTreeMap<String, (Vec<String>, Vec<String>)>,
    BTreeMap<String, String>,
);

pub fn parse_db(db: &str) -> Db {
    let mut rules: BTreeMap<String, (Vec<String>, Vec<String>)> = BTreeMap::new();
    let mut vars = BTreeMap::new();
    let mut current: Option<String> = None;
    let mut not_a_target = false;
    let mut pending: Option<String> = None;
    for line in db.lines() {
        if let Some(mut acc) = pending.take() {
            acc.push('\n');
            acc.push_str(line);
            if line.ends_with('\\') {
                pending = Some(acc);
            } else if let Some(t) = &current {
                rules.entry(t.clone()).or_default().1.push(acc);
            }
            continue;
        }
        if let Some(recipe) = line.strip_prefix('\t') {
            if line.ends_with('\\') {
                pending = Some(recipe.to_string());
            } else if let Some(t) = &current {
                rules
                    .entry(t.clone())
                    .or_default()
                    .1
                    .push(recipe.to_string());
            }
            continue;
        }
        if line.starts_with("# Not a target") {
            not_a_target = true;
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            if line.is_empty() {
                current = None;
            }
            continue;
        }
        // A variable: `NAME := value`, `NAME = value`, `NAME ::= value`, `NAME ?= value`.
        let assignment = [" := ", " = ", " ::= ", " ?= ", " += "]
            .iter()
            .filter_map(|op| line.find(op).map(|i| (i, op.len())))
            .min_by_key(|(i, _)| *i);
        if let Some((i, len)) = assignment
            && !line[..i].contains(':')
            && !line[..i].contains(' ')
        {
            vars.insert(line[..i].to_string(), line[i + len..].to_string());
            continue;
        }
        if let Some((target, prereqs)) = line.split_once(':')
            && !target.contains('=')
        {
            if not_a_target {
                not_a_target = false;
                current = None;
                continue;
            }
            let prereqs = prereqs.trim_start_matches(':');
            let entry = rules.entry(target.trim().to_string()).or_default();
            entry.0.extend(
                prereqs
                    .split_whitespace()
                    .take_while(|p| *p != "|")
                    .map(str::to_string),
            );
            current = Some(target.trim().to_string());
        }
    }
    (rules, vars)
}

/// `text` with `$(NAME)` / `${NAME}` replaced by the values of `vars` (`$(call NAME,…)` by the
/// value of NAME), a few levels deep; whatever is not a variable stays.
pub fn expand(text: &str, vars: &BTreeMap<String, String>) -> String {
    let mut s = text.to_string();
    for _ in 0..8 {
        let mut out = String::new();
        let mut rest = s.as_str();
        let mut changed = false;
        while let Some(i) = rest.find('$') {
            out.push_str(&rest[..i]);
            let tail = &rest[i..];
            let close = match tail.as_bytes().get(1) {
                Some(b'(') => ')',
                Some(b'{') => '}',
                _ => {
                    out.push('$');
                    rest = &tail[1..];
                    continue;
                }
            };
            let Some(end) = tail.find(close) else {
                out.push_str(tail);
                rest = "";
                break;
            };
            let inner = &tail[2..end];
            let name = inner
                .strip_prefix("call ")
                .map_or(inner, |c| c.split(',').next().unwrap_or(""));
            match vars.get(name.trim()) {
                Some(v) => {
                    out.push_str(v);
                    changed = true;
                }
                None => out.push_str(&tail[..=end]),
            }
            rest = &tail[end + 1..];
        }
        out.push_str(rest);
        s = out;
        if !changed {
            break;
        }
    }
    s
}

/// The targets a recipe line runs with `$(MAKE)` / `${MAKE}` / `make`.
fn recursive_targets(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let words: Vec<&str> = line.split_whitespace().collect();
    for (k, w) in words.iter().enumerate() {
        let w = w.trim_start_matches(['@', '-', '+', '(']);
        if matches!(w, "$(MAKE)" | "${MAKE}" | "make") {
            for t in &words[k + 1..] {
                if matches!(*t, "&&" | "||" | ";" | "|" | ")" | "fi" | "then") || t.starts_with('#')
                {
                    break;
                }
                if t.starts_with('-') || t.contains('=') || t.contains('$') || t.contains('"') {
                    continue;
                }
                out.push(t.trim_end_matches(';').to_string());
            }
        }
    }
    out
}

fn make(db: Option<&Result<String, String>>, roots: &[String]) -> Vec<String> {
    let Some(db) = db else {
        return Vec::new();
    };
    let db = match db {
        Ok(db) => db,
        Err(e) => {
            return vec![format!(
                "  make: the data base of make cannot be read ({e}) — the closure of the gate and \
                 the release cannot be checked"
            )];
        }
    };
    let (rules, vars) = parse_db(db);
    let mut out = Vec::new();
    for root in roots {
        if !rules.contains_key(root) {
            out.push(format!(
                "  make {root}: no such target in the data base of make — a root of the gate or \
                 the release the check cannot follow"
            ));
            continue;
        }
        let mut seen = BTreeSet::new();
        let mut queue = vec![root.clone()];
        while let Some(t) = queue.pop() {
            if !seen.insert(t.clone()) {
                continue;
            }
            let Some((prereqs, recipe)) = rules.get(&t) else {
                continue;
            };
            let expanded: Vec<String> = recipe.iter().map(|l| expand(l, &vars)).collect();
            let line = expanded.iter().find(|l| says_the_word(l));
            if says_the_word(&t) || line.is_some() {
                let why = line.map_or_else(
                    || "its name".to_string(),
                    |l| format!("`{}`", l.lines().next().unwrap_or("").trim()),
                );
                out.push(format!(
                    "  make {root} -> {t}: {why} — the gate and the release of the program do not \
                     build the service (packages.md §7, «Процес релізу той самий»)"
                ));
            }
            queue.extend(prereqs.iter().map(|p| expand(p, &vars)));
            for l in recipe.iter().chain(&expanded) {
                queue.extend(recursive_targets(l));
            }
        }
    }
    out
}

fn release_script(path: &str, text: &str) -> Vec<String> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| says_the_word(l))
        .map(|(n, l)| {
            format!(
                "  release-script {path}:{}: `{}` — the release of the program does not build the \
                 service nor name its client (the web entry is OBLIK_WEB_ENTRY)",
                n + 1,
                l.trim()
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Edition;

    fn krate(name: &str, dir: &str) -> Crate {
        Crate {
            name: name.into(),
            dir: dir.into(),
            deps: vec![],
            external: vec![],
            tier: crate::workspace::Tier::ByName,
        }
    }

    fn input(edition: Edition) -> Input {
        Input {
            crates: vec![
                krate("xtask", "xtask"),
                krate("server", "engine/crates/server"),
                krate("kernel", "engine/crates/kernel"),
                krate("engine", "engine/crates/engine"),
                krate("regforms", "engine/crates/regforms"),
                krate("mod-vat", "modules/vat/backend"),
            ],
            edition,
            ..Input::default()
        }
    }

    fn file(path: &str, text: &str) -> (String, String) {
        (path.to_string(), text.to_string())
    }

    /// For every row of [`MENTIONS`], returns the line whose fingerprint is `fp`: the tests build
    /// the exception files from the real lines of the tree (read at test time).
    fn real_line(path: &str, fp: &str) -> String {
        // The program root (`ce/`, the root of its own repository). Every row names one of its
        // files as `ce/…`.
        let program = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let file = path
            .strip_prefix("ce/")
            .expect("a row of MENTIONS names a file of ce/");
        let text = std::fs::read_to_string(program.join(file)).unwrap_or_default();
        text.lines()
            .find(|l| fingerprint(l) == fp)
            .unwrap_or_else(|| panic!("{path}: no line with the fingerprint {fp}"))
            .to_string()
    }

    /// The tree as it is: a path that only contains the word, every exception's line in its file.
    fn clean() -> Edition {
        let mut files = vec![file(
            "ce/engine/crates/kernel/src/lib.rs",
            "//! notes/assistant-plan/rpc-kit.md, the assistant service\n",
        )];
        for (f, fp, _, _) in MENTIONS {
            let line = real_line(f, fp);
            match files.iter_mut().find(|(p, _)| p == f) {
                Some(at) => at.1.push_str(&format!("{line}\n")),
                None => files.push(file(f, &format!("fn x() {{}}\n{line}\n"))),
            }
        }
        Edition {
            files,
            lock: "[[package]]\nname = \"rpc-kit\"\n\n[[package]]\nname = \"xtask\"\n".into(),
            service: Some(vec!["assistant-domain".into(), "xtask".into()]),
            enterprise: Some(vec!["report-builder".into(), "edition-enterprise".into()]),
            make_db: Some(Ok(DB.into())),
            // The samples exercise the mechanism with their own roots (the tree's roots are those
            // of the Community path, `COMMUNITY_MAKE_ROOTS`).
            make_roots: vec!["test-all".into(), "release".into()],
            release_script:
                "step_web() {\n  flutter build web -t \"${OBLIK_WEB_ENTRY:-lib/main.dart}\"\n}\n"
                    .into(),
            ..Edition::default()
        }
    }

    fn refused(e: Edition) -> String {
        run(&input(e)).expect_err("a finding")
    }

    /// A `make` database in the form `make -p` prints it.
    const DB: &str = "# Variables\n\n# makefile (from 'Makefile', line 3)\nROOT := /ws\n\
                      FLUTTER = flutter\n\n# Files\n\ntest-all: app-test\n#  Phony target.\n\n\
                      app-test:\n#  recipe to execute (from 'Makefile', line 9):\n\tcd $(ROOT)/ce/engine/app && $(FLUTTER) test\n\n\
                      # Not a target:\nMakefile:\n\n\
                      release:\n#  recipe to execute (from 'Makefile', line 12):\n\
                      \t@if [[ \"$(SKIP_TESTS)\" != 1 ]]; then $(MAKE) test-all; fi\n\
                      \tVERSION=\"$(VERSION)\" \"$(ROOT)/release/build.sh\" all\n\n";

    #[test]
    fn the_tree_as_it_is_passes() {
        assert_eq!(run(&input(clean())), Ok(Findings::new()));
        let mut open = clean();
        open.service = None;
        open.enterprise = None;
        assert_eq!(run(&input(open)), Ok(Findings::new()));
    }

    /// The folder of the Enterprise edition is rejected like the service folder: a path to it from
    /// ce/, one of its crates in the lock, a gate target that builds it. The word counts only as a
    /// path segment, since it is part of many words.
    #[test]
    fn the_enterprise_edition_is_refused_as_the_service_is() {
        for line in [
            "report-builder = { path = \"../ee/crates/report-builder\" }",
            "include_str!(\"../../../../ee/cases/x.yaml\")",
            "let p = Path::new(&dir).join(\"..\").join(\"ee\").join(\"cases\");",
        ] {
            let mut e = clean();
            e.files.push(file(
                "ce/engine/crates/server/src/x.rs",
                &format!("{line}\n"),
            ));
            let err = refused(e);
            assert!(
                err.contains("mention ce/engine/crates/server/src/x.rs:1"),
                "{line}: {err}"
            );
        }
        for line in [
            "// free/ and green/",
            "let feet = 2;",
            "the Enterprise edition",
        ] {
            assert!(!names_the_folder(line), "{line}");
        }
        let mut e = clean();
        e.lock
            .push_str("\n[[package]]\nname = \"report-builder\"\nversion = \"0.21.0\"\n");
        assert!(refused(e).contains("lock report-builder"));
        assert!(says_the_word("\tcd $(ROOT)/ee && cargo test"));
        assert!(!says_the_word("\tcd $(ROOT)/free && cargo test"));
    }

    #[test]
    fn every_exception_has_its_fingerprint_filled() {
        for (f, fp, _, _) in MENTIONS {
            assert_eq!(fp.len(), 16, "{f}: {fp}");
            assert!(fp.bytes().all(|b| b.is_ascii_hexdigit()), "{f}: {fp}");
        }
    }

    #[test]
    fn a_path_of_the_service_in_backend_is_refused() {
        for line in [
            "include_str!(\"../../../../../assistant/prices.yaml\")",
            "assistant-domain = { path = \"../assistant/crates/domain\" }",
            "# see assistant/README.md",
            // A segment of a path built without the slash after the word.
            "let p = Path::new(&dir).join(\"../../..\").join(\"assistant\").join(\"prices.yaml\");",
            "include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../../assistant\", \"/prices.yaml\"))",
            "let p = \"..\\\\..\\\\assistant\\\\prices.yaml\";",
        ] {
            let mut e = clean();
            e.files.push(file(
                "ce/engine/crates/server/src/x.rs",
                &format!("{line}\n"),
            ));
            let err = refused(e);
            assert!(
                err.contains("mention ce/engine/crates/server/src/x.rs:1"),
                "{line}: {err}"
            );
        }
        // The word in prose or as part of a name is not a path.
        for line in [
            "// the assistant service",
            "let assistant_plan = 1;",
            "notes/assistant-plan/x.md",
        ] {
            assert!(!names_the_folder(line), "{line}");
        }
    }

    /// The public site of the hosted build (saas/): a word of it anywhere in ce/ is a finding, the
    /// README of the repository aside; a word that only contains one is not.
    #[test]
    fn a_word_of_the_public_site_in_the_program_is_refused() {
        for line in [
            "    (\"auth.demo.enter\", Feature::LoginScreen),",
            "pub const DEMO: &str = \"OBLIK_DEMO\";",
            "  final demo = status.demo?.leadUrl;",
            "// the strip of the public demo",
            "document.cookie = 'oblik_consent=granted';",
            "<script src=\"https://www.googletagmanager.com/gtag/js\"></script>",
            "Спробуйте на https://demo.chekchek.com.ua",
        ] {
            let mut e = clean();
            e.files
                .push(file("ce/engine/app/lib/x.dart", &format!("ok\n{line}\n")));
            let err = refused(e);
            assert!(
                err.contains("site ce/engine/app/lib/x.dart:2"),
                "{line}: {err}"
            );
        }
        // The demo databases of the program and words that merely contain a marker.
        for line in [
            "pub const DIR_ENV: &str = \"OBLIK_DEMO_IMAGES\";",
            "infobase.demo.extend",
            "let leadUrlish = 1;",
            "// a mislead_url",
        ] {
            assert_eq!(site_marker(line), None, "{line}");
        }
        // The repository's README says where to try the program.
        let mut e = clean();
        e.files.push(file(
            "ce/README.md",
            "Спробувати: [demo.chekchek.com.ua](https://demo.chekchek.com.ua)\n",
        ));
        assert!(run(&input(e)).is_ok());
    }

    /// An exception covers a line, not a count: another line with the same word in the same file is
    /// a finding even if the number of such lines stays the same.
    #[test]
    fn the_exception_is_an_exact_line() {
        // The two lines of `affected.rs` hold the same word but need two exceptions.
        let reader = "ce/engine/xtask/src/affected.rs";
        let words = real_line(reader, MENTIONS[1].1);
        let mut e = clean();
        let at = e
            .files
            .iter()
            .position(|(p, _)| p == reader)
            .expect("reader");
        e.files[at].1 = e.files[at].1.replace(
            &words,
            "    \"x/\", // include_str!(\"../../../../../assistant/prices.yaml\")",
        );
        let err = refused(e);
        assert!(err.contains(&format!("mention {reader}:")), "{err}");
        assert!(err.contains(&format!("exception {reader}")), "{err}");
    }

    /// A folder named `target` that is code is read; a build folder is not (the walk,
    /// workspace::load_edition, skips `ce/target` and folders with `CACHEDIR.TAG`).
    #[test]
    fn a_folder_of_code_named_target_is_read() {
        let mut e = clean();
        e.files.push(file(
            "ce/engine/crates/engine/src/platform/api/target/mod.rs",
            "// ../assistant/prices.yaml\n",
        ));
        assert!(
            refused(e).contains("mention ce/engine/crates/engine/src/platform/api/target/mod.rs:1")
        );
    }

    /// A symbolic link out of ce/ or into the service.
    #[test]
    fn a_link_out_of_backend_is_refused() {
        for (path, target) in [
            (
                "ce/engine/crates/kernel/src/probe_prices.yaml",
                "../../../../../assistant/prices.yaml",
            ),
            ("ce/engine/crates/kernel/src/x", "/etc/hostname"),
            ("ce/engine/crates/kernel/src/y", "../../../../../docs/x.md"),
        ] {
            let mut e = clean();
            e.links.push((path.into(), target.into()));
            assert!(refused(e).contains(&format!("link {path}")), "{path}");
        }
        let mut e = clean();
        e.links.push((
            "ce/engine/crates/kernel/src/z".into(),
            "../../engine/src/lib.rs".into(),
        ));
        assert_eq!(run(&input(e)), Ok(Findings::new()));
    }

    /// The second layer: what a path built without the word still shows.
    #[test]
    fn a_path_out_of_the_crate_is_refused_by_substance() {
        // An include whose literals leave the crate (`assistant` appears nowhere in the text).
        let mut e = clean();
        e.files.push(file(
            "ce/engine/crates/kernel/src/lib.rs",
            "const P: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../../../\", \"secret/prices.yaml\"));\n",
        ));
        let err = refused(e);
        assert!(
            err.contains("escape ce/engine/crates/kernel/src/lib.rs:1"),
            "{err}"
        );
        assert!(err.contains("`secret/prices.yaml`"), "{err}");
        // The same holds for a #[path] and a literal in a build script.
        let mut e = clean();
        e.files.push(file(
            "ce/engine/crates/kernel/src/m.rs",
            "#[path = \"../../../../x/y.rs\"]\nmod y;\n",
        ));
        e.files.push(file(
            "ce/engine/crates/kernel/build.rs",
            "let d = root.join(\"../../../other\");\n",
        ));
        let err = refused(e);
        assert!(
            err.contains("escape ce/engine/crates/kernel/src/m.rs:1"),
            "{err}"
        );
        assert!(
            err.contains("escape ce/engine/crates/kernel/build.rs:1"),
            "{err}"
        );
        // Inside the crate: not an escape; the listed ones: allowed.
        let mut e = clean();
        e.files.push(file(
            "ce/engine/crates/kernel/src/a/b.rs",
            "include_str!(\"../../templates/x.typ\");\n",
        ));
        e.files.push(file(
            "ce/engine/crates/server/src/web.rs",
            "#[folder = \"$OBLIK_WEB_DIR\"]\n#[folder = \"../../docs/help/\"]\n",
        ));
        e.files.push(file(
            "ce/engine/crates/regforms/build.rs",
            "let x = manifest.join(\"xsd\");\n",
        ));
        // The crate of a module reads its module folder, not the folder of another module.
        e.files.push(file(
            "ce/modules/vat/backend/src/lib.rs",
            "include_str!(\"../../docs/vat.md\");\n",
        ));
        assert_eq!(run(&input(e)), Ok(Findings::new()));
        let mut e = clean();
        e.files.push(file(
            "ce/modules/vat/backend/src/lib.rs",
            "include_str!(\"../../../trade/docs/trade.md\");\n",
        ));
        assert!(refused(e).contains("escape ce/modules/vat/backend/src/lib.rs:1"));
        // A path dependency out of ce/ (cargo metadata).
        let mut e = clean();
        e.outside_deps
            .push("server -> assistant-domain (/ws/assistant/crates/domain)".into());
        assert!(refused(e).contains("outside-dep server -> assistant-domain"));
    }

    #[test]
    fn a_crate_of_the_service_in_the_lock_is_refused() {
        let mut e = clean();
        e.lock
            .push_str("\n[[package]]\nname = \"assistant-domain\"\nversion = \"0.1.0\"\n");
        assert!(refused(e).contains("lock assistant-domain"));
    }

    #[test]
    fn the_dry_run_of_make_and_the_scripts_of_the_release_are_read() {
        // A recipe of the closure (through a variable), a prerequisite named for the service.
        let mut e = clean();
        e.make_db = Some(Ok(DB.replace(
            "\tcd $(ROOT)/ce/engine/app && $(FLUTTER) test\n",
            "\tcd $(ROOT)/ce/engine/app && $(FLUTTER) test\n\tcd $(SVC) && cargo test\n",
        ) + "SVC := assistant\n"));
        let err = refused(e);
        assert!(
            err.contains("make test-all -> app-test: `cd assistant && cargo test`"),
            "{err}"
        );
        assert!(
            err.contains("make release -> app-test"),
            "release reaches it through $(MAKE): {err}"
        );
        let mut e = clean();
        e.make_db = Some(Ok(DB
            .replace("test-all: app-test", "test-all: app-test assistant-check")
            + "assistant-check:\n\techo\n\n"));
        assert!(refused(e).contains("make test-all -> assistant-check: its name"));
        let mut e = clean();
        e.make_db = Some(Err("make: *** missing separator".into()));
        assert!(refused(e).contains("the data base of make cannot be read"));
        let mut e = clean();
        e.make_roots = vec!["no-such".into()];
        assert!(refused(e).contains("make no-such: no such target"));
        let mut e = clean();
        e.release_script
            .push_str("OBLIK_WEB_ENTRY=../assistant/client/lib/main.dart\n");
        assert!(refused(e).contains("release-script release/build-ce.sh:4"));
        let mut e = clean();
        e.release_scripts
            .push(("release/saas.sh".into(), "make assistant-web\n".into()));
        assert!(refused(e).contains("release-script release/saas.sh:1"));
    }

    #[test]
    fn the_calls_of_the_build_script_are_found() {
        let (targets, scripts) = build_script_calls(
            "# make no-comment\n. \"$ROOT/tools/release-toolchain.env\"\nsource \"$ROOT/release/saas.sh\"\n\
             make -C \"$ROOT\" release-web-extra X=1 && echo\n\"$ROOT/release/flutter_windows.sh\" a b\n\
             \"$PY\" -I \"$ROOT/release/elf_check.py\" x\n",
        );
        assert_eq!(targets, ["release-web-extra"]);
        assert_eq!(
            scripts,
            [
                "release/flutter_windows.sh",
                "release/saas.sh",
                "tools/release-toolchain.env"
            ]
        );
    }

    /// The five forms the reading of the text missed, through `make` itself.
    #[test]
    fn make_sees_the_closure_the_text_missed() {
        if std::process::Command::new("make")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        // `release` runs `$(MAKE)` with another command on the same line. Under `make -n` that line
        // would run, but reading the database runs nothing (the file EXECUTED never appears).
        let base = "SVC := assistant\nGATE := svc-gate\n.PHONY: test-all release svc-gate\n\
                    svc-gate:\n\tcd $(SVC) && cargo test\n\
                    release:\n\t$(MAKE) test-all && touch EXECUTED\n";
        for (name, makefile, extra) in [
            (
                "continuation",
                format!("{base}test-all: app \\\n  svc-gate\napp:\n\techo app\n"),
                None,
            ),
            ("variable", format!("{base}test-all: $(GATE)\n"), None),
            (
                "recipe-variable",
                format!("{base}test-all:\n\tcd $(SVC)/client && flutter test\n"),
                None,
            ),
            (
                "include",
                format!("{base}-include saas.mk\ntest-all:\n\techo ok\n"),
                Some(("saas.mk", "test-all: svc-gate\n")),
            ),
            (
                "semicolon",
                format!("{base}test-all: ; cd $(SVC) && cargo test\n"),
                None,
            ),
        ] {
            let dir =
                std::env::temp_dir().join(format!("xtask-edition-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("temp dir");
            std::fs::write(dir.join("Makefile"), makefile).expect("Makefile");
            if let Some((f, t)) = extra {
                std::fs::write(dir.join(f), t).expect("include");
            }
            let mut e = clean();
            e.make_db = Some(crate::workspace::make_db(&dir));
            let err = refused(e);
            assert!(err.contains("make test-all -> "), "{name}: {err}");
            assert!(err.contains("`cd assistant"), "{name}: {err}");
            assert!(err.contains("make release -> "), "{name}: {err}");
            assert!(!dir.join("EXECUTED").exists(), "{name}: a recipe ran");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn the_members_and_the_names_are_read_from_the_manifests() {
        use crate::workspace::{package_name, workspace_members};
        let manifest = "[workspace]\nresolver = \"3\"\nmembers = [\n    # the domain\n    \
                        \"engine/crates/domain\",\n    \"xtask\",\n]\n\n[workspace.package]\nname = \"no\"\n";
        assert_eq!(
            workspace_members(manifest),
            ["engine/crates/domain", "xtask"]
        );
        assert_eq!(
            package_name("[package]\nname = \"assistant-domain\"\n").as_deref(),
            Some("assistant-domain")
        );
        assert_eq!(package_name("[workspace]\nname = \"x\"\n"), None);
    }

    #[test]
    fn literals_and_paths_are_read() {
        assert_eq!(literals(r##"a("x\"y", r#"z"w"#)"##), ["x\"y", "z\"w"]);
        assert_eq!(
            normalize("backend/crates/a/../b/./c").as_deref(),
            Some("backend/crates/b/c")
        );
        assert_eq!(normalize("a/../.."), None);
    }
}
