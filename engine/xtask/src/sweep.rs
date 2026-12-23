//! `cargo xtask sweep` removes the stale artifacts of a target directory (in the spirit of
//! cargo-sweep, without a new tool). Every rebuild with other features, flags or sources leaves the
//! old `deps/lib<crate>-<hash>.rlib`, test executables, `build/<crate>-<hash>/` and
//! `.fingerprint/<crate>-<hash>/` behind, so the target directory of an agent grows from 6 to 20
//! GB.
//!
//! The keep set is what the current builds use: the artifact hashes in the JSON messages of
//! `cargo … --message-format=json` (cargo reports the fresh units too, so a no-op build lists
//! everything). In a profile directory that the messages name, an entry of `deps/`, `build/`,
//! `.fingerprint/` or `examples/` is removed when its name carries a `-<16 hex>` hash that no
//! message has. (The prepared test databases in `<target>/tmp/golden-cache/` keep their own two
//! newest source versions.) Names without a hash (uplifted binaries, `.cargo-lock`) stay. Removing
//! too much only costs a rebuild, never a wrong result.
//!
//! ```text
//! cargo test --workspace --no-run --message-format=json > keep-test.json
//! cargo build -p edition-community --bin ledgerd --message-format=json > keep-ledgerd.json
//! cargo xtask sweep [--dry-run] keep-test.json keep-ledgerd.json
//! ```
//!
//! `tools/agents/sweep-target.sh` produces the messages of the usual builds and runs this command.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

/// The subdirectories of a profile directory whose entries carry a unit hash.
const HASHED_DIRS: &[&str] = &["deps", "build", ".fingerprint", "examples"];

/// What the messages keep.
#[derive(Debug, Default)]
struct Keep {
    hashes: BTreeSet<String>,
    /// Profile directories (`<target>/debug`, `<target>/<triple>/debug`) the messages name.
    profiles: BTreeSet<PathBuf>,
}

pub fn run(args: &[String]) -> Result<ExitCode, String> {
    let mut dry = false;
    let mut files = Vec::new();
    for a in args {
        if a == "--dry-run" {
            dry = true;
        } else if a.starts_with('-') {
            return Err(format!("sweep: unknown flag `{a}`"));
        } else {
            files.push(PathBuf::from(a));
        }
    }
    if files.is_empty() {
        return Err(
            "sweep: give the JSON messages of the builds to keep (cargo … --message-format=json)"
                .into(),
        );
    }
    let mut keep = Keep::default();
    for f in &files {
        let text = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        collect(&text, &mut keep);
    }
    if keep.hashes.is_empty() || keep.profiles.is_empty() {
        return Err("sweep: the messages name no artifact; nothing is removed".into());
    }
    let mut removed = 0u64;
    let mut bytes = 0u64;
    for profile in &keep.profiles {
        for dir in HASHED_DIRS.iter().map(|sub| profile.join(sub)) {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let Some(hash) = unit_hash(&name) else {
                    continue;
                };
                if keep.hashes.contains(hash) {
                    continue;
                }
                let path = e.path();
                let size = size_of(&path);
                if !dry {
                    let res = if path.is_dir() {
                        std::fs::remove_dir_all(&path)
                    } else {
                        std::fs::remove_file(&path)
                    };
                    if let Err(err) = res {
                        eprintln!("sweep: {}: {err}", path.display());
                        continue;
                    }
                }
                removed += 1;
                bytes += size;
            }
        }
    }
    let verb = if dry { "would remove" } else { "removed" };
    println!(
        "sweep: {verb} {removed} stale entries, {} MB ({} units kept in {} profile dirs)",
        bytes / 1_000_000,
        keep.hashes.len(),
        keep.profiles.len()
    );
    Ok(ExitCode::SUCCESS)
}

/// Collects the hashes and profile directories of one file of cargo JSON messages (one object a
/// line; other lines, such as the output of a test, are skipped).
fn collect(text: &str, keep: &mut Keep) {
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let mut paths: Vec<&str> = Vec::new();
        match v["reason"].as_str() {
            Some("compiler-artifact") => {
                paths.extend(
                    v["filenames"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str),
                );
                paths.extend(v["executable"].as_str());
            }
            Some("build-script-executed") => paths.extend(v["out_dir"].as_str()),
            _ => {}
        }
        for p in paths {
            keep_path(Path::new(p), keep);
        }
    }
}

/// Keeps the hash of an artifact path and records its profile directory: the parent of the
/// `deps`/`build`/`examples` directory on the path.
fn keep_path(path: &Path, keep: &mut Keep) {
    for anc in path.ancestors() {
        let Some(name) = anc.file_name().map(|n| n.to_string_lossy()) else {
            break;
        };
        if let Some(h) = unit_hash(&name) {
            keep.hashes.insert(h.to_string());
        }
        if HASHED_DIRS.contains(&name.as_ref())
            && let Some(profile) = anc.parent()
        {
            keep.profiles.insert(profile.to_path_buf());
            break;
        }
    }
}

