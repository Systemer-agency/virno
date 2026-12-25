//! Document `payroll.deduction_order` «Утримання з працівника»: a writ, alimony,
//! a loan, a damage or a voluntary deduction of an employee; the deductions of the monthly payroll
//! are [`crate::payroll::calc::deductions`].

pub mod print {
    pub mod deduction_order_form;
}

use crate::payroll::domain::rules::DeductionGroup;
use crate::payroll::model::norms;
use chrono::NaiveDate;
use engine::acc;
use engine::document::Phase;
use engine::kinds::{Contract, Counterparty, Employee};
use engine::meta::Condition;
use engine::notice::Notice;
use engine::prelude::*;

use crate::payroll::rules::notices::PayrollDocNotice as N;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, FieldEnum, Kind, Ref, TableId, TypedRow,
};
use kernel::Exact;

use kernel::{Fraction, Share};
use rust_decimal_macros::dec;

engine::document_kind!(
    /// «Утримання з працівника».
    pub DeductionOrder = "payroll.deduction_order"
);

engine::typed_document!(DeductionOrder => header = DeductionOrderHeader, tables = DeductionOrderTables);

pub const DEDUCTION_DOC: &str = DeductionOrder::CODE;
/// The core register of accountable persons (dimension `employee`), which holds the analytics of
/// 372 «Розрахунки з підзвітними особами».
pub const ACCOUNTABLE_REGISTER: &str = engine::accountable::REGISTER;

#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeductionKind {
    #[value(code = "ALIMONY_SHARE", label = "Аліменти (частка заробітку)")]
    AlimonyShare,
    #[value(code = "ALIMONY_FIXED", label = "Аліменти (тверда грошова сума)")]
    AlimonyFixed,
    #[value(code = "ALIMONY_DEBT", label = "Заборгованість за аліментами")]
    AlimonyDebt,
    #[value(code = "WRIT", label = "Інший виконавчий документ")]
    Writ,
    #[value(
        code = "DAMAGE",
        label = "Відшкодування шкоди, заподіяної здоров'ю або життю"
    )]
    Damage,
    #[value(
        code = "ART127",
        label = "За наказом роботодавця (ст. 127 КЗпП): невитрачений аванс на відрядження"
    )]
    Art127,
    #[value(
        code = "OVERPAID_WAGES",
        label = "За наказом роботодавця (ст. 127 КЗпП): зайво виплачена зарплата, аванс у рахунок зарплати"
    )]
    OverpaidWages,
    #[value(
        code = "DAMAGE136",
        label = "Відшкодування шкоди підприємству (ст. 136 КЗпП)"
    )]
    Damage136,
    #[value(code = "UNION_DUES", label = "Профспілкові внески")]
    UnionDues,
    #[value(code = "LOAN", label = "Погашення позики")]
    Loan,
    #[value(code = "VOLUNTARY", label = "Інше добровільне утримання (за заявою)")]
    Voluntary,
}

impl DeductionKind {
    /// Alimony (a share, a fixed sum or a debt): the minimum guaranteed size applies only to them
    /// (ст. 182 СК).
    pub fn is_alimony(self) -> bool {
        match self {
            DeductionKind::AlimonyShare
            | DeductionKind::AlimonyFixed
            | DeductionKind::AlimonyDebt => true,
            DeductionKind::Writ
            | DeductionKind::Damage
            | DeductionKind::Art127
            | DeductionKind::OverpaidWages
            | DeductionKind::Damage136
            | DeductionKind::UnionDues
            | DeductionKind::Loan
            | DeductionKind::Voluntary => false,
        }
    }

    /// The group that determines the order of deductions and their limits (ст. 128 КЗпП, ст. 70
    /// Закону № 1404-VIII).
    pub fn group(self) -> DeductionGroup {
        match self {
            DeductionKind::AlimonyShare | DeductionKind::AlimonyFixed => DeductionGroup::Alimony,
            DeductionKind::AlimonyDebt => DeductionGroup::AlimonyDebt,
            DeductionKind::Damage => DeductionGroup::Damage,
            DeductionKind::Writ => DeductionGroup::Writ,
            DeductionKind::Art127 | DeductionKind::OverpaidWages | DeductionKind::Damage136 => {
                DeductionGroup::Article127
            }
            DeductionKind::UnionDues | DeductionKind::Loan | DeductionKind::Voluntary => {
                DeductionGroup::Voluntary
            }
        }
    }

    /// Credit account of the deduction. `661` is for overpaid wages or a wage advance (ст. 127 ч. 2
    /// п. 1 КЗпП): the employee's debt is already the debit of 661, so the deduction closes it by
    /// reducing the amount to pay and has no separate entry (a provisional decision).
    pub fn account(self) -> engine::acc::AnyAccount {
        match self {
            DeductionKind::Loan => acc::OTHER_DEBTORS.any(),
            DeductionKind::Art127 => acc::ACCOUNTABLE_PERSONS.any(),
            DeductionKind::OverpaidWages => acc::WAGES.any(),
            DeductionKind::Damage136 => acc::DAMAGES_RECEIVABLE.any(),
            DeductionKind::AlimonyShare
            | DeductionKind::AlimonyFixed
            | DeductionKind::AlimonyDebt
            | DeductionKind::Writ
            | DeductionKind::Damage
            | DeductionKind::UnionDues
            | DeductionKind::Voluntary => acc::OTHER_CREDITORS.any(),
        }
    }

