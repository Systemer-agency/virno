//! The PDFO and the military levy of an individual in a document by income feature. This is the one
//! calculator of the parts that 4ДФ (графи 4а, 4, 5а, 5), the register `payroll.taxes` and the
//! reports read; the individual's total is never split in proportion to the sums of income.
//!
//! The norm is Порядок заповнення податкового розрахунку (наказ МФУ № 4 у ред. № 243), додаток 4ДФ;
//! there, графа 4а is «сума податку на доходи фізичних осіб, нарахованого та утриманого з доходу»
//! of the row's feature, so the part of a feature is the tax of that income at its own rate:
//! `base × rate`. For the income in kind and the per diem above the norm (ознака 118, last
//! paragraph of п. 164.5), the base is grossed up by the coefficient of п. 164.5 ПКУ; a
//! specialist's wages of a Дія Сіті resident are taxed at 5 % (пп. 170.14¹.2), the additional
//! benefit (ознака 126) at 18 % (п. 167.1). The social tax benefit reduces only the wages (ПКУ
//! п. 169.1), so the wages take what the document withheld above the fixed parts; this absorbs the
//! benefit, the tax that the separate accrual documents of the month withheld and the rounding of
//! the month's tax. A document without wages gives the rounding difference to its largest part.

use std::collections::BTreeMap;

use kernel::{Amount, Exact, Percent};

use crate::payroll::model::income_feature::IncomeFeature;

/// One accrual row as the calculator sees it: its feature, its PDFO base (grossed up where the
/// norm says so) at the rate of the row, its military levy base at the levy's rate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FeatureTerm {
    pub feature: IncomeFeature,
    pub pdfo_base: Amount,
    /// The PDFO rate of the row (18 %; 5 % for the preferential wages).
    pub pdfo_rate: Percent,
    pub ml_base: Amount,
    pub ml_rate: Percent,
}

/// The part of one feature: its bases and the taxes withheld from it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TaxPart {
    pub pdfo_base: Amount,
    pub pdfo: Amount,
    pub ml_base: Amount,
    pub military_levy: Amount,
}

/// The PDFO and the military levy of a person in a document by feature. Built only by
/// [`pdfo_by_code`]: the parts add up to what the document withheld.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PdfoByFeature(BTreeMap<IncomeFeature, TaxPart>);

impl PdfoByFeature {
    /// The parts in the order of the features.
    pub fn iter(&self) -> impl Iterator<Item = (IncomeFeature, &TaxPart)> {
        self.0.iter().map(|(f, p)| (*f, p))
    }

