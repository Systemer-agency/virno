//! Build information of `ledgerd` and change tracking of the embedded files.
//!
//! * `OBLIK_BUILD`: the environment variable, if set (the mark the release script `build.sh` gives;
//!   the official build of Community from an export of `ce/` has no git and names its public commit
//!   and tree, with the release script `build-ce.sh`), otherwise `git describe --always --dirty` of
//!   the repository, `nogit` outside git. The script watches what `git describe` reads
//!   ([`watch_git`]): `HEAD` of the working tree, the ref of the current branch, the tags and
//!   `packed-refs`, so a new commit, a checkout or a new tag rebuilds the version string without
//!   `touch build.rs`. In a git worktree `.git` is a file (`gitdir: …`), and `git rev-parse` gives
//!   the directory of the worktree (its `HEAD`) and the common directory (refs, tags,
//!   `packed-refs`). Outside git (a source archive) nothing is watched. `--dirty` alone is not
//!   followed: watching the index would rebuild the server on every `git add`.
//! * `OBLIK_BUILD_DATE`: `YYYY-MM-DD` (UTC) from `SOURCE_DATE_EPOCH` if set (reproducible builds),
//!   otherwise the date of the build.
//! * `OBLIK_WEB_DIR`: the Flutter web build that `web.rs` embeds (rust-embed reads the variable
//!   while expanding its derive). Taken from the environment of the build if set (the release
//!   script builds the client into its own staging directory, so an ordinary `flutter build web` in
//!   `engine/app/build/web` cannot end up in a release), otherwise `engine/app/build/web`.
//! * `OBLIK_WEB_EMBED_DIR`: what `web.rs` embeds. In a release build it is `$OUT_DIR/web-embed`,
//!   the web build with compressed copies in place of the files they stand for ([`web_embed`];
//!   `OBLIK_WEB_EMBED_RAW=1` keeps the web build as it is); in a debug build it is the web build
//!   itself.
//! * Release builds embed the web build and `engine/docs/help` (rust-embed, `src/help/mod.rs`); the
//!   build script watches them, so a new client build or a new help page rebuilds the server. Debug
//!   builds read both directories from disk and need no rebuild. The book of accounting rules is
//!   not part of the open build (the module of the explanations of Enterprise embeds it).
//! * The settings of an official build, compiled in with `option_env!` and watched here: the
//!   backend of the problem reports `OBLIK_BUG_RELAY_URL` (`src/bug_report/relay.rs`), the address
//!   for a report saved to a file `OBLIK_BUG_EMAIL`, the page of releases `OBLIK_RELEASES_URL` and
//!   of issues `OBLIK_ISSUES_URL` (`src/lib.rs`). No token is ever compiled in. The open build sets
//!   none of them: it has no reports of its own and no page of releases, and sends the user to the
//!   public page of issues (the release script `build.sh` sets them for the official builds).
//! * `$OUT_DIR/api_examples.rs`: the table `(method, file)` of `engine/docs/api/examples/*.json`,
//!   the examples of the methods, taken from runs of accounting scenarios; `src/api.rs` registers
//!   them for the OpenRPC document. Watched in every profile.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into());
    // The root of the program (`ce/` in the monorepo, the root of its own repository). Git finds
    // the repository from any folder of the tree.
    let root = Path::new(&manifest).join("../../..");
    println!("cargo:rerun-if-env-changed=OBLIK_BUILD");
    let given = std::env::var("OBLIK_BUILD")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let build = given.clone().unwrap_or_else(|| {
        Command::new("git")
            .args(["describe", "--always", "--dirty"])
            .current_dir(&root)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "nogit".into())
    });
    println!("cargo:rustc-env=OBLIK_BUILD={build}");
    // A given mark does not follow the commits, so there is nothing in git to watch.
    if given.is_none() {
        watch_git(&root);
    }
    let secs = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|d| i64::try_from(d.as_secs()).ok())
                // If the clock is before 1970, the build date is 1970-01-01.
                .unwrap_or(0)
        });
    println!("cargo:rustc-env=OBLIK_BUILD_DATE={}", civil_date(secs));
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-env-changed=OBLIK_WEB_DIR");
    // The settings of an official build, compiled in with `option_env!`: the backend of the problem
    // reports and its address for files, and the pages of releases and of issues; for a build for
    // download, also the source of new versions and the consent of the first start (`update_check`,
    // `consent`).
    for var in [
        "OBLIK_UPDATE_URL",
        "OBLIK_CONSENT",
        "OBLIK_BUG_RELAY_URL",
        "OBLIK_BUG_EMAIL",
        "OBLIK_RELEASES_URL",
        "OBLIK_ISSUES_URL",
    ] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src");
    let web_dir = std::env::var_os("OBLIK_WEB_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("engine/app/build/web"));
    // rust-embed resolves a relative folder against this crate, so the path is made absolute.
    let web_dir = if web_dir.is_absolute() {
        web_dir
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&web_dir))
            .unwrap_or(web_dir)
    };
    println!("cargo:rustc-env=OBLIK_WEB_DIR={}", web_dir.display());
    println!("cargo:rerun-if-env-changed=OBLIK_WEB_EMBED_RAW");
    println!("cargo:rerun-if-env-changed=OBLIK_WEB_COMPRESS");
    let release = std::env::var("PROFILE").as_deref() == Ok("release");
    // What rust-embed embeds: in a release build the compressed copies instead of the files that
    // have a fresh `.gz` (`web_embed`); a debug build reads the web build itself from disk.
    let embed_dir = if release && std::env::var_os("OBLIK_WEB_EMBED_RAW").is_none() {
        let out = std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into());
        let dir = Path::new(&out).join("web-embed");
        // The compressed copies this binary carries (`OBLIK_WEB_COMPRESS`, chosen by the build
        // target: the release script `build.sh`, the release documentation «Compressed copies»). If
        // the variable is unset, the binary carries every copy there is.
        let codings: Vec<String> = match std::env::var("OBLIK_WEB_COMPRESS") {
            Ok(list) => list
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            Err(_) => vec!["br".into(), "gz".into()],
        };
        let (files, bytes) = web_embed(&web_dir, &dir, &codings);
        // Writes to the build log what this binary carries (a stand shows the same in
        // `ledgerd --version`).
        if files > 0 {
            println!(
                "cargo:warning=веб-клієнт: {} — копії {}, {files} файлів, {}.{} МБ вбудовано",
                web_dir.display(),
                if codings.is_empty() {
                    "немає".to_string()
                } else {
                    codings.join(",")
                },
                bytes / 1_000_000,
                bytes / 100_000 % 10
            );
        }
        dir
    } else {
        web_dir.clone()
    };
    println!(
        "cargo:rustc-env=OBLIK_WEB_EMBED_DIR={}",
        embed_dir.display()
    );
    // The examples live in ce/ (engine/docs/api/examples), so a build of the export of ce/ alone
    // embeds them too. The path is therefore taken from this crate, not from the root of the
    // repository.
    api_examples(&Path::new(&manifest).join("../../docs/api/examples"));
    if release {
        for path in [web_dir, root.join("engine/docs/help")] {
            // A missing directory is watched through its parent, so creating it later rebuilds.
            let watched = if path.exists() {
                path
            } else {
                path.parent().map(Path::to_path_buf).unwrap_or(path)
            };
            println!("cargo:rerun-if-changed={}", watched.display());
        }
    }
}

