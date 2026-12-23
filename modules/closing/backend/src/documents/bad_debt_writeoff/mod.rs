//! «Списання безнадійної дебіторської заборгованості» (`closing.bad_debt_writeoff`): the act by
//! which the enterprise writes off, debtor by debtor, a receivable that it no longer expects to
//! collect.
//!
//! * The source of a row is the reserve for doubtful debts, Дт 38 Кт 34/36/37 (НП(С)БО 10 п. 11:
//!   «визнана безнадійною дебіторська заборгованість списується з балансу з одночасним зменшенням
//!   величини резерву сумнівних боргів»; Інструкція № 291, рахунок 38), or the expenses, Дт 944 Кт
//!   34/36/37 (НП(С)БО 10 п. 11 абз. 2: «у разі недостатності суми нарахованого резерву …
//!   безнадійна дебіторська заборгованість списується з активів на інші операційні витрати»).
//! * The criterion of a row: which of the criteria of a bad debt of пп. 14.1.11 ПКУ the debt meets,
//!   or none. It decides the tax differences of the profit tax (пп. 139.2.1 абз. 3, 139.2.2, rows
//!   РІ 2.1.3 and 2.2.3, [`crate::closing::profit_tax::bad_debt_differences`]). From 01.01.2017
//!   (Закон № 1797-VIII), a written-off debt that meets пп. 14.1.11 decreases the result, also when
//!   written off at the expense of the reserve, and every write-off above the reserve increases it.
//!   Before that (ред. Закону № 71-VIII), only a write-off above the reserve of a debt that does
//!   not meet пп. 14.1.11 increased it, and nothing decreased it. This is the dated variant
//!   [`crate::model::norms::DOUBTFUL_DEBT_DIFFERENCES`].
//! * The print form is «Акт списання безнадійної дебіторської заборгованості» (ст. 9 Закону
//!   № 996-XIV).

pub mod print {
    pub mod bad_debt_writeoff_act;
}

use crate::rules::notices::ClosingDocNotice;
use engine::acc;
use engine::core_catalogs::{ContractData, CounterpartyData, CounterpartyKind, SALE_CONTRACTS};
use engine::document::Phase;
use engine::kinds::{Contract, Counterparty, ExpenseItem};
use engine::notice::Notice;
use engine::prelude::*;
use engine::register_side::{RegisterAccounts, register_movement};
use engine::typed::{
    Account, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldEnum, Kind, Ref,
    TypedRow,
};

use crate::closing::doubtful_debts_reserve::EXPENSE_ITEM;
use crate::domain::format::money;
use crate::domain::receivables::ReserveArticle;
use crate::model::MODULE;

engine::document_kind!(
    /// «Списання безнадійної дебіторської заборгованості».
    pub BadDebtWriteoff = "closing.bad_debt_writeoff"
);
engine::typed_document!(
    BadDebtWriteoff => header = WriteoffHeader, tables = WriteoffTables, totals = WriteoffTotals
);

/// Document type code.
pub const BAD_DEBT_WRITEOFF: &str = BadDebtWriteoff::CODE;
const DEBTS_LABEL: &str = "Дебітори";

/// The header of the act: its basis.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WriteoffHeader {
    #[field(
        label = "Підстава",
        hint = "Документи, що підтверджують безнадійність: рішення суду, витяг з ЄДР про припинення боржника, акт інвентаризації і претензія з датою (строк позовної давності), рішення керівника"
    )]
    pub basis: Option<String>,
}

/// Where the written-off debt goes: the reserve or the expenses.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WriteoffSource {
    #[value(
        code = "RESERVE",
        label = "За рахунок резерву сумнівних боргів (Дт 38)"
    )]
    Reserve,
    #[value(code = "EXPENSE", label = "На витрати, понад резерв (Дт 944)")]
    Expense,
}

