//! «Накладна-вимога на відпуск матеріалів» (`production.material_issue`).
//!
//! Materials, low-value items, semis and products go from a warehouse to a division at cost
//! (FIFO or average by the policy, НП(С)БО 9 п. 16): Дт 23 [article, division, product]
//! (direct costs; without a product they are allocated by step A of the closing) or Дт 91
//! [article, division] (overhead) or Дт 24 [division, product] (correction of a fixable
//! defect) — Кт the stock account of the item (201…209, 22, 25, 26; Інструкція № 291). Low-value
//! items are written off in full when put into use (Інструкція № 291, рахунок 22).
//!
//! An overuse beyond the specification is not in itself a cost above the norms: it stays in the
//! production cost of the product. Only a row the accountant marks «понад норму» with a reason
//! goes to the cost of sales at the closing (Дт 901 / 903 Кт 23; НП(С)БО 16 п. 11).

mod fill;

/// Print forms of the document.
pub mod print {
    pub mod material_requisition;
}

pub(crate) use fill::fill_by_spec;

use engine::analytics::CostAddress;
use engine::document::Phase;
use engine::kinds::{Division, Employee, ExpenseItem, Item, Warehouse};
use engine::links::Executes;
use engine::notice::Notice;
use engine::prelude::*;
use engine::stock::MovesStock;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldEnum, FieldSet, FromBasis, Kind,
    Link, Ref, Remainder, Taken, TypedRow,
};

use super::common::{
    Issue, MaterialKeys, MaterialLine, check_division, check_materials, check_product,
    default_expense_item, estimate_issues, issue_requests, item, order_choices, path, row_msg,
};
use super::production_order::{ProductionOrder, ProductionOrderHeader};
use crate::model::SECTION;
use crate::model::fields;
use crate::registers::IssueRecord;
use crate::rules::notices::ProductionNotice;
use engine::acc;

engine::document_kind!(
    /// «Накладна-вимога на відпуск матеріалів».
    pub MaterialIssue = "production.material_issue"
);
engine::typed_document!(
    MaterialIssue => header = MaterialIssueHeader, tables = MaterialIssueTables,
    totals = MaterialIssueTotals
);

/// Code of the document type.
pub const MATERIAL_ISSUE: &str = MaterialIssue::CODE;

/// The account a requisition debits.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueAccount {
    /// Direct costs of a product (or of the division, allocated by the closing).
    #[value(code = acc::PRODUCTION.code(), label = "23 Виробництво")]
    Production,
    /// Overhead of the division.
    #[value(code = acc::OVERHEADS.code(), label = "91 Загальновиробничі витрати")]
    Overhead,
    /// The correction of a fixable defect of a product.
    #[value(code = acc::PRODUCTION_DEFECTS.code(), label = "24 Брак у виробництві (виправлення браку)")]
    Defects,
}

impl IssueAccount {
    pub fn account(self) -> engine::typed::Account {
        match self {
            IssueAccount::Production => acc::PRODUCTION.account(),
            IssueAccount::Overhead => acc::OVERHEADS.account(),
            IssueAccount::Defects => acc::PRODUCTION_DEFECTS.account(),
        }
    }
}

/// Accounts a requisition may debit.
pub const ISSUE_ACCOUNTS: &[(&str, &str)] = IssueAccount::OPTIONS;

/// Why the material of a row was used above the norms (the reasons an accounting expert names,
/// and one of the enterprise's own).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AboveNormReason {
    #[value(code = "DEFECT", label = "Брак")]
    Defect,
    #[value(code = "SPOILAGE", label = "Псування")]
    Spoilage,
    #[value(code = "ACCIDENT", label = "Аварія")]
    Accident,
    #[value(code = "OPERATOR_ERROR", label = "Помилка оператора")]
    OperatorError,
    #[value(code = "TECHNOLOGY_BREACH", label = "Порушення технології")]
    TechnologyBreach,
    #[value(code = "OTHER", label = "Інша причина")]
    Other,
}

impl AboveNormReason {
    /// Whether the material itself is lost (spoiled, destroyed), so that its use may fall under
    /// пп. «г» п. 198.5 ПКУ (unverified: the position of ДПС is about the final defect).
    fn material_lost(self) -> bool {
        match self {
            AboveNormReason::Defect | AboveNormReason::Spoilage | AboveNormReason::Accident => true,
            AboveNormReason::OperatorError
            | AboveNormReason::TechnologyBreach
            | AboveNormReason::Other => false,
        }
    }
}

