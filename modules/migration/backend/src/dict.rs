//! Dictionaries of columns, values and taxes (data files `dict/*.yaml`) and the normalization of
//! headers, values and names.

use std::collections::HashMap;
use std::sync::LazyLock;

use engine::accounting::cash::BankAccountKind;
use engine::accounting::vat::VatRate;
use engine::core_catalogs::{ItemKind, Sex, WarehouseKind};
use engine::core_docs::EquityColumn;
use indexmap::IndexMap;
use serde::Deserialize;

use crate::model::{AssetMethodValue, ContractKindValue, Indicator, LegalKind, Level};

/// A field of a sheet kind. An unknown key is an error: in a YAML flow mapping, an unquoted label
/// or header with a comma splits into a stray key, and the header is never recognized (e.g. «Уцінки
/// у витратах, не покриті дооцінками»).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldDef {
    pub label: String,
    pub headers: Vec<String>,
    /// The format of the values for the help page (`text`, `code`, `date`, `amount`, `qty`,
    /// `integer`, `number`, `bool`, `iban`, `account`, `currency`, `unit`, `values:<dict>`;
    /// [`crate::help`]); the reading itself is done by the code of `run/lists.rs` and `sheet`.
    #[serde(default)]
    pub format: Option<String>,
    /// When the value is needed beyond the kind's `required`, or what else the help says.
    #[serde(default)]
    pub note: Option<String>,
}

/// A sheet kind of `columns.yaml`.
#[derive(Debug, Clone, Deserialize)]
pub struct KindDef {
    pub label: String,
    /// Fields that must be present; an entry `a|b` is satisfied by either field.
    pub required: Vec<String>,
    pub fields: IndexMap<String, FieldDef>,
    /// Where the accountant gets the table in BAS / 1С (the help page).
    #[serde(default)]
    pub export: Option<String>,
    /// An example row for the help page: field → value as written in the file.
    #[serde(default)]
    pub example: IndexMap<String, String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ColumnsFile {
    kinds: IndexMap<String, KindDef>,
}

#[derive(Debug, Deserialize)]
struct ValuesFile {
    booleans: IndexMap<String, Vec<String>>,
    legal_kinds: IndexMap<String, Vec<String>>,
    contract_kinds: IndexMap<String, Vec<String>>,
    item_kinds: IndexMap<String, Vec<String>>,
    vat_rates: IndexMap<String, Vec<String>>,
    warehouse_kinds: IndexMap<String, Vec<String>>,
    sexes: IndexMap<String, Vec<String>>,
    employment_types: IndexMap<String, Vec<String>>,
    asset_methods: IndexMap<String, Vec<String>>,
    bank_account_kinds: IndexMap<String, Vec<String>>,
    hryvnia: Vec<String>,
    unit_synonyms: IndexMap<String, Vec<String>>,
    subconto_kinds: IndexMap<String, Vec<String>>,
    equity_columns: IndexMap<String, Vec<String>>,
    indicators: IndexMap<String, Vec<String>>,
    foreign_currency_accounts: Vec<String>,
    nonresident_accounts: Vec<String>,
    vat_643_subaccounts: IndexMap<String, Vec<String>>,
    tax_groups_by_account: IndexMap<String, String>,
}

/// A tax of `taxes.yaml`.
#[derive(Debug, Clone, Deserialize)]
pub struct TaxDef {
    pub tax: String,
    /// The own tax of a ФОП that shares the account with `tax`.
    #[serde(default)]
    pub fop: Option<String>,
    /// Which of the two a ФОП gets for a text without a marker.
    #[serde(default)]
    pub fop_default: FopDefault,
    #[serde(default)]
    pub contains: Vec<String>,
    #[serde(default)]
    pub word: Vec<String>,
}

/// The tax of a ФОП for a text without an own or an employer marker (`taxes.yaml`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FopDefault {
    /// The own tax (`fop`).
    #[default]
    Own,
    /// The tax withheld as an employer (`tax`).
    Agent,
    /// The own tax on the general system, the employer's one on the single tax.
    OwnOnGeneral,
    /// Only the own tax exists for a ФОП (the single tax): no marker is needed.
    Only,
}

