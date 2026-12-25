//! A single tax payer's tax status, with dates.
//!
//! The source of truth is the periodic register `fop.tax_status`, which the document «Податковий
//! статус» writes. The card `organization.taxSystem` shows the status «на сьогодні» (computed by
//! the core's tax profile, not stored by the documents): the status changes on quarter boundaries,
//! and calculations for past periods use the status on the date of the operation.

use engine::core_catalogs::OrgKind;
use engine::kinds::{Kved, Organization};
use engine::prelude::*;
use engine::typed::{AnyDocRef, FieldEnum, InfoRecordValue, Kind, Ref};
use kernel::{OnDate, Year, dates};

use crate::registers::STATUS_REGISTER;
use crate::registers::fop_esv_base::EsvBaseRecord;
use crate::registers::fop_holiday::{HolidayKind, HolidayRecord};
use crate::registers::fop_tax_status::StatusRecord;
use engine::typed::InfoParts;

/// The system, the group, the rate of the 3rd group and the reason in «Податковий статус», the core
/// document for every organization. This module keeps the single tax payer's part as an extension
/// of that document ([`crate::extensions::tax_status`]).
pub use engine::tax_profile::status_doc::{Group, StatusReason, System, ThirdGroupRate};

/// What a ФОП of the 1st or the 2nd group does not pay for the months its tax address is on a
/// territory of combat actions or occupation. Both are a right, not a duty: the single tax under
/// п. 11 підрозд. 8 розд. XX ПКУ, the military levy under пп. 1.12 п. 16¹ підрозд. 10 розд. XX.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CombatRelief {
    #[value(
        code = "SINGLE_TAX_AND_LEVY",
        label = "Єдиний податок і військовий збір"
    )]
    Both,
    #[value(code = "SINGLE_TAX", label = "Лише єдиний податок")]
    SingleTax,
    #[value(code = "MILITARY_LEVY", label = "Лише військовий збір")]
    Levy,
}

/// The exemption from ЄСВ за себе of a status or of a month before the start of
/// accounting.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EsvExemption {
    #[value(code = "NONE", label = "Немає")]
    NotExempt,
    #[value(
        code = "PENSIONER",
        label = "Пенсіонер за віком або особа з інвалідністю (ч. 4 ст. 4 Закону № 2464-VI)"
    )]
    Pensioner,
    #[value(
        code = "MOBILIZED",
        label = "Військова служба за призовом під час мобілізації"
    )]
    Mobilized,
    #[value(
        code = "EMPLOYED",
        label = "Найманий працівник, за якого роботодавець сплачує ЄСВ не менше мінімального"
    )]
    Employed,
    #[value(
        code = "OCCUPIED",
        label = "Податкова адреса на тимчасово окупованій території"
    )]
    Occupied,
    /// The right not to pay ЄСВ за себе during martial law (п. 9-19 розд. VIII Закону № 2464-VI).
    /// It exempts only in the months when the switch `fop.esv_martial_exemption` is in force (from
    /// 01.03.2022; suspended for 2025 and 2026). The FOP chooses this right; by default the
    /// contribution is paid.
    #[value(
        code = "MARTIAL",
        label = "Право не сплачувати ЄСВ за себе під час воєнного стану (п. 9-19 розд. VIII Закону № 2464-VI)"
    )]
    Martial,
}

impl EsvExemption {
    /// Whether the code exempts; a blank code does not.
    pub fn exempts(code: Option<EsvExemption>) -> bool {
        code.is_some_and(|c| c != EsvExemption::NotExempt)
    }
}

