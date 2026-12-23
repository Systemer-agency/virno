//! VAT rates and helpers over their codes, and the codes for operations outside the object of VAT
//! and for services supplied abroad. The rates in force on a date, their percents and the basic
//! rate come from the core's norm-list `vat_rates`, read by [`VatRates`]. They are dated data: no
//! percent of a rate is written in the code, and the codes are the columns of the tax invoice.

use chrono::NaiveDate;

use kernel::{GrossAmount, NetAmount, Percent, Rounding, VatSplit};

use crate::accounting::chart::acc::Contract;
use crate::accounting::norms::NormRow;
use crate::accounting::norms::keys::VAT_RATES as VAT_RATES_LIST;
use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::platform::ledger::norms::{NormColumn, NormUnit, NormVersion, in_force_on, layered};
use crate::typed::Kind;
use crate::typed::TypedRow;

/// Zero rate for exported goods (пп. 195.1.1 ПКУ): code `901` of the tax invoice.
pub const VAT_ZERO_EXPORT: &str = "0_export";
/// Zero rate for supplies on the customs territory of Ukraine (пп. 195.1.3 ПКУ): code `902`. The
/// two codes are the only zero rates: a zero rate always says which one it is (ст. 195 ПКУ). Exempt
/// supplies (ст. 197) and supplies that are not an object of VAT (ст. 196) are not zero rates
/// (`EXEMPT`, [`VAT_NOT_OBJECT`]).
pub const VAT_ZERO_DOMESTIC: &str = "0_domestic";

/// A supply that is not an object of VAT (пп. «б» п. 185.1, ст. 196, п. 186.2–186.3 ПКУ: the place
/// of supply of services is outside the customs territory of Ukraine): no VAT, no tax invoice, line
/// 5 of the return.
///
/// A temporary decision: a separate row rate plus the contract flag `supplyPlaceAbroad`
/// ([`services_supplied_abroad`]).
pub const VAT_NOT_OBJECT: &str = "NOT_OBJECT";

/// The `vat_events.event` value for a supply that is not an object of VAT (ст. 196, п. 186.2–186.3
/// ПКУ); it is not part of the first event (п. 187.1 ПКУ). `mod-trade` and `mod-assets` (a sale)
/// write it for the rows at [`VAT_NOT_OBJECT`], and line 5 of the VAT return (`mod-vat`) reads it.
/// It is defined here, not in either module, because neither depends on the other.
pub const VAT_EVENT_NOT_OBJECT: &str = "NOT_OBJECT";

/// `contract.supplyPlaceAbroad`: the place of supply of the contract's services is outside the
/// customs territory of Ukraine (п. 186.2–186.3 ПКУ).
pub const SUPPLY_PLACE_ABROAD: &str = "supplyPlaceAbroad";

/// Whether the services of a document are supplied outside Ukraine: the contract in
/// `contract_field` has [`SUPPLY_PLACE_ABROAD`] and the document's counterparty is a nonresident.
///
/// For the services of п. 186.3 ПКУ (software development, consulting, engineering, data
/// processing, …) the place of supply is where the recipient is registered. For a nonresident
/// recipient that is outside the customs territory, and only supplies on the customs territory are
/// an object of VAT (пп. «б» п. 185.1 ПКУ). Such a supply bears no VAT and no tax invoice (ст. 196,
/// п. 201.1 ПКУ); on the purchase side the recipient draws up no tax invoice of type 14 (п. 208.2
/// ПКУ applies only to services supplied in Ukraine). The flag concerns services only: goods under
/// the same contract are an export or an import.
///
/// This is the only source of the rule for `mod-trade` (the row rate) and `mod-vat` (tax invoices),
/// which do not depend on each other. A temporary decision.
pub fn services_supplied_abroad(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &crate::document::Document,
    contract_field: &str,
) -> Result<bool> {
    let Some(contract) = doc.header.get_id(contract_field)? else {
        return Ok(false);
    };
    let flagged = match ctx.catalog_item_opt(&contract)? {
        Some(c) if c.catalog_type == Contract::CODE => c
            .data
            .read_or_default(crate::core_catalogs::ContractData::F.supply_place_abroad)?,
        Some(_) | None => false,
    };
    if !flagged {
        return Ok(false);
    }
    // Takes the deal party of the document by its role.
    let Some(cp) = crate::document::party::deal_party_id(ctx.app(), doc)? else {
        return Ok(false);
    };
    crate::accounting::settlements::accounts::is_nonresident(ctx, &cp)
}

/// VAT rate options of items and document rows (the rate of a supply by a VAT payer): a zero rate
/// is `0_export` or `0_domestic` (ст. 195 ПКУ), never a bare `0`. «Продавець не є платником ПДВ» is
/// not listed here: it is a status of a person, not of an item or of a VAT payer's supply
/// ([`PAYMENT_VAT_RATES`], [`LINE_VAT_RATES`]).
pub const VAT_RATES: &[(&str, &str)] = &[
    ("20", "20%"),
    ("14", "14%"),
    ("7", "7%"),
    (VAT_ZERO_EXPORT, "0% — експорт (пп. 195.1.1 ПКУ)"),
    (
        VAT_ZERO_DOMESTIC,
        "0% — на митній території України (пп. 195.1.3 ПКУ)",
    ),
    (EXEMPT, EXEMPT_LABEL),
    (
        VAT_NOT_OBJECT,
        "Не є об'єктом оподаткування (ст. 196, п. 186.2–186.3 ПКУ)",
    ),
];

/// The rate options of `item.vatRate` — the same as [`VAT_RATES`].
pub const ITEM_VAT_RATES: &[(&str, &str)] = VAT_RATES;

