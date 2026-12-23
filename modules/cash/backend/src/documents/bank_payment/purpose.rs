//! The purpose of the payment instruction of «Списання з банківського рахунку»: while it is empty
//! or still the generated text, it follows the operation, the tax, the contract, the employee and
//! the VAT in the amount. The bank rejects a payment instruction without a purpose (Інструкція НБУ
//! № 163). The payee's IBAN follows the counterparty card the same way.

use engine::prelude::*;
use engine::vat::Treatment;
use engine::vat::payment::RatePart;
use kernel::CurAmount;

use engine::typed::{Currencies, FieldId, Ref, TypedRow};

use super::BANK_PAYMENT;
use super::model::{BankPaymentHeader, BankPaymentOp, BankPaymentOpDraft};
use crate::documents::money_common::model::BankRequisites;
use crate::documents::money_common::shared::amount_of;
use crate::documents::money_common::{payment_vat_treatment, vat_in_amount, vat_parts_in_amount};
use crate::model::ops::Op;
use engine::typed::FieldSet;

/// The text of a payment detail field, `""` when blank; a damaged value is reported as an error on
/// the field.
fn text_of(doc: &Document, field: FieldId<String, impl Sized>) -> Result<String> {
    // saturate: a blank text field of a draft prints blank, to be filled in by hand
    Ok(doc.header.read(field)?.unwrap_or_default())
}

/// Fills an empty (or still generated) purpose of a bank payment with the default text of the
/// operation: a payment instruction without a purpose is rejected by the bank.
pub(crate) fn fill_purpose(ctx: &dyn BoundedReads, doc: &mut Document) -> Result<()> {
    let f = BankRequisites::F;
    let current = text_of(doc, f.purpose)?;
    let auto = text_of(doc, f.purpose_auto)?;
    if !current.trim().is_empty() && current != auto {
        doc.header.unset(f.purpose_auto);
        return Ok(());
    }
    match default_purpose(ctx, doc)? {
        Some(text) => {
            doc.header.write(f.purpose, text.clone());
            doc.header.write(f.purpose_auto, text);
        }
        None => {
            if !auto.is_empty() {
                doc.header.unset(f.purpose);
            }
            doc.header.unset(f.purpose_auto);
        }
    }
    Ok(())
}

