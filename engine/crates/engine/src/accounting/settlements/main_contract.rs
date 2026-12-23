//! «Основний договір»: the contract a document gets when the accountant leaves its contract blank.
//!
//! The «Договір» analytics stays required on the settlement accounts 361, 362, 681, 631, 632, 371:
//! posting a document still needs a contract ([`super::load_deal`]). What changes is who fills it
//! in. A reference to a contract is not a mandatory detail of a primary document, since «підстава
//! для здійснення операції» is one of the additional details (Закон № 996-XIV ст. 9 ч. 2; Положення
//! № 88 п. 2.3). A deal without a separate «Договір» document is still a written deal: the act or
//! the waybill the parties sign records it (ЦКУ ст. 207 ч. 1, ст. 208 ч. 1 п. 1), and the shipment
//! or the payment accepts an offer (ст. 642 ч. 2). Keeping analytics by contract is the choice of
//! the organization (ст. 8 ч. 5 Закону № 996-XIV), made in its accounting policy. So a blank
//! contract means «без окремого договору»: the **main contract** of the counterparty on the side of
//! the document. It is never «the only contract of the counterparty», which would put the small
//! acts on the contract of a large project.
//!
//! * «Основний» is a **mark** of the card (`contract.main`), not a name: the documents, the wizard
//!   of a new organization, the transfer from BAS and the register side of a manual entry
//!   ([`super::default_contract`]) find it by the mark. There is one per organization, counterparty
//!   and kind (with a buyer / with a supplier), in hryvnias only ([`card_errors`]).
//! * The contract the program creates ([`ensure`]) is in hryvnias, because a deal in a foreign
//!   currency needs an explicit contract in that currency (Закон № 996-XIV ст. 9 ч. 3). It has a
//!   term of payment of 0 days («після прийняття»: ЦКУ ст. 692 ч. 1, ст. 854 ч. 1) and no VAT mode
//!   (the field «Ціни» of the document sets the prices). It also has no VAT exemption, defence
//!   contract, export or place of supply abroad: such deals need a real card.
//! * The contract is more than analytics: the advance is offset, 361 / 681 and 631 / 371 are split
//!   and the first event of the VAT is counted per contract (ДПС — ЗІР 101.24 № 43102, an auxiliary
//!   source). So the rule does not guess. [`MAIN_CONTRACT`] (a supply) does not put the main
//!   contract into a sale while the buyer has an advance under another contract, and on a purchase
//!   it warns of an advance to the supplier. [`MAIN_CONTRACT_UNSETTLED`] (a payment, a return or an
//!   adjustment without a base, an invoice to a buyer) puts none while there is a debt or an
//!   advance under another contract ([`open_contracts`]: at the date of the document and later, for
//!   a back-dated document). No hryvnia contract is created for a nonresident, and none for a user
//!   without the right to create contracts. The field stays blank and the rule says why: as a
//!   notice on saving, as the error of the field on posting ([`crate::document::SaveFill`]).
//! * A main contract without a number and a date is not printed: there is no such document to refer
//!   to ([`printed`]).

use serde_json::{Value, json};

use super::Side;
use super::register::SettlementRecord;
use crate::catalog::{CatalogItem, CatalogItemInput};
use crate::choice::{ChoiceForm, ChoiceRequest};
use crate::core_catalogs::ContractData;
use crate::core_catalogs::{CONTRACT_KIND_PURCHASE, CONTRACT_KIND_SALE};
use crate::ctx::WriteCtx;
use crate::document::Document;
use crate::fields::Fields;
use crate::kinds::{Contract, Counterparty};
use crate::meta::FieldMeta;
use crate::notice::{EngineSettlementNotice, Notice};
use crate::prelude::*;
use crate::typed::{AnyDocRef, Kind, Ref, TypedRow};

/// The [`FieldMeta::fill_on_save`] rule for the contract of a trade or asset document: a blank
/// contract gets the main contract of the counterparty on the side, created when there is none.
pub const MAIN_CONTRACT: &str = "settlements.main_contract";
/// The rule for the contract of a money document: [`MAIN_CONTRACT`], but only while the
/// counterparty has no debt or advance under its other contracts on that side ([`open_contracts`]).
pub const MAIN_CONTRACT_UNSETTLED: &str = "settlements.main_contract_unsettled";

