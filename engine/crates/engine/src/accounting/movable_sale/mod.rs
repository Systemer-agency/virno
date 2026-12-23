//! «Купівля рухомого майна у фізичної особи»: an organization (a legal entity or a self-employed
//! person) that is a party to a contract for the purchase of movable property from a natural person
//! is the tax agent for the seller's ПДФО (ПКУ п. 173.3: «така особа вважається податковим агентом
//! платника податку і зобов'язана виконати всі визначені цим розділом функції податкового агента.
//! При цьому податковий агент утримує податок за ставками, визначеними відповідно до пунктів 173.1
//! або 173.2 цієї статті, з урахуванням інформації про черговість продажу рухомого майна,
//! зазначеної платником податку в договорі купівлі-продажу чи окремій заяві, а також з урахуванням
//! строку перебування такого майна у власності платника податку» — the words about the term apply
//! since 01.01.2027, Закон № 5064-IX; the history of the paragraph before 2020 **(unverified)**).
//!
//! **The rates** (п. 173.1, 173.2 ПКУ; п. 167.1 — 18 %, п. 167.2 — 5 %; the text of п. 173.2 as
//! amended by Закон № 5064-IX was read from the law itself):
//!
//! | property, sale | 01.01.2011 – 02.12.2012 | 03.12.2012 – 22.05.2020 | 23.05.2020 – 31.12.2026 | from 01.01.2027 |
//! |---|---|---|---|---|
//! | passenger car, motorcycle, moped (моторолер): the first sale in the year | 1 % (rejected) | not taxed | not taxed | not taxed if owned for 183 days or more since its state registration or inherited, else 18 % |
//! | — the second | 5 % | 5 % | 5 % | 5 % (18 % if owned less than 183 days and not inherited) |
//! | — the third and later | 5 % | 5 % | 18 % | 18 % |
//! | another vehicle (a truck, a trailer…) | 5 % | 5 % | 5 %; 18 % for the third and later sales | 5 %; 18 % for the third and later sales or if owned less than 183 days (not inherited) |
//! | other movable property | 5 % | 5 % | 5 % | 5 % |
//!
//! The column dates are the versions of the norms, not dates in the code. The switch
//! [`FIRST_SALE_EXEMPT`] makes the first sale untaxed (абз. 1 п. 173.2 as amended by Закон
//! № 5413-VI; the program does not apply the earlier rate of 1 %, [`FIRST_SALE_ONE_PERCENT`]). The
//! switch [`THIRD_SALE_GENERAL_RATE`] taxes the third and later sales at the rate of п. 167.1
//! (абз. 3 п. 173.2, added by Закон № 466-IX; before it, п. 173.2 абз. 2 taxed «двох та більше»
//! sales at the rate of п. 167.2, and another vehicle was taxed under п. 173.1 whatever the order
//! of the sale). Before 01.01.2016, the rate of п. 167.1 itself was two rates, which the program
//! does not compute ([`keys::PDFO_RATE_BEFORE_2016`]).
//!
//! The 183 days are the dated norm [`MIN_OWNERSHIP_DAYS`] (`NotInForce` before 01.01.2027): the
//! condition is met when the days from the state registration to the date of the purchase are not
//! fewer (a temporary reading of the boundary). The order of the sale is what the seller states
//! (п. 173.3; the program does not count it). The military levy follows the ПДФО: 5 % of a taxed
//! income and nothing of an income that is not taxed (пп. 1.2, 1.3, 1.7 п. 16¹ підрозд. 10 розд. XX
//! ПКУ; the rate is the dated norm `military_levy_rate`).
//!
//! **The base** (п. 173.1 абз. 3): the price of the contract, «але не нижче середньоринкової
//! вартості відповідного транспортного засобу або не нижче його оціночної, ринкової вартості», that
//! is, the greater of the price and the value the accountant enters.
//!
//! **One definition for both purchases.** Movable property is bought as a fixed asset («Надходження
//! необоротних активів», mod-assets) or as goods («Надходження товарів і послуг», mod-trade). Both
//! documents declare [`Cap::PersonPropertyPurchase`](crate::Cap), flatten [`PersonSaleFields`] into
//! their header, fill it with [`fill`], reject it with [`check`] and post the withholding with
//! [`entries`], so the rule lives in one place, and one provider ([`income`]) produces the 4ДФ rows
//! of both.
//!
//! **Entries** (Інструкція № 291) on the date of the purchase: the income accrued to the seller (Кт
//! 631 by the document) and the tax withheld from it, as in acts under civil-law contracts (Порядок
//! № 4: графа 4а — the tax accrued with the income in the month of the accrual, графа 4 —
//! transferred with the payment):
//! * Дт 631 Кт 641 «ПДФО»: the ПДФО of the seller;
//! * Дт 631 Кт 642 «Військовий збір»: the military levy;
//!
//! so the debt to the seller on 631 is the price less the taxes, and the payment settles it.

