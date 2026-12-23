//! Decomposing the sides of an entry on the write path. The analytics values that the writer and
//! the document give a side ([`GlEntry::from_line`], [`GlEntry::dr_analytics`],
//! [`GlEntry::dr_by_kind`]) become the row's subconto slots, cost object and set key. This happens
//! before the checks of the chart and before the class 8 transformation, which carries the cost
//! object and set of the function account into `origin_*`.
//!
//! An entry without values and without a block of the document is written as is: no read, no work.
//! The analytics of an organization at a date are read once per transaction; a set is inserted once
//! per transaction ([`super::seal::LedgerTx::dim_sets`]).

use std::borrow::Cow;
use std::sync::Arc;

use super::gl::{GlEntry, SideHints};
use super::registers::Recorder;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::analytics::DimSetKey;
use crate::platform::analytics::dim_set::{self, DimSet};
use crate::platform::analytics::resolve::{
    AnalyticsFinding, AnalyticsPort, OrgAnalytics, SideInput, port_of, resolve_side,
};
use crate::platform::ledger::accounts::Chart;

/// An entry with its sides resolved and the sets it needs stored.
pub(crate) struct ResolvedEntry<'e> {
    pub(crate) entry: Cow<'e, GlEntry>,
    /// The sets of the debit and of the credit to store (their keys are already on the entry).
    sets: [Option<DimSet>; 2],
}

/// Whether a side needs the rules of the organization: it has a value that no slot of the account
/// takes, or a document block whose required types are checked.
fn needs_rules(
    chart: &Chart,
    account: &str,
    hints: &crate::analytics::Analytics,
    block: bool,
) -> bool {
    block
        || hints.iter().any(|(ty, _)| {
            crate::platform::analytics::resolve::beyond_slots(chart, account, ty.as_str())
        })
}

/// What the decomposition of an entry found, or the entry resolved.
type Resolution<'e> = std::result::Result<ResolvedEntry<'e>, Vec<AnalyticsFinding>>;

/// The values of the debit of `e`, including those derived from its cost object
/// ([`GlEntry::dr_cost_object`]): for every enabled type with `derived_from_cost_object` that the
/// debit was not given, the value comes from `analytics_derived` of the object at `date` (no
/// record, no value; a type that may itself be a cost object is never derived, because the side
/// already has one). Types the rules do not allow on the account are not placed anywhere
/// ([`resolve_side`], step 4).
fn debit_values<'e>(
    read: &ReadCtx<'_>,
    org: Option<&OrgAnalytics>,
    (org_id, date): (&kernel::Id, chrono::NaiveDate),
    e: &'e GlEntry,
) -> Result<Cow<'e, crate::analytics::Analytics>> {
    let (true, Some(org), Some(object)) = (e.hints.dr_derived, org, e.dr_carrier) else {
        return Ok(Cow::Borrowed(&e.hints.dr));
    };
    let mut values = e.hints.dr.clone();
    for ty in org.derived_from_cost_object() {
        if values.get(ty.as_str()).is_some() || org.may_be_cost_object(ty.as_str()) {
            continue;
        }
        let at = crate::platform::analytics::derived::value_at(
            read,
            org_id,
            crate::typed::AnyItemRef(object),
            ty,
            date,
        )?;
        if let Some(value) = at {
            values.set(ty.clone(), value);
        }
    }
    Ok(Cow::Owned(values))
}

/// Decomposes both sides of `e` with `org`, its organization's analytics at its date (`None` if
/// none are needed or analytics is off).
fn resolve<'e>(
    read: &ReadCtx<'_>,
    port: Option<&AnalyticsPort>,
    org: Option<&OrgAnalytics>,
    chart: &Chart,
    e: &'e GlEntry,
    document: Option<&str>,
    at: (&kernel::Id, chrono::NaiveDate),
) -> Result<Resolution<'e>> {
    let h = &e.hints;
    let mut out = e.clone();
    out.hints = SideHints::default();
    let mut findings = Vec::new();
    let mut sets: [Option<DimSet>; 2] = [None, None];
    let dr_values = debit_values(read, org, at, e)?;
    let sides = [
        (
            &e.dr,
            dr_values.as_ref(),
            e.dr_carrier,
            h.dr_block.as_deref(),
        ),
        (&e.cr, &h.cr, e.cr_carrier, h.cr_block.as_deref()),
    ];
    for (i, (account, values, carrier, block)) in sides.into_iter().enumerate() {
        let subconto = if i == 0 {
            &mut out.dr_sub
        } else {
            &mut out.cr_sub
        };
        let side = SideInput {
            account,
            values,
            carrier,
            block,
            document,
        };
        match resolve_side(read, port, org, chart, side, subconto)? {
            Ok(r) => {
                let key = r.set.as_ref().map(DimSet::key);
                if i == 0 {
                    out.dr_carrier = r.carrier;
                    out.dr_dims = key.or(e.dr_dims);
                } else {
                    out.cr_carrier = r.carrier;
                    out.cr_dims = key.or(e.cr_dims);
                }
                sets[i] = r.set;
            }
            Err(f) => findings.extend(f),
        }
    }
    // The replaced account of a correction of the prior years (or the function account a writer
    // named): its cost object, never a set of a correction.
    if let Some(origin) = out.origin.as_mut()
        && (!h.origin.is_empty() || h.origin_block.is_some())
    {
        let side = SideInput {
            account: &origin.account,
            values: &h.origin,
            carrier: origin.carrier,
            block: h.origin_block.as_deref(),
            document,
        };
        let mut sub = origin.sub.clone();
        match resolve_side(read, port, org, chart, side, &mut sub)? {
            Ok(r) => {
                origin.sub = sub;
                origin.carrier = r.carrier;
            }
            Err(f) => findings.extend(f),
        }
    }
    if !findings.is_empty() {
        return Ok(Err(findings));
    }
    Ok(Ok(ResolvedEntry {
        entry: Cow::Owned(out),
        sets,
    }))
}