/// A VAT rate with its kind. The set of rates is closed by the law, so neither a kind without a
/// rate (a «20 %» that is an exemption) nor a rate without a kind (a bare zero that may be the zero
/// rate of an export or of a supply in Ukraine) can be written. The codes are those that the
/// documents and the registers keep (`"20"`, `"0_export"`, `"EXEMPT"`, …): [`VAT_RATES`] and
/// `NON_PAYER` (the seller is not a VAT payer on the date, ст. 180, п. 201.1 ПКУ). A field of the
/// type is the field «Ставка ПДВ» of a payment (`engine::typed`); its values are
/// [`PAYMENT_VAT_RATES`].
///
/// The VAT of an amount is taken by the rate only from a hryvnia amount without or with VAT
/// ([`VatRates::on_net`], [`VatRates::in_gross`]: `NetAmount`, `GrossAmount`): the VAT of a supply
/// in a foreign currency is the VAT of its base in hryvnias (п. 188.1 ПКУ, Порядок № 1307 п. 4
/// абз. 2).
#[derive(crate::typed::FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VatRate {
    #[value(code = "20", label = "20%")]
    Twenty,
    #[value(code = "14", label = "14%")]
    Fourteen,
    #[value(code = "7", label = "7%")]
    Seven,
    #[value(code = VAT_ZERO_EXPORT, label = "0% — експорт (пп. 195.1.1 ПКУ)")]
    ZeroExport,
    #[value(
        code = VAT_ZERO_DOMESTIC,
        label = "0% — на митній території України (пп. 195.1.3 ПКУ)"
    )]
    ZeroDomestic,
    #[value(code = EXEMPT, label = EXEMPT_LABEL)]
    Exempt,
    #[value(code = NON_PAYER, label = NON_PAYER_LABEL)]
    NonPayer,
    #[value(
        code = VAT_NOT_OBJECT,
        label = "Не є об'єктом оподаткування (ст. 196, п. 186.2–186.3 ПКУ)"
    )]
    NotObject,
}

/// A rate in the attributes of the books (`attrs`): its code as text, the same plain string that
/// writers put there without this type (the contract п. 2); a code that is not a rate does not
/// read. Rates are ordered by their codes, the order of maps of amounts by rate that are keyed by
/// the codes (`"0_export" < "14" < "20" < "7" < "EXEMPT" < …`), so the order of the movements and
/// entries that a document writes by rate does not depend on the type of the key.
impl Ord for VatRate {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.code().cmp(other.code())
    }
}

impl PartialOrd for VatRate {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl serde::Serialize for VatRate {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(self.code())
    }
}

impl<'de> serde::Deserialize<'de> for VatRate {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let code = std::borrow::Cow::<'de, str>::deserialize(d)?;
        VatRate::parse(&code)
            .ok_or_else(|| serde::de::Error::custom(format!("невідома ставка ПДВ «{code}»")))
    }
}

/// The rate of an operation as a whole (the money documents): [`VatRate`] (the name of the pilot,
/// `mod-cash`).
pub type PaymentVatRate = VatRate;

/// The kind of a [`VatRate`]: what the rate means for the VAT of a supply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VatRateKind {
    /// A rate that bears VAT: 20 % (пп. «а» п. 193.1 ПКУ), 14 % (пп. «г»), 7 % (пп. «в»).
    Taxed,
    /// A zero rate (ст. 195 ПКУ): an export (пп. 195.1.1) or a supply on the customs territory
    /// (пп. 195.1.2–195.1.4).
    Zero,
    /// An exempt operation (ст. 197, підрозд. 2 розд. XX ПКУ).
    Exempt,
    /// A supply that is not an object of VAT (ст. 196, п. 186.2–186.3 ПКУ).
    NotObject,
    /// The seller is not a VAT payer on the date (ст. 180, п. 201.1 ПКУ).
    NonPayer,
}

impl VatRate {
    pub const fn kind(self) -> VatRateKind {
        match self {
            VatRate::Twenty | VatRate::Fourteen | VatRate::Seven => VatRateKind::Taxed,
            VatRate::ZeroExport | VatRate::ZeroDomestic => VatRateKind::Zero,
            VatRate::Exempt => VatRateKind::Exempt,
            VatRate::NotObject => VatRateKind::NotObject,
            VatRate::NonPayer => VatRateKind::NonPayer,
        }
    }

    /// Whether the rate bears VAT (the code of one of the rate columns of п. 193.1 ПКУ).
    pub const fn is_taxed(self) -> bool {
        matches!(self.kind(), VatRateKind::Taxed)
    }

    /// Whether the rate has a percent: a rate that bears VAT or a zero rate (not an exemption, a
    /// supply that is not an object of VAT or a seller who is not a VAT payer).
    pub const fn has_percent(self) -> bool {
        matches!(self.kind(), VatRateKind::Taxed | VatRateKind::Zero)
    }
}

/// The rate options of an operation as a whole (the money documents): the values of
/// [`VatRate`].
pub const PAYMENT_VAT_RATES: &[(&str, &str)] = VatRate::OPTIONS;

/// The rate options for a line of a document that has a seller (`Cap::VatSide`: trade, assets,
/// consignment, retail): [`VAT_RATES`] plus `NON_PAYER`, which the program sets on every line while
/// the seller is not a VAT payer on the document date (ст. 180, п. 201.1 ПКУ;
/// [`super::apply_line_rates`]). They are the same options as [`PAYMENT_VAT_RATES`]. They also give
/// the labels of the rate codes that registers store (`vat_invoices.rate`, `retail_sales.rate`, …).
pub const LINE_VAT_RATES: &[(&str, &str)] = PAYMENT_VAT_RATES;

const EXEMPT: &str = super::treatment::VAT_EXEMPT;
const NON_PAYER: &str = super::treatment::VAT_NON_PAYER;
/// The exemption is a status of the operation (ст. 197, підрозд. 2 розд. XX ПКУ).
const EXEMPT_LABEL: &str = "Звільнено від ПДВ (ст. 197, підрозд. 2 розд. XX ПКУ)";
/// «Без ПДВ» of a seller who is not a VAT payer is a status of the person (ст. 180, п. 201.1 ПКУ).
const NON_PAYER_LABEL: &str = "Без ПДВ — продавець не є платником ПДВ";

