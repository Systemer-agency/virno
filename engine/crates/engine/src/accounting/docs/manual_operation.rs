//! `manual_operation` — Ручна операція.
//!
//! The document is a struct: a row of «Проводки» is [`EntryLine`], the table part is
//! [`ManualOperationTables`], and the totals are [`ManualOperationTotals`]; the metadata of the
//! form is generated from them. Posting reads the rows strictly
//! ([`crate::document::Document::table`]); the form, the recalculation and the checks read them as
//! a draft (a blank field is `None`, as the getters read it).

use crate::InteractiveReads;
use crate::acc;
use crate::posting::BoundedReads as _;
use kernel::{Amount, CurAmount, Id, MomentBound, Qty};

use super::{OPENING_ACCOUNT, contract_side_of, leaf, path, row_msg};
use crate::accounting::invariants::notices::records::EngineRecordNotice;
use crate::accounting::stock::batch_split::{self, BatchCostLine, Lies};
use crate::accounts::Chart;
use crate::analytics::Analytics;
use crate::document::{DocChecks, Document, DocumentType, MovementSet, Phase};
use crate::error::{FieldError, Result};
use crate::fields::Row;
use crate::gl::{EntryKind, GlEntry};
use crate::kinds::Currency;
use crate::links::Mentions;
use crate::meta::DocumentTypeMeta;
use crate::notice::Notice;
use crate::platform::integrity::SideCur;
use crate::posting::PostingCtx;
use crate::posting::PostingReads;
use crate::register_side::{
    OtherSide, Place, RegisterAccounts, RowProblem, Side, SideFields, fill_contract,
    register_movement, row_subs, side_problems,
};
use crate::registers::{DimFilter, RegMovement};
use crate::typed::{
    Account, ByCap, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldEnum, FieldId,
    FieldSet, Kind, Link, NoFields, Ref, SubcontoValue, TableId, TypedRow,
};

/// The batch of a row: a purchase receipt, referenced by the capability
/// [`Cap::GoodsReceipt`](crate::accounting::caps::Cap::GoodsReceipt), so the picker offers no other
/// document, least of all a manual operation. The batch is checked to be a receipt of the row's
/// item on its warehouse ([`batch_problem`]). Its link kind is «згадує», so the receipt shows in
/// «Пов'язані документи».
pub type BatchRef = Link<Mentions, ByCap<crate::accounting::caps::refs::GoodsReceipt>>;

pub(crate) mod advance;

crate::document_kind!(
    /// «Ручна операція».
    pub ManualOperation = "manual_operation"
);
crate::typed_document!(
    ManualOperation => header = NoFields, tables = ManualOperationTables, totals = ManualOperationTotals
);

/// A row of «Проводки». Дт and Кт are not required one by one: an off-balance account (class 0)
/// is recorded by a single-sided entry (Інструкція № 291, клас 0), checked in `validate`.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct EntryLine {
    #[field(label = "Дт", choice(leaf()))]
    pub dr: Option<Account>,
    #[field(label = "Аналітика Дт 1", ctor = subconto(Self::F.dr, 1))]
    pub dr_sub1: Option<SubcontoValue>,
    #[field(label = "Аналітика Дт 2", ctor = subconto(Self::F.dr, 2),
        choice(contract_side_of(Self::F.dr.name())))]
    pub dr_sub2: Option<SubcontoValue>,
    #[field(label = "Аналітика Дт 3", ctor = subconto(Self::F.dr, 3))]
    pub dr_sub3: Option<SubcontoValue>,
    #[field(label = "Кт", choice(leaf()))]
    pub cr: Option<Account>,
    #[field(label = "Аналітика Кт 1", ctor = subconto(Self::F.cr, 1))]
    pub cr_sub1: Option<SubcontoValue>,
    #[field(label = "Аналітика Кт 2", ctor = subconto(Self::F.cr, 2),
        choice(contract_side_of(Self::F.cr.name())))]
    pub cr_sub2: Option<SubcontoValue>,
    #[field(label = "Аналітика Кт 3", ctor = subconto(Self::F.cr, 3))]
    pub cr_sub3: Option<SubcontoValue>,
    #[field(label = "Сума")]
    pub amount: Amount,
    #[field(label = "Кількість")]
    pub qty: Option<Qty>,
    /// Transport and procurement costs are part of the initial cost of the related stock (НП(С)БО 9
    /// п. 9), so an amount without quantity goes to the batch of this receipt document; without
    /// one, to the newest batch.
    #[field(
        label = "Партія (документ надходження)",
        meta = batch_choice,
        hint = "Лише для суми без кількості на рахунку запасів (ТЗВ, НП(С)БО 9 п. 9): надходження цієї номенклатури на цей склад, до вартості якого віднести суму. Порожнє — найновіша партія. Розподілити витрати на кілька надходжень — документ «Додаткові витрати на придбання»"
    )]
    /// A «згадує» link to the batch: the receipt shows in «Пов'язаних документах».
    pub batch: Option<BatchRef>,
    #[field(label = "Валюта")]
    pub currency: Option<Ref<Currency>>,
    /// The amount in the row currency: a number of the currency [`EntryLine::currency`] (it becomes
    /// a `CurAmount` once the code of the currency is read, `entries`).
    #[field(label = "Сума у валюті", currency_of = Self::F.currency)]
    pub cur_amount: Option<CurAmount>,
    #[field(label = "Зміст")]
    pub content: Option<String>,
    /// The VAT role of the row's entry («ручна операція — з виду операції»); blank means the role
    /// of its shape (`crate::accounting::vat::role::of_shape`).
    #[field(
        label = "Роль ПДВ",
        hint = "Лише для проводки на 641 (ПДВ), 643 чи 644: що це для декларації з ПДВ — зобов'язання, кредит, сплата, штраф, технічне перенесення, виправлення минулого періоду. Порожнє — програма не тлумачить проводку з кореспонденції: у звірку декларації та контроль сальдо 643 і 644 вона не входить, а перевірка попереджає «роль ПДВ не вказана»"
    )]
    pub vat_role: Option<crate::accounting::vat::role::VatPostingRole>,
    /// The entry kind ([`EntryKind`]); blank means an ordinary entry.
    #[field(
        label = "Вид руху",
        hint = "«Внутрішній оборот розподілу» — перенесення витрат між об'єктами (статтями, підрозділами, продуктами) того самого рахунку 23 чи 24; «Виправлення помилки минулих років» — проводка з рахунком 44 замість рахунку доходів чи витрат минулого року (НП(С)БО 6 п. 4). Порожнє — звичайна проводка"
    )]
    pub entry_kind: Option<ManualEntryKind>,
    /// The account of the prior year that side 44 of a correction stands for (`origin_*` of the
    /// entry).
    #[field(
        label = "Заміщений рахунок (минулого року)",
        choice(leaf()),
        hint = "Для виправлення помилки минулих років: рахунок доходів чи витрат минулого року (клас 7 чи 9), замість якого стоїть рахунок 44, — 903 для собівартості, 703 для доходу"
    )]
    pub origin: Option<Account>,
    #[field(label = "Аналітика заміщеного 1", ctor = subconto(Self::F.origin, 1))]
    pub origin_sub1: Option<SubcontoValue>,
    #[field(label = "Аналітика заміщеного 2", ctor = subconto(Self::F.origin, 2))]
    pub origin_sub2: Option<SubcontoValue>,
    #[field(label = "Аналітика заміщеного 3", ctor = subconto(Self::F.origin, 3))]
    pub origin_sub3: Option<SubcontoValue>,
    /// The «Аналітика» block of the debit (a manual operation has one on each side): the types of
    /// the organization. The core puts each value where the rules and the ceiling of the account
    /// allow (the cost object on 23, 24, 701–704, 901–903, an analytics value on the income and
    /// expense accounts).
    #[field(label = "Аналітика Дт", analytics_of(Self::F.dr))]
    pub dr_analytics: Option<Analytics>,
    /// The block «Аналітика» of the credit.
    #[field(label = "Аналітика Кт", analytics_of(Self::F.cr))]
    pub cr_analytics: Option<Analytics>,
    /// The «Аналітика» block of the replaced account in a correction of prior years: its cost
    /// object (903 [А] — `origin_carrier`).
    #[field(label = "Аналітика заміщеного", analytics_of(Self::F.origin))]
    pub origin_analytics: Option<Analytics>,
}

