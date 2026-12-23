//! The depreciation of the core card `fixed_asset` (Необоротні активи, `engine::assets`): its
//! fields ([`DepreciationAccountField`], [`DepreciationFields`]), the rows of the estimate history
//! ([`EstimateRow`]), the rules of the card (`validate.rs`), its typed view ([`AssetCard`],
//! `card.rs`) and the history of the depreciation estimates it keeps (`estimate_history.rs`). The
//! extensions that put them on the card (their places, the derived data written on save, the
//! read-only account of an asset in use) are in `crate::extensions::fixed_asset`.

mod card;
pub(crate) mod estimate_history;
pub(crate) mod expense_history;
pub(crate) mod validate;

pub use card::AssetCard;
pub use validate::{
    LawfulTerm, ResidualProblem, TermProblem, check_data, lawful_tax_life, lawful_tax_residual,
    min_term_exempt, min_term_shortfall, min_term_version, min_term_years, residual_error,
    residual_problem, tax_term_problem, term_error,
};

use engine::analytics::CostAddress;
use engine::assets::FixedAssetData;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{Account, CatalogFields, DocFields, TableId};

use crate::domain::estimates::HISTORY;
use crate::domain::method::{Method, MnmaMethod, TAX_METHODS};
use crate::model::groups::{self};

/// Catalog type code: the core's base card (`engine::assets`), which the module extends with
/// depreciation.
pub use engine::assets::FIXED_ASSET as CATALOG;

/// Group of the accounting depreciation estimates on the card (the dictionary name «Амортизація»).
const DEPRECIATION: &str = "Амортизація";
/// Group of the tax depreciation (п. 138.3 ПКУ): the dictionary name «Податки».
const TAX: &str = "Податки";
/// The group of accounts of the core card (`engine::assets`), which the depreciation account joins.
const ACCOUNTING: &str = "Облік";

/// The account of capital investments of a fixed asset (102–109): 151 or 152; if blank, it follows
/// the account (151 for 103, 152 otherwise, [`groups::capital_account_problem`]).
fn capital_account_meta(f: FieldMeta) -> FieldMeta {
    f.visible_when(Condition::field_in(FixedAssetData::F.account, groups::CAPITAL_CHOICE_ACCOUNTS))
        .choice(
            engine::meta::ChoiceParam::values(ACCOUNT_PARAM, &["151", "152"]).message(
                "Рахунок капітальних інвестицій основного засобу — 151 або 152 (Інструкція № 291), а не {value}",
            ),
        )
        .choice(
            engine::meta::ChoiceParam::value(engine::meta::LEAF_PARAM, json!(true))
                .message("Рахунок {value} має субрахунки — оберіть субрахунок"),
        )
}

/// The parameter of the account choice (`engine::meta::ChoiceParam`): the account code («a leaf of
/// the chart» is the kernel's `engine::meta::LEAF_PARAM`).
const ACCOUNT_PARAM: &str = "$account";

/// The depreciation account for the class of the account, on the card after «Рахунок обліку». The
/// server fills it on save (`fill`), so it is computed; the form shows it before the save
/// (`choice.links.calculate`). Before it comes the account of capital investments that the card may
/// choose.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct DepreciationAccountField {
    #[field(
        label = "Рахунок капітальних інвестицій",
        facet = ACCOUNTING,
        meta = capital_account_meta,
        hint = "Субрахунок 15, на якому збирається первісна вартість: 151 «Капітальне будівництво» — будівництво господарським або підрядним способом (зокрема обладнання у складі будівництва), 152 «Придбання (виготовлення) основних засобів». Порожньо — 151 для будинків і споруд (103), 152 для решти"
    )]
    pub capital_account: Option<Account>,
    #[field(
        label = "Рахунок зносу",
        read_only,
        computed,
        facet = ACCOUNTING,
        hint = "Заповнюється за рахунком обліку, щойно його обрано: 131 — для основних засобів, 132 — для інших необоротних матеріальних активів, 133 — для нематеріальних активів"
    )]
    pub depreciation_account: Option<Account>,
}

/// The values of «Рахунок обліку» for which the card shows its accounting estimates: the accounts
/// of [`groups::has_accounting_estimates`] and a blank account (a card not classified yet).
fn estimated_values() -> Vec<&'static str> {
    let mut values = groups::ESTIMATED_ACCOUNTS.to_vec();
    values.push("");
    values
}

/// A field of the accounting estimates (the method, the useful life, the residual value, the
/// expected output): shown only for an account whose card has them, that is, not for library funds,
/// low-value assets (111, 112: they take the method of the accounting policy) and land (101). One
/// class rule ([`groups::has_accounting_estimates`]), evaluated by the server (`fieldStates`) and
/// by the form as soon as the account changes (`visibleWhen`).
fn estimate(f: FieldMeta) -> FieldMeta {
    f.visible_when(Condition::field_in(
        FixedAssetData::F.account,
        &estimated_values(),
    ))
}

