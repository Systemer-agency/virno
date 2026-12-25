//! Catalog `payroll.gph_contract` «Договір ЦПХ»: the civil-law contracts of the
//! contractors (employee records of the kind «Цивільно-правовий договір») and the gig contracts of
//! a Дія Сіті resident (Закон № 1667-IX).

use chrono::NaiveDate;
use engine::acc;
use engine::analytics::CostAddress;
use engine::core_catalogs::{CounterpartyData, CounterpartyKind};
use engine::kinds::{self, Counterparty, ExpenseItem};
use engine::meta::Condition;
use engine::meta::PartyRole;
use engine::prelude::*;
use engine::typed::{
    CardDraft, CatalogFields, CatalogInvariants, FieldEnum, FieldSet, Ref, TypedRow,
};

use crate::hr::{EMPLOYEE, EXPENSE_ACCOUNTS, EmployeeJob, EmploymentType};

pub const GPH_CONTRACT: &str = "payroll.gph_contract";

engine::catalog_kind!(
    /// «Договір ЦПД / гіг-контракт».
    pub GphContract = GPH_CONTRACT
);

/// Виконавець: the individual who performs the work (renders the services) under a civil-law
/// contract or a gig contract of a Дія Сіті resident, the party to the act and to the fee payment
/// (a role of the module).
pub const CONTRACTOR: PartyRole = PartyRole::new(
    "CONTRACTOR",
    "Виконавець",
    "ЦКУ, ст. 837 (договір підряду), ст. 901 (договір про надання послуг); Закон № 1667-IX, ст. 1 (гіг-контракт) (норму ще звіряємо)",
);

engine::typed_catalog!(GphContract => GphContractData);

/// The kind of a contract in the catalog `payroll.gph_contract`: a civil-law contract or a gig
/// contract of a Дія Сіті resident (Закон № 1667-IX; the articles on the gig contract are
/// unverified). The gig contract uses the same act `payroll.gph_act`.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GphContractKind {
    #[value(code = "GPH", label = "Цивільно-правовий договір (ЦПД)")]
    Gph,
    #[value(code = "GIG", label = "Гіг-контракт (резидент Дія Сіті)")]
    Gig,
}

/// Kinds of a contract of the catalog `payroll.gph_contract` ([`GphContractKind`]).
pub const GPH_CONTRACT_KINDS: &[(&str, &str)] = GphContractKind::OPTIONS;

/// A ground for terminating a gig contract under ч. 3 ст. 18 Закону № 1667-IX «Про стимулювання
/// розвитку цифрової економіки в Україні». The code is the paragraph number; Д5 графа 17 takes the
/// wording of the law with the paragraph (`d5::gig_termination_text`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GigTermination {
    #[value(code = "P1", label = "Угода сторін (п. 1 ч. 3 ст. 18)")]
    Agreement,
    #[value(
        code = "P2",
        label = "Закінчення строку дії гіг-контракту (п. 2 ч. 3 ст. 18)"
    )]
    TermExpired,
    #[value(
        code = "P3",
        label = "Одностороння відмова резидента Дія Сіті (п. 3 ч. 3 ст. 18)"
    )]
    ByResident,
    #[value(
        code = "P4",
        label = "Одностороння відмова гіг-спеціаліста (п. 4 ч. 3 ст. 18)"
    )]
    BySpecialist,
    #[value(
        code = "P5",
        label = "Втрата статусу резидента Дія Сіті (п. 5 ч. 3 ст. 18)"
    )]
    StatusLost,
    #[value(
        code = "P6",
        label = "Підстави, передбачені гіг-контрактом (п. 6 ч. 3 ст. 18)"
    )]
    ByContract,
}

/// Grounds of termination of a gig contract ([`GigTermination`]).
pub const GIG_TERMINATION_GROUNDS: &[(&str, &str)] = GigTermination::OPTIONS;

/// How a contract is paid.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GphPaymentOrder {
    #[value(code = "PER_ACT", label = "Після кожного акта")]
    PerAct,
    #[value(code = "MONTHLY", label = "Щомісяця")]
    Monthly,
}

