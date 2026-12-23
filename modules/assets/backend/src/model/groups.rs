//! Account classes of non-current assets (Наказ 291) and tax groups of ПКУ пп. 138.3.3, 138.3.4.

use engine::acc::{self, ChartAccount};
use engine::assets::FixedAsset;

use crate::domain::method::Method;

/// An account of the classes 10–15 of the chart with the asset as its subconto (Інструкція
/// № 291): the depreciation account of a class (131, 132, 133), its capital investments (151,
/// 152, 153, 154), the assets held for sale (286).
pub type AssetAccount = ChartAccount<(Option<FixedAsset>,)>;

/// Kind of a tax group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    /// Fixed assets depreciated over a useful life (groups 2–9, 12–16).
    Tangible,
    /// Library funds and low-value assets (groups 10, 11): not fixed assets of ПКУ пп. 14.1.138;
    /// the tax register keeps their write-off (100% or 50/50) for reference only.
    OneOff,
    /// Intangible assets (ПКУ п. 138.3.4).
    Intangible,
    /// Land (group 1 of ПКУ пп. 138.3.3): not depreciated, being neither a fixed asset of ПКУ
    /// пп. 14.1.138 («крім вартості землі») nor an object of the depreciation of НП(С)БО 7 п. 22.
    Land,
}

/// A tax group and whether the Code sets a minimum useful life for it (ПКУ пп. 138.3.3,
/// п. 138.3.4): the number of years is the norm of the family [`MIN_TERM`]
/// (`assets.tax_min_term_<група>`) on the date, never a number in the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaxGroup {
    pub code: &'static str,
    pub label: &'static str,
    pub kind: GroupKind,
    pub has_min_term: bool,
    /// The term follows the title document without a minimum ([`term_by_title_document`]).
    pub term_by_title_document: bool,
    /// The row of the table holds only assets that cost more than the norm [`SUBGROUP_THRESHOLD`]
    /// on the date of commissioning (ПКУ пп. 138.3.3, group 4: «З них: електронно-обчислювальні
    /// машини, … мікрофони і рації, вартість яких перевищує 20000 гривень»); a cheaper one belongs
    /// to the group itself ([`subgroup_threshold_problem`]).
    pub priced_above: bool,
}

const fn g(
    code: &'static str,
    label: &'static str,
    kind: GroupKind,
    has_min_term: bool,
) -> TaxGroup {
    TaxGroup {
        code,
        label,
        kind,
        has_min_term,
        priced_above: false,
        term_by_title_document: false,
    }
}

impl TaxGroup {
    /// An intangible group whose term follows the title document, without a minimum (ПКУ
    /// п. 138.3.4: групи 1, 2, 3, 6 — «відповідно до правовстановлюючого документа»).
    const fn by_title_document(self) -> TaxGroup {
        TaxGroup {
            term_by_title_document: true,
            ..self
        }
    }

    /// The row with the condition of the cost [`SUBGROUP_THRESHOLD`] (`priced_above`).
    const fn priced_above(self) -> TaxGroup {
        TaxGroup {
            priced_above: true,
            ..self
        }
    }
}

/// Group 4 «машини та обладнання» (ПКУ пп. 138.3.3): where a cheaper asset of its row
/// «З них: електронно-обчислювальні машини, …» belongs ([`subgroup_threshold_problem`]).
const GROUP_4: TaxGroup = g(
    "4",
    "Група 4 — машини та обладнання",
    GroupKind::Tangible,
    true,
);

/// Tax groups. The minimum terms are norms of the legislation (`assets.tax_min_term_<group>`,
/// years, the data file `norms/assets.yaml`).
pub const TAX_GROUPS: &[TaxGroup] = &[
    // ПКУ пп. 138.3.3: group 1 «земельні ділянки» has no minimum term and is not depreciated.
    g("1", "Група 1 — земельні ділянки", GroupKind::Land, false),
    g(
        "2",
        "Група 2 — капітальні витрати на поліпшення земель",
        GroupKind::Tangible,
        true,
    ),
    g("3.1", "Група 3 — будівлі", GroupKind::Tangible, true),
    g("3.2", "Група 3 — споруди", GroupKind::Tangible, true),
    g(
        "3.3",
        "Група 3 — передавальні пристрої",
        GroupKind::Tangible,
        true,
    ),
    GROUP_4,
    // The row «З них: електронно-обчислювальні машини, …» of group 4 is decided by the cost.
    g(
        "4.1",
        "Група 4 — ЕОМ, машини для автоматичного оброблення інформації, телефони, рації",
        GroupKind::Tangible,
        true,
    )
    .priced_above(),
    g(
        "5",
        "Група 5 — транспортні засоби",
        GroupKind::Tangible,
        true,
    ),
    g(
        "6",
        "Група 6 — інструменти, прилади, інвентар (меблі)",
        GroupKind::Tangible,
        true,
    ),
    g("7", "Група 7 — тварини", GroupKind::Tangible, true),
    g(
        "8",
        "Група 8 — багаторічні насадження",
        GroupKind::Tangible,
        true,
    ),
    g(
        "9",
        "Група 9 — інші основні засоби",
        GroupKind::Tangible,
        true,
    ),
    g(
        "10",
        "Група 10 — бібліотечні фонди",
        GroupKind::OneOff,
        false,
    ),
    g(
        "11",
        "Група 11 — малоцінні необоротні матеріальні активи",
        GroupKind::OneOff,
        false,
    ),
    g(
        "12",
        "Група 12 — тимчасові (нетитульні) споруди",
        GroupKind::Tangible,
        true,
    ),
    g(
        "13",
        "Група 13 — природні ресурси",
        GroupKind::Tangible,
        false,
    ),
    g(
        "14",
        "Група 14 — інвентарна тара",
        GroupKind::Tangible,
        true,
    ),
    g(
        "15",
        "Група 15 — предмети прокату",
        GroupKind::Tangible,
        true,
    ),
    g(
        "16",
        "Група 16 — довгострокові біологічні активи",
        GroupKind::Tangible,
        true,
    ),
    g(
        "NMA1",
        "НМА група 1 — права користування природними ресурсами",
        GroupKind::Intangible,
        false,
    )
    .by_title_document(),
    g(
        "NMA2",
        "НМА група 2 — права користування майном",
        GroupKind::Intangible,
        false,
    )
    .by_title_document(),
    // ПКУ п. 138.3.4: group 3 follows «відповідно до правовстановлюючого документа», without a
    // minimum (minimums are set for groups 4 (5 years) and 5 (2 years) only).
    g(
        "NMA3",
        "НМА група 3 — права на комерційні позначення",
        GroupKind::Intangible,
        false,
    )
    .by_title_document(),
    g(
        "NMA4",
        "НМА група 4 — права на об'єкти промислової власності",
        GroupKind::Intangible,
        true,
    ),
    g(
        "NMA5",
        "НМА група 5 — авторське право та суміжні з ним права",
        GroupKind::Intangible,
        true,
    ),
    g(
        "NMA6",
        "НМА група 6 — інші нематеріальні активи",
        GroupKind::Intangible,
        false,
    )
    .by_title_document(),
];

