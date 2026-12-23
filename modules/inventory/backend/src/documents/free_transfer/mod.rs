//! «Безоплатна передача запасів» (`inventory.free_transfer`): the goods of a warehouse handed over
//! to another person free of charge (a gift, charitable aid, a transfer to the Defence Forces, to a
//! state body or a community, or bonus goods to a buyer).
//!
//! * Дт <the account of the purpose> [стаття витрат] Кт <the stock account of the item>
//!   [номенклатура; склад] at cost (the calculator `inventory.costing`; [`TransferPurpose`]): a
//!   gift or charitable aid goes to 949, other operating expenses; bonus goods given to promote
//!   sales go to 93, selling expenses (НП(С)БО 16 п. 19; Інструкція № 291, рахунок 93);
//! * for a VAT payer, the VAT depends on the kind of recipient ([`RecipientKind`]):
//!   - an ordinary recipient, a state body or a community: a free transfer is a gift, and therefore
//!     a supply (пп. 14.1.191, пп. «а» п. 185.1 ПКУ) whose base is not lower than the purchase
//!     price (п. 188.1 абз. 2), so the liabilities are charged on the cost written off: Дт 949 Кт
//!     641. A transfer to a state body or a community «для потреб оборони» (п. 32-1 підрозд. 2
//!     розд. XX ПКУ, абз. 3) only removes п. 198.5; the supply stays (the accepted reading);
//!   - a charitable organization: the supply is exempt (пп. 197.1.15 ПКУ), and the goods bought
//!     with input VAT credited are used in an exempt supply, so the compensating liabilities of
//!     п. 198.5 «б» are charged on the cost: Дт 949 Кт 641;
//!   - the Defence Forces: not a supply, and п. 198.5 does not apply (п. 32-1 підрозд. 2 розд. XX
//!     ПКУ, абз. 4, 5; from 17.03.2022, the norm [`norms::DEFENSE_TRANSFER`]).
//!
//!   The liabilities follow the final cost of the layers: the costing request carries the core's
//!   mark of a conditional supply (`engine::vat::conditional`, the calculator
//!   `inventory.conditional`), which books Дт 949 Кт 641 and the tax invoice event according to its
//!   target. For the ordinary recipient, a state body or a community it is the event of the minimum
//!   base with the recipient (`mod-vat` draws up the tax invoice of type 15 and the recipient's at
//!   the zero price, Порядок № 1307 п. 15; line 1.1 of the return). For a charitable organization
//!   it is an exempt use of пп. «б» п. 198.5 ПКУ: the event `EXEMPT_USE` of the consolidated tax
//!   invoice of type 09 (line 4.1).

/// Print forms of the document.
pub mod print {
    pub mod free_transfer_act;
}

use crate::rules::notices::InventoryNotice;
use engine::acc;
use engine::accounting::registers::vat_events::VatEventRecord;
use engine::caps::refs::GoodsSale;
use engine::core_catalogs::{
    CounterpartyData, CounterpartyTaxSystem, ExpenseItemData, Predefined, Warehouse,
};
use engine::document::Phase;
use engine::kinds::{Counterparty, ExpenseItem, Item};
use engine::links::Mentions;
use engine::notice::Notice;
use engine::prelude::*;
use engine::stock::MovesStock;
use engine::stock::register::StockRecord;
use engine::typed::{
    Account, ByCap, DocDraft, DocFields, DocInvariants, DocTables, FieldEnum, FieldSet, Kind, Link,
    Ref, TableSet, TypedRow,
};
use engine::vat::compensated::DocParts;
use engine::vat::conditional::{self, ConditionalTarget, Use};

use crate::documents::common::{
    GOODS_LABEL, GoodsRow, IssueTotals, check_goods_rows, estimate_issue_amounts, stock_item,
};
use crate::model::accounts::{StockAccounts, refuse_sale_store};
use crate::model::{items, norms};

/// The system attribute of a document in a choice condition: its state.
const STATUS_PARAM: &str = "$status";
/// The buyer of a document with the capability «Реалізація» ([`GoodsSale`]): the field the sales
/// invoice names its deal party by (another module's document, so no typed field of it here).
const SALE_PARTY: &str = "counterparty";

