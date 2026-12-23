//! The sections of the client: their visibility for an organization profile and their content, that
//! is, the document journals, catalogs, reports and processors placed by the modules (`Placement`)
//! or by the default layout. The engine's own sections, processors and default layout are in
//! [`crate::accounting::sections`]; a module may register more sections.
//!
//! The content of a section is defined on the backend (`meta.sections {org, all?}`), so a new
//! document type of a module appears in its section without changes in the Flutter client.
//!
//! **Permissions**: the menu shows what the caller may see (a journal or a catalog with `READ`, a
//! report with `RUN`, a processor with `VIEW`), in `all` mode too. A section with no items left
//! disappears together with its Alt number, and a journal without `CREATE` has `create: false`.
//! Without a session the menu is complete («Система»).
//!
//! **Profile.** Visibility is computed over the organization profile
//! ([`crate::ReadCtx::org_profile`]): the data of its `organization` card plus the derived fields
//! that the layer above adds through profile hooks ([`crate::AppBuilder::org_profile_hook`]: the
//! kind of an organization that has none, the defaults of the profile flags, the Дія Сіті status).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::app::App;
use crate::meta::Placement;

pub use super::workspace::{Action, SectionRef, SignalInfo, Workspace, WorkspaceAction};

// An organization profile fact that an applicability condition names. One closed list serves the
// whole program (the menu, «Довідники», the fields, the closing steps, the accounting policy, the
// regulated forms) and the process map of the tests (`appliesTo`, generated from
// [`ProfileFlag::ALL`]). A name that is not in the list does not compile; a condition «равно
// значенню» is a separate flag (`fop`, `singleTax3`, `fullStatements`), so the meaning of every
// flag is defined once, by the profile on a date ([`ProfileFacts`],
// `engine::tax_profile::ProfileOn`).
/// A flag of the profile of an organization.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum ProfileFlag {
    // A sole proprietor (`organization.kind = FOP`); the code is `entrepreneur` (not `fop`: a flag
    // code is never a module code).
    #[serde(rename = "entrepreneur")]
    Fop,
    // The general tax system on the date (`taxSystem = GENERAL`).
    GeneralSystem,
    // The single tax of the 1st group on the date (пп. 1 п. 291.4 ПКУ).
    SingleTax1,
    // The single tax of the 2nd group on the date (пп. 2 п. 291.4 ПКУ).
    SingleTax2,
    // The single tax of the 3rd group on the date (пп. 3 п. 291.4 ПКУ).
    SingleTax3,
    // A VAT payer on the date (registered in the register of VAT payers, ст. 183 ПКУ).
    VatPayer,
    // A resident of Дія Сіті on the date (Закон № 1667-IX ст. 5).
    DiiaCityResident,
    // «Є запаси і товари» of the card.
    HasInventory,
    // «Є власне виробництво» of the card.
    HasProduction,
    // «Є роздрібна торгівля» of the card.
    HasRetail,
    // «Є наймані працівники» of the card.
    HasEmployees,
    // «Є операції в іноземній валюті» of the card.
    HasForeignCurrency,
    // «Є основні засоби і НМА» of the card.
    HasFixedAssets,
    // «Є транспорт» of the card («Транспорт і ПММ»).
    HasTransport,
    // «Є комісія або давальницька сировина» of the card (only in the card, not in the
    // wizard).
    HasConsignment,
    // The full set of the financial statements, forms № 1–5 (`reportingFramework = FULL`,
    // НП(С)БО 1).
    FullStatements,
    // Some edition of the accounting policy allows negative stock (`allowNegativeStock`): the
    // tiles of the negative balances count something only then.
    NegativeStockAllowed,
}

/// Where a [`ProfileFlag`] value comes from. Calculations, postings and closing steps read only
/// dated flags; an undated card flag only shows and hides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlagSource {
    /// A fact about the organization that does not change (whether it is a legal or a natural
    /// person).
    Kind,
    /// The dated tax status (the timeline of «Податковий статус», the register of Дія Сіті).
    Dated,
    /// A flag of the card without a date: what the organization does («Є наймані працівники»).
    Card,
    /// A choice of the accounting policy (some edition of it): shows and hides only.
    Policy,
}

impl ProfileFlag {
    /// Every flag, in the order of the list.
    pub const ALL: [ProfileFlag; 17] = [
        ProfileFlag::Fop,
        ProfileFlag::GeneralSystem,
        ProfileFlag::SingleTax1,
        ProfileFlag::SingleTax2,
        ProfileFlag::SingleTax3,
        ProfileFlag::VatPayer,
        ProfileFlag::DiiaCityResident,
        ProfileFlag::HasInventory,
        ProfileFlag::HasProduction,
        ProfileFlag::HasRetail,
        ProfileFlag::HasEmployees,
        ProfileFlag::HasForeignCurrency,
        ProfileFlag::HasFixedAssets,
        ProfileFlag::HasTransport,
        ProfileFlag::HasConsignment,
        ProfileFlag::FullStatements,
        ProfileFlag::NegativeStockAllowed,
    ];

