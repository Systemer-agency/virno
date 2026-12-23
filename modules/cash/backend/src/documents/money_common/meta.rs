//! The metadata of a money document: the type, its «на підставі» rules and the choice links that
//! the structures of the four types share (`<type>::model`: the fields of each operation are those
//! of its variant). A rule of `validate` that a choice link mirrors keeps its own message (the
//! texts are the same).

use engine::prelude::*;
use engine::settlements::Side;

use engine::core_catalogs::ContractData;
use engine::meta::Condition;

use super::shared::MoneyShared;
use super::{INVOICE_FIELD, MoneyDocSpec, OP_KEY};
use crate::model::ops::Op;
use engine::cash::HolderKind;

/// Codes of the operations of `s` satisfying `pred` (for `visibleWhen` / `when`).
fn op_codes(s: &MoneyDocSpec, pred: impl Fn(Op) -> bool) -> Vec<&'static str> {
    let mut codes: Vec<&'static str> = s
        .ops
        .iter()
        .filter(|o| pred(**o))
        .map(|o| o.code())
        .collect();
    codes.dedup();
    codes
}

/// The choice links of the contract, its filling from the paid invoice and the filling of the only
/// contract, applied after its visibility and its `requiredWhen`. Shared by the structures of all
/// four money documents.
pub(crate) fn contract_choices(f: FieldMeta, s: &MoneyDocSpec) -> FieldMeta {
    let with_cp = op_codes(s, Op::needs_counterparty);
    let sided = op_codes(s, |o| o.side().is_some());
    let mut f = f
        .choice(
            ChoiceParam::context("$org", ChoiceContextKey::Org)
                .message("Договір «{value}» укладено іншою організацією"),
        )
        .choice(
            ChoiceParam::field(
                ContractData::F.counterparty.name(),
                MoneyShared::F.counterparty,
            )
            .when(Condition::field_in(OP_KEY, &with_cp))
            .message("Договір «{value}» укладено з іншим контрагентом"),
        );
    // One condition per operation, so that the text names it as `check_contract` does; the
    // map makes a change of the operation re-check the contract.
    for op in s.ops.iter().filter(|o| o.side().is_some()) {
        if let (Some(kinds), Some(text)) = (op.contract_kinds(), op.contract_kind_message()) {
            f = f.choice(
                ChoiceParam::map(ContractData::F.kind.name(), OP_KEY, &[(op.code(), kinds)])
                    .message(&text),
            );
        }
    }
    // A loan is usually a contract of the kind «Інший». The link is soft, only a hint, because the
    // accountant may choose another kind on purpose.
    let loans = op_codes(s, |o| matches!(o, Op::Loan | Op::LoanRepayment));
    if !loans.is_empty() {
        let map: Vec<(&str, &[&str])> = loans.iter().map(|c| (*c, &["OTHER"][..])).collect();
        f = f.choice(ChoiceParam::map(ContractData::F.kind.name(), OP_KEY, &map).soft().message(
            "Кредит (позику) зазвичай оформлюють договором виду «Інший», а «{value}» має інший вид",
        ));
    }
    f = f.choice(
        ChoiceParam::attr("$currencyCode", s.holder.field(), "$currencyCode")
            .when(Condition::field_in(OP_KEY, &sided))
            .message(match s.holder {
                HolderKind::Bank => {
                    "Валюта договору «{value}» ({actual}) не збігається з валютою рахунку ({expected})"
                }
                HolderKind::Cash => {
                    "Валюта договору «{value}» ({actual}) не збігається з валютою каси ({expected})"
                }
            }),
    );
    if s.has_invoice() {
        f = f.derived(super::recalc::INVOICE_CONTRACT_RULE, &[INVOICE_FIELD]);
    }
    // A blank contract of a payment to a supplier or from a buyer means the «Основний договір»
    // while the counterparty has no debt or advance under its other contracts, so the operations
    // with a settlement side do not mark the field required. A loan, a lease or a deposit keep the
    // mark, because their contract is never filled in for them. `check_contract` and the reason of
    // the rule report a blank one on posting.
    f.required_when = f
        .required_when
        .take()
        .and_then(|c| without_values(c, OP_KEY, &sided));
    engine::settlements::main_contract::unsettled_field(f.auto_fill())
}

