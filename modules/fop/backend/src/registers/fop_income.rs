//! Turnover register `fop.income` «Доходи платника єдиного податку», the income book. Only the
//! calculator `fop.income` writes it, with the source document (a money document, a manual record,
//! a status change) as the recorder.

use engine::kinds::{Counterparty, Kved};
use engine::prelude::*;
use engine::typed::{FieldEnum, Ref, RegisterRecord};
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use crate::domain::classify::Class;
use crate::model::settings::INCOME_LIMIT_WARNING_PERCENT;
use crate::model::status::RateClass;
use crate::model::status::Timeline;
use crate::queries::{income, limit};

/// Turnover register «Доходи платника єдиного податку» (the income book). Written only by the
/// calculator, under the recorder of the source document.
pub const INCOME: &str = IncomeRecord::CODE;

/// The kind of a record of the income book (and of a manual record of `fop.income_src`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IncomeKind {
    #[value(code = "SALE", label = "Оплата від покупця")]
    Sale,
    #[value(code = "OTHER", label = "Інший дохід")]
    Other,
    #[value(code = "FREE_GOODS", label = "Безоплатно отримані товари")]
    FreeGoods,
    #[value(code = "MANUAL", label = "Запис вручну")]
    Manual,
    #[value(code = "NON_MONETARY", label = "Дохід у негрошовій формі")]
    NonMonetary,
    #[value(
        code = "VIOLATION",
        label = "Дохід з порушенням умов ЄП (за підвищеною ставкою)"
    )]
    Violation,
    #[value(code = "REFUND", label = "Повернення коштів покупцю")]
    Refund,
    #[value(code = "PASSIVE", label = "Пасивний дохід (не включається)")]
    Passive,
    /// The fee a commission agent withheld from the proceeds.
    #[value(
        code = "AGENT_FEE",
        label = "Винагорода, утримана комісіонером з виручки"
    )]
    AgentFee,
}

impl IncomeKind {
    /// The record counts as income (the limit and the declaration): a receipt, not a refund and
    /// not passive income.
    pub fn is_income(self) -> bool {
        match self {
            IncomeKind::Sale
            | IncomeKind::Other
            | IncomeKind::FreeGoods
            | IncomeKind::Manual
            | IncomeKind::NonMonetary
            | IncomeKind::Violation
            | IncomeKind::AgentFee => true,
            IncomeKind::Refund | IncomeKind::Passive => false,
        }
    }
}

/// A record of `fop.income` «Доходи платника єдиного податку» (the income book): its kind, rate
/// class, buyer and activity, the receipt a refund reduces, the income, the money received and the
/// VAT. The definition of the register is generated from it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "fop.income",
    label = "Доходи платника єдиного податку",
    turnover
)]
pub struct IncomeRecord {
    #[dim(label = "Вид")]
    pub kind: IncomeKind,
    #[dim(label = "Ставка")]
    pub rate_class: Option<RateClass>,
    #[dim(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
    #[dim(label = "КВЕД")]
    pub kved: Option<Ref<Kved>>,
    /// The date of the receipt whose income a refund of an advance of an earlier tax period reduces
    /// (`queries::income::income_date`); if empty, the refund reduces the income of its own period.
    #[dim(label = "Дата надходження, дохід якого зменшує повернення")]
    pub income_date: Option<Date>,
    #[resource(label = "Дохід, грн")]
    pub amount: Amount,
    #[resource(label = "Надійшло, грн")]
    pub gross: Amount,
    #[resource(label = "ПДВ, грн")]
    pub vat: Amount,
}

pub fn def() -> RegisterDef {
    IncomeRecord::register_def()
}

// --- the rules of the integrity of the income book -------

/// The months of the area that a rule of the book judges: from the month of the organization's
/// first status to the end of the area (to today for an open area), each month with a status
/// (`active`) or a single tax status (`single`). A closing step gives the month itself.
pub(crate) fn rule_months(
    ctx: &ReadCtx<'_>,
    t: &Timeline,
    area: &Area,
    want: fn(&Timeline, Period) -> bool,
) -> Vec<Period> {
    let Some(first) = t.records.iter().map(|s| s.valid_from).min() else {
        return Vec::new();
    };
    // saturate: a range without its start is from the first day
    let from = area.from.map_or(first, |f| f.max(first));
    let to = area.to.unwrap_or_else(|| ctx.today());
    let mut out = Vec::new();
    let mut p = Period::of(from);
    while p.first_day() <= to {
        if want(t, p) {
            out.push(p);
        }
        p = p.next();
    }
    out
}

