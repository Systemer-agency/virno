//! The statement forms as types (`FormLine<F>`), with a marker per statement: the balance sheet
//! (forms № 1, 1-м, 1-мс share the codes of their lines, since НП(С)БО 25 takes them from НП(С)БО
//! 1), the income statement (№ 2, 2-м, 2-мс), the cash flow statement by the direct (№ 3) and by
//! the indirect method (№ 3-н), the statement of changes in equity (№ 4) and the notes (№ 5). A
//! line that the code names is a constant of its form, so a line of the balance sheet is never
//! looked up in the income statement: where the code names a line, the compiler tells the forms
//! apart, and a run of a form checks the kind of its edition
//! ([`crate::queries::run::FormRun::line`]). The lines themselves come with the editions (data):
//! [`kernel::Form::LINES`] is `None`, and the editions list them.

use kernel::{Form, FormLine};

use super::edition::FormKind;

/// A statement whose lines have codes, with the edition kinds of its forms.
pub trait StatementForm: Form {
    /// The edition kinds that the lines of the form belong to.
    const KINDS: &'static [FormKind];
}

macro_rules! statement {
    ($(#[$m:meta])* $name:ident, $code:literal, $label:literal, $($kind:ident)|+) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct $name;
        impl Form for $name {
            const CODE: &'static str = $code;
            const LABEL: &'static str = $label;
        }
        impl StatementForm for $name {
            const KINDS: &'static [FormKind] = &[$(FormKind::$kind),+];
        }
    };
}

statement!(
    /// «Баланс (Звіт про фінансовий стан)», forms № 1, 1-м, 1-мс.
    BalanceSheet, "1", "Баланс (Звіт про фінансовий стан)", Balance
);
statement!(
    /// «Звіт про фінансові результати (Звіт про сукупний дохід)», forms № 2, 2-м, 2-мс.
    IncomeStatement, "2", "Звіт про фінансові результати (Звіт про сукупний дохід)", Income
);
statement!(
    /// «Звіт про рух грошових коштів», form № 3 (direct) and № 3-н (indirect): sections II, III
    /// and the totals (3405, 3410, 3415) have the same codes in both.
    CashFlowStatement, "3", "Звіт про рух грошових коштів", CashFlow | CashFlowIndirect
);
statement!(
    /// «Звіт про власний капітал», form № 4 (the rows of its table).
    EquityStatement, "4", "Звіт про власний капітал", Equity
);
statement!(
    /// «Примітки до річної фінансової звітності», form № 5 (the rows of its sections).
    Notes, "5", "Примітки до річної фінансової звітності", Notes
);

/// A line of the balance sheet.
pub type BsLine = FormLine<BalanceSheet>;
/// A line of the income statement.
pub type IsLine = FormLine<IncomeStatement>;
/// A line of the cash flow statement.
pub type CfLine = FormLine<CashFlowStatement>;
/// A row of the statement of changes in equity.
pub type EqLine = FormLine<EquityStatement>;
/// A row of a section of the notes.
pub type NotesLine = FormLine<Notes>;

/// The lines of the balance sheet the code names.
pub mod bs {
    use super::BsLine;
    /// 1001 «первісна вартість» of the intangible assets (1000).
    pub const INTANGIBLE_COST: BsLine = BsLine::of("1001");
    /// 1002 «накопичена амортизація» of the intangible assets.
    pub const INTANGIBLE_WEAR: BsLine = BsLine::of("1002");
    /// 1005 «Незавершені капітальні інвестиції».
    pub const CAPITAL_INVESTMENTS: BsLine = BsLine::of("1005");
    /// 1011 «первісна вартість» of the fixed assets.
    pub const FIXED_COST: BsLine = BsLine::of("1011");
    /// 1012 «знос» of the fixed assets.
    pub const FIXED_WEAR: BsLine = BsLine::of("1012");
    /// 1016 «первісна вартість» of the investment property.
    pub const INVESTMENT_PROPERTY_COST: BsLine = BsLine::of("1016");
    /// 1017 «знос» of the investment property.
    pub const INVESTMENT_PROPERTY_WEAR: BsLine = BsLine::of("1017");
    /// 1100 «Запаси».
    pub const INVENTORIES: BsLine = BsLine::of("1100");
    /// 1110 «Поточні біологічні активи».
    pub const BIOLOGICAL: BsLine = BsLine::of("1110");
    /// 1125 «Дебіторська заборгованість за продукцію, товари, роботи, послуги».
    pub const TRADE_RECEIVABLES: BsLine = BsLine::of("1125");
    /// 1165 «Гроші та їх еквіваленти».
    pub const CASH: BsLine = BsLine::of("1165");
    /// 1300 «Баланс» (the assets).
    pub const ASSETS: BsLine = BsLine::of("1300");
    /// 1420 «Нерозподілений прибуток (непокритий збиток)».
    pub const RETAINED_EARNINGS: BsLine = BsLine::of("1420");
    /// 1900 «Баланс» (the equity and liabilities).
    pub const EQUITY_AND_LIABILITIES: BsLine = BsLine::of("1900");
}

/// The lines of the income statement the code names.
pub mod is {
    use super::IsLine;
    /// 2000 «Чистий дохід від реалізації продукції (товарів, робіт, послуг)».
    pub const REVENUE: IsLine = IsLine::of("2000");
    /// 2120 «Інші операційні доходи».
    pub const OTHER_OPERATING_INCOME: IsLine = IsLine::of("2120");
    /// 2180 «Інші операційні витрати».
    pub const OTHER_OPERATING_EXPENSES: IsLine = IsLine::of("2180");
    /// 2200 «Дохід від участі в капіталі».
    pub const EQUITY_INCOME: IsLine = IsLine::of("2200");
    /// 2220 «Інші фінансові доходи».
    pub const OTHER_FINANCE_INCOME: IsLine = IsLine::of("2220");
    /// 2240 «Інші доходи».
    pub const OTHER_INCOME: IsLine = IsLine::of("2240");
    /// 2250 «Фінансові витрати».
    pub const FINANCE_COSTS: IsLine = IsLine::of("2250");
    /// 2255 «Втрати від участі в капіталі».
    pub const EQUITY_LOSSES: IsLine = IsLine::of("2255");
    /// 2270 «Інші витрати».
    pub const OTHER_EXPENSES: IsLine = IsLine::of("2270");
    /// 2280 «Разом доходи» (forms 2-м, 2-мс: 2000 + 2160).
    pub const TOTAL_INCOME: IsLine = IsLine::of("2280");
    /// 2285 «Разом витрати» (forms 2-м, 2-мс: 2050 + 2165).
    pub const TOTAL_EXPENSES: IsLine = IsLine::of("2285");
    /// 2290 «Фінансовий результат до оподаткування» (a profit; a loss goes to 2295).
    pub const RESULT_BEFORE_TAX: IsLine = IsLine::of("2290");
    /// 2300 «Витрати (дохід) з податку на прибуток».
    pub const PROFIT_TAX: IsLine = IsLine::of("2300");
    /// 2310 of form 2-мс «Витрати (доходи), які зменшують (збільшують) фінансовий результат
    /// після оподаткування» (entered by the accountant).
    pub const MICRO_2310: IsLine = IsLine::of("2310");
    /// 2350 «Чистий фінансовий результат» (a profit; a loss goes to 2355).
    pub const NET_RESULT: IsLine = IsLine::of("2350");
    /// 2460 «Інший сукупний дохід після оподаткування».
    pub const OCI: IsLine = IsLine::of("2460");
    /// 2600 «Середньорічна кількість простих акцій».
    pub const AVERAGE_SHARES: IsLine = IsLine::of("2600");
    /// 2605 «Скоригована середньорічна кількість простих акцій».
    pub const ADJUSTED_SHARES: IsLine = IsLine::of("2605");
    /// 2610 «Чистий прибуток (збиток) на одну просту акцію».
    pub const PER_SHARE: IsLine = IsLine::of("2610");
    /// 2615 «Скоригований чистий прибуток (збиток) на одну просту акцію».
    pub const ADJUSTED_PER_SHARE: IsLine = IsLine::of("2615");
    /// 2650 «Дивіденди на одну просту акцію».
    pub const DIVIDENDS_PER_SHARE: IsLine = IsLine::of("2650");
}

/// The lines of the cash flow statement the code names.
pub mod cf {
    use super::CfLine;
    /// 3195 «Чистий рух коштів від операційної діяльності».
    pub const OPERATING: CfLine = CfLine::of("3195");
    /// 3405 «Залишок коштів на початок року».
    pub const CASH_BEGIN: CfLine = CfLine::of("3405");
    /// 3415 «Залишок коштів на кінець року».
    pub const CASH_END: CfLine = CfLine::of("3415");
    /// 3500 of form 3-н: «Прибуток (збиток) від звичайної діяльності до оподаткування».
    pub const RESULT_BEFORE_TAX: CfLine = CfLine::of("3500");
    /// 3540 of form 3-н: «Фінансові витрати».
    pub const FINANCE_COSTS: CfLine = CfLine::of("3540");
}

/// The rows of the statement of changes in equity the code names.
pub mod eq {
    use super::EqLine;
    /// 4000 «Залишок на початок року».
    pub const BEGIN: EqLine = EqLine::of("4000");
    /// 4100 «Чистий прибуток (збиток) за звітний період».
    pub const NET_RESULT: EqLine = EqLine::of("4100");
    /// 4110 «Інший сукупний дохід за звітний період».
    pub const OCI: EqLine = EqLine::of("4110");
    /// 4300 «Залишок на кінець року».
    pub const END: EqLine = EqLine::of("4300");
}

/// The rows of the sections of the notes the code names.
pub mod notes {
    use super::NotesLine;

    /// A section of the notes (form 5) in the editions: its code is the key of its table in the
    /// edition and in the run, its label the report title.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
    #[code_enum(closed)]
    pub enum Section {
        #[value(code = "I", label = "I. Нематеріальні активи")]
        Intangible,
        #[value(code = "II", label = "II. Основні засоби")]
        FixedAssets,
        #[value(code = "III", label = "III. Капітальні інвестиції")]
        CapitalInvestments,
        #[value(code = "V", label = "V. Доходи і витрати")]
        IncomeAndExpenses,
        #[value(code = "VI", label = "VI. Грошові кошти")]
        Cash,
        #[value(code = "VII", label = "VII. Забезпечення і резерви")]
        Provisions,
        #[value(code = "VIII", label = "VIII. Запаси")]
        Inventories,
        #[value(code = "IX", label = "IX. Дебіторська заборгованість")]
        Receivables,
        #[value(code = "X", label = "X. Нестачі і втрати від псування цінностей")]
        Shortages,
        #[value(code = "XII", label = "XII. Податок на прибуток")]
        ProfitTax,
        #[value(code = "XIII", label = "XIII. Використання амортизаційних відрахувань")]
        DepreciationUse,
    }

    /// 1240 of section XII «Витрати (дохід) з податку на прибуток — усього».
    pub const PROFIT_TAX_TOTAL: NotesLine = NotesLine::of("1240");
}

/// Section IV of the income statement (earnings per share, П(С)БО 24): its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpsLine {
    AverageShares,
    AdjustedShares,
    PerShare,
    AdjustedPerShare,
    DividendsPerShare,
}

