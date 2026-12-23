//! «Графік погашення довгострокової заборгованості» (`closing.loan_schedule`): the repayment
//! schedule of a long-term loan (account 501, 503 or 505) by counterparty and contract. On every
//! quarterly balance date the step `closing.liabilities_reclassification` moves the part repayable
//! within 12 months after the balance date to the current portion of long-term liabilities, Дт 50x
//! Кт 611 (Інструкція 291, субрахунок 611 «Поточна заборгованість за довгостроковими зобов'язаннями
//! в національній валюті»; НП(С)БО 1, розділ III балансу «Поточні зобов'язання», рядок 1610).
//!
//! The latest posted schedule of a contract replaces the earlier ones (a changed schedule is a new
//! document).

pub mod print {
    pub mod loan_schedule_print;
}

use std::collections::BTreeMap;

use engine::acc;
use engine::core_catalogs::{CONTRACT_KIND_OTHER, ContractData};
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::typed::{
    Account, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, Kind, Ref,
    TypedRow,
};

use super::common::posted;
use crate::model::MODULE;

engine::document_kind!(
    /// «Графік погашення довгострокової заборгованості».
    pub LoanSchedule = "closing.loan_schedule"
);
engine::typed_document!(
    LoanSchedule => header = ScheduleHeader, tables = ScheduleTables, totals = ScheduleTotals
);

/// Document type code.
pub const LOAN_SCHEDULE: &str = LoanSchedule::CODE;
/// Table of repayments.
pub const PAYMENTS: &str = ScheduleTables::F.payments.name();
const PAYMENTS_LABEL: &str = "Графік";

/// Long-term loan accounts in the national currency the schedule supports.
pub const LOAN_ACCOUNTS: &[&str] = &[
    acc::LONG_TERM_BANK_LOANS_UAH.code(),
    acc::DEFERRED_LONG_TERM_BANK_LOANS_UAH.code(),
    acc::OTHER_LONG_TERM_LOANS_UAH.code(),
];

/// The message for an account the schedule does not support.
fn loan_accounts_message() -> String {
    format!(
        "Графік погашення ведеться для довгострокових позик у національній валюті: {}. Поточну частину валютних позик (612) перекласифікуйте ручною операцією",
        LOAN_ACCOUNTS.join(", ")
    )
}

/// The header of the schedule: the loan account, the lender and the loan agreement.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ScheduleHeader {
    #[field(
        label = "Рахунок довгострокової заборгованості",
        default_value(json!(acc::LONG_TERM_BANK_LOANS_UAH.code())),
        hint = "501, 503 або 505 (у національній валюті)",
        meta = loan_account
    )]
    pub account: Account,
    /// The lender: the deal party of the loan.
    #[field(
        label = "Кредитор",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = LENDER, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    /// A loan agreement is usually of the kind «Інший» (soft: a hint, the accountant may choose
    /// another kind on purpose).
    #[field(label = "Договір", meta = loan_contract)]
    pub contract: Ref<Contract>,
}

/// The choice of the loan account: 501, 503, 505, a sub-account.
fn loan_account(f: FieldMeta) -> FieldMeta {
    f.choice(ChoiceParam::values("$account", LOAN_ACCOUNTS).message(&loan_accounts_message()))
        .choice(
            ChoiceParam::value("$leaf", json!(true))
                .message("Рахунок {value} має субрахунки — оберіть субрахунок"),
        )
}

/// The choice of the loan agreement: the contracts of the lender, by default of the kind
/// «Інший».
fn loan_contract(f: FieldMeta) -> FieldMeta {
    let c = ContractData::F;
    f.choice(
        ChoiceParam::field(c.counterparty.name(), ScheduleHeader::F.counterparty)
            .message("Договір «{value}» укладено з іншим контрагентом"),
    )
    .choice(
        ChoiceParam::values(c.kind.name(), &[CONTRACT_KIND_OTHER])
            .soft()
            .message("Кредит (позику) зазвичай оформлюють договором виду «Інший», а «{value}» має вид «{actual}»"),
    )
    .auto_fill()
}

/// A repayment of the schedule.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PaymentRow {
    #[field(label = "Дата погашення")]
    pub due_date: Date,
    #[field(label = "Сума погашення")]
    pub amount: Amount,
}

/// The table parts of the schedule.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ScheduleTables {
    #[table(label = PAYMENTS_LABEL)]
    pub payments: Vec<PaymentRow>,
}

/// The total of the repayments (not shown under the form).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ScheduleTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

impl DocumentType for LoanSchedule {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            LOAN_SCHEDULE,
            "Графік погашення довгострокової заборгованості",
            "Графіки погашення довгострокової заборгованості",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .number_prefix("ГП-")
        .header_of::<ScheduleHeader>()
        .tables_of::<ScheduleTables>()
    }

    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let total: Amount = doc
            .table_draft(ScheduleTables::F.payments)
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .value
            .iter()
            // saturate: a payment row without its amount adds nothing
            .map(|r| r.amount.unwrap_or(Amount::ZERO))
            .sum();
        doc.totals.write(ScheduleTotals::F.total, total);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The schedule is the basis of the closing step; it posts nothing by itself.
        Ok(MovementSet::new())
    }
}

