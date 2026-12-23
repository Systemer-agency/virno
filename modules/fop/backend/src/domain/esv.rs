//! Pure rules of an entrepreneur's ЄСВ за себе (ст. 4, 7, 8 Закону № 2464-VI): the exemptions for a
//! day, and the base and the contribution for a month. `queries::esv` supplies the days, the chosen
//! base and the net income.

use engine::prelude::*;
use kernel::{Days, Rounding, Share};

use crate::model::rates::EsvRates;
use crate::model::status::{EsvExemption, FopStatus};

/// Why ЄСВ за себе is not due on a day: the code of the exemption, or `None` if it is due.
pub fn exempt_on(s: &FopStatus, d: Date, rates: &EsvRates, employer: bool) -> Option<String> {
    // Under п. 9-19 розд. VIII Закону № 2464-VI the status chooses this right. It applies only in
    // the months when the switch is on (suspended for 2025 and 2026, so the contribution is due).
    if s.esv_exempt == EsvExemption::Martial && !rates.martial_exemption {
        return None;
    }
    // п. 9-2 розд. VIII Закону № 2464-VI: призвані під час мобілізації ФОП звільняються від
    // обов'язків платника ЄСВ на весь строк служби, «якщо вони не є роботодавцями»
    if s.mobilized.covers(d) && !employer {
        return Some("MOBILIZED".into());
    }
    if s.esv_exempt != EsvExemption::NotExempt
        && (!s.esv_exempt_span.is_set() || s.esv_exempt_span.covers(d))
    {
        return Some(s.esv_exempt.code().to_string());
    }
    None
}

/// The base and the contribution for a month of a FOP on the general system: 22 % of the net income
/// of the month, not less than the minimum and not more than the maximum contribution. Without net
/// income no contribution is due, and the result is `None` (ст. 7 Закону № 2464-VI).
pub fn general_esv(net: Amount, rates: &EsvRates) -> Option<(Amount, Amount)> {
    if !net.is_positive() {
        return None;
    }
    let base = net.max_of(rates.min_wage).min_of(rates.max_base);
    Some((base, rates.of(base)))
}

/// The base and the contribution for a month on the general system whose contribution becomes an
/// expense when it is paid (a provisional decision, chekchek's reading).
///
/// `b0` is the net income of the month before the contribution, less the contribution paid in the
/// month for the opening debt and for earlier months. `money` is what is left for the month's own
/// contribution (paid ahead, and paid in the month beyond the earlier obligations). The base of ЄСВ
/// is «сума доходу …, що підлягає обкладенню податком на доходи фізичних осіб» (п. 2 ч. 1 ст. 7
/// Закону № 2464-VI), that is, the net income of п. 177.2 ПКУ after the contribution paid
/// (пп. 177.4.3):
/// * `b0` ≤ 0 means no income in the month, so nothing is due (the payer may choose the base);
/// * otherwise the base is `b0` less the own contribution that `money` covers, not less than the
///   minimum wage and not more than the maximum base (ч. 5 ст. 8). If `money` is less than the
///   contribution, all of it is the own part. If it is more, the contribution covers itself
///   (`e = 22 % × (b0 − e)`, with the base `b0 / 1,22` within the bounds), and the rest stays paid
///   ahead.
///
/// `b0`, before the month's own contribution, decides whether the month had income: otherwise the
/// minimum contribution would consume the income it is charged on.
pub fn own_month_esv(b0: Amount, money: Amount, rates: &EsvRates) -> Option<(Amount, Amount)> {
    if !b0.is_positive() {
        return None;
    }
    let bounded = |b: Amount| b.max_of(rates.min_wage).min_of(rates.max_base);
    let base = bounded(b0 - money);
    let contribution = rates.of(base);
    if contribution >= money {
        return Some((base, contribution));
    }
    // The divisor 1 + 22 % is never zero, and an amount cannot overflow it.
    let one = kernel::Exact::from(kernel::Percent::HUNDRED);
    let own = b0
        .exact()
        .checked_div(one + kernel::Exact::from(rates.rate))?;
    let base = bounded(Rounding::Kopeck.round(own));
    Some((base, rates.of(base)))
}

/// The [`EsvMonth::exempt`](crate::queries::esv::EsvMonth) code for the month of the state
/// registration of a FOP in the 1st or the 2nd group that has no base ([`registration_month_esv`]).
pub const REGISTRATION_MONTH: &str = "REGISTRATION_MONTH";