/// How much older than its file a compressed copy may be (`COPY_SLACK_SECS` of `src/web.rs`).
const COPY_SLACK_SECS: u64 = 2;

/// The modification time of `path` in seconds; `None` if unknown.
fn mtime_secs(path: &Path) -> Option<u64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

/// Builds the folder rust-embed embeds in a release build: the web build `src` without any file
/// that has a fresh compressed copy `<file>.gz` (not older than the file by more than
/// [`COPY_SLACK_SECS`]). The `.gz` and `.br` copies stand in for the file, and the server unpacks
/// the `.gz` once for a client that accepts no compression (`src/web.rs`). A stale copy is left out
/// and its file stays. Only the copies of `codings` are embedded (`OBLIK_WEB_COMPRESS`: `gz` for
/// the archives for a tester's computer, `br,gz` for the image of the server of a network; see the
/// release documentation); without `gz` among them every file stays. It uses hard links where the
/// file system allows them, copies otherwise. `OBLIK_WEB_EMBED_RAW=1` embeds `src` as it is.
fn web_embed(src: &Path, dst: &Path, codings: &[String]) -> (usize, u64) {
    let carries = |ext: &str| codings.iter().any(|c| c == ext);
    let mut embedded = (0usize, 0u64);
    #[expect(
        clippy::expect_used,
        reason = "a build script fails by panicking: cargo stops the build with the message"
    )]
    {
        if dst.exists() {
            std::fs::remove_dir_all(dst).expect("clear the folder of the embedded web client");
        }
        std::fs::create_dir_all(dst).expect("create the folder of the embedded web client");
        let mut files = Vec::new();
        list_files(src, Path::new(""), &mut files);
        let fresh = |file: &Path, copy: &Path| match (mtime_secs(copy), mtime_secs(file)) {
            (Some(c), Some(f)) => c.saturating_add(COPY_SLACK_SECS) >= f,
            (None, _) | (_, None) => false,
        };
        for rel in &files {
            let name = rel.to_string_lossy();
            let from = src.join(rel);
            let copy = [("gz", ".gz"), ("br", ".br")]
                .into_iter()
                .find_map(|(ext, suffix)| name.strip_suffix(suffix).map(|of| (ext, of)));
            let keep = if let Some((ext, of)) = copy {
                // A compressed copy is kept only if this binary carries its coding, the file exists
                // and the copy is fresh.
                let file = src.join(of);
                carries(ext) && file.is_file() && fresh(&file, &from)
            } else {
                // A file stays unless its `.gz` stands in for it.
                let gz = src.join(format!("{name}.gz"));
                !(carries("gz") && gz.is_file() && fresh(&from, &gz))
            };
            if !keep {
                continue;
            }
            let to = dst.join(rel);
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).expect("create a folder of the web client");
            }
            if std::fs::hard_link(&from, &to).is_err() {
                std::fs::copy(&from, &to).expect("copy a file of the web client");
            }
            embedded.0 += 1;
            embedded.1 += std::fs::metadata(&to)
                .expect("the file just embedded")
                .len();
        }
    }
    embedded
}