/// Markers of the own taxes of a ФОП and of the taxes he withholds as an employer.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct FopMarkers {
    #[serde(default)]
    pub own: Vec<String>,
    #[serde(default)]
    pub agent: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct TaxesFile {
    #[serde(default)]
    fop_markers: FopMarkers,
    taxes: Vec<TaxDef>,
}

/// Who pays the taxes of 641 / 642 / 65x for [`Dict::tax_of`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxPayer {
    /// A legal entity.
    Legal,
    /// A ФОП: on the general system or on the single tax.
    Fop { general: bool },
}

/// The tax of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxFound {
    pub code: String,
    /// The text of a ФОП had no marker: the tax is the default from `taxes.yaml`, and the
    /// accountant is warned.
    pub by_default: bool,
}

/// A value dictionary: normalized value → a value of a type ([`crate::model`], an enum of the
/// core's cards). The codes of the file are parsed when the dictionaries load; a code that is not a
/// value of the type is a startup problem ([`Dict::problems`]).
#[derive(Debug)]
pub struct ValueMap<T>(HashMap<String, T>);

impl<T> Default for ValueMap<T> {
    fn default() -> Self {
        ValueMap(HashMap::new())
    }
}

impl<T: Clone> ValueMap<T> {
    fn new(
        name: &str,
        src: &IndexMap<String, Vec<String>>,
        parse: impl Fn(&str) -> Option<T>,
        problems: &mut Vec<String>,
    ) -> Self {
        let mut m = HashMap::new();
        for (code, values) in src {
            let Some(value) = parse(code) else {
                problems.push(format!(
                    "dict/values.yaml: `{name}` has the code `{code}` that is not a value of its field"
                ));
                continue;
            };
            for v in values {
                m.entry(normalize_value(v)).or_insert_with(|| value.clone());
            }
        }
        ValueMap(m)
    }

    /// The value of a text of a file (`None` when the dictionary does not know it).
    pub fn get(&self, value: &str) -> Option<T> {
        self.0.get(&normalize_value(value)).cloned()
    }
}

/// The codes of a card field that this module does not own (a field another module adds to a core
/// card: its values are that module's data, checked by the card).
fn any_code(code: &str) -> Option<String> {
    Some(code.to_string())
}

/// All dictionaries.
pub struct Dict {
    pub kinds: IndexMap<String, KindDef>,
    /// Per kind: normalized header → field.
    headers: HashMap<String, HashMap<String, String>>,
    pub booleans: ValueMap<bool>,
    pub legal_kinds: ValueMap<LegalKind>,
    pub contract_kinds: ValueMap<ContractKindValue>,
    pub item_kinds: ValueMap<ItemKind>,
    pub vat_rates: ValueMap<VatRate>,
    pub warehouse_kinds: ValueMap<WarehouseKind>,
    pub sexes: ValueMap<Sex>,
    /// The codes of «Вид зайнятості» of the employee card (a field of the payroll module).
    pub employment_types: ValueMap<String>,
    pub asset_methods: ValueMap<AssetMethodValue>,
    pub bank_account_kinds: ValueMap<BankAccountKind>,
    pub hryvnia: Vec<String>,
    /// A text of a file → the name of our unit.
    pub unit_synonyms: ValueMap<String>,
    pub subconto_kinds: ValueMap<Level>,
    /// «Графа» of a row of the changes of equity → the column of form № 4.
    pub equity_columns: ValueMap<EquityColumn>,
    pub indicators: ValueMap<Indicator>,
    pub foreign_currency_accounts: Vec<String>,
    pub nonresident_accounts: Vec<String>,
    /// A BAS sub-account of 643 (a prefix of an account in a file) → the kind of the balance.
    pub vat_643_subaccounts: Vec<(String, engine::vat::balance_kind::Kind643)>,
    pub tax_groups_by_account: IndexMap<String, String>,
    pub taxes: Vec<TaxDef>,
    pub fop_markers: FopMarkers,
    /// Inconsistencies in the dictionary files: codes that are not values of their type, fields of
    /// `columns.yaml` that the code does not read (and the reverse) and the formats of the help.
    /// They are reported when the application is built ([`crate::check`]).
    pub problems: Vec<String>,
}

