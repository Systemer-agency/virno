//! Two parts of the profit tax return J0100130 of a Дія Сіті resident on the special conditions.
//! One is the appendix ДІЯ (J0115030), with the rows of the kinds of operations equated to the
//! withdrawal of capital ([`dia_values`], [`dia_field_specs`]). The other is the supplement of the
//! return (ПКУ п. 46.4; flag `HJ1`, table `T1RXXXXG2S`), which the program proposes when row 2 of
//! the appendix is less than its formula by the reduction of п. 60 підрозд. 4 розд. XX ПКУ
//! ([`proposed_supplement`], [`apply_supplement`]). The return itself is in [`super::j0100130`].

use engine::prelude::*;
use regforms::forms as form;
use regforms::forms::Dec0;
use regforms::{FieldSpec, FillRequest};
use serde::Serialize;

/// A filled cell of the appendix ДІЯ with its row for the report and printed views.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiaCell {
    /// XSD element (`R002G6`).
    pub element: String,
    /// Line code of the report view (`ДІЯ 2`, `ДІЯ 2 гр. 6`).
    pub code: String,
    pub label: String,
    pub amount: Dec0,
}

/// Values of the appendix ДІЯ in whole hryvnias.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiaValues {
    pub cells: Vec<DiaCell>,
    /// Row 46 column 6 («УСЬОГО»), carried to line 06.3 ДІЯ.
    pub r046: Dec0,
    /// Kinds without their own row in the appendix (not included in row 46).
    pub unmapped: Vec<String>,
    /// How far row 2 (the dividends taxed) is below its formula «рядок 1 – рядок 1.1 – рядок 1.2 –
    /// рядок 1.3»: the reduction by the object of the period before the special conditions (ПКУ
    /// абз. 2 п. 60 підрозд. 4 розд. XX), explained by the supplement of п. 46.4. Apart from the
    /// rounding of the rows, the gap is exactly the reduction of the documents: the posted base and
    /// the rows come from one function ([`crate::queries::capital_tax::base_of_payment`], the
    /// deductions and the reduction clamped to the payment), so the package has no check of it of
    /// its own.
    pub dividends_gap: Amount,
}

