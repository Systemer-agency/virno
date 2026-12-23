//! `pre_start_turnovers` — «Обороти до початку обліку».
//!
//! An enterprise that starts its books in the program after 1 January brings over from the previous
//! program its turnovers of income and expenses from 1 January to the day before the start, because
//! the income statement and the profit tax return of a year accumulate from 1 January («Звітним
//! періодом для складання фінансової звітності є календарний рік», ч. 1 ст. 13 Закону № 996-XIV;
//! the object of the profit tax is the financial result of the year, пп. 134.1.1 ПКУ).
//!
//! The document is data, not entries: it posts nothing to the general ledger (the trial balance
//! gets no turnovers that never happened in the program), and the closing step «Закриття доходів і
//! витрат на 79» does not carry them over (the result of these months is already in the opening
//! balance of 79 (or 44) and is not counted twice). The forms of the year read it through the year
//! frame ([`crate::accounting::year_frame::YearFrame::pre_start`]).
//!
//! The tabs:
//! - «Доходи й витрати» ([`TurnoverLine`]): the turnovers of the accounts of classes 7–9 with their
//!   subconto, without the closing entries with 79 (like the turnovers of the previous program
//!   before it closed the result);
//! - «Рух коштів» ([`CashFlowLine`], optional): money received and paid by cash flow item (the
//!   catalog «Статті руху грошових коштів»: the item gives the line of form № 3, as for a movement
//!   of the program);
//! - «Власний капітал» ([`EquityLine`], optional): the changes of equity by the lines and columns
//!   of form № 4, except the net result (it comes from the turnovers).
//!
//! The forms № 3 and № 4 of the year do not follow from the turnovers of classes 7–9: form № 3
//! takes the tab «Рух коштів» and form № 4 the tab «Власний капітал»; without them those forms
//! carry a warning for such a year (`mid_year`).
//!
//! The date of the document is the last day it covers (the day before the start of the books); the
//! period is from 1 January of that year.

use crate::InteractiveReads;
use kernel::Amount;

use super::{path, row_msg};
use crate::accounting::catalogs::{CashFlowItemData, CashFlowKind};
use crate::accounting::invariants::notices::records::EngineRecordNotice;
use crate::accounting::year_frame::{
    PreStartCashFlow, PreStartData, PreStartEntry, PreStartEquity, PreStartPart, PreStartTurnover,
    YearFrame,
};
use crate::accounts::Chart;
use crate::document::{DocChecks, Document, DocumentType, MovementSet, Phase};
use crate::error::{FieldError, Result};
use crate::kinds::CashFlowItem;
use crate::meta::DocumentTypeMeta;
use crate::notice::Notice;
use crate::posting::{PostingCtx, PostingReads};
use crate::typed::{
    Account, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldEnum, FieldSet, Kind,
    NoFields, Ref, SubcontoValue, TableId, TableSet,
};

crate::document_kind!(
    /// «Обороти до початку обліку».
    pub PreStartTurnovers = "pre_start_turnovers"
);
crate::typed_document!(
    PreStartTurnovers => header = NoFields, tables = PreStartTurnoversTables, totals = PreStartTurnoversTotals
);

/// A row of «Доходи й витрати»: an account of classes 7–9 and its turnovers before the start of
/// the books.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TurnoverLine {
    #[field(label = "Рахунок", choice(super::leaf()))]
    pub account: Account,
    #[field(label = "Аналітика 1", ctor = subconto(Self::F.account, 1))]
    pub sub1: Option<SubcontoValue>,
    #[field(label = "Аналітика 2", ctor = subconto(Self::F.account, 2))]
    pub sub2: Option<SubcontoValue>,
    #[field(label = "Аналітика 3", ctor = subconto(Self::F.account, 3))]
    pub sub3: Option<SubcontoValue>,
    #[field(label = "Дт", default)]
    pub dr: Amount,
    #[field(label = "Кт", default)]
    pub cr: Amount,
    /// The «Аналітика» block of the row: the turnovers of 23, 70x, 90x by cost objects before the
    /// books start, which the cumulative formulas of closing by cost object read.
    #[field(label = "Аналітика")]
    pub analytics: Option<crate::analytics::Analytics>,
}