#[expect(
    clippy::panic,
    reason = "the dictionaries are files of the binary (`include_str!`); one that is not YAML of the shape is an error of the build, caught by the unit tests of this module"
)]
static DICT: LazyLock<Dict> = LazyLock::new(|| {
    // The files are part of the binary. A file that is not YAML of the expected shape is a
    // programming error caught by this module's unit tests; a code that does not agree with the
    // types is a startup error ([`Dict::problems`]).
    let columns: ColumnsFile = serde_yaml::from_str(include_str!("dict/columns.yaml"))
        .unwrap_or_else(|e| panic!("dict/columns.yaml: {e}"));
    let values: ValuesFile = serde_yaml::from_str(include_str!("dict/values.yaml"))
        .unwrap_or_else(|e| panic!("dict/values.yaml: {e}"));
    let taxes: TaxesFile = serde_yaml::from_str(include_str!("dict/taxes.yaml"))
        .unwrap_or_else(|e| panic!("dict/taxes.yaml: {e}"));
    let mut problems = crate::check::columns(&columns.kinds);
    let mut headers = HashMap::new();
    for (kind, def) in &columns.kinds {
        let mut m = HashMap::new();
        for (field, f) in &def.fields {
            for h in &f.headers {
                m.entry(normalize_header(h))
                    .or_insert_with(|| field.clone());
            }
        }
        headers.insert(kind.clone(), m);
    }
    let p = &mut problems;
    // saturate: a cell of the dictionary that is not a flag is not one of its values
    let booleans = ValueMap::new("booleans", &values.booleans, |c| c.parse::<bool>().ok(), p);
    let legal_kinds = ValueMap::new("legal_kinds", &values.legal_kinds, LegalKind::parse, p);
    let contract_kinds = ValueMap::new(
        "contract_kinds",
        &values.contract_kinds,
        ContractKindValue::parse,
        p,
    );
    let item_kinds = ValueMap::new("item_kinds", &values.item_kinds, ItemKind::parse, p);
    let vat_rates = ValueMap::new("vat_rates", &values.vat_rates, VatRate::parse, p);
    let warehouse_kinds = ValueMap::new(
        "warehouse_kinds",
        &values.warehouse_kinds,
        WarehouseKind::parse,
        p,
    );
    let sexes = ValueMap::new("sexes", &values.sexes, Sex::parse, p);
    let employment_types = ValueMap::new("employment_types", &values.employment_types, any_code, p);
    let asset_methods = ValueMap::new(
        "asset_methods",
        &values.asset_methods,
        AssetMethodValue::parse,
        p,
    );
    let bank_account_kinds = ValueMap::new(
        "bank_account_kinds",
        &values.bank_account_kinds,
        BankAccountKind::parse,
        p,
    );
    let unit_synonyms = ValueMap::new("unit_synonyms", &values.unit_synonyms, any_code, p);
    let subconto_kinds = ValueMap::new("subconto_kinds", &values.subconto_kinds, Level::parse, p);
    let equity_columns = ValueMap::new(
        "equity_columns",
        &values.equity_columns,
        EquityColumn::parse,
        p,
    );
    let indicators = ValueMap::new("indicators", &values.indicators, Indicator::parse, p);
    let mut vat_643_subaccounts = Vec::new();
    for (code, prefixes) in &values.vat_643_subaccounts {
        let Some(kind) = engine::vat::balance_kind::Kind643::ALL
            .into_iter()
            .find(|k| k.code() == code)
        else {
            problems.push(format!(
                "dict/values.yaml: `vat_643_subaccounts` has the code `{code}` that is not a kind of a balance of 643"
            ));
            continue;
        };
        vat_643_subaccounts.extend(prefixes.iter().map(|p| (p.clone(), kind)));
    }
    Dict {
        headers,
        kinds: columns.kinds,
        booleans,
        legal_kinds,
        contract_kinds,
        item_kinds,
        vat_rates,
        warehouse_kinds,
        sexes,
        employment_types,
        asset_methods,
        bank_account_kinds,
        hryvnia: values.hryvnia.iter().map(|v| normalize_value(v)).collect(),
        unit_synonyms,
        subconto_kinds,
        equity_columns,
        indicators,
        foreign_currency_accounts: values.foreign_currency_accounts,
        nonresident_accounts: values.nonresident_accounts,
        vat_643_subaccounts,
        tax_groups_by_account: values.tax_groups_by_account,
        taxes: taxes.taxes,
        fop_markers: taxes.fop_markers,
        problems,
    }
});

