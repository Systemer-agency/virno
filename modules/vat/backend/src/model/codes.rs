//! The closed code sets of the module's tax documents as types: the first event of a tax invoice,
//! the code of a consolidated tax invoice, the kind and reason of an adjustment, the reason code of
//! an adjustment row and the use of a purchase. Each is a `FieldEnum`: the field's values in the
//! metadata are its `OPTIONS`, and the posting matches its variants without `_ =>`, so a new value
//! does not compile until every place handles it.

use engine::typed::FieldEnum;

/// «Перша подія» of a tax invoice (`tax_invoice.firstEvent`): what the liabilities arise from on
/// the date of the first event (п. 187.1 ПКУ) — a shipment, a payment, or a tax invoice without a
/// first event (the special types of п. 8 Порядку № 1307).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FirstEvent {
    #[value(code = "SHIPMENT", label = "Відвантаження (постачання)")]
    Shipment,
    #[value(code = "PAYMENT", label = "Оплата (передоплата)")]
    Payment,
    #[value(code = "OTHER", label = "Інша підстава (без першої події)")]
    Other,
}

/// «Зведена податкова накладна» (Порядок № 1307, п. 10, п. 11): the code of the consolidated
/// invoice (unverified: check the full list of codes).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Consolidated {
    #[value(
        code = "1",
        label = "1 — у разі нарахування податкових зобов'язань відповідно до п. 198.5 ПКУ"
    )]
    NonBusiness,
    #[value(
        code = "2",
        label = "2 — у разі нарахування податкових зобов'язань відповідно до п. 199.1 ПКУ"
    )]
    PartialUse,
    #[value(
        code = "3",
        label = "3 — зведена на перевищення ціни придбання над ціною постачання (п. 188.1 ПКУ, п. 15 Порядку № 1307)"
    )]
    MinBase,
    #[value(
        code = "4",
        label = "4 — зведена на безперервне (ритмічне) постачання (п. 201.4 ПКУ, п. 19 Порядку № 1307)"
    )]
    Continuous,
}

impl Consolidated {
    /// A consolidated tax invoice of п. 11 Порядку № 1307 (code 1 for п. 198.5, 2 for п. 199.1
    /// ПКУ): its rows are the dates and numbers of the invoices, not a description of goods. Codes
    /// 3 and 4 are the consolidated invoices of п. 15 and п. 19, which have their own rules.
    pub const fn by_invoices(self) -> bool {
        match self {
            Consolidated::NonBusiness | Consolidated::PartialUse => true,
            Consolidated::MinBase | Consolidated::Continuous => false,
        }
    }
}

/// The kind of an adjustment (`tax_adjustment.kind`, `incoming_tax_adjustment.kind`): the
/// liabilities (the tax credit) decrease or increase (п. 192.1 ПКУ). The labels are for an issued
/// adjustment; those of the incoming one name the tax credit ([`ADJUSTMENT_KINDS_IN`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdjustmentKind {
    #[value(code = "DECREASE", label = "Зменшення податкових зобов'язань")]
    Decrease,
    #[value(code = "INCREASE", label = "Збільшення податкових зобов'язань")]
    Increase,
    /// A correction of an error that does not change the compensation, such as a code of УКТ ЗЕД, a
    /// unit or a description (п. 192.1 абз. 6 ПКУ): the tax invoice row with «−» and a new row with
    /// the corrected values, the same amounts. The supplier registers it (п. 192.1 абз. 4, п. 26
    /// Порядку № 1307); it makes no entries and no return lines. Issued adjustments only.
    #[value(code = "NO_CHANGE", label = "Виправлення без зміни суми")]
    NoChange,
    /// A change of the nomenclature of the tax invoice on an advance (код причини 104). The goods
    /// shipped bear another rate than the advance (20 % paid, 7 % shipped), so the volume and the
    /// VAT may change with different signs: the invoice row with «−» and the new rows of the goods,
    /// each row with its own sign (Порядок № 1307 п. 21, 23). The sign of its total VAT decides
    /// whether it increases or decreases the liabilities, and so who registers it (a provisional
    /// decision; `tax_adjustment::effect_with`): for the supplier the liabilities, for the buyer
    /// who received it the tax credit (`incoming_tax_adjustment`).
    #[value(code = "NOMENCLATURE", label = "Зміна номенклатури (ставки)")]
    Nomenclature,
}

engine::labelled_codes!(AdjustmentKind, "VatAdjustmentKind");

/// The code back (a line of the deadlines kept by a remembered read, `vat.deadline_lines`).
impl<'de> serde::Deserialize<'de> for AdjustmentKind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let code = String::deserialize(d)?;
        AdjustmentKind::ALL
            .iter()
            .copied()
            .find(|k| k.code() == code)
            .ok_or_else(|| serde::de::Error::custom(format!("невідомий вид коригування «{code}»")))
    }
}

impl AdjustmentKind {
    /// Whether the kind itself increases the liabilities (the tax credit). For a change of the
    /// nomenclature only the sign of its VAT decides, so read the document
    /// (`tax_adjustment::effect`).
    pub const fn is_increase(self) -> bool {
        match self {
            AdjustmentKind::Increase => true,
            AdjustmentKind::Decrease | AdjustmentKind::NoChange | AdjustmentKind::Nomenclature => {
                false
            }
        }
    }

