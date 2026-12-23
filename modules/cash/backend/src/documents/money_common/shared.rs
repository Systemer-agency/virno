//! The fields the four money documents share, as their shared code reads them (`recalc`,
//! `validate`, the drafts «на підставі», the controls): one view of the keys that the structures of
//! all four types declare in the same way (`cash.bank_payment::model`, `cash.bank_receipt::model`,
//! `cash.receipt::model`, `cash.expense::model`). The view reads each field from the header
//! whatever the operation, with the types of the structures; the posting reads the structure of its
//! type (`posting::expense`, `posting::transfer`).
//!
//! Every field of the view is a field of at least one of the four headers, of the same kind and
//! reference ([`tests`]), so a field renamed in a structure fails the test instead of reading
//! blank.

use engine::kinds::{
    BankAccount, CashDesk, Contract, Counterparty, Employee, ExpenseItem, InvoiceForPayment, Tax,
};
use engine::links::Pays;
use engine::meta::FieldKind;
use engine::prelude::*;
use engine::typed::{
    Account, ByCap, CatalogKind, Currencies, DocFields, FieldId, FieldSet, FieldValue, Link, Ref,
    SubcontoValue, TypedRow,
};
use engine::vat::PaymentVatRate;
use kernel::CurAmount;
use serde_json::Value;

use super::MoneyDocSpec;
use super::model::MoneyTail;
use crate::documents::cash_receipt::model::CashPurpose;
use engine::cash::HolderKind;

/// The shared fields of a money document (all may be blank, as in a draft).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub(crate) struct MoneyShared {
    #[field(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(label = "Договір")]
    pub contract: Option<Ref<Contract>>,
    #[field(label = "Рахунок на оплату")]
    pub invoice: Option<Link<Pays, ByCap<InvoiceForPayment>>>,
    #[field(key, label = "Працівник")]
    pub employee: Option<Ref<Employee>>,
    #[field(label = "Ставка ПДВ")]
    pub vat_rate: Option<PaymentRate>,
    /// The rate of the advance, that is, of the part of a payment above the debt of the contract:
    /// the accountant's, else the rate the payment was entered with; never the rate of the debt.
    #[field(label = "Ставка ПДВ авансу")]
    pub advance_vat_rate: Option<PaymentVatRate>,
    #[field(label = "У т. ч. ПДВ, грн")]
    pub vat_amount: Option<Amount>,
    #[field(label = "Податок")]
    pub tax: Option<Ref<Tax>>,
    #[field(key, label = "Рахунок зарахування")]
    pub target_bank_account: Option<Ref<BankAccount>>,
    #[field(label = "Стаття витрат")]
    pub expense_item: Option<Ref<ExpenseItem>>,
    #[field(label = "Сума операцій за картками")]
    pub gross_amount: Option<Amount>,
    #[field(label = "Комісія банку (еквайринг)")]
    pub fee: Option<Amount>,
    #[field(label = "Операції з")]
    pub period_from: Option<Date>,
    #[field(label = "Операції по")]
    pub period_to: Option<Date>,
    #[field(label = "Залишок до виплати")]
    pub dividends_due: Option<Amount>,
    #[field(label = "У т. ч. відсотки")]
    pub interest_amount: Option<Amount>,
    #[field(label = "У т. ч. основна сума")]
    pub principal_amount: Option<Amount>,
    #[field(label = "Призначення готівки")]
    pub cash_purpose: Option<CashPurpose>,
    #[field(label = "Кореспондуючий рахунок")]
    // not-a-cost-address: the corresponding account of «Інше» may be of any class, with the
    // positional subconto of that account (the side of a manual operation); the expense item is
    // that of «Банківська комісія», on 92 by the rule of the operation
    pub corr_account: Option<Account>,
    #[field(label = "Аналітика 1", ctor = subconto(Self::F.corr_account, 1))]
    pub corr_sub1: Option<SubcontoValue>,
    #[field(label = "Аналітика 2", ctor = subconto(Self::F.corr_account, 2))]
    pub corr_sub2: Option<SubcontoValue>,
    #[field(label = "Аналітика 3", ctor = subconto(Self::F.corr_account, 3))]
    pub corr_sub3: Option<SubcontoValue>,
    #[field(flatten)]
    pub tail: MoneyTail,
    /// The purpose of a payment instruction (the bank documents).
    #[field(label = "Призначення платежу", ctor = text)]
    pub purpose: Option<String>,
    /// The person of a cash order (ПКО / ВКО) and its basis.
    #[field(label = "Прийнято від")]
    pub received_from: Option<String>,
    #[field(label = "Видати")]
    pub issued_to: Option<String>,
    #[field(label = "Підстава")]
    pub basis: Option<String>,
}

