//! The rows of the single tax declaration forms and their content: F0103309 / F0103407 of a FOP
//! and J0103509 of a legal entity of the 3rd group (наказ Мінфіну від 19.06.2015 № 578 у ред.
//! наказу від 31.01.2025 № 57). The document, the preview report, the print form and the
//! computed declaration list the rows in this order.

use kernel::{Form, FormLine};

/// What the module's code needs from a declaration form: its lines with their content, and the
/// lines with a meaning of their own, which have different numbers on the two forms (F0103309 /
/// F0103407 of a FOP, J0103509 of a legal entity).
pub trait DeclarationBlank: Form + Sized {
    /// The form's lines in its order, with their content.
    const ROWS: &'static [(FormLine<Self>, &'static str)];
    /// The lines with the income of the period (they drill down to the income book): 01–08 in
    /// F0103309, 01–05 in J0103509.
    const INCOME: &'static [FormLine<Self>];
    /// The single tax accrued for the period, cumulative from 1 January: F0103309 row 12,
    /// J0103509 row 08.
    const TAX_ACCRUED: FormLine<Self>;
    /// The military levy accrued for the period: F0103309 row 23, J0103509 row 19.
    const LEVY_ACCRUED: FormLine<Self>;
    /// The single tax accrued for the previous reporting period, that is, row [`Self::TAX_ACCRUED`]
    /// of that period's declaration: row 13 in F0103309, row 09 in J0103509.
    const TAX_PREVIOUS: FormLine<Self>;
    /// The military levy accrued for the previous reporting period: F0103309 row 24, J0103509
    /// row 20.
    const LEVY_PREVIOUS: FormLine<Self>;
    /// The single tax payable: F0103309 row 14, J0103509 row 12.
    const TAX_PAYABLE: FormLine<Self>;
    /// The military levy payable: F0103309 row 25, J0103509 row 21.
    const LEVY_PAYABLE: FormLine<Self>;
    /// The lines of the single tax correction in a clarifying declaration (п. 50.1 ПКУ): filed,
    /// now, increase, decrease, the 3 % fine and the last line of the section (F0103309 15–20;
    /// J0103509 розд. IV, 13–18).
    const TAX_CORRECTION: [FormLine<Self>; 6];
    /// The lines of the military levy correction: filed, now, increase, decrease (F0103309 26–29;
    /// J0103509 розд. V, 22–25).
    const LEVY_CORRECTION: [FormLine<Self>; 4];
}

/// The hint for an amount that the next declaration carries over from the declaration filed for the
/// last reporting period before accounting started. The row numbers and the form code come from the
/// form itself, and no text writes them by hand: «ЄП — рядок 8 декларації J0103509 за останній
/// звітний період до початку обліку: стане рядком 9 наступної декларації».
pub fn carried_hint<B: DeclarationBlank>(
    what: &str,
    accrued: FormLine<B>,
    previous: FormLine<B>,
) -> String {
    format!(
        "{what} — рядок {} декларації {} за останній звітний період до початку обліку: стане рядком {} наступної декларації (наростаючим підсумком з початку року)",
        accrued.printed(),
        B::CODE,
        previous.printed()
    )
}

/// The declaration form of a FOP: F0103309 (quarterly) and F0103407 (annual) are one form of наказ
/// № 578 у ред. № 57 with the same lines.
pub struct FopDeclarationForm;

impl Form for FopDeclarationForm {
    const CODE: &'static str = "F0103309";
    const LABEL: &'static str = "Декларація платника єдиного податку — ФОП";
    const LINES: Option<&'static [&'static str]> = Some(&[
        "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14.1",
        "14.2", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27",
        "28", "29",
    ]);
}

/// The declaration form of a legal entity of the 3rd group, J0103509.
pub struct LegalDeclarationForm;

