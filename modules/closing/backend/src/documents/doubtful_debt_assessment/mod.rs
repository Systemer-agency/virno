//! «Оцінка сумнівної дебіторської заборгованості» (`closing.doubtful_debt_assessment`): the act in
//! which the commission (or the accountant, by order of the head) estimates, debtor by debtor,
//! which part of the current receivables will not be repaid. This is the absolute-sum method of
//! П(С)БО 10 «Дебіторська заборгованість», п. 8. The latest posted act of the reviewed period is
//! the basis for the reserve on the balance date (step `closing.doubtful_debts_reserve`, Дт 944 Кт
//! 38).

pub mod print {
    pub mod doubtful_debt_assessment_act;
}

use std::collections::BTreeMap;

use crate::rules::notices::ClosingNotice;
use engine::acc;
use engine::core_catalogs::{ContractData, SALE_CONTRACTS};
use engine::document::Phase;
use engine::kinds::{Contract, Counterparty};
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{
    Account, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, Kind, Ref, TypedRow,
};

use super::common::posted;
use crate::domain::receivables::ReserveArticle;
use crate::model::MODULE;

engine::document_kind!(
    /// «Оцінка сумнівної дебіторської заборгованості».
    pub DoubtfulDebtAssessment = "closing.doubtful_debt_assessment"
);
engine::typed_document!(
    DoubtfulDebtAssessment => header = AssessmentHeader, tables = AssessmentTables, totals = AssessmentTotals
);

/// Document type code.
pub const DOUBTFUL_ASSESSMENT: &str = DoubtfulDebtAssessment::CODE;
/// The command «Заповнити дебіторами» of the form (`closing.doubtfulDebtAssessment.fill`).
pub const FILL_ASSESSMENT: &str = "closing.doubtfulDebtAssessment.fill";
/// Table of debtors.
pub const DEBTS: &str = AssessmentTables::F.debts.name();
const DEBTS_LABEL: &str = "Дебітори";

/// The message shown when a receivable account outside 34, 36, 37 is chosen (НП(С)БО 10 п. 7: a
/// current receivable that is a financial asset). The row error names 371, 378 and 379 itself
/// ([`crate::domain::receivables::NotReserveBase`]).
const CURRENT_RECEIVABLES: &str = "резерв сумнівних боргів створюється на поточну дебіторську заборгованість, яка є фінансовим активом (рахунки 34, 36, 37, крім 371, 378, 379)";

/// The header of the act: its basis.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AssessmentHeader {
    #[field(
        label = "Підстава",
        hint = "Наказ про інвентаризацію розрахунків, акт звірки, претензія"
    )]
    pub basis: Option<String>,
}

/// A row of «Дебітори»: the receivable of a debtor (and contract) on a current receivable
/// account, its balance on the date of the assessment and the doubtful part of it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DebtRow {
    #[field(
        label = "Рахунок",
        default_value(json!(acc::DOMESTIC_CUSTOMERS.code())),
        hint = "Поточна дебіторська заборгованість: 341, 361, 362, 363, 373, 377 (не 371, 378)",
        meta = receivable_account
    )]
    pub account: Account,
    /// The debtor: the party of the row whose receivable is assessed.
    #[field(
        label = "Дебітор",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = crate::model::roles::DEBTOR, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    /// A debt of a buyer is usually under a sale contract (soft: advances paid to suppliers on
    /// 371 are under purchase contracts).
    #[field(label = "Договір", meta = debt_contract)]
    pub contract: Option<Ref<Contract>>,
    #[field(
        label = "Заборгованість на дату оцінки",
        read_only,
        hint = "Дебетове сальдо рахунку за дебітором (і договором)"
    )]
    pub balance: Option<Amount>,
    #[field(label = "Сумнівна заборгованість")]
    pub amount: Amount,
    #[field(
        label = "Ознаки сумнівності",
        hint = "Прострочення, банкрутство, відсутність відповіді на претензію"
    )]
    pub reason: Option<String>,
}