impl ReadCtx<'_> {
    /// The entry `e` of `recorder` with its sides resolved, as the write would store it (the sets
    /// are not stored). `None` if the decomposition rejects it (the write reports why).
    pub(crate) fn resolved_entry<'e>(
        &self,
        recorder: &Recorder,
        e: &'e GlEntry,
        chart: &Chart,
    ) -> Result<Option<Cow<'e, GlEntry>>> {
        if !has_hints(e) {
            return Ok(Some(Cow::Borrowed(e)));
        }
        let port = port_of(self.app());
        let org = match port {
            Some(p) if entry_needs_rules(chart, e) => {
                let date = entry_date(e, recorder);
                Some(OrgAnalytics::read(self, p, &recorder.org, date)?)
            }
            _ => None,
        };
        let at = (&recorder.org, entry_date(e, recorder));
        Ok(resolve(self, port, org.as_ref(), chart, e, None, at)?
            // saturate: the write would not store a row that the decomposition rejects; the write
            // itself reports the findings (`report_side_findings`)
            .ok()
            .map(|r| r.entry))
    }
}

/// Whether the entry has anything to decompose.
fn has_hints(e: &GlEntry) -> bool {
    let h = &e.hints;
    h.invalid_kind.is_some()
        || !h.dr.is_empty()
        || !h.cr.is_empty()
        || h.dr_block.is_some()
        || h.cr_block.is_some()
        || h.dr_derived
        || (e.origin.is_some() && (!h.origin.is_empty() || h.origin_block.is_some()))
}

/// Whether a side of the entry needs the rules of the organization.
fn entry_needs_rules(chart: &Chart, e: &GlEntry) -> bool {
    let h = &e.hints;
    h.dr_derived
        || needs_rules(chart, e.dr.code(), &h.dr, h.dr_block.is_some())
        || needs_rules(chart, e.cr.code(), &h.cr, h.cr_block.is_some())
        || e.origin.as_ref().is_some_and(|o| {
            needs_rules(chart, o.account.code(), &h.origin, h.origin_block.is_some())
        })
}