    /// The flag's code (`vatPayer`): its name in the API and in `appliesTo` of the process map.
    pub const fn code(self) -> &'static str {
        match self {
            ProfileFlag::Fop => "entrepreneur",
            ProfileFlag::GeneralSystem => "generalSystem",
            ProfileFlag::SingleTax1 => "singleTax1",
            ProfileFlag::SingleTax2 => "singleTax2",
            ProfileFlag::SingleTax3 => "singleTax3",
            ProfileFlag::VatPayer => "vatPayer",
            ProfileFlag::DiiaCityResident => "diiaCityResident",
            ProfileFlag::HasInventory => "hasInventory",
            ProfileFlag::HasProduction => "hasProduction",
            ProfileFlag::HasRetail => "hasRetail",
            ProfileFlag::HasEmployees => "hasEmployees",
            ProfileFlag::HasForeignCurrency => "hasForeignCurrency",
            ProfileFlag::HasFixedAssets => "hasFixedAssets",
            ProfileFlag::HasTransport => "hasTransport",
            ProfileFlag::HasConsignment => "hasConsignment",
            ProfileFlag::FullStatements => "fullStatements",
            ProfileFlag::NegativeStockAllowed => "negativeStockAllowed",
        }
    }

    /// The flag with code `code`, or `None` if there is none.
    pub fn of_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.code() == code)
    }

    /// What the flag means, in the accountant's words («платник ПДВ», «є наймані працівники»): the
    /// reason a condition fails and the hint on what to switch on.
    pub const fn label(self) -> &'static str {
        match self {
            ProfileFlag::Fop => "фізична особа — підприємець",
            ProfileFlag::GeneralSystem => "загальна система оподаткування",
            ProfileFlag::SingleTax1 => "єдиний податок, група 1",
            ProfileFlag::SingleTax2 => "єдиний податок, група 2",
            ProfileFlag::SingleTax3 => "єдиний податок, група 3",
            ProfileFlag::VatPayer => "платник ПДВ",
            ProfileFlag::DiiaCityResident => "резидент Дія Сіті",
            ProfileFlag::HasInventory => "є запаси і товари",
            ProfileFlag::HasProduction => "є власне виробництво",
            ProfileFlag::HasRetail => "є роздрібна торгівля",
            ProfileFlag::HasEmployees => "є наймані працівники",
            ProfileFlag::HasForeignCurrency => "є операції в іноземній валюті",
            ProfileFlag::HasFixedAssets => "є основні засоби і НМА",
            ProfileFlag::HasTransport => "є транспорт",
            ProfileFlag::HasConsignment => "є комісія або давальницька сировина",
            ProfileFlag::FullStatements => "повна фінансова звітність (форми № 1–5)",
            ProfileFlag::NegativeStockAllowed => "облікова політика дозволяє від'ємні залишки",
        }
    }

    /// Where the value of the flag comes from.
    pub const fn source(self) -> FlagSource {
        match self {
            ProfileFlag::Fop => FlagSource::Kind,
            ProfileFlag::GeneralSystem
            | ProfileFlag::SingleTax1
            | ProfileFlag::SingleTax2
            | ProfileFlag::SingleTax3
            | ProfileFlag::VatPayer
            | ProfileFlag::DiiaCityResident => FlagSource::Dated,
            ProfileFlag::HasInventory
            | ProfileFlag::HasProduction
            | ProfileFlag::HasRetail
            | ProfileFlag::HasEmployees
            | ProfileFlag::HasForeignCurrency
            | ProfileFlag::HasFixedAssets
            | ProfileFlag::HasTransport
            | ProfileFlag::HasConsignment
            | ProfileFlag::FullStatements => FlagSource::Card,
            ProfileFlag::NegativeStockAllowed => FlagSource::Policy,
        }
    }

    /// How the accountant switches the flag on (an action that a card change would make applicable
    /// gets a hint on what to switch on): a card flag with its checkbox, the tax status with the
    /// document «Податковий статус», the kind of person never.
    pub fn how_to_switch_on(self) -> Option<String> {
        match self.source() {
            FlagSource::Kind => None,
            FlagSource::Policy => {
                Some("увімкніть в обліковій політиці: «Дозволити від'ємні залишки»".to_string())
            }
            FlagSource::Dated if self == ProfileFlag::DiiaCityResident => {
                Some("змінюється записом статусу резидента Дія Сіті".to_string())
            }
            FlagSource::Dated => Some("змінюється документом «Податковий статус»".to_string()),
            FlagSource::Card if self == ProfileFlag::FullStatements => Some(
                "увімкніть у картці організації: «Склад фінансової звітності» — повна".to_string(),
            ),
            FlagSource::Card => self
                .card_label()
                .map(|l| format!("увімкніть у картці організації: «{l}»")),
        }
    }

    /// The label of a card flag's checkbox («Є наймані працівники»), or `None` if the flag is not a
    /// card checkbox.
    pub const fn card_label(self) -> Option<&'static str> {
        match self {
            ProfileFlag::HasInventory => Some("Є запаси і товари"),
            ProfileFlag::HasProduction => Some("Є власне виробництво"),
            ProfileFlag::HasRetail => Some("Є роздрібна торгівля"),
            ProfileFlag::HasEmployees => Some("Є наймані працівники"),
            ProfileFlag::HasForeignCurrency => Some("Є операції в іноземній валюті"),
            ProfileFlag::HasFixedAssets => Some("Є основні засоби і НМА"),
            ProfileFlag::HasTransport => Some("Є транспорт"),
            ProfileFlag::HasConsignment => Some("Є комісія або давальницька сировина"),
            ProfileFlag::Fop
            | ProfileFlag::GeneralSystem
            | ProfileFlag::SingleTax1
            | ProfileFlag::SingleTax2
            | ProfileFlag::SingleTax3
            | ProfileFlag::VatPayer
            | ProfileFlag::DiiaCityResident
            | ProfileFlag::FullStatements
            | ProfileFlag::NegativeStockAllowed => None,
        }
    }
}

impl std::fmt::Display for ProfileFlag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

/// The organization profile facts on a date that applicability conditions read. The trait is
/// sealed: only the core's timeline profile implements it (`engine::tax_profile::ProfileOn`, built
/// by `profile_on(ctx, org, date)`), so a module cannot make its own profile and no surface can
/// read the card as of «today» instead of the status on the relevant date.
pub trait ProfileFacts: private::Sealed {
    /// Whether the flag holds for the organization on [`ProfileFacts::on`].
    fn holds(&self, flag: ProfileFlag) -> bool;
    /// The date of the profile.
    fn on(&self) -> chrono::NaiveDate;
    /// Whether the organization is a micro-enterprise or a non-entrepreneurial society (which files
    /// the statements of a micro-enterprise; НП(С)БО 25 розд. I п. 7). `None` if the profile does
    /// not say, as for a profile on a date, where the category of a year comes from the provider
    /// (`year_frame::category::of_year`). The wizard draft does say it: the typical value of an
    /// option that the law makes mandatory for every enterprise except a micro one (the vacation
    /// reserve) reads it.
    fn micro(&self) -> Option<bool> {
        None
    }
}

/// The facts of a profile as the trait object a condition reads (a coercion, not an `as`).
pub fn facts<P: ProfileFacts>(p: &P) -> &dyn ProfileFacts {
    p
}

pub(crate) mod private {
    /// Seals [`super::ProfileFacts`]: only a type of the engine implements it.
    pub trait Sealed {}
}

// An applicability condition over an organization profile. There is no «always»: a module object
// without its own condition takes its module's applicability ([`crate::Manifest::applies`] /
// `applies_to_all`), and an object's condition only narrows it (inherited by the one rule
// [`crate::App::applicability`]). The example is on [`Visibility::holds`] (the doc comment here is
// the API schema)
/// A condition over the profile of an organization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Visibility {
    // A profile flag holds.
    Flag { name: ProfileFlag },
    // The condition is false.
    Not { of: Box<Visibility> },
    // Every condition holds.
    All { of: Vec<Visibility> },
    // At least one condition holds.
    Any { of: Vec<Visibility> },
}

