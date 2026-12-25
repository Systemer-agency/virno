//! The element of an operating expense (НП(С)БО 16 «Витрати» пп. 21–26; Інструкція № 291, клас 8;
//! форма № 2 розділ III «Елементи операційних витрат», НП(С)БО 1 додаток 1) and the sub-account of
//! class 8 it is written on.
//!
//! The element follows from the resource the expense consumes, that is, the credit account: stocks
//! (20, 22, 28) give матеріальні затрати (80); payroll and the provisions for employee benefits
//! (66, 471, 477) give витрати на оплату праці (81); social insurance (65) gives відрахування на
//! соціальні заходи (82); depreciation (13) gives амортизація (83); anything else (settlements with
//! suppliers and others) gives інші операційні витрати (84), unless the expense item names a
//! material element (`expense_item.costElement` under 80: energy, services of a production nature;
//! **(unverified)** НП(С)БО 16 п. 22). The cost of stocks sold (943) is not an element
//! ([`BYPASS_ACCOUNTS`]). The expense item chooses the sub-account within the element (812 «Премії
//! та заохочення», 814 «Оплата відпусток»).
//!
//! The same function gives the elements of section III under the class-9 scheme (by the
//! corresponding account, `mod-statements`) and the class 8 account of the write path, so both
//! schemes give the same figures.

/// Cost accounts whose debit turnovers are operating expenses by function: production (23),
/// defects (24), overhead (91), administrative (92), selling (93), other operating (94)
/// (Інструкція № 291).
pub const FUNCTION_ACCOUNTS: &[&str] = &[
    crate::acc::PRODUCTION.code(),
    crate::acc::PRODUCTION_DEFECTS.code(),
    crate::acc::OVERHEADS.code(),
    crate::acc::ADMINISTRATIVE_EXPENSES.code(),
    crate::acc::SELLING_EXPENSES.code(),
    crate::acc::OTHER_OPERATING_EXPENSES.code(),
];

/// The function accounts whose expenses are not expenses by elements, so they are posted straight
/// to class 9, bypassing class 8: 943 «Собівартість реалізованих виробничих запасів», because
/// «Собівартість реалізованих товарів, запасів у цьому розділі не наводиться» (МР № 433 п. 3.37;
/// section III of form № 2). 942 «Витрати на купівлю-продаж іноземної валюти» (the 23.12.2025
/// redaction) is a loss, an other operating expense that goes through 84; 940 goes through 84 too
/// **(unverified)**. The cost of sales (90) and the financial and other expenses (95–97) are not
/// function accounts at all (on the credit side, 80–84 correspond only with 23 and 91–94). The same
/// list is the default of `statements.elementsExclude`. It is data: if the decision changes, only
/// this list changes.
pub const BYPASS_ACCOUNTS: &[&str] = &[crate::acc::COST_OF_MATERIALS_SOLD.code()];

/// Corresponding accounts of internal transfers, which are not separate expenses: transfers between
/// the cost accounts (91 → 23, 24 → 23, semi-finished products 25 and finished goods 26 used in
/// production), the closing to 79, class 8 itself, the cost of sales (90) and the opening balances
/// (00).
pub const INTERNAL: &[&str] = &[
    "00", "23", "24", "25", "26", "79", "8", "90", "91", "92", "93", "94",
];

/// The element of an operating expense (the lines 2500–2520 of form № 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CostElement {
    Materials,
    Labor,
    Social,
    Depreciation,
    Other,
}

impl CostElement {
    /// The account of the element in class 8.
    pub fn group(self) -> &'static str {
        match self {
            CostElement::Materials => "80",
            CostElement::Labor => "81",
            CostElement::Social => "82",
            CostElement::Depreciation => "83",
            CostElement::Other => "84",
        }
    }
}

