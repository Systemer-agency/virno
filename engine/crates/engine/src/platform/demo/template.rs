//! The codes of the demo templates (`demo.seed {template}`, `demo.template.list`,
//! `infobase.create {template}`): the contract between the server, which creates a database from a
//! template, and the demo module, which seeds it. The core owns the codes so that the server names
//! no module; what each template seeds and whether the build offers it is up to the demo module
//! (`demo.template.list`).

/// Wholesale trading company (the original `demo.seed`).
pub const DEMO_TRADE: &str = "demo_trade";
/// The trading company with a retail shop.
pub const DEMO_TRADE_RETAIL: &str = "demo_trade_retail";
/// The bakery.
pub const DEMO_PRODUCTION: &str = "demo_production";
/// The sole proprietor of the 3rd group.
pub const DEMO_FOP3: &str = "demo_fop3";
/// The IT company, resident of Дія Сіті.
pub const DEMO_IT_DIIA: &str = "demo_it_diia";

/// The templates of the demo data: the codes above, in the order the demo module lists them
/// (the list of the API is this enum).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, crate::CodeEnum)]
pub enum DemoTemplate {
    #[value(code = DEMO_TRADE)]
    Trade,
    #[value(code = DEMO_TRADE_RETAIL)]
    TradeRetail,
    #[value(code = DEMO_PRODUCTION)]
    Production,
    #[value(code = DEMO_FOP3)]
    Fop3,
    #[value(code = DEMO_IT_DIIA)]
    ItDiia,
}
