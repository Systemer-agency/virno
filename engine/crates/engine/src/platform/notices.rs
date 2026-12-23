//! The catalogue of the notices that the platform itself gives (the framework is
//! [`crate::platform::notice`]): closing steps that skip or lack data
//! ([`crate::platform::closing::StepOutcome::skipped_because`]), stored documents and calculations
//! that are behind the data they read ([`crate::platform::stale`]), rates and norms that touch
//! closed periods, and the links and choice conditions of form fields. The platform does not
//! reference the accounting (`cargo xtask check-deps layers`), so these codes are not in the core's
//! catalogues ([`crate::notice::EngineNotice`]); the core registers this catalogue together with
//! its own. The codes are `engine.<name>`, like those of the core.

use crate::platform::notice::{Confirmation, Fix, NoticeKind, NoticeNorm, NoticeSpec};

crate::notices! {
    pub enum PlatformNotice {
        /// A step had nothing to do and says why (no silent skip).
        StepSkipped = "engine.step_skipped" => NoticeSpec {
            label: "Крок закриття пропущено",
            kind: NoticeKind::Info,
            condition: "Кроку закриття нічого робити, і він називає причину (наприклад, облікова \
                        політика не передбачає того, що він рахує)",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить, чому крок нічого не зробив, а не лише «немає даних»",
            },
            fix: Fix::Informational,
        },
        /// An entry of a closing step lacks a type of analytics that the organization's rules
        /// require on its account, because the side it carried over had none, so it is written
        /// without it. A management accounting dimension does not stop the closing; the step
        /// reports how much was written without it.
        MissingDimension = "engine.missing_dimension" => NoticeSpec {
            label: "Крок закриття записав проводки без обов'язкової аналітики",
            kind: NoticeKind::Warning,
            condition: "Вид аналітики обов'язковий на рахунку, але на рахунку, з якого крок \
                        закриття переносить суму, його значення не було (наприклад, витрати на 23 \
                        без «Каналу», а на 903 «Канал» обов'язковий)",
            norm: NoticeNorm::Program {
                reason: "Обов'язковість управлінської аналітики перевіряють документи, які \
                         вводить бухгалтер; закриття місяця вона не зупиняє (Закон № 996-XIV \
                         ст. 8 ч. 5: форми управлінського обліку підприємство визначає саме)",
            },
            fix: Fix::report(
                "account_card",
                "Відкрийте картку рахунку-джерела, укажіть значення в документах, що записали суму, і перезакрийте місяць",
            ),
        },
        /// The form of a stored document warns before «Провести» that its posting will refuse:
        /// its stored values are behind the data its rule reads.
        DocumentStale = "engine.document_stale" => NoticeSpec {
            label: "Документ відстав від даних, які він читає",
            kind: NoticeKind::Warning,
            condition: "Після запису документа змінилися дані, з яких він рахує збережені суми \
                        (картки, курси, інші документи місяця), і повторне проведення відмовить",
            norm: NoticeNorm::Program {
                reason: "Форма попереджає до «Провести» тим самим текстом, яким відмовить \
                         проведення",
            },
            fix: Fix::method(
                "doc.save",
                "Оновіть документ за поточними даними («Заповнити» у формі чи повторний розрахунок) і запишіть його",
            ),
        },
        /// The form of a stored document warns that its calculation is out of date with the data it
        /// read (the judgement of the saved version): for example, payroll totals that the month
        /// would now give differently, or a filed declaration whose period changed after filing.
        CalculationStale = "engine.calculation_stale" => NoticeSpec {
            label: "Розрахунок документа відстав від даних",
            kind: NoticeKind::Warning,
            condition: "Після запису документа змінилися дані, з яких його пораховано (відсутності, \
                        документи місяця, подання звіту), і збережені суми вже не ті, що дають \
                        дані тепер",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить у формі, що суми документа застаріли, і що саме \
                         зміниться після перерахунку",
            },
            fix: Fix::method(
                "doc.save",
                "Перерахуйте документ («Заповнити») і запишіть його",
            ),
        },
        /// A currency rate set (or checked) from a day in an organization's locked period
        /// ([`crate::ctx::ReadCtx::rate_change`]): the closed months from that day will need
        /// reclosing, and the documents of the closed period keep the old rate. The rate is set
        /// anyway.
        RateInClosedPeriod = "engine.rate_in_closed_period" => NoticeSpec {
            label: "Курс валюти в закритому періоді",
            kind: NoticeKind::Warning,
            condition: "Курс валюти записують з дня, який не пізніше дати заборони змін \
                        організації, і він відрізняється від записаного на цей день",
            norm: NoticeNorm::Program {
                reason: "Закриті місяці з дати курсу рахували переоцінку за попереднім курсом: \
                         без перезакриття вони лишаються за ним",
            },
            fix: Fix::method(
                "closing.month.close",
                "Перезакрийте місяці з дати курсу; документи закритого періоду перепроведіть після перенесення дати заборони змін",
            ),
        },
        /// A form field cleared because of the links between fields: its value no longer fits the
        /// new value of a field it depends on. When the only fitting value is filled in
        /// immediately, the notice names the replacement.
        FieldClearedByLink = "engine.field_cleared_by_link" => NoticeSpec {
            label: "Значення поля очищено чи замінено після зміни іншого поля",
            kind: NoticeKind::Info,
            condition: "Після зміни поля форми значення залежного поля перестало відповідати \
                        умовам вибору, і програма його очистила (або одразу підставила єдине \
                        відповідне)",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить, що програма змінила поле, яке він не змінював, і чому",
            },
            fix: Fix::Informational,
        },
        /// A field value that breaks one of the field's choice conditions (`FieldMeta::choice`): a
        /// soft condition, or a strict one on a draft. The object is saved; posting rejects a
        /// strict one (1001).
        ChoiceConditionUnmet = "engine.choice_condition_unmet" => NoticeSpec {
            label: "Значення поля не відповідає умовам вибору",
            kind: NoticeKind::Warning,
            condition: "Значення поля-посилання не відповідає умовам вибору поля (договір іншого \
                        контрагента чи організації, аналітика не того виду): у чернетці — будь-яка \
                        умова, у записаному об'єкті — м'яка",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить невідповідне значення до проведення, яке таке значення \
                         відхилить, а не після",
            },
            fix: Fix::method(
                "doc.save",
                "Оберіть у полі значення, що відповідає умовам вибору (підказка — у тексті попередження), і запишіть знову",
            ),
        },
        /// A change of a norm by the accountant that touches closed months: they will need
        /// reclosing (or become closed again); the write is refused (1006 `CLOSED_MONTHS`) until
        /// confirmed.
        NormChangeTouchesClosedMonths = "engine.norm_change_touches_closed_months" => NoticeSpec {
            label: "Зміна норми зачіпає закриті місяці",
            kind: NoticeKind::Confirm {
                confirmation: Confirmation::Param {
                    method: "norms.versions.set",
                    param: "confirmClosedMonths",
                },
            },
            condition: "Нова версія норми чи її вилучення змінює значення норми на дати, які \
                        прочитав закритий місяць, що її вживав",
            norm: NoticeNorm::Program {
                reason: "Закритий місяць рахували за попереднім значенням норми: після запису він \
                         потребує перезакриття (або знову стає закритим без нього)",
            },
            fix: Fix::method(
                "closing.month.close",
                "Підтвердьте запис і перезакрийте названі місяці",
            ),
        },
    }
}