/// A class 8 leaf sub-account identified by the nature of an amount, which the credited resource
/// alone does not determine: the sub-accounts of 81 «Витрати на оплату праці» and 82 «Відрахування
/// на соціальні заходи» (Інструкція № 291, клас 8, рахунки 81, 82; the names are in
/// `engine/crates/engine/data/chart-291.yaml`). The credit tells only the resource: Кт 661 is
/// wages, but which wages (a salary (811), a bonus (812), a compensation (813) or a vacation (814))
/// depends on the nature of the accrual (НП(С)БО 16 п. 23: the labour costs are «заробітна плата за
/// окладами і тарифами, премії та заохочення, … компенсаційні виплати, оплата відпусток та іншого
/// невідпрацьованого часу, інші витрати на оплату праці»). Кт 471 is a provision, and its ESV part
/// is a social charge (82), not a labour cost (НП(С)БО 16 п. 24). The writer that knows the nature
/// names it on the entry ([`GlEntry::element`](crate::gl::GlEntry::element)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class8Element {
    /// 811 «Виплати за окладами й тарифами».
    Salaries,
    /// 812 «Премії та заохочення».
    Bonuses,
    /// 813 «Компенсаційні виплати».
    Compensations,
    /// 814 «Оплата відпусток».
    Vacations,
    /// 815 «Оплата іншого невідпрацьованого часу».
    OtherUnworkedTime,
    /// 816 «Інші витрати на оплату праці».
    OtherLabor,
    /// 821 «Відрахування на загальнообов'язкове державне соціальне страхування».
    SocialInsurance,
    /// 824 «Відрахування на індивідуальне страхування».
    IndividualInsurance,
    /// 84 «Інші операційні витрати» (without sub-accounts): the services the enterprise buys, past
    /// a credit of the settlements with the persons (a civil contract the accounting policy takes
    /// for a purchase of services — НП(С)БО 16 п. 26).
    OtherOperating,
}

impl Class8Element {
    /// Every sub-account, in the order of the chart.
    pub const ALL: [Class8Element; 9] = [
        Class8Element::Salaries,
        Class8Element::Bonuses,
        Class8Element::Compensations,
        Class8Element::Vacations,
        Class8Element::OtherUnworkedTime,
        Class8Element::OtherLabor,
        Class8Element::SocialInsurance,
        Class8Element::IndividualInsurance,
        Class8Element::OtherOperating,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            Class8Element::Salaries => "811",
            Class8Element::Bonuses => "812",
            Class8Element::Compensations => "813",
            Class8Element::Vacations => "814",
            Class8Element::OtherUnworkedTime => "815",
            Class8Element::OtherLabor => "816",
            Class8Element::SocialInsurance => "821",
            Class8Element::IndividualInsurance => "824",
            Class8Element::OtherOperating => "84",
        }
    }

    /// The element of the sub-account (81 — labour, 82 — social charges, 84 — other).
    pub const fn element(self) -> CostElement {
        match self {
            Class8Element::SocialInsurance | Class8Element::IndividualInsurance => {
                CostElement::Social
            }
            Class8Element::Salaries
            | Class8Element::Bonuses
            | Class8Element::Compensations
            | Class8Element::Vacations
            | Class8Element::OtherUnworkedTime
            | Class8Element::OtherLabor => CostElement::Labor,
            Class8Element::OtherOperating => CostElement::Other,
        }
    }

    /// Finds the sub-account by its code (`"812"`).
    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.code() == code)
    }
}

/// The nature hint on an entry: an inherent part of [`crate::gl::GlEntry`] that only the accounting
/// core reads (the platform stores the code; [`crate::gl::GlEntry`] knows nothing about class 8).
impl crate::gl::GlEntry {
    /// Sets the class 8 sub-account that matches the nature of the amount ([`Class8Element`]):
    /// under the scheme «класи 8 і 9» the core writes the expense to it, taking precedence over the
    /// resource of the credit and the `costElement` of the expense item ([`class8_account_with`]).
    /// Without the scheme, or on an entry that is not an expense by element (Дт 471, 378), the hint
    /// changes nothing.
    pub fn element(mut self, element: Class8Element) -> Self {
        self.element_hint = Some(element.code());
        self
    }

    /// The class 8 sub-account the entry names ([`crate::gl::GlEntry::element`]).
    pub fn element_hint(&self) -> Option<Class8Element> {
        self.element_hint.and_then(Class8Element::parse)
    }
}

fn starts_any(code: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| code.starts_with(p))
}

