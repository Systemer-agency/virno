//! «Операція відповідального зберігання» (`template.operation`): the organization, as the custodian
//! (зберігач), accepts an owner's (поклажодавець) values for safekeeping or gives them back (ЦКУ
//! ст. 936, 949). The organization does not own the values, so it keeps them off the balance sheet
//! on the sub-account 023 at the prices of the act, using the simple system, that is, a one-sided
//! entry (Інструкція № 291, рах. 02):
//!
//! * «Прийняття на зберігання»: Дт 023 (item, owner) quantity, amount;
//! * «Повернення поклажодавцю»: Кт 023 (item, owner) quantity, amount;
//!
//! The same line also moves the register `template.balance` (+ / −), so the register equals the
//! sub-account (the rules of its mirror). A small document keeps its hooks in one `mod.rs`; a big
//! one splits them into `model.rs`, `validate.rs`, `posting.rs` (`mod-production`).
//!
//! **The document is a structure**: the header [`OperationHeader`], the rows [`GoodsLine`] of the
//! table [`OperationTables`] and the totals [`OperationTotals`] provide the form's metadata
//! (`header_of`, `tables_of`, `totals_of`) and the typed reading and writing, so no field is named
//! by a string. The hooks read the document through these structures: the form and the
//! recalculation as a draft (`read_draft`: a blank field is `None`), the posting strictly (`read`:
//! the required fields are filled, and all errors are reported together). A field without `Option`
//! is required; a reference is a `Ref<T>` to a type of the module or of the core
//! (`Ref<TemplateItem>`, `Ref<Counterparty>`, `Ref<Item>`), so a reference of the wrong kind does
//! not compile.
//!
//! **The document is an aggregate** (`engine::typed::aggregate`): its invariants (what the metadata
//! cannot express) are a single `impl DocInvariants` on the structure, not a `validate(&Row)`; a
//! document «на підставі» is one typed factory per base document type, `impl FromBasis<B>`. All of
//! them are attached to the handle the verb returns in [`register`].
//!
//! **A document of another module, through its capability**: while goods returned to a supplier
//! wait for the supplier to take them, the buyer keeps them safe (ЦКУ ст. 690 ч. 1 «Зберігання
//! товару, не прийнятого покупцем»: a buyer who refused to accept the goods keeps them safe and
//! notifies the seller immediately). The template does not know the trade document: it knows
//! `Cap::SupplyReturn(Supplier)` and reads the document through the core view `DealView`, with the
//! marker `SupplyReturnSupplierDeal`. `build` checks that every type with the capability has the
//! fields of the view, so an acceptance «на підставі» any such type can read its supplier.

/// Print forms of the document.
pub mod print {
    pub mod template_custody_act;
}

use engine::caps::refs::SupplyReturnSupplierDeal;
use engine::core_catalogs::{ItemData, STOCK_ITEM_KINDS};
use engine::document::{BasedOnCheck, Phase};
use engine::kinds::{Counterparty, Item};
use engine::meta::ChoiceParam;
use engine::meta::base_date::BaseDate;
use engine::meta::base_side::BaseSide;
use engine::notice::Notice;
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{
    ByCap, CapSource, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet,
    FromBasis, Kind, Ref, Remainder, Taken, TypedRow,
};

use crate::domain::{Operation, line_amount};
use crate::model::accounts::CUSTODY;
use crate::model::catalogs::TemplateItem;
use crate::model::policy::TemplatePolicy;
use crate::registers::{TEMPLATE_BALANCE, TemplatePlaceRecord, movement};
use crate::rules::notices::TemplateNotice;

engine::document_kind!(
    /// «Операція відповідального зберігання»: the marker of the document type
    /// (`Ref<TemplateOperation>`, `TemplateOperation::CODE`) and the type itself
    /// (`impl DocumentType`).
    pub TemplateOperation = "template.operation"
);
engine::typed_document!(
    TemplateOperation => header = OperationHeader, tables = OperationTables,
    totals = OperationTotals
);

/// Code of the document type.
pub const TEMPLATE_OPERATION: &str = TemplateOperation::CODE;

/// The label of the values table, used in the error messages about its rows.
pub const GOODS_LABEL: &str = "Цінності";