    /// Whether the kind itself decreases the liabilities (the tax credit); see
    /// [`AdjustmentKind::is_increase`].
    pub const fn is_decrease(self) -> bool {
        match self {
            AdjustmentKind::Decrease => true,
            AdjustmentKind::Increase | AdjustmentKind::NoChange | AdjustmentKind::Nomenclature => {
                false
            }
        }
    }

    /// Whether the rows carry their own signs (the invoice row with «−», the new rows with «+»), as
    /// in a change of the nomenclature. Rows of the other kinds hold the positive amounts by which
    /// the kind increases or decreases.
    pub const fn signed_rows(self) -> bool {
        match self {
            AdjustmentKind::Nomenclature => true,
            AdjustmentKind::Increase | AdjustmentKind::Decrease | AdjustmentKind::NoChange => false,
        }
    }
}

/// The kinds of an incoming adjustment (the tax credit is adjusted): the codes of
/// [`AdjustmentKind`] with the labels of the tax credit.
pub const ADJUSTMENT_KINDS_IN: &[(&str, &str)] = &[
    (
        AdjustmentKind::Decrease.code(),
        "Зменшення податкового кредиту",
    ),
    (
        AdjustmentKind::Increase.code(),
        "Збільшення податкового кредиту",
    ),
    // The supplier's adjustment with the code 104: the credit changes by the sign of its VAT.
    (
        AdjustmentKind::Nomenclature.code(),
        "Зміна номенклатури (ставки)",
    ),
];

/// «Причина коригування» in the header of an adjustment.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AdjustmentReason {
    #[value(code = "RETURN", label = "Повернення товарів")]
    Return,
    #[value(code = "ADVANCE_REFUND", label = "Повернення авансу")]
    AdvanceRefund,
    #[value(code = "PRICE", label = "Зміна ціни")]
    Price,
    #[value(code = "QTY", label = "Зміна кількості")]
    Qty,
    #[value(code = "ERROR", label = "Виправлення помилки")]
    Error,
    /// An error in the header part of the tax invoice (Порядок № 1307 п. 22): a «Виправлення без
    /// зміни суми» adjustment without rows, which corrects only the header details.
    #[value(code = "HEADER_ERROR", label = "Помилка в заголовній частині")]
    HeaderError,
    /// The goods shipped against an advance differ from those of its tax invoice (код 104).
    #[value(code = "NOMENCLATURE", label = "Зміна номенклатури")]
    Nomenclature,
    #[value(code = "OTHER", label = "Інша причина")]
    Other,
}

/// Reason codes of a row adjustment (графа 2.1 of the adjustment calculation, додаток 2 до ПН).
/// This is the ДПС directory of conventional codes (Порядок № 1307 п. 23: ДПС «визначає умовні коди
/// причин коригування … та забезпечує їх оприлюднення»), taken from the text in «Дебет-Кредит» of
/// 24.09.2021 (unverified: check on tax.gov.ua). Codes 302–304 are not used since 01.10.2021.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowReason {
    #[value(code = "101", label = "101 — зміна ціни")]
    Price,
    #[value(code = "102", label = "102 — зміна кількості")]
    Qty,
    #[value(code = "103", label = "103 — повернення товару або авансових платежів")]
    Return,
    #[value(code = "104", label = "104 — зміна номенклатури")]
    Nomenclature,
    #[value(
        code = "201",
        label = "201 — коригування зведеної ПН, складеної за п. 198.5 ПКУ"
    )]
    Consolidated1985,
    /// The annual recalculation of the share (п. 199.4 ПКУ).
    #[value(
        code = "202",
        label = "202 — коригування зведеної ПН, складеної за п. 199.1 ПКУ"
    )]
    Consolidated1991,
    #[value(
        code = "203",
        label = "203 — коригування зведеної ПН, складеної за абз. 11 п. 201.4 ПКУ"
    )]
    Consolidated2014,
    #[value(
        code = "204",
        label = "204 — коригування ПН на безоплатне постачання товарів / послуг"
    )]
    FreeSupply,
    #[value(code = "301", label = "301 — виправлення помилки")]
    Error,
}

/// «Використання придбання» of a tax credit document (`creditUsage`; empty means used only in
/// taxable supplies, with the whole credit).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CreditUsage {
    /// Used only in supplies that are not an object (пп. «а» п. 198.5 ПКУ): the liabilities are
    /// the whole VAT of the invoice.
    #[value(
        code = "NOT_OBJECT",
        label = "Лише в операціях, що не є об'єктом оподаткування (послуги з місцем постачання за межами України) — ПЗ на весь ПДВ (пп. «а» п. 198.5 ПКУ)"
    )]
    NotObject,
    /// Used in taxable supplies and in supplies that are not an object or are exempt (ст. 199
    /// ПКУ): the liabilities are VAT × (100 − share) / 100.
    #[value(
        code = "MIXED",
        label = "Частково в оподатковуваних операціях — ПЗ на неоподатковувану частку (п. 199.1 ПКУ)"
    )]
    Mixed,
    /// Used only in VAT-exempt supplies (пп. «б» п. 198.5 ПКУ): the liabilities are the whole VAT
    /// of the invoice, and the consolidated tax invoice is of type 09 (Порядок № 1307 п. 11). The
    /// purchase goes into columns 6–9 of table 2 of Д4 (розд. V-1 п. 3 Порядку № 21), including an
    /// exempt or zero-rate purchase, which has no liabilities.
    #[value(
        code = "EXEMPT",
        label = "Лише у звільнених операціях — ПЗ на весь ПДВ (пп. «б» п. 198.5 ПКУ)"
    )]
    Exempt,
}