/// The choice of a row's account: a current receivable (34, 36, 37), a sub-account. The invariants
/// of [`DoubtfulDebtAssessment`] reject 371, 378, 379 ([`ReserveArticle::of`]).
pub(crate) fn receivable_account(f: FieldMeta) -> FieldMeta {
    f.choice(ChoiceParam::values("$account", &["34", "36", "37"]).message(CURRENT_RECEIVABLES))
        .choice(
            ChoiceParam::value("$leaf", json!(true))
                .message("рахунок {value} має субрахунки — оберіть субрахунок"),
        )
}

/// The choice of a row's contract: the debtor's contracts, sale contracts by default.
fn debt_contract(f: FieldMeta) -> FieldMeta {
    let c = ContractData::F;
    f.choice(
        ChoiceParam::field(c.counterparty.name(), DebtRow::F.counterparty)
            .message("договір «{value}» укладено з іншим контрагентом"),
    )
    .choice(
        ChoiceParam::values(c.kind.name(), SALE_CONTRACTS)
            .soft()
            .message("договір «{value}» має вид «{actual}»: дебіторську заборгованість покупця зазвичай обліковують за договором продажу"),
    )
    .auto_fill()
}

/// The table parts of the act: the assessed debts and the commission that signs it (the
/// organization's employee records, `engine::people::CommissionMember`).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct AssessmentTables {
    #[table(label = DEBTS_LABEL)]
    pub debts: Vec<DebtRow>,
    #[table(label = engine::people::COMMISSION_LABEL)]
    pub commission: Vec<engine::people::CommissionMember>,
}

/// The totals of `recalc` (no key shown as is).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct AssessmentTotals {
    #[field(label = "Заборгованість на дату оцінки")]
    pub balance: Option<Amount>,
    #[field(label = "Сумнівна заборгованість")]
    pub total: Option<Amount>,
}

/// The debit balance of a row's account for its debtor (and contract) on `at`; zero for a row
/// without a debtor or with an account that is not in the chart.
///
/// A bounded read of one object of the account ([`engine::gl::SubcontoKey`]: the debtor, the
/// contract).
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
    if ctx.account(account.code())?.is_none() {
        return Ok(Amount::ZERO);
    }
    let mut key = engine::gl::SubcontoKey::new(account.code(), cp.id());
    if let Some(c) = contract {
        key = key.sub2(c.id());
    }
    ctx.account_net_of(org, &key, at)
}

impl DocumentType for DoubtfulDebtAssessment {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            DOUBTFUL_ASSESSMENT,
            "Оцінка сумнівної дебіторської заборгованості",
            "Оцінки сумнівної дебіторської заборгованості",
        )
        .number_prefix("СБ-")
        .command(
            DocumentCommand::new(FILL_ASSESSMENT, "Заповнити дебіторами")
                .hint("Додає всіх дебіторів із сальдо поточної дебіторської заборгованості на дату оцінки за рахунками резерву з облікової політики; сумнівну суму комісія вказує в рядку"),
        )
        .totals_of::<AssessmentTotals>()
        .header_of::<AssessmentHeader>()
        .tables_of::<AssessmentTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let at = MomentBound::end_of_day(doc.date);
        let org = doc.org;
        let table = AssessmentTables::F.debts;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let rows = doc.table_draft(table).value;
        let mut total = Amount::ZERO;
        let mut doubtful = Amount::ZERO;
        for (row, r) in doc.rows_mut(table.name()).iter_mut().zip(&rows) {
            let b = balance_of(
                ctx,
                &org,
                r.account.as_ref(),
                r.counterparty,
                r.contract,
                at,
            )?;
            row.write(DebtRow::F.balance, b);
            total += b;
            // saturate: a row without its doubtful amount adds nothing
            doubtful += r.amount.unwrap_or(Amount::ZERO);
        }
        let t = AssessmentTotals::F;
        doc.totals.write(t.balance, total);
        doc.totals.write(t.total, doubtful);
        Ok(())
    }

    /// Warns about an act for which the accounting policy sets no reserve method ([`Phase::Edit`]):
    /// the closing would create no reserve from it. The warning appears when the act is posted, so
    /// the gap is not discovered at year end.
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
        let policy =
            crate::model::policy::ClosingPolicy::from_policy(&ctx.policy(&doc.org, doc.date)?)?;
        let reserves = policy.doubtful_debts.reserving_method().is_some();
        if !reserves {
            let chosen = match policy.doubtful_debts.method {
                Some(crate::model::policy::DoubtfulMethod::None) => "обрано «Не створювати»",
                Some(_) | None => "не обрано",
            };
            out.notice(Notice::new(
                ClosingNotice::DoubtfulDebtsActWithoutMethod,
                format!(
                    "В обліковій політиці метод резерву сумнівних боргів {chosen}: закриття не нарахує резерву за цим актом. Оберіть метод резерву в обліковій політиці, розділ «Закриття періоду» (НП(С)БО 10 п. 8; не створювати резерв мають право лише мікропідприємства й непідприємницькі товариства — НП(С)БО 25 розд. I п. 7)"
                ),
            ).at("date"));
        }
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The act is the basis of the closing step; it posts nothing by itself.
        Ok(MovementSet::new())
    }
}

