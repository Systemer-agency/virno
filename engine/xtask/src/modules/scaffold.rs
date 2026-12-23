//! `cargo xtask modules new <code> [--tier ledger|extension] [--name <назва>]` creates a new module
//! folder as a copy of the template of its tier (`modules/template` for a ledger module,
//! `modules/sample` for an extension), with the code and the name of the template replaced by those
//! of the module ([`rewrite`]). The crate is made a member of the workspace and, for a ledger
//! module, a module of every edition whose folders hold it (`cargo xtask modules sync`).
//!
//! **The code of the template in every form.** The word `template` (`sample`) becomes the code
//! wherever it stands on its own, not inside a longer word (so `templates` stays): `template`,
//! `template.item`, `mod_template`, `mod-template` → `custody`, `custody.item`, `mod_custody`,
//! `mod-custody`. Before a capital letter it becomes the code in camel case (`sampleModule` →
//! `costPlanModule`). The same word with a capital letter before a capital letter becomes the code
//! in Pascal case (`TemplateItem` → `CustodyItem`), and in capitals before `_` it becomes the code
//! in capitals (`TEMPLATE_ITEM` → `CUSTODY_ITEM`). The names of files and folders are rewritten the
//! same way. The line `example = true` of the manifest and the comment right above it are left out;
//! the `order` of a ledger module is the first free one after that of the template, and the number
//! prefix of its document is made from it (`М226-`): one prefix names one kind of documents.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use super::manifest::{self, Tier, is_code};
use super::{MANIFEST, MODULES_DIR, load, shown, write_editions};

/// The template folder in `modules/` for a tier.
pub fn template_of(tier: Tier) -> &'static str {
    match tier {
        Tier::Ledger => "template",
        Tier::Extension => "sample",
    }
}

/// What the copy leaves out: the build folders of a client package and its version lock.
const SKIP: &[&str] = &["target", "build", ".dart_tool", "pubspec.lock"];

/// `cost_plan` → `CostPlan`.
pub fn pascal(code: &str) -> String {
    code.split('_')
        .map(|part| {
            let mut chars = part.chars();
            chars
                .next()
                .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
                .unwrap_or_default()
        })
        .collect()
}

/// `cost_plan` → `costPlan`.
pub fn camel(code: &str) -> String {
    let p = pascal(code);
    let mut chars = p.chars();
    chars
        .next()
        .map(|c| c.to_ascii_lowercase().to_string() + chars.as_str())
        .unwrap_or_default()
}

/// `text` with every form of the code `from` replaced by the matching form of `to` (see the module
/// comment).
pub fn replace_code(text: &str, from: &str, to: &str) -> String {
    let forms = [
        (from.to_string(), Form::Lower),
        (pascal(from), Form::Pascal),
        (from.to_ascii_uppercase(), Form::Upper),
    ];
    let mut out = String::with_capacity(text.len());
    let mut prev: Option<char> = None;
    let mut rest = text;
    'scan: while let Some(c) = rest.chars().next() {
        if !prev.is_some_and(|p| p.is_ascii_alphanumeric()) {
            for (word, form) in &forms {
                let Some(after) = rest.strip_prefix(word.as_str()) else {
                    continue;
                };
                let next = after.chars().next();
                let replacement = match form {
                    Form::Lower if next.is_some_and(|n| n.is_ascii_uppercase()) => camel(to),
                    Form::Lower
                        if next.is_some_and(|n| n.is_ascii_lowercase() || n.is_ascii_digit()) =>
                    {
                        continue;
                    }
                    Form::Lower => to.to_string(),
                    Form::Pascal if next.is_some_and(|n| n.is_ascii_uppercase()) => pascal(to),
                    Form::Upper if next == Some('_') => to.to_ascii_uppercase(),
                    Form::Pascal | Form::Upper => continue,
                };
                out.push_str(&replacement);
                prev = word.chars().next_back();
                rest = after;
                continue 'scan;
            }
        }
        out.push(c);
        prev = Some(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

#[derive(Clone, Copy)]
enum Form {
    Lower,
    Pascal,
    Upper,
}

/// The text of a file of the template `(from, from_name)` for the module `(to, to_name)`.
pub fn rewrite(text: &str, from: &str, from_name: &str, to: &str, to_name: &str) -> String {
    let mut kept: Vec<&str> = Vec::new();
    for line in text.lines() {
        if line.trim() == "example = true" {
            while kept.last().is_some_and(|l| l.trim_start().starts_with('#')) {
                kept.pop();
            }
            continue;
        }
        kept.push(line);
    }
    let mut text = kept.join("\n");
    if !kept.is_empty() {
        text.push('\n');
    }
    // The name in a Dart string between single quotes too.
    let text = text.replace(from_name, to_name).replace(
        &from_name.replace('\'', "\\'"),
        &to_name.replace('\'', "\\'"),
    );
    replace_code(&text, from, to)
}

/// Copies the folder `from` to `to`, passing every file through [`rewrite`] and every name through
/// [`replace_code`]; returns the files written.
fn copy(from: &Path, to: &Path, names: &Names) -> Result<Vec<PathBuf>, String> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(from)
        .map_err(|e| format!("{}: {e}", from.display()))?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<_, _>>()
        .map_err(|e| format!("{}: {e}", from.display()))?;
    entries.sort();
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let mut written = Vec::new();
    for path in entries {
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if SKIP.contains(&file_name.as_str()) {
            continue;
        }
        let target = to.join(replace_code(&file_name, names.from, names.to));
        if path.is_dir() {
            written.extend(copy(&path, &target, names)?);
            continue;
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("{}: {e} (a template holds text files only)", path.display()))?;
        let text = rewrite(&text, names.from, names.from_name, names.to, names.to_name);
        std::fs::write(&target, text).map_err(|e| format!("{}: {e}", target.display()))?;
        written.push(target);
    }
    Ok(written)
}

/// The template and the module of a copy.
struct Names<'a> {
    from: &'a str,
    from_name: &'a str,
    to: &'a str,
    to_name: &'a str,
}