/// The base and the contribution for the month of the state registration of a FOP that chose the
/// 1st or the 2nd group (LAW):
/// - such a FOP is a single tax payer «з першого числа місяця, наступного за місяцем» of the
///   registration (ПКУ пп. 298.1.2 абз. 1), so in that month it is on the general system;
/// - on the general system the contribution is not less than the minimum only «за місяць, у якому
///   отримано дохід (прибуток)», and without income the payer «має право самостійно визначити базу
///   нарахування» (Закон № 2464-VI п. 2 ч. 1 ст. 7); the monthly minimum of п. 3 ч. 1 ст. 7 is for
///   the simplified system only.
///
/// `chosen` is the base the accountant entered for the month (document «База ЄСВ за себе»). With
/// it, the month had income, and the contribution is 22 % of the base, not less than the minimum
/// contribution (the base is not above the maximum). With `None` there is no base and nothing is
/// due.
pub fn registration_month_esv(
    chosen: Option<Amount>,
    rates: &EsvRates,
) -> Option<(Amount, Amount)> {
    chosen.map(|b| single_esv(Some(b), Share::WHOLE, rates))
}

/// How ЄСВ за себе is treated in a month that the military service of a FOP called up during
/// mobilization covers only in part. The law (п. 9-2 розд. VIII Закону № 2464-VI) exempts «на весь
/// строк військової служби» and says nothing of such a month. The accepted variant charges no
/// contribution from the first day of the month of the call-up to the last day of the month of the
/// demobilization. This is how ДПС reads it (ЗІР, категорія 201.04, № 43355, допоміжне джерело),
/// and how п. 25 підрозд. 10 розд. XX ПКУ words the exemption from the single tax. The switch is
/// [`PARTIAL_SERVICE_MONTH`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartialServiceMonth {
    /// (а) The month is exempt only when the service covers all of it; otherwise the full minimum
    /// contribution is due, as the law has no share of a month (п. 5 ч. 1 ст. 1, п. 3 ч. 1 ст. 7
    /// Закону № 2464-VI).
    FullMonth,
    /// (б) the months of the call-up and of the demobilization are exempt entirely, as for the
    /// single tax and the military levy (п. 25 підрозд. 10 розд. XX ПКУ).
    ExemptMonth,
    /// (в) the minimum contribution in proportion to the days outside the service.
    ByDays,
}

/// Variant (б): the months of the call-up and of the demobilization are exempt
/// entirely (ЗІР 201.04 № 43355).
pub const PARTIAL_SERVICE_MONTH: PartialServiceMonth = PartialServiceMonth::ExemptMonth;

/// The share of the minimum contribution due for a month. `due_days` are the days on which the
/// person is an entrepreneur and not exempt, `service_days` the days exempt because of the military
/// service of a mobilized FOP, and `days_in_month` the calendar days. `None` means nothing is due.
///
/// Without service the share is 1 whatever the number of days: the month of the state registration
/// or of the termination is paid in full (LAW: Закон № 2464-VI п. 5 ч. 1 ст. 1, п. 3 ч. 1 ст. 7;
/// Інструкція № 449 розд. IV п. 2 пп. 9 абз. 4). When the service covers only part of the month,
/// [`PARTIAL_SERVICE_MONTH`] decides. The month of the registration of the 1st or the 2nd group is
/// on the general system: [`registration_month_esv`].
pub fn due_share(due_days: u32, service_days: u32, days_in_month: u32) -> Option<Share> {
    if due_days == 0 {
        return None;
    }
    if service_days == 0 {
        return Some(Share::WHOLE);
    }
    match PARTIAL_SERVICE_MONTH {
        PartialServiceMonth::FullMonth => Some(Share::WHOLE),
        PartialServiceMonth::ExemptMonth => None,
        // The share counts the days of the month outside the service and is never more than the
        // whole month.
        PartialServiceMonth::ByDays => days_share(due_days, days_in_month),
    }
}

/// The share of `days` calendar days in a month of `days_in_month` (never above the whole month).
pub fn days_share(days: u32, days_in_month: u32) -> Option<Share> {
    let whole = Days::new(i64::from(days_in_month.max(1)));
    Days::new(i64::from(days))
        .min_of(whole)
        .ratio(whole)
        // `days` is capped by the whole month above: the ratio is 0..=1, a share always
        // saturate: the ratio is 0..=1 (the comment above): a share always
        .and_then(|q| Share::new(q.decimal()).ok())
}

/// The minimum base and the minimum contribution for a share of a month ([`due_share`]); for the
/// full month, the minimum wage and 22 % of it.
pub fn minimum_for(share: Share, rates: &EsvRates) -> (Amount, Amount) {
    if share.is_whole() {
        return (rates.min_base(), rates.minimum());
    }
    // The exact share of the minimum wage and of 22 % of it, each rounded once to the kopeck.
    (
        rates.min_wage.part(share, Rounding::Kopeck),
        (rates.min_wage.exact() * rates.rate * share).round(Rounding::Kopeck),
    )
}