/// A row «Заповнити дебіторами» adds: the name of the debtor (the order), the account, the debtor,
/// the contract.
type MissingRow = (String, String, Ref<Counterparty>, Option<Ref<Contract>>);

/// «Заповнити дебіторами»: adds every debtor with a debit balance, on the date of the act, on the
/// receivable accounts that the policy puts in the reserve. This is the reserve base that the
/// closing step reads (`crate::closing::doubtful_debts_reserve::reserve_base`). New rows go after
/// the existing ones, sorted by the debtor's name. The commission sets the doubtful amount (zero
/// until it does). An existing row with the same account, debtor and contract stays as it is.
pub fn fill_assessment(ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
    let policy = crate::model::policy::ClosingPolicy::for_org(ctx, &doc.org, doc.date)?;
    let base = crate::closing::doubtful_debts_reserve::reserve_base(
        ctx,
        &doc.org,
        &policy.doubtful_debts.account_codes(),
        doc.date,
    )?;
    let table = AssessmentTables::F.debts;
    let f = DebtRow::F;
    // A row without an account matches no debtor of the reserve base.
    let present: std::collections::HashSet<(Option<String>, Option<Id>, Option<Id>)> = doc
        .table_draft(table)
        // saturate(input): `fill_assessment` reads the input of a form, card or draft before it is
        // saved; the generic save check names a malformed field
        .value
        .iter()
        .map(|r| {
            (
                r.account.as_ref().map(|a| a.code().to_string()),
                r.counterparty.map(|c| c.id()),
                r.contract.map(|c| c.id()),
            )
        })
        .collect();
    let names = ctx.names();
    // (the name of the debtor, the account, the debtor, the contract)
    let mut missing: Vec<MissingRow> = Vec::new();
    for (r, _) in base {
        let engine::settlements::aging::Debtor::Counterparty(cp) = r.debtor else {
            continue;
        };
        if !r.balance.is_positive() {
            continue;
        }
        let contract = engine::stored_id(r.contract.as_deref(), "аналітика «Договір» проводки")?
            .map(Ref::<Contract>::new);
        let key = (
            Some(r.account.clone()),
            Some(cp.id()),
            contract.map(|c| c.id()),
        );
        if present.contains(&key) {
            continue;
        }
        missing.push((
            names.sort_key(&cp.id().to_string()),
            r.account,
            cp,
            contract,
        ));
    }
    missing.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let chart = ctx.chart()?;
    let rows = doc.tables.entry(table.name().to_string()).or_default();
    for (_, account, cp, contract) in missing {
        let mut row = Row::new();
        row.write(f.account, engine::typed::Account::parse(&account, &chart)?);
        row.write(f.counterparty, cp);
        if let Some(c) = contract {
            row.write(f.contract, c);
        }
        row.write(f.amount, Amount::ZERO);
        rows.push(row);
    }
    Ok(())
}