impl Visibility {
    /// The flag `flag` holds.
    pub const fn flag(flag: ProfileFlag) -> Self {
        Visibility::Flag { name: flag }
    }
    #[expect(
        clippy::should_implement_trait,
        reason = "`not` builds a condition of visibility, it is not the `!` of a value"
    )]
    pub fn not(self) -> Self {
        Visibility::Not { of: Box::new(self) }
    }
    pub fn all(of: impl IntoIterator<Item = Visibility>) -> Self {
        Visibility::All {
            of: of.into_iter().collect(),
        }
    }
    pub fn any(of: impl IntoIterator<Item = Visibility>) -> Self {
        Visibility::Any {
            of: of.into_iter().collect(),
        }
    }
    /// «Not ФОП», the most common condition (a ФОП does not keep accounting under Закон 996-XIV,
    /// ст. 2: the law applies to legal entities).
    pub fn legal_entity() -> Self {
        Visibility::flag(ProfileFlag::Fop).not()
    }
    /// A ФОП.
    pub fn fop() -> Self {
        Visibility::flag(ProfileFlag::Fop)
    }
    /// A payer of the single tax of any group on the date (пп. 1–3 п. 291.4 ПКУ).
    pub fn single_tax() -> Self {
        Visibility::any([
            Visibility::flag(ProfileFlag::SingleTax1),
            Visibility::flag(ProfileFlag::SingleTax2),
            Visibility::flag(ProfileFlag::SingleTax3),
        ])
    }

    /// The condition in words for the accountant: why an object does not apply («платник ПДВ», «не
    /// фізична особа — підприємець», «є роздрібна торгівля або є запаси і товари»).
    pub fn describe(&self) -> String {
        match self {
            Visibility::Flag { name } => name.label().to_string(),
            Visibility::Not { of } => {
                if matches!(
                    of.as_ref(),
                    Visibility::Flag {
                        name: ProfileFlag::Fop
                    }
                ) {
                    "юридична особа".to_string()
                } else {
                    format!("не {}", of.describe())
                }
            }
            Visibility::All { of } => of
                .iter()
                .map(Visibility::describe)
                .collect::<Vec<_>>()
                .join(", "),
            Visibility::Any { of } => of
                .iter()
                .map(Visibility::describe)
                .collect::<Vec<_>>()
                .join(" або "),
        }
    }

    /// Whether the condition holds for the profile.
    ///
    /// ```ignore
    /// // a ФОП of the 2nd group, no VAT payer
    /// let v = Visibility::all([Visibility::flag(ProfileFlag::HasProduction), Visibility::legal_entity()]);
    /// assert!(!v.holds(&profile));
    /// ```
    pub fn holds(&self, p: &dyn ProfileFacts) -> bool {
        self.holds_by(&|f| p.holds(f))
    }

    /// Whether the condition holds when each flag's value is `flag(f)`.
    pub(crate) fn holds_by(&self, flag: &dyn Fn(ProfileFlag) -> bool) -> bool {
        match self {
            Visibility::Flag { name } => flag(*name),
            Visibility::Not { of } => !of.holds_by(flag),
            Visibility::All { of } => of.iter().all(|v| v.holds_by(flag)),
            Visibility::Any { of } => of.iter().any(|v| v.holds_by(flag)),
        }
    }

    /// The flags the condition names, each once, in the order of [`ProfileFlag::ALL`].
    pub fn flags(&self) -> Vec<ProfileFlag> {
        let mut out = std::collections::BTreeSet::new();
        self.collect_flags(&mut out);
        out.into_iter().collect()
    }

    fn collect_flags(&self, out: &mut std::collections::BTreeSet<ProfileFlag>) {
        match self {
            Visibility::Flag { name } => {
                out.insert(*name);
            }
            Visibility::Not { of } => of.collect_flags(out),
            Visibility::All { of } | Visibility::Any { of } => {
                of.iter().for_each(|v| v.collect_flags(out));
            }
        }
    }

    /// Whether the condition reads only flags from the given sources (a closing step depends on the
    /// dated status and the kind of person, not on a card flag).
    pub fn reads_only(&self, sources: &[FlagSource]) -> bool {
        self.flags().iter().all(|f| sources.contains(&f.source()))
    }

    /// The flags of the card that would make the condition hold when switched on, the others
    /// kept (the hint what to switch on); empty when no such switch makes it hold.
    pub fn card_switches(&self, p: &dyn ProfileFacts) -> Vec<ProfileFlag> {
        let card: Vec<ProfileFlag> = self
            .flags()
            .into_iter()
            .filter(|f| f.source() == FlagSource::Card && !p.holds(*f))
            .collect();
        if card.is_empty() {
            return Vec::new();
        }
        let on = |f: ProfileFlag| card.contains(&f) || p.holds(f);
        if !self.holds_by(&on) {
            return Vec::new();
        }
        // Keep as few as possible: drop each switch the condition holds without.
        let mut need = card.clone();
        for f in card {
            let without = |g: ProfileFlag| g != f && (need.contains(&g) || p.holds(g));
            if self.holds_by(&without) {
                need.retain(|g| *g != f);
            }
        }
        need
    }
}

/// The key of the organization kind (`OrganizationData::kind`).
const KIND: &str = "kind";

/// The organization kind code of a ФОП (`OrgKind::Fop`).
const FOP: &str = "FOP";

/// The profile of an organization used by [`Visibility`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OrgProfile {
    data: Map<String, Value>,
}

impl OrgProfile {
    /// A profile of exactly these fields (no derived fields: see
    /// [`crate::ReadCtx::org_profile`] for the profile of a stored organization).
    pub fn from_data(data: &Map<String, Value>) -> Self {
        OrgProfile { data: data.clone() }
    }

    /// The fields of the profile.
    pub fn data(&self) -> &Map<String, Value> {
        &self.data
    }

    /// Sets a derived flag that is not part of the organization data.
    pub fn with_flag(mut self, name: &str, value: bool) -> Self {
        self.data.insert(name.into(), json!(value));
        self
    }

    /// A boolean field (false when absent and without a default). A stored card's flags are read
    /// strictly and written as JSON `true` / `false` when its profile is built
    /// ([`crate::ReadCtx::org_profile_of`]); a profile built from given fields
    /// ([`OrgProfile::from_data`], [`OrgProfile::with_flag`]) holds the code's own `json!(bool)`.
    /// So a flag is set only by exactly `true`.
    pub fn flag(&self, name: &str) -> bool {
        self.data.get(name) == Some(&Value::Bool(true))
    }

    /// A field value (`null` when absent).
    pub fn value(&self, name: &str) -> Value {
        // saturate: a section without the value has none (null)
        self.data.get(name).cloned().unwrap_or(Value::Null)
    }

    /// Whether the organization is a ФОП (`kind`, a code of its list checked when the profile of
    /// a stored card is built).
    pub fn is_fop(&self) -> bool {
        self.data.get(KIND) == Some(&Value::String(FOP.into()))
    }
}

