//! Register `payroll.deductions` (turnovers): deductions from wages by employee, order and kind,
//! that is, what the monthly payroll withheld under each deduction order.

use engine::prelude::*;

use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::calc::deductions::{account_of, group_of};
use crate::payroll::documents::deduction_order::{DeductionOrder, DeductionOrderHeader};
use crate::payroll::documents::payroll_accrual::model::DeductionLineRow;
use crate::payroll::domain::rules::{
    DeductionGroup, PAYROLL_LIMIT_BASE, PayrollLimitBase, WRITS_LIMIT, WritsLimit,
};
use crate::payroll::registers::ledger_rules::{
    base_meta, employee_of, mismatch, signed_value, under_any,
};
use engine::kinds;
use engine::typed::{Ref, RegisterRecord, TypedRow};
use engine::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};
use serde_json::json;
use std::collections::BTreeMap;

/// A movement of `payroll.deductions` (turnovers): what was due and what the monthly payroll
/// withheld under a deduction order for a month.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "payroll.deductions",
    label = "Утримання із заробітної плати",
    turnover
)]
pub struct DeductionMove {
    #[dim(label = "Працівник")]
    pub employee: Ref<kinds::Employee>,
    /// The deduction order; the dimension names a document (the report builder shows it so).
    #[dim(label = "Документ утримання", ctor = new(Some("document")))]
    pub order: Ref<DeductionOrder>,
    #[dim(label = "Місяць")]
    pub action_period: Period,
    #[resource(label = "Належить утримати")]
    pub due: Amount,
    #[resource(label = "Утримано")]
    pub withheld: Amount,
}

/// Register of the deductions: due and withheld by order and month.
pub const DEDUCTIONS_REGISTER: &str = DeductionMove::CODE;

/// Register definition `payroll.deductions` (generated from [`DeductionMove`]).
pub fn def() -> RegisterDef {
    DeductionMove::register_def()
}

/// `payroll.deductions_match_ledger`.
pub struct DeductionsMatchLedger;

pub const DEDUCTIONS_MATCH_LEDGER: &str = "payroll.deductions_match_ledger";

/// The taxes withheld from the wages: their accounts (the cards of the taxes) are
/// not deductions.
const WITHHOLDING: &[&str] = &[
    crate::payroll::registers::payroll_taxes::tax::PDFO_ITEM,
    crate::payroll::registers::payroll_taxes::tax::MILITARY_LEVY_ITEM,
];

impl Invariant for DeductionsMatchLedger {
    fn code(&self) -> &str {
        DEDUCTIONS_MATCH_LEDGER
    }

