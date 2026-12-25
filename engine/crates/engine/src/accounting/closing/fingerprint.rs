//! Fingerprint of the inputs of a month closing: everything that can change its result.
//!
//! Three parts are kept with a closed month (`pri_core_closing_periods`):
//!
//! * **the regulated fingerprint of the inputs** ([`inputs_fingerprints`], column `fingerprint`;
//!   the package of the financial statements compares it, `pri_statements_runs.fingerprint`) and
//!   **the full one** (column `analytics_fingerprint`). Both hash, up to the last day of the month,
//!   the GL entries and the register movements of the organization (except those of closing
//!   documents of this and later months), the records of the information registers, the
//!   `closing_input` fields of the organization card, the cards that the entries refer to
//!   (`cards:`) and the tables of the modules registered with `ClosingInputs` ([`super::hooks`]).
//!   The regulated one reads the books as an aggregate within a recorder, without the sets of
//!   dimensions, and only the records of the registers of the class `closing_input`; the full one
//!   reads every row with its sets, and the registers of the class `analytic` too
//!   ([`crate::platform::ledger::projection`]). A change of the analytics only (a dimension changed
//!   by reopening and reposting, a line split by dimensions) changes the full one and leaves the
//!   regulated one unchanged: the month «потребує перезакриття (лише аналітика)», and the approved
//!   statements stay current;
//! * **the stamp of the norms** ([`NormStamp`], column `norms`): for each norm of the legislation
//!   that the month used (read by the posting of its documents and by the steps of its closing,
//!   [`crate::platform::ledger::norm_usage`]), the state of the norm at the end of the month. Only
//!   the norms of the stamp are compared, and only their values on the dates the month read them on
//!   (`led_core_norm_usage.read_from`/`read_to`). A norm the month did not use, one that did not
//!   exist when it was closed, versions split differently with the same values, a basis, a text,
//!   the kind of the basis and a value on a date the month did not read all leave it current.
//!
//! **The format**: a fingerprint is the SHA-256 of its sections in the byte order of their names,
//! `name ‖ 0x1d ‖ hex(SHA-256(the lines of the section, each ‖ 0x1e)) ‖ 0x1e`. A section without
//! lines is not written, nor is a field of a card without a value; a line is a canonical line
//! ([`crate::platform::ledger::canonical`]). So nothing new and empty changes a closed month: not a
//! column of the books, a field of a card, a register without records, an empty table of a module
//! or a card that no entry of the month refers to. The sections: `cards:<catalog>`, `gl`,
//! `info:<register>`, `module:<code>`, `org`, `reg`.
//!
//! A closed month whose fingerprint of the inputs no longer matches, or one of whose used norms
//! changed its value on a date the month read ([`staleness`]), has status `needs_reclose`, and the
//! reason names the norm, the date and both values. The roles and the permissions (their
//! synchronization by a release included) are not inputs of a closing.
//!
//! Reading the ledger takes 0.5–1 s on a full demo database. A month whose check still holds
//! (computed in full at a moment after which none of its inputs changed, as told by the change
//! markers that the writers keep, [`super::verdicts`]) gets the same texts without reading the
//! ledger; the full computation ([`full_inputs`]) remains the reference.
//!
//! An information record written by a document dated after the month is a fact of that later month
//! even when its effective date is earlier: a retroactive salary raise from 1 September, ordered in
//! October, is recalculated by the October payroll (the difference is accrued in October with
//! September as the period of action), and the closed September stays as it was. Such records are
//! left out of the month's fingerprint; records without a recorder (rates, policy) and records of
//! documents of the month count.

use std::collections::{BTreeMap, BTreeSet};

use kernel::{Id, Period};
use sha2::{Digest, Sha256};

use super::document::MONTH_CLOSING;
use super::hooks::ClosingHooks;
use crate::codes::CodeEnum;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::closing::ClosingState;
use crate::platform::ledger::norm_usage::{NormChange, NormStamp, changes};
use crate::platform::ledger::writer::InputClass;
use crate::platform::verdict::{Input, Kind, What, capture};
use crate::typed::DataClass;

/// Returns the hex SHA-256 of all the inputs of the closing of `period`: the regulated fingerprint
/// of the inputs plus the stamp of the norms the month has used so far. This is what a consumer of
/// a closed month compares (the financial statements package, `pri_statements_runs.fingerprint`).
/// If the used norms of a closed month keep their values on the dates the month read them on, the
/// hash takes the stamp it was closed with, which is the same text that the current stamp gave
/// while nothing had changed (so a release that corrects a value no month read, or cuts the
/// versions differently, leaves the approved statements approved). Otherwise it takes the current
/// stamp. One period of [`fingerprints`].
pub fn fingerprint(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<String> {
    Ok(fingerprints(ctx, org, &[period])?.remove(0))
}

/// [`fingerprint`] for each period of `periods`, in the same order; the inputs of all of them come
/// from one read of the ledger ([`inputs_fingerprints`]).
pub fn fingerprints(ctx: &ReadCtx<'_>, org: &Id, periods: &[Period]) -> Result<Vec<String>> {
    let inputs = inputs_fingerprints(ctx, org, periods)?;
    let mut out = Vec::with_capacity(periods.len());
    for (period, inputs) in periods.iter().zip(inputs) {
        let period = *period;
        let mut h = Sha256::new();
        h.update(inputs.regulated.as_bytes());
        h.update(b"norms");
        h.update([0x1d]);
        let kept = match super::orchestrator::kept_norms(ctx, org, period)? {
            Some(text) => {
                let stored: NormStamp = serde_json::from_str(&text)?;
                let codes: Vec<String> = stored.0.keys().cloned().collect();
                let now = ctx.norm_stamp(&codes, period.last_day())?;
                changes(
                    &stored,
                    &now,
                    &ctx.norm_reads(org, period)?,
                    period.last_day(),
                )
                .is_empty()
                .then_some(text)
            }
            None => None,
        };
        match kept {
            Some(text) => h.update(text.as_bytes()),
            None => h.update(serde_json::to_vec(&used_norm_stamp(ctx, org, period)?)?),
        }
        out.push(hex::encode(h.finalize()));
    }
    Ok(out)
}

/// The two input fingerprints of a month without the norms (hex SHA-256), and the part of its state
/// that comes from the norms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fingerprints {
    /// The regulated one (`pri_core_closing_periods.fingerprint`).
    pub regulated: String,
    /// The full one (`pri_core_closing_periods.analytics_fingerprint`).
    pub full: String,
    /// The month's current norms ([`NormPart`]).
    pub norms: NormPart,
}