/// The header of the act. It has no semantic groups (`facet`): its four fields are the operation
/// itself. A type with 8+ visible header fields puts the rest into groups with
/// `#[field(facet = "Підстава")]` (the checklist test
/// `every_form_of_the_module_follows_the_layout_rules`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct OperationHeader {
    /// What the act does: accepts the values or gives them back (a `FieldEnum`).
    #[field(label = "Операція", default_value(json!(Operation::Receipt.code())))]
    pub kind: Operation,
    /// The owner of the values, the deal party of the act, in the field `counterparty`. Its role is
    /// data (`party(role = …)`; `settles` marks the party to the safekeeping contract), and
    /// `doc.list {counterparty}` finds the act by it.
    #[field(label = "Поклажодавець", party(role = crate::model::roles::BAILOR, settles))]
    pub counterparty: Ref<Counterparty>,
    /// Required if the organization's accounting policy says so (`validate`).
    #[field(
        label = "Місце зберігання",
        hint = "Обов'язкове, якщо цього вимагає облікова політика"
    )]
    pub place: Option<Ref<TemplateItem>>,
    /// ЦКУ ст. 938: the term of the contract; the rule `template.custody_returned_by_term`.
    #[field(
        label = "Строк зберігання до",
        hint = "Для прийняття на зберігання за договором зі строком: до цієї дати цінності повертають поклажодавцю"
    )]
    pub term: Option<Date>,
}

/// A row of «Цінності».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct GoodsLine {
    /// The values of an owner are stock items, never services: the choice by the kind of the
    /// item card of the core (its typed field `ItemData::F.kind`).
    #[field(
        label = "Цінність",
        choice(ChoiceParam::values(ItemData::F.kind.name(), STOCK_ITEM_KINDS))
    )]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(label = "Ціна за актом")]
    pub price: Price,
    /// Computed by `fill`: quantity × price ([`line_amount`]).
    #[field(label = "Сума", read_only, skip_on_tab)]
    pub amount: Option<Amount>,
}

/// The table parts of the act.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct OperationTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<GoodsLine>,
}

/// The act's totals, shown under the form.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct OperationTotals {
    #[field(label = "Сума за актом")]
    pub total: Option<Amount>,
}

/// The name of the values table, used in error paths (`goods[0].qty`).
pub const GOODS: &str = OperationTables::F.goods.name();

/// Registers the document type and everything bound to it on one handle. The verb returns a
/// `DocDecl`; `.typed::<K>()` registers the typed body of the marker (the rule «тіло відповідає
/// структурі» reads every stored act with [`OperationHeader`] and the rows; a marker with a
/// different code is D02); the typed handle then takes everything that needs the marker: the print
/// form of this type only, the invariants and the «на підставі» factories (each
/// `where K: FromBasis<B>`, so registering a base type without its factory does not compile).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(TemplateOperation)
        .typed::<TemplateOperation>()
        .print(print::template_custody_act::TemplateCustodyAct)
        .invariants()
        .based_on::<TemplateOperation>()
        // The capability reads the documents of another module, with the view of the core.
        .based_on::<ByCap<SupplyReturnSupplierDeal>>();
}

/// The invariants of the act, reporting all errors together (1001). The core has already checked
/// the formats and the required fields from the metadata. The act is read as a draft (a blank field
/// is `None`), so these errors arrive together with the generic ones; a malformed value is reported
/// on its field. The invariants read through `&dyn PostingReads` and cannot write: the policy is
/// read as of the act's date, and `r.own_tables()` would reject a statement that writes.
impl DocInvariants for TemplateOperation {
    type Reading = DocDraft<TemplateOperation>;

    fn check_reads(
        doc: &Self::Reading,
        r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (h, lines) = (&doc.header, &doc.tables.goods);
        let (hf, goods, line) = (OperationHeader::F, OperationTables::F.goods, GoodsLine::F);
        if lines.is_empty() {
            errors.push(FieldError::new(
                goods.name(),
                "Додайте хоча б одну цінність, яку приймаєте на зберігання або повертаєте",
            ));
        }
        for (i, l) in lines.iter().enumerate() {
            // A blank quantity counts as not positive; a blank price as not negative.
            if !l.qty.is_some_and(|q| q.is_positive()) {
                errors.push(goods.row_error(i, line.qty, "кількість має бути більшою за нуль"));
            }
            if l.price.is_some_and(|p| p.is_negative()) {
                errors.push(goods.row_error(i, line.price, "ціна не може бути від'ємною"));
            }
        }
        if let Some(term) = h.term {
            match h.kind {
                Some(Operation::Receipt) if term < doc.doc.date => errors.push(
                    hf.term
                        .error("Строк зберігання не може закінчуватися раніше за дату акта"),
                ),
                Some(Operation::Receipt) => {}
                Some(Operation::Return) | None => errors.push(
                    hf.term
                        .error("Строк зберігання вказують лише в акті прийняття на зберігання"),
                ),
            }
        }
        if h.place.is_none() && TemplatePolicy::of(r, &doc.doc.org, doc.doc.date)?.require_place {
            errors.push(hf.place.error(
                "Вкажіть місце зберігання: його вимагає облікова політика організації («Вимагати місце зберігання в операціях»)",
            ));
        }
        Ok(())
    }
}