/// The latest posted act dated within `from..=to`.
pub fn latest_assessment(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Option<Document>> {
    Ok(posted(ctx, org, DOUBTFUL_ASSESSMENT, to)?
        .into_iter()
        .find(|d| d.date >= from))
}

/// The doubtful amounts of a posted act by debtor and by the article of each row's receivable (the
/// reserve on 38 is kept this way, [`ReserveArticle`]). The invariants reject a row whose account
/// is not a reserve base, so such a row is never posted; if a posted act does have one, that is an
/// error, never a reserve without the debt.
pub fn assessed_amounts(
    doc: &Document,
) -> Result<BTreeMap<(Ref<Counterparty>, ReserveArticle), Amount>> {
    let mut out: BTreeMap<(Ref<Counterparty>, ReserveArticle), Amount> = BTreeMap::new();
    for row in doc.table(AssessmentTables::F.debts)? {
        let account = row.account.code();
        let article = ReserveArticle::of(account)
            .map_err(|why| Error::field(AssessmentTables::F.debts.name(), why.message(account)))?;
        *out.entry((row.counterparty, article)).or_default() += row.amount;
    }
    out.retain(|_, v| !v.is_zero());
    Ok(out)
}

/// The structural invariants of «Оцінка сумнівної дебіторської заборгованості»
/// (`engine::typed::DocInvariants`): the debtors are on the accounts of the reserve, each listed
/// once per contract, and the doubtful amount is not negative and not above the debt (П(С)БО 10
/// п. 8). The pipeline runs them on posting together with the generic checks and reports all errors
/// together (1001).
impl DocInvariants for DoubtfulDebtAssessment {
    type Reading = DocDraft<DoubtfulDebtAssessment>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        engine::people::check_commission(
            AssessmentTables::F.commission,
            &doc.tables.commission,
            // The document has no materially responsible person.
            None,
            errors,
        );
        let table = AssessmentTables::F.debts;
        let rows = &doc.tables.debts;
        if rows.is_empty() {
            errors.push(FieldError::new(DEBTS, "Додайте хоча б одного дебітора"));
        }
        let f = DebtRow::F;
        let at = MomentBound::end_of_day(doc.doc.date);
        let mut seen: BTreeMap<(String, Option<Id>, Option<Id>), usize> = BTreeMap::new();
        for (i, row) in rows.iter().enumerate() {
            // saturate: a row without its account gets an empty code (the row check rejects it)
            let code = row.account.as_ref().map(Account::code).unwrap_or_default();
            if let Err(why) = ReserveArticle::of(code) {
                errors.push(table.row_error(i, f.account, why.message(code)));
                continue;
            }
            // saturate: a row without its amount counts as 0 here; the required-field check rejects
            // it
            let amount = row.amount.unwrap_or(Amount::ZERO);
            if amount.is_negative() {
                errors.push(table.row_error(
                    i,
                    f.amount,
                    "сумнівна заборгованість не може бути від'ємною",
                ));
            }
            let key = (
                code.to_string(),
                row.counterparty.map(|c| c.id()),
                row.contract.map(|c| c.id()),
            );
            if let Some(first) = seen.get(&key) {
                errors.push(table.row_error(
                    i,
                    f.counterparty,
                    format!(
                        "цього дебітора за тим самим договором уже вказано в рядку {}",
                        first + 1
                    ),
                ));
            } else {
                seen.insert(key, i);
            }
            let balance = balance_of(
                ctx,
                &doc.doc.org,
                row.account.as_ref(),
                row.counterparty,
                row.contract,
                at,
            )?;
            if amount > balance.max_of(Amount::ZERO) {
                errors.push(table.row_error(
                    i,
                    f.amount,
                    format!(
                        "сумнівна заборгованість {} більша за заборгованість дебітора {} на дату оцінки (НП(С)БО 10 п. 8: резерв не перевищує заборгованість)",
                        kernel::format_amount_ua(amount),
                        kernel::format_amount_ua(balance.max_of(Amount::ZERO))
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type with its invariants and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(DoubtfulDebtAssessment)
        .place(MODULE, 30)
        .print(print::doubtful_debt_assessment_act::DoubtfulAssessmentAct)
        .typed::<DoubtfulDebtAssessment>()
        .invariants();
}
