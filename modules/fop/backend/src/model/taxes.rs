//! The payer's taxes as items of the core catalog `tax`, and the expense items of their accruals on
//! 949 (a FOP's technical ledger). `setup::seed` creates them; the closing steps, the tax calendar
//! and «Стан розрахунків з бюджетом» read them by code.

use engine::core_catalogs::Predefined;
use engine::kinds::{ExpenseItem, Tax};
use engine::prelude::*;
use engine::typed::Kind;

/// The payer's taxes. The budget classification codes are from наказ Мінфіну від 14.01.2011 № 11,
/// Класифікація доходів бюджету (ред. від 27.10.2026, checked, LAW): 18050400 «Єдиний податок з
/// фізичних осіб», 18050300 «Єдиний податок з юридичних осіб», 11011700 «Військовий збір, що
/// підлягає сплаті фізичними особами - підприємцями, які перебувають на спрощеній системі
/// оподаткування», 11011800 «… юридичними особами, які перебувають на спрощеній системі
/// оподаткування (III група)», 11011000 «Військовий збір (крім … фізичних осіб - підприємців та
/// юридичних осіб, які перебувають на спрощеній системі оподаткування)», 11010500 is ПДФО from the
/// annual declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FopTax {
    SingleTaxFop,
    SingleTaxLegal,
    /// The military levy of a ФОП who pays the single tax (п. 16¹ підрозд. 10 розд. XX ПКУ).
    MilitaryLevyFop,
    /// The military levy of a legal entity that pays the single tax in group 3 (п. 16¹ підрозд. 10
    /// розд. XX ПКУ).
    MilitaryLevyLegal,
    EsvSelf,
    PdfoFop,
    /// The military levy of a ФОП on the general system (5 % of net income, пп. 1.2 п. 16¹ підрозд.
    /// 10 розд. XX ПКУ): code 11011000, for a payer not on the simplified system. The Treasury's
    /// analytical code 11011001, which ДПС names (ЗІР № 42215), falls within 11011000 (the
    /// Treasury's reference book has not been read; unverified).
    MilitaryLevyFopGeneral,
}

impl FopTax {
    /// All the payer's taxes: its own taxes, never «expenses».
    pub const ALL: [FopTax; 7] = [
        FopTax::SingleTaxFop,
        FopTax::SingleTaxLegal,
        FopTax::MilitaryLevyFop,
        FopTax::MilitaryLevyLegal,
        FopTax::EsvSelf,
        FopTax::PdfoFop,
        FopTax::MilitaryLevyFopGeneral,
    ];

    /// The predefined item of the catalog `tax` the module seeds.
    pub const fn predefined(self) -> Predefined<Tax> {
        Predefined::new(match self {
            FopTax::SingleTaxFop => "single_tax_fop",
            FopTax::SingleTaxLegal => "single_tax_legal",
            FopTax::MilitaryLevyFop => "military_levy_fop",
            FopTax::MilitaryLevyLegal => "military_levy_legal",
            FopTax::EsvSelf => "esv_self",
            FopTax::PdfoFop => "pdfo_fop",
            FopTax::MilitaryLevyFopGeneral => "military_levy_fop_general",
        })
    }