    /// The deduction ends when its total is withheld.
    pub fn is_debt(self, method: DeductionMethod) -> bool {
        method == DeductionMethod::Total
            || match self {
                DeductionKind::AlimonyDebt
                | DeductionKind::Loan
                | DeductionKind::Art127
                | DeductionKind::OverpaidWages
                | DeductionKind::Damage136 => true,
                DeductionKind::AlimonyShare
                | DeductionKind::AlimonyFixed
                | DeductionKind::Writ
                | DeductionKind::Damage
                | DeductionKind::UnionDues
                | DeductionKind::Voluntary => false,
            }
    }

    /// Whether the deduction is made by the employer's order for the employee's debt (ст. 127 ч. 2
    /// п. 1 КЗпП): the order is due no later than a month after the overpaid sum was paid or after
    /// the term for returning the advance ended.
    pub fn by_order(self) -> bool {
        matches!(self, DeductionKind::Art127 | DeductionKind::OverpaidWages)
    }
}

/// The kind of an employee's material liability for damage. Limited: no more than the average
/// monthly earnings (ст. 132, 133 КЗпП). Full: the whole direct actual damage (ст. 134 КЗпП).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Liability {
    #[value(code = "LIMITED", label = "Обмежена (ст. 132–133 КЗпП)")]
    Limited,
    #[value(code = "FULL", label = "Повна (ст. 134 КЗпП)")]
    Full,
}

/// Kinds of deductions: `(code, label)`.
pub const DEDUCTION_KINDS: &[(&str, &str)] = DeductionKind::OPTIONS;

/// The way the amount of a deduction is set.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeductionMethod {
    #[value(code = "SHARE", label = "Частка заробітку (1/4, 1/3, 1/2)")]
    Share,
    #[value(code = "PERCENT", label = "Відсоток")]
    Percent,
    #[value(code = "FIXED", label = "Тверда сума на місяць")]
    Fixed,
    #[value(code = "TOTAL", label = "Загальна сума боргу")]
    Total,
}

/// Ways to set the amount: `(code, label)`.
pub const DEDUCTION_METHODS: &[(&str, &str)] = DeductionMethod::OPTIONS;

