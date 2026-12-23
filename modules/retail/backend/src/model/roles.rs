//! The party roles in the module's documents (each has an entry in the glossary of the program).

use engine::meta::PartyRole;

/// Платіжний агент: a payment aggregator (LiqPay, Portmone, a marketplace, a delivery service
/// collecting cash on delivery) that receives the buyers' money on the seller's behalf and
/// transfers it to the seller less its fee.
pub const PAYMENT_AGENT: PartyRole = PartyRole::new(
    "PAYMENT_AGENT",
    "Платіжний агент",
    "Інструкція № 291, субрахунок 377 «Розрахунки з іншими дебіторами»; ПКУ п. 187.1 «а» (перша подія — зарахування коштів на рахунок платника податку)",
);

/// Служба доставки: the carrier that delivers the goods to the buyer and may collect the money
/// on delivery (накладений платіж).
pub const CARRIER: PartyRole = PartyRole::new(
    "CARRIER",
    "Служба доставки",
    "ЦКУ, ст. 909 (договір перевезення вантажу), ст. 664 ч. 1 п. 1 (обов'язок доставити товар виконано в момент його вручення покупцеві)",
);