/// The lines of form № 4 where a change of equity before the start of the books is entered (НП(С)БО
/// 5 «Звіт про власний капітал», the lines of form № 4, НП(С)БО 1 додаток 1). The net result (line
/// 4100) is not among them: it comes from the turnovers of classes 7–9.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquityChangeLine {
    #[value(
        code = "REVALUATION_ASSETS",
        label = "4111 Дооцінка (уцінка) необоротних активів"
    )]
    RevaluationAssets,
    #[value(
        code = "REVALUATION_FINANCIAL",
        label = "4112 Дооцінка (уцінка) фінансових інструментів"
    )]
    RevaluationFinancial,
    #[value(code = "OTHER_COMPREHENSIVE", label = "4116 Інший сукупний дохід")]
    OtherComprehensive,
    #[value(code = "DIVIDENDS", label = "4200 Виплати власникам (дивіденди)")]
    Dividends,
    #[value(
        code = "TO_REGISTERED",
        label = "4205 Спрямування прибутку до зареєстрованого капіталу"
    )]
    ToRegistered,
    #[value(
        code = "TO_RESERVE",
        label = "4210 Відрахування до резервного капіталу"
    )]
    ToReserve,
    #[value(
        code = "INCENTIVES",
        label = "4225 Сума чистого прибутку на матеріальне заохочення"
    )]
    Incentives,
    #[value(code = "CONTRIBUTIONS", label = "4240 Внески до капіталу")]
    Contributions,
    #[value(
        code = "UNPAID_REPAID",
        label = "4245 Погашення заборгованості з капіталу"
    )]
    UnpaidRepaid,
    #[value(code = "BUYBACK", label = "4260 Викуп акцій (часток)")]
    Buyback,
    #[value(code = "WITHDRAWAL", label = "4275 Вилучення частки в капіталі")]
    Withdrawal,
    #[value(code = "OTHER", label = "4290 Інші зміни в капіталі")]
    Other,
}

impl EquityChangeLine {
    /// The line of form № 4.
    pub fn line(self) -> &'static str {
        match self {
            EquityChangeLine::RevaluationAssets => "4111",
            EquityChangeLine::RevaluationFinancial => "4112",
            EquityChangeLine::OtherComprehensive => "4116",
            EquityChangeLine::Dividends => "4200",
            EquityChangeLine::ToRegistered => "4205",
            EquityChangeLine::ToReserve => "4210",
            EquityChangeLine::Incentives => "4225",
            EquityChangeLine::Contributions => "4240",
            EquityChangeLine::UnpaidRepaid => "4245",
            EquityChangeLine::Buyback => "4260",
            EquityChangeLine::Withdrawal => "4275",
            EquityChangeLine::Other => "4290",
        }
    }
}

/// The columns of form № 4.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EquityColumn {
    #[value(code = "REGISTERED", label = "Зареєстрований (пайовий) капітал")]
    Registered,
    #[value(code = "REVALUATION", label = "Капітал у дооцінках")]
    Revaluation,
    #[value(code = "ADDITIONAL", label = "Додатковий капітал")]
    Additional,
    #[value(code = "RESERVE", label = "Резервний капітал")]
    Reserve,
    #[value(
        code = "RETAINED",
        label = "Нерозподілений прибуток (непокритий збиток)"
    )]
    Retained,
    #[value(code = "UNPAID", label = "Неоплачений капітал")]
    Unpaid,
    #[value(code = "WITHDRAWN", label = "Вилучений капітал")]
    Withdrawn,
}

impl EquityColumn {
    /// The number of the column of form № 4 (`3` … `9`).
    pub fn column(self) -> &'static str {
        match self {
            EquityColumn::Registered => "3",
            EquityColumn::Revaluation => "4",
            EquityColumn::Additional => "5",
            EquityColumn::Reserve => "6",
            EquityColumn::Retained => "7",
            EquityColumn::Unpaid => "8",
            EquityColumn::Withdrawn => "9",
        }
    }
}

/// A row of «Власний капітал»: a change of equity by a line and a column of form № 4.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct EquityLine {
    #[field(label = "Рядок ф. № 4")]
    pub line: EquityChangeLine,
    #[field(label = "Графа")]
    pub column: EquityColumn,
    /// An increase of the column positive, a decrease negative (dividends: negative).
    #[field(label = "Сума", hint = "Збільшення — додатна, зменшення — від'ємна")]
    pub amount: Amount,
}

