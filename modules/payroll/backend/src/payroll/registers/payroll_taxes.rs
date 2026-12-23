//! Register `payroll.taxes` (turnovers) holds the taxes per employee: the tax code (`PDFO`,
//! `MILITARY_LEVY`, `PSP`, `ESV`), the period of action; resources: the base and the amount. For
//! ESV the base is the increment of the effective (min/max-limited) base, so the sum over documents
//! gives the month's base.

use engine::prelude::*;

use crate::payroll::calculators::gph_advance::CODE as ADVANCE_CALC;
use crate::payroll::model::income_feature::IncomeFeature;
use crate::payroll::registers::ledger_rules::{ACCRUING, base_meta, mismatch, signed_value};
use crate::payroll::registers::payroll_accruals::signed;
use engine::DimFormat;
use engine::kinds::{self, Tax};
use engine::typed::{AnyDocRef, FieldEnum, Kind, Ref, RegisterRecord};
use engine::{Basis, CheckCtx, Finding, Invariant, InvariantKind, RecorderData, RuleMeta};
use serde_json::json;
use std::collections::BTreeMap;

/// The kind of a tax of `payroll.taxes` (the dimension `tax`): ПДФО (розд. IV ПКУ), військовий
/// збір (п. 16¹ підрозд. 10 розд. XX ПКУ), податкова соціальна пільга (ст. 169 ПКУ), ЄСВ (Закон
/// № 2464-VI).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PayrollTax {
    #[value(code = "PDFO", label = "ПДФО")]
    Pdfo,
    #[value(code = "MILITARY_LEVY", label = "Військовий збір")]
    MilitaryLevy,
    #[value(code = "PSP", label = "Податкова соціальна пільга")]
    Psp,
    #[value(code = "ESV", label = "ЄСВ")]
    Esv,
}

impl PayrollTax {
    /// The code of the «Податки» catalog item (`tax`, the subconto of 641 / 642 / 651); `None` for
    /// the social benefit, which has no account.
    pub fn catalog_code(self) -> Option<&'static str> {
        match self {
            PayrollTax::Pdfo => Some(tax::PDFO_ITEM),
            PayrollTax::MilitaryLevy => Some(tax::MILITARY_LEVY_ITEM),
            PayrollTax::Esv => Some(tax::ESV_ITEM),
            PayrollTax::Psp => None,
        }
    }
}

/// Compares the tax with the code constants of [`tax`], so code that holds the code as a string
/// (the module's reports and checks) can read [`TaxFact::tax`].
impl PartialEq<&str> for PayrollTax {
    fn eq(&self, other: &&str) -> bool {
        self.code() == *other
    }
}

/// A movement of `payroll.taxes` (turnovers): an employee's base and amount of one tax for a month
/// of action. For ESV the base is the increment of the effective (min/max-limited) base, so the sum
/// over documents gives the month's base.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "payroll.taxes",
    label = "Податки і внески із зарплати",
    turnover
)]
pub struct TaxMove {
    #[dim(label = "Працівник")]
    pub employee: Ref<kinds::Employee>,
    #[dim(label = "Податок")]
    pub tax: PayrollTax,
    #[dim(label = "Період дії")]
    pub action_period: Period,
    /// The income feature of the PDFO and the military levy: the parts of an employee's taxes by
    /// feature ([`crate::payroll::domain::rules::pdfo_by_code`]) that 4ДФ and «Зведення ПДФО» read;
    /// empty for ЄСВ and the social benefit. It uses the free dimension d4, so the schema does not
    /// change.
    #[dim(label = "Ознака доходу", ctor = code(DimFormat::Text))]
    pub income_feature: Option<IncomeFeature>,
    #[resource(label = "База")]
    pub base: Amount,
    #[resource(label = "Сума")]
    pub amount: Amount,
}

pub const TAXES: &str = TaxMove::CODE;

/// Tax codes of `payroll.taxes` (the codes of [`PayrollTax`]).
pub mod tax {
    use super::PayrollTax;

    pub const PDFO: &str = PayrollTax::Pdfo.code();
    pub const MILITARY_LEVY: &str = PayrollTax::MilitaryLevy.code();
    pub const PSP: &str = PayrollTax::Psp.code();
    pub const ESV: &str = PayrollTax::Esv.code();

    /// The codes of the «Податки» catalog items (`tax`, the subconto of 641 / 642 / 651).
    pub const PDFO_ITEM: &str = "pdfo";
    pub const MILITARY_LEVY_ITEM: &str = "military_levy";
    pub const ESV_ITEM: &str = "esv";

    /// The «Податки» catalog item code for a tax code of the register; `None` for the social
    /// benefit, which has no account.
    pub fn catalog_code(code: &str) -> Option<&'static str> {
        PayrollTax::parse(code).and_then(PayrollTax::catalog_code)
    }
}

/// Labels of the tax codes ([`PayrollTax`]).
pub const TAX_LABELS: &[(&str, &str)] = PayrollTax::OPTIONS;

