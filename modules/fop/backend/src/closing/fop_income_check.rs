//! Step 15 `fop.income_check` «Єдиний податок: перевірка доходу»: checks the classification of
//! receipts (a receipt of the nature «Потребує класифікації» stops the closing), non-monetary
//! settlements (п. 291.6 ПКУ), receipts smaller than the sale and the consistency of the book with
//! the money.

use engine::format;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use engine::{Gate, RuleScope};

use engine::typed::{AnyDocRef, DocFields, DocTotals, FieldSet, TypedRow};

use super::active;
use chrono::Datelike;
use engine::cash::MoneyNature;

use crate::domain::classify::Class;
use crate::model::status::RateClass;
use crate::model::status::Timeline;
use crate::queries::income;
use crate::registers::fop_income::{INCOME_BOOK_MATCHES_RECEIPTS, IncomeKind, NON_CASH_SETTLEMENT};

/// What the check reads of a money receipt of another module (`mod-cash`): the invoice it pays and
/// the amount in hryvnias, as a view by field names (the invoice is a document of any module).
#[derive(DocFields, Debug, Clone, PartialEq)]
struct ReceiptView {
    #[field(label = "Рахунок на оплату")]
    invoice: Option<AnyDocRef>,
    #[field(label = "Сума, грн")]
    amount_uah: Option<Amount>,
    #[field(label = "Сума")]
    amount: Option<Amount>,
}

/// What the card income date warning reads of an acquiring reimbursement of another module
/// (`mod-cash`): the days of the card operations it reimburses, that is, the days of their fiscal
/// checks.
#[derive(DocFields, Debug, Clone, PartialEq)]
struct AcquiringView {
    #[field(label = "Операції з")]
    period_from: Option<Date>,
    #[field(label = "Операції по")]
    period_to: Option<Date>,
}

/// The quarter of a date: `(year, 1..=4)`.
fn quarter(d: Date) -> (i32, u32) {
    (d.year(), d.month0() / 3 + 1)
}

/// The total of the invoice of a receipt.
#[derive(DocTotals, Debug, Clone, PartialEq)]
struct InvoiceTotalsView {
    #[field(no_meta)]
    total: Option<Amount>,
}

pub struct IncomeCheck;