/// The base and the contribution for a month of a single tax payer who is an entrepreneur (and not
/// exempt) for `share` of it ([`due_share`]; 1 is the whole month, including the month of
/// registration in the 3rd group or of termination). The chosen base applies when it is above the
/// minimum base (and not above the maximum); otherwise the minimum base and the minimum
/// contribution, 22 % of the minimum wage (Закон № 2464-VI п. 5 ч. 1 ст. 1, п. 3 ч. 1 ст. 7, ст. 8
/// ч. 5).
pub fn single_esv(chosen: Option<Amount>, share: Share, rates: &EsvRates) -> (Amount, Amount) {
    let (min_base, minimum) = minimum_for(share, rates);
    match chosen {
        Some(b) if b > min_base => {
            let base = b.min_of(rates.max_base);
            (base, rates.of(base))
        }
        _ => (min_base, minimum),
    }
}

#[cfg(test)]
mod tests {
    use kernel::Percent;

    use super::*;
    use crate::documents::fop_tax_status::TaxStatusHeader;
    use crate::model::status::{EsvExemption, Group, System, ThirdGroupRate};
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

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn d(s: &str) -> Date {
        Date::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    /// 2026: МЗП 8 647,00, ставка 22 %, максимальна база 20 МЗП = 172 940,00.
    fn rates() -> EsvRates {
        EsvRates {
            min_wage: a("8647"),
            rate: Percent::from_int(22),
            max_base: a("172940"),
            martial_exemption: false,
        }
    }

    /// The base is the net income after the ЄСВ paid. FOP-7: in February 50 000,00 − 6 600,00 (paid
    /// for January) = 43 400,00 → 9 548,00; in March 40 000,00 − 9 548,00 = 30 452,00, with
    /// 1 452,00 paid ahead for March → a base of 29 000,00 and 6 380,00. With monthly payment:
    /// January 30 000,00 with 1 902,34 paid ahead → 28 097,66 and 6 181,49; February 7 097,66 < the
    /// minimum wage → 1 902,34; March −402,34 → nothing. Paid ahead more than the contribution:
    /// with 30 500,00 and 10 000,00 the contribution covers itself, a base of 30 500,00 / 1,22 =
    /// 25 000,00 and 5 500,00 (25 000,00 + 5 500,00 = 30 500,00); 5 000,00 and 3 000,00 → 4 098,36
    /// < the minimum wage → 1 902,34.
    #[test]
    fn general_system_base_is_the_net_income_after_the_contribution_paid() {
        let r = rates();
        let z = Amount::ZERO;
        assert_eq!(
            own_month_esv(a("43400"), z, &r),
            Some((a("43400"), a("9548")))
        );
        assert_eq!(
            own_month_esv(a("30452"), a("1452"), &r),
            Some((a("29000"), a("6380")))
        );
        assert_eq!(
            own_month_esv(a("30000"), a("1902.34"), &r),
            Some((a("28097.66"), a("6181.49")))
        );
        assert_eq!(
            own_month_esv(a("7097.66"), z, &r),
            Some((a("8647"), a("1902.34")))
        );
        assert_eq!(own_month_esv(a("-402.34"), z, &r), None);
        assert_eq!(own_month_esv(z, a("100"), &r), None);
        assert_eq!(
            own_month_esv(a("30500"), a("10000"), &r),
            Some((a("25000"), a("5500")))
        );
        assert_eq!(
            own_month_esv(a("5000"), a("3000"), &r),
            Some((a("8647"), a("1902.34")))
        );
    }

    /// A net income of 5 000,00, below the minimum wage, gives a base of 8 647,00 and a
    /// contribution of 8 647,00 × 22 % = 1 902,34; 20 000,00 gives 4 400,00; 200 000,00, over 20
    /// minimum wages, gives a base of 172 940,00 and a contribution of 38 046,80; without income
    /// there is nothing.
    #[test]
    fn general_system_pays_22_percent_of_the_net_income_within_the_bounds() {
        let r = rates();
        assert_eq!(general_esv(a("5000"), &r), Some((a("8647"), a("1902.34"))));
        assert_eq!(general_esv(a("20000"), &r), Some((a("20000"), a("4400"))));
        assert_eq!(
            general_esv(a("200000"), &r),
            Some((a("172940"), a("38046.80")))
        );
        assert_eq!(general_esv(Amount::ZERO, &r), None);
        assert_eq!(general_esv(a("-100"), &r), None);
    }

    /// A chosen base of 10 000,00 gives 2 200,00; a base below the minimum, or none chosen, gives
    /// the minimum contribution 1 902,34; over 20 minimum wages gives 38 046,80. The month of
    /// registration (16 days of 31) also gives the full minimum contribution 1 902,34 on a base of
    /// 8 647,00.
    #[test]
    fn single_tax_payer_pays_the_chosen_base_or_the_minimum() {
        let r = rates();
        let one = Share::WHOLE;
        assert_eq!(
            single_esv(Some(a("10000")), one, &r),
            (a("10000"), a("2200"))
        );
        assert_eq!(
            single_esv(Some(a("8000")), one, &r),
            (a("8647"), a("1902.34"))
        );
        assert_eq!(single_esv(None, one, &r), (a("8647"), a("1902.34")));
        assert_eq!(
            single_esv(Some(a("300000")), one, &r),
            (a("172940"), a("38046.80"))
        );
        // 16 days of registration out of 31 count as the whole month, with no share.
        assert_eq!(due_share(16, 0, 31), Some(one));
        assert_eq!(due_share(0, 0, 31), None);
    }

    /// The month of registration of a ФОП in the 1st or the 2nd group: without a base, nothing (the
    /// general system without income); a base of 8 647,00 → 1 902,34; 12 000,00 → 2 640,00; over 20
    /// minimum wages → 38 046,80.
    #[test]
    fn the_registration_month_of_groups_1_2_is_due_only_with_a_base() {
        let r = rates();
        assert_eq!(registration_month_esv(None, &r), None);
        assert_eq!(
            registration_month_esv(Some(a("8647")), &r),
            Some((a("8647"), a("1902.34")))
        );
        assert_eq!(
            registration_month_esv(Some(a("12000")), &r),
            Some((a("12000"), a("2640")))
        );
        assert_eq!(
            registration_month_esv(Some(a("300000")), &r),
            Some((a("172940"), a("38046.80")))
        );
    }

    /// The accepted variant: with service 05.04–10.06, April (4 of 30 days outside the service),
    /// May and June (20 of 30) are exempt entirely, so nothing is due. Without service the share is
    /// not divided. Under `PartialServiceMonth::ByDays` it would be 1 902,34 × 4 / 30 = 253,65 (the
    /// share through `minimum_for`).
    #[test]
    fn a_month_of_partial_service_is_exempt_entirely() {
        let r = rates();
        assert_eq!(PARTIAL_SERVICE_MONTH, PartialServiceMonth::ExemptMonth);
        assert_eq!(due_share(4, 26, 30), None);
        assert_eq!(due_share(20, 10, 30), None);
        assert_eq!(due_share(0, 31, 31), None);
        assert_eq!(due_share(10, 0, 30), Some(Share::WHOLE));
        let four = days_share(4, 30).unwrap();
        assert_eq!(minimum_for(four, &r).1, a("253.65"));
    }

    #[test]
    fn exemptions_of_a_day() {
        let s = FopStatus::from_value(
            Id::new(),
            d("2026-01-01"),
            &body(|h| {
                h.write(F.system, System::Single);
                h.write(F.group, Group::G3);
                h.write(F.rate, ThirdGroupRate::Five);
                h.write(F.mobilized_from, d("2026-03-10"));
            }),
        )
        .unwrap();
        let r = rates();
        assert_eq!(exempt_on(&s, d("2026-03-09"), &r, false), None);
        assert_eq!(
            exempt_on(&s, d("2026-03-10"), &r, false).as_deref(),
            Some("MOBILIZED")
        );
        // An employer who is called up stays a payer (п. 9-2 розд. VIII Закону № 2464-VI).
        assert_eq!(exempt_on(&s, d("2026-03-10"), &r, true), None);
        // Under п. 9-19 розд. VIII Закону № 2464-VI the status chooses this right: the switch alone
        // exempts nobody, and with the right chosen only the months when the switch is in force are
        // exempt.
        let martial = EsvRates {
            martial_exemption: true,
            ..rates()
        };
        assert_eq!(exempt_on(&s, d("2026-01-15"), &martial, false), None);
        let chose = FopStatus::from_value(
            Id::new(),
            d("2022-03-01"),
            &body(|h| {
                h.write(F.system, System::Single);
                h.write(F.group, Group::G2);
                h.write(F.esv_exempt, EsvExemption::Martial);
            }),
        )
        .unwrap();
        assert_eq!(
            exempt_on(&chose, d("2023-05-15"), &martial, false).as_deref(),
            Some("MARTIAL")
        );
        assert_eq!(exempt_on(&chose, d("2025-01-15"), &r, false), None);
        let pensioner = FopStatus::from_value(
            Id::new(),
            d("2026-01-01"),
            &body(|h| {
                h.write(F.system, System::Single);
                h.write(F.group, Group::G2);
                h.write(F.esv_exempt, EsvExemption::Pensioner);
            }),
        )
        .unwrap();
        assert_eq!(
            exempt_on(&pensioner, d("2026-05-01"), &r, false).as_deref(),
            Some("PENSIONER")
        );
    }
}
