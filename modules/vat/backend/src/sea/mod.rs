//! The registration limit of the VAT electronic administration system (СЕА ПДВ, ПКУ п. 200¹.3):
//! `ΣНакл = ΣНаклОтр + ΣМитн + ΣПопРах + ΣОвердрафт − ΣНаклВид − ΣВідшкод − ΣПеревищ`.
//!
//! * `opening`: ΣНакл at the date of the opening balances entered in the wizard «Нове підприємство»
//!   (`draft.modules.vat.seaBalance`, the figure of the electronic cabinet). The formula of
//!   п. 200¹.3 accumulates from the registration as a payer, so an organization that starts its
//!   accounting in the program continues from that amount; it counts from its date on, and the
//!   components below add the operations kept in the program;
//! * `incoming`: VAT of registered incoming tax invoices and adjustments (increases add, decreases
//!   subtract) by the ERPN registration date;
//! * `customs`: VAT paid at customs by customs declarations (register `trade.customs_vat`, plus
//!   legacy entries Dt 641 Ct 377 of other documents), see [`crate::queries::customs`];
//! * `topups`: ΣПопРах, the transfers to a СЕА ПДВ bank account from other own accounts (entries Dt
//!   31x (СЕА account) Ct 31x (other account)) less the money returned from it to them (Dt 31x
//!   (other account) Ct 31x (СЕА account)). П. 200¹.6 ПКУ, абз. 3: the sum that the payer's
//!   application asks to transfer to the account in a bank lowers ΣПопРах. The law lowers it when
//!   the application is filed (with the return); the program keeps no such application and takes the
//!   day of the transfer. Each transfer is one entry, whichever document books it. Money from the
//!   budget (Dt 31x Ct 641, пп. «г» п. 200¹.4) is no top-up from an own account. A СЕА account is a `bank_account` catalog item whose
//!   `kind` is one of [`SEA_KINDS`];
//! * `outgoing`: VAT of tax invoices and increasing adjustments registered in the ERPN minus
//!   decreasing adjustments registered by buyers (the tax invoices of type 14 of the recipient of a
//!   nonresident's services and their adjustments give the same tax credit: they are both in
//!   ΣНаклОтр and in ΣНаклВид, п. 200¹.3 ПКУ, and are left out);
//! * `overdraft`: ΣОвердрафт, the average monthly VAT declared payable (line 18) and paid in the
//!   last 12 reporting months. П. 200¹.3 ПКУ and п. 9 Порядку № 569 recalculate it once a quarter
//!   («щокварталу (протягом перших шести робочих днів такого кварталу)») by the sums declared and
//!   paid «станом на дату такого перерахунку», so it is fixed for the whole quarter on its
//!   recalculation day. The program takes the first day of the quarter ([`recalculation_day`];
//!   which of the six working days the DPS uses is «(перевірити)»). On that day it takes the 12
//!   months before the quarter, only those whose return is due by the day (a later month is not
//!   declared yet), each counted with the part of its line 18 covered by the payments to the budget
//!   (Dt 641 «ПДВ» Ct 30x/31x) made through the day, oldest liabilities first; the sum is divided
//!   by 12. A payment made after the day counts from the next quarter. A payer registered less than
//!   12 reporting months gets no ΣОвердрафт until the quarter after the one in which the
//!   registration reaches 12 reporting months (the same paragraph of п. 200¹.3;
//!   [`overdraft_from`]). This applies when the date of the registration is known (the core
//!   «Податковий статус», [`registration_date`]);
//! * `refund`: ΣВідшкод, line 20.2 of the filed revisions of the VAT returns (returns and
//!   clarifying calculations) exported through the date, every period with its latest revision (the
//!   program takes the day of the export as the day the DPS received it, «(перевірити)»);
//! * `excess`: ΣПеревищ, the excess of the declared liabilities over the liabilities of the
//!   registered documents: VAT of the tax invoices and increasing adjustments, in the months whose
//!   return is due (20 days after the month), that are not registered by the date.

use std::collections::HashSet;

use chrono::{Datelike, NaiveDate};
use engine::acc;
use engine::prelude::*;
use engine::typed::TypedRow;
use schemars::JsonSchema;
use serde::Serialize;

use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::documents::{INCOMING, INCOMING_ADJUSTMENT, TAX_ADJUSTMENT, TAX_INVOICE};
use crate::model::codes::AdjustmentKind;
use crate::model::norms::{OVERDRAFT_MONTHS, OVERDRAFT_NEW_PAYER_MONTHS};
use crate::model::reasons::ReasonType;

