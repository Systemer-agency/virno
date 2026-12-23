//! The rules in force on a date, read from the dated norms of `pri_core_norm_versions`
//! ([`crate::model::norms`]).

use chrono::NaiveDate;
use engine::norms::{Gather, Halt, NormOn, NormSource, gather};
use engine::prelude::*;

use crate::domain::rules::{DeadlineBases, DeadlineRules, PenaltySchedule, Regime, citation};
use engine::NormVersion;

/// The article of a version, for the texts shown to the accountant ([`citation`]).
fn article<T>(v: Option<(T, NormVersion)>) -> Option<String> {
    v.map(|(_, v)| citation(&v.legal_ref).to_string())
}
use crate::model::norms::{
    BUYER_DAYS_GENERAL, BUYER_DAYS_MARTIAL, CONSOLIDATED_DAYS, CREDIT_DAYS,
    CREDIT_LAST_DAY_TRANSITIONAL, GENERAL_SECOND, MARTIAL_FIRST, MARTIAL_SECOND, MAX_DAYS,
    PENALTY_GENERAL, PENALTY_GENERAL_END_DAYS, PENALTY_MARTIAL, PENALTY_ZERO_CAP,
    PENALTY_ZERO_RATE, REGIME,
};

impl DeadlineRules {
    /// The codes of the deadline norms read through the check, which covers both «не задано» and
    /// «не діє» (what a rule that reads the rules declares, `RuleMeta::reads_norms`); the others
    /// are read as versions.
    pub const NORMS: [&'static str; 13] = [
        REGIME.code(),
        GENERAL_SECOND.code(),
        PENALTY_GENERAL_END_DAYS.code(),
        MARTIAL_FIRST.code(),
        MARTIAL_SECOND.code(),
        CREDIT_DAYS.code(),
        BUYER_DAYS_MARTIAL.code(),
        MAX_DAYS.code(),
        BUYER_DAYS_GENERAL.code(),
        CONSOLIDATED_DAYS.code(),
        PENALTY_ZERO_RATE.code(),
        PENALTY_ZERO_CAP.code(),
        CREDIT_LAST_DAY_TRANSITIONAL.code(),
    ];

    /// The rules for a document dated `on`; a norm without a version gives «Норму … не задано».
    pub fn load(ctx: &dyn engine::BoundedReads, on: NaiveDate) -> Result<Self> {
        Ok(Self::read(ctx, on)?.required()?.into_value())
    }

    /// [`DeadlineRules::load`] as a dated fact: the gap of the first norm «не задано» is a
    /// variant (a rule of the books reads it through the check).
    pub fn read<S: NormSource + ?Sized>(src: &S, on: NaiveDate) -> Result<NormOn<Self>> {
        gather(src, on, |g| Self::gathered(g, on))
    }