/// «Вид руху» of a row of «Проводки» ([`EntryKind`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualEntryKind {
    #[value(code = "ALLOCATION", label = "Внутрішній оборот розподілу")]
    Allocation,
    #[value(
        code = "PRIOR_YEAR_CORRECTION",
        label = "Виправлення помилки минулих років"
    )]
    PriorYearCorrection,
}

impl ManualEntryKind {
    /// The corresponding ledger entry kind.
    pub fn kind(self) -> EntryKind {
        match self {
            ManualEntryKind::Allocation => EntryKind::Allocation,
            ManualEntryKind::PriorYearCorrection => EntryKind::PriorYearCorrection,
        }
    }
}

impl From<EntryLine> for EntryLineDraft {
    fn from(l: EntryLine) -> Self {
        EntryLineDraft {
            dr: l.dr,
            dr_sub1: l.dr_sub1,
            dr_sub2: l.dr_sub2,
            dr_sub3: l.dr_sub3,
            cr: l.cr,
            cr_sub1: l.cr_sub1,
            cr_sub2: l.cr_sub2,
            cr_sub3: l.cr_sub3,
            amount: Some(l.amount),
            qty: l.qty,
            batch: l.batch,
            currency: l.currency,
            cur_amount: l.cur_amount,
            content: l.content,
            vat_role: l.vat_role,
            entry_kind: l.entry_kind,
            origin: l.origin,
            origin_sub1: l.origin_sub1,
            origin_sub2: l.origin_sub2,
            origin_sub3: l.origin_sub3,
            dr_analytics: l.dr_analytics,
            cr_analytics: l.cr_analytics,
            origin_analytics: l.origin_analytics,
        }
    }
}

/// The side of an entry row: the debit or the credit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntrySide {
    Dr,
    Cr,
}

impl EntrySide {
    const BOTH: [EntrySide; 2] = [EntrySide::Dr, EntrySide::Cr];

    /// The field that holds this side's account.
    fn field(self) -> &'static str {
        match self {
            EntrySide::Dr => EntryLine::F.dr.name(),
            EntrySide::Cr => EntryLine::F.cr.name(),
        }
    }

    /// The account field of the side.
    fn account_field(self) -> FieldId<Account, EntryLine> {
        match self {
            EntrySide::Dr => EntryLine::F.dr,
            EntrySide::Cr => EntryLine::F.cr,
        }
    }

    /// «Дт» / «Кт».
    fn label(self) -> &'static str {
        match self {
            EntrySide::Dr => EntryLine::F.dr.label(),
            EntrySide::Cr => EntryLine::F.cr.label(),
        }
    }

    /// The prefix of the subconto fields of the side (`drSub1…3`, the platform names a field of
    /// a problem by it: `SideFields::prefix`).
    fn prefix(self) -> &'static str {
        match self {
            EntrySide::Dr => "drSub",
            EntrySide::Cr => "crSub",
        }
    }

    /// The fields that hold this side's subconto.
    fn sub_fields(self) -> [FieldId<SubcontoValue, EntryLine>; 3] {
        match self {
            EntrySide::Dr => [
                EntryLine::F.dr_sub1,
                EntryLine::F.dr_sub2,
                EntryLine::F.dr_sub3,
            ],
            EntrySide::Cr => [
                EntryLine::F.cr_sub1,
                EntryLine::F.cr_sub2,
                EntryLine::F.cr_sub3,
            ],
        }
    }

    /// This side's account (`""` if blank).
    fn account(self, line: &EntryLineDraft) -> &str {
        let a = match self {
            EntrySide::Dr => &line.dr,
            EntrySide::Cr => &line.cr,
        };
        // saturate: a row without an account has a blank code (the row check rejects it)
        a.as_ref().map_or("", Account::code)
    }

    /// The other side.
    fn other(self) -> EntrySide {
        match self {
            EntrySide::Dr => EntrySide::Cr,
            EntrySide::Cr => EntrySide::Dr,
        }
    }

    /// This side's subconto, as stored (`None` if blank).
    fn subs(self, line: &EntryLineDraft) -> [Option<String>; 3] {
        let s = match self {
            EntrySide::Dr => [&line.dr_sub1, &line.dr_sub2, &line.dr_sub3],
            EntrySide::Cr => [&line.cr_sub1, &line.cr_sub2, &line.cr_sub3],
        };
        s.map(|v| v.as_ref().map(SubcontoValue::text))
    }

    /// The row amount as Дт − Кт for this side: unchanged for the debit, negated for the credit.
    fn net(self, amount: Amount) -> Amount {
        match self {
            EntrySide::Dr => amount,
            EntrySide::Cr => -amount,
        }
    }
}