/// Whether a rate code is one of the zero rates (`0_export`, `0_domestic`).
pub fn is_zero_vat_rate(code: &str) -> bool {
    VatRate::parse(code).is_some_and(|r| r.kind() == VatRateKind::Zero)
}

/// Whether a rate code is one of [`VAT_RATES`] (the rates of rows; `NON_PAYER` is not one).
pub fn is_known_rate(code: &str) -> bool {
    VAT_RATES.iter().any(|(c, _)| *c == code)
}

/// Whether a rate code has a percent: a rate that bears VAT or a zero rate
/// ([`VatRate::has_percent`]); `false` for `EXEMPT`, `NON_PAYER`, `NOT_OBJECT` and unknown codes.
pub fn has_percent(code: &str) -> bool {
    VatRate::parse(code).is_some_and(VatRate::has_percent)
}

/// A kind of service from a nonresident whose recipient charges VAT at the reduced rate of 7 %
/// (п. 208.2 ПКУ: «послуг, визначених абзацами четвертим - шостим підпункту "в" пункту 193.1»). It
/// is the mark on the service card (`item.reducedService`) and the row of the core norm-list
/// `vat_nonresident_reduced_services`, which says what kinds the law names on a date.
#[derive(crate::typed::FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReducedService {
    /// Вистави, концерти, інші культурно-мистецькі заходи.
    #[value(code = "PERFORMANCE", label = "Вистави, концерти")]
    Performance,
    /// Музеї, зоопарки, заповідники, екскурсії.
    #[value(code = "MUSEUM", label = "Музеї, екскурсії")]
    Museum,
    /// Показ адаптованих фільмів.
    #[value(code = "ADAPTED_FILM", label = "Адаптовані фільми")]
    AdaptedFilm,
}

/// A row of the norm-list `vat_nonresident_reduced_services`: a kind of service at 7 %.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReducedServiceRow {
    pub kind: ReducedService,
    /// The 7 % rate for this kind rests on a reading of the law that the tax authority may dispute,
    /// so a document that charges 7 % on it warns the accountant (adapted films after 01.04.2024:
    /// п. 208.2 ПКУ still names «абзацами четвертим - шостим», while the films became the seventh
    /// paragraph). A version without the column is not disputed.
    #[serde(default)]
    pub disputed: bool,
}

impl NormRow for ReducedServiceRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "kind",
            label: "Вид послуги",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "disputed",
            label: "Спірне прочитання норми (документ попереджає)",
            unit: NormUnit::Flag,
        },
    ];
}

/// Whether the recipient's 7 % rate for a service of the kind `kind` on `date` ([`recipient_rate`])
/// rests on a disputed reading of the law ([`ReducedServiceRow::disputed`]). `false` if the rate is
/// the basic one or the list does not mark the kind.
pub fn recipient_rate_disputed<C: crate::posting::BoundedReads + ?Sized>(
    ctx: &C,
    date: NaiveDate,
    kind: Option<ReducedService>,
) -> Result<bool> {
    use crate::accounting::norms::keys::{
        VAT_NONRESIDENT_REDUCED_RATE, VAT_NONRESIDENT_REDUCED_SERVICES,
    };
    let Some(kind) = kind else {
        return Ok(false);
    };
    if !VAT_NONRESIDENT_REDUCED_RATE.in_force(ctx, date)? {
        return Ok(false);
    }
    Ok(VAT_NONRESIDENT_REDUCED_SERVICES
        .version(ctx, date)?
        .is_some_and(|(rows, _)| rows.iter().any(|r| r.kind == kind && r.disputed)))
}

/// The warning of a document that charges the recipient's 7 % on a nonresident's services whose
/// kind the list marks as disputed ([`recipient_rate_disputed`]): 7 % «має аргументаційну підтримку
/// як виправлення очевидного законодавчого недогляду, однак не виключає податкового спору при
/// буквальному підході контролюючого органу». `base` is the volume of those services without VAT.
/// Under the literal reading, the additional charge is the VAT at the basic rate less the VAT at 7
/// %, both by the core rates on `date` (50 000,00 × 20 % − 50 000,00 × 7 % = 6 500,00); the warning
/// text names the fine of п. 123.1 ПКУ.
pub fn disputed_reduced_rate_warning<C: crate::posting::BoundedReads + ?Sized>(
    ctx: &C,
    date: NaiveDate,
    base: kernel::Amount,
) -> Result<crate::notice::Notice> {
    let rates = VatRates::on(ctx, date)?;
    let basic = base.mul_dec(rates.standard_percent()?.fraction());
    let seven = match rates.percent(VatRate::Seven) {
        Some(p) => base.mul_dec(p.fraction()),
        None => basic,
    };
    Ok(crate::notice::Notice::new(
        crate::notice::EngineVatNotice::RecipientRateDisputed,
        format!(
            "Показ адаптованих фільмів нерезидентом: ПДВ отримувача нараховано за ставкою 7 %. П. 208.2 ПКУ посилається на абзаци четвертий – шостий пп. «в» п. 193.1, а показ таких фільмів з 01.04.2024 — абзац сьомий (Закон № 3603-IX); роз'яснень ДПС немає. Ставку 7 % програма застосовує як прийняте прочитання (зсув абзаців — недогляд законодавця, п. 56.21 ПКУ), але за буквального читання перевірка може донарахувати ПДВ за основною ставкою — ще {}, — штраф 10 % донарахованого (п. 123.1 ПКУ) і пеню. Щоб нарахувати основну ставку, приберіть у картці послуги вид «Адаптовані фільми» (поле «Послуга за ставкою 7 % (п. 208.2 ПКУ)»)",
            kernel::format_amount_ua(basic - seven)
        ),
    ))
}

