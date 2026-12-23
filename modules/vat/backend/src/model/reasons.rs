//! «Тип причини» of a tax invoice that is not given to the buyer (п. 8 Порядку заповнення
//! податкової накладної, затвердженого наказом Мінфіну від 31.12.2015 № 1307, у ред. наказу № 400),
//! the conditional ІПН of п. 10–15 of the same Порядок and what the module does for each type: who
//! is printed as the buyer and which line of the VAT return the liabilities go to.
//!
//! The codes follow the `DGPNtypr` enumeration in the DPS `common_types.xsd` (01…17, 20…22). The
//! list in force (п. 8) is 01–15, 21, 22: the single type 15 replaced types 16 and 17 (наказ
//! № 276), and 20 is for adjustments only.

use engine::meta::PartyRole;

use crate::model::codes::Consolidated;

/// «Тип причини» of a tax invoice that is not given to the buyer (`tax_invoice.reasonType`): the
/// types of п. 8 Порядку № 1307 in force. The labels are word for word from п. 8 (ред. від
/// 01.10.2024, z0137-16), except that 01 and 12 omit the references «для податкових накладних,
/// особливості заповнення яких викладені в пункті 13 / 10 цього Порядку». A blank type means a
/// buyer that is a VAT payer.
#[derive(engine::typed::FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ReasonType {
    #[value(
        code = "01",
        label = "01 — Складена на суму збільшення компенсації вартості поставлених товарів/послуг"
    )]
    CompensationIncrease,
    #[value(code = "02", label = "02 — Складена на постачання неплатнику податку")]
    NonPayer,
    #[value(
        code = "03",
        label = "03 — Складена на постачання товарів/послуг у рахунок оплати праці фізичним особам, які перебувають у трудових відносинах із платником податку"
    )]
    PaymentInKind,
    #[value(
        code = "04",
        label = "04 — Складена на постачання у межах балансу для невиробничого використання"
    )]
    NonProductionUse,
    #[value(
        code = "05",
        label = "05 — Складена у зв'язку з ліквідацією основних засобів за самостійним рішенням платника податку"
    )]
    AssetLiquidation,
    #[value(
        code = "06",
        label = "06 — Складена у зв'язку з переведенням виробничих основних засобів до складу невиробничих"
    )]
    AssetTransfer,
    #[value(
        code = "07",
        label = "07 — Складена на операції з вивезення товарів за межі митної території України"
    )]
    Export,
    #[value(
        code = "08",
        label = "08 — Складена на постачання для операцій, які не є об'єктом оподаткування податком на додану вартість"
    )]
    NotObjectSupplies,
    #[value(
        code = "09",
        label = "09 — Складена на постачання для операцій, які звільнені від оподаткування податком на додану вартість"
    )]
    ExemptSupplies,
    #[value(
        code = "10",
        label = "10 — Складена з метою визначення при анулюванні реєстрації платника податку податкових зобов'язань за товарами/послугами, необоротними активами, суми податку за якими були включені до складу податкового кредиту та не були використані в оподатковуваних операціях у межах господарської діяльності"
    )]
    RegistrationAnnulment,
    #[value(code = "11", label = "11 — Складена за щоденними підсумками операцій")]
    DailyTotals,
    #[value(
        code = "12",
        label = "12 — Складена на постачання неплатнику, в якій зазначається назва покупця"
    )]
    NonPayerNamed,
    #[value(
        code = "13",
        label = "13 — Складена у зв'язку з використанням виробничих або невиробничих засобів, інших товарів/послуг не в господарській діяльності"
    )]
    NonBusinessUse,
    #[value(
        code = "14",
        label = "14 — Складена отримувачем (покупцем) послуг від нерезидента"
    )]
    NonresidentServices,
    #[value(
        code = "15",
        label = "15 — Складена на суму перевищення бази оподаткування, визначеної відповідно до статей 188 і 189 Податкового кодексу України, над фактичною ціною постачання"
    )]
    MinBase,
    #[value(
        code = "21",
        label = "21 — Складена на постачання послуг отримувачу (покупцю) нерезиденту, місце постачання яких розташоване на митній території України"
    )]
    NonresidentBuyerServices,
    #[value(
        code = "22",
        label = "22 — Складена на операції з вивезення за межі митної території України у митному режимі експорту окремих видів товарів"
    )]
    ExportSpecial,
}

