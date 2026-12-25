//! What a money document posts ([`Plan`]): the correspondences opposite the money holder (the
//! entries Дт 311/301 Кт … for money in, Дт … Кт 311/301 for money out), the entries that do not
//! involve the holder, and the register movements. Each operation group builds its part:
//!
//! * [`settlement`]: payments and refunds of customers and suppliers, with the split into the debt
//!   and the advance by the `settlements` balance of the contract and the VAT first events; the
//!   calculator's `fx_settlement` (`engine::fx::debt`) books the exchange difference of a settled
//!   currency debt, and the document only declares that its money settles at the rate of its date;
//! * [`finance`]: loans and the operations under a contract with financial terms (the port
//!   `engine::ports::DebtSettlement` of the finance module);
//! * [`transfer`]: money between own holders: «кошти в дорозі» (333/334), own transfers and the VAT
//!   account top-up, the acquiring reimbursement;
//! * [`employee`]: accountable persons and salaries;
//! * [`expense`]: taxes and bank fees;
//! * [`dividend`]: the dividends paid to a participant (Дт 671);
//! * [`other`]: «Інше надходження» / «Інше списання» with any corresponding account; on the account
//!   of the settlements of a contract of supply it is the payment of [`settlement`] with that
//!   account (tr-c-01).
//!
//! The cash-flow item of every leg follows [`crate::model::ops`].

mod dividend;
mod employee;
mod expense;
mod finance;
mod other;
mod settlement;
mod transfer;

use engine::acc;
pub use other::contract_payment;
pub use transfer::ACQUIRING_FEE_ITEM;

use engine::cash::{Holder, MoneyNature, NatureFacts};
use engine::fx::debt::DebtValue;
use engine::prelude::*;
use engine::settlements::fx::FxDifference;
use engine::typed::TypedRow;

use super::MoneyDocSpec;
use crate::documents::common::{check_available, seeded_ref};
use crate::documents::money_common::model::MoneyTail;
use crate::documents::money_common::shared::{MoneyShared, PaymentRate, amount_of, id_at};
use crate::model::ops::{Direction, Op, OpNature};
use crate::ports::debt_settlement::finance_settlement;
use engine::kinds::{CashFlowItem, Counterparty, Employee, Kved, Tax};
use engine::typed::{Account, DocFields, FieldSet, Kind, Ref};
use kernel::{CurAmount, FxRate, GrossAmount, Valued};

/// The header fields that the nature of a document's money reads: the fields the money documents
/// share, namely the counterparty, the activity of the income of a single tax payer, the tax of a
/// payment to the budget, the gross amount of the card sales an acquirer credits and the
/// corresponding account of «Інше надходження» / «Інше списання».
#[derive(DocFields, Debug, Clone, PartialEq)]
struct NatureView {
    #[field(label = "Контрагент")]
    counterparty: Option<Ref<Counterparty>>,
    #[field(label = "Працівник")]
    employee: Option<Ref<Employee>>,
    #[field(label = "Вид діяльності (КВЕД)")]
    kved: Option<Ref<Kved>>,
    #[field(label = "Податок")]
    tax: Option<Ref<Tax>>,
    #[field(label = "Сума операцій за картками")]
    gross_amount: Option<Amount>,
    #[field(label = "Кореспондуючий рахунок")]
    corr_account: Option<Account>,
}