/// The schedule of one contract in force on a date.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleItem {
    pub doc: Id,
    pub account: Account,
    pub counterparty: Ref<Counterparty>,
    pub contract: Ref<Contract>,
    pub payments: Vec<(Date, Amount)>,
}

impl ScheduleItem {
    /// Repayments due after `at` and not later than `months` after it (the horizon of the current
    /// liabilities, the norm `current_liability_months`).
    pub fn due_within(&self, at: Date, months: u32) -> Amount {
        let limit = at
            .checked_add_months(chrono::Months::new(months))
            // saturate: adding the months of the horizon to a date in the books stays within the
            // calendar
            .unwrap_or(at);
        self.payments
            .iter()
            .filter(|(d, _)| *d > at && *d <= limit)
            .map(|(_, a)| *a)
            .sum()
    }
}

/// The latest posted schedule of each contract, among those dated `..=at`.
pub fn current_schedules(ctx: &ReadCtx<'_>, org: &Id, at: Date) -> Result<Vec<ScheduleItem>> {
    let mut out: BTreeMap<(Ref<Counterparty>, Ref<Contract>), ScheduleItem> = BTreeMap::new();
    for doc in posted(ctx, org, LOAN_SCHEDULE, at)? {
        let h = ScheduleHeader::read_draft(&doc.header).strict()?;
        let (Some(cp), Some(contract)) = (h.counterparty, h.contract) else {
            continue;
        };
        // A posted schedule has its account (a required field of the header).
        let account = h.account.ok_or_else(|| {
            Error::internal(format!(
                "Проведений графік погашення {} без рахунку довгострокової заборгованості",
                doc.id
            ))
        })?;
        if out.contains_key(&(cp, contract)) {
            continue; // newest first: an older schedule of the contract is superseded
        }
        let mut payments: Vec<(Date, Amount)> = doc
            .table_draft(ScheduleTables::F.payments)
            .strict()?
            .into_iter()
            .filter_map(|r| Some((r.due_date?, r.amount?)))
            .collect();
        payments.sort();
        out.insert(
            (cp, contract),
            ScheduleItem {
                doc: doc.id,
                account,
                counterparty: cp,
                contract,
                payments,
            },
        );
    }
    Ok(out.into_values().collect())
}

/// The structural invariants of «Графік погашення довгострокової заборгованості»
/// (`engine::typed::DocInvariants`): a loan account, and payments that each have an amount, one per
/// date. The pipeline runs them on posting together with the generic checks and reports all errors
/// together (1001).
impl DocInvariants for LoanSchedule {
    type Reading = DocDraft<LoanSchedule>;

    fn check_reads(
        doc: &Self::Reading,
        _ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let h = &doc.header;
        if !h
            .account
            .as_ref()
            .is_some_and(|a| LOAN_ACCOUNTS.contains(&a.code()))
        {
            errors.push(FieldError::new(
                ScheduleHeader::F.account.name(),
                loan_accounts_message(),
            ));
        }
        let table = ScheduleTables::F.payments;
        let rows = &doc.tables.payments;
        if rows.is_empty() {
            errors.push(FieldError::new(
                PAYMENTS,
                "Додайте хоча б один платіж графіка",
            ));
        }
        let f = PaymentRow::F;
        let mut dates: BTreeMap<Date, usize> = BTreeMap::new();
        for (i, row) in rows.iter().enumerate() {
            if !row.amount.is_some_and(|a| a.is_positive()) {
                errors.push(table.row_error(
                    i,
                    f.amount,
                    "сума погашення має бути більшою за нуль",
                ));
            }
            if let Some(d) = row.due_date {
                if let Some(first) = dates.get(&d) {
                    errors.push(table.row_error(
                        i,
                        f.due_date,
                        format!("платіж на цю дату вже є в рядку {}", first + 1),
                    ));
                } else {
                    dates.insert(d, i);
                }
            }
        }
        Ok(())
    }
}

/// Registers the document type with its invariants and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(LoanSchedule)
        .place(MODULE, 40)
        .print(print::loan_schedule_print::LoanSchedulePrint)
        .typed::<LoanSchedule>()
        .invariants();
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::amount;

    #[test]
    fn current_part_is_due_within_twelve_months_after_the_balance_date() {
        let d = |s: &str| kernel::parse_date(s).unwrap();
        let s = ScheduleItem {
            doc: Id::new(),
            account: acc::LONG_TERM_BANK_LOANS_UAH.account(),
            counterparty: Ref::new(Id::new()),
            contract: Ref::new(Id::new()),
            payments: vec![
                (d("2026-12-31"), amount("100")),
                (d("2027-06-30"), amount("200")),
                (d("2027-12-31"), amount("300")),
                (d("2028-01-01"), amount("400")),
            ],
        };
        // On 31.12.2026: due after the date and by 31.12.2027 inclusive.
        assert_eq!(s.due_within(d("2026-12-31"), 12), amount("500"));
        assert_eq!(s.due_within(d("2026-06-30"), 12), amount("300"));
    }
}
