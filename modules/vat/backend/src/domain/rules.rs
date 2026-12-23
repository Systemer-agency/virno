//! Pure regulatory rules of the module: the registration deadlines of tax invoices under the
//! martial-law and general regimes, the penalties for late registration (ПКУ ст. 120-1), the
//! 1095-day registration limit, the 365-day tax credit term (п. 198.6 ПКУ), the term for
//! adjustments that the buyer registers and the thresholds of the ERPN simulator. The values are
//! dated norms of `pri_core_norm_versions` ([`crate::model::norms`]), read for the date of the
//! document by [`DeadlineRules::load`] ([`crate::queries::rules`]); those of the simulator are in
//! `crate::invoices::registers::erpn::demo_model::simulator_model`.

use chrono::{Datelike, Duration, NaiveDate};
use engine::prelude::*;
use kernel::{Days, Percent};

/// What the penalty for late registration of a document is computed on (п. 120-1.1 ПКУ): the scale
/// applied to its VAT, its volume (2 % of the supply without VAT, at most the cap, абз. 7–12), or
/// the larger of the two. These are the variants of the norm `vat.late_penalty_min_base`
/// (`crate::model::norms::MIN_BASE_PENALTY`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PenaltyBase {
    /// A share of the VAT that depends on the delay (п. 120-1.1 абз. 2–6; п. 90 підрозд. 2
    /// розд. XX).
    Vat,
    /// 2 % of the volume of the supply without VAT, at most 1 020 грн (п. 120-1.1 абз. 7–12).
    Volume,
    /// The larger of [`Self::Vat`] and [`Self::Volume`]. This is a temporary reading for the
    /// consolidated tax invoice on the excess of the base over the actual price drawn up from
    /// 28.11.2026, while п. 120-1.1 still names «абзац одинадцятий» of п. 201.4, which Закон
    /// № 5064-IX renumbered (a provisional decision: a forecast that never understates the
    /// penalty).
    LargerOfTwo,
}

/// Regime of the registration deadlines: the variants of the norm `vat.reg_deadline_regime`
/// (`crate::model::norms::REGIME`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
#[code_enum(closed)]
pub enum Regime {
    /// Martial law (п. 89, 90 підрозд. 2 розд. XX ПКУ, Закон № 2876-IX, for documents drawn up
    /// from 16.01.2023): 1–15 → the 5th, 16–31 → the 18th of the next month (days are
    /// parameters), penalties 2/5/10/15/25 %.
    #[value(
        code = "MARTIAL",
        label = "воєнний стан (п. 89 підрозд. 2 розд. XX ПКУ)"
    )]
    Martial,
    /// Documents drawn up from 01.02.2022 to 31.05.2022 (`MARTIAL_2022`) carry no liability if
    /// registered by 15.07.2022, the consolidated ones of п. 198.5, 199.1 ПКУ by 20.07.2022
    /// (пп. 69.1 підрозд. 10 розд. XX ПКУ, Закон № 2836-IX). The program shows the deadline of
    /// п. 201.10 ПКУ and computes no penalty ([`TRANSITIONAL_NOTE`]).
    #[value(
        code = "MARTIAL_2022",
        label = "ПН/РК, складені 01.02–31.05.2022 (пп. 69.1 підрозд. 10 розд. XX ПКУ)"
    )]
    Transitional2022,
    /// General (п. 201.10 ПКУ): 1–15 → the last day of the same month, 16–31 → the 15th of the
    /// next month.
    #[value(code = "GENERAL", label = "загальний (п. 201.10 ПКУ)")]
    General,
}

/// Remark shown for the documents drawn up from 01.02.2022 to 31.05.2022.
pub const TRANSITIONAL_NOTE: &str = "ПН і РК, складені з 01.02.2022 по 31.05.2022, можна було зареєструвати без відповідальності до 15.07.2022 (зведені за п. 198.5 і 199.1 ПКУ — до 20.07.2022; пп. 69.1 підрозд. 10 розд. XX ПКУ). Програма штраф за такими документами не розраховує — якщо їх зареєстровано пізніше, перевірте штраф п. 120-1.1 ПКУ вручну";

/// One row of a penalty schedule: delays from `from_days` (inclusive) to the next row are fined
/// `rate` of the VAT amount; the last row has no end unless `to_days` (inclusive) names one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PenaltyBucket {
    pub from_days: u32,
    pub to_days: Option<u32>,
    pub rate: Percent,
}

/// Note shown when the delay is past the last row of the scale in that version.
pub const SCALE_END_NOTE: &str = "У редакції ПКУ 01.01–02.12.2017 шкала п. 120-1.1 закінчується затримкою 365 днів: податкову накладну можна було зареєструвати лише протягом 365 днів від дати виникнення податкових зобов'язань (п. 201.10). Штраф за цією шкалою не рахується; за відсутність реєстрації — п. 120-1.2 ПКУ (50 % за рішенням перевірки)";

