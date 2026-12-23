//! What «Прибутковий касовий ордер» (КО-1, `documents/cash.receipt/print/`) and «Видатковий касовий
//! ордер» (КО-2, `documents/cash.expense/print/`) share: the cash desk, the corresponding accounts
//! of the cash account, and the person, basis and amounts of the order.
//!
//! Layout source: typical forms № КО-1 and № КО-2, додатки 2 і 3 до Положення про ведення касових
//! операцій у національній валюті в Україні (постанова Правління НБУ від 29.12.2017 № 148; пункти
//! 25, 26 розділу III). Mandatory details of Art. 9 of Law 996-XIV: the title, number and date; the
//! organization with its ЄДРПОУ code; the corresponding accounts and the amount in figures and in
//! words; the person; the basis; and the positions, names and places to sign of the chief
//! accountant, the director (КО-2) and the cashier.
//!
//! The table rows are the cash account's corresponding accounts in the document's entries (stored
//! if posted, planned for a draft): a payment split into debt and advance prints two rows (e.g. 361
//! and 681).

use engine::prelude::*;
use print::{format, words};

use super::common::{amount_parts, cashier, employee, first_of};
use crate::documents::cash_expense::model::CashExpenseHeader;
use crate::documents::cash_receipt::model::CashReceiptHeader;
use crate::documents::money_common::shared::{MoneyShared, amount_of};
use crate::documents::money_common::vat_in_amount;
use crate::documents::{CASH_EXPENSE, CASH_RECEIPT};
use crate::model::ops::Direction;
use engine::cash::{Holder, HolderKind, default_cash_gl};
use engine::typed::{Currencies, FieldSet};
use kernel::{CurAmount, Currency, FxRate};

/// One correspondence of the cash account.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Leg {
    pub account: String,
    pub amount: Amount,
}

/// The cash desk of a document: GL account, currency and cashier (defaults for a draft without
/// a cash desk).
pub(crate) struct Desk {
    pub gl: String,
    pub currency: Currency,
    pub cashier: engine::kernel::SignatoryName,
}

fn desk(ctx: &PrintCtx<'_>, doc: &Document) -> Result<Desk> {
    // The amount is in the currency of the desk: read with the currencies.
    let desk = crate::documents::money_common::shared::CashAmount::read_draft_in(
        &doc.header,
        &engine::typed::Currencies::of(ctx),
    )
    .strict()?
    .cash_desk;
    match desk {
        Some(r) => {
            let h = Holder::of_doc(ctx, HolderKind::Cash, doc)?;
            Ok(Desk {
                gl: h.gl.clone(),
                // saturate: a desk without a currency is a hryvnia desk
                currency: h.currency_code().unwrap_or(Currency::UAH),
                cashier: cashier(ctx, &r.id(), doc.date)?,
            })
        }
        None => Ok(Desk {
            gl: default_cash_gl(false).to_string(),
            currency: Currency::UAH,
            cashier: engine::kernel::SignatoryName::BLANK,
        }),
    }
}

/// Returns the corresponding accounts of the cash account `gl` in the document's entries with their
/// amounts (in the cash desk currency), merged per account in entry order. Without entries (a draft
/// that cannot be posted yet), returns one row with the header's corresponding account.
pub(crate) fn cash_legs(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    gl: &str,
    foreign: bool,
    direction: Direction,
) -> Result<Vec<Leg>> {
    let incoming = direction == Direction::In;
    let mut legs: Vec<Leg> = Vec::new();
    for e in ctx.document_entries(doc)? {
        let corr = if incoming && e.dr == gl {
            e.cr.clone()
        } else if !incoming && e.cr == gl {
            e.dr.clone()
        } else {
            continue;
        };
        // A currency cash desk counts the cash issued (received) in its currency. An entry of the
        // exchange difference (Дт 945 / Кт 714 with 302, nothing in the currency) only revalues the
        // hryvnia equivalent and moves no cash, so it is not a row of the order.
        let amount = if foreign {
            match e.cur_amount {
                Some(cur) if !cur.is_zero() => cur.amount(),
                _ => continue,
            }
        } else {
            e.amount
        };
        match legs.iter_mut().find(|l| l.account == corr) {
            Some(l) => l.amount += amount,
            None => legs.push(Leg {
                account: corr,
                amount,
            }),
        }
    }
    if legs.is_empty() {
        let s = if incoming {
            &CASH_RECEIPT
        } else {
            &CASH_EXPENSE
        };
        legs.push(Leg {
            account: MoneyShared::of(doc)?
                .corr_account
                .map(|a| a.code().to_string())
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                .unwrap_or_default(),
            // saturate: a blank field of a draft prints as zero, as the form shows it
            amount: amount_of(ctx, s, doc)?.map_or(Amount::ZERO, CurAmount::amount),
        });
    }
    Ok(legs)
}

/// Common data of both orders.
pub(crate) struct Order {
    pub org: Party,
    pub desk: Desk,
    pub legs: Vec<Leg>,
    /// In the currency of the cash desk.
    pub total: CurAmount,
    /// The VAT inside `total`, in the currency of the cash desk.
    pub vat: CurAmount,
    /// VAT in hryvnias: the document's tax amount (`vatAmount`).
    pub vat_uah: Amount,
    /// For a currency cash desk, the document's NBU rate and the hryvnia equivalent of `total`;
    /// `None` for a hryvnia cash desk or a draft without the rate.
    pub fx: Option<(FxRate, Amount)>,
    /// The person: «Прийнято від» / «Видати».
    pub person: String,
    pub basis: String,
    pub attachment: String,
}