impl TaxGroup {
    /// The assets of the group take no part in the tax differences of depreciation: ПКУ п. 138.1
    /// абз. 2 and п. 138.2 абз. 2 speak of «амортизації основних засобів та/або нематеріальних
    /// активів», and пп. 14.1.138 excludes «бібліотечних і архівних фондів, матеріальних активів,
    /// вартість яких не перевищує 20000 гривень» from the fixed assets. These are groups 10 and 11
    /// (and a card of group 11 on 10x below the tax threshold). Their expense is the accounting
    /// depreciation, their tax base is the carrying amount (no deferred tax), and the appendix АМ
    /// has «Х» in the rows А10, А11 (`LAW`). Land (group 1) is not a fixed asset of пп. 14.1.138
    /// either («крім вартості землі») and is not depreciated: no row of the appendix АМ, no
    /// differences.
    pub fn outside_tax_differences(&self) -> bool {
        self.kind.outside_tax_differences()
    }
}

impl GroupKind {
    /// Assets of the kind are neither fixed assets under ПКУ пп. 14.1.138 nor intangible assets, so
    /// they have no tax differences of ст. 138 (of depreciation and residual value, of write-down,
    /// revaluation and impairment); see [`TaxGroup::outside_tax_differences`].
    pub fn outside_tax_differences(self) -> bool {
        match self {
            GroupKind::OneOff | GroupKind::Land => true,
            GroupKind::Tangible | GroupKind::Intangible => false,
        }
    }
}

/// For the differences of the write-down, the revaluation and the impairment (п. 138.1 абз. 3,
/// п. 138.2 абз. 4, 5 ПКУ), the kind of assets that an entry on `account` without a card in the
/// subconto is taken for. It is the kind of the asset account's class ([`asset_class`]: 101 land;
/// 111, 112 one-off; 102–109 and 113–117 tangible; 121–127 intangible). 131 «Знос основних засобів»
/// means fixed assets, 133 intangible assets, and 132 «Знос інших необоротних матеріальних активів»
/// other tangible assets (113–117). 100 «Інвестиційна нерухомість» (no card of the module holds it)
/// is a fixed asset, like a write-down on account 10 (the norm for it is unverified). `None` if the
/// account holds no asset of the module. With a card, the card's tax group decides.
pub fn revaluation_kind_of_account(account: &str) -> Option<GroupKind> {
    if let Some(class) = asset_class(account) {
        return Some(class.group_kind);
    }
    if account == acc::INVESTMENT_PROPERTY.code()
        || account == acc::FIXED_ASSET_DEPRECIATION.code()
        || account == acc::OTHER_TANGIBLE_ASSET_DEPRECIATION.code()
    {
        return Some(GroupKind::Tangible);
    }
    (account == acc::INTANGIBLE_ASSET_AMORTIZATION.code()).then_some(GroupKind::Intangible)
}

/// Tax group by code.
pub fn tax_group(code: &str) -> Option<&'static TaxGroup> {
    TAX_GROUPS.iter().find(|g| g.code == code)
}

/// Enumeration values of the tax group field.
pub fn tax_group_values() -> Vec<(&'static str, &'static str)> {
    TAX_GROUPS.iter().map(|g| (g.code, g.label)).collect()
}

/// The member of the family [`MIN_TERM`] of a group: the parameter code is a model code
/// (snake_case), the group value is UPPER_SNAKE (`NMA4` → `nma4`).
pub fn min_term_member(group: &str) -> String {
    group.to_ascii_lowercase()
}

/// The code of the legal norm that holds the minimum useful life of a group (years).
pub fn min_term_norm(group: &str) -> String {
    MIN_TERM.code(&min_term_member(group))
}

/// The prefix of the family `assets.tax_min_term_<група>` ([`MIN_TERM`]).
pub const MIN_TERM_PREFIX: &str = "assets.tax_min_term_";

/// The family `assets.tax_min_term_<група>` of the minimum terms (a contribution to
/// `engine::app::NormFamilies`): a whole number of years; a parameter no module declares is not
/// written (D11).
pub const MIN_TERM: engine::norms::NormFamilyKey<u32> = engine::norms::NormFamilyKey::of(
    MIN_TERM_PREFIX,
    engine::norms::keys::Norm::whole(
        engine::norms::keys::def(
            "assets.tax_min_term_<група>",
            "Мінімально допустимий строк корисного використання податкової групи основних засобів чи нематеріальних активів, років (пп. 138.3.3, п. 138.3.4 ПКУ)",
            engine::norms::NormKind::Integer,
            None,
        )
        .group(engine::norms::NormGroup::Assets),
    ),
);

/// Whether `code` is a code of the family [`MIN_TERM`]: the code of a group that the Code gives a
/// minimum useful life ([`TAX_GROUPS`]).
pub fn is_min_term_code(code: &str) -> bool {
    TAX_GROUPS
        .iter()
        .any(|g| g.has_min_term && min_term_norm(g.code) == code)
}