/// Builds the appendix ДІЯ from the turnovers of the register by kind and from the returns of the
/// period (whole hryvnias, ПКУ п. 46.3).
///
/// Rows 41–45 (пп. 137.10.5 ПКУ, form J0115030): the returned amounts go to rows 42–45 by what came
/// back, with the sign «–»; row 41 column 3 is their sum, and column 6 = column 3 × 9 / 100
/// (negative, примітка 3) is included in row 46.
pub fn dia_values(
    kinds: &[crate::queries::capital_tax::KindTotal],
    returns: &[crate::queries::capital_tax::ReturnTotal],
    rates: &crate::queries::capital_tax::DiaRates,
) -> DiaValues {
    use crate::queries::capital_tax::{DiaRow, dia_row};
    let mut v = DiaValues::default();
    for k in kinds {
        if k.kind() == crate::queries::capital_tax::CFC_KIND {
            // Line 06.1 КІК of the return, not a row of the appendix ДІЯ.
            continue;
        }
        if k.base.is_zero() && k.credit.is_zero() && k.payment.is_zero() {
            // Only the returns of an operation of an earlier period remain here: rows 41–45 below
            // take them.
            continue;
        }
        let Some(row) = dia_row(k.kind()) else {
            if !k.tax.is_zero() || !k.base.is_zero() {
                v.unmapped.push(k.kind.clone());
            }
            continue;
        };
        let base = Dec0::round_uah(k.base.decimal());
        let credit = Dec0::round_uah(k.credit.decimal());
        // Column 6 = positive (column 3 × column 4 / 100 − column 5).
        let rate = row.rate(rates);
        let tax = (Dec0::round_uah(base.decimal() * rate.fraction()) - credit).max(Dec0::ZERO);
        let mut cell = |r: &str, column: u8, amount: Dec0, suffix: &str, label: String| {
            v.cells.push(DiaCell {
                element: DiaRow::element(r, column),
                code: format!("ДІЯ {r}{suffix}"),
                label,
                amount,
            });
        };
        if let Some(total) = row.total {
            // The total row is the whole payment, and the deduction rows follow it; the taxable row
            // is the base (the positive difference of each operation).
            let payment = if row.deductions.is_empty() || k.payment.is_zero() {
                base
            } else {
                Dec0::round_uah(k.payment.decimal())
            };
            if k.kind() == crate::queries::capital_tax::WithdrawalKind::Dividends {
                // Row 1 is every dividend paid, row 2 the taxed part, which is less than the
                // formula gives by the reduction of п. 60.
                let deducted: Amount = k
                    .deductions
                    .iter()
                    .map(|d| Amount::new(Dec0::round_uah(d.amount.decimal()).decimal()))
                    .sum();
                v.dividends_gap =
                    (Amount::new(payment.decimal()) - deducted - Amount::new(base.decimal()))
                        .max_of(Amount::ZERO);
            }
            cell(total, 3, payment, "", k.label.clone());
            for (deduction, line) in row.deductions {
                let field = deduction.field().name();
                let Some(d) = k.deductions.iter().find(|d| d.field == field) else {
                    continue;
                };
                let amount = Dec0::round_uah(d.amount.decimal());
                if amount.is_zero() {
                    continue;
                }
                cell(
                    line,
                    3,
                    amount,
                    "",
                    format!("{}: {}", k.label, deduction.label()),
                );
            }
        }
        if let Some(detail) = row.detail {
            cell(detail, 3, base, "", format!("у тому числі: {}", k.label));
        }
        cell(
            row.taxable,
            3,
            base,
            "",
            if row.total.is_some() {
                format!("{} — сума, яка підлягає оподаткуванню", k.label)
            } else {
                k.label.clone()
            },
        );
        if !credit.is_zero() && row.credit_column {
            cell(
                row.taxable,
                5,
                credit,
                " гр. 5",
                "Податок на доходи нерезидента (п. 141.4 ПКУ)".to_string(),
            );
        }
        cell(
            row.taxable,
            6,
            tax,
            " гр. 6",
            if row.credit_column {
                format!("Сума податку (графа 3 × {rate} / 100 − графа 5)")
            } else {
                format!("Сума податку (графа 3 × {rate} / 100)")
            },
        );
        v.r046 += tax;
    }
    // Rows 42–45 «зі знаком «-»», row 41 = 42 + 43 + 44 + 45, column 6 = column 3 × 9 / 100.
    let mut r041 = Dec0::ZERO;
    for t in returns {
        let (label, row) = (t.return_kind.label(), t.return_kind.row());
        let amount = -Dec0::round_uah(t.returned.decimal());
        if amount.is_zero() {
            continue;
        }
        r041 += amount;
        v.cells.push(DiaCell {
            element: DiaRow::element(row, 3),
            code: format!("ДІЯ {row}"),
            label: format!("{label} (пп. 137.10.5 ПКУ)"),
            amount,
        });
    }
    if !r041.is_zero() {
        let rate = rates.of_returns();
        let tax = Dec0::round_uah(r041.decimal() * rate.fraction());
        v.cells.push(DiaCell {
            element: DiaRow::element("41", 3),
            code: "ДІЯ 41".to_string(),
            label: "Зменшення податкових зобов'язань у зв'язку з поверненням коштів або майна (рядок 42 + 43 + 44 + 45; пп. 137.10.5 ПКУ)".to_string(),
            amount: r041,
        });
        v.cells.push(DiaCell {
            element: DiaRow::element("41", 6),
            code: "ДІЯ 41 гр. 6".to_string(),
            label: format!("Сума зменшення податку (графа 3 × {rate} / 100)"),
            amount: tax,
        });
        v.r046 += tax;
    }
    // Several kinds share a row (22 / 23: investments abroad, loans not credited, penalties to
    // non-residents): one cell of the form per element, the amounts summed.
    let mut merged: Vec<DiaCell> = Vec::new();
    for c in v.cells {
        match merged.iter_mut().find(|m| m.element == c.element) {
            Some(m) => {
                m.amount += c.amount;
                if m.label != c.label {
                    m.label = format!(
                        "Рядок {} додатка ДІЯ (кілька видів операцій)",
                        c.code.trim_start_matches("ДІЯ ")
                    );
                }
            }
            None => merged.push(c),
        }
    }
    v.cells = merged;
    v
}
/// The lines and labels of the rows of the appendix ДІЯ that the program fills, by the kinds of
/// [`crate::queries::capital_tax::dia_rows`] (form J0115030), in the words of the report view of
/// [`dia_values`]: the «Показники» of the appendix name every row, not only the total (row 46) and
/// rows 41–45. A row shared by several kinds (22, 23) names them all.
pub fn dia_field_specs() -> Vec<FieldSpec> {
    use crate::queries::capital_tax::{DiaRow, dia_rows};
    // Tag → (line, labels) in the order of the form.
    let mut rows: Vec<(String, String, Vec<String>)> = Vec::new();
    let mut put = |row: &str, column: u8, label: String| {
        let tag = DiaRow::element(row, column);
        let line = if column == 3 {
            row.to_string()
        } else {
            format!("{row} гр. {column}")
        };
        match rows.iter_mut().find(|(t, ..)| *t == tag) {
            Some((_, _, labels)) => {
                if !labels.contains(&label) {
                    labels.push(label);
                }
            }
            None => rows.push((tag, line, vec![label])),
        }
    };
    for r in dia_rows() {
        let kind = r.kind.label();
        if let Some(total) = r.total {
            put(total, 3, kind.to_string());
            // The deduction rows of the total row.
            for (deduction, line) in r.deductions {
                put(line, 3, format!("{kind}: {}", deduction.label()));
            }
        }
        if let Some(detail) = r.detail {
            put(detail, 3, format!("у тому числі: {kind}"));
        }
        put(
            r.taxable,
            3,
            if r.total.is_some() {
                format!("{kind} — сума, яка підлягає оподаткуванню")
            } else {
                kind.to_string()
            },
        );
        if r.credit_column {
            put(
                r.taxable,
                5,
                format!("{kind}: податок на доходи нерезидента (п. 141.4 ПКУ)"),
            );
            put(
                r.taxable,
                6,
                format!("{kind}: сума податку (графа 3 × графа 4 / 100 − графа 5)"),
            );
        } else {
            put(
                r.taxable,
                6,
                format!("{kind}: сума податку (графа 3 × графа 4 / 100)"),
            );
        }
    }
    rows.into_iter()
        .map(|(tag, line, labels)| {
            let label = match labels.as_slice() {
                [one] => one.clone(),
                _ => format!("Кілька видів операцій: {}", labels.join("; ")),
            };
            FieldSpec::new(&tag, &line, &label)
        })
        .collect()
}

