//! «Відрядження» as a structure: the header [`BusinessTripHeader`], the travellers [`TravellerRow`]
//! and the total. It is the single source of the form's fields, their typed reading and the
//! identifiers of the fields and the table part.

use chrono::NaiveDate;
use engine::kinds::{Counterparty, Employee};
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, DocTotals, FieldEnum, Ref};
use kernel::{Days, WorkingDays};

use super::BusinessTrip;
use crate::hr::model::choice::{EMPLOYED_ON, works_on};

engine::typed_document!(
    BusinessTrip => header = BusinessTripHeader,
    tables = BusinessTripTables,
    totals = BusinessTripTotals
);

/// The kind of a trip, as `advance_report.tripKind` of mod-cash: the values of
/// [`super::TRIP_KINDS`], in its order.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TripKind {
    #[value(code = "DOMESTIC", label = "У межах України")]
    Domestic,
    #[value(code = "ABROAD", label = "За кордон")]
    Abroad,
}

/// The header of «Відрядження».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct BusinessTripHeader {
    #[field(
        label = "Відрядження",
        default_value(json!(TripKind::Domestic.code()))
    )]
    pub trip_kind: TripKind,
    #[field(label = "Місце призначення (країна, населений пункт)")]
    pub destination: String,
    /// The organization the travellers go to: an additional party of the order.
    #[field(label = "Сторона, що приймає", party(role = crate::hr::model::roles::TRIP_HOST, extra))]
    pub host: Option<Ref<Counterparty>>,
    #[field(label = "Мета відрядження", ctor = text)]
    pub purpose: String,
    #[field(
        label = "Джерело фінансування",
        default_value(json!("за рахунок коштів підприємства"))
    )]
    pub financing: Option<String>,
}

/// The table parts of «Відрядження».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct BusinessTripTables {
    #[table(label = "Працівники")]
    pub travellers: Vec<TravellerRow>,
}

/// A soft condition of a traveller: the employee works on the date of the order («Працівники
/// організації на дату» of BAS).
fn employed_on_order_date() -> ChoiceParam {
    ChoiceParam::context(&format!("@{}", EMPLOYED_ON.code), ChoiceContextKey::Date)
        .soft()
        .message("Працівник «{value}» не працює в організації на дату наказу")
}

/// A row of «Працівники»: the traveller, the dates of the trip and what the order computes.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TravellerRow {
    /// A new row has no «З» yet, so the picker also filters by the date of the order: otherwise it
    /// shows dismissed employees, although the order is given only to those working on its date.
    /// The filter is soft: «Показати всі» lifts it.
    #[field(
        label = "Працівник",
        party(role = EMPLOYEE),
        choice(works_on(Self::F.from.name(), "на дату початку відрядження")),
        choice(employed_on_order_date())
    )]
    pub employee: Ref<Employee>,
    #[field(label = "З")]
    pub from: NaiveDate,
    #[field(
        label = "По",
        key,
        hint = "День вибуття — день відправлення транспорту з місця постійної роботи, день прибуття — день прибуття до нього; для працівника, який працює дистанційно, — з пункту відправлення й до пункту повернення (п. 7 розд. I Інструкції № 59)"
    )]
    pub to: NaiveDate,
    /// ч. 3 ст. 121 КЗпП: for an employee who works remotely (ст. 60-2), the order names the points
    /// of departure and of return (the norm `hr.trip_remote_departure_point`).
    #[field(
        label = "Працює дистанційно",
        default_value(json!(false)),
        hint = "Працівник виконує роботу дистанційно (ст. 60-2 КЗпП): у наказі зазначають пункт відправлення й пункт повернення (ч. 3 ст. 121 КЗпП)"
    )]
    pub remote: bool,
    #[field(
        label = "Пункт відправлення",
        visible_when(Condition::field_in(Self::F.remote, &["true"])),
        hint = "Встановлює роботодавець за погодженням з працівником під час узгодження маршруту (ч. 3 ст. 121 КЗпП)"
    )]
    pub departure_point: Option<String>,
    #[field(
        label = "Пункт повернення",
        visible_when(Condition::field_in(Self::F.remote, &["true"]))
    )]
    pub return_point: Option<String>,
    #[field(label = "Аванс на відрядження")]
    pub advance: Option<Amount>,
    #[field(label = "Календарних днів", read_only)]
    pub days: Option<Days>,
    #[field(label = "Робочих днів", read_only)]
    pub working_days: Option<WorkingDays>,
    #[field(label = "Середньоденна", read_only)]
    pub avg_daily: Option<Amount>,
    #[field(label = "Оплата за середнім", read_only)]
    pub amount: Option<Amount>,
}

/// The order total: the pay by the average, for all travellers (not a column of the form).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct BusinessTripTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::{FieldSet, TableSet};

    #[test]
    fn the_fields_keep_their_names() {
        assert_eq!(
            BusinessTripHeader::key_list(),
            ["tripKind", "destination", "host", "purpose", "financing"]
        );
        assert_eq!(
            BusinessTripTables::F.travellers.name(),
            super::super::T_TRAVELLERS
        );
        assert_eq!(
            TravellerRow::key_list(),
            [
                "employee",
                "from",
                "to",
                "remote",
                "departurePoint",
                "returnPoint",
                "advance",
                "days",
                "workingDays",
                "avgDaily",
                "amount"
            ]
        );
        let _ = BusinessTripTables::table_metas();
    }
}
