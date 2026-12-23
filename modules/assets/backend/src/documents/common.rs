//! Rules several documents of the module share: the rows of the table `assets` (paths and
//! messages, the card of a row, duplicates), the state «before this document», the VAT of the
//! rows and the contract of a document, the assets of a base document («ввести на підставі»),
//! the tax cost threshold of fixed assets on a date (ПКУ пп. 14.1.138).

use engine::meta::Condition;
use std::collections::BTreeMap;

use engine::assets::FixedAsset;
use engine::core_catalogs::{CashFlowActivity, ContractData};
use engine::fx::{DocumentValuation, document_valuation};
use engine::kinds::{Contract, Counterparty, Currency as CurrencyItem};
use engine::prelude::*;
use engine::settlements::{self, Deal};
use engine::typed::{DocDraft, DocFields, Ref, TypedDocument, TypedRow};
use engine::vat::VatRate;
use kernel::{CurAmount, Currency, FxRate, NetAmount};

use super::{ASSETS, ASSETS_LABEL};
use crate::model::AssetCard;
#[cfg(doc)]
use crate::model::choice::asset_choices;

pub(crate) fn path(i: usize, field: &str) -> String {
    format!("{ASSETS}[{i}].{field}")
}

pub(crate) fn row_msg(i: usize, msg: impl AsRef<str>) -> String {
    format!("{ASSETS_LABEL}, рядок {}: {}", i + 1, msg.as_ref())
}

/// Error bound to a row field.
pub(crate) fn row_error(i: usize, field: &str, msg: impl AsRef<str>) -> Error {
    Error::field(path(i, field), row_msg(i, msg))
}

/// The asset of a row of the table `assets` in any document of the module. Every document declares
/// the field `asset` with the same label, type and key (only the choice of assets by state differs,
/// [`asset_choices`]); it supplies the field name for the messages of the rows.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub(crate) struct RowAsset {
    #[field(label = "Необоротний актив")]
    pub asset: Ref<FixedAsset>,
}

/// The name of the asset field of every row of the table `assets`.
pub(crate) const ASSET_FIELD: &str = RowAsset::F.asset.name();

/// Re-binds a validation error of a card to the row's `asset` field.
pub(crate) fn card_error(i: usize, e: Error) -> Error {
    if matches!(e, Error::NotFound { .. }) {
        return row_error(i, ASSET_FIELD, "необоротний актив не знайдено");
    }
    // Only field messages are bound to the row; any other error passes through unchanged.
    let Error::Validation { messages } = e else {
        return e;
    };
    Error::Validation {
        messages: messages
            .into_iter()
            .map(|m| FieldError::new(path(i, ASSET_FIELD), row_msg(i, m.message)))
            .collect(),
    }
}

/// Loads the card of a row's asset.
pub(crate) fn row_card(
    ctx: &dyn PostingReads,
    org: &Id,
    i: usize,
    asset: Ref<FixedAsset>,
) -> Result<AssetCard> {
    AssetCard::load(ctx, org, asset).map_err(|e| card_error(i, e))
}

/// The asset card of a draft row (for the form and the recalculation): `None` while no asset is
/// chosen, it is not found or its card is malformed.
pub(crate) fn draft_card(
    ctx: &dyn engine::BoundedReads,
    asset: Option<Ref<FixedAsset>>,
) -> Result<Option<AssetCard>> {
    let Some(asset) = asset else {
        return Ok(None);
    };
    Ok(ctx
        .catalog_item_opt(&asset.id())?
        // saturate: a card that does not parse yet (an incomplete draft) has no accounting data
        .and_then(|item| AssetCard::parse(&item).ok()))
}

/// Common checks of the assets table: at least one row and no duplicate assets. `assets` holds the
/// asset of each row, blank where none is chosen.
pub(crate) fn check_rows(
    assets: impl IntoIterator<Item = Option<Ref<FixedAsset>>>,
    errors: &mut Vec<FieldError>,
) {
    let assets: Vec<Option<Ref<FixedAsset>>> = assets.into_iter().collect();
    if assets.is_empty() {
        errors.push(FieldError::new(
            ASSETS,
            "Додайте хоча б один необоротний актив",
        ));
    }
    let mut seen: BTreeMap<Ref<FixedAsset>, usize> = BTreeMap::new();
    for (i, asset) in assets.into_iter().enumerate() {
        if let Some(asset) = asset {
            if let Some(first) = seen.get(&asset) {
                errors.push(FieldError::new(
                    path(i, ASSET_FIELD),
                    row_msg(i, format!("актив уже вказано в рядку {}", first + 1)),
                ));
            } else {
                seen.insert(asset, i);
            }
        }
    }
}