/// The parameter of the return for the text of the supplement (ПКУ п. 46.4) that the accountant
/// writes or corrects. If blank, the text the program proposes is used ([`proposed_supplement`]).
pub const SUPPLEMENT_TEXT: &str = "supplementText";
/// The label of [`SUPPLEMENT_TEXT`] on the form of the return.
pub const SUPPLEMENT_TEXT_LABEL: &str = "Текст доповнення (п. 46.4 ПКУ)";
/// The parameter of the return: the accountant refuses the supplement the program proposes.
pub const SUPPLEMENT_REFUSED: &str = "supplementRefused";
/// The label of [`SUPPLEMENT_REFUSED`] on the form of the return.
pub const SUPPLEMENT_REFUSED_LABEL: &str = "Не подавати доповнення";

/// The supplement that the program proposes (ПКУ п. 46.4: «подати разом з податковою декларацією
/// доповнення до неї у довільній формі»). When row 2 of the appendix ДІЯ is less than its formula
/// by the reduction of п. 60 підрозд. 4 розд. XX ПКУ, it is the text that explains this by the
/// years of profit. `None` if row 2 follows the formula.
pub fn proposed_supplement(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
    dia: &DiaValues,
) -> Result<Option<String>> {
    if !dia.dividends_gap.is_positive() {
        return Ok(None);
    }
    let to = period.last_day();
    let from = crate::queries::capital_tax::regime_period_of(ctx, org, to)?.from;
    let pre = crate::queries::capital_tax::pre_transition(ctx, org)?;
    Ok(Some(crate::queries::capital_tax::supplement_text(
        &pre,
        dia.dividends_gap,
        from,
        to,
    )))
}

/// Puts the supplement into the return (flag `HJ1` «Наявність доповнення», table `T1RXXXXG2S`, a
/// row per line of the text): the accountant's text, else the proposed one, which the accountant
/// confirms before the export. If the accountant declines the supplement, the warning stays.
/// Returns `(warnings, to confirm)`. A parameter that is not a text or not a flag is an error of
/// its field, not a blank value.
pub(crate) fn apply_supplement(
    d: &mut form::J0100130,
    req: &FillRequest,
    proposed: Option<String>,
) -> Result<(Vec<String>, Vec<String>)> {
    let own = req
        .params
        .opt_text_of(SUPPLEMENT_TEXT, SUPPLEMENT_TEXT_LABEL)?
        .map(|t| t.trim().to_string());
    let refused = req
        .params
        .flag_of(SUPPLEMENT_REFUSED, SUPPLEMENT_REFUSED_LABEL)?;
    let (mut warnings, mut confirm) = (Vec::new(), Vec::new());
    if refused {
        if let Some(text) = proposed {
            warnings.push(format!(
                "Рядок 2 додатка ДІЯ не за формулою бланка, а доповнення не подається (обрано «Не подавати доповнення»): без пояснення за п. 46.4 ПКУ ДПС може не погодитися з рядком 2. Програма пропонувала: «{text}»"
            ));
        }
        return Ok((warnings, confirm));
    }
    let text = match (own, proposed) {
        (Some(own), _) => own,
        (None, Some(text)) => {
            confirm.push(format!(
                "Рядок 2 додатка ДІЯ не за формулою бланка — до декларації додано доповнення (п. 46.4 ПКУ) з позначкою «Наявність доповнення»: «{text}». Погодьте текст або змініть його в полі «Текст доповнення (п. 46.4 ПКУ)»; щоб не подавати — «Не подавати доповнення»"
            ));
            text
        }
        (None, None) => return Ok((warnings, confirm)),
    };
    d.HJ1 = true;
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    for (row, line) in (1u32..).zip(lines) {
        d.T1RXXXXG2S.set(row, line);
    }
    Ok((warnings, confirm))
}