impl crate::ctx::ReadCtx<'_> {
    /// The profile of an organization item: its data with the derived fields of the profile
    /// hooks ([`crate::AppBuilder::org_profile_hook`], in registration order).
    pub fn org_profile_of(
        &self,
        org: &crate::catalog::CatalogItem,
    ) -> crate::error::Result<OrgProfile> {
        let mut data = org.data.clone();
        for hook in self.app().org_profile_hooks() {
            hook(self, org, &mut data)?;
        }
        // The flags and the kind that the profile reports are read once here, strictly: a damaged
        // card flag is an error naming its label, not «ні» for every section and rule that asks
        // [`OrgProfile::flag`]; a flag is kept as JSON `true` / `false` (removed if blank), the
        // kind and every other enum as a code from its list (an unknown one is an error, not a
        // legal entity for [`OrgProfile::is_fop`]).
        if let Some(meta) = self.app().catalog_meta(&org.catalog_type) {
            for f in &meta.fields {
                let v = data.get(&f.name);
                if matches!(f.kind, crate::meta::FieldKind::Bool) {
                    match crate::fields::value::boolean(&f.name, &f.label, v)? {
                        Some(b) => data.insert(f.name.clone(), Value::Bool(b)),
                        None => data.shift_remove(&f.name),
                    };
                } else if matches!(f.kind, crate::meta::FieldKind::Enum) {
                    let code = crate::fields::value::text(&f.name, &f.label, v)?;
                    let known = |c: &str| {
                        f.enum_values
                            .as_ref()
                            .is_some_and(|vs| vs.iter().any(|e| e.value == c))
                    };
                    match code {
                        Some(c) if known(c.trim()) => {
                            data.insert(f.name.clone(), Value::String(c.trim().to_string()))
                        }
                        Some(c) => {
                            return Err(crate::error::Error::field(
                                &f.name,
                                format!("Поле «{}»: недопустиме значення «{c}»", f.label),
                            ));
                        }
                        None => data.shift_remove(&f.name),
                    };
                }
            }
        }
        // Flags derived by the hooks (not card flags: the Дія Сіті status, the policy) are read the
        // same way: a hook that left anything other than a boolean is an error naming the flag, not
        // «ні» for [`OrgProfile::flag`].
        let card = self.app().catalog_meta(&org.catalog_type);
        for flag in ProfileFlag::ALL {
            let name = flag.code();
            if card.is_some_and(|m| m.fields.iter().any(|f| f.name == name)) {
                continue;
            }
            match crate::fields::value::boolean(name, flag.label(), data.get(name))? {
                Some(b) => data.insert(name.to_string(), Value::Bool(b)),
                None => data.shift_remove(name),
            };
        }
        Ok(OrgProfile { data })
    }

    /// The profile of organization `org` on `date` that applicability reads: the dated tax status
    /// and the flags of its card, as the accounting core provides them (`None` if there is no such
    /// organization or the application has no core).
    pub fn profile_facts(
        &self,
        org: &kernel::Id,
        date: chrono::NaiveDate,
    ) -> crate::error::Result<Option<Box<dyn ProfileFacts>>> {
        match self.app().profile_on_hook() {
            Some(hook) => hook(self, org, date),
            None => Ok(None),
        }
    }

    /// The profile of a stored organization (`None` if there is no such item).
    pub fn org_profile(&self, org: &kernel::Id) -> crate::error::Result<Option<OrgProfile>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "org_profile");
        // The card through the classified read (`verdict::capture`): the card of the organization.
        match crate::posting::BoundedReads::catalog_item_opt(self, org)? {
            Some(item) => self.org_profile_of(&item).map(Some),
            None => Ok(None),
        }
    }
}

/// The accounting area (облікова ділянка) of a section, declared by its owner. The client draws
/// each area in its own colour (the server gives the meaning, not the colour) and uses its neutral
/// accent for an area it does not know.
// `SectionMeta::accent`; the areas correspond to the `DsColors` roles of the client's design
// system, and the server gives the meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AccountingArea {
    /// «Загальне»: the start of the work («Головне»).
    General,
    /// «Гроші»: bank and cash.
    Money,
    /// «Продаж».
    Sales,
    /// «Закупівля».
    Purchases,
    /// «Майно й запаси»: stock, production, retail, fixed and intangible assets.
    Stock,
    /// «Люди»: personnel and payroll.
    People,
    /// «Податки»: the taxes that have a separate section (VAT, local taxes).
    Taxes,
    /// «Звітність»: reporting and the closing of a period.
    Reporting,
    /// «Службові»: catalogs and administration.
    Service,
}

/// A client section.
///
/// Every section names its accounting area and describes it in one line (`summary`, the line under
/// the title of the section's workplace): [`SectionMeta::new`] requires both, so a section without
/// one does not compile.
///
/// ```compile_fail
/// use engine::{AccountingArea, SectionMeta};
/// let s = SectionMeta::new("x", "Розділ", "folder", 10, "x", AccountingArea::General);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SectionMeta {
    pub code: String,
    pub label: String,
    /// Material icon name.
    pub icon: String,
    /// The accounting area of the section (the client chooses its colour).
    pub accent: AccountingArea,
    pub order: u32,
    /// Page of «Можливості програми»: the `id` of its front matter (`engine/docs/help/index.yaml`),
    /// opened by the client as `/help/<help>` (`GET /help/<help>.md`).
    pub help: String,
    pub visible: Option<Visibility>,
    /// Text shown for a hidden section in the «Показати всі розділи» mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_hint: Option<String>,
    /// What the accounting area of the section is, in one line for the accountant («Реалізація
    /// товарів і послуг, рахунки покупцям, …»): `workspace.summary` of `meta.sections`.
    #[serde(default)]
    pub summary: String,
}

impl SectionMeta {
    /// Creates section `code` with its label, icon, menu position (`order`), «Можливості програми»
    /// page (`help`), accounting area (`accent`) and the line describing the area (`summary`).
    pub fn new(
        code: &str,
        label: &str,
        icon: &str,
        order: u32,
        help: &str,
        accent: AccountingArea,
        summary: &str,
    ) -> Self {
        SectionMeta {
            code: code.to_string(),
            label: label.to_string(),
            icon: icon.to_string(),
            accent,
            order,
            help: help.to_string(),
            visible: None,
            hidden_hint: None,
            summary: summary.to_string(),
        }
    }
    pub fn visible(mut self, visible: Visibility) -> Self {
        self.visible = Some(visible);
        self
    }
    pub fn hidden_hint(mut self, hint: &str) -> Self {
        self.hidden_hint = Some(hint.to_string());
        self
    }
}

