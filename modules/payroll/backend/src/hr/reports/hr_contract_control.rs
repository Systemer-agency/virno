//! Report `hr.contract_control` «Строки договорів і випробувань»: the end dates of fixed-term
//! contracts, of probations (moved by the days the employee did not work, ч. 3 ст. 27 КЗпП,
//! [`crate::hr::queries::probation`]), of temporary transfers and of civil-law and gig contracts.

use chrono::NaiveDate;
use engine::Severity;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, ReportParams, ReportRowValues, TypedRow};
use kernel::Days;

use crate::domain::text::fmt_date;
use crate::hr::model::catalogs::employee::{Employee, EmployeeTerms};
use crate::hr::queries::employment::{Absences, Timeline};
use crate::hr::queries::probation::probation_end;
use crate::hr::registers::payroll_hr::{HR_REGISTER, HrTermsRecord};
use crate::hr::reports::common::{OrgParams, latest_hr, order_text, read_params};
use crate::payroll::{GPH_CONTRACT, GphContractData, GphContractKind};

/// The parameters of «Строки договорів і випробувань».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct ContractControlParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "На дату")]
    pub date: NaiveDate,
    /// The horizon (30 days when blank), 0–3660.
    #[field(label = "Днів наперед", default_value(json!(30)))]
    pub days: Option<Days>,
}

/// A check of «Строки договорів і випробувань»: its code (the cell `check` without a column, for
/// the cases and the API) and its name (the column «Перевірка»).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    ContractExpired,
    ContractEnd,
    ProbationEnd,
    TempTransferEnd,
    GphContractEnd,
    GigContractEnd,
}

impl Check {
    pub const fn code(self) -> &'static str {
        match self {
            Check::ContractExpired => "contract_expired",
            Check::ContractEnd => "contract_end",
            Check::ProbationEnd => "probation_end",
            Check::TempTransferEnd => "temp_transfer_end",
            Check::GphContractEnd => "gph_contract_end",
            Check::GigContractEnd => "gig_contract_end",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Check::ContractExpired => "Строковий договір закінчився",
            Check::ContractEnd => "Закінчення строкового договору",
            Check::ProbationEnd => "Закінчення випробування",
            Check::TempTransferEnd => "Закінчення тимчасового переведення",
            Check::GphContractEnd => "Закінчення цивільно-правового договору",
            Check::GigContractEnd => "Закінчення гіг-контракту",
        }
    }
}

/// The check code of a row, held in a cell that has no column.
pub const CHECK: ColumnKey<String> = ColumnKey::flow("check");
/// The tone code of a row (`error`, `warning`, `info`), held in a cell that has no column; the
/// column «Стан» says it in words ([`Severity::state_word`]).
pub const STATE: ColumnKey<String> = ColumnKey::flow("state");

/// A row of the report with what is not shown: the check, the tone, the order the row opens.
#[derive(Debug, Clone, PartialEq)]
pub struct ContractLine {
    pub check: Check,
    pub tone: Severity,
    pub row: ContractControlRow,
    /// The temporary transfer order that the row opens.
    pub order: Option<Id>,
}

/// A row of «Строки договорів і випробувань»: a deadline of one check.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct ContractControlRow {
    /// The name of the check ([`Check::label`]).
    #[column(label = "Перевірка")]
    pub check_name: String,
    #[column(label = "Працівник")]
    pub name: String,
    #[column(label = "Документ")]
    pub document: Option<String>,
    #[column(label = "Строк")]
    pub deadline: NaiveDate,
    #[column(label = "Залишилось днів")]
    pub days_left: Days,
    /// The tone in words ([`Severity::state_word`]).
    #[column(label = "Стан")]
    pub state_name: String,
    #[column(label = "Пояснення")]
    pub state_label: String,
}

/// `hr.contract_control` «Строки договорів і випробувань».
pub struct ContractControl;

