//! «Інвентаризація (опис) незавершеного виробництва» (`production.wip_count`; Положення про
//! інвентаризацію, наказ Мінфіну від 02.09.2014 № 879, розд. III п. 4.6: the unfinished items,
//! their stage, degree of completion and quantity).
//!
//! The count itself values nothing: the WIP of the ledger is the balance of 23 after the closing,
//! valued from the last posted count of the division in the month by the division's WIP method (МР
//! 373 п. 578). The «Ручна оцінка» table gives the amounts by articles for the `manual` method.
//!
//! The differences of the count: a row with «Кількість за обліком» (entered by the accountant,
//! since the ledger keeps no quantities of WIP) and a different actual quantity is a shortage or a
//! surplus, valued at the planned cost of the units by the division's WIP method ([`differences`]):
//!
//! * a shortage is an overhead cost: Дт 91 [shortages, division] Кт 23 [article, division, product]
//!   (НП(С)БО 16 п. 15.9: «нестачі незавершеного виробництва»), or Дт 947 if the row chooses it;
//!   without culprits it is kept off-balance, Дт 072 (Положення № 879 розд. IV п. 4; НП(С)БО 9
//!   п. 27); with the conditional supply mark (set automatically for a VAT payer) come the VAT
//!   liabilities on the materials of the shortage, Дт 949 Кт 641, and the consolidated tax invoice
//!   of type 13 (пп. «г» п. 198.5, п. 189.1 ПКУ);
//! * a surplus is income: Дт 23 [article, division, product] Кт 719 [«Оприбуткування лишків»]
//!   (Положення № 879 розд. IV п. 4).
//!
//! The header names the order that set up the commission (розд. II п. 1) and the dates of the
//! count; the print form carries the receipts of the materially responsible person before and after
//! the count (розд. II п. 6 абз. 2, п. 18).

pub(crate) mod differences;
mod fill;

/// Print forms of the document.
pub mod print {
    pub mod wip_inventory_list;
}

pub(crate) use fill::fill_wip_count;

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use engine::document::Phase;
use engine::kinds::{Division, Employee, ExpenseItem, Item};
use engine::meta::FieldKind;
use engine::prelude::*;
use engine::typed::RegisterRecord;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldEnum, FieldSet, FieldValue,
    Kind, Ref, TableId, TypedRow,
};
use kernel::{Exact, Rounding, Share};
use rust_decimal::prelude::ToPrimitive;

use super::common::{check_division, check_product, path, row_msg};
use crate::model::SECTION;
use crate::model::articles::{Attrs, CostArticle};
use crate::model::divisions::WipMethod;
use crate::model::fields;
use crate::model::plan::planned;
use crate::registers::WipRecord;
use crate::rules::notices::ProductionNotice;
use engine::acc;
use engine::notice::Notice;

engine::document_kind!(
    /// «Інвентаризація незавершеного виробництва».
    pub WipCount = "production.wip_count"
);
engine::typed_document!(
    WipCount => header = WipCountHeader, tables = WipCountTables, totals = WipCountTotals
);

/// Code of the document type.
pub const WIP_COUNT: &str = WipCount::CODE;

/// A row's degree of completion, in percent as the accountant entered it (Положення № 879,
/// розд. III п. 4.6: a share of the work done, 0–100 %). The count check reports a value outside
/// 0–100 %; the valuation takes it as a share of the whole ([`Completion::share`]), and the
/// register keeps it in basis points.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(transparent)]
pub struct Completion(Exact);

impl Completion {
    /// 100 %: an empty degree of completion.
    pub fn full() -> Completion {
        Completion(Exact::from(Qty::from_int(100)))
    }

    /// A degree of completion of `percent` (`60` is 60 %).
    pub fn of_percent(percent: Exact) -> Completion {
        Completion(percent)
    }

