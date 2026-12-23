//! The terms a new contract takes from its counterparty and side ([`contract_defaults`]). Every
//! place that creates a contract (the full card, a card created from a picker (`catalog.new`), the
//! manual operation, the wizard) uses this one function through the derived fields of the card
//! (`engine::meta::derived`). The rules this file registers derive «Вид договору», «Валюта»,
//! «Ціни», «Вид діяльності» and the trade module's flag of an import advance under the limit term,
//! until the accountant changes them by hand.
//!
//! | field | derived from | value |
//! |---|---|---|
//! | `kind` | the terms the modules contribute ([`ContractTermSources`]: «Вид фінансового договору») | the side of the terms; «З покупцем» if there is none |
//! | `currency` | the counterparty | the hryvnia for a resident; for a nonresident, «Валюта розрахунків» from its card (blank: none); the hryvnia for the main contract |
//! | `vatMode` | the counterparty, the kind | «Без ПДВ» for a nonresident supplier; none for a nonresident buyer of a VAT payer (the accountant chooses); none for the main contract (the prices follow the document); else «Ціни включають ПДВ» |
//! | `activity` | the terms the modules contribute | the activity of the terms; «Операційна» if there is none |
//! | import flag (mod-trade) | the counterparty, the kind | set for a contract with a nonresident supplier |
//!
//! A contract created from a field takes its side from that field's condition («З постачальником»
//! for Кт 631): `catalog.new` takes it as a value given on purpose.

use chrono::NaiveDate;
use kernel::Id;
use serde_json::Value;

use super::cash_flow_item::CashFlowActivity;
use super::contract::{CONTRACT_KIND_PURCHASE, CONTRACT_KIND_SALE, ContractData, ContractVatMode};
use super::counterparty::{CounterpartyData, CounterpartyKind};
use crate::accounting::settlements::{SettlementsReadExt, Side};
use crate::error::Result;
use crate::fields::Row;
use crate::kinds::Contract;
use crate::meta::derived::DeriveScope;
use crate::platform::app::{AppBuilder, CoreBuilder};
use crate::posting::PostingReads;
use crate::typed::{FieldSet, Kind, TypedRow};

/// The rule of «Вид договору».
pub const RULE_KIND: &str = "contract.kind";
/// The rule of «Валюта».
pub const RULE_CURRENCY: &str = "contract.currency";
/// The rule of «Ціни».
pub const RULE_VAT_MODE: &str = "contract.vatMode";
/// The rule of «Вид діяльності».
pub const RULE_ACTIVITY: &str = "contract.activity";
/// The rule of the trade module's flag «Імпорт: аванс під граничним строком» (`importGoods`): a
/// contract with a nonresident supplier is an import, and its advance falls under the limit term of
/// the settlements (Закон № 2473-VIII ст. 13 (unverified); Постанова НБУ № 18 п. 14-2).
pub const RULE_IMPORT_DEADLINE: &str = "contract.importDeadline";

/// What a module says about a contract based on the fields it adds to the card (such as «Вид
/// фінансового договору» of the finance module): its kind (the side of settlements) and its
/// activity. `None` means the field says nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContractTermsHint {
    pub kind: Option<&'static str>,
    pub activity: Option<CashFlowActivity>,
}

/// An item of [`ContractTermSources`]: a card field the module adds (`field`, a source of the
/// derived `kind` and `activity`) and what its value says.
pub struct ContractTermSource {
    pub field: &'static str,
    pub hint: fn(&Row) -> ContractTermsHint,
}

/// The extension point for contract terms that modules derive from their fields (`Many`):
/// `m.contribute::<ContractTermSources>(ContractTermSource { … })`.
pub struct ContractTermSources;

// surface: the point ContractTermSources — the extension point for contract terms that modules
// derive from their fields (`Many`)
impl crate::platform::app::Point for ContractTermSources {
    type Item = ContractTermSource;
    type Arity = crate::platform::app::Many;
    const NAME: &'static str = "contract_term_sources";
}

/// Where the side of a new contract comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideOf<'a> {
    /// Nothing indicates the side: the terms of the modules apply, else «З покупцем».
    Unknown,
    /// The kind of the card (given, or chosen by hand).
    Kind(&'a str),
    /// The settlement side (a supply document, a wizard row).
    Side(Side),
}

/// What [`contract_defaults`] reads: the organization and the date of the card, the
/// counterparty, the side, the card itself (the fields of the modules, «Основний»).
#[derive(Debug, Clone, Copy)]
pub struct ContractBasis<'a> {
    pub org: Option<Id>,
    pub date: Option<NaiveDate>,
    pub counterparty: Option<Id>,
    pub side: SideOf<'a>,
    pub card: &'a Row,
}