/// Penalty schedule: the rows of one version of the penalty norm-list
/// ([`crate::model::norms::PenaltyRow`]) in ascending order of `from_days`, with the article of the
/// same version. A rate and the paragraph that sets it are one dated record (п. 90 підрозд. 2
/// розд. XX ПКУ under martial law, п. 120-1.1 ПКУ in the general regime).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PenaltySchedule {
    pub buckets: Vec<PenaltyBucket>,
    /// The article of the version the rows come from ([`citation`] of its reference); empty if the
    /// version names none.
    pub basis: String,
}

/// The citation of the article of a norm version, for a text shown to the accountant: the reference
/// up to its explanation («п. 120-1.1 ПКУ (ред. 01.01.2017): останній рядок …» → «п. 120-1.1 ПКУ»,
/// «ПКУ п. 89 підрозд. 2 розд. XX абз. 4 (доповнено …)» → «ПКУ п. 89 підрозд. 2 розд. XX абз. 4»).
pub fn citation(legal_ref: &str) -> &str {
    // The shortest head before an explanation; a reference without one is the citation itself.
    let head = [" (", ":", ";"]
        .iter()
        .filter_map(|sep| legal_ref.split_once(sep).map(|(head, _)| head))
        .min_by_key(|head| head.len());
    match head {
        Some(h) => h.trim(),
        None => legal_ref.trim(),
    }
}

impl PenaltySchedule {
    /// Builds the schedule from the rows of a version: the percents become shares, and the rows are
    /// ordered by their start. An empty list or two rows with the same start is an error in the
    /// data. `basis` is the article of the version ([`citation`]).
    pub fn of(rows: &[crate::model::norms::PenaltyRow], basis: &str) -> Result<Self> {
        let mut buckets: Vec<PenaltyBucket> = rows
            .iter()
            .map(|r| PenaltyBucket {
                from_days: r.from_days,
                to_days: None,
                rate: r.percent,
            })
            .collect();
        buckets.sort_by_key(|b| b.from_days);
        if buckets.is_empty() || buckets.windows(2).any(|w| w[0].from_days == w[1].from_days) {
            return Err(Error::internal(
                "шкала штрафів: порожня або має два рядки з однаковою затримкою",
            ));
        }
        Ok(PenaltySchedule {
            buckets,
            basis: citation(basis).to_string(),
        })
    }

    /// The same scale with its last row ending at `end` days (inclusive), taken from the norm
    /// `vat.late_penalty_general_end_days` on the date of the scale; `None` means no end.
    #[must_use]
    pub fn ending(mut self, end: Option<u32>) -> Self {
        if let Some(last) = self.buckets.last_mut() {
            last.to_days = end;
        }
        self
    }

    /// Penalty rate for a delay in days: the rate of the last row whose start the delay has
    /// reached. It is zero when not late, below the first row, or beyond the end of the scale
    /// ([`Self::beyond_end`]).
    pub fn rate_for(&self, days_late: i64) -> Percent {
        if days_late <= 0 || self.beyond_end(days_late) {
            return Percent::ZERO;
        }
        self.buckets
            .iter()
            .rev()
            .find(|b| i64::from(b.from_days) <= days_late)
            // saturate: a lateness under the first band has no penalty
            .map_or(Percent::ZERO, |b| b.rate)
    }

    /// Whether the delay is beyond the end of the last row reached: the redaction names no
    /// penalty for it (not a penalty of 0 %).
    pub fn beyond_end(&self, days_late: i64) -> bool {
        self.buckets
            .iter()
            .rev()
            .find(|b| i64::from(b.from_days) <= days_late)
            .and_then(|b| b.to_days)
            .is_some_and(|to| days_late > i64::from(to))
    }
}

