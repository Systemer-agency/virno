//! Metadata of `vat.tax_invoice`: fields, the table of goods, the choice conditions of the
//! counterparty and the contract.

use engine::core_catalogs::{
    CUSTOMER_SIDE, ContractData, CounterpartyData, CounterpartyKind, PURCHASE_CONTRACTS,
};
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::FieldSet;

use super::model::TaxInvoiceHeader;
use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::rows::{self, InvoiceRow, InvoiceTables, InvoiceTotals};
use crate::model::codes::{Consolidated, FirstEvent};
use crate::model::reasons::ReasonType;
use crate::model::sources::{FIRST_EVENT, REVERSE_CHARGE};

pub const FIRST_EVENT_BASIS: &[(&str, &str)] = FirstEvent::OPTIONS;

/// «Зведена податкова накладна» (Порядок № 1307, п. 10, п. 11): the code of the consolidated
/// invoice (unverified: check the full list of codes).
pub const CONSOLIDATED_KINDS: &[(&str, &str)] = Consolidated::OPTIONS;

/// The `reasonType` codes other than 14, plus the blank value (a buyer that is a VAT payer): the
/// tax invoices the seller issues under a sale contract.
fn seller_reason_codes() -> Vec<&'static str> {
    std::iter::once("")
        .chain(
            ReasonType::OPTIONS
                .iter()
                .map(|(c, _)| *c)
                .filter(|c| *c != ReasonType::NonresidentServices.code()),
        )
        .collect()
}

/// `tax_invoice.counterparty`: for type 14 only a nonresident (п. 208.2 ПКУ); filled from the
/// contract while blank.
pub(super) fn counterparty_choices(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values(
            CounterpartyData::F.kind.name(),
            &[CounterpartyKind::Nonresident.code()],
        )
        .when(Condition::field_in(H.reason_type, &[ReasonType::NonresidentServices.code()]))
        .message("ПН типу 14 складає отримувач послуг від нерезидента (п. 208.2 ПКУ): вкажіть контрагента-нерезидента"),
    )
}

/// `tax_invoice.contract`: a contract of the counterparty (ЦКУ ст. 626 — договір між сторонами); by
/// default a sale contract, for type 14 the purchase contract with the nonresident. This kind
/// filter is soft: «Показати всі» lifts it. Filled in when the counterparty has exactly one
/// contract.
pub(super) fn contract_choices(f: FieldMeta) -> FieldMeta {
    let c = ContractData::F;
    f.choice(
        ChoiceParam::field(c.counterparty.name(), H.counterparty)
            .message("Договір «{value}» укладено з іншим контрагентом"),
    )
    .choice(
        ChoiceParam::values(c.kind.name(), PURCHASE_CONTRACTS)
            .soft()
            .when(Condition::field_in(H.reason_type, &[ReasonType::NonresidentServices.code()]))
            .message("Для ПН типу 14 оберіть договір з постачальником-нерезидентом (вид «З постачальником» або «Інший»)"),
    )
    .choice(
        ChoiceParam::values(c.kind.name(), CUSTOMER_SIDE)
            .soft()
            .when(Condition::field_in(H.reason_type, &seller_reason_codes()))
            .message("ПН видається покупцю за договором продажу: договір «{value}» має вид «{actual}», потрібно «З покупцем», «Інший» або договір з комісіонером"),
    )
    .auto_fill()
}

const H: <TaxInvoiceHeader as FieldSet>::Ids = TaxInvoiceHeader::F;
const R: <InvoiceRow as FieldSet>::Ids = InvoiceRow::F;
const T: <InvoiceTotals as FieldSet>::Ids = InvoiceTotals::F;

pub(super) fn meta() -> DocumentTypeMeta {
    DocumentTypeMeta::of(
        TAX_INVOICE,
        "Податкова накладна",
        "Податкові накладні")
.total_labels(&crate::invoices::documents::rows::InvoiceTotals::LABELS)
    // `vat_events`: the compensating liabilities of a tax invoice of type 14 (п. 198.5 «а»,
    // ст. 199 ПКУ, [`crate::invoices::queries::compensating`])
    .moves(&["vat.invoices", "vat_events"])
    // The tax invoice describes the first event of its base, so its events follow the deal of the
    // base.
    .capability(engine::Cap::Basis(engine::caps::BasisDeal::Sets))
    // One tax invoice on one first event (п. 201.1 ПКУ): the sums change by a calculation of
    // adjustment to it, a second one doubles the liability.
    .one_per_base(
        "Друга податкова накладна на ту саму подію подвоїть податкові зобов'язання (п. 201.1 ПКУ). \
         Щоб змінити суми, складіть розрахунок коригування до наявної.",
    )
    .number_prefix("ПН-")
    // The numbering of the tax invoices (`engine.document_numbering_continuous`, п. 6 Порядку
    // № 1307).
    .capability(engine::caps::Cap::ContinuousNumbering)
    // This is the tax invoice the organization draws up: notices of other modules that ask to draw
    // one up point to it (`Fix::document_with`).
    .capability(engine::caps::Cap::TaxInvoice(engine::settlements::Side::Customer))
    .hryvnia_only()
    // The sales and customer payments, then the purchases and payments of type 14.
    .based_on_capability(FIRST_EVENT)
    .based_on_capability(REVERSE_CHARGE)
    // A tax invoice is drawn up on the date of the first event that its base raises (п. 187.1,
    // 201.1, 201.10 ПКУ): before that date there is no tax liability.
    .base_date(
        BaseDate::consumes("податкову накладну складають на дату першої події, яку створює документ-підстава (п. 187.1, 201.10 ПКУ)")
            .message("Податкову накладну введено на підставі «{base}», а її дата {date} — раніша: {reason}, до {baseDate} податкового зобов'язання за ним немає. Поставте дату не ранішу за {baseDate}"),
    )
    // A tax invoice «на підставі» a document of the first event describes that very supply
    // (п. 201.7 ПКУ: «на кожне повне або часткове постачання»). So the buyer (п. 201.1 «г», «д»)
    // and the contract come from the base and are read-only while the base is set; a tax invoice of
    // another buyer is entered on the basis of that buyer's own operation.
    .base_side(
        BaseSide::header(H.counterparty)
            .fixed()
            .message("Податкову накладну складено на підставі «{base}», де покупець — «{expected}»: вона описує постачання саме йому, а не «{value}»"),
    )
    .base_side(BaseSide::header(H.contract).fixed())
    .header_of::<TaxInvoiceHeader>()
    // Semantic groups: the recipient, the contract, the serial number and the first event are the
    // invoice itself.
    .facet(
        "Податки",
        &[
            H.reason_type.name(),
            H.consolidated.name(),
            H.credit_usage.name(),
        ],
    )
    .facet(
        "Підстава",
        &[
            H.customs_declaration_number.name(),
            H.customs_declaration_date.name(),
            H.source_document.name(),
        ],
    )
    .tables_of::<InvoiceTables>()
    .totals_of::<InvoiceTotals>()
    // The totals are the sums of the rows (`rows::recalc_document_rows`;
    // `engine.document_lines_equal_totals`).
    .lines_total(T.amount.name(), rows::ROWS, R.amount.name())
    .lines_total(T.vat.name(), rows::ROWS, R.vat.name())
    .lines_total(T.total.name(), rows::ROWS, R.total.name())
}
