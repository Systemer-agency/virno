//! «Подорожній лист» as a structure: the header [`WaybillHeader`], the route ([`RouteLine`]), the
//! refuels ([`RefuelLine`]) and the norm calculation ([`NormCalcLine`]); the metadata of the form
//! is generated from them.
//!
//! The decision on a consumption above the norm ([`OverNormReason`]) keeps its fields
//! (`overNormBasis`, `culpablePerson`, `recoveryAmount`, `recoveryIncomeItem`) in the header (the
//! form places the VAT flag among them), and the posting reads them as one value with its fields
//! ([`super::posting`], `OverNorm`).

use engine::core_catalogs::{
    CounterpartyData, CounterpartyKind, IncomeItem, ItemData, STOCK_ITEM_KINDS,
};
use engine::kinds::{Counterparty, Employee, Item, Warehouse};
use engine::meta::Condition;
use engine::people::EMPLOYED_ON;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, FieldEnum, Ref, TableSet};
use kernel::{Hours, Percent};

use crate::domain::coefficients::CoefficientCode;
use crate::domain::norms::{Celsius, Km, Odometer, Part, PerHundredKm, SegmentKind, Tkm};
use crate::model::catalogs::{
    FUEL_ACCOUNTING, FUEL_PLACE, FuelCard, FuelCardData, REFUEL_PLACES, Vehicle,
};
use crate::model::fields::expense_address;
use crate::model::roles;
use engine::analytics::CostAddress;

engine::document_kind!(
    /// «Подорожній лист».
    pub Waybill = "fuel.waybill"
);
engine::typed_document!(Waybill => header = WaybillHeader, tables = WaybillTables);

/// The decision on a consumption above the norm (`overNormReason`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OverNormReason {
    /// Not justified: other expenses (949 or 947 by the policy) and the VAT of a conditional
    /// supply (п. 198.5 «г» ПКУ).
    #[default]
    #[value(
        code = "UNJUSTIFIED",
        label = "Не обґрунтовано — інші витрати, ПЗ з ПДВ"
    )]
    Unjustified,
    /// Justified by an order of the head: the expenses of the activity, without the VAT.
    #[value(
        code = "JUSTIFIED",
        label = "Обґрунтовано наказом — витрати діяльності"
    )]
    Justified,
    /// Charged to the driver (a culpable person): 947 and the recovery 375 / 716.
    #[value(code = "DRIVER", label = "За рахунок водія (винна особа)")]
    Driver,
}

/// Reasons of a consumption above the norm.
pub const REASONS: &[(&str, &str)] = OverNormReason::OPTIONS;