/// The part of a month's state that currently comes from the norms: the stamp of the norms it used,
/// taken on its last day, and the dates it read each one on (`led_core_norm_usage`). It is stored
/// with the month's verdict (`drv_core_closing_verdicts.norms`) under the class of the norms. So
/// the status of a closed month compares the stamp its closing kept with this one, without reading
/// the norms or their usage while the verdict holds: computing the «Закриття» signal does not get
/// more expensive as closed months accumulate.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct NormPart {
    /// The stamp of the used norms on the last day of the month.
    pub now: NormStamp,
    /// The dates the month read each used norm on.
    pub reads: crate::platform::ledger::norm_usage::NormReads,
}

impl NormPart {
    /// Reads the current [`NormPart`] of `org`'s `period`: the used codes, their versions and the
    /// dates, each read once.
    pub(crate) fn of(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<NormPart> {
        let codes = ctx.used_norms(org, period)?;
        Ok(NormPart {
            now: ctx.norm_stamp(&codes, period.last_day())?,
            reads: ctx.norm_reads(org, period)?,
        })
    }

    /// The current stamp of `codes` (those the closing kept) if this part has all of them; `None`
    /// if the month no longer uses one of them (its documents changed after the closing).
    fn stamp_of(&self, codes: &[String]) -> Option<NormStamp> {
        let mut out = std::collections::BTreeMap::new();
        for c in codes {
            out.insert(c.clone(), self.now.0.get(c)?.clone());
        }
        Some(NormStamp(out))
    }
}

/// The input class that [`NormPart`] reads in addition to the month's ledger rows (norm usage is
/// written together with the month's entries): the norm versions of any date.
pub(crate) fn norms_input() -> Input {
    Input::any_date(What::Class(InputClass::Norms))
}

/// Fills [`Inputs::norms`] in the inputs of every period of `periods` and adds the class of the
/// norms to what they read.
fn with_norms(
    ctx: &ReadCtx<'_>,
    org: &Id,
    periods: &[Period],
    inputs: &mut [Inputs],
) -> Result<()> {
    for (p, i) in periods.iter().zip(inputs.iter_mut()) {
        i.norms = NormPart::of(ctx, org, *p)?;
        i.read.insert(norms_input());
    }
    Ok(())
}

/// [`Fingerprints`] of each period of `periods`, in the same order. A period whose check still
/// holds gets them without reading the ledger; the others are computed in full from one read of it
/// ([`super::verdicts::inputs_fingerprints`]). The texts are the same either way.
pub(crate) fn inputs_fingerprints(
    ctx: &ReadCtx<'_>,
    org: &Id,
    periods: &[Period],
) -> Result<Vec<Fingerprints>> {
    super::verdicts::inputs_fingerprints(ctx, org, periods)
}

/// A card that the month's GL entries refer to, as (catalog, item): the section `cards:`.
pub(crate) type CardRef = (String, Id);

/// A month's input fingerprints computed in full, plus what the fast path reads again when only the
/// rest has changed (`super::verdicts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Inputs {
    /// The regulated fingerprint of the inputs without the norms (the column
    /// `pri_core_closing_periods.fingerprint`).
    pub inputs: String,
    /// The full one (`pri_core_closing_periods.analytics_fingerprint`).
    pub analytics: String,
    /// Hex SHA-256 of all the inputs but the ledger rows ([`rest_digests`]).
    pub rest: String,
    /// The cards the GL entries of the month refer to (a recomputation of the rest reads only
    /// these again).
    pub card_refs: Vec<CardRef>,
    /// The digests of the ledger row sections, regulated and full: together with the recomputed
    /// rest, they make up both fingerprints without reading the ledger ([`rest_only_inputs`]).
    pub ledger: LedgerDigests,
    /// The classes of the input the month read (`platform::verdict`): the ledger rows and the
    /// records dated up to its end, the cards and the tables of the modules it read.
    pub read: BTreeSet<Input>,
    /// The month's current norms ([`NormPart`]).
    pub norms: NormPart,
}