pub mod income;
pub mod rule;

use crate::meta::Condition;
use kernel::{Amount, Date, Days, Id, Percent, Rounding};

use crate::GlEntry;
use crate::Row;
use crate::accounting::norms::keys::{
    self, MILITARY_LEVY_RATE, Norm, NormSwitch, NotInForce, PDFO_RATE,
};
use crate::core_catalogs::{CounterpartyData, CounterpartyKind, NonresidentKind};
use crate::error::{FieldError, Result};
use crate::kinds::Tax;
use crate::kinds::{Contract, Counterparty};
use crate::norms::NormGroup;
use crate::notice::{EngineSettlementNotice, Notice};
use crate::posting::PostingReads;
use crate::typed::{DocFields, FieldEnum, FieldSet, Ref, TypedRow};

/// Ознака доходу 4ДФ (дод. 2 Порядку № 4, Довідник ознак доходів): «105» is the income from the
/// sale (exchange) of movable property under ст. 173 ПКУ, reported for every contract of the
/// purchase (Порядок № 4 розд. II п. 4 пп. 2; ЗІР 103.25 № 44807 gives the position, not the norm).
pub const INCOME_CODE: &str = "105";

/// The ПДФО rate of «5 відсотків бази оподаткування у випадках, прямо визначених цим розділом»
/// (п. 167.2 ПКУ): for the sale of movable property (п. 173.1) and the second sale of a passenger
/// car, motorcycle or moped in a year (п. 173.2).
pub const PDFO_RATE_MOVABLE_SALE: Norm<Percent> = Norm::rate(
    keys::def(
        "pdfo_rate_movable_sale",
        "Ставка ПДФО з доходу від продажу рухомого майна (п. 167.2, 173.1, 173.2 ПКУ)",
        crate::accounting::norms::NUMBER,
        None,
    )
    .group(NormGroup::Payroll),
);

/// The minimum number of days a seller must have owned a passenger car, motorcycle, moped (or
/// another vehicle) since its state registration: with fewer, the sale is taxed at the rate of
/// п. 167.1 (п. 173.2 ПКУ у ред. Закону № 5064-IX, from 01.01.2027; before that — «не діє»).
pub const MIN_OWNERSHIP_DAYS: Norm<Days, NotInForce> = Norm::days(
    keys::def(
        "vehicle_sale_min_ownership_days",
        "Строк перебування транспортного засобу у власності продавця з дня державної реєстрації, менше якого продаж оподатковується за ставкою п. 167.1 (п. 173.2 ПКУ), днів",
        crate::norms::NormKind::Integer,
        None,
    )
    .group(NormGroup::Payroll),
)
.or_not_in_force();

/// The first sale in a calendar year of a passenger car, motorcycle or moped is not taxed (абз. 1
/// п. 173.2 ПКУ as amended by Закон № 5413-VI: «дохід, отриманий платником податку від продажу
/// (обміну) протягом звітного (податкового) року одного з об'єктів рухомого майна у вигляді
/// легкового автомобіля та/або мотоцикла, та/або мопеда, не підлягає оподаткуванню»). A switch: no
/// version or `0` means before it, when the first sale «легкового автомобіля, мотоцикла,
/// моторолера» was taxed «за ставкою 1 відсоток» (абз. 1 п. 173.2 in the version of 01.01.2011), a
/// rate the program does not apply ([`FIRST_SALE_ONE_PERCENT`]).
pub const FIRST_SALE_EXEMPT: NormSwitch = NormSwitch::new(
    keys::def(
        "vehicle_first_sale_exempt",
        "Перший за рік продаж легкового автомобіля, мотоцикла, мопеда не оподатковується ПДФО (абз. 1 п. 173.2 ПКУ)",
        crate::norms::NormKind::Integer,
        None,
    )
    .group(NormGroup::Payroll),
);

/// The third and later sales in a calendar year of a passenger car, motorcycle, moped «або іншого
/// транспортного засобу» are taxed at the rate of п. 167.1 (абз. 3 п. 173.2 ПКУ, added by Закон
/// № 466-IX). A switch: no version or `0` means the rate of п. 167.2 (абз. 2 п. 173.2: «двох та
/// більше об'єктів», in the version of 01.01.2011 «другого та наступних»; another vehicle falls
/// under п. 173.1, whatever the order).
pub const THIRD_SALE_GENERAL_RATE: NormSwitch = NormSwitch::new(
    keys::def(
        "vehicle_third_sale_general_rate",
        "Третій і наступні за рік продажі легкового автомобіля, мотоцикла, мопеда або іншого транспортного засобу оподатковуються за ставкою п. 167.1 ПКУ (абз. 3 п. 173.2 ПКУ)",
        crate::norms::NormKind::Integer,
        None,
    )
    .group(NormGroup::Payroll),
);