/// The useful life is a field of the estimates ([`estimate`]), required wherever it is shown, so
/// the quick form of a new card marks it right away instead of only after an error.
fn life_required(f: FieldMeta) -> FieldMeta {
    estimate(f).required_when(Condition::field_in(
        FixedAssetData::F.account,
        &estimated_values(),
    ))
}

/// The accounting policy's method of the one-off write-off (`assets.mnmaMethod`, НП(С)БО 7 п. 27)
/// on the card of library funds and low-value assets (111, 112): shown, never entered.
fn policy_method(f: FieldMeta) -> FieldMeta {
    f.visible_when(Condition::field_in(
        FixedAssetData::F.account,
        groups::ONE_OFF_ACCOUNTS,
    ))
}

/// The tax groups of ПКУ пп. 138.3.3, п. 138.3.4 ([`groups::TAX_GROUPS`]), each offered only for
/// the accounts of the card it fits ([`groups::group_fits`]: the groups of fixed assets for 10х,
/// 11х, the groups of intangible assets for 12х). One rule covers both the options of the field and
/// the rejection on save (`EnumValue::offered_when`).
fn tax_groups(name: &str, label: &str) -> FieldMeta {
    let mut f = FieldMeta::enumeration(name, label, &groups::tax_group_values());
    for g in groups::TAX_GROUPS {
        let accounts = groups::group_accounts(g);
        let refusal = format!(
            "Податкова група «{}» не відповідає рахунку обліку: вона для рахунків {} ({})",
            g.label,
            accounts.join(", "),
            group_norm(g)
        );
        f = f.with_value(g.code, |v| {
            v.offered_when(
                Condition::field_in(FixedAssetData::F.account, &accounts),
                &refusal,
            )
        });
    }
    f
}

/// The norm of a tax group: п. 138.3.4 ПКУ for the intangible assets, пп. 138.3.3 for the rest.
fn group_norm(g: &groups::TaxGroup) -> &'static str {
    match g.kind {
        groups::GroupKind::Intangible => "п. 138.3.4 ПКУ",
        groups::GroupKind::Tangible | groups::GroupKind::OneOff | groups::GroupKind::Land => {
            "пп. 138.3.3 ПКУ"
        }
    }
}

/// Depreciation in the accounting and tax records, on the card after «Підрозділ». The terms are
/// counts of months as entered (a negative or zero one is an error of the card,
/// `validate::check_data`), and the tax group is a code of [`groups::TAX_GROUPS`].
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct DepreciationFields {
    /// The method of the accounting policy, not of the card: the value the API shows
    /// (`Extension::values` of `crate::extensions::fixed_asset`), never stored.
    #[field(
        label = "Метод амортизації МНМА",
        read_only,
        computed,
        meta = policy_method,
        facet = DEPRECIATION,
        hint = "За обліковою політикою (розділ «Необоротні активи»): змінюється в політиці, а не в картці"
    )]
    pub mnma_method: Option<MnmaMethod>,
    #[field(key,
        label = "Метод амортизації",
        default_value(json!(Method::StraightLine.code())),
        meta = estimate,
        facet = DEPRECIATION
    )]
    pub method: Method,
    #[field(
        label = "Строк корисного використання, міс.",
        meta = life_required,
        facet = DEPRECIATION
    )]
    pub useful_life: Option<i64>,
    #[field(label = "Ліквідаційна вартість", meta = estimate, facet = DEPRECIATION)]
    pub residual_value: Option<Amount>,
    #[field(
        label = "Очікуваний обсяг продукції (робіт) за строк використання",
        hint = "Лише для виробничого методу",
        meta = estimate,
        facet = DEPRECIATION
    )]
    pub expected_output: Option<Qty>,
    /// The date of the decision (the administrative act) that changes the useful life, the residual
    /// value, the method or the expected output of an asset already depreciated. The new estimates
    /// apply from the month after its month (НП(С)БО 7 п. 23, 25, 28; НП(С)БО 8 п. 31). Never
    /// stored as such: the save writes it into the row of `estimateHistory`
    /// (`estimate_history::track`). Required when the estimates of an asset with depreciation
    /// accrued change (`estimate_history::check_change`).
    #[field(
        label = "Дата рішення про зміну оцінок",
        meta = estimate,
        facet = DEPRECIATION,
        hint = "Дата розпорядчого акта про новий строк, ліквідаційну вартість, метод чи обсяг продукції об'єкта, що вже амортизується: нові оцінки діють з місяця, наступного за місяцем рішення (НП(С)БО 7 п. 25, 28; НП(С)БО 8 п. 31). Обов'язкова, коли змінюються оцінки об'єкта, за яким уже нараховано амортизацію. У картці не зберігається: дата потрапляє до таблиці «Зміни параметрів амортизації»"
    )]
    pub estimate_decision_date: Option<Date>,
    #[field(
        label = "Податкова група (пп. 138.3.3, п. 138.3.4 ПКУ)",
        ctor = self::tax_groups,
        facet = TAX
    )]
    pub tax_group: String,
    #[field(
        label = "Метод амортизації (податковий облік)",
        ctor = enumeration(TAX_METHODS),
        hint = "Якщо не заповнено — як у бухгалтерському обліку",
        facet = TAX,
        derived(
            crate::extensions::fixed_asset::TAX_METHOD,
            &["method", "account", "taxGroup"]
        )
    )]
    pub tax_method: Option<Method>,
    #[field(
        label = "Строк корисного використання (податковий облік), міс.",
        hint = "Для основних засобів визначає пп. 138.3.3 ПКУ, програма заповнює сама: бухгалтерський строк, якщо він не менший за мінімальний строк податкової групи, інакше — мінімальний. Для НМА — не менше мінімального строку групи (п. 138.3.4 ПКУ); якщо не змінено вручну — як у бухгалтерському обліку",
        facet = TAX,
        derived(
            crate::extensions::fixed_asset::TAX_USEFUL_LIFE,
            &["usefulLife", "account", "taxGroup", "legalTermMonths"]
        )
    )]
    pub tax_useful_life: Option<i64>,
    #[field(
        label = "Ліквідаційна вартість (податковий облік)",
        hint = "Та сама, що в бухгалтерському обліку, програма заповнює сама: окремої податкової ліквідаційної вартості Податковий кодекс не встановлює — амортизацію розраховують за НП(С)БО (пп. 138.3.1 ПКУ, НП(С)БО 7 п. 4)",
        facet = TAX,
        derived(
            crate::extensions::fixed_asset::TAX_RESIDUAL_VALUE,
            &["residualValue", "account", "taxGroup"]
        )
    )]
    pub tax_residual_value: Option<Amount>,
    #[field(
        label = "Строк дії права за правовстановлюючим документом, міс.",
        hint = "Для НМА груп 1, 2, 3, 6: якщо документ строку не встановлює, податковий строк — від 24 до 120 місяців (п. 138.3.4 ПКУ)",
        facet = TAX
    )]
    pub legal_term_months: Option<i64>,
}