/// The VAT rate that the recipient charges on a nonresident's service supplied in Ukraine (п. 208.2
/// ПКУ): 7 % for the kind `kind` while the switch `vat_nonresident_reduced_rate` is in force and
/// the list of the date names the kind, otherwise the basic rate. Both come from the core norms on
/// `date`.
pub fn recipient_rate<C: crate::posting::BoundedReads + ?Sized>(
    ctx: &C,
    date: NaiveDate,
    kind: Option<ReducedService>,
) -> Result<Percent> {
    let rates = VatRates::on(ctx, date)?;
    if recipient_reduced(ctx, date, kind)?
        && let Some(seven) = rates.percent(VatRate::Seven)
    {
        return Ok(seven);
    }
    rates.standard_percent()
}

/// Whether the recipient of a nonresident's service of the kind `kind` charges the reduced rate of
/// 7 % on `date` (п. 208.2 ПКУ): the switch `vat_nonresident_reduced_rate` is in force and the list
/// `vat_nonresident_reduced_services` of the date names the kind ([`recipient_rate`]).
pub fn recipient_reduced<C: crate::posting::BoundedReads + ?Sized>(
    ctx: &C,
    date: NaiveDate,
    kind: Option<ReducedService>,
) -> Result<bool> {
    use crate::accounting::norms::keys::{
        VAT_NONRESIDENT_REDUCED_RATE, VAT_NONRESIDENT_REDUCED_SERVICES,
    };
    let Some(kind) = kind else {
        return Ok(false);
    };
    if !VAT_NONRESIDENT_REDUCED_RATE.in_force(ctx, date)? {
        return Ok(false);
    }
    Ok(VAT_NONRESIDENT_REDUCED_SERVICES
        .version(ctx, date)?
        .is_some_and(|(rows, _)| rows.iter().any(|r| r.kind == kind)))
}

/// A row of the core norm-list `vat_rates` (п. 193.1 ПКУ; the percent is data): the code of the tax
/// invoice column (a [`VatRate`] code that bears VAT), its percent and whether it is the basic
/// rate. A version of the list is the complete set of the rates in force.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VatRateRow {
    pub code: String,
    pub percent: Percent,
    pub standard: bool,
}

impl NormRow for VatRateRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "code",
            label: "Код ставки (графа податкової накладної)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "percent",
            label: "Ставка, %",
            unit: NormUnit::Percent,
        },
        NormColumn {
            name: "standard",
            label: "Основна ставка",
            unit: NormUnit::Flag,
        },
    ];
}

/// A rate from the list: its code, percent, basis points and the basic-rate flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RateOf {
    rate: VatRate,
    percent: Percent,
    bp: i64,
    standard: bool,
}

/// The VAT rates on a date, from the norm-list `vat_rates` read once ([`VatRates::on`]): which
/// codes are in force, which one is the basic rate (п. 194.1 ПКУ), and the percent of every code
/// that bears VAT. It is the only source of the percent and basis points of a rate code: documents,
/// registers and calculators take them from here, not from the code.
///
/// A code that is not in force on the date gets the percent of the nearest version of the list that
/// has it, so the calculation of a document does not stop. The error «ставка не діє на дату» is the
/// field error of the row ([`VatRates::not_in_force`]) and of the rule
/// `engine.vat_rate_valid_on_date`.
#[derive(Debug, Clone, PartialEq)]
pub struct VatRates {
    date: NaiveDate,
    /// The rates of the list version in force on the date.
    in_force: Vec<RateOf>,
    /// Every code that bears VAT, with the percent from the nearest version that has it.
    known: Vec<RateOf>,
    /// The applying redactions of the list, oldest first (the bounds of a code in the message).
    redactions: Redactions,
}

/// The applying redactions of the list `vat_rates` with their rows, oldest first.
type Redactions = std::sync::Arc<Vec<(NormVersion, Vec<RateOf>)>>;

/// The history of the list `vat_rates`, read once ([`VatRateHistory::read`]). It gives the rates on
/// any date without reading the database again ([`VatRateHistory::on`]), for a timeline of events
/// on many dates.
#[derive(Debug, Clone, PartialEq)]
pub struct VatRateHistory {
    versions: Vec<NormVersion>,
    redactions: Redactions,
}

impl VatRateHistory {
    /// Reads the `vat_rates` versions from the database.
    pub fn read<C: crate::posting::BoundedReads + ?Sized>(ctx: &C) -> Result<Self> {
        Self::of_versions(VAT_RATES_LIST.versions(ctx)?)
    }

    /// The history from the versions of the list (`norms.versions.list` or the data file of the
    /// core).
    pub fn of_versions(versions: Vec<NormVersion>) -> Result<Self> {
        let mut redactions = Vec::new();
        for v in layered(&versions) {
            let rows = rows_of(&v)?;
            redactions.push((v, rows));
        }
        Ok(VatRateHistory {
            versions,
            redactions: std::sync::Arc::new(redactions),
        })
    }

    /// The rates on `date`, from the version in force on it. If there is none, returns the error
    /// «Норму «Ставки ПДВ, що діють: …» на … не задано» (the check of the rules notes it as the
    /// finding Т11).
    pub fn on(&self, date: NaiveDate) -> Result<VatRates> {
        VatRates::of_history(self, date)
    }
}

impl VatRates {
    /// The rates on `date`, from the `vat_rates` version in force on it. If there is none, returns
    /// the error «Норму «Ставки ПДВ, що діють: …» на … не задано».
    pub fn on<C: crate::posting::BoundedReads + ?Sized>(ctx: &C, date: NaiveDate) -> Result<Self> {
        VatRateHistory::read(ctx)?.on(date)
    }