/// Bound for "state before this document" usable in `recalc` (the document may be unsaved).
pub(crate) fn display_bound(doc: &Document) -> MomentBound {
    if doc.seq == 0 {
        MomentBound::end_of_day(doc.date)
    } else {
        MomentBound::Before(doc.moment())
    }
}

/// Whether the document's counterparty is a VAT payer on the document date (the core's dated
/// status, `engine::vat::counterparty_vat_payer_on`; a nonresident never is); `true` while no
/// counterparty is chosen.
pub(crate) fn counterparty_is_vat_payer(
    ctx: &dyn engine::BoundedReads,
    counterparty: Option<Ref<Counterparty>>,
    on: Date,
) -> Result<bool> {
    let Some(cp) = counterparty else {
        return Ok(true);
    };
    Ok(match ctx.catalog_item_opt(&cp.id())? {
        Some(c) => engine::vat::counterparty_vat_payer_on(&c.data, on)?,
        None => true,
    })
}

/// The VAT on a price without VAT at a row's rate (none for a blank rate or a rate without VAT:
/// exempt, not an object, a non-payer).
pub(crate) fn vat_on(rates: &engine::vat::VatRates, net: Amount, rate: Option<VatRate>) -> Amount {
    // saturate: a blank VAT rate of a row means no VAT (see the doc comment above)
    rate.map_or(Amount::ZERO, |r| {
        rates.on_net(r, NetAmount::from_amount(net)).vat()
    })
}

/// Whether the rate charges VAT at a percent (20 %, 14 %, 7 %, 0 %): a row with it is a VAT
/// event of its rate ([`VatRate::has_percent`] of the core).
fn has_percent(rate: Option<VatRate>) -> bool {
    rate.is_some_and(VatRate::has_percent)
}

/// A row with an amount without VAT and a rate (the receipt, the sale): its VAT and total are
/// recalculated ([`recalc_vat_rows`]) and its VAT events are grouped by rate
/// ([`vat_events_by_rate`]).
pub(crate) trait VatLine {
    /// The amount without VAT (zero if blank).
    fn net(&self) -> Amount;
    /// The rate of VAT.
    fn rate(&self) -> Option<VatRate>;
    /// Sets the VAT and the total with VAT.
    fn set_vat(&mut self, vat: Amount, total: Amount);
}

/// The VAT of one document's rows, in row order. The VAT of each rate is computed on the total
/// amount without VAT of the rows at that rate and distributed over them by the largest remainder
/// ([`engine::vat::math::by_lines`]). Without `charged` there is none (a party that is not a VAT
/// payer, ПКУ ст. 180, п. 198.6).
pub(crate) fn line_vats<L: VatLine>(
    rates: &engine::vat::VatRates,
    rows: &[L],
    charged: bool,
) -> Vec<Amount> {
    let mut out = vec![Amount::ZERO; rows.len()];
    if !charged {
        return out;
    }
    // A row without a rate bears no VAT.
    let mut idx = Vec::with_capacity(rows.len());
    let mut lines: Vec<(&str, Amount)> = Vec::with_capacity(rows.len());
    for (i, r) in rows.iter().enumerate() {
        if let Some(rate) = r.rate() {
            idx.push(i);
            lines.push((rate.code(), r.net()));
        }
    }
    let vats = engine::vat::math::by_lines(rates, engine::vat::math::LinesBase::Net, &lines);
    for (i, vat) in idx.into_iter().zip(vats) {
        out[i] = vat;
    }
    out
}