/// The hint of a contract field filled by [`MAIN_CONTRACT`].
pub const HINT: &str = "Порожнє — «Основний договір» контрагента (підставиться під час запису)";
/// The hint of a contract field filled by [`MAIN_CONTRACT_UNSETTLED`].
pub const UNSETTLED_HINT: &str =
    "Порожнє — «Основний договір», коли за іншими договорами немає розрахунків";

/// Returns `f` as the contract field of a trade or asset document: not required on the form, and a
/// blank one gets the main contract on saving ([`MAIN_CONTRACT`]).
pub fn deal_field(mut f: FieldMeta) -> FieldMeta {
    f.required = false;
    f.hint = Some(HINT.to_string());
    f.fill_on_save(MAIN_CONTRACT)
}

/// Returns `f` as the contract field of a money document, and of a return, an adjustment or an
/// invoice to a buyer ([`MAIN_CONTRACT_UNSETTLED`]): not required on the form; a blank one gets the
/// main contract on saving only while the counterparty has no settlements under its other
/// contracts.
pub fn unsettled_field(mut f: FieldMeta) -> FieldMeta {
    f.required = false;
    f.hint = Some(UNSETTLED_HINT.to_string());
    f.fill_on_save(MAIN_CONTRACT_UNSETTLED)
}

/// Returns the kind of a side's main contract.
pub fn kind_of(side: Side) -> &'static str {
    match side {
        Side::Customer => CONTRACT_KIND_SALE,
        Side::Supplier => CONTRACT_KIND_PURCHASE,
    }
}

/// The name of the main contract the program creates on a side (the names of the wizard).
pub fn name_of(side: Side) -> &'static str {
    match side {
        Side::Customer => "Основний договір з покупцем",
        Side::Supplier => "Основний договір з постачальником",
    }
}

/// The side the main contract of a kind serves (`None` if the kind has no main contract).
fn side_of_kind(kind: &str) -> Option<Side> {
    match kind {
        CONTRACT_KIND_SALE => Some(Side::Customer),
        CONTRACT_KIND_PURCHASE => Some(Side::Supplier),
        _ => None,
    }
}

/// The card is marked «Основний договір».
pub fn is_main(item: &CatalogItem) -> Result<bool> {
    Ok(item.data.read(ContractData::F.main)? == Some(true))
}

/// Whether print forms refer to the contract. A main contract without a number and a date is «без
/// окремого договору»: a form that named it would refer to a document that does not exist (a
/// reference to the basis is an additional detail, Закон № 996-XIV ст. 9 ч. 2).
pub fn printed(item: &CatalogItem) -> Result<bool> {
    if !is_main(item)? {
        return Ok(true);
    }
    let f = ContractData::F;
    let numbered = item
        .data
        .read(f.number)?
        .is_some_and(|n| !n.trim().is_empty());
    Ok(numbered || item.data.read(f.date)?.is_some())
}

/// The main contract of the organization with the counterparty on the side (not marked for
/// deletion).
pub fn find(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    counterparty: Ref<Counterparty>,
    side: Side,
) -> Result<Option<CatalogItem>> {
    let f = ContractData::F;
    let kind = kind_of(side);
    // Read the counterparty's contracts through the owner index: filling a form reads by key and
    // gets every one of them, not the whole catalog and not a silently truncated page.
    for c in ctx.catalog_items_of_owner(Contract::CODE, &counterparty.id())? {
        if c.org.as_ref() == Some(org)
            && is_main(&c)?
            && c.data.read(f.counterparty)? == Some(counterparty)
            && c.data.read(f.kind)?.as_deref() == Some(kind)
        {
            return Ok(Some(c));
        }
    }
    Ok(None)
}

