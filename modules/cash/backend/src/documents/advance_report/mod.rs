//! «Авансовий звіт» (`cash.advance_report`): the expenses of an accountable person.
//!
//! * expenses: Дт рахунок рядка (92, 93, 281, …) Кт 372 on the amount without VAT;
//! * input VAT of a row with a supplier: Дт 644 Кт 372 and a `vat_events` (in, shipment) event; the
//!   tax credit waits for the supplier's tax invoice (п. 198.6 ПКУ). A row whose «Документ для
//!   податкового кредиту» is a ticket, a hotel bill, a bill for communications or metered services
//!   (пп. «а» п. 201.11 ПКУ), or a cash receipt within the daily limit without VAT (пп. «б»,
//!   `cash.receipt_vat_credit_daily_limit`), is itself the basis of the credit: Дт 641 Кт 372 and
//!   the event `CREDIT_DOCUMENT`, which the VAT return puts on line 10. A receipt above the limit
//!   waits for a tax invoice (Дт 644), with a warning. A non-payer of VAT has no tax credit
//!   (п. 198.1 ПКУ): its VAT stays in the expense or cost. A seller who is not a VAT payer on the
//!   date of the row's document gives no credit either (ст. 180, п. 198.6, 201.1 ПКУ): the whole
//!   row is the expense, with a warning;
//! * goods on 281: also a `stock` receipt (batch = this report);
//! * per diem: Дт 92 (стаття «Відрядження») Кт 372; the part above the tax-free norm is stored in
//!   `excessPerDiem` for payroll (additional benefit, ПКУ пп. 164.2.11, 170.9.1). The norm
//!   (пп. 170.9.1 ПКУ) is 0,1 of the minimum wage on 1 January for trips within Ukraine
//!   (`cash.per_diem_ua`) and 80 euro a day for trips abroad (`cash.per_diem_abroad_eur`) at the
//!   НБУ rate. Per diem abroad is entered in the currency paid and converted at the НБУ rate on the
//!   rate date (the trip start unless entered);
//! * a row the accountable person paid to a supplier in cash counts toward the cash settlement
//!   limit of the day (п. 6 розд. II Положення НБУ № 148, [`crate::domain::limits`]) unless marked
//!   «Оплачено карткою»;
//! * a row on the supplier settlement accounts (631 / 371) with a supplier and a purchase contract
//!   is a payment to that supplier by the accountable person. Like «Списання з банківського
//!   рахунку», it closes the debt of the contract first (Дт 631), and the rest is an advance issued
//!   (Дт 371), according to the `settlements` balance before the report; the `settlements` register
//!   moves (−);
//! * register `accountable`: an expense (−) of the report total.

pub mod card_terms;
mod meta;
pub mod model;
mod per_diem;
mod posting;
mod validate;

pub mod print {
    pub mod advance_report;
}

pub use model::{AdvanceReportKind, AdvanceReportTotals};
pub use per_diem::{
    Abroad, AbroadDay, AbroadNorm, PER_DIEM_ABROAD_NORM, PerDiem, is_abroad, per_diem,
};

use crate::rules::notices::CashNotice;
use engine::document::{BasedOnCheck, Phase};
use engine::notice::Notice;
use engine::prelude::*;
use engine::settlements::Side;

use engine::accountable::AccountableRecord;
use engine::kinds::{Currency, ExpenseItem};
use engine::typed::{DocDraft, FieldSet, FromBasis, Kind, Remainder, Taken, TypedRow};

use crate::documents::bank_payment::model::BankPayment;
use crate::documents::cash_expense::model::CashExpense;
use crate::documents::money_common::shared::MoneyShared;

use crate::documents::common::{preview_bound, seeded_ref};
use model::{AdvanceReportHeader, ExpenseLine};
use per_diem::NORM_CURRENCY;

/// Whether a row on `account` is a payment to a supplier, that is, on a supplier settlement
/// account: the debt 631 and 632 (a foreign supplier) or the advance issued 371 (Інструкція до
/// Плану рахунків, наказ № 291).
fn is_supplier_settlement(account: &str) -> bool {
    account == Side::Supplier.debt_account(false)
        || account == Side::Supplier.debt_account(true)
        || account == Side::Supplier.advance_account()
}

