//! Rules of the deductions from wages: the priority groups, the limits in force and the amount
//! withheld for each claim (ст. 127, 128 КЗпП; ст. 70 Закону № 1404-VIII).
//!
//! Every rule has one implementation that builds its trace (`*_t`, `kernel::trace::Calc`); the
//! plain function calls it with recording off.

use engine::prelude::*;
use kernel::Exact;
use kernel::trace::{Calc, IntoReason, Reason, Source, Unit, Val, Value};
use kernel::{KernelError, Share};

use crate::domain::count::Tally;
use crate::payroll::domain::rules::Hundred;
use crate::payroll::domain::rules::taxes::non_negative_t;

/// Reason codes of the deductions (`payroll.deduction_base`, `payroll.alimony`,
/// `payroll.deduction_limits`, `payroll.union_dues`). They sit next to the rules that give them, so
/// that the calculation and the registration ([`crate::payroll::explain::deductions`]) do not drift
/// apart.
pub mod deduction_reasons {
    /// The alimony base: the income listed in Перелік № 146 minus the taxes attributable to it.
    pub const ALIMONY_BASE_SHARE_OF_TAXES: &str = "ALIMONY_BASE_SHARE_OF_TAXES";
    /// The alimony is not less than the guaranteed minimum for the children (ч. 2 ст. 182 СК).
    pub const ALIMONY_MIN_GUARANTEED: &str = "ALIMONY_MIN_GUARANTEED";
    /// The share is above the guaranteed minimum.
    pub const ALIMONY_ABOVE_MINIMUM: &str = "ALIMONY_ABOVE_MINIMUM";
    /// The fixed sum or the guaranteed minimum for the calendar days the order is in
    /// force in the month.
    pub const ALIMONY_PART_MONTH: &str = "ALIMONY_PART_MONTH";
    /// A fixed sum of alimony (ст. 184 СК).
    pub const ALIMONY_FIXED_SUM: &str = "ALIMONY_FIXED_SUM";
    /// The percentage of the trade union dues from the policy (no percentage in the statement).
    pub const UNION_DUES_BY_POLICY: &str = "UNION_DUES_BY_POLICY";
    /// A writ of the other kinds: at most 20 % (абз. 3 ч. 2 ст. 70 Закону № 1404-VIII), for each
    /// writ or for all of them together, [`super::WRITS_LIMIT`].
    pub const DEDUCTION_LIMIT_WRIT: &str = "DEDUCTION_LIMIT_WRIT";
    /// A writ for compensation of damage to health: at most 50 % (абз. 2 ч. 2 ст. 70), for each
    /// writ or for all of them together, [`super::WRITS_LIMIT`].
    pub const DEDUCTION_LIMIT_DAMAGE: &str = "DEDUCTION_LIMIT_DAMAGE";
    /// The writs of one queue share what the limits left them ([`super::WRITS_LIMIT`]): (а) the
    /// general limit of 50 % / 70 % is split in proportion to the amounts of the writs, each within
    /// its own 20 %; (б) one 20 % in proportion to the claims; (в) one 20 % in the order of the
    /// documents.
    pub const DEDUCTION_SHARED_LIMIT: &str = "DEDUCTION_SHARED_LIMIT";
    /// The orders of the employer: what the writs and the orders before them left of the general
    /// 20 % of each payment (ч. 1 ст. 128 КЗпП).
    pub const DEDUCTION_LIMIT_ORDERS: &str = "DEDUCTION_LIMIT_ORDERS";
    /// All the writs and orders together: not more than 50 % (ч. 3 ст. 70; ч. 2 ст. 128 КЗпП).
    pub const DEDUCTION_LIMIT_WRITS_TOTAL: &str = "DEDUCTION_LIMIT_WRITS_TOTAL";
    /// With alimony for children all together: not more than 70 % (ч. 3 ст. 70; ч. 3 ст. 128
    /// КЗпП).
    pub const DEDUCTION_LIMIT_ALIMONY: &str = "DEDUCTION_LIMIT_ALIMONY";
    /// A voluntary deduction by the statement of the employee: not limited.
    pub const DEDUCTION_VOLUNTARY: &str = "DEDUCTION_VOLUNTARY";
    /// What was not withheld is carried to the next month.
    pub const DEDUCTION_CARRIED: &str = "DEDUCTION_CARRIED";
    /// The monthly part of a debt is not more than what is left of it.
    pub const DEDUCTION_DEBT_REMAINDER: &str = "DEDUCTION_DEBT_REMAINDER";
    /// The separate payments of the month (the vacation pay paid before the vacation) already
    /// withheld part of the month's amount, so the monthly payroll withholds the rest (ст. 69 ч. 1
    /// Закону № 1404-VIII).
    pub const DEDUCTION_INTERIM_WITHHELD: &str = "DEDUCTION_INTERIM_WITHHELD";
    /// The limits of the monthly payroll apply to the wages it pays itself: the month's net minus
    /// the net of the first-half salary and of the month's separate payments (ст. 70 ч. 3 Закону
    /// № 1404-VIII, ст. 128 ч. 1 КЗпП: «під час кожної виплати»).
    pub const DEDUCTION_BASE_OF_PAYMENT: &str = "DEDUCTION_BASE_OF_PAYMENT";
    /// Wages of the month paid before the payroll without a separate accrual (an advance entered by
    /// hand) are left out of its base: the payroll does not pay them again.
    pub const DEDUCTION_PAID_AHEAD: &str = "DEDUCTION_PAID_AHEAD";
    /// An order on damage compensation is not executed yet: it is executed no earlier than the
    /// number of days set by the norm after the employee is notified (ч. 2 ст. 136 КЗпП,
    /// `payroll.damage_notice_days`).
    pub const DEDUCTION_DAMAGE_NOTICE: &str = "DEDUCTION_DAMAGE_NOTICE";
    /// A deduction set as a share or a percentage of the earnings takes only the earnings for the
    /// time from the «Утримувати з» date of its document (that is what the field means; СК ст. 191
    /// ч. 1, ст. 195 ч. 1; КЗпП ст. 127 ч. 1): the salary for the days worked from that date, an
    /// accrual with its own period for its days from that date, and a one-off accrual by the date
    /// it is accrued on (`calc::deductions::from_date`).
    pub const DEDUCTION_BASE_FROM_START: &str = "DEDUCTION_BASE_FROM_START";
}

use deduction_reasons as r;

/// Group of a deduction for the order and limits (ст. 128 КЗпП; ст. 70 Закону № 1404-VIII).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeductionGroup {
    /// Current alimony.
    Alimony,
    /// Arrears of alimony.
    AlimonyDebt,
    /// Compensation of damage to health or life (limit 50 %, for each writ or for all together,
    /// [`WRITS_LIMIT`]).
    Damage,
    /// Other writs of execution (limit 20 %, for each writ or for all together, [`WRITS_LIMIT`]).
    Writ,
    /// Deductions by the employer's order (ст. 127 КЗпП): what the writs left of the general 20 %
    /// of each payment (ст. 128 ч. 1).
    Article127,
    /// Voluntary deductions (trade union dues, loans, other): no limit.
    Voluntary,
}

/// When one employee has several writs of execution of one kind, does the limit of ст. 70 ч. 2
/// Закону № 1404-VIII (20 % «за іншими видами стягнень», 50 % for damage to health) apply to each
/// writ or to all of them together, and how does the employer split it? No norm addressed to the
/// employer settles it: КЗпП ст. 128 ч. 1 («загальний розмір усіх відрахувань»: 20 %, in the cases
/// provided by law 50 %) and ч. 2 (with several writs, the employee keeps 50 % of the wages); Закон
/// № 1404-VIII ст. 70 ч. 3 (all deductions 50 %, «у тому числі у разі відрахування за кількома
/// виконавчими документами»); ст. 46 ч. 2 (the proportional split within a queue) is a rule for the
/// executor. The question is open, and variant (а) is in force for now (a provisional decision); to
/// change the method, change only [`WRITS_LIMIT`]. An example: net 15 400,00, two writs of
/// 5 000,00: (а) 3 080,00 + 3 080,00, to pay 9 240,00; (б) 1 540,00 + 1 540,00, to pay 12 320,00;
/// (в) 3 080,00 + 0,00.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WritsLimit {
    /// (а) each writ takes its amount due, at most its own 20 % (50 % for damage to health), and
    /// all deductions together take at most 50 % (70 % with alimony for children). When the writs
    /// of a queue together exceed what the general limit leaves them, it is split in proportion to
    /// their amounts (each already within its own 20 %), with the rounding kopecks going to the
    /// largest remainders, the first of equal ones (`Calc::allocate`).
    EachWrit,
    /// (б) one 20 % (50 %) for all the writs of the kind together, split in proportion to the
    /// claims.
    SharedInProportion,
    /// (в) one 20 % (50 %) for all the writs of the kind together, in the order of the documents:
    /// the next one gets what the earlier ones left.
    SharedInOrder,
}