/// A processor (обробка) or special screen placed in a section: opened by a client `route`
/// and/or run as an RPC `method` with `{org}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProcessorMeta {
    pub code: String,
    pub label: String,
    pub section: String,
    /// `processors` (default) or `regulatory`.
    pub group: String,
    pub order: u32,
    /// Client route (`/vat?tab=registry`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// RPC method the processor runs.
    // `App::build` drops a processor whose method is not registered in the application (its module
    // is not part of the build).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    // The screen shows the client's working period (a month, or its quarter or year): a target can
    // open it on a month (`Target::Processor {period}`), and the client takes that month as its
    // working period. A target with a month does not exist for a processor without this flag
    // (`ui.target.resolve`). A plain comment, because the doc is the description in `rpc.discover`,
    // within the budget of `api.module meta`.
    /// A target may name its month.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_month: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<Visibility>,
    // Written only by the verb that registers the object (crate-private), read with `module()`; a
    // plain comment, not a doc one: the doc of a field is its description in `rpc.discover`.
    /// Module that registered the processor.
    #[serde(default)]
    pub(crate) module: String,
    /// The processor's commands (`run` is its `method`).
    // Filled by `App::build` ([`crate::actions::resolve`]); published as `actions` of the section
    // item.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<crate::meta::CommandMeta>,
    // What the section bricks take of the processor (`ProcessorMeta::restricted`,
    // `restricted_run`); not serialized, so not in `rpc.discover`.
    #[serde(skip)]
    pub(crate) grant: ProcessorGrant,
    // Whether the item keeps its section in the menu of anyone who can view it, even though the
    // brick `base` grants it ([`ProcessorMeta::holds_section`]). Not serialized, so not in
    // `rpc.discover`.
    #[serde(skip)]
    pub(crate) holds_section: bool,
}

/// What the bricks of a processor's section grant on it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProcessorGrant {
    /// `VIEW` in `<S>_view`, `RUN` in `<S>_work` (the default).
    #[default]
    Open,
    /// Neither: only a brick named by a contribution grants them.
    Restricted,
    /// `VIEW` as usual, `RUN` only from a brick a contribution names.
    RestrictedRun,
}

impl ProcessorMeta {
    pub fn new(code: &str, label: &str, section: &str, order: u32) -> Self {
        ProcessorMeta {
            code: code.to_string(),
            label: label.to_string(),
            section: section.to_string(),
            group: "processors".to_string(),
            order,
            route: None,
            method: None,
            hint: None,
            on_month: false,
            visible: None,
            module: String::new(),
            actions: Vec::new(),
            grant: ProcessorGrant::Open,
            holds_section: false,
        }
    }
    pub fn route(mut self, route: &str) -> Self {
        self.route = Some(route.to_string());
        self
    }
    pub fn method(mut self, method: &str) -> Self {
        self.method = Some(method.to_string());
        self
    }
    pub fn hint(mut self, hint: &str) -> Self {
        self.hint = Some(hint.to_string());
        self
    }
    /// The screen of the processor shows the working period ([`ProcessorMeta::on_month`]): a target
    /// may open it on another month.
    pub fn on_month(mut self) -> Self {
        self.on_month = true;
        self
    }
    pub fn group(mut self, group: &str) -> Self {
        self.group = group.to_string();
        self
    }
    pub fn visible(mut self, visible: Visibility) -> Self {
        self.visible = Some(visible);
        self
    }
    /// The module that registered the processor.
    pub fn module(&self) -> &str {
        &self.module
    }
    /// Makes the processor restricted: the bricks of its section do not grant it; only a brick
    /// named by a contribution to `engine::access::Grants`, or a special core brick, grants it
    /// (D13: some brick must).
    pub fn restricted(mut self) -> Self {
        self.grant = ProcessorGrant::Restricted;
        self
    }
    /// `VIEW` on the processor goes to `<S>_view` as usual, but `RUN` comes only from a brick named
    /// by a contribution. For «Закриття місяця», anyone who sees «Закриття» can view the closing
    /// state, while closing and reopening need `period_closing`. Only for a processor with `RUN`
    /// (D05).
    pub fn restricted_run(mut self) -> Self {
        self.grant = ProcessorGrant::RestrictedRun;
        self
    }
    /// What the bricks of its section take of the processor.
    pub fn grant(&self) -> ProcessorGrant {
        self.grant
    }
    /// A screen of the brick `base` that keeps its section in the menu of anyone who can view it
    /// ([`keeps_section`]). Any other screen of `base` outside its home sections keeps no section:
    /// the rates and the norms are opened from the screens that need them. A screen opened only
    /// from the menu would vanish with its section for a narrow role. «План рахунків» in
    /// «Довідники» is such a screen: whoever sees it in «Головне» sees it there too.
    pub fn holds_section(mut self) -> Self {
        self.holds_section = true;
        self
    }
    /// Whether the item keeps its section ([`ProcessorMeta::holds_section`]).
    pub fn keeps_its_section(&self) -> bool {
        self.holds_section
    }
}

/// Groups of a section page in display order. «Фінансова звітність» holds the screen of the
/// financial statements package in «Звітність», after the other groups.
pub const GROUPS: &[(&str, &str)] = &[
    ("documents", "Документи"),
    ("catalogs", "Довідники"),
    ("reports", "Звіти"),
    ("processors", "Обробки"),
    ("regulatory", "Регламентні"),
    ("financial", "Фінансова звітність"),
];

/// Kind of a placed object.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ItemKind {
    Document,
    Catalog,
    Report,
}

/// The kind of a section item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MenuItemKind {
    Document,
    Catalog,
    Report,
    Processor,
}

/// An item of a group of a section in `meta.sections`: a document journal, a catalog, a report
/// or a processor.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MenuItem {
    pub kind: MenuItemKind,
    /// The code of the document type, catalog type, report or processor.
    pub code: String,
    pub label: String,
    pub order: u32,
    /// The preset params of a report placement (`{variant: id}` of a saved variant).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
    /// `false` if hidden for the organization (only with `all`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    /// A document journal: new documents of the type may be created («Створити»).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub create: Option<bool>,
    // The owner of the object or the processor the verb set, written only by the core
    // (crate-private).
    pub(crate) module: String,
    /// A saved variant of the report builder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<bool>,
    /// A processor: the client route.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// A processor: the RPC method it runs with `{org}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    // For a processor, what it does. For an item the organization does not use (`visible: false`,
    // with `all`), why and what to switch on. For a journal that no longer applies but has
    // documents, «Не застосовується з дд.мм.рррр: лише перегляд…» (`create: false`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    // `ProcessorMeta::on_month`: the client takes the month in such a screen's address as its
    // working period (`engine/app/lib/shell/month_of_address.dart`).
    /// A processor: a target may name its month.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub on_month: bool,
    /// A processor: its commands.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<crate::meta::CommandMeta>,
}

/// A group of a section (`GROUPS`: journals, catalogs, reports, processors, regulatory…).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct MenuGroup {
    pub code: String,
    pub label: String,
    pub items: Vec<MenuItem>,
}

