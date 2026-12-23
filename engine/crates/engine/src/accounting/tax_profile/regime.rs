//! The tax regime of an organization on a date (`ctx.tax_regime(org, date)`): the single answer to
//! «is the organization a Дія Сіті resident on the date, and how is its profit taxed».
//!
//! There are two axes, because they diverge once the loss of the status is recorded. From the day
//! of the record the organization is no longer a resident (ч. 3 ст. 4 Закону № 1667-IX), but its
//! profit is still taxed on the special conditions to the end of that record's quarter
//! (пп. 137.10.8 «б» ПКУ). The closing reads the profit tax axis
//! ([`TaxRegime::special_conditions`]); the minimum terms of a fixed asset and the dividend
//! exemption of пп. 170.5.5 read «a resident on the special conditions»
//! ([`TaxRegime::special_resident`]).
//!
//! The rules that follow from the regime (the preferential payroll taxes, the tax on withdrawn
//! capital, the minimum terms) stay with the calculations that apply them; this file answers only
//! «which regime on the date». The source is the dated record `diia_city_status`
//! ([`super::diia_city`]), read as a history and judged by the pure function [`regime_on`].

use chrono::NaiveDate;
use kernel::Id;

use super::diia_city::{DIIA_CITY_STATUS, DiiaCityStatus, ProfitRegime, after_quarter_of};
use crate::error::Result;

/// The tax regime of an organization on a date: the special regimes on top of its tax system
/// (`TaxProfile::tax_system`). Built only by [`regime_on`] (`ctx.tax_regime(org, date)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct TaxRegime {
    /// A Дія Сіті resident on the date: the record in force says «resident», and the date of entry
    /// in the register is not later than that date. `None` if the organization is not a resident,
    /// including on the day the loss of the status is recorded (ч. 3 ст. 4 Закону № 1667-IX).
    pub diia_city: Option<DiiaCity>,
    /// How the profit is taxed on the date. `General` means on the financial result (ст. 134 ПКУ).
    /// `Special` means by the tax on withdrawn capital (п. 141.10 ПКУ), which also applies to the
    /// end of the quarter in which the loss of the status is recorded (пп. 137.10.8 «б»), when
    /// `diia_city` is `None`.
    pub profit_tax: ProfitRegime,
}

/// The status of a Дія Сіті resident on a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiiaCity {
    /// The date of entry in the register of residents (`statusDate` of the record).
    pub since: NaiveDate,
    /// The status was acquired under ч. 3 ст. 5 Закону № 1667-IX (a newly registered company):
    /// the transition period of пп. 170.14¹.6 ПКУ.
    pub startup: bool,
    /// Also a resident of Дефенс Сіті: no preferential PDFO and ESV from 05.10.2025 (Закон
    /// № 4577-IX).
    pub defence_city: bool,
}

impl TaxRegime {
    /// A Дія Сіті resident on the date.
    pub fn is_resident(&self) -> bool {
        self.diia_city.is_some()
    }

    /// Whether the profit is taxed on the special conditions, that is, by the tax on withdrawn
    /// capital (п. 141.10 ПКУ), including to the end of the quarter in which the loss of the status
    /// is recorded (пп. 137.10.8 «б»). Then there is no tax on the financial result, no tax
    /// differences and no deferred tax.
    pub fn special_conditions(&self) -> bool {
        self.profit_tax == ProfitRegime::Special
    }

    /// «резидент Дія Сіті — платник податку на особливих умовах» (пп. 170.5.5, 137.10.1 ПКУ): a
    /// resident on the date whose profit is taxed on the special conditions. This does not hold for
    /// the rest of the quarter after the record of the loss, because the organization is no longer
    /// a resident.
    pub fn special_resident(&self) -> bool {
        self.is_resident() && self.special_conditions()
    }

    /// Whether the organization is a resident on the general conditions, with the profit taxed on
    /// the financial result (ст. 134 ПКУ; пп. 140.5.17 applies to it).
    pub fn general_resident(&self) -> bool {
        self.is_resident() && !self.special_conditions()
    }
}

/// Whether the record says «a resident on the special conditions» (judged by the record alone,
/// without its date).
pub(crate) fn special_record(status: &DiiaCityStatus) -> bool {
    status.resident && status.profit_regime == ProfitRegime::Special
}