/// The sign of a bad debt of пп. 14.1.11 ПКУ the debt meets (the letters of the subparagraph; «г»
/// was struck out by Закон № 2245-VIII), or none.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BadDebtSign {
    #[value(code = "A", label = "а) минув строк позовної давності")]
    A,
    #[value(
        code = "B",
        label = "б) прострочена заборгованість померлої фізичної особи без спадкового майна"
    )]
    B,
    #[value(
        code = "V",
        label = "в) прострочена заборгованість особи, визнаної безвісно відсутньою чи оголошеної померлою"
    )]
    V,
    #[value(
        code = "G",
        label = "ґ) прострочена понад 180 днів заборгованість у межах мінімального розміру вимог"
    )]
    G,
    #[value(
        code = "D",
        label = "д) корпоративні права чи неборгові цінні папери емітента-банкрута або припиненого"
    )]
    D,
    #[value(code = "E", label = "е) залишок призового фонду лотереї")]
    E,
    #[value(
        code = "IE",
        label = "є) не погашено через недостатність майна боржника після примусового стягнення"
    )]
    Ie,
    #[value(
        code = "ZH",
        label = "ж) стягнення неможливе через обставини непереборної сили"
    )]
    Zh,
    #[value(
        code = "Z",
        label = "з) боржника визнано банкрутом або припинено як юридичну особу"
    )]
    Z,
    #[value(code = "Y", label = "и) інша ознака за пп. «и» пп. 14.1.11 ПКУ")]
    Y,
    #[value(code = "I", label = "і) інша ознака за пп. «і» пп. 14.1.11 ПКУ")]
    I,
    #[value(code = "NONE", label = "Не відповідає ознакам пп. 14.1.11 ПКУ")]
    None,
}

impl BadDebtSign {
    /// The debt meets пп. 14.1.11 ПКУ.
    pub fn is_bad(self) -> bool {
        match self {
            BadDebtSign::None => false,
            BadDebtSign::A
            | BadDebtSign::B
            | BadDebtSign::V
            | BadDebtSign::G
            | BadDebtSign::D
            | BadDebtSign::E
            | BadDebtSign::Ie
            | BadDebtSign::Zh
            | BadDebtSign::Z
            | BadDebtSign::Y
            | BadDebtSign::I => true,
        }
    }
}

/// A row of «Дебітори»: the receivable of a debtor (and contract), the amount written off, where it
/// goes and the criterion of пп. 14.1.11.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WriteoffRow {
    #[field(
        label = "Рахунок",
        default_value(json!(acc::DOMESTIC_CUSTOMERS.code())),
        hint = "Рахунок дебіторської заборгованості: 341, 361, 362, 363, 371, 373–377",
        meta = crate::documents::doubtful_debt_assessment::receivable_account
    )]
    pub account: Account,
    #[field(
        label = "Дебітор",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = crate::model::roles::DEBTOR, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(label = "Договір", meta = debt_contract)]
    pub contract: Option<Ref<Contract>>,
    #[field(
        label = "Заборгованість на дату списання",
        read_only,
        hint = "Дебетове сальдо рахунку за дебітором (і договором) на початок дня списання"
    )]
    pub debt_balance: Option<Amount>,
    #[field(label = "Сума", hint = "Сума списання")]
    pub amount: Amount,
    #[field(
        label = "Джерело списання",
        default_value(json!(WriteoffSource::Reserve.code())),
        hint = "За рахунок резерву — Дт 38; на витрати (резерву бракує або його не створювали) — Дт 944 (НП(С)БО 10 п. 11)"
    )]
    pub writeoff_source: WriteoffSource,
    #[field(
        label = "Ознака безнадійної заборгованості (пп. 14.1.11 ПКУ)",
        hint = "Від ознаки залежать різниці податку на прибуток: списана заборгованість, що відповідає пп. 14.1.11, зменшує фінансовий результат (пп. 139.2.2 ПКУ, рядок РІ 2.2.3)"
    )]
    pub bad_debt_sign: BadDebtSign,
    #[field(
        label = "Документ-підтвердження",
        hint = "Рішення суду, витяг з ЄДР, постанова виконавця тощо"
    )]
    pub evidence: Option<String>,
}

/// The choice of the contract of a row: the contracts of the debtor.
fn debt_contract(f: FieldMeta) -> FieldMeta {
    let c = ContractData::F;
    f.choice(
        ChoiceParam::field(c.counterparty.name(), WriteoffRow::F.counterparty)
            .message("договір «{value}» укладено з іншим контрагентом"),
    )
    .choice(
        ChoiceParam::values(c.kind.name(), SALE_CONTRACTS)
            .soft()
            .message("договір «{value}» має вид «{actual}»: дебіторську заборгованість покупця зазвичай обліковують за договором продажу"),
    )
    .auto_fill()
}

/// The table parts of the act: the debts written off and the commission that signs it (the employee
/// records of the organization — `engine::people::CommissionMember`).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct WriteoffTables {
    #[table(label = DEBTS_LABEL)]
    pub debts: Vec<WriteoffRow>,
    #[table(label = engine::people::COMMISSION_LABEL)]
    pub commission: Vec<engine::people::CommissionMember>,
}

