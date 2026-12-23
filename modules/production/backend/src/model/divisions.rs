//! Production settings of a division.
//!
//! The division is a core catalog (`division`). What only production needs (the closing level, the
//! WIP method, the allocation bases and the normal capacity) lives in this module's periodic
//! register `production.division_settings` (dimension: the division), written by the document
//! «Налаштування виробничого підрозділу» (`production.division_setup`). A division without a record
//! works with the defaults: an auxiliary division closes on level 1, any other on level 2; no WIP
//! valuation; direct costs are allocated by materials and overhead by direct wages; capacity is
//! measured in units of output.

use engine::acc;
use engine::core_catalogs::{DivisionData, DivisionKind as CoreDivisionKind};
use engine::kinds::{Division, Warehouse};
use engine::prelude::*;
use engine::typed::{FieldEnum, Kind, Ref, TypedRow};
use kernel::Exact;
use schemars::JsonSchema;
use serde::Serialize;

use crate::documents::prod_division_setup::DivisionSetupHeader;
use crate::domain::calc::Capacity;
use crate::registers::DIVISION_SETTINGS;

/// Production role of a division: main (makes products) or auxiliary (serves other divisions:
/// a boiler house, a repair shop).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DivisionKind {
    Main,
    Auxiliary,
}

impl DivisionKind {
    /// The closing level of a division of this kind that has no settings: an auxiliary division
    /// serves the main ones, so it closes first.
    pub fn default_level(self) -> u8 {
        match self {
            DivisionKind::Auxiliary => 1,
            DivisionKind::Main => 2,
        }
    }
}

/// Method of valuing work in progress (МР 373 п. 578, 581–583).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WipMethod {
    /// No WIP is valued: everything goes to the output of the month.
    #[value(code = "NONE", label = "Не оцінювати (усе на випуск)")]
    None,
    /// At planned cost: materials in full, other articles by the degree of completion.
    #[value(code = "PLANNED_COST", label = "За плановою собівартістю")]
    PlannedCost,
    /// Direct articles at planned cost (materials in full, the rest by completion).
    #[value(
        code = "DIRECT_PLANNED",
        label = "За прямими статтями планової собівартості"
    )]
    DirectPlanned,
    /// Raw materials only (the actual amount of the count or the planned materials).
    #[value(code = "MATERIALS", label = "За вартістю сировини й матеріалів")]
    Materials,
    /// Amounts by articles entered in the count.
    #[value(code = "MANUAL", label = "Вручну за статтями")]
    Manual,
}

/// The label of the manual allocation base (the document «Дані для розподілу витрат»).
const MANUAL_BASE: &str = "Ручна база (документ «Дані для розподілу витрат»)";

/// The base for allocating direct costs that have no product (step A).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DirectBase {
    #[value(code = "DIRECT_MATERIALS", label = "Прямі матеріальні витрати")]
    DirectMaterials,
    #[value(code = "OUTPUT_QTY", label = "Кількість випуску")]
    OutputQty,
    #[value(code = "PLANNED_COST", label = "Планова собівартість випуску")]
    PlannedCost,
    #[value(code = "MANUAL", label = MANUAL_BASE)]
    Manual,
}

/// The base for allocating overhead between products (step B).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OverheadBase {
    #[value(code = "DIRECT_WAGES", label = "Основна заробітна плата")]
    DirectWages,
    #[value(code = "DIRECT_COSTS", label = "Прямі витрати")]
    DirectCosts,
    #[value(code = "DIRECT_MATERIALS", label = "Прямі матеріальні витрати")]
    DirectMaterials,
    #[value(code = "OUTPUT_QTY", label = "Кількість випуску")]
    OutputQty,
    #[value(code = "PLANNED_COST", label = "Планова собівартість випуску")]
    PlannedCost,
    #[value(code = "MANUAL", label = MANUAL_BASE)]
    Manual,
}