/// `text` with the line `line` added right after the first line that starts with `after`
/// (trimmed); an error without one.
pub fn add_after(text: &str, after: &str, line: &str) -> Result<String, String> {
    let mut out = Vec::new();
    let mut found = false;
    for l in text.lines() {
        out.push(l.to_string());
        if !found && l.trim_start().starts_with(after) {
            found = true;
            let indent = &l[..l.len() - l.trim_start().len()];
            out.push(format!("{indent}{line}"));
        }
    }
    if !found {
        return Err(format!("no line `{after}…`: the new line goes after it"));
    }
    let mut text = out.join("\n");
    text.push('\n');
    Ok(text)
}

/// The workspace manifest with the module `code`, made from the template `template`, added: its
/// member goes after the member of the template and, for a ledger module, its
/// `[workspace.dependencies]` entry after that of the template.
pub fn with_module(text: &str, template: &str, code: &str, tier: Tier) -> Result<String, String> {
    let member = |c: &str| format!("\"{MODULES_DIR}/{c}/{}\",", manifest::BACKEND);
    let text = add_after(text, &member(template), &member(code))?;
    match tier {
        Tier::Ledger => add_after(
            &text,
            &format!("mod-{template} = "),
            &format!(
                "mod-{code} = {{ path = \"{MODULES_DIR}/{code}/{}\" }}",
                manifest::BACKEND
            ),
        ),
        Tier::Extension => Ok(text),
    }
}

/// The first `order` after the template's that no module has.
pub fn free_order(template: i64, taken: &BTreeSet<i64>) -> i64 {
    let mut order = template.saturating_add(1);
    while taken.contains(&order) {
        order = order.saturating_add(1);
    }
    order
}

/// The text of a manifest with the line `order = …` of the template replaced.
pub fn with_order(text: &str, order: i64) -> String {
    text.lines()
        .map(|l| {
            if l.starts_with("order = ") {
                format!("order = {order}\n")
            } else {
                format!("{l}\n")
            }
        })
        .collect()
}

/// The text of a source file with the template document's number prefix (`.number_prefix("…")`)
/// replaced by the module's own, based on its `order`.
pub fn with_number_prefix(text: &str, order: i64) -> String {
    const CALL: &str = ".number_prefix(\"";
    let Some((before, rest)) = text.split_once(CALL) else {
        return text.to_string();
    };
    let Some((_, after)) = rest.split_once('"') else {
        return text.to_string();
    };
    format!("{before}{CALL}М{order}-\"{after}")
}

