//! What «Касова книга» (`cash.book`) and «Виписка банку» (`cash.bank_statement`) share: the book of
//! one money holder's movements.
//!
//! Both are built from the `cash` register: an opening balance, days with movements and a closing
//! balance. Each day is a group row with the day's opening balance, receipts, expenses and closing
//! balance, and its children are the documents, with drill-down to each. Amounts are in the
//! holder's currency, with hryvnia equivalents added for currency holders.
//!
//! Every movement of the `cash` register is shown, whatever module recorded it (the Z-report of
//! mod-retail receives the day's cash proceeds on the shop's cash desk), because under Положення
//! НБУ № 148 (п. 39 розд. IV) every receipt and expense of the cash desk is recorded in the cash
//! book. The «Номер документа» of such a document is the cash order number it reserved
//! ([`engine::cash::orders`]), otherwise its own number.

use std::collections::BTreeMap;

use engine::accounting::reports::{AccountCard, AccountCardParams, PeriodParams};
use engine::kinds::{BankAccount, CashDesk, Organization};
use engine::prelude::*;
use engine::report::{ColumnKey, ColumnKind, period_subtitle};
use engine::typed::{FieldSet, Ref, ReportParams, SubcontoValue, TypedRow};
use kernel::CurAmount;

use engine::cash::{CashRecord, Holder, HolderKind, book_number};

use crate::documents::currency_purchase::model::CurrencyPurchaseHeader;
use crate::documents::money_common::shared::MoneyShared;

/// The movements of a document in the book: in the currency of the holder (hryvnias for a
/// hryvnia holder) and in hryvnias.
struct Line {
    doc: Id,
    moment: Moment,
    cur_in: CurAmount,
    cur_out: CurAmount,
    uah_in: Amount,
    uah_out: Amount,
}

/// The columns of a book (and the totals with the same keys): the cells that the print form
/// «Вкладний аркуш касової книги» reads back.
pub(super) static DATE: ColumnKey<Date> = ColumnKey::flow("date");
pub(super) static NUMBER: ColumnKey<String> = ColumnKey::flow("number");
pub(super) static DOCUMENT: ColumnKey<String> = ColumnKey::flow("document");
pub(super) static PARTNER: ColumnKey<String> = ColumnKey::flow("partner");
static PURPOSE: ColumnKey<String> = ColumnKey::flow("purpose");
pub(super) static CORR_ACCOUNT: ColumnKey<String> = ColumnKey::flow("corrAccount");
/// The labels of the columns the print form reads back (the errors of a cell name them).
pub(super) const NUMBER_LABEL: &str = "Номер документа";
pub(super) const CASH_PARTNER_LABEL: &str = "Від кого отримано / кому видано";
pub(super) const CORR_ACCOUNT_LABEL: &str = "Кор. рахунок";
pub(super) static RECEIPT: ColumnKey<Amount> = ColumnKey::flow("receipt");
pub(super) static EXPENSE: ColumnKey<Amount> = ColumnKey::flow("expense");
/// The balance after each document and at the end of each day: a state, shown at zero too.
pub(super) static BALANCE: ColumnKey<Amount> = ColumnKey::state("balance");
static RECEIPT_UAH: ColumnKey<Amount> = ColumnKey::flow("receiptUah");
static EXPENSE_UAH: ColumnKey<Amount> = ColumnKey::flow("expenseUah");
/// The totals without a column.
static OPENING: ColumnKey<Amount> = ColumnKey::state("opening");
static CLOSING: ColumnKey<Amount> = ColumnKey::state("closing");
static RECEIPT_DOCS: ColumnKey<i64> = ColumnKey::flow("receiptDocs");
static EXPENSE_DOCS: ColumnKey<i64> = ColumnKey::flow("expenseDocs");

/// The parameters of «Касова книга»: the organization, the cash desk and the period.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct CashBookParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Каса", auto_fill)]
    pub cash_desk: Ref<CashDesk>,
    #[field(label = "Початок періоду")]
    pub from: Date,
    #[field(label = "Кінець періоду")]
    pub to: Date,
}