/// The header of «Накладна-вимога».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MaterialIssueHeader {
    #[field(label = "Склад-відправник")]
    pub warehouse: Ref<Warehouse>,
    #[field(
        label = "Підрозділ-одержувач",
        derived(crate::documents::derived::DIVISION, &["date", "order"]),
        hint = "Цех, дільниця, на які списуються матеріали",
        meta = fields::division_choices
    )]
    pub division: Ref<Division>,
    /// Where the materials go: the account (23, 91, 24) and the values of the analytics that the
    /// organization keeps on it. The side takes the division and the product from the requisition's
    /// fields «Підрозділ-одержувач» and «Продукт» (rows may override the product) in preference to
    /// the address: these fields are the production of the division, the base of the norms and of
    /// the order, and the dimensions of the register of issues.
    #[field(
        label = "Рахунок витрат",
        default_value(engine::meta::address_default(IssueAccount::Production.code())),
        hint = "23 — прямі витрати, 91 — загальновиробничі, 24 — виправлення браку",
        facet = "Облік",
        meta = issue_address
    )]
    pub expense: CostAddress,
    #[field(
        label = "Продукт",
        fill_from(Self::F.order, ProductionOrderHeader::F.product.name()),
        hint = "Продукт, на який списуються матеріали (рахунки 23 і 24). Порожньо на 23 — витрати підрозділу, які розподілить закриття місяця",
        facet = "Облік",
        meta = fields::output_product
    )]
    pub product: Option<Ref<Item>>,
    #[field(
        label = "Кількість продукції для норм",
        hint = "Для команди {cmd:production.material_issue/production.materials.fill}: на яку кількість продукту потрібні матеріали",
        facet = "Облік"
    )]
    pub output_qty: Option<Qty>,
    /// Preferably the order for the product of the issue (a soft rule: materials of an order may be
    /// issued for a semi-finished product of it).
    #[field(label = "Виробниче замовлення", facet = "Підстава", meta = order_of_issue)]
    pub order: Option<Link<Executes, ProductionOrder>>,
    /// The persons of the requisition, as employee records working on the document date: who
    /// requested the materials, who allowed the issue, the storekeeper who issued them and who
    /// received them. Закон № 996-XIV ст. 9 ч. 2 requires the positions and names of the persons
    /// responsible for the operation; the four signatures follow the structure of the former
    /// standard form М-11 (наказ Мінстату № 193 lost force, наказ Держстату від 22.10.2021 № 266,
    /// п. 2; the form is free, unverified).
    #[field(label = "Затребував", facet = "Керівництво", meta = engine::people::signer)]
    pub requested_by: Option<Ref<Employee>>,
    #[field(label = "Дозволив", facet = "Керівництво", meta = engine::people::signer)]
    pub approved_by: Option<Ref<Employee>>,
    #[field(label = "Відпустив", facet = "Керівництво", meta = engine::people::signer)]
    pub issued_by: Option<Ref<Employee>>,
    #[field(label = "Одержав", facet = "Керівництво", meta = engine::people::signer)]
    pub received_by: Option<Ref<Employee>>,
}

impl MaterialIssueHeader {
    /// The account of the issue; `None` if the account is not in the list (the address choice
    /// rejects it on save).
    pub fn account(&self) -> Option<IssueAccount> {
        IssueAccount::parse(self.expense.account.code())
    }
}

/// The cost address of a requisition: the account out of [`IssueAccount`], a leaf.
fn issue_address(f: FieldMeta) -> FieldMeta {
    let accounts: Vec<&str> = IssueAccount::ALL.iter().map(|a| a.code()).collect();
    f.address_account(|a| {
        a.choice(ChoiceParam::values(engine::meta::ACCOUNT_PARAM, &accounts).message(
            "Рахунок {value} не підходить для відпуску матеріалів у виробництво: оберіть 23, 91 або 24",
        ))
    })
}

/// The order of a requisition belongs to its division and preferably to its product.
fn order_of_issue(f: FieldMeta) -> FieldMeta {
    order_choices(f, MaterialIssueHeader::F.division).choice(
        ChoiceParam::field(
            ProductionOrderHeader::F.product.name(),
            MaterialIssueHeader::F.product,
        )
        .soft()
        .message("{value} оформлено на інший продукт"),
    )
}