/// Recalculates the VAT and totals of the rows ([`line_vats`]) and returns the totals without VAT
/// and of VAT. Without `charged` the rows carry no VAT (a party that is not a VAT payer, ПКУ
/// ст. 180, п. 198.6).
pub(crate) fn recalc_vat_rows<L: VatLine>(
    rates: &engine::vat::VatRates,
    rows: &mut [L],
    charged: bool,
) -> (Amount, Amount) {
    let (mut net_total, mut vat_total) = (Amount::ZERO, Amount::ZERO);
    let vats = line_vats(rates, rows, charged);
    for (row, vat) in rows.iter_mut().zip(vats) {
        let net = row.net();
        row.set_vat(vat, net + vat);
        net_total += net;
        vat_total += vat;
    }
    (net_total, vat_total)
}

/// VAT events of a receipt grouped by rate: `(rate code, gross, vat)`; rows without a percent
/// (exempt, not an object, a non-payer) are skipped.
pub(crate) fn vat_events_by_rate<L: VatLine>(
    rates: &engine::vat::VatRates,
    rows: &[L],
) -> Vec<(String, Amount, Amount)> {
    events_by_rate(rates, rows, has_percent)
}

/// A sale's VAT events grouped by rate, as `(rate code, gross, vat)`. They cover the rates with a
/// percentage (20 %, 14 %, 7 %, the zero rates of ст. 195 ПКУ), an exempt supply (ст. 197, підрозд.
/// 2 розд. XX ПКУ: a tax invoice «Без ПДВ», code 903, lines 5 and 5.1 of the return) and a supply
/// that is not an object of VAT (ст. 196, п. 185.1 ПКУ: no tax invoice, line 5 only; the event
/// `NOT_OBJECT`, [`engine::vat::VAT_EVENT_NOT_OBJECT`]). The event carries the code of a rate
/// without VAT ([`engine::vat::VatEvent::rate`]). Rows of a non-payer are skipped, as it draws up
/// no tax invoice (п. 201.1 ПКУ).
pub(crate) fn supply_events_by_rate<L: VatLine>(
    rates: &engine::vat::VatRates,
    rows: &[L],
) -> Vec<(String, Amount, Amount)> {
    events_by_rate(rates, rows, |r| {
        has_percent(r) || matches!(r, Some(VatRate::Exempt | VatRate::NotObject))
    })
}

fn events_by_rate<L: VatLine>(
    rates: &engine::vat::VatRates,
    rows: &[L],
    takes: fn(Option<VatRate>) -> bool,
) -> Vec<(String, Amount, Amount)> {
    let mut by_rate: BTreeMap<String, (Amount, Amount)> = BTreeMap::new();
    for (row, vat) in rows.iter().zip(line_vats(rates, rows, true)) {
        let rate = row.rate();
        let Some(code) = rate.filter(|_| takes(rate)).map(VatRate::code) else {
            continue;
        };
        let net = row.net();
        let e = by_rate.entry(code.to_string()).or_default();
        e.0 += net + vat;
        e.1 += vat;
    }
    by_rate
        .into_iter()
        .filter(|(_, (gross, _))| !gross.is_zero())
        .map(|(r, (g, v))| (r, g, v))
        .collect()
}

/// The contract field of an assets document (`ctor` of its field): a contract of the organization
/// and of the counterparty in `cp_field`, of the `kinds` given (texts of `check_contract`), filled
/// in when it is the only one. The organization goes first, as the chips read («Організація ·
/// Контрагент · Вид»).
pub(crate) fn asset_contract(name: &str, label: &str, cp_field: &str, kinds: &[&str]) -> FieldMeta {
    let mut f = engine::core_catalogs::contract_ref(name, label, cp_field, kinds);
    f.choice.insert(
        0,
        ChoiceParam::context("$org", ChoiceContextKey::Org)
            .message("Договір «{value}» належить іншій організації"),
    );
    f
}

/// The choice conditions of `f` apply only while `field` has one of `values`.
pub(crate) fn only_when(mut f: FieldMeta, field: &str, values: &[&str]) -> FieldMeta {
    f.choice = f
        .choice
        .into_iter()
        .map(|p| p.when(Condition::field_in(field, values)))
        .collect();
    f
}