/// The error for a first sale in a year of a passenger car, motorcycle or moped while
/// [`FIRST_SALE_EXEMPT`] is not in force: the program does not apply the rate of 1 % of абз. 1
/// п. 173.2 ПКУ as it read before Закон № 5413-VI.
pub const FIRST_SALE_ONE_PERCENT: &str = "Податок з доходу від першого за рік продажу легкового автомобіля, мотоцикла, моторолера на цю дату програма не рахує: до набрання чинності Законом № 5413-VI від 02.10.2012 такий дохід не звільнявся, а оподатковувався за ставкою 1 відсоток (абз. 1 п. 173.2 ПКУ в редакції від 01.01.2011). Утримайте податок ручною операцією Дт 631 Кт 641 і покажіть дохід у 4ДФ.";

/// The norms of the module (`app.norms`, versions in `norms/engine.yaml`).
pub const NORM_DEFS: &[crate::norms::NormDef] = &[
    PDFO_RATE_MOVABLE_SALE.def(),
    MIN_OWNERSHIP_DAYS.def(),
    FIRST_SALE_EXEMPT.def(),
    THIRD_SALE_GENERAL_RATE.def(),
];

/// Registers the service: its norms, the withholding rule and the provider of the 4ДФ rows of every
/// purchase with [`Cap::PersonPropertyPurchase`](crate::Cap).
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.norms(NORM_DEFS);
    app.cap_view::<PersonPropertyPurchaseDoc>();
    app.rule(rule::PersonSaleTaxWithheld);
    app.contribute::<dyn crate::ports::PersonIncome>(income::PersonSaleIncome);
}

/// The movable property bought from a natural person (п. 173.1, 173.2 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PersonProperty {
    #[value(code = "PASSENGER_CAR", label = "Легковий автомобіль")]
    PassengerCar,
    #[value(code = "MOTORCYCLE", label = "Мотоцикл")]
    Motorcycle,
    #[value(code = "MOPED", label = "Мопед")]
    Moped,
    #[value(code = "OTHER_VEHICLE", label = "Інший транспортний засіб")]
    OtherVehicle,
    #[value(code = "OTHER_MOVABLE", label = "Інше рухоме майно")]
    OtherMovable,
}

impl PersonProperty {
    /// The property in a sentence («легкового автомобіля»).
    pub fn genitive(self) -> &'static str {
        match self {
            PersonProperty::PassengerCar => "легкового автомобіля",
            PersonProperty::Motorcycle => "мотоцикла",
            PersonProperty::Moped => "мопеда",
            PersonProperty::OtherVehicle => "транспортного засобу",
            PersonProperty::OtherMovable => "рухомого майна",
        }
    }

    /// A passenger car, a motorcycle or a moped: the property of п. 173.2 ПКУ.
    pub fn is_light_vehicle(self) -> bool {
        matches!(
            self,
            PersonProperty::PassengerCar | PersonProperty::Motorcycle | PersonProperty::Moped
        )
    }

    /// A vehicle (the term of the ownership applies from 01.01.2027).
    pub fn is_vehicle(self) -> bool {
        !matches!(self, PersonProperty::OtherMovable)
    }
}

/// Which sale of such a vehicle this is for the seller in the calendar year, as the seller states
/// in the contract or in a separate statement (п. 173.3 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SaleOrder {
    #[value(code = "FIRST", label = "Перший у році")]
    First,
    #[value(code = "SECOND", label = "Другий у році")]
    Second,
    #[value(code = "THIRD_OR_LATER", label = "Третій і наступні")]
    ThirdOrLater,
}

/// The values of [`PersonProperty`] that are vehicles (for `visible_when`).
const VEHICLES: &[&str] = &["PASSENGER_CAR", "MOTORCYCLE", "MOPED", "OTHER_VEHICLE"];
/// Every value of [`PersonProperty`] (for `visible_when`).
const ANY: &[&str] = &[
    "PASSENGER_CAR",
    "MOTORCYCLE",
    "MOPED",
    "OTHER_VEHICLE",
    "OTHER_MOVABLE",
];

