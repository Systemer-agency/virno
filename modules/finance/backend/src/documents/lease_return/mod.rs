//! «Повернення орендованого об'єкта» (`finance.lease_return`). What the document does depends on
//! the kind of the contract:
//!
//! * **operating lease**: when the object is returned to the lessor, it leaves the off-balance
//!   account 01 at the value of the contract (НП(С)БО 14 розд. II п. 4; Інструкція 291, рах. 01):
//!   Кт 01;
//! * **finance lease**: the object is a fixed asset of the lessee (НП(С)БО 14 розд. II п. 2), and
//!   returning it to the lessor without a buy-out is a disposal (НП(С)БО 7 п. 33). The fixed assets
//!   module books it through the port `engine::ports::AssetDisposals`: the depreciation of the
//!   month (п. 29: it stops from the month after the disposal), Дт 131 Кт 10x, the residual value
//!   Дт 976 Кт 10x (Інструкція № 291: 976 is «залишкова вартість списаних необоротних активів»),
//!   the tax register (ст. 138 ПКУ). The return is a supply of goods for VAT (ПКУ пп. «а»
//!   пп. 14.1.191: «повернення матеріальних активів згідно з договором про фінансовий лізинг»;
//!   норма пряма): a lessee that is a VAT payer charges the liabilities on a base not lower than
//!   the residual value at the start of the month (п. 188.1 абз. 2), and the port books them as the
//!   minimum base (Дт 949 Кт 641, the tax invoice of type 15). When the lessor takes the object
//!   back without further payments («Списати залишок зобов'язання»), the liability left on 531, 61x
//!   and 684 of the contract is written off to other income, Дт 531/61x/684 Кт 746 (Інструкція
//!   № 291: 746 is «інші доходи…, зокрема від списання кредиторської заборгованості, що не виникла
//!   в ході операційного циклу»), and the contract's debt register goes to zero: the closing
//!   accrues and reclassifies nothing more (finance-lease-return-early: the result is shown in
//!   full, 976 and 746, not netted Дт 531 Кт 105). Interest accrued and not paid (684) must be paid
//!   or written off first; until then the document rejects the return.

use engine::acc;
use engine::app::{ItemRef, Menu};
use engine::assets::FixedAsset;
use engine::core_catalogs::IncomeItem;
use engine::kinds::Contract;
use engine::ports::{AssetDisposalRequest, AssetDisposals};
use engine::prelude::*;
use engine::typed::{DocDraft, DocFields, DocInvariants, DocTotals, FieldSet, Kind, Ref, TypedRow};

use super::common::{check_kind, lease, lease_contract};
use crate::model::SECTION;
use crate::model::at::At;
use crate::model::contract::FinContract;
use crate::model::fin_kind::FinKind;
use crate::queries::balances::{debt, gl_net};
use crate::registers::{DebtPart, debt_movement};

engine::document_kind!(
    /// «Повернення орендованого об'єкта».
    pub ReturnDoc = "finance.lease_return"
);
engine::typed_document!(ReturnDoc => header = ReturnHeader, totals = ReturnTotals);

/// Code of the document type.
pub const RETURN: &str = ReturnDoc::CODE;

/// The header of «Повернення орендованого об'єкта».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ReturnHeader {
    #[field(label = "Договір оренди", meta = lease_contract)]
    pub contract: Ref<Contract>,
    /// In hryvnias: the value of the contract's object on the off-balance account 01.
    #[field(
        label = "Вартість об'єкта",
        read_only,
        hint = "Береться з договору оренди: вартість об'єкта за договором (рахунок 01)"
    )]
    pub amount: Option<Amount>,
    /// The fixed asset of a finance lease returned to the lessor.
    #[field(
        label = "Основний засіб",
        hint = "Фінансова оренда: об'єкт договору, що повертається лізингодавцю, — вибуває з обліку основних засобів (знос, залишкова вартість на 976). Підставляється з договору"
    )]
    pub asset: Option<Ref<FixedAsset>>,
    #[field(
        label = "Списати залишок зобов'язання",
        hint = "Фінансова оренда: лізингодавець приймає об'єкт без подальших платежів — залишок зобов'язання за договором (531, 611) списується на інші доходи (746)"
    )]
    pub write_off_liability: Option<bool>,
    /// Hryvnias: the liability of a finance lease left on the accounts of the contract.
    #[field(
        label = "Залишок зобов'язання",
        read_only,
        hint = "Фінансова оренда: тіло зобов'язання на 531 і 611 за договором на дату документа"
    )]
    pub liability: Option<Amount>,
}