/// The header of «Утримання з працівника».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DeductionOrderHeader {
    #[field(party(role = EMPLOYEE),
        label = "Працівник",
        choice(
            ChoiceParam::context("@employedOn", ChoiceContextKey::Date)
                .soft()
                .message("Працівник «{value}» не працює в організації на дату документа")
        )
    )]
    pub employee: Ref<Employee>,
    #[field(
        label = "Вид утримання",
        default_value(json!(DeductionKind::AlimonyShare.code()))
    )]
    pub kind: DeductionKind,
    #[field(
        label = "Спосіб визначення суми",
        default_value(json!(DeductionMethod::Share.code()))
    )]
    pub method: DeductionMethod,
    #[field(party(role = PAYEE, extra),
        label = "Одержувач (контрагент)",
        hint = "Стягувач аліментів, профспілка, банк; для позики — працівник як контрагент"
    )]
    pub recipient: Option<Ref<Counterparty>>,
    #[field(
        label = "Договір",
        choice(
            ChoiceParam::field("counterparty", Self::F.recipient.name())
                .message("Договір «{value}» укладено з іншим контрагентом, ніж одержувач")
        ),
        choice(ChoiceParam::values("kind", &["OTHER"]).soft().message(
            "Договір утримання зазвичай має вид «Інший», а «{value}» — «{actual}»",
        )),
        auto_fill
    )]
    pub contract: Option<Ref<Contract>>,
    /// What the field means («Реалізація»): a share or a percent is taken from the earnings for the
    /// time from this date (`crate::payroll::calc::deductions`, `from_date`; СК ст. 191 ч. 1,
    /// ст. 195 ч. 1).
    #[field(
        label = "Утримувати з",
        hint = "Частка чи відсоток заробітку — лише із заробітку за час з цієї дати: оклад — за дні, відпрацьовані з неї, відпустка чи лікарняний — за їхні дні з неї. Тверда сума аліментів і мінімальний гарантований розмір за неповний місяць — пропорційно календарним дням з цієї дати. Якщо постанова охоплює весь місяць, поставте перше число",
        derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"])
    )]
    pub start_date: NaiveDate,
    #[field(
        label = "Утримувати по",
        hint = "Для аліментів — до досягнення дитиною 18 років або дата з рішення суду"
    )]
    pub end_date: Option<NaiveDate>,
    /// A share of the earnings as the court writes it: a common fraction kept exactly (ст. 183 СК:
    /// 1/4, 1/3, 1/2), because «1/3» has no finite decimal and its rounded decimal withholds less
    /// every month. A decimal is accepted exactly as written, with a warning if it only
    /// approximates a simple fraction ([`share_approximation_warnings`]).
    #[field(
        label = "Частка",
        hint = "Дробом, як у рішенні суду: 1/4, 1/3, 1/2. Десяткове число приймається точно як записано (0,25 — це 1/4); 0,3333 замість 1/3 утримує менше"
    )]
    pub share: Option<Fraction>,
    /// A percent of the earnings, 0–100 % by the metadata. The document check enforces the limit of
    /// the deduction kind (ст. 128 КЗпП: not more than 70 %). Stored as the number of percent.
    #[field(label = "Відсоток", range(0, 100))]
    pub percent: Option<Exact>,
    #[field(
        label = "Сума на місяць",
        default,
        hint = "Тверда сума аліментів, щомісячне погашення позики чи боргу"
    )]
    pub amount: Amount,
    #[field(label = "Загальна сума боргу", default)]
    pub debt_total: Amount,
    /// ст. 127 ч. 2 п. 1 КЗпП: the order is due no later than a month after this day.
    #[field(
        label = "Дата виплати зайвої суми або закінчення строку повернення авансу",
        visible_when(Condition::field_in(Self::F.kind, ORDER_KINDS)),
        hint = "Наказ про відрахування — не пізніше одного місяця від цієї дати (ст. 127 КЗпП)"
    )]
    pub debt_date: Option<NaiveDate>,
    /// ст. 136 ч. 2 КЗпП: the order is due no later than two weeks after this day. The average
    /// monthly earnings of ч. 1 are taken as of this day (the event of Порядок № 100, п. 2, 8).
    #[field(
        label = "Дата виявлення шкоди",
        visible_when(Condition::field_in(Self::F.kind, DAMAGE_KINDS)),
        hint = "Розпорядження — не пізніше двох тижнів від цієї дати; середній місячний заробіток — на цю дату (ст. 136 КЗпП)"
    )]
    pub damage_found_on: Option<NaiveDate>,
    /// ст. 136 ч. 2 КЗпП: the order is executed no earlier than seven days after this day.
    #[field(
        label = "Повідомлено",
        visible_when(Condition::field_in(Self::F.kind, DAMAGE_KINDS)),
        hint = "Дата повідомлення працівника про розпорядження: утримання — не раніше семи днів від неї (ч. 2 ст. 136 КЗпП)"
    )]
    pub notified_on: Option<NaiveDate>,
    /// The kind of the material liability (ст. 132–134 КЗпП): the limit of the order.
    #[field(
        label = "Матеріальна відповідальність",
        visible_when(Condition::field_in(Self::F.kind, DAMAGE_KINDS))
    )]
    pub liability: Option<Liability>,
    #[field(
        label = "Не менше мінімального гарантованого розміру (ст. 182 СК)",
        default_value(json!(false))
    )]
    pub min_guaranteed: bool,
    #[field(label = "Підстава: виконавчий лист, постанова, заява")]
    pub basis: Option<String>,
    #[field(label = "Номер документа-підстави")]
    pub basis_number: Option<String>,
    #[field(label = "Дата документа-підстави")]
    pub basis_date: Option<NaiveDate>,
    #[field(label = "Ким виданий")]
    pub issued_by: Option<String>,
}

/// A row of «Діти»: the birth date determines the subsistence minimum for the child's age.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ChildLine {
    #[field(label = "Ім'я дитини")]
    pub name: Option<String>,
    #[field(label = "Дата народження")]
    pub birth_date: NaiveDate,
}

/// A row of «Заборгованість за розрахунком виконавця»: the arrears of alimony the executor
/// calculated on a date (Закон № 1404-VIII, ст. 71 ч. 3, 4: the executor determines the arrears,
/// every month; СК ст. 195 ч. 3). An overpayment is set off only by it: the program never sets it
/// off itself (ЦК ст. 602 ч. 1 п. 2).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ExecutorDebtLine {
    #[field(
        label = "Станом на",
        hint = "Дата, на яку виконавець обчислив заборгованість: з наступного місяця (станом на 1-ше число — з цього самого місяця) програма виходить із цієї суми, а не з власного підрахунку за попередні місяці"
    )]
    pub as_of: NaiveDate,
    /// Zero is a calculation too: nothing is owed.
    #[field(
        label = "Сума заборгованості",
        default,
        hint = "За розрахунком виконавця; 0,00 — заборгованості немає"
    )]
    pub debt_amount: Amount,
    #[field(
        label = "Документ виконавця (номер, дата)",
        hint = "Розрахунок заборгованості зі сплати аліментів (Закон № 1404-VIII, ст. 71)"
    )]
    pub executor_document: Option<String>,
}

/// The table parts of the document.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct DeductionOrderTables {
    #[table(label = "Діти (для мінімального розміру аліментів)")]
    pub children: Vec<ChildLine>,
    #[table(label = "Заборгованість за розрахунком виконавця (аліменти)")]
    pub executor_debts: Vec<ExecutorDebtLine>,
}