/// The fields of a purchase of movable property from a natural person, flattened into the header of
/// every document with [`Cap::PersonPropertyPurchase`](crate::Cap) (the view that the 4ДФ and the
/// rule read). Shown only when the supplier is a natural person (`sellerPerson`, set by [`fill`]).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PersonSaleFields {
    /// The supplier is a natural person, not an entrepreneur (set by [`fill`]).
    #[field(label = "Постачальник — фізична особа", read_only, hidden)]
    pub seller_person: bool,
    #[field(
        label = "Майно фізичної особи",
        hint = "Що купується у фізичної особи: покупець — податковий агент і утримує з доходу продавця ПДФО і військовий збір (п. 173.3 ПКУ). Легковий автомобіль, мотоцикл, мопед — ставка залежить від черговості продажу в році і строку володіння (п. 173.2 ПКУ)",
        visible_when(Condition::field_in(Self::F.seller_person, &["true"]))
    )]
    pub person_property: Option<PersonProperty>,
    #[field(
        label = "Продаж у році",
        hint = "Який за рахунком продаж транспортного засобу продавцем у цьому календарному році (легкові автомобілі, мотоцикли й мопеди рахуються разом, п. 173.2 ПКУ) — за договором купівлі-продажу або окремою заявою продавця (п. 173.3 ПКУ)",
        visible_when(Condition::field_in(Self::F.person_property, VEHICLES))
    )]
    pub sale_order: Option<SaleOrder>,
    #[field(
        label = "Дата державної реєстрації за продавцем",
        hint = "Зі свідоцтва про реєстрацію транспортного засобу: з 01.01.2027 від неї рахується строк перебування у власності продавця — менше 183 днів дає ставку 18 % (п. 173.2 ПКУ)",
        visible_when(Condition::field_in(Self::F.person_property, VEHICLES))
    )]
    pub vehicle_registered_on: Option<Date>,
    #[field(
        label = "Отримано продавцем у спадщину",
        hint = "Умова про 183 дні перебування у власності не поширюється на транспортний засіб, отриманий продавцем у спадщину (п. 173.2 ПКУ)",
        visible_when(Condition::field_in(Self::F.person_property, VEHICLES))
    )]
    pub inherited: bool,
    #[field(
        label = "Середньоринкова (оціночна) вартість",
        hint = "Дохід продавця — ціна договору, але не нижче середньоринкової вартості транспортного засобу або його оціночної, ринкової вартості (п. 173.1 ПКУ). Порожнє — ціна договору",
        visible_when(Condition::field_in(Self::F.person_property, VEHICLES))
    )]
    pub market_value: Option<Amount>,
    #[field(
        label = "Дохід продавця",
        read_only,
        computed,
        hint = "Ціна договору або середньоринкова (оціночна) вартість, якщо вона більша: база ПДФО (графа 3а 4ДФ)",
        visible_when(Condition::field_in(Self::F.person_property, ANY))
    )]
    pub seller_income: Option<Amount>,
    #[field(
        label = "Ставка ПДФО продавця, %",
        ctor = decimal,
        read_only,
        computed,
        hint = "Легковий автомобіль, мотоцикл, мопед: перший продаж у році — 0, другий — 5 %, третій і наступні — 5 %, з 23.05.2020 — 18 %, з 01.01.2027 менше 183 днів у власності — 18 %; інший транспортний засіб — 5 %, з 23.05.2020 третій і наступні продажі — 18 %; інше майно — 5 % (п. 167.1, 167.2, 173.1, 173.2 ПКУ)",
        visible_when(Condition::field_in(Self::F.person_property, ANY))
    )]
    pub seller_pdfo_rate: Option<Percent>,
    #[field(
        label = "ПДФО продавця",
        read_only,
        computed,
        hint = "Утримується з доходу продавця: Дт 631 Кт 641",
        visible_when(Condition::field_in(Self::F.person_property, ANY))
    )]
    pub seller_pdfo: Option<Amount>,
    #[field(
        label = "Військовий збір продавця",
        read_only,
        computed,
        hint = "5 % доходу, що оподатковується ПДФО (п. 16¹ підрозд. 10 розд. XX ПКУ): Дт 631 Кт 642",
        visible_when(Condition::field_in(Self::F.person_property, ANY))
    )]
    pub seller_military_levy: Option<Amount>,
    #[field(
        label = "До виплати продавцю",
        read_only,
        computed,
        hint = "Ціна договору мінус утримані ПДФО і військовий збір",
        visible_when(Condition::field_in(Self::F.person_property, ANY))
    )]
    pub seller_net: Option<Amount>,
}

/// Nothing is stated, as in the header of a purchase from a supplier that is not a natural person.
impl Default for PersonSaleFields {
    fn default() -> Self {
        PersonSaleFields {
            seller_person: false,
            person_property: None,
            sale_order: None,
            vehicle_registered_on: None,
            inherited: false,
            market_value: None,
            seller_income: None,
            seller_pdfo_rate: None,
            seller_pdfo: None,
            seller_military_levy: None,
            seller_net: None,
        }
    }
}

/// What the core reads from a purchase with [`Cap::PersonPropertyPurchase`](crate::Cap): the deal
/// party, its contract and the seller's fields. `build` checks that every document type with the
/// capability has these fields ([`register`], `cap_view`), so the 4ДФ and the rule read them as
/// typed values, never by name.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PersonSaleView {
    #[field(label = "Постачальник")]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(label = "Договір")]
    pub contract: Option<Ref<Contract>>,
    #[field(flatten)]
    pub sale: PersonSaleFields,
}

crate::cap_kind!(
    /// A purchase from a natural person through [`PersonSaleView`].
    pub PersonPropertyPurchaseDoc = crate::Cap::PersonPropertyPurchase, view = PersonSaleView
);