/// A row of the estimate history (`estimateHistory`, read-only): the estimates in effect from
/// `validFrom` (the original ones if blank). Written by the server
/// ([`crate::domain::estimates::Estimates::to_row`]).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct EstimateRow {
    #[field(
        label = "Діє з місяця",
        read_only,
        hint = "Порожньо — первісні параметри; зміна оцінок діє з місяця, наступного за місяцем рішення (НП(С)БО 7 п. 25, 28), виправлення податкових оцінок — з першого місяця без нарахування"
    )]
    pub valid_from: Option<Date>,
    #[field(label = "Дата рішення", read_only)]
    pub decided_on: Option<Date>,
    #[field(label = "Метод", read_only)]
    pub method: Option<Method>,
    #[field(label = "Строк, міс.", read_only)]
    pub useful_life: Option<i64>,
    #[field(label = "Ліквідаційна вартість", read_only)]
    pub residual_value: Option<Amount>,
    #[field(label = "Очікуваний обсяг продукції", read_only)]
    pub expected_output: Option<Qty>,
    #[field(
        label = "Метод (податковий облік)",
        ctor = enumeration(TAX_METHODS),
        read_only
    )]
    pub tax_method: Option<Method>,
    #[field(label = "Строк (податковий облік), міс.", read_only)]
    pub tax_useful_life: Option<i64>,
    #[field(label = "Ліквідаційна вартість (податковий облік)", read_only)]
    pub tax_residual_value: Option<Amount>,
}

/// A row of the depreciation cost address history (`expenseHistory`, read-only): the address in
/// effect from `validFrom` (the original one if blank). Written by the server
/// (`expense_history::track`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ExpenseRow {
    #[field(
        label = "Діє з місяця",
        read_only,
        hint = "Порожньо — первісна адреса; зміна діє з першого місяця, за який амортизацію ще не нараховано"
    )]
    pub valid_from: Option<Date>,
    #[field(
        label = "Рахунок витрат на амортизацію",
        read_only,
        meta = engine::assets::card::expense_address
    )]
    pub expense: Option<CostAddress>,
}

/// The table of the cost address history.
pub const EXPENSE_HISTORY_TABLE: TableId<ExpenseRow> =
    TableId::new(EXPENSE_HISTORY, || "Зміни рахунку витрат на амортизацію");

/// The key of the cost address history in the data of the card.
pub const EXPENSE_HISTORY: &str = "expenseHistory";

/// The table of the estimate history.
pub const HISTORY_TABLE: TableId<EstimateRow> =
    TableId::new(HISTORY, || "Зміни параметрів амортизації");