    /// The degree of completion of a row. A blank one is 100 %, the field's `default_value`, which
    /// a new form row gets.
    pub fn of_row(completion: Option<Completion>) -> Completion {
        match completion {
            Some(c) => c,
            None => Completion::full(),
        }
    }

    /// The percent as entered.
    pub fn percent(self) -> Exact {
        self.0
    }

    /// Whether the value is a percent of the whole: 0–100 %.
    pub fn in_range(self) -> bool {
        self.0 >= Exact::ZERO && self.0 <= Self::full().0
    }

    /// The share of the work done (a value outside 0–100 % is taken at the nearest bound).
    pub fn share(self) -> Share {
        let p = self.0.max_of(Exact::ZERO).min_of(Self::full().0);
        // Clamped to 0–100 % above: the fallback is unreachable
        // saturate: clamped to 0–100 % above: the fallback is unreachable.
        Share::from_percent(p.decimal()).unwrap_or(Share::WHOLE)
    }

    /// The value in basis points (50 % is 5 000), as `prod_wip.completionBp` stores it, rounded
    /// half away from zero (`kernel::ROUNDING`; not half to even: 33,325 % → 3 333). The WIP
    /// valuation uses the exact [`Completion::share`], not this value.
    pub fn basis_points(self) -> i64 {
        (self.0 * Self::full().0)
            .decimal()
            .round_dp_with_strategy(0, kernel::ROUNDING)
            .to_i64()
            // saturate: a share of 0–100 % in basis points fits an i64
            .unwrap_or(10_000)
    }
}

/// The field «Ступінь готовності, %»: a decimal, read as entered.
impl FieldValue for Completion {
    const KINDS: &'static [FieldKind] = &[FieldKind::Decimal];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        let exact: Option<Exact> = FieldValue::read_value(key, v)
            .map(|d: Option<rust_decimal::Decimal>| d.map(Exact::new))?;
        Ok(exact.map(Completion))
    }
    /// The percent as text (`"100"`), as the form writes it.
    fn write_value(&self) -> Value {
        Value::String(self.0.decimal().normalize().to_string())
    }
}

/// The account for a WIP shortage.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortageAccount {
    /// НП(С)БО 16 п. 15.9: «нестачі незавершеного виробництва» are overhead costs.
    #[value(code = acc::OVERHEADS.code(), label = "91 Загальновиробничі витрати")]
    Overhead,
    /// Інструкція № 291 субрахунок 947: shortages found in processing and storage.
    #[value(code = acc::SHORTAGES_AND_SPOILAGE.code(), label = "947 Нестачі і втрати від псування цінностей")]
    Shortages,
}

impl ShortageAccount {
    /// The account in the chart of accounts.
    pub fn account(self) -> engine::typed::Account {
        match self {
            ShortageAccount::Overhead => acc::OVERHEADS.account(),
            ShortageAccount::Shortages => acc::SHORTAGES_AND_SPOILAGE.account(),
        }
    }

    /// The account of a row's shortage. A blank one is 91, the default that the recalculation
    /// writes (НП(С)БО 16 п. 15.9).
    pub fn of_row(account: Option<ShortageAccount>) -> ShortageAccount {
        match account {
            Some(a) => a,
            None => ShortageAccount::Overhead,
        }
    }
}