engine::document_kind!(
    /// «Безоплатна передача запасів».
    pub FreeTransfer = "inventory.free_transfer"
);
engine::typed_document!(
    FreeTransfer => header = FreeTransferHeader, tables = FreeTransferTables, totals = IssueTotals
);

/// Who receives the goods: it decides the VAT of the transfer.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecipientKind {
    /// Another person (a public organization, an individual, an enterprise): a supply with
    /// liabilities on a base not lower than the purchase price (пп. 14.1.191, п. 188.1 ПКУ).
    #[value(code = "ORDINARY", label = "Інша особа (дарування — постачання)")]
    Ordinary,
    /// A charitable organization: an exempt supply (пп. 197.1.15) with the compensating
    /// liabilities of п. 198.5 «б» ПКУ.
    #[value(
        code = "CHARITY",
        label = "Благодійна організація (звільнене постачання, п. 197.1.15 ПКУ)"
    )]
    Charity,
    /// The Defence Forces: not a supply (п. 32-1 підрозд. 2 розд. XX ПКУ, абз. 4).
    #[value(code = "DEFENSE", label = "Сили оборони (не постачання, п. 32-1 ПКУ)")]
    Defense,
    /// A state body or a community (п. 32-1, абз. 3): п. 198.5 does not apply, the supply stays.
    #[value(
        code = "STATE_COMMUNITY",
        label = "Державна чи комунальна власність (постачання, абз. 3 п. 32-1 ПКУ)"
    )]
    StateCommunity,
}

/// What the goods are handed over for. It decides the expense account of the transfer (НП(С)БО 16
/// п. 19, 20; Інструкція № 291, рахунки 93 і 949) and the expense item it suggests.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferPurpose {
    /// A gift, charitable aid, or a transfer to the Defence Forces, a state body or a community:
    /// other operating expenses, 949.
    #[value(
        code = "GIFT",
        label = "Дарування, благодійна допомога (інші операційні витрати)"
    )]
    Gift,
    /// Bonus goods to a buyer (a special offer or a marketing promotion): selling expenses, 93
    /// (НП(С)БО 16 п. 19 «інші витрати, пов'язані зі збутом»).
    #[value(
        code = "SALES_PROMOTION",
        label = "Стимулювання збуту (витрати на збут)"
    )]
    SalesPromotion,
}

impl TransferPurpose {
    /// Whether a transfer with this purpose may name the sale its goods go with (a bonus to the
    /// buyer). An exhaustive `match`.
    pub fn names_sale(self) -> bool {
        match self {
            TransferPurpose::Gift => false,
            TransferPurpose::SalesPromotion => true,
        }
    }

    /// The expense account of the purpose: the account of its expense item is this one or one of
    /// its sub-accounts.
    pub fn account(self) -> &'static str {
        match self {
            TransferPurpose::Gift => acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
            TransferPurpose::SalesPromotion => acc::SELLING_EXPENSES.code(),
        }
    }

    /// The accounts that the «Стаття витрат» choice offers for the purpose: its account
    /// ([`TransferPurpose::account`]). The `match` is exhaustive, so a new purpose does not compile
    /// without one.
    fn choice_accounts(self) -> &'static [&'static str] {
        const GIFT: &[&str] = &[acc::OTHER_OPERATING_EXPENSE_ITEMS.code()];
        const SALES_PROMOTION: &[&str] = &[acc::SELLING_EXPENSES.code()];
        match self {
            TransferPurpose::Gift => GIFT,
            TransferPurpose::SalesPromotion => SALES_PROMOTION,
        }
    }

    /// The expense item the purpose suggests for a recipient of the kind.
    fn default_item(self, recipient: Option<RecipientKind>) -> Predefined<ExpenseItem> {
        match (self, recipient) {
            (TransferPurpose::SalesPromotion, _) => items::SALES_PROMOTION,
            (TransferPurpose::Gift, Some(RecipientKind::Defense)) => items::DEFENSE_TRANSFER,
            (
                TransferPurpose::Gift,
                Some(
                    RecipientKind::Ordinary
                    | RecipientKind::Charity
                    | RecipientKind::StateCommunity,
                )
                | None,
            ) => items::FREE_TRANSFER,
        }
    }

    /// Whether a recipient of this kind may receive goods for the purpose. Bonus goods go to a
    /// buyer: another person for whom the transfer is a supply (пп. 14.1.191, п. 188.1 ПКУ). A
    /// charitable organization, the Defence Forces and a state body receive gifts.
    pub fn admits(self, recipient: RecipientKind) -> bool {
        match (self, recipient) {
            (TransferPurpose::Gift, _)
            | (TransferPurpose::SalesPromotion, RecipientKind::Ordinary) => true,
            (
                TransferPurpose::SalesPromotion,
                RecipientKind::Charity | RecipientKind::Defense | RecipientKind::StateCommunity,
            ) => false,
        }
    }
}