/// The entry `e` of a row with its kind and the replaced account of the prior year.
fn with_kind(mut e: GlEntry, line: &EntryLineDraft) -> GlEntry {
    e.kind = line.entry_kind.map(ManualEntryKind::kind);
    if let Some(account) = &line.origin {
        let sub = [&line.origin_sub1, &line.origin_sub2, &line.origin_sub3]
            .map(|v| v.as_ref().map(SubcontoValue::text));
        e = e.origin(account.code(), sub);
    }
    e
}

/// The «Аналітика» blocks of the sides of row `index` go to its entry with their paths
/// (`entries[3].drAnalytics.<код>` in an error about a required type).
fn with_blocks(mut e: GlEntry, index: usize, line: &EntryLineDraft) -> GlEntry {
    let path = |field: &str| format!("{}[{index}].{field}", ENTRIES.name());
    let h = &mut e.hints;
    if let Some(a) = &line.dr_analytics {
        h.dr = a.over(&h.dr);
    }
    if let Some(a) = &line.cr_analytics {
        h.cr = a.over(&h.cr);
    }
    if let Some(a) = &line.origin_analytics {
        h.origin = a.over(&h.origin);
    }
    h.dr_block = Some(path(EntryLine::F.dr_analytics.name()));
    h.cr_block = Some(path(EntryLine::F.cr_analytics.name()));
    h.origin_block = Some(path(EntryLine::F.origin_analytics.name()));
    e
}

/// What is wrong with the kind of a row, as the field and the text (`engine.allocation_kind`,
/// `engine.prior_year_correction_kind`, the same functions that judge the entry when it is
/// written); a manual operation is an accounting note.
fn kind_problems(chart: &Chart, line: &EntryLineDraft) -> Vec<(&'static str, String)> {
    let e = with_kind(
        GlEntry::between(
            crate::typed::Account::stored(EntrySide::Dr.account(line)),
            crate::typed::Account::stored(EntrySide::Cr.account(line)),
            Amount::ZERO,
        )
        .dr_subs(EntrySide::Dr.subs(line).map(Option::unwrap_or_default))
        .cr_subs(EntrySide::Cr.subs(line).map(Option::unwrap_or_default)),
        line,
    );
    let mut out = Vec::new();
    if line.origin.is_some() && line.entry_kind != Some(ManualEntryKind::PriorYearCorrection) {
        out.push((
            EntryLine::F.origin.name(),
            "заміщений рахунок вказують лише для виправлення помилки минулих років".to_string(),
        ));
    }
    if let Some(why) = crate::accounting::analytics::entry::allocation_problem(chart, &e) {
        out.push((EntryLine::F.entry_kind.name(), why));
    }
    if let Some(why) = crate::accounting::analytics::entry::correction_problem(chart, &e, true) {
        let field = if e.kind == Some(EntryKind::PriorYearCorrection) && line.origin.is_none() {
            EntryLine::F.origin.name()
        } else {
            EntryLine::F.entry_kind.name()
        };
        out.push((field, why));
    }
    out
}

/// The table parts of «Ручна операція».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ManualOperationTables {
    #[table(label = "Проводки")]
    pub entries: Vec<EntryLine>,
}

/// The totals of «Ручна операція»: the sum of the entry amounts (the form totals are `lines_total`,
/// `engine.document_lines_equal_totals`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ManualOperationTotals {
    #[field(no_meta)]
    pub amount: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// The table «Проводки».
const ENTRIES: TableId<EntryLine, ManualOperationTables> = ManualOperationTables::F.entries;

/// Ручна операція: arbitrary entries; the comment is mandatory. Entries on accounts that a register
/// mirrors (the mirror declarations, `register_side`) also move those registers. So a debt,
/// payment, receipt or advance to an accountable person entered by hand shows in the settlement,
/// cash and accountable reports, is paid off by payments and is costed like a document's: the
/// register stays equal to its account (Закон № 996-XIV ст. 9 ч. 3 абз. 2: the analytical data are
/// identical to the synthetic accounts).
pub struct ManualOperationType;

/// The rows of «Проводки» with their stored rows (a register side reads the fields of its row).
fn lines(doc: &Document, lines: Vec<EntryLineDraft>) -> Vec<(&Row, EntryLineDraft)> {
    doc.rows(ENTRIES.name()).iter().zip(lines).collect()
}

/// The amount in the row currency, with its currency: only with a currency chosen.
fn cur_of(line: &EntryLineDraft) -> SideCur {
    match line.currency {
        Some(_) => SideCur::of(line.cur_amount),
        None => SideCur::Unknown,
    }
}

/// The system attribute of a document in a choice condition: its state.
const STATUS_PARAM: &str = "$status";
/// The system attribute of a document in a choice condition: its date not later than the value.
const DATE_BEFORE_PARAM: &str = "$dateBefore";

/// Limits the «Партія» picker of a row to posted receipts not later than the operation
/// ([`batch_problem`] checks the item and the warehouse of the row).
fn batch_choice(f: crate::meta::FieldMeta) -> crate::meta::FieldMeta {
    use crate::document::DocStatus;
    use crate::meta::{ChoiceContextKey, ChoiceParam};
    f.choice(
        ChoiceParam::values(STATUS_PARAM, &[DocStatus::Posted.code()]).message(
            "{value} не проведено. Проведіть надходження товарів, а потім ручну операцію.",
        ),
    )
    .choice(
        ChoiceParam::context(DATE_BEFORE_PARAM, ChoiceContextKey::Date)
            .message("«{value}» пізніше за дату ручної операції {expected}: партією може бути лише надходження, не пізніше за операцію"),
    )
}