/// Checks that a contract belongs to the counterparty and the organization (errors bound to
/// the field `contract_field` of the header).
pub(crate) fn check_contract(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    contract_field: &str,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let Some(item) = ctx.catalog_item_opt(&contract.id())? else {
        return Ok(());
    };
    let f = ContractData::F;
    if item
        .data
        .read(f.counterparty)?
        .is_some_and(|c| c != counterparty)
    {
        errors.push(FieldError::new(
            contract_field,
            engine::choice::fill_placeholder(
                "Договір «{value}» укладено з іншим контрагентом",
                "value",
                &item.name,
            ),
        ));
    }
    let contract_org = item.org.or(item.data.read(f.org)?.map(|o| o.id()));
    if contract_org.is_some_and(|o| o != *org) {
        errors.push(FieldError::new(
            contract_field,
            format!("Договір «{}» належить іншій організації", item.name),
        ));
    }
    Ok(())
}

/// A module document that serves as the base of another one («ввести на підставі»): its rows name
/// the assets the new document takes (`engine::typed::FromBasis`).
pub trait AssetSource: TypedDocument + Sized {
    /// The assets in the rows of the base document, as entered (blank ones are skipped).
    fn row_assets(basis: &DocDraft<Self>) -> Vec<Option<Ref<FixedAsset>>>;
}

/// The assets of the base without duplicates, in the order of its rows.
pub(crate) fn source_assets<B: AssetSource>(basis: &DocDraft<B>) -> Vec<Ref<FixedAsset>> {
    let mut out: Vec<Ref<FixedAsset>> = Vec::new();
    for asset in B::row_assets(basis).into_iter().flatten() {
        if !out.contains(&asset) {
            out.push(asset);
        }
    }
    out
}

/// The assets of the base document that a one-time action (commissioning, disposal,
/// reclassification to held for sale) still applies to at the end of `date`. The usage of each
/// asset by its documents decides (`can`, the state the posting of the action rejects by), so a
/// document entered without the base document counts too. A second such document entered «на
/// підставі» the same one offers only the assets the first one left.
pub(crate) fn assets_left<B: AssetSource>(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    basis: &DocDraft<B>,
    date: Date,
    can: impl Fn(&crate::queries::state::Usage) -> bool,
) -> Result<Vec<Ref<FixedAsset>>> {
    let at = MomentBound::end_of_day(date);
    let mut out = Vec::new();
    for asset in source_assets(basis) {
        if can(&crate::queries::state::usage(ctx, org, asset, at)?) {
            out.push(asset);
        }
    }
    Ok(out)
}

/// Tax cost threshold of fixed assets in force on a date (`None` before the first value of the
/// parameter: no check; ПКУ пп. 14.1.138).
pub fn tax_threshold(ctx: &dyn PostingReads, on: Date) -> Result<Option<Amount>> {
    crate::model::groups::TAX_THRESHOLD.on(ctx, on)
}

// --- the currency of the contract --------------------------------------------

/// The currency fields of a document under a contract in a foreign currency, shown as in the trade
/// documents: the read-only «Валюта договору» and «Курс НБУ на дату документа», and the hidden flag
/// and code that the totals line reads. The row amounts and the totals `amount`, `vat`, `total` are
/// in the contract currency, and `totalUah` is in hryvnias. A document in hryvnias has none of
/// these fields ([`put_contract_currency`]).
#[derive(DocFields, Debug, Clone, PartialEq, Default)]
pub struct ContractCurrencyFields {
    #[field(
        label = "Валюта договору",
        read_only,
        computed,
        hint = "Береться з договору в іноземній валюті: суми рядків — у цій валюті",
        visible_when(Condition::field_in(Self::F.foreign_currency, &["true"]))
    )]
    pub currency: Option<Ref<CurrencyItem>>,
    #[field(
        label = "Курс НБУ на дату документа",
        read_only,
        hint = "Курс НБУ валюти договору на дату документа: за ним у гривні — частина, не покрита авансом (аванс — за курсом дня його сплати)",
        visible_when(Condition::field_in(Self::F.foreign_currency, &["true"]))
    )]
    pub currency_rate: Option<Rate>,
    /// The document is in the foreign currency of its contract.
    #[field(label = "Документ у валюті договору", read_only, hidden)]
    pub foreign_currency: bool,
    /// The code of the contract currency (`EUR`), for the totals line.
    #[field(label = "Код валюти договору", read_only, hidden)]
    pub currency_code: Option<Currency>,
}