/// Accounting class of a non-current asset by its account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetClass {
    /// Account of accumulated depreciation (131, 132, 133).
    pub depreciation_account: AssetAccount,
    /// Account of capital investments the initial cost is collected on (Наказ 291, рахунок 15):
    /// 151 «Капітальне будівництво» for 103 «Будинки та споруди» («витрати на будівництво,
    /// що здійснюється як господарським, так і підрядним способом»), 152 «Придбання
    /// (виготовлення) основних засобів» for 101, 102, 104–109 («крім об'єктів будівництва»), 153
    /// «Придбання (виготовлення) інших необоротних матеріальних активів» for 111–117, 154
    /// «Придбання (створення) нематеріальних активів» for 121–127. The card of a fixed asset may
    /// choose 151 or 152 itself ([`capital_account_problem`], `capitalAccount`): a ready building
    /// bought, a machine mounted within a construction.
    pub capital_account: AssetAccount,
    /// 100% or 50/50 at commissioning instead of monthly depreciation (111, 112).
    pub one_off: bool,
    /// Whether the cost threshold of the accounting policy applies: fixed assets must cost more
    /// than the threshold, low-value assets (112) not more than it.
    pub threshold: Threshold,
    /// Tax group kind compatible with the account.
    pub group_kind: GroupKind,
}

/// Cost threshold rule of an account class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Threshold {
    /// Cost must exceed the threshold (fixed assets, other tangible assets).
    Above,
    /// Cost must not exceed the threshold (МНМА).
    NotAbove,
    /// No threshold (library funds, intangible assets).
    None,
}

/// Accounts allowed for assets, as shown in hints and errors (the fields of the core card).
pub use engine::assets::ALLOWED_ACCOUNTS_TEXT;

/// Class of an asset account, `None` if the account cannot hold assets of this module.
pub fn asset_class(account: &str) -> Option<AssetClass> {
    // Fixed assets (131) go to 152, and other tangible non-current assets (132) to 153.
    let fixed = |one_off: bool, threshold: Threshold, kind: GroupKind| {
        Some(AssetClass {
            depreciation_account: acc::FIXED_ASSET_DEPRECIATION,
            capital_account: acc::FIXED_ASSET_ACQUISITION,
            one_off,
            threshold,
            group_kind: kind,
        })
    };
    let other = |one_off: bool, threshold: Threshold, kind: GroupKind| {
        Some(AssetClass {
            depreciation_account: acc::OTHER_TANGIBLE_ASSET_DEPRECIATION,
            capital_account: acc::OTHER_TANGIBLE_ASSET_ACQUISITION,
            one_off,
            threshold,
            group_kind: kind,
        })
    };
    let is = |codes: &[&str]| codes.contains(&account);
    if account == acc::LAND.code() {
        // land: not depreciated (НП(С)БО 7 п. 22), no cost threshold, tax group 1; the
        // depreciation account of the class is never moved
        fixed(false, Threshold::None, GroupKind::Land)
    } else if account == acc::BUILDINGS.code() {
        // Buildings and structures go to capital construction (Інструкція № 291, субрахунок 151).
        Some(AssetClass {
            capital_account: acc::CAPITAL_CONSTRUCTION,
            ..fixed(false, Threshold::Above, GroupKind::Tangible)?
        })
    } else if is(CAPITAL_CHOICE_ACCOUNTS) {
        fixed(false, Threshold::Above, GroupKind::Tangible)
    } else if account == acc::LIBRARY_FUNDS.code() {
        other(true, Threshold::None, GroupKind::OneOff)
    } else if account == acc::LOW_VALUE_TANGIBLE_ASSETS.code() {
        other(true, Threshold::NotAbove, GroupKind::OneOff)
    } else if is(OTHER_TANGIBLE_DEPRECIATED) {
        other(false, Threshold::Above, GroupKind::Tangible)
    } else if is(INTANGIBLE_ACCOUNTS) {
        Some(AssetClass {
            depreciation_account: acc::INTANGIBLE_ASSET_AMORTIZATION,
            capital_account: acc::INTANGIBLE_ASSET_ACQUISITION,
            one_off: false,
            threshold: Threshold::None,
            group_kind: GroupKind::Intangible,
        })
    } else {
        None
    }
}

/// The accounts of the other non-current tangible assets of [`asset_class`] depreciated over a
/// useful life with a cost threshold: 113–117 (Інструкція № 291, рахунок 11).
const OTHER_TANGIBLE_DEPRECIATED: &[&str] = &[
    acc::TEMPORARY_STRUCTURES.code(),
    acc::NATURAL_RESOURCES.code(),
    acc::RETURNABLE_CONTAINERS.code(),
    acc::RENTAL_ITEMS.code(),
    acc::OTHER_TANGIBLE_NONCURRENT_ASSETS.code(),
];

/// The accounts of the intangible assets of [`asset_class`] (Інструкція № 291, рахунок 12).
const INTANGIBLE_ACCOUNTS: &[&str] = &[
    acc::NATURAL_RESOURCE_RIGHTS.code(),
    acc::PROPERTY_USE_RIGHTS.code(),
    acc::TRADEMARK_RIGHTS.code(),
    acc::INDUSTRIAL_PROPERTY_RIGHTS.code(),
    acc::COPYRIGHTS.code(),
    acc::OTHER_INTANGIBLE_ASSETS.code(),
];

/// The accounts of the fixed assets (102–109) whose card may choose its account of capital
/// investments: 151 «Капітальне будівництво» or 152 «Придбання (виготовлення) основних засобів»
/// (Інструкція № 291). Land (101) is bought, not built: always 152.
pub const CAPITAL_CHOICE_ACCOUNTS: &[&str] = &[
    acc::LAND_IMPROVEMENTS.code(),
    acc::BUILDINGS.code(),
    acc::MACHINERY.code(),
    acc::VEHICLES.code(),
    acc::TOOLS_AND_INVENTORY.code(),
    acc::ANIMALS.code(),
    acc::PERENNIAL_PLANTINGS.code(),
    acc::OTHER_FIXED_ASSETS.code(),
];

/// The accounts of capital investments a card of [`CAPITAL_CHOICE_ACCOUNTS`] may choose.
pub const CAPITAL_ACCOUNTS: &[AssetAccount] =
    &[acc::CAPITAL_CONSTRUCTION, acc::FIXED_ASSET_ACQUISITION];

/// The account of capital investments `chosen` on the card of an asset on `account`, or what is
/// wrong with the choice (the error text of the field `capitalAccount`): only a fixed asset of
/// [`CAPITAL_CHOICE_ACCOUNTS`] chooses, and only 151 or 152.
pub fn capital_account_problem(account: &str, chosen: &str) -> Option<String> {
    if !CAPITAL_CHOICE_ACCOUNTS.contains(&account) {
        return Some(format!(
            "Рахунок капітальних інвестицій обирають лише для основних засобів (102–109); для рахунку {account} він визначається рахунком обліку — залиште поле порожнім"
        ));
    }
    (!CAPITAL_ACCOUNTS.iter().any(|a| a.code() == chosen)).then(|| {
        format!(
            "Рахунок капітальних інвестицій основного засобу — 151 або 152 (Інструкція № 291), а не {chosen}"
        )
    })
}