/// TEMPORARY: variant (а) while the question is open.
pub const WRITS_LIMIT: WritsLimit = WritsLimit::EachWrit;

/// The base of the limits of the monthly payroll when a separate payment of the month (the vacation
/// pay paid before the vacation, the payments on dismissal, the compensation for a vacation) was
/// made with its own deductions. Закон № 1404-VIII ст. 70 ч. 3: «Загальний розмір усіх відрахувань
/// під час кожної виплати заробітної плати та інших доходів боржника не може перевищувати 50
/// відсотків заробітної плати, що має бути виплачена працівнику» (70 % with alimony for minor
/// children); КЗпП ст. 128 ч. 1: «При кожній виплаті заробітної плати … заробітної плати, яка
/// належить до виплати працівникові». An example: the month's net is 16 730,00, including the
/// vacation pay of 6 930,00 paid 16.10 with alimony 1 732,50; the payroll pays 9 800,00. With
/// alimony 1/4 and arrears 5 000,00: (а) 70 % × 9 800,00 = 6 860,00: 2 450,00 + 4 410,00, to pay
/// 2 940,00, with 590,00 carried to the next month; (б) 70 % × 16 730,00 − 1 732,50 = 9 978,50:
/// 2 450,00 + 5 000,00 = 7 450,00 (76,02 % of the payment), to pay 2 350,00.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayrollLimitBase {
    /// (а) the after-tax wages that the payroll pays itself: the month's net minus the net of the
    /// first-half salary and of the month's separate payments (the first half is a separate payment
    /// of wages). The claims of the payroll are what remains of the month's amounts after what
    /// those payments withheld.
    OwnPayment,
    /// (б) the net of the whole month: the month's amounts within the limits of the month's net,
    /// then less what the separate payments withheld (the program worked so till 27.11.2026).
    Month,
}

/// Variant (а), because the norm says so directly. This is the only place to change.
pub const PAYROLL_LIMIT_BASE: PayrollLimitBase = PayrollLimitBase::OwnPayment;

/// Which payments of wages, besides the monthly payroll, withhold under the writs. КЗпП ст. 115
/// ч. 1, 3: wages are paid at least twice a month, and «заробітна плата за першу половину місяця»
/// is a payment of wages with its own due date; Закон № 1404-VIII ст. 69 ч. 1: the deductions are
/// made and transferred «у строк, встановлений для здійснення зазначених виплат боржнику»; ст. 70
/// ч. 3, КЗпП ст. 128 ч. 1: the limits apply «під час кожної виплати заробітної плати», to the
/// wages «що має бути виплачена» in it. An example: salary 20 000,00, October 2026 (11 of 22
/// working days in the first half), alimony 1/4 and arrears 10 000,00: (а) on 15.10, 70 % ×
/// 7 700,00 = 5 390,00 (1 925,00 + 3 465,00); in the payroll, 70 % × 7 700,00 = 5 390,00 (1
/// 925,00 + 3 465,00), and 3 070,00 of the arrears wait for November; (б) nothing on 15.10, and 3 850,00 +
/// 1 540,00 in the payroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaymentDeductions {
    /// (а) every payment of wages withholds within its own net, the accrual of the first half of
    /// the month included, like the separate payments. Writs set as a share or a percentage of the
    /// income are taken from the income of that payment; writs set as a sum (alimony as a fixed
    /// sum, a fixed monthly part of a debt, the whole debt) take what is still due for the month
    /// after the payments before it. The law does not say how to split a sum between the payments
    /// of a month **(unverified)**: the earlier payment takes what its limits allow, so the month
    /// never gets less than the law permits.
    EveryPayment,
    /// The intermediate variant: the first half and the separate payments withhold only the writs
    /// set as a share or a percentage; the sums are withheld once a month, in the payroll.
    SharesEveryPayment,
    /// (б) the first half withholds nothing; the separate payments withhold the writs set as a
    /// share or a percentage; the sums are withheld once a month.
    NotFromFirstHalf,
}

impl PaymentDeductions {
    /// Whether the accrual of the first half of the month withholds under the writs.
    pub fn from_first_half(self) -> bool {
        matches!(self, Self::EveryPayment | Self::SharesEveryPayment)
    }

    /// Whether a writ as a sum is withheld at each payment (what is still due for the month), not
    /// once a month in the payroll.
    pub fn sums_each_payment(self) -> bool {
        self == Self::EveryPayment
    }
}

/// Variant (а). The split of the sums between the payments of a month is **(unverified)**: the law
/// does not set it. This is the only place to change.
pub const PAYMENT_DEDUCTIONS: PaymentDeductions = PaymentDeductions::EveryPayment;

/// A deduction requested for the month.
#[derive(Debug, Clone, PartialEq)]
pub struct DeductionClaim {
    pub group: DeductionGroup,
    /// The amount due for the month (alimony is already raised to the guaranteed minimum).
    pub due: Amount,
}

/// Limits on deductions from wages as shares of the net, in force on the date of the payroll. They
/// are the `deduction_limit_*` norms of the legislation
/// ([`crate::payroll::model::rates::deduction_limits`]), so that a change of the law takes effect
/// from its date (Конституція ст. 58 ч. 1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeductionLimits {
    /// `payroll.deduction_limit_general` (20 %): «загальний розмір усіх відрахувань» at each
    /// payment (ст. 128 ч. 1 КЗпП), also applied to a writ of the other kinds ([`WRITS_LIMIT`]):
    /// ст. 70 ч. 2 Закону № 1404-VIII («за іншими видами стягнень») sets the same 20 % and has no
    /// separate parameter **(unverified)**. The accepted method: the orders of the employer and the
    /// writs share this one 20 %, the writs first, because their requirements are binding (ст. 18
    /// ч. 4 Закону № 1404-VIII), while the employer «вправі» withhold by an order (ст. 127 ч. 2
    /// КЗпП). An order takes only what the writs, the damages and the orders before it left of the
    /// 20 %, and nothing if they took more (several writs take up to 50 %). Alimony for minor
    /// children is not counted in the 20 % (ч. 3 ст. 128 КЗпП: the limits of ч. 1–2 «не
    /// поширюються» on it, **unverified**).
    pub general: Share,
    /// `payroll.deduction_limit_writs_total` (50 %): all writs and orders together (ст. 128 ч. 1–2 КЗпП,
    /// ст. 70 ч. 3 Закону № 1404-VIII).
    pub writs_total: Share,
    /// `payroll.deduction_limit_alimony` (70 %): the ceiling with alimony for minor children (ст. 128
    /// ч. 3 КЗпП, ст. 70 ч. 3 Закону № 1404-VIII).
    pub alimony: Share,
    /// `payroll.deduction_limit_damage` (50 %): each writ for compensation of damage caused by an
    /// injury, other harm to health or death (абз. 2 ч. 2 ст. 70 Закону № 1404-VIII). A separate
    /// dated norm, not the 50 % limit of all the writs.
    pub damage: Share,
}

/// What the claims earlier in the order took ([`limit_deductions`]): the total of all the limited
/// ones, and the total of the writs, damages and orders (all but the alimony). The second is what
/// an order of the employer finds already taken from the general 20 %, and what counts against the
/// 50 % of all the writs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Used {
    pub all: Amount,
    pub writs: Amount,
}

