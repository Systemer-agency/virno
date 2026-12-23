//! VAT of an amount by a rate code: the single implementation of «VAT in a gross amount» and «VAT
//! on top of a net amount» by a rate code for the modules, at the percent in the list of rates on a
//! date ([`VatRates::in_gross`], [`VatRates::on_net`] over the `GrossAmount` / `NetAmount` of the
//! kernel). Rates without VAT (`EXEMPT`, `NOT_OBJECT`, unknown codes) and the zero rates give zero
//! VAT. Amounts are rounded to kopecks half away from zero (`kernel::ROUNDING`).

use kernel::{Amount, GrossAmount, NetAmount};

use super::rates::{VatRate, VatRates};

/// VAT included in a gross amount at a rate code: `gross × rate / (1 + rate)` (ПКУ п. 188.1, the
/// base is the price without VAT): `120,00` at `20` → `20,00` ([`VatRates::in_gross`]).
pub fn in_gross(rates: &VatRates, gross: Amount, code: &str) -> Amount {
    // saturate: a code that is no rate bears no VAT
    VatRate::parse(code).map_or(Amount::ZERO, |r| {
        rates.in_gross(r, GrossAmount::from_amount(gross)).vat()
    })
}

/// VAT on top of a net amount at a rate code: `net × rate`: `100,00` at `7` → `7,00`
/// ([`VatRates::on_net`]).
pub fn on_net(rates: &VatRates, net: Amount, code: &str) -> Amount {
    // saturate: a code that is no rate bears no VAT
    VatRate::parse(code).map_or(Amount::ZERO, |r| {
        rates.on_net(r, NetAmount::from_amount(net)).vat()
    })
}

/// How the amounts of the lines of a document relate to their VAT: without it (the VAT on top) or
/// with it (the VAT included).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinesBase {
    /// Amounts without VAT: the VAT is `net × rate`.
    Net,
    /// Amounts with VAT: the VAT is `gross × rate / (1 + rate)`.
    Gross,
}

/// Returns the VAT of the lines of a document, each line `(rate code, amount)`, in their order. The
/// VAT of each rate is computed from the total volume of the document at that rate and distributed
/// over its lines by the largest remainder (Порядок № 1307 п. 16: rows II–V of the tax invoice are
/// «нараховані виходячи з обсягів постачання»; [`VatRates::on_net_lines`],
/// [`VatRates::in_gross_lines`]). The lines of a rate add up to `round(Σ amount × rate)`, and every
/// line is within a kopeck of its own `amount × rate`. A document with one line of a rate, or whose
/// rounded lines already add up, keeps the VAT of each line as rounded on its own. Rates without
/// VAT (`EXEMPT`, `NOT_OBJECT`, the zero rates, unknown codes) give zero.
pub fn by_lines(rates: &VatRates, base: LinesBase, lines: &[(&str, Amount)]) -> Vec<Amount> {
    let mut out = vec![Amount::ZERO; lines.len()];
    let mut by_rate: std::collections::BTreeMap<&'static str, (VatRate, Vec<usize>)> =
        std::collections::BTreeMap::new();
    for (i, (code, _)) in lines.iter().enumerate() {
        if let Some(rate) = VatRate::parse(code) {
            by_rate
                .entry(rate.code())
                .or_insert((rate, Vec::new()))
                .1
                .push(i);
        }
    }
    for (rate, idx) in by_rate.into_values() {
        let splits = match base {
            LinesBase::Net => {
                let nets: Vec<NetAmount> = idx
                    .iter()
                    .map(|&i| NetAmount::from_amount(lines[i].1))
                    .collect();
                rates.on_net_lines(rate, &nets)
            }
            LinesBase::Gross => {
                let grosses: Vec<GrossAmount> = idx
                    .iter()
                    .map(|&i| GrossAmount::from_amount(lines[i].1))
                    .collect();
                rates.in_gross_lines(rate, &grosses)
            }
        };
        for (i, split) in idx.into_iter().zip(splits) {
            out[i] = split.vat();
        }
    }
    out
}