/// A row of «Матеріали».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MaterialIssueLine {
    #[field(label = "Матеріал", meta = fields::material_choices)]
    pub item: Ref<Item>,
    #[field(
        label = "Затребувано",
        hint = "Порожньо — дорівнює відпущеній кількості"
    )]
    pub requested_qty: Option<Qty>,
    #[field(label = "Відпущено")]
    pub qty: Qty,
    #[field(
        label = "Продукт",
        hint = "Перекриває продукт шапки",
        meta = fields::output_product
    )]
    pub product: Option<Ref<Item>>,
    #[field(label = "Стаття калькуляції", meta = fields::article_choices)]
    pub expense_item: Option<Ref<ExpenseItem>>,
    /// The mark «понад норму»: a row with a reason is not a cost of the product.
    #[field(
        label = "Понад норму: причина",
        hint = "Заповніть, лише якщо підприємство визнало витрату рядка наднормативною: закриття місяця віднесе її на собівартість реалізації (901), а не до собівартості продукту. Перевитрата проти специфікації без позначки лишається в собівартості продукту"
    )]
    pub above_norm_reason: Option<AboveNormReason>,
    #[field(
        label = "Понад норму: пояснення",
        hint = "Обставини; обов'язково для причини «Інша причина»"
    )]
    pub above_norm_note: Option<String>,
    #[field(
        label = "Сума",
        read_only,
        hint = "У проведеному документі — собівартість за проводками, у чернетці — орієнтовна; коригування випуску до фактичної собівартості — закриття місяця"
    )]
    pub amount_estimate: Option<Amount>,
}

/// The table parts of «Накладна-вимога».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct MaterialIssueTables {
    #[table(label = "Матеріали")]
    pub materials: Vec<MaterialIssueLine>,
}

/// The totals: the estimate of the materials.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct MaterialIssueTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

const F: <MaterialIssueHeader as FieldSet>::Ids = MaterialIssueHeader::F;
const L: <MaterialIssueLine as FieldSet>::Ids = MaterialIssueLine::F;

/// The keys of the materials table for the shared rules.
fn keys() -> MaterialKeys {
    MaterialKeys {
        item: L.item.erased(),
        qty: L.qty.erased(),
        expense_item: L.expense_item.erased(),
    }
}

impl From<&MaterialIssueLineDraft> for MaterialLine {
    fn from(l: &MaterialIssueLineDraft) -> Self {
        MaterialLine {
            item: l.item,
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            qty: l.qty.unwrap_or(Qty::ZERO),
            product: l.product,
            expense_item: l.expense_item,
        }
    }
}

/// «Накладна-вимога на відпуск матеріалів».
pub struct MaterialIssueType;