/// The parameters of «Виписка банку»: the organization, the bank account and the period.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct BankStatementParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Банківський рахунок", auto_fill)]
    pub bank_account: Ref<BankAccount>,
    #[field(label = "Початок періоду")]
    pub from: Date,
    #[field(label = "Кінець періоду")]
    pub to: Date,
}

/// What a book reads of its parameters: the period (checked: it does not start after it ends)
/// and the holder.
pub(super) struct BookOf {
    pub period: PeriodParams,
    pub from: Date,
    pub to: Date,
    pub holder: Id,
}

impl BookOf {
    fn new(org: Ref<Organization>, holder: Id, from: Date, to: Date) -> Result<Self> {
        let period = PeriodParams { org, from, to };
        let (from, to) = period.range()?;
        Ok(BookOf {
            period,
            from,
            to,
            holder,
        })
    }

    /// The parameters of «Касова книга».
    pub fn cash(params: &Value) -> Result<Self> {
        let p = CashBookParams::from_params(params)?;
        Self::new(p.org, p.cash_desk.id(), p.from, p.to)
    }

    /// The parameters of «Виписка банку».
    pub fn bank(params: &Value) -> Result<Self> {
        let p = BankStatementParams::from_params(params)?;
        Self::new(p.org, p.bank_account.id(), p.from, p.to)
    }

    pub fn org(&self) -> Id {
        self.period.org()
    }
}

/// Movements of a holder in a period, merged per document.
fn lines(ctx: &ReadCtx<'_>, org: &Id, h: &Holder, from: Date, to: Date) -> Result<Vec<Line>> {
    let q = MovementQuery::new(engine::cash::REGISTER, *org)
        .filter(h.cash_filter())
        .after(MomentBound::start_of_day(from))
        .through(MomentBound::end_of_day(to));
    let currency = kernel::Currency::parse(&h.currency).map_err(|e| {
        Error::internal(format!("валюта «{}» картки «{}»: {e}", h.currency, h.name))
    })?;
    let mut by_doc: BTreeMap<(Moment, Id), Line> = BTreeMap::new();
    for m in ctx.movements(&q)? {
        let line = by_doc.entry((m.moment, m.recorder_id)).or_insert(Line {
            doc: m.recorder_id,
            moment: m.moment,
            cur_in: CurAmount::zero(currency),
            cur_out: CurAmount::zero(currency),
            uah_in: Amount::ZERO,
            uah_out: Amount::ZERO,
        });
        let (cur, uah) = (
            CurAmount::new(m.row.amount(CashRecord::F.cur_amount.name())?, currency),
            m.row.amount(CashRecord::F.amount.name())?,
        );
        let add = |a: CurAmount| {
            a.checked_add(cur)
                .map_err(|e| Error::internal(e.to_string()))
        };
        if m.sign > 0 {
            line.cur_in = add(line.cur_in)?;
            line.uah_in += uah;
        } else {
            line.cur_out = add(line.cur_out)?;
            line.uah_out += uah;
        }
    }
    Ok(by_doc.into_values().collect())
}

/// Accounts corresponding to the holder's account in a document's entries.
fn corr_accounts(ctx: &ReadCtx<'_>, doc: &Id, h: &Holder) -> Result<String> {
    let mut out: Vec<String> = Vec::new();
    let holder_id = h.id.to_string();
    for e in ctx.recorder_entries(doc)? {
        let e = e.entry;
        let corr: String = if e.dr == h.gl && e.dr_sub[0].as_deref() == Some(holder_id.as_str()) {
            e.cr.into()
        } else if e.cr == h.gl && e.cr_sub[0].as_deref() == Some(holder_id.as_str()) {
            e.dr.into()
        } else {
            continue;
        };
        if !out.contains(&corr) {
            out.push(corr);
        }
    }
    Ok(out.join(", "))
}