/// Returns the organization's main contract with the counterparty on the side, creating it when
/// there is none ([`find`]), as `(card, created)`. The creation is written to the change journal,
/// as for every new card.
pub fn ensure(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    counterparty: Ref<Counterparty>,
    side: Side,
) -> Result<(CatalogItem, bool)> {
    if let Some(found) = find(&ctx.read(), org, counterparty, side)? {
        return Ok((found, false));
    }
    let f = ContractData::F;
    let mut data = Row::new();
    data.insert("org".into(), json!(org));
    data.insert(f.counterparty.name().into(), json!(counterparty.id()));
    data.insert(f.kind.name().into(), json!(kind_of(side)));
    data.insert(f.main.name().into(), json!(true));
    // ЦКУ ст. 692 ч. 1 (товар — після прийняття), ст. 854 ч. 1 (робота — після здачі)
    data.insert(f.payment_days.name().into(), json!(0));
    // The prices follow the field «Ціни» of the document, not a mode of the contract.
    data.insert(f.vat_mode.name().into(), Value::Null);
    if let Some(uah) = ctx.catalog_by_code(
        crate::core_catalogs::CURRENCY,
        kernel::Currency::UAH.as_str(),
    )? {
        data.insert(f.currency.name().into(), json!(uah.id));
    }
    let item = ctx.save_catalog_item(
        Contract::CODE,
        CatalogItemInput {
            name: Some(name_of(side).to_string()),
            data: Some(data),
            ..Default::default()
        },
    )?;
    Ok((item, true))
}

/// The problems of a card marked «Основний договір»: a kind with a buyer or with a supplier, in
/// hryvnias, the only main contract of the organization with the counterparty of that kind.
pub fn card_errors(ctx: &dyn PostingReads, item: &CatalogItem) -> Result<Vec<FieldError>> {
    let f = ContractData::F;
    let mut out = Vec::new();
    let path = |name: &str| format!("data.{name}");
    let kind = item.data.read(f.kind)?;
    let Some(side) = kind.as_deref().and_then(side_of_kind) else {
        out.push(FieldError::new(
            path(f.main.name()),
            "Основним буває лише договір з покупцем або з постачальником",
        ));
        return Ok(out);
    };
    let currency = crate::accounting::fx::currency_of(ctx, item)?;
    if crate::accounting::fx::is_foreign(&currency) {
        out.push(FieldError::new(
            path(f.main.name()),
            format!(
                "Основним буває лише договір у гривні: програма підставляє його в документ без договору, а угоду у валюті ({currency}) оформлюють окремим договором (Закон № 996-XIV, ст. 9 ч. 3)"
            ),
        ));
    }
    let (Some(org), Some(cp)) = (item.data.read(f.org)?, item.data.read(f.counterparty)?) else {
        return Ok(out);
    };
    if let Some(other) = find(ctx, &org.id(), cp, side)?
        && other.id != item.id
    {
        out.push(FieldError::new(
            path(f.main.name()),
            format!(
                "У контрагента вже є основний договір {}: «{}». Зніміть позначку в ньому або тут",
                match side {
                    Side::Customer => "з покупцем",
                    Side::Supplier => "з постачальником",
                },
                other.name
            ),
        ));
    }
    Ok(out)
}

/// What the counterparty owes or has paid in advance under one contract (`settlements`): the
/// contract, its name and the balance. On both sides a positive balance is a debt and a negative
/// one an advance (Дт − Кт 361 / 362 / 681 of a buyer, Кт − Дт 631 / 632 / 371 of a supplier).
#[derive(Debug, Clone, PartialEq)]
pub struct OpenContract {
    pub id: Id,
    pub name: String,
    /// The balance in hryvnias.
    pub amount: Amount,
    /// For a contract in a foreign currency, the balance in that currency and its code (`None` for
    /// a hryvnia contract).
    pub cur: Option<(Amount, String)>,
    /// True when the contract has no balance at the end of the document date, so the one shown is
    /// later (a document entered back in time). The text says so: a «борг» on a payment of January
    /// that only arose with a supply of February is not a debt the accountant saw in January.
    pub later: bool,
}

impl OpenContract {
    /// An advance (negative balance), not a debt.
    pub fn advance(&self) -> bool {
        self.amount.is_negative()
    }