/// Deadline rules in force on a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeadlineRules {
    pub regime: Regime,
    /// Days of the next month for documents dated 1–15 and 16–31 (martial regime); `None` in the
    /// general regime.
    pub martial: Option<(u32, u32)>,
    /// Day of the next month for documents dated 16–31 (general regime); `None` if the rule is not
    /// in force on the date (before 01.01.2017 a different term applied, which the program does not
    /// compute: [`Self::supported`] is false).
    pub general_second: Option<u32>,
    /// The penalty scale on the date of the document; `None` means no penalty, because the norm is
    /// not in force on that date (п. 35 підрозд. 2 розд. XX ПКУ, documents drawn up before
    /// 01.10.2015). The martial-law scale of п. 90 also goes by the date of the document.
    pub penalties: Option<PenaltySchedule>,
    /// The later versions of the general scale of п. 120-1.1 ПКУ (from the day after the date of
    /// the document), oldest first. A document of the general regime is penalized by the version in
    /// force on the day of its registration (п. 11 підрозд. 10 розд. XX ПКУ: «у розмірах,
    /// передбачених законом, чинним на день прийняття рішень»; the registration is the nearest
    /// known day, a provisional decision). Empty in the martial-law regime.
    pub later_scales: Vec<(NaiveDate, PenaltySchedule)>,
    /// Registration is impossible after this many days from the date of the tax invoice (for an
    /// adjustment, of the tax invoice it adjusts, п. 192.1 абз. 2 ПКУ); `None` if there is no limit
    /// on the date (before 01.01.2017).
    pub max_days: Option<Days>,
    /// The tax credit by a supplier's tax invoice / adjustment is lost after this many days from
    /// its date (п. 198.6 ПКУ).
    pub credit_days: Days,
    /// The last day of the right to the tax credit for a document drawn up before 01.01.2022
    /// (п. 80 підрозд. 2 розд. XX ПКУ: 365 days from 01.01.2022, at most `credit_days`).
    pub credit_last_day: Option<NaiveDate>,
    /// For documents without VAT (zero rate, exempt), the penalty as a share of the volume of
    /// supply, and its cap; `None` if not in force on the date (п. 120-1.1 абз. 7 ПКУ, from
    /// 23.05.2020).
    pub zero_rate: Option<(Decimal, Amount)>,
    /// Days the buyer has to register a decreasing adjustment after receiving it. `None` if not in
    /// force on the date (before 01.01.2018): there is no term and no penalty.
    pub buyer_days: Option<Days>,
    /// Calendar days within which a consolidated tax invoice of п. 198.5 / п. 199.1 ПКУ (or an
    /// adjustment of it) is registered, counted after the last day of the month it is drawn up in
    /// (п. 201.10 ПКУ, Закон № 466-IX, from 23.05.2020; п. 89 підрозд. 2 розд. XX does not change
    /// it). `None` if the parameter is not in force on the date: the ordinary deadline then
    /// applies.
    pub consolidated_days: Option<Days>,
    /// Whether the rules are those of a consolidated tax invoice of п. 198.5 / п. 199.1 ПКУ or of
    /// an adjustment of it ([`Self::consolidated`]): [`Self::deadline`] is then
    /// [`Self::consolidated_deadline`].
    pub consolidated: bool,
    /// The articles of the versions the deadlines and the penalty by the volume were read from
    /// ([`citation`]), for the texts to the accountant ([`Self::deadline_basis`],
    /// [`Self::penalty_basis`]).
    pub bases: DeadlineBases,
}

/// The articles of the norm versions behind [`DeadlineRules`] ([`citation`]); `None` if a norm has
/// no version on the date (or the rule has no separate record).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeadlineBases {
    /// The deadline day of a document of the 1st–15th: the martial-law norm (п. 89 підрозд. 2
    /// розд. XX ПКУ); in the general regime it is the same paragraph as for the 16th–31st
    /// (п. 201.10 ПКУ sets both).
    pub first_half: Option<String>,
    /// The deadline day of a document of the 16th–31st.
    pub second_half: Option<String>,
    /// The days of a consolidated tax invoice of п. 198.5 / п. 199.1 ПКУ.
    pub consolidated: Option<String>,
    /// The buyer's days for a decreasing adjustment.
    pub buyer: Option<String>,
    /// The penalty by the volume of the supply (п. 120-1.1 абз. 7–12 ПКУ).
    pub zero_rate: Option<String>,
}

impl DeadlineRules {
    /// Whether the program computes the deadline and the penalty (not for the transitional
    /// period of 2022).
    pub fn supported(&self) -> bool {
        self.regime != Regime::Transitional2022
            && (self.martial.is_some() || self.general_second.is_some())
    }

    /// The same rules for a consolidated tax invoice of п. 198.5 / п. 199.1 ПКУ or an adjustment
    /// of it (`yes`): their deadline is [`Self::consolidated_deadline`] in every regime.
    pub fn consolidated(mut self, yes: bool) -> Self {
        self.consolidated = yes;
        self
    }

    /// The registration deadline (inclusive) of a consolidated tax invoice of п. 198.5 / п. 199.1
    /// ПКУ, or of an adjustment of it, dated `date`: «протягом 20 календарних днів, що настають за
    /// останнім календарним днем місяця, в якому вони складені» (п. 201.10 ПКУ, ред. Закону
    /// № 466-IX). The martial-law deadlines of п. 89 підрозд. 2 розд. XX name only the tax invoices
    /// and adjustments of 1–15 and 16–31 and the buyer's decreasing adjustments. `None` when the
    /// parameter is not in force on the date.
    pub fn consolidated_deadline(&self, date: NaiveDate) -> Option<NaiveDate> {
        self.consolidated_days
            .map(|days| Period::of(date).last_day() + Duration::days(days.get()))
    }

    /// Registration deadline of a tax invoice / adjustment dated `date` (inclusive).
    pub fn deadline(&self, date: NaiveDate) -> NaiveDate {
        if self.consolidated
            && let Some(d) = self.consolidated_deadline(date)
        {
            return d;
        }
        let first_half = date.day() <= 15;
        let next = Period::of(date).next();
        let day_of_next = |day: u32| -> NaiveDate {
            let day = day.clamp(1, next.days());
            // saturate: the day is clamped to the month (the line above): always a date
            NaiveDate::from_ymd_opt(next.year(), next.month(), day).unwrap_or(next.last_day())
        };
        match (self.martial, first_half) {
            (Some((first, _)), true) => day_of_next(first),
            (Some((_, second)), false) => day_of_next(second),
            (None, true) => Period::of(date).last_day(),
            (None, false) => match self.general_second {
                Some(day) => day_of_next(day),
                // The program has no rule for this date (not supported), so this is the date of the
                // document itself.
                None => date,
            },
        }
    }