/// The totals of `recalc`.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct WriteoffTotals {
    #[field(label = "За рахунок резерву")]
    pub reserve: Option<Amount>,
    #[field(label = "На витрати")]
    pub expense: Option<Amount>,
    #[field(label = "Разом")]
    pub total: Option<Amount>,
}

/// A written-off row of a posted act, for the differences of the profit tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrittenOff {
    pub date: Date,
    pub source: WriteoffSource,
    pub sign: BadDebtSign,
    pub amount: Amount,
}

/// The rows of the posted acts of `org` dated `from..=to`.
pub fn written_off(ctx: &ReadCtx<'_>, org: &Id, from: Date, to: Date) -> Result<Vec<WrittenOff>> {
    let mut out = Vec::new();
    for d in super::common::posted(ctx, org, BAD_DEBT_WRITEOFF, to)? {
        if d.date < from {
            continue;
        }
        for r in d.table(WriteoffTables::F.debts)? {
            out.push(WrittenOff {
                date: d.date,
                source: r.writeoff_source,
                sign: r.bad_debt_sign,
                amount: r.amount,
            });
        }
    }
    Ok(out)
}

/// The debit balance of the account of a row by its debtor (and contract) on `at`.
///
/// The debtor is the first subconto of the debt accounts (36, 37, per the chart), so the balance is
/// a read of one object of the account ([`SubcontoKey`]). An account whose first subconto is not
/// the counterparty has no such debtor, so the balance is zero.
fn balance_of(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    account: Option<&Account>,
    counterparty: Option<Ref<Counterparty>>,
    contract: Option<Ref<Contract>>,
    at: MomentBound,
) -> Result<Amount> {
    let (Some(account), Some(cp)) = (account, counterparty) else {
        return Ok(Amount::ZERO);
    };
    let Some(a) = ctx.account(account.code())? else {
        return Ok(Amount::ZERO);
    };
    if a.subconto_index(Counterparty::CODE) != Some(0) {
        return Ok(Amount::ZERO);
    }
    let mut key = engine::gl::SubcontoKey::new(account.code(), cp.id());
    match (contract, a.subconto_index(Contract::CODE)) {
        (Some(c), Some(1)) => key = key.sub2(c.id()),
        (Some(c), Some(2)) => key = key.sub3(c.id()),
        _ => {}
    }
    ctx.account_net_of(org, &key, at)
}

/// The reserve on 38 of a debtor on `at` (a credit balance, positive).
fn reserve_of(
    ctx: &dyn PostingReads,
    org: &Id,
    counterparty: Ref<Counterparty>,
    at: MomentBound,
) -> Result<Amount> {
    let reserve = acc::DOUBTFUL_DEBTS_PROVISION.code();
    if ctx.account(reserve)?.is_none() {
        return Ok(Amount::ZERO);
    }
    Ok(-ctx.account_net(
        org,
        &AccountQuery::new(reserve).sub(0, counterparty.id()),
        at,
    )?)
}