/// The files under `dir/rel`, relative to `dir`.
fn list_files(dir: &Path, rel: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir.join(rel)) else {
        return;
    };
    for e in entries.flatten() {
        let path = rel.join(e.file_name());
        match e.file_type() {
            Ok(t) if t.is_dir() => list_files(dir, &path, out),
            Ok(t) if t.is_file() => out.push(path),
            Ok(_) | Err(_) => {}
        }
    }
}

/// Prints `cargo:rerun-if-changed` for what `git describe` of `root` depends on: `HEAD` of the
/// working tree, the loose ref of the current branch, and `refs/tags` and `packed-refs` of the
/// common directory. Only existing paths are printed, because cargo reruns a script on every build
/// while a watched path is missing. It prints nothing outside git or without the `git` command.
fn watch_git(root: &Path) {
    let git = |args: &[&str]| -> Option<String> {
        Command::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    // `--path-format=absolute` needs git 2.31; a relative answer is relative to `root`
    let dir = |arg: &str| git(&["rev-parse", arg]).map(|d| root.join(d));
    let (Some(git_dir), Some(common)) = (dir("--git-dir"), dir("--git-common-dir")) else {
        return;
    };
    let mut watched = vec![git_dir.join("HEAD"), common.join("packed-refs")];
    // A commit moves the ref of the branch (`refs/heads/work/x`), not `HEAD`; a detached `HEAD` has
    // no branch ref.
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watched.push(common.join(branch));
    }
    // A directory is scanned whole: a new tag file changes it.
    watched.push(common.join("refs/tags"));
    for path in watched.into_iter().filter(|p| p.exists()) {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

/// Writes `$OUT_DIR/api_examples.rs`: `EXAMPLES`, `(method, include_str!(file))` sorted by
/// method, for every `<method>.json` of `dir` (none when the directory does not exist).
fn api_examples(dir: &Path) {
    let watched = if dir.exists() {
        dir.to_path_buf()
    } else {
        dir.parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| dir.to_path_buf())
    };
    println!("cargo:rerun-if-changed={}", watched.display());
    let mut files: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    let method = name.strip_suffix(".json")?.to_string();
                    let path = e.path().canonicalize().unwrap_or_else(|_| e.path());
                    Some((method, path))
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut out = String::from(
        "/// `(method, file)` of `engine/docs/api/examples/*.json` (generated by `build.rs`).\n\
         pub const EXAMPLES: &[(&str, &str)] = &[\n",
    );
    for (method, path) in &files {
        out.push_str(&format!(
            "    ({method:?}, include_str!({:?})),\n",
            path.display().to_string()
        ));
    }
    out.push_str("];\n");
    let out_dir = std::env::var("OUT_DIR").unwrap_or_else(|_| ".".into());
    let target = Path::new(&out_dir).join("api_examples.rs");
    if std::fs::read_to_string(&target).ok().as_deref() != Some(out.as_str()) {
        #[expect(
            clippy::expect_used,
            reason = "a build script fails by panicking: cargo stops the build with the message"
        )]
        std::fs::write(&target, out).expect("write api_examples.rs");
    }
}

/// `YYYY-MM-DD` of a Unix time (days-from-civil inverse, H. Hinnant).
fn civil_date(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}