    /// The rates on `date` from the versions of the list (`norms.versions.list` or the data file of
    /// the core): the same reading without a database.
    pub fn of_versions(versions: &[NormVersion], date: NaiveDate) -> Result<Self> {
        VatRateHistory::of_versions(versions.to_vec())?.on(date)
    }

    fn of_history(history: &VatRateHistory, date: NaiveDate) -> Result<Self> {
        let redactions = history.redactions.clone();
        let in_force = match in_force_on(&history.versions, date) {
            Some(v) => match redactions.iter().find(|(w, _)| *w == v) {
                Some((_, rows)) => rows.clone(),
                None => rows_of(&v)?,
            },
            None => {
                // This is the only «не задано» error, with the name of the norm; the rules check of
                // the books notes it as the finding Т11.
                let def = VAT_RATES_LIST.def();
                return Err(crate::platform::ledger::norms::not_set_named(
                    def.label, def.code, date,
                ));
            }
        };
        let mut known = Vec::new();
        for rate in VatRate::ALL.iter().copied().filter(|r| r.is_taxed()) {
            let here = in_force.iter().find(|r| r.rate == rate).copied();
            // Takes the nearest version that has the code: later versions first, then earlier ones.
            let near = here.or_else(|| {
                let later = redactions
                    .iter()
                    .filter(|(v, _)| v.valid_from > date)
                    .find_map(|(_, rows)| rows.iter().find(|r| r.rate == rate).copied());
                later.or_else(|| {
                    redactions
                        .iter()
                        .rev()
                        .filter(|(v, _)| v.valid_from <= date)
                        .find_map(|(_, rows)| rows.iter().find(|r| r.rate == rate).copied())
                })
            });
            match near {
                Some(r) => known.push(r),
                None => {
                    return Err(Error::business(format!(
                        "Норма «{}»: ставки ПДВ з кодом «{}» немає в жодній редакції переліку — \
                         додайте її рядок у версію норми в «Нормах законодавства»",
                        VAT_RATES_LIST.code(),
                        rate.code()
                    )));
                }
            }
        }
        Ok(VatRates {
            date,
            in_force,
            known,
            redactions,
        })
    }

    /// The date the rates were read on.
    pub fn date(&self) -> NaiveDate {
        self.date
    }

    fn of_rate(&self, rate: VatRate) -> Option<RateOf> {
        self.known.iter().find(|r| r.rate == rate).copied()
    }

    /// The rate in percent: the percent of the list for a rate that bears VAT, 0 % for the zero
    /// rates; `None` for an exemption, a supply that is not an object of VAT and a seller who is
    /// not a VAT payer.
    pub fn percent(&self, rate: VatRate) -> Option<Percent> {
        match rate.kind() {
            VatRateKind::Taxed => self.of_rate(rate).map(|r| r.percent),
            VatRateKind::Zero => Some(Percent::ZERO),
            VatRateKind::Exempt | VatRateKind::NotObject | VatRateKind::NonPayer => None,
        }
    }

    /// The percent of a rate code ([`VatRates::percent`]); `None` for an unknown code.
    pub fn percent_of(&self, code: &str) -> Option<Percent> {
        VatRate::parse(code).and_then(|r| self.percent(r))
    }

    /// The rate in basis points, as `vat_events.rateBp` keeps it (2000 for 20 %); 0 for the
    /// rates without VAT and unknown codes.
    pub fn bp(&self, rate: VatRate) -> i64 {
        if rate.is_taxed() {
            match self.of_rate(rate) {
                Some(r) => r.bp,
                None => 0,
            }
        } else {
            0
        }
    }

    /// The taxed rate in force whose basis points are `bp` (turns `vat_events.rateBp` back into its
    /// rate). `None` for 0 (no VAT, an unknown rate) and for basis points that no rate in force
    /// has.
    pub fn taxed_of_bp(&self, bp: i64) -> Option<VatRate> {
        self.in_force
            .iter()
            .find(|x| x.rate.is_taxed() && x.bp == bp)
            .map(|x| x.rate)
    }

    /// The basis points of a rate code ([`VatRates::bp`]).
    pub fn bp_of(&self, code: &str) -> i64 {
        match VatRate::parse(code) {
            Some(r) => self.bp(r),
            None => 0,
        }
    }

    /// The rate of a code as a fraction with two decimals (`"20"` → `0.20`, the zero rates → 0),
    /// as texts and attributes write it; `None` for `EXEMPT`, `NON_PAYER`, `NOT_OBJECT` and
    /// unknown codes.
    pub fn fraction(&self, code: &str) -> Option<kernel::Decimal> {
        self.percent_of(code).map(|p| {
            if p.is_zero() {
                kernel::Decimal::ZERO
            } else {
                // not-a-norm: algorithm: a unit conversion, percent to a fraction (× 0.01)
                p.value() * kernel::Decimal::new(1, 2)
            }
        })
    }

    /// The VAT added on top of a hryvnia amount without VAT at the rate (`net × rate`, rounded to
    /// the kopeck half away from zero: `Rounding::Kopeck`, п. 4 абз. 2 Порядку № 1307), and the
    /// amount with VAT; a rate without VAT gives no VAT.
    pub fn on_net(&self, rate: VatRate, net: NetAmount) -> VatSplit {
        match self.percent(rate) {
            Some(p) => net.with_vat(p, Rounding::Kopeck),
            None => VatSplit::without_vat(net.amount()),
        }
    }

    /// The VAT included in a hryvnia amount with VAT at the rate («у т. ч. ПДВ»:
    /// `gross × rate / (1 + rate)`, rounded to the kopeck half away from zero), and the amount
    /// without VAT; a rate without VAT gives no VAT.
    pub fn in_gross(&self, rate: VatRate, gross: GrossAmount) -> VatSplit {
        match self.percent(rate) {
            Some(p) => gross.split_vat(p, Rounding::Kopeck),
            None => VatSplit::without_vat(gross.amount()),
        }
    }