/// The header of «Інвентаризація НЗВ».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WipCountHeader {
    #[field(
        label = "Підрозділ",
        meta = fields::division_choices,
        derived(crate::documents::derived::DIVISION, &["date"])
    )]
    pub division: Ref<Division>,
    /// an employee working on the date of the count (`engine::people::mvo`).
    #[field(label = "Матеріально відповідальна особа", meta = engine::people::mvo)]
    pub responsible: Option<Ref<Employee>>,
    /// The order of the head that set up the commission (Положення № 879, розд. II п. 1).
    #[field(
        label = "Номер наказу про інвентаризацію",
        hint = "Розпорядчий документ керівника про інвентаризацію (Положення № 879, розд. II п. 1)",
        facet = "Підстава"
    )]
    pub order_number: Option<String>,
    #[field(label = "Дата наказу", facet = "Підстава")]
    pub order_date: Option<NaiveDate>,
    #[field(label = "Дата початку", facet = "Підстава")]
    pub start_date: Option<NaiveDate>,
    #[field(label = "Дата закінчення", facet = "Підстава")]
    pub end_date: Option<NaiveDate>,
    /// The conditional supply mark for a shortage. It is derived: set for a VAT payer while the
    /// count has a shortage (`documents::derived::WIP_CONDITIONAL_SUPPLY`), and after that it holds
    /// what the accountant chose (`manualFields`).
    #[field(
        derived(crate::documents::derived::WIP_CONDITIONAL_SUPPLY, &["date"]),
        label = "Нараховувати ПЗ з ПДВ (п. 198.5 ПКУ)",
        hint = "Нестача НЗВ без документів про знищення, крадіжку чи форс-мажор — використання не в господарській діяльності (пп. «г» п. 198.5 ПКУ): позначка стоїть сама, її можна зняти. ПЗ — від вартості матеріалів у нестачі за плановою калькуляцією (п. 189.1 ПКУ): Дт 949 Кт 641 (ПДВ) і зведена податкова накладна типу 13",
        facet = "Облік"
    )]
    pub conditional_supply: Option<bool>,
}

/// A row of «Незавершене виробництво»: an item in progress, its stage, quantity and degree of
/// completion.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WipLine {
    #[field(label = "Виріб (деталь, вузол)", meta = fields::output_product)]
    pub product: Ref<Item>,
    #[field(label = "Стадія / операція")]
    pub stage: Option<String>,
    /// The quantity according to the records. The accountant enters it (the ledger keeps no WIP
    /// quantities); if it is blank, the row has no difference.
    #[field(
        label = "Кількість за обліком",
        hint = "Вводить бухгалтер за даними цеху; порожньо — розбіжність не визначається"
    )]
    pub book_qty: Option<Qty>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(
        label = "Розбіжність",
        read_only,
        hint = "Фактично мінус за обліком: «+» — лишок, «−» — нестача"
    )]
    pub deviation: Option<Qty>,
    #[field(
        label = "Сума розбіжності",
        read_only,
        hint = "За плановою собівартістю одиниці за методом оцінки НЗВ підрозділу (без методу — матеріальні статті повністю, інші за ступенем готовності): «+» — лишок (Дт 23 Кт 719), «−» — нестача"
    )]
    pub difference_amount: Option<Amount>,
    #[field(
        label = "Рахунок нестачі",
        hint = "91 — загальновиробничі витрати (НП(С)БО 16 п. 15.9), або 947; без винних — також Дт 072",
        derived(crate::documents::derived::SHORTAGE_ACCOUNT, &["qty", "bookQty"])
    )]
    pub shortage_account: Option<ShortageAccount>,
    /// A share of the work done: 0–100 % (Положення № 879, розд. III п. 4.6).
    #[field(
        label = "Ступінь готовності, %",
        default_value(json!("100")),
        range(0, 100),
        hint = "Для незавершених операцій: 0–100 %"
    )]
    pub completion: Option<Completion>,
    #[field(
        label = "Вартість сировини в обробці",
        hint = "Для методу оцінки «За вартістю сировини й матеріалів»: фактична вартість сировини"
    )]
    pub materials_amount: Option<Amount>,
    #[field(label = "Планова ціна", read_only)]
    pub planned_price: Option<Price>,
    #[field(
        label = "Оцінка НЗВ",
        read_only,
        hint = "За методом оцінки НЗВ підрозділу: за плановою — матеріальні статті повністю, \
                інші за ступенем готовності; за прямими статтями — лише прямі; за вартістю \
                сировини — вартість сировини рядка; вручну — таблиця «Ручна оцінка за \
                статтями». Остаточну оцінку дає закриття місяця (не більше витрат статті)"
    )]
    pub amount: Option<Amount>,
}

