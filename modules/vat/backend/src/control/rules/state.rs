//! The other VAT rules of the books:
//!
//! * `vat.registered_is_posted` — an issued document held by ЄРПН (registered, under review,
//!   awaiting the buyer) is posted (Закон № 996-XIV ст. 9 ч. 1): an error of the closing. The
//!   template Т7 `Lifecycle` judges the movements of a recorder, and an unposted document has none,
//!   so the rule is written by hand over the documents of the period;
//! * `vat.erpn_state_follows_posting` — the stored states of ЄРПН follow the books completely:
//!   every posted tax invoice or adjustment not marked for deletion has a state (the posting writes
//!   «не подано»), and only such a document can be in the state «не подано». The registration
//!   deadlines read the states through their index, not the documents, so a lost or stale row would
//!   hide a document from them: a defect of the program (`Integrity · Bug`, like
//!   `engine.derived_matches_full`), checked on every accounting scenario and demo database;
//! * `vat.paid_from_sea` — VAT is paid to the budget from the СЕА ПДВ account (ПКУ п. 200¹.5
//!   абз. 1; the top-up is пп. «б» п. 200¹.4; Інструкція № 291 субрах. 315): an entry Дт 641 (ПДВ)
//!   Кт 30x / 31x whose credit subconto is not a СЕА account is a warning (Т2 over the subconto of
//!   the entries, written by hand);
//! * `vat.input_within_first_event` — the incoming tax invoices of a contract stay within the first
//!   event of purchases on their date (ПКУ п. 198.2). The part beyond it is recognized on the date
//!   of the first event ([`crate::invoices::queries::input_credit`]), and the rule reports it (Т4
//!   at the moments of the invoices, `In·Warn`);
//! * `vat.sea_limit_nonnegative` — a document that the simulator registers in ЄРПН does not take
//!   ΣНакл of its registration day below zero (ПКУ п. 200¹.3). The simulator rejects a registration
//!   beyond the limit with a rejection receipt, so a finding is a defect (Т4 at the days of the
//!   registrations). Documents registered through M.E.Doc (`vat.erpnExternal = true`) are left out:
//!   the DPS checked their limit, and `vat.erpn.record` warns when the СЕА ПДВ data of the program
//!   falls short;
//! * `vat.no_credit_from_non_payer` — a purchase from a resident that is not a VAT payer has no VAT
//!   of the first event of purchases (ПКУ п. 198.6: credit only by a registered tax invoice, which
//!   a non-payer does not issue): Т12 `DocTotalsMirror` over `vat_events`.

use std::cell::RefCell;
use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::acc;
use engine::core_catalogs::CounterpartyKind;
use engine::invariants::templates::balance_sign::SignMoment;
use engine::invariants::templates::bounded::{Key, Scope};
use engine::invariants::{
    Aggregate, Bound, BoundBreach, Bounded, Compare, DocTotalsMirror, Total, TotalsBreach,
};
use engine::prelude::*;
use engine::typed::TypedRow;
use engine::{
    Area, Basis, CheckCtx, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};

use super::coverage::PKU;
use crate::invoices::documents::{INCOMING, TAX_INVOICE};
use crate::invoices::queries::first_event::EVENTS;
use crate::invoices::queries::input_credit::schedule;
use crate::invoices::registers::erpn;
use crate::invoices::registers::erpn::simulator::issued_documents;
use crate::model::rates::{money, ua_date};

pub const REGISTERED_IS_POSTED: &str = "vat.registered_is_posted";
pub const ERPN_STATE_FOLLOWS_POSTING: &str = "vat.erpn_state_follows_posting";
pub const PAID_FROM_SEA: &str = "vat.paid_from_sea";
pub const INPUT_WITHIN_FIRST_EVENT: &str = "vat.input_within_first_event";
pub const SEA_LIMIT_NONNEGATIVE: &str = "vat.sea_limit_nonnegative";
pub const NO_CREDIT_FROM_NON_PAYER: &str = "vat.no_credit_from_non_payer";

const LAW_996: &str = "Закон № 996-XIV";

