//! The party roles of the personnel documents that the module declares: the kernel roles
//! (`PartyRole::EMPLOYEE` is the employee of an order, the main person) plus the people an order
//! names besides its employee. Every role is in the program's glossary (`roles:`).

use engine::meta::PartyRole;

/// The absent employee whose place a fixed-term contract keeps (ст. 23 КЗпП): «На час
/// відсутності працівника» of a hire.
pub const REPLACED_EMPLOYEE: PartyRole = PartyRole::new(
    "REPLACED_EMPLOYEE",
    "Відсутній працівник",
    "КЗпП, ст. 23 (строковий трудовий договір на час виконання обов'язків тимчасово відсутнього працівника)",
);

/// The organization that receives the travellers of a business trip: «Сторона, що приймає» of
/// «Відрядження» (ст. 121 КЗпП).
pub const TRIP_HOST: PartyRole = PartyRole::new(
    "TRIP_HOST",
    "Сторона, що приймає",
    "КЗпП, ст. 121 (службове відрядження)",
);
