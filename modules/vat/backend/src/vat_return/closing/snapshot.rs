//! The VAT return in the snapshot of a closed month (a `ClosingSnapshot` of the core month closing,
//! `engine::closing::hooks`). The main lines of the month's return are kept when the month is
//! closed and compared by the impact report of a re-closing (`closing.impact.start`), so the
//! accountant sees whether the filed return needs an amendment (ПКУ п. 50.1: уточнюючий
//! розрахунок).
//!
//! The figures belong to the owner of the return: this module registers the hook itself and builds
//! them with its own calculation ([`crate::vat_return::queries::declaration::build`], the same as
//! `vat.declaration.get` without the DPS file preview). For an organization that files no return
//! (not a VAT payer) there are no figures (`null`).
//!
//! The stored and returned JSON must keep its shape, because the snapshots saved in existing
//! databases are read in exactly this form: `vat: {lines, payable, refundable}` in the snapshot and
//! `vat: [{code, label, baseBefore, baseAfter, vatBefore, vatAfter}]` in a month of the report.

use std::collections::{BTreeMap, BTreeSet};

use engine::closing::{ClosingSnapshot, ClosingSnapshots};
use engine::prelude::*;
use serde::{Deserialize, Serialize};

use crate::vat_return::domain::lines::{L9, L16, L17, L19_1};
use crate::vat_return::queries::declaration;

/// Key of the figures in the snapshot and in a month of the impact report.
pub const SNAPSHOT_KEY: &str = "vat";

/// A line of the VAT return.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VatLine {
    pub label: String,
    pub base: Amount,
    pub vat: Amount,
}

/// The main figures of a month's VAT return.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VatFigures {
    pub lines: BTreeMap<String, VatLine>,
    pub payable: Amount,
    pub refundable: Amount,
}

/// Change of a line of the VAT declaration (`payable` and `refundable` are lines too).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VatChange {
    pub code: String,
    pub label: String,
    pub base_before: Amount,
    pub base_after: Amount,
    pub vat_before: Amount,
    pub vat_after: Amount,
}

/// The figures of a month's return (`None` if not available).
pub fn vat_figures(ctx: &dyn PostingReads, org: &Id, period: Period) -> Option<VatFigures> {
    vat_figures_with(ctx, org, period, &declaration::MonthInput::default())
}

/// [`vat_figures`] with the month's inputs from outside the books.
fn vat_figures_with(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
    input: &declaration::MonthInput,
) -> Option<VatFigures> {
    let d = match declaration::build_with(ctx, org, period, input) {
        Ok(d) => d,
        Err(e) => {
            // An organization that files no VAT return (not a VAT payer) has no figures.
            tracing::debug!(%org, %period, error = %e, "VAT declaration is not available");
            return None;
        }
    };
    let mut figures = VatFigures {
        payable: d.payable,
        refundable: d.refundable,
        ..VatFigures::default()
    };
    for l in d.lines {
        figures.lines.insert(
            l.code,
            VatLine {
                label: l.label,
                base: l.base,
                vat: l.vat,
            },
        );
    }
    Some(figures)
}

/// The changed lines of the declaration (`None` when neither side has a declaration).
pub fn compare_vat(
    before: &Option<VatFigures>,
    after: &Option<VatFigures>,
) -> Option<Vec<VatChange>> {
    let (b, a) = match (before, after) {
        (None, None) => return None,
        // saturate: one side without a return compares as empty figures
        (b, a) => (b.clone().unwrap_or_default(), a.clone().unwrap_or_default()),
    };
    let codes: BTreeSet<&String> = b.lines.keys().chain(a.lines.keys()).collect();
    let mut out = Vec::new();
    for code in codes {
        // saturate: a line missing on one side is zero
        let lb = b.lines.get(code).cloned().unwrap_or_default();
        // saturate: a line missing on one side is zero
        let la = a.lines.get(code).cloned().unwrap_or_default();
        if lb.base != la.base || lb.vat != la.vat {
            out.push(VatChange {
                code: code.clone(),
                label: if la.label.is_empty() {
                    lb.label
                } else {
                    la.label
                },
                base_before: lb.base,
                base_after: la.base,
                vat_before: lb.vat,
                vat_after: la.vat,
            });
        }
    }
    for (code, label, vb, va) in [
        ("payable", "ПДВ до сплати", b.payable, a.payable),
        (
            "refundable",
            "Від'ємне значення, що переноситься",
            b.refundable,
            a.refundable,
        ),
    ] {
        if vb != va {
            out.push(VatChange {
                code: code.to_string(),
                label: label.to_string(),
                base_before: Amount::ZERO,
                base_after: Amount::ZERO,
                vat_before: vb,
                vat_after: va,
            });
        }
    }
    Some(out)
}

