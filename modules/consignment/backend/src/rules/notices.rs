//! The catalogue of the `consignment` module's notices (the frame is `engine::notice`), registered
//! by [`super::register`]: the remarks of the closing step `consignment.checks` and the warnings of
//! «Списання запасів у комісіонера (переробника)».

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

/// The fix for an overdue report: the report of the agent (or a return).
const STOCK_REPORT: Fix = Fix::document(
    "consignment.report",
    "Отримайте звіт контрагента й зареєструйте його документом «Звіт комісіонера» чи «Надходження з переробки» або оформіть повернення",
);

engine::notices! {
    /// Notices of the `consignment` module.
    pub enum ConsignmentNotice {
        /// The month ends with stock at a commission agent or a processor: how much, by contract.
        AgentStockRemains = "consignment.agent_stock_remains" => NoticeSpec {
            label: "На кінець місяця є запаси в комісіонера чи переробника",
            kind: NoticeKind::Info,
            condition: "На останній день місяця за регістром запасів у контрагентів є ненульовий \
                        залишок за контрагентом і договором",
            norm: NoticeNorm::Program {
                reason: "Запаси в контрагентів лишаються активом організації (субрахунок 283 чи \
                         206): бухгалтер бачить, що й за яким договором ще не повернуто й не звітовано",
            },
            fix: Fix::Informational,
        },
        /// The agent's reporting term (the days in the contract) passed before the end of the month
        /// for the oldest stock held by the agent.
        AgentReportOverdue = "consignment.agent_report_overdue" => NoticeSpec {
            label: "Минув строк звіту комісіонера чи переробника",
            kind: NoticeKind::Warning,
            condition: "У договорі задано строк звіту, запаси передано контрагентові раніше, ніж \
                        за цей строк до кінця місяця, і на кінець місяця вони ще в нього",
            norm: NoticeNorm::law("Цивільний кодекс України", "ч. 1 ст. 1022, ч. 1 ст. 840"),
            fix: STOCK_REPORT,
        },
        /// A write-off of the stock at an agent without the report (act) of the counterparty: the
        /// primary document of the entry (ч. 2 ст. 9 Закону № 996-XIV).
        WriteoffWithoutCounterpartyAct = "consignment.writeoff_without_counterparty_act" => NoticeSpec {
            label: "Не вказано звіт (акт) контрагента про нестачу",
            kind: NoticeKind::Warning,
            condition: "У списанні запасів у комісіонера чи переробника є рядки, а номер чи дату \
                        звіту (акта) контрагента не заповнено",
            norm: NoticeNorm::law("Закон № 996-XIV", "ч. 2 ст. 9"),
            fix: Fix::field(
                "consignment.agent_stock_writeoff",
                "counterpartyActNumber",
                "Вкажіть номер і дату звіту (акта) контрагента про нестачу",
            ),
        },
        /// A shortage of raw material at a processor without the compensating liabilities flag: the
        /// program sets the flag, and the accountant took it off.
        ShortageVatUnmarked = "consignment.shortage_vat_unmarked" => NoticeSpec {
            label: "Нестачу в переробника списано без податкових зобов'язань з ПДВ за п. 198.5 ПКУ",
            kind: NoticeKind::Warning,
            condition: "Платник ПДВ списує нестачу запасів у переробника, а позначку «Нараховувати \
                        ПЗ з ПДВ» знято",
            norm: NoticeNorm::Reading,
            fix: Fix::field(
                "consignment.agent_stock_writeoff",
                "conditionalSupply",
                "Поставте позначку «Нараховувати ПЗ з ПДВ», якщо ПДВ за цією сировиною включали до податкового кредиту",
            ),
        },
    }
}