/// A section of the client with its content for an organization.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MenuSection {
    pub code: String,
    pub label: String,
    /// Material icon name.
    pub icon: String,
    /// The accounting area of the section ([`AccountingArea`]): the client draws the section in
    /// the colour of its area.
    pub accent: AccountingArea,
    pub order: u32,
    /// The page of «Можливості програми» (`/help/<help>`).
    pub help: String,
    pub visible: bool,
    pub groups: Vec<MenuGroup>,
    /// Alt+1…9 of the first nine visible sections.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hotkey: Option<u32>,
    /// Why a hidden section is hidden (only with `all`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden_hint: Option<String>,
    /// The section page for the caller: the line describing the area, «Створити», «Потребує уваги».
    /// Absent in a hidden section.
    // The workplace of a section.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace: Option<Workspace>,
}

/// An item of a section group: order, label (to break ties) and the item.
type Item = (u32, String, MenuItem);

/// One item of a section group in `meta.sections`; the caller fills in the fields specific to the
/// item type.
fn item_of(
    profile: Option<&dyn ProfileFacts>,
    kind: MenuItemKind,
    code: &str,
    label: &str,
    p: &Placement,
    visible: bool,
    module: &str,
) -> MenuItem {
    MenuItem {
        kind,
        code: code.to_string(),
        label: p
            .label_for(profile)
            .map_or_else(|| label.to_string(), str::to_string),
        order: p.order,
        params: p.params_preset.clone(),
        visible: (!visible).then_some(false),
        create: None,
        module: module.to_string(),
        variant: None,
        route: None,
        method: None,
        hint: None,
        on_month: false,
        actions: Vec::new(),
    }
}

/// The content of `meta.sections {org, all?}` as JSON: see [`sections_with`].
pub fn sections_json(app: &App, profile: Option<&dyn ProfileFacts>, all: bool) -> Value {
    serde_json::to_value(sections_with(
        app,
        profile,
        all,
        &[],
        &PastData::default(),
        app.system_view(),
    ))
    // saturate: a section without a value has none (null)
    .unwrap_or(Value::Null)
}

/// The document types that have documents in an organization but no longer apply to it (the single
/// tax before the switch to the general system, the tax invoices of a former VAT payer). Their
/// journals stay in the menu for reading, without «Створити», with the day each stopped applying if
/// the dated status gives it (`None` for a card flag).
#[derive(Debug, Clone, Default)]
pub struct PastData {
    pub types: BTreeMap<String, Option<chrono::NaiveDate>>,
}

