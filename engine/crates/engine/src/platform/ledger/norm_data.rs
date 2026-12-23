//! The built-in versions of the legal norms («Самодостатній реліз»): the data files `norms/*.yaml`
//! of the crates that own the norms, compiled into the binary ([`norm_data!`](crate::norm_data))
//! and passed to the verb [`crate::ModuleBuilder::norm_data`]; their check by `build` ([`settle`]);
//! and the only seeder, `engine.norms_sync`, which brings a database's program layer up to them
//! ([`sync`]). The accountant's layer is neither read nor written here.
//!
//! A file is a map from the code of a declared norm to its versions:
//!
//! ```yaml
//! min_wage:
//!   - from: 2026-01-01
//!     value: "8647.00"
//!     act: "Закон № 4695-IX"
//!     actDate: 2025-12-03
//!     article: "ст. 8"
//!     redaction: 2026-01-01
//!     verifiedOn: 2026-11-13
//! ```
//!
//! `to`: «діє по», when the act itself limits the term; `status`: `ENACTED` (the default),
//! `PROPOSED` or `CLARIFICATION`; `note`: how the value was obtained, or the event its end is tied
//! to; `pending`: a known divergence from the norm, with the change of the area that is to correct
//! the version (a version carried over as it was, not a silent error; `cargo xtask release-ready`,
//! `norm-pending`, stops a release while one is left); `retroactive`: why the version starts before
//! the date of its act (the act applies from an earlier day, or the value for a period is published
//! after the period starts); `suspends`: the version is a temporary one over a permanent norm,
//! which is in force again after it ends (the act that suspended the norm for a term).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::Period;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::norms::{BasisKind, NormDef, NormKind, NormVersion, Origin, WithoutVersion};
use crate::ctx::WriteCtx;
use crate::error::Result;

/// A data file of the built-in versions of a module ([`norm_data!`](crate::norm_data)): its path
/// from the crates directory (for the messages of `build`) and its text, compiled in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NormData {
    /// `vat/backend/norms/vat.yaml`.
    pub file: &'static str,
    pub text: &'static str,
}

/// A data file with the crate's built-in norm versions, compiled into the binary:
/// `m.norm_data(engine::norm_data!("norms/vat.yaml"))`, with the path from the root of the crate.
/// `ledgerd` reads no norm file from disk.
#[macro_export]
macro_rules! norm_data {
    ($path:literal) => {
        $crate::norms::NormData {
            file: concat!(env!("CARGO_PKG_NAME"), "/", $path),
            text: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path)),
        }
    };
}

/// A built-in version as its data file gives it: the version (layer [`Origin::Builtin`]), the file,
/// the module and a known divergence (the accounting scenarios of its boundary are not stored in
/// the code: the knowledge base maps the norm code and the version start to them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuiltinVersion {
    pub version: NormVersion,
    pub file: &'static str,
    pub module: String,
    /// A known divergence from the norm and the change that corrects it.
    pub pending: Option<String>,
    /// Why the version starts before the date of its act (`from` < `actDate`): the act names an
    /// earlier day from which it applies (Закон № 2120-IX: from 24.02.2022), or the value for a
    /// period is published after the period starts. Without it such a start is an error in the card
    /// (`engine::norms::cover::card_problems`).
    pub retroactive: Option<String>,
    /// A temporary version over a permanent one («безстрокова під тимчасовою»): why the earlier
    /// version is in force again after this one ends. The act suspended the permanent norm for a
    /// term (a year's budget law). Without it, an earlier version that holds after a later one ends
    /// is an error in the card: an older value must not come back silently
    /// (`engine::norms::cover::card_problems`).
    pub suspends: Option<String>,
}

/// One version of a data file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FileVersion {
    from: NaiveDate,
    #[serde(default)]
    to: Option<NaiveDate>,
    value: String,
    #[serde(default)]
    status: BasisKind,
    #[serde(default)]
    act: String,
    #[serde(default)]
    act_date: Option<NaiveDate>,
    #[serde(default)]
    article: String,
    #[serde(default)]
    redaction: Option<NaiveDate>,
    #[serde(default)]
    note: String,
    #[serde(default)]
    verified_on: Option<NaiveDate>,
    #[serde(default)]
    pending: Option<String>,
    #[serde(default)]
    retroactive: Option<String>,
    #[serde(default)]
    suspends: Option<String>,
}

