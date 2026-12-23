//! Notices of the package of the statistical survey № 1-підприємництво (S0400124): the form's
//! controls and remarks on its figures (`queries::survey`). The report «1-підприємництво (річна,
//! Держстат)» shows the same remarks above its table, with the same code.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// Explanations of the form by Держстат (Роз'яснення щодо заповнення форми).
const EXPLANATIONS: NoticeNorm = NoticeNorm::law(
    "Роз'яснення щодо заповнення форми державного статистичного спостереження № 1-підприємництво (річна)",
    "розд. IV–VII, XIII",
);

engine::notices! {
    /// Notices of the № 1-підприємництво survey package.
    pub enum SurveyNotice {
        /// A control of the form or of the Держстат explanations fails (графа 7 < графи 6, графа 1
        /// і графа 9 разом, …).
        BlankControl = "statements.survey_blank_control" => NoticeSpec {
            label: "Контроль бланка № 1-підприємництво не виконується",
            kind: NoticeKind::Warning,
            condition: "Показники бланка № 1-підприємництво не проходять арифметичний контроль \
                        бланка чи Роз'яснень Держстату (графа 7 розділу 3 менша за графу 6, \
                        графа 1 і графа 9 заповнюються разом тощо)",
            norm: EXPLANATIONS,
            fix: Fix::report(
                "statements.enterprise_survey",
                "Відкрийте звіт «1-підприємництво» і виправте дані обліку, з яких заповнено показники контролю",
            ),
        },
        /// A remark on the form's figures: what the program could not fill or how it filled a
        /// figure (no КВЕД on the card, months before the books start, the reconciliation with form
        /// № 2, the kinds of workers).
        Remark = "statements.survey_remark" => NoticeSpec {
            label: "Зауваження до показників бланка № 1-підприємництво",
            kind: NoticeKind::Warning,
            condition: "Програма заповнила показник бланка не повністю чи за припущенням (немає \
                        КВЕД у картці, немає кадрових даних, місяці до початку обліку, працівники \
                        кількох видів діяльності без бази розподілу, розбіжність графи 2 чи 6 з \
                        формою № 2) або пояснює, з яких видів працівників складено графу 1, коли \
                        працівники є",
            norm: EXPLANATIONS,
            fix: Fix::report(
                "statements.enterprise_survey",
                "Відкрийте звіт «1-підприємництво» і перевірте названі в зауваженні показники",
            ),
        },
    }
}
