//! «Вибуття необоротних активів»: the sale or liquidation of non-current assets.
//!
//! For an asset in use, in this order:
//! 1. depreciation for the month of disposal (П(С)БО 7 п. 29: depreciation stops from the month
//!    *after* disposal), unless switched off in the document;
//! 2. for low-value assets, the rest of the cost (the second 50% of the 50/50 method);
//! 3. write-off of accumulated depreciation: Dt 131/132/133 Ct 10x;
//! 4. write-off of the residual value:
//!    - sale (П(С)БО 27, Наказ 291): through 286 «Необоротні активи та групи вибуття, утримувані
//!      для продажу», Dt 286 Ct 10x, then Dt 943 Ct 286;
//!    - liquidation: Dt 976 Ct 10x.
//!
//! An asset held for sale (reclassified by «Переведення до утримуваних для продажу») is no longer
//! depreciated: its 286 balance is written off by Dt 943 Ct 286 (sale) or Dt 976 Ct 286
//! (liquidation); for a low-value asset the tax rest of the cost is accrued.
//!
//! A liquidation of a fixed asset by an organization that is a VAT payer is a supply (ПКУ п. 189.9,
//! [`liquidation_vat`]): Dt 976 Ct 641 on the larger of the ordinary price and the carrying amount,
//! and the event of the tax invoice of type 05, unless the header names a ground without
//! liabilities (`vatExemption`).
//!
//! Then for every asset: the tax register (tax cost and accumulated tax depreciation are written
//! off); for a sale: the buyer's debt Dt 377 (or 361) Ct 712 (with VAT), Dt 712 Ct 643 (the VAT
//! covered by an advance) and Dt 712 Ct 641 (the rest of the VAT) and `vat_events` (out, shipment).
//!
//! The account of the buyer's debt is the header field `debtAccount` (Інструкція № 291 relates
//! рах. 36 to the debts «за відвантажену продукцію, товари, виконані роботи й послуги»; the debt
//! for a sold non-current asset is «інша» — 377, Balance line 1155, МР № 433 п. 2.27, 2.32):
//! * `377` «Розрахунки з іншими дебіторами» (the default of a new document; documents saved before
//!   the field existed, without it, post the same way): the debt stays outside `settlements`; an
//!   advance received earlier under the contract is offset Dt 681 Ct 377 and that offset moves
//!   `settlements` (it closes the advance). «Оплата від покупця» under the contract closes the
//!   debit balance of 377 of the contract (Дт 311 Кт 377) after the debt of the register and before
//!   an advance (mod-cash), so the payment is not booked as an advance on 681 with the VAT of an
//!   advance.
//! * `361`, the accountant's choice: the customer debt account of the core settlements service
//!   (361, or `settlement_accounts.customers` of the policy; 362 for a nonresident). The debt is
//!   recorded in `settlements` (customer, +total with VAT) and an advance is offset Dt 681 Ct 361;
//!   the reconciliation act and «Стан розрахунків» show it (П(С)БО 10 п. 6).
//!
//! A sale under a contract in a foreign currency: the prices of the rows are in the currency of the
//! contract; the income and the debt in hryvnias use the same valuation as trade
//! (`engine::fx::document_valuation`, НП(С)БО 21 п. 5, 6): the part covered by an advance received
//! (681) at the hryvnias of the advance, the rest at the NBU rate of the date; the debt (362, 377)
//! and the offset of the advance carry the currency amount, the VAT of a row is that of its base in
//! hryvnias, and the minimum base compares that base.
//!
//! The cash-flow line of the payment («Надходження від реалізації необоротних активів», form № 3,
//! line 3205) follows the contract of investing activity.
//!
//! A sale at the rate «Звільнено» or «Не є об'єктом оподаткування» of an asset bought with VAT (the
//! row field `inputVat`) gives the compensating liabilities of п. 198.5 ПКУ ([`compensating`]): Dt
//! 949 Ct 641 on the balance (residual) value at the start of the month (п. 189.1 ПКУ) and the
//! event of the consolidated tax invoice of type 09 / 08.
//!
//! Minimum VAT base of a sale (п. 188.1 ПКУ): the base of a supply of a non-current asset is not
//! lower than its balance (residual) value by the accounting data at the start of the reporting
//! (tax) period of the supply, that is, the start of the month of the document (for an asset that
//! came on the balance during the month: its carrying amount at the sale). When the price without
//! VAT is lower, the VAT on the difference is a tax liability of the seller that is not charged to
//! the buyer: Dt 949 (expense item `vat_min_base`) Ct 641 and a `vat_events` movement
//! `event = min_base`, the event of the tax invoice of type 15 that `mod-vat` draws up. As for
//! goods in `mod-trade`, it applies only to an organization that is a VAT payer, at the rates 20 /
//! 14 / 7 % (the accounting policy cannot switch the control off, п. 188.1 абз. 2 ПКУ).