/// The versions of a data file in the order of the file, or the problem of its text.
pub fn parse(data: &NormData, module: &str) -> std::result::Result<Vec<BuiltinVersion>, String> {
    let map: serde_yaml::Mapping = serde_yaml::from_str(data.text)
        .map_err(|e| format!("файл даних норм `{}`: {e}", data.file))?;
    let mut out = Vec::new();
    for (key, rows) in map {
        let Some(code) = key.as_str() else {
            return Err(format!(
                "файл даних норм `{}`: ключ {key:?} — не код норми",
                data.file
            ));
        };
        let rows: Vec<FileVersion> = serde_yaml::from_value(rows)
            .map_err(|e| format!("файл даних норм `{}`, норма «{code}»: {e}", data.file))?;
        for r in rows {
            let mut version = NormVersion::new(
                code,
                r.from,
                r.to,
                r.value.trim(),
                r.status,
                r.article.trim(),
            );
            version.act = r.act.trim().to_string();
            version.act_date = r.act_date;
            version.redaction = r.redaction;
            version.note = r.note.trim().to_string();
            version.verified_on = r.verified_on;
            version.origin = Origin::Builtin;
            out.push(BuiltinVersion {
                version,
                file: data.file,
                module: module.to_string(),
                pending: r.pending,
                retroactive: r.retroactive,
                suspends: r.suspends,
            });
        }
    }
    Ok(out)
}

/// What `build` knows about the norms: a code's description and the module that declared it.
pub(crate) trait Declared {
    fn def(&self, code: &str) -> Option<NormDef>;
    fn owner(&self, code: &str) -> Option<&str>;
}