    /// Registration deadline of a decreasing adjustment by the buyer: `received` + 15 days
    /// (п. 201.10 ПКУ), 18 days under martial law (п. 89 підрозд. 2 розд. XX ПКУ; inclusive).
    pub fn buyer_deadline(&self, received: NaiveDate) -> NaiveDate {
        match self.buyer_days {
            Some(days) => received + Duration::days(days.get()),
            None => received,
        }
    }

    /// The article of the norm for the deadline of a document dated `date` ([`Self::deadline`], or
    /// [`Self::buyer_deadline`] for the buyer): it follows the same branch as the deadline.
    pub fn deadline_basis(&self, date: NaiveDate, buyer: bool) -> Option<&str> {
        let b = &self.bases;
        fn of(s: &Option<String>) -> Option<&str> {
            s.as_deref().filter(|s| !s.is_empty())
        }
        if buyer {
            return self.buyer_days.and(of(&b.buyer));
        }
        if self.consolidated && self.consolidated_days.is_some() {
            return of(&b.consolidated);
        }
        if date.day() <= 15 {
            of(&b.first_half)
        } else {
            of(&b.second_half)
        }
    }

    /// The article of the penalty that [`Self::penalty`] gives for the same arguments: that of the
    /// scale version applied to the delay (its rows and its article are one record) or of the
    /// penalty by the volume. For the larger of the two, it is the article of whichever is larger;
    /// `None` if there is no penalty.
    pub fn penalty_basis(
        &self,
        date: NaiveDate,
        registered_on: NaiveDate,
        vat: Amount,
        base: Amount,
        by: PenaltyBase,
    ) -> Option<&str> {
        if !self.supported() || self.days_late(date, registered_on) <= 0 {
            return None;
        }
        let by = match by {
            _ if vat.is_zero() => PenaltyBase::Volume,
            PenaltyBase::LargerOfTwo => {
                let volume = self.penalty(date, registered_on, vat, base, PenaltyBase::Volume);
                let scale = self.penalty(date, registered_on, vat, base, PenaltyBase::Vat);
                if volume >= scale {
                    PenaltyBase::Volume
                } else {
                    PenaltyBase::Vat
                }
            }
            by @ (PenaltyBase::Vat | PenaltyBase::Volume) => by,
        };
        let basis = match by {
            PenaltyBase::Vat => self.scale_on(registered_on).map(|s| s.basis.as_str()),
            PenaltyBase::Volume | PenaltyBase::LargerOfTwo => {
                self.zero_rate.and(self.bases.zero_rate.as_deref())
            }
        };
        basis.filter(|s| !s.is_empty())
    }

    /// Days of delay of a registration on `registered_on` (0 when on time).
    pub fn days_late(&self, date: NaiveDate, registered_on: NaiveDate) -> i64 {
        (registered_on - self.deadline(date)).num_days().max(0)
    }

    /// The penalty (ст. 120-1 ПКУ) for registering on `registered_on` a document dated `date` with
    /// `vat` and the volume of supply without VAT `base`, computed according to `by`: a share of
    /// the VAT that depends on the delay; for a document without VAT (zero rate, exempt supplies)
    /// and for [`PenaltyBase::Volume`], 2 % of the volume, at most 1 020 грн (п. 120-1.1 абз. 7–12
    /// ПКУ); for [`PenaltyBase::LargerOfTwo`], the larger of the two. There is no penalty for the
    /// transitional period of 2022 ([`TRANSITIONAL_NOTE`]).
    pub fn penalty(
        &self,
        date: NaiveDate,
        registered_on: NaiveDate,
        vat: Amount,
        base: Amount,
        by: PenaltyBase,
    ) -> Amount {
        if !self.supported() {
            return Amount::ZERO;
        }
        let days = self.days_late(date, registered_on);
        if days <= 0 {
            return Amount::ZERO;
        }
        if vat.is_zero() {
            return self.by_volume(base);
        }
        match by {
            PenaltyBase::Volume => self.by_volume(base),
            PenaltyBase::Vat => self.by_vat(vat, days, registered_on),
            PenaltyBase::LargerOfTwo => {
                self.by_volume(base)
                    .max_of(self.by_vat(vat, days, registered_on))
            }
        }
    }

    /// The penalty of a document without VAT: a share of the volume, at most the cap; none before
    /// the norm.
    fn by_volume(&self, base: Amount) -> Amount {
        match self.zero_rate {
            Some((rate, cap)) => base.abs().mul_dec(rate).min_of(cap),
            None => Amount::ZERO,
        }
    }

    /// The scale applied to a registration on `registered_on`: the latest version of the general
    /// scale in force on that day ([`Self::later_scales`]), otherwise the document date's scale;
    /// none if the document's date has no scale.
    pub fn scale_on(&self, registered_on: NaiveDate) -> Option<&PenaltySchedule> {
        let own = self.penalties.as_ref()?;
        // Takes a later version in force on the day of registration, otherwise the one for the
        // document's date. Both are scales set by law, not a fallback value.
        match self
            .later_scales
            .iter()
            .rev()
            .find(|(from, _)| *from <= registered_on)
        {
            Some((_, scale)) => Some(scale),
            None => Some(own),
        }
    }