/// «Прийняття на зберігання» на підставі повернення постачальнику (any type with
/// `Cap::SupplyReturn(Supplier)`): the supplier becomes the owner (поклажодавець) of the goods the
/// organization keeps for them. The view provides the deal party and the contract but not the rows
/// of the return, so the storekeeper enters the values actually kept and their prices for the act.
/// A factory reads through `&dyn InteractiveReads`.
impl FromBasis<ByCap<SupplyReturnSupplierDeal>> for TemplateOperation {
    fn from_basis(
        basis: &CapSource<engine::cash::DealView>,
        taken: &Taken,
        _r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = OperationHeader::F;
        doc.header.write(f.kind, Operation::Receipt);
        if let Some(supplier) = basis.view.counterparty {
            doc.header.write(f.counterparty, supplier);
        }
        Ok(taken.whole())
    }
}

/// «Повернення поклажодавцю» на підставі «Прийняття на зберігання» (ЦКУ ст. 949 ч. 1, 953: the
/// custodian returns the same things): takes the owner and the place from the acceptance, and its
/// values at the prices of the act; the accountant keeps only the rows being returned now. The base
/// document must be a posted acceptance ([`DocumentType::based_on_check`]); the return has the same
/// owner and is not dated before it (the metadata declarations `base_side`, `base_date`).
impl FromBasis<TemplateOperation> for TemplateOperation {
    fn from_basis(
        basis: &DocDraft<TemplateOperation>,
        taken: &Taken,
        _r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = OperationHeader::F;
        doc.header.write(f.kind, Operation::Return);
        if let Some(owner) = basis.header.counterparty {
            doc.header.write(f.counterparty, owner);
        }
        if let Some(place) = basis.header.place {
            doc.header.write(f.place, place);
        }
        let rows: Vec<GoodsLine> = basis
            .tables
            .goods
            .iter()
            .filter_map(|l| {
                Some(GoodsLine {
                    item: l.item?,
                    qty: l.qty?,
                    price: l.price?,
                    amount: l.amount,
                })
            })
            .collect();
        doc.set_table(OperationTables::F.goods, &rows);
        Ok(taken.whole())
    }
}

impl DocumentType for TemplateOperation {
    fn meta(&self) -> DocumentTypeMeta {
        // `of`: the module whose verb registers the type owns it; `sections.rs` sets its place in
        // the menu
        DocumentTypeMeta::of(
            TEMPLATE_OPERATION,
            "Операція відповідального зберігання",
            "Операції відповідального зберігання",
        )
        // A prefix no document of the open build has: an edition with the template assembles
        // (`server/tests/composition.rs`; «ВЗ-» is «Введення залишків»).
        .number_prefix("ВДЗ-")
        // The registers the document moves: its own `template.balance` and the rows by place that
        // the calculator writes on the act. Without this list the accounting scenario runner and
        // the client do not know about them (`related`).
        .moves(&[TEMPLATE_BALANCE, TemplatePlaceRecord::CODE])
        .header_of::<OperationHeader>()
        .tables_of::<OperationTables>()
        .totals_of::<OperationTotals>()
        // A return «на підставі» an acceptance (`impl FromBasis`): to the owner of the base
        // document, not dated before it.
        .based_on_type::<TemplateOperation>()
        // And the acceptance of goods returned to a supplier (see the module documentation).
        .based_on_capability(Cap::SupplyReturn(Side::Supplier))
        .base_side(BaseSide::header(OperationHeader::F.counterparty).fixed())
        .base_date(BaseDate::consumes("повертають цінності, прийняті за актом"))
    }

    /// An act of this module can be a base document only if it is a posted acceptance, because a
    /// return gives back what was accepted. A return to a supplier (the capability) can be a base
    /// document once posted: by then the goods have left the organization's balance sheet.
    fn based_on_check(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        if src.doc_type != TemplateOperation::CODE {
            return Ok(BasedOnCheck {
                needs_post: true,
                ..BasedOnCheck::available()
            });
        }
        Ok(
            match OperationHeader::read_draft(&src.header).strict()?.kind {
                Some(Operation::Receipt) => BasedOnCheck {
                    needs_post: true,
                    ..BasedOnCheck::available()
                },
                Some(Operation::Return) | None => BasedOnCheck::unavailable(
                    "Повернення вводять на підставі акта прийняття на зберігання",
                ),
            },
        )
    }

