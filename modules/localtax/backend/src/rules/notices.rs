//! The `localtax` module's notice catalogue (the frame is `engine::notice`), registered by
//! [`super::register`]: the remarks of the closing step `localtax.local_taxes`; the warnings of the
//! water rent and environmental tax calculations and of the land plot and territorial community
//! cards; and the remarks of the land payment and property tax return packages.
//!
//! A missing council rate for a month is the rule `localtax.rate_present` (the rule registry), not
//! a notice of this catalogue.

use engine::core_catalogs::VEHICLE;
use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

use crate::model::catalogs::{COMMUNITY, LAND_PLOT, WATER_SOURCE};

const PKU: &str = "Податковий кодекс України";

engine::notices! {
    /// The notices of the module `localtax`.
    pub enum LocaltaxNotice {
        /// A plot with no НГО (neither from an extract nor from the region's arable land) or no
        /// indexation coefficient for a year in the chain: the month's land payment is not
        /// computed, and the closing stops.
        NgoMissing = "localtax.ngo_missing" => NoticeSpec {
            label: "Немає нормативної грошової оцінки ділянки",
            kind: NoticeKind::Error,
            condition: "Ділянка оподатковується в місяці, а для неї немає НГО (ні з витягу, ні \
                        ріллі по області) або коефіцієнта індексації НГО на рік",
            norm: NoticeNorm::law(PKU, "ст. 271, 277, 289"),
            fix: Fix::catalog(
                LAND_PLOT,
                "Вкажіть у картці ділянки НГО з витягу або додайте коефіцієнт індексації НГО на рік у «Нормах законодавства»",
            ),
        },
        /// A month before 2015 with an object of real estate owned in it: the program does not
        /// compute the property tax of those years.
        PropertyNotComputed = "localtax.property_not_computed" => NoticeSpec {
            label: "Податок на нерухоме майно до 2015 року не розраховано",
            kind: NoticeKind::Warning,
            condition: "Місяць закриття — до 01.01.2015, а в організації є об'єкт нерухомості, \
                        яким вона володіє в цьому місяці",
            norm: NoticeNorm::law(PKU, "ст. 265, п. 265.5 (у ред. до Закону № 71-VIII)"),
            fix: Fix::document(
                "manual_operation",
                "Розрахуйте податок на нерухоме майно за цей місяць поза програмою і відобразіть його ручною операцією",
            ),
        },
        /// A car under five years old with no Ministry of Economy list mark for the year: the
        /// transport tax is not accrued.
        LuxuryUnknown = "localtax.luxury_unknown" => NoticeSpec {
            label: "Автомобіль не позначено в переліку Мінекономіки",
            kind: NoticeKind::Warning,
            condition: "Легковий автомобіль молодший за п'ять років, а в його картці на рік \
                        закриття не позначено, чи є він у переліку Мінекономіки",
            norm: NoticeNorm::law(PKU, "пп. 267.2.1"),
            fix: Fix::catalog(
                VEHICLE,
                "Перевірте перелік Мінекономіки на рік і позначте в картці автомобіля «є в переліку» або «немає»",
            ),
        },
        /// The 0,3 coefficient for housing and utility services is applied to the whole volume of a
        /// source with a code 4.x.x, but from 01.01.2022 it applies only within the technological
        /// standards of drinking water.
        WaterHousingBeyondNormatives = "localtax.water_housing_beyond_normatives" => NoticeSpec {
            label: "Коефіцієнт 0,3 застосовано до всього обсягу",
            kind: NoticeKind::Warning,
            condition: "Розрахунок рентної плати за воду датою з 01.01.2022 за джерелом з кодом \
                        4.x.x, до якого застосовано коефіцієнт 0,3 житлово-комунальних послуг",
            norm: NoticeNorm::law(PKU, "п. 255.7 (у ред. Закону № 1914-IX)"),
            fix: Fix::document(
                "localtax.water_rent_calc",
                "Внесіть обсяг понад технологічні нормативи окремим розрахунком за джерелом з кодом 1.x.x",
            ),
        },
        /// A limit set by an integrated environmental permit before 08.08.2025, when it is not
        /// yet a basis of a limit: the whole volume is over the limit.
        WaterIntegratedPermitNotInForce = "localtax.water_integrated_permit_not_in_force" => NoticeSpec {
            label: "Інтегрований довкіллєвий дозвіл ще не підстава ліміту",
            kind: NoticeKind::Warning,
            condition: "Розрахунок рентної плати за воду датою до 08.08.2025 за джерелом, ліміт \
                        якого встановлено інтегрованим довкіллєвим дозволом",
            norm: NoticeNorm::law(PKU, "пп. 255.11.15 (у ред. Закону № 4536-IX)"),
            fix: Fix::catalog(
                WATER_SOURCE,
                "Перевірте в картці джерела дозвіл, яким встановлено ліміт на дату розрахунку",
            ),
        },
        /// The emissions of CO2 from the start of the year do not exceed the threshold: no
        /// ecological tax on them.
        Co2WithinThreshold = "localtax.co2_within_threshold" => NoticeSpec {
            label: "Викиди двоокису вуглецю в межах неоподатковуваного обсягу",
            kind: NoticeKind::Info,
            condition: "Викиди двоокису вуглецю з початку року разом із рядком розрахунку не \
                        перевищують неоподатковуваного обсягу на рік",
            norm: NoticeNorm::law(PKU, "п. 240.7, 242.4"),
            fix: Fix::Informational,
        },
        /// The rent of a plot is below the land tax of it (пп. 288.5.1 ПКУ): on the card of the
        /// plot and in the declaration of the rent.
        LeaseRateBelowTax = "localtax.lease_rate_below_tax" => NoticeSpec {
            label: "Орендна плата менша за земельний податок",
            kind: NoticeKind::Warning,
            condition: "Ставка орендної плати ділянки в оренді менша за ставку земельного податку \
                        для цієї ділянки на дату",
            norm: NoticeNorm::law(PKU, "пп. 288.5.1"),
            fix: Fix::field(
                LAND_PLOT,
                "leaseRate",
                "Перевірте ставку орендної плати за договором оренди: вона не може бути меншою за земельний податок",
            ),
        },
        /// A rate of the land tax of a community before 2015, when the Code set the rates: the
        /// row is accepted, its limit is not checked.
        LandRateBefore2015 = "localtax.land_rate_before_2015" => NoticeSpec {
            label: "Ставка земельного податку до 2015 року",
            kind: NoticeKind::Warning,
            condition: "Рядок ставок плати за землю громади діє з дати до 01.01.2015, коли меж \
                        ставок ради ще не було",
            norm: NoticeNorm::law(PKU, "ст. 272–280 (у ред. до Закону № 71-VIII)"),
            fix: Fix::field(
                COMMUNITY,
                "landRates.rate",
                "Укажіть у рядку ставку Податкового кодексу для цієї ділянки на той рік",
            ),
        },
        /// The self-correction fine (рядок 7) of a clarifying property tax return counts only the
        /// quarters whose payment deadline has passed (п. 50.1 ПКУ); the answer of ЗІР 106.07
        /// № 41148 counts all of them.
        SelfCorrectionFineDueQuarters = "localtax.self_correction_fine_due_quarters" => NoticeSpec {
            label: "Штраф самостійного виправлення — лише за квартали, строк сплати яких минув",
            kind: NoticeKind::Info,
            condition: "Уточнююча декларація з податку на нерухоме майно має недоплату за \
                        квартали, строк сплати авансового внеску яких на день подання ще не настав",
            norm: NoticeNorm::law(PKU, "п. 50.1"),
            fix: Fix::Informational,
        },
        /// A «звітна нова» return built after the annual return's last filing day when a return of
        /// the same community is already filed: the tax authority expects a clarifying one.
        NewAfterDeadline = "localtax.new_after_deadline" => NoticeSpec {
            label: "«Звітна нова» декларація після граничного строку річної",
            kind: NoticeKind::Warning,
            condition: "Декларацію «звітна нова» будують після граничного строку подання річної, \
                        коли за цією громадою й видом плати річну вже подано",
            norm: NoticeNorm::Reading,
            fix: Fix::method(
                "regforms.preview",
                "Сформуйте уточнюючу декларацію: «з урахуванням уточнень з» — дата виникнення права на новий об'єкт",
            ),
        },
        /// An object with a month that has no council rate, in a calculation, a calculation report
        /// or the МПЗ: the object is not calculated (the closing stops by the rule
        /// `localtax.rate_present`, and the return is not built).
        ObjectRateMissing = "localtax.object_rate_missing" => NoticeSpec {
            label: "Об'єкт не пораховано: немає ставки ради",
            kind: NoticeKind::Error,
            condition: "Об'єкт оподатковується в місяці року розрахунку, а в громаді немає ставки \
                        плати за землю чи податку на нерухоме майно для нього на перше число \
                        місяця",
            norm: NoticeNorm::law(PKU, "ст. 12, п. 284.1, пп. 266.5.1"),
            fix: Fix::catalog(
                COMMUNITY,
                "Додайте рішення ради зі ставкою в довідник «Територіальні громади»",
            ),
        },
        /// A year before 2015 with a car: there was no transport tax.
        TransportNotComputed = "localtax.transport_not_computed" => NoticeSpec {
            label: "Транспортного податку до 2015 року не було",
            kind: NoticeKind::Info,
            condition: "Рік розрахунку — до 2015, а в організації є легковий автомобіль",
            norm: NoticeNorm::law(PKU, "ст. 267 (у ред. Закону № 71-VIII)"),
            fix: Fix::Informational,
        },
    }
}