/// What the seller states about the sale (the fields the accountant fills).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaleStatement {
    pub property: PersonProperty,
    pub order: Option<SaleOrder>,
    pub vehicle_registered_on: Option<Date>,
    pub inherited: bool,
    pub market_value: Option<Amount>,
}

impl SaleStatement {
    /// The statement in a header (`None` if it is not movable property of a natural person).
    pub fn of_header(header: &Row) -> Result<Option<SaleStatement>> {
        let f = PersonSaleFields::read_draft(header).strict()?;
        Ok(f.person_property.map(|property| SaleStatement {
            property,
            order: f.sale_order,
            vehicle_registered_on: f.vehicle_registered_on,
            inherited: f.inherited == Some(true),
            market_value: f.market_value,
        }))
    }

    /// The income of the seller (п. 173.1 абз. 3): the price, not lower than the market value.
    pub fn income(&self, price: Amount) -> Amount {
        match self.market_value {
            Some(v) if v > price => v,
            _ => price,
        }
    }
}

/// The taxes the tax agent withholds (all in hryvnias).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Withholding {
    /// The contract price.
    pub price: Amount,
    /// The seller's income, which is the base (графа 3а).
    pub income: Amount,
    pub pdfo_rate: Percent,
    /// The ПДФО withheld (графа 4а).
    pub pdfo: Amount,
    pub military_levy_rate: Percent,
    /// The military levy withheld (графа 5а).
    pub military_levy: Amount,
}

impl Withholding {
    /// What is left to pay the seller: the price less the taxes.
    pub fn net(&self) -> Amount {
        self.price - self.pdfo - self.military_levy
    }
}

/// Why the taxes of a purchase cannot be computed (an error of the posting).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Incomplete {
    /// The order of the sale is not stated.
    Order,
    /// The date of the state registration is not given (and the vehicle is not inherited).
    Registration,
    /// The date of the state registration is after the date of the purchase.
    RegistrationAfterPurchase,
}

impl Incomplete {
    /// The field of [`PersonSaleFields`] and the message.
    pub fn field_message(self) -> (&'static str, &'static str) {
        let f = PersonSaleFields::F;
        match self {
            Incomplete::Order => (
                f.sale_order.name(),
                "Вкажіть, який за рахунком у цьому році продаж такого транспортного засобу продавцем — за договором або заявою продавця: від цього залежить ставка ПДФО (п. 173.2, 173.3 ПКУ)",
            ),
            Incomplete::Registration => (
                f.vehicle_registered_on.name(),
                "Вкажіть дату державної реєстрації транспортного засобу за продавцем (або позначте, що його отримано у спадщину): з 01.01.2027 від строку перебування у власності залежить ставка ПДФО (п. 173.2 ПКУ)",
            ),
            Incomplete::RegistrationAfterPurchase => (
                f.vehicle_registered_on.name(),
                "Дата державної реєстрації за продавцем пізніша за дату придбання",
            ),
        }
    }
}

/// What the statement lacks for the rates on `date` (empty if it is complete): the order of the
/// sale for a passenger car, a motorcycle or a moped, and for another vehicle while
/// [`THIRD_SALE_GENERAL_RATE`] is in force (the third and later sales «або іншого транспортного
/// засобу»); the state registration date of a vehicle that was not inherited, while the ownership
/// term is in force.
pub fn incomplete(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    s: &SaleStatement,
) -> Result<Vec<Incomplete>> {
    let term_in_force = MIN_OWNERSHIP_DAYS.on(ctx, date)?.is_some();
    let mut out = Vec::new();
    // The order matters for a passenger car, a motorcycle or a moped (the first sale, абз. 1
    // п. 173.2 ПКУ) and, while the third and later sales «або іншого транспортного засобу» are
    // taxed at the rate of п. 167.1 (абз. 3 п. 173.2, Закон № 466-IX; the same in the version of
    // Закон № 5064-IX), for another vehicle too; before that, another vehicle falls under п. 173.1
    // whatever the order.
    let needs_order = s.property.is_light_vehicle()
        || (s.property.is_vehicle() && THIRD_SALE_GENERAL_RATE.in_force(ctx, date)?);
    if needs_order && s.order.is_none() {
        out.push(Incomplete::Order);
    }
    if s.property.is_vehicle() && term_in_force && !s.inherited {
        match s.vehicle_registered_on {
            None => out.push(Incomplete::Registration),
            Some(r) if r > date => out.push(Incomplete::RegistrationAfterPurchase),
            Some(_) => {}
        }
    }
    Ok(out)
}