/// The resident that the record `(from, status)` in force on `date` describes: the record says
/// «resident», and the date of entry in the register is not later than `date`. A resident record
/// always has the date of entry, not later than the record's own date (`diia_city::check`); a
/// record without one (never written this way) counts from its own date.
fn resident_on(from: NaiveDate, status: &DiiaCityStatus, date: NaiveDate) -> Option<DiiaCity> {
    if !status.resident || status.status_date.is_some_and(|d| d > date) {
        return None;
    }
    let since = match status.status_date {
        Some(d) => d,
        None => from,
    };
    Some(DiiaCity {
        since,
        startup: status.startup,
        defence_city: status.defence_city,
    })
}

/// The regime on `date` according to the history of an organization's status records (oldest first,
/// one record per date: `pri_core_info_records__ix_key`).
///
/// * No record in force, or a record before the date of entry: `{None, General}`.
/// * A resident record: `{Some, profitRegime of the record}`. By the record, the special conditions
///   start on the first day of a quarter (`diia_city::regime_dates`); giving them up while keeping
///   the status takes effect from the date of its record (1 January).
/// * A loss of the status (`resident = false`) that follows a record of a resident on the special
///   conditions returns the organization to the general conditions «з першого числа місяця,
///   наступного за податковим (звітним) кварталом, у якому до реєстру Дія Сіті внесено запис про
///   втрату платником податку статусу резидента Дія Сіті» (пп. 137.10.8 «б» ПКУ): `{None, Special}`
///   from the date of the record to the end of its quarter, then `{None, General}`. Only the record
///   immediately before the loss counts: a second record without the status does not extend the
///   quarter of the first one.
pub(crate) fn regime_on(history: &[(NaiveDate, DiiaCityStatus)], date: NaiveDate) -> TaxRegime {
    let in_force = history.partition_point(|(from, _)| *from <= date);
    let Some((from, status)) = in_force.checked_sub(1).and_then(|i| history.get(i)) else {
        return TaxRegime::default();
    };
    if let Some(diia_city) = resident_on(*from, status, date) {
        return TaxRegime {
            diia_city: Some(diia_city),
            profit_tax: status.profit_regime,
        };
    }
    if status.resident {
        // This is a resident record dated before the date of entry (never written this way).
        return TaxRegime::default();
    }
    // The record in force the day before the loss: the previous one, as the dates are unique.
    let tail = from.pred_opt().is_some_and(|before| {
        date < after_quarter_of(*from)
            && in_force
                .checked_sub(2)
                .and_then(|i| history.get(i))
                .is_some_and(|(prev_from, prev)| {
                    special_record(prev) && resident_on(*prev_from, prev, before).is_some()
                })
    });
    TaxRegime {
        diia_city: None,
        profit_tax: if tail {
            ProfitRegime::Special
        } else {
            ProfitRegime::General
        },
    }
}

