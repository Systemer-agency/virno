//! The checks of «Графік платежів»: a contract with financial terms; rows inside the term, with one
//! payment per date and no negative principal; the principal of the rows equal to the amount of the
//! contract (the first schedule) or to the principal outstanding on the date (a new one).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants};

use super::compute::basis;
use super::{ScheduleDoc, ScheduleHeader, ScheduleRow, ScheduleTables};
use crate::model::contract;
use crate::model::fin_kind::FinKind;

/// The structural invariants of «Графік платежів» (`engine::typed::DocInvariants`). The pipeline
/// runs them on posting with the generic checks and reports all errors together (1001).
impl DocInvariants for ScheduleDoc {
    type Reading = DocDraft<ScheduleDoc>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let Some(r) = doc.header.contract else {
            return Ok(());
        };
        let Some(c) = contract::load(ctx, &r.id())? else {
            errors.push(FieldError::new(
            ScheduleHeader::F.contract.name(),
            "Графік платежів складають за договором з фінансовими умовами: оберіть у договорі вид фінансового договору",
        ));
            return Ok(());
        };
        let table = ScheduleTables::F.rows;
        let rows = &doc.tables.rows;
        if rows.is_empty() {
            errors.push(FieldError::new(
            table.name(),
            "Заповніть рядки графіка: для довільного графіка дати й суми платежів вводять вручну",
        ));
        }
        let start = c.terms.start;
        let maturity = c.terms.maturity_date();
        let mut dates: BTreeMap<NaiveDate, usize> = BTreeMap::new();
        let f = ScheduleRow::F;
        for (i, r) in rows.iter().enumerate() {
            if let Some(d) = r.date {
                if let Some(s) = start
                    && d < s
                {
                    errors.push(table.row_error(
                        i,
                        f.date,
                        format!(
                            "дата платежу {} раніша за дату видачі {}",
                            kernel::format_date_ua(d),
                            kernel::format_date_ua(s)
                        ),
                    ));
                } else if let Some(m) = maturity
                    && d > m
                    && c.kind.is_operating_lease()
                {
                    errors.push(table.row_error(
                        i,
                        f.date,
                        format!(
                            "дата платежу {} пізніша за кінець строку оренди {}",
                            kernel::format_date_ua(d),
                            kernel::format_date_ua(m)
                        ),
                    ));
                }
                if let Some(first) = dates.get(&d) {
                    errors.push(table.row_error(
                        i,
                        f.date,
                        format!("платіж на цю дату вже є в рядку {}", first + 1),
                    ));
                } else {
                    dates.insert(d, i);
                }
            }
            if r.principal.is_some_and(|p| p.is_negative()) {
                errors.push(table.row_error(i, f.principal, "сума тіла не може бути від'ємною"));
            }
        }
        if !rows.is_empty() && c.kind.has_principal() {
            let total: Amount = rows
                .iter()
                // saturate: a blank field of a draft is zero here; the check reports the blank
                // field itself
                .map(|r| r.principal.map_or(Amount::ZERO, |p| p.amount()))
                .sum();
            let b = basis(ctx, &c, &doc.doc)?;
            if b.first && c.kind != FinKind::LeaseInFinance {
                if total != c.terms.principal {
                    errors.push(FieldError::new(
                        table.name(),
                        format!(
                            "Сума тіла за графіком {} не дорівнює сумі договору {}",
                            kernel::format_amount_ua(total),
                            kernel::format_amount_ua(c.terms.principal)
                        ),
                    ));
                }
            } else if !b.first && total != b.balance {
                errors.push(FieldError::new(
                    table.name(),
                    format!(
                        "Сума тіла за графіком {} не дорівнює залишку тіла на {} {}",
                        kernel::format_amount_ua(total),
                        kernel::format_date_ua(doc.doc.date),
                        kernel::format_amount_ua(b.balance)
                    ),
                ));
            }
        }
        Ok(())
    }
}