/// The totals (not shown under the form).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ReturnTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// Registers the document type with its invariants.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ReturnDoc)
        .typed::<ReturnDoc>()
        .invariants()
        .supply_lines(&[engine::vat::supply::SellerCap::DisposesOfAssets]);
    m.menu(Menu::place(
        ItemRef::of::<ReturnDoc>(),
        Placement::new(SECTION, "documents", 240),
    ));
}

/// The principal accounts of a finance lease: the long-term part (531) and the current part after
/// the closing reclassifies it (611, or 612 for a currency contract).
fn principal_accounts(c: &FinContract) -> [String; 2] {
    let current = if c.is_foreign() {
        acc::CURRENT_PORTION_OF_LONG_TERM_DEBT_FOREIGN.code()
    } else {
        acc::CURRENT_PORTION_OF_LONG_TERM_DEBT_UAH.code()
    };
    [c.account(), current.to_string()]
}

/// The principal liability of a finance lease left on its accounts at `bound` (positive means
/// owed): the credit balances of 531 and 61x by the contract.
fn liability(
    ctx: &dyn engine::BoundedReads,
    c: &FinContract,
    bound: MomentBound,
) -> Result<Amount> {
    let mut total = Amount::ZERO;
    for account in principal_accounts(c) {
        total -= gl_net(ctx, c, &account, bound)?.book();
    }
    Ok(total)
}

impl DocumentType for ReturnDoc {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            RETURN,
            "Повернення орендованого об'єкта",
            "Повернення орендованих об'єктів",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .number_prefix("ПО-")
        // Returning the object of a finance lease is a disposal of a non-current asset, hence the
        // registers of the fixed assets module (their grant) and the minimum VAT base at the
        // residual value at the start of the month (п. 188.1 ПКУ, the tax invoice of type 15).
        .moves(&[
            crate::registers::finance_debt::DEBT,
            engine::vat::VAT_EVENTS,
        ])
        .header_of::<ReturnHeader>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = ReturnHeader::F;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = ReturnHeader::read_draft(&doc.header).value;
        let mut total = Amount::ZERO;
        match lease(ctx, h.contract)? {
            Some(c) if c.kind == FinKind::LeaseInOperating => {
                doc.header.write(f.amount, c.terms.object_value);
                total = c.terms.object_value;
            }
            Some(c) if c.kind == FinKind::LeaseInFinance => {
                if h.asset.is_none()
                    && let Some(asset) = c.terms.asset
                {
                    doc.header.write(f.asset, asset);
                }
                let owed = liability(ctx, &c, MomentBound::Before(doc.moment()))?;
                doc.header.write(f.liability, owed);
                if h.write_off_liability == Some(true) {
                    total = owed;
                }
            }
            // Another kind: refused by the checks.
            Some(_) | None => {}
        }
        doc.totals = Row::new();
        doc.totals.write(ReturnTotals::F.total, total);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        let Some(c) = lease(ctx, doc.header.read(ReturnHeader::F.contract)?)? else {
            return Ok(set);
        };
        match c.kind {
            FinKind::LeaseInFinance => post_finance_return(ctx, doc, &c, &mut set)?,
            FinKind::LeaseInOperating
            | FinKind::LoanReceived
            | FinKind::AidReceived
            | FinKind::LoanIssued
            | FinKind::AidIssued
            | FinKind::Deposit
            | FinKind::LeaseOutOperating => {
                set.entry(
                    GlEntry::credit_only(acc::LEASED_ASSETS.code(), c.terms.object_value)
                        .cr_subs([c.counterparty.to_string()])
                        .content(format!(
                            "Повернуто з операційної оренди за договором {}",
                            c.title()
                        )),
                );
            }
        }
        Ok(set)
    }
}