/// The dictionaries.
pub fn dict() -> &'static Dict {
    &DICT
}

/// The names of the `values.yaml` dictionaries that a field of `columns.yaml` may use in its format
/// (`values:<name>`).
pub const VALUE_DICTIONARIES: &[&str] = &[
    "booleans",
    "legal_kinds",
    "contract_kinds",
    "item_kinds",
    "vat_rates",
    "warehouse_kinds",
    "sexes",
    "employment_types",
    "asset_methods",
    "bank_account_kinds",
    "unit_synonyms",
    "subconto_kinds",
    "equity_columns",
    "indicators",
];

impl Dict {
    /// The field of a column header for a sheet kind.
    pub fn field_of(&self, kind: &str, header: &str) -> Option<&str> {
        self.headers
            .get(kind)?
            .get(&normalize_header(header))
            .map(String::as_str)
    }

    /// The label of a field of a sheet kind.
    pub fn field_label(&self, kind: &str, field: &str) -> Option<&str> {
        self.kinds
            .get(kind)?
            .fields
            .get(field)
            .map(|f| f.label.as_str())
    }

    /// Whether a header is a column of any kind.
    pub fn is_known_header(&self, header: &str) -> bool {
        let h = normalize_header(header);
        !h.is_empty() && self.headers.values().any(|m| m.contains_key(&h))
    }

    /// The kind of a balance on 643 by a BAS subaccount (the account of a file without dots).
    pub fn vat_643_kind(&self, account: &str) -> Option<engine::vat::balance_kind::Kind643> {
        self.vat_643_subaccounts
            .iter()
            .find(|(prefix, _)| account.starts_with(prefix.as_str()))
            .map(|(_, kind)| *kind)
    }

    /// A boolean value («Так», «Ні», «✓» …).
    pub fn boolean(&self, value: &str) -> Option<bool> {
        self.booleans.get(value)
    }

    /// Whether a currency value means the hryvnia.
    pub fn is_hryvnia(&self, value: &str) -> bool {
        self.hryvnia.contains(&normalize_value(value))
    }

    /// The tax named by the texts (a subconto value, then the account name; the first that names a
    /// tax wins), see `taxes.yaml`. For a ФОП the own and employer taxes share the accounts: the
    /// markers in all the texts choose between them.
    pub fn tax_of(&self, texts: &[&str], payer: TaxPayer) -> Option<TaxFound> {
        let lower: Vec<String> = texts
            .iter()
            .map(|t| t.to_lowercase().replace('ё', "е"))
            .collect();
        let def = lower.iter().find_map(|t| {
            let words: Vec<&str> = t
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .collect();
            self.taxes.iter().find(|d| {
                d.contains.iter().any(|p| t.contains(&p.to_lowercase()))
                    || d.word
                        .iter()
                        .any(|w| words.contains(&w.to_lowercase().as_str()))
            })
        })?;
        let (TaxPayer::Fop { general }, Some(own)) = (payer, &def.fop) else {
            return Some(TaxFound {
                code: def.tax.clone(),
                by_default: false,
            });
        };
        let marked = |list: &[String]| {
            lower
                .iter()
                .any(|t| list.iter().any(|m| t.contains(&m.to_lowercase())))
        };
        let (is_own, by_default) =
            if def.fop_default == FopDefault::Only || marked(&self.fop_markers.own) {
                (true, false)
            } else if marked(&self.fop_markers.agent) {
                (false, false)
            } else {
                let own_default = match def.fop_default {
                    FopDefault::Own | FopDefault::Only => true,
                    FopDefault::Agent => false,
                    FopDefault::OwnOnGeneral => general,
                };
                (own_default, true)
            };
        Some(TaxFound {
            code: if is_own { own.clone() } else { def.tax.clone() },
            by_default,
        })
    }
}