/// What can be withheld: the amount withheld for each claim (same order) and the cut.
#[derive(Debug, Clone, PartialEq)]
pub struct DeductionResult {
    pub withheld: Vec<Amount>,
    /// The ceiling of all limited deductions: [`DeductionLimits::alimony`] of the net with
    /// alimony for children, otherwise [`DeductionLimits::writs_total`].
    pub ceiling: Amount,
    /// [`DeductionResult::ceiling`] as a share of the net.
    pub ceiling_rate: Exact,
    /// What the claims before each claim took (same order), used as the operands of its trace. All
    /// members of a [`Shared`] group have the same value: what the claims before the group took.
    pub used: Vec<Used>,
    /// The group of writs of one queue that shared a limit with this claim (same order).
    pub shared: Vec<Option<Shared>>,
    /// The limit that cut each claim (same order): the last `DEDUCTION_LIMIT_*` or
    /// `DEDUCTION_SHARED_LIMIT` reason in the calculation of [`withheld_t`]. The trace of the
    /// withheld amount has the same reason, so the note of the row names the same limit as the
    /// card. `None` if the claim was not cut.
    pub limited_by: Vec<Option<Reason>>,
}

/// Picks, from the reasons of a claim's calculation, the reason of the limit that cut it: the last
/// one, since each later limit is tighter.
fn limit_reason_of(reasons: &[Reason]) -> Option<Reason> {
    reasons
        .iter()
        .rev()
        .find(|r| r.code().starts_with("DEDUCTION_LIMIT_") || r.code() == r::DEDUCTION_SHARED_LIMIT)
        .cloned()
}

/// The writs of one queue sharing a limit ([`WRITS_LIMIT`]): the claims of the group
/// (the indices of the claims, in the order of the documents) and the limit they shared.
#[derive(Debug, Clone, PartialEq)]
pub struct Shared {
    pub members: Vec<usize>,
    /// What the limits left for the group: less than the claims together.
    pub pool: Amount,
}

/// Whether the claims of a group are taken together ([`WRITS_LIMIT`]): true for the writs of the
/// other kinds and the writs on damage to health (ст. 70 ч. 2 Закону № 1404-VIII: «за виконавчими
/// документами … — 20 (50) відсотків»). The alimony keeps its order (the current one first, then
/// the arrears), and the orders of the employer are taken in the order of the documents within
/// their 20 %.
pub fn shares_limit(group: DeductionGroup) -> bool {
    matches!(group, DeductionGroup::Writ | DeductionGroup::Damage)
}

/// Whether the deductions of an employee include alimony: the ceiling is then
/// [`DeductionLimits::alimony`].
pub fn has_alimony(claims: &[DeductionClaim]) -> bool {
    claims.iter().any(|c| {
        matches!(
            c.group,
            DeductionGroup::Alimony | DeductionGroup::AlimonyDebt
        )
    })
}

/// Applies the limits to deductions from wages. Of the net (after PDFO and military levy), current
/// alimony, its arrears, writs and deductions by order together take at most 70 % when there is
/// alimony (ст. 70 ч. 3 Закону № 1404-VIII, ст. 128 ч. 3 КЗпП), otherwise 50 %. Current alimony
/// comes first, then the arrears; each other writ takes ≤ 20 % of the net (50 % for damage to
/// health), and all writs and orders together ≤ 50 %; all deductions by the employer's orders
/// together take ≤ 20 % of each payment (ст. 128 ч. 1 КЗпП: «загальний розмір усіх відрахувань»).
/// Voluntary deductions are not limited. The shares come from `limits`, and [`withheld_t`] computes
/// the amount of each claim.
pub fn limit_deductions(
    net: Amount,
    claims: &[DeductionClaim],
    limits: &DeductionLimits,
) -> DeductionResult {
    limit_deductions_as(net, claims, limits, WRITS_LIMIT)
}

/// [`limit_deductions`] with a given variant of [`WritsLimit`] (used by the tests of every
/// variant).
pub fn limit_deductions_as(
    net: Amount,
    claims: &[DeductionClaim],
    limits: &DeductionLimits,
    variant: WritsLimit,
) -> DeductionResult {
    let alimony = has_alimony(claims);
    let ceiling_rate = if alimony {
        limits.alimony.value()
    } else {
        limits.writs_total.value()
    };
    let mut c = Calc::off();
    let lim = LimitVals::input(&mut c, limits, alimony);
    let net_v = c.amount("net", net, Source::Input);
    let mut withheld = vec![Amount::ZERO; claims.len()];
    let mut used_before = vec![Used::default(); claims.len()];
    let mut shared = vec![None; claims.len()];
    let mut limited_by = vec![None; claims.len()];
    let mut order: Vec<usize> = (0..claims.len()).collect();
    order.sort_by_key(|i| claims[*i].group);
    let mut used = Used::default();
    let mut k = 0;
    while k < order.len() {
        let group = claims[order[k]].group;
        let members: Vec<usize> = order[k..]
            .iter()
            .take_while(|i| claims[**i].group == group)
            .copied()
            .collect();
        k += members.len();
        // The writs of one queue are taken together; the other claims one after another.
        let batches: Vec<Vec<usize>> = if shares_limit(group) && members.len() > 1 {
            vec![members]
        } else {
            members.into_iter().map(|i| vec![i]).collect()
        };
        for batch in batches {
            let dues: Vec<Val> = batch
                .iter()
                .map(|i| c.amount("claim", claims[*i].due, Source::Input))
                .collect();
            let u = UsedVals::input(&mut c, &used);
            let mut took = Amount::ZERO;
            for (pos, i) in batch.iter().enumerate() {
                let group_claims = (batch.len() > 1).then_some(GroupClaims {
                    claims: &dues,
                    index: pos,
                    variant,
                });
                // Each claim is recorded separately, so that its reasons say which limit cut it.
                let mut rc = Calc::on();
                let take_v = withheld_t(
                    &mut rc,
                    &net_v,
                    &dues[pos],
                    group,
                    &lim,
                    &u,
                    group_claims.as_ref(),
                );
                let take = take_v.amount();
                limited_by[*i] = rc
                    .finish("payroll.deduction_limits", &take_v)
                    .and_then(|t| limit_reason_of(t.reasons()));
                used_before[*i] = used;
                withheld[*i] = take;
                took += take;
            }
            if batch.len() > 1 {
                // What the writs would take without sharing: under (а) each within its own limit,
                // under (б) and (в) the claims.
                let own_cap = match variant {
                    WritsLimit::EachWrit => Some(net.max_of(Amount::ZERO).mul_dec(
                        if group == DeductionGroup::Damage {
                            limits.damage.value()
                        } else {
                            limits.general.value()
                        },
                    )),
                    WritsLimit::SharedInProportion | WritsLimit::SharedInOrder => None,
                };
                let total: Amount = batch
                    .iter()
                    .map(|i| {
                        let due = claims[*i].due.max_of(Amount::ZERO);
                        // saturate: an optional value that was not entered means none (0 / empty),
                        // as the form shows it
                        own_cap.map_or(due, |cap| due.min_of(cap))
                    })
                    .sum();
                if took < total {
                    for i in &batch {
                        shared[*i] = Some(Shared {
                            members: batch.clone(),
                            pool: took,
                        });
                    }
                }
            }
            if group != DeductionGroup::Voluntary {
                used.all += took;
                if !matches!(group, DeductionGroup::Alimony | DeductionGroup::AlimonyDebt) {
                    used.writs += took;
                }
            }
        }
    }
    let net = if net.is_positive() { net } else { Amount::ZERO };
    DeductionResult {
        withheld,
        ceiling: net.mul_dec(ceiling_rate),
        ceiling_rate: Exact::new(ceiling_rate),
        used: used_before,
        shared,
        limited_by,
    }
}

/// The limits as values of a calculation: the shares of the net (the parameters with their sources)
/// and the employee's ceiling, which is `alimony` when there is alimony and `writs_total`
/// otherwise.
#[derive(Debug, Clone)]
pub struct LimitVals {
    pub general: Val,
    pub writs_total: Val,
    pub damage: Val,
    pub ceiling: Val,
    /// Whether the ceiling is the one with alimony.
    pub alimony: bool,
}