/// The rates of ПДФО and the military levy for the sale on `date` (see the module documentation).
pub fn rates(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    s: &SaleStatement,
) -> Result<std::result::Result<(Percent, Percent), Incomplete>> {
    if let Some(first) = incomplete(ctx, date, s)?.first() {
        return Ok(Err(*first));
    }
    let min = MIN_OWNERSHIP_DAYS.on(ctx, date)?;
    // The term of the ownership (from 01.01.2027): fewer days than the norm, not inherited.
    let short = match (s.property.is_vehicle(), min, s.vehicle_registered_on) {
        (true, Some(min), Some(r)) if !s.inherited => (date - r).num_days() < min.get(),
        _ => false,
    };
    let order = s.order;
    // п. 167.1 ПКУ: 18 % from 01.01.2016. Before that there were two rates with a threshold of ten
    // minimum wages, a different form of the norm that the program does not compute.
    let general = || -> Result<Percent> {
        PDFO_RATE
            .on(ctx, date)?
            .ok_or_else(|| crate::error::Error::business(keys::PDFO_RATE_BEFORE_2016))
    };
    let reduced = || PDFO_RATE_MOVABLE_SALE.on(ctx, date);
    // абз. 1 п. 173.2 ПКУ: the first sale is not taxed (Закон № 5413-VI); before that the rate was
    // 1 %, which is rejected.
    let first = || -> Result<Percent> {
        if FIRST_SALE_EXEMPT.in_force(ctx, date)? {
            Ok(Percent::ZERO)
        } else {
            Err(crate::error::Error::business(FIRST_SALE_ONE_PERCENT))
        }
    };
    // абз. 3 п. 173.2 ПКУ: the third and further sale at the rate of п. 167.1 (Закон № 466-IX);
    // before, «двох та більше» sales at the rate of п. 167.2 (абз. 2)
    let third = || -> Result<Percent> {
        if THIRD_SALE_GENERAL_RATE.in_force(ctx, date)? {
            general()
        } else {
            reduced()
        }
    };
    let pdfo = if short {
        general()?
    } else {
        match (s.property, order) {
            (p, Some(SaleOrder::First)) if p.is_light_vehicle() => first()?,
            (p, Some(SaleOrder::ThirdOrLater)) if p.is_vehicle() => third()?,
            _ => reduced()?,
        }
    };
    let levy = match (pdfo.is_zero(), MILITARY_LEVY_RATE.on(ctx, date)?) {
        (false, Some(rate)) => rate,
        // Income that is not taxed bears no levy; before 03.08.2014 the levy did not exist (п. 16¹
        // підрозд. 10 розд. XX ПКУ, Закон № 1621-VII; the norm is not in force).
        (true, _) | (false, None) => Percent::ZERO,
    };
    Ok(Ok((pdfo, levy)))
}

/// Whether the counterparty is a natural person who is not an entrepreneur (the card of kind
/// «Фізична особа»).
pub fn is_person(ctx: &dyn crate::posting::BoundedReads, counterparty: Option<Id>) -> Result<bool> {
    let Some(cp) = counterparty else {
        return Ok(false);
    };
    Ok(match ctx.catalog_item_opt(&cp)? {
        Some(c) => {
            c.data_draft::<CounterpartyData>().strict()?.kind == Some(CounterpartyKind::Person)
        }
        None => false,
    })
}

/// The taxes that a purchase at `price` withholds: `None` if the header has no movable property of
/// a natural person or the supplier is not a natural person; `Err` if the statement is incomplete.
pub fn withholding(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    counterparty: Option<Id>,
    header: &Row,
    price: Amount,
) -> Result<Option<std::result::Result<Withholding, Incomplete>>> {
    let Some(s) = SaleStatement::of_header(header)? else {
        return Ok(None);
    };
    if !is_person(ctx, counterparty)? {
        return Ok(None);
    }
    let income = s.income(price);
    Ok(Some(rates(ctx, date, &s)?.map(|(pr, mr)| Withholding {
        price,
        income,
        pdfo_rate: pr,
        pdfo: income.percent(pr, Rounding::Kopeck),
        military_levy_rate: mr,
        military_levy: income.percent(mr, Rounding::Kopeck),
    })))
}

/// Fills a header's [`PersonSaleFields`]: the flag of a natural person and the taxes computed on
/// the price (blank while the statement is incomplete). The statement of a supplier that is not a
/// natural person is cleared, so changing the supplier leaves no stale choice.
pub fn fill(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    counterparty: Option<Id>,
    header: &mut Row,
    price: Amount,
) -> Result<()> {
    let f = PersonSaleFields::F;
    let person = is_person(ctx, counterparty)?;
    // With `write`, a blank flag adds no key to a header that does not have it, so the headers of
    // other suppliers stay as they were.
    header.write(f.seller_person, person);
    if !person {
        header.unset(f.person_property);
        header.unset(f.sale_order);
        header.unset(f.vehicle_registered_on);
        header.unset(f.inherited);
        header.unset(f.market_value);
    }
    let w = match withholding(ctx, date, counterparty, header, price)? {
        Some(Ok(w)) => Some(w),
        _ => None,
    };
    header.write_opt(f.seller_income, w.map(|w| w.income));
    header.write_opt(f.seller_pdfo_rate, w.map(|w| w.pdfo_rate));
    header.write_opt(f.seller_pdfo, w.map(|w| w.pdfo));
    header.write_opt(f.seller_military_levy, w.map(|w| w.military_levy));
    header.write_opt(f.seller_net, w.map(|w| w.net()));
    Ok(())
}

