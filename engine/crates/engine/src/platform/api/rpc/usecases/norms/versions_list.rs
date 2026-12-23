//! `norms.versions.list {code?, date?, asOf?}` — the history on a norm's card: the versions of the
//! legal norms from both layers (of one norm with `code`), withdrawn ones included, with their
//! `origin` (`BUILTIN` for the release, `USER` for the accountant). With `date`, only the version
//! in force on that date is returned (one per code, by the shared function). Each version carries
//! its `effect` on the state date, which is `asOf` or else the business date (діє зараз / діяло до
//! / діятиме з / не застосовується / замінено актом / перекрита вашою / вилучена), and `inForce`
//! (calculations take it on that date). It also carries its `basis` (нормативний акт / проєкт акта
//! / роз'яснення), the computed «діє по» `validTo` next to the stored `ownValidTo`, the intervals
//! in which calculations take it (`intervals`: a version without its own end under a temporary one
//! has two), the value formatted for the accountant `valueLabel` and what the caller may do with it
//! (`availableActions`: `withdraw` for a version of the accountant, `acceptBuiltin` for a built-in
//! one it overrides, disabled with the reason if the caller lacks write permission).

use chrono::NaiveDate;

use crate::actions::AvailableAction;
use crate::error::Result;
use crate::platform::ledger::norms::{
    NormEffect, NormVersion, NormVersionRow, Origin, in_force_intervals, in_force_on,
    with_effective_ends,
};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct NormsVersionsListInput {
        code: ["trim", "string"],
        date: "date",
        asOf: "date",
    }
}

pub struct NormsVersionsList;

impl Query for NormsVersionsList {
    const NAME: &'static str = "norms.versions.list";
    /// Anyone who has logged in can read the norms.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Версії норм законодавства";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("code", "Код норми"), ("asOf", "Стан на дату")];
    type Speed = crate::usecase::Fast;
    type Input = NormsVersionsListInput;
    type Output = Vec<NormVersionRow>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: NormsVersionsListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<NormVersionRow>> {
        let stored = ctx.norm_version_rows(input.code.as_deref())?;
        let on = match input.as_of {
            Some(d) => d.into_inner(),
            None => ctx.today(),
        };
        // For a version without its own end, the effective end is the day before the next version
        // calculations see.
        let all = with_effective_ends(stored.clone());
        let intervals = in_force_intervals(&stored);
        let in_force = in_force_of_codes(&stored, on);
        let withdraw = super::closed_months::write_refusal(ctx, "norms.versions.withdraw");
        let accept = super::closed_months::write_refusal(ctx, "norms.versions.acceptBuiltin");
        let row = |i: usize| -> NormVersionRow {
            let v = &all[i];
            let own = &stored[i];
            let mut row = NormVersionRow::of(v.clone(), &all, intervals[i].clone(), on);
            row.own_valid_to = own.valid_to;
            row.in_force = in_force.iter().any(|p| same_key(p, own));
            if let Some(def) = ctx.app().norm_def(&v.code) {
                row.value_label = def.format_value(&v.value);
            }
            if own.origin == Origin::User && !own.withdrawn {
                row.available_actions
                    .push(AvailableAction::of("withdraw", withdraw.clone()));
            }
            if row.effect.code == NormEffect::Overridden.code() {
                row.available_actions
                    .push(AvailableAction::of("acceptBuiltin", accept.clone()));
            }
            row
        };
        match input.date.map(|d| d.into_inner()) {
            None => Ok((0..all.len()).map(row).collect()),
            Some(date) => Ok(in_force_of_codes(&stored, date)
                .iter()
                .filter_map(|v| stored.iter().position(|p| same_key(p, v)))
                .map(row)
                .collect()),
        }
    }
}

/// Whether two versions are the same row of `pri_core_norm_versions`: code, «діє з», layer, kind of
/// basis.
fn same_key(a: &NormVersion, b: &NormVersion) -> bool {
    a.code == b.code && a.valid_from == b.valid_from && a.origin == b.origin && a.status == b.status
}

/// The version of each code in force on `on` ([`in_force_on`] over the stored versions of the
/// code; `stored` is sorted by code).
fn in_force_of_codes(stored: &[NormVersion], on: NaiveDate) -> Vec<NormVersion> {
    stored
        .chunk_by(|a, b| a.code == b.code)
        .filter_map(|of_code| in_force_on(of_code, on))
        .collect()
}
