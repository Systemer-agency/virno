//! The module's reports, one file per report: the calculations of the land payment, the property
//! tax and the transport tax by object (the lines of the returns), the settlements with the budget
//! by tax and community, and the МПЗ of agricultural plots. This file holds the parameters that
//! several of them share ([`YearParams`], [`CommunityYearParams`]), the numeric cells ([`Figure`])
//! and the quarter columns.

pub mod localtax_land_calc;
pub mod localtax_mpz;
pub mod localtax_property_calc;
pub mod localtax_settlements;
pub mod localtax_transport_calc;

use engine::app::{ItemRef, Menu};
use engine::fields::value;
use engine::kinds::Organization;
use engine::meta::{FieldKind, FieldMeta};
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{ColumnValue, FieldValue, Ref, ReportParams};
use kernel::Exact;

use crate::model::MODULE;
use crate::model::catalogs::TerritorialCommunity;

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(localtax_land_calc::LandCalc);
    for p in localtax_land_calc::placements() {
        m.menu(Menu::place(ItemRef::report(localtax_land_calc::LAND), p));
    }
    m.report(localtax_property_calc::PropertyCalc);
    for p in localtax_property_calc::placements() {
        m.menu(Menu::place(
            ItemRef::report(localtax_property_calc::PROPERTY),
            p,
        ));
    }
    m.report(localtax_transport_calc::TransportCalc);
    for p in localtax_transport_calc::placements() {
        m.menu(Menu::place(
            ItemRef::report(localtax_transport_calc::TRANSPORT),
            p,
        ));
    }
    m.report(localtax_settlements::Settlements);
    for p in localtax_settlements::placements() {
        m.menu(Menu::place(
            ItemRef::report(localtax_settlements::SETTLEMENTS),
            p,
        ));
    }
    m.report(localtax_mpz::MpzReport);
    for p in localtax_mpz::placements() {
        m.menu(Menu::place(ItemRef::report(localtax_mpz::MPZ), p));
    }
}

/// The organization and the year of a report. The year is required in the form; a missing or
/// impossible one is «Вкажіть рік» ([`YearParams::year`]).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct YearParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Рік", default, meta = |f: FieldMeta| f.required())]
    pub year: i64,
}

impl YearParams {
    /// The year of the report: 2000–2100.
    pub fn year(&self) -> Result<kernel::Year> {
        let wrong = || Error::field(Self::F.year.name(), "Вкажіть рік");
        let y = i32::try_from(self.year).map_err(|_| wrong())?;
        if !(2000..=2100).contains(&y) {
            return Err(wrong());
        }
        kernel::Year::new(y).map_err(|_| wrong())
    }

    pub fn org(&self) -> Id {
        self.org.id()
    }
}

/// The organization, the year and the community of a report.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct CommunityYearParams {
    #[field(flatten)]
    pub base: YearParams,
    #[field(label = "Територіальна громада")]
    pub community: Option<Ref<TerritorialCommunity>>,
}

pub(crate) fn place(order: u32) -> Placement {
    Placement::new(MODULE, "reports", order)
}

/// A number in a report cell as the calculation gives it (an area, an НГО per unit, a share),
/// written the way a decimal is written into a field.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(transparent)]
pub struct Figure(pub Exact);

impl FieldValue for Figure {
    // A number with a decimal point: the kinds of `kernel::Percent`.
    const KINDS: &'static [FieldKind] = <kernel::Percent as FieldValue>::KINDS;
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(value::opt_decimal(key, v)?.map(|d| Figure(Exact::new(d))))
    }
    fn write_value(&self) -> Value {
        self.0.decimal().write_value()
    }
}

impl ColumnValue for Figure {
    const COL_TYPE: &'static str = "decimal";
}

/// The card of a row's object (no column: the client opens it).
pub(crate) const OBJECT: ColumnKey<String> = ColumnKey::flow("object");
/// The name of the object.
pub(crate) const NAME: ColumnKey<String> = ColumnKey::flow("name");
/// Months of the year.
pub(crate) const MONTHS: ColumnKey<i64> = ColumnKey::flow("months");

/// The column of quarterly advance payments for quarter `q` (1–4).
pub(crate) fn quarter_key(q: usize) -> ColumnKey<Amount> {
    ColumnKey::dynamic(format!("q{q}"))
}

pub(crate) fn quarter_cols(cols: &mut Vec<Column>) {
    for q in 1..=4 {
        cols.push(
            quarter_key(q)
                .column(&format!("{q} кв."))
                .group("Авансові внески (щокварталу)"),
        );
    }
}

/// A row's number of months (the sum over its quarters, `[u32; 4]`).
pub(crate) fn months_of(quarters: &[u32; 4]) -> i64 {
    i64::from(quarters.iter().sum::<u32>())
}