/// Removes the values `drop` of `field` from the `{field, in}` parts of `cond`. A part left with no
/// value is removed, and so is a condition left with no part.
fn without_values(cond: Condition, field: &str, drop: &[&str]) -> Option<Condition> {
    if cond.field.as_deref() == Some(field)
        && let Some(values) = &cond.any_of
    {
        let kept: Vec<&str> = values
            .iter()
            .map(String::as_str)
            .filter(|v| !drop.contains(v))
            .collect();
        return (!kept.is_empty()).then(|| Condition::field_in(field, &kept));
    }
    if !cond.or.is_empty() {
        let or: Vec<Condition> = cond
            .or
            .into_iter()
            .filter_map(|c| without_values(c, field, drop))
            .collect();
        return (!or.is_empty()).then(|| Condition::any(or));
    }
    Some(cond)
}

/// The choice links of the corresponding account: a loan on 50 / 60, a leaf account.
pub(crate) fn corr_account_choices(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values("$account", &["50", "60"])
            .when(Condition::field_in(
                OP_KEY,
                &[Op::Loan.code(), Op::LoanRepayment.code()],
            ))
            .message("Для кредиту (позики) оберіть рахунок класу 50 або 60, а не {value}"),
    )
    .choice(
        ChoiceParam::value(engine::meta::LEAF_PARAM, Value::Bool(true))
            .message("Рахунок {value} має субрахунки — оберіть субрахунок"),
    )
}

/// The metadata of a money document type: the header fields come from the structure of its
/// header ([`MoneyDocSpec::header`]: `<type>::model`).
pub(super) fn meta(s: &MoneyDocSpec) -> DocumentTypeMeta {
    type_meta(s)
        .printable()
        // The totals of the settlement plan (`recalc`).
        .totals_of::<super::model::MoneyTotals>()
        .total_labels(&super::model::MoneyTotals::LABELS)
        .fields(advance_rate_by_states(salary_by_permission((s.header)())))
}

/// The server alone decides whether «Ставка ПДВ авансу» is shown (`recalc::vat_rate_states`: a
/// payment that settles a debt and exceeds it), not the operation. With a `visibleWhen` on payment
/// operations the form would show the field while its states are stale: at every recalculation of
/// every customer payment the field would flash in, and an Enter typed with the amount would go to
/// it and lose the focus when the response hid it again (for example «Сума» ⏎ of 10 000,00 under a
/// debt of 10 700,00). Without the condition the form keeps the last state of the server while it
/// recalculates.
fn advance_rate_by_states(mut fields: Vec<FieldMeta>) -> Vec<FieldMeta> {
    for f in fields
        .iter_mut()
        .filter(|f| f.name == MoneyShared::F.advance_vat_rate.name())
    {
        f.visible_when = None;
    }
    fields
}

/// Only a user who may post a «Виплата зарплати» can choose «Виплата заробітної плати» in a money
/// document (`Cap::SalaryPayout` of the payroll, the brick of «Зарплата»): the salary is paid by
/// «Виплата зарплати», which from the bank posts Дт 661 Кт 311 itself, so the treasurer cannot pay
/// it past the payroll. Without the permission the operation is shown disabled with the reason, and
/// writing it is rejected with 1007 (`EnumValue::requires`).
fn salary_by_permission(mut fields: Vec<FieldMeta>) -> Vec<FieldMeta> {
    for f in fields.iter_mut().filter(|f| f.name == OP_KEY) {
        for v in f.enum_values.iter_mut().flatten() {
            if v.value == Op::SalaryPayment.code() {
                *v = std::mem::take(v).requires(Cap::SalaryPayout, engine::access::DocAction::Post);
            }
        }
    }
    fields
}