/// `ctx.tax_regime(org, date)` ([`super::TaxProfileReadExt::tax_regime`]): reads the status history
/// once and decodes only the records the answer needs (the one in force and the one before it).
pub(crate) fn tax_regime(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<TaxRegime> {
    let rows = ctx.info_history(DIIA_CITY_STATUS, Some(org), &[])?;
    let in_force = rows.partition_point(|r| r.period <= date);
    let window = rows
        .into_iter()
        .take(in_force)
        .skip(in_force.saturating_sub(2))
        .map(|r| Ok((r.period, serde_json::from_value(r.value)?)))
        .collect::<Result<Vec<_>>>()?;
    Ok(regime_on(&window, date))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn rec(resident: bool, status_date: Option<NaiveDate>, regime: ProfitRegime) -> DiiaCityStatus {
        DiiaCityStatus {
            resident,
            status_date,
            profit_regime: regime,
            ..Default::default()
        }
    }

    const G: ProfitRegime = ProfitRegime::General;
    const S: ProfitRegime = ProfitRegime::Special;

    fn regime(diia_city: Option<NaiveDate>, profit_tax: ProfitRegime) -> TaxRegime {
        TaxRegime {
            diia_city: diia_city.map(|since| DiiaCity {
                since,
                startup: false,
                defence_city: false,
            }),
            profit_tax,
        }
    }

    /// The status 14.03.2025 (general conditions), the special ones from 01.04.2025, the loss
    /// 15.08.2026.
    fn history() -> Vec<(NaiveDate, DiiaCityStatus)> {
        let since = Some(d(2025, 3, 14));
        vec![
            (d(2025, 3, 14), rec(true, since, G)),
            (d(2025, 4, 1), rec(true, since, S)),
            (d(2026, 8, 15), rec(false, None, G)),
        ]
    }

    #[test]
    fn the_status_and_the_special_conditions_by_date() {
        let h = history();
        let since = Some(d(2025, 3, 14));
        assert_eq!(regime_on(&[], d(2025, 3, 14)), TaxRegime::default());
        assert_eq!(regime_on(&h, d(2025, 3, 13)), regime(None, G));
        assert_eq!(regime_on(&h, d(2025, 3, 14)), regime(since, G));
        assert_eq!(regime_on(&h, d(2025, 3, 31)), regime(since, G));
        assert_eq!(regime_on(&h, d(2025, 4, 1)), regime(since, S));
        assert!(regime_on(&h, d(2025, 4, 1)).special_resident());
        assert!(regime_on(&h, d(2025, 3, 31)).general_resident());
    }

    #[test]
    fn the_loss_keeps_the_special_conditions_to_the_end_of_its_quarter() {
        // пп. 137.10.8 «б»: not a resident from the day of the record, the special conditions
        // to 30.09.2026, the general ones from 01.10.2026
        let h = history();
        assert_eq!(
            regime_on(&h, d(2026, 8, 14)),
            regime(Some(d(2025, 3, 14)), S)
        );
        let tail = regime_on(&h, d(2026, 8, 15));
        assert_eq!(tail, regime(None, S));
        assert!(tail.special_conditions() && !tail.special_resident() && !tail.is_resident());
        assert_eq!(regime_on(&h, d(2026, 9, 30)), regime(None, S));
        assert_eq!(regime_on(&h, d(2026, 10, 1)), regime(None, G));
        // A loss on 01.10: the tail runs to 31.12.
        let mut late = history();
        late[2].0 = d(2026, 10, 1);
        assert_eq!(regime_on(&late, d(2026, 12, 31)), regime(None, S));
        assert_eq!(regime_on(&late, d(2027, 1, 1)), regime(None, G));
    }

    #[test]
    fn no_tail_after_the_general_conditions_nor_after_a_second_loss() {
        let since = Some(d(2025, 3, 14));
        let general = vec![
            (d(2025, 3, 14), rec(true, since, G)),
            (d(2026, 8, 15), rec(false, None, G)),
        ];
        assert_eq!(regime_on(&general, d(2026, 8, 20)), regime(None, G));
        // A second record without the status within the quarter ends the tail of the first one.
        let mut twice = history();
        twice.push((d(2026, 9, 1), rec(false, None, G)));
        assert_eq!(regime_on(&twice, d(2026, 8, 31)), regime(None, S));
        assert_eq!(regime_on(&twice, d(2026, 9, 10)), regime(None, G));
    }

    #[test]
    fn the_refusal_keeps_the_status_from_1_january() {
        let mut h = history();
        h[2] = (d(2027, 1, 1), rec(true, Some(d(2025, 3, 14)), G));
        assert_eq!(
            regime_on(&h, d(2026, 12, 31)),
            regime(Some(d(2025, 3, 14)), S)
        );
        assert_eq!(
            regime_on(&h, d(2027, 1, 1)),
            regime(Some(d(2025, 3, 14)), G)
        );
    }

    #[test]
    fn the_marks_of_the_status_pass_through() {
        let status = DiiaCityStatus {
            startup: true,
            defence_city: true,
            ..rec(true, Some(d(2025, 3, 14)), G)
        };
        let r = regime_on(&[(d(2025, 3, 14), status)], d(2025, 6, 1));
        assert_eq!(
            r.diia_city,
            Some(DiiaCity {
                since: d(2025, 3, 14),
                startup: true,
                defence_city: true
            })
        );
        // This is a resident record dated before the date of entry (never written this way).
        let early = rec(true, Some(d(2025, 3, 20)), G);
        assert_eq!(
            regime_on(&[(d(2025, 3, 14), early)], d(2025, 3, 15)),
            TaxRegime::default()
        );
    }
}