/// The terms of a new contract ([`contract_defaults`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractDefaults {
    /// «Вид договору».
    pub kind: String,
    /// «Валюта»: `None` if there is nothing to propose (a nonresident without «Валюта
    /// розрахунків»).
    pub currency: Option<Id>,
    /// «Ціни»: `None` if the accountant chooses (a nonresident buyer of a VAT payer) or the prices
    /// follow the document (the main contract).
    pub vat_mode: Option<ContractVatMode>,
    /// The import advance under the limit term (a nonresident supplier).
    pub import_deadline: bool,
    /// «Вид діяльності».
    pub activity: CashFlowActivity,
}

/// The contract kind for a settlement side.
fn kind_of_side(side: Side) -> &'static str {
    match side {
        Side::Customer => CONTRACT_KIND_SALE,
        Side::Supplier => CONTRACT_KIND_PURCHASE,
    }
}

/// The terms modules derive from the card ([`ContractTermSources`]); for each term, the first
/// source that gives a value wins.
fn module_terms(r: &dyn PostingReads, card: &Row) -> ContractTermsHint {
    let mut out = ContractTermsHint::default();
    for c in r.app().contributions::<ContractTermSources>() {
        let hint = (c.item().hint)(card);
        out.kind = out.kind.or(hint.kind);
        out.activity = out.activity.or(hint.activity);
    }
    out
}

/// The terms of a new contract with the counterparty on the side (the module documentation).
pub fn contract_defaults(r: &dyn PostingReads, b: &ContractBasis<'_>) -> Result<ContractDefaults> {
    let terms = module_terms(r, b.card);
    let kind = match b.side {
        SideOf::Kind(k) => k.to_string(),
        SideOf::Side(s) => kind_of_side(s).to_string(),
        // saturate: a contract with no known side and no kind is a sales contract, the default of
        // «Вид»
        SideOf::Unknown => terms.kind.unwrap_or(CONTRACT_KIND_SALE).to_string(),
    };
    // The side the kind serves alone («Інший» serves both).
    let settlements = r.settlements();
    let (customer, supplier) = (
        settlements
            .contract_kinds(Side::Customer)
            .contains(&kind.as_str()),
        settlements
            .contract_kinds(Side::Supplier)
            .contains(&kind.as_str()),
    );
    let side = match (customer, supplier) {
        (true, false) => Some(Side::Customer),
        (false, true) => Some(Side::Supplier),
        (true, true) | (false, false) => None,
    };
    let party = match b.counterparty {
        Some(id) => r.catalog_item_opt(&id)?,
        None => None,
    };
    // The card of the party is stored data: a damaged value is an error naming it.
    let party = party
        .map(|p| p.data_draft::<CounterpartyData>().strict())
        .transpose()?;
    let nonresident = party
        .as_ref()
        .is_some_and(|p| p.kind == Some(CounterpartyKind::Nonresident));
    // #98: the main contract is in hryvnias, its prices follow the field «Ціни» of the document
    let main = b
        .card
        .read(<ContractData as FieldSet>::F.main)
        // saturate(input): the value comes from a form being typed or saved; the generic check on
        // save reports a malformed field
        .ok()
        .flatten()
        == Some(true);
    let uah = || -> Result<Option<Id>> {
        Ok(
            r.catalog_by_code(super::CURRENCY, kernel::Currency::UAH.as_str())?
                .map(|c| c.id),
        )
    };
    // The hryvnia is the currency of payments in Ukraine (Конституція України, ст. 99; Закон
    // № 2346-IX ст. 3 (unverified)); a nonresident settles in the currency of its card.
    let currency = if main || !nonresident {
        uah()?
    } else {
        party.as_ref().and_then(|p| p.currency).map(|c| c.id())
    };
    let vat_mode = if main {
        None
    } else if nonresident && side == Some(Side::Supplier) {
        // A nonresident is not a VAT payer in Ukraine (п. 180.1, 201.1 ПКУ), so its prices carry no
        // Ukrainian VAT: on goods the tax is paid at customs (п. 187.8), and on services the
        // recipient charges it (п. 208.2).
        Some(ContractVatMode::None)
    } else if nonresident && side == Some(Side::Customer) && buyer_mode_chosen(r, b)? {
        // Whether the mode is «Експорт» or an ordinary one depends on whether the goods are
        // exported, which the buyer's residence does not tell, so the accountant chooses.
        None
    } else {
        Some(ContractVatMode::Included)
    };
    Ok(ContractDefaults {
        kind,
        currency,
        vat_mode,
        import_deadline: nonresident && side == Some(Side::Supplier),
        // saturate: terms without an activity are operating, the default of the field
        activity: terms.activity.unwrap_or(CashFlowActivity::Operating),
    })
}