/// The dates of an area; an open end is the first or the last day the engine accepts (the dates
/// are compared as text in the queries of the documents).
pub(super) fn bounds_of(area: &Area) -> (NaiveDate, NaiveDate) {
    // saturate: the start of all data: 1 January of the earliest year the program accepts
    let first = NaiveDate::from_ymd_opt(kernel::MIN_YEAR, 1, 1).unwrap_or_default();
    // saturate: the end of all data is the last day of the last year the program supports
    let last = kernel::dates::year_last_day(kernel::MAX_YEAR).unwrap_or_default();
    // saturate: an area without bounds spans all data
    (area.from.unwrap_or(first), area.to.unwrap_or(last))
}

// --- vat.registered_is_posted --------------------------------------------------------------------

pub struct RegisteredIsPosted;

impl Invariant for RegisteredIsPosted {
    fn code(&self) -> &str {
        REGISTERED_IS_POSTED
    }

    fn label(&self) -> &str {
        "Документ, надісланий до ЄРПН, проведено"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 1 (господарська операція — на підставі первинного документа, відображеного в обліку)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(LAW_996, "ст. 9 ч. 1", 2025, 12, 23))
            .area("vat")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since("0.8.0")
            .cost(engine::Cost::PerOrgPeriod)
            .legal_paths(&[TAX_INVOICE, crate::invoices::documents::TAX_ADJUSTMENT])
            .violation_test("modules/vat/backend/tests/it/control.rs::document_state_diagnostics")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let (from, to) = bounds_of(area);
        for d in issued_documents(&ctx.read, org, from, to)? {
            if d.is_posted() {
                continue;
            }
            if !erpn::submission(&ctx.read, &d.id)?.is_some_and(|r| r.status.freezes_document()) {
                continue;
            }
            let what = if d.doc_type == TAX_INVOICE {
                "Податкова накладна"
            } else {
                "Розрахунок коригування"
            };
            out.push(
                Finding::new(format!(
                    "{what} {} від {}: документ надіслано до ЄРПН, але його проведення скасовано",
                    d.number,
                    ua_date(d.date)
                ))
                .org(*org)
                .document(d.id)
                .at(d.date)
                .key(document_key(Some(d.id)))
                .cause("Проведення документа скасовано після реєстрації: податкові зобов'язання не відображено в обліку")
                .fix("Проведіть документ повторно без змін")
                .link(Link::Document { id: d.id }),
            );
        }
        Ok(())
    }
}

// --- vat.erpn_state_follows_posting ----------------------------------------------------------------

pub struct ErpnStateFollowsPosting;

impl Invariant for ErpnStateFollowsPosting {
    fn code(&self) -> &str {
        ERPN_STATE_FOLLOWS_POSTING
    }

    fn label(&self) -> &str {
        "Стан у ЄРПН має кожна проведена ПН і РК, «не подано» — лише проведена"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 1 (господарська операція — на підставі первинного документа, відображеного в обліку); ПКУ п. 201.10 (реєстрація в ЄРПН складених ПН і РК)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(LAW_996, "ст. 9 ч. 1", 2025, 12, 23))
            .also(Basis::new(PKU, "п. 201.10"))
            .area("vat")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since("0.22.0")
            .cost(engine::Cost::PerOrgPeriod)
            .legal_paths(&[TAX_INVOICE, crate::invoices::documents::TAX_ADJUSTMENT])
            .violation_test(
                "modules/vat/backend/tests/it/erpn.rs::a_lost_or_stale_state_of_erpn_is_a_defect",
            )
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let (from, to) = bounds_of(area);
        // Checks that every posted document of the area has its state.
        for d in issued_documents(&ctx.read, org, from, to)? {
            if !d.is_posted() || erpn::stored_status(&ctx.read, &d.id)?.is_some() {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "{} {} від {} проведено, але стану в ЄРПН («не подано») немає",
                    what_of(&d),
                    d.number,
                    ua_date(d.date)
                ))
                .org(*org)
                .document(d.id)
                .at(d.date)
                .key(document_key(Some(d.id)))
                .link(Link::Document { id: d.id }),
            );
        }
        // «не подано» is the state of a posted document not marked for deletion only
        for (id, status) in erpn::unregistered(&ctx.read, org)? {
            if status != erpn::ErpnStatus::NotSubmitted {
                continue;
            }
            let Some(d) = ctx.read.document_opt(&id)? else {
                continue;
            };
            if d.date < from || d.date > to || (d.is_posted() && !d.deletion_mark) {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "{} {} від {} не проведено{}, а стан у ЄРПН — «не подано»",
                    what_of(&d),
                    d.number,
                    ua_date(d.date),
                    if d.deletion_mark {
                        " і позначено на вилучення"
                    } else {
                        ""
                    }
                ))
                .org(*org)
                .document(d.id)
                .at(d.date)
                .key(document_key(Some(d.id)))
                .link(Link::Document { id: d.id }),
            );
        }
        Ok(())
    }
}