impl DocumentType for BadDebtWriteoff {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            BAD_DEBT_WRITEOFF,
            "Списання безнадійної дебіторської заборгованості",
            "Списання безнадійної дебіторської заборгованості",
        )
        .number_prefix("БЗ-")
        .moves(&[engine::settlements::REGISTER])
        .totals_of::<WriteoffTotals>()
        .header_of::<WriteoffHeader>()
        .tables_of::<WriteoffTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // The balance before the act itself: the start of its day.
        let at = MomentBound::start_of_day(doc.date);
        let org = doc.org;
        let table = WriteoffTables::F.debts;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let rows = doc.table_draft(table).value;
        let (mut reserve, mut expense) = (Amount::ZERO, Amount::ZERO);
        for (row, r) in doc.rows_mut(table.name()).iter_mut().zip(&rows) {
            let b = balance_of(
                ctx,
                &org,
                r.account.as_ref(),
                r.counterparty,
                r.contract,
                at,
            )?;
            row.write(WriteoffRow::F.debt_balance, b);
            let Some(a) = r.amount else {
                continue;
            };
            match r.writeoff_source {
                Some(WriteoffSource::Reserve) => reserve += a,
                Some(WriteoffSource::Expense) => expense += a,
                None => {}
            }
        }
        let t = WriteoffTotals::F;
        doc.totals.write(t.reserve, reserve);
        doc.totals.write(t.expense, expense);
        doc.totals.write(t.total, reserve + expense);
        Ok(())
    }

    /// The warning about the criterion «ґ» for a debtor that is a legal entity.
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
        let table = WriteoffTables::F.debts;
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        for (i, r) in doc.table_draft(table).value.iter().enumerate() {
            if r.bad_debt_sign != Some(BadDebtSign::G) {
                continue;
            }
            let Some(cp) = r.counterparty else {
                continue;
            };
            // A legal entity counts, resident or not (a blank kind is not judged).
            let legal = ctx.catalog_item_opt(&cp.id())?.is_some_and(|c| {
                c.data_draft::<CounterpartyData>()
                    // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
                    // check on save reports a malformed field
                    .value
                    .kind
                    .is_some_and(|k: CounterpartyKind| !k.is_natural_person())
            });
            if legal {
                out.notice(Notice::on(ClosingDocNotice::BadDebtSignGLegalEntity, table.row_error(
                    i,
                    WriteoffRow::F.bad_debt_sign,
                    "Пп. «ґ» пп. 14.1.11 ПКУ для боржника — юридичної особи після введення в дію Кодексу України з процедур банкрутства не застосовується: мінімального розміру безспірних вимог для порушення справи про банкрутство Кодекс не встановлює (позиція Мінфіну, УПК № 661 від 10.12.2021 — перевірити)",
                )));
            }
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let chart = ctx.chart()?;
        let expense_item = ctx
            .catalog_by_code(ExpenseItem::CODE, EXPENSE_ITEM)?
            .map(|i| i.id.to_string());
        let reserve = acc::DOUBTFUL_DEBTS_PROVISION.code();
        let by_article = chart
            .get(reserve)
            .is_some_and(|a| a.subconto_index(engine::core_catalogs::RECEIVABLE_ITEM) == Some(1));
        let registers = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
        let mut set = MovementSet::new();
        for r in doc.table(WriteoffTables::F.debts)? {
            if r.amount.is_zero() {
                continue;
            }
            let account = r.account.code();
            let cp = r.counterparty.id().to_string();
            let cr = [
                (Counterparty::CODE, Some(r.counterparty.id())),
                (Contract::CODE, r.contract.map(|c| c.id())),
            ];
            let who = ctx.names().get(&cp);
            let entry = match r.writeoff_source {
                WriteoffSource::Reserve => {
                    let mut dr = vec![cp.clone()];
                    if by_article {
                        let article = ReserveArticle::of(account).map_err(|why| {
                            Error::field(WriteoffTables::F.debts.name(), why.message(account))
                        })?;
                        if let Some(item) = ctx.catalog_by_code(
                            engine::core_catalogs::RECEIVABLE_ITEM,
                            article.code(),
                        )? {
                            dr.push(item.id.to_string());
                        }
                    }
                    GlEntry::between(
                        engine::typed::Account::parse(reserve, &chart)?,
                        engine::typed::Account::parse(account, &chart)?,
                        r.amount,
                    )
                    .dr_subs(dr)
                    .cr_by_kind(&chart, cr)
                    .content(format!(
                        "Списання безнадійної заборгованості за рахунок резерву: {who}"
                    ))
                }
                WriteoffSource::Expense => GlEntry::between(
                    acc::BAD_DEBTS.account(),
                    engine::typed::Account::parse(account, &chart)?,
                    r.amount,
                )
                .dr_subs(expense_item.clone())
                .cr_by_kind(&chart, cr)
                .content(format!(
                    "Списання безнадійної заборгованості на витрати: {who}"
                )),
            };
            set.entry(entry);
            // The settlements of the debtor go down with the receivable (the mirror of the register
            // `settlements` on 361, 362 and the accounts of the policy).
            let subs = engine::analytics::resolve::slots_of(&chart, account, &cr);
            let side = engine::register_side::Side {
                account,
                subs: &subs,
                row: None,
                net: -r.amount,
                qty: None,
                cur: engine::register_side::SideCur::Unknown,
            };
            // The other side: the reserve or the expense the debt is written off to (no money).
            let other = match r.writeoff_source {
                WriteoffSource::Reserve => reserve,
                WriteoffSource::Expense => acc::BAD_DEBTS.code(),
            };
            for m in register_movement(
                ctx,
                &registers,
                side,
                engine::register_side::OtherSide::account(other),
                doc.id,
            )? {
                set.movement(m);
            }
        }
        Ok(set)
    }
}