/// A row of «Ручна оцінка за статтями» (the method «вручну»).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WipManualLine {
    #[field(label = "Виріб", meta = fields::output_product)]
    pub product: Ref<Item>,
    #[field(
        label = "Стаття калькуляції",
        meta = fields::article_choices
    )]
    pub expense_item: Ref<ExpenseItem>,
    #[field(label = "Сума")]
    pub amount: Amount,
}

/// The tabular parts of «Інвентаризація НЗВ»: the work in progress, the manual estimate and the
/// count commission (the organization's employee records, `engine::people::CommissionMember`).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct WipCountTables {
    #[table(label = "Незавершене виробництво")]
    pub items: Vec<WipLine>,
    #[table(label = "Ручна оцінка за статтями")]
    pub manual: Vec<WipManualLine>,
    #[table(label = engine::people::COMMISSION_LABEL)]
    pub commission: Vec<engine::people::CommissionMember>,
}

/// The totals: the estimate of the WIP.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct WipCountTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

const H: <WipCountHeader as FieldSet>::Ids = WipCountHeader::F;
const W: <WipLine as FieldSet>::Ids = WipLine::F;
pub(crate) const ITEMS: TableId<WipLine, WipCountTables> = WipCountTables::F.items;
pub(crate) const MANUAL: TableId<WipManualLine, WipCountTables> = WipCountTables::F.manual;

/// «Інвентаризація незавершеного виробництва».
pub struct WipCountType;

/// Estimates one article of the planned calculation for `qty` items by the division's method (МР
/// 373 п. 578; the same rules as the closing, before it caps the amount by the costs of the month):
/// «за плановою» takes material articles in full and the others by the degree of completion; «за
/// прямими статтями» takes the direct articles only; «за вартістю сировини» takes the planned
/// material article.
pub(crate) fn planned_part(
    method: WipMethod,
    article: CostArticle,
    price: Price,
    qty: Qty,
    completion: Share,
) -> Amount {
    let full = price * qty;
    let by_completion =
        (Exact::from(price) * Exact::from(qty) * completion).round(Rounding::Kopeck);
    match method {
        WipMethod::PlannedCost if article.is_material() => full,
        WipMethod::PlannedCost => by_completion,
        WipMethod::DirectPlanned if article.is_material() => full,
        WipMethod::DirectPlanned if article.is_direct() => by_completion,
        WipMethod::DirectPlanned => Amount::ZERO,
        WipMethod::Materials if article == CostArticle::Materials => full,
        WipMethod::Materials => Amount::ZERO,
        // No planned estimate: either nothing is valued or the amounts come from the table «Ручна
        // оцінка».
        WipMethod::None | WipMethod::Manual => Amount::ZERO,
    }
}