    /// The item code.
    pub const fn code(self) -> &'static str {
        self.predefined().code()
    }

    /// The tax for a catalog code, or `None` if the code is not a tax of the payer.
    pub fn of_code(code: &str) -> Option<FopTax> {
        Self::ALL.into_iter().find(|t| t.code() == code)
    }

    /// The name of the seeded item. The four military levy items (including the core one,
    /// «Військовий збір з доходів фізичних осіб», which is the tax agent's) are named by their
    /// payer, as the budget classification codes name them (наказ Мінфіну № 11: 11011700 «…
    /// фізичними особами - підприємцями, які перебувають на спрощеній системі оподаткування»,
    /// 11011800 «… юридичними особами … (III група)», 11011000 for payers not on the simplified
    /// system). So the name alone tells which of them a FOP's payment is.
    pub const fn name(self) -> &'static str {
        match self {
            FopTax::SingleTaxFop => "Єдиний податок з фізичних осіб",
            FopTax::SingleTaxLegal => "Єдиний податок з юридичних осіб",
            FopTax::MilitaryLevyFop => "Військовий збір ФОП — платника єдиного податку",
            FopTax::MilitaryLevyLegal => {
                "Військовий збір юридичної особи — платника єдиного податку групи 3"
            }
            FopTax::EsvSelf => "ЄСВ за себе (ФОП)",
            FopTax::PdfoFop => "ПДФО ФОП (загальна система)",
            FopTax::MilitaryLevyFopGeneral => "Військовий збір ФОП на загальній системі",
        }
    }

    /// The kind of the payment, which is the sub-account of Інструкція № 291 that its card points
    /// to or below (рах. 64: the single tax and ПДФО are taxes, 641; the three military levies are
    /// levies, 642; рах. 65: ЄСВ за себе, 651). It gives the seeded account and the rule of the
    /// card ([`crate::extensions::tax_card::FopTaxCard`]).
    pub const fn root(self) -> engine::core_catalogs::TaxRoot {
        use engine::core_catalogs::TaxRoot;
        match self {
            FopTax::SingleTaxFop | FopTax::SingleTaxLegal | FopTax::PdfoFop => TaxRoot::Taxes,
            FopTax::MilitaryLevyFop
            | FopTax::MilitaryLevyLegal
            | FopTax::MilitaryLevyFopGeneral => TaxRoot::Levies,
            FopTax::EsvSelf => TaxRoot::SocialSecurity,
        }
    }

    /// The budget classification code of the seeded item.
    pub const fn budget_code(self) -> &'static str {
        match self {
            FopTax::SingleTaxFop => "18050400",
            FopTax::SingleTaxLegal => "18050300",
            FopTax::MilitaryLevyFop => "11011700",
            FopTax::MilitaryLevyLegal => "11011800",
            FopTax::EsvSelf => "71040000",
            FopTax::PdfoFop => "11010500",
            FopTax::MilitaryLevyFopGeneral => "11011000",
        }
    }

    /// The item (`NotFound` when it was not seeded).
    pub fn item(self, ctx: &dyn PostingReads) -> Result<CatalogItem> {
        ctx.require_catalog_by_code(Tax::CODE, self.code())
    }

    /// The item, when it exists.
    pub fn find(self, ctx: &dyn engine::BoundedReads) -> Result<Option<CatalogItem>> {
        ctx.catalog_by_code(Tax::CODE, self.code())
    }
}

/// Expense items of the accruals (technical ledger, account 949).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FopExpense {
    SingleTax,
    FopMilitaryLevy,
    LegalMilitaryLevy,
    EsvSelf,
    PdfoFop,
}

impl FopExpense {
    pub const ALL: [FopExpense; 5] = [
        FopExpense::SingleTax,
        FopExpense::FopMilitaryLevy,
        FopExpense::LegalMilitaryLevy,
        FopExpense::EsvSelf,
        FopExpense::PdfoFop,
    ];

    /// The predefined item of the catalog `expense_item` the module seeds.
    pub const fn predefined(self) -> Predefined<ExpenseItem> {
        Predefined::new(match self {
            FopExpense::SingleTax => "single_tax",
            FopExpense::FopMilitaryLevy => "fop_military_levy",
            FopExpense::LegalMilitaryLevy => "legal_military_levy",
            FopExpense::EsvSelf => "esv_self",
            FopExpense::PdfoFop => "pdfo_fop",
        })
    }

    pub const fn code(self) -> &'static str {
        self.predefined().code()
    }

    /// The name of the seeded item.
    pub const fn name(self) -> &'static str {
        match self {
            FopExpense::SingleTax => "Єдиний податок",
            FopExpense::FopMilitaryLevy => "Військовий збір ФОП",
            FopExpense::LegalMilitaryLevy => "Військовий збір (юридична особа на ЄП групи 3)",
            FopExpense::EsvSelf => "ЄСВ за себе",
            FopExpense::PdfoFop => "ПДФО ФОП на загальній системі",
        }
    }

    /// The item (`NotFound` when it was not seeded).
    pub fn item(self, ctx: &dyn PostingReads) -> Result<CatalogItem> {
        ctx.require_catalog_by_code(ExpenseItem::CODE, self.code())
    }
}