/// The name of a document's contract when it is a foreign-currency contract of operating activity
/// (its field «Вид діяльності» is «Операційна» or not set). The exchange differences of the debt
/// for a non-current asset under it go to 714 / 945 (the shared core rule, `engine::fx::activity`),
/// although buying and selling non-current assets is investing activity (НП(С)БО 1 розд. I п. 3),
/// whose differences are other income and expenses, 744 / 974 (НП(С)БО 21 п. 8 абз. 3); the
/// documents of the module warn about this. `None` if there is no contract, or it is in hryvnias or
/// of investing or financing activity.
pub(crate) fn operating_currency_contract(
    ctx: &dyn engine::posting::BoundedReads,
    contract: Option<Ref<Contract>>,
) -> Result<Option<String>> {
    let item = match contract {
        Some(c) => ctx.catalog_item_opt(&c.id())?,
        None => None,
    };
    let Some(item) = item else {
        return Ok(None);
    };
    if !engine::fx::is_foreign(&engine::fx::currency_of(ctx, &item)?) {
        return Ok(None);
    }
    Ok(
        match engine::fx::activity::contract_activity(ctx, &item.id)? {
            Some(CashFlowActivity::Investing | CashFlowActivity::Financing) => None,
            Some(CashFlowActivity::Operating) | None => Some(item.name),
        },
    )
}

/// Fills a document's [`ContractCurrencyFields`] from its contract. For a contract in a foreign
/// currency it sets the currency, its code and the NBU rate on the document date (no rate while
/// none is set; the posting is then rejected). For a contract in hryvnias, or none yet, it clears
/// them. Returns `true` if the contract is in a foreign currency.
pub(crate) fn put_contract_currency(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    contract: Option<Ref<Contract>>,
) -> Result<bool> {
    let f = ContractCurrencyFields::F;
    let item = match contract {
        Some(c) => ctx.catalog_item_opt(&c.id())?,
        None => None,
    };
    let currency = match &item {
        Some(c) => c.data.read(ContractData::F.currency)?,
        None => None,
    };
    let code = match (&item, currency) {
        (Some(c), Some(_)) => Some(engine::fx::currency_of(ctx, c)?),
        _ => None,
    };
    match (currency, code) {
        (Some(id), Some(code)) if engine::fx::is_foreign(&code) => {
            let parsed = Currency::parse(&code).map_err(|e| Error::validation(e.to_string()))?;
            doc.header.write(f.foreign_currency, true);
            doc.header.write(f.currency, id);
            doc.header.write(f.currency_code, parsed);
            match ctx.rate_opt(&code, doc.date)? {
                Some(rate) => doc.header.write(f.currency_rate, rate),
                None => doc.header.unset(f.currency_rate),
            }
            Ok(true)
        }
        _ => {
            doc.header.unset(f.foreign_currency);
            doc.header.unset(f.currency);
            doc.header.unset(f.currency_code);
            doc.header.unset(f.currency_rate);
            Ok(false)
        }
    }
}

/// The hryvnia valuation of a document of `total` (in the currency of the contract of `deal`)
/// against the balance of the contract before the document, by the core rule shared with trade
/// (`engine::fx::document_valuation` at the rate of the document, `engine::fx::deal_rate`): the
/// part covered by an advance under the contract is taken at the hryvnias of that advance (a
/// non-monetary item, НП(С)БО 21 п. 6), the rest at the NBU rate of the date of recognition (п. 5).
/// `DocumentValuation::rows` holds the rows with the base and VAT of each in hryvnias. The form
/// («Усього, грн»), the entries and the movement of `settlements` all take this one valuation.
pub(crate) fn valuation_of(
    ctx: &PostingCtx<'_>,
    deal: &Deal,
    balance: settlements::Balance,
    total: Amount,
) -> Result<DocumentValuation> {
    let rate = deal_rate_at(ctx, deal, ctx.date())?;
    document_valuation(balance, CurAmount::new(total, rate.currency()), &rate)
}

