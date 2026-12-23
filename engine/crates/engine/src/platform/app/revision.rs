//! A build's revision: the SHA-256 of the canonical text of what makes a database current, namely
//! **the program build** (`App::server_build`: the server commit and its build date,
//! `server::BUILD`), the format epoch, the composition's modules with their tier, the migrations in
//! order (`id`, the SHA-256 of their SQL, `Touches`), the seeder keys (`name@revision`), the module
//! versions (`code@version`: the authors of rows, `ledger::writer::author`), the derived data
//! declarations (`name@version`), the generated schema (the DDL and guard triggers of every
//! declared table) and the version of the `ukey` algorithm. A single read of the database answers
//! whether it is current: the revision it stores equals the build's, and nothing else is read
//! (`App::is_current`).
//!
//! The build is part of it because derived data are the results of code as well as data: every
//! update of the program rebuilds every derived declaration. A declaration's version is a
//! development optimisation, not a guarantee. A database from another build is not current, so
//! opening it rebuilds everything (on the server as a queued job with progress, `server::upgrade`),
//! and verdicts are stamped with it (`platform::verdict::Build`).

use sha2::{Digest, Sha256};

use super::App;

/// The canonical text of `app`'s revision, one line per part.
pub(super) fn canonical(app: &App) -> String {
    let mut lines = vec![
        format!("build {}", app.server_build),
        format!("epoch {}", store::FORMAT_EPOCH),
    ];
    // The build's modules with their tier: a database opened by another composition is not current,
    // so opening it records this composition's modules (`sys_core_modules`). An over-ledger module
    // of `module-sdk` brings no migrations, seeders or tables.
    for m in &app.manifests {
        lines.push(format!(
            "module {} {}",
            m.code,
            crate::platform::modules_seen::tier_value(m.tier)
        ));
    }
    for m in &app.migrations {
        lines.push(format!(
            "migration {} {} {}",
            m.id,
            hex(&Sha256::digest(m.sql_text().as_bytes())),
            m.touches.canonical()
        ));
    }
    for s in &app.seeders {
        lines.push(format!("seeder {}", s.key));
    }
    // Every module's version: a newer version writes under its own row of
    // `sys_core_module_versions`, which opening the database writes (the authorship of a write).
    for m in &app.manifests {
        lines.push(format!("module {}@{}", m.code, App::version_of(m)));
    }
    for d in &app.derived {
        lines.push(format!(
            "derived {}@{}",
            d.derived.name(),
            d.derived.version
        ));
    }
    let mut schema = Sha256::new();
    // A name-only declaration (the guard of older versions, test tables) has no DDL: its schema is
    // the text of its migration, already counted above by id.
    for t in app.declared_tables().iter().filter(|t| t.has_columns()) {
        for ddl in t.ddl() {
            schema.update(ddl.as_bytes());
            schema.update(b"\n");
        }
        for trigger in t.triggers() {
            schema.update(trigger.sql.as_bytes());
            schema.update(b"\n");
        }
    }
    lines.push(format!("schema {}", hex(&schema.finalize())));
    lines.push(format!(
        "ukey {}",
        crate::platform::catalog::UK_SORT_KEY_VERSION
    ));
    lines.join("\n")
}

/// The SHA-256 of [`canonical`]: the revision of `app`.
pub(super) fn digest(app: &App) -> [u8; 32] {
    Sha256::digest(canonical(app).as_bytes()).into()
}

/// The first 64 bits of the revision digest ([`App::revision_key`]).
pub(super) fn key(d: &[u8; 32]) -> u64 {
    u64::from_be_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]])
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl App {
    /// The revision of this build; a database with an equal revision is current.
    pub fn revision(&self) -> &str {
        &self.revision
    }

    /// The first 64 bits of the revision, used as the code build in a verdict's stamp
    /// (`platform::verdict::Build`).
    pub fn revision_key(&self) -> u64 {
        self.revision_key
    }

    /// The release version of this build (the workspace `semver`): a database brought up to date by
    /// a newer release is rejected (`store::Error::NewerRelease`).
    pub fn release() -> &'static str {
        env!("CARGO_PKG_VERSION")
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::TestApp;

    /// The same registry and build give the same revision; every part of it is in the text.
    #[test]
    fn the_revision_is_the_registry() {
        let a = TestApp::new();
        let b = TestApp::new();
        assert_eq!(a.app.revision(), b.app.revision());
        assert_eq!(a.app.revision().len(), 64);
        let text = super::canonical(&a.app);
        for part in [
            "build ",
            "epoch 9",
            "module engine LEDGER",
            "migration engine_e9_001 ",
            "seeder engine.chart_of_accounts",
            "module engine@",
            "derived drv_core_gl_totals@",
            "schema ",
            "ukey 2",
        ] {
            assert!(text.contains(part), "{part} in\n{text}");
        }
    }
}