/// The table of the order's children.
pub const CHILDREN: TableId<ChildLine, DeductionOrderTables> = DeductionOrderTables::F.children;
/// The arrears of alimony by the calculations of the executor.
pub const EXECUTOR_DEBTS: TableId<ExecutorDebtLine, DeductionOrderTables> =
    DeductionOrderTables::F.executor_debts;

/// «Утримання з працівника».
pub struct DeductionOrderDoc;

impl DocumentType for DeductionOrderDoc {
    fn meta(&self) -> DocumentTypeMeta {
        let f = DeductionOrderHeader::F;
        DocumentTypeMeta::of(
            DEDUCTION_DOC,
            "Утримання з працівника",
            "Утримання з працівників",
        )
        .number_prefix("УТ-")
        .printable()
        .header_of::<DeductionOrderHeader>()
        // groups; the employee, the kind and the method are the deduction itself
        .facet("Розрахунки", &[f.recipient.name(), f.contract.name()])
        .facet(
            "Строки",
            &[
                f.start_date.name(),
                f.end_date.name(),
                f.damage_found_on.name(),
                f.notified_on.name(),
            ],
        )
        .facet(
            "Сума",
            &[
                f.share.name(),
                f.percent.name(),
                f.amount.name(),
                f.debt_total.name(),
                f.debt_date.name(),
                f.liability.name(),
                f.min_guaranteed.name(),
            ],
        )
        .facet(
            "Підстава",
            &[
                f.basis.name(),
                f.basis_number.name(),
                f.basis_date.name(),
                f.issued_by.name(),
            ],
        )
        .tables_of::<DeductionOrderTables>()
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _b: Option<&Document>,
    ) -> Result<()> {
        doc.header
            .write(DeductionOrderHeader::F.start_date, doc.date);
        Ok(())
    }

    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        out.notices(order_term_warnings(doc)?);
        out.notices(damage_term_warnings(ctx, doc)?);
        out.notices(share_approximation_warnings(doc)?);
        out.notices(court_order_share_warnings(ctx, doc)?);
        out.notices(alimony_limit_warnings(ctx, doc)?);
        Ok(())
    }

    /// The share is stored as its reduced common fraction («1 / 3» as «1/3», «0,25» as «1/4»,
    /// «0.3333» as «3333/10000»), the only notation the form, the print and the calculation show. A
    /// value that does not parse stays as typed, and the validation reports the field's error.
    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = DeductionOrderHeader::F.share;
        // A blank share leaves nothing to store, and one that is not a fraction is reported by the
        // validation. The typed `write` is not used, because it keeps a stored JSON that reads as
        // the same value («1 / 3», «0,25»).
        // saturate(input): the fill runs before the validation: a damaged share stays as typed and
        // is reported as the error of its field by the save validation (1001, with the other
        // fields)
        if let Ok(Some(share)) = doc.header.read(f) {
            doc.header
                .insert(f.name().to_string(), json!(share.to_string()));
        }
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The monthly payroll applies the order in every month it is active in.
        Ok(MovementSet::new())
    }
}

/// The kinds deducted by the employer's order for the employee's debt (ст. 127 ч. 2 п. 1 КЗпП): the
/// order is due no later than a month after the overpaid sum was paid or after the term for
/// returning the advance ended ([`DeductionKind::by_order`]).
pub const ORDER_KINDS: &[&str] = &[
    DeductionKind::Art127.code(),
    DeductionKind::OverpaidWages.code(),
];

/// The kind for damage to the employer recovered by its order (ст. 136 КЗпП): it has the fields for
/// the date of the damage, the notice and the liability.
pub const DAMAGE_KINDS: &[&str] = &[DeductionKind::Damage136.code()];

/// The value of a norm measured in days on a date; `None` if it is not set on that date (before its
/// first version).
fn days_on(
    ctx: &dyn engine::BoundedReads,
    key: engine::norms::keys::Norm<kernel::Days>,
    date: NaiveDate,
) -> Result<Option<i64>> {
    Ok(key.version(ctx, date)?.map(|(v, _)| v.get()))
}

/// `date` plus `n` calendar days.
fn plus_days(date: NaiveDate, n: i64) -> Result<NaiveDate> {
    date.checked_add_signed(chrono::Duration::days(n))
        .ok_or_else(|| Error::internal(format!("дата {date} + {n} днів поза календарем")))
}

/// The first day a damage recovery order (ст. 136 КЗпП) may be executed: the day of the notice plus
/// the days of the norm `payroll.damage_notice_days` in force on that day (ч. 2 ст. 136: «звернено
/// до виконання не раніше семи днів з дня повідомлення про це працівникові»). `None` if no notice
/// is entered or the norm is not set.
pub fn damage_executable_from(
    ctx: &dyn engine::BoundedReads,
    notified: NaiveDate,
) -> Result<Option<NaiveDate>> {
    days_on(ctx, norms::DAMAGE_NOTICE_DAYS, notified)?
        .map(|n| plus_days(notified, n))
        .transpose()
}

