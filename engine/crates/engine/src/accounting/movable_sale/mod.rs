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
//! **A nonresident seller** (п. 173.6: «оподатковується згідно з цією статтею в порядку,
//! встановленому для резидентів, за ставкою, визначеною у пункті 167.1»). The norm can be read two
//! ways, so the option [`NonresidentMovableSale`] of the accounting policy decides
//! ([`nonresident_rates`]): by default 18 % and the military levy of every sale of any movable
//! property, whatever the order of the sale, the term of the ownership and the inheritance; or the
//! relief of п. 173.2 on the terms of a resident, and 18 % in every other case (there is no 5 % for a
//! nonresident). With the mark «Міжнародний договір» and the residence certificate (п. 3.2, 103.2,
//! 103.4, 103.10) no ПДФО is withheld; the military levy is, since the tax authority reads the
//! treaties as not covering it (ЗІР 103.02 № 43401: a position, not a norm). Whether the treaty with
//! the seller's country gives the taxation of the sale to the country of residence is
//! **(unverified)**: the accountant decides.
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
//! * Дт 631 (632 for a nonresident) Кт 641 «ПДФО»: the ПДФО of the seller;
//! * Дт 631 (632) Кт 642 «Військовий збір»: the military levy;
//!
//! so the debt to the seller on 631 (632) is the price less the taxes, and the payment settles it.

pub mod income;
pub mod notices;
pub mod rule;

pub use notices::{Purchase, seller_warnings};

use crate::meta::Condition;
use kernel::{Amount, Date, Days, Id, Percent, Rounding};

use crate::GlEntry;
use crate::Row;
use crate::accounting::catalogs::CountryCatalog;
use crate::accounting::norms::keys::{
    self, MILITARY_LEVY_RATE, Norm, NormSwitch, NotInForce, PDFO_RATE,
};
use crate::accounting::policy::{NonresidentMovableSale, PolicyReadExt, TaxOptions};
use crate::core_catalogs::{CounterpartyData, CounterpartyKind, NonresidentKind};
use crate::error::{FieldError, Result};
use crate::kinds::Tax;
use crate::kinds::{Contract, Counterparty};
use crate::norms::NormGroup;
use crate::posting::PostingReads;
use crate::typed::{Code, DocFields, FieldEnum, FieldSet, Ref, TypedRow};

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