/// The key of a document's finding (`None` for a finding with no document).
fn document_key(doc: Option<Id>) -> Value {
    json!({"document": doc})
}

/// «Податкова накладна» / «Розрахунок коригування» of an issued document.
fn what_of(d: &Document) -> &'static str {
    if d.doc_type == TAX_INVOICE {
        "Податкова накладна"
    } else {
        "Розрахунок коригування"
    }
}

// --- vat.paid_from_sea ---------------------------------------------------------------------------

pub struct PaidFromSea;

impl Invariant for PaidFromSea {
    fn code(&self) -> &str {
        PAID_FROM_SEA
    }

    fn label(&self) -> &str {
        "ПДВ сплачено до бюджету з електронного рахунку в СЕА ПДВ"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 200¹.5 абз. 1 (сплата ПДВ до бюджету — з рахунку в СЕА ПДВ), пп. «б» п. 200¹.4 (поповнення з поточного рахунку); Інструкція № 291 субрах. 315"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(PKU, "п. 200¹.5 абз. 1", 2026, 11, 28))
            .also(Basis::new(
                "Інструкція № 291 (План рахунків)",
                "субрах. 315",
            ))
            .area("vat")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
            .since("0.8.0")
            .cost(engine::Cost::PerOrgPeriod)
            .accounts(&[acc::TAXES.code()])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let read = &ctx.read;
        let tax = crate::invoices::documents::vat_tax(read)?.to_string();
        let sea = crate::sea::sea_accounts(read, org)?;
        for e in read.gl_entries(&EntryQuery {
            org: Some(*org),
            from: area.from,
            to: area.to,
            dr: Some(acc::TAXES.code().into()),
            ..Default::default()
        })? {
            let cr = e.entry.cr.as_str();
            let is_vat = e.entry.dr_sub[0].as_deref() == Some(tax.as_str());
            let paid =
                cr.starts_with(acc::CASH.code()) || cr.starts_with(acc::BANK_ACCOUNTS.code());
            if !is_vat || !paid {
                continue;
            }
            let holder = e.entry.cr_sub[0].clone();
            if holder.as_ref().is_some_and(|h| sea.contains(h)) {
                continue;
            }
            let from = match &holder {
                Some(h) => format!(" з рахунку «{}»", read.repr(h)?),
                None => format!(" з рахунку {cr}"),
            };
            out.push(
                Finding::new(format!(
                    "ПДВ {} сплачено до бюджету {}{from}, а не з електронного рахунку в СЕА ПДВ",
                    money(e.entry.amount),
                    ua_date(e.moment.date)
                ))
                .org(*org)
                .document(e.recorder_id)
                .at(e.moment.date)
                .key(json!({"entry": e.id}))
                .magnitude(e.entry.amount.decimal())
                .cause("Суму ПДВ до сплати перераховують до бюджету з рахунку платника в СЕА ПДВ (п. 200¹.5 ПКУ)")
                .fix("Поповніть рахунок СЕА ПДВ з поточного рахунку (операція «Поповнення СЕА ПДВ») і сплатіть ПДВ з рахунку виду «Електронний рахунок у СЕА ПДВ»")
                .link(Link::Document { id: e.recorder_id }),
            );
        }
        Ok(())
    }
}