/// The account of [`CAPITAL_ACCOUNTS`] with the code `code`.
pub fn capital_account(code: &str) -> Option<AssetAccount> {
    CAPITAL_ACCOUNTS.iter().copied().find(|a| a.code() == code)
}

/// The accounts of the other non-current tangible assets of НП(С)БО 7 пп. 5.2 that are depreciated
/// over a useful life: 113 temporary structures, 115 inventory containers, 116 rental items, 117
/// others (Інструкція № 291, рахунок 11). Library funds (111) and low-value assets (112) are
/// written off at once, by a clause of the order of their own; natural resources (114) are not
/// depreciated at all ([`NOT_DEPRECIATED_ACCOUNTS`]).
pub const OTHER_TANGIBLE_ACCOUNTS: &[&str] = &[
    acc::TEMPORARY_STRUCTURES.code(),
    acc::RETURNABLE_CONTAINERS.code(),
    acc::RENTAL_ITEMS.code(),
    acc::OTHER_TANGIBLE_NONCURRENT_ASSETS.code(),
];

/// The asset accounts whose cost is not an object of depreciation: НП(С)БО 7 п. 22 — «окрім
/// вартості земельних ділянок, природних ресурсів і капітальних інвестицій» (ред. від 29.07.2022).
/// These are 114 «Природні ресурси» and 101 «Земельні ділянки»; capital investments (15) are not
/// asset accounts of this module at all. The capital improvement of land (102, п. 5.1.2) is
/// depreciated.
pub const NOT_DEPRECIATED_ACCOUNTS: &[&str] = &[acc::LAND.code(), acc::NATURAL_RESOURCES.code()];

/// Land (101): its card has no depreciation estimates at all, neither the useful life nor the
/// method in either record (НП(С)БО 7 п. 22; ПКУ пп. 14.1.138, пп. 138.3.3). The natural resources
/// (114) keep the estimates on their card.
pub fn is_land(account: &str) -> bool {
    account == acc::LAND.code()
}

/// Whether the cost of an asset on `account` is not depreciated ([`NOT_DEPRECIATED_ACCOUNTS`]).
pub fn not_depreciated(account: &str) -> bool {
    NOT_DEPRECIATED_ACCOUNTS.contains(&account)
}

/// Whether the card of an asset on `account` has its own accounting estimates (the method, the
/// useful life, the residual value, the expected output): every account of [`asset_class`] except
/// library funds and low-value assets written off at once (111, 112: 100 % or 50/50 by the
/// accounting policy, НП(С)БО 7 п. 27, `assets.mnmaMethod`) and land (101: not depreciated, НП(С)БО
/// 7 п. 22). The natural resources (114) keep the estimates on their card. [`ESTIMATED_ACCOUNTS`]
/// is this rule as a list.
pub fn has_accounting_estimates(account: &str) -> bool {
    asset_class(account).is_some_and(|c| !c.one_off && c.group_kind != GroupKind::Land)
}

/// The accounts of [`has_accounting_estimates`] (the test `estimated_accounts_follow_the_class`
/// keeps them equal). It is for the condition of the estimate fields in the metadata
/// (`visibleWhen`, `requiredWhen`), which names values, not a rule.
pub const ESTIMATED_ACCOUNTS: &[&str] = &[
    acc::LAND_IMPROVEMENTS.code(),
    acc::BUILDINGS.code(),
    acc::MACHINERY.code(),
    acc::VEHICLES.code(),
    acc::TOOLS_AND_INVENTORY.code(),
    acc::ANIMALS.code(),
    acc::PERENNIAL_PLANTINGS.code(),
    acc::OTHER_FIXED_ASSETS.code(),
    acc::TEMPORARY_STRUCTURES.code(),
    acc::NATURAL_RESOURCES.code(),
    acc::RETURNABLE_CONTAINERS.code(),
    acc::RENTAL_ITEMS.code(),
    acc::OTHER_TANGIBLE_NONCURRENT_ASSETS.code(),
    acc::NATURAL_RESOURCE_RIGHTS.code(),
    acc::PROPERTY_USE_RIGHTS.code(),
    acc::TRADEMARK_RIGHTS.code(),
    acc::INDUSTRIAL_PROPERTY_RIGHTS.code(),
    acc::COPYRIGHTS.code(),
    acc::OTHER_INTANGIBLE_ASSETS.code(),
];

/// The accounts of the one-off write-off by the accounting policy (`AssetClass::one_off`: 111
/// library funds, 112 low-value assets; the test `estimated_accounts_follow_the_class`): the card
/// shows the method of the policy (`assets.mnmaMethod`) instead of its own estimates.
pub const ONE_OFF_ACCOUNTS: &[&str] = &[
    acc::LIBRARY_FUNDS.code(),
    acc::LOW_VALUE_TANGIBLE_ASSETS.code(),
];

/// The accounting depreciation methods that НП(С)БО 7 allows for an account, when it restricts
/// them: п. 26 gives the five methods to the fixed assets «крім інших необоротних матеріальних
/// активів», and п. 27 says «Амортизація об'єктів, зазначених у підпункті 5.2 пункту 5 …
/// нараховується за методами, що наведені в підпунктах 1 і 5 пункту 26»: the straight-line and the
/// production method for 113, 115–117 (114 is not depreciated, п. 22; redaction of 29.07.2022).
/// `None` means no restriction (the five methods of п. 26 for 102–109, НП(С)БО 8 п. 27 for 121–127;
/// 111, 112 have the one-off write-off).
pub fn allowed_methods(account: &str) -> Option<&'static [Method]> {
    OTHER_TANGIBLE_ACCOUNTS
        .contains(&account)
        .then_some(&[Method::StraightLine, Method::Production][..])
}