/// ч. 2 ст. 136 КЗпП: «Розпорядження роботодавця … має бути зроблено не пізніше двох тижнів з дня
/// виявлення заподіяної працівником шкоди і звернено до виконання не раніше семи днів з дня
/// повідомлення про це працівникові» (the norms `payroll.damage_order_term_days`,
/// `payroll.damage_notice_days`). The order date is «Дата документа-підстави», otherwise the
/// document date, as for ст. 127. Warnings: after the term the damage is recovered only through the
/// court (ч. 3 ст. 136; п. 2 постанови Пленуму ВСУ № 14 від 29.12.1992, судова практика) or with
/// the employee's consent (voluntary coverage; the article is (unverified)). Without the day of the
/// notice the payroll does not know when the order may be executed.
fn damage_term_warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = DeductionOrderHeader::F;
    if doc.header.read(f.kind)? != Some(DeductionKind::Damage136) {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    if let Some(found) = doc.header.read(f.damage_found_on)?
        && let Some(n) = days_on(ctx, norms::DAMAGE_ORDER_TERM_DAYS, found)?
    {
        let (field, ordered) = match doc.header.read(f.basis_date)? {
            Some(d) => (f.basis_date.name(), d),
            None => ("date", doc.date),
        };
        let deadline = plus_days(found, n)?;
        if ordered > deadline {
            out.push(Notice::on(N::DeductionDamageOrderLate, FieldError::new(
                field,
                format!(
                    "Розпорядження від {} — пізніше {}: розпорядження про покриття шкоди робиться не пізніше двох тижнів з дня виявлення ({}, ч. 2 ст. 136 КЗпП)",
                    kernel::format_date_ua(ordered),
                    kernel::format_date_ua(deadline),
                    kernel::format_date_ua(found),
                ),
            )));
            // Says what follows when the order is out of time (п. 2 постанови Пленуму ВСУ № 14 від
            // 29.12.1992, судова практика, допоміжне джерело).
            out.push(Notice::on(N::DeductionDamageOrderLate, FieldError::new(
                f.damage_found_on.name(),
                "Строк розпорядження минув: шкоду стягують лише через суд (ч. 3 ст. 136 КЗпП) або за згодою працівника, який покриває її добровільно",
            )));
        }
    }
    if doc.header.read(f.notified_on)?.is_none() {
        out.push(Notice::on(N::DeductionDamageNoticeDateMissing, FieldError::new(
            f.notified_on.name(),
            "Вкажіть дату повідомлення працівника: розпорядження про покриття шкоди звертається до виконання не раніше семи днів з дня повідомлення (ч. 2 ст. 136 КЗпП); без неї відомість утримує з дати «Утримувати з»",
        )));
    }
    Ok(out)
}

/// ч. 1 ст. 136, ст. 132, 134 КЗпП: an employer's order recovers damage only within the employee's
/// average monthly earnings. Under limited liability the employee answers for no more than that
/// (the rest is not recovered at all); under full liability a larger damage is recovered only
/// through the court (ч. 3 ст. 136; п. 2 постанови Пленуму ВСУ № 14: the order cannot be split).
/// The average monthly earnings follow Порядок № 100, п. 8 абз. 3–4: the daily average of the two
/// months before the month the damage was found × the average number of working days in those
/// months (the same amount as the severance pay on dismissal).
fn damage_limit_error(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    employee: &Id,
    found: NaiveDate,
    liability: Liability,
    debt: Amount,
) -> Result<Option<String>> {
    let monthly =
        crate::payroll::documents::average_payment::average_monthly_on(ctx, doc, employee, found)?;
    if debt <= monthly {
        return Ok(None);
    }
    Ok(Some(match liability {
        Liability::Full => format!(
            "Шкода {} перевищує середній місячний заробіток працівника {}: розпорядженням роботодавця її не утримують, покриття — лише позовом до суду (ч. 1, 3 ст. 136 КЗпП)",
            engine::format::money(debt),
            engine::format::money(monthly),
        ),
        Liability::Limited => format!(
            "За обмеженої матеріальної відповідальності працівник відшкодовує не більше середнього місячного заробітку — {} (ст. 132 КЗпП); зменште суму",
            engine::format::money(monthly),
        ),
    }))
}

/// ч. 5 ст. 183 СК (`payroll.alimony_court_order_max_share`): a court order (судовий наказ) sets
/// alimony of no more than half of the earnings; only a court decision sets a larger share (ч. 1
/// ст. 183: «визначається судом», без межі). Warns on a share above that of the norm in force on
/// the document date. The field's limit is the alimony deduction limit (ч. 3 ст. 70 Закону
/// № 1404-VIII, the invariants). Before the law that set it, the norm is not in force, so there is
/// no warning.
fn court_order_share_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<Notice>> {
    let f = DeductionOrderHeader::F;
    let (kind, method) = (doc.header.read(f.kind)?, doc.header.read(f.method)?);
    if !kind.is_some_and(DeductionKind::is_alimony) || method != Some(DeductionMethod::Share) {
        return Ok(Vec::new());
    }
    let Some(share) = doc.header.read(f.share)? else {
        return Ok(Vec::new());
    };
    let Some(max) = norms::ALIMONY_COURT_ORDER_MAX_SHARE.on(ctx, doc.date)? else {
        return Ok(Vec::new());
    };
    if share.cmp_share(max).is_le() {
        return Ok(Vec::new());
    }
    Ok(vec![Notice::on(
        N::DeductionAlimonyCourtOrderShare,
        FieldError::new(
            f.share.name(),
            format!(
                "Частка {} більша за {}: за судовим наказом аліменти стягують не більше цієї частки заробітку (ч. 5 ст. 183 СК); більшу частку встановлює лише рішення суду — перевірте виконавчий документ",
                share_text(share),
                limit_text(max)
            ),
        ),
    )])
}