impl RecipientKind {
    /// Whether the transfer bears VAT liabilities (a supply, or the compensating liabilities of an
    /// exempt one).
    pub fn bears_vat(self) -> bool {
        match self {
            RecipientKind::Ordinary | RecipientKind::Charity | RecipientKind::StateCommunity => {
                true
            }
            RecipientKind::Defense => false,
        }
    }
}

/// The header of «Безоплатна передача запасів».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct FreeTransferHeader {
    #[field(label = "Склад")]
    pub warehouse: Ref<Warehouse>,
    /// The recipient: an additional party (no settlements).
    #[field(
        label = "Одержувач",
        party(role = crate::model::roles::DONEE, extra)
    )]
    pub recipient: Ref<Counterparty>,
    #[field(
        label = "Вид отримувача",
        default_value(json!(RecipientKind::Ordinary.code())),
        hint = "Визначає ПДВ: інша особа, держава чи громада — постачання з ПЗ від бази, не нижчої за ціну придбання (п. 188.1 ПКУ); благодійна організація — звільнене постачання з ПЗ за пп. «б» п. 198.5 ПКУ; Сили оборони — не постачання (п. 32-1 підрозд. 2 розд. XX ПКУ)"
    )]
    pub recipient_kind: RecipientKind,
    #[field(
        label = "Призначення",
        default_value(json!(TransferPurpose::Gift.code())),
        hint = "Визначає рахунок витрат: дарування, благодійна допомога — 949; бонусний товар покупцю (акція, маркетинг) — стимулювання збуту, рахунок 93 (НП(С)БО 16 п. 19)"
    )]
    pub purpose: TransferPurpose,
    /// The expense item of the transfer: an item of the account of the purpose («Безоплатна
    /// передача запасів», «Безоплатна передача для потреб оборони» or «Безоплатна передача товарів
    /// для стимулювання збуту» by default).
    #[field(
        label = "Стаття витрат",
        meta = expense_item_of_purpose,
        hint = "Стаття рахунку призначення. Типово — «Безоплатна передача запасів» (949); Силам оборони — «Безоплатна передача для потреб оборони»; стимулювання збуту — «Безоплатна передача товарів для стимулювання збуту» (93)"
    )]
    pub expense_item: Option<Ref<ExpenseItem>>,
    #[field(
        label = "Підтвердний документ",
        hint = "Договір дарування, акт приймання-передачі; Силам оборони — і запит (лист) отримувача"
    )]
    pub supporting_document: Option<String>,
    /// The sale that the bonus goods go with (Порядок № 1307 п. 15; п. 201.7 ПКУ). It does not
    /// change the tax invoices yet: the bonus gets its own one at the zero price. Only for
    /// [`TransferPurpose::SalesPromotion`].
    #[field(
        label = "Реалізація",
        hint = "Реалізація, разом з якою покупцю передано бонусний товар. На податкові накладні поле поки не впливає: на бонус складається окрема накладна з нульовою ціною",
        choice(
            ChoiceParam::values(STATUS_PARAM, &[DocStatus::Posted.code()])
                .message("{value} не проведено. Проведіть реалізацію або очистьте поле.")
        ),
        choice(
            ChoiceParam::field(SALE_PARTY, Self::F.recipient.name())
                .message("Бонусний товар передається покупцю реалізації {value}: оберіть реалізацію цього отримувача")
        )
    )]
    pub sale: Option<Link<Mentions, ByCap<GoodsSale>>>,
}