/// A row of «Рух коштів»: money received and paid on a cash flow item before the start of the books
/// (НП(С)БО 1, form № 3; the card of the item gives its lines).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CashFlowLine {
    #[field(label = "Стаття руху грошових коштів")]
    pub cash_flow_item: Ref<CashFlowItem>,
    #[field(label = "Надходження", default)]
    pub inflow: Amount,
    #[field(label = "Видаток", default)]
    pub outflow: Amount,
}

/// The table parts of «Обороти до початку обліку».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct PreStartTurnoversTables {
    #[table(label = "Доходи й витрати")]
    pub turnovers: Vec<TurnoverLine>,
    #[table(label = "Рух коштів")]
    pub cash_flows: Vec<CashFlowLine>,
    #[table(label = "Власний капітал")]
    pub equity: Vec<EquityLine>,
}

/// The totals: the income, the expenses and the result of the months before the start.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct PreStartTurnoversTotals {
    #[field(no_meta)]
    pub income: Option<Amount>,
    #[field(no_meta)]
    pub expenses: Option<Amount>,
    #[field(no_meta)]
    pub result: Option<Amount>,
}

const TURNOVERS: TableId<TurnoverLine, PreStartTurnoversTables> =
    PreStartTurnoversTables::F.turnovers;
const EQUITY: TableId<EquityLine, PreStartTurnoversTables> = PreStartTurnoversTables::F.equity;
const CASH_FLOWS: TableId<CashFlowLine, PreStartTurnoversTables> =
    PreStartTurnoversTables::F.cash_flows;

/// The account of the financial results: its turnovers are the closing, not income or expenses.
const RESULT_ACCOUNT: &str = crate::acc::FINANCIAL_RESULTS.code();

/// The class of an account: income (7, except 79), expenses (9) or costs by element (8); `None` if
/// it is not of classes 7–9.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Income,
    Elements,
    Expenses,
}

fn class_of(account: &str) -> Option<Class> {
    if account.starts_with(RESULT_ACCOUNT) {
        return None;
    }
    match account.chars().next() {
        Some('7') => Some(Class::Income),
        Some('8') => Some(Class::Elements),
        Some('9') => Some(Class::Expenses),
        _ => None,
    }
}

/// The income and the expenses of turnovers of classes 7 and 9 (class 8, the costs by element, is
/// carried to the accounts of class 9 and 23 and is not a second expense).
fn result_of<'a>(rows: impl Iterator<Item = (&'a str, Amount, Amount)>) -> (Amount, Amount) {
    let (mut income, mut expenses) = (Amount::ZERO, Amount::ZERO);
    for (account, dr, cr) in rows {
        match class_of(account) {
            Some(Class::Income) => income += cr - dr,
            Some(Class::Expenses) => expenses += dr - cr,
            Some(Class::Elements) | None => {}
        }
    }
    (income, expenses)
}

/// «Обороти до початку обліку».
pub struct PreStartTurnoversType;

impl DocumentType for PreStartTurnoversType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            PreStartTurnovers::CODE,
            "Обороти до початку обліку",
            "Обороти до початку обліку",
        )
        .total_labels(&[
            ("income", "Доходи"),
            ("expenses", "Витрати"),
            ("result", "Результат"),
        ])
        .number_prefix("ОПО-")
        .tables_of::<PreStartTurnoversTables>()
    }

    fn fill(&self, _ctx: &dyn InteractiveReads, doc: &mut Document) -> Result<()> {
        // Totals only for complete rows: a draft with a blank account or a malformed amount gets
        // none (its validation names the rows), not a total of whichever rows happen to read.
        if let Ok(lines) = doc.table(TURNOVERS) {
            let (income, expenses) =
                result_of(lines.iter().map(|l| (l.account.code(), l.dr, l.cr)));
            PreStartTurnoversTotals {
                income: Some(income),
                expenses: Some(expenses),
                result: Some(income - expenses),
            }
            .write(&mut doc.totals);
        }
        if doc.comment.trim().is_empty() {
            doc.comment = format!(
                "Обороти з {} по {}",
                kernel::format_date_ua(kernel::dates::first_day_of_year(doc.date)),
                kernel::format_date_ua(doc.date)
            );
        }
        Ok(())
    }

    /// Data, not entries: nothing in the general ledger or the registers.
    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        // The rows of a posted document hold every required field (`read`).
        PreStartTurnoversTables::read(&doc.tables)?;
        Ok(MovementSet::new())
    }

    /// Checks the result: income minus expenses of the document is the result of the months before
    /// the start, which sits in the opening balance of 79 (or of 44, if the previous program
    /// carried it there). If 79 has a balance, they must be equal: otherwise the turnovers or the
    /// opening balance are incomplete, and the closing of the year would give a wrong 441.
    // The balance of 79 is a read of the account without its subconto: a warning of the posting,
    // not of the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        // Only complete rows are checked; for an incomplete draft, its validation reports the
        // problems.
        let Ok(lines) = doc.table(TURNOVERS) else {
            return Ok(());
        };
        if lines.is_empty() {
            return Ok(());
        }
        if let Some(message) = result_mismatch(ctx, doc, &lines)? {
            out.notice(
                Notice::new(EngineRecordNotice::PreStartResultMismatch, message)
                    .at(TURNOVERS.name()),
            );
        }
        Ok(())
    }
}