impl Form for LegalDeclarationForm {
    const CODE: &'static str = "J0103509";
    const LABEL: &'static str =
        "Декларація платника єдиного податку третьої групи (юридичної особи)";
    const LINES: Option<&'static [&'static str]> = Some(&[
        "01", "02", "03", "04", "05", "06", "07", "08", "09", "10", "11", "12", "13", "14", "15",
        "16", "17", "18", "19", "20", "21", "22", "23", "24", "25",
    ]);
    // Form J0103509 numbers the rows «1»…«25», and the accountant sees them that way; the codes
    // «01»…«25» remain the keys of the API and of the tags.
    const PRINTED_WITHOUT_LEADING_ZERO: bool = true;
}

/// The rows of a FOP's declaration with their names word for word as the form prints them (наказ
/// Мінфіну від 19.06.2015 № 578 у ред. наказу від 31.01.2025 № 57, форма F0103309 / F0103407 —
/// https://zakon.rada.gov.ua/laws/file/text/124/f445117n51.pdf). The document, the preview report,
/// the print form and «Показники» of the XML ([`crate::regforms::common::fop_lines`]) show these
/// names. Rows 01–02 stand in розд. II (the 1st group), 03–04 in розд. III (the 2nd), 05–07 in
/// розд. IV (the 3rd); the form gives rows 01 and 03 the same words, and rows 02, 04 and 07 too.
pub const ROWS: &[(FormLine<FopDeclarationForm>, &str)] = &[
    (
        FormLine::of("01"),
        "Обсяг доходу за звітний (податковий) період відповідно до статті 292 глави 1 розділу XIV Податкового кодексу України (згідно з підпунктом 1 пункту 291.4 статті 291 глави 1 розділу XIV Податкового кодексу України)",
    ),
    (
        FormLine::of("02"),
        "Обсяг доходу, що оподаткований за ставкою 15 відсотків (згідно з пунктом 293.4 статті 293 глави 1 розділу XIV Податкового кодексу України), у звітному (податковому) періоді",
    ),
    (
        FormLine::of("03"),
        "Обсяг доходу за звітний (податковий) період відповідно до статті 292 глави 1 розділу XIV Податкового кодексу України (згідно з підпунктом 2 пункту 291.4 статті 291 глави 1 розділу XIV Податкового кодексу України)",
    ),
    (
        FormLine::of("04"),
        "Обсяг доходу, що оподаткований за ставкою 15 відсотків (згідно з пунктом 293.4 статті 293 глави 1 розділу XIV Податкового кодексу України), у звітному (податковому) періоді",
    ),
    (
        FormLine::of("05"),
        "Обсяг доходу за звітний (податковий) період, що оподатковується за ставкою 3 %",
    ),
    (
        FormLine::of("06"),
        "Обсяг доходу за звітний (податковий) період, що оподатковується за ставкою 5 %",
    ),
    (
        FormLine::of("07"),
        "Обсяг доходу, що оподаткований за ставкою 15 відсотків (згідно з пунктом 293.4 статті 293 глави 1 розділу XIV Податкового кодексу України), у звітному (податковому) періоді",
    ),
    (
        FormLine::of("08"),
        "Загальна сума доходу за звітний (податковий) період (сума значень рядків 01 + 02 + 03 + 04 + 05 + 06 + 07)",
    ),
    (
        FormLine::of("09"),
        "Сума податку за ставкою 15 % ((рядок 02 + рядок 04 + рядок 07) × 15 %)",
    ),
    (
        FormLine::of("10"),
        "Сума податку за ставкою 3 % (рядок 05 × 3 %)",
    ),
    (
        FormLine::of("11"),
        "Сума податку за ставкою 5 % (рядок 06 × 5 %)",
    ),
    (
        FormLine::of("12"),
        "Нараховано всього за звітний (податковий) період (рядок 9 + рядок 10 + рядок 11)",
    ),
    (
        FormLine::of("13"),
        "Нараховано за попередній звітний (податковий) період (значення рядка 12 декларації попереднього звітного (податкового) періоду)",
    ),
    (
        FormLine::of("14.1"),
        "Сума єдиного податку, яка підлягає нарахуванню та сплаті в бюджет за підсумками поточного звітного (податкового) періоду (рядок 12 – рядок 13)",
    ),
    (
        FormLine::of("14.2"),
        "Позитивне значення різниці між сумою загального мінімального податкового зобов'язання та загальною сумою сплачених податків, зборів, платежів та витрат на оренду земельних ділянок (рядок 04 графи 3 розділу II додатка 2 цієї податкової декларації)",
    ),
    (
        FormLine::of("14"),
        "Загальна сума єдиного податку, яка підлягає нарахуванню та сплаті в бюджет за підсумками поточного звітного (податкового) періоду (рядок 14.1 + рядок 14.2)",
    ),
    (
        FormLine::of("15"),
        "Сума єдиного податку, яка підлягала перерахуванню до бюджету, за даними звітного (податкового) періоду, в якому виявлена помилка (рядок 14 відповідної декларації)",
    ),
    (
        FormLine::of("16"),
        "Уточнена сума податкових зобов'язань єдиного податку за звітний (податковий) період, у якому виявлена помилка",
    ),
    (
        FormLine::of("17"),
        "Збільшення суми, яка підлягала перерахуванню до бюджету (рядок 16 – рядок 15, якщо рядок 16 > рядка 15)",
    ),
    (
        FormLine::of("18"),
        "Зменшення суми, яка підлягала перерахуванню до бюджету (рядок 16 – рядок 15, якщо рядок 16 < рядка 15)",
    ),
    (
        FormLine::of("19"),
        "Сума штрафу, яка нарахована платником податку самостійно у зв'язку з виправленням помилки (рядок 17 × 3 % або 17 × 5 %)",
    ),
    (
        FormLine::of("20"),
        "Сума пені, яка нарахована платником податку самостійно відповідно до підпункту 129.1.3 пункту 129.1 статті 129 глави 12 розділу II Податкового кодексу України",
    ),
    (
        FormLine::of("21"),
        "Сума єдиного внеску, яка підлягає сплаті на небюджетні рахунки, за даними звітного (податкового) періоду (рядок Усього графа 4 розділу 9 додатка 1 цієї податкової декларації)",
    ),
    (
        FormLine::of("22"),
        "Сума військового збору, нарахованого за ставкою 10 % розміру мінімальної заробітної плати, встановленої законом на 01 січня податкового (звітного) року, з розрахунку на календарний місяць та сплаченого за період перебування на спрощеній системі оподаткування платником єдиного податку першої, другої груп (мінімальна заробітна плата на 01 січня податкового (звітного) року × 10 % × кількість місяців перебування на першій, другій групах)",
    ),
    (
        FormLine::of("23"),
        "Сума військового збору за ставкою 1 % для платників єдиного податку третьої групи ((рядок 5 + рядок 6 + рядок 7) × 1 %)",
    ),
    (
        FormLine::of("24"),
        "Нараховано військового збору за попередній звітний (податковий) період для платників єдиного податку третьої групи (значення рядка 23 декларації попереднього звітного (податкового) періоду)",
    ),
    (
        FormLine::of("25"),
        "Сума військового збору, яка підлягає нарахуванню та сплаті в бюджет за підсумками поточного звітного (податкового) періоду для платників єдиного податку третьої групи (рядок 23 – рядок 24)",
    ),
    (
        FormLine::of("26"),
        "Сума військового збору, яка підлягала перерахуванню до бюджету, за даними раніше поданого звітного (податкового) періоду, в якому виявлена помилка (рядок 25 відповідної декларації)",
    ),
    (
        FormLine::of("27"),
        "Уточнена сума податкових зобов'язань військового збору за звітний (податковий) період, у якому виявлена помилка",
    ),
    (
        FormLine::of("28"),
        "Збільшення суми військового збору, яка підлягала перерахуванню до бюджету (рядок 27 – рядок 26, якщо рядок 27 > рядка 26)",
    ),
    (
        FormLine::of("29"),
        "Зменшення суми військового збору, яка підлягала перерахуванню до бюджету (рядок 27 – рядок 26, якщо рядок 27 < рядка 26)",
    ),
];