/// Авансовий звіт.
pub struct AdvanceReport;

/// The expense table ([`model::AdvanceReportTables`]).
const TABLE: &str = model::AdvanceReportTables::F.expenses.name();
const TABLE_LABEL: &str = "Витрати";

fn row_path(i: usize, field: &str) -> String {
    format!("{TABLE}[{i}].{field}")
}

fn row_msg(i: usize, text: &str) -> String {
    format!("{TABLE_LABEL}, рядок {}: {text}", i + 1)
}

impl AdvanceReport {
    /// The employee is the first dimension of the register: one key, a bounded read.
    fn employee_balance(
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        employee: Id,
    ) -> Result<Amount> {
        let r = AccountableRecord::F;
        ctx.key_balance_total_excluding(
            engine::accountable::REGISTER,
            &doc.org,
            preview_bound(doc),
            &engine::registers::RegKey::of(employee),
            &engine::registers::Exclude::recorder(doc.id),
        )?
        .amount(r.amount.name())
    }
}

impl DocumentType for AdvanceReport {
    fn meta(&self) -> DocumentTypeMeta {
        meta::meta()
    }

    /// The report accounts for money issued under report, so «на підставі» offers it only for an
    /// issue of money to the accountable person: the operation of such an issue gives the role
    /// «Підзвітна особа» (`engine::document::party::header_roles`). A payment of dividends, of a
    /// tax, of a salary or to a supplier does not offer it at all.
    fn based_on_check(
        &self,
        ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        let roles = engine::document::party::header_roles(ctx, src)?;
        Ok(
            if roles
                .iter()
                .any(|r| r.code == engine::meta::PartyRole::ACCOUNTABLE_PERSON.code)
            {
                BasedOnCheck::available()
            } else {
                BasedOnCheck::not_applicable(
                    "Авансовий звіт складають на підставі видачі коштів під звіт (вид операції «Видача під звіт»)",
                )
            },
        )
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // В7: the card terms only for a trip ended before 01.04.2023
        card_terms::clear_unused(ctx, doc)?;
        let h = AdvanceReportHeader::F;
        let line = ExpenseLine::F;
        let mut expenses = Amount::ZERO;
        let mut vat = Amount::ZERO;
        for row in doc.rows(TABLE) {
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            expenses += row.read(line.amount)?.unwrap_or(Amount::ZERO);
            // The report's VAT is the tax credit: none from a seller who is not a VAT payer on the
            // date of its document ([`posting::credit_vat`]).
            // saturate: a row without a document date counts as dated the day of the report
            let day = row.read(line.doc_date)?.unwrap_or(doc.date);
            let seller = row.read(line.counterparty)?.map(|r| r.id());
            vat += posting::credit_vat(ctx, seller, day, row.read(line.vat_amount)?)?;
        }
        // «Валюта добових» and «Днів добових» are derived ([`derive_per_diem_currency`],
        // [`derive_per_diem_days`])
        if !is_abroad(doc)? {
            doc.header.unset(h.per_diem_rate_cur);
            doc.header.unset(h.per_diem_rate_date);
            doc.header.unset(h.per_diem_fx_rate);
            doc.header.unset(h.per_diem_norm_cur);
        }
        let pd = per_diem(ctx, doc)?;
        if let Some(a) = &pd.abroad {
            doc.header.write(h.per_diem_rate, pd.rate);
            doc.header
                .write_opt(h.per_diem_fx_rate, a.fx_rate.map(|r| r.rate()));
            // The norm is in euro from 01.01.2017; before that it is in hryvnias, so the euro norm
            // field stays blank and the norm for all the days shows it.
            match a.norm.eur() {
                Some(eur) => doc.header.write_cur(h.per_diem_norm_cur, eur),
                None => doc.header.unset(h.per_diem_norm_cur),
            }
        }
        doc.header.write(h.per_diem_norm, pd.norm);
        doc.header.write(h.per_diem_amount, pd.amount);
        doc.header.write(h.excess_per_diem, pd.excess);
        let total = expenses + pd.amount;
        let mut totals = AdvanceReportTotals {
            expenses: Some(expenses),
            vat: Some(vat),
            per_diem: Some(pd.amount),
            excess_per_diem: Some(pd.excess),
            total: Some(total),
            issued: None,
            remainder: None,
            overspent: None,
        };
        if let Some(employee) = doc.header.read(h.employee)?
            && let Some(issued) =
                engine::unless_refused(Self::employee_balance(ctx, doc, employee.id()))?
        {
            let diff = issued - total;
            totals.issued = Some(issued);
            totals.remainder = Some(diff.max_of(Amount::ZERO));
            totals.overspent = Some((-diff).max_of(Amount::ZERO));
        }
        doc.totals = Row::new();
        totals.write(&mut doc.totals);
        Ok(())
    }