/// What is wrong with the «Партія» of a manual entry row. A batch is meant only for an amount
/// without quantity debited to a stock account (transport and procurement costs after the receipt,
/// НП(С)БО 9 п. 9), and it must be a posted purchase receipt that brought this item to this
/// warehouse as its batch; without this check, a batch the key does not have would be silently
/// replaced by the newest one.
fn batch_problem(
    ctx: &dyn PostingReads,
    doc: &Document,
    accounts: &RegisterAccounts,
    row: &Row,
    line: &EntryLineDraft,
) -> Result<Option<String>> {
    let Some(batch) = line.batch else {
        return Ok(None);
    };
    if line.qty.is_some_and(|q| !q.is_zero()) {
        return Ok(Some(
            "партію вказують лише для суми без кількості (транспортно-заготівельні витрати)".into(),
        ));
    }
    if !accounts
        .mirror(EntrySide::Dr.account(line))
        .is_some_and(|m| m.register() == crate::accounting::stock::STOCK)
    {
        return Ok(Some(
            "партію вказують лише для дебету рахунку запасів".into(),
        ));
    }
    // A receipt of another organisation or a later date cannot hold this cost; one message for a
    // missing and a foreign document, so the check does not reveal other organisations' data.
    let Some(receipt) = ctx
        .document_opt(&batch.id())?
        .filter(|d| d.is_posted() && d.org == doc.org && d.date <= doc.date)
    else {
        return Ok(Some(
            "документ надходження партії не знайдено, не проведено, іншої організації або пізнішої дати".into(),
        ));
    };
    let title = || -> Result<String> {
        Ok(ctx
            .document_title(&receipt.id)?
            .unwrap_or_else(|| receipt.number.clone()))
    };
    // Only a purchase receipt is a batch for transport costs, not a manual operation or another
    // document that happens to hold a number in its comment.
    if !ctx.app().document_has(
        &receipt.doc_type,
        crate::accounting::caps::Cap::GoodsReceipt,
    ) {
        return Ok(Some(format!(
            "«{}» — не надходження товарів: партією може бути лише документ надходження",
            title()?
        )));
    }
    // Checks that the receipt brought the item of the row to the warehouse of the row as its own
    // batch.
    if let Some((warehouse, item)) = stock_amount_only(ctx, accounts, row, line, receipt.id)?
        && !batch_split::received_qty(
            ctx,
            &receipt,
            crate::typed::Ref::new(warehouse),
            crate::typed::Ref::new(item),
        )?
        .is_positive()
    {
        return Ok(Some(format!(
            "«{}» не приносило на склад «{}» товару «{}»: партія — лише надходження цієї номенклатури на цей склад",
            title()?,
            ctx.repr(&warehouse.to_string())?,
            ctx.repr(&item.to_string())?
        )));
    }
    Ok(None)
}

/// The rule's message for an amount without quantity on a stock key with no stock: there are no
/// units to value it by (НП(С)БО 9 п. 9, 16).
const EMPTY_STOCK: &str = "на складі немає залишку цієї номенклатури — віднесіть суму на собівартість реалізації (Дт 902) або вкажіть партію, якої вона стосується";

/// The stock key `(warehouse, item)` of a row whose amount without quantity is debited to a stock
/// account (from its movement of the register `stock` with the batch `batch`); `None` for any other
/// row.
fn stock_amount_only(
    ctx: &dyn crate::posting::BoundedReads,
    accounts: &RegisterAccounts,
    row: &Row,
    line: &EntryLineDraft,
    batch: Id,
) -> Result<Option<(Id, Id)>> {
    let Some(amount) = line.amount.filter(|a| !a.is_zero()) else {
        return Ok(None);
    };
    if line.qty.is_some_and(|q| !q.is_zero()) {
        return Ok(None);
    }
    let subs = EntrySide::Dr.subs(line);
    let side = Side {
        account: EntrySide::Dr.account(line),
        subs: &subs,
        row: Some(row),
        net: amount,
        qty: line.qty,
        cur: SideCur::Unknown,
    };
    let other_subs = EntrySide::Cr.subs(line);
    let other = OtherSide::new(EntrySide::Cr.account(line), &other_subs);
    let Some(m) = register_movement(ctx, accounts, side, other, batch)?
        .into_iter()
        .next()
    else {
        return Ok(None);
    };
    if m.register != crate::accounting::stock::STOCK {
        return Ok(None);
    }
    // The dimensions of the movement are the ids of the row's subconto.
    let dim = |name: &str| -> Result<Option<Id>> {
        match m.dims.iter().find(|(n, _)| n == name) {
            Some((_, v)) => Id::parse(v).map(Some).map_err(|_| {
                crate::error::Error::internal(format!(
                    "вимір «{name}» руху запасів — не ідентифікатор: {v}"
                ))
            }),
            None => Ok(None),
        }
    };
    let f = crate::accounting::stock::register::StockRecord::F;
    Ok(dim(f.warehouse.name())?.zip(dim(f.item.name())?))
}

/// The line of the core rule ([`crate::stock::batch_split::cost_parts`]) for a row's amount without
/// quantity debited to the batch of its «Партія» on a stock key (НП(С)БО 9 п. 9); `None` for any
/// other row.
fn batch_cost_line(
    ctx: &dyn PostingReads,
    accounts: &RegisterAccounts,
    row: &Row,
    line: &EntryLineDraft,
) -> Result<Option<BatchCostLine>> {
    let Some(batch) = line.batch.map(|b| b.id()) else {
        return Ok(None);
    };
    let Some((warehouse, item)) = stock_amount_only(ctx, accounts, row, line, batch)? else {
        return Ok(None);
    };
    let Some(amount) = line.amount else {
        return Ok(None);
    };
    Ok(Some(BatchCostLine {
        batch,
        warehouse,
        item,
        stock: EntrySide::Dr.account(line).to_string(),
        subs: EntrySide::Dr.subs(line),
        amount,
        content: line.content.clone(),
    }))
}

/// Where the transport and procurement costs typed for a batch are now (НП(С)БО 9 п. 9), by the
/// core rule ([`crate::stock::batch_split::cost_parts`], which «Коригування надходження» applies
/// too). `None` if this is not such a row, or the batch was not received on the key (the whole
/// amount then stays in the stock).
fn batch_cost_parts(
    ctx: &dyn PostingReads,
    doc: &Document,
    accounts: &RegisterAccounts,
    row: &Row,
    line: &EntryLineDraft,
) -> Result<Option<(BatchCostLine, Vec<Lies>)>> {
    let Some(cost) = batch_cost_line(ctx, accounts, row, line)? else {
        return Ok(None);
    };
    Ok(batch_split::cost_parts(ctx, doc, accounts, &cost)?.map(|parts| (cost, parts)))
}

/// The rows written on behalf of the operation for the share of the transport costs that belongs to
/// batch goods already gone or moved (the calculator [`super::transport_costs`], НП(С)БО 9 п. 9):
/// [`crate::stock::batch_split::share_rows`] of every row with its «Партія»; the movement of the
/// row's batch, which loses the share, is its register side, as the posting writes it. They are
/// computed again whenever the movements of the key change (for example, when a sale is entered
/// back-dated).
pub(super) fn batch_cost_rows(
    ctx: &dyn PostingReads,
    doc: &Document,
) -> Result<(Vec<GlEntry>, Vec<RegMovement>)> {
    let (mut entries, mut movements) = (Vec::new(), Vec::new());
    let accounts = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
    let drafts: Vec<EntryLineDraft> = doc
        .table_in(ENTRIES, &crate::typed::Currencies::of(ctx))?
        .into_iter()
        .map(EntryLineDraft::from)
        .collect();
    for (row, line) in lines(doc, drafts) {
        let Some((cost, parts)) = batch_cost_parts(ctx, doc, &accounts, row, &line)? else {
            continue;
        };
        let mut source = |net: Amount, debit: &str| -> Result<Vec<RegMovement>> {
            let side = Side {
                account: &cost.stock,
                subs: &cost.subs,
                row: Some(row),
                net,
                qty: None,
                cur: SideCur::Unknown,
            };
            register_movement(ctx, &accounts, side, OtherSide::account(debit), cost.batch)
        };
        let (e, m) = batch_split::share_rows(&parts, &cost, &mut source)?;
        entries.extend(e);
        movements.extend(m);
    }
    Ok((entries, movements))
}