/// The header of «Подорожній лист».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WaybillHeader {
    #[field(
        key,
        label = "Транспортний засіб",
        choice(
            ChoiceParam::value(FUEL_ACCOUNTING, json!(true))
                .message("«{value}»: у картці ТЗ не ведеться облік пального (подорожні листи)")
        )
    )]
    pub vehicle: Ref<Vehicle>,
    #[field(
        label = "Водій",
        choice(
            EMPLOYED_ON.by_context(ChoiceContextKey::Date)
                .soft()
                .message("Водій «{value}» не працює в організації на дату листа")
        ),
        // The main person of the waybill: the driver it is issued to.
        party(role = roles::DRIVER),
        derived("fuel.vehicleDriver", &["vehicle"])
    )]
    pub driver: Ref<Employee>,
    #[field(
        label = "Дата повернення",
        hint = "Типово — того самого дня",
        derived("fuel.waybillReturnDate", &["date"])
    )]
    pub date_to: Option<Date>,
    #[field(label = "Час виїзду", semantic(FieldSemantic::Time))]
    pub time_out: Option<String>,
    #[field(label = "Час повернення", semantic(FieldSemantic::Time))]
    pub time_in: Option<String>,
    #[field(label = "Температура повітря, °C")]
    pub temperature: Option<Celsius>,
    #[field(label = "Робота спецобладнання, год")]
    pub equipment_hours: Option<Hours>,
    #[field(label = "Робота автономного обігрівача, год")]
    pub heater_hours: Option<Hours>,
    #[field(
        label = "Потужність обігрівача KТ, %",
        ctor = decimal,
        hint = "МР п. 1.8: залежно від температури повітря"
    )]
    pub heater_percent: Option<Percent>,
    /// «Адреса витрат» of the fuel: the account, the item of expenses, the division, the product
    /// and the types of the organization, taken from the vehicle card.
    #[field(
        label = "Рахунок витрат",
        meta = expense_address,
        derived(super::fill::rules::EXPENSE, &["vehicle"])
    )]
    pub expense: Option<CostAddress>,
    #[field(
        label = "Одометр при виїзді, км",
        hint = "Типово — одометр при поверненні попереднього листа автомобіля",
        derived("fuel.odometerOut", &["vehicle", "date"])
    )]
    pub odometer_out: Odometer,
    #[field(label = "Одометр при поверненні, км")]
    pub odometer_in: Odometer,
    #[field(
        label = "Залишок при поверненні, л",
        hint = "Фактичний залишок у баку; за обліковою політикою «за нормою» розраховується"
    )]
    pub fuel_in: Option<Qty>,
    #[field(
        label = "Пробіг, км",
        read_only,
        hint = "Рахується: одометр при поверненні мінус одометр при виїзді"
    )]
    pub mileage: Option<Km>,
    // Filled from the vehicle card; shown by the norm panel of the form, kept off the Enter path of
    // the fields.
    #[field(label = "Пальне", read_only, hidden)]
    pub fuel_item: Option<Ref<Item>>,
    #[field(label = "Бак", read_only, hidden)]
    pub tank: Option<Ref<Warehouse>>,
    #[field(
        label = "Залишок при виїзді, л",
        read_only,
        hint = "Облікова кількість у баку після попереднього листа цього ТЗ"
    )]
    pub fuel_out: Option<Qty>,
    #[field(
        label = "Заправлено, л",
        read_only,
        hint = "Надійшло в бак після попереднього листа (зокрема за гривневою карткою) і заправки цього листа"
    )]
    pub refuel_qty: Option<Qty>,
    #[field(
        label = "Базова норма Hs, л/100 км",
        read_only,
        hint = "З наказу про норми витрат пального для цього ТЗ, чинного на дату листа"
    )]
    pub base_norm: Option<PerHundredKm>,
    #[field(
        label = "За нормою, л",
        read_only,
        hint = "Рахується за методичними рекомендаціями з маршруту, коефіцієнтів наказу і роботи обладнання"
    )]
    pub norm_qty: Option<Qty>,
    #[field(
        label = "Фактично, л",
        read_only,
        hint = "Рахується: залишок при виїзді + заправлено − залишок при поверненні; за обліковою політикою «за нормою» дорівнює нормі"
    )]
    pub actual_qty: Option<Qty>,
    #[field(
        label = "Перевитрата, л",
        read_only,
        hint = "Рахується: фактично мінус за нормою, коли фактична витрата більша"
    )]
    pub over_norm_qty: Option<Qty>,
    #[field(
        label = "Економія, л",
        read_only,
        hint = "Рахується: за нормою мінус фактично, коли фактична витрата менша"
    )]
    pub economy_qty: Option<Qty>,
    #[field(
        label = "Транспортна робота, ткм",
        read_only,
        hint = "Рахується: сума ткм ділянок маршруту"
    )]
    pub tkm: Option<Tkm>,
    #[field(
        label = "Перевитрата понад норму",
        default_value(json!(OverNormReason::Unjustified.code())),
        hint = "Обґрунтована перевитрата (наказ керівника на підставі службової записки) — витрати діяльності без ПЗ"
    )]
    pub over_norm_reason: Option<OverNormReason>,
    #[field(
        label = "Підстава обґрунтування",
        ctor = text,
        visible_when(Condition::field_in(Self::F.over_norm_reason, &[OverNormReason::Justified.code()]))
    )]
    pub over_norm_basis: Option<String>,
    #[field(
        label = "Нараховувати ПЗ з ПДВ (п. 198.5 ПКУ)",
        hint = "Позиція ДПС: необґрунтована перевитрата палива — використання не в господарській діяльності (п. 198.5 «г» ПКУ). ПЗ від собівартості перевитрати, не нижче ціни придбання (п. 189.1 ПКУ), зведена ПН типу 13",
        derived("fuel.conditionalSupply", &["overNormReason"])
    )]
    pub conditional_supply: bool,
    #[field(
        label = "Винна особа",
        visible_when(Condition::field_in(Self::F.over_norm_reason, &[OverNormReason::Driver.code()])),
        choice(
            ChoiceParam::values(
                CounterpartyData::F.kind.name(),
                &[CounterpartyKind::Person.code(), CounterpartyKind::Fop.code()]
            )
            .soft()
            .message("Винна особа «{value}» — не фізична особа")
        ),
        party(role = CULPABLE_PERSON, extra)
    )]
    pub culpable_person: Option<Ref<Counterparty>>,
    #[field(
        label = "Сума до відшкодування",
        visible_when(Condition::field_in(Self::F.over_norm_reason, &[OverNormReason::Driver.code()]))
    )]
    pub recovery_amount: Option<Amount>,
    #[field(
        label = "Стаття доходів (відшкодування)",
        visible_when(Condition::field_in(Self::F.over_norm_reason, &[OverNormReason::Driver.code()])),
        choice(
            ChoiceParam::value("$isGroup", json!(false))
                .message("«{value}» — група статей доходів, оберіть статтю")
        ),
        derived("fuel.recoveryIncomeItem", &["overNormReason", "culpablePerson"])
    )]
    pub recovery_income_item: Option<Ref<IncomeItem>>,
}