/// Distributes a known VAT of one rate code (the change of the VAT of a document, before less
/// after) over the amounts of the lines of that rate by the largest remainder of their
/// `amount × rate` (or `amount × rate / (1 + rate)`). The lines whose amount does not change get
/// none. A rate without VAT gives zero.
pub fn distribute(
    rates: &VatRates,
    base: LinesBase,
    code: &str,
    amounts: &[Amount],
    vat: Amount,
) -> Vec<Amount> {
    let percent = VatRate::parse(code).and_then(|r| rates.percent(r));
    match percent {
        Some(p) => match base {
            LinesBase::Net => {
                let nets: Vec<NetAmount> =
                    amounts.iter().map(|a| NetAmount::from_amount(*a)).collect();
                NetAmount::distribute_vat(&nets, p, vat)
            }
            LinesBase::Gross => {
                let grosses: Vec<GrossAmount> = amounts
                    .iter()
                    .map(|a| GrossAmount::from_amount(*a))
                    .collect();
                GrossAmount::distribute_vat(&grosses, p, vat)
            }
        },
        None => vec![Amount::ZERO; amounts.len()],
    }
}

/// Whether a rate code bears VAT (20, 14, 7 %): not a zero rate, not `EXEMPT` or `NOT_OBJECT`.
pub fn is_taxed(code: &str) -> bool {
    VatRate::parse(code).is_some_and(VatRate::is_taxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::vat::rates::VAT_RATES;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn rates() -> VatRates {
        crate::accounting::testing::vat_rates_on(kernel::date!(2026, 1, 1))
    }

    #[test]
    fn vat_by_rate_code() {
        let r = rates();
        assert_eq!(in_gross(&r, a("120"), "20"), a("20.00"));
        // 100.01 / 6 = 16.668… → 16.67
        assert_eq!(in_gross(&r, a("100.01"), "20"), a("16.67"));
        assert_eq!(in_gross(&r, a("214"), "7"), a("14.00"));
        assert_eq!(on_net(&r, a("25.25"), "7"), a("1.77"));
        assert_eq!(on_net(&r, a("100000"), "14"), a("14000.00"));
        for code in [
            "EXEMPT",
            "NOT_OBJECT",
            "0_export",
            "0_domestic",
            "0",
            "",
            "x",
        ] {
            assert_eq!(in_gross(&r, a("100"), code), Amount::ZERO, "{code}");
            assert_eq!(on_net(&r, a("100"), code), Amount::ZERO, "{code}");
            assert!(!is_taxed(code), "{code}");
        }
        for code in ["20", "14", "7"] {
            assert!(is_taxed(code));
        }
    }

    /// The copies that the modules had (`vat_of` of mod-retail and mod-fop: zero for a zero
    /// fraction; `vat_on` of mod-assets and mod-vat: the fraction or zero) agree with these
    /// functions on every rate code.
    #[test]
    fn the_former_copies_agree() {
        let r = rates();
        let retail_vat_of = |gross: Amount, rate: &str| match r.fraction(rate) {
            Some(f) if !f.is_zero() => kernel::vat_from_gross(gross, f),
            _ => Amount::ZERO,
        };
        let assets_vat_on = |net: Amount, rate: &str| {
            r.fraction(rate)
                .map(|f| kernel::vat_on_net(net, f))
                .unwrap_or(Amount::ZERO)
        };
        for amount in [
            "0",
            "0.01",
            "-0.05",
            "8500",
            "212.50",
            "-1000.03",
            "999999.99",
        ] {
            for (code, _) in VAT_RATES {
                assert_eq!(
                    in_gross(&r, a(amount), code),
                    retail_vat_of(a(amount), code)
                );
                assert_eq!(on_net(&r, a(amount), code), assets_vat_on(a(amount), code));
            }
        }
    }
}