impl ManualOperationType {
    /// Problems with the register sides of the entries ([`side_problems`]): the subconto of the
    /// register dimensions, a credit to a stock account, 282, the currency of money; warnings for
    /// 285 and for a currency account without a currency amount.
    fn register_problems(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        doc: &Document,
        accounts: &RegisterAccounts,
    ) -> Result<Vec<RowProblem>> {
        let mut out = Vec::new();
        let drafts = doc
            .table_draft_in(ENTRIES, &crate::typed::Currencies::of(ctx))
            .value;
        for (i, (row, line)) in lines(doc, drafts).into_iter().enumerate() {
            // saturate: a blank row amount counts as zero (the row check rejects a row with neither
            // amount nor quantity)
            let amount = line.amount.unwrap_or(Amount::ZERO);
            let currency = line.currency.map(|c| c.id());
            for side in EntrySide::BOTH {
                let subs = side.subs(&line);
                let s = Side {
                    account: side.account(&line),
                    subs: &subs,
                    row: Some(row),
                    net: side.net(amount),
                    qty: line.qty,
                    cur: cur_of(&line),
                };
                let fields = SideFields {
                    account: side.field(),
                    prefix: side.prefix(),
                    label: side.label(),
                };
                for p in side_problems(
                    ctx,
                    accounts,
                    Place::Manual,
                    fields,
                    s,
                    currency,
                    Some(side.other().account(&line)),
                )? {
                    let at = path(ENTRIES.name(), i, &p.field);
                    out.push(RowProblem::at(p, at, |m| row_msg(ENTRIES.label(), i, m)));
                }
            }
        }
        Ok(out)
    }

    /// Register movements of the entries ([`register_movement`]); a negative amount (red storno)
    /// turns the direction.
    fn movements(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        lines: &[(&Row, EntryLineDraft)],
        accounts: &RegisterAccounts,
        effects: &[advance::Effect],
    ) -> Result<Vec<RegMovement>> {
        let mut out = Vec::new();
        for (i, (row, line)) in lines.iter().enumerate() {
            // saturate: a blank row amount counts as zero (the row check rejects a row with neither
            // amount nor quantity)
            let amount = line.amount.unwrap_or(Amount::ZERO);
            // An amount without quantity goes to the layer of the receipt named in the row.
            // saturate: a row without a batch is a batch of this document
            let batch = line.batch.map_or(doc.id, |b| b.id());
            for side in EntrySide::BOTH {
                let subs = side.subs(line);
                let s = Side {
                    account: side.account(line),
                    subs: &subs,
                    row: Some(row),
                    net: side.net(amount),
                    qty: line.qty,
                    cur: cur_of(line),
                };
                // The nature of money entered by hand follows the role of the other side.
                let other_subs = side.other().subs(line);
                let other = OtherSide::new(side.other().account(line), &other_subs);
                // The VAT that one side of a moved advance carries (`advance::effects`).
                let moved = effects.iter().find(|e| e.line == i).map(|e| match side {
                    EntrySide::Dr => e.from,
                    EntrySide::Cr => e.to,
                });
                for mut m in register_movement(ctx, accounts, s, other, batch)? {
                    if let Some(v) = moved
                        && m.register == crate::accounting::settlements::REGISTER
                    {
                        m = advance::stamp(m, v);
                    }
                    out.push(m);
                }
            }
        }
        Ok(out)
    }

    fn entries(
        &self,
        ctx: &dyn PostingReads,
        lines: &[(&Row, EntryLineDraft)],
        chart: &Chart,
    ) -> Result<Vec<GlEntry>> {
        let mut out = Vec::new();
        for (i, (_, line)) in lines.iter().enumerate() {
            let dr = EntrySide::Dr.account(line);
            let cr = EntrySide::Cr.account(line);
            // saturate: a blank row amount counts as zero (the row check rejects a row with neither
            // amount nor quantity)
            let amount = line.amount.unwrap_or(Amount::ZERO);
            let mut e = GlEntry::between(
                crate::typed::Account::stored(dr),
                crate::typed::Account::stored(cr),
                amount,
            )
            .dr_subs(
                EntrySide::Dr
                    .subs(line)
                    .iter()
                    // saturate: a blank subconto is an empty value in the entry
                    .map(|v| v.clone().unwrap_or_default()),
            )
            .cr_subs(
                EntrySide::Cr
                    .subs(line)
                    .iter()
                    // saturate: a blank subconto is an empty value in the entry
                    .map(|v| v.clone().unwrap_or_default()),
            )
            // saturate: a row without content gives an entry without it
            .content(line.content.clone().unwrap_or_default());
            e = with_kind(e, line);
            e = with_blocks(e, i, line);
            if let Some(q) = line.qty {
                if chart.get(dr).is_some_and(|a| a.quantitative) {
                    e = e.dr_qty(q);
                }
                if chart.get(cr).is_some_and(|a| a.quantitative) {
                    e = e.cr_qty(q);
                }
            }
            // A side on a currency account has a currency
            // (`engine.entry_currency_on_currency_account`): the row's currency, or that of the
            // side's money holder. Without a currency amount (an exchange difference) the side
            // moves 0 of it (Закон № 996-XIV ст. 9 ч. 3 абз. 1).
            let row_currency = match line.currency {
                Some(c) => Some(ctx.catalog_item_of(Currency::CODE, &c.id())?.code),
                None => None,
            };
            for side in EntrySide::BOTH {
                let account = side.account(line);
                if !chart.get(account).is_some_and(|a| a.currency) {
                    continue;
                }
                let code = match &row_currency {
                    Some(c) => Some(c.clone()),
                    None => money_holder_currency(ctx, chart, account, &side.subs(line))?,
                };
                let Some(code) = code else {
                    continue;
                };
                // The currency amount counts only when the accountant chose the currency; the
                // number of the row is in its currency (`currency_of`).
                let cur = if row_currency.is_some() {
                    // saturate: a blank row currency amount counts as zero (the row check names a
                    // currency account without one)
                    line.cur_amount.map_or(Amount::ZERO, CurAmount::amount)
                } else {
                    Amount::ZERO
                };
                // A code that is not ISO 4217 makes the entry invalid (`GlEntry::dr_cur_read`).
                e = match side {
                    EntrySide::Dr => e.dr_cur_read(kernel::Currency::parse(&code), cur),
                    EntrySide::Cr => e.cr_cur_read(kernel::Currency::parse(&code), cur),
                };
            }
            out.push(e);
        }
        Ok(out)
    }
}