/// Rate class of an income movement: the dimension `rateClass` of `fop.income`.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RateClass {
    /// 1–2 група в межах ліміту: податок не залежить від суми.
    #[value(code = "FIXED", label = "фіксована ставка")]
    Fixed,
    /// 3 група, 3 % (платник ПДВ).
    #[value(code = "3", label = "3 %")]
    R3,
    /// 3 група, 5 %.
    #[value(code = "5", label = "5 %")]
    R5,
    /// 15 %: income over the limit or in violation of the conditions (п. 293.4 ПКУ), for individual
    /// entrepreneurs.
    #[value(code = "15", label = "15 %")]
    R15,
    /// Юрособа 3 групи, платник ПДВ: подвійна ставка 2 × 3 % до суми перевищення ліміту, доходу
    /// за іншого способу розрахунків і від недозволених видів діяльності (п. 293.5 ПКУ).
    #[value(code = "DOUBLE_3", label = "подвійна ставка 2 × 3 % (п. 293.5 ПКУ)")]
    Double3,
    /// Юрособа 3 групи: подвійна ставка 2 × 5 % (п. 293.5 ПКУ).
    #[value(code = "DOUBLE_5", label = "подвійна ставка 2 × 5 % (п. 293.5 ПКУ)")]
    Double5,
    /// ФОП на загальній системі.
    #[value(code = "GENERAL", label = "загальна система")]
    General,
    /// Single tax payer called up for military service during mobilization: income of the
    /// months of the service (from the 1st day of the month of the call-up to the last day of
    /// the month of the demobilization) is exempt from the single tax and the military levy
    /// (п. 25 підрозд. 10 розд. XX ПКУ).
    #[value(
        code = "MOBILIZED",
        label = "звільнено: військова служба (п. 25 підрозд. 10 розд. XX ПКУ)"
    )]
    Mobilized,
    /// Group 3 at 2 % under martial law (п. 9 підрозд. 8 розд. XX ПКУ): the tax period is a month,
    /// and the income of such a month is not in the quarterly declaration or in the limit
    /// (пп. 9-1.4.1).
    #[value(code = "2", label = "2 % (п. 9 підрозд. 8 розд. XX ПКУ)")]
    R2,
}

impl RateClass {
    /// The class of income over the limit, or in violation of the single tax conditions, for a
    /// payer whose income within the limit has the class `self`: 15 % for an individual
    /// entrepreneur (п. 293.4 ПКУ); for a legal entity the double rate of п. 293.3 (п. 293.5 ПКУ:
    /// «у подвійному розмірі ставок, визначених пунктом 293.3»).
    pub fn excess_for(self, legal: bool) -> RateClass {
        match (legal, self) {
            (true, RateClass::R3 | RateClass::Double3) => RateClass::Double3,
            (true, RateClass::R5 | RateClass::Double5) => RateClass::Double5,
            _ => RateClass::R15,
        }
    }

    /// Income over the limit or in violation of the conditions: 15 % or a double rate.
    pub fn is_excess(self) -> bool {
        matches!(
            self,
            RateClass::R15 | RateClass::Double3 | RateClass::Double5
        )
    }
}

/// A period of an exemption or special status (inclusive dates; open ends allowed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Span {
    pub from: Option<Date>,
    pub to: Option<Date>,
}

impl Span {
    fn of(from: Option<Date>, to: Option<Date>) -> Self {
        Span { from, to }
    }

    pub fn is_set(&self) -> bool {
        self.from.is_some() || self.to.is_some()
    }

    /// Days of `[a, b]` covered by the span (0 when the span is empty).
    pub fn days_within(&self, a: Date, b: Date) -> u32 {
        if !self.is_set() {
            return 0;
        }
        // saturate: a status without its start is in force from the start of the range
        let from = self.from.map_or(a, |f| f.max(a));
        // saturate: a status without its end is in force to the end of the range
        let to = self.to.map_or(b, |t| t.min(b));
        engine::calendar::calendar_days_between(from, to)
    }

    pub fn covers(&self, d: Date) -> bool {
        self.is_set() && self.from.is_none_or(|f| f <= d) && self.to.is_none_or(|t| d <= t)
    }
}