pub(crate) fn order(ctx: &PrintCtx<'_>, doc: &Document, direction: Direction) -> Result<Order> {
    let incoming = direction == Direction::In;
    let org = ctx.organization(&doc.org, doc.date)?;
    let desk = desk(ctx, doc)?;
    let foreign = desk.currency.is_foreign();
    let legs = cash_legs(ctx, doc, &desk.gl, foreign, direction)?;
    let s = if incoming {
        &CASH_RECEIPT
    } else {
        &CASH_EXPENSE
    };
    // saturate: a blank field of a draft prints as zero, as the form shows it
    let total = amount_of(ctx, s, doc)?.unwrap_or(CurAmount::zero(desk.currency));
    let m = MoneyShared::of(doc)?;
    // Reads the person and the attachment from the header of the order's type (КО-1 «Прийнято від»,
    // КО-2 «Видати»).
    let currencies = Currencies::of(ctx);
    let (person_entered, attachment) = if incoming {
        let r = CashReceiptHeader::read_draft_in(&doc.header, &currencies)
            .strict()?
            .requisites;
        (r.received_from, r.attachment)
    } else {
        let r = CashExpenseHeader::read_draft_in(&doc.header, &currencies)
            .strict()?
            .requisites;
        (r.issued_to, r.attachment)
    };
    let counterparty = match m.counterparty {
        Some(r) => ctx.party(&r.id(), doc.date)?.full_name,
        None => String::new(),
    };
    let person = first_of([
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        person_entered.unwrap_or_default(),
        employee(ctx, m.employee)?.name,
        counterparty,
    ]);
    let op = s.op_of(doc)?;
    // saturate: a blank text field of a draft prints blank, to be filled in by hand
    let op_label = op.map(|o| o.label().to_string()).unwrap_or_default();
    let basis = first_of([
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        m.basis.clone().unwrap_or_default(),
        doc.comment.clone(),
        op_label,
    ]);
    // The VAT inside the order amount, in the cash desk currency. `vatAmount` is the tax in
    // hryvnias, so it must not be printed with the currency of the desk.
    // saturate: a blank field of a draft prints as zero, as the form shows it
    let vat_uah = m.vat_amount.unwrap_or(Amount::ZERO);
    let vat = if foreign {
        vat_in_amount(ctx, doc, op, total)?
    } else {
        CurAmount::uah(vat_uah)
    };
    let fx = match (m.tail.rate, m.tail.amount_uah) {
        (Some(rate), Some(uah)) if foreign => {
            // saturate: a rate that is not positive prints no rate
            FxRate::entered(desk.currency, rate).ok().map(|r| (r, uah))
        }
        _ => None,
    };
    Ok(Order {
        org,
        desk,
        legs,
        total,
        vat,
        vat_uah,
        fx,
        person,
        basis,
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        attachment: attachment.unwrap_or_default(),
    })
}

impl Order {
    pub(crate) fn words(&self) -> String {
        words::words(self.total)
    }

    /// «у т. ч. ПДВ: двісті гривень 00 копійок»; for a currency cash desk, the VAT in its currency
    /// with the tax in hryvnias beside it: «у т. ч. ПДВ: 200,00 USD (8 250,00 грн)». The VAT line
    /// is an additional detail of the order (Закон № 996-XIV ст. 9 ч. 2).
    pub(crate) fn vat_words(&self) -> String {
        if !self.vat.is_positive() {
            return String::new();
        }
        if self.foreign() {
            return format!(
                "у т. ч. ПДВ: {} {} ({} грн)",
                format::amount(self.vat.amount()),
                self.desk.currency,
                format::amount(self.vat_uah)
            );
        }
        words::vat_words(self.vat)
    }

    fn foreign(&self) -> bool {
        self.desk.currency.is_foreign()
    }

    /// For a currency cash desk: «Курс НБУ 41,2500 грн за 1 USD, еквівалент у гривні 49 500,00
    /// грн», that is, the currency cash received (issued) and its equivalent in hryvnias (П(С)БО 21
    /// п. 5; the position of the ДПС, known second-hand; scenario
    /// `cash/currency-money-documents-vat-in-document-currency`). Empty for a hryvnia cash desk and
    /// for a draft without the rate.
    pub(crate) fn fx_text(&self) -> String {
        match self.fx {
            Some((rate, uah)) => format!(
                "Курс НБУ {} грн за 1 {}, еквівалент у гривні {} грн",
                format::rate(rate.rate()),
                self.desk.currency,
                format::amount(uah)
            ),
            None => String::new(),
        }
    }

    /// The corner text of the form. For a hryvnia cash desk it is the typical form of Положення НБУ
    /// № 148 (`lines` of its додаток, `code`). For a currency cash desk it is «Форма № КО-1 (за
    /// зразком типової форми № КО-1)»: the Положення covers only the national currency (розд. I
    /// п. 1), so the currency order is a separate form modelled on the typical one (as with the
    /// forms ОЗ).
    pub(crate) fn form_ref(&self, lines: &[&str], code: &str) -> (Vec<String>, String) {
        if self.foreign() {
            return (
                vec![
                    format!("Форма № {code}"),
                    format!("(за зразком типової форми № {code})"),
                ],
                String::new(),
            );
        }
        (
            lines.iter().map(|l| l.to_string()).collect(),
            format!("Типова форма № {code}"),
        )
    }

    /// `1 200 грн 00 коп.` (`1 200 USD 00 ц.` for a currency cash desk).
    pub(crate) fn figures(&self) -> String {
        let (units, cents) = amount_parts(self.total.amount());
        if self.desk.currency.is_uah() {
            format!("{units} грн {cents} коп.")
        } else {
            format!("{units} {} {cents} ц.", self.desk.currency)
        }
    }

    pub(crate) fn sum_title(&self) -> String {
        if self.desk.currency.is_uah() {
            String::new()
        } else {
            format!(", {}", self.desk.currency)
        }
    }
}