impl WriteCtx<'_> {
    /// Decomposes the sides of `e` when it is written (see the module doc): returns the entry to
    /// write and stores the sets it names. Rejections are reported under their rule: a field error
    /// of the document block (1001), or an internal error for a derived writer.
    pub(crate) fn resolve_entry<'e>(
        &mut self,
        recorder: &Recorder,
        source: &str,
        e: &'e GlEntry,
        chart: &Chart,
    ) -> Result<Cow<'e, GlEntry>> {
        if let Some(bad) = &e.hints.invalid_kind {
            return Err(Error::internal(format!(
                "проводка Дт {} Кт {}: {bad}",
                e.dr.code(),
                e.cr.code()
            )));
        }
        // The values by kind were placed in the slots of the account the entry had then: an account
        // changed after is an error of the program, never empty slots.
        for (placed, account) in [
            (&e.hints.dr_placed, e.dr.code()),
            (&e.hints.cr_placed, e.cr.code()),
        ] {
            if let Some(p) = placed
                && p != account
            {
                return Err(Error::internal(format!(
                    "проводка Дт {} Кт {}: значення за видом розміщено в аналітиці рахунку {p}, а рахунок сторони — {account}; рахунок задають до значень за видом",
                    e.dr.code(),
                    e.cr.code()
                )));
            }
        }
        let app = self.app();
        let port = port_of(app);
        // A posting of a document (not a closing step, not a calculator): a type required on an
        // account is checked on every entry, even for a document without a block.
        let derived = app.closing_steps().iter().any(|s| s.code() == source)
            || !self.integrity_state().ledger.scopes.is_empty();
        let date = entry_date(e, recorder);
        let org = match port {
            Some(p) if entry_needs_rules(chart, e) || !derived => {
                Some(self.org_analytics(p, recorder, date)?)
            }
            _ => None,
        };
        let kept = !derived && org.as_deref().is_some_and(|o| !o.is_off());
        if !has_hints(e) && !kept {
            return Ok(Cow::Borrowed(e));
        }
        let document = match kept {
            true => self
                .entry_document_type(&recorder.id)?
                .and_then(|t| app.document_meta(&t).map(|m| m.label.clone())),
            false => None,
        };
        let resolution = {
            let read = self.read();
            let at = (&recorder.org, date);
            match resolve(
                &read,
                port,
                org.as_deref(),
                chart,
                e,
                document.as_deref(),
                at,
            )? {
                Ok(r) => Ok((r.entry.into_owned(), r.sets)),
                Err(findings) => Err(findings),
            }
        };
        match resolution {
            Ok((entry, sets)) => {
                for set in sets.iter().flatten() {
                    self.store_dim_set(set)?;
                }
                Ok(Cow::Owned(entry))
            }
            Err(findings) => {
                self.report_side_findings(recorder, source, e, findings)?;
                // A finding under a rule that only records lets the entry go as the writer built
                // it, without the values it refused.
                let mut plain = e.clone();
                plain.hints = SideHints::default();
                Ok(Cow::Owned(plain))
            }
        }
    }

    /// The document type of the recorder of an entry (`None` if it is not a document). It comes
    /// from memory for a document that the pipeline moves ([`WriteCtx::recorder_type`]) or that was
    /// already looked up in the transaction (`LedgerTx::recorder_types`), otherwise from one read
    /// per recorder and transaction, not one per entry.
    fn entry_document_type(&mut self, recorder: &kernel::Id) -> Result<Option<String>> {
        if let Some(ty) = self.integrity_state().ledger.recorder_types.get(recorder) {
            return Ok(Some(ty.clone()));
        }
        let ty = self.recorder_type(recorder)?;
        if let Some(ty) = &ty {
            self.note_recorder_type(recorder, ty);
        }
        Ok(ty)
    }

    /// The analytics of the organization of `recorder` at `date`, read once per transaction.
    fn org_analytics(
        &mut self,
        port: &AnalyticsPort,
        recorder: &Recorder,
        date: chrono::NaiveDate,
    ) -> Result<Arc<OrgAnalytics>> {
        let key = (recorder.org, date);
        if let Some(found) = self.integrity_state().ledger.analytics.get(&key) {
            return Ok(found.clone());
        }
        let read = OrgAnalytics::read(&self.read(), port, &recorder.org, date)?;
        let read = Arc::new(read);
        self.integrity_state()
            .ledger
            .analytics
            .insert(key, read.clone());
        Ok(read)
    }

    /// Stores a set once per transaction (`INSERT … ON CONFLICT DO NOTHING`).
    fn store_dim_set(&mut self, set: &DimSet) -> Result<DimSetKey> {
        let key = set.key();
        if self.integrity_state().ledger.dim_sets.contains(&key) {
            return Ok(key);
        }
        dim_set::store(self.conn(), set)?;
        self.integrity_state().ledger.dim_sets.push(key);
        Ok(key)
    }

    /// Reports the rejections of the decomposition grouped by rule: one error per rule with all its
    /// fields (1001 for a document, an internal error for a derived writer).
    fn report_side_findings(
        &mut self,
        recorder: &Recorder,
        source: &str,
        e: &GlEntry,
        findings: Vec<AnalyticsFinding>,
    ) -> Result<()> {
        let closing_step = self
            .app()
            .closing_steps()
            .iter()
            .any(|s| s.code() == source);
        let derived = closing_step || !self.integrity_state().ledger.scopes.is_empty();
        let date = entry_date(e, recorder);
        let mut rules: Vec<&'static str> = findings.iter().map(|f| f.rule).collect();
        rules.sort_unstable();
        rules.dedup();
        for rule in rules {
            let mine: Vec<&AnalyticsFinding> = findings.iter().filter(|f| f.rule == rule).collect();
            let text = mine
                .iter()
                .map(|f| f.text.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            let details = serde_json::json!({
                "line": e.line_no,
                "source": source,
                "fields": mine.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>(),
            });
            let finding = crate::platform::integrity::Finding::new(text.clone())
                .org(recorder.org)
                .document(recorder.id)
                .at(date)
                .key(details.clone())
                .details(details);
            let error = if derived {
                Error::internal(text)
            } else {
                Error::Validation {
                    messages: mine
                        .iter()
                        .map(|f| f.field_error().with_code(rule))
                        .collect(),
                }
            };
            self.write_rule_violation(rule, finding, error)?;
        }
        Ok(())
    }
}

/// The ledger date of `e`: that of the entry's moment (set by a calculator or a closing step) or of
/// its recorder ([`GlEntry::moment`]).
fn entry_date(e: &GlEntry, recorder: &Recorder) -> chrono::NaiveDate {
    match e.moment {
        Some(m) => m.date,
        None => recorder.moment.date,
    }
}