// --- vat.input_within_first_event (Т4 at the moments of the invoices) ---------------------------

/// The invoices of an area that go beyond the first event on their date, as
/// `(gross, credited on the date)` by document, kept for the aggregates of the same check.
type Beyond = RefCell<BTreeMap<Id, (Decimal, Decimal)>>;

const BEYOND: &str = "vat.input_within_first_event";

fn invoice_moments(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<SignMoment>> {
    let (from, to) = bounds_of(area);
    let docs = ctx.read.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![INCOMING.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut by_key: BTreeMap<_, Vec<Document>> = BTreeMap::new();
    for d in docs {
        by_key.entry(schedule::key_of(&d)?).or_default().push(d);
    }
    let beyond = ctx.shared_typed::<Beyond>(BEYOND, Default::default);
    let mut out = Vec::new();
    for (key, docs) in by_key {
        if !docs.iter().any(|d| d.date >= from && d.date <= to) {
            continue;
        }
        let (plan, _) = schedule::from_register(&ctx.read, org, key)?;
        for d in docs.iter().filter(|d| d.date >= from && d.date <= to) {
            let Some(inv) = plan.invoice(&d.id) else {
                continue;
            };
            let pieces = plan.of(&d.id);
            let Some(text) = crate::invoices::documents::incoming_tax_invoice::deferral_text(
                &ctx.read, d, key, inv.gross, pieces,
            )?
            else {
                continue;
            };
            let on_date = pieces
                .iter()
                .find(|p| p.moment == d.moment())
                .map(|p| p.gross)
                // saturate: no part of the first event on the date of the invoice, so nothing was
                // covered then
                .unwrap_or(Amount::ZERO);
            beyond
                .borrow_mut()
                .insert(d.id, (inv.gross.decimal(), on_date.decimal()));
            out.push(SignMoment {
                date: d.date,
                document: Some(d.id),
                label: format!("{}: {text}", ctx.read.repr(&d.id.to_string())?),
            });
        }
    }
    Ok(out)
}

fn invoice_side(ctx: &CheckCtx<'_>, scope: &Scope<'_>, credited: bool) -> BTreeMap<Key, Decimal> {
    let Scope::Moment { moment, .. } = scope else {
        return BTreeMap::new();
    };
    let Some(doc) = moment.document else {
        return BTreeMap::new();
    };
    let beyond = ctx.shared_typed::<Beyond>(BEYOND, Default::default);
    let value = beyond
        .borrow()
        .get(&doc)
        .map(|(gross, on_date)| if credited { *on_date } else { *gross });
    value
        .map(|v| BTreeMap::from([(Vec::new(), v)]))
        // saturate: a document of no credit beyond the first event has no value
        .unwrap_or_default()
}

fn invoice_gross(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    Ok(invoice_side(ctx, scope, false))
}

fn credited_on_date(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    Ok(invoice_side(ctx, scope, true))
}

fn beyond_message(b: &BoundBreach<'_>) -> String {
    match b.scope {
        Scope::Moment { moment, .. } => moment.label.clone(),
        Scope::Document { .. } => String::new(),
    }
}

fn beyond_finish(f: Finding, b: &BoundBreach<'_>) -> Finding {
    let doc = match b.scope {
        Scope::Moment { moment, .. } => moment.document,
        Scope::Document { doc } => Some(doc.id),
    };
    f.key(document_key(doc))
}

fn beyond_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(PKU, "п. 198.2", 2026, 11, 1))
        .also(Basis::verified(PKU, "п. 198.6", 2026, 11, 1))
        .area("vat")
        .level(Level::L1)
        .gate(Gate::Integrity)
        .outcome(Outcome::Warn)
        .since("0.8.0")
        .legal_paths(&[INCOMING])
}

