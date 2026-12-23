//! Notices of the profit tax return, as the method `profitTax.declaration.get` and its report show
//! it, and of the tax on withdrawn capital (`profitTax.capitalWithdrawalTax.get`), for the cases
//! that no step or package of the module covers. The other notes of the return use the codes of the
//! steps ([`super::steps`]) and of the package J0100130 ([`super::forms`]): one question of the
//! books, one code.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

const PKU: &str = "Податковий кодекс України";

engine::notices! {
    /// Notices of the profit tax return and of the tax on withdrawn capital.
    pub enum ClosingDeclarationNotice {
        /// The tax period is the year (the general conditions with income up to 40 mln, or the
        /// special conditions of a Дія Сіті resident), but the return is quarterly: it is for
        /// information and is not filed.
        QuarterReference = "closing.profit_tax_quarter_reference" => NoticeSpec {
            label: "Квартальна декларація — довідкова",
            kind: NoticeKind::Info,
            condition: "Податковий (звітний) період платника — рік, а декларацію будують за квартал, \
                        півріччя чи 9 місяців",
            norm: NoticeNorm::law(PKU, "п. 137.4, 137.5, п. 137.10"),
            fix: Fix::Informational,
        },
        /// The payer does not apply the tax differences by its decision (income up to 40 mln).
        DifferencesNotApplied = "closing.profit_tax_differences_not_applied" => NoticeSpec {
            label: "Податкові різниці не застосовуються",
            kind: NoticeKind::Info,
            condition: "Платник з річним доходом до 40 млн грн за обліковою політикою не застосовує \
                        податкових різниць",
            norm: NoticeNorm::law(PKU, "пп. 134.1.1"),
            fix: Fix::Informational,
        },
        /// Purchases from single tax payers and the limit of пп. 140.5.17: how the difference of РІ
        /// 3.1.15 is computed.
        SingleTaxPurchasesLimit = "closing.single_tax_purchases_limit" => NoticeSpec {
            label: "Придбання в платників єдиного податку і межа пп. 140.5.17",
            kind: NoticeKind::Info,
            condition: "Платник застосовує різницю пп. 140.5.17, у періоді є придбання в платників \
                        єдиного податку, а межу визначено",
            norm: NoticeNorm::law(PKU, "пп. 140.5.17"),
            fix: Fix::Informational,
        },
        /// The books start after 1 January: the purchases from the payers of the single tax
        /// before the start are not in the program.
        SingleTaxPurchasesBeforeBooks = "closing.single_tax_purchases_before_books" => NoticeSpec {
            label: "Придбання до початку обліку не враховано",
            kind: NoticeKind::Warning,
            condition: "Платник застосовує різницю пп. 140.5.17, у періоді є придбання в платників \
                        єдиного податку, а облік у програмі ведеться не з 1 січня",
            norm: NoticeNorm::law(PKU, "пп. 140.5.17"),
            fix: Fix::method(
                "regforms.preview",
                "Додайте придбання в платників єдиного податку до початку обліку до рядка РІ 3.1.15 у програмі подання звітності",
            ),
        },
        /// The XML of the return was not built because of an error in its package.
        XmlNotBuilt = "closing.profit_tax_xml_not_built" => NoticeSpec {
            label: "XML декларації не сформовано",
            kind: NoticeKind::Error,
            condition: "Пакет декларації J0100130 за період має помилку, через яку XML не формується",
            norm: NoticeNorm::Program {
                reason: "Декларацію подають до ДПС файлом XML: з помилкою пакета файла немає",
            },
            fix: Fix::method(
                "regforms.preview",
                "Відкрийте декларацію в розділі «Звітність» і виправте помилки, які вона показує",
            ),
        },
        /// The organization is not on the special conditions at the end of the period: no tax on
        /// the withdrawn capital.
        CapitalTaxNotSpecial = "closing.capital_tax_not_special" => NoticeSpec {
            label: "Податок на виведений капітал не нараховується",
            kind: NoticeKind::Info,
            condition: "На кінець періоду організація не є резидентом Дія Сіті на особливих умовах",
            norm: NoticeNorm::law(PKU, "п. 141.10"),
            fix: Fix::Informational,
        },
    }
}