impl DocumentType for ManualOperationType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(ManualOperation::CODE, "Ручна операція", "Ручні операції")
            .total_labels(&[
                ("amount", "Сума проводок"),
                crate::meta::total_labels::TOTAL,
            ])
            .moves(&["settlements", "cash", "stock", "vat_events"])
            .number_prefix("РО-")
            .tables_of::<ManualOperationTables>()
            // The totals are the sums of the entries (`engine.document_lines_equal_totals`).
            .lines_total(
                ManualOperationTotals::F.amount.name(),
                ENTRIES.name(),
                EntryLine::F.amount.name(),
            )
            .lines_total(
                ManualOperationTotals::F.total.name(),
                ENTRIES.name(),
                EntryLine::F.amount.name(),
            )
    }

    fn fill(&self, ctx: &dyn InteractiveReads, doc: &mut Document) -> Result<()> {
        // A settlement side with a blank contract takes the counterparty's main contract.
        let accounts = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
        let org = doc.org;
        let chart = ctx.chart()?;
        for row in doc.rows_mut(ENTRIES.name()) {
            for side in EntrySide::BOTH {
                // saturate(input): a damaged account of the draft counts as blank here (the row
                // check rejects it)
                let code = row.read(side.account_field()).ok().flatten();
                // saturate: a row without an account has a blank code (the row check rejects it)
                let code = code.as_ref().map_or("", Account::code).to_string();
                // saturate(input): row validation reports a damaged account of the other side, and
                // a blank one too; the kind stays typical
                let other = row.read(side.other().account_field()).ok().flatten();
                // saturate: the code of the same account («» if none)
                let other = other.as_ref().map_or("", Account::code).to_string();
                let mut subs = row_subs(row, side.prefix())?;
                let contract = fill_contract(ctx, &org, &accounts, &code, &mut subs)?;
                // A blank kind of 643 gets the typical one, which the accountant may change.
                let kind = crate::accounting::vat::balance_kind::fill_default(
                    ctx,
                    &chart,
                    &code,
                    side == EntrySide::Dr,
                    &other,
                    &mut subs,
                )?;
                if contract || kind {
                    for (field, v) in side.sub_fields().into_iter().zip(subs) {
                        if let Some(v) = v {
                            row.write(field, super::subconto_value(v));
                        }
                    }
                }
            }
        }
        let total = doc
            .table_draft_in(ENTRIES, &crate::typed::Currencies::of(ctx))
            .value
            .iter()
            // saturate: a blank row amount counts as zero (the row check rejects a row with neither
            // amount nor quantity)
            .map(|l| l.amount.unwrap_or(Amount::ZERO))
            .sum::<Amount>();
        ManualOperationTotals {
            amount: Some(total),
            total: Some(total),
        }
        .write(&mut doc.totals);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let chart = ctx.chart()?;
        let drafts: Vec<EntryLineDraft> = doc
            .table_in(ENTRIES, &crate::typed::Currencies::of(ctx))?
            .into_iter()
            .map(EntryLineDraft::from)
            .collect();
        let lines = lines(doc, drafts);
        let mut set = MovementSet::new();
        for e in self.entries(ctx, &lines, &chart)? {
            set.entry(e);
        }
        let accounts = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
        // A row that moves an advance of a buyer to another contract books its VAT and its first
        // event (`advance`).
        let moves = advance::moves(ctx, &doc.org, doc.date, &accounts, &lines)?;
        let effects = advance::effects(ctx, doc, &moves)?;
        for m in self.movements(ctx, doc, &lines, &accounts, &effects)? {
            set.movement(m);
        }
        advance::post(ctx, doc, &effects, &mut set)?;
        for m in payables_written_off(ctx, doc, &lines, &accounts)? {
            set.movement(m);
        }
        // The calculator `stock.transport_costs` writes, on behalf of the operation
        // ([`batch_cost_rows`]), the transport cost share of a batch whose goods are gone or moved:
        // it follows the batch's issues, including those entered later back-dated.
        Ok(set)
    }

    /// Warnings about the register sides (285, a currency account without a currency amount); a
    /// draft also gets what posting rejects: a missing subconto of a register side, a credit to a
    /// stock account, 282 ([`Phase::Edit`]). The rules of posting are the invariants of the
    /// structure (`DocInvariants` below), so there is nothing to check on withdrawal.
    fn check(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let draft = !doc.is_posted();
        let accounts = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
        for p in self.register_problems(ctx, doc, &accounts)? {
            if draft || !p.refuses() {
                p.report(out);
            }
        }
        out.notices(payment_without_vat_event(ctx, doc, &accounts)?);
        // A move of an advance between contracts of the same buyer: the program follows the tax
        // authority's reading.
        let drafts: Vec<EntryLineDraft> = doc
            .table_in(ENTRIES, &crate::typed::Currencies::of(ctx))?
            .into_iter()
            .map(EntryLineDraft::from)
            .collect();
        let rows = lines(doc, drafts);
        for m in advance::moves(ctx, &doc.org, doc.date, &accounts, &rows)? {
            if let Some(text) = advance::same_buyer_warning(ctx, &doc.org, doc.date, &m)? {
                out.notice(Notice::on(
                    EngineRecordNotice::AdvanceMovedSameBuyer,
                    FieldError::new(format!("{}[{}].amount", ENTRIES.name(), m.line), text),
                ));
            }
        }
        Ok(())
    }

    /// The share of a batch gone elsewhere follows the batch through the books of other
    /// documents (`batch_split::follow`): a warning of the posting, not of the form.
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
        let accounts = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
        let drafts = doc
            .table_draft_in(ENTRIES, &crate::typed::Currencies::of(ctx))
            .value;
        for (i, (row, line)) in lines(doc, drafts).into_iter().enumerate() {
            if batch_cost_parts(ctx, doc, &accounts, row, &line)?
                .is_some_and(|(_, parts)| !batch_split::unfollowed(&parts).is_zero())
            {
                out.notice(
                    Notice::new(
                        EngineRecordNotice::BatchPartToOtherExpenses,
                        row_msg(
                            ENTRIES.label(),
                            i,
                            "частина партії вибула в минулому році або так, що частку ТЗВ не можна віднести на рахунок того вибуття (повернення постачальнику, передача на комісію чи в переробку): її віднесено на інші витрати (Дт 949); за потреби перенесіть її (НП(С)БО 9 п. 9)",
                        ),
                    )
                    .at(path(ENTRIES.name(), i, EntryLine::F.batch.name())),
                );
            }
        }
        Ok(())
    }
}