pub mod compensating;
pub mod credit_share;
pub mod liquidation_vat;
mod meta;
pub(crate) mod min_base;
pub mod non_business;
pub(crate) mod posting;
mod validate;

pub mod print {
    pub mod asset_sale_act;
    pub mod na3;
    pub mod oz3;
}

pub use meta::{
    CREDIT_SHARE_HINT, CREDIT_SHARE_LABEL, DebtAccount, DisposalHeader, DisposalHeaderDraft,
    DisposalLine, DisposalLineDraft, DisposalOp, DisposalOpDraft, DisposalOpKind, DisposalTables,
    DisposalTotals, InputVat, VatExemption,
};
/// The balance (residual) value at the start of the month of a date (п. 188.1, 189.1 ПКУ): the
/// minimum base of a sale and the base of the compensating liabilities of п. 198.5.
pub(crate) use min_base::vat_floor as min_base_floor;

use engine::acc;
use engine::analytics::{CostAddress, DraftAddress};
use engine::core_catalogs::IncomeItem;
use engine::document::Phase;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{
    Basis, DocDraft, FieldSet, FromBasis, Kind, Operation, Remainder, Taken, TypedRow,
};

use super::common::{
    AssetSource, display_bound, draft_card, draft_valuation, put_contract_currency, recalc_vat_rows,
};
use crate::domain::accrual::Balances;
use crate::queries::state;
use engine::settlements::Side;

engine::document_kind!(
    /// «Вибуття необоротних активів».
    pub AssetDisposal = "assets.disposal"
);

/// Code of the document type.
pub const DISPOSAL: &str = AssetDisposal::CODE;

/// Accounts of the buyer's debt for a sale.
pub const DEBT_ACCOUNTS: &[(&str, &str)] = DebtAccount::OPTIONS;

/// Text of an unsuitable account of the residual value (choice conditions and `validate`).
pub(super) const RESIDUAL_ACCOUNT_TEXT: &str = "Рахунок {value} не підходить для списання залишкової вартості: потрібен субрахунок класу 9 зі статтями витрат (наприклад, 943 або 976)";

/// Default account of the residual value by kind. Under Наказ 291 in its current wording a sold
/// non-current asset (held for sale, П(С)БО 27) is written off from 286 to 943 «Собівартість
/// реалізованих виробничих запасів» (its sale price is income on 712); 972 is «Втрати від зменшення
/// корисності активів» and does not fit a sale. A liquidation is written off to 976 «Списання
/// необоротних активів».
pub fn default_residual_account(kind: DisposalOpKind) -> &'static str {
    match kind {
        DisposalOpKind::Sale => acc::COST_OF_MATERIALS_SOLD.code(),
        DisposalOpKind::Liquidation => acc::NONCURRENT_ASSET_WRITE_OFF.code(),
    }
}

/// The residual value account of a header: the account of its cost address or, if blank, the
/// account of the kind ([`default_residual_account`]).
pub fn residual_account_of(expense: Option<&CostAddress>, kind: DisposalOpKind) -> String {
    expense.map_or_else(
        || default_residual_account(kind).to_string(),
        |a| a.account.code().to_string(),
    )
}