    fn gathered<S: NormSource + ?Sized>(
        g: &mut Gather<'_, S>,
        on: NaiveDate,
    ) -> std::result::Result<Self, Halt> {
        let ctx = g.reads();
        // The regime on the date of the document, with a version for every day from 01.01.2011:
        // GENERAL; MARTIAL_2022 for the documents of 01.02–31.05.2022 (пп. 69.1 підрозд. 10
        // розд. XX ПКУ: registered without liability by 15.07.2022); GENERAL again from 01.06.2022;
        // MARTIAL from 16.01.2023 (п. 89 підрозд. 2 розд. XX ПКУ). A date without a version is a
        // gap in the data, never the general regime.
        let regime = match REGIME.version(ctx, on)? {
            Some((regime, _)) => regime,
            None => {
                let d = REGIME.def();
                return Err(g.unset(d.code, d.label, on));
            }
        };
        let martial_on = on;
        // This is the scale in force on the date of the document; without one there is no penalty.
        // The documents of 01.02–31.05.2022 have the deadline of п. 201.10, and the program charges
        // no penalty on them (`TRANSITIONAL_NOTE`).
        let penalties = match regime {
            Regime::Martial => PENALTY_MARTIAL.version(ctx, martial_on)?,
            Regime::General => PENALTY_GENERAL.version(ctx, on)?,
            Regime::Transitional2022 => None,
        }
        .map(|(rows, v)| PenaltySchedule::of(&rows, &v.legal_ref))
        .transpose()?;
        let penalties = match (regime, penalties) {
            (Regime::General, Some(p)) => Some(p.ending(g.maybe_on(PENALTY_GENERAL_END_DAYS, on)?)),
            (_, p) => p,
        };
        // These are the later redactions of the general scale: a registration is fined by the one
        // in force on its day (п. 11 підрозд. 10 розд. XX ПКУ; a provisional decision).
        let later_scales = match (regime, &penalties) {
            (Regime::General, Some(_)) => later_general_scales(ctx, on)?,
            _ => Vec::new(),
        };
        // The martial law deadlines did not exist before 16.01.2023 (п. 89 підрозд. 2 розд. XX ПКУ,
        // Закон № 2876-IX): if they are not in force on the day they are read, the general
        // deadlines apply.
        let martial = match regime {
            Regime::Martial => g
                .maybe_on(MARTIAL_FIRST, martial_on)?
                .zip(g.maybe_on(MARTIAL_SECOND, martial_on)?),
            Regime::General | Regime::Transitional2022 => None,
        };
        let mut rules = DeadlineRules {
            regime,
            martial,
            general_second: g.maybe_on(GENERAL_SECOND, on)?,
            penalties,
            later_scales,
            max_days: g.maybe_on(MAX_DAYS, on)?,
            // A whole number of days, checked when written (`NORM_DEFS`): no fallback.
            credit_days: g.get_on(CREDIT_DAYS, on)?,
            // The cap of п. 80 підрозд. 2 розд. XX is a norm for the documents of
            // 03.12.2017–31.12.2021 only; on another date it does not apply («не діє», not «не
            // задано»).
            credit_last_day: g.maybe_on(CREDIT_LAST_DAY_TRANSITIONAL, on)?,
            buyer_days: match regime {
                Regime::General | Regime::Transitional2022 => g.maybe_on(BUYER_DAYS_GENERAL, on)?,
                Regime::Martial => g.maybe_on(BUYER_DAYS_MARTIAL, martial_on)?,
            },
            // If it is not in force on the date, the ordinary deadline applies
            // (`DeadlineRules::deadline`).
            consolidated_days: g.maybe_on(CONSOLIDATED_DAYS, on)?,
            consolidated: false,
            zero_rate: None,
            bases: DeadlineBases::default(),
        };
        // The articles come from the same versions the values are read from (the deadline and its
        // norm are one dated record); п. 201.10 ПКУ sets both halves of the general regime.
        let general = article(GENERAL_SECOND.version(ctx, on)?);
        rules.bases = DeadlineBases {
            first_half: match regime {
                Regime::Martial => article(MARTIAL_FIRST.version(ctx, martial_on)?),
                Regime::General | Regime::Transitional2022 => general.clone(),
            },
            second_half: match regime {
                Regime::Martial => article(MARTIAL_SECOND.version(ctx, martial_on)?),
                Regime::General | Regime::Transitional2022 => general,
            },
            consolidated: article(CONSOLIDATED_DAYS.version(ctx, on)?),
            buyer: match regime {
                Regime::General | Regime::Transitional2022 => {
                    article(BUYER_DAYS_GENERAL.version(ctx, on)?)
                }
                Regime::Martial => article(BUYER_DAYS_MARTIAL.version(ctx, martial_on)?),
            },
            zero_rate: None,
        };
        // п. 120-1.1 абз. 7 ПКУ (Закон № 466-IX, з 23.05.2020): the penalty by volume is read on
        // the registration deadline, the day of the breach («строк реєстрації сплив до 23.05.2020 —
        // 0,00»); before the law that introduced it there is no such penalty.
        let breach = rules.deadline(on);
        rules.zero_rate = match (
            g.maybe_on(PENALTY_ZERO_RATE, breach)?,
            g.maybe_on(PENALTY_ZERO_CAP, breach)?,
        ) {
            (Some(rate), Some(cap)) => Some((rate.decimal(), Amount::new(cap.decimal()))),
            (Some(_), None) | (None, Some(_)) | (None, None) => None,
        };
        rules.bases.zero_rate = article(PENALTY_ZERO_RATE.version(ctx, breach)?);
        Ok(rules)
    }
}

/// The redactions of the general scale of п. 120-1.1 ПКУ that start after `on`, oldest first. Each
/// is read on its first day (the version in force then, the accountant's taking precedence over the
/// built-in one).
fn later_general_scales(
    ctx: &dyn engine::BoundedReads,
    on: NaiveDate,
) -> Result<Vec<(NaiveDate, PenaltySchedule)>> {
    let mut starts: Vec<NaiveDate> = PENALTY_GENERAL
        .versions(ctx)?
        .into_iter()
        .map(|v| v.valid_from)
        .filter(|from| *from > on)
        .collect();
    starts.sort();
    starts.dedup();
    let mut out = Vec::new();
    for from in starts {
        if let Some((rows, v)) = PENALTY_GENERAL.version(ctx, from)?
            && v.valid_from == from
        {
            out.push((
                from,
                PenaltySchedule::of(&rows, &v.legal_ref)?
                    .ending(PENALTY_GENERAL_END_DAYS.on(ctx, from)?),
            ));
        }
    }
    Ok(out)
}