/// The organization has a status (a single tax or the general system of a FOP) in the month.
pub(crate) fn active_in(t: &Timeline, p: Period) -> bool {
    !t.periods(p.first_day(), p.last_day()).is_empty()
}

/// The organization pays the single tax in the month.
pub(crate) fn single_in(t: &Timeline, p: Period) -> bool {
    t.periods(p.first_day(), p.last_day())
        .iter()
        .any(|(_, _, s)| s.is_single())
}

/// A link to a report of the module for the year up to the end of a month.
pub(crate) fn report_link(code: &str, org: &Id, p: Period) -> Link {
    Link::Report {
        code: code.to_string(),
        params: engine::report::std_params(
            org,
            p.year_start().first_day(),
            p.last_day(),
            crate::reports::params::value_of(&YearOnly {
                year: i64::from(p.year()),
            }),
        ),
    }
}

/// The year of a drill-down to a report of a year (the organization and the period come with
/// the standard parameters).
#[derive(engine::typed::ReportParams, Debug, Clone, PartialEq)]
struct YearOnly {
    #[field(label = "Рік", plain)]
    year: i64,
}

/// The rate for income over the limit or in violation of the conditions, as the messages name it:
/// 15 % for a FOP (п. 293.4 ПКУ), the double rate for a legal entity (п. 293.5 ПКУ).
pub(crate) fn excess_rate_text(ctx: &dyn engine::BoundedReads, org: &Id) -> Result<&'static str> {
    Ok(
        if crate::model::status::org_kind(ctx, org)? == engine::core_catalogs::OrgKind::Legal {
            "за подвійною ставкою (п. 293.5 ПКУ)"
        } else {
            "за ставкою 15 % (п. 293.4 ПКУ)"
        },
    )
}

/// Code of `fop.income_book_matches_receipts`.
pub const INCOME_BOOK_MATCHES_RECEIPTS: &str = "fop.income_book_matches_receipts";

/// `fop.income_book_matches_receipts`: the income book of a month (the records the calculator
/// `fop.income` wrote from the money, without the manual records) equals the money receipts that
/// are income by their classification, less the refunds to the buyers, with passive income apart
/// (п. 292.1, 292.3 ПКУ: доходом є дохід, отриманий у грошовій формі; п. 296.1, книга обліку
/// доходів). The calculator derives the book, so a difference means that it was not recalculated
/// after the documents changed: an error of the closing step `fop.income_check` (the step calls the
/// registry, so there is one check).
pub struct IncomeBookMatchesReceipts;

impl IncomeBookMatchesReceipts {
    /// The finding of a month, if the book differs from the money.
    pub(crate) fn month(
        ctx: &ReadCtx<'_>,
        org: &Id,
        t: &Timeline,
        period: Period,
    ) -> Result<Option<Finding>> {
        let (from, to) = (period.first_day(), period.last_day());
        let mut expected = Amount::ZERO;
        let mut passive = Amount::ZERO;
        for (f, c) in income::classified_movements(ctx, org, from, to)? {
            if t.on(f.moment.date).is_none() {
                continue;
            }
            match c {
                Class::Income(_) => expected += f.amount,
                Class::Refund => expected -= f.amount,
                Class::Passive => passive += f.amount,
                // Not an income of the book: the money of the owner, a loan, a transfer, an
                // expense, an outflow without a meaning for the books.
                Class::NotIncome(_) | Class::Expense(_) | Class::Ignore | Class::NeedsDecision => {}
            }
        }
        // The proceeds of a commission agent that came by no money: the withheld fee, an offset.
        expected += income::commission_income(ctx, org, t, from, to)?;
        // The records of the calculator from the money (not the manual records of the book).
        let mut stored = Amount::ZERO;
        let mut stored_passive = Amount::ZERO;
        for m in income::income_rows(ctx, org, from, to)? {
            let manual = ctx
                .document_opt(&m.recorder_id)?
                .is_some_and(|d| d.doc_type == crate::documents::INCOME_ENTRY);
            if manual {
                continue;
            }
            let rec = income::record(&m)?;
            if rec.kind == IncomeKind::Passive {
                stored_passive += rec.amount;
            } else {
                // Income in the book is without VAT: add it back for the comparison.
                let v = income::signed(&rec);
                let vat = rec.vat;
                stored += if v.is_negative() { v - vat } else { v + vat };
            }
        }
        if stored == expected && stored_passive == passive {
            return Ok(None);
        }
        Ok(Some(
            Finding::new(format!(
                "Книга обліку доходів за {} не відповідає надходженням: за документами {} грн, у книзі {} грн",
                period.label_ua(),
                engine::format::amount(expected),
                engine::format::amount(stored)
            ))
            .key(json!({"month": period}))
            .magnitude((expected - stored).decimal().abs() + (passive - stored_passive).decimal().abs())
            .at(to)
            .cause("Книгу доходів не перераховано після зміни документів")
            .fix("Перепроведіть документи місяця (doc.repost) і повторіть закриття")
            .link(report_link("fop.income_book", org, period))
            .details(json!({
                "month": period,
                "receipts": expected,
                "book": stored,
                "passiveReceipts": passive,
                "passiveBook": stored_passive,
            })),
        ))
    }
}