/// The withholding entries: Дт `payable` Кт the accounts of the ПДФО and military levy tax cards
/// (641 / 642 as seeded), with the counterparty and the contract of the purchase on the debit and
/// the «Податки» tax on the credit.
pub fn entries(
    ctx: &dyn PostingReads,
    w: &Withholding,
    payable: &str,
    parties: [Id; 2],
    property: PersonProperty,
    number: &str,
) -> Result<Vec<GlEntry>> {
    let mut out = Vec::new();
    if w.pdfo.is_positive() {
        let tax = crate::core_catalogs::require_tax_settlement(ctx, Tax::PDFO.code())?;
        out.push(
            tax.credit(payable, w.pdfo)
                .dr_subs(parties)
                .content(format!(
                    "ПДФО з доходу продавця від продажу {}, {number}",
                    property.genitive()
                )),
        );
    }
    if w.military_levy.is_positive() {
        let tax = crate::core_catalogs::require_tax_settlement(ctx, Tax::MILITARY_LEVY.code())?;
        out.push(
            tax.credit(payable, w.military_levy)
                .dr_subs(parties)
                .content(format!(
                    "Військовий збір з доходу продавця від продажу {}, {number}",
                    property.genitive()
                )),
        );
    }
    Ok(out)
}

/// The errors of a purchase with movable property of a natural person (the document's invariants):
/// the supplier is a natural person, the document buys only this one object (`rows` are the
/// document's rows, `rows_field` the table they are in), the statement is complete, and the seller
/// has a valid РНОКПП for the 4ДФ.
pub fn check(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    counterparty: Option<Id>,
    counterparty_field: &str,
    header: &Row,
    rows: usize,
    rows_field: &str,
) -> Result<Vec<FieldError>> {
    let mut out = Vec::new();
    let Some(s) = SaleStatement::of_header(header)? else {
        return Ok(out);
    };
    let f = PersonSaleFields::F;
    let Some(card) = counterparty
        .map(|cp| ctx.catalog_item_opt(&cp))
        .transpose()?
        .flatten()
    else {
        return Ok(out);
    };
    // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    let data = card.data_draft::<CounterpartyData>().value;
    if data.kind != Some(CounterpartyKind::Person) {
        out.push(FieldError::new(
            f.person_property.name(),
            format!(
                "Податок з доходу від продажу {} покупець утримує, коли продавець — фізична особа (картка контрагента виду «Фізична особа», п. 173.3 ПКУ); «{}» — інший вид контрагента. Очистьте поле «Майно фізичної особи» або оберіть картку фізичної особи",
                s.property.genitive(),
                card.name
            ),
        ));
        return Ok(out);
    }
    if s.property.is_vehicle() && rows != 1 {
        out.push(FieldError::new(
            rows_field,
            format!(
                "Документ придбання {} у фізичної особи містить один рядок — цей транспортний засіб: черговість продажу й строк володіння продавець указує для кожного продажу окремо (п. 173.2, 173.3 ПКУ). Інше майно оформіть окремим документом",
                s.property.genitive()
            ),
        ));
    }
    for e in incomplete(ctx, date, &s)? {
        let (field, message) = e.field_message();
        out.push(FieldError::new(field, message));
    }
    let valid = match &data.edrpou {
        Some(code) => kernel::requisites::check_rnokpp(code).is_ok(),
        None => false,
    };
    if !valid {
        out.push(FieldError::new(
            counterparty_field,
            format!(
                "У картці продавця «{}» не вказано правильний РНОКПП (поле «ЄДРПОУ / РНОКПП»): дохід від продажу {} і утриманий з нього ПДФО показуються в 4ДФ за РНОКПП продавця (п. 176.2 ПКУ)",
                card.name,
                s.property.genitive()
            ),
        ));
    }
    Ok(out)
}

/// The УКТ ЗЕД headings of the vehicles that natural persons sell most often (for the warning about
/// a ФОП seller): 8703 is motor cars and other motor vehicles principally designed for the
/// transport of persons, 8711 is motorcycles (including mopeds).
pub const VEHICLE_UKTZED: &[&str] = &["8703", "8711"];

/// Whether the fixed asset is a vehicle: its card is on 105 «Транспортні засоби» (Інструкція № 291).
pub fn is_vehicle_asset(ctx: &dyn crate::posting::BoundedReads, asset: Id) -> Result<bool> {
    let Some(c) = ctx.catalog_item_opt(&asset)? else {
        return Ok(false);
    };
    Ok(c.data_draft::<crate::assets::FixedAssetData>()
        .strict()?
        .account
        .is_some_and(|a| a.as_ref().starts_with(crate::acc::VEHICLES.code())))
}