/// `vat.input_within_first_event`.
pub const INPUT_WITHIN_FIRST_EVENT_RULE: Bounded = Bounded::state(
    INPUT_WITHIN_FIRST_EVENT,
    "Вхідні ПН за договором — у межах першої події закупівель на їхню дату",
    "ПКУ п. 198.2 (дата податкового кредиту — перша подія у покупця), п. 198.6 (ПК — за зареєстрованою ПН); тимчасове рішення",
    invoice_moments,
)
.bounds(&[Bound::at_most(
    Aggregate::Custom(invoice_gross),
    Aggregate::Custom(credited_on_date),
)
.named("вхідна ПН", "перша подія на її дату")])
.message(beyond_message)
.cause("Постачальник зареєстрував ПН на свою першу подію, а оплату чи надходження ще не внесено в облік (або внесено пізнішою датою)")
.fix("Внесіть оплату постачальнику чи надходження: податковий кредит визнається датою першої події")
.finish(beyond_finish)
.meta(beyond_meta);

// --- vat.sea_limit_nonnegative (Т4 at the days of the registrations) -----------------------------

/// The days the simulator registered documents that take the limit (not a decrease, not of
/// type 14, not declared before the registration).
fn registration_days(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<SignMoment>> {
    let (from, to) = bounds_of(area);
    let mut days: BTreeMap<NaiveDate, Id> = BTreeMap::new();
    let cal = engine::calendar::NormCalendar::load(&ctx.read)?;
    for d in issued_documents(&ctx.read, org, bounds_of(&Area::default()).0, to)? {
        let Some(rec) = erpn::submission(&ctx.read, &d.id)? else {
            continue;
        };
        let Some(on) = rec
            .registered_at
            .filter(|_| rec.status == erpn::Submitted::Registered)
        else {
            continue;
        };
        if on < from || on > to {
            continue;
        }
        // The document was registered through M.E.Doc (`vat.erpnExternal = true`), so the register
        // of the DPS checked the limit. A shortfall here means the СЕА ПДВ data of the program is
        // incomplete, not that there is a defect; `vat.erpn.record` warns about it.
        if crate::invoices::registers::erpn::simulator::external(&ctx.read, &d)? {
            continue;
        }
        let takes = !crate::invoices::registers::erpn::simulator::is_decrease(&d)?
            && !crate::invoices::documents::is_reverse_charge(&d)?
            && !crate::invoices::documents::adjusts_reverse_charge(&ctx.read, &d)?
            && !crate::sea::counted_in_excess(&ctx.read, &cal, &d, on)?
            && d.totals
                .read(crate::invoices::documents::rows::InvoiceTotals::F.vat)?
                .is_some_and(|v| v.is_positive());
        if takes {
            days.entry(on).or_insert(d.id);
        }
    }
    Ok(days
        .into_iter()
        .map(|(date, doc)| SignMoment {
            date,
            document: Some(doc),
            label: String::new(),
        })
        .collect())
}

fn sea_balance(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    let b = crate::sea::balance(&ctx.read, &scope.org(), scope.date())?;
    Ok(BTreeMap::from([(Vec::new(), b.balance.decimal())]))
}

fn zero(_: &CheckCtx<'_>, _: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    Ok(BTreeMap::from([(Vec::new(), Decimal::ZERO)]))
}

fn sea_message(b: &BoundBreach<'_>) -> String {
    format!(
        "ΣНакл на {} після реєстрації документів дня — {}: зареєстровано понад ліміт реєстрації в СЕА ПДВ на {}",
        ua_date(b.scope.date()),
        money(Amount::new(b.subject.decimal())),
        money(Amount::new(b.excess.decimal()))
    )
}

fn sea_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(PKU, "п. 200¹.3", 2026, 11, 1))
        .area("vat")
        .level(Level::L2)
        .gate(Gate::Integrity)
        .outcome(Outcome::Bug)
        .since("0.8.0")
        .violation_test("modules/vat/backend/tests/it/erpn.rs::sea_limit_rule_finds_a_registration_beyond_the_limit")
}