    /// Cash that the accountable person pays to suppliers counts toward the cash settlement limit
    /// of the day (п. 6 розд. II Положення НБУ № 148). The report records a payment that has
    /// already happened, so the excess is a warning whatever the policy mode (unless `off`). A trip
    /// abroad without its dates values the norm of every day at the rates of one date, whereas
    /// пп. 170.9.1 ПКУ takes the rate of each day. These are warnings ([`Phase::Edit`]); the rules
    /// of posting are the invariants of the structure, so there is nothing to withdraw.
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
        if doc.deletion_mark {
            return Ok(());
        }
        if is_abroad(doc)? {
            let pd = per_diem(ctx, doc)?;
            if let Some(a) = &pd.abroad
                && a.one_date
                && pd.amount.is_positive()
            {
                out.notice(
                    Notice::new(
                        CashNotice::PerDiemAbroadOneDate,
                        format!(
                            "Дати відрядження не вказано: норму 80 євро на день пораховано за курсом НБУ на {} для всіх днів, а пп. 170.9.1 ПКУ бере курс кожного дня відрядження — вкажіть дати відрядження",
                            kernel::format_date_ua(a.rate_date)
                        ),
                    )
                    .at(AdvanceReportHeader::F.trip_from.name()),
                );
            }
        }
        // A trip without the per diem filled in: the enterprise's order sets the norm.
        if let Some((field, text)) = per_diem::missing_rate(ctx, doc)? {
            out.notice(Notice::new(CashNotice::PerDiemNotSet, text).at(field));
        }
        Ok(())
    }

    /// The warnings that read other documents of the day (the receipts in the tax credit and the
    /// cash settlement limit) are shown when the document is posted, not in its form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() || doc.deletion_mark {
            return Ok(());
        }
        vat_credit_warnings(ctx, doc, out)?;
        let policy = crate::model::policy::CashPolicy::for_org(ctx, &doc.org, doc.date);
        let Some(policy) = engine::unless_refused(policy)? else {
            return Ok(());
        };
        if policy.cash_limit_control == crate::model::policy::Control::Off {
            return Ok(());
        }
        out.notices(
            crate::queries::limits::document_excesses(ctx, doc)?
                .into_iter()
                .map(|e| Notice::new(CashNotice::CashLimitExceeded, e.message()).at(TABLE)),
        );
        Ok(())
    }

    /// В7: the card terms of the report are shown only for a trip ended before 01.04.2023
    /// ([`card_terms::hide`]).
    fn view(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        out: &mut DocView,
    ) -> Result<()> {
        // For a blank per diem, the message says what to enter and gives the tax-free limit.
        if let Some((field, text)) = per_diem::missing_rate(ctx, doc)? {
            out.state(
                field,
                engine::field_states::FieldState::default().with_hint(text),
            );
        }
        card_terms::hide(ctx, doc, out)
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// Warnings about the tax credit without a tax invoice (п. 201.11 ПКУ): a cash receipt above the
/// daily limit gives no credit and waits for a tax invoice (counted the same way as in posting,
/// [`posting::DailyReceipts`]); if the seller's card has no tax number, the document must bear it
/// (пп. «а», «б»).
fn vat_credit_warnings(ctx: &dyn PostingReads, doc: &Document, out: &mut DocChecks) -> Result<()> {
    if !ctx.is_vat_payer(&doc.org, doc.date)? {
        return Ok(());
    }
    let rows = doc.table(model::AdvanceReportTables::F.expenses)?;
    let mut receipts = posting::DailyReceipts::load(ctx, doc)?;
    let mut over: std::collections::BTreeMap<Date, Amount> = Default::default();
    for (i, row) in rows.iter().enumerate() {
        let Some(vat) = row.vat_amount.filter(|v| v.is_positive()) else {
            continue;
        };
        // A row without a document date counts as dated the day of the report.
        let day = match row.doc_date {
            Some(d) => d,
            None => doc.date,
        };
        // A document without a tax invoice gives the credit only if it bears the seller's tax
        // number (п. 201.11 ПКУ). This warning is shown for a seller without one, including a
        // seller who is not a VAT payer (its card has no ІПН), along with the non-payer warning
        // below.
        if row.vat_document.is_some_and(|k| k.without_invoice()) {
            let card = match row.counterparty {
                Some(cp) => ctx.catalog_item_opt(&cp.id())?,
                None => None,
            };
            if let Some(c) = card {
                let ipn = c
                    .data_draft::<engine::core_catalogs::CounterpartyData>()
                    // saturate(input): `vat_credit_warnings` reads the input of a form, a card or a
                    // draft before it is saved; the generic check of the save names a malformed
                    // field
                    .value
                    .ipn;
                if ipn.as_deref().is_none_or(|n| n.trim().is_empty()) {
                    out.notice(Notice::on(
                        CashNotice::SellerIpnMissing,
                        FieldError::new(
                            row_path(i, ExpenseLine::F.counterparty.name()),
                            row_msg(
                                i,
                                &format!(
                                    "для податкового кредиту без податкової накладної документ має містити податковий номер продавця (п. 201.11 ПКУ): заповніть ІПН у картці контрагента «{}»",
                                    c.name
                                ),
                            ),
                        ),
                    ));
                }
            }
        }
        // A seller who is not a VAT payer gives no credit: the posting keeps the whole amount in
        // the expense ([`posting::credit_vat`]).
        if let Some(c) = posting::non_payer_seller(ctx, row.counterparty.map(|r| r.id()), day)? {
            out.notice(Notice::on(
                CashNotice::SellerNotVatPayer,
                FieldError::new(
                    row_path(i, ExpenseLine::F.vat_amount.name()),
                    row_msg(
                        i,
                        &format!(
                            "постачальник «{}» не є платником ПДВ на {} (картка контрагента): ПДВ {} грн — не податок, податкового кредиту немає (ст. 180, п. 198.6, 201.1 ПКУ), уся сума рядка — у витратах. Якщо продавець зареєстрований платником ПДВ, позначте це в картці контрагента",
                            c.name,
                            kernel::format_date_ua(day),
                            ::print::format::amount(vat),
                        ),
                    ),
                ),
            ));
            continue;
        }
        let Some(kind) = row.vat_document.filter(|k| k.without_invoice()) else {
            continue;
        };
        let net = row.amount - vat;
        if !receipts.credits(kind, day, net) {
            *over.entry(day).or_insert(receipts.used(day)) += net;
        }
    }
    let limit = receipts.limit().map_or_else(String::new, |l| {
        ::print::format::amount(l)
            .trim_end_matches(",00")
            .to_string()
    });
    for (day, net) in over {
        out.notice(
            Notice::new(
                CashNotice::ReceiptsOverDailyLimit,
                format!(
                    "Касові чеки за {} — {} грн без ПДВ, понад {limit} грн за день (пп. «б» п. 201.11 ПКУ): податковий кредит за чеком, що перевищує межу, — лише за податковою накладною (Дт 644)",
                    kernel::format_date_ua(day),
                    ::print::format::amount(net),
                ),
            )
            .at(TABLE),
        );
    }
    Ok(())
}

/// The rule code of the derived «Валюта добових» ([`derive_per_diem_currency`]).
pub(crate) const PER_DIEM_CURRENCY_RULE: &str = "cash.perDiemCurrency";

/// The rule code of the derived «Днів добових» ([`derive_per_diem_days`]).
pub(crate) const PER_DIEM_DAYS_RULE: &str = "cash.perDiemDays";

/// The derived «Валюта добових»: for a trip abroad it is the euro, the currency of the norm of
/// пп. 170.9.1 ПКУ (80 євро), until the accountant chooses the currency paid. A trip within Ukraine
/// has none.
pub(crate) fn derive_per_diem_currency(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let h = AdvanceReportHeader::F;
    let abroad = scope
        .header
        .read(h.trip_kind)
        // saturate(input): a blank or malformed trip kind in a draft means a trip within Ukraine;
        // the header check reports a malformed one
        .ok()
        .flatten()
        == Some(model::TripKind::Abroad);
    if !abroad {
        return Ok(Some(Value::Null));
    }
    let reads: &dyn engine::BoundedReads = ctx;
    Ok(reads
        .catalog_by_code(Currency::CODE, NORM_CURRENCY.as_str())?
        .map(|eur| Value::String(eur.id.to_string())))
}

/// The derived «Днів добових»: the days of the trip, both ends included, until the
/// accountant enters others (the order of the trip may count fewer); none without the dates.
pub(crate) fn derive_per_diem_days(
    _ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let h = AdvanceReportHeader::F;
    let (from, to) = (
        // saturate(input): a malformed date of a draft is none; the check of the field reports it
        scope.header.read(h.trip_from).ok().flatten(),
        // saturate(input): a malformed date of a draft is none; the check of the field reports it
        scope.header.read(h.trip_to).ok().flatten(),
    );
    Ok(Some(match (from, to) {
        (Some(from), Some(to)) if to >= from => {
            engine::typed::FieldValue::write_value(&kernel::Days::between(from, to))
        }
        _ => Value::Null,
    }))
}

/// An «Авансовий звіт» created на підставі an issue of money to the accountable person takes the
/// employee from the issue.
fn from_issue(issue: &Document, doc: &mut Document) -> Result<()> {
    if let Some(employee) = MoneyShared::of(issue)?.employee {
        doc.header.write(AdvanceReportHeader::F.employee, employee);
    }
    Ok(())
}

/// «Авансовий звіт» на підставі «Видатковий касовий ордер» ([`from_issue`]).
impl FromBasis<CashExpense> for AdvanceReportKind {
    fn from_basis(
        basis: &DocDraft<CashExpense>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        from_issue(&basis.doc, doc)?;
        Ok(taken.whole())
    }
}

/// «Авансовий звіт» на підставі «Списання з банківського рахунку» ([`from_issue`]).
impl FromBasis<BankPayment> for AdvanceReportKind {
    fn from_basis(
        basis: &DocDraft<BankPayment>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        from_issue(&basis.doc, doc)?;
        Ok(taken.whole())
    }
}

/// The rule for the per diem's expense item (the part `analytics.expense_item` of «Рахунок витрат
/// на добові», whose account is typed, 92 by default). It gives «Добові» of the chart once the
/// address has its account.
pub const PER_DIEM_ITEM_RULE: &str = "cash.perDiemItem";

/// [`PER_DIEM_ITEM_RULE`].
pub(crate) fn derive_per_diem_item(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<serde_json::Value>> {
    // The item goes only into an address that has its account (92 by default, the default of the
    // field on `doc.new` and on save): an item alone would be an address without an account.
    let has_account = scope
        .value(AdvanceReportHeader::F.per_diem_expense)
        .and_then(|a| a.get(engine::meta::ADDRESS_ACCOUNT))
        .is_some_and(|a| !engine::meta::derived::blank(a));
    if !has_account {
        return Ok(None);
    }
    Ok(
        seeded_ref::<ExpenseItem>(ctx, ExpenseItem::PER_DIEM.code())?
            .map(|item| serde_json::Value::String(item.id().to_string())),
    )
}