/// The section digests of a month's ledger rows (`(section, hex digest)`).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct LedgerDigests {
    pub regulated: BTreeMap<String, String>,
    pub full: BTreeMap<String, String>,
}

impl Inputs {
    /// Both fingerprints.
    pub(crate) fn fingerprints(&self) -> Fingerprints {
        Fingerprints {
            regulated: self.inputs.clone(),
            full: self.analytics.clone(),
            norms: self.norms.clone(),
        }
    }
}

/// Computes the fingerprints of each period of `periods` in full, in the same order; this is the
/// reference for every faster path. The ledger part of all the periods comes from one read of the
/// ledger ([`ReadCtx::project_ledger`]), and each period is hashed separately, so a period's
/// fingerprint is the same as when computed alone.
pub(crate) fn full_inputs(ctx: &ReadCtx<'_>, org: &Id, periods: &[Period]) -> Result<Vec<Inputs>> {
    Ok(full_inputs_with_sections(ctx, org, periods)?
        .into_iter()
        .map(|(inputs, _)| inputs)
        .collect())
}

/// [`full_inputs`] plus the digests of the parts of each period's inputs, keyed by source (a
/// re-closing cause names every changed part that no named change covers, [`super::causes`]):
/// `ledger`: the rows of the books (the full projection); `excluded`: the closing documents that
/// leave rows out; `info:<register>`: the records of each information register; `org`: the
/// `closing_input` fields of the card; `cards:<catalog>`: the cards the entries refer to;
/// `module:<code>`: each table of a module (`ClosingInputs`).
pub(crate) fn full_inputs_with_sections(
    ctx: &ReadCtx<'_>,
    org: &Id,
    periods: &[Period],
) -> Result<Vec<(Inputs, BTreeMap<String, String>)>> {
    // If there is no month to compute (every verdict held, `verdicts::inputs_fingerprints`),
    // nothing is read.
    if periods.is_empty() {
        return Ok(Vec::new());
    }
    let months = months_of(periods);
    let ledger = ctx.project_ledger(org, &months, MONTH_CLOSING)?;
    let refs: Vec<Vec<CardRef>> = ledger
        .iter()
        .map(|l| l.card_refs.iter().cloned().collect())
        .collect();
    let rest = rest_sections(ctx, org, periods, &refs)?;
    let mut out = Vec::with_capacity(periods.len());
    for ((ledger, rest), refs) in ledger.into_iter().zip(rest).zip(refs) {
        let ledger = LedgerDigests {
            regulated: ledger
                .regulated
                .iter()
                .map(|(n, d)| ((*n).to_string(), d.clone()))
                .collect(),
            full: ledger
                .full
                .iter()
                .map(|(n, d)| ((*n).to_string(), d.clone()))
                .collect(),
        };
        out.push(compose_inputs(ledger, &rest, refs));
    }
    for (p, (i, _)) in periods.iter().zip(out.iter_mut()) {
        i.norms = NormPart::of(ctx, org, *p)?;
        i.read.insert(norms_input());
    }
    Ok(out)
}

/// Composes a month's inputs from its ledger digests and the rest of its inputs: both fingerprints,
/// the digests of the parts by source and the classes read.
fn compose_inputs(
    ledger: LedgerDigests,
    rest: &RestSections,
    refs: Vec<CardRef>,
) -> (Inputs, BTreeMap<String, String>) {
    let regulated = compose(
        ledger
            .regulated
            .iter()
            .map(|(n, d)| (n.as_str(), d.as_str()))
            .chain(
                rest.sections
                    .iter()
                    .filter_map(|(n, (r, _))| r.as_deref().map(|r| (n.as_str(), r))),
            ),
    );
    let full = compose(
        ledger
            .full
            .iter()
            .map(|(n, d)| (n.as_str(), d.as_str()))
            .chain(
                rest.sections
                    .iter()
                    .filter_map(|(n, (_, f))| f.as_deref().map(|f| (n.as_str(), f))),
            ),
    );
    let mut sections: BTreeMap<String, String> = rest
        .sections
        .iter()
        .filter_map(|(n, (_, f))| f.clone().map(|f| (n.clone(), f)))
        .collect();
    sections.insert(
        "ledger".to_string(),
        compose(ledger.full.iter().map(|(n, d)| (n.as_str(), d.as_str()))),
    );
    sections.insert("excluded".to_string(), rest.excluded.clone());
    let mut read = core_inputs(&refs);
    read.extend(rest.read.iter().cloned());
    (
        Inputs {
            inputs: regulated,
            analytics: full,
            rest: rest.digest(),
            card_refs: refs,
            ledger,
            read,
            norms: NormPart::default(),
        },
        sections,
    )
}

/// The input classes that the core reads for a month (see the module doc of `platform::verdict`):
/// the ledger rows and register records dated up to its end, the organization card, the catalogs of
/// the cards its entries refer to, and the closing documents (of any date, because those of later
/// months leave rows out of it). The module tables add what their feeds read ([`rest_sections`]).
fn core_inputs(refs: &[CardRef]) -> BTreeSet<Input> {
    let mut out: BTreeSet<Input> = [
        Input::dated(What::Class(InputClass::Entries)),
        Input::dated(What::Every(Kind::Movements)),
        Input::dated(What::Every(Kind::Info)),
        Input::dated(What::Class(InputClass::Card("organization".into()))),
        Input::any_date(What::Class(InputClass::Document(MONTH_CLOSING.into()))),
    ]
    .into();
    for (catalog, _) in refs {
        out.insert(Input::dated(What::Class(InputClass::Card(catalog.clone()))));
    }
    out
}