/// Unit of the normal capacity.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CapacityMeasure {
    #[value(code = "OUTPUT_QTY", label = "Кількість випуску")]
    OutputQty,
    #[value(code = "DIRECT_WAGES", label = "Основна заробітна плата, грн")]
    DirectWages,
    #[value(code = "MANUAL", label = "Ручна величина (машино-години тощо)")]
    Manual,
}

/// What a division produces: products (losses to 901) or services (to 903).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OutputKind {
    #[value(code = "PRODUCTS", label = "Продукція (втрати — на 901)")]
    Products,
    #[value(code = "SERVICES", label = "Роботи, послуги (втрати — на 903)")]
    Services,
}

/// Enumeration values of the fields (code, Ukrainian label).
pub const WIP_METHODS: &[(&str, &str)] = WipMethod::OPTIONS;
pub const DIRECT_BASES: &[(&str, &str)] = DirectBase::OPTIONS;
pub const OVERHEAD_BASES: &[(&str, &str)] = OverheadBase::OPTIONS;
pub const CAPACITY_MEASURES: &[(&str, &str)] = CapacityMeasure::OPTIONS;
pub const OUTPUT_KINDS: &[(&str, &str)] = OutputKind::OPTIONS;

/// Effective production settings of a division on a date.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DivisionSettings {
    /// `None` for entries without a division (the policy has no default division).
    #[schemars(with = "Option<String>")]
    pub division: Option<Id>,
    pub name: String,
    pub kind: DivisionKind,
    /// Closing level 1…5: a division of level L consumes semis and services only of divisions
    /// of lower levels.
    pub closing_level: u8,
    #[schemars(with = "Option<String>")]
    pub warehouse: Option<Id>,
    pub wip_method: WipMethod,
    pub direct_base: DirectBase,
    pub overhead_base: OverheadBase,
    pub capacity_measure: CapacityMeasure,
    // A value of the measure (pieces, hryvnias of wages, machine hours) with all its digits.
    /// Normal capacity of a month in units of `capacity_measure` (НП(С)БО 16 п. 16).
    #[schemars(with = "Option<String>")]
    pub normal_capacity: Option<Capacity>,
    /// Normative fixed overhead of a month (method `normative_rate`).
    #[schemars(with = "Option<String>")]
    pub fixed_overhead_norm: Option<Amount>,
    pub output_kind: OutputKind,
    /// The document that set the values; `None` for defaults.
    #[schemars(with = "Option<String>")]
    pub source: Option<Id>,
}

/// The value of a `production.division_settings` record: the header fields of «Налаштування
/// виробничого підрозділу» that it is written from (with the same keys,
/// [`crate::registers::prod_division_settings`]).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsValue {
    pub closing_level: u8,
    pub warehouse: Option<Ref<Warehouse>>,
    pub wip_method: WipMethod,
    pub direct_base: DirectBase,
    pub overhead_base: OverheadBase,
    pub capacity_measure: CapacityMeasure,
    /// The normal capacity as its shortest text (`25`, not `25.000`).
    pub normal_capacity: Option<String>,
    pub fixed_overhead_norm: Option<Amount>,
    pub output_kind: OutputKind,
}

impl SettingsValue {
    /// The JSON stored in the register.
    pub fn to_value(&self) -> Value {
        // saturate: a structure of ids, dates and texts always serializes
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// The text of a normal capacity in the register.
    pub fn capacity_text(c: Capacity) -> String {
        c.exact().decimal().normalize().to_string()
    }
}

impl DivisionSettings {
    /// Defaults for a division of a kind.
    pub fn defaults(division: Option<Id>, name: String, kind: DivisionKind) -> Self {
        DivisionSettings {
            division,
            name,
            kind,
            closing_level: kind.default_level(),
            warehouse: None,
            wip_method: WipMethod::None,
            direct_base: DirectBase::DirectMaterials,
            overhead_base: OverheadBase::DirectWages,
            capacity_measure: CapacityMeasure::OutputQty,
            normal_capacity: None,
            fixed_overhead_norm: None,
            output_kind: OutputKind::Products,
            source: None,
        }
    }

