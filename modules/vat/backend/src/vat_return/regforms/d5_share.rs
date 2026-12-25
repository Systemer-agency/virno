//! Annex Д5 of the VAT return: the share of the taxable supplies of ст. 199 ПКУ and its annual
//! recalculation.

use engine::prelude::*;
use regforms::FormData;
use regforms::forms::{Dec2, J0215726, J0215726Code};

use super::j0200126::{put_amount, rounded_cell, uah};
use crate::invoices::documents::numbering;
use crate::vat_return::queries::declaration::round;

/// Builds Д5. Table 1 holds the share of the taxable supplies for the current year (row 1, the
/// December return) and for the first period with untaxed supplies (row 2, п. 199.3 ПКУ). Table 2
/// holds the adjustments of the annual recalculation (п. 199.4 ПКУ) by consolidated tax invoice:
/// volumes (columns 6–8) and VAT (columns 9–11) at 20 / 7 / 14 % with the sign, and totals in whole
/// hryvnias (`crate::vat_return::share_recalc`).
pub(super) fn annex_d5(
    d5: &crate::vat_return::share_recalc::D5,
    code: J0215726Code,
) -> Result<FormData> {
    let mut f = J0215726::new();
    // The share and the rest to 100 %, two decimals (column 6 of table 1, `VatCreditCoef`).
    let percent = |share: kernel::VatCreditCoef, rest: bool| {
        let v = if rest {
            kernel::VatCreditCoef::HUNDRED.value() - share.value()
        } else {
            share.value()
        };
        Dec2::exact(v).ok_or_else(|| {
            Error::internal(format!(
                "Частка оподатковуваних операцій {v} має більше двох знаків після коми"
            ))
        })
    };
    for (figures, [g4, g5], [g6, g7]) in [
        (
            d5.current_year,
            [&mut f.R011G4, &mut f.R011G5],
            [&mut f.R011G6, &mut f.R011G7],
        ),
        (
            d5.first_period,
            [&mut f.R012G4, &mut f.R012G5],
            [&mut f.R012G6, &mut f.R012G7],
        ),
    ] {
        let Some((total, taxable, share)) = figures else {
            continue;
        };
        *g4 = Some(uah(round(total)));
        *g5 = Some(uah(round(taxable)));
        *g6 = Some(percent(share, false)?);
        *g7 = Some(percent(share, true)?);
    }
    let mut totals = [Amount::ZERO; 6];
    for (n, r) in (1u32..).zip(d5.recalc.iter()) {
        f.T2RXXXXG2D.set(n, r.invoice.date);
        f.T2RXXXXG3S.set(
            n,
            numbering::serial_of(&r.invoice)
                .map(|s| s.to_string())
                .unwrap_or_else(|| r.invoice.number.clone()),
        );
        f.T2RXXXXG4D.set(n, r.adjustment.date);
        f.T2RXXXXG5S.set(
            n,
            numbering::serial_of(&r.adjustment)
                .map(|s| s.to_string())
                .unwrap_or_else(|| r.adjustment.number.clone()),
        );
        for (rate, base, vat) in &r.by_rate {
            // Volumes (columns 6–8) and VAT (columns 9–11) at 20 / 7 / 14 %.
            let (col, bases, vats) = match rate.as_str() {
                "20" => (0, &mut f.T2RXXXXG6, &mut f.T2RXXXXG9),
                "7" => (1, &mut f.T2RXXXXG7, &mut f.T2RXXXXG10),
                "14" => (2, &mut f.T2RXXXXG8, &mut f.T2RXXXXG11),
                _ => continue,
            };
            put_amount(bases, n, *base);
            put_amount(vats, n, *vat);
            totals[col] += *base;
            totals[3 + col] += *vat;
        }
    }
    for (cell, v) in [
        &mut f.R02G6,
        &mut f.R02G7,
        &mut f.R02G8,
        &mut f.R02G9,
        &mut f.R02G10,
        &mut f.R02G11,
    ]
    .into_iter()
    .zip(totals)
    {
        *cell = rounded_cell(v);
    }
    Ok(f.into_data(code))
}
