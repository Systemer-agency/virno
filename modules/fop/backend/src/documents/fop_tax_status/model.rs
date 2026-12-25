//! The status of a single tax payer as the register `fop.tax_status` keeps it: the header of the
//! core's «Податковий статус» document with this module's part
//! ([`crate::extensions::tax_status::FopStatusPart`]), [`TaxStatusHeader`], and the table of
//! activities [`KvedLine`] (`model::status::FopStatus::from_value`). The field names are the
//! document's, so the module builds its documents with them too.

use engine::kinds::Kved;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, Ref};

use crate::model::status::{
    CombatRelief, EsvExemption, Group, StatusReason, System, ThirdGroupRate,
};

/// The header of «Податковий статус»: the system, the group, the rate and the exemptions from the
/// document date. The semantic groups: the reason is the document itself.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TaxStatusHeader {
    #[field(label = "Підстава", default_value(json!(StatusReason::Initial.code())))]
    pub reason: StatusReason,
    #[field(
        label = "Система оподаткування",
        default_value(json!(System::Single.code())),
        facet = "Податки"
    )]
    pub system: System,
    #[field(
        label = "Група",
        default_value(json!(Group::G3.code())),
        facet = "Податки"
    )]
    pub group: Option<Group>,
    #[field(
        label = "Ставка групи 3",
        default_value(json!(ThirdGroupRate::Five.code())),
        facet = "Податки"
    )]
    pub rate: Option<ThirdGroupRate>,
    /// `explicit`: the register keeps `false` as the document has it.
    #[field(
        label = "Платник ПДВ",
        default_value(json!(false)),
        facet = "Податки",
        explicit
    )]
    pub vat_payer: bool,
    #[field(
        label = "Ставка ЄП на місяць (груп 1–2), грн",
        hint = "Встановлює місцева рада; не більше 10 % ПМ (група 1) або 20 % МЗП (група 2) на 1 січня",
        facet = "Податки",
        default
    )]
    pub fixed_rate: Amount,
    #[field(label = "Рішення місцевої ради (номер і дата)", facet = "Податки")]
    pub local_council_decision: Option<String>,
    #[field(label = "Дата державної реєстрації", facet = "Строки")]
    pub registration_date: Option<Date>,
    #[field(label = "Дата припинення", facet = "Строки")]
    pub termination_date: Option<Date>,
    #[field(
        label = "Звільнення від ЄСВ за себе",
        default_value(json!(EsvExemption::NotExempt.code())),
        facet = "Пільги і звільнення",
        // A legal entity pays no ЄСВ for itself.
        meta = |f: engine::meta::FieldMeta| f.applies(crate::model::visibility::for_fop())
    )]
    pub esv_exempt: Option<EsvExemption>,
    #[field(
        label = "Звільнення від ЄСВ з",
        facet = "Пільги і звільнення",
        meta = |f: engine::meta::FieldMeta| f.applies(crate::model::visibility::for_fop())
    )]
    pub esv_exempt_from: Option<Date>,
    #[field(
        label = "Звільнення від ЄСВ по",
        facet = "Пільги і звільнення",
        meta = |f: engine::meta::FieldMeta| f.applies(crate::model::visibility::for_fop())
    )]
    pub esv_exempt_to: Option<Date>,
    #[field(label = "Військова служба з", facet = "Пільги і звільнення")]
    pub mobilized_from: Option<Date>,
    #[field(label = "Військова служба по", facet = "Пільги і звільнення")]
    pub mobilized_to: Option<Date>,
    #[field(
        label = "Територія бойових дій / окупації з",
        facet = "Пільги і звільнення"
    )]
    pub combat_territory_from: Option<Date>,
    #[field(
        label = "Територія бойових дій / окупації по",
        facet = "Пільги і звільнення"
    )]
    pub combat_territory_to: Option<Date>,
    /// Blank in a status of chekchek 0.23.0, which released only from the levy: read as that.
    #[field(
        label = "Не сплачується на території бойових дій",
        facet = "Пільги і звільнення"
    )]
    pub combat_relief: Option<CombatRelief>,
}

/// A kind of activity of the status: a class of the core classifier `kved`.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct KvedLine {
    #[field(label = "КВЕД")]
    pub kved: Ref<Kved>,
    /// `explicit`: the register keeps `false` as the document has it.
    #[field(label = "Основний", explicit, exclusive)]
    pub main: bool,
}

/// The table parts of «Податковий статус».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct TaxStatusTables {
    #[table(label = "Види діяльності (КВЕД)")]
    pub kveds: Vec<KvedLine>,
}