/// The fine for a tax agent that did not withhold the tax of an income, of the tax not withheld
/// (п. 125¹.1 ПКУ, since 01.01.2021), named by the warning about the relief of a nonresident seller.
pub const NOT_WITHHELD_FINE_RATE: Norm<Percent, NotInForce> = Norm::rate(
    keys::def(
        "tax_agent_not_withheld_fine_rate",
        "Штраф податкового агента за неутриманий податок, частка податку (п. 125¹.1 ПКУ)",
        crate::accounting::norms::NUMBER,
        None,
    )
    .group(NormGroup::Payroll),
)
.or_not_in_force();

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
    NOT_WITHHELD_FINE_RATE.def(),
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
#[expect(
    clippy::struct_excessive_bools,
    reason = "marks of the seller's statement and two hidden ones: each is a separate field of the form"
)]
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PersonSaleFields {
    /// The supplier is a natural person, not an entrepreneur (set by [`fill`]).
    #[field(label = "Постачальник — фізична особа", read_only, hidden)]
    pub seller_person: bool,
    /// The natural person is a nonresident (set by [`fill`]): the mark of a treaty is shown.
    #[field(label = "Продавець — нерезидент", read_only, hidden)]
    pub seller_nonresident: bool,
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
    /// The ПДФО is not withheld under a treaty of Ukraine (п. 3.2, 103.2 ПКУ).
    #[field(
        label = "Міжнародний договір (ст. 103 ПКУ)",
        hint = "Продавець подав довідку про резидентство країни, з якою Україна має договір про уникнення подвійного оподаткування, і договір віддає право оподатковувати дохід від продажу рухомого майна країні резидентства: ПДФО не утримується, військовий збір утримується",
        visible_when(Condition::field_in(Self::F.seller_nonresident, &["true"]))
    )]
    pub treaty_exemption: bool,
    #[field(
        label = "Країна довідки про резидентство",
        max_length(3),
        hint = "Код країни: F4 — вибір і пошук за назвою",
        visible_when(Condition::field_in(Self::F.treaty_exemption, &["true"]))
    )]
    pub residence_certificate_country: Option<Code<CountryCatalog>>,
    #[field(
        label = "Дата довідки про резидентство",
        visible_when(Condition::field_in(Self::F.treaty_exemption, &["true"]))
    )]
    pub residence_certificate_date: Option<Date>,
    /// The seller paid the taxes of the sale himself (for a notary, a service centre of the МВС):
    /// it changes no amount, the tax agent withholds all the same (п. 173.3, пп. 168.1.1 ПКУ).
    #[field(
        label = "Продавець сам сплатив податки",
        hint = "Довідково: сум документа позначка не змінює — підприємство однаково утримує податки як податковий агент (п. 173.3 ПКУ)",
        visible_when(Condition::field_in(Self::F.person_property, ANY))
    )]
    pub seller_paid_taxes: bool,
    #[field(
        label = "Дата платежу продавця",
        visible_when(Condition::field_in(Self::F.seller_paid_taxes, &["true"]))
    )]
    pub seller_tax_payment_date: Option<Date>,
    #[field(
        label = "Номер платежу продавця",
        visible_when(Condition::field_in(Self::F.seller_paid_taxes, &["true"]))
    )]
    pub seller_tax_payment_number: Option<String>,
    #[field(
        label = "Сплачено продавцем ПДФО",
        visible_when(Condition::field_in(Self::F.seller_paid_taxes, &["true"]))
    )]
    pub seller_paid_pdfo: Option<Amount>,
    #[field(
        label = "Сплачено продавцем військового збору",
        visible_when(Condition::field_in(Self::F.seller_paid_taxes, &["true"]))
    )]
    pub seller_paid_military_levy: Option<Amount>,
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
        hint = "Легковий автомобіль, мотоцикл, мопед: перший продаж у році — 0, другий — 5 %, третій і наступні — 5 %, з 23.05.2020 — 18 %, з 01.01.2027 менше 183 днів у власності — 18 %; інший транспортний засіб — 5 %, з 23.05.2020 третій і наступні продажі — 18 %; інше майно — 5 %; нерезидент — 18 % (п. 167.1, 167.2, 173.1, 173.2, 173.6 ПКУ)",
        visible_when(Condition::field_in(Self::F.person_property, ANY))
    )]
    pub seller_pdfo_rate: Option<Percent>,
    #[field(
        label = "ПДФО продавця",
        read_only,
        computed,
        hint = "Утримується з доходу продавця: Дт 631 (632 — нерезидент) Кт 641",
        visible_when(Condition::field_in(Self::F.person_property, ANY))
    )]
    pub seller_pdfo: Option<Amount>,
    #[field(
        label = "Військовий збір продавця",
        read_only,
        computed,
        hint = "5 % доходу, що оподатковується ПДФО (п. 16¹ підрозд. 10 розд. XX ПКУ): Дт 631 (632 — нерезидент) Кт 642",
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
            seller_nonresident: false,
            person_property: None,
            sale_order: None,
            vehicle_registered_on: None,
            inherited: false,
            market_value: None,
            treaty_exemption: false,
            residence_certificate_country: None,
            residence_certificate_date: None,
            seller_paid_taxes: false,
            seller_tax_payment_date: None,
            seller_tax_payment_number: None,
            seller_paid_pdfo: None,
            seller_paid_military_levy: None,
            seller_income: None,
            seller_pdfo_rate: None,
            seller_pdfo: None,
            seller_military_levy: None,
            seller_net: None,
        }
    }
}

/// The fields the accountant states about the seller, in the order of the form: the group
/// «Продавець — фізична особа» of every document with
/// [`Cap::PersonPropertyPurchase`](crate::Cap).
pub const STATEMENT_FACET: &[&str] = &[
    PersonSaleFields::F.person_property.name(),
    PersonSaleFields::F.sale_order.name(),
    PersonSaleFields::F.vehicle_registered_on.name(),
    PersonSaleFields::F.inherited.name(),
    PersonSaleFields::F.market_value.name(),
    PersonSaleFields::F.treaty_exemption.name(),
    PersonSaleFields::F.residence_certificate_country.name(),
    PersonSaleFields::F.residence_certificate_date.name(),
];