/// The nature of the money of `doc`, a document with the operation `op`. The operation determines
/// it ([`Op::nature`], an exhaustive `match`); for «Інше надходження» / «Інше списання» the role of
/// the corresponding account does. It carries the facts of the header and the VAT that the hryvnias
/// `uah` contain at the rate of the document (a VAT payer on the single tax records the income
/// without VAT, ПКУ п. 292.1; a payment to a supplier records its VAT, наказ № 405).
fn nature_of(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    op: Op,
    uah: Amount,
) -> Result<NatureFacts> {
    // A blank or malformed field gives no fact.
    let view = NatureView::read_draft(&doc.header).strict()?;
    let nature = match op.nature() {
        OpNature::Of(n) => n,
        OpNature::ByCorrAccount => match &view.corr_account {
            Some(a) => MoneyNature::of_counter_account(a, op.direction().sign()),
            None => MoneyNature::NeedsDecision,
        },
    };
    let vat = match nature {
        MoneyNature::Sale
        | MoneyNature::Purchase
        | MoneyNature::OtherIncome
        | MoneyNature::NeedsDecision => match PaymentRate::of_doc(doc)? {
            Some(rate @ PaymentRate::One(_)) => {
                engine::vat::in_gross(&engine::vat::VatRates::on(ctx, doc.date)?, uah, rate.code())
            }
            Some(PaymentRate::Several) | None => Amount::ZERO,
        },
        // The acquirer credits the whole card sales. For a VAT payer they contain VAT at the basic
        // rate (п. 193.1 ПКУ; for a sale at another rate, the Z-report under the date of the check
        // gives its own VAT), so the income on the crediting date is without VAT (п. 292.1 ПКУ).
        MoneyNature::AcquirerCredit => {
            if ctx.is_vat_payer(&doc.org, doc.date)? {
                let rates = engine::vat::VatRates::on(ctx, doc.date)?;
                // The checks of the document require the card sales (and its recalculation writes
                // them of the amount credited and the commission): none is an error.
                let gross = view.gross_amount.ok_or_else(|| {
                    Error::validation(
                        "Вкажіть суму операцій за платіжними картками (більшу за нуль)",
                    )
                })?;
                rates
                    .in_gross(rates.standard()?, GrossAmount::from_amount(gross))
                    .vat()
            } else {
                Amount::ZERO
            }
        }
        MoneyNature::CardSale
        | MoneyNature::AgentCredit
        | MoneyNature::PassiveIncome
        | MoneyNature::DividendsReceived
        | MoneyNature::OwnFunds
        | MoneyNature::InternalTransfer
        | MoneyNature::Exchange
        | MoneyNature::Loan
        | MoneyNature::Lending
        | MoneyNature::Accountable
        | MoneyNature::Salary
        | MoneyNature::Tax
        | MoneyNature::StateFunds
        | MoneyNature::BankFee
        | MoneyNature::Dividends
        | MoneyNature::OtherExpense
        | MoneyNature::FxDifference
        | MoneyNature::Opening => Amount::ZERO,
    };
    let gross = (nature == MoneyNature::AcquirerCredit)
        .then_some(view.gross_amount)
        .flatten();
    Ok(nature
        .facts()
        .counterparty(view.counterparty)
        .employee(view.employee)
        .kved(view.kved)
        .tax(view.tax)
        .gross(gross)
        .vat(vat))
}

/// One correspondence of a money document: the account opposite the money holder.
#[derive(Debug, Clone)]
struct Leg {
    account: String,
    subs: Vec<String>,
    /// The amount in the currency of the holder with its hryvnias.
    money: Valued,
    cash_flow: Option<Id>,
    content: String,
}

/// Everything a money document posts, computed from the document and the balances.
#[derive(Debug, Clone)]
pub(super) struct Plan {
    op: Op,
    holder: Holder,
    legs: Vec<Leg>,
    regs: Vec<RegMovement>,
    /// Part that closes the debt (payments) or the rest that becomes a debt (refunds).
    pub(super) debt: Valued,
    /// Part that becomes an advance (payments) or the returned advance (refunds).
    pub(super) advance: Valued,
    vat: Amount,
    /// Entries that do not involve the money holder (the acquiring commission Дт 92 Кт 333).
    extra: Vec<GlEntry>,
    /// Exchange difference of a settled currency debt the form shows before the posting
    /// (`totals.fxDifference`): computed only for the preview, the calculator `fx_settlement`
    /// books it.
    pub(super) fx: Option<FxDifference>,
    /// The money settles currency items outside the settlements of a contract at the rate of
    /// its date (its `cash` movement declares it, [`DebtValue`]).
    settles: Option<DebtValue>,
    /// Interest and principal of a payment under a financial contract (mod-finance).
    finance: Option<(Amount, Amount)>,
}

/// The balance of the `settlements` register for a filter: at the posting, or before the
/// document for the preview of `recalc`.
pub(super) type SettlementBalance<'f> = &'f dyn Fn(&DimFilter) -> Result<RegRow>;

/// What every operation group reads.
struct Input<'a> {
    ctx: &'a dyn BoundedReads,
    doc: &'a Document,
    op: Op,
    holder: &'a Holder,
    foreign: bool,
    /// The amount of the document in the currency of the holder with its hryvnias.
    total: Valued,
    /// The rate of the holder's currency on the document date (1 for the hryvnia).
    fx: FxRate,
    chart: &'a Chart,
    /// The form computes what the posting shows before it is posted (`totals.fxDifference`).
    preview: bool,
}

/// Cash-flow item: the one chosen in the header, otherwise the seeded default.
fn cash_flow(ctx: &dyn BoundedReads, doc: &Document, code: &str) -> Result<Option<Id>> {
    match id_at(&doc.header, MoneyTail::F.cash_flow_item)? {
        Some(id) => Ok(Some(id)),
        None => Ok(seeded_ref::<CashFlowItem>(ctx, code)?.map(|r| r.id())),
    }
}

/// The code of the seeded expense item and cash-flow item «Банківські послуги».
pub(super) const BANK_FEES: &str = "bank_fees";