/// Who the money came from or went to, as the document records it: the person of a cash order,
/// otherwise the party of the module's money documents. The fields with the same keys in another
/// module's document that moves `cash` (the deal party) count too.
fn partner(ctx: &ReadCtx<'_>, doc: &Document) -> Result<String> {
    let f = MoneyShared::F;
    for field in [f.received_from, f.issued_to] {
        if let Some(s) = doc.header.opt_text_at(field)? {
            return Ok(s);
        }
    }
    for (key, label) in [
        (f.counterparty.name(), f.counterparty.label()),
        (f.employee.name(), f.employee.label()),
        (f.target_bank_account.name(), f.target_bank_account.label()),
        (f.tax.name(), f.tax.label()),
        (
            CurrencyPurchaseHeader::F.currency_account.name(),
            CurrencyPurchaseHeader::F.currency_account.label(),
        ),
    ] {
        if let Some(id) = doc.header.opt_text_of(key, label)? {
            return ctx.repr(&id);
        }
    }
    Ok(String::new())
}

/// A book: its title and the kind of its holder.
pub(super) struct Book {
    pub title: &'static str,
    pub kind: HolderKind,
}

/// Builds a holder's book for a period.
pub(super) fn run_book(ctx: &ReadCtx<'_>, p: &BookOf, book: &Book) -> Result<ReportResult> {
    let (org, from, to) = (p.org(), p.from, p.to);
    let h = Holder::load(ctx, book.kind, &org, engine::cash::HolderRef::new(p.holder))?;
    let foreign = h.is_foreign();
    let mut columns = vec![
        DATE.column("Дата"),
        NUMBER.column(NUMBER_LABEL),
        DOCUMENT.column("Документ"),
        PARTNER.column(if book.kind == HolderKind::Cash {
            CASH_PARTNER_LABEL
        } else {
            "Контрагент"
        }),
    ];
    if book.kind == HolderKind::Bank {
        columns.push(Column::of_kind(
            PURPOSE.key(),
            "Призначення платежу",
            ColumnKind::Text,
        ));
    }
    columns.extend([
        CORR_ACCOUNT.column(CORR_ACCOUNT_LABEL),
        RECEIPT.column("Надходження"),
        EXPENSE.column("Видаток"),
        BALANCE.column("Залишок"),
    ]);
    if foreign {
        columns.extend([
            RECEIPT_UAH.column("Надходження, грн"),
            EXPENSE_UAH.column("Видаток, грн"),
        ]);
    }
    let subtitle = format!(
        "{} — {}{}",
        h.name,
        period_subtitle(from, to),
        if foreign {
            format!(", валюта {}", h.currency)
        } else {
            String::new()
        }
    );
    let mut r = ReportResult::new(book.title, subtitle, columns);
    let opening = ctx.balance_total(
        engine::cash::REGISTER,
        &org,
        MomentBound::start_of_day(from),
        &h.cash_filter(),
    )?;
    let mut balance = opening.amount(CashRecord::F.cur_amount.name())?;
    // The drill-down to «Картка рахунку» of the holder's account, with the holder as its first
    // subconto.
    let account_drill = {
        let mut row = Row::new();
        p.period.write(&mut row);
        row.write(
            AccountCardParams::F.account,
            engine::typed::Account::parse(&h.gl, &ctx.chart()?)?,
        );
        row.write(AccountCardParams::F.sub1, SubcontoValue::Ref(h.id));
        Drill::report(AccountCard::CODE, Value::Object(row))
    };
    r.rows.push(
        ReportRow::new(0)
            .style(RowStyle::Total)
            .put(&DOCUMENT, &"Залишок на початок періоду".to_string())
            .put(&BALANCE, &balance)
            .drill(&BALANCE, account_drill.clone()),
    );
    let mut days: BTreeMap<Date, Vec<Line>> = BTreeMap::new();
    for l in lines(ctx, &org, &h, from, to)? {
        days.entry(l.moment.date).or_default().push(l);
    }
    let (mut total_in, mut total_out, mut total_uah_in, mut total_uah_out) =
        (Amount::ZERO, Amount::ZERO, Amount::ZERO, Amount::ZERO);
    let mut docs_in = 0i64;
    let mut docs_out = 0i64;
    for (day, day_lines) in days {
        let day_open = balance;
        let mut group = ReportRow::new(0).style(RowStyle::Group).put(&DATE, &day);
        let (mut d_in, mut d_out) = (Amount::ZERO, Amount::ZERO);
        for l in day_lines {
            let doc = ctx.document(&l.doc)?;
            let (cur_in, cur_out) = (l.cur_in.amount(), l.cur_out.amount());
            balance += cur_in - cur_out;
            d_in += cur_in;
            d_out += cur_out;
            total_uah_in += l.uah_in;
            total_uah_out += l.uah_out;
            if l.cur_in.is_positive() {
                docs_in += 1;
            }
            if l.cur_out.is_positive() {
                docs_out += 1;
            }
            let label = ctx
                .app()
                .document_meta(&doc.doc_type)
                .map(|m| m.label.clone())
                .unwrap_or_else(|| doc.doc_type.clone());
            let drill = Drill::document(doc.id);
            let mut row = ReportRow::new(1)
                .put(&DATE, &doc.date)
                .put(&NUMBER, &book_number(&doc)?)
                .put(&DOCUMENT, &label)
                .put(&PARTNER, &partner(ctx, &doc)?)
                .put(&CORR_ACCOUNT, &corr_accounts(ctx, &doc.id, &h)?)
                .put(&RECEIPT, &cur_in)
                .put(&EXPENSE, &cur_out)
                .put(&BALANCE, &balance)
                .drill_row(
                    &DOCUMENT,
                    &[NUMBER.key(), PARTNER.key(), RECEIPT.key(), EXPENSE.key()],
                    &drill,
                );
            if book.kind == HolderKind::Bank {
                // The purpose of a money document of any module that moves `cash` (under the key of
                // this module's money documents); blank if there is none.
                let purpose = doc.header.read(MoneyShared::F.purpose)?;
                // saturate: a document without a purpose has a blank cell
                row = row.put(&PURPOSE, &purpose.unwrap_or_default());
            }
            if foreign {
                row = row
                    .put(&RECEIPT_UAH, &l.uah_in)
                    .put(&EXPENSE_UAH, &l.uah_out);
            }
            group = group.child(row);
        }
        total_in += d_in;
        total_out += d_out;
        group = group
            .put(
                &DOCUMENT,
                &format!(
                    "{}: залишок на початок дня {}",
                    kernel::format_date_ua(day),
                    print::format::amount(day_open)
                ),
            )
            .put(&RECEIPT, &d_in)
            .put(&EXPENSE, &d_out)
            .put(&BALANCE, &balance);
        r.rows.push(group);
    }
    r.rows.push(
        ReportRow::new(0)
            .style(RowStyle::Total)
            .put(&DOCUMENT, &"Обороти за період".to_string())
            .put(&RECEIPT, &total_in)
            .put(&EXPENSE, &total_out),
    );
    r.rows.push(
        ReportRow::new(0)
            .style(RowStyle::Total)
            .put(&DOCUMENT, &"Залишок на кінець періоду".to_string())
            .put(&BALANCE, &balance)
            .drill(&BALANCE, account_drill),
    );
    r.totals.put(
        OPENING.key(),
        opening.amount(CashRecord::F.cur_amount.name())?,
    );
    r.totals.put(RECEIPT.key(), total_in);
    r.totals.put(EXPENSE.key(), total_out);
    r.totals.put(CLOSING.key(), balance);
    r.totals.put(RECEIPT_DOCS.key(), docs_in);
    r.totals.put(EXPENSE_DOCS.key(), docs_out);
    if foreign {
        r.totals.put(RECEIPT_UAH.key(), total_uah_in);
        r.totals.put(EXPENSE_UAH.key(), total_uah_out);
    }
    Ok(r)
}