/// `(code, label)` options of the field `reasonType` ([`ReasonType`]).
pub const REASON_TYPES: &[(&str, &str)] = ReasonType::OPTIONS;

/// Conditional ІПН of a buyer that is not a VAT payer: «Неплатник» (Порядок № 1307, п. 12).
pub const IPN_NON_PAYER: &str = "100000000000";
/// Conditional ІПН of the buyer of type 12: diplomatic missions, international technical
/// assistance, the Global Fund (Порядок № 1307, п. 10).
pub const IPN_DIPLOMATIC: &str = "200000000000";
/// Conditional ІПН of a nonresident buyer of exported goods, type 07 (Порядок № 1307, п. 12).
pub const IPN_EXPORT: &str = "300000000000";
/// Conditional ІПН of the payer itself as the buyer of types 03, 05, 06 (Порядок № 1307, п. 12
/// абз. 6).
pub const IPN_OWN_SUPPLY: &str = "400000000000";
/// Conditional ІПН of a nonresident: the seller of type 14 and the buyer of type 21 (Порядок
/// № 1307, п. 12 абз. 4, 5).
pub const IPN_NONRESIDENT: &str = "500000000000";
/// The conditional ІПН of the payer itself as the buyer of a tax invoice of п. 198.5 / 199.1 ПКУ:
/// types 04, 08, 09 (consolidated, codes 1 and 2), 13 (use not in business activity) and, «у такому
/// самому порядку», a non-consolidated tax invoice of these types and the one for the annulment of
/// the registration, type 10 (Порядок № 1307, п. 11 абз. 12, 13).
pub const IPN_CONSOLIDATED: &str = "600000000000";

/// The conditional ІПН of the Порядок № 1307 with which the tax number of the party is not written
/// («рядок "Податковий номер платника податку або серія (за наявності) та номер паспорта" не
/// заповнюється»): the non-payer (п. 12 абз. 1, п. 13, 14), the export (п. 12 абз. 2, 3), the payer
/// itself of types 03, 05, 06 (п. 12, останній абзац), the nonresident seller of type 14 and buyer
/// of type 21 (п. 12), the payer itself of the tax invoices of п. 198.5 / 199.1 ПКУ and of type 10
/// (п. 11). The buyer of type 12 (200000000000) is not among them: п. 10 keeps its tax number,
/// since the row «заповнюється … у разі складання податкової накладної відповідно до пункту 10»
/// (п. 4).
pub const IPNS_WITHOUT_TAX_NUMBER: [&str; 5] = [
    IPN_NON_PAYER,
    IPN_EXPORT,
    IPN_OWN_SUPPLY,
    IPN_NONRESIDENT,
    IPN_CONSOLIDATED,
];

/// Whether a party written with `ipn` has no tax number in the tax invoice
/// ([`IPNS_WITHOUT_TAX_NUMBER`]).
pub fn without_tax_number(ipn: &str) -> bool {
    IPNS_WITHOUT_TAX_NUMBER.contains(&ipn)
}