    /// The VAT added on top of a document's lines of one rate: the VAT of their total volume,
    /// distributed over the lines by the largest remainder (Порядок № 1307 п. 16: rows II–V of the
    /// tax invoice «виходячи з обсягів постачання»; [`NetAmount::with_vat_by_lines`]). A rate
    /// without VAT gives no VAT.
    pub fn on_net_lines(&self, rate: VatRate, lines: &[NetAmount]) -> Vec<VatSplit> {
        match self.percent(rate) {
            Some(p) => NetAmount::with_vat_by_lines(lines, p),
            None => lines
                .iter()
                .map(|l| VatSplit::without_vat(l.amount()))
                .collect(),
        }
    }

    /// The VAT included in the lines of one rate of a document: that in their total,
    /// distributed over them by the largest remainder
    /// ([`GrossAmount::split_vat_by_lines`]); no VAT for a rate without one.
    pub fn in_gross_lines(&self, rate: VatRate, lines: &[GrossAmount]) -> Vec<VatSplit> {
        match self.percent(rate) {
            Some(p) => GrossAmount::split_vat_by_lines(lines, p),
            None => lines
                .iter()
                .map(|l| VatSplit::without_vat(l.amount()))
                .collect(),
        }
    }

    /// The basic rate on the date (пп. «а» п. 193.1, п. 194.1 ПКУ): the list row marked «основна».
    /// A version without such a row is an error that names the norm.
    pub fn standard(&self) -> Result<VatRate> {
        self.in_force
            .iter()
            .find(|r| r.standard)
            .map(|r| r.rate)
            .ok_or_else(|| {
                Error::business(format!(
                    "Норма «{}» на {}: у переліку немає основної ставки ПДВ — позначте її у версії \
                     норми в «Нормах законодавства»",
                    VAT_RATES_LIST.code(),
                    kernel::format_date_ua(self.date)
                ))
            })
    }

    /// The percent of the basic rate on the date ([`VatRates::standard`]).
    pub fn standard_percent(&self) -> Result<Percent> {
        let rate = self.standard()?;
        self.percent(rate).ok_or_else(|| {
            Error::internal(format!("основна ставка ПДВ «{}» без відсотка", rate.code()))
        })
    }

    /// The rate code for a rate in basis points: the nearest rate in the list (the higher of two
    /// equally near ones). `None` for zero or less, because basis points cannot tell apart a zero
    /// rate of an export, a zero rate on the customs territory, an exemption and a supply that is
    /// not an object of VAT: the producer of such an event writes its code in `attrs.vatRate`
    /// ([`super::VatEvent::rate`]).
    pub fn code_from_bp(&self, bp: i64) -> Option<&'static str> {
        if bp <= 0 {
            return None;
        }
        let mut best: Option<RateOf> = None;
        for r in &self.known {
            let closer = match best {
                None => true,
                Some(b) => {
                    let (d, db) = ((r.bp - bp).abs(), (b.bp - bp).abs());
                    d < db || (d == db && r.bp > b.bp)
                }
            };
            if closer {
                best = Some(*r);
            }
        }
        best.map(|r| r.rate.code())
    }

    /// Infers the rate code of an event that carries a gross amount and its VAT but no rate:
    /// `vat / (gross − vat)` in whole basis points, then the nearest rate in the list
    /// ([`VatRates::code_from_bp`]). `None` without VAT (or without a net amount): no rate that
    /// bears VAT applies, and the amounts do not say which rate without VAT it is. A VAT so far
    /// above its net that the ratio does not fit a number is an error (no rate is like that), not
    /// the highest rate.
    pub fn infer_code(
        &self,
        gross: kernel::Amount,
        vat: kernel::Amount,
    ) -> Result<Option<&'static str>> {
        let net = gross - vat;
        if vat.is_zero() || net.is_zero() {
            return Ok(None);
        }
        let bp = vat
            .decimal()
            // not-a-norm: algorithm: a unit conversion to basis points (1 = 10 000 bp) of a rate
            // found from the amounts
            .checked_mul(kernel::Decimal::from(10_000))
            .and_then(|v| v.checked_div(net.decimal()))
            // Whole basis points, half away from zero: an intermediate value of the classification.
            .map(|r| r.round_dp_with_strategy(0, kernel::ROUNDING))
            // saturate: basis points out of `i64` are none (the error below names the rate)
            .and_then(|r| i64::try_from(r).ok())
            .ok_or_else(|| {
                Error::business(format!(
                    "Ставку ПДВ події не визначити: ПДВ {vat} неспівмірний із сумою без ПДВ {net}"
                ))
            })?;
        Ok(self.code_from_bp(bp))
    }

    /// The rate code of a `vat_events` movement whose `attrs.vatRate` gives no rate code: the rate
    /// that bears VAT by its basis points, otherwise by its amounts ([`VatRates::infer_code`]); a
    /// movement without VAT is a supply without VAT, `EXEMPT`. The producers of events at a zero
    /// rate, an exemption or a supply that is not an object of VAT write their code
    /// ([`super::VatEvent::rate`]). A reader that does not accept the code of a seller who is not a
    /// VAT payer (`NON_PAYER`) reads such an event the same way.
    pub fn undeclared_code(
        &self,
        bp: i64,
        gross: kernel::Amount,
        vat: kernel::Amount,
    ) -> Result<&'static str> {
        if let Some(code) = self.code_from_bp(bp) {
            return Ok(code);
        }
        match self.infer_code(gross.abs(), vat.abs())? {
            Some(code) => Ok(code),
            // No VAT and no code: a supply without VAT (the reading of the VAT module, E8d6).
            None => Ok(EXEMPT),
        }
    }

    /// Whether a rate code applies on the date. A code that bears VAT applies if the version in
    /// force has it (ПКУ п. 193.1; laws have no retroactive force: Конституція України, ст. 58
    /// ч. 1); the zero rates (ст. 195), `EXEMPT` (ст. 197), `NOT_OBJECT` (ст. 196) and unknown
    /// codes always apply.
    pub fn in_force(&self, code: &str) -> bool {
        match VatRate::parse(code) {
            Some(r) if r.is_taxed() => self.in_force.iter().any(|x| x.rate == r),
            Some(_) | None => true,
        }
    }

    /// Why a rate code cannot be applied on the date of a document: the text of the field error of
    /// the row rate and of the rule `engine.vat_rate_valid_on_date`. `None` if the code applies.
    /// The date bound and the norm are those of the list version that brings the code in (or leaves
    /// it out): its start, article and act.
    pub fn not_in_force(&self, code: &str) -> Option<String> {
        if self.in_force(code) {
            return None;
        }
        let rate = VatRate::parse(code)?;
        let has = |rows: &[RateOf]| rows.iter().any(|r| r.rate == rate);
        let label = PAYMENT_VAT_RATES
            .iter()
            .find(|(c, _)| *c == code)
            // saturate: a code without a label of its list is shown as it is
            .map_or(code, |(_, l)| l);
        let norm = |v: &NormVersion| {
            if v.act.is_empty() {
                v.legal_ref.clone()
            } else {
                format!("{}, {}", v.legal_ref, v.act)
            }
        };
        // A later redaction brings the code in.
        let starts = self
            .redactions
            .iter()
            .find(|(v, rows)| v.valid_from > self.date && has(rows));
        let bounds = match starts {
            Some((v, _)) => format!(
                "застосовується з {} ({})",
                kernel::format_date_ua(v.valid_from),
                norm(v)
            ),
            None => {
                // An earlier version had the code, and the next one left it out.
                let left = self
                    .redactions
                    .iter()
                    .filter(|(v, rows)| v.valid_from <= self.date && !has(rows))
                    .find(|(v, _)| {
                        self.redactions
                            .iter()
                            .any(|(w, rows)| w.valid_from < v.valid_from && has(rows))
                    })?;
                format!(
                    "застосовувалася до {} ({})",
                    kernel::format_date_ua(
                        // saturate: the first date has no previous day: itself
                        left.0.valid_from.pred_opt().unwrap_or(left.0.valid_from)
                    ),
                    norm(&left.0)
                )
            }
        };
        Some(format!(
            "ставка ПДВ {label} {bounds}, а дата документа — {}: оберіть ставку, чинну на дату операції",
            kernel::format_date_ua(self.date)
        ))
    }
}