/// The inputs of each period of `periods`, using the ledger digests `ledgers` and the cards `refs`
/// that a verdict kept: the rest is computed again and the ledger is not read
/// (`closing::verdicts`).
pub(crate) fn rest_only_inputs(
    ctx: &ReadCtx<'_>,
    org: &Id,
    periods: &[Period],
    ledgers: Vec<LedgerDigests>,
    refs: Vec<Vec<CardRef>>,
) -> Result<Vec<Inputs>> {
    // With no month to compute (every verdict held or was read in full), nothing is read, not even
    // the organization's closing documents, which are otherwise walked to find the documents that
    // leave rows out.
    if periods.is_empty() {
        return Ok(Vec::new());
    }
    let rest = rest_sections(ctx, org, periods, &refs)?;
    let mut out: Vec<Inputs> = ledgers
        .into_iter()
        .zip(rest)
        .zip(refs)
        .map(|((ledger, rest), refs)| compose_inputs(ledger, &rest, refs).0)
        .collect();
    with_norms(ctx, org, periods, &mut out)?;
    Ok(out)
}

/// The digests of the parts of a closed month's inputs (the map from
/// [`full_inputs_with_sections`]).
pub(crate) fn section_digests(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<BTreeMap<String, String>> {
    full_inputs_with_sections(ctx, org, &[period])?
        .pop()
        .map(|(_, sections)| sections)
        .ok_or_else(|| crate::error::Error::internal("a month without its inputs"))
}

/// The hex SHA-256 of `sections` (name, hex digest) taken in the byte order of the names (see the
/// module doc); callers never pass an empty section.
fn compose<'a>(sections: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let mut all: Vec<(&str, &str)> = sections.collect();
    all.sort_unstable_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut h = Sha256::new();
    for (name, digest) in all {
        h.update(name.as_bytes());
        h.update([0x1d]);
        h.update(digest.as_bytes());
        h.update([0x1e]);
    }
    hex::encode(h.finalize())
}

/// The digest of a section's lines (each ‖ `0x1e`); `None` if there are no lines.
fn lines_digest<'a>(lines: impl IntoIterator<Item = &'a Vec<u8>>) -> Option<String> {
    let mut h: Option<Sha256> = None;
    for l in lines {
        let h = h.get_or_insert_with(Sha256::new);
        h.update(l);
        h.update([0x1e]);
    }
    h.map(|h| hex::encode(h.finalize()))
}

/// A month's inputs except the ledger rows: the sections by name, with their digests in the
/// regulated and full projections (`None` if the projection has no line for a section), and the
/// digest of the closing documents that leave rows out of the month. That digest is not part of a
/// fingerprint: the fast path compares it, because the rows of the books can stay the same while a
/// document changes its type, organization or date.
struct RestSections {
    sections: BTreeMap<String, (Option<String>, Option<String>)>,
    excluded: String,
    /// The classes that the module table feeds read (captured).
    read: BTreeSet<Input>,
}

impl RestSections {
    /// [`Inputs::rest`]: every section and the excluded documents.
    fn digest(&self) -> String {
        let mut h = Sha256::new();
        for (n, (r, f)) in &self.sections {
            h.update(n.as_bytes());
            h.update([0x1d]);
            h.update(section_bytes(r));
            h.update([0x1f]);
            h.update(section_bytes(f));
            h.update([0x1e]);
        }
        h.update(b"excluded");
        h.update([0x1d]);
        h.update(self.excluded.as_bytes());
        hex::encode(h.finalize())
    }
}

/// One section's digest as written into [`RestSections::digest`]; a section missing from one of the
/// two fingerprints (`None`: it has no rows there) is written as `-`.
fn section_bytes(digest: &Option<String>) -> &[u8] {
    match digest {
        Some(d) => d.as_bytes(),
        None => b"-",
    }
}

/// The data class of an information register's records (`InfoRegisterDef::class`). The closing
/// reads a register that no module of the build declares as its input (the accounting policy, a
/// register of a regulated module from another build). The exception is a register of an
/// over-ledger module that the build lacks (`absent`, with its code in the module's space): such a
/// register is `Protected` in a build with the module
/// (`engine::platform::extension_module::findings`), and the closing does not depend on over-ledger
/// modules, so the fingerprint of a closed month is the same with and without the module.
fn register_class(
    app: &crate::App,
    absent: &[crate::platform::modules_seen::AbsentModule],
    register: &str,
) -> DataClass {
    match app.info_register_def(register) {
        Some(d) => d.class,
        None if crate::platform::modules_seen::is_of_absent(absent, register) => {
            DataClass::Protected
        }
        None => DataClass::ClosingInput,
    }
}