/// The problem with the accounting method of a card on an account that restricts the methods
/// ([`allowed_methods`]): the text of the card's error and of the closing's warning.
pub fn method_problem(account: &str, method: Method) -> Option<String> {
    let allowed = allowed_methods(account)?;
    (!allowed.contains(&method)).then(|| {
        format!(
            "Для інших необоротних матеріальних активів (рахунок {account}) метод амортизації — прямолінійний або виробничий (НП(С)БО 7 «Основні засоби», п. 27); метод «{}» застосовують лише до основних засобів (п. 26)",
            method.label()
        )
    })
}

/// Whether a tax group fits an account by its kind. The tax group of a tangible asset does not
/// follow the accounting account: for tax, an asset on 104 costing no more than the tax threshold
/// is a low-value asset of group 11, and an asset on 112 costing more is a fixed asset of groups
/// 2–9, 12–16 (ПКУ пп. 14.1.138, пп. 138.3.3; П(С)БО 7 п. 5.2 lets the accounting policy set its
/// own limit). The cost is checked at commissioning ([`tax_threshold_problem`]). Library funds
/// (111) are group 10, and intangible assets take the groups of ПКУ п. 138.3.4.
pub fn group_fits(account: &str, group: &TaxGroup) -> bool {
    match account {
        a if a == acc::LIBRARY_FUNDS.code() => group.code == "10",
        _ => match asset_class(account) {
            None => false,
            Some(c) => match c.group_kind {
                GroupKind::Intangible => group.kind == GroupKind::Intangible,
                // Land is group 1 and group 1 is land only (ПКУ пп. 138.3.3).
                GroupKind::Land => group.kind == GroupKind::Land,
                GroupKind::Tangible | GroupKind::OneOff => {
                    group.kind == GroupKind::Tangible || group.code == "11"
                }
            },
        },
    }
}

/// The accounts of the cards a tax group fits ([`group_fits`]), in the order of the chart: the
/// options of «Податкова група» follow the account of the card.
pub fn group_accounts(group: &TaxGroup) -> Vec<&'static str> {
    ASSET_ACCOUNT_CODES
        .iter()
        .copied()
        .filter(|a| group_fits(a, group))
        .collect()
}

/// The sub-accounts of 10, 11, 12 of Інструкція № 291 that a card may have ([`asset_class`] knows
/// the ones of the module).
const ASSET_ACCOUNT_CODES: &[&str] = &[
    acc::LAND.code(),
    acc::LAND_IMPROVEMENTS.code(),
    acc::BUILDINGS.code(),
    acc::MACHINERY.code(),
    acc::VEHICLES.code(),
    acc::TOOLS_AND_INVENTORY.code(),
    acc::ANIMALS.code(),
    acc::PERENNIAL_PLANTINGS.code(),
    acc::OTHER_FIXED_ASSETS.code(),
    acc::LIBRARY_FUNDS.code(),
    acc::LOW_VALUE_TANGIBLE_ASSETS.code(),
    acc::TEMPORARY_STRUCTURES.code(),
    acc::NATURAL_RESOURCES.code(),
    acc::RETURNABLE_CONTAINERS.code(),
    acc::RENTAL_ITEMS.code(),
    acc::OTHER_TANGIBLE_NONCURRENT_ASSETS.code(),
    acc::NATURAL_RESOURCE_RIGHTS.code(),
    acc::PROPERTY_USE_RIGHTS.code(),
    acc::TRADEMARK_RIGHTS.code(),
    acc::INDUSTRIAL_PROPERTY_RIGHTS.code(),
    acc::COPYRIGHTS.code(),
    acc::OTHER_INTANGIBLE_ASSETS.code(),
];

/// The legal norm for the tax cost threshold of fixed assets (ПКУ пп. 14.1.138). Before its first
/// version (ПКУ розд. III applies from 01.04.2011) «норма не діє», and the group is not checked.
pub const TAX_THRESHOLD: engine::norms::keys::Norm<
    kernel::Amount,
    engine::norms::keys::NotInForce,
> = engine::norms::keys::Norm::amount(
    engine::norms::keys::def(
        "assets.tax_threshold",
        "Вартісна межа основного засобу (податковий облік)",
        engine::norms::NormKind::Amount,
        Some(2),
    )
    .group(engine::norms::NormGroup::Assets),
)
.or_not_in_force();

/// The code of [`TAX_THRESHOLD`]: the subject of the demand in the rule that checks the norm is
/// present.
pub const TAX_THRESHOLD_NORM: &str = TAX_THRESHOLD.code();

/// The legal norm for the cost above which computers, other machines for the automatic processing
/// of information, means of reading or printing it, telephones, microphones and radios of group 4
/// fall into its row with a minimum of 2 years (ПКУ пп. 138.3.3, таблиця: «З них:
/// електронно-обчислювальні машини, … вартість яких перевищує 20000 гривень»; 2 500 / 6 000 /
/// 20 000 грн by the date of commissioning, the data file `norms/assets.yaml`). It is not the
/// threshold of a fixed asset ([`TAX_THRESHOLD`], пп. 14.1.138): in 2011 a computer of 1 500 грн
/// was a fixed asset of group 4 with a minimum of 5 years. Before its first version «норма не діє»,
/// and the row is not checked.
pub const SUBGROUP_THRESHOLD: engine::norms::keys::Norm<
    kernel::Amount,
    engine::norms::keys::NotInForce,
> = engine::norms::keys::Norm::amount(
    engine::norms::keys::def(
        "assets.tax_computer_threshold",
        "Вартість, понад яку ЕОМ, телефони, мікрофони і рації належать до підгрупи групи 4 з мінімальним строком 2 роки (пп. 138.3.3 ПКУ)",
        engine::norms::NormKind::Amount,
        Some(2),
    )
    .group(engine::norms::NormGroup::Assets),
)
.or_not_in_force();

/// The problem with a tax group row that has a cost condition (`priced_above`, ПКУ пп. 138.3.3),
/// given the cost of an asset at commissioning and the norm [`SUBGROUP_THRESHOLD`] in force on that
/// date: a cost not above it puts the asset into group 4 itself. `None` if the row fits or has no
/// condition.
pub fn subgroup_threshold_problem(
    group: &TaxGroup,
    cost: kernel::Amount,
    threshold: kernel::Amount,
) -> Option<String> {
    if !group.priced_above || cost > threshold {
        return None;
    }
    let fmt = |a: kernel::Amount| format!("{} грн", kernel::format_amount_ua(a));
    Some(format!(
        "вартість {} не перевищує {} — межу підгрупи «{}» (пп. 138.3.3 ПКУ): оберіть податкову групу «{}»",
        fmt(cost),
        fmt(threshold),
        group.label,
        GROUP_4.label
    ))
}