    /// «борг 1 200,00 грн» / «аванс 100,00 USD» / «борг 1 200,00 грн (пізніше за дату
    /// документа)».
    pub fn state(&self) -> String {
        let what = if self.advance() {
            "аванс"
        } else {
            "борг"
        };
        let when = if self.later {
            " (пізніше за дату документа)"
        } else {
            ""
        };
        match &self.cur {
            Some((amount, code)) => {
                format!(
                    "{what} {} {code}{when}",
                    kernel::format_amount_ua(amount.abs())
                )
            }
            None => format!(
                "{what} {} грн{when}",
                kernel::format_amount_ua(self.amount.abs())
            ),
        }
    }
}

/// Returns the contracts of the counterparty on the side, except `except`, that have a debt or an
/// advance at the end of `date` or at the latest moment of the books, ignoring the movements of the
/// document `own`. A document entered back in time must see the settlements entered after its date
/// (a payment of 01.03 typed after the supply of 04.03 under another contract). The balance shown
/// is that of the date, otherwise the latest one ([`OpenContract::later`]); the contracts come in
/// the order of the catalog.
pub fn open_contracts(
    ctx: &dyn PostingReads,
    org: &Id,
    counterparty: Ref<Counterparty>,
    side: Side,
    date: Date,
    except: Option<Ref<Contract>>,
    own: Option<AnyDocRef>,
) -> Result<Vec<OpenContract>> {
    let f = SettlementRecord::F;
    let filter = DimFilter::new()
        .eq(f.counterparty.name(), counterparty.id())
        .eq(f.side.name(), side.code());
    let exclude = match own {
        Some(doc) => Exclude::recorder(doc.0),
        None => Exclude::none(),
    };
    // The last day the program keeps: settlements after the document's date (back-dating).
    let latest = kernel::dates::year_last_day(kernel::MAX_YEAR)
        .ok_or_else(|| Error::internal("the last day of MAX_YEAR is not a date"))?;
    let mut balances: indexmap::IndexMap<String, (Amount, Amount, bool)> =
        indexmap::IndexMap::new();
    for (at, later) in [(date, false), (latest, true)] {
        let rows = ctx.balance_excluding(
            SettlementRecord::CODE,
            org,
            MomentBound::end_of_day(at),
            &filter,
            &[f.contract.name()],
            &exclude,
        )?;
        for r in rows {
            let amount = r.amount(f.amount.name())?;
            if amount.is_zero() {
                continue;
            }
            let Some(c) = r.dim(f.contract.name()) else {
                continue;
            };
            if except.is_some_and(|e| e.id().to_string() == c) {
                continue;
            }
            // The balance of the date first, the latest one only for a contract without it.
            balances.entry(c.to_string()).or_insert((
                amount,
                r.amount(f.cur_amount.name())?,
                later,
            ));
        }
    }
    let mut out = Vec::new();
    for (c, (amount, cur, later)) in balances {
        let id = Id::parse(&c)?;
        let currency = crate::accounting::fx::contract_currency(ctx, &id)?;
        out.push(OpenContract {
            id,
            name: ctx.repr(&c)?,
            amount,
            cur: crate::accounting::fx::is_foreign(&currency).then_some((cur, currency)),
            later,
        });
    }
    Ok(out)
}

/// How a rule treats the settlements under the other contracts of the counterparty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// A supply ([`MAIN_CONTRACT`]). A sale does not take the main contract while the buyer has an
    /// advance under another contract: the advance is offset and the first event of the VAT is
    /// counted per contract (ДПС: ЗІР 101.24 № 43102), so a sale under the main contract would give
    /// a second tax invoice for the same supply. A purchase takes it and warns of the advance to
    /// the supplier: there is no tax effect (п. 198.6 ПКУ), but the debt and the advance would both
    /// stand in the balance sheet.
    Supply,
    /// A payment, a return, an adjustment without a base, an invoice to a buyer
    /// ([`MAIN_CONTRACT_UNSETTLED`]): no contract is put while there is a debt or an advance under
    /// another contract, because the contract decides whether the document repays a debt or is an
    /// advance.
    Unsettled,
}

/// What the rule does with a blank contract field ([`decide`]).
enum Decision {
    /// The rule does not fill this field (there is no counterparty or side, a chosen base fills it,
    /// or the main contract does not fit a strict condition): it stays blank, and the message of
    /// the type applies.
    Skip,
    /// The field stays blank on purpose. Holds the reason, which is reported on saving and as the
    /// error of the posting.
    Refuse(String),
    /// The main contract (`None` if it is still to be created) and the warnings to report with it.
    Put {
        cp: Ref<Counterparty>,
        side: Side,
        found: Option<Box<CatalogItem>>,
        warnings: Vec<Notice>,
    },
}