/// `vat.sea_limit_nonnegative`.
pub const SEA_LIMIT_NONNEGATIVE_RULE: Bounded = Bounded::state(
    SEA_LIMIT_NONNEGATIVE,
    "Реєстрація в ЄРПН — у межах ліміту СЕА ПДВ (ΣНакл не від'ємна після реєстрації)",
    "ПКУ п. 200¹.3 (сума ПДВ, на яку платник має право зареєструвати ПН / РК); склад доданків — тимчасове рішення (норму ще звіряємо)",
    registration_days,
)
.bounds(&[Bound::at_least(Aggregate::Custom(sea_balance), Aggregate::Custom(zero))
    .named("ΣНакл", "0")])
.message(sea_message)
.cause("Симулятор ЄРПН зареєстрував документ, якому бракувало ліміту реєстрації: це помилка програми")
.fix("Повідомте про помилку; поповніть електронний рахунок ПДВ")
.meta(sea_meta);

// --- vat.no_credit_from_non_payer (Т12) ----------------------------------------------------------

/// Whether this is a purchase from a resident supplier who is not a VAT payer on the date of the
/// document (dated card data, `engine::vat::counterparty_vat_payer_on`). A document, a counterparty
/// or a kind of a card that cannot be read is an error of the check (a damaged database), not «the
/// rule does not apply».
fn from_non_payer(ctx: &CheckCtx<'_>, doc: &RecorderData) -> Result<bool> {
    let Some(d) = ctx.read.document_opt(&doc.id)? else {
        return Ok(false);
    };
    // The supplier of another module's document is its deal party, found by the role of the field,
    // not by the literal field `counterparty`.
    let Some(cp) = engine::document::party::deal_party_id(ctx.read.app(), &d)? else {
        return Ok(false);
    };
    let Some(c) = ctx.read.catalog_item_opt(&cp)? else {
        return Ok(false);
    };
    Ok(
        c.catalog_type == <engine::kinds::Counterparty as engine::typed::Kind>::CODE
            && !CounterpartyKind::nonresident(&c)?
            && !engine::vat::counterparty_vat_payer_on(&c.data, d.date)?,
    )
}

fn nothing(_: &Document) -> Result<Option<Amount>> {
    Ok(Some(Amount::ZERO))
}

fn non_payer_message(b: &TotalsBreach<'_>) -> String {
    format!(
        "Придбання від постачальника — неплатника ПДВ має ПДВ {} у подіях податкового кредиту: ПДВ і податкового кредиту бути не повинно",
        money(b.register_value.abs())
    )
}

fn non_payer_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(PKU, "п. 198.6", 2026, 11, 1))
        .area("vat")
        .level(Level::L1)
        .gate(Gate::Commit)
        // The rule reads the supplier's status on the date of the document. The documents of every
        // module force «Без ПДВ» themselves, so a breach is a defect of a module; the accounting
        // scenarios of vat/, trade/, cash/, assets/ and consignment/ give 0 findings.
        .outcome(Outcome::Bug)
        .since("0.8.0")
        .violation_test("modules/vat/backend/tests/it/rules.rs::a_purchase_from_a_non_payer_with_vat_is_rolled_back")
}

/// `vat.no_credit_from_non_payer`.
pub const NO_CREDIT_FROM_NON_PAYER_RULE: DocTotalsMirror = DocTotalsMirror::on(
    NO_CREDIT_FROM_NON_PAYER,
    "Від неплатника ПДВ — без ПДВ і без податкового кредиту",
    "ПКУ п. 198.6 (податковий кредит — лише за зареєстрованою ПН; неплатник ПН не складає)",
    EVENTS,
    "vatAmount",
    Total::Custom(nothing),
)
.when(&[("direction", &["IN"]), ("event", &["SHIPMENT"])])
.compare(Compare::Magnitude)
.applies(from_non_payer)
.names("vatEvents", "allowed")
.message(non_payer_message)
.cause("Документ закупівлі нарахував податковий кредит за постачальником, який не є платником ПДВ")
.fix("Перевірте ознаку «Платник ПДВ» у картці постачальника і проведіть документ «Без ПДВ»")
.meta(non_payer_meta);
