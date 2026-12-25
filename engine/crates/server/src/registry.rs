//! A data directory's database registry as the server uses it: a snapshot of the catalog table
//! `pri_server_bases` (`crate::catalog`), read and changed in a single catalog transaction
//! (`crate::directory::CatalogDirectory::update`).
//!
//! `bases.json` from versions before the catalog is read once, when transferred into the catalog
//! (`crate::catalog::transfer`): [`read_legacy`]. Nothing writes it anymore.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Maximum database name length, in characters.
pub const MAX_NAME_CHARS: usize = 100;

/// One database in the registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseEntry {
    pub id: String,
    pub name: String,
    /// The database file relative to the data directory, with `/` (`bases/<id>/oblik.db`).
    pub file: String,
    /// The template the database was created (or last reset) from: `empty`, `demo_trade`, …;
    /// `unknown` for a database whose catalog entry was built from its file, which did not record
    /// one.
    pub template: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_year: Option<i32>,
    /// RFC 3339, UTC.
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_opened_at: Option<String>,
    #[serde(default)]
    pub app_version_created: String,
    /// The last migration applied to the database, when it was last opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<String>,
    /// For a high-volume demo database: how far its months are seeded (`infobase.demo.extend`
    /// continues an incomplete one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seeding: Option<crate::templates::Seeding>,
}

/// The registry: databases in registration order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registry {
    pub schema: u32,
    // The `current` field in registries from 0.12 and earlier (the database opened at startup) is
    // ignored on read: the server has no current database.
    #[serde(default)]
    pub bases: Vec<BaseEntry>,
}

impl Default for Registry {
    fn default() -> Self {
        Registry {
            schema: 1,
            bases: Vec::new(),
        }
    }
}

impl Registry {
    pub fn get(&self, id: &str) -> Option<&BaseEntry> {
        self.bases.iter().find(|b| b.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut BaseEntry> {
        self.bases.iter_mut().find(|b| b.id == id)
    }

    /// Whether another database (not `except`) already has this name, ignoring case and surrounding
    /// spaces.
    pub fn name_taken(&self, name: &str, except: Option<&str>) -> bool {
        let key = name_key(name);
        self.bases
            .iter()
            .any(|b| Some(b.id.as_str()) != except && name_key(&b.name) == key)
    }

    /// The first of `name`, `name (2)`, `name (3)`, … that no database has, so a database added to
    /// the catalog on its own (from `bases.json`, from its file, from a copy) never takes another's
    /// name.
    pub fn unique_name(&self, name: &str) -> String {
        let name = name.trim();
        let name = if name.is_empty() { "База" } else { name };
        if !self.name_taken(name, None) {
            return name.to_string();
        }
        (2_u32..)
            .map(|n| format!("{name} ({n})"))
            .find(|candidate| !self.name_taken(candidate, None))
            .unwrap_or_else(|| name.to_string())
    }

    /// A new, unused database id for `name`: the slug of the name the user typed plus four random
    /// digits, never based on the template, so any number of databases from one template (or with
    /// names that share a slug) get their own directories ([`Self::is_free`]).
    pub fn fresh_id(&self, layout: &crate::paths::Layout, name: &str) -> String {
        loop {
            let id = crate::slug::new_base_id(name);
            if self.is_free(layout, &id) {
                return id;
            }
        }
    }

    /// Whether a new database may have the id `id`: no database of the registry has it, and neither
    /// its directory nor its backups remain on disk. A deleted database keeps its backups, and they
    /// would become the backups of the new one.
    pub fn is_free(&self, layout: &crate::paths::Layout, id: &str) -> bool {
        self.get(id).is_none() && !layout.base_dir(id).exists() && !layout.backups_dir(id).exists()
    }

    pub fn remove(&mut self, id: &str) -> Option<BaseEntry> {
        let pos = self.bases.iter().position(|b| b.id == id)?;
        Some(self.bases.remove(pos))
    }
}

/// Reads `bases.json` from versions before the catalog: `None` if there is none; `Err` if it is not
/// a registry (the transfer sets it aside and builds the catalog from the database files).
pub fn read_legacy(path: &Path) -> std::io::Result<Option<Result<Registry, String>>> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(Some(
        serde_json::from_slice::<Registry>(&bytes).map_err(|e| e.to_string()),
    ))
}

/// The key for comparing names and confirming destructive operations: surrounding spaces trimmed,
/// inner runs of spaces collapsed, lower case (Unicode).
pub fn name_key(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// The current time as RFC 3339 in UTC, to the second.
pub fn now_rfc3339() -> String {
    crate::clock::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Layout;

    fn entry(id: &str, name: &str) -> BaseEntry {
        BaseEntry {
            id: id.into(),
            name: name.into(),
            file: Layout::base_file_relative(id),
            template: "empty".into(),
            template_year: None,
            created_at: now_rfc3339(),
            last_opened_at: None,
            app_version_created: "0.1.0".into(),
            schema_version: None,
            seeding: None,
        }
    }

    #[test]
    fn name_uniqueness() {
        let mut r = Registry::default();
        r.bases
            .push(entry("moia-testova-tov-0a1b", "Моя тестова ТОВ"));
        assert!(r.name_taken("  моя   ТЕСТОВА тов ", None));
        assert!(!r.name_taken("Моя тестова ТОВ", Some("moia-testova-tov-0a1b")));
        assert_eq!(r.unique_name("Інша"), "Інша");
        assert_eq!(r.unique_name("моя тестова тов"), "моя тестова тов (2)");
        r.bases.push(entry("b-0001", "Моя тестова ТОВ (2)"));
        assert_eq!(r.unique_name("Моя тестова ТОВ"), "Моя тестова ТОВ (3)");
        assert_eq!(r.unique_name("  "), "База");
    }

    #[test]
    fn a_legacy_registry_is_read_and_a_broken_one_told() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bases.json");
        assert!(read_legacy(&path).unwrap().is_none());
        let mut r = Registry::default();
        r.bases.push(entry("a-0001", "A"));
        // A registry of 0.12 with `current`: read, `current` ignored.
        let mut old = serde_json::to_value(&r).unwrap();
        old["current"] = serde_json::json!("a-0001");
        std::fs::write(&path, old.to_string()).unwrap();
        assert_eq!(read_legacy(&path).unwrap().unwrap().unwrap(), r);
        std::fs::write(&path, b"{not json").unwrap();
        assert!(read_legacy(&path).unwrap().unwrap().is_err());
    }

    #[test]
    fn removing_a_base() {
        let mut r = Registry::default();
        r.bases.push(entry("a-0001", "A"));
        assert!(r.remove("a-0001").is_some());
        assert!(r.remove("a-0001").is_none());
    }

    #[test]
    fn name_key_normalizes() {
        assert_eq!(name_key("  Моя   тестова ТОВ "), "моя тестова тов");
    }
}