/// A goods row: the item, the quantity and its estimated cost.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct FreeTransferLine {
    #[field(label = "Номенклатура", meta = stock_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(
        label = "Сума за собівартістю",
        read_only,
        hint = "Оцінка за даними обліку на дату документа; остаточну собівартість розраховує проведення"
    )]
    pub amount: Option<Amount>,
}

/// The tables of «Безоплатна передача запасів».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct FreeTransferTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<FreeTransferLine>,
}

/// The warning for a transfer with no confirming document.
pub const NO_DOCUMENT_WARNING: &str = "Не вказано підтвердний документ (договір дарування, акт приймання-передачі; для Сил оборони — і запит отримувача): це підстава запису (ч. 2 ст. 9 Закону № 996-XIV), а для Сил оборони — умова, що передача не є постачанням (п. 32-1 підрозд. 2 розд. XX ПКУ)";

/// The «Стаття витрат» choice offers the items of the account of the purpose (a reference filters
/// by the fields it depends on). An item of another account is rejected on save, because the
/// posting uses the account of the purpose.
fn expense_item_of_purpose(f: FieldMeta) -> FieldMeta {
    let accounts: Vec<(&str, &[&str])> = TransferPurpose::ALL
        .iter()
        .map(|p| (p.code(), p.choice_accounts()))
        .collect();
    f.choice(
        ChoiceParam::map(
            ExpenseItemData::F.account.name(),
            FreeTransferHeader::F.purpose,
            &accounts,
        ).message(
            "Стаття «{value}» — рахунку {actual}; для цього призначення оберіть статтю рахунку {expected}",
        ),
    )
}

/// The warning about bonus goods of a VAT payer (the position of the tax service, not a norm: ЗІР
/// 101.04 № 42992).
pub const SALES_PROMOTION_VAT_WARNING: &str = "Податкові зобов'язання з ПДВ нараховано з бази, не нижчої за ціну придбання товару (для власної продукції — звичайну ціну; п. 188.1 ПКУ). ДПС (ЗІР, категорія 101.04, № 42992) не вимагає їх, якщо вартість бонусу включено у вартість оплачуваних товарів чи послуг, її компенсує покупець і вона збільшує базу оподаткування. Програма цього не визначає і нараховує зобов'язання завжди";

/// The warning about goods given free of charge to a single tax payer (пп. 140.5.10 ПКУ; the
/// program does not compute the difference).
pub const NON_PROFIT_TAX_PAYER_WARNING: &str = "Одержувач — платник єдиного податку, не платник податку на прибуток: якщо підприємство застосовує податкові різниці, вартість безоплатно переданих товарів збільшує фінансовий результат до оподаткування (пп. 140.5.10 ПКУ). Програма цієї різниці не рахує — додайте її в декларації з податку на прибуток";

/// Whether the recipient is a payer of the single tax by its card (any group).
fn recipient_on_single_tax(
    ctx: &dyn engine::BoundedReads,
    recipient: Ref<Counterparty>,
) -> Result<bool> {
    let Some(card) = ctx.catalog_item_opt(&recipient.id())? else {
        return Ok(false);
    };
    Ok(
        match card.data_draft::<CounterpartyData>().strict()?.tax_system {
            Some(
                CounterpartyTaxSystem::Single1
                | CounterpartyTaxSystem::Single2
                | CounterpartyTaxSystem::Single3
                | CounterpartyTaxSystem::Single4,
            ) => true,
            Some(CounterpartyTaxSystem::Unknown | CounterpartyTaxSystem::General) | None => false,
        },
    )
}

/// Whether the organization pays the profit tax on the document date: a legal entity on the general
/// system outside the special conditions of Дія Сіті.
fn profit_tax_payer(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    let profile = ctx.tax_profile(&doc.org, doc.date)?;
    Ok(
        !profile.is_fop()
            && profile.tax_system.is_general()
            && !profile.regime.special_conditions(),
    )
}

/// «Безоплатна передача запасів».
pub struct FreeTransferType;