/// The fields about the taxes the seller paid himself: the group «Продавець сплатив податки» after
/// [`STATEMENT_FACET`].
pub const PAID_HIMSELF_FACET: &[&str] = &[
    PersonSaleFields::F.seller_paid_taxes.name(),
    PersonSaleFields::F.seller_tax_payment_date.name(),
    PersonSaleFields::F.seller_tax_payment_number.name(),
    PersonSaleFields::F.seller_paid_pdfo.name(),
    PersonSaleFields::F.seller_paid_military_levy.name(),
];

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
    /// The mark «Міжнародний договір (ст. 103 ПКУ)» of a nonresident seller.
    pub treaty: bool,
}

/// The seller of movable property as п. 173 ПКУ taxes him: a natural person who is not an
/// entrepreneur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seller {
    /// п. 173.1, 173.2 ПКУ.
    Resident,
    /// п. 173.6 ПКУ, read by the option of the accounting policy on the date of the purchase.
    Nonresident(NonresidentMovableSale),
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
            treaty: f.treaty_exemption == Some(true),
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

/// What the statement lacks for the rates of a sale by `seller` on `date`. The rates of a
/// nonresident depend on the statement only under [`NonresidentMovableSale::ResidentRelief`], for a
/// passenger car, a motorcycle or a moped: the order decides whether the relief applies, and the term
/// of the ownership, once in force, only for the first sale.
pub fn incomplete(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    s: &SaleStatement,
    seller: Seller,
) -> Result<Vec<Incomplete>> {
    match seller {
        Seller::Resident => resident_incomplete(ctx, date, s),
        Seller::Nonresident(NonresidentMovableSale::ResidentRelief)
            if s.property.is_light_vehicle() =>
        {
            match s.order {
                Some(SaleOrder::Second | SaleOrder::ThirdOrLater) => Ok(Vec::new()),
                None | Some(SaleOrder::First) => resident_incomplete(ctx, date, s),
            }
        }
        Seller::Nonresident(_) => Ok(Vec::new()),
    }
}