/// ч. 1, 3 ст. 70 Закону № 1404-VIII, ч. 3 ст. 128 КЗпП: warns about an alimony share or percent
/// above the alimony deduction limit on the document date (`payroll.deduction_limit_alimony`). It
/// is only a warning, because the document is the court's and the program withholds within the
/// limit (the accepted method).
fn alimony_limit_warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = DeductionOrderHeader::F;
    let (kind, method) = (doc.header.read(f.kind)?, doc.header.read(f.method)?);
    if !kind.is_some_and(DeductionKind::is_alimony) {
        return Ok(Vec::new());
    }
    let limit = alimony_limit(ctx, doc.date)?;
    let (field, asked) = match method {
        Some(DeductionMethod::Share) => match doc.header.read(f.share)? {
            // A fraction against the limit exactly (`num × 10^scale` against `limit × den`).
            Some(s) if s.cmp_share(limit).is_le() => return Ok(Vec::new()),
            Some(s) => (
                f.share.name(),
                format!(
                    "{} ({})",
                    share_text(s),
                    Share::new(s.value()).map_or_else(|_| String::new(), Share::format_ua)
                ),
            ),
            None => return Ok(Vec::new()),
        },
        Some(DeductionMethod::Percent) => match doc.header.read(f.percent)? {
            Some(p) if kernel::Percent::new(p.decimal()) <= limit.as_percent() => {
                return Ok(Vec::new());
            }
            Some(p) => (
                f.percent.name(),
                kernel::Percent::new(p.decimal()).format_ua(),
            ),
            None => return Ok(Vec::new()),
        },
        Some(DeductionMethod::Fixed | DeductionMethod::Total) | None => return Ok(Vec::new()),
    };
    let limit = limit.as_percent();
    Ok(vec![Notice::on(
        N::DeductionAlimonyOverLimit,
        FieldError::new(
            field,
            format!(
                "Частка {} перевищує межу утримань. У разі стягнення аліментів на неповнолітніх дітей із заробітної плати, що залишається після утримання податків, зборів та єдиного внеску, можна утримати не більше {} (ч. 1, 3 ст. 70 Закону України «Про виконавче провадження», ч. 3 ст. 128 КЗпП). Документ записано; програма утримуватиме в межах {}",
                asked,
                limit.format_ua(),
                limit.format_ua()
            ),
        ),
    )])
}

/// A share as shown to the accountant: a simple fraction as is (`1/3`, `3/5`), and an entered
/// decimal together with its decimal form (`3333/10000 (0,3333)`).
fn share_text(f: Fraction) -> String {
    if f.den() > 12 && f.is_finite_decimal() {
        format!(
            "{f} ({})",
            f.value().normalize().to_string().replace('.', ",")
        )
    } else {
        f.to_string()
    }
}

/// A limit or a maximum share of a norm (a decimal share) as a fraction: `1/2`, `7/10`.
fn limit_text(s: Share) -> String {
    Fraction::of_share(s).map_or_else(|| s.format_ua(), share_text)
}

/// Warns about a share entered as a decimal a few thousandths off a simple fraction with no finite
/// decimal (0,3333, 0,33 for 1/3; 0,17 for 1/6): the court sets the share as a common fraction
/// (ст. 183 СК), and the rounded decimal withholds less or more every month. It does not block: the
/// court may set another share. The program withholds the share as entered and never replaces it
/// silently (the closed months stay as withheld).
fn share_approximation_warnings(doc: &Document) -> Result<Vec<Notice>> {
    let f = DeductionOrderHeader::F;
    if doc.header.read(f.method)? != Some(DeductionMethod::Share) {
        return Ok(Vec::new());
    }
    let Some(share) = doc.header.read(f.share)? else {
        return Ok(Vec::new());
    };
    let Some(simple) = share.approximates() else {
        return Ok(Vec::new());
    };
    let dir = if share < simple {
        "менше"
    } else {
        "більше"
    };
    Ok(vec![Notice::on(
        N::DeductionShareApproximation,
        FieldError::new(
            f.share.name(),
            format!(
                "Частка {} — наближення {simple}: суд визначає частку звичайним дробом (ст. 183 СК), а десяткове наближення щомісяця утримує {dir}, ніж {simple} заробітку. Якщо в рішенні суду {simple} — введіть «{simple}»; програма рахує частку так, як її введено",
                share_text(share)
            ),
        ),
    )])
}