/// The norms of the module (`m.norms`: `norms.list`, the checks of `norms.versions.set`); the
/// minimum terms are the family [`MIN_TERM`].
pub const NORM_DEFS: &[engine::norms::NormDef] = &[
    TAX_THRESHOLD.def(),
    SUBGROUP_THRESHOLD.def(),
    INTANGIBLE_FREE_TERM_MIN_MONTHS.def(),
    INTANGIBLE_FREE_TERM_MAX_MONTHS.def(),
    MNMA_HALF_SHARE.def(),
];

/// The problem with a tax group given the cost of a tangible asset at commissioning: above the tax
/// threshold the asset is a fixed asset for tax (groups 2–9, 12–16), otherwise a low-value asset of
/// group 11 (ПКУ пп. 14.1.138, пп. 138.3.3). `None` if the group fits the cost. Library funds and
/// intangible assets have no threshold.
pub fn tax_threshold_problem(
    account: &str,
    group: &TaxGroup,
    cost: kernel::Amount,
    threshold: kernel::Amount,
) -> Option<String> {
    let class = asset_class(account)?;
    match class.group_kind {
        GroupKind::Intangible | GroupKind::Land => return None,
        GroupKind::Tangible | GroupKind::OneOff if account == acc::LIBRARY_FUNDS.code() => {
            return None;
        }
        GroupKind::Tangible | GroupKind::OneOff => {}
    }
    let fmt = |a: kernel::Amount| format!("{} грн", kernel::format_amount_ua(a));
    if group.code == "11" && cost > threshold {
        Some(format!(
            "вартість {} перевищує податкову вартісну межу {}: для податкового обліку це основний засіб (пп. 14.1.138 ПКУ) — оберіть податкову групу 2–9 або 12–16 з мінімальним строком амортизації",
            fmt(cost),
            fmt(threshold)
        ))
    } else if group.kind == GroupKind::Tangible && cost <= threshold {
        Some(format!(
            "вартість {} не перевищує податкову вартісну межу {}: для податкового обліку це малоцінний необоротний матеріальний актив групи 11 (пп. 14.1.138, пп. 138.3.3 ПКУ)",
            fmt(cost),
            fmt(threshold)
        ))
    } else {
        None
    }
}

/// The legal norm for the share of the cost of a low-value non-current tangible asset (and of a
/// library fund) depreciated in the first month of use under the «50/50» method, with the rest at
/// disposal (НП(С)БО 7 п. 27 абз. 2: «у розмірі 50 відсотків його вартості»), in percent.
pub const MNMA_HALF_SHARE: engine::norms::keys::Norm<kernel::Percent> =
    engine::norms::keys::Norm::percent(
        engine::norms::keys::def(
            "assets.mnma_half_share",
            "Амортизація МНМА методом 50/50: частка вартості в першому місяці використання, % (НП(С)БО 7 п. 27)",
            engine::norms::NUMBER,
            None,
        )
        .group(engine::norms::NormGroup::Assets),
    );

/// Norm of the legislation: the least tax useful life of an intangible asset without a term in
/// its title document, months (ПКУ п. 138.3.4: «не може становити менше двох … років»).
pub const INTANGIBLE_FREE_TERM_MIN_MONTHS: engine::norms::keys::Norm<u32> =
    engine::norms::keys::Norm::months(
        engine::norms::keys::def(
            "assets.intangible_free_term_min_months",
            "Податковий строк НМА без строку в правовстановлюючому документі: не менше, місяців (п. 138.3.4 ПКУ)",
            engine::norms::NormKind::Integer,
            None,
        )
        .group(engine::norms::NormGroup::Assets),
    );

/// Norm of the legislation: the greatest tax useful life of an intangible asset without a term in
/// its title document, months (ПКУ п. 138.3.4: «… та більше 10 років»).
pub const INTANGIBLE_FREE_TERM_MAX_MONTHS: engine::norms::keys::Norm<u32> =
    engine::norms::keys::Norm::months(
        engine::norms::keys::def(
            "assets.intangible_free_term_max_months",
            "Податковий строк НМА без строку в правовстановлюючому документі: не більше, місяців (п. 138.3.4 ПКУ)",
            engine::norms::NormKind::Integer,
            None,
        )
        .group(engine::norms::NormGroup::Assets),
    );

/// Whether the group is an intangible one whose term follows the title document, without a minimum
/// (ПКУ п. 138.3.4: групи 1, 2, 3, 6 — «відповідно до правовстановлюючого документа»).
pub fn term_by_title_document(group: &TaxGroup) -> bool {
    group.term_by_title_document
}

/// Reference to the norm of the minimum useful life of a tax group in messages.
pub fn term_norm(group: &TaxGroup) -> &'static str {
    if group.kind == GroupKind::Intangible {
        "п. 138.3.4 ПКУ"
    } else {
        "пп. 138.3.3 ПКУ"
    }
}

/// Accounts allowed for depreciation expenses (the account of the cost address `expense` of the core card).
pub use engine::assets::EXPENSE_ACCOUNTS;

#[cfg(test)]
mod tests {
    use super::*;

    /// The kind that an entry without a card is taken for in the differences of the write-down
    /// (п. 138.1 абз. 3, п. 138.2 абз. 4, 5 ПКУ): land and the one-off assets are outside, the
    /// tangible and intangible ones inside, for every depreciation account but 134, 135; an account
    /// of no asset has no kind.
    #[test]
    fn revaluation_kinds_by_account() {
        let kind = |a: &str| revaluation_kind_of_account(a);
        assert_eq!(kind("101"), Some(GroupKind::Land));
        assert_eq!(kind("111"), Some(GroupKind::OneOff));
        assert_eq!(kind("112"), Some(GroupKind::OneOff));
        for a in [
            "100", "103", "104", "109", "113", "114", "117", "131", "132",
        ] {
            assert_eq!(kind(a), Some(GroupKind::Tangible), "{a}");
        }
        assert_eq!(kind("122"), Some(GroupKind::Intangible));
        assert_eq!(kind("133"), Some(GroupKind::Intangible));
        for a in ["135", "143", "152", "286", "361", "10"] {
            assert_eq!(kind(a), None, "{a}");
        }
        assert!(GroupKind::Land.outside_tax_differences());
        assert!(GroupKind::OneOff.outside_tax_differences());
        assert!(!GroupKind::Tangible.outside_tax_differences());
        assert!(!GroupKind::Intangible.outside_tax_differences());
    }