/// «за договором «X» — борг 1 200,00 грн» / «за договорами «X» — борг …, «Y» — аванс …».
fn listed(open: &[OpenContract]) -> String {
    let items: Vec<String> = open
        .iter()
        .map(|c| format!("«{}» — {}", c.name, c.state()))
        .collect();
    format!(
        "{} {}",
        if open.len() == 1 {
            "за договором"
        } else {
            "за договорами"
        },
        items.join(", ")
    )
}

/// Whether every field that supplies the contract's counterparty (`counterparty ← …`) is blank:
/// then the rule has nothing to decide, and posting a document without a counterparty does not pay
/// the cost of evaluating the choice conditions.
fn no_counterparty(doc: &Document, field: &FieldMeta) -> bool {
    let cp = ContractData::F.counterparty.name();
    !field.choice.iter().any(|p| {
        p.param == cp
            && matches!(&p.source, crate::meta::ChoiceSource::Field { field } if !doc.header.is_blank(field))
    })
}

/// Whether the base document that a fill link names (`fill_from`: the sale of a return, the invoice
/// of a payment) has a contract; then the link fills the contract. A base without one (a draft)
/// leaves the field to this rule.
fn base_fills(ctx: &ReadCtx<'_>, doc: &Document, field: &FieldMeta) -> Result<bool> {
    for link in &field.fill_from {
        let Some(base) = doc.header.get_id(&link.field)? else {
            continue;
        };
        match ctx.document_opt(&base)? {
            Some(b) if b.header.is_blank(&link.attr) => {}
            // A base with a contract, or a link to a catalog item, leaves the field to the link.
            _ => return Ok(true),
        }
    }
    Ok(false)
}

