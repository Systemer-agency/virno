//! Correction coefficients of the fuel norms (Норми № 43 розд. 3 до 01.11.2023; МР ДП
//! «ДержавтотрансНДІпроект», ред. 1 від 17.11.2023, розд. 3): where each one acts, how to read its
//! recommended limits ([`Bounds`]) and the codes that do not act together. The limits themselves
//! are kept in the dated norm-list `fuel.coefficient_bounds` (a version per document,
//! `norms/fuel.yaml`), never as numbers in the code.
//!
//! The code of a coefficient is a type ([`CoefficientCode`]): the field «Коефіцієнт» of the order,
//! the code of a route segment and the seeded catalog are its values, so a code without its kind
//! cannot be written, and every rule of the table ([`CoefficientCode::kind`]) is a `match` the
//! compiler checks for every code.
//!
//! A new edition of the recommendations is a new version of the norm-list
//! ([`crate::model::norms::COEFFICIENT_BOUNDS`]), not a code change; a new coefficient is a new
//! code and therefore a release.

use engine::meta::FieldMeta;
use engine::typed::FieldEnum;

/// Where a coefficient acts (`fuel_coefficient_kind.scope`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scope {
    /// The whole trip (every segment).
    #[value(code = "WHOLE", label = "уся ділянка й обладнання")]
    Whole,
    /// City segments.
    #[value(code = "CITY", label = "ділянки в місті")]
    City,
    /// Segments outside a city.
    #[value(code = "OUTSIDE", label = "ділянки за містом")]
    Outside,
    /// Off-road segments (and a segment with the code).
    #[value(code = "OFFROAD", label = "ділянки бездоріжжя або з кодом")]
    Offroad,
    /// Only a segment with the code (`routes[].extraCode`).
    #[value(code = "EXTRA", label = "лише ділянка з кодом")]
    Extra,
}

/// The code of a correction coefficient (the field «Коефіцієнт» of the order, «Коефіцієнт ділянки»
/// of a route segment, the code of an element of `fuel.coefficient_kind`). The label is «<name>
/// (<point of the МР>)», from [`Kind::label`] and [`Kind::norm`] of [`CoefficientCode::kind`]
/// (`tests::the_labels_are_the_names_with_the_points`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CoefficientCode {
    #[value(code = "WINTER", label = "Зимовий період (п. 3.1.1.1)")]
    Winter,
    #[value(
        code = "WINTER_START",
        label = "Холодний пуск і прогрів двигуна (п. 3.1.1.2)"
    )]
    WinterStart,
    #[value(code = "MOUNTAIN", label = "Гірська місцевість (п. 3.1.2)")]
    Mountain,
    #[value(code = "COMPLEX_ROAD", label = "Дороги складного плану (п. 3.1.3)")]
    ComplexRoad,
    #[value(code = "CITY", label = "Робота в місті (п. 3.1.4)")]
    City,
    #[value(code = "STOPS", label = "Часті зупинки (п. 3.1.5)")]
    Stops,
    #[value(
        code = "LOW_SPEED",
        label = "Низька швидкість, затори (супровід, колона) (п. 3.1.6)"
    )]
    LowSpeed,
    #[value(code = "OFFROAD", label = "Бездоріжжя, кар'єри, поля (п. 3.1.7)")]
    Offroad,
    #[value(
        code = "HARD_ROAD",
        label = "Важкі дорожні умови (сніг, ожеледь, повінь) (п. 3.1.8)"
    )]
    HardRoad,
    #[value(
        code = "NEW_OR_REPAIR",
        label = "Обкатування нового або після капремонту (п. 3.1.9)"
    )]
    NewOrRepair,
    #[value(code = "AGE", label = "Вік і пробіг ТЗ (п. 3.1.10)")]
    Age,
    #[value(
        code = "HOURLY",
        label = "Погодинна робота з частими зупинками (п. 3.1.11)"
    )]
    Hourly,
    #[value(code = "TRAINING", label = "Навчальна їзда (п. 3.1.12)")]
    Training,
    #[value(code = "CLIMATE", label = "Кондиціонер, обігрів, осушення (п. 3.1.13)")]
    Climate,
    #[value(
        code = "AERO",
        label = "Аеродинамічні елементи (вантаж на даху) (п. 3.1.14)"
    )]
    Aero,
    #[value(
        code = "INTENSIVE",
        label = "Рух з підвищеною швидкістю (оперативний транспорт) (п. 3.1.15)"
    )]
    Intensive,
    #[value(code = "OUTSIDE", label = "Заміські дороги (зниження) (п. 3.2.1)")]
    Outside,
    #[value(
        code = "HIGHWAY",
        label = "Дороги з удосконаленим покриттям, автомагістралі (зниження) (п. 3.2.2)"
    )]
    Highway,
    #[value(
        code = "CITY_BUS_ORDER",
        label = "Міські автобуси на замовленнях (зниження) (п. 3.2.3)"
    )]
    CityBusOrder,
    #[value(code = "CUSTOM_DECREASE", label = "Інше зниження норми (п. 3.2.4)")]
    CustomDecrease,
    #[value(code = "OTHER", label = "Інший коефіцієнт (з обґрунтуванням) (—)")]
    Other,
}

