//! Periodic information register `fop.tax_status` «ФОП: податковий статус»:
//! written by the document «Податковий статус», read by `model::status::Timeline`
//! (`InfoRegisterDef` for the report builder).

use engine::info_meta::InfoRegisterDef;
use engine::prelude::*;
use engine::typed::{AnyDocRef, InfoRecordValue, RegisterRecord};
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use crate::model::rates::YearRates;
use crate::model::status::{Group, Timeline};
use crate::queries::staff;
use crate::registers::fop_income::rule_months;

use crate::documents::fop_tax_status::{KvedLine, TaxStatusHeader};

/// A status record: dims `[document]`; the value is the header of the document «Податковий статус»
/// with its kinds of activity (each `{kved, main}`).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "fop.tax_status",
    label = "ФОП: податковий статус",
    info, overlap = exclusive, class = closing_input,
    org_scoped
)]
pub struct StatusRecord {
    #[dim(label = "Документ")]
    pub doc: AnyDocRef,
    #[value(flatten)]
    pub header: TaxStatusHeader,
    #[value(rows, label = "Види діяльності (КВЕД)")]
    pub kveds: Vec<KvedLine>,
}

/// Periodic register of the status.
pub const STATUS_REGISTER: &str = StatusRecord::CODE;

/// The description of the register: its value is the header of the document «Податковий статус
/// ФОП».
pub fn def() -> InfoRegisterDef {
    StatusRecord::info_def()
}

// --- `fop.group_staff_limits` ------------------------------

/// Code of `fop.group_staff_limits`.
pub const GROUP_STAFF_LIMITS: &str = "fop.group_staff_limits";

/// `fop.group_staff_limits`: a FOP of the 1st group uses no hired labour (пп. 1 п. 291.4 ПКУ), and
/// one of the 2nd group has no more than 10 persons in labour relations at the same time (пп. 2
/// п. 291.4 ПКУ; the limits are the parameters `fop.g1_max_employees`, `fop.g2_max_employees` on 1
/// January). Mobilized employees and those on maternity or child-care leave are not counted
/// (`queries::staff`). It is a warning for the month: the violation obliges a transition from the
/// next quarter, and the employment itself is still recorded.
pub struct GroupStaffLimits;

impl GroupStaffLimits {
    /// The findings of a month.
    pub(crate) fn month(
        check: &CheckCtx<'_>,
        org: &Id,
        t: &Timeline,
        period: Period,
    ) -> Result<Vec<Finding>> {
        let groups: Vec<Group> = t
            .periods(period.first_day(), period.last_day())
            .iter()
            .filter_map(|(_, _, s)| s.group.filter(|g| g.is_fixed() && s.is_single()))
            .collect();
        let mut out = Vec::new();
        if groups.is_empty() {
            return Ok(out);
        }
        // The limits of the year through the check: a year without them is the finding «Норму … не
        // задано», the month is not judged.
        let Some(rates) = YearRates::read(check, period.year_of())?.in_force_value() else {
            return Ok(out);
        };
        let ctx = &check.read;
        let list = staff::employments(ctx, org, period.first_day(), period.last_day())?;
        let n = staff::max_simultaneous(&list, period.first_day(), period.last_day());
        let key = |group: u8| json!({"month": period, "group": group});
        if groups.contains(&Group::G1) && n > rates.max_employees[0] {
            out.push(
                Finding::new(format!(
                    "У {} у ФОП групи 1 були наймані працівники ({n})",
                    period.label_ua()
                ))
                .key(key(1))
                .magnitude((n - rates.max_employees[0]).into())
                .at(period.last_day())
                .cause("Платник єдиного податку групи 1 не використовує працю найманих осіб (пп. 1 п. 291.4 ПКУ)")
                .fix("Перейдіть до групи 2 або 3 з наступного кварталу")
                .details(json!({"group": 1, "employees": n, "max": rates.max_employees[0]})),
            );
        }
        if groups.contains(&Group::G2) && n > rates.max_employees[1] {
            out.push(
                Finding::new(format!(
                    "У {} одночасно {} {}; для групи 2 — не більше {}",
                    period.label_ua(),
                    kernel::words::plural(n, ["працювала", "працювали", "працювали"]),
                    kernel::words::counted(
                        n,
                        ["наймана особа", "наймані особи", "найманих осіб"]
                    ),
                    rates.max_employees[1]
                ))
                .key(key(2))
                .magnitude((n - rates.max_employees[1]).into())
                .at(period.last_day())
                .cause("Кількість осіб, які одночасно перебувають з ФОП групи 2 у трудових відносинах, не може перевищувати 10 (пп. 2 п. 291.4 ПКУ)")
                .fix("Перейдіть до групи 3 з наступного кварталу")
                .details(json!({"group": 2, "employees": n, "max": rates.max_employees[1]})),
            );
        }
        Ok(out)
    }
}

/// The organization pays the single tax of the 1st or the 2nd group in the month.
fn fixed_group_in(t: &Timeline, p: Period) -> bool {
    t.periods(p.first_day(), p.last_day())
        .iter()
        .any(|(_, _, s)| s.is_single() && s.group.is_some_and(|g| g.is_fixed()))
}

impl Invariant for GroupStaffLimits {
    fn code(&self) -> &str {
        GROUP_STAFF_LIMITS
    }

    fn label(&self) -> &str {
        "ФОП групи 1 — без найманих працівників, групи 2 — не більше 10 одночасно"
    }

    fn norm(&self) -> &str {
        "ПКУ пп. 1, 2 п. 291.4 (група 1 — без найманих осіб; група 2 — не більше 10 осіб у трудових відносинах одночасно)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("ПКУ", "пп. 1, 2 п. 291.4", 2026, 11, 1))
            .area("fop")
            .reads_norms(&YearRates::NORMS)
            .level(Level::L3)
            .gate(Gate::Close)
            // A warning: the violation obliges a transition, the employment is recorded.
            .outcome(Outcome::Warn)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let t = Timeline::load(&ctx.read, org)?;
        for p in rule_months(&ctx.read, &t, area, fixed_group_in) {
            out.extend(Self::month(ctx, org, &t, p)?);
        }
        Ok(())
    }
}