/// The п. 200¹.3 ПКУ amount in stored figures: the base column of line 19.1, the service field
/// `R191G3` (Порядок № 21 розд. V п. 5 пп. 2). `None` if there is none because line 19 was empty.
fn sea_of(figures: &Option<VatFigures>) -> Option<Amount> {
    figures
        .as_ref()
        .and_then(|f| f.lines.get(L19_1.as_str()))
        .map(|l| l.base)
        .filter(|a| a.is_positive())
}

/// Reads stored figures back from the snapshot (`None` for `null` or an unknown shape).
fn parse(v: Option<&Value>) -> Option<VatFigures> {
    // saturate: a stored snapshot of another shape (from an older version) counts as no figures
    // (see the doc above)
    v.and_then(|v| serde_json::from_value(v.clone()).ok())
}

/// Line 9 less line 17 without the negative value carried in (line 16) of the return kept with the
/// closed month `period`; `None`: the month is not closed or has no return.
pub(crate) fn net_of_closed(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Option<Amount>> {
    let kept = engine::closing::kept_figures(ctx, org, period, SNAPSHOT_KEY)?;
    Ok(parse(kept.as_ref()).and_then(|f| {
        let vat = |line: &str| f.lines.get(line).map(|l| l.vat);
        Some(vat(L9.as_str())? - vat(L17.as_str())? + vat(L16.as_str())?)
    }))
}

/// The `compare` of the hook: the changed lines of two stored snapshots as the month of the
/// impact report shows them (`None` when neither has a declaration).
pub fn compare_snapshots(before: Option<&Value>, after: Option<&Value>) -> Option<Value> {
    compare_vat(&parse(before), &parse(after))
        // saturate: the changes are a structure of this module: they always serialize
        .and_then(|changes| serde_json::to_value(changes).ok())
}

/// The figures of the declaration in the snapshot of a closed month, under [`SNAPSHOT_KEY`] (a
/// contribution to the core's point `engine::closing::ClosingSnapshots`).
struct VatSnapshot;

impl ClosingSnapshot for VatSnapshot {
    fn code(&self) -> &str {
        SNAPSHOT_KEY
    }

    fn take(&self, ctx: &dyn PostingReads, org: &Id, period: Period) -> Result<Option<Value>> {
        Ok(vat_figures(ctx, org, period)
            .map(serde_json::to_value)
            .transpose()?)
    }

    /// A dry run of a re-closing keeps the п. 200¹.3 ПКУ amount from the snapshot (the service
    /// field of line 19.1, [`sea_of`]). The amount is taken «на момент подання», on the filing day,
    /// and grows with the next month's registrations although the month's books do not change,
    /// which calls for no amendment of the return (ПКУ п. 50.1). Only when the snapshot has no such
    /// amount (line 19 was empty) does the return estimate it as usual.
    fn retake(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        period: Period,
        stored: Option<&Value>,
    ) -> Result<Option<Value>> {
        let input = declaration::MonthInput {
            sea_closed: sea_of(&parse(stored)),
            ..Default::default()
        };
        Ok(vat_figures_with(ctx, org, period, &input)
            .map(serde_json::to_value)
            .transpose()?)
    }

    fn compare(&self, before: Option<&Value>, after: Option<&Value>) -> Option<Value> {
        compare_snapshots(before, after)
    }
}

/// Registers the figures of the declaration in the closing snapshot of the core.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<ClosingSnapshots>(VatSnapshot);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn the_changed_lines_and_the_totals_are_compared() {
        let mut before = VatFigures {
            payable: a("2000"),
            ..Default::default()
        };
        before.lines.insert(
            "1.1".into(),
            VatLine {
                label: "Ставка 20 %".into(),
                base: a("10000"),
                vat: a("2000"),
            },
        );
        let mut after = before.clone();
        after.lines.get_mut("1.1").unwrap().base = a("12000");
        after.lines.get_mut("1.1").unwrap().vat = a("2400");
        after.payable = a("2400");
        let changes = compare_vat(&Some(before.clone()), &Some(after)).unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0].code, "1.1");
        assert_eq!(
            (changes[0].vat_before, changes[0].vat_after),
            (a("2000"), a("2400"))
        );
        assert_eq!(changes[1].code, "payable");
        assert_eq!(compare_vat(&None, &None), None);
        assert_eq!(
            compare_vat(&Some(before.clone()), &Some(before)),
            Some(vec![])
        );
        // The stored JSON reads back.
        let v = serde_json::to_value(VatFigures::default()).unwrap();
        assert_eq!(parse(Some(&v)), Some(VatFigures::default()));
        assert_eq!(parse(Some(&Value::Null)), None);
    }
}