/// The element of a debit turnover of a function account by the corresponding credit account
/// and the element named by the expense item (`costElement`, a class 8 account), if any.
pub fn cost_element(debit: &str, credit: &str, item_element: Option<&str>) -> CostElement {
    use crate::acc;
    let under = |code: &str, account: crate::acc::AnyAccount| code.starts_with(account.code());
    if under(debit, acc::COST_OF_MATERIALS_SOLD.any()) {
        return CostElement::Other;
    }
    if under(credit, acc::VACATION_PROVISION.any()) || under(credit, acc::BONUS_PROVISION.any()) {
        // A provision for employee benefits is labour, but its ESV part is a social charge (НП(С)БО
        // 16 п. 24; ф. № 2 ряд. 2510). The ESV expense item (its `costElement` is under 82)
        // identifies it, so the element is the same under both schemes.
        if item_element.is_some_and(|e| under(e, acc::SOCIAL_CONTRIBUTIONS.any())) {
            return CostElement::Social;
        }
        return CostElement::Labor;
    }
    // The resource follows from the corresponding credit account (Інструкція № 291): stock means
    // materials, pay means labour, insurance means social charges, and wear means depreciation.
    let by_resource: [(crate::acc::AnyAccount, CostElement); 6] = [
        (acc::MATERIALS.any(), CostElement::Materials),
        (acc::LOW_VALUE_ITEMS.any(), CostElement::Materials),
        (acc::GOODS.any(), CostElement::Materials),
        (acc::EMPLOYEE_PAYMENTS.any(), CostElement::Labor),
        (acc::INSURANCE_SETTLEMENTS.any(), CostElement::Social),
        (acc::DEPRECIATION.any(), CostElement::Depreciation),
    ];
    match by_resource.iter().find(|(a, _)| under(credit, *a)) {
        Some((_, element)) => *element,
        None if item_element.is_some_and(|e| under(e, acc::MATERIAL_COSTS.any())) => {
            CostElement::Materials
        }
        None => CostElement::Other,
    }
}

/// The sub-account of the element by the resource (the credit account).
fn default_leaf(element: CostElement, credit: &str) -> &'static str {
    let by = |table: &[(&str, &'static str)], other: &'static str| {
        table
            .iter()
            .find(|(p, _)| credit.starts_with(p))
            // saturate: no row of the table: the other sub-account
            .map_or(other, |(_, a)| *a)
    };
    match element {
        CostElement::Materials => by(
            &[
                ("201", "801"),
                ("202", "802"),
                ("203", "803"),
                ("204", "804"),
                ("205", "805"),
                ("206", "801"),
                ("207", "806"),
                ("208", "807"),
                ("28", "808"),
            ],
            "809",
        ),
        CostElement::Labor => by(&[("661", "811"), ("471", "814"), ("477", "812")], "816"),
        CostElement::Social => by(&[("654", "824")], "821"),
        CostElement::Depreciation => match depreciation_leaf(credit) {
            Some(leaf) => leaf,
            // Not a wear account (a manual write-down): treated as depreciation of fixed assets.
            None => "831",
        },
        CostElement::Other => "84",
    }
}

/// The sub-account of 83 «Амортизація» that the wear account `credit` points to (Інструкція № 291,
/// рахунок 83): 131 «Знос основних засобів» maps to 831 «Амортизація основних засобів», 132 «Знос
/// інших необоротних матеріальних активів» to 832 «Амортизація інших необоротних матеріальних
/// активів», 133 «Накопичена амортизація нематеріальних активів» to 833 «Амортизація нематеріальних
/// активів»; 134 (довгострокові біологічні активи) and 135 (інвестиційна нерухомість) go to 831
/// **(unverified)**, because 83 has no separate sub-accounts for them. `None` if it is not a wear
/// account.
pub fn depreciation_leaf(credit: &str) -> Option<&'static str> {
    [
        ("131", "831"),
        ("132", "832"),
        ("133", "833"),
        ("134", "831"),
        ("135", "831"),
    ]
    .into_iter()
    .find(|(w, _)| credit.starts_with(w))
    .map(|(_, a)| a)
}

pub use class8::{Class8Account, class8_account, class8_account_with};

/// The class 8 account of an expense and its only owner ([`class8_account`]): the witness and the
/// function are in their own module, so neither the rest of this file nor any module can make a
/// class 8 account another way.
mod class8 {
    use super::{Class8Element, cost_element, default_leaf};
    use crate::platform::ledger::accounts::Chart;
    use crate::platform::typed::Account;

    /// The class 8 leaf account that an expense by element is written to (a subset of the chart
    /// that only its owner function returns). Only [`class8_account`] makes it: where an expense's
    /// class 8 account is expected, a «typical» 84, or a sub-account picked by hand bypassing the
    /// rule, does not compile.
    ///
    /// ```compile_fail,E0423
    /// let _ = engine::costs::Class8Account(engine::acc::OTHER_OPERATING_COSTS.account());
    /// ```
    #[must_use]
    #[derive(Debug, Clone, PartialEq, Eq)]
    #[repr(transparent)]
    pub struct Class8Account(Account);