/// The definition of the register (generated from [`TaxMove`]).
pub fn def() -> RegisterDef {
    TaxMove::register_def()
}

/// One tax movement (signed).
#[derive(Debug, Clone, PartialEq)]
pub struct TaxFact {
    pub recorder: Id,
    pub employee: Id,
    pub tax: PayrollTax,
    pub action: Period,
    pub base: Amount,
    pub amount: Amount,
}

/// The employer's ЄСВ charged by `org`'s documents dated `from..=to`, by document and person (the
/// port `engine::ports::Staffing::employer_contributions`: № 1-підприємництво, розд. III гр. 10 by
/// the people of each activity).
pub fn employer_contributions(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<engine::ports::EmployerContribution>> {
    let mut q = MovementQuery::new(TAXES, *org).through(MomentBound::end_of_day(to));
    if let Some(before) = from.pred_opt() {
        q = q.after(MomentBound::end_of_day(before));
    }
    let mut out = Vec::new();
    for m in ctx.movements(&q)? {
        let Ok(t) = TaxMove::from_reg_row(&m.row) else {
            continue;
        };
        let amount = signed(m.sign, t.amount);
        if t.tax != PayrollTax::Esv || amount.is_zero() {
            continue;
        }
        out.push(engine::ports::EmployerContribution {
            document: m.recorder_id,
            employee: t.employee.id(),
            amount,
        });
    }
    Ok(out)
}

/// `employee`'s ESV movements for the month of action `action`, visible at `bound`, excluding the
/// movements of `exclude`. It reads one index key (employee, tax, month of action), not the
/// employee's history.
pub fn employee_esv_facts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<kinds::Employee>,
    action: Period,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<TaxFact>> {
    let filter = DimFilter::new()
        .dim(TaxMove::F.employee, &employee)
        .dim(TaxMove::F.tax, &PayrollTax::Esv)
        .dim(TaxMove::F.action_period, &action);
    // The employee is the lead dimension of the register: a read of its key.
    let key = RegKey::from_filter(ctx.app().register_def(TAXES)?, &filter).ok_or_else(|| {
        Error::internal(format!(
            "рухи регістру «{TAXES}» працівника читаються лише за ключем (перший вимір)"
        ))
    })?;
    let list = ctx.key_movements(TAXES, org, &key, None, Some(bound))?;
    Ok(tax_facts_of(
        list.into_iter()
            .filter(|m| exclude.is_none_or(|x| m.recorder_id != x.id()))
            .collect(),
    ))
}

/// Tax movements visible at `bound`, without the movements of `exclude`.
pub fn tax_facts(
    ctx: &dyn PostingReads,
    org: &Id,
    employee: Option<&Ref<kinds::Employee>>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<TaxFact>> {
    if let Some(e) = employee {
        return employee_tax_facts(ctx, org, *e, bound, exclude);
    }
    let mut query = MovementQuery::new(TAXES, *org).through(bound);
    if let Some(x) = exclude {
        query = query.exclude_recorder(x.id());
    }
    let list = ctx.movements(&query)?;
    Ok(tax_facts_of(list))
}

/// One employee's tax movements visible at `bound`, excluding the movements of `exclude`: a read by
/// the register key, whose lead dimension is the employee.
pub fn employee_tax_facts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<kinds::Employee>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<TaxFact>> {
    let list = ctx.key_movements(TAXES, org, &RegKey::of(employee), None, Some(bound))?;
    Ok(tax_facts_of(
        list.into_iter()
            .filter(|m| exclude.is_none_or(|x| m.recorder_id != x.id()))
            .collect(),
    ))
}

/// The facts of tax movements.
fn tax_facts_of(list: Vec<StoredMovement>) -> Vec<TaxFact> {
    list.into_iter()
        .filter_map(|m| {
            let t = TaxMove::from_reg_row(&m.row).ok()?;
            Some(TaxFact {
                recorder: m.recorder_id,
                employee: t.employee.id(),
                tax: t.tax,
                action: t.action_period,
                base: signed(m.sign, t.base),
                amount: signed(m.sign, t.amount),
            })
        })
        .collect()
}

/// The PDFO and military levy that the posted document `recorder` wrote, by employee and income
/// feature: the parts of [`crate::payroll::domain::rules::pdfo_by_code`] as posted. A movement
/// without a feature (a document posted before the register had the dimension) counts as wages.
pub fn posted_parts(
    ctx: &dyn PostingReads,
    org: &Id,
    recorder: AnyDocRef,
) -> Result<BTreeMap<Id, crate::payroll::domain::rules::PdfoByFeature>> {
    use crate::payroll::domain::rules::{PdfoByFeature, TaxPart};
    let mut by_emp: BTreeMap<Id, BTreeMap<IncomeFeature, TaxPart>> = BTreeMap::new();
    for m in ctx.movements(&MovementQuery::new(TAXES, *org).recorder(recorder.id()))? {
        let Ok(t) = TaxMove::from_reg_row(&m.row) else {
            continue;
        };
        if !matches!(t.tax, PayrollTax::Pdfo | PayrollTax::MilitaryLevy) {
            continue;
        }
        // saturate: a movement posted before the dimension of the feature is of wages
        let feature = t.income_feature.unwrap_or(IncomeFeature::WAGES);
        let part = by_emp
            .entry(t.employee.id())
            .or_default()
            .entry(feature)
            .or_default();
        let (base, amount) = (signed(m.sign, t.base), signed(m.sign, t.amount));
        if t.tax == PayrollTax::Pdfo {
            part.pdfo_base += base;
            part.pdfo += amount;
        } else {
            part.ml_base += base;
            part.military_levy += amount;
        }
    }
    Ok(by_emp
        .into_iter()
        .map(|(e, p)| (e, PdfoByFeature::from_register(p)))
        .collect())
}

/// `payroll.taxes_match_ledger`.
pub struct TaxesMatchLedger;

pub const TAXES_MATCH_LEDGER: &str = "payroll.taxes_match_ledger";

/// The taxes of `payroll.taxes` that have an account; each tax's account is the one on its card
/// (`engine::core_catalogs::tax_settlement`).
const LEDGER_TAXES: &[PayrollTax] = &[PayrollTax::Pdfo, PayrollTax::MilitaryLevy, PayrollTax::Esv];

impl Invariant for TaxesMatchLedger {
    fn code(&self) -> &str {
        TAXES_MATCH_LEDGER
    }

    fn label(&self) -> &str {
        "Податки і внески із зарплати відповідають рахункам 641, 642, 651"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним); Інструкція № 291 рах. 64 (за видами податків), рах. 65; ПКУ п. 168.1; Закон № 2464-VI ст. 8"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        base_meta(RuleMeta::of(self))
            .also(Basis::verified("ПКУ", "п. 168.1", 2026, 11, 1))
            .also(Basis::verified("Закон № 2464-VI", "ст. 8", 2026, 11, 1))
            .registers(&[TAXES])
            .accounts(&engine::core_catalogs::tax_account_scope(&[]))
            .legal_paths(ACCRUING)
            .violation_test(
                "modules/payroll/backend/tests/it/payroll/settlements.rs::a_tax_without_its_entry_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if !ACCRUING.contains(&doc.doc_type.as_str()) {
            return Ok(());
        }
        // By the code of the tax, as the findings were always ordered.
        let mut sums: BTreeMap<&'static str, (PayrollTax, String, Decimal, Decimal)> =
            BTreeMap::new();
        let f = TaxMove::F;
        // The act withholds the PDFO and military levy of the fee on its date (ПКУ пп. 168.1.1,
        // 168.1.5), like any accrual document. The entries that the calculator posts back for an
        // advance before the act (`payroll.gph_advance`: the tax the advance withheld) are not the
        // act's own withholding.
        let own = |source: &str| source != ADVANCE_CALC;
        for &t in LEDGER_TAXES {
            let code = t.code();
            let Some(catalog_code) = t.catalog_code() else {
                continue;
            };
            // A database without the item has no entries of the tax, so only the register is
            // compared.
            let settlement = engine::core_catalogs::tax_settlement(&ctx.read, catalog_code)?;
            let item = settlement.as_ref().map(|s| s.id().to_string());
            let account = settlement.map(|s| s.account().to_string());
            let register: Decimal = doc
                .movements
                .iter()
                .filter(|m| m.register == TAXES && m.row.dim(f.tax.name()) == Some(code))
                .map(|m| signed_value(m, f.amount.name()))
                .sum::<Result<_>>()?;
            let mut ledger = Decimal::ZERO;
            for e in doc.entries.iter().filter(|e| own(&e.source)) {
                for (acc, subs, sign) in [
                    (&e.entry.cr, &e.entry.cr_sub, Decimal::ONE),
                    (&e.entry.dr, &e.entry.dr_sub, -Decimal::ONE),
                ] {
                    if !account
                        .as_deref()
                        .is_some_and(|a| ctx.chart.is_under(acc, a))
                    {
                        continue;
                    }
                    let tax_of = ctx
                        .chart
                        .get(acc)
                        .and_then(|a| a.subconto_index(Tax::CODE))
                        .and_then(|i| subs[i].clone());
                    if tax_of.is_some() && tax_of == item {
                        ledger += sign * e.entry.amount.decimal();
                    }
                }
            }
            if !register.is_zero() || !ledger.is_zero() {
                let shown = match account {
                    Some(a) => a,
                    None => format!(
                        "рахунку податку (у довіднику «Податки та збори» немає «{}»)",
                        t.label()
                    ),
                };
                sums.insert(code, (t, shown, register, ledger));
            }
        }
        for (code, (t, account, register, ledger)) in sums {
            if register == ledger {
                continue;
            }
            let label = t.label();
            out.push(mismatch(
                ctx,
                doc,
                "Податки і внески із зарплати",
                &format!("Кт − Дт {account}"),
                json!({ f.tax.name(): code }),
                format!("Податок: {label}"),
                register,
                ledger,
            ));
        }
        Ok(())
    }
}