impl DocumentType for AssetDisposal {
    fn meta(&self) -> DocumentTypeMeta {
        meta::meta()
    }

    fn new_draft(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        let h = DisposalHeader::F;
        // The cost address of the residual value stays blank: its account follows the kind (943 for
        // a sale, 976 for a liquidation), and its item is «Списання необоротних активів».
        if let Some(item) = IncomeItem::ASSET_SALE.find(ctx)? {
            doc.header.write(h.income_item, item);
        }
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let at = display_bound(doc);
        let org = doc.org;
        let kind = DisposalHeader::read_draft(&doc.header)
            // saturate(input): the value comes from a form being typed or saved; the generic check
            // on save reports a malformed field
            .value
            .kind
            .as_ref()
            .map(DisposalOp::draft_kind);
        // An item of the residual value chosen without an account gets a derived one
        // ([`RESIDUAL_ACCOUNT_RULE`]).
        // saturate(input): `fill` reads the input of a form, a card or a draft before it is saved;
        // the generic check of the save names a malformed field
        let header = DisposalHeader::read_draft(&doc.header).value;
        let sale = kind == Some(DisposalOpKind::Sale);
        let f = DisposalLine::F;
        let table = DisposalTables::F.assets;
        let mut residual_total = Amount::ZERO;
        for row in doc.rows_mut(table.name()) {
            let card = draft_card(ctx, row.read(f.asset)?)?;
            let b = match &card {
                Some(card) => state::balances(ctx, &org, card, at)?,
                None => Balances::default(),
            };
            row.write(f.cost, b.cost);
            row.write(f.accumulated, b.accumulated);
            row.write(f.residual, b.carrying_amount());
            residual_total += b.carrying_amount();
            // «ПДВ при придбанні» and the share are derived ([`INPUT_VAT_RULE`]: пп. «г»
            // п. 198.5 ПКУ); another choice than the share has no share, over one typed too
            if !matches!(row.read(f.input_vat)?, Some(InputVat::CreditShare) | None) {
                row.unset(f.credit_share);
            }
            if !sale {
                row.unset(f.amount);
                row.unset(f.vat);
                row.unset(f.total);
            }
        }
        let t = DisposalTotals::F;
        if sale {
            // The account the buyer pays to is derived (`engine::cash::receiving`) an organization
            // that is not a VAT payer charges no VAT (ПКУ ст. 180).
            let mut lines = doc.table_draft(table).strict()?;
            let rates = engine::vat::VatRates::on(ctx, doc.date)?;
            let (net, vat) = recalc_vat_rows(&rates, &mut lines, ctx.is_vat_payer(&org, doc.date)?);
            for (row, l) in doc.rows_mut(table.name()).iter_mut().zip(&lines) {
                row.write_opt(f.vat, l.vat);
                row.write_opt(f.total, l.total);
            }
            doc.totals.write(t.amount, net);
            doc.totals.write(t.vat, vat);
            doc.totals.write(t.total, net + vat);
            // «Усього, грн» of a contract in a foreign currency is the buyer's debt that the
            // posting books (an advance received at its hryvnias, the rest at the rate).
            let contract = match &header.kind {
                Some(DisposalOpDraft::Sale { contract }) => *contract,
                Some(DisposalOpDraft::Liquidation) | None => None,
            };
            doc.totals.unset(t.total_uah);
            if put_contract_currency(ctx, doc, contract)?
                && let (Some(cp), Some(contract)) = (header.counterparty, contract)
            {
                // A draft the posting refuses (no rate of the date yet) has no hryvnias.
                let v = draft_valuation(ctx, doc, cp, contract, Side::Customer, net + vat);
                if let Some(v) = engine::unless_refused(v)? {
                    doc.totals.write(t.total_uah, v.total_uah);
                }
            }
        } else {
            doc.totals.unset(t.amount);
            doc.totals.unset(t.vat);
            doc.totals.unset(t.total_uah);
            doc.totals.write(t.total, residual_total);
            put_contract_currency(ctx, doc, None)?;
        }
        doc.totals.write(t.residual, residual_total);
        Ok(())
    }