/// The reports for the year `year` that the income and expenses from 1 January complete, used as
/// the subject of «… лише місяці обліку в програмі» in the warnings about turnovers not entered
/// (the wizard «Нова організація», the migration from BAS): the financial statements (ч. 1 ст. 13
/// Закону № 996-XIV), and the profit tax return only on the general system, since a legal entity on
/// the single tax files none (п. 297.1 ПКУ).
pub fn year_reports_cover(year: i32, general_system: bool) -> String {
    if general_system {
        format!("фінансова звітність і декларація з податку на прибуток за {year} рік охоплять")
    } else {
        format!("фінансова звітність за {year} рік охопить")
    }
}

/// Checks the result of the lines of «Обороти до початку обліку»: income minus expenses of `lines`
/// is the result of the months before the start, which sits in the opening balance of 79 on the
/// date of the document; if 79 has a balance, they must be equal. `Some`: the text of the warning.
/// The posting of the document and the wizard «Нова організація» show it.
pub fn result_mismatch(
    ctx: &dyn PostingReads,
    doc: &Document,
    lines: &[TurnoverLine],
) -> Result<Option<String>> {
    let (income, expenses) = result_of(lines.iter().map(|l| (l.account.code(), l.dr, l.cr)));
    let result = income - expenses;
    // The balance of 79 at the end of the day before the start: the opening balances.
    let at = kernel::MomentBound::end_of_day(doc.date);
    let opening_79 = -ctx.account_net(&doc.org, &crate::AccountQuery::new(RESULT_ACCOUNT), at)?;
    if opening_79.is_zero() || opening_79 == result {
        return Ok(None);
    }
    Ok(Some(format!(
        "Доходи {} мінус витрати {} дають результат {}, а вступне сальдо рахунку 79 на {} — {} (кредит, мінус — дебет). Результат місяців до початку обліку вже у вступному сальдо 79, тож вони мають збігатися: перевірте обороти й вступні залишки",
        kernel::format_amount_ua(income),
        kernel::format_amount_ua(expenses),
        kernel::format_amount_ua(result),
        kernel::format_date_ua(doc.date),
        kernel::format_amount_ua(opening_79),
    )))
}

/// Invariants of «Обороти до початку обліку»: the organization started its books after 1 January of
/// the document's year and after the document date; the rows are leaf accounts of classes 7–9
/// except 79 with non-negative turnovers; a row of equity has an amount.
impl DocInvariants for PreStartTurnovers {
    type Reading = DocDraft<PreStartTurnovers>;

    fn check_reads(
        draft: &Self::Reading,
        r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let mut own = Vec::new();
        check_rows(r, &draft.doc, &mut own)?;
        errors.extend(own);
        Ok(())
    }
}