/// The rows of a legal entity's declaration, form J0103509, with their names word for word as the
/// form prints them (наказ Мінфіну від 19.06.2015 № 578 у ред. наказу від 31.01.2025 № 57,
/// https://zakon.rada.gov.ua/laws/file/text/124/f445117n52.pdf). The numbering differs from
/// F0103309: розд. II is income (01–05), розд. III the single tax (06–12), розд. IV correction of
/// errors (13–18), розд. V the military levy (19–25; footnote 4: payers under пп. 1.2, 1.3 п. 16¹
/// підрозд. 10 розд. XX ПКУ from 01.01.2025). Rows 13–18 and 22–25 are filled only in a clarifying
/// declaration. The form has two columns (графа 3 for 3 %, графа 4 for 5 %; розд. IV has one), and
/// a row here is the sum of both. The form numbers the rows «1»…«25», and the accountant sees them
/// that way ([`kernel::FormLine::printed`]); the codes «01»…«25» remain the declaration's keys in
/// the API and in the XSD tags.
pub const LEGAL_ROWS: &[(FormLine<LegalDeclarationForm>, &str)] = &[
    (
        FormLine::of("01"),
        "Сума доходу за податковий (звітний) період",
    ),
    (
        FormLine::of("02"),
        "Сума доходу, що перевищує граничний обсяг доходу, визначений підпунктом 3 пункту 291.4 статті 291 глави 1 розділу XIV Податкового кодексу України",
    ),
    (
        FormLine::of("03"),
        "Сума доходу, отриманого при застосуванні іншого способу розрахунків, ніж грошовий, відповідно до пункту 291.6 статті 291 глави 1 розділу XIV Податкового кодексу України",
    ),
    (
        FormLine::of("04"),
        "Сума доходу, отриманого від провадження видів діяльності, які не дають права застосовувати спрощену систему оподаткування",
    ),
    (
        FormLine::of("05"),
        "Загальна сума доходу за податковий (звітний) період (рядок 1 + рядок 2 + рядок 3 + рядок 4)",
    ),
    (FormLine::of("06"), "Сума єдиного податку (рядок 1 × С)"),
    (
        FormLine::of("07"),
        "Сума єдиного податку, що обчислюється в подвійному розмірі ставки ((рядок 2 + рядок 3 + рядок 4) × С × 2)",
    ),
    (
        FormLine::of("08"),
        "Загальна сума нарахованого єдиного податку за податковий (звітний) період (рядок 6 + рядок 7)",
    ),
    (
        FormLine::of("09"),
        "Сума нарахованого єдиного податку за минулий податковий (звітний) період",
    ),
    (
        FormLine::of("10"),
        "Сума нарахованого єдиного податку до сплати за податковий (звітний) квартал (рядок 8 – рядок 9)",
    ),
    (
        FormLine::of("11"),
        "Позитивне значення різниці між сумою загального мінімального податкового зобов'язання та загальною сумою сплачених податків, зборів, платежів та витрат на оренду земельних ділянок (рядок 4 графа 3 розділу II додатка до податкової декларації платника єдиного податку третьої групи (юридичні особи))",
    ),
    (
        FormLine::of("12"),
        "Загальна сума нарахованого єдиного податку до сплати (рядок 10 + рядок 11)",
    ),
    (
        FormLine::of("13"),
        "Сума єдиного податку за даними раніше поданої податкової декларації, що уточнюється (рядок 12 цієї податкової декларації, що уточнюється)",
    ),
    (
        FormLine::of("14"),
        "Уточнена сума податкових зобов'язань за податковий (звітний) період, у якому виявлена помилка (зазначається тільки позитивне значення)",
    ),
    (
        FormLine::of("15"),
        "Сума єдиного податку (недоплата), яка збільшує податкове зобов'язання у зв'язку з виправленням помилки (рядок 14 – рядок 13, якщо рядок 14 > рядка 13)",
    ),
    (
        FormLine::of("16"),
        "Сума податку, яка зменшує податкове зобов'язання у зв'язку з виправленням помилки (рядок 13 – рядок 14, якщо рядок 13 > рядка 14 (зазначається тільки позитивне значення))",
    ),
    (
        FormLine::of("17"),
        "Сума штрафу в розмірі 3 % суми недоплати (нараховується платником відповідно до підпункту «а» пункту 50.1 статті 50 глави 2 розділу II Податкового кодексу України (рядок 15 × 3 %))",
    ),
    (
        FormLine::of("18"),
        "Сума штрафу в розмірі 5 % суми недоплати (нараховується платником відповідно до підпункту «б» пункту 50.1 статті 50 глави 2 розділу II Податкового кодексу України (рядок 15 × 5 %))",
    ),
    (
        FormLine::of("19"),
        "Сума нарахованого військового збору за податковий (звітний) період (рядок 5 × 1 %)",
    ),
    (
        FormLine::of("20"),
        "Сума нарахованого військового збору за минулий податковий (звітний) період",
    ),
    (
        FormLine::of("21"),
        "Сума нарахованого військового збору до сплати за податковий (звітний) період (рядок 19 – рядок 20)",
    ),
    (
        FormLine::of("22"),
        "Сума військового збору, яка підлягала перерахуванню до бюджету, за даними раніше поданого звітного (податкового) періоду, в якому виявлена помилка (рядок 21 відповідної податкової декларації)",
    ),
    (
        FormLine::of("23"),
        "Уточнена сума податкових зобов'язань військового збору за звітний (податковий) період, у якому виявлена помилка",
    ),
    (
        FormLine::of("24"),
        "Збільшення суми військового збору, яка підлягала перерахуванню до бюджету (рядок 23 – рядок 22, якщо рядок 23 > рядка 22)",
    ),
    (
        FormLine::of("25"),
        "Зменшення суми військового збору, яка підлягала перерахуванню до бюджету (рядок 23 – рядок 22, якщо рядок 23 < рядка 22)",
    ),
];