/// Whether the item is a vehicle by its code of УКТ ЗЕД ([`VEHICLE_UKTZED`]).
pub fn is_vehicle_item(ctx: &dyn crate::posting::BoundedReads, item: Id) -> Result<bool> {
    let Some(c) = ctx.catalog_item_opt(&item)? else {
        return Ok(false);
    };
    Ok(c.data_draft::<crate::core_catalogs::ItemData>()
        .strict()?
        .uktzed
        .is_some_and(|u| VEHICLE_UKTZED.iter().any(|h| u.starts_with(h))))
}

/// What a purchase buys, for the warnings about its seller ([`seller_warnings`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purchase {
    /// No rows of goods or assets: services only.
    NoGoods,
    /// Goods or assets, no vehicle among them.
    Property,
    /// A row is a vehicle by its card: an asset on 105 «Транспортні засоби», goods of УКТ ЗЕД
    /// 8703 / 8711 ([`is_vehicle_item`], [`is_vehicle_asset`]).
    WithVehicle,
}

impl Purchase {
    /// The purchase of `rows`, where `vehicle` says whether a row is a vehicle.
    pub fn of_rows<T>(rows: &[T], mut vehicle: impl FnMut(&T) -> Result<bool>) -> Result<Self> {
        let mut out = if rows.is_empty() {
            Purchase::NoGoods
        } else {
            Purchase::Property
        };
        for row in rows {
            if vehicle(row)? {
                out = Purchase::WithVehicle;
            }
        }
        Ok(out)
    }
}

/// A purchase's warnings about its seller (`purchase` is what the document buys):
///
/// * a natural person («Фізична особа») without the field «Майно фізичної особи»: the buyer of
///   movable property from a natural person is the tax agent (п. 173.3 ПКУ);
/// * a natural person who is a nonresident: the tax agent withholds 18 % (п. 173.3, 173.6 ПКУ) and
///   the military levy, which the program does not do yet, so it has to be done by hand;
/// * a ФОП selling a vehicle: if it is his personal property and not goods of his business, the
///   income is from a sale of movable property by a natural person (the wording is neutral because
///   the program cannot tell).
///
/// The codes: `engine.movable_sale_person_property_missing`,
/// `engine.movable_sale_nonresident_person`, `engine.movable_sale_fop_vehicle`.
pub fn seller_warnings(
    ctx: &dyn crate::posting::BoundedReads,
    counterparty: Option<Id>,
    counterparty_field: &str,
    header: &Row,
    purchase: Purchase,
) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    if purchase == Purchase::NoGoods || SaleStatement::of_header(header)?.is_some() {
        return Ok(out);
    }
    let Some(card) = counterparty
        .map(|cp| ctx.catalog_item_opt(&cp))
        .transpose()?
        .flatten()
    else {
        return Ok(out);
    };
    // saturate(input): `seller_warnings` reads the input of a form, a card or a draft before it is
    // saved; the generic check on save names a malformed field
    let data = card.data_draft::<CounterpartyData>().value;
    match data.kind {
        Some(CounterpartyKind::Person) => out.push(
            Notice::new(
                EngineSettlementNotice::MovableSalePersonPropertyMissing,
                "Постачальник — фізична особа: покупець рухомого майна у фізичної особи є податковим агентом і утримує з доходу продавця ПДФО і військовий збір (п. 173.3 ПКУ). Вкажіть у полі «Майно фізичної особи», що купується, — програма розрахує податки й покаже дохід у 4ДФ",
            )
            .at(PersonSaleFields::F.person_property.name()),
        ),
        Some(CounterpartyKind::Nonresident)
            if data.nonresident_kind == Some(NonresidentKind::Person) =>
        {
            out.push(
                Notice::new(
                    EngineSettlementNotice::MovableSaleNonresidentPerson,
                    format!(
                        "«{}» — фізична особа-нерезидент: покупець рухомого майна є її податковим агентом і утримує ПДФО за ставкою 18 % (п. 173.6 ПКУ) і військовий збір 5 % (п. 173.3 ПКУ, п. 16¹ підрозд. 10 розд. XX). Програма цього поки не робить: оформіть утримання ручною операцією Дт 631 Кт 641 / 642 і покажіть дохід у 4ДФ",
                        card.name
                    ),
                )
                .at(counterparty_field),
            )
        }
        Some(CounterpartyKind::Fop) if purchase == Purchase::WithVehicle => out.push(
            Notice::new(
                EngineSettlementNotice::MovableSaleFopVehicle,
                format!(
                    "«{}» — ФОП, а придбано транспортний засіб. Якщо підприємець продає особисте майно, а не товар своєї діяльності, дохід оподатковується як продаж рухомого майна фізичною особою (п. 173.1–173.3 ПКУ): оформіть продавця карткою виду «Фізична особа» — програма утримає ПДФО і військовий збір",
                    card.name
                ),
            )
            .at(counterparty_field),
        ),
        _ => {}
    }
    Ok(out)
}