fn check_rows(ctx: &dyn PostingReads, doc: &Document, errors: &mut Vec<FieldError>) -> Result<()> {
    let frame = YearFrame::of_date(ctx, &doc.org, doc.date)?;
    match frame.accounting_start() {
        Some(start) if frame.mid_year() && doc.date < start => {}
        Some(start) => errors.push(FieldError::new(
            "date",
            format!(
                "Облік організації в програмі ведеться з {}: обороти до початку обліку вносяться за дні з 1 січня року початку обліку до дня перед ним, а дата документа {} — поза ними",
                kernel::format_date_ua(start),
                kernel::format_date_ua(doc.date)
            ),
        )),
        None => errors.push(FieldError::new(
            "date",
            "Дату початку обліку організації не вказано (картка організації, «Облік у програмі з»): обороти до початку обліку вносяться, коли облік почато не з 1 січня",
        )),
    }
    let chart: Chart = ctx.chart()?;
    let t = (TURNOVERS.name(), TURNOVERS.label());
    let rows = doc.rows(t.0);
    let ef = EquityLine::F;
    if rows.is_empty()
        && doc.rows(EQUITY.name()).is_empty()
        && doc.rows(CASH_FLOWS.name()).is_empty()
    {
        errors.push(FieldError::new("", "Документ не містить жодного рядка"));
    }
    for (i, row) in rows.iter().enumerate() {
        let line = TurnoverLine::read_draft(row).strict()?;
        let f = TurnoverLine::F;
        // The required-field check reports a blank account.
        let Some(account) = line.account.as_ref().map(Account::code) else {
            continue;
        };
        let (dr, cr) = (line.dr, line.cr);
        if class_of(account).is_none() {
            let msg = if account.starts_with(RESULT_ACCOUNT) {
                "рахунок 79 — закриття доходів і витрат: вносяться обороти рахунків доходів і витрат без закриття на 79".to_string()
            } else {
                format!(
                    "рахунок {account} не належить до класів 7–9: залишки балансових рахунків вносяться документом «Введення залишків»"
                )
            };
            errors.push(FieldError::new(
                path(t.0, i, f.account.name()),
                row_msg(t.1, i, &msg),
            ));
        } else if !chart.is_leaf(account) {
            errors.push(FieldError::new(
                path(t.0, i, f.account.name()),
                row_msg(
                    t.1,
                    i,
                    &format!("рахунок {account} має субрахунки, вкажіть субрахунок"),
                ),
            ));
        }
        if dr.is_none_or(|a| a.is_zero()) && cr.is_none_or(|a| a.is_zero()) {
            errors.push(FieldError::new(
                path(t.0, i, f.dr.name()),
                row_msg(t.1, i, "вкажіть оборот Дт або Кт"),
            ));
        }
        for (side, value) in [(f.dr, dr), (f.cr, cr)] {
            if value.is_some_and(|a| a.is_negative()) {
                errors.push(FieldError::new(
                    path(t.0, i, side.name()),
                    row_msg(t.1, i, "оборот не може бути від'ємним"),
                ));
            }
        }
    }
    check_cash_flows(ctx, doc, errors)?;
    for (i, row) in doc.rows(EQUITY.name()).iter().enumerate() {
        let line = EquityLine::read_draft(row).strict()?;
        if line.amount.is_none_or(|a| a.is_zero()) {
            errors.push(FieldError::new(
                path(EQUITY.name(), i, ef.amount.name()),
                row_msg(EQUITY.label(), i, "вкажіть суму зміни капіталу"),
            ));
        }
    }
    Ok(())
}