/// The account of the expenses of a commission whose expense item has none: 92 «Адміністративні
/// витрати».
pub(super) const GENERAL_EXPENSES: &str = acc::ADMINISTRATIVE_EXPENSES.code();

/// The account of an expense item (its field «Рахунок витрат»); [`GENERAL_EXPENSES`] if blank.
pub(super) fn expense_account(item: &CatalogItem) -> Result<String> {
    Ok(
        match item
            .data
            .read(engine::core_catalogs::ExpenseItemData::F.account)?
        {
            Some(a) => a.code().to_string(),
            None => GENERAL_EXPENSES.to_string(),
        },
    )
}

/// Subconto of «кошти в дорозі» (333/334): the cash-flow item.
fn transit_subs(chart: &Chart, account: &str, cfi: Option<Id>) -> Vec<String> {
    engine::analytics::resolve::slots_of(chart, account, &[(CashFlowItem::CODE, cfi)])
        .map(Option::unwrap_or_default)
        .to_vec()
}

/// Builds what the document posts. `fx_at` is the bound of the ledger balances the plan reads
/// (`None` means just before the document). With `preview`, the form shows the exchange difference
/// of a settled currency debt ([`Plan::fx`]) before posting.
pub(super) fn build_plan(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    spec: &MoneyDocSpec,
    rate: Rate,
    settlements: SettlementBalance<'_>,
    fx_at: Option<MomentBound>,
    preview: bool,
) -> Result<Plan> {
    let holder = Holder::of_doc(ctx, spec.holder, doc)?;
    let Some(op) = spec.op_of(doc)? else {
        let op_code = spec.op_text(doc)?;
        return Err(Error::field(
            spec.op_key(),
            format!(
                "Вид операції «{op_code}» недоступний для документа «{}»",
                spec.label
            ),
        ));
    };
    // saturate: the document check (validate.rs) rejects a blank or non-positive amount before
    // posting
    let amount = amount_of(ctx, spec, doc)?.map_or(Amount::ZERO, |a| a.amount());
    let foreign = holder.is_foreign();
    let currency = holder.iso_currency()?;
    let fx = if foreign {
        FxRate::entered(currency, rate).map_err(|e| Error::validation(e.to_string()))?
    } else {
        FxRate::uah()
    };
    let total = Valued::at(CurAmount::new(amount, currency), &fx)?;
    let chart = ctx.chart()?;
    let nature = nature_of(ctx, doc, op, total.uah())?;
    let mut plan = Plan::new(op, holder.clone(), currency);
    // A payment under a contract with financial terms is split by the finance module (interest
    // first, ЦКУ ст. 534), new operations need one.
    if op.uses_finance()
        && let Some(settled) = finance_settlement(ctx, doc, op, amount, &holder, rate, fx_at)?
    {
        finance::split_by_port(ctx, &mut plan, &settled, total, nature)?;
        return Ok(plan);
    }
    if op.is_financial() {
        return Err(Error::field(
            MoneyShared::F.contract.name(),
            format!(
                "Для операції «{}» вкажіть договір з фінансовими умовами (кредит, позика, депозит або оренда)",
                op.label()
            ),
        ));
    }
    let i = Input {
        ctx,
        doc,
        op,
        holder: &holder,
        foreign,
        total,
        fx,
        chart: &chart,
        preview,
    };
    match op {
        Op::CustomerPayment | Op::SupplierPayment | Op::CustomerRefund | Op::SupplierRefund => {
            settlement::payment(&i, settlements, fx_at, &mut plan, None)?
        }
        Op::Loan | Op::LoanRepayment => finance::loan(&i, &mut plan)?,
        Op::CashDeposit | Op::BankWithdrawal | Op::CashWithdrawal | Op::BankDeposit => {
            transfer::transit(&i, &mut plan)?
        }
        Op::AcquiringSettlement => transfer::acquiring(&i, &mut plan)?,
        Op::AccountableIssue | Op::AccountableReturn => employee::accountable(&i, &mut plan)?,
        Op::SalaryPayment => employee::salary(&i, &mut plan)?,
        Op::TaxPayment | Op::BankFee => expense::post(&i, &mut plan)?,
        Op::DividendPayment => dividend::payment(
            &i,
            // saturate: if no moment of the rate is given, the rate before the payment applies
            fx_at.unwrap_or(MomentBound::Before(doc.moment())),
            &mut plan,
        )?,
        Op::VatAccountTopup | Op::OwnTransfer => transfer::own_account(&i, &mut plan)?,
        Op::LoanCollection
        | Op::InterestReceived
        | Op::LeaseReceipt
        | Op::DepositReturn
        | Op::LoanFee
        | Op::LoanIssue
        | Op::LeasePayment
        | Op::DepositPlacement => {
            unreachable!("financial operations are settled by the finance module above")
        }
        Op::OtherIncome | Op::OtherExpense => other::post(&i, settlements, fx_at, &mut plan)?,
    }
    let cash = holder.cash_movement(op.direction().sign(), total, nature)?;
    let cash = match plan.settles {
        Some(value) => cash.settling(value),
        None => cash,
    };
    plan.regs.extend(cash);
    Ok(plan)
}

