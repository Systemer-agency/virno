//! Pure functions for the rows of tax documents: the rounding tolerance of the VAT of a row, the
//! totals, the sums by VAT rate and the format of an УКТЗЕД / ДКПП code.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::vat::VatRate;

use crate::invoices::documents::rows::{row_amount, row_rate_code, row_vat};

/// Allowed difference between a stored value and its recalculated value (rounding of a
/// generated split of a gross amount): one kopeck.
pub fn tolerance() -> Amount {
    Amount::from_scaled(1)
}

/// Totals of rows: `(amount without VAT, VAT, total)`.
pub fn row_totals(rows: &[Row]) -> Result<(Amount, Amount, Amount)> {
    let mut net = Amount::ZERO;
    let mut vat = Amount::ZERO;
    for r in rows {
        net += row_amount(r)?;
        vat += row_vat(r)?;
    }
    Ok((net, vat, net + vat))
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// Whether a code looks like a УКТЗЕД (4–10 digits) or ДКПП code (digit groups with dots).
pub fn code_is_well_formed(code: &str) -> bool {
    let code = code.trim();
    if code.contains('.') {
        code.split('.').all(digits) && code.split('.').count() <= 4
    } else {
        digits(code) && (4..=10).contains(&code.len())
    }
}

/// The rule that a code in a row of a tax invoice issued by the payer breaks (пп. «і» п. 201.1 ПКУ
/// as amended by Закон № 1797-VIII, from 01.01.2017; Порядок № 1307 п. 16 пп. 2). The ДКПП code of
/// a service has at least four digits. A УКТ ЗЕД code is on the level of a position, a
/// sub-position, a category or a sub-category (4, 6, 8 or 10 digits), and for a good imported into
/// the customs territory of Ukraine or an excise good it is given in full (10 digits). `None` if
/// the code is right (a blank code is covered by the warning about missing details, a malformed one
/// by the generic check).
pub fn code_requirement(code: &str, full: Option<FullCode>) -> Option<CodeBreach> {
    let code = code.trim();
    if code.is_empty() || !code_is_well_formed(code) {
        return None;
    }
    if code.contains('.') {
        let n = code.chars().filter(char::is_ascii_digit).count();
        return (n < 4).then_some(CodeBreach::ShortDkpp);
    }
    if let Some(why) = full
        && code.len() != 10
    {
        return Some(CodeBreach::NotFull(why));
    }
    // The levels of the classifier (position, sub-position, category, sub-category) have an even
    // number of digits, within the 4–10 of [`code_is_well_formed`].
    (!code.len().is_multiple_of(2)).then_some(CodeBreach::Level)
}

/// Why a УКТ ЗЕД code is given in full (пп. «і» п. 201.1 ПКУ).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullCode {
    /// A good imported into the customs territory of Ukraine (the card: «Імпортований товар»).
    Imported,
    /// An excise good (the card: «Підакцизний товар»).
    Excise,
}

/// A breach of [`code_requirement`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeBreach {
    ShortDkpp,
    Level,
    NotFull(FullCode),
}

/// Amounts of one VAT rate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RateSums {
    pub base: Amount,
    pub vat: Amount,
}

impl RateSums {
    pub fn gross(&self) -> Amount {
        self.base + self.vat
    }
}

/// Sums the base and the VAT of rows `(rate, base, vat)` by rate, ordered by rate code (the order
/// in which the register `vat.invoices` has always been written).
pub fn sums_by_vat_rate(
    rows: impl IntoIterator<Item = (VatRate, Amount, Amount)>,
) -> Vec<(VatRate, RateSums)> {
    let mut out: BTreeMap<&'static str, (VatRate, RateSums)> = BTreeMap::new();
    for (rate, base, vat) in rows {
        let e = out
            .entry(rate.code())
            .or_insert((rate, RateSums::default()));
        e.1.base += base;
        e.1.vat += vat;
    }
    out.into_values().collect()
}

/// Sums of rows by VAT rate code (the stored rows: the readers of the declaration).
pub fn sums_by_rate(rows: &[Row]) -> Result<BTreeMap<String, RateSums>> {
    let mut out: BTreeMap<String, RateSums> = BTreeMap::new();
    for r in rows {
        let e = out.entry(row_rate_code(r)?).or_default();
        e.base += row_amount(r)?;
        e.vat += row_vat(r)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn code_requirements_of_the_tax_invoice() {
        use super::{CodeBreach as B, FullCode as F, code_requirement as r};
        assert_eq!(r("9401", None), None);
        assert_eq!(r("940171", None), None);
        assert_eq!(r("94017100", None), None);
        assert_eq!(r("9401710000", None), None);
        assert_eq!(r("94017", None), Some(B::Level));
        assert_eq!(r("9401710", None), Some(B::Level));
        assert_eq!(r("8471", Some(F::Imported)), Some(B::NotFull(F::Imported)));
        assert_eq!(r("8471300000", Some(F::Imported)), None);
        assert_eq!(r("2203", Some(F::Excise)), Some(B::NotFull(F::Excise)));
        assert_eq!(r("62.0", None), Some(B::ShortDkpp));
        assert_eq!(r("62.01", None), None);
        assert_eq!(r("", Some(F::Imported)), None);
    }

    use super::*;
    use engine::testing::amount;

    fn row(v: Value) -> Row {
        v.as_object().cloned().unwrap()
    }

    #[test]
    fn code_format() {
        assert!(code_is_well_formed("1701"));
        assert!(code_is_well_formed("1701991000"));
        assert!(code_is_well_formed("62.01"));
        assert!(code_is_well_formed("62.01.11"));
        assert!(!code_is_well_formed("170"));
        assert!(!code_is_well_formed("17019910001"));
        assert!(!code_is_well_formed("62..01"));
        assert!(!code_is_well_formed("АБВГ"));
    }

    #[test]
    fn sums_by_rate_groups_rows() {
        let rows = vec![
            row(json!({"amount": "100", "vat": "20", "vatRate": "20"})),
            row(json!({"amount": "50", "vat": "10", "vatRate": "20"})),
            row(json!({"amount": "100", "vat": "7", "vatRate": "7"})),
        ];
        let s = sums_by_rate(&rows).unwrap();
        assert_eq!(s["20"].base, amount("150"));
        assert_eq!(s["20"].vat, amount("30"));
        assert_eq!(s["20"].gross(), amount("180"));
        assert_eq!(s["7"].gross(), amount("107"));
        let (net, vat, total) = row_totals(&rows).unwrap();
        assert_eq!(
            (net, vat, total),
            (amount("250"), amount("37"), amount("287"))
        );
    }
}