/// Decides what the rule does with the blank header field `field` of `doc`. The counterparty and
/// side come from the strict choice conditions of the field (`counterparty ← …`, `kind ∈ …`), so
/// the rule follows the operation of a money document and the side of a return as the picker does.
/// A field whose conditions name no counterparty, or no kind of a single side, is skipped. The main
/// contract it puts must satisfy every strict condition of the field (the currency of a bank
/// account): one that does not is skipped; one still to be created is checked by [`fill`].
fn decide(ctx: &ReadCtx<'_>, doc: &Document, field: &FieldMeta, mode: Mode) -> Result<Decision> {
    if no_counterparty(doc, field) || base_fills(ctx, doc, field)? {
        return Ok(Decision::Skip);
    }
    let req = ChoiceRequest {
        form: ChoiceForm::Document(doc.doc_type.clone()),
        field: field.name.clone(),
        table: None,
        org: Some(doc.org),
        date: Some(doc.date),
        values: doc.header.clone(),
        row: None,
    };
    let conds = crate::choice::list_conds(ctx, &req, false)?;
    if conds.nothing {
        return Ok(Decision::Skip);
    }
    // The strict conditions of the list name the fields of the contract card (`data_in` is keyed by
    // the field name, as the condition is a `json_extract` of the card).
    let cf = ContractData::F;
    let allowed = |field: &str| -> &[Value] {
        match conds.data_in.get(field) {
            Some(values) => values,
            None => &[],
        }
    };
    // One counterparty (the field is filled), not a list of them.
    let cp = match allowed(cf.counterparty.name()) {
        [Value::String(one)] => Ref::<Counterparty>::new(Id::parse(one)?),
        _ => return Ok(Decision::Skip),
    };
    let kinds: Vec<&str> = allowed(cf.kind.name())
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let side = match (
        kinds.contains(&CONTRACT_KIND_SALE),
        kinds.contains(&CONTRACT_KIND_PURCHASE),
    ) {
        (true, false) => Side::Customer,
        (false, true) => Side::Supplier,
        _ => return Ok(Decision::Skip),
    };
    let org = doc.org;
    let found = find(ctx, &org, cp, side)?;
    let cp_name = ctx.repr(&cp.id().to_string())?;
    let main_name = found
        .as_ref()
        .map_or_else(|| name_of(side).to_string(), |c| c.name.clone());
    let open = open_contracts(
        ctx,
        &org,
        cp,
        side,
        doc.date,
        found.as_ref().map(|c| Ref::new(c.id)),
        Some(AnyDocRef(doc.id)),
    )?;
    let mut warnings = Vec::new();
    match (mode, side) {
        (Mode::Unsettled, _) if !open.is_empty() => {
            return Ok(Decision::Refuse(format!(
                "Оберіть договір: у {cp_name} {}, тож «{main_name}» не підставлено. Від договору залежить, чи документ гасить борг, чи стає авансом (а з авансом — і ПДВ)",
                listed(&open)
            )));
        }
        (Mode::Supply, Side::Customer) => {
            let advances: Vec<OpenContract> =
                open.into_iter().filter(OpenContract::advance).collect();
            if !advances.is_empty() {
                return Ok(Decision::Refuse(format!(
                    "Оберіть договір: у {cp_name} {}, тож «{main_name}» не підставлено. Поставка за договором авансу зараховує його, а за іншим договором — не зараховує й дає ще одну першу подію ПДВ (п. 187.1 ПКУ)",
                    listed(&advances)
                )));
            }
        }
        (Mode::Supply, Side::Supplier) => {
            let advances: Vec<OpenContract> =
                open.into_iter().filter(OpenContract::advance).collect();
            if !advances.is_empty() {
                warnings.push(Notice::new(
                    EngineSettlementNotice::MainContractAdvanceOpen,
                    format!(
                        "У {cp_name} {}: якщо цей документ закриває аванс, оберіть договір авансу — за «{main_name}» аванс лишиться поруч із боргом",
                        listed(&advances)
                    ),
                ));
            }
        }
        (Mode::Unsettled, _) => {}
    }
    let nonresident = super::accounts::is_nonresident(ctx, &cp.id())?;
    match &found {
        Some(item) => {
            if !crate::choice::header_value_fits(ctx, doc, &field.name, &json!(item.id))? {
                return Ok(Decision::Skip);
            }
            if nonresident {
                warnings.push(Notice::new(
                    EngineSettlementNotice::MainContractNonresidentHryvnia,
                    format!(
                        "{cp_name} — нерезидент: підставлено гривневий «{main_name}». Якщо розрахунки у валюті, оберіть договір у валюті (Закон № 996-XIV, ст. 9 ч. 3)"
                    ),
                ));
            }
        }
        None if nonresident => {
            // The currency of a deal is that of its contract: a nonresident's document posted at
            // once under a newly created hryvnia contract would turn 1 000 USD into 1 000,00 грн.
            return Ok(Decision::Refuse(format!(
                "Оберіть договір: {cp_name} — нерезидент, а валюту розрахунків задає договір, тому гривневий «{main_name}» програма не створює (Закон № 996-XIV, ст. 9 ч. 3)"
            )));
        }
        None => {
            let may_create = ctx
                .access()
                .can_code(&crate::platform::access::PermCode::catalog(
                    Contract::CODE,
                    crate::platform::access::CatAction::Create,
                ));
            if !may_create {
                return Ok(Decision::Refuse(format!(
                    "Оберіть договір: «{main_name}» у {cp_name} ще немає, а створювати договори вам не дозволено. Оберіть наявний договір або попросіть того, хто має право, створити «{main_name}»"
                )));
            }
        }
    }
    Ok(Decision::Put {
        cp,
        side,
        found: found.map(Box::new),
        warnings,
    })
}