/// How the recommended limits of a code read (the sign of the coefficient is the structure of
/// the table, the numbers are the norm-list `fuel.coefficient_bounds`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bounds {
    /// An increase: the row of the list gives «від» and «до», per cent.
    Increase,
    /// A decrease: the row gives the magnitudes «від» and «до»; the limits are their negatives
    /// (−5 … −20 % outside a city).
    Decrease,
    /// Only a decrease, set by the enterprise (п. 3.2.4): any value not above zero; there is no row
    /// in the list.
    OnlyDecrease,
    /// No limits of the recommendations (a coefficient with its justification).
    Free,
}

/// A kind of coefficient: a row of the recommendations table without its numbers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind {
    pub label: &'static str,
    /// Point of the МР.
    pub norm: &'static str,
    pub scope: Scope,
    /// How the limits read.
    pub bounds: Bounds,
    /// Applies to the norm of the special equipment too (п. 3.5.1).
    pub equipment: bool,
}

const fn k(label: &'static str, norm: &'static str, scope: Scope, equipment: bool) -> Kind {
    Kind {
        label,
        norm,
        scope,
        bounds: Bounds::Increase,
        equipment,
    }
}

const fn decrease(label: &'static str, norm: &'static str, scope: Scope) -> Kind {
    Kind {
        label,
        norm,
        scope,
        bounds: Bounds::Decrease,
        equipment: false,
    }
}

impl CoefficientCode {
    /// The kind of the code: розд. 3 of Норми № 43 and of the МР.
    pub const fn kind(self) -> Kind {
        match self {
            CoefficientCode::Winter => k("Зимовий період", "п. 3.1.1.1", Scope::Whole, true),
            CoefficientCode::WinterStart => k(
                "Холодний пуск і прогрів двигуна",
                "п. 3.1.1.2",
                Scope::Extra,
                false,
            ),
            CoefficientCode::Mountain => k("Гірська місцевість", "п. 3.1.2", Scope::Extra, true),
            CoefficientCode::ComplexRoad => {
                k("Дороги складного плану", "п. 3.1.3", Scope::Extra, false)
            }
            CoefficientCode::City => k("Робота в місті", "п. 3.1.4", Scope::City, false),
            CoefficientCode::Stops => k("Часті зупинки", "п. 3.1.5", Scope::Extra, false),
            CoefficientCode::LowSpeed => k(
                "Низька швидкість, затори (супровід, колона)",
                "п. 3.1.6",
                Scope::Extra,
                false,
            ),
            CoefficientCode::Offroad => k(
                "Бездоріжжя, кар'єри, поля",
                "п. 3.1.7",
                Scope::Offroad,
                false,
            ),
            CoefficientCode::HardRoad => k(
                "Важкі дорожні умови (сніг, ожеледь, повінь)",
                "п. 3.1.8",
                Scope::Offroad,
                false,
            ),
            CoefficientCode::NewOrRepair => k(
                "Обкатування нового або після капремонту",
                "п. 3.1.9",
                Scope::Whole,
                true,
            ),
            CoefficientCode::Age => k("Вік і пробіг ТЗ", "п. 3.1.10", Scope::Whole, true),
            CoefficientCode::Hourly => k(
                "Погодинна робота з частими зупинками",
                "п. 3.1.11",
                Scope::Whole,
                false,
            ),
            CoefficientCode::Training => k("Навчальна їзда", "п. 3.1.12", Scope::Extra, false),
            CoefficientCode::Climate => k(
                "Кондиціонер, обігрів, осушення",
                "п. 3.1.13",
                Scope::Whole,
                false,
            ),
            CoefficientCode::Aero => k(
                "Аеродинамічні елементи (вантаж на даху)",
                "п. 3.1.14",
                Scope::Outside,
                false,
            ),
            CoefficientCode::Intensive => k(
                "Рух з підвищеною швидкістю (оперативний транспорт)",
                "п. 3.1.15",
                Scope::Extra,
                false,
            ),
            CoefficientCode::Outside => {
                decrease("Заміські дороги (зниження)", "п. 3.2.1", Scope::Outside)
            }
            CoefficientCode::Highway => decrease(
                "Дороги з удосконаленим покриттям, автомагістралі (зниження)",
                "п. 3.2.2",
                Scope::Outside,
            ),
            CoefficientCode::CityBusOrder => decrease(
                "Міські автобуси на замовленнях (зниження)",
                "п. 3.2.3",
                Scope::Whole,
            ),
            CoefficientCode::CustomDecrease => Kind {
                bounds: Bounds::OnlyDecrease,
                ..k("Інше зниження норми", "п. 3.2.4", Scope::Whole, false)
            },
            CoefficientCode::Other => Kind {
                bounds: Bounds::Free,
                ..k(
                    "Інший коефіцієнт (з обґрунтуванням)",
                    "—",
                    Scope::Whole,
                    false,
                )
            },
        }
    }