    /// The penalty of a document with VAT registered on `registered_on` by the scale of that day
    /// and the delay; none without a scale.
    fn by_vat(&self, vat: Amount, days: i64, registered_on: NaiveDate) -> Amount {
        match self.scale_on(registered_on) {
            Some(scale) => vat.abs().mul_dec(scale.rate_for(days).fraction()),
            None => Amount::ZERO,
        }
    }

    /// The buyer's penalty for late registration of a decreasing adjustment received on `received`
    /// and registered on `registered_on` (ст. 120-1, п. 201.10 ПКУ): the same scale, applied to the
    /// delay after [`Self::buyer_deadline`].
    pub fn buyer_penalty(
        &self,
        received: NaiveDate,
        registered_on: NaiveDate,
        vat: Amount,
        base: Amount,
    ) -> (i64, Amount) {
        if !self.supported() || self.buyer_days.is_none() {
            return (0, Amount::ZERO);
        }
        let days = (registered_on - self.buyer_deadline(received))
            .num_days()
            .max(0);
        if days == 0 {
            return (0, Amount::ZERO);
        }
        let penalty = if vat.is_zero() {
            self.by_volume(base)
        } else {
            self.by_vat(vat, days, registered_on)
        };
        (days, penalty)
    }

    /// The article of the penalty that [`Self::buyer_penalty`] gives for the same arguments (under
    /// martial law п. 90 підрозд. 2 розд. XX ПКУ, not ст. 120-1); `None` if there is no penalty.
    pub fn buyer_penalty_basis(
        &self,
        received: NaiveDate,
        registered_on: NaiveDate,
        vat: Amount,
    ) -> Option<&str> {
        if !self.supported() || self.buyer_days.is_none() {
            return None;
        }
        if registered_on <= self.buyer_deadline(received) {
            return None;
        }
        let basis = if vat.is_zero() {
            self.zero_rate.and(self.bases.zero_rate.as_deref())
        } else {
            self.scale_on(registered_on).map(|s| s.basis.as_str())
        };
        basis.filter(|s| !s.is_empty())
    }

    /// The last day on which a document can still be registered. `date` is the date of the tax
    /// invoice: the document's own or, for an adjustment, that of the tax invoice it adjusts
    /// (п. 192.1 абз. 2 ПКУ: «не може бути зареєстрований … пізніше 1095 календарних днів з дати
    /// складання податкової накладної, до якої складений»). Without a limit on the date
    /// ([`Self::max_days`] is `None`), it is the far end of time.
    pub fn final_registration_day(&self, date: NaiveDate) -> NaiveDate {
        match self.max_days {
            Some(days) => date + Duration::days(days.get()),
            None => kernel::dates::OPEN_END,
        }
    }

    /// Whether the delay of a document dated `date` and registered on `registered_on` goes beyond
    /// the end of the scale of its version ([`SCALE_END_NOTE`]).
    pub fn beyond_scale(&self, date: NaiveDate, registered_on: NaiveDate) -> bool {
        let days = self.days_late(date, registered_on);
        days > 0
            && self
                .scale_on(registered_on)
                .is_some_and(|scale| scale.beyond_end(days))
    }

    /// The last day of the right to the tax credit by a supplier's tax invoice / adjustment drawn
    /// up on `date` (п. 198.6 абз. 4, 5 ПКУ: 365 calendar days from that date, or 1095 for the
    /// documents of 03.12.2017–31.12.2021, capped by п. 80 підрозд. 2 розд. XX).
    pub fn final_credit_day(&self, date: NaiveDate) -> NaiveDate {
        let last = date + Duration::days(self.credit_days.get());
        match self.credit_last_day {
            Some(cap) => last.min(cap),
            None => last,
        }
    }
}