/// One record of the status register.
#[derive(Debug, Clone, PartialEq)]
pub struct FopStatus {
    /// Document «Податковий статус».
    pub doc: Id,
    /// Valid from (the document date).
    pub valid_from: Date,
    pub reason: Option<StatusReason>,
    pub system: System,
    pub group: Option<Group>,
    /// Ставка 3 групи (3 % / 5 %).
    pub rate: Option<ThirdGroupRate>,
    pub vat_payer: bool,
    /// Ставка 1–2 груп на місяць, встановлена місцевою радою.
    pub fixed_rate: Amount,
    /// КВЕДи: (класифікатор ядра `kved`, основний).
    pub kveds: Vec<(Ref<Kved>, bool)>,
    /// Звільнення від ЄСВ за себе і його період.
    pub esv_exempt: EsvExemption,
    pub esv_exempt_span: Span,
    pub mobilized: Span,
    pub combat_territory: Span,
    /// What is not paid within `combat_territory`.
    pub combat_relief: CombatRelief,
    pub registration_date: Option<Date>,
    pub termination_date: Option<Date>,
}

impl FopStatus {
    /// Reads a record value (the header of the document plus `kveds`) of the document `doc`: a
    /// malformed value is an error ([`StatusRecord`]).
    pub fn from_value(doc: Id, valid_from: Date, v: &Value) -> Result<Self> {
        let dims = [Some(doc.to_string()), None, None];
        let rec = StatusRecord::from_parts(&InfoParts {
            dims: &dims,
            value: v,
        })?;
        Ok(Self::of(valid_from, rec))
    }

    /// The status of a record valid from `valid_from`.
    pub fn of(valid_from: Date, rec: StatusRecord) -> Self {
        let h = rec.header;
        let system = h.system;
        FopStatus {
            doc: rec.doc.0,
            valid_from,
            reason: Some(h.reason),
            system,
            group: if system == System::Single {
                h.group
            } else {
                None
            },
            rate: h.rate,
            vat_payer: h.vat_payer,
            fixed_rate: h.fixed_rate,
            kveds: rec.kveds.iter().map(|l| (l.kved, l.main)).collect(),
            // saturate: a blank exemption from ЄСВ is none (the default of the field)
            esv_exempt: h.esv_exempt.unwrap_or(EsvExemption::NotExempt),
            esv_exempt_span: Span::of(h.esv_exempt_from, h.esv_exempt_to),
            mobilized: Span::of(h.mobilized_from, h.mobilized_to),
            combat_territory: Span::of(h.combat_territory_from, h.combat_territory_to),
            // saturate: a status of chekchek 0.23.0 has no choice: it released from the levy only
            combat_relief: h.combat_relief.unwrap_or(CombatRelief::Levy),
            registration_date: h.registration_date,
            termination_date: h.termination_date,
        }
    }

    /// Payer of the single tax (groups 1–3).
    pub fn is_single(&self) -> bool {
        self.system == System::Single && self.group.is_some()
    }

    /// Whether the activity `kved` of an income is missing from the register of single tax payers
    /// (the КВЕД of the status). `None` is the main activity, which is always registered.
    pub fn outside_register(&self, kved: Option<Ref<Kved>>) -> bool {
        self.is_single() && kved.is_some_and(|k| !self.kveds.iter().any(|(id, _)| *id == k))
    }

    /// Whether income from an activity outside the register is taxed at 15 %. Only groups 1–2 pay
    /// that rate: пп. 2 п. 293.4 ПКУ says «до доходу, отриманого від провадження діяльності, не
    /// зазначеної у реєстрі платників єдиного податку, віднесеного до першої або другої групи» (the
    /// same in пп. 296.5.5). The 3rd group pays its own rate and must move to the general system
    /// (пп. 7 пп. 298.2.3 ПКУ, LAW).
    pub fn outside_register_at_15(&self, kved: Option<Ref<Kved>>) -> bool {
        self.group.is_some_and(Group::is_fixed) && self.outside_register(kved)
    }