/// `bank_account.kind` values that denote a СЕА ПДВ account.
pub const SEA_KINDS: &[&str] = &["VAT"];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "VatSeaComponents")]
pub struct SeaComponents {
    pub opening: Amount,
    pub incoming: Amount,
    pub customs: Amount,
    pub topups: Amount,
    pub overdraft: Amount,
    pub outgoing: Amount,
    pub refund: Amount,
    pub excess: Amount,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "VatSeaBalance")]
pub struct SeaBalance {
    pub balance: Amount,
    pub components: SeaComponents,
}

/// Ids of the СЕА ПДВ bank accounts of an organization (empty when the cash module that defines
/// `bank_account` is not installed).
pub fn sea_accounts(ctx: &dyn PostingReads, org: &Id) -> Result<HashSet<String>> {
    let Some(meta) = ctx.app().catalog_meta("bank_account") else {
        return Ok(HashSet::new());
    };
    let org_filter = if meta.org_scoped { Some(org) } else { None };
    let mut out = HashSet::new();
    for i in ctx.catalog_items("bank_account", org_filter)? {
        if is_sea_account(&i.data)? {
            out.insert(i.id.to_string());
        }
    }
    Ok(out)
}

/// Whether the bank account card data describes an account of СЕА ПДВ (its kind is one of
/// [`SEA_KINDS`]; a malformed stored kind is an error naming the field).
pub fn is_sea_account(data: &Row) -> Result<bool> {
    use engine::typed::TypedRow;
    Ok(data
        .read(engine::cash::BankAccountData::F.kind)?
        .is_some_and(|k| SEA_KINDS.contains(&k.code())))
}