/// [`RestSections`] of each period of `periods`, in the same order, given the cards each one refers
/// to (`refs`, in period order). The module tables are not read from the ledger (`localtax.month`
/// computes from the cards and rates what the step would accrue), so what their feeds read is
/// captured as input classes of the month (`platform::verdict`). A remembered verdict recomputes
/// this part when only these classes have changed.
fn rest_sections(
    ctx: &ReadCtx<'_>,
    org: &Id,
    periods: &[Period],
    refs: &[Vec<CardRef>],
) -> Result<Vec<RestSections>> {
    let months = months_of(periods);
    let records = ctx.project_records(org, &months, MONTH_CLOSING)?;
    let mut excluded: Vec<Sha256> = periods.iter().map(|_| Sha256::new()).collect();
    ctx.feed_excluded_of_months(org, &months, MONTH_CLOSING, &mut |i, b| {
        if let Some(h) = excluded.get_mut(i) {
            h.update(b);
        }
    })?;
    let org_line = ctx.project_card("organization", org, "org")?;
    let absent = crate::platform::modules_seen::absent(ctx.conn(), ctx.app())?;
    let mut out = Vec::with_capacity(periods.len());
    for (((period, records), excluded), refs) in periods.iter().zip(records).zip(excluded).zip(refs)
    {
        let mut sections: BTreeMap<String, (Option<String>, Option<String>)> = BTreeMap::new();
        for (register, lines) in &records {
            // The regulated projection reads only the registers of the class `closing_input`,
            // through their `closing_input` columns; the full projection also reads the `analytic`
            // registers.
            let regulated = match register_class(ctx.app(), &absent, register) {
                DataClass::ClosingInput => lines_digest(&lines.regulated),
                DataClass::Analytic => None,
                // The closing does not read it (`posting_input` is a card field class; `protected`
                // marks a register of an over-ledger module).
                DataClass::PostingInput | DataClass::Protected | DataClass::Technical => continue,
            };
            let full = lines_digest(&lines.full);
            if regulated.is_some() || full.is_some() {
                sections.insert(format!("info:{register}"), (regulated, full));
            }
        }
        both(
            &mut sections,
            "org".to_string(),
            lines_digest(org_line.iter()),
        );
        let mut cards: BTreeMap<&str, Vec<Vec<u8>>> = BTreeMap::new();
        for (catalog, item) in refs {
            if let Some(line) = ctx.project_card(catalog, item, &item.to_string())? {
                cards.entry(catalog.as_str()).or_default().push(line);
            }
        }
        for (catalog, mut lines) in cards {
            lines.sort_unstable();
            both(
                &mut sections,
                format!("cards:{catalog}"),
                lines_digest(&lines),
            );
        }
        // Each module table gets its own section (codes are unique, D02).
        let mut read = BTreeSet::new();
        for input in ClosingHooks::inputs(ctx.app()) {
            let mut bytes = Vec::new();
            // What the code of the module reads is captured: a class of any date.
            let (fed, classes) = capture::capturing(ctx.capture_key(), org, || {
                input
                    .item()
                    .feed(ctx, org, *period, &mut |b| bytes.extend_from_slice(b))
            });
            fed?;
            read.extend(classes);
            if !bytes.is_empty() {
                both(
                    &mut sections,
                    format!("module:{}", input.item().code()),
                    Some(hex::encode(Sha256::digest(&bytes))),
                );
            }
        }
        out.push(RestSections {
            sections,
            excluded: hex::encode(excluded.finalize()),
            read,
        });
    }
    Ok(out)
}

/// Adds a section that is the same in both projections (`None`: it has no lines and is not
/// written).
fn both(
    sections: &mut BTreeMap<String, (Option<String>, Option<String>)>,
    name: String,
    digest: Option<String>,
) {
    if digest.is_some() {
        sections.insert(name, (digest.clone(), digest));
    }
}

/// The first and the last day of every period of `periods`.
fn months_of(periods: &[Period]) -> Vec<(chrono::NaiveDate, chrono::NaiveDate)> {
    periods
        .iter()
        .map(|p| (p.first_day(), p.last_day()))
        .collect()
}