/// Header normalization: lower case, «ё» → «е», apostrophes unified, dots and quotes
/// dropped, spaces collapsed.
pub fn normalize_header(s: &str) -> String {
    let mapped: String = s
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            'ё' => Some('е'),
            '’' | 'ʼ' | '`' | '‘' => Some('\''),
            '.' | '"' | '«' | '»' | '“' | '”' | '„' => None,
            c if c.is_whitespace() => Some(' '),
            c => Some(c),
        })
        .collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Normalizes a value for the dictionaries, the same way as headers.
pub fn normalize_value(s: &str) -> String {
    normalize_header(s)
}

/// Full legal forms and their abbreviations, longest first.
const LEGAL_FORMS: &[(&str, &str)] = &[
    ("товариство з обмеженою відповідальністю", "тов"),
    ("товариство з додатковою відповідальністю", "тдв"),
    ("фізична особа - підприємець", "фоп"),
    ("фізична особа-підприємець", "фоп"),
    ("фізична особа підприємець", "фоп"),
    ("приватне акціонерне товариство", "прат"),
    ("публічне акціонерне товариство", "пат"),
    ("акціонерне товариство", "ат"),
    ("приватне підприємство", "пп"),
    ("общество с ограниченной ответственностью", "тов"),
    ("частное предприятие", "пп"),
    ("акционерное общество", "ат"),
    ("ооо", "тов"),
];

/// Normalized name for matching: lower case, quotes removed, spaces collapsed, full
/// legal forms replaced by their abbreviations. The order of words is kept: «Альфа-Сервіс ТОВ»
/// and «ТОВ «Альфа-Сервіс»» are different names.
pub fn normalize_name(s: &str) -> String {
    let lowered: String = s
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            'ё' => Some('е'),
            '«' | '»' | '"' | '“' | '”' | '„' | '\'' | '’' | 'ʼ' | '`' => None,
            c if c.is_whitespace() => Some(' '),
            c => Some(c),
        })
        .collect();
    let mut out = format!(
        " {} ",
        lowered.split_whitespace().collect::<Vec<_>>().join(" ")
    );
    for (full, short) in LEGAL_FORMS {
        out = out.replace(&format!(" {full} "), &format!(" {short} "));
    }
    out.trim().to_string()
}

thread_local! {
    /// Normalized names during one run (the database items are compared with every row of a file).
    static MEMO: std::cell::RefCell<HashMap<String, String>> =
        std::cell::RefCell::new(HashMap::new());
}

/// [`normalize_name`] memoized for the current run.
pub fn norm(s: &str) -> String {
    MEMO.with(|m| {
        if let Some(v) = m.borrow().get(s) {
            return v.clone();
        }
        let v = normalize_name(s);
        m.borrow_mut().insert(s.to_string(), v.clone());
        v
    })
}