/// The VAT rate of a payment as its header keeps it (the field «Ставка ПДВ», `vatRate`): one rate
/// of the law ([`PaymentVatRate`]), or several rates in one document, as in a payment for goods at
/// 20 % and 7 % whose VAT is taken by every rate (`engine::vat::Treatment::code` `""`, and the hint
/// of the field names the parts). «Кілька ставок» is stored as the blank code `""` that the field
/// has always had, so a blank field reads as `None` (the treatment decides the rate again) and is
/// never offered: whether the accountant gets a separate value for it is an open question. The
/// metadata are those of [`PaymentVatRate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaymentRate {
    /// One rate.
    One(PaymentVatRate),
    /// Several rates in one document (written `""`).
    Several,
}

impl PaymentRate {
    /// The rate of a code from the core's treatment or from the goods paid for: `""` means several
    /// rates; `None` if the code is not a rate.
    pub(crate) fn of_code(code: &str) -> Option<PaymentRate> {
        match code {
            "" => Some(PaymentRate::Several),
            c => PaymentVatRate::parse(c).map(PaymentRate::One),
        }
    }

    /// The rate in the header of `doc`; `None` if blank, and a damaged value is the error of the
    /// field.
    pub(crate) fn of_doc(doc: &Document) -> Result<Option<PaymentRate>> {
        doc.header.read(MoneyShared::F.vat_rate)
    }

    /// The code of the rate of the money above what it pays for, that is, of the advance part of a
    /// payment that settles a debt first (п. 187.1 «а», 201.1 «е», «ж» ПКУ: the rate of the goods
    /// to be supplied): «Ставка ПДВ авансу» while the payment settles a debt, else «Ставка ПДВ»
    /// (`recalc` keeps the first only then). This is the only reader of that rate, for the header
    /// and the posting alike; it is never the rate of the debt that the header shows.
    pub(crate) fn advance_code(doc: &Document) -> Result<&'static str> {
        Ok(match doc.header.read(MoneyShared::F.advance_vat_rate)? {
            Some(rate) => rate.code(),
            None => PaymentRate::doc_code(doc)?,
        })
    }

    /// The code of the rate in the header of `doc` as the field keeps it. «Кілька ставок» and a
    /// blank field are both the code `""` ([`PaymentRate::Several`]: the treatment decides the rate
    /// again); a damaged value is the error of the field ([`PaymentRate::of_doc`]).
    pub(crate) fn doc_code(doc: &Document) -> Result<&'static str> {
        Ok(match PaymentRate::of_doc(doc)? {
            Some(rate) => rate.code(),
            None => PaymentRate::Several.code(),
        })
    }

    /// The code the header keeps (`""` means several rates).
    pub(crate) fn code(self) -> &'static str {
        match self {
            PaymentRate::One(r) => r.code(),
            PaymentRate::Several => "",
        }
    }

    /// Whether the rate of the header of `doc` is one rate with VAT (20, 14, 7 %).
    pub(crate) fn taxed_in(doc: &Document) -> Result<bool> {
        Ok(PaymentRate::of_doc(doc)?
            .and_then(PaymentRate::one)
            .is_some_and(|r| r.is_taxed()))
    }

    /// The one rate (`None` for several rates).
    pub(crate) fn one(self) -> Option<PaymentVatRate> {
        match self {
            PaymentRate::One(r) => Some(r),
            PaymentRate::Several => None,
        }
    }
}