    /// Account of the losses and the unallocated overhead of the division.
    pub fn cost_of_sales_account(&self, policy_default: &str) -> String {
        match self.output_kind {
            OutputKind::Services => acc::COST_OF_SERVICES.to_string(),
            OutputKind::Products => policy_default.to_string(),
        }
    }

    /// The value stored in the register.
    pub fn value(&self) -> SettingsValue {
        SettingsValue {
            closing_level: self.closing_level,
            warehouse: self.warehouse.map(Ref::new),
            wip_method: self.wip_method,
            direct_base: self.direct_base,
            overhead_base: self.overhead_base,
            capacity_measure: self.capacity_measure,
            normal_capacity: self.normal_capacity.map(SettingsValue::capacity_text),
            fixed_overhead_norm: self.fixed_overhead_norm,
            output_kind: self.output_kind,
        }
    }

    /// The value of a stored text; `None` if it is blank, so the default stays. Unreadable text is
    /// an error; otherwise the division's costs would silently be allocated by another method.
    fn stored<T>(&self, text: &str, parse: impl FnOnce(&str) -> Option<T>) -> Result<Option<T>> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        match parse(text) {
            Some(value) => Ok(Some(value)),
            None => Err(Error::validation(format!(
                "Налаштування підрозділу «{}»: збережене значення «{text}» не читається. Відкрийте налаштування підрозділу й запишіть їх знову",
                self.name
            ))),
        }
    }

    /// Applies a stored value: a missing value keeps the default, and an unreadable one (a list or
    /// an object for a text, a level that is not a number, a code not on the list) is an error.
    fn apply(&mut self, v: &Value) -> Result<()> {
        let Some(o) = v.as_object() else {
            return Ok(());
        };
        let f = DivisionSetupHeader::F;
        if let Some(l) = o.read(f.closing_level)?
            && let Ok(l) = u8::try_from(l)
            && (1..=5).contains(&l)
        {
            self.closing_level = l;
        }
        self.warehouse = o.read(f.warehouse)?.map(|w| w.id());
        let text = o.text_at(f.wip_method)?;
        if let Some(m) = self.stored(&text, WipMethod::parse)? {
            self.wip_method = m;
        }
        let text = o.text_at(f.direct_base)?;
        if let Some(b) = self.stored(&text, DirectBase::parse)? {
            self.direct_base = b;
        }
        let text = o.text_at(f.overhead_base)?;
        if let Some(b) = self.stored(&text, OverheadBase::parse)? {
            self.overhead_base = b;
        }
        let text = o.text_at(f.capacity_measure)?;
        if let Some(m) = self.stored(&text, CapacityMeasure::parse)? {
            self.capacity_measure = m;
        }
        let text = o.text_at(f.normal_capacity)?;
        self.normal_capacity = self
            .stored(&text, |t| {
                // saturate: a text that is not a number is no value: `stored` names it
                serde_json::from_value::<Exact>(Value::String(t.to_string())).ok()
            })?
            .map(Capacity::new);
        let text = o.text_at(f.fixed_overhead_norm)?;
        // saturate: a text that is not a number is no value: `stored` names it
        self.fixed_overhead_norm = self.stored(&text, |t| t.parse::<Amount>().ok())?;
        let text = o.text_at(f.output_kind)?;
        if let Some(k) = self.stored(&text, OutputKind::parse)? {
            self.output_kind = k;
        }
        Ok(())
    }
}

/// The production kind of a core division: `auxiliary` stays auxiliary, every other kind is main.
pub fn kind_of(division: &CatalogItem) -> Result<DivisionKind> {
    Ok(match division.data_draft::<DivisionData>().strict()?.kind {
        Some(CoreDivisionKind::Auxiliary) => DivisionKind::Auxiliary,
        // Every other core kind (and a blank one) produces as a main division.
        Some(
            CoreDivisionKind::Main
            | CoreDivisionKind::Admin
            | CoreDivisionKind::Sales
            | CoreDivisionKind::Other,
        )
        | None => DivisionKind::Main,
    })
}