/// The document types of organization `org` (with its profile as of `today`) that have documents
/// but no longer apply to it, each with the first day it did not apply, if the dated status tells
/// it: the day after the last day of a dated status on which it applied, found between its last
/// document and today.
pub fn past_data(
    ctx: &dyn crate::InteractiveReads,
    org: &kernel::Id,
    today: &dyn ProfileFacts,
) -> crate::error::Result<PastData> {
    use crate::platform::manifest::{Applied, DatedOnly};
    let app = ctx.app();
    let mut out = PastData::default();
    // Only the types that do not apply today, each read from the end of its documents' index (a
    // bounded read), not by grouping every document of the organization.
    for meta in app.document_metas() {
        let ty = meta.code.clone();
        if meta.system || app.applies(Applied::Document(&ty), None, today) {
            continue;
        }
        let Some(last) = ctx.last_document_date(&ty, org)? else {
            continue;
        };
        let item = Applied::Document(&ty);
        // The dated facts alone: does the type apply on the date by the status of the date.
        let dated_on = |date: chrono::NaiveDate| -> crate::error::Result<bool> {
            Ok(match ctx.profile_facts(org, date)? {
                Some(p) => app.applies(item, None, &DatedOnly(p.as_ref())),
                None => false,
            })
        };
        let since = if last < today.on()
            && !app.applies(item, None, &DatedOnly(today))
            && dated_on(last)?
        {
            // The first day it does not apply: the dated status changes on a day.
            let (mut lo, mut hi) = (last, today.on());
            while hi.signed_duration_since(lo).num_days() > 1 {
                let half = hi.signed_duration_since(lo) / 2;
                let mid = lo + half;
                if dated_on(mid)? {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            Some(hi)
        } else {
            None
        };
        out.types.insert(ty, since);
    }
    Ok(out)
}

/// A report placed in a section in addition to the placements of the types: a saved report builder
/// variant (`pri_core_report_variants.section`), as the report code, the label and the placement
/// with the preset `{variant: id}`.
pub type ExtraReport = (String, String, Placement);

/// The content of `meta.sections {org, all?}`: the sections in order, with the groups and items
/// that apply to the organization of the profile ([`App::applicability`]: the module, the type and
/// the placement) and the saved variants placed in their sections. «Довідники» lists the catalog
/// types that apply. With `all`, hidden sections and items are kept with `visible: false` (plus the
/// section's `hiddenHint`). Visible sections get `hotkey` 1…9 (Alt+1…9) in order. `view` holds the
/// caller's permissions (see the module docs): what the caller may not see is not in the menu.
pub fn sections_with(
    app: &App,
    profile: Option<&dyn ProfileFacts>,
    all: bool,
    extra: &[ExtraReport],
    past: &PastData,
    view: &crate::platform::access::AccessView,
) -> Vec<MenuSection> {
    use crate::platform::access::{CatAction, DocAction, PermCode, ProcAction};
    let filtered = !view.is_all();
    let can = |p: PermCode| view.can_code(&p);
    use crate::platform::manifest::Applied;
    let applies = |item: Applied<'_>, narrow: Option<&Visibility>| {
        profile.is_none_or(|p| app.applies(item, narrow, p))
    };
    let visible_for =
        |v: &Option<Visibility>| profile.is_none_or(|p| v.as_ref().is_none_or(|v| v.holds(p)));
    // Why an item the organization does not use is hidden, and what to switch on (only with `all`,
    // which lists hidden items)
    let why = |item: Applied<'_>, narrow: Option<&Visibility>| -> Option<String> {
        let n = app
            .applicability(item, narrow, profile?)
            .not_applicable()?
            .clone();
        Some(match n.hint {
            Some(h) => format!("Не застосовується: {}; {h}", n.reason),
            None => format!("Не застосовується: {}", n.reason),
        })
    };
    // Section -> group -> items.
    let mut content: BTreeMap<String, BTreeMap<String, Vec<Item>>> = BTreeMap::new();
    // Sections kept visible by a journal that stays for reading.
    let mut held_by_data = std::collections::BTreeSet::new();
    let mut push = |section: &str, group: &str, label: &str, item: MenuItem| {
        content
            .entry(section.to_string())
            .or_default()
            .entry(group.to_string())
            .or_default()
            .push((item.order, label.to_string(), item));
    };
    for m in app.document_metas() {
        if !can(PermCode::document(&m.code, DocAction::Read)) {
            continue;
        }
        let creatable = !m.system && can(PermCode::document(&m.code, DocAction::Create));
        for p in &m.placements {
            let vis = applies(Applied::Document(&m.code), p.visible.as_ref());
            // A journal that no longer applies but has documents stays for reading
            let past_data = !vis && past.types.contains_key(&m.code);
            if vis || past_data || all {
                let mut item = item_of(
                    profile,
                    MenuItemKind::Document,
                    &m.code,
                    &m.label_plural,
                    p,
                    vis || past_data,
                    &m.module,
                );
                item.create = Some(creatable && vis);
                if !vis && !past_data {
                    item.hint = why(Applied::Document(&m.code), p.visible.as_ref());
                }
                if past_data {
                    item.hint = Some(match past.types.get(&m.code).copied().flatten() {
                        Some(since) => format!(
                            "Не застосовується з {}: лише перегляд документів минулих періодів",
                            kernel::format_date_ua(since)
                        ),
                        None => {
                            "Не застосовується до організації: лише перегляд наявних документів"
                                .to_string()
                        }
                    });
                    held_by_data.insert(p.section.clone());
                }
                push(&p.section, &p.group, &m.label_plural, item);
            }
        }
    }
    for m in app.catalog_metas() {
        if !can(PermCode::catalog(&m.code, CatAction::Read)) {
            continue;
        }
        for p in &m.placements {
            let vis = applies(Applied::Catalog(&m.code), p.visible.as_ref());
            if vis || all {
                let item = item_of(
                    profile,
                    MenuItemKind::Catalog,
                    &m.code,
                    &m.label_plural,
                    p,
                    vis,
                    &m.module,
                );
                push(&p.section, &p.group, &m.label_plural, item);
            }
        }
        // «Довідники» lists every catalog type that applies to the organization (a ФОП in group 1
        // does not see the payroll and VAT catalogs)
        let vis = applies(Applied::Catalog(&m.code), None);
        if vis || all {
            let p = Placement::new("catalogs", "catalogs", 0);
            let mut item = item_of(
                profile,
                MenuItemKind::Catalog,
                &m.code,
                &m.label_plural,
                &p,
                vis,
                &m.module,
            );
            if !vis {
                item.hint = why(Applied::Catalog(&m.code), None);
            }
            push("catalogs", "catalogs", &m.label_plural, item);
        }
    }
    for m in app.report_metas() {
        if !can(PermCode::report(&m.code)) {
            continue;
        }
        for p in &m.placements {
            let vis = applies(Applied::Report(&m.code), p.visible.as_ref());
            if vis || all {
                let item = item_of(
                    profile,
                    MenuItemKind::Report,
                    &m.code,
                    &m.label,
                    p,
                    vis,
                    &m.module,
                );
                push(&p.section, &p.group, &m.label, item);
            }
        }
    }
    for (code, label, p) in extra {
        if !can(PermCode::report(code)) {
            continue;
        }
        let vis = visible_for(&p.visible);
        if vis || all {
            let mut item = item_of(profile, MenuItemKind::Report, code, label, p, vis, "engine");
            item.variant = Some(true);
            push(&p.section, &p.group, label, item);
        }
    }
    // Sections kept by one of the caller's items even though `base` grants it
    // (`ProcessorMeta::holds_section`).
    let mut held = std::collections::BTreeSet::new();
    for pr in app.processors() {
        if !can(PermCode::processor(&pr.code, ProcAction::View)) {
            continue;
        }
        let vis = applies(Applied::Processor(&pr.code), None);
        if vis || all {
            if pr.holds_section {
                held.insert(pr.section.clone());
            }
            let p = Placement::new(&pr.section, &pr.group, pr.order);
            let mut item = item_of(
                profile,
                MenuItemKind::Processor,
                &pr.code,
                &pr.label,
                &p,
                vis,
                &pr.module,
            );
            item.route = pr.route.clone();
            item.method = pr.method.clone();
            item.hint = pr.hint.clone();
            item.on_month = pr.on_month;
            item.actions = pr.actions.clone();
            push(&pr.section, &pr.group, &pr.label, item);
        }
    }
    let mut out = Vec::new();
    let mut hotkey = 0;
    for s in app.sections() {
        let visible = visible_for(&s.visible) || held_by_data.contains(&s.code);
        if !visible && !all {
            continue;
        }
        // saturate: a section without groups has none
        let groups_of = content.remove(&s.code).unwrap_or_default();
        // A section with nothing of the caller's own disappears, along with its Alt number.
        if filtered && !keeps_section(view, s.code.as_str(), &groups_of, held.contains(&s.code)) {
            continue;
        }
        let mut groups = Vec::new();
        for (gcode, glabel) in GROUPS {
            let Some(mut items) = groups_of.get(*gcode).cloned() else {
                continue;
            };
            items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            groups.push(MenuGroup {
                code: gcode.to_string(),
                label: glabel.to_string(),
                items: items.into_iter().map(|(_, _, v)| v).collect(),
            });
        }
        let mut section = MenuSection {
            code: s.code.clone(),
            label: s.label.clone(),
            icon: s.icon.clone(),
            accent: s.accent,
            order: s.order,
            help: s.help.clone(),
            visible,
            groups,
            hotkey: None,
            hidden_hint: None,
            workspace: None,
        };
        section.workspace =
            super::workspace::workspace_of(app, profile, view, &section, &s.summary);
        if visible {
            hotkey += 1;
            if hotkey <= 9 {
                section.hotkey = Some(hotkey);
            }
        } else {
            // A section that a card flag switches on says what to switch on, to a ФОП too («ОЗ і
            // НМА» and «Виробництво» are not only for legal entities).
            let switch_on = match (profile, &s.visible) {
                (Some(p), Some(when)) => {
                    crate::platform::manifest::NotApplicable::of("", when, p).hint
                }
                _ => None,
            };
            let hint = match (profile, &s.hidden_hint) {
                (Some(p), _) if p.holds(ProfileFlag::Fop) => {
                    // saturate: a section switched off for an entrepreneur without its own reason
                    // gets the default one
                    switch_on.unwrap_or_else(|| "не використовується для ФОП".to_string())
                }
                (_, Some(h)) => h.clone(),
                _ => "не використовується організацією".to_string(),
            };
            section.hidden_hint = Some(hint);
        }
        out.push(section);
    }
    out
}

/// The home sections of the screens every user has (the brick `base`): «Головне», where work starts
/// (the dashboard, the journal of operations), and «Адміністрування», for one's own settings («свої
/// (інтерфейс, пароль, токени агентів) — завжди»).
const BASE_HOMES: [Section; 2] = [Section::Main, Section::Admin];