    /// Whether the income book takes the proceeds of a commission agent that came by no money (the
    /// withheld fee, an offset): an entrepreneur on the single tax. A legal
    /// entity — unverified, the answer of the expert does not name it.
    pub fn commission_income(&self, kind: engine::core_catalogs::OrgKind) -> bool {
        self.is_single() && kind != engine::core_catalogs::OrgKind::Legal
    }

    /// Rate class of income within the limit.
    pub fn normal_class(&self) -> RateClass {
        match (self.system, self.group) {
            (System::General, _) => RateClass::General,
            (_, Some(Group::G3)) if self.rate == Some(ThirdGroupRate::Three) => RateClass::R3,
            (_, Some(Group::G3)) if self.rate == Some(ThirdGroupRate::Two) => RateClass::R2,
            (_, Some(Group::G3)) => RateClass::R5,
            _ => RateClass::Fixed,
        }
    }

    /// Whether the month of `d` falls in the military service of a single tax payer called up
    /// during mobilization. The law (п. 25 підрозд. 10 розд. XX ПКУ) counts it «з першого числа
    /// місяця, в якому особу призвано …, до останнього дня місяця, в якому особу демобілізовано».
    pub fn mobilized_month(&self, d: Date) -> bool {
        let p = Period::of(d);
        self.is_single() && self.mobilized.days_within(p.first_day(), p.last_day()) > 0
    }

    /// Whether `period` is the month of the state registration of a FOP that chose the 1st or the
    /// 2nd group. Such a FOP is a single tax payer «з першого числа місяця, наступного за місяцем»
    /// of the registration (пп. 298.1.2 абз. 1 ПКУ), so in that month it is still on the general
    /// system whatever the day of the registration. The 3rd group is a payer from the day of the
    /// registration (пп. 298.1.2 абз. 2), so the result is `false` for it.
    pub fn fixed_group_registration_month(&self, period: Period) -> bool {
        self.is_single()
            && self.group.is_some_and(Group::is_fixed)
            && self
                .registration_date
                .is_some_and(|r| Period::of(r) == period)
    }

    /// The day from which ЄСВ за себе is due after the state registration of this status. It is the
    /// date of the registration; for the 1st or the 2nd group, the 1st day of the next month,
    /// because the month of the registration is on the general system, where the contribution is
    /// due only for a month with income (пп. 298.1.2 абз. 1 ПКУ, п. 2 ч. 1 ст. 7 Закону № 2464-VI).
    pub fn esv_due_from(&self) -> Option<Date> {
        let r = self.registration_date?;
        if self.fixed_group_registration_month(Period::of(r)) {
            Some(Period::of(r).next().first_day())
        } else {
            Some(r)
        }
    }

    /// Main KVED of the status.
    pub fn main_kved(&self) -> Option<Ref<Kved>> {
        self.kveds
            .iter()
            .find(|(_, main)| *main)
            .or(self.kveds.first())
            .map(|(id, _)| *id)
    }

    /// The code of `organization.taxSystem` of the status.
    pub fn tax_system(&self) -> &'static str {
        match self.group {
            Some(g) if self.system == System::Single => g.tax_system(),
            _ => "GENERAL",
        }
    }

    /// The status as text on `on`, for reports and forms. The percentage of the 3rd group comes
    /// from the norm of the chosen rate on that date (`fop.g3_rate_novat`, `fop.g3_rate_vat`,
    /// `fop.g3_rate_martial`; in 2015 the same choice meant 4 % and 2 %).
    pub fn label_on(&self, ctx: &dyn engine::BoundedReads, on: Date) -> Result<String> {
        use crate::model::rates::{FOP_G3_RATE_MARTIAL, FOP_G3_RATE_NOVAT, FOP_G3_RATE_VAT};
        Ok(match (self.system, self.group) {
            (System::General, _) | (_, None) => "загальна система оподаткування".to_string(),
            (_, Some(Group::G3)) => {
                let rate = match self.rate {
                    Some(ThirdGroupRate::Three) => FOP_G3_RATE_VAT.on(ctx, on)?.format_ua(),
                    Some(ThirdGroupRate::Two) => match FOP_G3_RATE_MARTIAL.on(ctx, on)? {
                        Some(p) => format!("{} (п. 9 підрозд. 8 розд. XX ПКУ)", p.format_ua()),
                        None => "воєнного стану (п. 9 підрозд. 8 розд. XX ПКУ)".to_string(),
                    },
                    Some(ThirdGroupRate::Five) | None => FOP_G3_RATE_NOVAT.on(ctx, on)?.format_ua(),
                };
                format!(
                    "платник єдиного податку групи 3, ставка {rate}{}",
                    if self.vat_payer {
                        ", платник ПДВ"
                    } else {
                        ""
                    }
                )
            }
            (_, Some(g)) => format!(
                "платник єдиного податку групи {}, ставка {} грн на місяць",
                g.number(),
                kernel::format_amount_ua(self.fixed_rate)
            ),
        })
    }
}