/// The rates of a `vat_rates` version: every row is the code of a rate that bears VAT, with a
/// percent in whole basis points.
fn rows_of(v: &NormVersion) -> Result<Vec<RateOf>> {
    let mut out = Vec::new();
    for row in VAT_RATES_LIST.rows(&v.value)? {
        let bad = |what: &str| {
            Error::business(format!(
                "Норма «{}», версія з {}: {what}",
                VAT_RATES_LIST.code(),
                kernel::format_date_ua(v.valid_from)
            ))
        };
        let rate = VatRate::parse(&row.code)
            .filter(|r| r.is_taxed())
            .ok_or_else(|| {
                bad(&format!(
                    "«{}» не є кодом ставки ПДВ з графи податкової накладної",
                    row.code
                ))
            })?;
        let bp = row
            .percent
            .value()
            .checked_mul(kernel::Decimal::ONE_HUNDRED)
            .filter(|b| b.fract().is_zero())
            // saturate: basis points out of `i64` are none (the error below names the rate)
            .and_then(|b| i64::try_from(b).ok())
            .ok_or_else(|| {
                bad(&format!(
                    "ставка {} % не є цілим числом базисних пунктів",
                    row.percent
                ))
            })?;
        out.push(RateOf {
            rate,
            percent: row.percent,
            bp,
            standard: row.standard,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    /// The built-in versions of `vat_rates` from the data file of the core.
    fn builtin() -> Vec<NormVersion> {
        crate::platform::ledger::norm_data::parse(&crate::norm_data!("norms/engine.yaml"), "engine")
            .unwrap()
            .into_iter()
            .map(|b| b.version)
            .filter(|v| v.code == VAT_RATES_LIST.code())
            .collect()
    }

    fn on(day: &str) -> VatRates {
        VatRates::of_versions(&builtin(), d(day)).unwrap()
    }

    #[test]
    fn the_codes_and_their_kinds() {
        for zero in [VAT_ZERO_EXPORT, VAT_ZERO_DOMESTIC] {
            assert!(is_zero_vat_rate(zero) && has_percent(zero), "{zero}");
        }
        // A bare `0` is not a code: a zero rate always says which one it is (ст. 195 ПКУ).
        assert_eq!(VatRate::parse("0"), None);
        assert!(!is_known_rate("0") && !is_zero_vat_rate("0") && !has_percent("0"));
        assert!(!is_zero_vat_rate("EXEMPT") && !has_percent("EXEMPT"));
        assert!(!has_percent(VAT_NOT_OBJECT) && !is_zero_vat_rate(VAT_NOT_OBJECT));
        for (code, _) in VAT_RATES {
            assert!(
                has_percent(code) || matches!(*code, "EXEMPT" | VAT_NOT_OBJECT),
                "{code}"
            );
            assert!(is_known_rate(code));
        }
        assert!(!is_known_rate("5"));
        // The options of a payment are the options of rows and «продавець не є платником ПДВ».
        let rows: Vec<_> = VAT_RATES.iter().map(|(c, _)| *c).collect();
        let mut payment: Vec<_> = PAYMENT_VAT_RATES.iter().map(|(c, _)| *c).collect();
        payment.retain(|c| *c != NON_PAYER);
        assert_eq!(rows, payment);
        assert!(!is_known_rate(NON_PAYER) && !has_percent(NON_PAYER));
        let label = |code| {
            PAYMENT_VAT_RATES
                .iter()
                .find(|(c, _)| *c == code)
                .unwrap()
                .1
        };
        assert_eq!(label(NON_PAYER), "Без ПДВ — продавець не є платником ПДВ");
        assert_eq!(
            label(EXEMPT),
            "Звільнено від ПДВ (ст. 197, підрозд. 2 розд. XX ПКУ)"
        );
        for r in VatRate::ALL {
            assert_eq!(
                r.has_percent(),
                matches!(r.kind(), VatRateKind::Taxed | VatRateKind::Zero)
            );
            assert_eq!(r.is_taxed(), r.kind() == VatRateKind::Taxed, "{r:?}");
        }
    }

    /// The codes read from the list give the fractions `0.20`, `0.14`, `0.07` and `0`, the basis
    /// points 2000, 1400 and 700, and the VAT, with the same text.
    #[test]
    fn the_percents_come_from_the_list() {
        let r = on("2026-01-01");
        let by_hand = |code: &str| match code {
            "20" => Some(("0.20", 2000)),
            "14" => Some(("0.14", 1400)),
            "7" => Some(("0.07", 700)),
            VAT_ZERO_EXPORT | VAT_ZERO_DOMESTIC => Some(("0", 0)),
            _ => None,
        };
        for code in VatRate::ALL
            .iter()
            .map(|r| r.code())
            .chain(["", "0", "5", "exempt", "0.2"])
        {
            let got = r.fraction(code).map(|f| (f.to_string(), r.bp_of(code)));
            let want = by_hand(code).map(|(f, bp)| (f.to_string(), bp));
            assert_eq!(got, want, "{code}");
        }
        assert_eq!(r.bp_of(NON_PAYER), 0);
        assert_eq!(r.standard().unwrap(), VatRate::Twenty);
        assert_eq!(r.standard_percent().unwrap(), Percent::from_int(20));
        let gross = GrossAmount::from_amount(kernel::Amount::from_int(120));
        let split = r.in_gross(VatRate::Twenty, gross);
        assert_eq!(
            (split.net().amount(), split.vat()),
            (kernel::Amount::from_int(100), kernel::Amount::from_int(20))
        );
        assert!(r.in_gross(VatRate::Exempt, gross).vat().is_zero());
        let net = NetAmount::from_amount(kernel::Amount::from_int(100));
        assert_eq!(
            r.on_net(VatRate::Seven, net).vat(),
            kernel::Amount::from_int(7)
        );
        assert!(r.on_net(VatRate::NonPayer, net).vat().is_zero());
    }

    /// `code_from_bp` and `infer_code` switch codes at the midpoints 1050 and 1700 between the
    /// rates of the list. Zero basis points and no VAT give no code, because they cannot tell the
    /// zero rates, an exemption and a supply that is not an object of VAT apart.
    #[test]
    fn the_nearest_rate_of_the_list() {
        let r = on("2026-01-01");
        let old = |b: i64| match b {
            b if b <= 0 => None,
            b if b < 1050 => Some("7"),
            b if b < 1700 => Some("14"),
            _ => Some("20"),
        };
        for bp in [
            -5, 0, 1, 700, 1049, 1050, 1051, 1399, 1400, 1699, 1700, 2000, 5000,
        ] {
            assert_eq!(r.code_from_bp(bp), old(bp), "{bp}");
        }
        let a = |s: &str| s.parse::<kernel::Amount>().unwrap();
        assert_eq!(r.infer_code(a("1200"), a("200")).unwrap(), Some("20"));
        assert_eq!(r.infer_code(a("107"), a("7")).unwrap(), Some("7"));
        assert_eq!(r.infer_code(a("100"), a("0")).unwrap(), None);
        // An event that does not give its code: by the basis points, by the amounts, else a supply
        // without VAT.
        assert_eq!(r.undeclared_code(700, a("0"), a("0")).unwrap(), "7");
        assert_eq!(r.undeclared_code(0, a("-1200"), a("-200")).unwrap(), "20");
        assert_eq!(r.undeclared_code(0, a("100"), a("0")).unwrap(), "EXEMPT");
    }

    /// The redactions of the list: 20 % from 01.10.1997, 7 % from 01.04.2014,
    /// 14 % from 01.03.2021; none before 01.10.1997.
    #[test]
    fn the_redactions_and_their_bounds() {
        assert!(VatRates::of_versions(&builtin(), d("1997-09-30")).is_err());
        let r = on("1997-10-01");
        assert!(r.in_force("20") && !r.in_force("7") && !r.in_force("14"));
        assert!(
            on("2014-03-31")
                .not_in_force("7")
                .unwrap()
                .contains("застосовується з 01.04.2014")
        );
        assert_eq!(on("2014-04-01").not_in_force("7"), None);
        assert_eq!(
            on("2021-02-26").not_in_force("14").as_deref(),
            Some(
                "ставка ПДВ 14% застосовується з 01.03.2021 (пп. «г» п. 193.1 ПКУ, Закон № 1115-IX), а дата документа — 26.02.2021: оберіть ставку, чинну на дату операції"
            )
        );
        assert_eq!(on("2021-03-01").not_in_force("14"), None);
        for code in ["20", VAT_ZERO_EXPORT, "EXEMPT", VAT_NOT_OBJECT] {
            assert_eq!(on("2015-01-01").not_in_force(code), None, "{code}");
        }
        // A code that is not in force gets the percent of the nearest version: the document is
        // still computed, and its rule says the rate does not apply.
        assert_eq!(
            on("2021-02-26").percent(VatRate::Fourteen),
            Some(Percent::from_int(14))
        );
    }
}