/// The card of a contract (`gph_contract.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct GphContractData {
    #[field(
        label = "Вид договору",
        default_value(json!(GphContractKind::Gph.code())),
        hint = "Гіг-контракт укладає лише резидент Дія Сіті з гіг-спеціалістом (Закон № 1667-IX)"
    )]
    pub kind: Option<GphContractKind>,
    #[field(
        label = "Виконавець",
        summary,
        key,
        hint = "Запис працівника з видом зайнятості «Цивільно-правовий договір (ЦПХ)» або «Гіг-спеціаліст» для гіг-контракту",
        choice(
            ChoiceParam::context("$org", ChoiceContextKey::Org)
                .message("Виконавець «{value}» належить іншій організації")
        ),
        choice(
            ChoiceParam::values("employmentType", &["GPH"])
                .when(Condition::field_in(Self::F.kind.name(), &[GphContractKind::Gph.code(), ""]))
                .message("Для договору ЦПХ потрібен окремий запис «{value}» з видом зайнятості «Цивільно-правовий договір (ЦПХ)»")
        ),
        choice(
            ChoiceParam::values("employmentType", &["GIG"])
                .when(Condition::field_in(Self::F.kind.name(), &[GphContractKind::Gig.code()]))
                .message("Для гіг-контракту потрібен запис «{value}» з видом зайнятості «Гіг-спеціаліст»")
        )
    )]
    pub employee: Ref<kinds::Employee>,
    #[field(label = "Номер договору", summary)]
    pub number: String,
    #[field(label = "Дата договору", summary)]
    pub date: NaiveDate,
    #[field(label = "Предмет договору (роботи, послуги)", ctor = text)]
    pub subject: String,
    #[field(label = "Строк з")]
    pub from: NaiveDate,
    #[field(label = "Строк по")]
    pub to: NaiveDate,
    /// No default, because a contract being created is not terminated. A blank value means the
    /// ground of п. 2, the term expired (`d5::gig_termination_text`).
    #[field(
        label = "Підстава припинення гіг-контракту",
        visible_when(Condition::field_in(Self::F.kind, &[GphContractKind::Gig.code()])),
        hint = "Порожньо — закінчення строку (п. 2 ч. 3 ст. 18 Закону № 1667-IX). У Д5 (графа 17) — формулювання закону з посиланням на пункт; «Строк по» — дата припинення"
    )]
    pub gig_termination: Option<GigTermination>,
    /// The working days of the annual paid break of a gig specialist: the contract may give more
    /// than ч. 4 ст. 21 Закону № 1667-IX.
    #[field(
        label = "Щорічна перерва, робочих днів",
        visible_when(Condition::field_in(Self::F.kind, &[GphContractKind::Gig.code()])),
        hint = "Порожньо — за законом: 17 робочих днів (ч. 4 ст. 21 Закону № 1667-IX)"
    )]
    pub break_days: Option<kernel::WorkingDays>,
    /// The months of continuous work the right to the break comes after: the contract may set a
    /// shorter term (ч. 5 ст. 21).
    #[field(
        label = "Право на перерву через, міс.",
        visible_when(Condition::field_in(Self::F.kind, &[GphContractKind::Gig.code()])),
        hint = "Порожньо — за законом: після шести місяців безперервної роботи (ч. 5 ст. 21 Закону № 1667-IX); 0 — одразу"
    )]
    pub break_after_months: Option<i64>,
    #[field(
        label = "Ціна договору (тверда сума)",
        hint = "Порожньо — оплата за актами за тарифом"
    )]
    pub price: Option<Amount>,
    #[field(
        label = "Порядок оплати",
        default_value(json!(GphPaymentOrder::PerAct.code()))
    )]
    pub payment_order: Option<GphPaymentOrder>,
    /// «Адреса витрат» of the fee: the account (a leaf of 23, 24, 91, 92, 93; 92 by default), the
    /// item of expenses (if blank, «Винагорода за договорами ЦПХ») and the types of R of the
    /// organization. The division is the one on the contractor's record on the date of the act.
    /// There is no cost object: the fee of a gig specialist reaches the cost objects only through
    /// the allocation.
    #[field(
        label = "Рахунок витрат",
        default_value(engine::meta::address_default(acc::ADMINISTRATIVE_EXPENSES.code())),
        meta = fee_address
    )]
    pub expense: Option<CostAddress>,
    #[field(
        label = "Контрагент (для рахунку 685)",
        choice(ChoiceParam::values("kind", &["FOP"]).negate().message(
            "Виконавець — фізична особа — підприємець: його дохід не оформлюється договором ЦПХ (ознака 157, без утримань); оформіть надходження послуг від постачальника",
        ))
    )]
    pub counterparty: Option<Ref<Counterparty>>,
}