/// What the statement of a resident lacks for the rates on `date` (empty if it is complete): the order of the
/// sale for a passenger car, a motorcycle or a moped, and for another vehicle while
/// [`THIRD_SALE_GENERAL_RATE`] is in force (the third and later sales «або іншого транспортного
/// засобу»); the state registration date of a vehicle that was not inherited, while the ownership
/// term is in force.
fn resident_incomplete(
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

/// The rates of ПДФО and the military levy for the sale by `seller` on `date` (see the module
/// documentation).
pub fn rates(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    s: &SaleStatement,
    seller: Seller,
) -> Result<std::result::Result<(Percent, Percent), Incomplete>> {
    if let Some(first) = incomplete(ctx, date, s, seller)?.first() {
        return Ok(Err(*first));
    }
    Ok(Ok(match seller {
        Seller::Resident => resident_rates(ctx, date, s)?,
        Seller::Nonresident(reading) => nonresident_rates(ctx, date, s, reading)?,
    }))
}

/// The rate of п. 167.1 ПКУ: 18 % from 01.01.2016. Before that there were two rates with a threshold
/// of ten minimum wages, a different form of the norm that the program does not compute.
fn general_rate(ctx: &dyn crate::posting::BoundedReads, date: Date) -> Result<Percent> {
    PDFO_RATE
        .on(ctx, date)?
        .ok_or_else(|| crate::error::Error::business(keys::PDFO_RATE_BEFORE_2016))
}

/// The military levy of an income that is taxed: nothing before 03.08.2014, when the levy did not
/// exist (п. 16¹ підрозд. 10 розд. XX ПКУ, Закон № 1621-VII; the norm is not in force).
fn levy_rate(ctx: &dyn crate::posting::BoundedReads, date: Date) -> Result<Percent> {
    Ok(match MILITARY_LEVY_RATE.on(ctx, date)? {
        Some(rate) => rate,
        None => Percent::ZERO,
    })
}

/// Fewer days of the ownership than [`MIN_OWNERSHIP_DAYS`] (from 01.01.2027), not inherited.
fn short_ownership(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    s: &SaleStatement,
) -> Result<bool> {
    let min = MIN_OWNERSHIP_DAYS.on(ctx, date)?;
    Ok(
        match (s.property.is_vehicle(), min, s.vehicle_registered_on) {
            (true, Some(min), Some(r)) if !s.inherited => (date - r).num_days() < min.get(),
            _ => false,
        },
    )
}

/// Whether the first sale of a year bears no tax for a nonresident as for a resident (п. 173.2
/// ПКУ): the reading [`NonresidentMovableSale::ResidentRelief`] of п. 173.6.
fn relief_applies(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    s: &SaleStatement,
) -> Result<bool> {
    Ok(s.property.is_light_vehicle()
        && s.order == Some(SaleOrder::First)
        && FIRST_SALE_EXEMPT.in_force(ctx, date)?
        && !short_ownership(ctx, date, s)?)
}

/// The rates of a nonresident's sale (п. 173.6 ПКУ) by the reading the policy chose. The relief
/// comes first: income that is not taxed bears neither tax nor levy (пп. 1.7 п. 16¹), so a treaty,
/// a second ground not to withhold the ПДФО, adds nothing to it. Where the income is taxed, the mark
/// of a treaty takes the ПДФО away and leaves the military levy.
fn nonresident_rates(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    s: &SaleStatement,
    reading: NonresidentMovableSale,
) -> Result<(Percent, Percent)> {
    if reading == NonresidentMovableSale::ResidentRelief && relief_applies(ctx, date, s)? {
        return Ok((Percent::ZERO, Percent::ZERO));
    }
    let pdfo = if s.treaty {
        Percent::ZERO
    } else {
        general_rate(ctx, date)?
    };
    Ok((pdfo, levy_rate(ctx, date)?))
}

/// The rates of a resident's sale (п. 173.1, 173.2 ПКУ).
fn resident_rates(
    ctx: &dyn crate::posting::BoundedReads,
    date: Date,
    s: &SaleStatement,
) -> Result<(Percent, Percent)> {
    let short = short_ownership(ctx, date, s)?;
    let order = s.order;
    let general = || general_rate(ctx, date);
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
    // Income that is not taxed bears no levy (пп. 1.7 п. 16¹ підрозд. 10 розд. XX ПКУ).
    let levy = if pdfo.is_zero() {
        Percent::ZERO
    } else {
        levy_rate(ctx, date)?
    };
    Ok((pdfo, levy))
}

/// Whether the card is of a natural person who is not an entrepreneur, and whether he is a resident:
/// `None` for a legal entity, a ФОП and a nonresident business.
fn person_kind(
    kind: Option<CounterpartyKind>,
    nonresident: Option<NonresidentKind>,
) -> Option<bool> {
    match kind {
        Some(CounterpartyKind::Person) => Some(true),
        Some(CounterpartyKind::Nonresident) if nonresident == Some(NonresidentKind::Person) => {
            Some(false)
        }
        _ => None,
    }
}

/// The seller of a purchase of `org` on `date`, if the counterparty is a natural person who is not
/// an entrepreneur: the card of kind «Фізична особа», or «Нерезидент» with «Вид нерезидента»
/// «Фізична особа». For a nonresident it reads the option of the accounting policy on `date`.
pub fn seller_of(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: Date,
    counterparty: Option<Ref<Counterparty>>,
) -> Result<Option<Seller>> {
    let Some(card) = counterparty
        .map(|cp| ctx.catalog_item_opt(&cp.id()))
        .transpose()?
        .flatten()
    else {
        return Ok(None);
    };
    let data = card.data_draft::<CounterpartyData>().strict()?;
    Ok(match person_kind(data.kind, data.nonresident_kind) {
        Some(true) => Some(Seller::Resident),
        Some(false) => {
            let policy = ctx.policy(org, date)?.section::<TaxOptions>()?;
            Some(Seller::Nonresident(policy.nonresident_movable_sale))
        }
        None => None,
    })
}

/// The taxes that a purchase at `price` withholds: `None` if the header has no movable property of
/// a natural person or the supplier is not a natural person; `Err` if the statement is incomplete.
pub fn withholding(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: Date,
    counterparty: Option<Ref<Counterparty>>,
    header: &Row,
    price: Amount,
) -> Result<Option<std::result::Result<Withholding, Incomplete>>> {
    let Some(s) = SaleStatement::of_header(header)? else {
        return Ok(None);
    };
    let Some(seller) = seller_of(ctx, org, date, counterparty)? else {
        return Ok(None);
    };
    let income = s.income(price);
    Ok(Some(rates(ctx, date, &s, seller)?.map(|(pr, mr)| {
        Withholding {
            price,
            income,
            pdfo_rate: pr,
            pdfo: income.percent(pr, Rounding::Kopeck),
            military_levy_rate: mr,
            military_levy: income.percent(mr, Rounding::Kopeck),
        }
    })))
}

/// Fills a header's [`PersonSaleFields`]: the flag of a natural person and the taxes computed on
/// the price (blank while the statement is incomplete). The statement of a supplier that is not a
/// natural person is cleared, so changing the supplier leaves no stale choice; so are the details
/// under a mark that is not set.
pub fn fill(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: Date,
    counterparty: Option<Ref<Counterparty>>,
    header: &mut Row,
    price: Amount,
) -> Result<()> {
    let f = PersonSaleFields::F;
    let seller = seller_of(ctx, org, date, counterparty)?;
    let person = seller.is_some();
    let nonresident = matches!(seller, Some(Seller::Nonresident(_)));
    // With `write`, a blank flag adds no key to a header that does not have it, so the headers of
    // other suppliers stay as they were.
    header.write(f.seller_person, person);
    header.write(f.seller_nonresident, nonresident);
    if !person {
        header.unset(f.person_property);
        header.unset(f.sale_order);
        header.unset(f.vehicle_registered_on);
        header.unset(f.inherited);
        header.unset(f.market_value);
        header.unset(f.seller_paid_taxes);
    }
    if !nonresident {
        header.unset(f.treaty_exemption);
    }
    if header.read(f.treaty_exemption)? != Some(true) {
        header.unset(f.residence_certificate_country);
        header.unset(f.residence_certificate_date);
    }
    if header.read(f.seller_paid_taxes)? != Some(true) {
        header.unset(f.seller_tax_payment_date);
        header.unset(f.seller_tax_payment_number);
        header.unset(f.seller_paid_pdfo);
        header.unset(f.seller_paid_military_levy);
    }
    let w = match withholding(ctx, org, date, counterparty, header, price)? {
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
    org: &Id,
    date: Date,
    (counterparty, counterparty_field): (Option<Ref<Counterparty>>, &str),
    header: &Row,
    (rows, rows_field): (usize, &str),
) -> Result<Vec<FieldError>> {
    let mut out = Vec::new();
    let Some(s) = SaleStatement::of_header(header)? else {
        return Ok(out);
    };
    let f = PersonSaleFields::F;
    let Some(card) = counterparty
        .map(|cp| ctx.catalog_item_opt(&cp.id()))
        .transpose()?
        .flatten()
    else {
        return Ok(out);
    };
    // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    let data = card.data_draft::<CounterpartyData>().value;
    if person_kind(data.kind, data.nonresident_kind).is_none() {
        out.push(FieldError::new(
            f.person_property.name(),
            format!(
                "Податок з доходу від продажу {} покупець утримує, коли продавець — фізична особа (картка контрагента виду «Фізична особа» або «Нерезидент» з видом нерезидента «Фізична особа», п. 173.3 ПКУ); «{}» — інший вид контрагента. Очистьте поле «Майно фізичної особи» або оберіть картку фізичної особи",
                s.property.genitive(),
                card.name
            ),
        ));
        return Ok(out);
    }
    let Some(seller) = seller_of(ctx, org, date, counterparty)? else {
        return Ok(out);
    };
    if s.property.is_vehicle() && rows != 1 {
        out.push(FieldError::new(
            rows_field,
            format!(
                "Документ придбання {} у фізичної особи містить один рядок — цей транспортний засіб: черговість продажу й строк володіння продавець указує для кожного продажу окремо (п. 173.2, 173.3 ПКУ). Інше майно оформіть окремим документом",
                s.property.genitive()
            ),
        ));
    }
    for e in incomplete(ctx, date, &s, seller)? {
        let (field, message) = e.field_message();
        out.push(FieldError::new(field, message));
    }
    if matches!(seller, Seller::Nonresident(_)) && s.treaty {
        // «Підставою для звільнення … є подання нерезидентом … довідки» (п. 103.4); without it the
        // income is taxed by the law of Ukraine (п. 103.10).
        let stated = PersonSaleFields::read_draft(header).strict()?;
        for (field, missing) in [
            (
                f.residence_certificate_country.name(),
                stated.residence_certificate_country.is_none(),
            ),
            (
                f.residence_certificate_date.name(),
                stated.residence_certificate_date.is_none(),
            ),
        ] {
            if missing {
                out.push(FieldError::new(
                    field,
                    "Вкажіть країну й дату довідки про резидентство: без неї звільнення за міжнародним договором немає, і ПДФО утримується (п. 103.4, 103.10 ПКУ)",
                ));
            }
        }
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