/// The stamp of the norms the month `period` of `org` used so far, at its end.
pub(crate) fn used_norm_stamp(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<NormStamp> {
    ctx.norm_stamp(&ctx.used_norms(org, period)?, period.last_day())
}

/// Why a closed month needs a re-closing: what changed, who changed it and when; the impact report
/// names it («Курс EUR на 31.12.2026: 49,1800 → 49,2180, 05.12.2026»). A month is «потребує
/// перезакриття» only if there is at least one cause ([`RecloseCauses`]).
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ClosingRecloseCause")]
pub enum RecloseCause {
    /// A closing input changed after the month was closed (per the change journal after
    /// `closed_at`): a document, a register record (a rate, the policy), a `closing_input` field of
    /// the organization card or a module table.
    #[serde(rename_all = "camelCase")]
    InputChanged {
        input: ChangedInput,
        /// Name of the user who changed it, if the journal records it.
        by: Option<String>,
        /// When it changed (UTC), if the journal records it.
        at: Option<String>,
    },
    /// A release changed the version of a closing step the month was closed by.
    #[serde(rename_all = "camelCase")]
    StepVersion {
        step: String,
        label: String,
        from: u32,
        to: u32,
    },
    /// The value of a norm that the month used changed on a date on which the month read it.
    #[serde(rename_all = "camelCase")]
    NormChanged {
        norm: String,
        from: chrono::NaiveDate,
        before: Option<String>,
        after: Option<String>,
    },
    /// Only the month's analytics changed (a dimension, or a line split by dimensions): the
    /// regulated figures and approved statements remain valid, and a re-closing carries the
    /// analytics over again.
    AnalyticsOnly,
}

/// The closing input that a [`RecloseCause::InputChanged`] names.
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ClosingChangedInput")]
pub enum ChangedInput {
    /// A document's rows in the books (posted, reposted, unposted, marked for deletion); `action`
    /// is the last of these actions (`POST`, `REPOST`, `UNPOST`, `MARK_DELETED`, `UNMARK_DELETED`).
    #[serde(rename_all = "camelCase")]
    Document {
        id: Id,
        title: String,
        action: String,
    },
    /// More documents of the month changed than are named one by one.
    #[serde(rename_all = "camelCase")]
    MoreDocuments { count: usize },
    /// A record of an information register (an exchange rate, the accounting policy).
    #[serde(rename_all = "camelCase")]
    Record {
        register: String,
        label: String,
        period: chrono::NaiveDate,
        before: Option<serde_json::Value>,
        after: Option<serde_json::Value>,
    },
    /// A `closing_input` field of the organization card (or of one of its extensions).
    #[serde(rename_all = "camelCase")]
    CardField {
        key: String,
        label: String,
        before: Option<serde_json::Value>,
        after: Option<serde_json::Value>,
    },
    /// Module data that the closing reads has changed: a module table (`ClosingInputs`; `label` is
    /// its code) or the records of an information register without a named change (`label` is the
    /// register).
    #[serde(rename_all = "camelCase")]
    ModuleInput { module: String, label: String },
    /// Other input parts changed that no named change covers; this lists their sources («проводки й
    /// рухи регістрів», «картка організації», …). The impact report says «та інші зміни».
    #[serde(rename_all = "camelCase")]
    Other { sources: Vec<String> },
    /// The inputs changed and the journal of changes names no change of them since the closing
    /// (a table of a module, a write outside the program): the month still has its cause.
    Unattributed,
}

/// The causes of a month's re-closing, at least one: a month that «потребує перезакриття» without a
/// named cause cannot be constructed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(into = "Vec<RecloseCause>")]
pub struct RecloseCauses(Vec<RecloseCause>);

impl RecloseCauses {
    /// The causes: the first and the others.
    pub fn new(first: RecloseCause, rest: impl IntoIterator<Item = RecloseCause>) -> Self {
        let mut all = vec![first];
        all.extend(rest);
        RecloseCauses(all)
    }

    /// Builds the causes from a list; `None` if it is empty.
    pub fn of(causes: Vec<RecloseCause>) -> Option<Self> {
        (!causes.is_empty()).then_some(RecloseCauses(causes))
    }

    /// All causes, in order, starting with the first.
    pub fn all(&self) -> &[RecloseCause] {
        &self.0
    }
}

impl From<RecloseCauses> for Vec<RecloseCause> {
    fn from(c: RecloseCauses) -> Self {
        c.0
    }
}

impl<'de> serde::Deserialize<'de> for RecloseCauses {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let all = Vec::<RecloseCause>::deserialize(d)?;
        RecloseCauses::of(all)
            .ok_or_else(|| serde::de::Error::custom("a re-closing without a cause"))
    }
}

/// What changed in the inputs of a closed month since it was closed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Staleness {
    /// The regulated fingerprint of the inputs other than the norms differs.
    pub inputs: bool,
    /// The full fingerprint differs (the analytics or a regulated input changed).
    pub analytics: bool,
    /// The used norms in the stamp whose values changed on a date on which the month read them.
    pub norms: Vec<NormChange>,
    /// The closing steps whose version differs from the one the month was closed by
    /// (a release changed what the step computes).
    pub steps: Vec<StepVersionChange>,
}

impl Staleness {
    /// Nothing changed: the closed month is current.
    pub fn is_current(&self) -> bool {
        self.regulated_current() && !self.analytics
    }

    /// The month's regulated figures still hold: at most the analytics changed (the approved
    /// statements stay current).
    pub fn regulated_current(&self) -> bool {
        !self.inputs && self.norms.is_empty() && self.steps.is_empty()
    }

    /// The month needs a re-closing for its analytics only (the cause `ANALYTICS_ONLY`).
    pub fn analytics_only(&self) -> bool {
        self.regulated_current() && self.analytics
    }
}

/// A closing step whose version changed since the month was closed. `from` is the version it was
/// closed by (`0` if the step did not exist), `to` the current one (`0` if the step is gone).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepVersionChange {
    pub step: String,
    pub from: u32,
    pub to: u32,
}

/// The versions of the closing steps of the application: what a closed month keeps
/// (`pri_core_closing_periods.versions`, the text of JSON `{code: version}`).
pub fn step_versions(app: &crate::App) -> std::collections::BTreeMap<String, u32> {
    app.closing_steps()
        .iter()
        .map(|s| (s.code().to_string(), s.version()))
        .collect()
}

/// The steps whose current version differs from the kept one (`kept` is the JSON text of the
/// [`step_versions`] the month was closed with).
pub fn version_changes(app: &crate::App, kept: &str) -> Result<Vec<StepVersionChange>> {
    let kept: std::collections::BTreeMap<String, u32> = serde_json::from_str(kept)?;
    let now = step_versions(app);
    let codes: std::collections::BTreeSet<&String> = kept.keys().chain(now.keys()).collect();
    Ok(codes
        .into_iter()
        .filter_map(|code| {
            // saturate: a step the month was closed without has the version 0 ([`step_versions`])
            let from = kept.get(code).copied().unwrap_or(0);
            // saturate: a step gone since has the version 0, as one never run
            let to = now.get(code).copied().unwrap_or(0);
            (from != to).then(|| StepVersionChange {
                step: code.clone(),
                from,
                to,
            })
        })
        .collect())
}