    impl Class8Account {
        /// The account.
        pub fn account(&self) -> &Account {
            &self.0
        }
        /// The account code.
        pub fn code(&self) -> &str {
            self.0.code()
        }
        /// The account, taken.
        pub fn into_account(self) -> Account {
            self.0
        }
    }

    /// The class 8 leaf account that an expense «Дт `debit` Кт `credit`» is written to: the expense
    /// item's element if it is a leaf of the same element, otherwise the sub-account by the
    /// resource.
    pub fn class8_account(
        chart: &Chart,
        debit: &str,
        credit: &str,
        item_element: Option<&str>,
    ) -> Class8Account {
        class8_account_with(chart, debit, credit, item_element, None)
    }

    /// The class 8 leaf account of an expense whose writer named the nature of the amount
    /// (`nature`, [`crate::gl::GlEntry::element`]). The nature has the highest priority: the
    /// sub-accounts of 81 and 82 are split by the nature of the payment (Інструкція № 291, рахунок
    /// 81: 811 «Виплати за окладами й тарифами» … 816 «Інші витрати на оплату праці»; НП(С)БО 16
    /// пп. 23, 24), which neither the credit (661 is wages of any kind, 471 a provision with its
    /// ESV part) nor the expense item (a function analytics of the employee: «Заробітна плата» for
    /// every kind of his pay) knows. Next comes the expense item's element within the element of
    /// the resource, then the sub-account by the resource. A chart without the sub-account (an
    /// organization that keeps 81 without sub-accounts) gets its element account.
    pub fn class8_account_with(
        chart: &Chart,
        debit: &str,
        credit: &str,
        item_element: Option<&str>,
        nature: Option<Class8Element>,
    ) -> Class8Account {
        // The nature names the sub-account only within the correspondence of Інструкція № 291: 81 —
        // with Кт 66 and 47 (оплата праці, забезпечення) and with Кт 685 — the fee of a civil
        // contract with a person: the settlement account of the policy does not choose the element
        // (the account of the costs is by the nature of the contract — the option
        // `payroll.gphCostAccount`); 82 — with Кт 65 and 47.
        let corresponds = |n: Class8Element| match n.element() {
            super::CostElement::Labor => {
                credit.starts_with(crate::acc::EMPLOYEE_PAYMENTS.code())
                    || credit.starts_with(crate::acc::PROVISIONS.code())
                    || credit.starts_with(crate::acc::OTHER_CREDITORS.code())
            }
            super::CostElement::Social => {
                credit.starts_with(crate::acc::INSURANCE_SETTLEMENTS.code())
                    || credit.starts_with(crate::acc::PROVISIONS.code())
            }
            super::CostElement::Materials
            | super::CostElement::Depreciation
            | super::CostElement::Other => true,
        };
        if let Some(n) = nature.filter(|n| corresponds(*n)) {
            let code = if chart.get(n.code()).is_some() && chart.is_leaf(n.code()) {
                n.code()
            } else {
                n.element().group()
            };
            return Class8Account(Account::stored(code));
        }
        let element = cost_element(debit, credit, item_element);
        // The wear account determines the sub-account of 83 by itself (Інструкція № 291, рахунок
        // 83): the item «Амортизація» (costElement 831) does not move the depreciation of the other
        // non-current tangible assets (Кт 132) to 831.
        let by_resource = element == super::CostElement::Depreciation
            && super::depreciation_leaf(credit).is_some();
        if let Some(e) = item_element
            && !by_resource
            && e.starts_with(element.group())
            && chart.get(e).is_some()
            && chart.is_leaf(e)
        {
            return Class8Account(Account::stored(e));
        }
        let leaf = default_leaf(element, credit);
        Class8Account(Account::stored(if chart.get(leaf).is_some() {
            leaf
        } else {
            element.group()
        }))
    }
}