impl DeclarationBlank for FopDeclarationForm {
    const ROWS: &'static [(FormLine<Self>, &'static str)] = ROWS;
    const INCOME: &'static [FormLine<Self>] = &[
        FormLine::of("01"),
        FormLine::of("02"),
        FormLine::of("03"),
        FormLine::of("04"),
        FormLine::of("05"),
        FormLine::of("06"),
        FormLine::of("07"),
        FormLine::of("08"),
    ];
    const TAX_ACCRUED: FormLine<Self> = FormLine::of("12");
    const LEVY_ACCRUED: FormLine<Self> = FormLine::of("23");
    const TAX_PREVIOUS: FormLine<Self> = FormLine::of("13");
    const LEVY_PREVIOUS: FormLine<Self> = FormLine::of("24");
    const TAX_PAYABLE: FormLine<Self> = FormLine::of("14");
    const LEVY_PAYABLE: FormLine<Self> = FormLine::of("25");
    const TAX_CORRECTION: [FormLine<Self>; 6] = [
        FormLine::of("15"),
        FormLine::of("16"),
        FormLine::of("17"),
        FormLine::of("18"),
        FormLine::of("19"),
        FormLine::of("20"),
    ];
    const LEVY_CORRECTION: [FormLine<Self>; 4] = [
        FormLine::of("26"),
        FormLine::of("27"),
        FormLine::of("28"),
        FormLine::of("29"),
    ];
}