/// The type of a money document without its fields.
fn type_meta(s: &MoneyDocSpec) -> DocumentTypeMeta {
    let [money, first_event] = s.capabilities();
    let mut m = DocumentTypeMeta::of(s.code, s.label, s.plural)
        .moves(s.moves)
        .capability(money)
        .capability(first_event)
        .number_prefix(s.prefix)
        .based_on(s.based_on)
        // A payment «на підставі» an invoice or a sale pays the deal of its base, and a refund «на
        // підставі» a payment returns the money of that payment's deal.
        .capability(Cap::Basis(engine::caps::BasisDeal::Sets));
    // The cash orders ПКО / ВКО are numbered continuously (Положення НБУ № 148 п. 33 розд. III;
    // `engine.document_numbering_continuous`).
    if s.holder == HolderKind::Cash {
        m = m.capability(Cap::ContinuousNumbering);
    }
    // The documents of other modules it pays (an invoice or a sale of a customer, a purchase),
    // by capability: the module works without them.
    m = match s.pays() {
        Side::Customer => m
            .based_on_capability(Cap::InvoiceForPayment)
            .based_on_capability(Cap::Supply(Side::Customer)),
        Side::Supplier => m.based_on_capability(Cap::Supply(Side::Supplier)),
    };
    // A payment «на підставі» an invoice for payment is a payment by the buyer named on the
    // invoice: the invoice gives the VAT of the advance (п. 187.1 «а», 193.1 ПКУ) and receives its
    // paid status, and another payer means another payment (Положення № 88 п. 4.8, 4.9). A sale or
    // a purchase only fills the header. The counterparty is read-only while the invoice is the
    // base; otherwise changing it in the form would clear the field «Рахунок на оплату», and the
    // rejection would name an invoice that the form no longer shows. A payment of another payer is
    // entered without the base, as the message says.
    if s.pays() == Side::Customer {
        m = m.base_side(
            BaseSide::header(MoneyShared::F.counterparty)
                .of_capability(Cap::InvoiceForPayment)
                .fixed()
                .message("«{base}» виставлено покупцеві «{expected}»: оплата на підставі рахунку — це оплата цього покупця, а не «{value}»"),
        );
        // A payment «на підставі» a sale pays that sale, so its payer is the buyer. The goods of
        // the sale become the rows of the tax invoice on the advance part of the payment (`mod-vat`
        // `generator::templates`, TemplateSource::Base; п. 201.1 «е», «є» ПКУ), so another payer
        // would get a tax invoice describing the goods of another buyer. The counterparty is
        // read-only while the sale is the base, as with an invoice.
        m = m.base_side(
            BaseSide::header(MoneyShared::F.counterparty)
                .of_capability(Cap::Supply(Side::Customer))
                .fixed()
                .message("«{base}» відвантажено покупцеві «{expected}»: оплата на підставі реалізації — це оплата цього покупця, а не «{value}»"),
        );
    }
    // The payment of the dividends a decision of the participants accrued (mod-finance).
    if s.ops.contains(&Op::DividendPayment) {
        m = m.based_on_capability(Cap::DividendsAccrual);
    }
    // The other bases (a purchase for the payment to its supplier, a receipt for its refund, an
    // advance report for the remainder or the overspending, an accrual of dividends) only fill the
    // operation, the counterparty or the employee, the contract and the amount. The settlements are
    // booked by the counterparty, the contract and the employee of the payment; a refund decreases
    // the VAT by the invoices of the refund's contract (`mod-vat` `lookup::invoices_for_decrease`);
    // the rows of a base become the rows of a tax invoice on the advance only if the payment pays
    // that base (`templates::templates_for`).
    m = m.base_side_none("a purchase, a receipt refunded, an advance report or an accrual of dividends only fills the operation, the counterparty or the employee, the contract and the amount; the settlements are booked by the fields of the payment, the VAT of a refund by the invoices of its own contract");
    // The date relative to the base. A payment of an invoice, a sale or a purchase dated before it
    // is a legal advance (prepayment): the settlements are kept by dates, the payment is set off
    // against the debt on the date of the base (Інструкція № 291, рахунки 36, 63, 37, 68), and its
    // VAT is that of the advance under п. 187.1 «а» ПКУ.
    m = match s.pays() {
        Side::Customer => m.base_date(
            BaseDate::may_precede("a payment of an invoice or a sale before it is an advance of the buyer, set off against the debt on the date of the sale by the settlements kept by dates")
                .of_capability(Cap::InvoiceForPayment)
                .of_capability(Cap::Supply(Side::Customer)),
        ),
        Side::Supplier => m.base_date(
            BaseDate::may_precede("a payment of a purchase before it is an advance to the supplier, set off against the debt on the date of the purchase by the settlements kept by dates")
                .of_capability(Cap::Supply(Side::Supplier)),
        ),
    };
    // An advance report only fills the employee and the amount: 372 is kept by the employee, and a
    // return of the remainder or a reimbursement made before the report is an advance that the
    // report settles.
    if s.based_on.contains(&"cash.advance_report") {
        m = m.base_date(
            BaseDate::may_precede("an advance report only fills the employee and the amount: the settlement of 372 is kept by the employee on dates, money returned or paid before the report is settled by it")
                .of(&["cash.advance_report"]),
        );
    }
    // A refund returns the money that its base received, so it cannot be dated before the money
    // came.
    if s.based_on.contains(&"cash.bank_receipt") {
        m = m.base_date(
            BaseDate::consumes("повертають кошти, отримані цим надходженням")
                .of(&["cash.bank_receipt"])
                .message("Повернення коштів введено на підставі «{base}», а його дата {date} — раніша: {reason}, до {baseDate} їх ще не отримано. Поставте дату не ранішу за {baseDate}"),
        );
    }
    // Dividends are paid after the decision of the participants has accrued them (Закон «Про
    // товариства з обмеженою та додатковою відповідальністю» ст. 26 ч. 4: paid by the decision on
    // the dividends), not before it.
    if s.ops.contains(&Op::DividendPayment) {
        m = m.base_date(
            BaseDate::consumes("виплачують дивіденди, нараховані цим рішенням")
                .of_capability(Cap::DividendsAccrual),
        );
    }
    m
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::documents::MONEY_DOCS;

    /// The visible header fields of each group, in the order of the type.
    fn groups(m: &DocumentTypeMeta) -> BTreeMap<String, Vec<String>> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for f in m.fields.iter().filter(|f| !f.hidden) {
            if let Some(g) = &f.facet {
                out.entry(g.clone()).or_default().push(f.name.clone());
            }
        }
        out
    }

    #[test]
    fn every_money_document_has_its_groups() {
        for s in MONEY_DOCS {
            let m = meta(s);
            assert!(m.unknown_facet_fields.is_empty(), "{}", s.code);
            let g = groups(&m);
            assert!((2..=6).contains(&g.len()), "{}: {g:?}", s.code);
            for (name, fields) in &g {
                assert!(fields.len() <= 8, "{}: {name} {fields:?}", s.code);
            }
            assert!(g["Сума"].contains(&"amount".to_string()), "{}", s.code);
            assert!(
                g["Облік"].contains(&"cashFlowItem".to_string()),
                "{}",
                s.code
            );
            // The operation itself has no group.
            for f in ["operation", "counterparty", "contract", "employee"] {
                assert_eq!(m.header_field(f).unwrap().facet, None, "{}: {f}", s.code);
            }
            match s.holder {
                HolderKind::Bank => {
                    // A payment adds the charges of a payment in a foreign currency (Положення НБУ
                    // № 216, п. 14 пп. 9).
                    let charges: &[&str] = if s.code == crate::documents::BANK_PAYMENT.code {
                        &["charges"]
                    } else {
                        &[]
                    };
                    assert_eq!(
                        g["Платіжна інструкція"],
                        [&["purpose", "extNumber", "counterpartyIban"][..], charges].concat()
                    );
                    assert!(!g.contains_key("Підстава"), "{}", s.code);
                }
                HolderKind::Cash => {
                    assert!(g["Підстава"].contains(&"basis".to_string()), "{}", s.code);
                    assert!(!g.contains_key("Платіжна інструкція"), "{}", s.code);
                }
            }
        }
    }

    /// The purpose of a payment instruction is required on the form before posting (`requiredWhen`
    /// while an operation is chosen), not only by the posting error; the purpose of a receipt stays
    /// optional (an open question).
    #[test]
    fn the_purpose_of_a_payment_is_required_before_posting_and_of_a_receipt_is_not() {
        let spec = |code: &str| MONEY_DOCS.iter().find(|s| s.code == code).unwrap();
        let payment = meta(spec("cash.bank_payment"));
        let purpose = payment.header_field("purpose").unwrap();
        assert!(!purpose.required);
        assert_eq!(
            purpose.required_when,
            Some(engine::meta::Condition::field_not_in(
                crate::documents::bank_payment::model::BankPaymentHeader::F.operation,
                &[""]
            ))
        );
        let receipt = meta(spec("cash.bank_receipt"));
        let purpose = receipt.header_field("purpose").unwrap();
        assert!(!purpose.required);
        assert_eq!(purpose.required_when, None);
    }

    #[test]
    fn the_acquiring_settlement_is_one_group() {
        let s = MONEY_DOCS
            .iter()
            .find(|s| s.code == "cash.bank_receipt")
            .unwrap();
        assert_eq!(
            groups(&meta(s))["Еквайринг"],
            [
                "grossAmount",
                "fee",
                "periodFrom",
                "periodTo",
                "feeExpenseItem"
            ]
        );
        let s = MONEY_DOCS
            .iter()
            .find(|s| s.code == "cash.bank_payment")
            .unwrap();
        let m = meta(s);
        assert!(!groups(&m).contains_key("Еквайринг"));
        assert_eq!(
            m.header_field("expenseItem").unwrap().facet.as_deref(),
            Some("Облік")
        );
    }
}