/// The issued documents of `org` registered in the ЄРПН on or before `date` (from the module's own
/// table `pri_vat_erpn_statuses`, by the index `(org_id, registered_at)`: it reads the
/// organization's documents up to the date, not every registered document in the database).
fn registered_by(ctx: &dyn engine::BoundedReads, org: &Id, date: NaiveDate) -> Result<HashSet<Id>> {
    let mut stmt = ctx.own_tables().prepare_cached(
        "SELECT doc_id FROM pri_vat_erpn_statuses
          WHERE org_id = ?1 AND registered_at <= ?2 AND status = ?3",
    )?;
    let ids = stmt.query_map(
        rusqlite::params![
            org,
            date,
            crate::invoices::registers::erpn::Submitted::Registered.code()
        ],
        |r| r.get::<_, Id>(0),
    )?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

/// A header field as text compares with `text` like `COALESCE(json_extract(…), '') = text` of
/// SQL: absent or `null` is the empty text, a number or a boolean equals no text.
fn header_text_is(doc: &Document, field: &str, text: &str) -> bool {
    match doc.header.get(field) {
        None | Some(Value::Null) => text.is_empty(),
        Some(Value::String(s)) => s == text,
        Some(_) => false,
    }
}

/// A tax invoice for services of a nonresident (type 14, п. 208.2 ПКУ) or an adjustment of
/// one: its VAT is not issued by the organization itself.
fn of_type_14(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    let reason = TaxInvoiceHeader::F.reason_type.name();
    let type_14 = ReasonType::NonresidentServices.code();
    if header_text_is(doc, reason, type_14) {
        return Ok(true);
    }
    // This is the tax invoice the adjustment adjusts (none if blank or not an identifier).
    let Some(invoice) = doc.header.read(TaxAdjustmentHeader::F.tax_invoice)? else {
        return Ok(false);
    };
    Ok(ctx
        .document_opt(&invoice.id())?
        .is_some_and(|t| header_text_is(&t, reason, type_14)))
}

/// The stored VAT of a document (`totals.vat`), when it has one.
fn stored_vat(doc: &Document, what: &str) -> Result<Option<Amount>> {
    match doc.totals.get("vat") {
        Some(Value::String(s)) => Ok(Some(stored_amount(s, what)?)),
        _ => Ok(None),
    }
}

/// ΣНаклВид: the VAT of the registered tax invoices and increasing adjustments minus that of the
/// decreasing adjustments (not of type 14). `registered` is [`registered_by`] of the date. The
/// documents are read without their rows ([`ReadCtx::all_document_heads`]), because ΣНакл is
/// computed at every registration over the whole history of the organization.
fn outgoing_registered(
    ctx: &dyn PostingReads,
    org: &Id,
    registered: &HashSet<Id>,
) -> Result<Amount> {
    let docs = ctx.all_document_heads(&DocFilter {
        org: Some(*org),
        types: Some(vec![TAX_INVOICE.into(), TAX_ADJUSTMENT.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ids: Some(registered.clone()),
        ..Default::default()
    })?;
    let mut total = Amount::ZERO;
    for d in docs {
        // A change of the nomenclature (код 104) holds its VAT signed, so its stored VAT is taken
        // as it is.
        let sign = if d.doc_type == TAX_INVOICE
            || header_text_is(&d, "kind", AdjustmentKind::Increase.code())
            || header_text_is(&d, "kind", AdjustmentKind::Nomenclature.code())
        {
            1
        } else if header_text_is(&d, "kind", AdjustmentKind::Decrease.code()) {
            -1
        } else {
            continue;
        };
        if of_type_14(ctx, &d)? {
            continue;
        }
        if let Some(vat) = stored_vat(&d, "ПДВ зареєстрованого документа")?
        {
            if sign > 0 {
                total += vat;
            } else {
                total -= vat;
            }
        }
    }
    Ok(total)
}

/// ΣНакл of an organization at the end of a date.
pub fn balance(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<SeaBalance> {
    balance_for(ctx, org, date, None)
}

/// ΣНакл at the end of a date, without the budget refund claimed for `skip` (the amount of
/// п. 200¹.3 ПКУ in that period's return is the limit before its own claim).
pub fn balance_for(
    ctx: &dyn PostingReads,
    org: &Id,
    date: NaiveDate,
    skip: Option<Period>,
) -> Result<SeaBalance> {
    balance_of(ctx, org, date, skip, true)
}

/// ΣНакл at the end of a date without ΣОвердрафт: never more than [`balance`] (ΣОвердрафт is not
/// negative), and much cheaper, since ΣОвердрафт is built from the returns of every month of the
/// history. A registration whose VAT fits within this needs nothing more
/// (`erpn::simulator::evaluate`).
pub fn balance_before_overdraft(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<Amount> {
    Ok(balance_of(ctx, org, date, None, false)?.balance)
}

/// [`balance_for`]; with `with_overdraft: false`, ΣОвердрафт is left at zero.
fn balance_of(
    ctx: &dyn PostingReads,
    org: &Id,
    date: NaiveDate,
    skip: Option<Period>,
    with_overdraft: bool,
) -> Result<SeaBalance> {
    let mut c = SeaComponents {
        opening: opening_through(ctx, org, date)?,
        refund: crate::vat_return::queries::filed::Filed::load(ctx, org, None)?
            .refunds_through(date, skip),
        ..Default::default()
    };
    // Registered incoming tax invoices and adjustments.
    let incoming = ctx.all_document_heads(&DocFilter {
        org: Some(*org),
        types: Some(vec![INCOMING.into(), INCOMING_ADJUSTMENT.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })?;
    for d in incoming {
        // A supplier's tax invoice not registered yet adds nothing to the limit.
        if crate::invoices::documents::incoming_tax_invoice::awaits(&d)? {
            continue;
        }
        // It is registered on the date of its registration in the ЄРПН (on the document date
        // without one).
        let registered = match d.header.get("registrationDate") {
            None | Some(Value::Null) => d.date.to_string(),
            Some(Value::String(s)) => s.clone(),
            Some(other) => other.to_string(),
        };
        if registered.as_str() > date.to_string().as_str() {
            continue;
        }
        // A change of the nomenclature (код 104) holds its VAT signed and is added the way an
        // increase is.
        let decrease = d.doc_type == INCOMING_ADJUSTMENT
            && !header_text_is(&d, "kind", AdjustmentKind::Increase.code())
            && !header_text_is(&d, "kind", AdjustmentKind::Nomenclature.code());
        if let Some(vat) = stored_vat(&d, "ПДВ вхідного документа")? {
            if decrease {
                c.incoming -= vat;
            } else {
                c.incoming += vat;
            }
        }
    }
    // Customs VAT (customs declarations; legacy entries Dt 641 Ct 377).
    c.customs = crate::queries::customs::customs_vat(ctx, org, None, date)?.vat;
    // Top-ups of the СЕА account less the money returned from it (п. 200¹.6 ПКУ).
    let sea = sea_accounts(ctx, org)?;
    if !sea.is_empty() {
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            to: Some(date),
            dr: Some(acc::BANK_ACCOUNTS.code().into()),
            cr: Some(acc::BANK_ACCOUNTS.code().into()),
            ..Default::default()
        })? {
            let to_sea = e.entry.dr_sub[0].as_ref().is_some_and(|s| sea.contains(s));
            let from_sea = e.entry.cr_sub[0].as_ref().is_some_and(|s| sea.contains(s));
            match (to_sea, from_sea) {
                (true, false) => c.topups += e.entry.amount,
                (false, true) => c.topups -= e.entry.amount,
                (true, true) | (false, false) => {}
            }
        }
    }
    // registered outgoing documents
    let registered = registered_by(ctx, org, date)?;
    c.outgoing = outgoing_registered(ctx, org, &registered)?;
    if with_overdraft {
        c.overdraft = overdraft(ctx, org, date)?;
    }
    c.excess = excess_of(ctx, org, date, registered)?;
    Ok(SeaBalance {
        balance: c.opening + c.incoming + c.customs + c.topups + c.overdraft
            - c.outgoing
            - c.refund
            - c.excess,
        components: c,
    })
}

/// The opening ΣНакл of the wizard counted on `date` (zero before its date or without it).
pub fn opening_through(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<Amount> {
    use rusqlite::OptionalExtension;
    Ok(ctx
        .own_tables()
        .prepare_cached(
            "SELECT amount FROM pri_vat_sea_openings WHERE org_id = ?1 AND on_date <= ?2",
        )?
        .query_row(rusqlite::params![org, date], |r| r.get::<_, Amount>(0))
        .optional()?
        // saturate: no opening ΣНакл entered by the wizard: zero
        .unwrap_or(Amount::ZERO))
}

/// Stores the opening ΣНакл of an organization at the date of its opening balances.
pub fn save_opening(ctx: &mut WriteCtx<'_>, org: &Id, on: NaiveDate, amount: Amount) -> Result<()> {
    use rusqlite::OptionalExtension;
    // The day of the opening, and the day it replaces: the closings that read either.
    let before: Option<NaiveDate> = ctx
        .own_tables()
        .prepare_cached("SELECT on_date FROM pri_vat_sea_openings WHERE org_id = ?1")?
        .query_row(rusqlite::params![org], |r| r.get(0))
        .optional()?;
    let from = match before {
        Some(b) => b.min(on),
        None => on,
    };
    ctx.write_own(
        crate::model::schema::SEA_OPENINGS,
        Some(org),
        ChangeFrom::Date(from),
        |conn| {
        conn.execute(
            "INSERT INTO pri_vat_sea_openings (org_id, on_date, amount) VALUES (?1, ?2, ?3)
             ON CONFLICT (org_id) DO UPDATE SET on_date = excluded.on_date, amount = excluded.amount",
            rusqlite::params![org, on, amount],
        )
        },
    )?;
    Ok(())
}

/// First day of the quarter of a date.
fn quarter_start(date: NaiveDate) -> NaiveDate {
    let m = (date.month0() / 3) * 3 + 1;
    // saturate: the first month of a quarter exists in every year
    NaiveDate::from_ymd_opt(date.year(), m, 1).unwrap_or(date)
}

/// VAT paid to the budget through a date: entries Dt 641 «ПДВ» Ct 30x / 31x.
pub fn paid_to_budget(ctx: &dyn engine::PostingReads, org: &Id, date: NaiveDate) -> Result<Amount> {
    let tax = crate::invoices::documents::vat_tax(ctx)?.to_string();
    let mut paid = Amount::ZERO;
    for e in ctx.gl_entries(&EntryQuery {
        org: Some(*org),
        to: Some(date),
        dr: Some(acc::TAXES.code().into()),
        ..Default::default()
    })? {
        let cr = e.entry.cr.as_str();
        let vat = e.entry.dr_sub[0].as_deref().is_none_or(|s| s == tax);
        if vat && (cr.starts_with(acc::CASH.code()) || cr.starts_with(acc::BANK_ACCOUNTS.code())) {
            paid += e.entry.amount;
        }
    }
    Ok(paid)
}

/// VAT owed to the budget before a day: the credit balance of 641 «ПДВ» at the end of the day
/// before (e.g. the liabilities of the last month of the previous year in the opening balance).
fn debt_before(ctx: &dyn PostingReads, org: &Id, day: NaiveDate) -> Result<Amount> {
    let Some(prev) = day.pred_opt() else {
        return Ok(Amount::ZERO);
    };
    let tax = crate::invoices::documents::vat_tax(ctx)?.to_string();
    let rows = ctx.account_balance(
        org,
        &AccountQuery::new(acc::TAXES.code()).by_subconto(1),
        MomentBound::end_of_day(prev),
    )?;
    let net: Amount = rows
        .iter()
        .filter(|r| r.sub[0].as_deref().is_none_or(|s| s == tax))
        .map(|r| r.net())
        .sum();
    Ok((-net).max_of(Amount::ZERO))
}

/// The day on which the ΣОвердрафт in force on `date` was recalculated: the first day of that
/// date's quarter. П. 200¹.3 ПКУ recalculates it «щокварталу (протягом перших шести робочих днів
/// такого кварталу)» «станом на дату такого перерахунку»; the first day is the earliest of them
/// (which day the DPS takes is «(перевірити)» by the extract of the СЕА).
pub fn recalculation_day(date: NaiveDate) -> NaiveDate {
    quarter_start(date)
}

/// The first quarter (its first day) in which a payer registered on `registered` gets ΣОвердрафт:
/// the quarter after the one in which the registration reaches 12 reporting months (п. 200¹.3 ПКУ:
/// «таке збільшення здійснюється протягом перших шести робочих днів кварталу, що настає за
/// кварталом, в якому строк такої реєстрації досягає 12 звітних (податкових) місяців»). If the
/// registration is on a day other than the 1st, the first reporting period runs to the end of the
/// first full calendar month (п. 202.1 «а» ПКУ), so the 12th reporting month is the 12th full
/// month. `months` is the norm `vat.overdraft_new_payer_months` (п. 200¹.3 ПКУ: «строк такої
/// реєстрації досягає 12 звітних (податкових) місяців»).
pub fn overdraft_from(registered: NaiveDate, months: u32) -> Result<NaiveDate> {
    let first = if registered.day() == 1 {
        Period::of(registered)
    } else {
        Period::of(registered).next()
    };
    // The last of the `months` reporting months: the first one plus `months − 1`.
    let last = first.add_months(i32::try_from(months.saturating_sub(1)).map_err(Error::internal)?);
    Ok(last.next_quarter_start().first_day())
}

/// The date of an organization's registration as a VAT payer in force on `date`, if known. The core
/// «Податковий статус» is its only source.
pub fn registration_date(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<Option<NaiveDate>> {
    engine::tax_profile::status_doc::vat_registered_on(ctx, org, date)
}

/// ΣОвердрафт on a date (see the module documentation).
pub fn overdraft(ctx: &dyn PostingReads, org: &Id, date: NaiveDate) -> Result<Amount> {
    let day = recalculation_day(date);
    // By п. 200¹.3 ПКУ (ред. Закону № 909-VIII) ∑Овердрафт is the average of the last N reporting
    // months; before the norm there is no such figure.
    let (Some(months), Some(new_payer)) = (
        OVERDRAFT_MONTHS.on(ctx, day)?,
        OVERDRAFT_NEW_PAYER_MONTHS.on(ctx, day)?,
    ) else {
        return Ok(Amount::ZERO);
    };
    if let Some(registered) = registration_date(ctx, org, day)?
        && day < overdraft_from(registered, new_payer)?
    {
        return Ok(Amount::ZERO);
    }
    let start = Period::of(day);
    let window_first = start.add_months(-i32::try_from(months).map_err(Error::internal)?);
    // These are the periods declared by the recalculation day (a month is due 20 days after it, a
    // quarter of a ФОП 40 days, пп. 49.18.1, 49.18.2 ПКУ), up to the last return due by the day, as
    // the core's only reader finds it. The window counts months (п. 200¹.3 ПКУ: «за останні 12
    // звітних (податкових) місяців»; the same window for a квартальник).
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    let window_last = start
        .prev()
        .min(last_declared(ctx, org, &cal, day)?.key_month());
    let payables = crate::vat_return::queries::declaration::payables(ctx, org, window_last)?;
    if payables.is_empty() {
        return Ok(Amount::ZERO);
    }
    // Payments made through the recalculation day cover the oldest liabilities first: the VAT debt
    // on 641 before the first period with VAT data (the opening balance), then line 18 of every
    // return in order.
    let first = payables[0].0;
    let mut paid = paid_to_budget(ctx, org, day)? - debt_before(ctx, org, first.first_day())?;
    let mut sum = Amount::ZERO;
    for (p, payable) in payables {
        let covered = payable.min_of(paid.max_of(Amount::ZERO));
        paid -= covered;
        if p >= window_first && p <= window_last {
            sum += covered;
        }
    }
    // saturate: no months: zero average
    Ok(sum.div_dec(Decimal::from(months)).unwrap_or(Amount::ZERO))
}

/// The last VAT return period of `org` whose return is due by `date` (п. 200¹.3 ПКУ speaks of the
/// returns «зазначені платником у поданих податкових деклараціях»): a month, or the quarter of a
/// ФОП (п. 202.3 ПКУ; [`engine::tax_profile::last_declared_period`]).
pub fn last_declared(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    cal: &engine::calendar::NormCalendar,
    date: NaiveDate,
) -> Result<engine::tax_profile::VatReturnPeriod> {
    engine::tax_profile::last_declared_period(ctx, org, cal, date)
}

/// Whether the VAT of an issued document is already part of ΣПеревищ on `date` because its
/// liabilities were declared without the registration. Registering it then takes nothing more from
/// the limit (ΣНаклВид grows and ΣПеревищ falls by the same amount).
pub fn counted_in_excess(
    ctx: &dyn PostingReads,
    cal: &engine::calendar::NormCalendar,
    doc: &Document,
    date: NaiveDate,
) -> Result<bool> {
    let issued = doc.doc_type == TAX_INVOICE
        || (doc.doc_type == TAX_ADJUSTMENT
            && crate::invoices::documents::tax_adjustment::is_increase(doc)?);
    Ok(issued
        && !crate::invoices::documents::is_reverse_charge(doc)?
        && doc.date <= last_declared(ctx, &doc.org, cal, date)?.to())
}

/// ΣПеревищ on a date (see the module documentation).
pub fn excess(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<Amount> {
    excess_of(ctx, org, date, registered_by(ctx, org, date)?)
}

/// [`excess`] with `registered` — [`registered_by`] of the date.
fn excess_of(
    ctx: &dyn PostingReads,
    org: &Id,
    date: NaiveDate,
    registered: HashSet<Id>,
) -> Result<Amount> {
    let due_last = last_declared(ctx, org, &engine::calendar::NormCalendar::load(ctx)?, date)?;
    let docs = ctx.all_document_heads(&DocFilter {
        org: Some(*org),
        types: Some(vec![TAX_INVOICE.into(), TAX_ADJUSTMENT.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        to: Some(due_last.to()),
        ids_not: registered,
        ..Default::default()
    })?;
    let mut total = Amount::ZERO;
    for d in docs {
        // A change of the nomenclature that increases the liabilities: its VAT above zero.
        let issued = d.doc_type == TAX_INVOICE
            || header_text_is(&d, "kind", AdjustmentKind::Increase.code())
            || header_text_is(&d, "kind", AdjustmentKind::Nomenclature.code());
        if !issued || of_type_14(ctx, &d)? {
            continue;
        }
        if let Some(vat) = stored_vat(&d, "ПДВ незареєстрованого документа")?
        {
            total += vat.max_of(Amount::ZERO);
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().expect("date")
    }

    #[test]
    fn the_overdraft_is_fixed_on_the_first_day_of_the_quarter() {
        assert_eq!(recalculation_day(d("2026-04-20")), d("2026-04-01"));
        assert_eq!(recalculation_day(d("2026-04-01")), d("2026-04-01"));
        assert_eq!(recalculation_day(d("2026-12-31")), d("2026-10-01"));
    }

    #[test]
    fn a_new_payer_gets_the_overdraft_after_the_quarter_of_its_twelfth_month() {
        // 15.08.2025: the first period is 15.08–30.09.2025 (п. 202.1 «а»), and the 12th month is
        // August 2026, in the III quarter, so from 01.10.2026.
        assert_eq!(
            overdraft_from(d("2025-08-15"), 12).unwrap(),
            d("2026-10-01")
        );
        // 01.04.2025: the first period is April 2025 and the 12th is March 2026, so from
        // 01.04.2026.
        assert_eq!(
            overdraft_from(d("2025-04-01"), 12).unwrap(),
            d("2026-04-01")
        );
        // 02.04.2025: the first period is 02.04–31.05.2025 and the 12th is April 2026, so from
        // 01.07.2026.
        assert_eq!(
            overdraft_from(d("2025-04-02"), 12).unwrap(),
            d("2026-07-01")
        );
        // 31.12.2025: the first period runs to 31.01.2026 and the 12th is December 2026, so from
        // 01.01.2027.
        assert_eq!(
            overdraft_from(d("2025-12-31"), 12).unwrap(),
            d("2027-01-01")
        );
    }
}