impl DocumentType for MaterialIssueType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            MATERIAL_ISSUE,
            "Накладна-вимога на відпуск матеріалів",
            "Накладні-вимоги",
)
.total_labels(&[engine::meta::total_labels::TOTAL]).moves(&[engine::stock::STOCK, IssueRecord::CODE, engine::vat::VAT_EVENTS])
        .number_prefix("ВН-")
        // The materials of a posted requisition cost what their entries show.
        .cost_column(
            MaterialIssueTables::F.materials.name(),
            MaterialIssueLine::F.amount_estimate.name(),
            MaterialIssueTotals::F.total.name(),
            engine::stock::COSTING,
        )
        .based_on_type::<ProductionOrder>()
        // A production order is a plan and accrues nothing that the issue would spend; the
        // warehouse issues the stock on the date of the issue.
        .base_date(BaseDate::may_precede("a production order is a plan and accrues nothing: the materials are issued from the stock of the warehouse on the date of the issue, the order is its analytics"))
        // The order only fills the field «Виробниче замовлення» (`order`), the division and the
        // product; the posting reads that field.
        .base_side_none("the production order only fills the field «Виробниче замовлення», the division and the product; the posting reads that field")
        // The production order names no deal.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
        .command(
            DocumentCommand::new(crate::usecases::FILL_BY_SPEC, "Заповнити за специфікацією")
                .hint("Рядки продукту шапки = норма специфікації × кількість продукції / кількість, на яку задано норми; рядки інших продуктів лишаються — змініть продукт і кількість і заповніть ще раз, щоб одна вимога була на кілька виробів")
                .needs(&[F.product.name(), F.output_qty.name()]),
        )
        // Semantic groups: the warehouse and the division of the issue have no group (the generic
        // print form follows the order of the fields, so they keep it)
        .header_of::<MaterialIssueHeader>()
        .tables_of::<MaterialIssueTables>()
    }

    // The division is a derived field (`documents::derived::DIVISION`): of the order «на підставі»
    // which (`FromBasis<ProductionOrder>` below) the issue is made, else the default.

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // The issue account defaults to 23 (`default_value`, a default of the metadata).
        let h = MaterialIssueHeader::read_draft(&doc.header).strict()?;
        let account = h
            .expense
            .as_ref()
            .and_then(|a| IssueAccount::parse(a.account.code()))
            // saturate: a blank account means production, the default of the field
            .unwrap_or(IssueAccount::Production);
        let (org, date) = (doc.org, doc.date);
        let table = MaterialIssueTables::F.materials;
        for row in doc.rows_mut(table.name()) {
            if !row.blank_at(L.expense_item) {
                continue;
            }
            let product = match account {
                IssueAccount::Overhead => None,
                IssueAccount::Production | IssueAccount::Defects => {
                    row.read(L.product)?.or(h.product)
                }
            };
            if let Some(material) = item(ctx, row.read(L.item)?)?
                && let Some(e) =
                    default_expense_item(ctx, &org, date, account.code(), &material, product)?
            {
                row.write(L.expense_item, e);
            }
        }
        let total = estimate_issues(ctx, doc, table.name(), L.amount_estimate, h.warehouse)?;
        MaterialIssueTotals {
            total: Some(total.estimate()),
        }
        .write(&mut doc.totals);
        Ok(())
    }

    /// The warning about the VAT liabilities of a material lost above the norms: the requisition
    /// does not charge them itself.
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
        let table = MaterialIssueTables::F.materials;
        // saturate(input): `check` reads the input of a form or a draft before its save — the generic check of the save names a malformed field
        for (i, row) in doc.table_draft(table).value.iter().enumerate() {
            if !row
                .above_norm_reason
                .is_some_and(AboveNormReason::material_lost)
            {
                continue;
            }
            if !ctx.is_vat_payer(&doc.org, doc.date)? {
                return Ok(());
            }
            out.notice(Notice::on(
                ProductionNotice::AboveNormMaterialVat,
                FieldError::new(
                    path(table.name(), i, L.above_norm_reason.name()),
                    row_msg(
                        table.label(),
                        i,
                        "матеріал втрачено понад норму: якщо його придбано з податковим кредитом, перевірте, чи потрібні ПЗ з ПДВ за пп. «г» п. 198.5 ПКУ від вартості придбання (п. 189.1). Накладна-вимога їх не нараховує",
                    ),
                ),
            ));
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = MaterialIssueHeader::read(&doc.header)?;
        let lines: Vec<MaterialLine> = doc
            .table(MaterialIssueTables::F.materials)?
            .into_iter()
            .map(|l| MaterialLine {
                item: Some(l.item),
                qty: l.qty,
                product: l.product,
                expense_item: l.expense_item,
            })
            .collect();
        let content = format!("Відпуск матеріалів у виробництво, {}", doc.number);
        let mut set = MovementSet::new();
        let account = h.account().ok_or_else(|| {
            Error::field(
                F.expense.name(),
                format!(
                    "Рахунок {} не підходить для відпуску матеріалів у виробництво",
                    h.expense.account.code()
                ),
            )
        })?;
        let issue = Issue {
            warehouse: h.warehouse,
            expense: engine::analytics::CostAddress::new(
                account.account(),
                h.expense.analytics.clone(),
            ),
            division: Some(h.division),
            header_product: h.product,
            order: h.order.map(|o| o.r()),
            content: &content,
        };
        issue_requests(ctx, doc, &lines, keys(), &issue, &mut set)?;
        Ok(set)
    }
}

