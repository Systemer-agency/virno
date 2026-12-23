//! The notice catalogue of the module `template` (the framework is `engine::notice`), registered by
//! [`super::register`]: the act's warning about a term that ends on a day off, month closing's
//! warning about a closed place that still holds values, and the policy's warning when it requires
//! a place from an organization that has none.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

engine::notices! {
    /// The notices of the module `template`.
    pub enum TemplateNotice {
        /// The term of an acceptance act falls on a day off, so it ends on the first working day
        /// after it (ЦКУ ст. 254 ч. 5). A warning, since the term comes from the contract.
        TermOnDayOff = "template.term_on_day_off" => NoticeSpec {
            label: "Строк зберігання припадає на неробочий день",
            kind: NoticeKind::Warning,
            condition: "В акті прийняття на зберігання вказано строк, а за виробничим календарем \
                        цей день неробочий",
            norm: NoticeNorm::law("Цивільний кодекс України", "ч. 5 ст. 254"),
            fix: Fix::field(
                "template.operation",
                "term",
                "Перевірте строк зберігання в акті: днем його закінчення буде перший робочий день після нього",
            ),
        },
        /// A place closed by the end of the month still holds values (the step
        /// `template.closed_places`), and the custodian is liable for them (ЦКУ ст. 942 ч. 1).
        ClosedPlaceHoldsValues = "template.closed_place_holds_values" => NoticeSpec {
            label: "На закритому місці зберігання лишаються цінності",
            kind: NoticeKind::Warning,
            condition: "Місце зберігання закрито («Закрито з» картки) не пізніше останнього дня \
                        місяця, а на кінець місяця за ним є залишок цінностей",
            norm: NoticeNorm::law("Цивільний кодекс України", "ч. 1 ст. 942"),
            fix: Fix::document(
                "template.operation",
                "Поверніть цінності поклажодавцям актом повернення або перемістіть їх на відкрите місце",
            ),
        },
        /// The policy requires a place in every operation, but the organization has none yet, so
        /// every operation would be rejected. The policy is still saved, since places may be added
        /// later.
        RequirePlaceWithoutPlaces = "template.require_place_without_places" => NoticeSpec {
            label: "Місце зберігання обов'язкове, а місць ще немає",
            kind: NoticeKind::Warning,
            condition: "В обліковій політиці ввімкнено «Вимагати місце зберігання в операціях», а \
                        в довіднику «Місця зберігання» організації немає жодного місця",
            norm: NoticeNorm::Program {
                reason: "Без місця зберігання жодна операція відповідального зберігання не \
                         проведеться: бухгалтер дізнається про це одразу, а не під час проведення",
            },
            fix: Fix::catalog(
                "template.item",
                "Створіть місце зберігання в довіднику «Місця зберігання»",
            ),
        },
    }
}