impl EpsLine {
    /// Every line in the order of the form.
    pub const ALL: [EpsLine; 5] = [
        EpsLine::AverageShares,
        EpsLine::AdjustedShares,
        EpsLine::PerShare,
        EpsLine::AdjustedPerShare,
        EpsLine::DividendsPerShare,
    ];

    /// The form line.
    pub const fn line(self) -> IsLine {
        match self {
            EpsLine::AverageShares => is::AVERAGE_SHARES,
            EpsLine::AdjustedShares => is::ADJUSTED_SHARES,
            EpsLine::PerShare => is::PER_SHARE,
            EpsLine::AdjustedPerShare => is::ADJUSTED_PER_SHARE,
            EpsLine::DividendsPerShare => is::DIVIDENDS_PER_SHARE,
        }
    }

    /// The line of a code of section IV.
    pub fn of(code: &str) -> Option<EpsLine> {
        Self::ALL.into_iter().find(|l| l.line().as_str() == code)
    }

    /// The decimals of the line: share counts are whole, and amounts per share are hryvnias with
    /// kopecks (П(С)БО 24; the header of form 1).
    pub const fn decimals(self) -> u32 {
        match self {
            EpsLine::AverageShares | EpsLine::AdjustedShares => 0,
            EpsLine::PerShare | EpsLine::AdjustedPerShare | EpsLine::DividendsPerShare => 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_of_section_iv() {
        assert_eq!(EpsLine::of("2600"), Some(EpsLine::AverageShares));
        assert_eq!(EpsLine::of("2650"), Some(EpsLine::DividendsPerShare));
        assert_eq!(EpsLine::of("2350"), None);
        assert_eq!(bs::ASSETS.form_code(), "1");
    }
}