/// The end of the 2 % regime (п. 9 підрозд. 8 розд. XX ПКУ). From the day after the last day of the
/// `fop.g3_rate_martial` version in force at the start of a 2 % record, the payer is automatically
/// back on the system and the rate it had before the transition (пп. 9-1.1 ПКУ: «з 1 серпня 2023
/// року … переходять на систему оподаткування, яка застосовувалася ними до переходу»). This is a
/// record of its own, unless the payer changed the status earlier. If there was no 3rd group rate
/// before the transition, it is 5 %.
fn martial_ends(ctx: &dyn engine::BoundedReads, records: Vec<FopStatus>) -> Result<Vec<FopStatus>> {
    let mut out: Vec<FopStatus> = Vec::with_capacity(records.len());
    for (i, r) in records.iter().enumerate() {
        out.push(r.clone());
        if r.rate != Some(ThirdGroupRate::Two) {
            continue;
        }
        let Some((_, version)) =
            crate::model::rates::FOP_G3_RATE_MARTIAL.version(ctx, r.valid_from)?
        else {
            continue;
        };
        let Some(after) = version.valid_to.and_then(|d| d.succ_opt()) else {
            continue;
        };
        if records.get(i + 1).is_some_and(|n| n.valid_from <= after) {
            continue;
        }
        let before = records
            .iter()
            .take(i)
            .rev()
            .find_map(|p| p.rate.filter(|x| *x != ThirdGroupRate::Two));
        let mut back = r.clone();
        back.valid_from = after;
        back.reason = Some(StatusReason::ForcedTransition);
        back.rate = Some(match before {
            Some(rate) => rate,
            None => ThirdGroupRate::Five,
        });
        out.push(back);
    }
    Ok(out)
}

/// All status records of an organization in time order, and the versions in force. It is the one
/// reader of the status on a date ([`Timeline::on`] → [`OnDate`]): a wrapper of a
/// [`kernel::Timeline`] over the records of the core's register, not another timeline.
#[derive(Debug, Clone, Default)]
pub struct Timeline {
    /// Every record, including two of the same day (the history of the documents).
    pub records: Vec<FopStatus>,
    /// The versions in force: of the records of one day, the later one (UUIDv7), by the same rule
    /// as the core's timeline (`engine::tax_profile::status_doc::timeline`).
    versions: kernel::Timeline<FopStatus>,
}

impl Timeline {
    /// The timeline of the records (in time order; of one day the later one is in force).
    pub fn of(records: Vec<FopStatus>) -> Result<Self> {
        let mut versions: Vec<(Date, FopStatus)> = Vec::with_capacity(records.len());
        for r in &records {
            match versions.last_mut() {
                Some((d, last)) if *d == r.valid_from => *last = r.clone(),
                _ => versions.push((r.valid_from, r.clone())),
            }
        }
        Ok(Timeline {
            records,
            versions: kernel::Timeline::new(versions)
                .map_err(|e| Error::internal(e.to_string()))?,
        })
    }