/// Whether the accountant chooses the mode «Ціни» of a contract with a nonresident buyer: yes if
/// the organization is a VAT payer on the date of the card (else today) or the organization is
/// unknown ([`super::contract::needs_explicit_vat_mode`]).
fn buyer_mode_chosen(r: &dyn PostingReads, b: &ContractBasis<'_>) -> Result<bool> {
    use crate::accounting::tax_profile::TaxProfileReadExt;
    match b.org {
        // now: a contract without a date is judged at the time its card is saved.
        Some(org) => r.is_vat_payer(&org, b.date.unwrap_or_else(|| r.app().today())),
        None => Ok(true),
    }
}

/// The basis of a card within the scope of a derived field; the rules other than the kind's own
/// take the card's kind as the side.
fn basis<'a>(scope: &DeriveScope<'a>, side: SideOf<'a>) -> ContractBasis<'a> {
    let f = <ContractData as FieldSet>::F;
    ContractBasis {
        org: scope.org,
        // saturate(input): a derive rule reads the form being typed or saved; the generic save
        // check names a malformed field
        date: scope.header.read(f.date).ok().flatten().or(scope.date),
        counterparty: scope.id(f.counterparty.name()),
        side,
        card: scope.header,
    }
}

/// The side of the card: its kind, given or already derived (the kind is the first derived field of
/// the card).
fn card_side<'a>(scope: &DeriveScope<'a>) -> SideOf<'a> {
    match scope
        .get(<ContractData as FieldSet>::F.kind.name())
        .and_then(Value::as_str)
    {
        Some(k) => SideOf::Kind(k),
        None => SideOf::Unknown,
    }
}

/// Registers the derived-field rules of the contract card, and the `build` step that adds the
/// fields of the modules ([`ContractTermSources`]) to the sources of «Вид договору» and «Вид
/// діяльності».
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.derive_rule(
        RULE_KIND,
        crate::meta::derived::or_gone(
            |ctx: &crate::ctx::ReadCtx<'_>, scope: &crate::meta::derived::DeriveScope<'_>| {
                let d = contract_defaults(ctx, &basis(scope, SideOf::Unknown))?;
                Ok(Some(Value::String(d.kind)))
            },
        ),
    );
    app.derive_rule(
        RULE_CURRENCY,
        crate::meta::derived::or_gone(
            |ctx: &crate::ctx::ReadCtx<'_>, scope: &crate::meta::derived::DeriveScope<'_>| {
                let d = contract_defaults(ctx, &basis(scope, card_side(scope)))?;
                Ok(d.currency.map(|id| Value::String(id.to_string())))
            },
        ),
    );
    app.derive_rule(
        RULE_VAT_MODE,
        crate::meta::derived::or_gone(
            |ctx: &crate::ctx::ReadCtx<'_>, scope: &crate::meta::derived::DeriveScope<'_>| {
                let d = contract_defaults(ctx, &basis(scope, card_side(scope)))?;
                Ok(d.vat_mode.map(|m| Value::String(m.code().to_string())))
            },
        ),
    );
    app.derive_rule(
        RULE_ACTIVITY,
        crate::meta::derived::or_gone(
            |ctx: &crate::ctx::ReadCtx<'_>, scope: &crate::meta::derived::DeriveScope<'_>| {
                let d = contract_defaults(ctx, &basis(scope, card_side(scope)))?;
                Ok(Some(Value::String(d.activity.code().to_string())))
            },
        ),
    );
    app.derive_rule(
        RULE_IMPORT_DEADLINE,
        crate::meta::derived::or_gone(
            |ctx: &crate::ctx::ReadCtx<'_>, scope: &crate::meta::derived::DeriveScope<'_>| {
                let d = contract_defaults(ctx, &basis(scope, card_side(scope)))?;
                Ok(Some(Value::Bool(d.import_deadline)))
            },
        ),
    );
    app.build_step(add_term_sources);
}

/// A `build` step: the field of every [`ContractTermSources`] contribution becomes a source of «Вид
/// договору» and «Вид діяльності», so changing it derives them again. A field the card does not
/// have is an error.
fn add_term_sources(app: &mut AppBuilder, errors: &mut Vec<String>) {
    let sources: Vec<(&'static str, String)> = app
        .contributed::<ContractTermSources>()
        .iter()
        .map(|c| (c.item().field, c.module().as_str().to_string()))
        .collect();
    let Some(entry) = app.catalogs.get_mut(<Contract as Kind>::CODE) else {
        return;
    };
    let f = <ContractData as FieldSet>::F;
    for (source, module) in sources {
        if !entry.meta.fields.iter().any(|x| x.name == source) {
            errors.push(format!(
                "module `{module}`: the terms of a contract are derived from `{source}`, which is not a field of the card `contract`"
            ));
            continue;
        }
        for field in entry
            .meta
            .fields
            .iter_mut()
            .filter(|x| x.name == f.kind.name() || x.name == f.activity.name())
        {
            if let Some(d) = field.derive.as_mut()
                && !d.from.iter().any(|s| s == source)
            {
                d.from.push(source.to_string());
            }
        }
    }
}