impl FieldValue for PaymentRate {
    const KINDS: &'static [FieldKind] = PaymentVatRate::KINDS;
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        PaymentVatRate::field_meta(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(PaymentVatRate::read_value(key, v)?.map(PaymentRate::One))
    }
    fn read_labeled(key: &str, label: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(PaymentVatRate::read_labeled(key, label, v)?.map(PaymentRate::One))
    }
    fn write_value(&self) -> Value {
        match self {
            PaymentRate::One(r) => r.write_value(),
            PaymentRate::Several => Value::String(String::new()),
        }
    }
}

/// The holder and the amount of a bank document (in the account currency).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub(crate) struct BankAmount {
    #[field(label = "Банківський рахунок")]
    pub bank_account: Option<Ref<BankAccount>>,
    #[field(label = "Сума", currency_of = Self::F.bank_account)]
    pub amount: Option<CurAmount>,
}

/// The holder and the amount of a cash order (in the currency of the cash desk).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub(crate) struct CashAmount {
    #[field(label = "Каса")]
    pub cash_desk: Option<Ref<CashDesk>>,
    #[field(label = "Сума", currency_of = Self::F.cash_desk)]
    pub amount: Option<CurAmount>,
}

impl MoneyShared {
    /// The shared fields of a stored `doc`: a blank value is none, and a malformed one is the error
    /// of its field.
    pub(crate) fn of(doc: &Document) -> Result<MoneyShared> {
        Ok(MoneyShared::read_draft(&doc.header).strict()?.into())
    }
}

/// The key of the amount in the four types (in the currency of the holder: [`BankAmount`],
/// [`CashAmount`]; the test checks that both are a field of every document of their holder).
pub(crate) const AMOUNT: &str = BankAmount::F.amount.name();

/// The id of the item that a reference field of `row` names; `None` if blank, and the error of the
/// field if malformed.
pub(crate) fn id_at<K: CatalogKind>(
    row: &Row,
    field: FieldId<Ref<K>, impl Sized>,
) -> Result<Option<Id>> {
    Ok(row.read(field)?.map(|r| r.id()))
}

impl MoneyDocSpec {
    /// The amount field of the type (in the currency of its holder).
    pub(crate) fn amount_field(&self) -> FieldId<CurAmount> {
        match self.holder {
            HolderKind::Bank => BankAmount::F.amount.any(),
            HolderKind::Cash => CashAmount::F.amount.any(),
        }
    }

    /// The holder of `doc` (a document of the type): its bank account or cash desk.
    pub(crate) fn holder_of(&self, doc: &Document) -> Result<Option<Id>> {
        match self.holder {
            HolderKind::Bank => id_at(&doc.header, BankAmount::F.bank_account),
            HolderKind::Cash => id_at(&doc.header, CashAmount::F.cash_desk),
        }
    }
}

impl From<MoneySharedDraft> for MoneyShared {
    fn from(d: MoneySharedDraft) -> MoneyShared {
        MoneyShared {
            counterparty: d.counterparty,
            contract: d.contract,
            invoice: d.invoice,
            employee: d.employee,
            vat_rate: d.vat_rate,
            advance_vat_rate: d.advance_vat_rate,
            vat_amount: d.vat_amount,
            tax: d.tax,
            target_bank_account: d.target_bank_account,
            expense_item: d.expense_item,
            gross_amount: d.gross_amount,
            fee: d.fee,
            period_from: d.period_from,
            period_to: d.period_to,
            dividends_due: d.dividends_due,
            interest_amount: d.interest_amount,
            principal_amount: d.principal_amount,
            cash_purpose: d.cash_purpose,
            corr_account: d.corr_account,
            corr_sub1: d.corr_sub1,
            corr_sub2: d.corr_sub2,
            corr_sub3: d.corr_sub3,
            tail: MoneyTail {
                cash_flow_item: d.tail.cash_flow_item,
                rate: d.tail.rate,
                amount_uah: d.tail.amount_uah,
                foreign_holder: d.tail.foreign_holder == Some(true),
            },
            purpose: d.purpose,
            received_from: d.received_from,
            issued_to: d.issued_to,
            basis: d.basis,
        }
    }
}