impl LimitVals {
    /// The limits without sources (the plain calculation).
    pub fn input(c: &mut Calc, limits: &DeductionLimits, alimony: bool) -> Self {
        LimitVals {
            general: c.rate("generalLimit", limits.general.value(), Source::Input),
            writs_total: c.rate("writsLimit", limits.writs_total.value(), Source::Input),
            damage: c.rate("damageLimit", limits.damage.value(), Source::Input),
            ceiling: if alimony {
                c.rate("alimonyLimit", limits.alimony.value(), Source::Input)
            } else {
                c.rate("writsLimit", limits.writs_total.value(), Source::Input)
            },
            alimony,
        }
    }
}

/// [`Used`] as operands of a calculation.
#[derive(Debug, Clone)]
pub struct UsedVals {
    pub all: Val,
    pub writs: Val,
}

impl UsedVals {
    /// The amounts without sources (the plain calculation).
    pub fn input(c: &mut Calc, used: &Used) -> Self {
        UsedVals {
            all: c.amount("usedBefore", used.all, Source::Input),
            writs: c.amount("usedByWrits", used.writs, Source::Input),
        }
    }
}

/// `round2(net × share)`, a limit as a share of the net (`Amount::mul_dec`).
fn share_of(c: &mut Calc, net: &Val, share: &Val) -> Val {
    let v = c.mul(net, share);
    c.money(&v)
}

/// The claims of the writs of one queue taken together ([`shares_limit`]): the claim of each
/// document, in document order. `index` is the one being calculated, and `variant` is how they
/// share the limits ([`WRITS_LIMIT`]).
#[derive(Debug, Clone, Copy)]
pub struct GroupClaims<'a> {
    pub claims: &'a [Val],
    pub index: usize,
    pub variant: WritsLimit,
}

/// `cap − used`; `cap` itself when nothing was used.
fn left_of(c: &mut Calc, cap: Val, used: &Val) -> Val {
    c.sub_nonzero(&cap, used)
}

/// `min(v, cap)` with the reason of the limit; adds a node only when the limit cuts the value.
fn cut(c: &mut Calc, v: Val, cap: &Val, reason: impl FnOnce() -> Reason) -> Val {
    if cap.decimal() < v.decimal() {
        let m = c.min(&v, cap);
        c.because(m, reason)
    } else {
        v
    }
}

/// The amount withheld for one claim (rule `payroll.deduction_limits`), given what the claims
/// before it in the order took. A voluntary deduction takes the claim itself. Alimony takes at most
/// what is left of the ceiling. A writ on damage to health takes at most its 50 %, another writ at
/// most 20 %, and an order of the employer at most what the writs, the damages and the orders
/// before it left of the general 20 %; each of these three is also limited to what the writs before
/// it left of the 50 % and to what is left of the ceiling. The result is never below zero, and a
/// non-positive net withholds nothing that is limited.
///
/// The writs of one queue (`group_claims`, [`WritsLimit`]):
/// * (а) each claim is cut to its own 20 % (50 % for damage to health); the general limits cut the
///   sum of these amounts, and what they leave is split in proportion to the amounts;
/// * (б) the limits cut the claims of all the writs together, and what they leave is split in
///   proportion to the claims;
/// * (в) the limits cut the claims of all the writs together, and what they leave goes to the
///   documents in their order.
///
/// A proportional share is cut to the kopeck, and the leftover kopecks go to the largest
/// remainders, the first of equal ones (`Calc::allocate`, the method of the largest remainder of
/// `Amount::allocate`).
pub fn withheld_t(
    c: &mut Calc,
    net: &Val,
    claim: &Val,
    group: DeductionGroup,
    lim: &LimitVals,
    used: &UsedVals,
    group_claims: Option<&GroupClaims<'_>>,
) -> Val {
    let net = non_negative_t(c, net);
    let claim = non_negative_t(c, claim);
    if group == DeductionGroup::Voluntary {
        c.note(r::DEDUCTION_VOLUNTARY);
        return claim;
    }
    // The writs of the queue that are taken together.
    let shared = group_claims.filter(|g| g.claims.len() > 1 && shares_limit(group));
    let ceiling_code = if lim.alimony {
        r::DEDUCTION_LIMIT_ALIMONY
    } else {
        r::DEDUCTION_LIMIT_WRITS_TOTAL
    };
    let limit_reason = |code: &'static str, share: &Val, cap: &Val, used: Option<&Val>| {
        let mut reason = Reason::new(code)
            .param("net", net.amount())
            .param("limit", Value::rate(share.decimal()))
            .param("cap", cap.amount());
        if let Some(u) = used {
            reason = reason.param("used", u.amount());
        }
        reason
    };
    let ceiling = share_of(c, &net, &lim.ceiling);
    let ceiling_left = left_of(c, ceiling.clone(), &used.all);
    let v = match group {
        DeductionGroup::Alimony | DeductionGroup::AlimonyDebt => {
            cut(c, claim, &ceiling_left, || {
                limit_reason(ceiling_code, &lim.ceiling, &ceiling, Some(&used.all))
            })
        }
        DeductionGroup::Damage
        | DeductionGroup::Writ
        | DeductionGroup::Article127
        | DeductionGroup::Voluntary => {
            let (own, own_left, code, share, own_used) = match group {
                DeductionGroup::Damage => {
                    let cap = share_of(c, &net, &lim.damage);
                    (
                        cap.clone(),
                        cap,
                        r::DEDUCTION_LIMIT_DAMAGE,
                        &lim.damage,
                        None,
                    )
                }
                // The accepted method: the writs and the orders share one 20 %, the writs first. An
                // order takes what they left, and nothing if they took more (`used.writs` is
                // everything but the alimony, ч. 3 ст. 128 КЗпП).
                DeductionGroup::Article127 => {
                    let cap = share_of(c, &net, &lim.general);
                    let left = left_of(c, cap.clone(), &used.writs);
                    (
                        cap,
                        left,
                        r::DEDUCTION_LIMIT_ORDERS,
                        &lim.general,
                        Some(&used.writs),
                    )
                }
                // The voluntary ones returned above, the alimony is the arm above.
                DeductionGroup::Writ
                | DeductionGroup::Voluntary
                | DeductionGroup::Alimony
                | DeductionGroup::AlimonyDebt => {
                    let cap = share_of(c, &net, &lim.general);
                    (
                        cap.clone(),
                        cap,
                        r::DEDUCTION_LIMIT_WRIT,
                        &lim.general,
                        None,
                    )
                }
            };
            let own_cut = |c: &mut Calc, v: Val| {
                cut(c, v, &own_left, || {
                    limit_reason(code, share, &own, own_used)
                })
            };
            // The general limits take the following: under (а), the amounts of all the writs of the
            // queue, each within its own limit; under (б) and (в), their claims together, within
            // one such limit; for a single claim, the claim within its own limit.
            let amounts: Option<Vec<Val>> = shared.map(|g| match g.variant {
                WritsLimit::EachWrit => g.claims.iter().map(|v| own_cut(c, v.clone())).collect(),
                WritsLimit::SharedInProportion | WritsLimit::SharedInOrder => g.claims.to_vec(),
            });
            let input = match (&amounts, shared) {
                (Some(a), Some(g)) => {
                    let s = c.sum(a);
                    let s = c.as_unit(s, Unit::Money);
                    match g.variant {
                        WritsLimit::EachWrit => s,
                        WritsLimit::SharedInProportion | WritsLimit::SharedInOrder => own_cut(c, s),
                    }
                }
                _ => own_cut(c, claim.clone()),
            };
            let writs = share_of(c, &net, &lim.writs_total);
            let writs_left = left_of(c, writs.clone(), &used.writs);
            let v = cut(c, input, &writs_left, || {
                limit_reason(
                    r::DEDUCTION_LIMIT_WRITS_TOTAL,
                    &lim.writs_total,
                    &writs,
                    Some(&used.writs),
                )
            });
            let pool = cut(c, v, &ceiling_left, || {
                limit_reason(ceiling_code, &lim.ceiling, &ceiling, Some(&used.all))
            });
            match (shared, amounts) {
                (Some(g), Some(amounts)) => share_of_pool(c, g, &amounts, &pool),
                _ => pool,
            }
        }
    };
    non_negative_t(c, &v)
}