/// [`valuation_of`] for a draft (`fill`: «Усього, грн» of a contract in a foreign currency): the
/// valuation that posting `doc` books, obtained with bounded reads. It takes the balance of the
/// contract just before the document without the document's own movements
/// (`settlements::queries::balance_at`, the key of the register and the ledger of the contract) at
/// the rate of its date.
pub(crate) fn draft_valuation(
    ctx: &dyn BoundedReads,
    doc: &Document,
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    side: settlements::Side,
    total: Amount,
) -> Result<DocumentValuation> {
    let deal = settlements::deal::deal_of(
        ctx,
        counterparty.id(),
        &ctx.catalog_item_of(<Contract as engine::typed::Kind>::CODE, &contract.id())?,
    )?;
    let balance = settlements::queries::balance_at(
        ctx,
        &doc.org,
        doc.date,
        MomentBound::Before(doc.moment()),
        &Exclude::recorder(doc.id),
        counterparty,
        contract,
        side,
    )?;
    let rate = deal_rate_at(ctx, &deal, doc.date)?;
    document_valuation(balance, CurAmount::new(total, rate.currency()), &rate)
}

/// The rate for documents of `deal` on `date` (`engine::fx::deal_rate` of a posting on its document
/// date): the NBU rate of the contract currency, 1 for the hryvnia.
fn deal_rate_at(ctx: &dyn BoundedReads, deal: &Deal, date: Date) -> Result<FxRate> {
    if !deal.foreign() {
        return Ok(FxRate::uah());
    }
    let currency =
        Currency::parse(deal.currency.trim()).map_err(|e| Error::validation(e.to_string()))?;
    FxRate::entered(currency, ctx.rate(currency.as_str(), date)?)
        .map_err(|e| Error::validation(e.to_string()))
}

/// A row in hryvnias, for the VAT on its base ([`vat_events_by_rate`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct UahLine {
    pub net: Amount,
    pub rate: Option<VatRate>,
}

impl VatLine for UahLine {
    fn net(&self) -> Amount {
        self.net
    }
    fn rate(&self) -> Option<VatRate> {
        self.rate
    }
    fn set_vat(&mut self, _vat: Amount, _total: Amount) {}
}

/// The problem with a card's tax group given the cost of the asset on the commissioning date: first
/// the fixed asset threshold (ПКУ пп. 14.1.138, [`tax_threshold`]), then the threshold of the row
/// of group 4 «З них: електронно-обчислювальні машини, …» (пп. 138.3.3,
/// `assets.tax_computer_threshold`). A norm is not checked before its first version.
pub fn tax_group_cost_problem(
    ctx: &dyn PostingReads,
    card: &crate::model::catalogs::fixed_asset::AssetCard,
    cost: Amount,
    on: Date,
) -> Result<Option<String>> {
    use crate::model::groups::{
        SUBGROUP_THRESHOLD, subgroup_threshold_problem, tax_threshold_problem,
    };
    if let Some(limit) = tax_threshold(ctx, on)?
        && let Some(problem) =
            tax_threshold_problem(card.account.code(), card.tax_group, cost, limit)
    {
        return Ok(Some(problem));
    }
    if card.tax_group.priced_above
        && let Some(limit) = SUBGROUP_THRESHOLD.on(ctx, on)?
    {
        return Ok(subgroup_threshold_problem(card.tax_group, cost, limit));
    }
    Ok(None)
}

/// Ends the suspension of depreciation for an asset that comes out of it (`assets.suspended −1`):
/// it is fit for use again after an improvement, or it leaves use (a disposal, a reclassification
/// to held for sale). No suspension is left on an asset that is no longer in use.
pub(crate) fn end_suspension(
    ctx: &dyn PostingReads,
    org: &Id,
    asset: Ref<FixedAsset>,
    at: MomentBound,
    set: &mut MovementSet,
) -> Result<()> {
    use engine::typed::RegisterRecord as _;
    if crate::queries::state::suspension(ctx, org, asset, at)?.is_some() {
        set.movement(crate::registers::SuspendedRecord::one(asset).expense());
    }
    Ok(())
}