/// Supply to a non-payer (п. 201.1, п. 16 Порядку № 1307).
pub const NON_PAYER: &str = ReasonType::NonPayer.code();
/// Exported goods (п. 187.1, пп. 195.1.1 ПКУ).
pub const EXPORT: &str = ReasonType::Export.code();
/// Supplies for operations that are not an object of VAT (п. 198.5 «а», ст. 199 ПКУ).
pub const NOT_OBJECT_SUPPLIES: &str = ReasonType::NotObjectSupplies.code();
/// Daily totals of retail sales (п. 201.4 ПКУ).
pub const DAILY_TOTALS: &str = ReasonType::DailyTotals.code();
/// Use not in business activity, conditional supply (п. 198.5 ПКУ).
pub const NON_BUSINESS_USE: &str = ReasonType::NonBusinessUse.code();
/// Services of a nonresident received by the payer (п. 208.2 ПКУ).
pub const NONRESIDENT_SERVICES: &str = ReasonType::NonresidentServices.code();
/// Excess of the purchase price over the price of supply (п. 188.1 ПКУ).
pub const MIN_BASE: &str = ReasonType::MinBase.code();

impl ReasonType {
    /// The payer itself is the recipient of the tax invoice: the liabilities arise from a payment
    /// in kind to employees (03), its own use of goods (п. 189.1, п. 198.5 ПКУ), the liquidation or
    /// transfer of fixed assets (п. 189.9), the annulment of the registration or the minimum base
    /// of п. 188.1. The buyer fields of the form carry the payer's own name and either its ІПН or
    /// the conditional ІПН of [`ReasonType::conditional_own_ipn`] (Порядок № 1307, п. 11, 12, 15),
    /// so no counterparty is needed.
    pub const fn own_recipient(self) -> bool {
        match self {
            ReasonType::PaymentInKind
            | ReasonType::NonProductionUse
            | ReasonType::AssetLiquidation
            | ReasonType::AssetTransfer
            | ReasonType::NotObjectSupplies
            | ReasonType::ExemptSupplies
            | ReasonType::RegistrationAnnulment
            | ReasonType::NonBusinessUse
            | ReasonType::MinBase => true,
            ReasonType::CompensationIncrease
            | ReasonType::NonPayer
            | ReasonType::Export
            | ReasonType::DailyTotals
            | ReasonType::NonPayerNamed
            | ReasonType::NonresidentServices
            | ReasonType::NonresidentBuyerServices
            | ReasonType::ExportSpecial => false,
        }
    }

    /// The ІПН written in the buyer fields of a tax invoice whose recipient is the payer itself
    /// ([`ReasonType::own_recipient`]): 600000000000 for the tax invoices of п. 198.5 / 199.1 ПКУ
    /// (types 04, 08, 09, 13, consolidated or not: п. 11 абз. 12, 13 Порядку № 1307, «У такому
    /// самому порядку складається податкова накладна …») and for the one for the annulment of the
    /// registration (type 10, п. 184.7 ПКУ; the same п. 11 абз. 13: «визначення при анулюванні
    /// реєстрації платника податку податкових зобов'язань»; ЗІР 101.15 № 35997); 400000000000 for
    /// types 03, 05, 06 (п. 12 абз. 6). `None` means the payer's own ІПН: type 15 (п. 15).
    pub const fn conditional_own_ipn(self) -> Option<&'static str> {
        match self {
            ReasonType::NonProductionUse
            | ReasonType::NotObjectSupplies
            | ReasonType::ExemptSupplies
            | ReasonType::RegistrationAnnulment
            | ReasonType::NonBusinessUse => Some(IPN_CONSOLIDATED),
            ReasonType::PaymentInKind
            | ReasonType::AssetLiquidation
            | ReasonType::AssetTransfer => Some(IPN_OWN_SUPPLY),
            ReasonType::CompensationIncrease
            | ReasonType::NonPayer
            | ReasonType::Export
            | ReasonType::DailyTotals
            | ReasonType::NonPayerNamed
            | ReasonType::NonresidentServices
            | ReasonType::MinBase
            | ReasonType::NonresidentBuyerServices
            | ReasonType::ExportSpecial => None,
        }
    }

    /// Liabilities of п. 198.5 and п. 199.1 ПКУ: lines 4.1–4.3 of the VAT return (наказ № 21 у ред.
    /// наказу № 400, Порядок заповнення, розд. V п. 3 пп. 5) instead of 1.1–1.3. Type 10 (the
    /// annulment of the registration, п. 184.7 ПКУ) belongs here too: the Порядок does not name it,
    /// and the ДПС puts its liabilities in lines 4.1–4.3 (ЗІР 101.24 № 42090). Type 05 (the
    /// liquidation of fixed assets by the payer's own decision) does not: by п. 189.9 ПКУ it
    /// «розглядається як постачання», so it goes to lines 1.1–1.3 (розд. V п. 3 пп. 2; ЗІР 101.24
    /// № 41920).
    pub const fn non_business(self) -> bool {
        match self {
            ReasonType::NonProductionUse
            | ReasonType::AssetTransfer
            | ReasonType::NotObjectSupplies
            | ReasonType::ExemptSupplies
            | ReasonType::RegistrationAnnulment
            | ReasonType::NonBusinessUse => true,
            ReasonType::CompensationIncrease
            | ReasonType::NonPayer
            | ReasonType::PaymentInKind
            | ReasonType::AssetLiquidation
            | ReasonType::Export
            | ReasonType::DailyTotals
            | ReasonType::NonPayerNamed
            | ReasonType::NonresidentServices
            | ReasonType::MinBase
            | ReasonType::NonresidentBuyerServices
            | ReasonType::ExportSpecial => false,
        }
    }
}