impl DocumentType for FreeTransferType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            FreeTransfer::CODE,
            "Безоплатна передача запасів",
            "Безоплатні передачі запасів",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&[StockRecord::CODE, VatEventRecord::CODE])
        .number_prefix("БП-")
        .printable()
        .header_of::<FreeTransferHeader>()
        .tables_of::<FreeTransferTables>()
        // A posted transfer's cost is the cost in its entries.
        .cost_column(
            FreeTransferTables::F.goods.name(),
            FreeTransferLine::F.amount.name(),
            IssueTotals::F.total.name(),
            engine::stock::COSTING,
        )
    }

    /// Fills the expense item for the recipient kind while it is blank, and the estimated cost of
    /// the rows.
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = FreeTransferHeader::F;
        // A blank purpose means a gift (the default of the field); an unknown code is a read error,
        // just as the save rejects it.
        let purpose = match doc.header.read(f.purpose)? {
            Some(p) => p,
            None => TransferPurpose::Gift,
        };
        let suggested = purpose.default_item(doc.header.read(f.recipient_kind)?);
        // An item suggested for another purpose or recipient kind (a draft made before the purpose
        // was chosen, a document saved through the API) follows the purpose; an item the accountant
        // chose stays.
        let current = doc.header.read(f.expense_item)?;
        let mut stale = current.is_none();
        if let Some(item) = current {
            for other in [
                items::FREE_TRANSFER,
                items::DEFENSE_TRANSFER,
                items::SALES_PROMOTION,
            ] {
                if other.find(ctx)? == Some(item) && other.find(ctx)? != suggested.find(ctx)? {
                    stale = true;
                }
            }
        }
        if stale && let Some(it) = suggested.find(ctx)? {
            doc.header.write(f.expense_item, it);
        }
        let warehouse = doc.header.read(f.warehouse)?;
        let l = FreeTransferLine::F;
        let total =
            estimate_issue_amounts(ctx, doc, FreeTransferTables::F.goods, l.amount, warehouse)?;
        doc.totals.write(IssueTotals::F.total, total.estimate());
        Ok(())
    }

    /// A new kind of the recipient or a new purpose suggests its expense item again.
    fn fields_changed(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        changed: &[String],
    ) -> Result<()> {
        let f = FreeTransferHeader::F;
        if changed
            .iter()
            .any(|c| f.recipient_kind == c.as_str() || f.purpose == c.as_str())
        {
            doc.header.unset(f.expense_item);
        }
        Ok(())
    }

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
        let f = FreeTransferHeader::F;
        if doc.header.blank_at(f.supporting_document)
            && !doc.rows(FreeTransferTables::F.goods.name()).is_empty()
        {
            out.notice(
                Notice::new(InventoryNotice::FreeTransferNoDocument, NO_DOCUMENT_WARNING)
                    .at(f.supporting_document.name()),
            );
        }
        // Liabilities on bonus goods are always charged: the position of the tax service that
        // exempts them is not a norm, and the program cannot tell whether its condition is met.
        if doc.header.read(f.purpose)? == Some(TransferPurpose::SalesPromotion)
            && doc.header.read(f.recipient_kind)? == Some(RecipientKind::Ordinary)
            && ctx.is_vat_payer(&doc.org, doc.date)?
        {
            out.notice(
                Notice::new(
                    InventoryNotice::FreeTransferSalesPromotionVat,
                    SALES_PROMOTION_VAT_WARNING,
                )
                .at(f.purpose.name()),
            );
        }
        // пп. 140.5.10 ПКУ: goods given free of charge to a recipient that does not pay profit tax
        // increase the financial result of a payer that applies the differences; the program does
        // not compute this difference.
        if let Some(recipient) = doc.header.read(f.recipient)?
            && recipient_on_single_tax(ctx, recipient)?
            && profit_tax_payer(ctx, doc)?
        {
            out.notice(
                Notice::new(
                    InventoryNotice::FreeTransferRecipientSingleTax,
                    NON_PROFIT_TAX_PAYER_WARNING,
                )
                .at(f.recipient.name()),
            );
        }
        Ok(())
    }

    /// For a charity: the warnings that read the purchases of the goods (other documents). They are
    /// shown when the document is posted, not in its form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        let f = FreeTransferHeader::F;
        // A charity: the liabilities of п. 198.5 ПКУ of its goods (`engine::vat::compensated`).
        if doc.header.read(f.recipient_kind)? == Some(RecipientKind::Charity)
            && ctx.is_vat_payer(&doc.org, doc.date)?
        {
            let mut items: Vec<Id> = Vec::new();
            for r in doc.rows(FreeTransferTables::F.goods.name()) {
                if let Some(item) = r.read(FreeTransferLine::F.item)? {
                    items.push(item.id());
                }
            }
            // Warns about goods bought with VAT that is not yet in the tax credit, and tells when
            // their liabilities are charged (the option `vat.compensatingLiabilityTiming`).
            if let Some(n) = engine::vat::compensated::pending_credit_warning(ctx, doc, &items)? {
                out.notice(n.at(FreeTransferTables::F.goods.name()));
            }
            // Goods bought with VAT before the registration as a VAT payer.
            if let Some(n) =
                engine::vat::compensated::before_registration_warning(ctx, doc, &items)?
            {
                out.notice(n.at(FreeTransferTables::F.goods.name()));
            }
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = FreeTransferHeader::read(&doc.header)?;
        let goods = FreeTransferTables::read(&doc.tables)?.goods;
        let stock = StockAccounts::for_posting(ctx)?;
        let chart = ctx.chart()?;
        let expense = match h.expense_item {
            Some(e) => e,
            None => h
                .purpose
                .default_item(Some(h.recipient_kind))
                .find(ctx)?
                .ok_or_else(|| {
                    Error::field(
                        FreeTransferHeader::F.expense_item.name(),
                        "Не заповнено поле «Стаття витрат»",
                    )
                })?,
        };
        // The account of the purpose, or the sub-account of it the expense item names (the
        // invariants refuse an item of another account).
        let account = match expense_account(ctx, expense)? {
            Some(a) if chart.is_under(a.code(), h.purpose.account()) => a,
            Some(_) | None => Account::parse(h.purpose.account(), &chart)?,
        };
        let vat = h.recipient_kind.bears_vat() && ctx.is_vat_payer(&doc.org, doc.date)?;
        // The rate of an item without one on its card: the basic rate on the date of the transfer.
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        let content = format!(
            "Безоплатна передача запасів {}: {}",
            doc.number,
            ctx.repr(&h.recipient.id().to_string())?
        );
        let mut set = MovementSet::new();
        // For a charity, goods whose input VAT was compensated at the purchase, or that were bought
        // without VAT, carry no liabilities of п. 198.5 ПКУ at the transfer
        // (`engine::vat::compensated`). This is read at the first row, together with what the
        // earlier rows took.
        let mut compensated = DocParts::new(doc, goods.iter().map(|r| r.item.id()));
        for (i, row) in goods.iter().enumerate() {
            let mut request =
                CostingRequest::of_stock(h.warehouse, row.item, row.qty, account.clone())
                    .dr_by_kind(&chart, [(ExpenseItem::CODE, expense.id())])
                    .cr_account(&stock.of(ctx, &row.item.id())?)
                    .content(content.clone())
                    .line(engine::document::cost_columns::cost_line(
                        goods.len(),
                        i,
                        0,
                    )?);
            if vat {
                // The price of a free transfer is zero, so the base is the cost written off, the
                // purchase price of the goods (п. 188.1, 189.1 ПКУ). A supply to the recipient gets
                // the tax invoice of type 15 and the recipient's at the zero price (Порядок № 1307
                // п. 15); an exempt supply to a charity gets the consolidated tax invoice of type
                // 09 (п. 198.5 «б»).
                let target = match h.recipient_kind {
                    RecipientKind::Charity => ConditionalTarget::Use(Use::Exempt),
                    RecipientKind::Ordinary | RecipientKind::StateCommunity => {
                        ConditionalTarget::FreeSupply(h.recipient.id())
                    }
                    // Not a supply, п. 198.5 does not apply (`bears_vat`).
                    RecipientKind::Defense => ConditionalTarget::Use(Use::NonBusiness),
                };
                // Uses the shared rule for the rate of an item (`engine::vat::item_rate`, пп. «а»
                // п. 193.1 ПКУ).
                let rate = engine::vat::item_rate_of(ctx, row.item, &rates)?;
                let mut mark = conditional::attrs_for(rate, None, target);
                if target == ConditionalTarget::Use(Use::Exempt) {
                    mark = compensated.mark_at(ctx, Some(h.warehouse), row.item, row.qty, mark)?;
                }
                request = request.with(&mark);
            }
            set.cost(request);
        }
        Ok(set)
    }
}