impl Invariant for IncomeBookMatchesReceipts {
    fn code(&self) -> &str {
        INCOME_BOOK_MATCHES_RECEIPTS
    }

    fn label(&self) -> &str {
        "Книга обліку доходів відповідає надходженням коштів, що є доходом"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 292.1, 292.3 (дохід, отриманий у грошовій формі), п. 296.1 (книга обліку доходів)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("ПКУ", "п. 292.1, 292.3", 2026, 11, 1))
            .also(Basis::verified("ПКУ", "п. 296.1", 2026, 11, 1))
            .area("fop")
            .level(Level::L3)
            .gate(Gate::Close)
            // The month does not close (an error of the step `fop.income_check`). No accounting
            // scenario and none of the 5 demo templates breaks this rule (checked as Warn: 0
            // findings).
            .outcome(Outcome::Business)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&[
                INCOME,
                engine::cash::nature::REGISTER,
                crate::registers::INCOME_SRC,
            ])
            .legal_paths(&["fop.income_entry", "month_closing"])
            .violation_scenario("fop/an-income-book-that-differs-from-the-money-stops-the-closing")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let t = Timeline::load(&ctx.read, org)?;
        for p in rule_months(&ctx.read, &t, area, active_in) {
            out.extend(Self::month(&ctx.read, org, &t, p)?);
        }
        Ok(())
    }
}

/// Code of `fop.income_not_internal_transfer`.
pub const INCOME_NOT_INTERNAL_TRANSFER: &str = "fop.income_not_internal_transfer";

/// `fop.income_not_internal_transfer` (the second line after the nature of the money): no record of
/// the income book has as its recorder a transfer between the organization's accounts for money of
/// final ownership, where every entry of its money is 30 / 31 / 335 on both sides (311 → 311, 301 →
/// 311, 311 → 315). Such money is never income (ПКУ пп. 1 п. 292.1).
pub struct IncomeNotInternalTransfer;

/// The key of a finding of [`IncomeNotInternalTransfer`]: the recorder.
#[derive(serde::Serialize)]
struct DocumentKey {
    document: Id,
}

/// An account of the money of final ownership (Інструкція № 291: 30, 31, 335).
fn own_money(code: &str) -> bool {
    ["30", "31", "335"].iter().any(|p| code.starts_with(p))
}

impl Invariant for IncomeNotInternalTransfer {
    fn code(&self) -> &str {
        INCOME_NOT_INTERNAL_TRANSFER
    }

    fn label(&self) -> &str {
        "Переказ між власними рахунками не є доходом платника єдиного податку"
    }