/// Name of the pseudo-division of entries without a division.
pub const NO_DIVISION: &str = "Без підрозділу";

/// Settings of a division (or of the entries without one) on a date.
pub fn settings(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    division: Option<Ref<Division>>,
    date: Date,
) -> Result<DivisionSettings> {
    let Some(id) = division.map(|d| d.id()) else {
        return Ok(DivisionSettings::defaults(
            None,
            NO_DIVISION.to_string(),
            DivisionKind::Main,
        ));
    };
    let (name, kind) = match ctx.catalog_item_opt(&id)? {
        Some(d) => (d.name.clone(), kind_of(&d)?),
        None => (id.to_string(), DivisionKind::Main),
    };
    let mut s = DivisionSettings::defaults(Some(id), name, kind);
    if let Some(rec) = ctx.slice_last(DIVISION_SETTINGS, Some(org), date, &[&id.to_string()])? {
        s.apply(&rec.value)?;
        s.source = rec.recorder;
    }
    Ok(s)
}

/// Settings of every division of an organization on a date (`production.divisionSettings.get`),
/// ordered by closing level and name.
pub fn all_settings(
    ctx: &engine::ReadCtx<'_>,
    org: &Id,
    date: Date,
) -> Result<Vec<DivisionSettings>> {
    let mut out = Vec::new();
    for d in ctx.catalog_items(Division::CODE, Some(org))? {
        if d.is_group {
            continue;
        }
        out.push(settings(
            ctx,
            org,
            Some(engine::typed::Ref::new(d.id)),
            date,
        )?);
    }
    out.sort_by_cached_key(|d| (d.closing_level, engine::catalog::uk_sort_key(&d.name)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_by_kind_and_round_trip_of_the_stored_value() {
        let main = DivisionSettings::defaults(None, "Цех".into(), DivisionKind::Main);
        assert_eq!(main.closing_level, 2);
        assert_eq!(main.wip_method, WipMethod::None);
        let aux = DivisionSettings::defaults(None, "Котельня".into(), DivisionKind::Auxiliary);
        assert_eq!(aux.closing_level, 1);
        let mut s = main.clone();
        s.closing_level = 3;
        s.wip_method = WipMethod::PlannedCost;
        s.overhead_base = OverheadBase::DirectCosts;
        s.capacity_measure = CapacityMeasure::Manual;
        s.normal_capacity = Some(Capacity::new(Exact::from(Qty::from_int(25))));
        s.fixed_overhead_norm = Some(Amount::from_int(12_000));
        s.output_kind = OutputKind::Services;
        let mut back = main.clone();
        back.apply(&s.value().to_value()).unwrap();
        assert_eq!(back, s);
        assert_eq!(s.cost_of_sales_account("901"), "903");
        assert_eq!(main.cost_of_sales_account("901"), "901");
    }

    /// An unreadable stored setting is an error, never another allocation base or no normal
    /// capacity: otherwise the division's overhead would silently be allocated differently (НП(С)БО
    /// 16 п. 16).
    #[test]
    fn a_stored_setting_that_does_not_read_is_an_error() {
        let main = DivisionSettings::defaults(None, "Цех".into(), DivisionKind::Main);
        for field in [
            "wipMethod",
            "directBase",
            "overheadBase",
            "capacityMeasure",
            "normalCapacity",
            "fixedOverheadNorm",
            "outputKind",
        ] {
            let mut blank = main.clone();
            blank.apply(&serde_json::json!({field: ""})).unwrap();
            assert_eq!(blank, main, "{field}: a blank value keeps the default");
            let e = main
                .clone()
                .apply(&serde_json::json!({field: "зіпсовано"}))
                .expect_err(field);
            let text = e.to_string();
            assert!(
                text.contains("«Цех»") && text.contains("«зіпсовано»"),
                "{field}: {text}"
            );
        }
    }
}