/// The role of the recipient of a tax invoice (`tax_invoice.counterparty`, the deal party) by its
/// reason type (`engine::meta::PartyMeta::by_value`): the buyer, whether a VAT payer (a blank type)
/// or not (п. 8 Порядку № 1307); the nonresident supplier of the services for a tax invoice of type
/// 14 drawn up by their recipient (п. 208.2 ПКУ; Порядок № 1307, п. 12 абз. 4); none for a tax
/// invoice whose recipient is the payer itself ([`ReasonType::own_recipient`]: the counterparty
/// stays blank).
pub fn recipient_role(t: Option<ReasonType>) -> Option<PartyRole> {
    match t {
        None
        | Some(
            ReasonType::CompensationIncrease
            | ReasonType::NonPayer
            | ReasonType::Export
            | ReasonType::DailyTotals
            | ReasonType::NonPayerNamed
            | ReasonType::NonresidentBuyerServices
            | ReasonType::ExportSpecial,
        ) => Some(PartyRole::BUYER),
        Some(ReasonType::NonresidentServices) => Some(PartyRole::SUPPLIER),
        Some(
            ReasonType::PaymentInKind
            | ReasonType::NonProductionUse
            | ReasonType::AssetLiquidation
            | ReasonType::AssetTransfer
            | ReasonType::NotObjectSupplies
            | ReasonType::ExemptSupplies
            | ReasonType::RegistrationAnnulment
            | ReasonType::NonBusinessUse
            | ReasonType::MinBase,
        ) => None,
    }
}

/// Whether a code is one of [`REASON_TYPES`].
pub fn is_known(code: &str) -> bool {
    ReasonType::parse(code).is_some()
}

/// [`ReasonType::own_recipient`] for a stored code (false for an unknown or blank code).
pub fn own_recipient(code: &str) -> bool {
    ReasonType::parse(code).is_some_and(ReasonType::own_recipient)
}

/// [`ReasonType::conditional_own_ipn`] of a stored code.
pub fn conditional_own_ipn(code: &str) -> Option<&'static str> {
    ReasonType::parse(code).and_then(ReasonType::conditional_own_ipn)
}