/// The invariants of «Накладна-вимога» (`engine::typed::DocInvariants`): the division,
/// the products of production, the materials, the product the account requires or refuses.
impl DocInvariants for MaterialIssue {
    type Reading = DocDraft<MaterialIssue>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let h = &doc.header;
        let table = MaterialIssueTables::F.materials;
        let (name, label) = (table.name(), table.label());
        let rows = &doc.tables.materials;
        check_division(ctx, &doc.doc, F.division.name(), h.division, errors)?;
        let account = h
            .expense
            .as_ref()
            .and_then(|a| IssueAccount::parse(a.account.code()));
        let header_product = h.product;
        check_product(
            ctx,
            F.product.name(),
            None,
            header_product,
            fields::OUTPUT_KINDS,
            errors,
        )?;
        if rows.is_empty() {
            errors.push(FieldError::new(
                name,
                "Додайте хоча б один рядок матеріалів",
            ));
        }
        let lines: Vec<MaterialLine> = rows.iter().map(MaterialLine::from).collect();
        check_materials(ctx, &lines, name, label, keys(), header_product, errors)?;
        for (i, row) in rows.iter().enumerate() {
            let row_product = row.product;
            let at = path(name, i, L.product.name());
            check_product(
                ctx,
                &at,
                Some((label, i)),
                row_product,
                fields::OUTPUT_KINDS,
                errors,
            )?;
            let product = row_product.or(header_product);
            if account == Some(IssueAccount::Defects) && product.is_none() {
                errors.push(FieldError::new(
                    &at,
                    row_msg(
                        label,
                        i,
                        "для виправлення браку (рахунок 24) вкажіть продукт — у шапці або в рядку",
                    ),
                ));
            }
            if account == Some(IssueAccount::Overhead) && row_product.is_some() {
                errors.push(FieldError::new(
                    &at,
                    row_msg(label, i, "загальновиробничі витрати (91) не відносять на продукт: їх розподіляє закриття місяця. Приберіть продукт або оберіть рахунок 23"),
                ));
            }
            check_above_norm(row, i, (name, label), account, product.is_some(), errors);
            if row.requested_qty.is_some_and(|q| q.is_negative()) {
                errors.push(FieldError::new(
                    path(name, i, L.requested_qty.name()),
                    row_msg(label, i, "затребувана кількість не може бути від'ємною"),
                ));
            }
        }
        if account == Some(IssueAccount::Overhead) && header_product.is_some() {
            errors.push(FieldError::new(
                F.product.name(),
                "Загальновиробничі витрати (91) не відносять на продукт: їх розподіляє закриття місяця. Приберіть продукт або оберіть рахунок 23",
            ));
        }
        Ok(())
    }
}

/// The mark «понад норму» of row `i` of the table `(name, label)`: only for the direct costs of a
/// product (23), «Інша причина» explained, no explanation without a reason.
fn check_above_norm(
    row: &MaterialIssueLineDraft,
    i: usize,
    (name, label): (&str, &str),
    account: Option<IssueAccount>,
    has_product: bool,
    errors: &mut Vec<FieldError>,
) {
    let explained = row
        .above_norm_note
        .as_deref()
        .is_some_and(|t| !t.trim().is_empty());
    let mut refuse = |field: &str, text: &str| {
        errors.push(FieldError::new(
            path(name, i, field),
            row_msg(label, i, text),
        ));
    };
    let Some(reason) = row.above_norm_reason else {
        if explained {
            refuse(
                L.above_norm_reason.name(),
                "оберіть причину витрати понад норму або приберіть пояснення",
            );
        }
        return;
    };
    if account.is_some_and(|a| a != IssueAccount::Production) {
        refuse(
            L.above_norm_reason.name(),
            "позначка «понад норму» — лише для прямих витрат на рахунку 23",
        );
    } else if !has_product {
        refuse(
            L.product.name(),
            "для витрати понад норму вкажіть продукт — у шапці або в рядку",
        );
    }
    if reason == AboveNormReason::Other && !explained {
        refuse(
            L.above_norm_note.name(),
            "поясніть причину витрати понад норму",
        );
    }
}

/// «Накладна-вимога» на підставі «Виробниче замовлення»: takes the order, its division, product and
/// quantity of output (the base of «Заповнити за специфікацією»).
impl FromBasis<ProductionOrder> for MaterialIssue {
    fn from_basis(
        basis: &DocDraft<ProductionOrder>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let o = &basis.header;
        doc.header.write(F.order, Link::new(basis.doc.id));
        if let Some(d) = o.division {
            doc.header.write(F.division, d);
        }
        if let Some(p) = o.product {
            doc.header.write(F.product, p);
        }
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        doc.header.write(F.output_qty, o.qty.unwrap_or(Qty::ZERO));
        Ok(taken.whole())
    }
}

/// Registers the document type with its print forms, invariants and the filling «на підставі».
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(MaterialIssueType)
        .place(SECTION, 10)
        .print(print::material_requisition::MaterialRequisition)
        .typed::<MaterialIssue>()
        .invariants()
        .based_on::<ProductionOrder>()
        .moves_stock();
}