/// The limit of the deductions for alimony on `date` (ч. 3 ст. 70 Закону № 1404-VIII, ч. 3 ст. 128
/// КЗпП). An order may not set a share (the field «Частка») or a percent above it. The exception is
/// alimony: such an order is accepted with a warning, and the deduction stays within the limit.
fn alimony_limit(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<Share> {
    norms::DEDUCTION_LIMIT_ALIMONY.on(ctx, date)
}

/// ст. 127 ч. 2 п. 1 КЗпП: «роботодавець вправі видати наказ (розпорядження) про відрахування не
/// пізніше одного місяця з дня закінчення строку, встановленого для повернення авансу, погашення
/// заборгованості або з дня виплати неправильно обчисленої суми». The order date is «Дата
/// документа-підстави», otherwise the document date. A later order gets a warning: after that term
/// the debt is recovered only with the employee's consent or through the court (ст. 136 КЗпП).
fn order_term_warnings(doc: &Document) -> Result<Vec<Notice>> {
    let f = DeductionOrderHeader::F;
    let kind = doc.header.read(f.kind)?;
    if !kind.is_some_and(DeductionKind::by_order) {
        return Ok(Vec::new());
    }
    let Some(from) = doc.header.read(f.debt_date)? else {
        if kind == Some(DeductionKind::OverpaidWages) {
            return Ok(vec![Notice::on(
                N::DeductionOverpaidDateMissing,
                FieldError::new(
                    f.debt_date.name(),
                    "Вкажіть дату виплати зайвої суми: наказ про відрахування видається не пізніше одного місяця від неї (ст. 127 КЗпП)",
                ),
            )]);
        }
        return Ok(Vec::new());
    };
    let (field, ordered) = match doc.header.read(f.basis_date)? {
        Some(d) => (f.basis_date.name(), d),
        None => ("date", doc.date),
    };
    let deadline = from
        .checked_add_months(chrono::Months::new(1))
        // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
        // cannot fail; the fallback is never taken
        .unwrap_or(from);
    if ordered <= deadline {
        return Ok(Vec::new());
    }
    Ok(vec![Notice::on(
        N::DeductionOrderLate,
        FieldError::new(
            field,
            format!(
                "Наказ від {} — пізніше {}: наказ роботодавця про відрахування видається не пізніше одного місяця від {} (ст. 127 КЗпП). Після цього строку борг утримують лише за згодою працівника або через суд",
                kernel::format_date_ua(ordered),
                kernel::format_date_ua(deadline),
                kernel::format_date_ua(from),
            ),
        ),
    )])
}

/// Invariants of the deduction order (`engine::typed::DocInvariants`): the employee of the
/// organization, the term, the recipient, the amount for the method, the total of a debt, the
/// minimum of alimony. The order is read as a draft: a malformed kind, method or share reads as
/// blank (the share then fails its own check), while a malformed value of another field is reported
/// as that field's error and stops the order's own checks.
impl DocInvariants for DeductionOrder {
    type Reading = DocDraft<DeductionOrder>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (f, h) = (DeductionOrderHeader::F, &doc.header);
        doc.strict_fields(
            &[
                f.employee.erased(),
                f.start_date.erased(),
                f.end_date.erased(),
                f.recipient.erased(),
                f.amount.erased(),
                f.debt_total.erased(),
                f.percent.erased(),
                f.min_guaranteed.erased(),
                f.damage_found_on.erased(),
                f.notified_on.erased(),
            ],
            &[],
        )?;
        let (kind, method) = (h.kind, h.method);
        if let Some(emp) = h.employee
            && let Some(item) = ctx.catalog_item_opt(&emp.id())?
            && item.org != Some(doc.doc.org)
        {
            errors.push(f.employee.error(format!(
                "Працівник «{}» належить іншій організації",
                item.name
            )));
        }
        if let (Some(from), Some(to)) = (h.start_date, h.end_date)
            && to < from
        {
            errors.push(f.end_date.error("Дата закінчення раніша за дату початку"));
        }
        // 372 is the accountable employee, and 661 is the employee's own debt on the wages.
        let own_account = kind.is_some_and(|k| {
            [
                engine::acc::ACCOUNTABLE_PERSONS.code(),
                engine::acc::WAGES.code(),
            ]
            .contains(&k.account().code())
        });
        if !own_account && h.recipient.is_none() {
            errors.push(f.recipient.error(if kind == Some(DeductionKind::Loan) {
                "Для погашення позики вкажіть контрагента-позичальника (працівника) — рахунок 377"
            } else {
                "Вкажіть одержувача утримання — аналітика рахунку 685"
            }));
        }
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        let amount = h.amount.unwrap_or_default();
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        let debt_total = h.debt_total.unwrap_or_default();
        // The value may not exceed the alimony deduction limit in force on the document date (ч. 3
        // ст. 70 Закону № 1404-VIII, ч. 3 ст. 128 КЗпП); a share above that of a court order (ч. 5
        // ст. 183 СК) gets a warning from the check.
        let limit = || alimony_limit(ctx, doc.doc.date);
        // Alimony above the limit is accepted with a warning and withheld within the limit
        // ([`alimony_limit_warnings`]).
        let alimony = kind.is_some_and(DeductionKind::is_alimony);
        match method {
            Some(DeductionMethod::Share) => match h.share {
                // A `Fraction` is above zero by its type.
                Some(s) if alimony || s.cmp_share(limit()?).is_le() => {}
                _ => errors.push(f.share.error(format!(
                    "Частка має бути більшою за 0 і не більшою за {} (ч. 3 ст. 70 Закону № 1404-VIII; частку визначає суд, ч. 1 ст. 183 СК)",
                    limit_text(limit()?)
                ))),
            },
            Some(DeductionMethod::Percent) if kind != Some(DeductionKind::UnionDues) => {
                let max = limit()?.value() * dec!(100);
                match h.percent {
                    Some(p) if p > Exact::new(Decimal::ZERO) && (alimony || p <= Exact::new(max)) => {}
                    _ => errors.push(f.percent.error(format!(
                        "Відсоток утримання — більший за 0 і не більший за {}",
                        max.normalize()
                    ))),
                }
            }
            Some(DeductionMethod::Fixed) if !amount.is_positive() => {
                errors.push(f.amount.error("Вкажіть суму утримання на місяць"))
            }
            Some(DeductionMethod::Total) if !debt_total.is_positive() => {
                errors.push(f.debt_total.error("Вкажіть загальну суму боргу"))
            }
            Some(DeductionMethod::Percent | DeductionMethod::Fixed | DeductionMethod::Total)
            | None => {}
        }
        if let (Some(k), Some(m)) = (kind, method)
            && k.is_debt(m)
            && !debt_total.is_positive()
        {
            errors.push(
                f.debt_total.error(
                    "Для заборгованості, позики чи відшкодування вкажіть загальну суму боргу",
                ),
            );
        }
        // Checks a damage recovery order (ст. 136 КЗпП): the day the damage was found, the
        // liability and the limit of the average monthly earnings on that day.
        if kind == Some(DeductionKind::Damage136) {
            if h.damage_found_on.is_none() {
                errors.push(f.damage_found_on.error(
                    "Вкажіть дату виявлення шкоди: від неї рахують строк розпорядження і середній місячний заробіток (ст. 136 КЗпП)",
                ));
            }
            if h.liability.is_none() {
                errors.push(f.liability.error(
                    "Вкажіть вид матеріальної відповідальності працівника: обмежена (ст. 132–133 КЗпП) чи повна (ст. 134 КЗпП)",
                ));
            }
            if let (Some(emp), Some(found), Some(liability)) =
                (h.employee, h.damage_found_on, h.liability)
                && debt_total.is_positive()
                && let Some(text) =
                    damage_limit_error(ctx, &doc.doc, &emp.id(), found, liability, debt_total)?
            {
                errors.push(f.debt_total.error(text));
            }
        }
        let min_guaranteed = h.min_guaranteed.is_some_and(|b| b);
        if min_guaranteed && doc.tables.children.is_empty() {
            errors.push(FieldError::new(
                CHILDREN.name(),
                "Для мінімального гарантованого розміру аліментів додайте дати народження дітей",
            ));
        }
        if min_guaranteed && !kind.is_some_and(DeductionKind::is_alimony) {
            errors.push(
                f.min_guaranteed
                    .error("Мінімальний гарантований розмір застосовується лише до аліментів"),
            );
        }
        // The arrears the executor calculated belong to the current alimony: the debt of another
        // deduction is its «Загальна сума боргу».
        let current_alimony =
            matches!((kind, method), (Some(k), Some(m)) if k.is_alimony() && !k.is_debt(m));
        if !doc.tables.executor_debts.is_empty() && !current_alimony {
            errors.push(FieldError::new(
                EXECUTOR_DEBTS.name(),
                "Розрахунок виконавця вносять лише для поточних аліментів (частка заробітку або тверда сума); борг за окремим документом — у полі «Загальна сума боргу»",
            ));
        }
        let mut dates = std::collections::BTreeSet::new();
        for (i, r) in doc.tables.executor_debts.iter().enumerate() {
            let f = ExecutorDebtLine::F;
            if r.debt_amount.is_some_and(|a| a.is_negative()) {
                errors.push(EXECUTOR_DEBTS.row_error(
                    i,
                    f.debt_amount,
                    "заборгованість не може бути від'ємною: переплати за розрахунком — 0,00",
                ));
            }
            if let Some(date) = r.as_of
                && !dates.insert(date)
            {
                errors.push(EXECUTOR_DEBTS.row_error(
                    i,
                    f.as_of,
                    "на цю дату розрахунок уже внесено",
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(DeductionOrderDoc)
        .place("payroll", 60)
        .print(print::deduction_order_form::DeductionOrderForm)
        .typed::<DeductionOrder>()
        .invariants();
}
