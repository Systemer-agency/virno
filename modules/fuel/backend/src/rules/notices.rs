//! The notice catalogue of the module `fuel` (the framework is `engine::notice`), registered by
//! [`super::register`]: the warnings of the waybill, the norm order and the card of a vehicle, and
//! the diagnostics of the closing check `fuel.check`.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// The chain of waybills of a vehicle is kept by the program: a waybill posted before a document
/// entered back-dated keeps the fuel and the norm it was posted with.
const CHAIN: NoticeNorm = NoticeNorm::Program {
    reason: "Подорожні листи одного ТЗ — ланцюжок: залишок пального при виїзді, норма й показник \
             одометра листа беруться з попередніх документів, тож документ, введений заднім \
             числом, робить пізніші листи неузгодженими з обліком",
};

/// What fixes a waybill out of the chain.
const REPOST: Fix = Fix::method(
    "fuel.waybill.repost",
    "Перепроведіть подорожні листи по черзі, від найранішого, з дати першого листа з розбіжністю",
);

/// Fuel above the norm without the conditional supply for VAT. The accepted method is that the
/// «Нараховувати ПЗ з ПДВ» flag is on by default, and an accountant who clears it is warned.
const FUEL_Q1: NoticeNorm = NoticeNorm::Reading;

engine::notices! {
    /// The notices of the module `fuel`.
    pub enum FuelNotice {
        /// The closing check: the fuel at the departure or the refuelling of a posted waybill
        /// differs from what the chain of the vehicle gives now.
        TankMismatch = "fuel.fuel_tank_mismatch" => NoticeSpec {
            label: "Залишок у баку за подорожнім листом не збігається з обліком",
            kind: NoticeKind::Error,
            condition: "Залишок пального при виїзді чи заправлена кількість проведеного \
                        подорожнього листа місяця відрізняється від розрахованих зараз за \
                        попередніми документами того самого бака",
            norm: CHAIN,
            fix: REPOST,
        },
        /// The closing check: the norm of a posted waybill differs from the one of the order in
        /// force now.
        NormChanged = "fuel.fuel_norm_changed" => NoticeSpec {
            label: "Норму подорожнього листа розраховано не за чинним наказом",
            kind: NoticeKind::Warning,
            condition: "Норма витрати, базова норма чи розрахунок норми проведеного подорожнього \
                        листа місяця відрізняються від розрахованих зараз за наказом про норми, \
                        чинним на дату листа",
            norm: CHAIN,
            fix: REPOST,
        },
        /// The closing check: the odometer at the departure is below the reading on return of the
        /// previous waybill, that is, a back-dated waybill was inserted into the chain.
        OdometerBack = "fuel.fuel_odometer_back" => NoticeSpec {
            label: "Показник одометра при виїзді менший, ніж у попередньому листі",
            kind: NoticeKind::Error,
            condition: "Показник одометра при виїзді проведеного подорожнього листа місяця менший \
                        за показник при поверненні в попередньому листі того самого ТЗ",
            norm: CHAIN,
            fix: Fix::field(
                "fuel.waybill",
                "odometerOut",
                "Виправте показники одометра в листах і перепроведіть їх",
            ),
        },
        /// The odometer at the departure is above the reading on return of the previous waybill:
        /// there is a mileage between waybills that no waybill covers. The waybill warns on posting
        /// and the closing check reports it for the waybills of the month, both with one comparison
        /// of the odometer readings in the chain.
        OdometerGap = "fuel.fuel_odometer_gap" => NoticeSpec {
            label: "Пробіг між подорожніми листами не облікований",
            kind: NoticeKind::Warning,
            condition: "Показник одометра при виїзді подорожнього листа більший за показник при \
                        поверненні в попередньому листі того самого ТЗ (або за показник на \
                        початок обліку)",
            norm: CHAIN,
            fix: Fix::document(
                "fuel.waybill",
                "Введіть пропущений подорожній лист або поясніть розрив",
            ),
        },
        /// The odometer at the return is above the departure of the next waybill of the vehicle.
        OdometerAboveNext = "fuel.waybill_odometer_above_next" => NoticeSpec {
            label: "Показник одометра при поверненні більший, ніж у наступному листі",
            kind: NoticeKind::Warning,
            condition: "Показник одометра при поверненні подорожнього листа більший за показник \
                        при виїзді в наступному листі того самого ТЗ",
            norm: CHAIN,
            fix: Fix::field(
                "fuel.waybill",
                "odometerIn",
                "Перевірте показник одометра при поверненні в цьому листі і при виїзді в наступному",
            ),
        },
        /// The closing check: a VAT payer has fuel above the norm with neither the conditional
        /// supply of VAT nor a justification. This is an informational notice to check the
        /// justification.
        OverNormNoVatClosing = "fuel.fuel_over_norm_no_vat" => NoticeSpec {
            label: "Перевитрата пального без податкових зобов'язань з ПДВ",
            kind: NoticeKind::Info,
            condition: "У проведеному подорожньому листі місяця платника ПДВ є перевитрата \
                        пального понад норму, перевитрату не обґрунтовано, а позначку \
                        «Нараховувати ПЗ з ПДВ» знято",
            norm: FUEL_Q1,
            fix: Fix::field(
                "fuel.waybill",
                "overNormReason",
                "Перевірте обґрунтування перевитрати",
            ),
        },
        /// The same fuel above the norm on the posting of the waybill: a warning.
        OverNormNoVat = "fuel.waybill_over_norm_no_vat" => NoticeSpec {
            label: "Перевитрата пального без нарахування ПЗ з ПДВ",
            kind: NoticeKind::Warning,
            condition: "Подорожній лист платника ПДВ має перевитрату пального понад норму, \
                        перевитрату не обґрунтовано, а позначку «Нараховувати ПЗ з ПДВ» знято",
            norm: FUEL_Q1,
            fix: Fix::field(
                "fuel.waybill",
                "conditionalSupply",
                "Обґрунтуйте перевитрату наказом або позначте «Нараховувати ПЗ з ПДВ»",
            ),
        },
        /// The closing check: a waybill of the month is a draft.
        Unposted = "fuel.fuel_unposted" => NoticeSpec {
            label: "Подорожній лист не проведено",
            kind: NoticeKind::Warning,
            condition: "Подорожній лист з датою в місяці закриття збережено, але не проведено і не \
                        позначено на вилучення",
            norm: NoticeNorm::Program {
                reason: "Пальне за непроведеним листом не списано, тож залишок у баку й витрати \
                         місяця завищено",
            },
            fix: Fix::method(
                "doc.post",
                "Проведіть лист або позначте його на вилучення",
            ),
        },
        /// A coefficient of a norm order outside the limits the МР recommend.
        CoefficientOutside = "fuel.norm_coefficient_outside" => NoticeSpec {
            label: "Коефіцієнт наказу поза рекомендованими межами",
            kind: NoticeKind::Warning,
            condition: "Відсоток коефіцієнта в наказі про норми витрат палива виходить за межі, \
                        які методичні рекомендації радять для цього коефіцієнта й типу ТЗ",
            norm: NoticeNorm::law(
                "Методичні рекомендації щодо встановлення норм витрат палива ДП «ДержавтотрансНДІпроект», ред. 1 від 17.11.2023",
                "п. 3.5.8",
            ),
            fix: Fix::field(
                "fuel.norm_order",
                "coefficients.percent",
                "Перевірте відсоток коефіцієнта: значення встановлює наказ підприємства, межі МР рекомендаційні",
            ),
        },
        /// A transport work norm of a norm order above the limit for its date.
        TransportNormAboveLimit = "fuel.norm_transport_above_limit" => NoticeSpec {
            label: "Норма на транспортну роботу більша за граничну",
            kind: NoticeKind::Warning,
            condition: "Норма витрати палива на транспортну роботу (Hw) у місті чи за його межами \
                        в наказі про норми більша за граничну для виду пального на дату наказу",
            norm: NoticeNorm::law(
                "Норми витрат палива і мастильних матеріалів на автомобільному транспорті, наказ Мінтрансу від 10.02.1998 № 43 (до 01.11.2023); методичні рекомендації ДП «ДержавтотрансНДІпроект»",
                "п. 1.3",
            ),
            fix: Fix::field(
                "fuel.norm_order",
                "norms.transportNorm",
                "Перевірте норму на транспортну роботу в наказі",
            ),
        },
        /// The card of a vehicle: its fuel is kept on an account other than 203.
        VehicleFuelAccount = "fuel.vehicle_fuel_account" => NoticeSpec {
            label: "Пальне ТЗ обліковують не на рахунку 203",
            kind: NoticeKind::Warning,
            condition: "У картці ТЗ з обліком пального вказано пальне, у картці якого рахунок \
                        запасу не 203 «Паливо» або не вказаний",
            norm: NoticeNorm::law(
                "Інструкція про застосування Плану рахунків, наказ Мінфіну від 30.11.1999 № 291",
                "субрахунок 203",
            ),
            fix: Fix::field(
                "item",
                "stockAccount",
                "Вкажіть у картці пального рахунок запасу 203 «Паливо» або оберіть інше пальне",
            ),
        },
        /// The card of a vehicle has no tank: its waybill will not be posted.
        VehicleTankMissing = "fuel.vehicle_tank_missing" => NoticeSpec {
            label: "У картці ТЗ не вказано бак",
            kind: NoticeKind::Warning,
            condition: "У картці ТЗ з обліком пального не вказано бак",
            norm: NoticeNorm::Program {
                reason: "Пальне ТЗ обліковують на складі виду «Бак ТЗ»: без бака подорожній лист \
                         цього ТЗ не проведеться",
            },
            fix: Fix::method(
                "fuel.tank.create",
                "Створіть бак у картці ТЗ або оберіть склад виду «Бак ТЗ»",
            ),
        },
        /// The norm of a trip was asked for a date on which no norm order is in force for the
        /// vehicle (the panel «Розрахунок норми» of the waybill form), so there is nothing to
        /// compute it from.
        NormOrderMissing = "fuel.norm_order_missing" => NoticeSpec {
            label: "Немає чинного наказу про норми витрат палива",
            kind: NoticeKind::Warning,
            condition: "Норму поїздки розраховують на дату, на яку для ТЗ немає проведеного наказу \
                        про норми витрат палива",
            norm: NoticeNorm::Program {
                reason: "Норму витрати палива ТЗ встановлює наказ підприємства: без чинного наказу \
                         програмі немає з чого розрахувати норму поїздки",
            },
            fix: Fix::document(
                "fuel.norm_order",
                "Проведіть наказ про норми витрат палива для ТЗ датою не пізніше дати поїздки",
            ),
        },
        /// A route segment of the norm of a trip has no mileage, so it is left out of the norm.
        RouteMileageNotPositive = "fuel.route_mileage_not_positive" => NoticeSpec {
            label: "Пробіг ділянки маршруту не більший за нуль",
            kind: NoticeKind::Warning,
            condition: "Ділянка маршруту з обраним видом має пробіг, не більший за нуль: її не \
                        враховано в нормі поїздки",
            norm: NoticeNorm::Program {
                reason: "Норму поїздки рахують з пробігу ділянок маршруту: ділянка без пробігу \
                         норми не дає",
            },
            fix: Fix::field(
                "fuel.waybill",
                "routes.km",
                "Вкажіть пробіг ділянки маршруту в подорожньому листі",
            ),
        },
    }
}