/// Compares what a closed month kept (the fingerprint of its inputs and the stamp of its norms, as
/// JSON text) with the current inputs, checking the norms on the dates the month read them on
/// (`led_core_norm_usage`). Every closing keeps both (`pri_core_closing_periods`, in the base
/// schema of epoch 8), so there is no month «closed before the stamp» that would have to be read
/// without one. One month of [`stalenesses`].
pub fn staleness(ctx: &ReadCtx<'_>, org: &Id, kept: &KeptClosing<'_>) -> Result<Staleness> {
    Ok(stalenesses(ctx, org, std::slice::from_ref(kept))?.remove(0))
}

/// What a closed month stored for comparison with its current inputs.
#[derive(Debug, Clone, Copy)]
pub struct KeptClosing<'a> {
    pub period: Period,
    /// The regulated fingerprint of the inputs.
    pub fingerprint: &'a str,
    /// The full fingerprint of the inputs.
    pub analytics: &'a str,
    /// The norm stamp (JSON text).
    pub norms: &'a str,
    /// The closing step versions (JSON text).
    pub versions: &'a str,
}

/// [`staleness`] of each kept closing `(period, fingerprint, norms)` in `kept`, in the same order;
/// the input fingerprints of all of them come from one read of the ledger
/// ([`inputs_fingerprints`]).
pub fn stalenesses(
    ctx: &ReadCtx<'_>,
    org: &Id,
    kept: &[KeptClosing<'_>],
) -> Result<Vec<Staleness>> {
    let periods: Vec<Period> = kept.iter().map(|k| k.period).collect();
    let now = inputs_fingerprints(ctx, org, &periods)?;
    let stamps: Vec<NormStamp> = kept
        .iter()
        .map(|k| serde_json::from_str(k.norms))
        .collect::<std::result::Result<_, _>>()?;
    let mut out = Vec::with_capacity(kept.len());
    for ((k, now), stored) in kept.iter().zip(now).zip(stamps) {
        let period = &k.period;
        let inputs = k.fingerprint != now.regulated;
        let analytics = k.analytics != now.full;
        let codes: Vec<String> = stored.0.keys().cloned().collect();
        let last = period.last_day();
        // The month's current norms as its verdict keeps them ([`NormPart`]). A code that the
        // closing used and the month no longer uses is read now (its documents changed, so the
        // inputs differ anyway).
        let stamp_now = match now.norms.stamp_of(&codes) {
            Some(s) => s,
            None => ctx.norm_stamp(&codes, last)?,
        };
        let norms = changes(&stored, &stamp_now, &now.norms.reads, last);
        let steps = version_changes(ctx.app(), k.versions)?;
        out.push(Staleness {
            inputs,
            analytics,
            norms,
            steps,
        });
    }
    Ok(out)
}

/// Whether any organization in the database has a closed month the program itself made stale
/// ([`changed_by_the_program`]).
pub fn any_month_changed_by_the_program(ctx: &ReadCtx<'_>) -> Result<bool> {
    let orgs: Vec<Id> = {
        let mut stmt = ctx.conn().prepare_cached(
            "SELECT DISTINCT org_id FROM pri_core_closing_periods WHERE state = ?1 ORDER BY 1",
        )?;
        stmt.query_map([ClosingState::Closed.sql()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?
    };
    for org in orgs {
        if changed_by_the_program(ctx, &org)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether an upgrade alone made a closed month of `org` stale: a norm it used changed its value
/// ([`months_with_changed_norms`]), or the closing steps have other versions than the month was
/// closed with ([`version_changes`]: a corrected, a new or a removed step). It reads a few rows per
/// month, not the ledger.
pub fn changed_by_the_program(ctx: &ReadCtx<'_>, org: &Id) -> Result<bool> {
    if !months_with_changed_norms(ctx, org)?.is_empty() {
        return Ok(true);
    }
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT DISTINCT versions FROM pri_core_closing_periods
          WHERE org_id = ?1 AND state = ?2 AND versions IS NOT NULL",
    )?;
    let kept: Vec<String> = stmt
        .query_map(rusqlite::params![org, ClosingState::Closed.sql()], |r| {
            r.get(0)
        })?
        .collect::<rusqlite::Result<_>>()?;
    for versions in kept {
        if !version_changes(ctx.app(), &versions)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The closed months of `org` (in order) that have a used norm whose value changed on a date the
/// month read it on. This is the half of [`staleness`] that needs no input fingerprint: it reads a
/// few norm rows per month, not the ledger up to the month's end. A release that corrects a past
/// value of a norm (by synchronizing the built-in versions) changes nothing else in a closed month,
/// so this is how a caller that cannot afford [`staleness`] for every closed month on every call
/// (volume demo seeding, `demo.extend`) learns that an upgrade made months «потребує перезакриття».
pub fn months_with_changed_norms(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<Period>> {
    let mut out = Vec::new();
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT period, norms FROM pri_core_closing_periods
          WHERE org_id = ?1 AND state = ?2 AND norms IS NOT NULL ORDER BY period",
    )?;
    let rows: Vec<(Period, String)> = stmt
        .query_map(rusqlite::params![org, ClosingState::Closed.sql()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for (period, text) in rows {
        let stored: NormStamp = serde_json::from_str(&text)?;
        if stored.0.is_empty() {
            continue;
        }
        let codes: Vec<String> = stored.0.keys().cloned().collect();
        let now = ctx.norm_stamp(&codes, period.last_day())?;
        if !changes(
            &stored,
            &now,
            &ctx.norm_reads(org, period)?,
            period.last_day(),
        )
        .is_empty()
        {
            out.push(period);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod format_tests {
    use super::*;

    /// The committed test vector of the fingerprint format (computed independently of this code, in
    /// Python): a section is `name ‖ 0x1d ‖ hex(SHA-256(each line ‖ 0x1e)) ‖ 0x1e`, sections are
    /// taken in the byte order of their names regardless of the order they arrive in, and a section
    /// without lines is not written, so adding one changes nothing.
    #[test]
    fn the_fingerprint_of_sections_is_its_committed_vector() {
        let gl = lines_digest([
            &b"gl|amount:10000|cr_account:\"631\"|date:2026-01-15|dr_account:\"92\"".to_vec(),
        ])
        .unwrap();
        assert_eq!(
            gl,
            "dcd315990c4938ee887d7899e244bb137ba27befc7a727f29c265bf6ffa165b9"
        );
        let org = lines_digest([&b"org|hasEmployees:true".to_vec()]).unwrap();
        assert_eq!(
            org,
            "9f2cfb4b0b270f64621c4d4a670d742055ec5c9f489f506b0b36d966a5763fba"
        );
        let cards = lines_digest([&b"x".to_vec()]).unwrap();
        let expected = "75607ef3d8ccbc059471b010214443933eb252c388f62a1b94c2e5598a709410";
        assert_eq!(
            compose(
                [
                    ("org", org.as_str()),
                    ("gl", gl.as_str()),
                    ("cards:contract", cards.as_str())
                ]
                .into_iter()
            ),
            expected
        );
        assert_eq!(
            compose(
                [
                    ("cards:contract", cards.as_str()),
                    ("gl", gl.as_str()),
                    ("org", org.as_str())
                ]
                .into_iter()
            ),
            expected
        );
        assert_eq!(lines_digest(std::iter::empty::<&Vec<u8>>()), None);
    }
}

#[cfg(test)]
mod class_tests {
    use proptest::prelude::*;

    use super::*;
    use crate::testing::TestApp;
    use crate::typed::DataClass;

    /// The organization card keys of one class (`#[field(…)]`), including those of its extensions.
    fn keys(app: &crate::App, closing: bool) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = app
            .card_field_classes("organization")
            .filter(|c| (c.class == DataClass::ClosingInput) == closing)
            .map(|c| c.key)
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Writes `value` under `key` in the card's data, bypassing the write API (any value of any
    /// type, since the fingerprint reads the data as stored).
    fn set(t: &TestApp, org: &Id, key: &str, value: &serde_json::Value) {
        crate::testing::unguarded(|| {
            t.conn.execute(
                "UPDATE pri_core_catalog_items SET data = json_set(data, '$.' || ?2, json(?3))
                  WHERE id = ?1",
                rusqlite::params![org, key, value.to_string()],
            )
        })
        .unwrap();
    }

    fn fingerprint_of(t: &TestApp, org: &Id) -> String {
        let period: Period = "2026-01".parse().unwrap();
        t.read(|ctx| {
            Ok(inputs_fingerprints(ctx, org, &[period])?
                .remove(0)
                .regulated)
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        /// A card field outside the `closing_input` class (a detail for forms and printing, ІПН,
        /// the English names, the number of employees) does not change any month's fingerprint,
        /// whatever its value.
        #[test]
        fn a_field_outside_the_closing_inputs_does_not_change_the_fingerprint(
            pick in any::<prop::sample::Index>(),
            text in "[A-Za-zА-Яа-яІіЇїЄє0-9 .,«»-]{0,24}",
            number in any::<i32>(),
            kind in 0..3_u8,
        ) {
            let mut t = TestApp::new();
            let org = t.org("ТОВ «Відбиток»");
            let others = keys(&t.app, false);
            prop_assume!(!others.is_empty());
            let key = others[pick.index(others.len())];
            let before = fingerprint_of(&t, &org);
            let value = match kind {
                0 => serde_json::json!(text),
                1 => serde_json::json!(number),
                _ => serde_json::json!(number % 2 == 0),
            };
            set(&t, &org, key, &value);
            prop_assert_eq!(fingerprint_of(&t, &org), before, "{}", key);
        }
    }

    /// The control for the property test: a `closing_input` field does change the fingerprint.
    #[test]
    fn a_closing_input_of_the_card_changes_the_fingerprint() {
        let mut t = TestApp::new();
        let org = t.org("ТОВ «Відбиток»");
        let inputs = keys(&t.app, true);
        assert!(inputs.contains(&"hasEmployees"), "{inputs:?}");
        let before = fingerprint_of(&t, &org);
        set(&t, &org, "hasEmployees", &serde_json::json!(false));
        let after = fingerprint_of(&t, &org);
        set(&t, &org, "hasEmployees", &serde_json::json!(true));
        assert!(
            after != before || fingerprint_of(&t, &org) != after,
            "a field closing_input changes the fingerprint"
        );
    }
}