/// Whether «Дт `debit` Кт `credit`» is an operating expense by element: a debit of a function
/// account (23, 24, 91–94, except [`BYPASS_ACCOUNTS`]) against anything but an internal transfer.
/// The scheme «класи 8 і 9» writes such an expense to class 8 first, and section III of form № 2
/// counts it.
pub fn is_expense_by_element(debit: &str, credit: &str) -> bool {
    if debit.is_empty() || credit.is_empty() || starts_any(credit, INTERNAL) {
        return false;
    }
    starts_any(debit, FUNCTION_ACCOUNTS) && !starts_any(debit, BYPASS_ACCOUNTS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::chart::chart_291;
    use crate::platform::ledger::accounts::Chart;

    #[test]
    fn elements_and_sub_accounts() {
        let chart = Chart::from_accounts(chart_291());
        let a =
            |d: &str, c: &str, i: Option<&str>| class8_account(&chart, d, c, i).code().to_string();
        // Examples of the mapping.
        assert_eq!(a("23", "201", None), "801");
        assert_eq!(a("92", "661", None), "811");
        assert_eq!(a("91", "651", None), "821");
        assert_eq!(a("93", "131", None), "831");
        assert_eq!(a("92", "631", None), "84");
        assert_eq!(a("92", "281", None), "808");
        assert_eq!(a("92", "203", None), "803");
        assert_eq!(a("92", "471", None), "814");
        // The ESV part of the vacation provision by the item of the ESV.
        assert_eq!(a("23", "471", Some("821")), "821");
        // The wages item refines the choice within the labour element; 814 is chosen by the nature
        // (`GlEntry::element`, see the test below).
        assert_eq!(a("23", "471", Some("811")), "811");
        assert_eq!(cost_element("23", "471", Some("821")), CostElement::Social);
        assert_eq!(a("92", "133", None), "833");
        // The item «Амортизація» (831) does not take the wear of 132 to 831
        assert_eq!(a("92", "132", Some("831")), "832");
        assert_eq!(a("92", "133", Some("831")), "833");
        assert_eq!(a("92", "131", Some("831")), "831");
        // The item refines inside the element, never across the resource.
        assert_eq!(a("92", "661", Some("812")), "812");
        assert_eq!(a("92", "661", Some("801")), "811");
        assert_eq!(a("92", "631", Some("803")), "803");
        assert_eq!(a("92", "685", Some("811")), "84");
        assert_eq!(a("949", "201", None), "801");
        assert!(is_expense_by_element("92", "661"));
        assert!(is_expense_by_element("949", "685"));
        assert!(!is_expense_by_element("23", "91"));
        assert!(!is_expense_by_element("92", "801"));
        assert!(!is_expense_by_element("23", "00"));
        assert!(!is_expense_by_element("902", "281"));
        assert!(!is_expense_by_element("951", "684"));
        // The cost of stocks sold bypasses class 8; the currency loss does not.
        assert!(!is_expense_by_element("943", "201"));
        assert!(is_expense_by_element("942", "311"));
        assert_eq!(a("942", "311", None), "84");
    }

    /// The nature set on the entry takes precedence over the credit and the item.
    #[test]
    fn the_nature_goes_first() {
        let chart = Chart::from_accounts(chart_291());
        let a = |d: &str, c: &str, i: Option<&str>, n: Class8Element| {
            class8_account_with(&chart, d, c, i, Some(n))
                .code()
                .to_string()
        };
        assert_eq!(a("92", "661", None, Class8Element::Bonuses), "812");
        assert_eq!(a("92", "661", Some("811"), Class8Element::Bonuses), "812");
        assert_eq!(
            a("23", "663", None, Class8Element::OtherUnworkedTime),
            "815"
        );
        // The ESV part of the vacation provision: Кт 471, a social charge.
        assert_eq!(a("23", "471", None, Class8Element::SocialInsurance), "821");
        assert_eq!(a("23", "471", None, Class8Element::Vacations), "814");
        // The fee of a civil contract: the policy names the account, not the credit.
        assert_eq!(a("92", "685", None, Class8Element::Salaries), "811");
        assert_eq!(a("92", "685", None, Class8Element::OtherLabor), "816");
        assert_eq!(a("92", "663", None, Class8Element::OtherOperating), "84");
        assert_eq!(a("92", "685", None, Class8Element::OtherOperating), "84");
        for e in Class8Element::ALL {
            assert_eq!(Class8Element::parse(e.code()), Some(e));
            assert!(e.code().starts_with(e.element().group()));
        }
        let hinted = crate::gl::GlEntry::between(
            crate::acc::ADMINISTRATIVE_EXPENSES.account(),
            crate::acc::WAGES.account(),
            kernel::Amount::from_int(1),
        )
        .element(Class8Element::Compensations);
        assert_eq!(hinted.element_hint(), Some(Class8Element::Compensations));
    }
}