/// The cost address of a contract's fee ([`GphContractData::expense`]): the account of the fee and
/// the item of expenses, with no cost object.
fn fee_address(f: engine::meta::FieldMeta) -> engine::meta::FieldMeta {
    const MESSAGE: &str = "Рахунок витрат «{value}» не підходить: оберіть 23, 91, 92 або 93 (рахунок без субрахунків)";
    let f = f
        .address_account(|a| {
            a.hint("23, 91, 92 або 93")
                .choice(ChoiceParam::values("$account", EXPENSE_ACCOUNTS).message(MESSAGE))
                .choice(ChoiceParam::value("$leaf", json!(true)).message(MESSAGE))
        })
        .address_part::<ExpenseItem>("Стаття витрат", |p| {
            p.hint("Порожньо — «Винагорода за договорами ЦПХ»")
        })
        .no_cost_object();
    crate::hr::wage_hidden_parts(f)
}

/// Text of the error for a gig contract of an organization without the status (1001).
pub const GIG_NEEDS_RESIDENT: &str = "Гіг-контракт укладає лише резидент Дія Сіті";

/// Catalog `payroll.gph_contract`.
pub struct GphContractCatalog;

impl CatalogType for GphContractCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = <GphContractData as FieldSet>::F;
        CatalogTypeMeta::of(
            GPH_CONTRACT,
            "Договір ЦПД / гіг-контракт",
            "Договори ЦПД і гіг-контракти",
        )
        .search_by(&["code", "name", "number"])
        // Without this, eight or more contracts a month would have to be named by hand.
        .name_optional("Не заповнено — складеться з виду, номера й дати договору")
        .org_scoped()
        .data_of::<GphContractData>()
        // groups; the kind, the contractor, the number, the date and the subject are the contract
        // itself
        .facet(
            "Строки",
            &[
                f.from.name(),
                f.to.name(),
                f.break_days.name(),
                f.break_after_months.name(),
            ],
        )
        // The termination ground is not filled in when a contract is created.
        .facet("Припинення", &[f.gig_termination.name()])
        .facet("Розрахунки", &[f.price.name(), f.payment_order.name()])
        .facet("Облік", &[f.expense.name(), f.counterparty.name()])
    }

    /// A new contract is a civil-law contract by default (`default_value` of «Вид договору»).
    /// A blank name is composed of the kind, the number and the date:
    /// «Гіг-контракт № 12 від 01.11.2026», «Договір ЦПД № 3 від 01.11.2026».
    fn fill(&self, _r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        if item.is_group {
            return Ok(());
        }
        if item.name.trim().is_empty() {
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            let card = item.data_draft::<GphContractData>().value;
            item.name = gph_contract_name(card.kind, card.number.as_deref(), card.date);
        }
        Ok(())
    }
}

/// The name for a contract the accountant left unnamed: the kind, the number and the date, as the
/// contract itself is titled. Without a number it is the kind and the date; without both it is
/// empty, and then the save asks for the name.
pub fn gph_contract_name(
    kind: Option<GphContractKind>,
    number: Option<&str>,
    date: Option<NaiveDate>,
) -> String {
    let number = match number {
        Some(n) => n.trim(),
        None => "",
    };
    if number.is_empty() && date.is_none() {
        return String::new();
    }
    let mut name = match kind {
        Some(GphContractKind::Gig) => "Гіг-контракт".to_string(),
        _ => "Договір ЦПД".to_string(),
    };
    if !number.is_empty() {
        name.push_str(&format!(" № {number}"));
    }
    if let Some(d) = date {
        name.push_str(&format!(" від {}", kernel::format_date_ua(d)));
    }
    name
}