/// The amount of the writ `g.index` of a queue taken together ([`withheld_t`]). `amounts` is what
/// each writ brings (under (а), its amount within its own limit; under (б) and (в), its claim), and
/// `pool` is what the limits left to the queue. If the pool covers them all, the writ gets its own
/// amount; otherwise its share: in proportion under (а) and (б), in the order of the documents
/// under (в).
fn share_of_pool(c: &mut Calc, g: &GroupClaims<'_>, amounts: &[Val], pool: &Val) -> Val {
    let all: Amount = amounts.iter().map(Val::amount).sum();
    let mine = amounts[g.index].clone();
    if pool.amount() >= all {
        // The limits leave enough for all the writs of the queue.
        return mine;
    }
    let pool = non_negative_t(c, pool);
    let reason = || {
        Reason::new(r::DEDUCTION_SHARED_LIMIT)
            .param("pool", pool.amount())
            .param("claims", all)
            .param("claim", mine.amount())
            .param("documents", Value::count(g.claims.iter().tally()))
    };
    match g.variant {
        WritsLimit::EachWrit | WritsLimit::SharedInProportion => {
            let shares = match c.allocate(&pool, amounts) {
                Ok(shares) => shares,
                // The amounts of the queue add up to zero. The guard above lets them through only
                // for a negative pool (more was taken earlier than the ceiling), which is zero now,
                // so there is nothing to share.
                Err(KernelError::ZeroWeights) => return pool,
                Err(e) => overflow(&e),
            };
            let r = reason();
            c.because(shares[g.index].clone(), r)
        }
        WritsLimit::SharedInOrder => {
            // The earlier documents take first: min(claim, pool − min(earlier claims, pool)).
            let left = if g.index == 0 {
                pool.clone()
            } else {
                let before = match &amounts[..g.index] {
                    [one] => one.clone(),
                    many => {
                        let s = c.sum(many);
                        c.as_unit(s, Unit::Money)
                    }
                };
                let taken = if before.decimal() > pool.decimal() {
                    c.min(&before, &pool)
                } else {
                    before
                };
                c.sub_nonzero(&pool, &taken)
            };
            if left.decimal() < mine.decimal() {
                let m = c.min(&mine, &left);
                let r = reason();
                c.because(m, r)
            } else {
                mine
            }
        }
    }
}

/// The net of the month, which is the base of the deductions (ч. 1 ст. 70 Закону № 1404-VIII: after
/// the taxes, including the taxes of the separate documents of the month):
/// `accrued − (pdfo + militaryLevy)`, with the zero parts left out.
pub fn net_t(c: &mut Calc, accrued: &Val, taxes: &[Val]) -> Val {
    let taxes = taxes_sum_t(c, taxes);
    c.sub_nonzero(accrued, &taxes)
}

/// The taxes withheld from the month's wages: the sum of the non-zero parts (one part gives the
/// part itself, none gives zero).
pub fn taxes_sum_t(c: &mut Calc, taxes: &[Val]) -> Val {
    let taxes: Vec<Val> = taxes.iter().filter(|t| !t.is_zero()).cloned().collect();
    match taxes.as_slice() {
        [] => c.amount("zero", Amount::ZERO, Source::Constant),
        [one] => one.clone(),
        many => {
            let sum = c.sum(many);
            c.as_unit(sum, Unit::Money)
        }
    }
}

/// The alimony base after the taxes attributable to it (Перелік № 146): the month's taxes in the
/// proportion of the alimony base to the taxable income,
/// `alimonyBase − round2(taxes × min(alimonyBase, taxable) / taxable)`. Zero if there is no taxable
/// income or no alimony base.
pub fn alimony_net_t(c: &mut Calc, alimony_base: &Val, taxes: &Val, taxable: &Val) -> Val {
    part_after_taxes_t(
        c,
        alimony_base,
        taxes,
        taxable,
        r::ALIMONY_BASE_SHARE_OF_TAXES,
    )
}

/// A part of the income after the taxes attributable to it:
/// `part − round2(taxes × min(part, whole) / whole)` with `reason`; zero if there is no whole or no
/// part. This gives the alimony base ([`alimony_net_t`]) and the after-tax earnings for the time
/// from the «Утримувати з» date of an order ([`deduction_reasons::DEDUCTION_BASE_FROM_START`]).
pub fn part_after_taxes_t(
    c: &mut Calc,
    part: &Val,
    taxes: &Val,
    whole: &Val,
    reason: impl IntoReason,
) -> Val {
    if !(whole.is_positive() && part.is_positive()) {
        return c.amount("zero", Amount::ZERO, Source::Constant);
    }
    let within = if whole.decimal() < part.decimal() {
        c.min(part, whole)
    } else {
        part.clone()
    };
    let t = c.mul(taxes, &within);
    let t = share_of_taxes(c, &t, whole);
    let t = c.money(&t);
    let v = c.sub(part, &t);
    c.because(v, reason)
}

/// An overflow of the amounts of a payroll: a panic, as of every operation of [`Calc`]
/// (`kernel::trace::calc`) — the amounts of a payroll are far below the range of a decimal.
#[expect(
    clippy::panic,
    reason = "an overflow of decimals panics in every operation of Calc; the amounts of a payroll do not reach it"
)]
pub(crate) fn overflow(e: &KernelError) -> ! {
    panic!("payroll: the amounts overflow: {e}")
}

/// `taxes × part / taxable` of [`alimony_net_t`].
#[expect(
    clippy::expect_used,
    reason = "the taxable income is positive (checked by the caller) and the part is not above \
              it, so the quotient is not above the taxes: no division by zero, no overflow"
)]
fn share_of_taxes(c: &mut Calc, taxes_by_part: &Val, taxable: &Val) -> Val {
    c.div(taxes_by_part, taxable)
        .expect("the taxable income is positive")
}

/// The share of the base that a deduction takes: the common fraction set by the court (ст. 183 СК)
/// or the percentage of the order as a coefficient.
pub enum Portion<'a> {
    /// The field «Частка», `kernel::Fraction`, with its numerator and denominator. The base is
    /// multiplied by the numerator and divided by the denominator; the fraction itself is never
    /// rounded (1/3 has no finite decimal).
    Fraction { num: &'a Val, den: &'a Val },
    /// A coefficient with a finite decimal (the percent of the order ÷ 100).
    Coef(&'a Val),
}

/// `base × num ÷ den` of [`Portion::Fraction`].
#[expect(
    clippy::expect_used,
    reason = "the denominator of a `kernel::Fraction` is never zero (0 < num ≤ den)"
)]
fn by_fraction(c: &mut Calc, base: &Val, num: &Val, den: &Val) -> Val {
    let v = c.mul(base, num);
    c.div(&v, den)
        .expect("the denominator of a fraction is not zero")
}

/// Alimony as a share of the base (ст. 183 СК): `round2(base × num / den)` (rounded once, as an
/// amount) or `round2(base × coefficient)`, and not less than the guaranteed minimum `minimum` if
/// the decision says so (абз. 2 ч. 2 ст. 182 СК). Returns `(the amount, raised to the minimum)`.
pub fn alimony_share_t(
    c: &mut Calc,
    base: &Val,
    share: Portion<'_>,
    minimum: Option<&Val>,
) -> (Val, bool) {
    let v = match share {
        Portion::Fraction { num, den } => by_fraction(c, base, num, den),
        Portion::Coef(k) => c.mul(base, k),
    };
    let v = c.money(&v);
    let v = match minimum {
        Some(min) if min.decimal() > v.decimal() => {
            let m = c.max(&v, min);
            let m = c.because(m, || {
                Reason::new(r::ALIMONY_MIN_GUARANTEED)
                    .param("share", v.amount())
                    .param("minimum", min.amount())
            });
            return (m, true);
        }
        Some(min) => {
            c.note(|| {
                Reason::new(r::ALIMONY_ABOVE_MINIMUM)
                    .param("share", v.amount())
                    .param("minimum", min.amount())
            });
            v
        }
        None => v,
    };
    (v, false)
}