/// Rewrites the file with `f`.
fn edit(path: &Path, f: impl FnOnce(&str) -> String) -> Result<(), String> {
    let error = |e: std::io::Error| format!("{}: {e}", path.display());
    let text = std::fs::read_to_string(path).map_err(error)?;
    let new = f(&text);
    if new == text {
        return Ok(());
    }
    std::fs::write(path, new).map_err(error)
}

/// Adds the new member to `Cargo.lock` (a full `cargo metadata` resolves the workspace and keeps
/// every locked version), so the checks that build `--locked` accept the module immediately.
fn lock(root: &Path) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let out = std::process::Command::new(cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--offline",
            "--manifest-path",
        ])
        .arg(root.join("Cargo.toml"))
        .output()
        .map_err(|e| format!("cannot run cargo metadata: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "cargo metadata: {}",
            String::from_utf8_lossy(&out.stderr)
        ))
    }
}

/// `modules new <code> [--tier ledger|extension] [--name <назва>]`.
pub fn run(root: &Path, args: &[String]) -> Result<ExitCode, String> {
    const USAGE: &str =
        "new: `cargo xtask modules new <код> [--tier ledger|extension] [--name <назва>]`";
    let Some((code, mut rest)) = args.split_first() else {
        return Err(USAGE.to_string());
    };
    let mut tier = Tier::Extension;
    let mut name = format!("Модуль «{code}»");
    while let [flag, value, more @ ..] = rest {
        match flag.as_str() {
            "--tier" => tier = Tier::parse(value).ok_or(USAGE)?,
            "--name" if !value.trim().is_empty() => name = value.trim().to_string(),
            _ => return Err(USAGE.to_string()),
        }
        rest = more;
    }
    if !rest.is_empty() {
        return Err(USAGE.to_string());
    }
    if !is_code(code) {
        return Err(format!(
            "new: `{code}` is not a code of a module: snake_case in Latin letters (cost_plan), at \
             most 32 characters"
        ));
    }
    let modules = root.join(MODULES_DIR);
    let template = template_of(tier);
    let from = modules.join(template);
    let target = modules.join(code);
    if target.exists() {
        return Err(format!("new: {} is there already", shown(&target, root)));
    }
    let tree = load(root)?;
    if tree.module(code).is_some() {
        return Err(format!("new: there is a module `{code}` already"));
    }
    let (_, t) = tree
        .module(template)
        .ok_or_else(|| format!("new: no template {}", shown(&from.join(MANIFEST), root)))?;
    let taken: BTreeSet<i64> = tree
        .modules
        .iter()
        .filter_map(|m| m.manifest.as_ref().ok()?.order)
        .collect();
    let workspace_path = root.join("Cargo.toml");
    let workspace = std::fs::read_to_string(&workspace_path)
        .map_err(|e| format!("{}: {e}", workspace_path.display()))?;
    let updated = with_module(&workspace, template, code, tier)?;
    let names = Names {
        from: template,
        from_name: &t.name,
        to: code,
        to_name: &name,
    };
    let written = copy(&from, &target, &names)?;
    if let Some(order) = t.order {
        let order = free_order(order, &taken);
        edit(&target.join(MANIFEST), |t| with_order(t, order))?;
        for path in written
            .iter()
            .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        {
            edit(path, |t| with_number_prefix(t, order))?;
        }
    }
    std::fs::write(&workspace_path, updated)
        .map_err(|e| format!("{}: {e}", workspace_path.display()))?;
    println!(
        "created {} ({} files, from {}), a member of the workspace",
        shown(&target, root),
        written.len(),
        shown(&from, root)
    );
    if tier == Tier::Ledger {
        write_editions(&load(root)?, false)?;
    }
    // After the editions: the new dependency of an edition is in the lock too.
    lock(root)?;
    println!("next:");
    println!(
        "  cargo xtask modules check {code}   # its manifest and the dependencies of its crate"
    );
    println!("  make module-check M={code}           # its build and tests alone");
    match tier {
        Tier::Ledger => {
            println!(
                "  its place in the editions: `order` of {MODULES_DIR}/{code}/{MANIFEST}, then \
                 cargo xtask modules sync"
            );
            println!(
                "  its account: {MODULES_DIR}/{code}/backend/src/model/accounts.rs still names that \
                 of the template, and one account is kept by one module of a build"
            );
        }
        Tier::Extension => println!(
            "  an extension is in no edition: a build adds it with \
             server::Composition::with_extension_module"
        ),
    }
    Ok(ExitCode::SUCCESS)
}