    #[test]
    fn classes_by_account() {
        let c = asset_class("104").unwrap();
        assert_eq!(c.depreciation_account.code(), "131");
        assert_eq!(c.capital_account.code(), "152");
        assert!(!c.one_off);
        assert_eq!(c.threshold, Threshold::Above);
        let m = asset_class("112").unwrap();
        assert_eq!(m.depreciation_account.code(), "132");
        assert_eq!(
            m.capital_account.code(),
            "153",
            "Наказ 291: 153 for other tangible assets"
        );
        assert_eq!(asset_class("111").unwrap().capital_account.code(), "153");
        assert_eq!(asset_class("117").unwrap().capital_account.code(), "153");
        assert_eq!(asset_class("109").unwrap().capital_account.code(), "152");
        assert!(m.one_off);
        assert_eq!(m.threshold, Threshold::NotAbove);
        let n = asset_class("125").unwrap();
        assert_eq!(n.depreciation_account.code(), "133");
        assert_eq!(n.capital_account.code(), "154");
        // Land is an account of the module, not depreciated, without a cost threshold; buildings
        // are capital construction (151).
        let land = asset_class("101").unwrap();
        assert_eq!(land.group_kind, GroupKind::Land);
        assert_eq!(land.capital_account.code(), "152");
        assert_eq!(land.threshold, Threshold::None);
        assert!(not_depreciated("101") && is_land("101") && !is_land("114"));
        assert_eq!(asset_class("103").unwrap().capital_account.code(), "151");
        assert_eq!(
            asset_class("103").unwrap().depreciation_account.code(),
            "131"
        );
        assert_eq!(asset_class("102").unwrap().capital_account.code(), "152");
        // НП(С)БО 7 п. 22: natural resources are not depreciated, the improvement of land is
        assert!(not_depreciated("114"));
        assert!(!not_depreciated("102") && !not_depreciated("113"));
        assert!(allowed_methods("114").is_none());
        assert!(asset_class("152").is_none());
        assert!(asset_class("10").is_none(), "only leaf accounts");
    }

    /// The lists of the metadata match the rules of the class: every code that an account of the
    /// chart could have under 10, 11, 12 (and a few beyond) gives the same answer.
    #[test]
    fn estimated_accounts_follow_the_class() {
        let codes = (1..=1999).map(|n| n.to_string());
        for code in codes {
            assert_eq!(
                ESTIMATED_ACCOUNTS.contains(&code.as_str()),
                has_accounting_estimates(&code),
                "ESTIMATED_ACCOUNTS and has_accounting_estimates differ on {code}"
            );
            assert_eq!(
                ONE_OFF_ACCOUNTS.contains(&code.as_str()),
                asset_class(&code).is_some_and(|c| c.one_off),
                "ONE_OFF_ACCOUNTS and AssetClass::one_off differ on {code}"
            );
        }
        // The accounts that the options of «Податкова група» use are all the accounts that have a
        // class.
        let all: Vec<String> = (100..130).map(|n| n.to_string()).collect();
        let classed: Vec<&str> = all
            .iter()
            .map(String::as_str)
            .filter(|a| asset_class(a).is_some())
            .collect();
        assert_eq!(
            classed, ASSET_ACCOUNT_CODES,
            "ASSET_ACCOUNT_CODES and asset_class differ"
        );
        let nma4 = TAX_GROUPS
            .iter()
            .find(|g| g.kind == GroupKind::Intangible)
            .unwrap();
        assert!(group_accounts(nma4).iter().all(|a| a.starts_with("12")));
        // The three classes without estimates of the card: library funds, low-value assets, land.
        assert!(!has_accounting_estimates("111") && !has_accounting_estimates("112"));
        assert!(!has_accounting_estimates("101"));
        assert!(has_accounting_estimates("104") && has_accounting_estimates("114"));
    }

    #[test]
    fn groups_fit_accounts() {
        let g4 = tax_group("4").unwrap();
        let g11 = tax_group("11").unwrap();
        let nma = tax_group("NMA4").unwrap();
        assert!(group_fits("104", g4));
        assert!(
            group_fits("104", g11),
            "cheap asset on 104 is group 11 for the tax"
        );
        assert!(group_fits("112", g11));
        assert!(
            group_fits("112", g4),
            "expensive asset on 112 is group 4 for the tax"
        );
        assert!(!group_fits("111", g11));
        assert!(!group_fits("104", tax_group("10").unwrap()));
        assert!(group_fits("111", tax_group("10").unwrap()));
        assert!(group_fits("124", nma));
        assert!(!group_fits("124", g4));
        // Group 1 is for land only, and land takes only group 1.
        let g1 = tax_group("1").unwrap();
        assert!(group_fits("101", g1));
        assert!(!group_fits("104", g1));
        assert!(!group_fits("101", g4));
        assert!(!group_fits("101", g11));
        assert!(g1.outside_tax_differences() && !g1.has_min_term);
    }

    #[test]
    fn capital_account_choice() {
        assert!(capital_account_problem("103", "152").is_none());
        assert!(capital_account_problem("104", "151").is_none());
        assert!(
            capital_account_problem("103", "153")
                .unwrap()
                .contains("151 або 152")
        );
        assert!(
            capital_account_problem("112", "151")
                .unwrap()
                .contains("лише для основних засобів (102–109)")
        );
        assert!(capital_account_problem("101", "151").is_some());
        assert_eq!(capital_account("151").unwrap().code(), "151");
        assert!(capital_account("153").is_none());
    }

