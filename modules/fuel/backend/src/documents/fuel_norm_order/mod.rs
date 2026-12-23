//! «Наказ про норми витрат палива» (`fuel.norm_order`).
//!
//! Since 02.11.2023 there have been no state fuel consumption norms (Норми № 43 were cancelled by
//! наказ Мінрозвитку від 02.11.2023 № 1011): the enterprise sets its norms by its own order,
//! following the recommendations (МР ДП «ДержавтотрансНДІпроект», ред. 1 від 17.11.2023, п. 3.5.8:
//! the values of the coefficients and their terms are set by the order of the enterprise). The
//! order holds the norms as dated data: from its date, a row of a vehicle replaces the whole set of
//! norms and coefficients of that vehicle. Posting writes the information register `fuel.norms`
//! [vehicle] and makes no entries.
//!
//! The order is a structure: the header [`NormOrderHeader`], the norm rows ([`NormLine`]) and the
//! coefficient rows ([`CoefficientLine`]). A coefficient is a [`CoefficientCode`] with a
//! [`Percent`] (a decrease is negative: −15 % outside a city).

mod posting;
mod validate;

/// Print forms of the document.
pub mod print {
    pub mod fuel_norm_order;
}

use engine::core_catalogs::Vehicle;
use engine::document::Phase;
use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, DocTotals, FieldSet, Ref, TableSet};
use kernel::Percent;

use crate::domain::coefficients::CoefficientCode;
use crate::domain::norms::{LitresPerHour, PerHundredKm, PerHundredTkm, Tonnes};

engine::document_kind!(
    /// «Наказ про норми витрат палива».
    pub FuelNormOrder = "fuel.norm_order"
);
engine::typed_document!(FuelNormOrder => header = NormOrderHeader, tables = NormOrderTables, totals = NormOrderTotals);

/// Code of the document type.
pub const DOC_TYPE: &str = <FuelNormOrder as engine::typed::Kind>::CODE;

/// The header of the order.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct NormOrderHeader {
    #[field(
        label = "Номер наказу підприємства",
        hint = "Номер наказу керівника, яким затверджено норми; дата документа — дата початку дії норм"
    )]
    pub order_number: Option<String>,
    #[field(
        label = "Підстава",
        ctor = text,
        hint = "Редакція «Базових норм витрат» (доповнення до МР), акт контрольного заміру, дані Укргідрометцентру про температуру"
    )]
    pub basis: Option<String>,
    /// Who approved the norms: an employee record working on the date of the order; blank means the
    /// head of the organization from its card.
    #[field(
        label = "Затвердив",
        hint = "Працівник, який працює на дату наказу; порожньо — керівник з картки організації. Друк бере посаду й ім'я з картки працівника",
        meta = engine::people::signer
    )]
    pub approved_by: Option<Ref<Employee>>,
}

/// A row of the norms of a vehicle (one row per vehicle).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct NormLine {
    #[field(label = "Транспортний засіб")]
    pub vehicle: Ref<Vehicle>,
    #[field(label = "Базова лінійна норма Hs, л/100 км")]
    pub base_norm: Option<PerHundredKm>,
    #[field(label = "Норма на транспортну роботу Hw, л/100 ткм")]
    pub transport_norm: Option<PerHundredTkm>,
    #[field(label = "Hw за межами міста, л/100 ткм")]
    pub transport_norm_outside: Option<PerHundredTkm>,
    #[field(label = "Маса причепа Gпр, т")]
    pub trailer_mass: Option<Tonnes>,
    #[field(label = "Норма на масу причепа Hg, л/100 ткм")]
    pub trailer_norm: Option<PerHundredTkm>,
    #[field(label = "Норма на роботу спецобладнання Hоб, л/год")]
    pub equipment_norm: Option<LitresPerHour>,
    #[field(label = "Норма автономного обігрівача Hон, л/год")]
    pub heater_norm: Option<LitresPerHour>,
    /// Free text saying where the norm comes from (the table of the МР, an act of a control
    /// measurement), not a reference; the field keeps its stored name `source`.
    #[field(
        rename = "source",
        label = "Джерело норми",
        hint = "Таблиця «Базових норм витрат» або акт контрольного заміру"
    )]
    pub norm_source: Option<String>,
}

/// A row of the correction coefficients (of one vehicle or of all the vehicles of the order).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CoefficientLine {
    #[field(
        label = "Транспортний засіб",
        hint = "Порожнє — для всіх ТЗ цього наказу"
    )]
    pub vehicle: Option<Ref<Vehicle>>,
    #[field(label = "Коефіцієнт")]
    pub code: CoefficientCode,
    #[field(
        label = "Значення, %",
        ctor = decimal,
        hint = "Надбавка — додатне, зниження — від'ємне (МР п. 3.3: сумарний коефіцієнт — сума)"
    )]
    pub percent: Percent,
    #[field(label = "Діє з")]
    pub date_from: Option<Date>,
    #[field(label = "Діє по")]
    pub date_to: Option<Date>,
    #[field(label = "Обґрунтування")]
    pub comment: Option<String>,
}

/// The table parts of the order.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct NormOrderTables {
    #[table(label = "Норми транспортних засобів")]
    pub norms: Vec<NormLine>,
    #[table(label = "Коригувальні коефіцієнти")]
    pub coefficients: Vec<CoefficientLine>,
}

/// The total of `fill`.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct NormOrderTotals {
    #[field(label = "Транспортних засобів", default)]
    pub vehicles: i64,
}

/// The identifiers of the tables.
pub(crate) const T: <NormOrderTables as TableSet>::Ids = NormOrderTables::F;

/// «Наказ про норми витрат палива».
pub struct FuelNormOrderType;

impl DocumentType for FuelNormOrderType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            DOC_TYPE,
            "Наказ про норми витрат палива",
            "Накази про норми витрат палива",
        )
        .number_prefix("НП-")
        .totals_of::<NormOrderTotals>()
        .printable()
        .header_of::<NormOrderHeader>()
        .tables_of::<NormOrderTables>()
    }

    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let vehicles = kernel::count::len_i64(doc.rows(T.norms.name()).len());
        NormOrderTotals { vehicles }.write(&mut doc.totals);
        Ok(())
    }

    fn check(
        &self,
        r: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {
                out.notices(validate::warnings(r, doc)?);
                Ok(())
            }
            Phase::Commit | Phase::Withdraw => Ok(()),
        }
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// Registers the document type; its print form is registered by `documents::register`.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(FuelNormOrderType)
        .place("inventory", 54)
        .typed::<FuelNormOrder>()
        .invariants();
}