/// The amount of a money document in the currency of its holder, read by the structure of the
/// holder of its type; `None` if blank.
pub(crate) fn amount_of(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    doc: &Document,
) -> Result<Option<CurAmount>> {
    let currencies = Currencies::of(ctx);
    Ok(match s.holder {
        HolderKind::Bank => {
            BankAmount::read_draft_in(&doc.header, &currencies)
                .strict()?
                .amount
        }
        HolderKind::Cash => {
            CashAmount::read_draft_in(&doc.header, &currencies)
                .strict()?
                .amount
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::MONEY_DOCS;

    /// «Кілька ставок» is written as the blank code the field always had; a blank field reads
    /// as no rate, a rate as itself.
    #[test]
    fn several_rates_are_the_blank_code() {
        let f = MoneyShared::F.vat_rate;
        let mut row = Row::new();
        row.write(f, PaymentRate::Several);
        assert_eq!(row.get("vatRate"), Some(&Value::String(String::new())));
        assert_eq!(row.read(f).unwrap(), None);
        row.write(f, PaymentRate::One(PaymentVatRate::Seven));
        assert_eq!(row.get("vatRate"), Some(&Value::String("7".into())));
        assert_eq!(
            row.read(f).unwrap(),
            Some(PaymentRate::One(PaymentVatRate::Seven))
        );
        assert_eq!(PaymentRate::of_code(""), Some(PaymentRate::Several));
        assert_eq!(
            PaymentRate::of_code("NON_PAYER"),
            Some(PaymentRate::One(PaymentVatRate::NonPayer))
        );
        assert_eq!(PaymentRate::of_code("21"), None);
    }

    /// The keys that the shared code names without knowing the type: the operation of every type,
    /// and the subconto of the corresponding account by their prefix.
    #[test]
    fn the_shared_keys_are_the_keys_of_the_types() {
        for s in MONEY_DOCS {
            assert_eq!(s.op_key(), super::super::OP_KEY, "{}", s.code);
        }
        let f = MoneyShared::F;
        for (i, k) in [f.corr_sub1, f.corr_sub2, f.corr_sub3].iter().enumerate() {
            assert_eq!(
                k.name(),
                format!("{}{}", super::super::CORR_SUB_PREFIX, i + 1)
            );
        }
    }

    /// Every field of the views is a field of at least one of the four headers, of the same kind
    /// and reference; the holder and the amount are fields of every document of their holder.
    #[test]
    fn the_shared_fields_are_fields_of_the_documents() {
        let headers: Vec<(&MoneyDocSpec, Vec<FieldMeta>)> =
            MONEY_DOCS.iter().map(|s| (*s, (s.header)())).collect();
        for v in MoneyShared::field_metas() {
            let found: Vec<&FieldMeta> = headers
                .iter()
                .filter_map(|(_, h)| h.iter().find(|f| f.name == v.name))
                .collect();
            assert!(!found.is_empty(), "no document has the field `{}`", v.name);
            for f in found {
                assert_eq!(
                    (&f.kind, &f.ref_type),
                    (&v.kind, &v.ref_type),
                    "the field `{}`",
                    v.name
                );
            }
        }
        for (s, h) in &headers {
            let view = match s.holder {
                HolderKind::Bank => BankAmount::field_metas(),
                HolderKind::Cash => CashAmount::field_metas(),
            };
            for v in view {
                let f = h.iter().find(|f| f.name == v.name);
                let f = f.unwrap_or_else(|| panic!("{}: no field `{}`", s.code, v.name));
                assert_eq!((&f.kind, &f.ref_type), (&v.kind, &v.ref_type), "{}", s.code);
            }
        }
    }
}