    /// The warnings of the document ([`Phase::Edit`]). The posting rules are the invariants of the
    /// structure (`DocInvariants`), and withdrawal has nothing to check.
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
        out.notices(validate::warnings(ctx, doc)?);
        out.notices(validate::goods_abroad_warnings(doc)?);
        Ok(())
    }

    /// The warnings that read the purchases of the assets, reported when the document is posted.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase == Phase::Commit && out.shows_warnings() {
            out.notices(validate::books_warnings(ctx, doc)?);
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// Registers the print forms of the document: ОЗ-3 for a liquidation, the act of transfer to
/// the buyer for a sale.
pub(crate) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::oz3::Oz3)
        .print_form(print::na3::Na3)
        .print_form(print::asset_sale_act::AssetSaleAct);
}

/// «Вибуття необоротних активів» на підставі a document of the module: the assets of
/// its rows, each once (`engine::typed::FromBasis`).
impl<B> FromBasis<B> for AssetDisposal
where
    B: AssetSource + Basis<Read = DocDraft<B>>,
{
    fn from_basis(
        basis: &DocDraft<B>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let (org, date) = (doc.org, doc.date);
        let left = taken.rest(|_| {
            // On the balance sheet by its documents: in use or held for sale (a disposed asset is
            // neither).
            super::common::assets_left(ctx, &org, basis, date, |usage| usage.on_balance())
        })?;
        let rows = doc.rows_mut(DisposalTables::F.assets.name());
        for asset in left.get() {
            let asset = *asset;
            let mut r = Row::new();
            // The rate is derived (`common::LINE_RATE`).
            r.write(DisposalLine::F.asset, asset);
            rows.push(r);
        }
        Ok(left.map(|_| ()))
    }
}

/// Supply lines of an asset sale for its tax invoice. Every asset of the document is a separate
/// line: its name, the УКТЗЕД code from its card (п. 201.1 «і» ПКУ; Порядок № 1307 п. 16, графа 4),
/// one piece in графа 5 and графа 6, the sale price without VAT in графа 7 and графа 10, and never
/// the goods of another supply under the contract. A row without a sale price (a liquidation, a
/// shortage) supplies nothing.
impl engine::vat::supply::SupplyLines for AssetDisposal {
    fn supply_lines(
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
    ) -> Result<Vec<engine::vat::supply::SupplyLine>> {
        use engine::vat::supply::{LineChange, SupplyLine};
        let pcs = ctx
            .catalog_by_code(
                engine::core_catalogs::Unit::CODE,
                engine::core_catalogs::Unit::PCS.code(),
            )?
            .map(|u| u.id);
        let t = DisposalTables::F;
        let mut out = Vec::new();
        for (i, line) in doc.table_draft(t.assets).strict()?.into_iter().enumerate() {
            let Some(asset) = line.asset else { continue };
            let Some(amount) = line.amount.filter(|a| a.is_positive()) else {
                continue;
            };
            // A row of a sale bears its rate (the posting refuses one without); a row that is not
            // an object of VAT enters no tax invoice.
            let Some(rate) = line
                .vat_rate
                .filter(|r| *r != engine::vat::VatRate::NotObject)
            else {
                continue;
            };
            let Some(card) = ctx.catalog_item_opt(&asset.id())? else {
                continue;
            };
            let code = engine::vat::supply::asset_code(&card)?;
            let gross = match line.vat {
                Some(vat) => amount + vat,
                None => amount,
            };
            out.push(SupplyLine {
                table: t.assets.name().to_string(),
                row: i,
                item: None,
                description: card.name.clone(),
                code,
                service: false,
                unit: pcs,
                qty: kernel::Qty::from_int(1),
                // One asset: the price of the unit is the amount without VAT.
                net_price: amount.unit_price(kernel::Qty::from_int(1)),
                weight: kernel::Exact::from(gross),
                rate: rate.code().to_string(),
                unit_codes: kernel::values::unit_codes::UnitCodes::EMPTY,
                returned_codes: kernel::values::unit_codes::UnitCodes::EMPTY,
                unit_codes_confirmed: false,
                change: LineChange::Supply,
                free: false,
                date: None,
                vat: None,
            });
        }
        Ok(out)
    }
}