    fn norm(&self) -> &str {
        "ПКУ пп. 1 п. 292.1 (дохід — кошти від провадження господарської діяльності; переміщення власних коштів між рахунками доходом не є)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("ПКУ", "пп. 1 п. 292.1", 2026, 11, 1))
            .area("fop")
            .level(Level::L3)
            // The second line after the nature of money: reported by `integrity.start` and the
            // runner of the scenarios, never a stop of the closing.
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since("0.22.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&[INCOME])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let t = Timeline::load(&ctx.read, org)?;
        for p in rule_months(&ctx.read, &t, area, active_in) {
            let mut seen: Vec<Id> = Vec::new();
            for m in income::income_rows(&ctx.read, org, p.first_day(), p.last_day())? {
                if m.source != crate::calculators::fop_income::CALC
                    || seen.contains(&m.recorder_id)
                    || !income::record(&m)?.kind.is_income()
                {
                    continue;
                }
                seen.push(m.recorder_id);
                let entries = ctx.read.recorder_entries(&m.recorder_id)?;
                let money: Vec<_> = entries
                    .iter()
                    .filter(|e| own_money(&e.entry.dr) || own_money(&e.entry.cr))
                    .collect();
                if money.is_empty()
                    || !money
                        .iter()
                        .all(|e| own_money(&e.entry.dr) && own_money(&e.entry.cr))
                {
                    continue;
                }
                // When the accountant has classified the money by hand (`fop.receipt.classify`),
                // that is a decision, not a defect of the program. It is read only once a transfer
                // is found, which is rare.
                if crate::model::overrides::get(&ctx.read, &m.recorder_id)?.is_some() {
                    continue;
                }
                // saturate: the text of a finding: the document is linked by its id
                let title = ctx.read.document_title(&m.recorder_id)?.unwrap_or_default();
                out.push(
                    Finding::new(format!(
                        "Книга обліку доходів записала доходом переказ між власними рахунками «{title}»"
                    ))
                    .document(m.recorder_id)
                    .key(serde_json::to_value(&DocumentKey {
                        document: m.recorder_id,
                    })
                    .map_err(|e| Error::internal(e.to_string()))?)
                    .at(m.moment.date)
                    .cause("Документ переміщує кошти між рахунками остаточного володіння організації (30, 31, 335): доходом це не є")
                    .fix("Перепроведіть документ; якщо запис лишається, повідомте про помилку програми (Ctrl+Shift+B)"),
                );
            }
        }
        Ok(())
    }
}

/// Code of `fop.non_cash_settlement`.
pub const NON_CASH_SETTLEMENT: &str = "fop.non_cash_settlement";

/// `fop.non_cash_settlement`: a single tax payer settles for the goods, works and services it sold
/// only in money (п. 291.6 ПКУ: «виключно в грошовій формі»). An offset of debts
/// (`Cap::DebtOffset`) or a replacement of a party to an obligation by agreement
/// (`Cap::PartyChange(ChangeBasis::Agreement)`: відступлення права вимоги, переведення боргу; a
/// succession by law settles nothing) in a month of the single tax is a settlement in a
/// non-monetary form. The rule warns: income in a non-monetary form is taxed at the rate of
/// п. 293.4 / 293.5 ПКУ.
pub struct NonCashSettlement;

impl Invariant for NonCashSettlement {
    fn code(&self) -> &str {
        NON_CASH_SETTLEMENT
    }

    fn label(&self) -> &str {
        "Платник єдиного податку розраховується лише в грошовій формі"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 291.6 (розрахунки виключно в грошовій формі), п. 293.4, 293.5 (ставка доходу з порушенням умов)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("ПКУ", "п. 291.6", 2026, 11, 1))
            .also(Basis::verified("ПКУ", "п. 293.4, 293.5", 2026, 11, 1))
            .area("fop")
            .level(Level::L3)
            .gate(Gate::Close)
            // A warning: the offset is recorded (Закон № 996-XIV ст. 9), its income is taxed.
            .outcome(Outcome::Warn)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // An offset of mutual claims and a replacement of a party to an obligation alike settle the
        // debt without money (ЗІР 107.01.02 № 40391: «переуступка прав вимоги … є механізмом
        // розрахунку … не у грошовій формі»).
        let mut offsets = ctx.read.app().documents_with(Cap::DebtOffset);
        offsets.extend(
            ctx.read
                .app()
                .documents_with(Cap::PartyChange(engine::caps::ChangeBasis::Agreement)),
        );
        if offsets.is_empty() {
            return Ok(());
        }
        let t = Timeline::load(&ctx.read, org)?;
        let months = rule_months(&ctx.read, &t, area, single_in);
        if months.is_empty() {
            return Ok(());
        }
        let rate = excess_rate_text(&ctx.read, org)?;
        for p in months {
            let docs = ctx.read.all_documents(&DocFilter {
                org: Some(*org),
                types: Some(offsets.clone()),
                from: Some(p.first_day()),
                to: Some(p.last_day()),
                status: Some(DocStatus::Posted),
                include_deleted: Some(false),
                ..Default::default()
            })?;
            for d in docs {
                // saturate: a document without a title (deleted) shows blank
                let title = ctx.read.document_title(&d.id)?.unwrap_or_default();
                // An offset with a commission agent is in the book already, by the calculator.
                // A notice of one party is booked on the day it is received, not on its own date.
                let booked = ctx.read.recorder_movements(&d.id)?.iter().any(|m| {
                    m.register == INCOME && m.source == crate::calculators::fop_income::CALC
                });
                out.push(
                    Finding::new(format!("«{title}» — розрахунок у негрошовій формі"))
                        .document(d.id)
                        .key(json!({"document": d.id}))
                        .at(d.date)
                        .cause(format!("Платник єдиного податку проводить розрахунки за відвантажені товари (роботи, послуги) виключно в грошовій формі (п. 291.6 ПКУ); дохід у негрошовій формі оподатковується {rate}. Ставка не скасовує обов'язку перейти на загальну систему з першого числа місяця, наступного за кварталом, у якому це сталося (пп. 4 пп. 298.2.3 ПКУ; допоміжно — ЗІР 107.05 № 42252, 108.01.01 № 28195)"))
                        .fix(if booked {
                            "Дохід цього взаємозаліку вже в книзі обліку доходів; подайте заяву про перехід на загальну систему"
                        } else {
                            "Перевірте операцію; за потреби відобразіть дохід документом «Запис доходу (вручну)» з видом «Дохід у негрошовій формі»"
                        })
                        .link(Link::Document { id: d.id }),
                );
            }
        }
        Ok(())
    }
}