/// Posts the return of the object of a finance lease: its disposal by the fixed assets module and,
/// if the lessor takes it back without further payments, the write-off of the liability left.
fn post_finance_return(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    c: &FinContract,
    set: &mut MovementSet,
) -> Result<()> {
    let f = ReturnHeader::F;
    let h = ReturnHeader::read(&doc.header)?;
    let Some(asset) = h.asset.or(c.terms.asset) else {
        return Err(Error::field(
            f.asset.name(),
            "Вкажіть основний засіб — об'єкт фінансової оренди, що повертається лізингодавцю",
        ));
    };
    let write_off = h.write_off_liability == Some(true);
    // The principal left on the accounts of the contract (the liability written off).
    let mut owed: Vec<(String, Amount)> = Vec::new();
    for account in principal_accounts(c) {
        let o = -gl_net(ctx, c, &account, ctx.at())?.book();
        if o.is_positive() {
            owed.push((account, o));
        }
    }
    let total: Amount = owed.iter().map(|(_, o)| *o).sum();
    // ПКУ п. 189.5 абз. 2: the object is returned at its initial value less the lease payments of
    // the principal paid, that is, the principal written off, which includes the VAT for a VAT
    // payer (a provisional method, (unverified)). Without the write-off the return has no price.
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let vat = if write_off && total.is_positive() && ctx.is_vat_payer(&c.org, doc.date)? {
        rates
            .in_gross(rates.standard()?, kernel::GrossAmount::from_amount(total))
            .vat()
    } else {
        Amount::ZERO
    };
    let disposals = ctx.service::<dyn AssetDisposals>()?;
    disposals.dispose(
        ctx,
        doc,
        set,
        &AssetDisposalRequest {
            asset: asset.id(),
            residual_account: acc::NONCURRENT_ASSET_WRITE_OFF.code().to_string(),
            what: format!("повернення лізингодавцю за договором {}", c.title()),
            supply_to: Some([c.counterparty, c.id]),
            price: if write_off { total - vat } else { Amount::ZERO },
        },
        f.asset.name(),
    )?;
    if !write_off {
        return Ok(());
    }
    let chart = ctx.chart()?;
    let income = IncomeItem::OTHER.find(ctx)?.map(|i| i.to_string());
    let other_income = acc::OTHER_INCOME_ITEMS.code();
    let tax = engine::vat::liability::vat_tax_id(ctx)?;
    // Splits the VAT on the value of the return across the accounts of the liability; the last one
    // takes the remainder.
    let mut vat_left = vat;
    for (i, (account, o)) in owed.iter().enumerate() {
        let part = if i + 1 == owed.len() {
            vat_left
        } else {
            (vat.exact() * o.exact())
                .checked_div(total.exact())
                // saturate: a zero total returns no VAT share
                .map_or(Amount::ZERO, |v| v.round(kernel::Rounding::Kopeck))
        };
        vat_left -= part;
        if part.is_positive() {
            set.entry(engine::vat::liability::direct(
                GlEntry::between(engine::typed::Account::parse(account, &chart)?,  acc::TAX_LIABILITIES.account(), part)
                    .dr_subs(c.subs(&chart, account))
                    .content(format!(
                        "Податкові зобов'язання з ПДВ: повернення об'єкта лізингодавцю за договором {} (пп. «а» пп. 14.1.191, п. 189.5 ПКУ)",
                        c.title()
                    )),
                tax.as_deref(),
            ));
        }
        set.entry(
            GlEntry::between(
                engine::typed::Account::parse(account, &chart)?,
                engine::typed::Account::parse(other_income, &chart)?,
                *o - part,
            )
            .dr_subs(c.subs(&chart, account))
            .cr_subs(income.clone())
            .content(format!(
                "Списання залишку зобов'язання за договором {} при поверненні об'єкта лізингодавцю",
                c.title()
            )),
        );
    }
    if vat.is_positive() {
        set.movement(
            engine::vat::VatEvent::out("SHIPMENT")
                .party(c.counterparty, c.id)
                .amounts(total, vat)
                .rate(&rates, rates.standard()?.code())
                .movement(),
        );
    }
    // The contract's debt register follows the ledger to zero.
    let principal = debt(ctx, c, DebtPart::Principal, At::new(ctx.at(), None))?;
    if !principal.book().is_zero() {
        set.movement(debt_movement(c, DebtPart::Principal, -1, principal));
    }
    Ok(())
}