/// The structural invariants of the act: debtors on receivable accounts kept by counterparty, each
/// once per contract; a positive amount not above the debt; a reserve of the debtor that is enough
/// for the rows at its expense (НП(С)БО 10 п. 11).
impl DocInvariants for BadDebtWriteoff {
    type Reading = DocDraft<BadDebtWriteoff>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        engine::people::check_commission(
            WriteoffTables::F.commission,
            &doc.tables.commission,
            // The document has no materially responsible person.
            None,
            errors,
        );
        let table = WriteoffTables::F.debts;
        let rows = &doc.tables.debts;
        if rows.is_empty() {
            errors.push(FieldError::new(
                table.name(),
                "Додайте хоча б одного дебітора",
            ));
        }
        let f = WriteoffRow::F;
        let at = MomentBound::start_of_day(doc.doc.date);
        let org = doc.doc.org;
        let mut seen: Vec<(String, Option<Id>, Option<Id>, usize)> = Vec::new();
        let mut from_reserve: Vec<(Ref<Counterparty>, Amount, usize)> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let Some(account) = row.account.as_ref() else {
                continue;
            };
            let code = account.code();
            match ctx.account(code)? {
                Some(a) if a.subconto_index(Counterparty::CODE).is_some() => {}
                Some(_) => {
                    errors.push(table.row_error(
                        i,
                        f.account,
                        format!(
                            "рахунок {code} веде заборгованість не за контрагентами: списуйте її ручною операцією"
                        ),
                    ));
                    continue;
                }
                None => continue,
            }
            // The required-field check reports a blank amount.
            let Some(amount) = row.amount else {
                continue;
            };
            if !amount.is_positive() {
                errors.push(table.row_error(i, f.amount, "вкажіть суму списання"));
            }
            let source = row.writeoff_source;
            if source == Some(WriteoffSource::Reserve)
                && let Err(why) = ReserveArticle::of(code)
            {
                errors.push(table.row_error(
                    i,
                    f.writeoff_source,
                    format!(
                        "{}; за рахунок резерву її не списують — оберіть джерело «На витрати»",
                        why.message(code)
                    ),
                ));
            }
            let key = (
                code.to_string(),
                row.counterparty.map(|c| c.id()),
                row.contract.map(|c| c.id()),
            );
            if let Some(first) = seen
                .iter()
                .find(|(a, c, k, _)| (a, c, k) == (&key.0, &key.1, &key.2))
                .map(|s| s.3)
            {
                errors.push(table.row_error(
                    i,
                    f.counterparty,
                    format!(
                        "цього дебітора за тим самим договором уже вказано в рядку {}",
                        first + 1
                    ),
                ));
            } else {
                seen.push((key.0, key.1, key.2, i));
            }
            let balance = balance_of(
                ctx,
                &org,
                row.account.as_ref(),
                row.counterparty,
                row.contract,
                at,
            )?
            .max_of(Amount::ZERO);
            if amount > balance {
                errors.push(table.row_error(
                    i,
                    f.amount,
                    format!(
                        "сума списання {} більша за заборгованість дебітора {} на дату списання",
                        money(amount),
                        money(balance)
                    ),
                ));
            }
            if source == Some(WriteoffSource::Reserve)
                && let Some(cp) = row.counterparty
            {
                from_reserve.push((cp, amount, i));
            }
        }
        // The reserve of a debtor must cover all the rows at its expense together.
        let mut debtors: Vec<Ref<Counterparty>> = Vec::new();
        for (cp, _, _) in &from_reserve {
            if !debtors.contains(cp) {
                debtors.push(*cp);
            }
        }
        for cp in debtors {
            let total: Amount = from_reserve
                .iter()
                .filter(|(c, _, _)| *c == cp)
                .map(|(_, a, _)| *a)
                .sum();
            let have = reserve_of(ctx, &org, cp, at)?.max_of(Amount::ZERO);
            if total > have
                && let Some(i) = from_reserve
                    .iter()
                    .rfind(|(c, _, _)| *c == cp)
                    .map(|(_, _, i)| *i)
            {
                let who = ctx.names().get(&cp.id().to_string());
                errors.push(table.row_error(
                    i,
                    f.amount,
                    format!(
                        "сума списання {} перевищує залишок резерву сумнівних боргів за дебітором {who} ({}): різницю списуйте на витрати окремим рядком з джерелом «На витрати»",
                        money(total),
                        money(have)
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type with its invariants and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(BadDebtWriteoff)
        .legal_paths(engine::settlements::register::RULES)
        .place(MODULE, 31)
        .print(print::bad_debt_writeoff_act::BadDebtWriteoffAct)
        .typed::<BadDebtWriteoff>()
        .invariants();
}