    pub fn get(&self, f: IncomeFeature) -> Option<&TaxPart> {
        self.0.get(&f)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The total PDFO of the parts.
    pub fn pdfo(&self) -> Amount {
        self.0.values().map(|p| p.pdfo).sum()
    }

    /// The total military levy of the parts.
    pub fn military_levy(&self) -> Amount {
        self.0.values().map(|p| p.military_levy).sum()
    }

    /// The parts that a posted document wrote to the register `payroll.taxes` (by feature). These
    /// are the numbers [`pdfo_by_code`] gave at posting, read back so that 4ДФ, 1-ПВ and «Зведення
    /// ПДФО» show what was withheld rather than a recalculation from today's cards and norms
    /// ([`crate::payroll::registers::payroll_taxes::posted_parts`]).
    pub(crate) fn from_register(parts: BTreeMap<IncomeFeature, TaxPart>) -> Self {
        PdfoByFeature(parts)
    }

    /// Only the parts of the features that `keep` accepts (the rows of one settlement account); the
    /// individual's other parts go elsewhere.
    pub fn only(&self, keep: impl Fn(IncomeFeature) -> bool) -> PdfoByFeature {
        PdfoByFeature(
            self.0
                .iter()
                .filter(|(f, _)| keep(**f))
                .map(|(f, p)| (*f, *p))
                .collect(),
        )
    }
}

/// Which tax [`settle`] distributes.
#[derive(Clone, Copy)]
enum Of {
    Pdfo,
    MilitaryLevy,
}

/// A part being computed: its bases and taxes ([`TaxPart`]) and the unrounded taxes of its rows,
/// `Σ base × rate` of the PDFO and of the military levy.
#[derive(Default)]
struct Draft {
    part: TaxPart,
    raw: (Exact, Exact),
}

impl Draft {
    /// The part's own tax: the unrounded tax of its rows, rounded to the kopeck.
    fn own(&self, of: Of) -> Amount {
        Amount::new(
            match of {
                Of::Pdfo => self.raw.0,
                Of::MilitaryLevy => self.raw.1,
            }
            .decimal(),
        )
    }
}

/// The parts of `pdfo` and `military_levy` withheld by a document from a person whose rows are
/// `terms` ([`PdfoByFeature`]).
pub fn pdfo_by_code(terms: &[FeatureTerm], pdfo: Amount, military_levy: Amount) -> PdfoByFeature {
    let mut drafts: BTreeMap<IncomeFeature, Draft> = BTreeMap::new();
    for t in terms {
        let d = drafts.entry(t.feature).or_default();
        d.part.pdfo_base += t.pdfo_base;
        d.part.ml_base += t.ml_base;
        d.raw.0 += t.pdfo_base.exact() * Exact::from(t.pdfo_rate);
        d.raw.1 += t.ml_base.exact() * Exact::from(t.ml_rate);
    }
    if drafts.is_empty() {
        if pdfo.is_zero() && military_levy.is_zero() {
            return PdfoByFeature::default();
        }
        // A correction of the withholdings when the document has no rows of the individual (only
        // separate accruals in the month) goes to the wages.
        drafts.insert(IncomeFeature::WAGES, Draft::default());
    }
    settle(&mut drafts, pdfo, Of::Pdfo);
    settle(&mut drafts, military_levy, Of::MilitaryLevy);
    let mut parts: BTreeMap<IncomeFeature, TaxPart> =
        drafts.into_iter().map(|(f, d)| (f, d.part)).collect();
    // A feature with neither a base nor a tax (material aid within the annual limit, whose taxable
    // part is zero) is not a part; 4ДФ shows the exempt income under 169 only.
    parts.retain(|_, p| {
        !(p.pdfo_base.is_zero()
            && p.pdfo.is_zero()
            && p.ml_base.is_zero()
            && p.military_levy.is_zero())
    });
    PdfoByFeature(parts)
}

/// Puts `total` of one tax into the parts: every feature except the wages gets its own tax rounded
/// to the kopeck, and the wages get the rest; without wages the difference goes to the largest
/// part.
fn settle(drafts: &mut BTreeMap<IncomeFeature, Draft>, total: Amount, of: Of) {
    let set = |p: &mut TaxPart, v: Amount| match of {
        Of::Pdfo => p.pdfo = v,
        Of::MilitaryLevy => p.military_levy = v,
    };
    let mut fixed = Amount::ZERO;
    for (f, d) in drafts.iter_mut() {
        let v = if f.is_wages() {
            Amount::ZERO
        } else {
            d.own(of)
        };
        set(&mut d.part, v);
        fixed += v;
    }
    let rest = total - fixed;
    let target = if drafts.contains_key(&IncomeFeature::WAGES) {
        Some(IncomeFeature::WAGES)
    } else {
        // The largest part takes the rounding difference.
        drafts
            .iter()
            .max_by_key(|(f, d)| (d.own(of).decimal().abs(), std::cmp::Reverse(**f)))
            .map(|(f, _)| *f)
    };
    if let Some(t) = target
        && let Some(d) = drafts.get_mut(&t)
    {
        let v = match of {
            Of::Pdfo => d.part.pdfo,
            Of::MilitaryLevy => d.part.military_levy,
        };
        set(&mut d.part, v + rest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().expect("amount")
    }

    fn term(f: IncomeFeature, base: &str, rate: i64, ml_base: &str) -> FeatureTerm {
        FeatureTerm {
            feature: f,
            pdfo_base: a(base),
            pdfo_rate: Percent::from_int(rate),
            ml_base: a(ml_base),
            ml_rate: Percent::from_int(5),
        }
    }

    /// Per diem above the norm: 4 × (1 000,00 − 864,70) = 541,20; the base is 541,20 × 100 / 82 =
    /// 660,00, and 18 % of it is 118,80; the levy is 541,20 × 5 % = 27,06. The wages of 20 000 take
    /// the rest.
    #[test]
    fn the_per_diem_part_is_its_base_times_the_rate() {
        let parts = pdfo_by_code(
            &[
                term(IncomeFeature::WAGES, "20000", 18, "20000"),
                term(IncomeFeature::PER_DIEM_EXCESS, "660", 18, "541.20"),
            ],
            a("3718.80"),
            a("1027.06"),
        );
        let w = parts.get(IncomeFeature::WAGES).unwrap();
        let d = parts.get(IncomeFeature::PER_DIEM_EXCESS).unwrap();
        assert_eq!((w.pdfo, w.military_levy), (a("3600"), a("1000")));
        assert_eq!((d.pdfo, d.military_levy), (a("118.80"), a("27.06")));
        assert_eq!(d.pdfo_base, a("660"));
    }

    /// A specialist of a Дія Сіті resident: wages 110 129,79 at 5 % = 5 506,49, the additional
    /// benefit 2 000 at 18 % = 360,00.
    #[test]
    fn the_benefit_of_a_diia_specialist_is_taxed_at_its_own_rate() {
        let parts = pdfo_by_code(
            &[
                term(IncomeFeature::WAGES, "110129.79", 5, "110129.79"),
                term(IncomeFeature::BENEFIT, "2000", 18, "2000"),
            ],
            a("5866.49"),
            a("5606.49"),
        );
        assert_eq!(parts.get(IncomeFeature::WAGES).unwrap().pdfo, a("5506.49"));
        assert_eq!(parts.get(IncomeFeature::BENEFIT).unwrap().pdfo, a("360"));
        assert_eq!(parts.pdfo(), a("5866.49"));
        assert_eq!(parts.military_levy(), a("5606.49"));
    }

    /// The social tax benefit reduces only the wages: wages of 4 000 with ПСП 1 664 → (4 000 −
    /// 1 664) × 18 % = 420,48, plus the additional benefit 1 000 × 18 % = 180,00.
    #[test]
    fn the_social_benefit_reduces_only_the_wages() {
        let parts = pdfo_by_code(
            &[
                term(IncomeFeature::WAGES, "4000", 18, "4000"),
                term(IncomeFeature::BENEFIT, "1000", 18, "1000"),
            ],
            a("600.48"),
            a("250"),
        );
        assert_eq!(parts.get(IncomeFeature::WAGES).unwrap().pdfo, a("420.48"));
        assert_eq!(parts.get(IncomeFeature::BENEFIT).unwrap().pdfo, a("180"));
    }

    /// Without wages the rounding difference goes to the largest part: two features with 0,025 of
    /// tax each round to 0,03 + 0,03, but the document withheld 0,05.
    #[test]
    fn without_wages_the_rounding_goes_to_the_largest_part() {
        let parts = pdfo_by_code(
            &[
                term(IncomeFeature::CIVIL_FEE, "0.25", 10, "0"),
                term(IncomeFeature::BENEFIT, "0.125", 20, "0"),
            ],
            a("0.05"),
            Amount::ZERO,
        );
        assert_eq!(parts.pdfo(), a("0.05"));
        assert_eq!(parts.get(IncomeFeature::BENEFIT).unwrap().pdfo, a("0.03"));
        assert_eq!(parts.get(IncomeFeature::CIVIL_FEE).unwrap().pdfo, a("0.02"));
    }

    /// Material aid within the annual limit has no taxable part, so it forms no separate part.
    #[test]
    fn a_feature_without_base_and_tax_is_no_part() {
        let parts = pdfo_by_code(
            &[
                term(IncomeFeature::WAGES, "20000", 18, "20000"),
                term(IncomeFeature::MATERIAL_AID, "0", 18, "0"),
            ],
            a("3600"),
            a("1000"),
        );
        assert!(parts.get(IncomeFeature::MATERIAL_AID).is_none());
        assert_eq!(parts.pdfo(), a("3600"));
    }

    #[test]
    fn a_correction_without_rows_is_wages() {
        let parts = pdfo_by_code(&[], a("-12.5"), Amount::ZERO);
        assert_eq!(parts.get(IncomeFeature::WAGES).unwrap().pdfo, a("-12.5"));
        assert!(pdfo_by_code(&[], Amount::ZERO, Amount::ZERO).is_empty());
    }
}
