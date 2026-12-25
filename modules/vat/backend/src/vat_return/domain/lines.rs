//! The lines of the VAT return (наказ Мінфіну № 21 у ред. наказу № 400), as pure logic: line codes
//! ([`Line`] is a line of the form [`VatReturn`], not of another form), labels and XML tags (typed
//! tags of the XSD structure `J0200126`), the routing of `vat.invoices` movements and customs VAT
//! to the leaf lines (by basis and rate, every case named), rounding to whole hryvnias (п. 4
//! розд. III Порядку № 21) and the leaf-line sums of a period ([`Figures`]).

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::vat::VatRate;
use kernel::{Form, FormLine};
use regforms::forms::{Dec0, J0200126, Tag};

use crate::registers::vat_invoices::InvoiceBasis;

/// The VAT return (J0200126, наказ № 21 у ред. наказу № 400): the form that [`Line`]s are lines of.
pub struct VatReturn;

impl Form for VatReturn {
    const CODE: &'static str = "J0200126";
    const LABEL: &'static str = "Декларація з ПДВ";
    const LINES: Option<&'static [&'static str]> = Some(CODES);
}

/// A line of the VAT return (`1.1`, `9`, `16.1`, `21`).
pub type Line = FormLine<VatReturn>;

/// The codes of the lines in the order of the form.
pub const CODES: &[&str] = &[
    "1.1", "1.2", "1.3", "2.1", "2.2", "2.3.1", "2.3.2", "2.3.3", "3", "4.1", "4.1.1", "4.2",
    "4.2.1", "4.3", "4.3.1", "5", "5.1", "5.1.1", "6.1", "6.2", "7.1", "9", "10.1", "10.2", "10.3",
    "10.4", "11.1", "11.2", "11.3", "13.1", "13.2", "14", "15", "16", "16.1", "16.2", "17", "18",
    "19", "19.1", "20", "20.1", "20.2", "20.2.1", "20.2.2", "20.3", "21",
];

pub const L1_1: Line = FormLine::of("1.1");
pub const L1_2: Line = FormLine::of("1.2");
pub const L1_3: Line = FormLine::of("1.3");
pub const L2_1: Line = FormLine::of("2.1");
pub const L2_2: Line = FormLine::of("2.2");
pub const L2_3_1: Line = FormLine::of("2.3.1");
pub const L2_3_2: Line = FormLine::of("2.3.2");
pub const L2_3_3: Line = FormLine::of("2.3.3");
pub const L3: Line = FormLine::of("3");
pub const L4_1: Line = FormLine::of("4.1");
pub const L4_1_1: Line = FormLine::of("4.1.1");
pub const L4_2: Line = FormLine::of("4.2");
pub const L4_2_1: Line = FormLine::of("4.2.1");
pub const L4_3: Line = FormLine::of("4.3");
pub const L4_3_1: Line = FormLine::of("4.3.1");
pub const L5: Line = FormLine::of("5");
pub const L5_1: Line = FormLine::of("5.1");
pub const L5_1_1: Line = FormLine::of("5.1.1");
pub const L6_1: Line = FormLine::of("6.1");
pub const L6_2: Line = FormLine::of("6.2");
pub const L7_1: Line = FormLine::of("7.1");
pub const L9: Line = FormLine::of("9");
pub const L10_1: Line = FormLine::of("10.1");
pub const L10_2: Line = FormLine::of("10.2");
pub const L10_3: Line = FormLine::of("10.3");
pub const L10_4: Line = FormLine::of("10.4");
pub const L11_1: Line = FormLine::of("11.1");
pub const L11_2: Line = FormLine::of("11.2");
pub const L11_3: Line = FormLine::of("11.3");
pub const L13_1: Line = FormLine::of("13.1");
pub const L13_2: Line = FormLine::of("13.2");
pub const L14: Line = FormLine::of("14");
pub const L15: Line = FormLine::of("15");
pub const L16: Line = FormLine::of("16");
pub const L16_1: Line = FormLine::of("16.1");
pub const L16_2: Line = FormLine::of("16.2");
pub const L17: Line = FormLine::of("17");
pub const L18: Line = FormLine::of("18");
pub const L19: Line = FormLine::of("19");
pub const L19_1: Line = FormLine::of("19.1");
pub const L20: Line = FormLine::of("20");
pub const L20_1: Line = FormLine::of("20.1");
pub const L20_2: Line = FormLine::of("20.2");
pub const L20_2_1: Line = FormLine::of("20.2.1");
pub const L20_2_2: Line = FormLine::of("20.2.2");
pub const L20_3: Line = FormLine::of("20.3");
pub const L21: Line = FormLine::of("21");