/// Forgets the memoized names (at the start of a run).
pub fn norm_reset() {
    MEMO.with(|m| m.borrow_mut().clear());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionaries_load() {
        let d = dict();
        assert!(d.kinds.contains_key("counterparties"));
        assert_eq!(d.field_of("counterparties", "Код за ЄДРПОУ"), Some("code"));
        assert_eq!(
            d.field_of("counterparties", "Юр./фіз. особа"),
            Some("legalKind")
        );
        assert_eq!(
            d.field_of("fixed_assets", "Строк корисного використання (міс.)"),
            Some("usefulLife")
        );
        assert_eq!(d.boolean("Так"), Some(true));
        assert_eq!(d.boolean("✓"), Some(true));
        assert_eq!(d.boolean("Нет"), Some(false));
        assert_eq!(d.vat_rates.get("Звільнено"), Some(VatRate::Exempt));
        assert_eq!(d.vat_rates.get("Без ПДВ"), Some(VatRate::Exempt));
        assert_eq!(d.vat_rates.get("Не ПДВ"), Some(VatRate::NotObject));
        assert_eq!(d.vat_rates.get("Не є об'єктом"), Some(VatRate::NotObject));
        assert_eq!(d.vat_rates.get("20%"), Some(VatRate::Twenty));
        assert_eq!(
            d.subconto_kinds.get("Склади"),
            Some(Level::Kind(crate::model::SubcontoKind::Warehouse))
        );
        assert!(d.is_hryvnia("грн"));
    }

    #[test]
    fn taxes_by_name() {
        let d = dict();
        let legal = |t: &str| d.tax_of(&[t], TaxPayer::Legal).map(|f| f.code);
        assert_eq!(legal("Розрахунки з ПДФО").as_deref(), Some("pdfo"));
        assert_eq!(
            legal("Розрахунки з військового збору").as_deref(),
            Some("military_levy")
        );
        assert_eq!(legal("ЄСВ").as_deref(), Some("esv"));
        assert_eq!(legal("Інші податки"), None);
        // «вз» is a whole word only
        assert_eq!(legal("Інші взаєморозрахунки"), None);
        // The subconto value has priority over the account name.
        assert_eq!(
            d.tax_of(&["Військовий збір", "Розрахунки з ПДФО"], TaxPayer::Legal)
                .map(|f| f.code)
                .as_deref(),
            Some("military_levy")
        );
    }

    /// The own taxes of a ФОП and the taxes the ФОП withholds from employees share 641, 642 and
    /// 651: a marker chooses, otherwise the `taxes.yaml` default applies.
    #[test]
    fn taxes_of_a_fop() {
        let d = dict();
        let single = TaxPayer::Fop { general: false };
        let general = TaxPayer::Fop { general: true };
        let found = |t: &[&str], p| d.tax_of(t, p).map(|f| (f.code, f.by_default));
        let own = |c: &str| Some((c.to_string(), false));
        let agent = own;
        let default = |c: &str| Some((c.to_string(), true));
        assert_eq!(found(&["Єдиний податок"], single), own("single_tax_fop"));
        assert_eq!(found(&["ЄСВ за себе"], single), own("esv_self"));
        assert_eq!(found(&["ЄСВ працівників"], single), agent("esv"));
        assert_eq!(found(&["ЄСВ"], single), default("esv_self"));
        assert_eq!(
            found(
                &["Військовий збір", "Розрахунки з військового збору ФОП"],
                single
            ),
            own("military_levy_fop")
        );
        assert_eq!(
            found(&["Військовий збір"], single),
            default("military_levy_fop")
        );
        assert_eq!(
            found(&["ВЗ з заробітної плати"], single),
            agent("military_levy")
        );
        // On the single tax a ФОП pays no ПДФО on his business income (пп. 2 п. 297.1 ПКУ).
        assert_eq!(found(&["ПДФО"], single), default("pdfo"));
        assert_eq!(found(&["ПДФО"], general), default("pdfo_fop"));
        assert_eq!(found(&["ПДФО працівників"], general), agent("pdfo"));
        assert_eq!(found(&["ПДВ"], single), Some(("vat".to_string(), false)));
    }

    #[test]
    fn names_are_normalized() {
        for (a, b) in [
            ("ТОВ «Альфа-Сервіс»", "тов альфа-сервіс"),
            ("ТОВ \"Гамма-Трейд\"", "тов гамма-трейд"),
            (
                "Товариство з обмеженою відповідальністю «Альфа»",
                "тов альфа",
            ),
            ("Фізична особа - підприємець  Мельник", "фоп мельник"),
            ("Фізична особа-підприємець Мельник", "фоп мельник"),
            ("Приватне підприємство «Віра»", "пп віра"),
            ("ООО «Ёлка»", "тов елка"),
            ("Альфа-Сервіс ТОВ", "альфа-сервіс тов"),
        ] {
            assert_eq!(normalize_name(a), b, "{a}");
        }
        assert_ne!(
            normalize_name("Альфа-Сервіс ТОВ"),
            normalize_name("ТОВ «Альфа-Сервіс»")
        );
    }

    #[test]
    fn headers_are_normalized() {
        assert_eq!(normalize_header(" Од. виміру "), "од виміру");
        assert_eq!(normalize_header("Ім’я"), "ім'я");
        assert_eq!(normalize_header("Юр./фіз.  особа"), "юр/фіз особа");
    }
}