/// What an order of alimony owes and what it has withheld above the amounts due before a month,
/// month by month (СК ст. 195 ч. 3: the debt is counted by the executor): the shortfall of a month becomes
/// arrears (Закон № 1404-VIII, ст. 71 ч. 6 абз. 2) that only a later withholding covers; the
/// overpayment of another month never lessens it — the employer does not set the claims of alimony
/// off (ЦК ст. 602 ч. 1 п. 2), only the executor's calculation of the arrears may take all the
/// sums paid into account (ст. 71 ч. 3, 4; СК ст. 195 ч. 3).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AlimonyBalance {
    /// Not withheld yet: carried to the next month.
    pub arrears: Amount,
    /// Withheld above the amounts due, of all the months: only named, never set off.
    pub overpaid: Amount,
    /// The arrears of the run of the months that gave `arrears` start with: the executor's
    /// calculation, else nothing.
    pub start: Amount,
    /// Due in the months of the run.
    pub due: Amount,
    /// Withheld in the months of the run.
    pub withheld: Amount,
}

impl AlimonyBalance {
    /// The arrears calculated by the executor (ст. 71 ч. 3, 4 Закону № 1404-VIII): the months
    /// before the date of the calculation, their overpayments included, are in it.
    pub fn calculated(debt: Amount) -> Self {
        AlimonyBalance {
            arrears: debt,
            start: debt,
            ..AlimonyBalance::default()
        }
    }

    /// The balance after a month with `due` and `withheld`: what is withheld above the arrears and
    /// the amount due is an overpayment, and a new run starts from zero.
    #[must_use]
    pub fn after(self, due: Amount, withheld: Amount) -> Self {
        let left = self.arrears + due - withheld;
        if left.is_positive() {
            return AlimonyBalance {
                arrears: left,
                due: self.due + due,
                withheld: self.withheld + withheld,
                ..self
            };
        }
        AlimonyBalance {
            overpaid: self.overpaid - left,
            ..AlimonyBalance::default()
        }
    }
}