impl ClosingStep for IncomeCheck {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "fop.income_check"
    }
    fn label(&self) -> &str {
        // A legal entity on the single tax keeps no book of income (абз. 5 п. 296.1 ПКУ): the label
        // is the payer's of either kind.
        "Єдиний податок: перевірка доходу"
    }
    fn order(&self) -> u32 {
        15
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let ctx = cx.read();
        let t = Timeline::load(&ctx, org)?;
        if !active(&t, period) {
            return Ok(StepOutcome::skipped());
        }
        let mut out = StepOutcome::default();
        let (from, to) = (period.first_day(), period.last_day());
        let classified = income::classified_movements(&ctx, org, from, to)?;
        for (f, c) in &classified {
            if t.on(f.moment.date).is_none() {
                continue;
            }
            // A receipt of an unknown nature does not silently become «Інший дохід»: the month does
            // not close until the accountant classifies it.
            if *c == Class::NeedsDecision {
                // saturate: the text of a message: a document without a title is named by its amount
                let title = ctx.document_title(&f.recorder)?.unwrap_or_default();
                out.diagnostics.push(
                    Notice::new(
                        FopNotice::ReceiptNeedsDecision,
                        format!(
                            "Надходження {} грн («{title}») потребує класифікації: невідомо, чи є воно доходом",
                            format::amount(f.amount)
                        ),
                    )
                    .cause("Проводка надходження не каже, що це за кошти: рахунок другого боку не має ролі для книги доходів (п. 292.1 ПКУ — доходом є лише кошти від діяльності; переказ між своїми рахунками, позика, власні кошти доходом не є)")
                    .link(Link::Document { id: f.recorder })
                    .into(),
                );
                continue;
            }
            if let Class::Income(k) = c {
                let overridden = crate::model::overrides::get(&ctx, &f.recorder)?.is_some();
                if *k == IncomeKind::Other && !overridden {
                    // saturate: a document without a title (deleted) shows blank
                    let title = ctx.document_title(&f.recorder)?.unwrap_or_default();
                    out.diagnostics.push(
                        Notice::new(
                            FopNotice::IncomeOther,
                            format!(
                                "Надходження {} грн («{title}») включено до доходу як «інший дохід»",
                                format::amount(f.amount)
                            ),
                        )
                        .cause("Вид операції не визначає, чи є надходження доходом (п. 292.1 ПКУ)")
                        .link(Link::Document { id: f.recorder })
                        .into(),
                    );
                }
            }
        }
        // `ACCOUNT_CREDIT_DATE`: card sales are income on the date the acquirer credits them. When
        // the checks are of another quarter, the ДПС puts the income into the quarter of the checks
        // (ЗІР 107.01.03 № 44181), so the warning names the risk and its tax.
        for (f, c) in &classified {
            if f.nature != MoneyNature::AcquirerCredit || !matches!(c, Class::Income(_)) {
                continue;
            }
            let Some(doc) = ctx.document_opt(&f.recorder)? else {
                continue;
            };
            let view = AcquiringView::read_draft(&doc.header).strict()?;
            let Some(check) = view.period_to.or(view.period_from) else {
                continue;
            };
            let (y, q) = quarter(check);
            if (y, q) == quarter(f.moment.date) {
                continue;
            }
            let rates = crate::model::rates::YearRates::load(&ctx, kernel::Year::of(check))?;
            let tax = t
                .on(check)
                .map(kernel::OnDate::into_value)
                .and_then(|s| match s.normal_class() {
                    RateClass::R3 => Some(rates.rate_vat),
                    RateClass::R5 => Some(rates.rate_novat),
                    RateClass::Fixed
                    | RateClass::R15
                    | RateClass::Double3
                    | RateClass::Double5
                    | RateClass::General
                    | RateClass::Mobilized
                    | RateClass::R2 => None,
                })
                .map(|rate| crate::model::rates::YearRates::tax(f.amount, rate));
            let what = match tax {
                Some(tax) => format!(
                    "єдиний податок {} кварталу {y} року {} і військовий збір {} можуть донарахувати зі штрафом 10 % (п. 123.1 ПКУ) і пенею",
                    roman(q),
                    format::amount(tax),
                    // The levy of the 3rd group is a share of the same income (пп. 2 пп. 1.3,
                    // пп. 1.11 п. 16¹ підрозд. 10 розд. XX ПКУ).
                    format::amount(crate::model::rates::YearRates::tax(
                        f.amount,
                        rates.military_levy_rate
                    ))
                ),
                None => format!(
                    "дохід {} можуть віднести до {} кварталу {y} року",
                    format::amount(f.amount),
                    roman(q)
                ),
            };
            out.diagnostics.push(
                Notice::new(
                    FopNotice::CardIncomeCreditDate,
                    format!(
                        "ДПС вважає датою доходу дату чека (ЗІР 107.01.03 № 44181): {what}"
                    ),
                )
                .cause("За обліковою політикою дохід від продажу з оплатою карткою визнано датою зарахування коштів від еквайра (буква п. 292.6 ПКУ), а фіскальні чеки — іншого кварталу")
                .link(Link::Document { id: f.recorder })
                .into(),
            );
        }
        // A receipt for an invoice smaller than the invoice: a commission may be withheld.
        for (f, c) in &classified {
            if *c != Class::Income(IncomeKind::Sale) {
                continue;
            }
            let Some(doc) = ctx.document_opt(&f.recorder)? else {
                continue;
            };
            // Reads a field of another module's money document (a view by names). Without an
            // invoice there is nothing to compare with; a damaged one is the error of its field.
            let Some(inv) = doc.header.read(ReceiptView::F.invoice)? else {
                continue;
            };
            let Some(inv) = ctx.document_opt(&inv.id())? else {
                continue;
            };
            let total = inv
                .totals
                .read(InvoiceTotalsView::F.total)?
                // saturate: a blank total of the invoice is none
                .unwrap_or_default();
            let view = ReceiptView::read_draft(&doc.header).strict()?;
            let paid = view
                .amount_uah
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                .unwrap_or_default()
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                .max_of(view.amount.unwrap_or_default());
            if total.is_positive() && paid < total && !paid.is_zero() {
                out.diagnostics.push(
                    Notice::new(
                        FopNotice::NetSettlement,
                        format!(
                            "Сума надходження {} грн менша за суму продажу {} грн за рахунком {}",
                            format::amount(paid),
                            format::amount(total),
                            inv.number
                        ),
                    )
                    .cause("Платіжний агент чи маркетплейс міг утримати комісію; доходом є вся сума, яку сплатив покупець (ЗІР 107.01)")
                    .link(Link::Document { id: f.recorder })
                    .into(),
                );
            }
        }
        // A record made by hand before the program booked the sales of a commission agent itself.
        out.diagnostics.extend(
            crate::queries::commission_twice::notices(&ctx, org, from, to)?
                .into_iter()
                .map(Into::into),
        );
        // The book = the money (п. 292.1, 296.1 ПКУ) and the settlements only in money (п. 291.6
        // ПКУ): the rules of the registry `fop.income_book_matches_receipts`,
        // `fop.non_cash_settlement` (one check).
        out.diagnostics.extend(cx.check_rules(
            org,
            period,
            &RuleScope::rules(&[INCOME_BOOK_MATCHES_RECEIPTS, NON_CASH_SETTLEMENT]),
            Gate::Close,
        )?);
        Ok(out)
    }
}

/// The quarter in Roman numerals («IV»).
fn roman(q: u32) -> &'static str {
    match q {
        1 => "I",
        2 => "II",
        3 => "III",
        _ => "IV",
    }
}