/// Parameters of the deterministic ERPN simulator: a model of the program, not a norm of the law.
/// The Порядок зупинення реєстрації ПН/РК (ПКМУ № 1165) has neither «3 months» nor «1,5 × the
/// average amount of a tax invoice» (its п. 2-1 monitors 12 periods with Pмакс = Pнайб × 1,4; the
/// 1,5 in п. 1 of додаток 3 is about the volume of purchases). So they are constants of the
/// simulator (`crate::invoices::registers::erpn::demo_model::simulator_model`), not versions in the
/// catalogue of norms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SimulatorRules {
    /// A tax invoice is suspicious when its total exceeds `ratio ×` the average total of the
    /// registered tax invoices of the previous `months` months (150 % means «1,5 ×»).
    pub ratio: Percent,
    pub months: i32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::{amount, date};
    use rust_decimal_macros::dec;

    fn scale(rows: &[(u32, Decimal)]) -> PenaltySchedule {
        let rows: Vec<crate::model::norms::PenaltyRow> = rows
            .iter()
            .map(|(from_days, percent)| crate::model::norms::PenaltyRow {
                from_days: *from_days,
                percent: Percent::new(*percent),
            })
            .collect();
        PenaltySchedule::of(&rows, "п. 90 підрозд. 2 розд. XX ПКУ").unwrap()
    }

    fn martial() -> DeadlineRules {
        DeadlineRules {
            regime: Regime::Martial,
            martial: Some((5, 18)),
            general_second: Some(15),
            later_scales: Vec::new(),
            penalties: Some(scale(&[
                (1, dec!(2)),
                (16, dec!(5)),
                (31, dec!(10)),
                (61, dec!(15)),
                (366, dec!(25)),
            ])),
            max_days: Some(Days::new(1095)),
            credit_days: Days::new(365),
            credit_last_day: None,
            zero_rate: Some((dec!(0.02), amount("1020"))),
            buyer_days: Some(Days::new(18)),
            consolidated_days: Some(Days::new(20)),
            consolidated: false,
            bases: DeadlineBases {
                first_half: Some("п. 89 підрозд. 2 розд. XX ПКУ".into()),
                second_half: Some("п. 89 підрозд. 2 розд. XX ПКУ".into()),
                consolidated: Some("ПКУ п. 201.10 абз. 17".into()),
                buyer: Some("ПКУ п. 89 підрозд. 2 розд. XX абз. 4".into()),
                zero_rate: Some("п. 120-1.1 абз. 7–12 ПКУ".into()),
            },
        }
    }

    /// The consolidated tax invoice on the excess of the base (type 15, code 3), drawn up
    /// 31.03.2026 with the deadline 18.04.2026 (п. 89) and registered 08.05.2026, is 20 days late.
    /// By the volume it is 2 % × 5 000,00 = 100,00 (the scale would give 5 % × 1 000,00 = 50,00)
    /// and 2 % × 500 000,00 = 10 000,00 → 1 020,00 (the scale gives 5 000,00). The larger of the
    /// two (from 28.11.2026, a provisional decision) is 100,00 and 5 000,00.
    #[test]
    fn the_min_base_invoice_by_the_volume_or_the_larger_of_two() {
        let r = martial();
        let (doc, on) = (date("2026-03-31"), date("2026-05-08"));
        assert_eq!(r.days_late(doc, on), 20);
        let small = (amount("1000"), amount("5000"));
        let large = (amount("100000"), amount("500000"));
        for (by, small_penalty, large_penalty) in [
            (PenaltyBase::Vat, "50", "5000"),
            (PenaltyBase::Volume, "100", "1020"),
            (PenaltyBase::LargerOfTwo, "100", "5000"),
        ] {
            assert_eq!(
                r.penalty(doc, on, small.0, small.1, by),
                amount(small_penalty)
            );
            assert_eq!(
                r.penalty(doc, on, large.0, large.1, by),
                amount(large_penalty)
            );
        }
        // The article of the larger one: by the volume for 5 000,00, the scale for 500 000,00.
        assert_eq!(
            r.penalty_basis(doc, on, small.0, small.1, PenaltyBase::LargerOfTwo),
            Some("п. 120-1.1 абз. 7–12 ПКУ")
        );
        assert_eq!(
            r.penalty_basis(doc, on, large.0, large.1, PenaltyBase::LargerOfTwo),
            Some("п. 90 підрозд. 2 розд. XX ПКУ")
        );
    }

    /// The citation of an article is the reference up to its explanation.
    #[test]
    fn the_citation_of_an_article() {
        for (article, cited) in [
            (
                "п. 90 підрозд. 2 розд. XX ПКУ",
                "п. 90 підрозд. 2 розд. XX ПКУ",
            ),
            (
                "п. 120-1.1 ПКУ; п. 35 підрозд. 2 розд. XX ПКУ",
                "п. 120-1.1 ПКУ",
            ),
            (
                "п. 120-1.1 ПКУ (ред. 01.01.2017): останній рядок — «40 відсотків»",
                "п. 120-1.1 ПКУ",
            ),
            (
                "ПКУ п. 89 підрозд. 2 розд. XX абз. 4 (доповнено Законом № 2876-IX): …",
                "ПКУ п. 89 підрозд. 2 розд. XX абз. 4",
            ),
            ("", ""),
        ] {
            assert_eq!(citation(article), cited);
        }
    }

    /// The paragraph of a penalty is the article of the scale version it is computed by (п. 90
    /// under martial law), and that of a deadline the article of its norm (п. 89); without a
    /// penalty there is none.
    #[test]
    fn the_bases_of_the_deadline_and_the_penalty() {
        let r = martial();
        let doc = date("2026-10-01"); // deadline 05.11.2026
        let vat = amount("2500");
        assert_eq!(
            r.penalty(doc, date("2026-11-15"), vat, Amount::ZERO, PenaltyBase::Vat),
            amount("50")
        );
        assert_eq!(
            r.penalty_basis(doc, date("2026-11-15"), vat, Amount::ZERO, PenaltyBase::Vat),
            Some("п. 90 підрозд. 2 розд. XX ПКУ")
        );
        assert_eq!(
            r.penalty_basis(doc, date("2026-11-05"), vat, Amount::ZERO, PenaltyBase::Vat),
            None
        );
        // The buyer: received 02.11.2026, deadline 20.11.2026 (18 days), registered 25.11.2026.
        assert_eq!(
            r.buyer_penalty_basis(date("2026-11-02"), date("2026-11-25"), vat),
            Some("п. 90 підрозд. 2 розд. XX ПКУ")
        );
        assert_eq!(
            r.buyer_penalty_basis(date("2026-11-02"), date("2026-11-20"), vat),
            None
        );
        assert_eq!(
            r.penalty_basis(
                doc,
                date("2026-11-15"),
                vat,
                Amount::ZERO,
                PenaltyBase::Volume
            ),
            Some("п. 120-1.1 абз. 7–12 ПКУ")
        );
        assert_eq!(
            r.deadline_basis(doc, false),
            Some("п. 89 підрозд. 2 розд. XX ПКУ")
        );
        assert_eq!(
            r.deadline_basis(doc, true),
            Some("ПКУ п. 89 підрозд. 2 розд. XX абз. 4")
        );
        assert_eq!(
            r.clone().consolidated(true).deadline_basis(doc, false),
            Some("ПКУ п. 201.10 абз. 17")
        );
    }

    /// п. 201.10 ПКУ (Закон № 466-IX): a consolidated tax invoice of п. 198.5 / 199.1 has 20
    /// calendar days after the last day of the month, in every regime.
    #[test]
    fn consolidated_deadline_is_20_days_after_the_month() {
        let r = martial().consolidated(true);
        // 31.03.2026 + 20 days = 20.04.2026 (not the 18th of п. 89)
        assert_eq!(r.deadline(date("2026-03-31")), date("2026-04-20"));
        assert_eq!(r.deadline(date("2026-03-05")), date("2026-04-20"));
        // February 2026: 28.02 + 20 = 20.03
        assert_eq!(r.deadline(date("2026-02-28")), date("2026-03-20"));
        // the general regime too
        let g = DeadlineRules {
            regime: Regime::General,
            martial: None,
            ..martial()
        }
        .consolidated(true);
        assert_eq!(g.deadline(date("2026-12-31")), date("2027-01-20"));
        // On 20.04 it is on time; 21.04 is one day late: 2 % of the volume, at most 1 020,00.
        assert_eq!(r.days_late(date("2026-03-31"), date("2026-04-20")), 0);
        assert_eq!(r.days_late(date("2026-03-31"), date("2026-04-21")), 1);
        assert_eq!(
            r.penalty(
                date("2026-03-31"),
                date("2026-04-21"),
                amount("10000"),
                amount("50000"),
                PenaltyBase::Volume
            ),
            amount("1000")
        );
        // Not in force (before 23.05.2020): the ordinary deadline.
        let before = DeadlineRules {
            consolidated_days: None,
            ..martial()
        }
        .consolidated(true);
        assert_eq!(before.deadline(date("2026-03-31")), date("2026-04-18"));
    }

    #[test]
    fn martial_deadlines_at_month_boundaries() {
        let r = martial();
        assert_eq!(r.deadline(date("2026-03-01")), date("2026-04-05"));
        assert_eq!(r.deadline(date("2026-03-15")), date("2026-04-05"));
        assert_eq!(r.deadline(date("2026-03-16")), date("2026-04-18"));
        assert_eq!(r.deadline(date("2026-03-31")), date("2026-04-18"));
        // December → January of the next year
        assert_eq!(r.deadline(date("2026-12-15")), date("2027-01-05"));
        assert_eq!(r.deadline(date("2026-12-16")), date("2027-01-18"));
        // February (28 days) still follows the 1–15 / 16–31 split
        assert_eq!(r.deadline(date("2026-02-28")), date("2026-03-18"));
        assert_eq!(r.deadline(date("2026-01-31")), date("2026-02-18"));
    }

    #[test]
    fn general_deadlines() {
        let r = DeadlineRules {
            regime: Regime::General,
            martial: None,
            ..martial()
        };
        assert_eq!(r.deadline(date("2026-02-10")), date("2026-02-28"));
        assert_eq!(r.deadline(date("2026-02-16")), date("2026-03-15"));
        assert_eq!(r.deadline(date("2026-12-31")), date("2027-01-15"));
    }

    #[test]
    fn penalty_buckets_martial() {
        let r = martial();
        let doc = date("2026-03-10"); // deadline 05.04.2026
        let vat = amount("1000");
        assert_eq!(r.days_late(doc, date("2026-04-05")), 0);
        assert_eq!(
            r.penalty(doc, date("2026-04-05"), vat, Amount::ZERO, PenaltyBase::Vat),
            Amount::ZERO
        );
        // 06.04 → 1 day late → 2% × 1000 = 20.00
        assert_eq!(r.days_late(doc, date("2026-04-06")), 1);
        assert_eq!(
            r.penalty(doc, date("2026-04-06"), vat, Amount::ZERO, PenaltyBase::Vat),
            amount("20")
        );
        // 20.04 → 15 days → still 2%
        assert_eq!(
            r.penalty(doc, date("2026-04-20"), vat, Amount::ZERO, PenaltyBase::Vat),
            amount("20")
        );
        // 21.04 → 16 days → 5% = 50.00
        assert_eq!(
            r.penalty(doc, date("2026-04-21"), vat, Amount::ZERO, PenaltyBase::Vat),
            amount("50")
        );
        // 05.05 → 30 days → 5%; 06.05 → 31 days → 10% = 100.00
        assert_eq!(
            r.penalty(doc, date("2026-05-05"), vat, Amount::ZERO, PenaltyBase::Vat),
            amount("50")
        );
        assert_eq!(
            r.penalty(doc, date("2026-05-06"), vat, Amount::ZERO, PenaltyBase::Vat),
            amount("100")
        );
        // 04.06 → 60 days → 10%; 05.06 → 61 days → 15% = 150.00
        assert_eq!(
            r.penalty(doc, date("2026-06-04"), vat, Amount::ZERO, PenaltyBase::Vat),
            amount("100")
        );
        assert_eq!(
            r.penalty(doc, date("2026-06-05"), vat, Amount::ZERO, PenaltyBase::Vat),
            amount("150")
        );
        // 05.04.2027 → 365 days → 15%; 06.04.2027 → 366 days → 25% = 250.00
        assert_eq!(r.days_late(doc, date("2027-04-05")), 365);
        assert_eq!(
            r.penalty(doc, date("2027-04-05"), vat, Amount::ZERO, PenaltyBase::Vat),
            amount("150")
        );
        assert_eq!(
            r.penalty(doc, date("2027-04-06"), vat, Amount::ZERO, PenaltyBase::Vat),
            amount("250")
        );
        // The base is the absolute VAT amount: 2% × 333.33 = 6.6666 → 6.67.
        assert_eq!(
            r.penalty(
                doc,
                date("2026-04-06"),
                amount("-333.33"),
                Amount::ZERO,
                PenaltyBase::Vat
            ),
            amount("6.67")
        );
    }

    #[test]
    fn schedule_of_the_rows() {
        let s = scale(&[
            (1, dec!(10)),
            (16, dec!(20)),
            (31, dec!(30)),
            (61, dec!(40)),
            (366, dec!(50)),
        ]);
        assert_eq!(s.rate_for(0), Percent::ZERO);
        assert_eq!(s.rate_for(-5), Percent::ZERO);
        assert_eq!(s.rate_for(15), Percent::from_int(10));
        assert_eq!(s.rate_for(16), Percent::from_int(20));
        assert_eq!(s.rate_for(365), Percent::from_int(40));
        assert_eq!(s.rate_for(400), Percent::from_int(50));
        // Rows in any order are sorted by their start; an empty list or a repeated start is an
        // error in the data.
        assert_eq!(
            scale(&[(16, dec!(20)), (1, dec!(10))]).rate_for(20),
            Percent::from_int(20)
        );
        assert!(PenaltySchedule::of(&[], "").is_err());
        let twice = [
            crate::model::norms::PenaltyRow {
                from_days: 1,
                percent: Percent::from_int(10),
            },
            crate::model::norms::PenaltyRow {
                from_days: 1,
                percent: Percent::from_int(20),
            },
        ];
        assert!(PenaltySchedule::of(&twice, "").is_err());
        // A delay beyond the end of the last row (the 2017 version: «від 61 до 365») gets no
        // penalty by the scale, and the scale reports it.
        let capped = scale(&[(1, dec!(10)), (61, dec!(40))]).ending(Some(365));
        assert_eq!(capped.rate_for(365), Percent::from_int(40));
        assert!(!capped.beyond_end(365));
        assert_eq!(capped.rate_for(366), Percent::ZERO);
        assert!(capped.beyond_end(366));
        assert!(!capped.beyond_end(10));
    }

    #[test]
    fn final_registration_day_is_1095_days_later() {
        // 2026-03-10 + 1095 days = 2029-03-09 (2028 is a leap year)
        assert_eq!(
            martial().final_registration_day(date("2026-03-10")),
            date("2029-03-09")
        );
    }

    /// п. 198.6 ПКУ, п. 80 підрозд. 2 розд. XX: 1095 days for a document of 2017–2021, at most to
    /// the last day of the norm. As an example, the test calls the function with the day 01.01.2023
    /// (the data have 06.06.2024, see scenario `vat/credit-term-1095-days-before-2022`).
    #[test]
    fn final_credit_day_with_the_transitional_cap() {
        let r = martial();
        assert_eq!(r.final_credit_day(date("2026-03-10")), date("2027-03-10"));
        let old = DeadlineRules {
            credit_days: Days::new(1095),
            credit_last_day: Some(date("2023-01-01")),
            ..martial()
        };
        // 10.06.2020 + 1095 = 10.06.2023 > 01.01.2023 → 01.01.2023
        assert_eq!(old.final_credit_day(date("2020-06-10")), date("2023-01-01"));
        // 05.01.2019 + 1095 = 04.01.2022 < 01.01.2023
        assert_eq!(old.final_credit_day(date("2019-01-05")), date("2022-01-04"));
    }

    #[test]
    fn regime_codes() {
        use engine::norms::keys::NormVariants;
        assert_eq!(Regime::of_code("GENERAL"), Some(Regime::General));
        assert_eq!(Regime::of_code("MARTIAL"), Some(Regime::Martial));
        assert_eq!(
            Regime::of_code("MARTIAL_2022"),
            Some(Regime::Transitional2022)
        );
        // A code outside the variants is refused when a version is written, never read.
        assert_eq!(Regime::of_code(""), None);
    }
}