/// The rule for the residual value account (the `account` part of «Рахунок списання залишкової
/// вартості»). An item chosen without an account gets the account of the kind
/// ([`default_residual_account`]); without an item nothing is derived (the posting takes the
/// account of the kind for a blank address).
pub const RESIDUAL_ACCOUNT_RULE: &str = "assets.disposalResidualAccount";

/// [`RESIDUAL_ACCOUNT_RULE`].
pub(crate) fn derive_residual_account(
    _ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let h = DisposalHeader::F;
    if scope
        .header
        .address_value(h.expense, ExpenseItem::CODE)
        .is_none()
    {
        return Ok(None);
    }
    let kind = DisposalHeader::read_draft(scope.header)
        // saturate(input): the value comes from a form being typed or saved; the generic check
        // on save reports a malformed field
        .value
        .kind
        .as_ref()
        .map(DisposalOp::draft_kind);
    // saturate: a draft without a kind is a liquidation, the default of the field
    let account = default_residual_account(kind.unwrap_or(DisposalOpKind::Liquidation));
    Ok(Some(Value::String(account.to_string())))
}

/// The rule for «ПДВ при придбанні» and «Частка з податковим кредитом, %» in a row that gives the
/// liabilities of п. 198.5 ПКУ (a sale at a rate of an untaxed use; or, for an asset of the
/// business activity, a shortage or a written-off low-value asset). It proposes the choice by the
/// history of the asset ([`compensating::proposal`]: «Без ПЗ» for an asset bought before the
/// registration as a VAT payer or one whose liabilities an earlier start of an untaxed use charged;
/// «частина вартості, придбана з податковим кредитом» with the share of the improvement) and takes
/// the share of a share choice from the history, until the accountant chooses otherwise.
pub const INPUT_VAT_RULE: &str = "assets.disposalInputVat";

/// [`INPUT_VAT_RULE`] for the field of the row of `scope`.
pub(crate) fn derive_input_vat(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let (Some(row), Some(org), Some(date)) = (scope.row, scope.org, scope.date) else {
        return Ok(None);
    };
    let f = DisposalLine::F;
    // saturate(input): a malformed asset of a draft row is none; the check of the row reports it
    let Some(card) = draft_card(ctx, row.read(f.asset).ok().flatten())? else {
        return Ok(None);
    };
    // saturate(input): the value comes from a form being typed or saved; the generic check
    // on save reports a malformed field
    let header = DisposalHeader::read_draft(scope.header).value;
    let sale = header.kind.as_ref().map(DisposalOp::draft_kind) == Some(DisposalOpKind::Sale);
    let residual_account =
        residual_account_of(header.expense.as_ref(), DisposalOpKind::Liquidation);
    // saturate: blank means no ground, the default of the field
    let exemption = header.vat_exemption.unwrap_or_default();
    let payer = ctx.is_vat_payer(&org, date)?;
    let non_business =
        !sale && non_business::ground(&card, payer, &residual_account, exemption).is_some();
    // saturate(input): a malformed rate of a draft is none; the check of the field reports it
    let rate = row.read(f.vat_rate).ok().flatten();
    if !(non_business || sale && compensating::use_of_rate(rate).is_some()) {
        return Ok(None);
    }
    compensating::derive_choice(
        ctx,
        (&org, &card, date, scope.id.map(engine::typed::AnyDocRef)),
        row,
        scope.field,
        (f.input_vat, f.credit_share),
    )
}