/// « згідно з договором № П-12 від 15.12.2024» for the contract of the document (its name when
/// it has no number), an empty string without a contract.
fn contract_clause(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<String> {
    let Some(item) = (match doc.header.read(BankPaymentOp::F.contract) {
        Ok(Some(r)) => ctx.catalog_item_opt(&r.id())?,
        _ => None,
    }) else {
        return Ok(String::new());
    };
    // «Основний договір» without a number and a date means «без окремого договору». Like the print
    // forms, the payment instruction does not refer to a contract that does not exist (a reference
    // to the basis is an additional detail, Закон № 996-XIV ст. 9 ч. 2).
    if !engine::settlements::main_contract::printed(&item)? {
        return Ok(String::new());
    }
    let card = item
        .data_draft::<engine::core_catalogs::ContractData>()
        .strict()?;
    // saturate: a contract without a number gives a blank one, and the purpose then names the
    // contract
    let number = card.number.unwrap_or_default();
    if number.trim().is_empty() {
        return Ok(format!(" згідно з договором «{}»", item.name));
    }
    let date = match card.date {
        Some(d) => format!(" від {}", kernel::format_date_ua(d)),
        None => String::new(),
    };
    Ok(format!(" згідно з договором № {}{date}", number.trim()))
}

/// Returns «, у т. ч. ПДВ 20 % — 10 000,00 грн» (or «, без ПДВ» with its basis) for a payment that
/// settles with a counterparty, completing the purpose as BAS does. This is the clause of
/// [`purpose_vat_clause`], which the print of the payment instruction adds to a purpose without VAT
/// (`print::payment_instruction::purpose_text`), so the form and the print show the same text. The
/// VAT is the document's «У т.ч. ПДВ» in the currency of the amount ([`vat_in_amount`]: by the
/// rates of the goods paid for, otherwise `amount × rate / (100 + rate)` at the document rate,
/// п. 193.1 ПКУ). For goods of several rates it names the VAT of each rate: the VAT of the whole
/// amount at the header rate (113,50 × 20 / 120 = 18,92) would disagree with «У т.ч. ПДВ» 13,50. A
/// zero amount gives an empty string.
///
/// The purpose of a payment instruction is free text (Інструкція НБУ № 163, розд. II п. 37 пп. 5,
/// п. 41: the payer decides how complete it is). The VAT clause is a custom of business practice,
/// not a requirement of ПКУ.
fn vat_clause(ctx: &dyn engine::BoundedReads, doc: &Document, op: Op) -> Result<String> {
    // Takes the amount in the account currency; if it is blank, there is no clause.
    let Some(amount) = amount_of(ctx, &BANK_PAYMENT, doc)? else {
        return Ok(String::new());
    };
    if !amount.is_positive() {
        return Ok(String::new());
    }
    let rate = doc.header.read(BankPaymentOp::F.vat_rate)?;
    // saturate: with a blank rate on a draft, the suggested purpose omits the rate
    let t = payment_vat_treatment(ctx, doc, Some(op))?.with_rate(rate.map_or("", |r| r.code()));
    // The VAT inside the amount, in its currency, as «У т.ч. ПДВ» (п. 193.1 ПКУ).
    let vat = vat_in_amount(ctx, doc, Some(op), amount)?;
    if t.is_taxed() && !vat.is_positive() {
        return Ok(String::new());
    }
    let parts = vat_parts_in_amount(ctx, doc, Some(op), amount)?;
    Ok(format!(", {}", purpose_vat_clause(&t, vat, &parts)))
}

/// The VAT clause of a payment instruction purpose for the VAT `vat` of the amount: the core's
/// shared clause (`engine::vat::vat_clause`), such as «у т. ч. ПДВ 20 % — 200,00 грн», «без ПДВ»
/// and so on. For goods of several rates (`parts`, [`vat_parts_in_amount`]) it names the VAT of
/// each taxed rate, the highest rate first: «у т. ч. ПДВ 20 % — 10,00 грн, 7 % — 3,50 грн», which
/// adds up to the same sum as «У т.ч. ПДВ» (п. 193.1 ПКУ, п. 16 Порядку № 1307; a part at a zero
/// rate or exempt has no VAT and is not named). If only one of the parts has VAT, the clause is
/// that of its rate.
pub(crate) fn purpose_vat_clause(t: &Treatment, vat: CurAmount, parts: &[RatePart]) -> String {
    let currency = vat.currency();
    // A part with VAT and the place of its code among the columns of the rates: «20», «14», «7».
    let mut taxed: Vec<(&RatePart, usize)> = parts
        .iter()
        .filter(|p| p.vat.is_positive())
        .filter_map(|p| {
            let rate = engine::vat::VatRate::parse(&p.rate).filter(|r| r.is_taxed())?;
            let place = engine::vat::VatRate::ALL.iter().position(|r| *r == rate)?;
            Some((p, place))
        })
        .collect();
    match taxed.as_slice() {
        [] => engine::vat::vat_clause(t, vat.amount(), currency.as_str()),
        [(one, _)] => engine::vat::vat_clause(
            &t.clone().with_rate(&one.rate),
            vat.amount(),
            currency.as_str(),
        ),
        [_, _, ..] => {
            // Sorts into the column order of the rates, «20 %, 14 %, 7 %»: the parts come ordered
            // by code as text.
            taxed.sort_by_key(|(_, place)| *place);
            let cur = if currency.is_uah() {
                "грн"
            } else {
                currency.as_str()
            };
            let each: Vec<String> = taxed
                .iter()
                .map(|(p, _)| format!("{} % — {} {cur}", p.rate, kernel::format_amount_ua(p.vat)))
                .collect();
            format!("у т. ч. ПДВ {}", each.join(", "))
        }
    }
}

/// Hidden header key with the IBAN of the counterparty filled from its card: while
/// `counterpartyIban` equals it, the IBAN follows the counterparty of the document; once the
/// accountant enters another IBAN, the key is dropped and the entered one is kept.
pub const IBAN_AUTO: &str = "counterpartyIbanAuto";

/// Fills the payee's IBAN from the counterparty card while it is empty or still holds the value
/// from the card. For «Інше списання» this is the counterparty of the analytics
/// ([`super::analytics_payee`]). A payment instruction names the payee's account (Інструкція НБУ
/// № 163, розд. II п. 37 пп. 7). A tax payment has its own payee (the treasury account,
/// [`super::tax_payee`]).
pub(crate) fn fill_iban(ctx: &dyn BoundedReads, doc: &mut Document, op: Option<Op>) -> Result<()> {
    let f = BankRequisites::F;
    let current = text_of(doc, f.counterparty_iban)?;
    let auto = text_of(doc, f.counterparty_iban_auto)?;
    if !current.trim().is_empty() && current != auto {
        doc.header.unset(f.counterparty_iban_auto);
        return Ok(());
    }
    let counterparty_iban = |r: Ref<engine::kinds::Counterparty>| -> Result<String> {
        Ok(ctx
            .catalog_item_opt(&r.id())?
            .and_then(|c| {
                c.data_draft::<engine::core_catalogs::CounterpartyData>()
                    // saturate(input): `fill_iban` reads unsaved input (a form, a card or a draft);
                    // the generic check on save reports a malformed field
                    .value
                    .iban
            })
            // saturate: a card without an IBAN gives a blank one, as for the other operations
            .unwrap_or_default())
    };
    // Both bank documents use the same key for the counterparty.
    let card = match (op, doc.header.read(BankPaymentOp::F.counterparty)) {
        // saturate: a malformed counterparty on a draft counts as none, as for the other operations
        (Some(Op::TaxPayment), r) => tax_payee_iban(ctx, doc, r.ok().flatten(), counterparty_iban)?,
        (Some(op), Ok(Some(r))) if op.needs_counterparty() || op.names_participant() => {
            counterparty_iban(r)?
        }
        // «Інше списання»: takes the counterparty from the analytics of the corresponding account.
        // An employee has no account in the card, so the IBAN is entered manually.
        (Some(Op::OtherExpense), _) => match super::analytics_payee::analytics_payee(ctx, doc)? {
            Some(super::analytics_payee::AnalyticsPayee::Counterparty(r)) => counterparty_iban(r)?,
            Some(super::analytics_payee::AnalyticsPayee::Employee(_)) | None => String::new(),
        },
        _ => String::new(),
    };
    if card.trim().is_empty() {
        if !auto.is_empty() {
            doc.header.unset(f.counterparty_iban);
        }
        doc.header.unset(f.counterparty_iban_auto);
    } else {
        doc.header.write(f.counterparty_iban, card.clone());
        doc.header.write(f.counterparty_iban_auto, card);
    }
    Ok(())
}

/// The payee account of a tax payment, shown in «Рахунок контрагента (IBAN)»; with the field blank,
/// the print would silently take the account on the counterparty card, the same for every tax. The
/// budget account depends on the tax. It is the account on the counterparty card (the Treasury),
/// unless that account is known to belong to another tax ([`tax_payee::account_of_another_tax`],
/// e.g. a PDFO account chosen for the ЄСВ); then it is the account of the tax itself (from its card
/// or from the module of its budget). Without a counterparty it is the account of the tax. The
/// counterparty takes priority: an organization outside м. Київ pays to its own Treasury body's
/// accounts, while the tax cards hold the accounts of the city.
fn tax_payee_iban(
    ctx: &dyn BoundedReads,
    doc: &Document,
    counterparty: Option<Ref<engine::kinds::Counterparty>>,
    counterparty_iban: impl Fn(Ref<engine::kinds::Counterparty>) -> Result<String>,
) -> Result<String> {
    use super::tax_payee;
    let card = match counterparty {
        Some(r) => counterparty_iban(r)?,
        None => String::new(),
    };
    let Some(tax) = tax_payee::tax_of(ctx, doc)? else {
        return Ok(card);
    };
    if !card.trim().is_empty()
        && tax_payee::account_of_another_tax(ctx, doc, &tax, &card)?.is_none()
    {
        return Ok(card);
    }
    Ok(match tax_payee::own_payee(ctx, doc, &tax)? {
        Some(p) => p.iban,
        None => card,
    })
}

/// The step of «Списання з банківського рахунку» run on every recalculation: fills the payee IBAN,
/// then the payment purpose.
pub(crate) fn recalc(ctx: &dyn BoundedReads, doc: &mut Document, op: Option<Op>) -> Result<()> {
    fill_iban(ctx, doc, op)?;
    fill_purpose(ctx, doc)
}

/// Name of the catalog item of a reference, if any.
fn ref_name<T>(ctx: &dyn engine::BoundedReads, r: Option<Ref<T>>) -> Result<Option<String>> {
    Ok(match r {
        Some(r) => ctx.catalog_item_opt(&r.id())?.map(|i| i.name),
        None => None,
    })
}

/// The default purpose of a bank payment for its operation; `None` if the operation has none («Інше
/// списання») or its data (the tax, the employee) is not chosen yet. The draft operation holds the
/// data that each text is built from, so a new operation does not compile until its purpose is
/// added here.
fn default_purpose(ctx: &dyn BoundedReads, doc: &Document) -> Result<Option<String>> {
    let Some(op) = BankPaymentHeader::read_draft_in(&doc.header, &Currencies::of(ctx))
        // saturate(input): `fill_purpose` recalculates the form while it is being typed; a blank or
        // malformed operation leaves the purpose to the accountant, and saving reports the field
        .value
        .operation
    else {
        return Ok(None);
    };
    Ok(match op {
        BankPaymentOpDraft::TaxPayment { tax, .. } => {
            let Some(tax) = (match tax {
                Some(r) => ctx.catalog_item_opt(&r.id())?,
                None => None,
            }) else {
                return Ok(None);
            };
            // The single tax group on the date determines the period of the payer's own taxes.
            let group = match ctx.tax_profile(&doc.org, doc.date).map(|p| p.tax_system) {
                Ok(engine::TaxSystem::SingleTax { group }) => Some(group),
                _ => None,
            };
            use crate::documents::bank_payment::tax_payee::{
                DIVIDEND_TAXES, IncomePaid, WAGE_TAXES,
            };
            // Takes the income paid that day, with which the PDFO, the military levy and the ESV
            // are paid: the months of the wages and the dividends the tax was withheld from (see
            // `tax_payee::tax_period`).
            let wage_months = match ctx.port::<dyn engine::ports::WagePayments>() {
                Some(p) if WAGE_TAXES.contains(&tax.code.as_str()) => {
                    p.months_paid_on(ctx, &doc.org, doc.date)?
                }
                _ => Vec::new(),
            };
            let dividends = DIVIDEND_TAXES.contains(&tax.code.as_str())
                && crate::documents::money_common::dividends::paid_with_tax_withheld(
                    ctx,
                    &doc.org,
                    doc.date,
                    engine::typed::Ref::new(tax.id),
                )?;
            let vat_return = if tax.code == "vat" {
                Some(
                    engine::tax_profile::vat_return_period_paid_on(ctx, &doc.org, doc.date)?
                        .short_label(),
                )
            } else {
                None
            };
            let paid = IncomePaid {
                wage_months,
                dividends,
                vat_return,
            };
            // The 10 days to pay the single tax count from the unmoved deadline unless the policy
            // option `tax.paymentDueFromMovedDeadline` says otherwise.
            let count =
                engine::calendar::PaymentCount::of_policy(&ctx.policy(&doc.org, doc.date)?)?;
            let cal = engine::calendar::NormCalendar::load(ctx)?;
            Some(crate::documents::bank_payment::tax_payee::tax_purpose(
                &cal, &tax, doc.date, group, &paid, count,
            )?)
        }
        BankPaymentOpDraft::SupplierPayment { .. } => Some(format!(
            "Оплата за товари (роботи, послуги){}{}",
            contract_clause(ctx, doc)?,
            vat_clause(ctx, doc, Op::SupplierPayment)?
        )),
        BankPaymentOpDraft::CustomerRefund { .. } => Some(format!(
            "Повернення коштів покупцю{}{}",
            contract_clause(ctx, doc)?,
            vat_clause(ctx, doc, Op::CustomerRefund)?
        )),
        BankPaymentOpDraft::LoanRepayment { .. } => Some(format!(
            "Погашення кредиту (позики){}",
            contract_clause(ctx, doc)?
        )),
        BankPaymentOpDraft::SalaryPayment { employee } => {
            ref_name(ctx, employee)?.map(|name| format!("Виплата заробітної плати, {name}"))
        }
        BankPaymentOpDraft::AccountableIssue { employee } => {
            ref_name(ctx, employee)?.map(|name| format!("Видача коштів під звіт, {name}"))
        }
        BankPaymentOpDraft::DividendPayment { counterparty, .. } => {
            ref_name(ctx, counterparty)?.map(|name| format!("Виплата дивідендів, {name}"))
        }
        BankPaymentOpDraft::BankFee { .. } => {
            Some("Комісія банку за розрахунково-касове обслуговування".into())
        }
        BankPaymentOpDraft::LoanFee { .. } => {
            Some(format!("Комісія за кредитом{}", contract_clause(ctx, doc)?))
        }
        BankPaymentOpDraft::LoanIssue { .. } => Some(format!(
            "Надання поворотної позики{}",
            contract_clause(ctx, doc)?
        )),
        BankPaymentOpDraft::LeasePayment { .. } => {
            Some(format!("Орендна плата{}", contract_clause(ctx, doc)?))
        }
        BankPaymentOpDraft::DepositPlacement { .. } => Some(format!(
            "Розміщення коштів на депозит{}",
            contract_clause(ctx, doc)?
        )),
        BankPaymentOpDraft::VatAccountTopup { .. } => {
            Some("Поповнення електронного рахунку ПДВ".into())
        }
        BankPaymentOpDraft::OwnTransfer { .. } => {
            Some("Переказ власних коштів між рахунками".into())
        }
        BankPaymentOpDraft::CashWithdrawal => {
            Some("Отримання готівки для господарських потреб".into())
        }
        // «Інше списання»: the purpose is entered by the accountant
        BankPaymentOpDraft::OtherExpense { .. } => None,
    })
}