/// A segment of the route.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct RouteLine {
    #[field(label = "Вид ділянки", default_value(json!(SegmentKind::City.code())))]
    pub kind: SegmentKind,
    #[field(label = "Маршрут (звідки — куди)")]
    pub description: Option<String>,
    #[field(label = "Пробіг, км")]
    pub km: Km,
    #[field(label = "Вантаж")]
    pub cargo: Option<String>,
    #[field(label = "Ткм")]
    pub tkm: Option<Tkm>,
    #[field(
        label = "Коефіцієнт ділянки",
        ctor = crate::domain::coefficients::segment_code_field,
        hint = "Коефіцієнт наказу, що діє лише на цій ділянці (гори, затори, часті зупинки)"
    )]
    pub extra_code: Option<CoefficientCode>,
}

/// A refuel of the tank.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct RefuelLine {
    #[field(
        label = "Джерело (склад, талони, картка)",
        // Soft, because the waybill's own check names the case (the tank of another vehicle, an
        // ordinary warehouse) and its fix.
        choice(
            ChoiceParam::values(FUEL_PLACE, REFUEL_PLACES)
                .soft()
                .message("«{value}» — не склад ПММ, не талони і не літрова паливна картка")
        )
    )]
    pub source: Ref<Warehouse>,
    #[field(
        label = "Пальне",
        choice(ChoiceParam::value("$isGroup", json!(false)).message("«{value}» — група номенклатури")),
        choice(
            ChoiceParam::values(ItemData::F.kind.name(), STOCK_ITEM_KINDS)
                .message("«{value}» — послуга, а не пальне")
        ),
        derived("fuel.refuelFuel", &["vehicle"])
    )]
    pub item: Option<Ref<Item>>,
    #[field(label = "Кількість, л")]
    pub qty: Qty,
    #[field(label = "Номери талонів")]
    pub coupon_numbers: Option<String>,
    #[field(
        label = "Паливна картка",
        choice(ChoiceParam::field(FuelCardData::F.place.name(), Self::F.source.name()).soft())
    )]
    pub fuel_card: Option<Ref<FuelCard>>,
}

/// A row of the norm calculation (read-only, filled by the recalculation).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct NormCalcLine {
    #[field(label = "Складова", read_only)]
    pub part: Option<Part>,
    #[field(label = "Вид ділянки", read_only)]
    pub kind: Option<SegmentKind>,
    #[field(label = "Км", read_only)]
    pub km: Option<Km>,
    #[field(label = "Ткм", read_only)]
    pub tkm: Option<Tkm>,
    #[field(label = "K, %", ctor = decimal, read_only)]
    pub percent: Option<Percent>,
    #[field(label = "Розрахунок", read_only)]
    pub formula: Option<String>,
    #[field(label = "Норма, л", read_only)]
    pub qty: Option<Qty>,
}

/// The table parts of «Подорожній лист».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct WaybillTables {
    #[table(label = "Маршрут")]
    pub routes: Vec<RouteLine>,
    #[table(label = "Заправки")]
    pub refuels: Vec<RefuelLine>,
    #[table(label = "Розрахунок норми")]
    pub norm_calc: Vec<NormCalcLine>,
}

/// The identifiers of the tables.
pub(crate) const T: <WaybillTables as TableSet>::Ids = WaybillTables::F;

pub(super) fn meta() -> DocumentTypeMeta {
    let f = WaybillHeader::F;
    DocumentTypeMeta::of(super::DOC_TYPE, "Подорожній лист", "Подорожні листи")
        .moves(crate::documents::FUEL_MOVES)
        .number_prefix("ПЛ-")
        .printable()
        .command(
            DocumentCommand::new(crate::usecases::WAYBILL_FILL, "Заповнити")
                .hint("Водій, показник одометра, залишок у баку й рахунок витрат — з картки ТЗ і попереднього листа (Alt+F)")
                .needs(&[f.vehicle.name()]),
        )
        .header_of::<WaybillHeader>()
        // Semantic groups of the fields (`FieldMeta::facet`). The vehicle and the driver have no
        // group, as they are the waybill itself; the client decides how the groups are laid out.
        .facet(
            "Виїзд і повернення",
            &[
                f.date_to.name(),
                f.time_out.name(),
                f.time_in.name(),
                f.odometer_out.name(),
                f.odometer_in.name(),
                f.mileage.name(),
                f.tkm.name(),
            ],
        )
        .facet(
            "Умови роботи",
            &[
                f.temperature.name(),
                f.equipment_hours.name(),
                f.heater_hours.name(),
                f.heater_percent.name(),
            ],
        )
        .facet(
            "Облік",
            &[f.expense.name()],
        )
        .facet(
            "Пальне",
            &[
                f.fuel_out.name(),
                f.refuel_qty.name(),
                f.fuel_in.name(),
                f.base_norm.name(),
                f.norm_qty.name(),
                f.actual_qty.name(),
                f.over_norm_qty.name(),
                f.economy_qty.name(),
            ],
        )
        .facet(
            "Перевитрата",
            &[
                f.over_norm_reason.name(),
                f.over_norm_basis.name(),
                f.conditional_supply.name(),
                f.culpable_person.name(),
                f.recovery_amount.name(),
                f.recovery_income_item.name(),
            ],
        )
        .tables_of::<WaybillTables>()
}
