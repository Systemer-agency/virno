//! Ознака доходу (the 4ДФ income code; Довідник ознак доходів фізичних осіб, додаток до Порядку
//! заповнення податкового розрахунку, наказ Мінфіну від 13.01.2015 № 4 у ред. № 243): a value, not
//! a string. The maps of tax parts and of 4ДФ rows are keyed by it. [`IncomeFeature::parse`] is the
//! only way to get one from the text of a card or of another module's port.
//!
//! The features the program accrues itself are named constants with their properties: whether the
//! income is wages (the social tax benefit reduces only wages, ПКУ п. 169.1) and the budget
//! classification code of its PDFO (ККДБ). Any other code from the directory is accepted by its
//! digits (a user-defined kind) and taxed according to the flags of its kind.

use std::fmt;

/// A code in the income feature directory: three digits (101…199, 5xx).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct IncomeFeature(u16);

/// The code of the budget classification of the PDFO withheld from wages (ККДБ 11010100
/// «Податок на доходи фізичних осіб, що сплачується податковими агентами, із доходів платника
/// податку у вигляді заробітної плати»).
pub const KKDB_WAGES: &str = "11010100";
/// ККДБ 11010400 «Податок на доходи фізичних осіб, що сплачується податковими агентами, із доходів
/// платника податку інших ніж заробітна плата», used for every income that is not wages (dividends,
/// civil-law fees, royalties, rent, the per diem above the norm …; unverified against the budget
/// revenue classification, наказ МФУ від 14.01.2011 № 11).
pub const KKDB_OTHER: &str = "11010400";

impl IncomeFeature {
    /// 101 — заробітна плата (ст. 2 Закону «Про оплату праці»), also the employer's sick pay.
    pub const WAGES: Self = Self(101);
    /// 102 — дохід за цивільно-правовим договором (and the gig fee of Дія Сіті).
    pub const CIVIL_FEE: Self = Self(102);
    /// 105 — дохід від продажу рухомого майна (a purchase from an individual).
    pub const MOVABLE_SALE: Self = Self(105);
    /// 109 — дивіденди.
    pub const DIVIDENDS: Self = Self(109);
    /// 118 — кошти, надміру витрачені на відрядження або під звіт та не повернуті (пп. 164.2.11).
    pub const PER_DIEM_EXCESS: Self = Self(118);
    /// 126 — додаткове благо (пп. 164.2.17).
    pub const BENEFIT: Self = Self(126);
    /// 127 — матеріальна допомога (its taxable part above the annual limit).
    pub const MATERIAL_AID: Self = Self(127);
    /// 128 — допомога по вагітності та пологах (not taxed, shown in 4ДФ).
    pub const MATERNITY: Self = Self(128);
    /// 157 — дохід, отриманий фізичною особою — підприємцем.
    pub const SELF_EMPLOYED: Self = Self(157);
    /// 169 — нецільова матеріальна допомога в межах неоподатковуваного ліміту (пп. 170.7.3).
    pub const EXEMPT_AID: Self = Self(169);

    /// Parses a code into its feature: three digits, the first of them 1 or 5 (the directory has
    /// codes 101…199 and 501…5xx). `None` if it is not a directory code.
    pub fn parse(code: &str) -> Option<Self> {
        let code = code.trim();
        if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n: u16 = code.parse().ok()?;
        matches!(n / 100, 1 | 5).then_some(Self(n))
    }

    /// The code as 4ДФ writes it (`T1RXXXXG05`).
    pub fn code(self) -> String {
        self.0.to_string()
    }

    /// Wages (ознака 101): the income the social tax benefit reduces (ПКУ п. 169.1, абз. 3
    /// пп. 169.4.1) and the PDFO of which is paid to ККДБ 11010100.
    pub fn is_wages(self) -> bool {
        self == Self::WAGES
    }

    /// The ККДБ of this income's PDFO: 11010100 for wages, 11010400 for any other income.
    pub fn kkdb(self) -> &'static str {
        if self.is_wages() {
            KKDB_WAGES
        } else {
            KKDB_OTHER
        }
    }
}

impl fmt::Display for IncomeFeature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The feature compares with the text of a code (`"101"`): the XML and the rows of reports keep
/// the code as text.
impl PartialEq<&str> for IncomeFeature {
    fn eq(&self, other: &&str) -> bool {
        Self::parse(other) == Some(*self)
    }
}

/// The dimension «Ознака доходу» of the register `payroll.taxes`: the code as text.
impl engine::typed::DimValue for IncomeFeature {
    fn dim_def(name: &str, label: &str) -> engine::registers::DimDef {
        engine::registers::DimDef::new(name, label, None)
    }
    fn dim_text(&self) -> String {
        self.code()
    }
    fn from_dim(key: &str, text: Option<&str>) -> engine::prelude::Result<Option<Self>> {
        match text.map(str::trim).filter(|t| !t.is_empty()) {
            None => Ok(None),
            Some(t) => Self::parse(t).map(Some).ok_or_else(|| {
                engine::prelude::Error::field(key, format!("«{t}» — не ознака доходу"))
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_feature_is_three_digits_of_the_directory() {
        assert_eq!(IncomeFeature::parse("101"), Some(IncomeFeature::WAGES));
        assert_eq!(
            IncomeFeature::parse(" 118 "),
            Some(IncomeFeature::PER_DIEM_EXCESS)
        );
        assert_eq!(
            IncomeFeature::parse("512").map(|f| f.code()),
            Some("512".into())
        );
        for bad in ["", "1", "1010", "abc", "201", "099"] {
            assert_eq!(IncomeFeature::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_wages_go_to_the_wage_kkdb() {
        assert_eq!(IncomeFeature::WAGES.kkdb(), "11010100");
        for f in [
            IncomeFeature::DIVIDENDS,
            IncomeFeature::CIVIL_FEE,
            IncomeFeature::PER_DIEM_EXCESS,
            IncomeFeature::BENEFIT,
        ] {
            assert_eq!(f.kkdb(), "11010400", "{f}");
        }
    }
}