    /// ПКУ пп. 138.3.3, група 4, «З них: … вартість яких перевищує …»: a cost equal to the
    /// threshold of the row is not above it (group 4 itself), and a kopeck above is the row; a
    /// group without the condition is never judged by it.
    #[test]
    fn the_computer_row_takes_a_cost_above_its_threshold_only() {
        let a = |s: &str| -> kernel::Amount { s.parse().unwrap() };
        let (g4, g41) = (tax_group("4").unwrap(), tax_group("4.1").unwrap());
        // 2011: the threshold of the row 2 500 грн
        let limit = a("2500");
        assert!(
            subgroup_threshold_problem(g41, a("2500"), limit)
                .unwrap()
                .contains("не перевищує 2 500,00 грн")
        );
        assert!(subgroup_threshold_problem(g41, a("2500.01"), limit).is_none());
        assert!(subgroup_threshold_problem(g4, a("2500"), limit).is_none());
        // Since 23.05.2020: 20 000 грн.
        let limit = a("20000");
        assert!(subgroup_threshold_problem(g41, a("20000"), limit).is_some());
        assert!(subgroup_threshold_problem(g41, a("20000.01"), limit).is_none());
    }

    #[test]
    fn tax_group_by_tax_threshold() {
        let a = |s: &str| -> kernel::Amount { s.parse().unwrap() };
        let (g4, g11) = (tax_group("4").unwrap(), tax_group("11").unwrap());
        let limit = a("20000");
        // 15 000 on 104 (policy limit 6 000): group 11 for the tax, group 4 is wrong
        assert!(tax_threshold_problem("104", g11, a("15000"), limit).is_none());
        assert!(
            tax_threshold_problem("104", g4, a("15000"), limit)
                .unwrap()
                .contains("групи 11")
        );
        // 25 000 on 112 (policy limit 30 000): group 4, not 11
        assert!(tax_threshold_problem("112", g4, a("25000"), limit).is_none());
        assert!(
            tax_threshold_problem("112", g11, a("25000"), limit)
                .unwrap()
                .contains("основний засіб")
        );
        // Exactly 20 000 is not above the threshold.
        assert!(tax_threshold_problem("104", g11, a("20000"), limit).is_none());
        assert!(tax_threshold_problem("124", tax_group("NMA4").unwrap(), a("1"), limit).is_none());
        assert!(term_by_title_document(tax_group("NMA6").unwrap()));
        assert!(
            term_by_title_document(tax_group("NMA3").unwrap()),
            "ПКУ п. 138.3.4: group 3 follows the title document"
        );
        assert!(!term_by_title_document(tax_group("NMA4").unwrap()));
        assert!(!term_by_title_document(tax_group("NMA5").unwrap()));
        assert_eq!(term_norm(tax_group("NMA4").unwrap()), "п. 138.3.4 ПКУ");
        assert_eq!(term_norm(tax_group("4").unwrap()), "пп. 138.3.3 ПКУ");
    }

    /// the tax threshold of a fixed asset on the date it was put into use.
    #[test]
    fn tax_threshold_history() {
        let rows: Vec<engine::norms::NormVersion> =
            engine::norms::parse_norm_data(&engine::norm_data!("norms/assets.yaml"), "assets")
                .expect("the data file of the norms of the assets")
                .into_iter()
                .map(|b| b.version)
                .filter(|p| p.code == TAX_THRESHOLD.code())
                .collect();
        let at = |day: &str| {
            let day: chrono::NaiveDate = day.parse().unwrap();
            engine::norms::in_force_on(&rows, day).map(|p| p.value)
        };
        // ПКУ розд. III — з 01.04.2011; 1 000 грн у 2011 році (п. 14 підрозд. 4 розд. XX),
        // 2 500 грн до 31.08.2015, 6 000 грн з 01.09.2015 (Закон № 655-VIII), 20 000 грн з 23.05.2020
        assert_eq!(at("2011-03-31").as_deref(), None);
        assert_eq!(at("2011-12-31").as_deref(), Some("1000"));
        assert_eq!(at("2012-01-01").as_deref(), Some("2500"));
        assert_eq!(at("2015-08-31").as_deref(), Some("2500"));
        assert_eq!(at("2015-09-01").as_deref(), Some("6000"));
        assert_eq!(at("2020-05-22").as_deref(), Some("6000"));
        assert_eq!(at("2020-05-23").as_deref(), Some("20000"));
    }

    #[test]
    fn min_term_parameters() {
        let params: Vec<engine::norms::NormVersion> =
            engine::norms::parse_norm_data(&engine::norm_data!("norms/assets.yaml"), "assets")
                .expect("the data file of the norms of the assets")
                .into_iter()
                .map(|b| b.version)
                .filter(|p| p.code.starts_with(MIN_TERM_PREFIX))
                .collect();
        // The latest version of a group: the subparagraph 138.3.3 (from 01.01.2015).
        let latest = |code: &str| {
            params
                .iter()
                .filter(|p| p.code == code)
                .max_by_key(|p| p.valid_from)
                .unwrap()
        };
        let p = latest("assets.tax_min_term_4");
        assert_eq!(p.value, "5");
        assert!(
            p.legal_ref.starts_with("ПКУ пп. 138.3.3"),
            "{}",
            p.legal_ref
        );
        // From the lower bound of the accounting on, the table of п. 145.1 ПКУ of 01.01.2011
        // applies, with the same terms.
        let first = params
            .iter()
            .filter(|p| p.code == "assets.tax_min_term_4")
            .min_by_key(|p| p.valid_from)
            .unwrap();
        assert_eq!(first.valid_from.to_string(), "2011-01-01");
        assert_eq!(first.value, "5");
        assert!(
            first.legal_ref.starts_with("ПКУ п. 145.1"),
            "{}",
            first.legal_ref
        );
        let p = latest("assets.tax_min_term_3.1");
        assert_eq!(p.value, "20");
        assert!(params.iter().all(|p| p.code != "assets.tax_min_term_11"));
        assert!(
            params.iter().all(|p| p.code != "assets.tax_min_term_nma3"),
            "group 3 of intangible assets has no minimum term"
        );
        let p = latest("assets.tax_min_term_nma4");
        assert_eq!(p.value, "5");
        // subparagraph 138.3.4
        assert!(
            p.legal_ref.starts_with("ПКУ пп. 138.3.4"),
            "{}",
            p.legal_ref
        );
        // Two versions a group: 01.01.2011 (п. 145.1) and 01.01.2015 (пп. 138.3.3, 138.3.4).
        let codes: std::collections::BTreeSet<&str> =
            params.iter().map(|p| p.code.as_str()).collect();
        assert_eq!(
            codes.len(),
            TAX_GROUPS.iter().filter(|g| g.has_min_term).count()
        );
    }
}