/// Applies the [`MAIN_CONTRACT`] / [`MAIN_CONTRACT_UNSETTLED`] rule to the blank header field
/// `field` of `doc` ([`decide`]): puts the main contract, creating it when there is none, and
/// reports what it did. A refusal is reported as a notice and the field stays blank (the posting
/// reports it, [`why_blank`]).
fn fill(
    ctx: &mut WriteCtx<'_>,
    doc: &mut Document,
    field: &FieldMeta,
    mode: Mode,
) -> Result<Vec<FieldError>> {
    let (cp, side, found, warnings) = match decide(&ctx.read(), doc, field, mode)? {
        Decision::Skip => return Ok(Vec::new()),
        Decision::Refuse(reason) => {
            return Ok(vec![
                Notice::new(EngineSettlementNotice::MainContractNotFilled, reason)
                    .at(field.name.clone())
                    .into(),
            ]);
        }
        Decision::Put {
            cp,
            side,
            found,
            warnings,
        } => (cp, side, found, warnings),
    };
    let org = doc.org;
    let (item, created) = match found {
        Some(item) => (*item, false),
        None => {
            // The contract is created only if it fits: a bank account in a foreign currency does
            // not take a hryvnia contract.
            let mut misfit = false;
            let made = ctx.savepoint(|ctx| {
                let (item, _) = ensure(ctx, &org, cp, side)?;
                if crate::choice::header_value_fits(&ctx.read(), doc, &field.name, &json!(item.id))?
                {
                    Ok(item)
                } else {
                    misfit = true;
                    Err(Error::internal(NOT_FITTING))
                }
            });
            match made {
                Ok(item) => (item, true),
                // The refusal of a contract that does not fit stops here; a lost transaction
                // propagates.
                Err(e) if misfit && !e.is_fatal() => return Ok(Vec::new()),
                Err(e) => return Err(e),
            }
        }
    };
    doc.header.insert(field.name.clone(), json!(item.id));
    let cp_name = ctx.repr(&cp.id().to_string())?;
    let mut notices = vec![FieldError::from(
        Notice::new(
            EngineSettlementNotice::MainContractFilled,
            if created {
            format!(
                "Договір не вказано — для {cp_name} створено «{}»: у гривні, оплата після прийняття. Умови можна змінити в картці договору",
                item.name
            )
        } else {
            format!(
                "Договір не вказано — підставлено «{}» контрагента {cp_name}",
                item.name
            )
        },
        )
        .at(field.name.clone()),
    )];
    notices.extend(
        warnings
            .into_iter()
            .map(|w| w.at(field.name.clone()).into_field_error()),
    );
    Ok(notices)
}

/// Returns why the rule left the field blank ([`crate::document::SaveBlankFn`]): the reason for a
/// refusal, used as the error of the posting.
fn why_blank(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    field: &FieldMeta,
    mode: Mode,
) -> Result<Option<String>> {
    Ok(match decide(ctx, doc, field, mode)? {
        Decision::Refuse(reason) => Some(reason),
        Decision::Skip | Decision::Put { .. } => None,
    })
}

/// The rollback reason for a created contract that does not fit the field (never shown).
const NOT_FITTING: &str = "Основний договір не підходить полю";

/// The derive rule for the contract of a row that has a counterparty and a side (a «Розрахунки з
/// контрагентами» row in «Введення залишків»): the counterparty's «Основний договір» on the row's
/// side (the row fields `counterparty` and `side`), or nothing if there is none.
pub const MAIN_CONTRACT_OF_SIDE: &str = "settlements.mainContractOfSide";

/// Registers the rules for blank contract fields.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    use std::sync::Arc;
    app.derive_rule(
        MAIN_CONTRACT_OF_SIDE,
        crate::meta::derived::or_undecided(
            |ctx: &crate::ctx::ReadCtx<'_>, scope: &crate::meta::derived::DeriveScope<'_>| {
                let (Some(org), Some(cp)) = (scope.org, scope.id("counterparty")) else {
                    return Ok(None);
                };
                let Some(side) = scope
                    .get("side")
                    .and_then(Value::as_str)
                    .and_then(Side::parse)
                else {
                    return Ok(None);
                };
                Ok(find(ctx, &org, Ref::new(cp), side)?.map(|c| Value::String(c.id.to_string())))
            },
        ),
    );
    for (code, mode) in [
        (MAIN_CONTRACT, Mode::Supply),
        (MAIN_CONTRACT_UNSETTLED, Mode::Unsettled),
    ] {
        app.save_fill(
            code,
            crate::document::SaveFill {
                fill: Arc::new(move |ctx, doc, f| fill(ctx, doc, f, mode)),
                why_blank: Arc::new(move |ctx, doc, f| why_blank(ctx, doc, f, mode)),
            },
        );
    }
}