impl Report for ContractControl {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.contract_control", "Строки договорів і випробувань")
            .params(ContractControlParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: ContractControlParams = read_params(params)?;
        let (org, date) = (p.org.id(), p.date);
        // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
        // nothing to the books
        let days = p.days.map_or(30, Days::get).clamp(0, 3660);
        let mut result = ReportResult::new(
            "Строки договорів і випробувань",
            format!(
                "на {}, на {} наперед",
                fmt_date(date),
                kernel::words::counted(days, ["день", "дні", "днів"])
            ),
            ContractControlRow::columns(),
        );
        result.rows = rows(ctx, &org, date, days)?
            .iter()
            .map(|l| {
                let row = ReportRow::of(0, &l.row)
                    .put(&CHECK, &l.check.code().to_string())
                    .put(&STATE, &l.tone.state_code().to_string())
                    .tone(ContractControlRow::F.state_name.name(), l.tone);
                match l.order {
                    Some(id) => row.drill(ContractControlRow::F.document, Drill::document(id)),
                    None => row,
                }
            })
            .collect();
        Ok(result)
    }
}

/// The rows of «Строки договорів і випробувань» on `date` whose deadlines fall within `days` days,
/// ordered by deadline, with the order that a row opens (a temporary transfer). The indicator
/// «Строки договорів і випробувань» of «Кадри» reads the same rows with the horizon of the panel.
pub fn rows(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate, days: i64) -> Result<Vec<ContractLine>> {
    let org = *org;
    let horizon = kernel::dates::add_days(date, days);
    let mut rows: Vec<ContractLine> = Vec::new();
    for emp in Employee::list(ctx, &org)? {
        if emp.employment.is_contractor() {
            continue;
        }
        let tl = Timeline::load(ctx, &org, &emp)?;
        if !tl.is_employed_on(date) {
            continue;
        }
        let row = |check: Check, deadline: NaiveDate, tone: Severity, label: String| ContractLine {
            check,
            tone,
            row: ContractControlRow {
                check_name: check.label().to_string(),
                name: emp.name.clone(),
                document: None,
                deadline,
                // A negative value means the deadline has passed.
                days_left: Days::new((deadline - date).num_days()),
                state_name: tone.state_word().to_string(),
                state_label: label,
            },
            order: None,
        };
        let (rec, card) = (HrTermsRecord::F, EmployeeTerms::F);
        let contract_end = latest_hr(ctx, &org, &emp, (rec.contract_end, card.contract_end), date)?;
        if let Some(e) = contract_end {
            if e < date {
                // Not a violation: the contract «вважається продовженою на невизначений строк»
                // (ч. 1 ст. 39-1 КЗпП), and the card is to be corrected. It is a warning, as on the
                // tile of «Кадри».
                rows.push(row(
                    Check::ContractExpired,
                    e,
                    Severity::Warning,
                    format!(
                        "строковий договір закінчився {}, працівник працює далі: дія договору вважається продовженою на невизначений строк (ч. 1 ст. 39-1 КЗпП) — уточніть вид договору в картці",
                        fmt_date(e)
                    ),
                ));
            } else if e <= horizon {
                rows.push(row(
                    Check::ContractEnd,
                    e,
                    Severity::Warning,
                    format!(
                        "строковий договір закінчується {}: звільнення за п. 2 ст. 36 КЗпП або продовження",
                        fmt_date(e)
                    ),
                ));
            }
        }
        if let Some(order_end) = latest_hr(
            ctx,
            &org,
            &emp,
            (rec.probation_end, card.probation_end),
            date,
        )? {
            // ч. 3 ст. 27 КЗпП: the days the employee did not work are not in the term
            let start = tl.employment_start(date);
            // Only the absences of the employee on probation (through the party index): the panel
            // does not read the absences of the whole organization.
            let absences = Absences::load_of(ctx, &org, &[emp.id], None)?;
            let (pe, moved) = probation_end(ctx, &absences, &emp.id, start, order_end)?;
            if pe >= date && pe <= horizon {
                let moved_text = if moved > 0 {
                    format!(
                        " (за наказом — {}; продовжено на {}, коли працівник фактично не працював: ч. 3 ст. 27 КЗпП)",
                        fmt_date(order_end),
                        kernel::words::counted(
                            moved,
                            ["календарний день", "календарні дні", "календарних днів"]
                        )
                    )
                } else {
                    String::new()
                };
                rows.push(row(
                    Check::ProbationEnd,
                    pe,
                    Severity::Info,
                    format!(
                        "випробування закінчується {}{moved_text}: якщо працівник працює далі, він вважається таким, що витримав випробування (ст. 28 КЗпП)",
                        fmt_date(pe)
                    ),
                ));
            }
        }
        // The return from a temporary transfer: the record `returnOfTemp` of `hr.transfer`.
        for r in ctx.info_history(HR_REGISTER, Some(&org), &[&emp.id.to_string()])? {
            if r.value.get("returnOfTemp").is_none() {
                continue;
            }
            // saturate: calendar arithmetic on a date the program accepts
            // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
            let end = r.period.pred_opt().unwrap_or(r.period);
            if end < date || end > horizon {
                continue;
            }
            let mut line = row(
                Check::TempTransferEnd,
                end,
                Severity::Info,
                format!(
                    "тимчасове переведення закінчується {}: з {} — умови праці до переведення (ст. 33, 34 КЗпП)",
                    fmt_date(end),
                    fmt_date(r.period)
                ),
            );
            // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
            // nothing to the books
            let order = r.recorder.and_then(|id| ctx.document(&id).ok());
            line.row.document = order.as_ref().map(order_text);
            line.order = order.map(|d| d.id);
            rows.push(line);
        }
    }
    rows.extend(contract_ends(ctx, &org, date, horizon)?);
    rows.sort_by_key(|l| l.row.deadline);
    Ok(rows)
}

