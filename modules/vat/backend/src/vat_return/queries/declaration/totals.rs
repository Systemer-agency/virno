//! The totals of the return from its rounded leaf lines (lines 9, 16–21) and the form lines.

use engine::prelude::*;
use serde::Serialize;

use crate::vat_return::domain::lines::{Figures, LINES, LineDef, Source, Total, round};
use crate::vat_return::queries::declaration::DeclLine;
use crate::vat_return::registers::settings::ReturnSettings;

fn line(def: &LineDef, base: Amount, vat: Amount, exact: Option<(Amount, Amount)>) -> DeclLine {
    DeclLine {
        code: def.line.to_string(),
        label: def.label.to_string(),
        base,
        vat,
        tag_base: def.tag_base.map(|t| t.name().to_string()),
        tag_vat: def.tag_vat.map(|t| t.name().to_string()),
        exact_base: exact.map(|e| e.0),
        exact_vat: exact.map(|e| e.1),
    }
}

/// Lines 16–21 computed from the leaf lines.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub r9: Amount,
    /// Line 17 without line 16.
    pub credit: Amount,
    pub r16_1: Amount,
    pub r16_2: Amount,
    pub r16: Amount,
    pub r17: Amount,
    pub r18: Amount,
    pub r19: Amount,
    /// The amount of п. 200¹.3 ПКУ (line 19.1, column 3); zero when line 19 is empty.
    pub sea: Amount,
    pub r19_1: Amount,
    pub r20: Amount,
    pub r20_1: Amount,
    pub r20_2_1: Amount,
    pub r20_2_2: Amount,
    pub r20_2: Amount,
    pub r20_3: Amount,
    pub r21: Amount,
}

impl Totals {
    /// Computes lines 16–21 (ПКУ ст. 200; Порядок № 21 розд. V п. 4 пп. 5, п. 5). With `clamp` (the
    /// clarifying calculation), the budget refund the settings ask for is limited to line 20 −
    /// 20.1; otherwise the excess stays in line 20.2 and the package reports it.
    pub fn compute(
        r9: Amount,
        credit: Amount,
        r16_1: Amount,
        r16_2: Amount,
        sea: Amount,
        s: &ReturnSettings,
        clamp: bool,
    ) -> Totals {
        let r16 = r16_1 + r16_2;
        let r17 = credit + r16;
        let r18 = (r9 - r17).max_of(Amount::ZERO);
        let r19 = (r17 - r9).max_of(Amount::ZERO);
        let sea = if r19.is_positive() {
            round(sea).max_of(Amount::ZERO)
        } else {
            Amount::ZERO
        };
        let r19_1 = (r19 - sea).max_of(Amount::ZERO);
        let r20 = r19 - r19_1;
        let r20_1 = round(s.tax_debt).max_of(Amount::ZERO).min_of(r20);
        let (mut to_account, mut to_taxes) = if r19.is_positive() {
            (
                round(s.refund_to_account).max_of(Amount::ZERO),
                round(s.to_other_taxes()).max_of(Amount::ZERO),
            )
        } else {
            (Amount::ZERO, Amount::ZERO)
        };
        if clamp {
            let available = available_for_refund(r20, r20_1);
            to_account = to_account.min_of(available);
            to_taxes = to_taxes.min_of(available - to_account);
        }
        let r20_2 = to_account + to_taxes;
        let r20_3 = (r20 - r20_1 - r20_2).max_of(Amount::ZERO);
        Totals {
            r9,
            credit,
            r16_1,
            r16_2,
            r16,
            r17,
            r18,
            r19,
            sea,
            r19_1,
            r20,
            r20_1,
            r20_2_1: to_account,
            r20_2_2: to_taxes,
            r20_2,
            r20_3,
            r21: r19_1 + r20_3,
        }
    }

    /// `(asked, available)` if the requested line 20.2 exceeds line 20 − 20.1.
    pub fn refund_excess(&self) -> Option<(Amount, Amount)> {
        let available = self.refund_available();
        (self.r20_2 > available).then_some((self.r20_2, available))
    }

    /// The amount that may go to the budget refund (line 20.2): line 20 less the tax debt paid
    /// off by line 20.1 (ПКУ п. 200.4 «а», «б»; Порядок № 21 розд. V п. 5 пп. 3, 4).
    pub fn refund_available(&self) -> Amount {
        available_for_refund(self.r20, self.r20_1)
    }
}

/// Line 20 − line 20.1: line 20.1 never exceeds line 20, so the amount is not negative.
fn available_for_refund(r20: Amount, r20_1: Amount) -> Amount {
    r20 - r20_1
}

/// Builds the form's lines from the leaf lines and the totals.
pub fn lines_of(f: &Figures, t: &Totals) -> Vec<DeclLine> {
    LINES
        .iter()
        .map(|def| match def.source {
            Source::Total(total) => {
                let (base, vat) = t.line(total);
                line(def, base, vat, None)
            }
            Source::Leaf => {
                let (b, v) = f.rounded(&def.line);
                line(def, b, v, Some(f.exact(&def.line)))
            }
        })
        .collect()
}

impl Totals {
    /// Columns A and B of a total line. Only line 19.1 has a column A value: the amount of
    /// п. 200¹.3 ПКУ, column 3 of the form.
    pub fn line(&self, total: Total) -> (Amount, Amount) {
        let z = Amount::ZERO;
        match total {
            Total::R9 => (z, self.r9),
            Total::R16 => (z, self.r16),
            Total::R16_1 => (z, self.r16_1),
            Total::R16_2 => (z, self.r16_2),
            Total::R17 => (z, self.r17),
            Total::R18 => (z, self.r18),
            Total::R19 => (z, self.r19),
            Total::R19_1 => (self.sea, self.r19_1),
            Total::R20 => (z, self.r20),
            Total::R20_1 => (z, self.r20_1),
            Total::R20_2 => (z, self.r20_2),
            Total::R20_2_1 => (z, self.r20_2_1),
            Total::R20_2_2 => (z, self.r20_2_2),
            Total::R20_3 => (z, self.r20_3),
            Total::R21 => (z, self.r21),
        }
    }
}