/// Rows of «Рух коштів»: a cash flow item (not an internal transfer between money accounts, which
/// is not a cash flow of form № 3), a sum received or paid, not negative, on a side the item has
/// (an item of receipts has no form № 3 line for a payment).
fn check_cash_flows(
    ctx: &dyn PostingReads,
    doc: &Document,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let (name, label) = (CASH_FLOWS.name(), CASH_FLOWS.label());
    let f = CashFlowLine::F;
    for (i, row) in doc.rows(name).iter().enumerate() {
        let line = CashFlowLine::read_draft(row).strict()?;
        let (inflow, outflow) = (line.inflow, line.outflow);
        if inflow.is_none_or(|a| a.is_zero()) && outflow.is_none_or(|a| a.is_zero()) {
            errors.push(FieldError::new(
                path(name, i, f.inflow.name()),
                row_msg(label, i, "вкажіть надходження або видаток"),
            ));
        }
        for (side, value) in [(f.inflow, inflow), (f.outflow, outflow)] {
            if value.is_some_and(|a| a.is_negative()) {
                errors.push(FieldError::new(
                    path(name, i, side.name()),
                    row_msg(label, i, "сума не може бути від'ємною"),
                ));
            }
        }
        // The required-field check reports a blank item, and the reference check a missing card.
        let Some(item) = line.cash_flow_item.as_ref() else {
            continue;
        };
        let Some(card) = ctx.catalog_item_opt(&item.id())? else {
            continue;
        };
        // saturate(input): `check_cash_flows` reads the input of a form, a card or a draft before
        // it is saved; the generic save check names a malformed field
        let data = card.data_draft::<CashFlowItemData>().value;
        let at = path(name, i, f.cash_flow_item.name());
        match data.kind {
            Some(CashFlowKind::Internal) => errors.push(FieldError::new(
                at,
                row_msg(
                    label,
                    i,
                    &format!(
                        "стаття «{}» — переміщення між рахунками коштів, у звіті про рух грошових коштів його немає: такі рядки не вносяться",
                        card.name
                    ),
                ),
            )),
            Some(CashFlowKind::Fx) => {}
            Some(CashFlowKind::Flow) | None => {
                // The line of form № 3 of each side comes from the card, as for a movement of the
                // program; without a corresponding account it cannot be inferred.
                let blank = |l: &Option<String>| l.as_deref().is_none_or(|l| l.trim().is_empty());
                for (no_line, value, what) in [
                    (blank(&data.f3_line_in), inflow, "надходження"),
                    (blank(&data.f3_line_out), outflow, "витрачання"),
                ] {
                    if no_line && value.is_some_and(|a| !a.is_zero()) {
                        errors.push(FieldError::new(
                            at.clone(),
                            row_msg(
                                label,
                                i,
                                &format!(
                                    "у статті «{}» немає рядка форми № 3 для {what}: оберіть іншу статтю або вкажіть рядок у її картці",
                                    card.name
                                ),
                            ),
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// The data of the posted documents «Обороти до початку обліку» of the year of `frame`, dated
/// before the start of the books.
pub fn data(ctx: &dyn PostingReads, frame: &YearFrame) -> Result<PreStartData> {
    let mut out = PreStartData::default();
    let Some((from, to)) = frame.pre_start_range() else {
        return Ok(out);
    };
    let docs = ctx.all_documents(&crate::DocFilter {
        org: Some(*frame.org()),
        types: Some(vec![PreStartTurnovers::CODE.to_string()]),
        status: Some(crate::DocStatus::Posted),
        from: Some(from),
        to: Some(to),
        ascending: true,
        ..Default::default()
    })?;
    for doc in docs {
        let tables = PreStartTurnoversTables::read(&doc.tables)?;
        let label = format!(
            "{} № {} від {}",
            "Обороти до початку обліку",
            doc.number,
            kernel::format_date_ua(doc.date)
        );
        let entry = |part: PreStartPart, out: &mut PreStartData| {
            out.entries.push(PreStartEntry {
                part,
                label: label.clone(),
                document: Some(doc.id),
                to: doc.date,
            });
        };
        if !tables.turnovers.is_empty() {
            entry(PreStartPart::Turnovers, &mut out);
        }
        if !tables.cash_flows.is_empty() {
            entry(PreStartPart::CashFlows, &mut out);
        }
        if !tables.equity.is_empty() {
            entry(PreStartPart::Equity, &mut out);
        }
        for l in tables.turnovers {
            out.turnovers.push(PreStartTurnover {
                account: l.account.code().to_string(),
                subs: [l.sub1, l.sub2, l.sub3].map(|s| s.as_ref().map(SubcontoValue::text)),
                dr: l.dr,
                cr: l.cr,
            });
        }
        for l in tables.cash_flows {
            out.cash_flows.push(PreStartCashFlow {
                item: l.cash_flow_item.id(),
                inflow: l.inflow,
                outflow: l.outflow,
            });
        }
        for l in tables.equity {
            out.equity.push(PreStartEquity {
                line: l.line.line().to_string(),
                column: l.column.column().to_string(),
                amount: l.amount,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: i64) -> Amount {
        Amount::from_int(v)
    }

    #[test]
    fn the_result_is_income_less_expenses_without_class_8_and_79() {
        // 702 1 200 000,00, 901 900 000,00 → 300 000,00; 80 is carried to 9x, 79 is the
        // closing
        let rows = [
            ("702", a(0), a(1_200_000)),
            ("901", a(900_000), a(0)),
            ("801", a(500_000), a(0)),
            ("791", a(0), a(300_000)),
        ];
        let (income, expenses) = result_of(rows.iter().map(|(x, d, c)| (*x, *d, *c)));
        assert_eq!((income, expenses), (a(1_200_000), a(900_000)));
        assert_eq!(income - expenses, a(300_000));
    }

    #[test]
    fn only_classes_7_to_9_without_79() {
        assert_eq!(class_of("702"), Some(Class::Income));
        assert_eq!(class_of("801"), Some(Class::Elements));
        assert_eq!(class_of("981"), Some(Class::Expenses));
        assert_eq!(class_of("79"), None);
        assert_eq!(class_of("311"), None);
    }
}