/// The unit hash of an entry name: `libserde_json-09776787bf5c837b.rlib`,
/// `engine-3f2a…` (a test executable), `serde-1a2b…` (a build or fingerprint directory) →
/// the 16 hex digits; `None` for names without one.
fn unit_hash(name: &str) -> Option<&str> {
    let stem = name.split('.').next().unwrap_or(name);
    let (_, hash) = stem.rsplit_once('-')?;
    (hash.len() == 16
        && hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
    .then_some(hash)
}

fn size_of(path: &Path) -> u64 {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| size_of(&e.path()))
            .sum(),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_of_entry_names() {
        assert_eq!(
            unit_hash("libserde_json-09776787bf5c837b.rlib"),
            Some("09776787bf5c837b")
        );
        assert_eq!(
            unit_hash("liblibsqlite3_sys-0123456789abcdef.rmeta"),
            Some("0123456789abcdef")
        );
        assert_eq!(
            unit_hash("libsqlite3_sys-0123456789abcdef.d"),
            Some("0123456789abcdef")
        );
        assert_eq!(
            unit_hash("engine-0123456789abcdef"),
            Some("0123456789abcdef")
        );
        assert_eq!(
            unit_hash("engine-0123456789abcdef.long-type-123.txt"),
            Some("0123456789abcdef")
        );
        assert_eq!(unit_hash("ledgerd"), None);
        assert_eq!(unit_hash("mod-vat"), None);
        assert_eq!(unit_hash("rmeta5Xyz"), None);
        assert_eq!(unit_hash("x-0123456789ABCDEF"), None);
    }

    #[test]
    fn messages_give_hashes_and_profiles() {
        let msgs = r#"
{"reason":"compiler-artifact","filenames":["/t/debug/deps/libserde-1111111111111111.rlib","/t/debug/deps/libserde-1111111111111111.rmeta"],"executable":null,"fresh":true}
{"reason":"compiler-artifact","filenames":["/t/debug/build/serde-2222222222222222/build-script-build"],"executable":null}
{"reason":"build-script-executed","out_dir":"/t/debug/build/serde-3333333333333333/out"}
{"reason":"compiler-artifact","filenames":["/t/debug/deps/engine-4444444444444444"],"executable":"/t/debug/deps/engine-4444444444444444"}
running 3 tests
{"reason":"build-finished","success":true}
"#;
        let mut keep = Keep::default();
        collect(msgs, &mut keep);
        let hashes: Vec<&str> = keep.hashes.iter().map(String::as_str).collect();
        assert_eq!(
            hashes,
            [
                "1111111111111111",
                "2222222222222222",
                "3333333333333333",
                "4444444444444444"
            ]
        );
        assert_eq!(
            keep.profiles.iter().collect::<Vec<_>>(),
            [&PathBuf::from("/t/debug")]
        );
    }

    #[test]
    fn stale_entries_are_removed_and_kept_ones_stay() {
        let root = std::env::temp_dir().join(format!("xtask-sweep-{}", std::process::id()));
        let profile = root.join("debug");
        for d in HASHED_DIRS {
            std::fs::create_dir_all(profile.join(d)).unwrap();
        }
        let touch = |p: &str| std::fs::write(profile.join(p), b"x").unwrap();
        touch("deps/libserde-1111111111111111.rlib");
        touch("deps/libserde-9999999999999999.rlib");
        touch("deps/engine-8888888888888888");
        touch("deps/engine-8888888888888888.d");
        touch("ledgerd");
        std::fs::create_dir_all(profile.join(".fingerprint/serde-1111111111111111")).unwrap();
        std::fs::create_dir_all(profile.join(".fingerprint/serde-9999999999999999")).unwrap();
        let msgs = root.join("keep.json");
        std::fs::write(
            &msgs,
            format!(
                "{{\"reason\":\"compiler-artifact\",\"filenames\":[\"{}\"]}}\n",
                profile
                    .join("deps/libserde-1111111111111111.rlib")
                    .display()
            ),
        )
        .unwrap();
        run(&[msgs.display().to_string()]).unwrap();
        let left = |p: &str| profile.join(p).exists();
        assert!(left("deps/libserde-1111111111111111.rlib"));
        assert!(left(".fingerprint/serde-1111111111111111"));
        assert!(left("ledgerd"));
        assert!(!left("deps/libserde-9999999999999999.rlib"));
        assert!(!left("deps/engine-8888888888888888"));
        assert!(!left("deps/engine-8888888888888888.d"));
        assert!(!left(".fingerprint/serde-9999999999999999"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