    fn label(&self) -> &str {
        "Утримання із зарплати відповідають дебету рахунку 661"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним); Інструкція № 291 рах. 66 (за видами утримань); КЗпП ст. 127, 128"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        base_meta(RuleMeta::of(self))
            .also(Basis::verified("КЗпП", "ст. 127, 128", 2026, 10, 23))
            .registers(&[DEDUCTIONS_REGISTER])
            .accounts(&[engine::acc::WAGES.code()])
            .legal_paths(&[ACCRUAL_DOC])
            .violation_test(
                "modules/payroll/backend/tests/it/payroll/settlements.rs::a_deduction_without_its_entry_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if doc.doc_type != ACCRUAL_DOC {
            return Ok(());
        }
        let mut sums: BTreeMap<Option<String>, (Decimal, Decimal)> = BTreeMap::new();
        // Overpaid wages are withheld on 661 itself, so they have no entry of their own.
        let mut on_661: BTreeMap<String, bool> = BTreeMap::new();
        for m in doc
            .movements
            .iter()
            .filter(|m| m.register == DEDUCTIONS_REGISTER)
        {
            if let Some(order) = m.row.dim(DeductionMove::F.order.name()) {
                let own = match on_661.get(order) {
                    Some(v) => *v,
                    None => {
                        let what = "вимір «Документ-підстава утримання» регістра";
                        let v = match engine::stored_id(Some(order), what)? {
                            Some(id) => match ctx.read.document_opt(&id)? {
                                Some(d) => {
                                    account_of(&d.header.text_at(DeductionOrderHeader::F.kind)?)
                                        == engine::acc::WAGES.code()
                                }
                                None => false,
                            },
                            None => false,
                        };
                        on_661.insert(order.to_string(), v);
                        v
                    }
                };
                if own {
                    continue;
                }
            }
            let v = signed_value(m, "withheld")?;
            if !v.is_zero() {
                sums.entry(
                    m.row
                        .dim(DeductionMove::F.employee.name())
                        .map(str::to_string),
                )
                .or_default()
                .0 += v;
            }
        }
        let mut withholding: Vec<String> = Vec::new();
        for code in WITHHOLDING {
            if let Some(s) = engine::core_catalogs::tax_settlement(&ctx.read, code)? {
                withholding.push(s.account().to_string());
            }
        }
        let withholding: Vec<&str> = withholding.iter().map(String::as_str).collect();
        for e in &doc.entries {
            let (dr, cr) = (&e.entry.dr, &e.entry.cr);
            if !ctx.chart.is_under(dr, engine::acc::WAGES.code())
                || under_any(&ctx.chart, cr, &withholding)
            {
                continue;
            }
            sums.entry(employee_of(&ctx.chart, dr, &e.entry.dr_sub))
                .or_default()
                .1 += e.entry.amount.decimal();
        }
        for (employee, (register, ledger)) in sums {
            if register == ledger {
                continue;
            }
            // saturate: a text for the user: no employee shows a dash
            let shown = employee.as_deref().map_or("—".to_string(), |e| ctx.name(e));
            out.push(mismatch(
                ctx,
                doc,
                "Утримання із заробітної плати",
                "дебет 661 (утримання)",
                json!({"employee": employee}),
                format!("Працівник: {shown}"),
                register,
                ledger,
            ));
        }
        Ok(())
    }
}

/// Code of `payroll.deduction_limits`.
pub const DEDUCTION_LIMITS: &str = "payroll.deduction_limits";

/// `payroll.deduction_limits` (template `Bounded`). The deductions a wage payment withheld from an
/// employee must fit within limits on the wages that payment pays after PDFO and the military levy
/// (ст. 70 ч. 1, 3 Закону № 1404-VIII: «під час кожної виплати»; the payroll counts without the
/// month's separate payments). This covers the monthly payroll (with the parameters in force on the
/// last day of the month), the salary of the first half of the month and the other separate
/// payments (on their day). All limited deductions together must not exceed
/// `payroll.deduction_limit_alimony` (70 %) with alimony for children, otherwise
/// `payroll.deduction_limit_writs_total` (50 %; ст. 128 ч. 1–3 КЗпП, ст. 70 ч. 2–3 Закону
/// № 1404-VIII). The writs, damages and employer's orders together must not exceed 50 %. The
/// employer's orders (ст. 127 КЗпП) together must not exceed what the writs and damages left of
/// `payroll.deduction_limit_general` (one 20 % of each payment for all of them, ст. 128 ч. 1 КЗпП).
/// A writ of the other kinds must not exceed the same 20 %, and a writ on damage to health must not
/// exceed `payroll.deduction_limit_damage` (ст. 70 ч. 2 Закону № 1404-VIII): each writ separately
/// under [`WritsLimit::EachWrit`], all writs of the kind together under the shared variants
/// ([`WRITS_LIMIT`]). Voluntary deductions (trade union dues, loans) are not limited. The rule is a
/// warning, because a limit changed after posting (a new value of the parameter dated back) leaves
/// the posted deductions over it until the payroll is recalculated.
pub struct DeductionLimits;

impl Invariant for DeductionLimits {
    fn code(&self) -> &str {
        DEDUCTION_LIMITS
    }