    /// The storage term ends on a day off: it then ends on the first working day after it (ЦКУ
    /// ст. 254 ч. 5), so the accountant is told by which day the owner takes the values back. A
    /// warning ([`Phase::Edit`]), not an error, because the term comes from the contract. The
    /// posting rules are the invariants of the structure (`impl DocInvariants` above), and nothing
    /// freezes a posted act ([`Phase::Withdraw`]). The check reads through `&dyn PostingReads`, as
    /// posting does (the calendar comes from the port `WorkCalendar`).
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
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = OperationHeader::read_draft(&doc.header).value;
        let (Some(Operation::Receipt), Some(term)) = (h.kind, h.term) else {
            return Ok(());
        };
        let end = first_working_day(r, term)?;
        if end != term {
            out.notice(Notice::on(
                TemplateNotice::TermOnDayOff,
                OperationHeader::F.term.error(format!(
                    "Строк зберігання {} припадає на неробочий день: днем його закінчення буде перший за ним робочий день — {} (ЦКУ ст. 254 ч. 5)",
                    kernel::format_date_ua(term),
                    kernel::format_date_ua(end)
                )),
            ));
        }
        Ok(())
    }

    /// Computes the amount of every row and the total of a draft: a blank quantity or price counts
    /// as zero, as the form shows it; a malformed one is reported on its field.
    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let table = OperationTables::F.goods;
        let lines = doc.table_draft(table).strict()?;
        let line = GoodsLine::F;
        let mut total = Amount::ZERO;
        for (row, l) in doc.rows_mut(table.name()).iter_mut().zip(&lines) {
            // saturate: a draft's blank quantity or price is zero, as the form shows it — the row
            // has no amount until both are entered (the posting reads them strictly)
            let amount = line_amount(l.qty.unwrap_or(Qty::ZERO), l.price.unwrap_or(Price::ZERO));
            row.write_explicit(line.amount, amount);
            total += amount;
        }
        doc.totals = Row::new();
        doc.totals.write_explicit(OperationTotals::F.total, total);
        Ok(())
    }

    /// One one-sided entry on 023 and one register movement per line, at the amount in the act. It
    /// is a pure function of the document (it reads and writes nothing). The document is read
    /// strictly, since the required fields are filled after `validate`.
    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = OperationHeader::read(&doc.header)?;
        let lines = doc.table(OperationTables::F.goods)?;
        let mut set = MovementSet::new();
        let content = format!("{} за актом {}", h.kind.label(), doc.number);
        for l in &lines {
            let amount = line_amount(l.qty, l.price);
            // The side of 023 with its analytics by type: the item and the owner in the order of
            // the chart (a value of another kind does not compile).
            let side = CUSTODY.with((Some(l.item), Some(h.counterparty)));
            let mut entry = match h.kind {
                Operation::Receipt => GlEntry::debit_only(side.code(), amount).dr_qty(l.qty),
                Operation::Return => GlEntry::credit_only(side.code(), amount).cr_qty(l.qty),
            };
            match h.kind {
                Operation::Receipt => entry.dr_sub = side.subs().clone(),
                Operation::Return => entry.cr_sub = side.subs().clone(),
            }
            set.entry(entry.content(content.clone()));
            set.movement(movement(
                h.kind.sign(),
                h.counterparty,
                l.item,
                l.qty,
                amount,
            ));
        }
        Ok(set)
    }
}

/// At most so many days off in a row; a calendar with more has no working day to find.
const MAX_DAYS_OFF: usize = 31;

/// The first working day on or after `day`. The extension point `WorkCalendar` is `Optional` (the
/// manifest `uses` it): if a module contributes the application's work calendar, that one is used;
/// otherwise the core's calendar of norms is (`engine::calendar::NormCalendar`: holidays per ст. 73
/// КЗпП, not applied under martial law).
fn first_working_day(ctx: &dyn engine::BoundedReads, mut day: Date) -> Result<Date> {
    let calendar = ctx.port::<dyn engine::WorkCalendar>();
    let core = engine::calendar::NormCalendar::load(ctx)?;
    for _ in 0..MAX_DAYS_OFF {
        let working = match calendar {
            Some(calendar) => calendar.is_working_day(ctx, day)?,
            None => core.is_working_day(day),
        };
        if working {
            return Ok(day);
        }
        day = kernel::dates::next_day(day);
    }
    Err(Error::internal(format!(
        "календар робочих днів не має робочого дня протягом {MAX_DAYS_OFF} днів після {}",
        kernel::format_date_ua(day)
    )))
}