impl DeclarationBlank for LegalDeclarationForm {
    const ROWS: &'static [(FormLine<Self>, &'static str)] = LEGAL_ROWS;
    const INCOME: &'static [FormLine<Self>] = &[
        FormLine::of("01"),
        FormLine::of("02"),
        FormLine::of("03"),
        FormLine::of("04"),
        FormLine::of("05"),
    ];
    const TAX_ACCRUED: FormLine<Self> = FormLine::of("08");
    const LEVY_ACCRUED: FormLine<Self> = FormLine::of("19");
    const TAX_PREVIOUS: FormLine<Self> = FormLine::of("09");
    const LEVY_PREVIOUS: FormLine<Self> = FormLine::of("20");
    const TAX_PAYABLE: FormLine<Self> = FormLine::of("12");
    const LEVY_PAYABLE: FormLine<Self> = FormLine::of("21");
    const TAX_CORRECTION: [FormLine<Self>; 6] = [
        FormLine::of("13"),
        FormLine::of("14"),
        FormLine::of("15"),
        FormLine::of("16"),
        FormLine::of("17"),
        FormLine::of("18"),
    ];
    const LEVY_CORRECTION: [FormLine<Self>; 4] = [
        FormLine::of("22"),
        FormLine::of("23"),
        FormLine::of("24"),
        FormLine::of("25"),
    ];
}