/// The write-offs of the payables of the operation — a row Дт 631 [supplier, contract] Кт 717
/// (Інструкція № 291, субрахунок 717 «Дохід від списання кредиторської заборгованості») of a VAT
/// payer: the event of `vat_events` the VAT module decides on the tax credit of the unpaid
/// purchase by (ЗІР 101.24 № 43482; the option `vat.payableWriteOffLiability`).
fn payables_written_off(
    ctx: &dyn PostingReads,
    doc: &Document,
    lines: &[(&Row, EntryLineDraft)],
    accounts: &RegisterAccounts,
) -> Result<Vec<RegMovement>> {
    use crate::accounting::registers::vat_events::VatEventKind;
    use crate::accounting::settlements::{Side as Party, contract_side};
    use crate::accounting::tax_profile::TaxProfileReadExt;
    let mut out = Vec::new();
    for (_, line) in lines {
        let income = EntrySide::Cr.account(line);
        if !accounts
            .chart
            .is_under(income, crate::acc::PAYABLES_WRITE_OFF_INCOME.code())
        {
            continue;
        }
        // A row without an amount writes off nothing.
        let Some(amount) = line.amount.filter(|a| !a.is_zero()) else {
            continue;
        };
        let dr = EntrySide::Dr;
        let Some(cs) = contract_side(ctx, accounts, dr.account(line), &dr.subs(line))? else {
            continue;
        };
        if cs.side != Party::Supplier || !ctx.is_vat_payer(&doc.org, doc.date)? {
            continue;
        }
        out.push(
            crate::accounting::vat::VatEvent::credit(VatEventKind::PayableWriteOff.code())
                .sign(if amount.is_negative() { -1 } else { 1 })
                .party(cs.counterparty, cs.contract)
                .amounts(amount.abs(), Amount::ZERO)
                .movement(),
        );
    }
    Ok(out)
}

/// «Лишити як введено, але жорстко попереджати»: a row of money ↔ the settlements of a supply
/// contract whose payment is a first event of VAT (ПКУ п. 187.1 «а», п. 198.2) gets a warning. The
/// manual operation writes no event, so the tax invoice on the advance, the control of 643 / 644
/// and the first event of the contract do not see the payment. The warning appears as early as
/// saving and posting the operation (the rule `engine.contract_payments_have_vat_events` repeats it
/// in «Перевірка цілісності»).
fn payment_without_vat_event(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    accounts: &RegisterAccounts,
) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    let chart = &accounts.chart;
    let is_money = |code: &str| {
        chart.is_under(code, crate::acc::CASH.code())
            || chart.is_under(code, crate::acc::BANK_ACCOUNTS.code())
    };
    let drafts: Vec<EntryLineDraft> = doc
        .table_in(ENTRIES, &crate::typed::Currencies::of(ctx))?
        .into_iter()
        .map(EntryLineDraft::from)
        .collect();
    for (i, (_, line)) in lines(doc, drafts).iter().enumerate() {
        let (dr, cr) = (EntrySide::Dr.account(line), EntrySide::Cr.account(line));
        let other = if is_money(dr) {
            EntrySide::Cr
        } else if is_money(cr) {
            EntrySide::Dr
        } else {
            continue;
        };
        let Some(cs) = crate::settlements::contract_side(
            ctx,
            accounts,
            other.account(line),
            &other.subs(line),
        )?
        else {
            continue;
        };
        if crate::accounting::vat::payment::payment_direction(
            ctx,
            &doc.org,
            doc.date,
            cs.side,
            crate::typed::Ref::new(cs.counterparty),
            crate::typed::Ref::new(cs.contract),
        )?
        .is_none()
        {
            continue;
        }
        // A row without an amount moves no money.
        let Some(amount) = line.amount else {
            continue;
        };
        out.push(
            Notice::new(
                EngineRecordNotice::ManualPaymentWithoutVatEvent,
                format!(
                    "Рядок {}: оплата {} за договором «{}» ручною операцією не записує першої події ПДВ (п. 187.1 «а», п. 198.2 ПКУ): податкова накладна на аванс, контроль ПДВ і перша подія договору цієї оплати не побачать. Оформіть оплату документом розділу «Банк і каса» (надходження чи списання) або складіть податкову накладну самі",
                    i + 1,
                    kernel::format_amount_ua(amount),
                    ctx.repr(&cs.contract.to_string())?,
                ),
            )
            .at(format!("{}[{i}].amount", ENTRIES.name())),
        );
    }
    Ok(out)
}

/// Structural invariants of «Ручна операція» (the pipeline runs them on posting with the generic
/// checks): the comment; the rows (a non-zero amount or quantity, both sides or a single side of an
/// off-balance account, leaf accounts, not 00); the batches and the register sides; then the
/// entries themselves (`gl::check_entry`).
impl DocInvariants for ManualOperation {
    type Reading = DocDraft<ManualOperation>;

    fn check_reads(
        draft: &Self::Reading,
        r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        // An error of a reading stops the checks with its messages alone: the messages found before
        // it are dropped, as they were.
        let mut own = Vec::new();
        check_rows(r, &draft.doc, &mut own)?;
        errors.extend(own);
        Ok(())
    }
}