/// `round2(base × percent / 100)`: the trade union dues, a percentage deduction.
pub fn percent_of_t(c: &mut Calc, base: &Val, percent: &Val) -> Val {
    let hundred = Hundred::new(c, "hundred", Unit::Coef);
    let v = c.mul(base, percent);
    let v = hundred.divide(c, &v);
    c.money(&v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use rust_decimal_macros::dec;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    /// The limits seeded on 05.10.2016 (`deduction_limit_*`): 20 % / 50 % / 70 % / 50 %.
    const LIMITS: DeductionLimits = DeductionLimits {
        general: Share::fraction(20, 2),
        writs_total: Share::fraction(50, 2),
        alimony: Share::fraction(70, 2),
        damage: Share::fraction(50, 2),
    };

    #[test]
    fn deduction_limits() {
        use DeductionGroup::*;
        // G6: the net is 23 100; alimony of 5 775 is within 70 %; the union dues and the loan are
        // voluntary.
        let r = limit_deductions(
            a("23100"),
            &[
                DeductionClaim {
                    group: Alimony,
                    due: a("5775"),
                },
                DeductionClaim {
                    group: Voluntary,
                    due: a("300"),
                },
                DeductionClaim {
                    group: Voluntary,
                    due: a("2000"),
                },
            ],
            &LIMITS,
        );
        assert_eq!(r.withheld, vec![a("5775.00"), a("300.00"), a("2000.00")]);
        assert_eq!(r.ceiling, a("16170.00"));
        // G7: net 6 930; alimony 3 512 + arrears 1 500 → 70 % = 4 851: arrears 1 339
        let r = limit_deductions(
            a("6930"),
            &[
                DeductionClaim {
                    group: AlimonyDebt,
                    due: a("1500"),
                },
                DeductionClaim {
                    group: Alimony,
                    due: a("3512"),
                },
            ],
            &LIMITS,
        );
        assert_eq!(r.withheld, vec![a("1339.00"), a("3512.00")]);
        assert_eq!(r.ceiling, a("4851.00"));
        // The arrears come after the current alimony: 3 512 were used before them.
        assert_eq!(r.used[0].all, a("3512.00"));
        // Two writs, each ≤ 20 % (variant (а)): 10 000 × 20 % = 2 000 each. The employer's order
        // gets what they left of the general 20 %: 2 000 − 4 000 < 0, so nothing.
        let r = limit_deductions(
            a("10000"),
            &[
                DeductionClaim {
                    group: Writ,
                    due: a("3000"),
                },
                DeductionClaim {
                    group: Writ,
                    due: a("3000"),
                },
                DeductionClaim {
                    group: Article127,
                    due: a("3000"),
                },
            ],
            &LIMITS,
        );
        assert_eq!(r.withheld, vec![a("2000.00"), a("2000.00"), a("0.00")]);
        assert_eq!(r.shared, vec![None, None, None]);
        assert_eq!(
            r.limited_by[2].as_ref().map(Reason::code),
            Some(r::DEDUCTION_LIMIT_ORDERS)
        );
        // Two orders of the employer share one 20 % limit (ст. 128 ч. 1 КЗпП).
        let r = limit_deductions(
            a("15400"),
            &[
                DeductionClaim {
                    group: Article127,
                    due: a("2000"),
                },
                DeductionClaim {
                    group: Article127,
                    due: a("2000"),
                },
            ],
            &LIMITS,
        );
        assert_eq!(r.withheld, vec![a("2000.00"), a("1080.00")]);
        // There is nothing to withhold from a non-positive net (voluntary deductions are still
        // requested).
        let r = limit_deductions(
            a("-5"),
            &[DeductionClaim {
                group: Alimony,
                due: a("100"),
            }],
            &LIMITS,
        );
        assert_eq!(r.withheld, vec![Amount::ZERO]);
    }

    /// The accepted method: the orders of the employer get what the writs left of the general 20 %;
    /// the alimony is not counted in it (ч. 3 ст. 128 КЗпП).
    #[test]
    fn the_orders_get_what_the_writs_left_of_the_general_20_percent() {
        use DeductionGroup::*;
        let net = a("15400");
        let order = || DeductionClaim {
            group: Article127,
            due: a("2000"),
        };
        // A writ 5 000 → 3 080,00 (20 %); the orders 2 000 + 2 000 → 0,00 + 0,00.
        let r = limit_deductions(net, &[writ("5000"), order(), order()], &LIMITS);
        assert_eq!(r.withheld, vec![a("3080.00"), a("0.00"), a("0.00")]);
        // A writ of 1 540 (10 %): the order gets 3 080 − 1 540 = 1 540,00, and the next one gets
        // nothing.
        let r = limit_deductions(net, &[writ("1540"), order(), order()], &LIMITS);
        assert_eq!(r.withheld, vec![a("1540.00"), a("1540.00"), a("0.00")]);
        // No writ: 2 000 + 1 080 (the orders share the 20 % in their order).
        let r = limit_deductions(net, &[order(), order()], &LIMITS);
        assert_eq!(r.withheld, vec![a("2000.00"), a("1080.00")]);
        // Alimony 5 000 is not in the 20 %: the order 2 000 ≤ 3 080; 7 000 ≤ 70 % = 10 780.
        let alimony = DeductionClaim {
            group: Alimony,
            due: a("5000"),
        };
        let r = limit_deductions(net, &[alimony, order()], &LIMITS);
        assert_eq!(r.withheld, vec![a("5000.00"), a("2000.00")]);
    }

    #[test]
    fn deduction_limits_follow_the_parameters() {
        let order = |due| DeductionClaim {
            group: DeductionGroup::Article127,
            due: a(due),
        };
        // A hypothetical general limit of 25 %: 7 700 × 25 % = 1 925.00.
        let limits = DeductionLimits {
            general: Share::fraction(25, 2),
            ..LIMITS
        };
        let r = limit_deductions(a("7700"), &[order("3460")], &limits);
        assert_eq!(r.withheld, vec![a("1925.00")]);
        assert_eq!(
            (r.ceiling, r.ceiling_rate),
            (a("3850.00"), Exact::new(dec!(0.50)))
        );
        // A hypothetical alimony ceiling of 60 %: 10 000 × 60 % = 6 000.00.
        let limits = DeductionLimits {
            alimony: Share::fraction(60, 2),
            ..LIMITS
        };
        let alimony = DeductionClaim {
            group: DeductionGroup::Alimony,
            due: a("7000"),
        };
        let r = limit_deductions(a("10000"), &[alimony], &limits);
        assert_eq!(r.withheld, vec![a("6000.00")]);
        assert_eq!(r.ceiling_rate, Exact::new(dec!(0.60)));
        // Damage to health has its own limit, here a hypothetical 40 %: 15 400 × 40 % = 6 160.00
        // (the 50 % of all the writs would give 7 700.00).
        let damage = DeductionClaim {
            group: DeductionGroup::Damage,
            due: a("10000"),
        };
        let r = limit_deductions(a("15400"), std::slice::from_ref(&damage), &LIMITS);
        assert_eq!(r.withheld, vec![a("7700.00")]);
        let limits = DeductionLimits {
            damage: Share::fraction(40, 2),
            ..LIMITS
        };
        let r = limit_deductions(a("15400"), &[damage], &limits);
        assert_eq!(r.withheld, vec![a("6160.00")]);
    }

    fn writ(due: &str) -> DeductionClaim {
        DeductionClaim {
            group: DeductionGroup::Writ,
            due: a(due),
        }
    }

    /// The trace of the writ `index` of a queue under `variant`: its amount and that the trace
    /// verifies; the reasons are checked by the callers.
    fn queue_trace(
        net: &str,
        claims: &[&str],
        index: usize,
        variant: WritsLimit,
    ) -> (Amount, kernel::trace::Trace) {
        let mut c = Calc::on();
        let lim = LimitVals::input(&mut c, &LIMITS, false);
        let net = c.amount("net", a(net), Source::Input);
        let claims: Vec<Val> = claims
            .iter()
            .enumerate()
            .map(|(k, due)| {
                let code = if k == index { "claim" } else { "otherClaim" };
                c.amount(code, a(due), Source::Input)
            })
            .collect();
        let used = UsedVals::input(&mut c, &Used::default());
        let g = GroupClaims {
            claims: &claims,
            index,
            variant,
        };
        let v = withheld_t(
            &mut c,
            &net,
            &claims[index],
            DeductionGroup::Writ,
            &lim,
            &used,
            Some(&g),
        );
        let t = c.finish("payroll.deduction_limits", &v).expect("on");
        assert!(t.verify().is_ok(), "{}", t.formula_text());
        (v.amount(), t)
    }

    /// [`WritsLimit`], the example: net 15 400,00, two writs of 5 000,00. (а) 3 080,00 + 3 080,00,
    /// to pay 9 240,00; (б) 1 540,00 + 1 540,00, to pay 12 320,00; (в) 3 080,00 + 0,00. The variant
    /// in force is (а).
    #[test]
    fn the_variants_of_several_writs() {
        assert_eq!(WRITS_LIMIT, WritsLimit::EachWrit);
        let two = [writ("5000"), writ("5000")];
        let net = a("15400");
        let paid = |r: &DeductionResult| net - r.withheld.iter().copied().sum::<Amount>();
        // (а): 15 400 × 20 % = 3 080,00 each; 6 160,00 ≤ 50 % = 7 700,00
        let r = limit_deductions_as(net, &two, &LIMITS, WritsLimit::EachWrit);
        assert_eq!(r.withheld, vec![a("3080.00"), a("3080.00")]);
        assert_eq!(paid(&r), a("9240.00"));
        assert_eq!(r.shared, vec![None, None]);
        assert_eq!(limit_deductions(net, &two, &LIMITS), r);
        // (б): one 3 080,00 × 5 000 / 10 000 = 1 540,00 each
        let r = limit_deductions_as(net, &two, &LIMITS, WritsLimit::SharedInProportion);
        assert_eq!(r.withheld, vec![a("1540.00"), a("1540.00")]);
        assert_eq!(paid(&r), a("12320.00"));
        // (в): one 3 080,00, the first document first
        let r = limit_deductions_as(net, &two, &LIMITS, WritsLimit::SharedInOrder);
        assert_eq!(r.withheld, vec![a("3080.00"), a("0.00")]);
        assert_eq!(paid(&r), a("12320.00"));
        // The traces give the same amounts.
        for (variant, amounts) in [
            (WritsLimit::EachWrit, ["3080.00", "3080.00"]),
            (WritsLimit::SharedInProportion, ["1540.00", "1540.00"]),
            (WritsLimit::SharedInOrder, ["3080.00", "0.00"]),
        ] {
            for (index, amount) in amounts.iter().enumerate() {
                let (v, _) = queue_trace("15400", &["5000", "5000"], index, variant);
                assert_eq!(v, a(amount), "{variant:?}, writ {index}");
            }
        }
    }

    /// Variant (а): each writ stays within its own 20 %; when the writs exceed the general limit of
    /// 50 % (70 % with alimony for children), it is split in proportion to their amounts.
    #[test]
    fn each_writ_has_its_own_20_percent_within_the_general_limit() {
        use DeductionGroup::*;
        let net = a("15400");
        // 6 000 → 3 080,00 (20 %), 3 000 → 3 000,00; 6 080,00 ≤ 7 700,00
        let r = limit_deductions(net, &[writ("6000"), writ("3000")], &LIMITS);
        assert_eq!(r.withheld, vec![a("3080.00"), a("3000.00")]);
        // Three of 2 000,00: all of them, 6 000,00 ≤ 7 700,00.
        let r = limit_deductions(net, &[writ("2000"), writ("2000"), writ("2000")], &LIMITS);
        assert_eq!(r.withheld, vec![a("2000.00"), a("2000.00"), a("2000.00")]);
        // 5 000, 5 000, 2 000 → 3 080 + 3 080 + 2 000 = 8 160 > 7 700: 7 700 × 3 080 / 8 160 =
        // 2 906,3725… → 2 906,37 (twice), 7 700 × 2 000 / 8 160 = 1 887,2549… → 1 887,25. The total
        // is 7 699,99, so the kopeck goes to the largest remainder (0,0049 > 0,0025): 1 887,26.
        let r = limit_deductions(net, &[writ("5000"), writ("5000"), writ("2000")], &LIMITS);
        assert_eq!(r.withheld, vec![a("2906.37"), a("2906.37"), a("1887.26")]);
        assert_eq!(
            r.shared[2],
            Some(Shared {
                members: vec![0, 1, 2],
                pool: a("7700.00")
            })
        );
        // With alimony of 9 000: 70 % = 10 780 − 9 000 = 1 780 for 3 080 + 3 000; 1 780 × 3 080 /
        // 6 080 = 901,710… → 901,71; 1 780 × 3 000 / 6 080 = 878,289… → 878,29.
        let alimony = DeductionClaim {
            group: Alimony,
            due: a("9000"),
        };
        let r = limit_deductions(net, &[writ("5000"), writ("3000"), alimony], &LIMITS);
        assert_eq!(r.withheld, vec![a("901.71"), a("878.29"), a("9000.00")]);
        // Damage comes first: 50 % = 7 700 − 6 000 = 1 700 for 3 080 + 3 000; 1 700 × 3 080 / 6 080
        // = 861,184… → 861,18; 1 700 × 3 000 / 6 080 = 838,815… → 838,82.
        let damage = DeductionClaim {
            group: Damage,
            due: a("6000"),
        };
        let r = limit_deductions(net, &[writ("5000"), writ("3000"), damage], &LIMITS);
        assert_eq!(r.withheld, vec![a("861.18"), a("838.82"), a("6000.00")]);
        // The trace of a share: allocate(pool, the amounts within 20 %)[index].
        let (v, t) = queue_trace("15400", &["5000", "5000", "2000"], 2, WritsLimit::EachWrit);
        assert_eq!(v, a("1887.26"));
        assert!(t.reason(r::DEDUCTION_LIMIT_WRIT).is_some());
        assert!(t.reason(r::DEDUCTION_LIMIT_WRITS_TOTAL).is_some());
        assert!(t.reason(r::DEDUCTION_SHARED_LIMIT).is_some());
    }

    /// Variant (б): one 20 % for the writs of the kind, in proportion to the claims;
    /// the kopecks of the rounding go to the largest remainders, the first of equal ones.
    #[test]
    fn the_writs_of_one_queue_share_the_limit_in_proportion() {
        use DeductionGroup::*;
        let b = WritsLimit::SharedInProportion;
        // 15 400 × 20 % = 3 080: 3 080 × 6 000 / 9 000 = 2 053,33; × 3 000 / 9 000 = 1 026,67
        let r = limit_deductions_as(a("15400"), &[writ("6000"), writ("3000")], &LIMITS, b);
        assert_eq!(r.withheld, vec![a("2053.33"), a("1026.67")]);
        // Three equal claims: 1 026,666… is cut to 1 026,66 × 3 = 3 079,98, and the two kopecks go
        // to the first two.
        let r = limit_deductions_as(
            a("15400"),
            &[writ("2000"), writ("2000"), writ("2000")],
            &LIMITS,
            b,
        );
        assert_eq!(r.withheld, vec![a("1026.67"), a("1026.67"), a("1026.66")]);
        // The claims fit, so nothing is shared.
        let r = limit_deductions_as(a("15400"), &[writ("1000"), writ("2000")], &LIMITS, b);
        assert_eq!(r.withheld, vec![a("1000.00"), a("2000.00")]);
        assert_eq!(r.shared, vec![None, None]);
        // With alimony: 70 % = 10 780 − 9 000 = 1 780 left for the writs → 1 112,50 and 667,50.
        let alimony = DeductionClaim {
            group: Alimony,
            due: a("9000"),
        };
        let r = limit_deductions_as(
            a("15400"),
            &[writ("5000"), writ("3000"), alimony],
            &LIMITS,
            b,
        );
        assert_eq!(r.withheld, vec![a("1112.50"), a("667.50"), a("9000.00")]);
        // A damage first: 50 % = 7 700 − 6 000 = 1 700 → 1 062,50 and 637,50.
        let damage = DeductionClaim {
            group: Damage,
            due: a("6000"),
        };
        let r = limit_deductions_as(
            a("15400"),
            &[writ("5000"), writ("3000"), damage],
            &LIMITS,
            b,
        );
        assert_eq!(r.withheld, vec![a("1062.50"), a("637.50"), a("6000.00")]);
        // The trace of a share: allocate(pool, claims)[index] with the reason of the share.
        let (v, t) = queue_trace("15400", &["6000", "3000"], 0, b);
        assert_eq!(v, a("2053.33"));
        assert!(t.reason(r::DEDUCTION_LIMIT_WRIT).is_some());
        assert!(t.reason(r::DEDUCTION_SHARED_LIMIT).is_some());
    }

    /// Variant (в): one 20 % for the writs of the kind, in the order of the documents.
    #[test]
    fn the_writs_of_one_queue_take_the_limit_in_their_order() {
        let v = WritsLimit::SharedInOrder;
        // Of 3 080, 2 000 goes to the first, 1 080 to the second and nothing to the third.
        let r = limit_deductions_as(
            a("15400"),
            &[writ("2000"), writ("2000"), writ("2000")],
            &LIMITS,
            v,
        );
        assert_eq!(r.withheld, vec![a("2000.00"), a("1080.00"), a("0.00")]);
        let (amount, t) = queue_trace("15400", &["2000", "2000", "2000"], 1, v);
        assert_eq!(amount, a("1080.00"));
        assert!(t.reason(r::DEDUCTION_SHARED_LIMIT).is_some());
        let (amount, _) = queue_trace("15400", &["2000", "2000", "2000"], 2, v);
        assert_eq!(amount, Amount::ZERO);
    }

    /// The trace of a cut claim: `min(claim, round2(net × limit))` with the reason of the limit
    /// that cut it; the limits that did not cut are not in the tree.
    #[test]
    fn a_withheld_amount_is_traced_with_the_limit_that_cut_it() {
        let mut c = Calc::on();
        let lim = LimitVals::input(&mut c, &LIMITS, false);
        let net = c.amount("net", a("15400"), Source::Input);
        let claim = c.amount("claim", a("5000"), Source::Input);
        let used = UsedVals::input(&mut c, &Used::default());
        let v = withheld_t(
            &mut c,
            &net,
            &claim,
            DeductionGroup::Writ,
            &lim,
            &used,
            None,
        );
        // 15 400 × 20 % = 3 080,00
        assert_eq!(v.amount(), a("3080.00"));
        let t = c.finish("payroll.deduction_limits", &v).expect("on");
        assert_eq!(t.formula_text(), "min(claim, round2(net × generalLimit))");
        assert!(t.reason(r::DEDUCTION_LIMIT_WRIT).is_some());
        assert!(t.verify().is_ok());
        // The alimony base: taxable 9 000, base 9 000, taxes 2 070; 9 000 − 2 070 = 6 930 (9 000 ×
        // 0,77).
        let mut c = Calc::on();
        let base = c.amount("alimonyBase", a("9000"), Source::Input);
        let taxes = c.amount("taxes", a("2070"), Source::Input);
        let taxable = c.amount("taxable", a("9000"), Source::Input);
        let v = alimony_net_t(&mut c, &base, &taxes, &taxable);
        assert_eq!(v.amount(), a("6930.00"));
    }

    /// An example: 1 400,00 above in October, a full November, a
    /// December short of 850,00 (3 000,00 of 3 850,00): the shortfall is carried in full, the
    /// overpayment is not set off; January withholds 4 700,00.
    #[test]
    fn the_overpayment_of_alimony_does_not_cover_a_later_shortfall() {
        let months = [
            ("525", "1925", "0", "1400"),
            ("3850", "3850", "0", "1400"),
            ("3850", "3000", "850", "1400"),
            ("3850", "4700", "0", "1400"),
        ];
        let mut balance = AlimonyBalance::default();
        for (due, withheld, arrears, over) in months {
            balance = balance.after(a(due), a(withheld));
            assert_eq!(
                (balance.arrears, balance.overpaid),
                (a(arrears), a(over)),
                "{due} {withheld}"
            );
        }
        // Two short months in a row: the run keeps their sums (the operands of the trace).
        let run = AlimonyBalance::default()
            .after(a("3850"), a("3000"))
            .after(a("3850"), a("4000"));
        assert_eq!(run.arrears, a("700"));
        assert_eq!(
            (run.start, run.due, run.withheld),
            (Amount::ZERO, a("7700"), a("7000"))
        );
    }

    /// The executor's calculation replaces the months before it: 0,00 — the shortfall of December
    /// is gone with the overpayment; 500,00 and a January short of 100,00 — 600,00.
    #[test]
    fn the_calculation_of_the_executor_starts_the_arrears_anew() {
        assert_eq!(
            AlimonyBalance::calculated(Amount::ZERO),
            AlimonyBalance::default()
        );
        let b = AlimonyBalance::calculated(a("500")).after(a("3850"), a("3750"));
        assert_eq!((b.arrears, b.start), (a("600"), a("500")));
        assert_eq!(b.overpaid, Amount::ZERO);
    }

    proptest::proptest! {
        /// The invariant of the calculation that the payroll runs: alimony by a common fraction
        /// (`Portion::Fraction`, the trace) is `base × num / den` rounded to the kopeck once, the
        /// same as `Amount::part_of` and as the rational value in whole kopecks.
        #[test]
        fn alimony_by_a_fraction_is_rounded_once(
            kopecks in 0i64..10_000_000_000,
            num in 1u64..50,
            extra in 0u64..50,
        ) {
            let f = kernel::Fraction::new(num, num + extra).unwrap();
            let amount = Amount::from_scaled(kopecks);
            let mut c = Calc::off();
            let base = c.amount("base", amount, Source::Input);
            let n = c.coef("shareNumerator", f.num().into(), Source::Input);
            let d = c.coef("shareDenominator", f.den().into(), Source::Input);
            let (v, raised) =
                alimony_share_t(&mut c, &base, Portion::Fraction { num: &n, den: &d }, None);
            let p = i128::from(kopecks) * i128::from(f.num());
            let q = i128::from(f.den());
            let expected = Amount::from_scaled(i64::try_from((2 * p + q) / (2 * q)).unwrap());
            proptest::prop_assert!(!raised);
            proptest::prop_assert_eq!(v.amount(), expected);
            proptest::prop_assert_eq!(v.amount(), amount.part_of(f, kernel::Rounding::Kopeck));
        }
    }
}