    fn label(&self) -> &str {
        "Утримання із зарплати не перевищують меж ст. 128 КЗпП"
    }

    fn norm(&self) -> &str {
        "КЗпП ст. 128 ч. 1–3 (20 %, 50 %, 70 % заробітної плати, що належить до виплати); Закон № 1404-VIII ст. 70 (база — після утримання податків)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("КЗпП", "ст. 128 ч. 1–3", 2026, 10, 23))
            .also(Basis::verified(
                "Закон № 1404-VIII",
                "ст. 70 ч. 1–3",
                2026,
                11,
                8,
            ))
            .area("payroll")
            .level(Level::L2)
            .gate(Gate::Commit)
            // A warning (the catalogue: Cm·Warn): the computation applies the limits itself, and a
            // parameter changed with a past date leaves the posted deductions over the new limit.
            .outcome(Outcome::Warn)
            .since("0.5.0")
            .cost(Cost::PerRecorder)
            .registers(&[DEDUCTIONS_REGISTER])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // The monthly payroll and the separate payments that withhold under writs, each payment
        // within its own limits.
        let separate =
            crate::payroll::documents::interim::INTERIM_TYPES.contains(&doc.doc_type.as_str());
        if (doc.doc_type != ACCRUAL_DOC && !separate)
            || !doc
                .movements
                .iter()
                .any(|m| m.register == DEDUCTIONS_REGISTER)
        {
            return Ok(());
        }
        let Some(d) = ctx.read.document_opt(&doc.id)? else {
            return Ok(());
        };
        // A separate payment takes its month and the limits on its day; the payroll takes the
        // header month and the limits at its end.
        let (p, limits_on) = if separate {
            (Period::of(d.date), d.date)
        } else {
            let Some(p) = crate::payroll::calc::doc_period(&d)? else {
                return Ok(());
            };
            (p, p.last_day())
        };
        let limits = crate::payroll::model::rates::deduction_limits(&ctx.read, limits_on)?;
        for t in d.rows(crate::payroll::calc::T_TAXES) {
            let Some(employee) = t.get_id("employee")? else {
                continue;
            };
            // The wages this payment pays after taxes (ст. 70 ч. 3 Закону № 1404-VIII: «під час
            // кожної виплати»). Under `PayrollLimitBase::Month`, it is the month's net including
            // the month's separate accrual documents.
            let own =
                t.get_amount("accrued")? - t.get_amount("pdfo")? - t.get_amount("militaryLevy")?;
            let month = !separate && PAYROLL_LIMIT_BASE == PayrollLimitBase::Month;
            let net = if month {
                own + t.get_amount("otherAccrued")?
                    - t.get_amount("otherPdfo")?
                    - t.get_amount("otherMilitaryLevy")?
            } else {
                own
            }
            .max_of(Amount::ZERO);
            let (mut limited, mut others, mut orders, mut alimony) =
                (Amount::ZERO, Amount::ZERO, Amount::ZERO, false);
            let (mut writs, mut damages) = (Amount::ZERO, Amount::ZERO);
            for r in d.rows(crate::payroll::calc::T_DEDUCTIONS) {
                if r.get_id("employee")? != Some(employee) {
                    continue;
                }
                let withheld = r.get_amount("withheld")?;
                match group_of(&r.text_at(DeductionLineRow::F.kind)?) {
                    DeductionGroup::Voluntary => {}
                    DeductionGroup::Alimony | DeductionGroup::AlimonyDebt => {
                        alimony = true;
                        limited += withheld;
                    }
                    g @ (DeductionGroup::Article127
                    | DeductionGroup::Writ
                    | DeductionGroup::Damage) => {
                        limited += withheld;
                        others += withheld;
                        // Under `EachWrit`, the largest writ is checked against its own limit;
                        // under the shared variants, all writs of the kind together.
                        let add = |sum: &mut Amount| match WRITS_LIMIT {
                            WritsLimit::EachWrit => *sum = (*sum).max_of(withheld),
                            WritsLimit::SharedInProportion | WritsLimit::SharedInOrder => {
                                *sum += withheld;
                            }
                        };
                        match g {
                            DeductionGroup::Article127 => orders += withheld,
                            DeductionGroup::Writ => add(&mut writs),
                            DeductionGroup::Damage => add(&mut damages),
                            // the arms above
                            DeductionGroup::Voluntary
                            | DeductionGroup::Alimony
                            | DeductionGroup::AlimonyDebt => {}
                        }
                    }
                }
            }
            let ceiling_rate = if alimony {
                limits.alimony.value()
            } else {
                limits.writs_total.value()
            };
            let name = ctx.name(&employee.to_string());
            let (writs_what, damages_what) = match WRITS_LIMIT {
                WritsLimit::EachWrit => (
                    "утримання за іншим виконавчим документом",
                    "утримання за документом про відшкодування шкоди здоров'ю",
                ),
                WritsLimit::SharedInProportion | WritsLimit::SharedInOrder => (
                    "утримання за іншими виконавчими документами разом",
                    "утримання за документами про відшкодування шкоди здоров'ю разом",
                ),
            };
            // The orders take only what the writs and the damages left of the 20 %.
            let before_orders = others - orders;
            for (what, withheld, rate, before, norm) in [
                (
                    "усі утримання",
                    limited,
                    ceiling_rate,
                    Amount::ZERO,
                    if alimony {
                        "ст. 128 ч. 3 КЗпП, ст. 70 ч. 3 Закону № 1404-VIII"
                    } else {
                        "ст. 128 ч. 1–2 КЗпП, ст. 70 ч. 3 Закону № 1404-VIII"
                    },
                ),
                (
                    "утримання за виконавчими документами й розпорядженнями",
                    others,
                    limits.writs_total.value(),
                    Amount::ZERO,
                    "ст. 128 ч. 1–2 КЗпП, ст. 70 ч. 2–3 Закону № 1404-VIII",
                ),
                (
                    "утримання за розпорядженнями роботодавця",
                    orders,
                    limits.general.value(),
                    before_orders,
                    "ст. 128 ч. 1 КЗпП",
                ),
                (
                    writs_what,
                    writs,
                    limits.general.value(),
                    Amount::ZERO,
                    "ст. 128 ч. 1 КЗпП, ст. 70 ч. 2 Закону № 1404-VIII",
                ),
                (
                    damages_what,
                    damages,
                    limits.damage.value(),
                    Amount::ZERO,
                    "ст. 70 ч. 2 Закону № 1404-VIII",
                ),
            ] {
                let cap = (net.mul_dec(rate) - before).max_of(Amount::ZERO);
                if withheld <= cap {
                    continue;
                }
                let percent = (rate * Decimal::ONE_HUNDRED).normalize();
                let left = if before.is_positive() {
                    format!(
                        "залишок після {} грн за виконавчими документами — ",
                        kernel::format_amount_ua(before)
                    )
                } else {
                    String::new()
                };
                out.push(
                    Finding::new(format!(
                        "{name}: {what} за {} — {} грн понад межу {percent} % суми до виплати {} грн ({left}{}, {norm})",
                        p.label_ua(),
                        kernel::format_amount_ua(withheld),
                        kernel::format_amount_ua(net),
                        kernel::format_amount_ua(cap),
                    ))
                    .document(doc.id)
                    .key(json!({"employee": employee, "limit": what}))
                    .magnitude((withheld - cap).decimal())
                    .cause("Межу утримань змінено після проведення нарахування, або утримання не перераховано")
                    .fix("Повторіть розрахунок зарплати за місяць: утримання понад межу перейдуть на наступні місяці")
                    .details(json!({
                        "employee": employee,
                        "withheld": withheld,
                        "limit": cap,
                        "rate": rate,
                        "net": net,
                    })),
                );
            }
        }
        Ok(())
    }
}