/// The civil-law and gig contracts (`payroll.gph_contract`) whose term «Строк по» ends within
/// `date..=horizon` and that have not been terminated on another ground. A contract ends with its
/// term (ст. 631 ЦК; for a gig contract, п. 2 ч. 3 ст. 18 Закону № 1667-IX), but a gig contract
/// that both parties keep performing after the term is extended for the same term (ч. 2 ст. 18).
fn contract_ends(
    ctx: &ReadCtx<'_>,
    org: &Id,
    date: NaiveDate,
    horizon: NaiveDate,
) -> Result<Vec<ContractLine>> {
    let f = GphContractData::F;
    let mut out = Vec::new();
    for c in ctx.catalog_items(GPH_CONTRACT, Some(org))? {
        let Some(to) = c.data.read(f.to)? else {
            continue;
        };
        if to < date || to > horizon || c.data.read(f.gig_termination)?.is_some() {
            continue;
        }
        let gig = c.data.read(f.kind)? == Some(GphContractKind::Gig);
        let name = match c.data.read(f.employee)? {
            Some(e) => ctx.repr(&e.id().to_string())?,
            None => String::new(),
        };
        let (check, label) = if gig {
            (
                Check::GigContractEnd,
                format!(
                    "гіг-контракт діє по {}: закінчення строку дії — підстава припинення (п. 2 ч. 3 ст. 18 Закону № 1667-IX); якщо обидві сторони виконують його й далі, він вважається продовженим на такий самий строк і на таких самих умовах (ч. 2 ст. 18) — оновіть «Строк по»",
                    fmt_date(to)
                ),
            )
        } else {
            (
                Check::GphContractEnd,
                format!(
                    "цивільно-правовий договір діє по {}: строк договору закінчується (ст. 631 ЦК)",
                    fmt_date(to)
                ),
            )
        };
        out.push(ContractLine {
            check,
            tone: Severity::Info,
            row: ContractControlRow {
                check_name: check.label().to_string(),
                name,
                document: Some(c.name.clone()),
                deadline: to,
                days_left: Days::new((to - date).num_days()),
                state_name: Severity::Info.state_word().to_string(),
                state_label: label,
            },
            order: None,
        });
    }
    Ok(out)
}
