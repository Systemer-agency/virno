//! A FOP's ЄСВ за себе by month: the days on which the person is an entrepreneur and not exempt,
//! and the base and the contribution of the month.

use engine::prelude::*;
use kernel::OnDate;
use kernel::Share;
use kernel::dates;
use schemars::JsonSchema;
use serde::Serialize;

use crate::domain::esv::{self, exempt_on};
use crate::model::rates::EsvRates;
use crate::model::status::{EsvExemption, System, Timeline, esv_base};
use crate::queries::general::{self, general_net};
use crate::queries::opening::OpeningEsv;

/// A month of ЄСВ за себе.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FopEsvMonth")]
pub struct EsvMonth {
    pub period: Period,
    /// Days the entrepreneur was registered and not exempt.
    pub days: u32,
    pub days_in_month: u32,
    /// База нарахування (сума доходу), грн.
    pub base: Amount,
    pub esv: Amount,
    /// Why nothing is due for some days of the month: exemption code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exempt: Option<String>,
    /// The share of the minimum contribution due ([`esv::due_share`]). 1 is the whole month,
    /// including the month of registration or termination. Less than 1 occurs only for a month of
    /// partial military service under the «за днями» variant (the accepted variant exempts such a
    /// month entirely). 0 means nothing is due.
    #[serde(skip)]
    #[schemars(skip)]
    pub share: Share,
}

/// A FOP's ЄСВ for a month; `None` if the person is not an entrepreneur in that month or the
/// organization is a legal entity.
///
/// For a month on the general system whose contribution is an expense when paid (from 01.01.2026),
/// the base is reduced by the contribution paid (п. 2 ч. 1 ст. 7 Закону № 2464-VI: «сума доходу …,
/// що підлягає обкладенню податком на доходи фізичних осіб», that is, the net income of п. 177.2
/// ПКУ after пп. 177.4.3). The base depends on the payments and obligations of earlier months, so
/// it is read from the chain of contributions ([`general::esv_chain`]). Any other month is computed
/// on its own.
pub fn esv_month(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    timeline: &Timeline,
    period: Period,
) -> Result<Option<EsvMonth>> {
    if general::general_in(timeline, period) && general::paid_basis(ctx, period.first_day())? {
        return Ok(general::esv_chain(ctx, org, timeline, period)?.month(period));
    }
    esv_month_with(ctx, org, timeline, period, &mut |net, rates| {
        Ok(esv::general_esv(net, rates))
    })
}

/// The base and the contribution of a month on the general system, computed from its net income
/// before the contribution (`None` if nothing is due).
pub(crate) type GeneralBase<'a> =
    dyn FnMut(Amount, &EsvRates) -> Result<Option<(Amount, Amount)>> + 'a;

/// [`esv_month`] with `general_base` giving the base of a month on the general system (it maps the
/// net income of the month before the contribution to the base and the contribution).
pub(crate) fn esv_month_with(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    timeline: &Timeline,
    period: Period,
    general_base: &mut GeneralBase<'_>,
) -> Result<Option<EsvMonth>> {
    let rates = EsvRates::load(ctx, period)?;
    let staff = if timeline.records.iter().any(|r| r.mobilized.is_set()) {
        crate::queries::staff::employments(ctx, org, period.first_day(), period.last_day())?
    } else {
        Vec::new()
    };
    let dim = period.days();
    let mut days = 0u32;
    let mut service = 0u32;
    let mut registered = 0u32;
    let mut exempt: Option<String> = None;
    let mut general = false;
    for d in dates::days_through(period.first_day(), period.last_day()) {
        if let Some(s) = timeline.on(d).map(OnDate::into_value) {
            registered += 1;
            general = s.system == System::General;
            match exempt_on(s, d, &rates, staff.iter().any(|e| e.on(d))) {
                Some(e) => {
                    if e == "MOBILIZED" {
                        service += 1;
                    }
                    exempt = Some(e);
                }
                None => days += 1,
            }
        }
    }
    if registered == 0 {
        return Ok(None);
    }
    // The month of registration or termination is not divided by days (for the 1st–2nd groups in
    // the month of registration, see below); a month of partial military service follows
    // `esv::PARTIAL_SERVICE_MONTH`.
    let share = esv::due_share(days, service, dim);
    let mut m = EsvMonth {
        period,
        days: if share.is_some() { days } else { 0 },
        days_in_month: dim,
        base: Amount::ZERO,
        esv: Amount::ZERO,
        exempt: exempt.clone(),
        // saturate: a month without a share of the status is none of it (a zero share): skipped right below
        share: share.unwrap_or(Share::ZERO),
    };
    let Some(share) = share else {
        return Ok(Some(m));
    };
    // The month of the state registration of the 1st or the 2nd group is on the general system
    // (пп. 298.1.2 абз. 1 ПКУ). A contribution is due only for a month with income, on the base the
    // accountant entered; without a base nothing is due (п. 2 ч. 1 ст. 7 Закону № 2464-VI).
    let registration = timeline
        .periods(period.first_day(), period.last_day())
        .first()
        .is_some_and(|(_, _, s)| s.fixed_group_registration_month(period));
    if registration && !general {
        match esv::registration_month_esv(esv_base(ctx, org, period)?, &rates) {
            Some((base, contribution)) => (m.base, m.esv) = (base, contribution),
            None => {
                m.days = 0;
                m.share = Share::ZERO;
                m.exempt = Some(esv::REGISTRATION_MONTH.to_string());
            }
        }
        return Ok(Some(m));
    }
    if general {
        // ст. 7 Закону № 2464-VI: 22 % чистого доходу місяця, не менше мінімального й не
        // більше максимального внеску; без чистого доходу внесок не обов'язковий
        let net = general_net(ctx, org, period.first_day(), period.last_day(), false)?;
        if let Some((base, contribution)) = general_base(net, &rates)? {
            m.base = base;
            m.esv = contribution;
        }
        return Ok(Some(m));
    }
    // The contribution is on the chosen base, or is the minimum of the month, 22 % of the minimum
    // wage (п. 5 ч. 1 ст. 1, п. 3 ч. 1 ст. 7 Закону № 2464-VI).
    let chosen = esv_base(ctx, org, period)?;
    (m.base, m.esv) = esv::single_esv(chosen, share, &rates);
    Ok(Some(m))
}

/// ЄСВ за себе for a month before the start of accounting, from the opening data: the base the
/// payer chose (not less than the minimum, п. 3 ч. 1 ст. 7 Закону № 2464-VI), or nothing for an
/// exempt month. The month counts as a whole month.
pub fn opening_month(ctx: &dyn engine::BoundedReads, o: &OpeningEsv) -> Result<EsvMonth> {
    let rates = EsvRates::load(ctx, o.period)?;
    let dim = o.period.days();
    let mut m = EsvMonth {
        period: o.period,
        days: dim,
        days_in_month: dim,
        base: Amount::ZERO,
        esv: Amount::ZERO,
        exempt: None,
        share: Share::WHOLE,
    };
    if o.exempt != EsvExemption::NotExempt {
        m.days = 0;
        m.share = Share::ZERO;
        m.exempt = Some(o.exempt.code().to_string());
        return Ok(m);
    }
    (m.base, m.esv) = esv::single_esv(Some(o.base), Share::WHOLE, &rates);
    Ok(m)
}