impl Plan {
    fn new(op: Op, holder: Holder, currency: kernel::Currency) -> Plan {
        Plan {
            op,
            holder,
            legs: Vec::new(),
            regs: Vec::new(),
            debt: Valued::zero(currency),
            advance: Valued::zero(currency),
            vat: Amount::ZERO,
            extra: Vec::new(),
            fx: None,
            settles: None,
            finance: None,
        }
    }

    /// A correspondence opposite the money holder.
    fn leg(
        &mut self,
        account: &str,
        subs: Vec<String>,
        money: Valued,
        cfi: Option<Id>,
        content: &str,
    ) {
        self.legs.push(Leg {
            account: account.to_string(),
            subs,
            money,
            cash_flow: cfi,
            content: content.to_string(),
        });
    }

    /// Total in the holder's currency and in hryvnias: what leaves (or enters) the holder.
    fn total(&self) -> Result<Valued> {
        let mut total = Valued::zero(self.debt.currency());
        for l in &self.legs {
            total = total.checked_add(l.money)?;
        }
        Ok(total)
    }

    fn into_movements(self, chart: &Chart) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        let h = &self.holder;
        for leg in self.legs {
            if leg.money.is_zero() {
                continue;
            }
            let holder_subs = [
                h.id.to_string(),
                // saturate: a blank cash-flow item stays blank in the entry
                leg.cash_flow.map(|c| c.to_string()).unwrap_or_default(),
            ];
            let counter_currency =
                h.is_foreign() && chart.get(&leg.account).is_some_and(|a| a.currency);
            let e = match self.op.direction() {
                Direction::In => {
                    let mut e = GlEntry::between(
                        engine::typed::Account::parse(&h.gl, chart)?,
                        engine::typed::Account::parse(&leg.account, chart)?,
                        leg.money.uah(),
                    )
                    .dr_subs(holder_subs)
                    .cr_subs(leg.subs);
                    if h.is_foreign() {
                        e = e.dr_cur_read(
                            kernel::Currency::parse(&h.currency),
                            leg.money.cur().amount(),
                        );
                    }
                    if counter_currency {
                        e = e.cr_cur_read(
                            kernel::Currency::parse(&h.currency),
                            leg.money.cur().amount(),
                        );
                    }
                    e
                }
                Direction::Out => {
                    let mut e = GlEntry::between(
                        engine::typed::Account::parse(&leg.account, chart)?,
                        engine::typed::Account::parse(&h.gl, chart)?,
                        leg.money.uah(),
                    )
                    .dr_subs(leg.subs)
                    .cr_subs(holder_subs);
                    if counter_currency {
                        e = e.dr_cur_read(
                            kernel::Currency::parse(&h.currency),
                            leg.money.cur().amount(),
                        );
                    }
                    if h.is_foreign() {
                        e = e.cr_cur_read(
                            kernel::Currency::parse(&h.currency),
                            leg.money.cur().amount(),
                        );
                    }
                    e
                }
            };
            set.entry(e.content(leg.content));
        }
        for e in self.extra {
            set.entry(e);
        }
        for m in self.regs {
            set.movement(m);
        }
        Ok(set)
    }
}

/// Posts the document: builds the plan at the moment of the document and, for an outflow, checks
/// that the money is available. Calculators book the exchange differences on the date of the
/// operation (НП(С)БО 21 п. 8): `fx_money` (`engine::fx::money`) for currency money written off and
/// `fx_settlement` (`engine::fx::debt`) for a settled currency debt. Both follow the final
/// chronology, also after a back-dated document.
pub(super) fn post(ctx: &PostingCtx<'_>, s: &MoneyDocSpec, doc: &Document) -> Result<MovementSet> {
    let holder = Holder::of_doc(ctx, s.holder, doc)?;
    let rate = ctx.rate(&holder.currency)?;
    let reader = |f: &DimFilter| ctx.balance_total(engine::settlements::REGISTER, f);
    let at = MomentBound::Before(doc.moment());
    let plan = build_plan(ctx, doc, s, rate, &reader, Some(at), false)?;
    if s.direction() == Direction::Out {
        check_available(ctx, &holder, plan.total()?.cur().amount())?;
    }
    plan.into_movements(&ctx.chart()?)
}