impl DocumentType for WipCountType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            WIP_COUNT,
            "Інвентаризація незавершеного виробництва",
            "Інвентаризації НЗВ",
)
.total_labels(&[engine::meta::total_labels::TOTAL]).moves(&[WipRecord::CODE, engine::vat::VAT_EVENTS])
        .number_prefix("НЗВ-")
        .command(
            DocumentCommand::new(crate::usecases::FILL_WIP_COUNT, "Заповнити")
                .hint("Додає продукти підрозділу, за якими на рахунку 23 є витрати місяця або залишок")
                .needs(&[H.division.name()]),
        )
        .header_of::<WipCountHeader>()
        .tables_of::<WipCountTables>()
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        doc.date = Period::of(doc.date).last_day();
        // The division is a derived field (`documents::derived::DIVISION`).
        Ok(())
    }

    /// The amount of a row is the WIP estimate by the division's method on the date of the count
    /// (МР 373 п. 578; the same rules as the closing, before it caps the amount by the costs of the
    /// month): «за плановою» takes material articles in full and the others by the degree of
    /// completion; «за прямими статтями» takes the direct articles only; «за вартістю сировини»
    /// takes the actual raw materials of the row, otherwise the planned material article; «вручну»
    /// takes the table «Ручна оцінка за статтями»; «не оцінювати» gives 0.
    ///
    /// A planned estimate for every method would disagree with the ledger: the journal would show
    /// 8 500,00 for a division valued at raw materials whose ledger holds 4 960,00 after the
    /// closing.
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let (org, date) = (doc.org, doc.date);
        let division = doc.header.read(H.division)?.map(|d| d.id());
        let method = crate::model::divisions::settings(
            ctx,
            &org,
            division.map(engine::typed::Ref::new),
            date,
        )?
        .wip_method;
        let mut manual: BTreeMap<Ref<Item>, Amount> = BTreeMap::new();
        for r in doc.table_draft(MANUAL).strict()? {
            if let Some(p) = r.product {
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                *manual.entry(p).or_default() += r.amount.unwrap_or(Amount::ZERO);
            }
        }
        let mut attrs = Attrs::new(ctx);
        let mut total = Amount::ZERO;
        for row in doc.rows_mut(ITEMS.name()) {
            // A blank degree of completion is 100 %, the field's `default_value`
            // (`Completion::of_row`).
            let Some(p) = row.read(W.product)? else {
                continue;
            };
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            let qty = row.read(W.qty)?.unwrap_or(Qty::ZERO);
            let c = Completion::of_row(row.read(W.completion)?).share();
            let plan = planned(ctx, &org, p, date)?;
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            let raw = row.read(W.materials_amount)?.unwrap_or(Amount::ZERO);
            let amount = match method {
                WipMethod::None => Amount::ZERO,
                // saturate: a key without movements has a zero balance
                WipMethod::Manual => manual.get(&p).copied().unwrap_or(Amount::ZERO),
                WipMethod::Materials if raw.is_positive() => raw,
                WipMethod::PlannedCost | WipMethod::DirectPlanned | WipMethod::Materials => {
                    let mut amount = Amount::ZERO;
                    for l in plan.iter().flat_map(|p| &p.lines) {
                        let a = attrs.of(Some(&l.article.to_string()))?.cost_article;
                        amount += planned_part(method, a, l.amount, qty, c);
                    }
                    amount
                }
            };
            row.write(
                W.planned_price,
                // saturate: a product without a planned cost has none
                plan.map(|p| p.unit_cost()).unwrap_or(Price::ZERO),
            );
            row.write(W.amount, amount);
            total += amount;
        }
        WipCountTotals { total: Some(total) }.write(&mut doc.totals);
        differences::fill(ctx, doc, method)
    }

    fn check(
        &self,
        r: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        if doc.date.day() < 25 {
            out.notice(Notice::on(
                ProductionNotice::WipCountEarly,
                FieldError::new(
                "date",
                "Інвентаризацію НЗВ складають на кінець місяця: закриття бере останній опис підрозділу в місяці, а витрати після дати опису його не змінюють",
            )));
        }
        out.notices(differences::warnings(r, doc)?);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = WipCountHeader::read(&doc.header)?;
        let mut set = MovementSet::new();
        for row in doc.table(ITEMS)? {
            set.movement(
                WipRecord {
                    division: Some(h.division),
                    product: Some(row.product),
                    qty: row.qty,
                    completion_bp: Completion::of_row(row.completion).basis_points(),
                    // saturate: a blank field of a draft counts as zero, as in the form and in the
                    // recalculation
                    materials_amount: row.materials_amount.unwrap_or(Amount::ZERO),
                }
                .receipt(),
            );
        }
        differences::post(ctx, doc, &h, &mut set)?;
        Ok(set)
    }
}