/// The structural invariants of «Повернення орендованого об'єкта» (`engine::typed::DocInvariants`):
/// a lease where the organization is the lessee; for a finance lease, also the fixed asset in use
/// and no interest accrued and not paid (684). The pipeline runs them on posting with the generic
/// checks and reports all errors together (1001).
impl DocInvariants for ReturnDoc {
    type Reading = DocDraft<ReturnDoc>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let f = ReturnHeader::F;
        let c = lease(ctx, doc.header.contract)?;
        check_kind(c.as_ref(), f.contract.name(), errors);
        let Some(c) = c.filter(|c| c.kind == FinKind::LeaseInFinance) else {
            return Ok(());
        };
        let bound = MomentBound::Before(doc.doc.moment());
        match doc.header.asset.or(c.terms.asset) {
            None => errors.push(FieldError::new(
                f.asset.name(),
                "Вкажіть основний засіб — об'єкт фінансової оренди, що повертається лізингодавцю",
            )),
            Some(asset) => {
                let disposals = ctx.service::<dyn AssetDisposals>()?;
                if !disposals.in_use(ctx, &c.org, asset, bound)? {
                    errors.push(FieldError::new(
                        f.asset.name(),
                        "Основний засіб не перебуває в експлуатації: він не введений, утримується для продажу або вже вибув",
                    ));
                }
            }
        }
        let interest = -gl_net(ctx, &c, acc::ACCRUED_INTEREST.code(), bound)?.book();
        if interest.is_positive() {
            errors.push(FieldError::new(
                f.contract.name(),
                format!(
                    "За договором {} нараховано й не сплачено відсотків {} (684): спершу сплатіть їх або оформіть їх списання, потім — повернення об'єкта",
                    c.title(),
                    engine::format::money(interest)
                ),
            ));
        }
        Ok(())
    }
}

/// The tax invoice line for the return of the object of a finance lease, a supply of goods (пп. «а»
/// пп. 14.1.191 ПКУ): the fixed asset of its card (the name, the code of УКТЗЕД, one piece), never
/// the goods of another supply of the contract. An operating lease (no asset) supplies nothing.
impl engine::vat::supply::SupplyLines for ReturnDoc {
    fn supply_lines(
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
    ) -> Result<Vec<engine::vat::supply::SupplyLine>> {
        use engine::vat::supply::{LineChange, SupplyLine};
        let h = ReturnHeader::read_draft(&doc.header).strict()?;
        let Some(asset) = h.asset else {
            return Ok(Vec::new());
        };
        let Some(card) = ctx.catalog_item_opt(&asset.id())? else {
            return Ok(Vec::new());
        };
        let pcs = ctx
            .catalog_by_code(
                engine::core_catalogs::Unit::CODE,
                engine::core_catalogs::Unit::PCS.code(),
            )?
            .map(|u| u.id);
        let code = engine::vat::supply::asset_code(&card)?;
        Ok(vec![SupplyLine {
            table: String::new(),
            row: 0,
            item: None,
            description: card.name.clone(),
            code,
            service: false,
            unit: pcs,
            qty: kernel::Qty::from_int(1),
            net_price: None,
            // The single line takes the whole event of the return (the liability left, with VAT),
            // so any positive weight will do.
            weight: kernel::Exact::from(kernel::Amount::from_int(1)),
            rate: engine::vat::VatRate::Twenty.code().to_string(),
            unit_codes: kernel::values::unit_codes::UnitCodes::EMPTY,
            returned_codes: kernel::values::unit_codes::UnitCodes::EMPTY,
            unit_codes_confirmed: false,
            change: LineChange::Supply,
            free: false,
            date: None,
            vat: None,
        }])
    }
}