/// The checks of [`ManualOperation`]'s invariants, into `errors` (empty at the start).
fn check_rows(ctx: &dyn PostingReads, doc: &Document, errors: &mut Vec<FieldError>) -> Result<()> {
    let ty = ManualOperationType;
    // A malformed value of a row stops the checks with its error alone, as the getters did (`?`):
    // read before the first message.
    let drafts = doc
        .table_draft_in(ENTRIES, &crate::typed::Currencies::of(ctx))
        .strict()?;
    if doc.comment.trim().is_empty() {
        errors.push(FieldError::new(
            "comment",
            "Для ручної операції обов'язковий коментар",
        ));
    }
    if drafts.is_empty() {
        errors.push(FieldError::new(
            ENTRIES.name(),
            "Додайте хоча б одну проводку",
        ));
    }
    let lines = lines(doc, drafts);
    let chart = ctx.chart()?;
    let at = |i: usize, field: &str| path(ENTRIES.name(), i, field);
    let msg = |i: usize, text: &str| row_msg(ENTRIES.label(), i, text);
    for (i, (_, line)) in lines.iter().enumerate() {
        // saturate: a blank row amount or quantity counts as zero: a row with neither is rejected
        // here
        if line.amount.unwrap_or(Amount::ZERO).is_zero() && line.qty.unwrap_or(Qty::ZERO).is_zero()
        {
            errors.push(FieldError::new(
                at(i, EntryLine::F.amount.name()),
                msg(i, "сума не може бути нульовою"),
            ));
        }
        // A single-sided entry is possible only on an off-balance account (Інструкція до
        // Плану рахунків, наказ № 291: клас 0 — проста система запису).
        let off_balance = |code: &str| chart.get(code).is_some_and(|a| a.off_balance);
        for side in EntrySide::BOTH {
            let (code, other) = (side.account(line), side.other().account(line));
            if !code.is_empty() {
                continue;
            }
            let label = side.label();
            let text = if other.is_empty() {
                format!("не заповнено поле «{label}»")
            } else if off_balance(other) {
                continue;
            } else {
                format!(
                    "не заповнено поле «{label}» (запис одним боком можливий лише на позабалансовому рахунку класу 0)"
                )
            };
            errors.push(FieldError::new(at(i, side.field()), msg(i, &text)));
        }
        for side in EntrySide::BOTH {
            let code = side.account(line);
            if code == OPENING_ACCOUNT {
                errors.push(FieldError::new(
                    at(i, side.field()),
                    msg(i, "рахунок 00 використовується лише для введення залишків"),
                ));
            } else if chart.get(code).is_some() && !chart.is_leaf(code) {
                errors.push(FieldError::new(
                    at(i, side.field()),
                    msg(
                        i,
                        &format!("рахунок {code} має субрахунки, вкажіть субрахунок"),
                    ),
                ));
            }
        }
    }
    // The kind of a row: the internal turnover of 23 / 24, the correction of the prior years.
    for (i, (_, line)) in lines.iter().enumerate() {
        for (field, text) in kind_problems(&chart, line) {
            errors.push(FieldError::new(at(i, field), msg(i, &text)));
        }
    }
    let accounts = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
    for (i, (row, line)) in lines.iter().enumerate() {
        if let Some(text) = batch_problem(ctx, doc, &accounts, row, line)? {
            errors.push(FieldError::new(
                at(i, EntryLine::F.batch.name()),
                msg(i, &text),
            ));
        }
    }
    // An amount without quantity and without a batch on a key that has no stock.
    let moment = crate::accounting::stock::stock_moment(doc);
    let stock_f = crate::accounting::stock::register::StockRecord::F;
    for (i, (row, line)) in lines.iter().enumerate() {
        if line.batch.is_some() || !line.amount.is_some_and(|a| a.is_positive()) {
            continue;
        }
        let Some((warehouse, item)) = stock_amount_only(ctx, &accounts, row, line, doc.id)? else {
            continue;
        };
        let on_hand = ctx
            .balance_total(
                crate::accounting::stock::STOCK,
                &doc.org,
                MomentBound::Before(moment),
                &DimFilter::new()
                    .eq(stock_f.warehouse.name(), warehouse)
                    .eq(stock_f.item.name(), item),
            )?
            .qty(stock_f.qty.name())?;
        if !on_hand.is_positive() {
            errors.push(FieldError::new(
                at(i, EntryLine::F.amount.name()),
                msg(i, EMPTY_STOCK),
            ));
        }
    }
    errors.extend(
        ty.register_problems(ctx, doc, &accounts)?
            .into_iter()
            .filter_map(RowProblem::into_refusal),
    );
    // The entries are built of rows without errors only; the first wrong one is reported.
    if !errors.is_empty() {
        return Ok(());
    }
    for (i, e) in ty.entries(ctx, &lines, &chart)?.iter().enumerate() {
        if let Err(text) = crate::gl::check_entry(&chart, e) {
            errors.push(FieldError::new(at(i, EntrySide::Dr.field()), msg(i, &text)));
            return Ok(());
        }
    }
    // The program books the VAT of an advance moved between contracts itself (`advance`); a row Дт
    // 643 Кт 643 between the same contracts entered next to it would double that VAT.
    let accounts = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
    let moves = advance::moves(ctx, &doc.org, doc.date, &accounts, &lines)?;
    let liabilities = crate::accounting::vat::liability::ADVANCE_VAT;
    for (i, (_, line)) in lines.iter().enumerate() {
        if EntrySide::Dr.account(line) != liabilities || EntrySide::Cr.account(line) != liabilities
        {
            continue;
        }
        let party = |side: EntrySide| -> Result<(Option<Id>, Option<Id>)> {
            let subs = side.subs(line);
            let id = |v: Option<&str>| v.map(Id::parse).transpose();
            Ok((id(subs[0].as_deref())?, id(subs[1].as_deref())?))
        };
        let (dr, cr) = (party(EntrySide::Dr)?, party(EntrySide::Cr)?);
        let doubled = moves.iter().any(|m| {
            let (a, b) = (
                (Some(m.from.counterparty), Some(m.from.contract)),
                (Some(m.to.counterparty), Some(m.to.contract)),
            );
            (dr, cr) == (b, a) || (dr, cr) == (a, b)
        });
        if doubled {
            errors.push(FieldError::new(
                at(i, EntryLine::F.amount.name()),
                msg(
                    i,
                    "ПДВ авансу, перенесеного між договорами, програма відображає сама (розрахунок коригування за одним договором і нова оплата за іншим чи перенесення на іншого покупця) — приберіть рядок Дт 643 Кт 643, інакше ПДВ подвоїться",
                ),
            ));
        }
    }
    Ok(())
}

/// The currency of a side's money holder on a currency money account (30, 31: the cash desk or the
/// bank account in its first subconto); `None` if there is no holder or the currency is the
/// hryvnia.
fn money_holder_currency(
    ctx: &dyn PostingReads,
    chart: &Chart,
    account: &str,
    subs: &[Option<String>; 3],
) -> Result<Option<String>> {
    if ![acc::CASH.code(), acc::BANK_ACCOUNTS.code()]
        .iter()
        .any(|m| chart.is_under(account, m))
    {
        return Ok(None);
    }
    let what = "аналітика «Каса / банківський рахунок» проводки";
    let Some(holder) = crate::stored_id(subs[0].as_deref(), what)? else {
        return Ok(None);
    };
    let (code, _) = crate::accounting::fx::holder_currency(ctx, &holder)?;
    Ok((code != crate::accounting::fx::UAH).then_some(code))
}