/// Code of `fop.income_limit`.
pub const INCOME_LIMIT: &str = "fop.income_limit";

/// `fop.income_limit`: the income from 1 January is not over the limit of the group (167 / 834 /
/// 1167 minimum wages on 1 January, the parameters `fop.limit_mult_g1…3` with their dates, п. 291.4
/// ПКУ). An excess is not forbidden: it is taxed at 15 % (the double rate for a legal entity,
/// п. 293.4, 293.5 ПКУ) and obliges the transition (пп. 298.2.3 ПКУ), so the rule warns. It also
/// warns from the share of the limit set by `fop.income_limit_warning_percent` (80 % by default).
/// It is judged at the end of a closed month (the step `fop.limit_check` calls the registry) and,
/// in the full check, at the end of every year of the area (the current one at its end or today).
pub struct IncomeLimit;

impl IncomeLimit {
    /// The finding of the limit use on the last day of `period`.
    pub(crate) fn on(
        ctx: &ReadCtx<'_>,
        org: &Id,
        t: &Timeline,
        period: Period,
        to: Date,
    ) -> Result<Option<Finding>> {
        // Uses the same condition and texts as the review `fop.income_limit_use`, so a user who
        // sees both reads the same fact in the same words.
        let f = limit::limit_facts(ctx, org, t, to)?;
        let Some(v) = limit::verdict(&f, INCOME_LIMIT_WARNING_PERCENT.get(ctx)?) else {
            return Ok(None);
        };
        let st = &f.state;
        // No `until` here: a finding with a passed deadline is an error of the closing step and
        // stops the closing of the month, but an overdue application blocks nothing. The review
        // (`fop.income_limit_use`) holds the deadline.
        Ok(Some(
            Finding::new(v.what())
                .key(json!({"year": period.year()}))
                .magnitude(v.magnitude().decimal())
                .at(to)
                .cause(v.why())
                .fix(v.fix())
                .link(report_link("fop.limit_monitor", org, period))
                .details(json!({
                    "group": st.group,
                    "limit": st.limit,
                    "income": st.income,
                    "share": st.share,
                    "exceededOn": st.exceeded_on,
                    "applyBy": f.apply_by,
                })),
        ))
    }
}

impl Invariant for IncomeLimit {
    fn code(&self) -> &str {
        INCOME_LIMIT
    }

    fn label(&self) -> &str {
        "Дохід платника єдиного податку з початку року не перевищує ліміту групи"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 291.4 (граничний обсяг доходу груп: 167, 834, 1167 мінімальних заробітних плат на 1 січня), п. 293.4, 293.5 (ставка перевищення), пп. 298.2.3 (перехід)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("ПКУ", "п. 291.4", 2026, 11, 1))
            .also(Basis::verified("ПКУ", "п. 293.4, 293.5", 2026, 11, 1))
            .also(Basis::new("ПКУ", "пп. 298.2.3"))
            .area("fop")
            .level(Level::L3)
            .gate(Gate::Close)
            // A warning: the excess is taxed and obliges the transition, it is not forbidden.
            .outcome(Outcome::Warn)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&[INCOME])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let t = Timeline::load(&ctx.read, org)?;
        let months = rule_months(&ctx.read, &t, area, single_in);
        let end = area.to.unwrap_or_else(|| ctx.read.today());
        // The last judged month of each year, at its end (or at the end of the area).
        let mut last: std::collections::BTreeMap<i32, Period> = std::collections::BTreeMap::new();
        for p in months {
            last.insert(p.year(), p);
        }
        for p in last.into_values() {
            out.extend(Self::on(&ctx.read, org, &t, p, p.last_day().min(end))?);
        }
        Ok(())
    }
}