/// A consolidated tax invoice of п. 11 Порядку № 1307 (`consolidated` code 1 for п. 198.5, 2 for
/// п. 199.1 ПКУ) other than type 13: its rows are not a description of goods. By Порядок № 1307
/// п. 16 (ред. від 01.10.2024, z0137-16), графа 2 holds «дати складання та порядкові номери
/// податкових накладних, складених на такого платника податку при постачанні йому товарів/послуг»
/// (пп. 1), графа 4 holds «грн» (пп. 3), and «графи 3.1, 3.2.1, 3.2.2, 3.3, 5-9, не заповнюються,
/// крім податкових накладних, складених у зв'язку з використанням … не в господарській діяльності,
/// у яких … зазначено тип причини 13». Codes 3 and 4 are the consolidated invoices of п. 15 and
/// п. 19, which have their own rules.
pub fn by_invoices(consolidated: Option<Consolidated>, reason: Option<ReasonType>) -> bool {
    consolidated.is_some_and(Consolidated::by_invoices)
        && reason != Some(ReasonType::NonBusinessUse)
}

/// [`by_invoices`] of the stored codes.
pub fn consolidated_by_invoices(consolidated: &str, reason: &str) -> bool {
    by_invoices(
        Consolidated::parse(consolidated.trim()),
        ReasonType::parse(reason),
    )
}

/// The unit of графа 4 of a consolidated tax invoice of [`consolidated_by_invoices`] (Порядок
/// № 1307 п. 16 пп. 3).
pub const CONSOLIDATED_UNIT: &str = "грн";

/// [`ReasonType::non_business`] of a stored code.
pub fn non_business(code: &str) -> bool {
    ReasonType::parse(code).is_some_and(ReasonType::non_business)
}

/// Label of a code.
pub fn label(code: &str) -> &'static str {
    // saturate: a code that is not a type of reason has no label
    ReasonType::parse(code).map_or("", ReasonType::label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_two_digits_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for (code, label) in REASON_TYPES {
            assert_eq!(code.len(), 2, "{code}");
            assert!(label.starts_with(code), "{label}");
            assert!(seen.insert(*code), "{code}");
        }
        // п. 8 Порядку № 1307: 01 and 04 are in force, 16 and 17 were replaced by 15
        assert!(is_known("14") && is_known("01") && is_known("04"));
        assert!(!is_known("16") && !is_known("17") && !is_known("20"));
    }

    #[test]
    fn the_recipient_is_the_buyer_but_of_type_14_the_nonresident_supplier() {
        assert_eq!(recipient_role(None), Some(PartyRole::BUYER));
        assert_eq!(
            recipient_role(Some(ReasonType::NonPayer)),
            Some(PartyRole::BUYER)
        );
        assert_eq!(
            recipient_role(Some(ReasonType::NonresidentServices)),
            Some(PartyRole::SUPPLIER)
        );
        for t in ReasonType::ALL {
            assert_eq!(
                recipient_role(Some(*t)).is_none(),
                t.own_recipient(),
                "{t:?}"
            );
        }
    }

    #[test]
    fn behaviour_of_types() {
        assert!(own_recipient("13") && own_recipient("15") && !own_recipient("02"));
        assert!(non_business("13") && !non_business("15") && !non_business("14"));
        // The liquidation of fixed assets (п. 189.9 ПКУ) is a supply and goes to lines 1.x.
        assert!(!non_business("05") && non_business("06") && non_business("10"));
        assert!(own_recipient("03") && own_recipient("04") && !own_recipient("16"));
        assert_eq!(conditional_own_ipn("13"), Some("600000000000"));
        assert_eq!(conditional_own_ipn("08"), Some("600000000000"));
        assert_eq!(conditional_own_ipn("05"), Some("400000000000"));
        assert_eq!(conditional_own_ipn("15"), None);
        // This is the case of п. 11 абз. 13 Порядку № 1307, the annulment of the registration.
        assert_eq!(conditional_own_ipn("10"), Some("600000000000"));
        // The labels are word for word from п. 8 Порядку № 1307.
        assert_eq!(
            label("04"),
            "04 — Складена на постачання у межах балансу для невиробничого використання"
        );
        assert!(label("01").ends_with("вартості поставлених товарів/послуг"));
        assert!(label("12").ends_with("в якій зазначається назва покупця"));
        assert_eq!(
            label("11"),
            "11 — Складена за щоденними підсумками операцій"
        );
        assert_eq!(label("99"), "");
    }
}