/// The account on the card of an expense item, or none if the card has no account or is not an
/// expense item.
fn expense_account(ctx: &dyn PostingReads, item: Ref<ExpenseItem>) -> Result<Option<Account>> {
    let Some(card) = ctx.catalog_item_opt(&item.id())? else {
        return Ok(None);
    };
    // A card without an account means the account of the purpose; a malformed account is an error.
    card.data.read(ExpenseItemData::F.account)
}

/// Registers the document type with its print form.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(FreeTransferType)
        .print(print::free_transfer_act::FreeTransferAct)
        .moves_stock()
        .typed::<FreeTransfer>()
        .invariants();
}

/// Invariants of «Безоплатна передача запасів»: the goods rows, a warehouse that is not a shop at
/// sale prices, and a transfer to the Defence Forces only on the dates of п. 32-1 підрозд. 2
/// розд. XX ПКУ ([`norms::DEFENSE_TRANSFER`]).
impl DocInvariants for FreeTransfer {
    type Reading = DocDraft<FreeTransfer>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = FreeTransferHeader::F;
        let h = &doc.header;
        let l = FreeTransferLine::F;
        let rows: Vec<GoodsRow> = doc
            .tables
            .goods
            .iter()
            .map(|r| GoodsRow {
                item: r.item,
                // saturate: a blank quantity is zero, which the row check rejects
                qty: r.qty.unwrap_or_default(),
            })
            .collect();
        check_goods_rows(
            ctx,
            FreeTransferTables::F.goods,
            (l.item, l.qty),
            &rows,
            errors,
        )?;
        refuse_sale_store(ctx, &doc.doc.org, f.warehouse, h.warehouse, errors)?;
        if let (Some(purpose), Some(kind)) = (h.purpose, h.recipient_kind)
            && !purpose.admits(kind)
        {
            errors.push(f.recipient_kind.error(
                "Стимулювання збуту — передача бонусного товару покупцю: оберіть вид отримувача «Інша особа» (покупцю — державному чи комунальному підприємству теж: податкові зобов'язання ті самі, п. 188.1 ПКУ); благодійній організації, Силам оборони, державі чи громаді в державну чи комунальну власність передають з призначенням «Дарування, благодійна допомога»",
            ));
        }
        if h.sale.is_some() && h.purpose.is_some_and(|p| !p.names_sale()) {
            errors.push(f.sale.error(
                "Реалізацію вказують лише для бонусного товару покупцю — з призначенням «Стимулювання збуту»; для дарування чи благодійної допомоги очистьте поле",
            ));
        }
        if h.recipient_kind == Some(RecipientKind::Defense)
            && !norms::DEFENSE_TRANSFER.in_force(ctx, doc.doc.date)?
        {
            let since = norms::DEFENSE_TRANSFER
                .versions(ctx)?
                .iter()
                .filter(|v| v.value.trim() == "1")
                .map(|v| v.valid_from)
                .min();
            errors.push(f.recipient_kind.error(&match since {
                Some(d) => format!(
                    "Безоплатна передача Силам оборони не є постачанням з {} (п. 32-1 підрозд. 2 розд. XX ПКУ, абз. 4): на {} оберіть інший вид отримувача",
                    kernel::format_date_ua(d),
                    kernel::format_date_ua(doc.doc.date)
                ),
                None => "Норма п. 32-1 підрозд. 2 розд. XX ПКУ на цю дату не діє".to_string(),
            }));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_of_the_expense_item_follows_the_account_of_the_purpose() {
        for &purpose in TransferPurpose::ALL {
            assert_eq!(
                purpose.choice_accounts(),
                &[purpose.account()][..],
                "{}",
                purpose.code()
            );
        }
    }
}