/// The rule for the VAT rate of a row in «Надходження необоротних активів» and «Вибуття необоротних
/// активів» (`engine::meta::derived`): it sets the rate until the accountant changes it. A
/// `default_value` of 20 would keep 20 % over the treatment of the operation.
pub const LINE_RATE: &str = "assets.lineRate";

/// The VAT rate of a row of an asset document ([`LINE_RATE`]). A purchase from a resident supplier,
/// or a sale by an organization, that is not a VAT payer on the date gets «не є платником»
/// (ст. 180, п. 198.6, 201.1 ПКУ; the same axis (а) as the rule of the lines
/// `engine::vat::apply_line_rates`). Otherwise the row takes the rate the operation forces (a
/// contract without VAT, an export), else the basic rate on the date (пп. «а» п. 193.1 ПКУ; an
/// asset card has no rate of its own).
fn line_rate(
    ctx: &dyn engine::BoundedReads,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let (Some(org), Some(date)) = (s.org, s.date) else {
        return Ok(None);
    };
    let mut doc = Document::new(s.form, org, date);
    doc.header = s.header.clone();
    let side = if s.form == super::asset_receipt::RECEIPT {
        settlements::Side::Supplier
    } else {
        settlements::Side::Customer
    };
    if side == settlements::Side::Supplier
        && let Some(t) = engine::vat::line_vat_treatment(ctx, &doc, side)?
    {
        return Ok(Some(Value::String(t.code)));
    }
    // A sale by an organization that is not a VAT payer on the date gets «не є платником» (ст. 180
    // ПКУ). The status of a nonresident supplier is not the rate of a purchase: the import is taxed
    // at customs (п. 187.8 ПКУ).
    let t = engine::vat::vat_treatment(ctx, &doc, side, "contract")?;
    let rate = match VatRate::parse(&t.code) {
        Some(r) if t.forced && (side == settlements::Side::Customer || !t.is_non_payer()) => r,
        _ => engine::vat::VatRates::on(ctx, date)?.standard()?,
    };
    Ok(Some(Value::String(rate.code().to_string())))
}

/// Registers the rules of the derived fields of the module's documents.
pub(crate) fn register_derived(m: &mut ModuleBuilder<'_>) {
    use super::asset_disposal as d;
    m.derive_rule(
        d::RESIDUAL_ACCOUNT_RULE,
        engine::meta::derived::or_gone(d::derive_residual_account),
    );
    m.derive_rule(
        d::INPUT_VAT_RULE,
        engine::meta::derived::or_gone(d::derive_input_vat),
    );
    m.derive_rule(
        super::asset_untaxed_use::INPUT_VAT_RULE,
        engine::meta::derived::or_gone(super::asset_untaxed_use::derive_input_vat),
    );
    m.derive_rule(
        LINE_RATE,
        engine::meta::derived::or_gone(
            |ctx: &engine::ReadCtx<'_>, s: &engine::meta::derived::DeriveScope<'_>| {
                line_rate(ctx, s)
            },
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vat_helpers() {
        let a = |s: &str| -> Amount { s.parse().unwrap() };
        assert_eq!(
            vat_on(
                &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
                a("30000"),
                Some(VatRate::Twenty)
            ),
            a("6000.00")
        );
        assert_eq!(
            vat_on(
                &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
                a("100.05"),
                Some(VatRate::Seven)
            ),
            a("7.00")
        );
        assert_eq!(
            vat_on(
                &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
                a("100"),
                Some(VatRate::Exempt)
            ),
            Amount::ZERO
        );
        assert_eq!(
            vat_on(
                &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
                a("100"),
                None
            ),
            Amount::ZERO
        );
    }

    #[test]
    fn row_messages() {
        assert_eq!(path(2, "asset"), "assets[2].asset");
        assert_eq!(row_msg(0, "помилка"), "Необоротні активи, рядок 1: помилка");
        let e = card_error(1, Error::validation("Картка погана"));
        let Error::Validation { messages } = e else {
            panic!()
        };
        assert_eq!(messages[0].field, "assets[1].asset");
        assert_eq!(
            messages[0].message,
            "Необоротні активи, рядок 2: Картка погана"
        );
    }
}