/// The invariants of a contract (`engine::typed::CatalogInvariants`): a gig contract belongs to an
/// organization that is a Дія Сіті resident on the contract date; the contractor is a record of the
/// organization with the employment kind of the contract; the term does not end before it starts;
/// the price is positive; the expense account is 23, 91, 92 or 93 (a leaf); and the counterparty is
/// not a ФОП. The card is read as a draft, so a malformed value reads as blank.
impl CatalogInvariants for GphContract {
    type Reading = CardDraft<GphContract>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (item, d) = (&card.item, &card.data);
        if item.is_group {
            return Ok(());
        }
        let f = <GphContractData as FieldSet>::F;
        let path = |field: &str| format!("data.{field}");
        let gig = d.kind == Some(GphContractKind::Gig);
        // A gig contract may be concluded only by a Дія Сіті resident on the date of the contract
        // (Закон № 1667-IX; the article is unverified).
        if gig
            && let (Some(org), Some(date)) = (item.org, d.date)
            && !ctx.tax_regime(&org, date)?.is_resident()
        {
            errors.push(FieldError::new(path(f.kind.name()), GIG_NEEDS_RESIDENT));
        }
        if let Some(emp) = d.employee {
            let employee = path(f.employee.name());
            match ctx.catalog_item_opt(&emp.id())? {
                Some(e) if e.catalog_type == EMPLOYEE => {
                    if e.org != item.org {
                        errors.push(FieldError::new(
                            &employee,
                            format!("Виконавець «{}» належить іншій організації", e.name),
                        ));
                    }
                    // A blank employment kind means the main place of work.
                    let employment_type = e.data.read(EmployeeJob::F.employment_type)?;
                    let employment = |kind: EmploymentType| employment_type == Some(kind);
                    if gig && !employment(EmploymentType::Gig) {
                        errors.push(FieldError::new(
                            &employee,
                            format!(
                                "Для гіг-контракту потрібен запис «{}» з видом зайнятості «Гіг-спеціаліст»",
                                e.name
                            ),
                        ));
                    } else if !gig && !employment(EmploymentType::Gph) {
                        errors.push(FieldError::new(
                            &employee,
                            format!(
                                "Для договору ЦПХ потрібен окремий запис «{}» з видом зайнятості «Цивільно-правовий договір (ЦПХ)»",
                                e.name
                            ),
                        ));
                    }
                }
                _ => errors.push(FieldError::new(&employee, "Виконавця не знайдено")),
            }
        }
        if let (Some(from), Some(to)) = (d.from, d.to)
            && to < from
        {
            errors.push(FieldError::new(
                path(f.to.name()),
                "Строк договору закінчується раніше, ніж починається",
            ));
        }
        // ч. 4 ст. 21 Закону № 1667-IX: the contract may only give a longer break
        if let Some(days) = d.break_days
            && let Some(date) = d.date
            && let Some(min) = crate::payroll::model::norms::GIG_BREAK_DAYS.on(ctx, date)?
            && days.get() < i64::from(min)
        {
            errors.push(FieldError::new(
                path(f.break_days.name()),
                format!("Щорічна перерва гіг-спеціаліста — не менше {min} робочих днів (ч. 4 ст. 21 Закону № 1667-IX)"),
            ));
        }
        if let Some(months) = d.break_after_months
            && months < 0
        {
            errors.push(FieldError::new(
                path(f.break_after_months.name()),
                "Кількість місяців не може бути від'ємною; 0 — право на перерву одразу",
            ));
        }
        if let Some(p) = d.price
            && !p.is_positive()
        {
            errors.push(FieldError::new(
                path(f.price.name()),
                "Ціна договору має бути більшою за нуль",
            ));
        }
        // An individual entrepreneur is not a civil-law contractor (income code 157).
        if let Some(cp) = d.counterparty
            && let Some(c) = ctx.catalog_item_opt(&cp.id())?
            && c.data.read(<CounterpartyData as FieldSet>::F.kind)? == Some(CounterpartyKind::Fop)
        {
            errors.push(FieldError::new(
                path(f.counterparty.name()),
                "Виконавець — фізична особа — підприємець: його дохід не оформлюється договором ЦПХ (ознака 157, без утримань); оформіть надходження послуг від постачальника",
            ));
        }
        Ok(())
    }
}

/// Registers the catalog.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.catalog(GphContractCatalog)
        .place("payroll", 30)
        .typed::<GphContract>()
        .invariants();
}