/// Checks the built-in versions for `build`: every version belongs to a norm that the module of its
/// file declares; its value is valid for the form and type of the norm ([`NormDef::value_problem`],
/// the same check as `norms.versions.set`); a value of a monthly series holds for its month; «діє
/// по» is not before «діє з»; no version start repeats in the layer (per kind of basis); the
/// version has its basis; and every declared norm of the kind «не задано» has a version (an empty
/// norm is an error, not a silent zero in a calculation). Returns the versions, checked and
/// normalized (the end of a series value), with the errors.
pub(crate) fn settle(
    files: &[(NormData, String)],
    declared: &dyn Declared,
    defs: &[NormDef],
    errors: &mut Vec<String>,
) -> Vec<BuiltinVersion> {
    let mut out: Vec<BuiltinVersion> = Vec::new();
    for (data, module) in files {
        let versions = match parse(data, module) {
            Ok(v) => v,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        for mut b in versions {
            let v = &mut b.version;
            let at = format!(
                "файл даних норм `{}`, норма «{}» з {}",
                b.file,
                v.code,
                kernel::format_date_ua(v.valid_from)
            );
            let Some(def) = declared.def(&v.code) else {
                errors.push(format!(
                    "{at}: норму не оголошує жоден модуль програми (`m.norms(..)`)"
                ));
                continue;
            };
            match declared.owner(&v.code) {
                Some(owner) if owner == b.module => {}
                Some(owner) => {
                    errors.push(format!(
                        "{at}: норму оголошує модуль `{owner}`, а файл даних — модуля `{}`: версії норми лежать у крейті її власника",
                        b.module
                    ));
                    continue;
                }
                None => {
                    errors.push(format!("{at}: не відомо, який модуль оголосив норму"));
                    continue;
                }
            }
            if let Some(problem) = def.value_problem(&v.value) {
                errors.push(format!("{at}: {problem}"));
            }
            if let Some(to) = v.valid_to
                && to < v.valid_from
            {
                errors.push(format!("{at}: «діє по» раніше за «діє з»"));
            }
            if def.kind == NormKind::MonthlySeries {
                let month = Period::of(v.valid_from);
                if v.valid_from != month.first_day() {
                    errors.push(format!(
                        "{at}: норма задається помісячно — «діє з» має бути першим днем місяця"
                    ));
                } else if v.valid_to.is_some_and(|t| t != month.last_day()) {
                    errors.push(format!(
                        "{at}: норма задається помісячно — значення діє до {}",
                        kernel::format_date_ua(month.last_day())
                    ));
                }
                v.valid_to = Some(month.last_day());
                if let Some(d) = super::norms::parse_decimal(&v.value) {
                    v.value = d.to_string();
                }
            }
            if v.legal_ref.is_empty() && v.act.is_empty() {
                errors.push(format!(
                    "{at}: немає підстави (act і article): вбудована версія називає акт і статтю"
                ));
            }
            if out.iter().any(|o| {
                o.version.code == v.code
                    && o.version.valid_from == v.valid_from
                    && o.version.status == v.status
            }) {
                errors.push(format!(
                    "{at}: версія з цією датою початку й підставою вже є у вбудованих версіях"
                ));
                continue;
            }
            out.push(b);
        }
    }
    for d in defs {
        if d.without_version == WithoutVersion::Unset
            && !out
                .iter()
                .any(|b| b.version.code == d.code && b.version.status.applies())
        {
            errors.push(format!(
                "норма «{}» ({}) оголошена без жодної вбудованої версії: додайте версію у файл даних норм модуля (`norms/*.yaml`) або оголосіть норму такою, що без версії вона не діє",
                d.code, d.label
            ));
        }
    }
    out
}

/// The revision of the built-in versions (`engine.norms_sync@<revision>`): a digest of their
/// content, so that a release that changes a data file runs the synchronization once in every
/// database.
pub fn revision(versions: &[BuiltinVersion]) -> String {
    let mut h = Sha256::new();
    let mut rows: Vec<String> = versions.iter().map(|b| row_text(&b.version)).collect();
    rows.sort();
    for r in rows {
        h.update(r.as_bytes());
        h.update([0x1e]);
    }
    hex::encode(&h.finalize()[..8])
}

/// A version as one line, for the digest and for the comparison of the synchronization.
fn row_text(v: &NormVersion) -> String {
    let date = |d: Option<NaiveDate>| match d {
        Some(d) => d.to_string(),
        None => String::new(),
    };
    [
        v.code.clone(),
        v.valid_from.to_string(),
        v.status.code().to_string(),
        date(v.valid_to),
        v.value.clone(),
        v.act.clone(),
        date(v.act_date),
        v.legal_ref.clone(),
        date(v.redaction),
        v.note.clone(),
        date(v.verified_on),
    ]
    .join("\u{1f}")
}

/// The key of a version in its layer.
type Key = (String, NaiveDate, &'static str);

fn key(v: &NormVersion) -> Key {
    (v.code.clone(), v.valid_from, v.status.code())
}

/// The seeder `engine.norms_sync`: brings the database's program layer into line with the data
/// files (adds new built-in versions, updates changed ones, removes those that no file has) and
/// writes one journal record with the norms and dates. It neither reads nor writes the accountant's
/// layer, so it cannot overwrite the accountant's changes. Running it again changes nothing, and
/// the order of the modules does not change the result.
pub(crate) fn sync(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let wanted: BTreeMap<Key, NormVersion> = ctx
        .app()
        .builtin_norm_versions()
        .iter()
        .map(|b| (key(&b.version), b.version.clone()))
        .collect();
    let stored: BTreeMap<Key, NormVersion> = ctx
        .read()
        .norm_layer(Origin::Builtin)?
        .into_iter()
        .map(|v| (key(&v), v))
        .collect();
    let mut added = Vec::new();
    let mut updated = Vec::new();
    let mut removed = Vec::new();
    for (k, v) in &wanted {
        match stored.get(k) {
            None => {
                ctx.put_builtin_norm_version(v)?;
                added.push(change(v));
            }
            Some(old) if row_text(old) != row_text(v) => {
                ctx.put_builtin_norm_version(v)?;
                updated.push(change(v));
            }
            Some(_) => {}
        }
    }
    for (k, v) in &stored {
        if !wanted.contains_key(k) {
            ctx.remove_builtin_norm_version(v)?;
            removed.push(change(v));
        }
    }
    if added.is_empty() && updated.is_empty() && removed.is_empty() {
        return Ok(());
    }
    let revision = revision(ctx.app().builtin_norm_versions());
    ctx.audit_entry(crate::audit::AuditEntry {
        action: "NORMS_SYNC",
        entity: crate::audit::AuditEntity::Norm.into(),
        entity_id: "engine.norms_sync".to_string(),
        object_type: "norm".to_string(),
        label: format!(
            "Вбудовані версії норм законодавства: додано {}, оновлено {}, прибрано {}",
            added.len(),
            updated.len(),
            removed.len()
        ),
        org: None,
        version: None,
        details: serde_json::json!({
            "reason": format!(
                "Шар програми приведено до вбудованих версій норм програми версії {}",
                ctx.app().version()
            ),
            "revision": revision,
            "added": added,
            "updated": updated,
            "removed": removed,
        }),
    })?;
    ctx.notify(
        crate::audit::AuditEntity::Norms,
        "engine.norms_sync",
        "CHANGED",
    );
    Ok(())
}

/// A version in the synchronization's journal record: the code, start date and value.
fn change(v: &NormVersion) -> serde_json::Value {
    let mut out = serde_json::json!({"code": v.code, "validFrom": v.valid_from, "value": v.value});
    if v.status != BasisKind::Enacted {
        out["status"] = serde_json::json!(v.status);
    }
    out
}