/// The invariants of «Інвентаризація НЗВ» (`engine::typed::DocInvariants`): the division, the
/// products of production, one row per product and stage (per product and article in the manual
/// valuation), no negative quantity or amount, the completion within 0…100 %.
impl DocInvariants for WipCount {
    type Reading = DocDraft<WipCount>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        // The materially responsible person named in the inventory list must not be a commission
        // member (Положення № 879 розд. II п. 2.4).
        engine::people::check_commission(
            WipCountTables::F.commission,
            &doc.tables.commission,
            doc.header.responsible,
            errors,
        );
        let h = &doc.header;
        let (items, manual) = (&doc.tables.items, &doc.tables.manual);
        check_division(ctx, &doc.doc, H.division.name(), h.division, errors)?;
        let (name, label) = (ITEMS.name(), ITEMS.label());
        let mut seen = BTreeSet::new();
        for (i, row) in items.iter().enumerate() {
            let p = row.product;
            let at = path(name, i, W.product.name());
            check_product(ctx, &at, Some((label, i)), p, fields::OUTPUT_KINDS, errors)?;
            // One row per product and stage, since the same product may be in progress at several
            // stages (Положення № 879, розд. III п. 4.6).
            let stage = row
                .stage
                .as_deref()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty());
            if let Some(p) = p
                && !seen.insert((p, stage))
            {
                errors.push(FieldError::new(
                    &at,
                    row_msg(
                        label,
                        i,
                        "виріб уже є в описі на цій стадії — об'єднайте рядки",
                    ),
                ));
            }
            if row.qty.is_some_and(|q| q.is_negative()) {
                errors.push(FieldError::new(
                    path(name, i, W.qty.name()),
                    row_msg(label, i, "кількість не може бути від'ємною"),
                ));
            }
            if row.book_qty.is_some_and(|q| q.is_negative()) {
                errors.push(FieldError::new(
                    path(name, i, W.book_qty.name()),
                    row_msg(label, i, "кількість за обліком не може бути від'ємною"),
                ));
            }
            if !Completion::of_row(row.completion).in_range() {
                errors.push(FieldError::new(
                    path(name, i, W.completion.name()),
                    row_msg(label, i, "ступінь готовності — від 0 до 100 %"),
                ));
            }
            if row.materials_amount.is_some_and(|a| a.is_negative()) {
                errors.push(FieldError::new(
                    path(name, i, W.materials_amount.name()),
                    row_msg(label, i, "вартість сировини не може бути від'ємною"),
                ));
            }
        }
        let m = WipManualLine::F;
        let (name, label) = (MANUAL.name(), MANUAL.label());
        let mut seen = BTreeSet::new();
        for (i, row) in manual.iter().enumerate() {
            let p = row.product;
            check_product(
                ctx,
                &path(name, i, m.product.name()),
                Some((label, i)),
                p,
                fields::OUTPUT_KINDS,
                errors,
            )?;
            if let (Some(p), Some(a)) = (p, row.expense_item)
                && !seen.insert((p, a))
            {
                errors.push(FieldError::new(
                    path(name, i, m.expense_item.name()),
                    row_msg(label, i, "стаття для цього виробу вже є — об'єднайте рядки"),
                ));
            }
            if row.amount.is_some_and(|a| a.is_negative()) {
                errors.push(FieldError::new(
                    path(name, i, m.amount.name()),
                    row_msg(label, i, "сума не може бути від'ємною"),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type with its print forms and invariants.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(WipCountType)
        .place(SECTION, 50)
        .print(print::wip_inventory_list::WipInventoryList)
        .typed::<WipCount>()
        .invariants();
    // The goods of a count's consolidated tax invoice of type 13 are the products of its shortages,
    // not every row (`engine::vat::conditional::SupplyRows`).
    let rows: engine::vat::conditional::SupplyRows = differences::supply_rows;
    m.contribute::<engine::vat::conditional::ConditionalSupplyRows>(engine::app::ByDocType::of::<
        WipCount,
    >(rows));
}