    /// «<name> (<point of the МР>)» — the label of the code in the print forms.
    pub fn title(self) -> String {
        let k = self.kind();
        format!("{} ({})", k.label, k.norm)
    }

    /// Whether the code acts only on a route segment that names it (or on an off-road one):
    /// the values of «Коефіцієнт ділянки».
    pub fn is_of_segment(self) -> bool {
        match self.kind().scope {
            Scope::Extra | Scope::Offroad => true,
            Scope::Whole | Scope::City | Scope::Outside => false,
        }
    }
}

/// «Коефіцієнт ділянки» of a route segment (`routes[].extraCode`): the codes that act only on
/// the segment that names them ([`CoefficientCode::is_of_segment`]).
pub fn segment_code_field(name: &str, label: &str) -> FieldMeta {
    let values: Vec<(&str, &str)> = CoefficientCode::OPTIONS
        .iter()
        .filter(|(c, _)| CoefficientCode::parse(c).is_some_and(CoefficientCode::is_of_segment))
        .copied()
        .collect();
    FieldMeta::enumeration(name, label, &values)
}

/// Codes that do not act together on one segment (МР розд. 3): `(a, b, norm)`.
pub const INCOMPATIBLE: &[(CoefficientCode, CoefficientCode, &str)] = &[
    (
        CoefficientCode::LowSpeed,
        CoefficientCode::Offroad,
        "п. 3.1.8, примітка 2",
    ),
    (
        CoefficientCode::LowSpeed,
        CoefficientCode::HardRoad,
        "п. 3.1.8, примітка 2",
    ),
    (
        CoefficientCode::Offroad,
        CoefficientCode::HardRoad,
        "п. 3.1.8, примітка 2",
    ),
    (
        CoefficientCode::Aero,
        CoefficientCode::ComplexRoad,
        "п. 3.1.14",
    ),
    (CoefficientCode::Aero, CoefficientCode::City, "п. 3.1.14"),
    (CoefficientCode::Aero, CoefficientCode::Stops, "п. 3.1.14"),
    (
        CoefficientCode::Aero,
        CoefficientCode::LowSpeed,
        "п. 3.1.14",
    ),
    (CoefficientCode::Aero, CoefficientCode::Offroad, "п. 3.1.14"),
    (
        CoefficientCode::Aero,
        CoefficientCode::HardRoad,
        "п. 3.1.14",
    ),
    (
        CoefficientCode::Training,
        CoefficientCode::Stops,
        "п. 3.1.12",
    ),
    (
        CoefficientCode::Training,
        CoefficientCode::LowSpeed,
        "п. 3.1.12",
    ),
];

/// The first pair of `codes` that must not act together.
pub fn conflict(
    codes: &[CoefficientCode],
) -> Option<(CoefficientCode, CoefficientCode, &'static str)> {
    INCOMPATIBLE
        .iter()
        .find(|(a, b, _)| codes.contains(a) && codes.contains(b))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_labels_are_the_names_with_the_points() {
        for c in CoefficientCode::ALL {
            assert_eq!(c.label(), c.title(), "{c:?}");
        }
        assert_eq!(
            Scope::OPTIONS.iter().map(|(c, _)| *c).collect::<Vec<_>>(),
            ["WHOLE", "CITY", "OUTSIDE", "OFFROAD", "EXTRA"]
        );
    }

    #[test]
    fn conflicts_are_known() {
        assert_eq!(
            conflict(&[CoefficientCode::City, CoefficientCode::Aero]),
            Some((CoefficientCode::Aero, CoefficientCode::City, "п. 3.1.14"))
        );
        assert_eq!(
            conflict(&[CoefficientCode::City, CoefficientCode::Winter]),
            None
        );
        // п. 3.5.1: the equipment norm takes only 3.1.1, 3.1.2, 3.1.9, 3.1.10
        let eq: Vec<&str> = CoefficientCode::ALL
            .iter()
            .filter(|c| c.kind().equipment)
            .map(|c| c.code())
            .collect();
        assert_eq!(eq, vec!["WINTER", "MOUNTAIN", "NEW_OR_REPAIR", "AGE"]);
    }
}