/// Whether a section with the caller's items `groups` stays in the menu of a caller who is not
/// «Адміністратор». It stays if it has an item the caller sees through their roles, if it is a home
/// of the brick `base`, or if `held`: one of their items there keeps it
/// ([`ProcessorMeta::holds_section`]: «План рахунків» in «Довідники»). Elsewhere a screen of `base`
/// (the rates in «Банк і каса», the norms and the organizations in «Довідники») is reference data
/// that every user opens from the screen that needs it, not a reason to show a section for work
/// they do not do (scenario 1: «Зарплатник не бачить банку»).
fn keeps_section(
    view: &crate::platform::access::AccessView,
    section: &str,
    groups: &BTreeMap<String, Vec<Item>>,
    held: bool,
) -> bool {
    use crate::platform::access::{CatAction, DocAction, PermCode, ProcAction};
    let mut items = groups.values().flatten().map(|(_, _, i)| i).peekable();
    if items.peek().is_none() {
        return false;
    }
    if held || is_base_home(section) {
        return true;
    }
    let catalog = view.catalog();
    items.any(|i| {
        let p = match i.kind {
            MenuItemKind::Document => PermCode::document(&i.code, DocAction::Read),
            MenuItemKind::Catalog => PermCode::catalog(&i.code, CatAction::Read),
            MenuItemKind::Report => PermCode::report(&i.code),
            MenuItemKind::Processor => PermCode::processor(&i.code, ProcAction::View),
        };
        !of_base(catalog, &p)
    })
}

/// Whether `section` is a home of the brick `base` («Головне», «Адміністрування»), where a screen
/// that every user has keeps the section.
pub(crate) fn is_base_home(section: &str) -> bool {
    BASE_HOMES.iter().any(|h| h.code() == section)
}

/// Whether `p` is a permission of the brick `base`, which every user has. Outside the home sections
/// of `base` it does not keep a section: the one rule for both the menu (`meta.sections`) and the
/// hidden sections of the description for the caller (`api.overview`).
pub(crate) fn of_base(
    catalog: &crate::platform::access::AccessCatalog,
    p: &crate::platform::access::PermCode,
) -> bool {
    match (
        catalog.brick(crate::platform::access::view::EVERYONE),
        catalog.index(p),
    ) {
        (Some(b), Some(ix)) => catalog.brick_indices(b).contains(&ix),
        _ => false,
    }
}

/// The standard client sections that the core registers: a placement names its section with this
/// type, not with a code string. «Виробництво» and «Роздріб» are the sections of their modules (see
/// the module docs).
///
/// The codes belong to the platform (like [`AccountingArea`]): the parts of the bricks and roles of
/// the permission catalog name a core section with this type (`engine::access::Part`), so a
/// module's section has no value here. Their content (labels, visibility, the default layout)
/// belongs to the accounting core (`engine::accounting::sections`, which re-exports the type).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Main,
    Sales,
    Purchases,
    Inventory,
    Cash,
    Assets,
    Hr,
    Payroll,
    Vat,
    Reporting,
    Closing,
    Catalogs,
    Admin,
}

impl Section {
    /// All core sections, in menu order.
    pub const ALL: [Section; 13] = [
        Section::Main,
        Section::Sales,
        Section::Purchases,
        Section::Inventory,
        Section::Cash,
        Section::Assets,
        Section::Hr,
        Section::Payroll,
        Section::Vat,
        Section::Reporting,
        Section::Closing,
        Section::Catalogs,
        Section::Admin,
    ];

    /// The code of the section (`meta.sections[].code`, `Placement::section`).
    pub const fn code(self) -> &'static str {
        match self {
            Section::Main => "main",
            Section::Sales => "sales",
            Section::Purchases => "purchases",
            Section::Inventory => "inventory",
            Section::Cash => "cash",
            Section::Assets => "assets",
            Section::Hr => "hr",
            Section::Payroll => "payroll",
            Section::Vat => "vat",
            Section::Reporting => "reporting",
            Section::Closing => "closing",
            Section::Catalogs => "catalogs",
            Section::Admin => "admin",
        }
    }

    /// The placement of a document journal in the section.
    pub fn documents(self, order: u32) -> crate::meta::Placement {
        crate::meta::Placement::new(self.code(), "documents", order)
    }

    /// The placement of a catalog in the section.
    pub fn catalogs(self, order: u32) -> crate::meta::Placement {
        crate::meta::Placement::new(self.code(), "catalogs", order)
    }

    /// The placement of a report in the section.
    pub fn reports(self, order: u32) -> crate::meta::Placement {
        crate::meta::Placement::new(self.code(), "reports", order)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_expressions() {
        use crate::accounting::profile_flags::TestProfile;
        use ProfileFlag::*;
        let p = TestProfile::of(&[VatPayer, HasProduction]);
        assert!(Visibility::flag(VatPayer).holds(&p));
        assert!(!Visibility::flag(HasRetail).holds(&p), "absent is false");
        assert!(Visibility::legal_entity().holds(&p));
        assert!(
            Visibility::any([Visibility::flag(HasRetail), Visibility::flag(VatPayer)]).holds(&p)
        );
        assert!(
            !Visibility::all([Visibility::flag(HasRetail), Visibility::flag(VatPayer)]).holds(&p)
        );
        let fop = TestProfile::of(&[Fop, SingleTax2]);
        assert!(!Visibility::legal_entity().holds(&fop));
        assert!(Visibility::single_tax().holds(&fop));
        assert!(!Visibility::single_tax().holds(&p));
    }

    /// A single dictionary: every flag has its own code (read back by `of_code`), a label and a
    /// source; card flags also have the label of their checkbox.
    #[test]
    fn every_flag_has_a_code_a_label_and_a_source() {
        let mut codes = std::collections::BTreeSet::new();
        for f in ProfileFlag::ALL {
            assert!(codes.insert(f.code()), "{f} twice");
            assert_eq!(ProfileFlag::of_code(f.code()), Some(f));
            assert!(!f.label().is_empty());
            assert_eq!(
                f.card_label().is_some(),
                f.source() == FlagSource::Card && f != ProfileFlag::FullStatements,
                "{f}"
            );
            assert_eq!(serde_json::to_value(f).unwrap(), json!(f.code()));
        }
        assert_eq!(ProfileFlag::of_code("vatPayr"), None);
    }

    #[test]
    fn visibility_serializes_as_tagged_json() {
        let v = Visibility::all([
            Visibility::flag(crate::ProfileFlag::HasInventory),
            Visibility::legal_entity(),
        ]);
        let j = serde_json::to_value(&v).unwrap();
        assert_eq!(
            j,
            json!({"op": "ALL", "of": [{"op": "FLAG", "name": "hasInventory"},
                   {"op": "NOT", "of": {"op": "FLAG", "name": "entrepreneur"}}]})
        );
        let back: Visibility = serde_json::from_value(j).unwrap();
        assert_eq!(back, v);
    }
}