    pub fn load(ctx: &dyn engine::BoundedReads, org: &Id) -> Result<Self> {
        Self::load_excluding(ctx, org, None)
    }

    /// The timeline without the record of one document (validation of that document).
    pub fn load_excluding(
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        exclude: Option<AnyDocRef>,
    ) -> Result<Self> {
        let mut records = Vec::new();
        // Ordered by period, then by the document id (UUIDv7: a later document wins the day).
        for r in ctx.info_history(STATUS_REGISTER, Some(org), &[])? {
            let rec = StatusRecord::from_record(&r)?;
            if exclude == Some(rec.doc) {
                continue;
            }
            records.push(FopStatus::of(r.period, rec));
        }
        Self::of(martial_ends(ctx, records)?)
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The status on a date: the version in force on it; `None` before the first record, before
    /// the state registration and after the termination.
    pub fn on(&self, date: Date) -> Option<OnDate<&FopStatus>> {
        let s = self.versions.on(date)?;
        let v = *s.value();
        if v.termination_date.is_some_and(|t| date > t)
            || v.registration_date.is_some_and(|r| date < r)
        {
            return None;
        }
        Some(s)
    }

    /// Single tax payer status on a date.
    pub fn single_on(&self, date: Date) -> Option<OnDate<&FopStatus>> {
        self.on(date).filter(|s| s.value().is_single())
    }

    /// Distinct statuses applicable within `[from, to]`, with their own subranges.
    pub fn periods(&self, from: Date, to: Date) -> Vec<(Date, Date, &FopStatus)> {
        let mut out: Vec<(Date, Date, &FopStatus)> = Vec::new();
        let mut d = from;
        while d <= to {
            let cur = self.on(d).map(OnDate::into_value);
            let mut e = d;
            while e < to {
                let n = dates::next_day(e);
                if !same(self.on(n).map(OnDate::into_value), cur) {
                    break;
                }
                e = n;
            }
            if let Some(s) = cur {
                out.push((d, e, s));
            }
            match e.succ_opt() {
                Some(n) => d = n,
                None => break,
            }
        }
        out
    }

    /// The last unbroken stretch of days on the single tax within `[from, to]`: a change of the
    /// group or of the rate does not break it, a day on another system or off the register does. A
    /// provisional decision: annex 1 of the annual declaration and its row 21 cover only this
    /// stretch, because an earlier one that ended with a transition to the general system or a
    /// termination was declared with its own annex 1 (ЗІР 37188, 37186).
    pub fn last_single_run(&self, from: Date, to: Date) -> Option<(Date, Date)> {
        let mut run: Option<(Date, Date)> = None;
        for (a, b, _) in self
            .periods(from, to)
            .into_iter()
            .filter(|(_, _, s)| s.is_single())
        {
            run = match run {
                Some((start, end)) if dates::next_day(end) == a => Some((start, b)),
                Some(_) | None => Some((a, b)),
            };
        }
        run
    }

    /// Days of a month the person is registered as an entrepreneur, with the status of the
    /// last such day.
    pub fn registered_days(&self, period: Period) -> (u32, Option<&FopStatus>) {
        let mut days = 0;
        let mut last = None;
        for d in dates::days_through(period.first_day(), period.last_day()) {
            if let Some(s) = self.on(d) {
                days += 1;
                last = Some(s.into_value());
            }
        }
        (days, last)
    }

    /// Whether any record of the year makes the declaration quarterly:
    /// 3rd group, a change of group or rate, a forced transition or the termination.
    pub fn quarterly_year(&self, year: Year) -> bool {
        let in_year = |s: &FopStatus| year.contains(s.valid_from);
        self.periods(year.first_day(), year.last_day())
            .iter()
            .any(|(_, _, s)| s.group == Some(Group::G3) || s.system == System::General)
            || self
                .records
                .iter()
                .filter(|s| in_year(s))
                .any(|s| s.reason.is_some_and(StatusReason::is_a_change))
    }
}

fn same(a: Option<&FopStatus>, b: Option<&FopStatus>) -> bool {
    match (a, b) {
        (None, None) => true,
        // The end of the 2 % regime is a record of the same document dated another day.
        (Some(a), Some(b)) => a.doc == b.doc && a.valid_from == b.valid_from,
        _ => false,
    }
}

/// Organization kind (legal entity on the single tax or individual entrepreneur).
pub fn org_kind(ctx: &dyn engine::BoundedReads, org: &Id) -> Result<OrgKind> {
    OrgKind::of(&ctx.catalog_item_of(Organization::CODE, org)?)
}

/// An organization's months of tax holidays (п. 295.5 ПКУ; for the military levy, пп. 1.13 п. 16¹
/// підрозд. 10 розд. XX ПКУ).
pub fn holiday_months(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
) -> Result<Vec<(Period, HolidayKind, Id)>> {
    let mut out = Vec::new();
    for r in ctx.info_history(HolidayRecord::CODE, Some(org), &[])? {
        let rec = HolidayRecord::from_record(&r)?;
        if let Some(doc) = r.recorder {
            // saturate: a blank kind is the default of the field, a tax holiday
            out.push((rec.month, rec.kind.unwrap_or(HolidayKind::Vacation), doc));
        }
    }
    Ok(out)
}

/// The ЄСВ base chosen for a month (document «База ЄСВ за себе»); the latest document wins.
pub fn esv_base(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    period: Period,
) -> Result<Option<Amount>> {
    let p = period.to_string();
    let rec = ctx
        .info_history(EsvBaseRecord::CODE, Some(org), &[&p])?
        .into_iter()
        .last();
    match rec {
        Some(r) => Ok(Some(
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            EsvBaseRecord::from_record(&r)?.base.unwrap_or_default(),
        )),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::fop_tax_status::TaxStatusHeader;
    use crate::model::status::{Group, StatusReason, System, ThirdGroupRate};
    use engine::typed::{FieldSet, TypedRow};

    const F: <TaxStatusHeader as FieldSet>::Ids = TaxStatusHeader::F;

    /// A stored value of the status register: a record of the header fields of the document. The
    /// reason, which every status has, is «initial» unless `f` sets it.
    fn body(f: impl FnOnce(&mut Row)) -> Value {
        let mut h = Row::new();
        h.write(
            crate::documents::fop_tax_status::TaxStatusHeader::F.reason,
            crate::model::status::StatusReason::Initial,
        );
        f(&mut h);
        Value::Object(h)
    }

    fn d(s: &str) -> Date {
        Date::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn status(from: &str, v: Value) -> FopStatus {
        FopStatus::from_value(Id::new(), d(from), &v).unwrap()
    }

    #[test]
    fn status_on_a_date_respects_registration_and_termination() {
        let reg = status(
            "2026-03-16",
            body(|h| {
                h.write(F.reason, StatusReason::Registration);
                h.write(F.system, System::Single);
                h.write(F.group, Group::G3);
                h.write(F.rate, ThirdGroupRate::Five);
                h.write(F.registration_date, d("2026-03-16"));
            }),
        );
        let term = status(
            "2026-10-01",
            body(|h| {
                h.write(F.reason, StatusReason::Termination);
                h.write(F.system, System::Single);
                h.write(F.group, Group::G3);
                h.write(F.rate, ThirdGroupRate::Five);
                h.write(F.termination_date, d("2026-10-20"));
            }),
        );
        let t = Timeline::of(vec![reg, term]).unwrap();
        assert!(t.on(d("2026-03-15")).is_none());
        assert_eq!(
            t.on(d("2026-03-16")).unwrap().value().normal_class(),
            RateClass::R5
        );
        assert!(t.on(d("2026-10-20")).is_some());
        assert!(t.on(d("2026-10-21")).is_none());
        let (days, _) = t.registered_days(Period::new(2026, 3).unwrap());
        assert_eq!(days, 16); // 16.03–31.03
        assert!(t.quarterly_year(Year::new(2026).unwrap()));
    }

    /// Groups 1–2 are single tax payers from the 1st day of the next month (пп. 298.1.2 абз. 1
    /// ПКУ), so ЄСВ за себе without income is due from 01.04.2026; group 3, from the day of
    /// registration (абз. 2).
    #[test]
    fn the_registration_month_of_groups_1_2_is_on_the_general_system() {
        let march = Period::new(2026, 3).unwrap();
        let g2 = status(
            "2026-03-16",
            body(|h| {
                h.write(F.reason, StatusReason::Registration);
                h.write(F.system, System::Single);
                h.write(F.group, Group::G2);
                h.write(F.fixed_rate, "1729.40".parse::<Amount>().unwrap());
                h.write(F.registration_date, d("2026-03-16"));
            }),
        );
        assert!(g2.fixed_group_registration_month(march));
        assert!(!g2.fixed_group_registration_month(march.next()));
        assert_eq!(g2.esv_due_from(), Some(d("2026-04-01")));
        let g1 = status(
            "2026-05-01",
            body(|h| {
                h.write(F.reason, StatusReason::Registration);
                h.write(F.system, System::Single);
                h.write(F.group, Group::G1);
                h.write(F.fixed_rate, "332.80".parse::<Amount>().unwrap());
                h.write(F.registration_date, d("2026-05-01"));
            }),
        );
        assert_eq!(g1.esv_due_from(), Some(d("2026-06-01")));
        let g3 = status(
            "2026-03-16",
            body(|h| {
                h.write(F.reason, StatusReason::Registration);
                h.write(F.system, System::Single);
                h.write(F.group, Group::G3);
                h.write(F.rate, ThirdGroupRate::Five);
                h.write(F.registration_date, d("2026-03-16"));
            }),
        );
        assert!(!g3.fixed_group_registration_month(march));
        assert_eq!(g3.esv_due_from(), Some(d("2026-03-16")));
        let general = status(
            "2026-03-16",
            body(|h| {
                h.write(F.reason, StatusReason::Registration);
                h.write(F.system, System::General);
                h.write(F.registration_date, d("2026-03-16"));
            }),
        );
        assert!(!general.fixed_group_registration_month(march));
    }

    #[test]
    fn rate_classes_by_group_and_rate() {
        let g2 = status(
            "2026-01-01",
            body(|h| {
                h.write(F.system, System::Single);
                h.write(F.group, Group::G2);
                h.write(F.fixed_rate, "1729.40".parse::<Amount>().unwrap());
            }),
        );
        assert_eq!(g2.normal_class(), RateClass::Fixed);
        assert_eq!(g2.tax_system(), "SINGLE_2");
        let g3vat = status(
            "2026-01-01",
            body(|h| {
                h.write(F.system, System::Single);
                h.write(F.group, Group::G3);
                h.write(F.rate, ThirdGroupRate::Three);
                h.write(F.vat_payer, true);
            }),
        );
        assert_eq!(g3vat.normal_class(), RateClass::R3);
        let general = status(
            "2026-01-01",
            body(|h| {
                h.write(F.system, System::General);
                h.write(F.group, Group::G3);
            }),
        );
        assert_eq!(general.normal_class(), RateClass::General);
        assert!(!general.is_single());
        let t = Timeline::of(vec![g2.clone()]).unwrap();
        assert!(!t.quarterly_year(Year::new(2026).unwrap()));
    }

    #[test]
    fn spans_count_days_within_a_month() {
        let s = Span {
            from: Some(d("2026-03-10")),
            to: None,
        };
        assert_eq!(s.days_within(d("2026-03-01"), d("2026-03-31")), 22);
        assert!(s.covers(d("2026-04-01")));
        assert_eq!(
            Span::default().days_within(d("2026-03-01"), d("2026-03-31")),
            0
        );
    }
}