/// The lines of F0103309 / F0103407 that the code of the module computes by number.
pub mod fop {
    use super::FopDeclarationForm as F;
    use kernel::FormLine;

    pub const R01: FormLine<F> = FormLine::of("01");
    pub const R02: FormLine<F> = FormLine::of("02");
    pub const R03: FormLine<F> = FormLine::of("03");
    pub const R04: FormLine<F> = FormLine::of("04");
    pub const R05: FormLine<F> = FormLine::of("05");
    pub const R06: FormLine<F> = FormLine::of("06");
    pub const R07: FormLine<F> = FormLine::of("07");
    pub const R08: FormLine<F> = FormLine::of("08");
    pub const R09: FormLine<F> = FormLine::of("09");
    pub const R10: FormLine<F> = FormLine::of("10");
    pub const R11: FormLine<F> = FormLine::of("11");
    pub const R12: FormLine<F> = FormLine::of("12");
    pub const R13: FormLine<F> = FormLine::of("13");
    pub const R14_1: FormLine<F> = FormLine::of("14.1");
    pub const R14_2: FormLine<F> = FormLine::of("14.2");
    pub const R14: FormLine<F> = FormLine::of("14");
    pub const R21: FormLine<F> = FormLine::of("21");
    pub const R22: FormLine<F> = FormLine::of("22");
    pub const R23: FormLine<F> = FormLine::of("23");
    pub const R24: FormLine<F> = FormLine::of("24");
    pub const R25: FormLine<F> = FormLine::of("25");
}

/// The lines of J0103509 that the module's code computes by number.
pub mod legal {
    use super::LegalDeclarationForm as F;
    use kernel::FormLine;

    pub const R01: FormLine<F> = FormLine::of("01");
    pub const R02: FormLine<F> = FormLine::of("02");
    pub const R03: FormLine<F> = FormLine::of("03");
    pub const R04: FormLine<F> = FormLine::of("04");
    pub const R05: FormLine<F> = FormLine::of("05");
    pub const R06: FormLine<F> = FormLine::of("06");
    pub const R07: FormLine<F> = FormLine::of("07");
    pub const R08: FormLine<F> = FormLine::of("08");
    pub const R09: FormLine<F> = FormLine::of("09");
    pub const R10: FormLine<F> = FormLine::of("10");
    pub const R11: FormLine<F> = FormLine::of("11");
    pub const R12: FormLine<F> = FormLine::of("12");
    pub const R19: FormLine<F> = FormLine::of("19");
    pub const R20: FormLine<F> = FormLine::of("20");
    pub const R21: FormLine<F> = FormLine::of("21");
}
