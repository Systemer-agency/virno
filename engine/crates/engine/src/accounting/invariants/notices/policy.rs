//! The notice catalog of the accounting policy (the framework is [`crate::notice`]): warnings of
//! `policy.set` ([`crate::accounting::policy`]) and of the «Наказ про облікову політику» report
//! ([`crate::accounting::reports::policy_order`]). The codes are `engine.<name>`.

use crate::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// НП(С)БО 6 п. 9: the policy changes only on the grounds it names.
const NPSBO_6: NoticeNorm = NoticeNorm::law("НП(С)БО 6", "п. 9");

crate::notices! {
    /// The notices of the accounting policy.
    pub enum EnginePolicyNotice {
        /// An edition of an already applied policy that takes effect during a year and has a
        /// ground: it is allowed, and the change and its effect are disclosed in the notes (НП(С)БО
        /// 6 п. 9, пп. 10–14; МР № 635 пп. 3.2–3.3).
        PolicyChangedDuringYear = "engine.policy_changed_during_year" => NoticeSpec {
            label: "Облікову політику змінено не з початку року",
            kind: NoticeKind::Info,
            condition: "Нова редакція облікової політики, уже застосованої до операцій \
                        організації, діє не з 1 січня, а підставу зміни вказано",
            norm: NPSBO_6,
            fix: Fix::Informational,
        },
        /// A change has no ground: an edition changes an approved policy, or an already applied
        /// policy changes during a year. `policy.set` and the order report apply the same rule.
        PolicyChangeGroundMissing = "engine.policy_change_ground_missing" => NoticeSpec {
            label: "Не вказано підставу зміни облікової політики",
            kind: NoticeKind::Warning,
            condition: "Нова редакція змінює затверджену облікову політику або політику, уже \
                        застосовану до операцій, не з 1 січня, а підстави зміни не вказано",
            norm: NPSBO_6,
            fix: Fix::policy(
                "engine.changeGround",
                "Вкажіть у реквізитах наказу підставу зміни облікової політики",
            ),
        },
        /// A value that is no longer a legal variant of an option (`PolicySection::RETIRED`) is
        /// written as its legal code: the change journal keeps the change.
        PolicyValueRetired = "engine.policy_value_retired" => NoticeSpec {
            label: "Вилучене значення опції замінено",
            kind: NoticeKind::Info,
            condition: "Редакція облікової політики містить значення опції, вилучене з її \
                        варіантів, і програма записала замість нього чинне",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить, яке значення записано замість вилученого і чому",
            },
            fix: Fix::Informational,
        },
        /// The order report for a ФОП: an individual entrepreneur draws up no order on the
        /// accounting policy.
        PolicyOrderNotForFop = "engine.policy_order_not_for_fop" => NoticeSpec {
            label: "ФОП наказу про облікову політику не складає",
            kind: NoticeKind::Info,
            condition: "Звіт «Наказ про облікову політику» сформовано для фізичної особи — \
                        підприємця",
            norm: NoticeNorm::law("Закон № 996-XIV", "ст. 2"),
            fix: Fix::Informational,
        },
        /// The order report for a date before the first edition of the policy.
        PolicyOrderNotInForce = "engine.policy_order_not_in_force" => NoticeSpec {
            label: "На дату звіту облікова політика ще не діяла",
            kind: NoticeKind::Warning,
            condition: "Звіт «Наказ про облікову політику» сформовано на дату, ранішу за \
                        початок першої редакції облікової політики організації",
            norm: NoticeNorm::Program {
                reason: "Наказу на цю дату немає: звіт показує наказ, що діяв на обрану дату",
            },
            fix: Fix::report(
                "accounting_policy",
                "Оберіть дату, не ранішу за початок першої редакції облікової політики",
            ),
        },
        /// The edition in force has no order number and date, so the form is printed with the mark
        /// «ПРОЄКТ».
        PolicyOrderNotApproved = "engine.policy_order_not_approved" => NoticeSpec {
            label: "Наказ про облікову політику не затверджено",
            kind: NoticeKind::Warning,
            condition: "У редакції облікової політики, що діє на дату звіту, не вказано номера й \
                        дати наказу",
            norm: NoticeNorm::Program {
                reason: "Без реквізитів наказу облікова політика не затверджена: форма \
                         друкується з позначкою «ПРОЄКТ»",
            },
            fix: Fix::policy(
                "engine.orderNumber",
                "Вкажіть номер і дату наказу в реквізитах наказу облікової політики",
            ),
        },
    }
}