/// A line computed from the leaf lines (ПКУ ст. 200; Порядок № 21 розд. V п. 4 пп. 5, п. 5): the
/// totals of `crate::vat_return::queries::declaration::Totals`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Total {
    R9,
    R16,
    R16_1,
    R16_2,
    R17,
    R18,
    R19,
    R19_1,
    R20,
    R20_1,
    R20_2,
    R20_2_1,
    R20_2_2,
    R20_3,
    R21,
}

/// Where a line's figures come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A leaf line: the sums of the books, rounded from their kopecks.
    Leaf,
    /// A total of the return.
    Total(Total),
}

/// Description of a form line: its code, label, the J0200126 tags of columns A (volume) and B
/// (VAT), and where its figures come from.
#[derive(Debug, Clone)]
pub struct LineDef {
    pub line: Line,
    pub label: &'static str,
    pub tag_base: Option<Tag<Dec0>>,
    pub tag_vat: Option<Tag<Dec0>>,
    pub source: Source,
}

/// The form's lines, in form order (наказ № 21 у ред. наказу № 400).
pub const LINES: &[LineDef] = &[
    LineDef {
        line: L1_1,
        label: "Операції на митній території України, що оподатковуються за основною ставкою",
        tag_base: Some(J0200126::R11GA),
        tag_vat: Some(J0200126::R11GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L1_2,
        label: "Операції на митній території України, що оподатковуються за ставкою 7 %",
        tag_base: Some(J0200126::R12GA),
        tag_vat: Some(J0200126::R12GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L1_3,
        label: "Операції на митній території України, що оподатковуються за ставкою 14 %",
        tag_base: Some(J0200126::R13GA),
        tag_vat: Some(J0200126::R13GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L2_1,
        label: "Експорт товарів: операції, що оподатковуються за нульовою ставкою (код 901)",
        tag_base: Some(J0200126::R21GA),
        tag_vat: None,
        source: Source::Leaf,
    },
    // Порядок № 21, розд. V п. 3 пп. 3 (ред. наказу № 400): «У рядку 2.2 вказуються обсяги
    // операцій з вивезення товарів за межі митної території України, які звільнені від
    // оподаткування»; 2.3.1 — вивезення у митному режимі експорту окремих видів товарів за
    // нульовою ставкою (пп. «а» пп. 97.2 п. 97 підрозд. 2 розд. XX ПКУ), 2.3.2 / 2.3.3 — за
    // основною ставкою / 14 % (пп. «б» пп. 97.2): тип причини ПН 22
    LineDef {
        line: L2_2,
        label: "Вивезення товарів за межі митної території: операції, звільнені від оподаткування",
        tag_base: Some(J0200126::R22GA),
        tag_vat: None,
        source: Source::Leaf,
    },
    LineDef {
        line: L2_3_1,
        label: "Вивезення окремих видів товарів у митному режимі експорту: за нульовою ставкою (пп. «а» пп. 97.2 п. 97 підрозд. 2 розд. XX ПКУ)",
        tag_base: Some(J0200126::R231GA),
        tag_vat: None,
        source: Source::Leaf,
    },
    LineDef {
        line: L2_3_2,
        label: "Вивезення окремих видів товарів у митному режимі експорту: за основною ставкою (пп. «б» пп. 97.2 п. 97 підрозд. 2 розд. XX ПКУ)",
        tag_base: Some(J0200126::R232GA),
        tag_vat: Some(J0200126::R232GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L2_3_3,
        label: "Вивезення окремих видів товарів у митному режимі експорту: за ставкою 14 % (пп. «б» пп. 97.2 п. 97 підрозд. 2 розд. XX ПКУ)",
        tag_base: Some(J0200126::R233GA),
        tag_vat: Some(J0200126::R233GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L3,
        label: "Інші операції, що оподатковуються за нульовою ставкою (код 902)",
        tag_base: Some(J0200126::R30GA),
        tag_vat: None,
        source: Source::Leaf,
    },
    LineDef {
        line: L4_1,
        label: "Податкові зобов'язання за п. 198.5 і п. 199.1 ПКУ за основною ставкою",
        tag_base: Some(J0200126::R41GA),
        tag_vat: Some(J0200126::R41GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L4_1_1,
        label: "Коригування податкових зобов'язань за п. 198.5 і п. 199.1 ПКУ за основною ставкою (розрахунки коригування до таких ПН)",
        tag_base: Some(J0200126::R411GA),
        tag_vat: Some(J0200126::R411GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L4_2,
        label: "Податкові зобов'язання за п. 198.5 і п. 199.1 ПКУ за ставкою 7 %",
        tag_base: Some(J0200126::R42GA),
        tag_vat: Some(J0200126::R42GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L4_2_1,
        label: "Коригування податкових зобов'язань за п. 198.5 і п. 199.1 ПКУ за ставкою 7 %",
        tag_base: Some(J0200126::R421GA),
        tag_vat: Some(J0200126::R421GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L4_3,
        label: "Податкові зобов'язання за п. 198.5 і п. 199.1 ПКУ за ставкою 14 %",
        tag_base: Some(J0200126::R43GA),
        tag_vat: Some(J0200126::R43GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L4_3_1,
        label: "Коригування податкових зобов'язань за п. 198.5 і п. 199.1 ПКУ за ставкою 14 %",
        tag_base: Some(J0200126::R431GA),
        tag_vat: Some(J0200126::R431GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L5,
        label: "Операції, звільнені від оподаткування, та операції, що не є об'єктом оподаткування (ст. 196, 197, п. 186.2–186.3 ПКУ)",
        tag_base: Some(J0200126::R50GA),
        tag_vat: None,
        source: Source::Leaf,
    },
    LineDef {
        line: L5_1,
        label: "З рядка 5 — операції, звільнені від оподаткування (ст. 197 ПКУ, код 903, додаток 4)",
        tag_base: Some(J0200126::R51GA),
        tag_vat: None,
        source: Source::Leaf,
    },
    LineDef {
        line: L5_1_1,
        label: "З рядка 5.1 — коригування обсягу операцій, звільнених від оподаткування (розрахунки коригування до ПН «Без ПДВ»)",
        tag_base: Some(J0200126::R511GA),
        tag_vat: None,
        source: Source::Leaf,
    },
    LineDef {
        line: L6_1,
        label: "Послуги, отримані від нерезидента на митній території України, за основною ставкою (ПН отримувача, тип 14, і розрахунки коригування до неї)",
        tag_base: Some(J0200126::R61GA),
        tag_vat: Some(J0200126::R61GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L6_2,
        label: "Послуги, отримані від нерезидента на митній території України, за ставкою 7 % (ПН типу 14 і розрахунки коригування до неї)",
        tag_base: Some(J0200126::R62GA),
        tag_vat: Some(J0200126::R62GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L7_1,
        label: "Коригування обсягів постачання та податкових зобов'язань (розрахунки коригування)",
        tag_base: Some(J0200126::R71GA),
        tag_vat: Some(J0200126::R71GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L9,
        label: "Усього податкових зобов'язань (р. 1.1 + 1.2 + 1.3 + 4.1 + 4.1.1 + 4.2 + 4.2.1 + 4.3 + 4.3.1 + 6.1 + 6.2 + 7.1)",
        tag_base: None,
        tag_vat: Some(J0200126::R90GB),
        source: Source::Total(Total::R9),
    },
    LineDef {
        line: L10_1,
        label: "Придбання з ПДВ за основною ставкою (зареєстровані в ЄРПН податкові накладні)",
        tag_base: Some(J0200126::R101GA),
        tag_vat: Some(J0200126::R101GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L10_2,
        label: "Придбання з ПДВ за ставкою 7 %",
        tag_base: Some(J0200126::R102GA),
        tag_vat: Some(J0200126::R102GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L10_3,
        label: "Придбання з ПДВ за ставкою 14 %",
        tag_base: Some(J0200126::R103GA),
        tag_vat: Some(J0200126::R103GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L10_4,
        label: "Придбання без ПДВ (від неплатників, звільнені, нульова ставка)",
        tag_base: Some(J0200126::R104GA),
        tag_vat: None,
        source: Source::Leaf,
    },
    LineDef {
        line: L11_1,
        label: "Ввезення товарів на митну територію України за основною ставкою (митні декларації)",
        tag_base: Some(J0200126::R111GA),
        tag_vat: Some(J0200126::R111GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L11_2,
        label: "Ввезення товарів за ставкою 7 %",
        tag_base: Some(J0200126::R112GA),
        tag_vat: Some(J0200126::R112GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L11_3,
        label: "Ввезення товарів за ставкою 14 %",
        tag_base: Some(J0200126::R113GA),
        tag_vat: Some(J0200126::R113GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L13_1,
        label: "Отримання послуг від нерезидента на митній території України за основною ставкою (податковий кредит за ПН типу 14 і розрахунками коригування до неї)",
        tag_base: Some(J0200126::R131GA),
        tag_vat: Some(J0200126::R131GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L13_2,
        label: "Отримання послуг від нерезидента на митній території України за ставкою 7 % (податковий кредит за ПН типу 14 і розрахунками коригування до неї)",
        tag_base: Some(J0200126::R132GA),
        tag_vat: Some(J0200126::R132GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L14,
        label: "Коригування податкового кредиту (вхідні розрахунки коригування)",
        tag_base: Some(J0200126::R140GA),
        tag_vat: Some(J0200126::R140GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L15,
        label: "Коригування податкового кредиту при поверненні товару чи попередньої оплати без реєстрації розрахунку коригування в ЄРПН (пп. «б» пп. 192.1.1 ПКУ)",
        tag_base: Some(J0200126::R150GA),
        tag_vat: Some(J0200126::R150GB),
        source: Source::Leaf,
    },
    LineDef {
        line: L16,
        label: "Від'ємне значення попереднього звітного періоду",
        tag_base: None,
        tag_vat: Some(J0200126::R160GB),
        source: Source::Total(Total::R16),
    },
    LineDef {
        line: L16_1,
        label: "Від'ємне значення попереднього періоду (рядок 21 декларації за попередній місяць)",
        tag_base: None,
        tag_vat: Some(J0200126::R161GB),
        source: Source::Total(Total::R16_1),
    },
    LineDef {
        line: L16_2,
        label: "Збільшено / зменшено залишок від'ємного значення за результатами поданих уточнюючих розрахунків",
        tag_base: None,
        tag_vat: Some(J0200126::R162GB),
        source: Source::Total(Total::R16_2),
    },
    LineDef {
        line: L17,
        label: "Усього податковий кредит (р. 10 + 11 + 13.1 + 13.2 + 14 + 15 + 16)",
        tag_base: None,
        tag_vat: Some(J0200126::R170GB),
        source: Source::Total(Total::R17),
    },
    LineDef {
        line: L18,
        label: "Сума податку, що підлягає сплаті до бюджету (р. 9 − р. 17, якщо більше нуля)",
        tag_base: None,
        tag_vat: Some(J0200126::R180GB),
        source: Source::Total(Total::R18),
    },
    LineDef {
        line: L19,
        label: "Від'ємне значення різниці (р. 17 − р. 9, якщо більше нуля)",
        tag_base: None,
        tag_vat: Some(J0200126::R190GB),
        source: Source::Total(Total::R19),
    },
    LineDef {
        line: L19_1,
        label: "Перевищення від'ємного значення над сумою за п. 200¹.3 ПКУ (графа 3 — сума за п. 200¹.3 на момент подання)",
        tag_base: Some(J0200126::R191G3),
        tag_vat: Some(J0200126::R191GB),
        source: Source::Total(Total::R19_1),
    },
    LineDef {
        line: L20,
        label: "Від'ємне значення в межах суми за п. 200¹.3 ПКУ (р. 19 − р. 19.1)",
        tag_base: None,
        tag_vat: Some(J0200126::R200GB),
        source: Source::Total(Total::R20),
    },
    LineDef {
        line: L20_1,
        label: "Від'ємне значення, що зараховується у зменшення суми податкового боргу з ПДВ",
        tag_base: None,
        tag_vat: Some(J0200126::R201GB),
        source: Source::Total(Total::R20_1),
    },
    LineDef {
        line: L20_2,
        label: "Від'ємне значення, що підлягає бюджетному відшкодуванню (р. 20.2.1 + 20.2.2)",
        tag_base: None,
        tag_vat: Some(J0200126::R202GB),
        source: Source::Total(Total::R20_2),
    },
    LineDef {
        line: L20_2_1,
        label: "Бюджетне відшкодування на рахунок платника в банку",
        tag_base: None,
        tag_vat: Some(J0200126::R2021GB),
        source: Source::Total(Total::R20_2_1),
    },
    LineDef {
        line: L20_2_2,
        label: "Бюджетне відшкодування у рахунок сплати інших платежів до державного бюджету",
        tag_base: None,
        tag_vat: Some(J0200126::R2022GB),
        source: Source::Total(Total::R20_2_2),
    },
    LineDef {
        line: L20_3,
        label: "Від'ємне значення, що зараховується до складу податкового кредиту наступного періоду (р. 20 − 20.1 − 20.2)",
        tag_base: None,
        tag_vat: Some(J0200126::R203GB),
        source: Source::Total(Total::R20_3),
    },
    LineDef {
        line: L21,
        label: "Від'ємне значення, що зараховується до складу податкового кредиту наступного звітного періоду (р. 19.1 + р. 20.3)",
        tag_base: None,
        tag_vat: Some(J0200126::R210GB),
        source: Source::Total(Total::R21),
    },
];

/// The description of a line.
pub fn def_of(line: &Line) -> Option<&'static LineDef> {
    LINES.iter().find(|d| d.line == *line)
}

/// Leaf lines: rounded from their kopecks.
pub fn leaves() -> impl Iterator<Item = &'static Line> {
    LINES
        .iter()
        .filter(|d| d.source == Source::Leaf)
        .map(|d| &d.line)
}

/// Lines of the liabilities summed into line 9 (column B; the XSD formula of `R90GB`).
pub(crate) const LIABILITIES: &[Line] = &[
    L1_1, L1_2, L1_3, L2_3_2, L2_3_3, L4_1, L4_1_1, L4_2, L4_2_1, L4_3, L4_3_1, L6_1, L6_2, L7_1,
];
/// Lines of the credit summed into line 17 (column B), line 16 apart.
pub(crate) const CREDIT: &[Line] = &[
    L10_1, L10_2, L10_3, L11_1, L11_2, L11_3, L13_1, L13_2, L14, L15,
];
/// The codes of [`LIABILITIES`] and [`CREDIT`], used by the template of the rule «the return = the
/// turnovers of 641»: `Term::Lines` takes codes as text, and a test keeps the two equal.
pub(crate) const SECTION_I_LINE_CODES: &[&str] = &[
    "1.1", "1.2", "1.3", "2.3.2", "2.3.3", "4.1", "4.1.1", "4.2", "4.2.1", "4.3", "4.3.1", "6.1",
    "6.2", "7.1",
];
pub(crate) const SECTION_II_LINE_CODES: &[&str] = &[
    "10.1", "10.2", "10.3", "11.1", "11.2", "11.3", "13.1", "13.2", "14", "15",
];

/// The line of an issued tax invoice movement by basis and rate. A type 14 tax invoice is at 20 or
/// 7 % only (line 6.1 / 6.2): the 14 % rate is for agricultural goods (пп. «г» п. 193.1 ПКУ), and
/// the form has no line 6.3.
pub fn out_line(basis: InvoiceBasis, rate: VatRate) -> Option<Line> {
    use InvoiceBasis as B;
    use VatRate as R;
    match (basis, rate) {
        (B::ReverseCharge, R::Twenty) => Some(L6_1),
        (B::ReverseCharge, R::Seven) => Some(L6_2),
        (
            B::ReverseCharge,
            R::Fourteen | R::ZeroExport | R::ZeroDomestic | R::Exempt | R::NonPayer | R::NotObject,
        ) => None,
        (B::NonBusiness, R::Twenty) => Some(L4_1),
        (B::NonBusiness, R::Seven) => Some(L4_2),
        (B::NonBusiness, R::Fourteen) => Some(L4_3),
        (B::Shipment | B::Payment | B::Other | B::MinBase | B::NonBusiness, r) => match r {
            R::Twenty => Some(L1_1),
            R::Seven => Some(L1_2),
            R::Fourteen => Some(L1_3),
            R::ZeroExport => Some(L2_1),
            R::ZeroDomestic => Some(L3),
            R::Exempt => Some(L5),
            R::NonPayer | R::NotObject => None,
        },
    }
}

/// The line 2.2 / 2.3.x of an issued export tax invoice. Reason type 07 at the rate «Звільнено»
/// goes to line 2.2 (Порядок № 21, розд. V п. 3 пп. 3: «обсяги операцій з вивезення товарів за межі
/// митної території України, які звільнені від оподаткування»; Порядок № 1307, п. 16 пп. 6, код
/// 903). Reason type 22 (вивезення окремих видів товарів у митному режимі експорту, п. 97 підрозд.
/// 2 розд. XX ПКУ) goes to 2.3.1 at 0 %, 2.3.2 at 20 %, 2.3.3 at 14 %. `None` means the line of
/// [`out_line`].
pub fn export_line(export: Export, rate: VatRate) -> Option<Line> {
    use VatRate as R;
    match (export, rate) {
        (Export::Ordinary, R::Exempt) => Some(L2_2),
        (Export::Special, R::ZeroExport) => Some(L2_3_1),
        (Export::Special, R::Twenty) => Some(L2_3_2),
        (Export::Special, R::Fourteen) => Some(L2_3_3),
        (
            Export::Ordinary,
            R::Twenty
            | R::Seven
            | R::Fourteen
            | R::ZeroExport
            | R::ZeroDomestic
            | R::NonPayer
            | R::NotObject,
        )
        | (Export::Special, R::Seven | R::ZeroDomestic | R::Exempt | R::NonPayer | R::NotObject) => {
            None
        }
    }
}

/// The export a tax invoice is of, by its reason type (Порядок № 1307, п. 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Export {
    /// Type 07: the export of goods (пп. 195.1.1 ПКУ) and the exempt export.
    Ordinary,
    /// Type 22: the export of separate kinds of goods (п. 97 підрозд. 2 розд. XX ПКУ).
    Special,
}

/// The line of a registered incoming tax invoice movement by basis and rate: purchases without VAT
/// (0 %, «Без ПДВ», from a non-payer, not an object) always go to line 10.4 (Порядок № 21 розд. V
/// п. 4 пп. 1 «включаються»).
pub fn in_line(basis: InvoiceBasis, rate: VatRate) -> Option<Line> {
    use InvoiceBasis as B;
    use VatRate as R;
    match (basis, rate) {
        (B::ReverseCharge, R::Seven) => Some(L13_2),
        (B::ReverseCharge, _) => Some(L13_1),
        (B::Shipment | B::Payment | B::Other | B::NonBusiness | B::MinBase, r) => match r {
            R::Twenty => Some(L10_1),
            R::Seven => Some(L10_2),
            R::Fourteen => Some(L10_3),
            R::ZeroExport | R::ZeroDomestic | R::Exempt | R::NonPayer | R::NotObject => Some(L10_4),
        },
    }
}

/// The line of an issued adjustment, by the basis and rate of the tax invoice it adjusts (наказ
/// № 21 у ред. наказу № 400, розд. V п. 3). An adjustment of a type 14 tax invoice goes to lines
/// 6.1 / 6.2 «а також коригування податкових зобов'язань, нарахованих за такими операціями»
/// (пп. 7); of a п. 198.5 / 199.1 ПКУ tax invoice, to lines 4.1.1 / 4.2.1 / 4.3.1 (пп. 5); of the
/// exempt rows of a «Без ПДВ» tax invoice, to line 5.1.1, together with lines 5 and 5.1 that it is
/// part of ([`adjustment_lines`]; an advance «Без ПДВ» taken by goods with VAT leaves its tax
/// invoice by an adjustment, −6 000,00 in lines 5, 5.1 and 5.1.1); the others go to line 7.1
/// (пп. 8).
pub fn adjustment_out_line(basis: InvoiceBasis, rate: VatRate) -> Line {
    use InvoiceBasis as B;
    use VatRate as R;
    match (basis, rate) {
        (_, R::Exempt) => L5_1_1,
        (B::ReverseCharge, R::Seven) => L6_2,
        (B::ReverseCharge, _) => L6_1,
        (B::NonBusiness, R::Twenty) => L4_1_1,
        (B::NonBusiness, R::Seven) => L4_2_1,
        (B::NonBusiness, R::Fourteen) => L4_3_1,
        // Every other basis and rate: «інші» adjustments (пп. 8).
        _ => L7_1,
    }
}

/// The lines that an issued adjustment of `line` ([`adjustment_out_line`]) adds to: line 5.1.1 is
/// part of line 5.1, which is part of line 5, so the adjustment adds to all three; any other adds
/// only to its own.
pub fn adjustment_lines(line: &Line) -> Vec<Line> {
    if *line == L5_1_1 {
        vec![L5, L5_1, L5_1_1]
    } else {
        vec![line.clone()]
    }
}

/// The line of a registered incoming adjustment: an adjustment of a type 14 tax invoice of the
/// recipient of a nonresident's services goes to lines 13.1 / 13.2 «а також коригування податкового
/// кредиту» (Порядок № 21, розд. V п. 4 пп. 1); adjustments of suppliers' tax invoices go to line
/// 14.
pub fn adjustment_in_line(basis: InvoiceBasis, rate: VatRate) -> Line {
    match (basis, rate) {
        (InvoiceBasis::ReverseCharge, VatRate::Seven) => L13_2,
        (InvoiceBasis::ReverseCharge, _) => L13_1,
        (
            InvoiceBasis::Shipment
            | InvoiceBasis::Payment
            | InvoiceBasis::Other
            | InvoiceBasis::NonBusiness
            | InvoiceBasis::MinBase,
            _,
        ) => L14,
    }
}

/// Line of customs VAT by rate.
pub fn customs_line(rate: VatRate) -> Option<Line> {
    match rate {
        VatRate::Twenty => Some(L11_1),
        VatRate::Seven => Some(L11_2),
        VatRate::Fourteen => Some(L11_3),
        VatRate::ZeroExport
        | VatRate::ZeroDomestic
        | VatRate::Exempt
        | VatRate::NonPayer
        | VatRate::NotObject => None,
    }
}

/// A line, given as its constant or as its code in text (for readers in other areas that keep the
/// codes as text: `crate::invoices::queries::compensating`); a code that matches no line means no
/// line.
pub trait LineRef {
    fn line(&self) -> Option<Line>;
}

impl LineRef for Line {
    fn line(&self) -> Option<Line> {
        Some(self.clone())
    }
}

/// Unrounded sums of the leaf lines of a period.
#[derive(Debug, Clone, Default)]
pub struct Figures {
    pub sums: BTreeMap<Line, (Amount, Amount)>,
    /// The remarks of the return, with catalogue codes.
    pub notes: Vec<engine::notice::Notice>,
}

impl Figures {
    pub fn add(&mut self, line: Line, base: Amount, vat: Amount) {
        let e = self.sums.entry(line).or_default();
        e.0 += base;
        e.1 += vat;
    }

    pub fn exact(&self, line: &(impl LineRef + ?Sized)) -> (Amount, Amount) {
        line.line()
            .and_then(|l| self.sums.get(&l).copied())
            // saturate: a line missing from the return is zero (the form leaves it blank)
            .unwrap_or_default()
    }

    /// A leaf line rounded to whole hryvnias (половина від нуля).
    pub fn rounded(&self, line: &(impl LineRef + ?Sized)) -> (Amount, Amount) {
        let (b, v) = self.exact(line);
        (round(b), round(v))
    }

    fn sum_vat(&self, lines: &[Line]) -> Amount {
        lines.iter().map(|l| self.rounded(l).1).sum()
    }

    /// Line 9 (rounded lines).
    pub fn liabilities(&self) -> Amount {
        self.sum_vat(LIABILITIES)
    }

    /// Line 9 with kopecks: the exact sums of its lines. The rows of table 1 of Д2 are written with
    /// kopecks, as the exact credit minus these exact liabilities (e.g. 1 000,40 − 600,40 = 400,00,
    /// not 1 000,40 − 600 = 400,40), while the return states line 9 in whole hryvnias (Порядок № 21
    /// розд. III п. 4).
    pub fn exact_liabilities(&self) -> Amount {
        LIABILITIES.iter().map(|l| self.exact(l).1).sum()
    }

    /// Line 17 without line 16 (rounded lines).
    pub fn credit_without_carry(&self) -> Amount {
        self.sum_vat(CREDIT)
    }
}

/// The most the rounding of the lines moves line 9 less line 17 from the exact sums: half a
/// hryvnia for each of [`LIABILITIES`] and [`CREDIT`].
pub fn rounding_bound() -> Amount {
    // not-a-norm: technical: half of the unit the lines are rounded to, the most one of them moves
    let half = Amount::from_scaled(50);
    LIABILITIES.iter().chain(CREDIT).map(|_| half).sum()
}

/// Rounds to whole hryvnias, half away from zero.
pub fn round(a: Amount) -> Amount {
    Amount::new(regforms::round_amount_uah(a))
}

/// The XML tag of a line column in the simplified view of earlier versions: `1.1` → `R011G3`
/// (volume) / `R011G4` (VAT); `10.1` → `R101G…`. Kept for clients and scenarios that read that view
/// (`xml`); the DPS file uses the XSD tags (`R11GA`, `R11GB`).
pub fn xml_tag(code: &str, column: u8) -> String {
    // saturate: a code without a minor part is minor 0 (1 → 1.0)
    let (major, minor) = code.split_once('.').unwrap_or((code, "0"));
    // saturate: the codes of the lines are constants with numeric majors
    let major: u32 = major.parse().unwrap_or(0);
    let minor = minor.replace('.', "");
    format!("R{major:02}{minor}G{column}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routing_of_lines() {
        use InvoiceBasis as B;
        use VatRate as R;
        assert_eq!(out_line(B::Shipment, R::Twenty), Some(L1_1));
        assert_eq!(out_line(B::MinBase, R::Twenty), Some(L1_1));
        assert_eq!(out_line(B::Payment, R::Seven), Some(L1_2));
        assert_eq!(out_line(B::NonBusiness, R::Twenty), Some(L4_1));
        assert_eq!(out_line(B::ReverseCharge, R::Twenty), Some(L6_1));
        assert_eq!(out_line(B::ReverseCharge, R::Seven), Some(L6_2));
        assert_eq!(out_line(B::ReverseCharge, R::Fourteen), None);
        assert_eq!(in_line(B::ReverseCharge, R::Seven), Some(L13_2));
        assert_eq!(adjustment_out_line(B::ReverseCharge, R::Twenty), L6_1);
        assert_eq!(adjustment_out_line(B::NonBusiness, R::Seven), L4_2_1);
        assert_eq!(adjustment_out_line(B::Shipment, R::Twenty), L7_1);
        assert_eq!(adjustment_out_line(B::Payment, R::Exempt), L5_1_1);
        assert_eq!(adjustment_lines(&L5_1_1), vec![L5, L5_1, L5_1_1]);
        assert_eq!(adjustment_in_line(B::ReverseCharge, R::Twenty), L13_1);
        assert_eq!(adjustment_in_line(B::Other, R::Twenty), L14);
        assert_eq!(out_line(B::Shipment, R::ZeroExport), Some(L2_1));
        assert_eq!(out_line(B::Shipment, R::ZeroDomestic), Some(L3));
        assert_eq!(out_line(B::NonBusiness, R::ZeroExport), Some(L2_1));
        assert_eq!(out_line(B::Other, R::Exempt), Some(L5));
        assert_eq!(out_line(B::Other, R::NotObject), None);
        assert_eq!(in_line(B::Other, R::Twenty), Some(L10_1));
        assert_eq!(in_line(B::ReverseCharge, R::Twenty), Some(L13_1));
        assert_eq!(in_line(B::Other, R::Exempt), Some(L10_4));
        assert_eq!(customs_line(R::Twenty), Some(L11_1));
        assert_eq!(customs_line(R::Exempt), None);
    }

    #[test]
    fn leaves_are_rounded_half_away_from_zero() {
        // 100 123,45 → 100 123; 20 024,69 → 20 025; −48,00 → −48
        let mut f = Figures::default();
        f.add(
            L1_1,
            Amount::new(rust_decimal_macros::dec!(100123.45)),
            Amount::new(rust_decimal_macros::dec!(20024.69)),
        );
        f.add(
            L7_1,
            Amount::new(rust_decimal_macros::dec!(-240)),
            Amount::new(rust_decimal_macros::dec!(-48)),
        );
        assert_eq!(f.rounded(&L1_1).0.to_string(), "100123.00");
        assert_eq!(f.rounded(&L1_1).1.to_string(), "20025.00");
        // Line 9 from rounded lines: 20 025 − 48 = 19 977.
        assert_eq!(f.liabilities().to_string(), "19977.00");
    }

    #[test]
    fn view_tags() {
        assert_eq!(xml_tag("1.1", 4), "R011G4");
        assert_eq!(xml_tag("10.1", 3), "R101G3");
        assert_eq!(xml_tag("18", 4), "R180G4");
    }

    #[test]
    fn every_line_has_a_tag() {
        assert_eq!(LINES.len(), CODES.len());
        for (d, code) in LINES.iter().zip(CODES) {
            assert_eq!(d.line.as_str(), *code);
            assert!(!d.label.is_empty(), "{code}");
            assert!(d.tag_base.is_some() || d.tag_vat.is_some(), "{code}");
        }
        // The export: + 2.2, 2.3.1, 2.3.2, 2.3.3; the change of the nomenclature: + 5.1.1.
        assert_eq!(leaves().count(), 32);
        let codes = |l: &[Line]| l.iter().map(|l| l.as_str().to_string()).collect::<Vec<_>>();
        assert_eq!(codes(LIABILITIES), SECTION_I_LINE_CODES);
        assert_eq!(codes(CREDIT), SECTION_II_LINE_CODES);
    }
}
