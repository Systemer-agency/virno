//! The tax profile as a type: which combinations of the kind of person, the tax system, the group,
//! the rate of the 3rd group, the VAT status and the Дія Сіті resident status the law allows. There
//! is one closed type, [`OrgTax`], and one check, [`ProfileRules::check`], for every surface that
//! sets the profile (the wizard `setup.preview` and `org.create`, the card of an organization, the
//! document «Податковий статус», the status of a Дія Сіті resident).
//!
//! An illegal combination cannot be built: a legal entity has no groups 1–2 ([`LegalTax`]); a
//! single tax payer of the 3rd group has its own rate and VAT status ([`Single3`]: the rate with
//! the VAT status it is chosen with, or 3 % without the VAT after the cancellation of the
//! registration as a VAT payer, пп. 5 п. 293.8); the groups 1–2 are not VAT payers
//! ([`FopTax::vat_payer`]); and a Дія Сіті resident is made only from a legal entity
//! ([`DiiaResident::new`]). What the type cannot express (a group 1 with employees, the date of a
//! change of the group, the rate or the system, the window of 3 % without the VAT, the lower bound
//! of the accounting) is checked by [`ProfileRules::check`], each rejection with its norm.
//!
//! Norms: ПКУ п. 291.4 (пп. 1–4: the groups and who may choose them), п. 293.3 (пп. 1, 2: the rates
//! 3 % and 5 % of the 3rd group by the VAT status), пп. 4, 5 п. 293.8 and абз. 2 п. 298.6 (who
//! chooses 3 %; on cancellation of the VAT, 3 % to the end of the quarter), пп. 298.1.4, 298.2.2,
//! 298.2.3, п. 299.10 (a change of the system from the first day of a quarter), пп. 297.1.3 (the
//! groups 1–2 are not VAT payers **(unverified:** підпункт**)**), п. 9 підрозд. 8 розд. XX (the
//! rate 2 % of the martial law, 01.04.2022–31.07.2023), Закон № 1667-IX ст. 5 (a resident of Дія
//! Сіті is a legal entity).
//!
//! The lower bound of the accounting: the program keeps the accounting from the day the Податковий
//! кодекс came into force, and for a single tax payer from the day глава 1 розд. XIV ПКУ came into
//! force (the simplified system before that, under Указ № 727/98, is not modelled). These are the
//! norms of the core ([`AccountingFloors`]): not a norm of the law but a declared bound of the
//! program with its basis.

use chrono::NaiveDate;

use super::status::TaxSystem;
use crate::accounting::catalogs::{OrgKind, OrgTaxSystem};
use crate::error::FieldError;
use crate::notice::{EngineRecordNotice, Notice};

/// The earliest dates the accounting in the program can start: the core norms `accounting_floor`
/// (the Податковий кодекс in force) and `single_tax_accounting_floor` (глава 1 розд. XIV ПКУ in
/// force). They are bounds of the program with their basis, read from the data like every dated
/// parameter ([`AccountingFloors::load`]). The history before the start is entered as «Обороти до
/// початку обліку».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountingFloors {
    /// The general system.
    pub general: NaiveDate,
    /// The single tax.
    pub single: NaiveDate,
}

impl AccountingFloors {
    /// Loads the bounds from the norms: the first day each of them is in force.
    pub fn load<C: crate::posting::BoundedReads + ?Sized>(ctx: &C) -> crate::error::Result<Self> {
        use crate::accounting::norms::keys::{ACCOUNTING_FLOOR, SINGLE_TAX_ACCOUNTING_FLOOR};
        let since =
            |n: crate::accounting::norms::keys::NormSwitch| -> crate::error::Result<NaiveDate> {
                n.versions(ctx)?
                    .into_iter()
                    .find(|v| v.value.trim() == "1")
                    .map(|v| v.valid_from)
                    .ok_or_else(|| {
                        crate::error::Error::internal(format!(
                            "норма «{}» не має версії, з якої діє",
                            n.code()
                        ))
                    })
            };
        Ok(AccountingFloors {
            general: since(ACCOUNTING_FLOOR)?,
            single: since(SINGLE_TAX_ACCOUNTING_FLOOR)?,
        })
    }

    /// The bound for a tax system: the single tax has its own, otherwise the general one applies.
    pub fn of(&self, system: TaxSystem) -> NaiveDate {
        if system.is_general() {
            self.general
        } else {
            self.single
        }
    }

    /// The error message for an accounting start before the bound of the system, the same on every
    /// surface (the wizard, the card, «Податковий статус», the opening balances).
    pub fn refusal(&self, system: TaxSystem) -> String {
        let floor = kernel::format_date_ua(self.of(system));
        if system.is_general() {
            format!(
                "Облік у програмі можна вести з {floor} (набрання чинності Податковим кодексом України); історію до початку обліку вводять документом «Обороти до початку обліку»"
            )
        } else {
            format!(
                "Облік платника єдиного податку в програмі можна вести з {floor} (набрання чинності главою 1 розд. XIV ПКУ); історію до початку обліку вводять документом «Обороти до початку обліку»"
            )
        }
    }
}

/// The rate of the single tax of the 3rd group that the payer chose (п. 293.3 ПКУ). The VAT status
/// is a separate attribute of the dated status ([`Single3`]): a payer chooses a rate together with
/// its VAT status ([`Rate3::chosen_with_vat`]), but keeps 3 % to the end of the quarter in which
/// its registration as a VAT payer is cancelled (пп. 5 п. 293.8 ПКУ, [`Vat3Status::Cancelled`]).
///
/// The codes are those of the document «Податковий статус» (`WITH_VAT`, `WITHOUT_VAT`,
/// `TWO_PERCENT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, crate::CodeEnum)]
pub enum Rate3 {
    /// 3 % of the income, chosen by a VAT payer (пп. 1 п. 293.3 ПКУ).
    #[value(code = "WITH_VAT")]
    Vat3,
    /// 5 % of the income, for a non-payer of VAT (пп. 2 п. 293.3 ПКУ).
    #[value(code = "WITHOUT_VAT")]
    NoVat5,
    /// 2 % of the income under martial law (п. 9 підрозд. 8 розд. XX ПКУ, 01.04.2022–31.07.2023),
    /// without the VAT (пп. 9.5).
    #[value(code = "TWO_PERCENT")]
    Martial2,
}

impl Rate3 {
    /// The VAT status the rate is chosen with (пп. 1, 2 п. 293.3, пп. 9.5 п. 9 підрозд. 8 розд. XX
    /// ПКУ): 3 % for a VAT payer, 5 % and 2 % for a non-payer. This is what a surface offers with a
    /// rate (the wizard, the list of the rates); the profile keeps the VAT status separately
    /// ([`Single3::vat_payer`]).
    pub fn chosen_with_vat(self) -> bool {
        match self {
            Rate3::Vat3 => true,
            Rate3::NoVat5 | Rate3::Martial2 => false,
        }
    }

    /// The ordinary rate for a VAT status (3 % for a payer, 5 % for a non-payer).
    pub fn of_vat(vat_payer: bool) -> Self {
        if vat_payer {
            Rate3::Vat3
        } else {
            Rate3::NoVat5
        }
    }
}

/// The VAT status of a payer of the 3rd group, an attribute of the dated status separate from its
/// rate: the registration as a VAT payer is cancelled on a date (п. 184.2 ПКУ), while the rate
/// changes only from the first day of a quarter (пп. 5 п. 293.8, абз. 2 п. 298.6 ПКУ).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Vat3Status {
    /// Registered as a VAT payer: the rate 3 % (пп. 1 п. 293.3 ПКУ).
    Payer,
    /// Not a VAT payer: the rate 5 % (пп. 2 п. 293.3 ПКУ) or 2 % (пп. 9.5).
    NonPayer,
    /// A 3 % payer's registration as a VAT payer is cancelled: it is not a VAT payer from `since`
    /// (the first day of the cancellation status), and the rate 3 % lasts to the end of the window
    /// ([`VatCancelWindow`]), пп. 5 п. 293.8 ПКУ (a provisional decision).
    Cancelled { since: NaiveDate },
}

/// The single tax of the 3rd group: the rate and the VAT status, only in the pairs the law allows.
/// These are the rate with the VAT status it is chosen with ([`Single3::of_rate`]), or 3 % after
/// the cancellation of the VAT ([`Single3::vat_cancelled`]; [`ProfileRules::check`] decides whether
/// the transition to it is legal on a date).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Single3 {
    rate: Rate3,
    vat: Vat3Status,
}

impl Single3 {
    /// The rate with the VAT status it is chosen with (п. 293.3 ПКУ).
    pub fn of_rate(rate: Rate3) -> Self {
        Single3 {
            rate,
            vat: if rate.chosen_with_vat() {
                Vat3Status::Payer
            } else {
                Vat3Status::NonPayer
            },
        }
    }

    /// The rate 3 % after the cancellation of the registration as a VAT payer: no VAT payer from
    /// `since` (пп. 5 п. 293.8 ПКУ).
    pub fn vat_cancelled(since: NaiveDate) -> Self {
        Single3 {
            rate: Rate3::Vat3,
            vat: Vat3Status::Cancelled { since },
        }
    }

    pub fn rate(self) -> Rate3 {
        self.rate
    }

    pub fn vat(self) -> Vat3Status {
        self.vat
    }

    /// Whether the payer is a VAT payer.
    pub fn vat_payer(self) -> bool {
        self.vat == Vat3Status::Payer
    }

    /// The first day of being a non-payer of VAT at the rate 3 % (`None` if the VAT status is that
    /// of the rate).
    pub fn vat_cancelled_since(self) -> Option<NaiveDate> {
        match self.vat {
            Vat3Status::Cancelled { since } => Some(since),
            Vat3Status::Payer | Vat3Status::NonPayer => None,
        }
    }
}

/// How long a payer of 3 % keeps the rate after the cancellation of its registration as a VAT payer
/// (a provisional decision). Under пп. 5 п. 293.8 ПКУ the payer «зобов'язаний перейти на сплату
/// єдиного податку за ставкою у розмірі 5 відсотків … або відмовитися від застосування спрощеної
/// системи», with the application «не пізніше ніж за 15 календарних днів до початку наступного
/// календарного кварталу»; under абз. 2 п. 298.6 the rate changes from the first day of the quarter
/// after the application; under п. 294.1 the tax period of the 3rd group is a quarter. The position
/// of the ДПС (позиція, не норма): ЗІР № 37464, № 36986 say 3 % to the end of the quarter and 5 %
/// from the next one; ЗІР № 41703, № 41186 say that with less than 15 days to the quarter, 3 %
/// applies in the next quarter too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VatCancelWindow {
    /// The last day to apply for the transition: «не пізніше ніж за 15 календарних днів», that is,
    /// 15 whole days between the application and the quarter, so the 16th day before it (15.06 for
    /// 01.07, 16.12 for 01.01), as the ДПС counts it (reported only in the press: «Дебет-Кредит»
    /// 12.06.2023, citing ГУ ДПС у Дніпропетровській області; **unverified**).
    pub apply_by: NaiveDate,
    /// The first day of the rate 5 % (or of the general system).
    pub five_from: NaiveDate,
    /// The cancellation came less than 15 days before the next quarter: the window spans it too.
    pub late: bool,
}

impl VatCancelWindow {
    /// The window of the cancellation from `since`, the first day of being a non-payer of VAT (the
    /// day after the cancellation). A cancellation not later than the last day of the application
    /// keeps 3 % to the end of its quarter; a later one keeps it to the end of the next quarter
    /// too. `days` is the term of the application (the norm
    /// `single_tax_vat_cancel_application_days`).
    pub fn of(since: NaiveDate, days: kernel::Days) -> Self {
        let quarter_after =
            |d: NaiveDate| kernel::dates::next_day(kernel::dates::last_day_of_quarter(d));
        let apply_by = |quarter: NaiveDate| apply_by(quarter, days);
        let next = quarter_after(since);
        if kernel::dates::prev_day(since) <= apply_by(next) {
            VatCancelWindow {
                apply_by: apply_by(next),
                five_from: next,
                late: false,
            }
        } else {
            let after = quarter_after(next);
            VatCancelWindow {
                apply_by: apply_by(after),
                five_from: after,
                late: true,
            }
        }
    }

    /// The last day of the rate 3 % without the VAT.
    pub fn last_day(&self) -> NaiveDate {
        kernel::dates::prev_day(self.five_from)
    }
}

/// The last day to apply for a change from `quarter` (its first day): «не пізніше ніж за N
/// календарних днів до початку … кварталу», that is, N whole days between the application and the
/// quarter (**unverified**: as the ДПС counts it, reported in the press).
pub fn apply_by(quarter: NaiveDate, days: kernel::Days) -> NaiveDate {
    kernel::dates::prev_day(kernel::dates::add_days(quarter, -days.get()))
}

/// The first day of the status of 3 % without the VAT that a profile from `date` continues or
/// enters after `previous`: the day of the cancellation in force, or `date` after a status of 3 %
/// of a VAT payer. `None` if no 3 % was in force before, so the state is not entered (пп. 4
/// п. 293.8 ПКУ: 3 % is not chosen without the VAT, neither from 5 % nor at the state
/// registration).
pub fn vat_cancelled_since(previous: Option<OrgTax>, date: Option<NaiveDate>) -> Option<NaiveDate> {
    let p = previous?.single3()?;
    if p.rate() != Rate3::Vat3 {
        return None;
    }
    p.vat_cancelled_since().or(date)
}

impl crate::platform::setup::DraftRate {
    /// The draft's rate of the 3rd group (`None` if the code matches no rate).
    pub fn rate3(&self) -> Option<Rate3> {
        Rate3::parse(self.code)
    }
}

/// The tax system of a legal entity: the general one or the single tax of the 3rd group. A legal
/// entity has no groups 1–2 (пп. 1, 2 п. 291.4 ПКУ), and the 4th group is not offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LegalTax {
    /// The general system; `vat` means registered as a VAT payer.
    General { vat: bool },
    /// The single tax of the 3rd group (пп. 3 п. 291.4 ПКУ): the rate and the VAT status.
    Single3(Single3),
}

/// The tax system of a ФОП.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FopTax {
    /// The general system (розд. IV ПКУ, ст. 177); `vat` means registered as a VAT payer.
    General { vat: bool },
    /// The single tax of the 1st group (пп. 1 п. 291.4 ПКУ): no VAT, no employees.
    Single1,
    /// The single tax of the 2nd group (пп. 2 п. 291.4 ПКУ): no VAT.
    Single2,
    /// The single tax of the 3rd group (пп. 3 п. 291.4 ПКУ): the rate and the VAT status.
    Single3(Single3),
}

impl FopTax {
    /// Whether the ФОП is a VAT payer.
    pub fn vat_payer(self) -> bool {
        match self {
            FopTax::General { vat } => vat,
            FopTax::Single1 | FopTax::Single2 => false,
            FopTax::Single3(s) => s.vat_payer(),
        }
    }
}

impl LegalTax {
    /// Whether the legal entity is a VAT payer.
    pub fn vat_payer(self) -> bool {
        match self {
            LegalTax::General { vat } => vat,
            LegalTax::Single3(s) => s.vat_payer(),
        }
    }
}

/// The tax profile of an organization by the kind of person: only the combinations the law allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrgTax {
    Legal(LegalTax),
    Fop(FopTax),
}

impl OrgTax {
    /// A legal entity or a ФОП.
    pub fn kind(self) -> OrgKind {
        match self {
            OrgTax::Legal(_) => OrgKind::Legal,
            OrgTax::Fop(_) => OrgKind::Fop,
        }
    }

    /// Whether the organization is a ФОП.
    pub fn is_fop(self) -> bool {
        matches!(self, OrgTax::Fop(_))
    }

    /// Whether the organization is a VAT payer.
    pub fn vat_payer(self) -> bool {
        match self {
            OrgTax::Legal(t) => t.vat_payer(),
            OrgTax::Fop(t) => t.vat_payer(),
        }
    }

    /// The system (`General` or a group of the single tax).
    pub fn tax_system(self) -> TaxSystem {
        TaxSystem::from(self.system())
    }

    /// The system as a value of the card's list (`organization.taxSystem`).
    pub fn system(self) -> OrgTaxSystem {
        match self {
            OrgTax::Legal(LegalTax::General { .. }) | OrgTax::Fop(FopTax::General { .. }) => {
                OrgTaxSystem::General
            }
            OrgTax::Fop(FopTax::Single1) => OrgTaxSystem::Single1,
            OrgTax::Fop(FopTax::Single2) => OrgTaxSystem::Single2,
            OrgTax::Legal(LegalTax::Single3(_)) | OrgTax::Fop(FopTax::Single3(_)) => {
                OrgTaxSystem::Single3
            }
        }
    }

    /// The single tax of the 3rd group (`None` for another system).
    pub fn single3(self) -> Option<Single3> {
        match self {
            OrgTax::Legal(LegalTax::Single3(s)) | OrgTax::Fop(FopTax::Single3(s)) => Some(s),
            OrgTax::Legal(LegalTax::General { .. })
            | OrgTax::Fop(FopTax::General { .. } | FopTax::Single1 | FopTax::Single2) => None,
        }
    }

    /// The rate of the 3rd group (`None` for another system).
    pub fn rate3(self) -> Option<Rate3> {
        self.single3().map(Single3::rate)
    }

    /// The legal entity in the profile (`None` for a ФОП): the only way to a [`DiiaResident`].
    pub fn legal(&self) -> Option<&LegalTax> {
        match self {
            OrgTax::Legal(t) => Some(t),
            OrgTax::Fop(_) => None,
        }
    }

    /// Builds the profile from the parts a surface stores (the kind, the system, the rate of the
    /// 3rd group, the VAT status), or returns the rejections of an illegal combination, each with
    /// its norm. A missing rate of the 3rd group means the ordinary rate of the VAT status (a card
    /// or a status written before the rate was asked for). `vat_cancelled_since` is the first day
    /// of the VAT cancellation the profile may be in ([`vat_cancelled_since`]; `None` if no status
    /// of 3 % preceded it): only with it is the rate 3 % without the VAT a valid profile (пп. 5
    /// п. 293.8 ПКУ).
    pub fn of_parts(
        kind: OrgKind,
        system: OrgTaxSystem,
        rate: Option<Rate3>,
        vat_payer: bool,
        vat_cancelled_since: Option<NaiveDate>,
    ) -> Result<Self, Vec<ProfileProblem>> {
        let mut out = Vec::new();
        let rate3 = |out: &mut Vec<ProfileProblem>| {
            // saturate: a status written before the rate was asked for gets the ordinary rate of
            // its VAT status (documented on of_parts)
            let rate = rate.unwrap_or(Rate3::of_vat(vat_payer));
            if let (Rate3::Vat3, false, Some(since)) = (rate, vat_payer, vat_cancelled_since) {
                return Single3::vat_cancelled(since);
            }
            if let Some(p) = rate_vat_contradiction(rate, vat_payer) {
                out.push(p);
            }
            Single3::of_rate(rate)
        };
        let tax = match (kind, system) {
            (OrgKind::Legal, OrgTaxSystem::General) => {
                OrgTax::Legal(LegalTax::General { vat: vat_payer })
            }
            (OrgKind::Legal, OrgTaxSystem::Single1 | OrgTaxSystem::Single2) => {
                out.push(ProfileProblem::error(
                    ProfileField::TaxSystem,
                    "Єдиний податок 1 і 2 груп застосовують лише фізичні особи — підприємці (пп. 1, 2 п. 291.4 ПКУ)",
                ));
                OrgTax::Legal(LegalTax::General { vat: vat_payer })
            }
            (OrgKind::Legal, OrgTaxSystem::Single3) => {
                OrgTax::Legal(LegalTax::Single3(rate3(&mut out)))
            }
            (OrgKind::Fop, OrgTaxSystem::General) => {
                OrgTax::Fop(FopTax::General { vat: vat_payer })
            }
            (OrgKind::Fop, g @ (OrgTaxSystem::Single1 | OrgTaxSystem::Single2)) => {
                if vat_payer {
                    out.push(ProfileProblem::error(
                        ProfileField::VatPayer,
                        "Платники єдиного податку 1 і 2 груп не є платниками ПДВ (пп. 297.1.3 ПКУ)",
                    ));
                }
                if g == OrgTaxSystem::Single1 {
                    OrgTax::Fop(FopTax::Single1)
                } else {
                    OrgTax::Fop(FopTax::Single2)
                }
            }
            (OrgKind::Fop, OrgTaxSystem::Single3) => OrgTax::Fop(FopTax::Single3(rate3(&mut out))),
        };
        if out.is_empty() { Ok(tax) } else { Err(out) }
    }
}

impl From<OrgTaxSystem> for TaxSystem {
    fn from(s: OrgTaxSystem) -> Self {
        s.tax_system()
    }
}

/// The rate of the 3rd group against the VAT status (пп. 1, 2 п. 293.3 ПКУ, пп. 9.5 п. 9
/// підрозд. 8 розд. XX): the refusal of both fields.
fn rate_vat_contradiction(rate: Rate3, vat_payer: bool) -> Option<ProfileProblem> {
    let text = match (rate, vat_payer) {
        (Rate3::Vat3, false) => {
            "Ставка єдиного податку 3 % — для платника ПДВ (пп. 1 п. 293.3 ПКУ): зареєструйтеся платником ПДВ або оберіть ставку 5 %. Без ПДВ ставку 3 % зберігає лише платник, якому анулювали реєстрацію платника ПДВ, — до кінця кварталу (пп. 5 п. 293.8 ПКУ): статус з підставою «Анулювання реєстрації платника ПДВ» після статусу 3 % з ПДВ"
        }
        (Rate3::NoVat5, true) => {
            "Ставка 5 % — для неплатника ПДВ (пп. 2 п. 293.3 ПКУ): платник ПДВ на групі 3 сплачує єдиний податок за ставкою 3 %"
        }
        (Rate3::Martial2, true) => {
            "Платник єдиного податку за ставкою 2 % не сплачує ПДВ (пп. 9.5 п. 9 підрозд. 8 розд. XX ПКУ)"
        }
        (Rate3::Vat3, true) | (Rate3::NoVat5 | Rate3::Martial2, false) => return None,
    };
    Some(ProfileProblem::error(ProfileField::Rate, text).also(ProfileField::VatPayer))
}

/// A Дія Сіті resident, made only from a legal entity (ст. 5 Закону № 1667-IX): a ФОП has no
/// [`LegalTax`] to give.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiiaResident {
    legal: LegalTax,
    status: super::regime::DiiaCity,
}

impl DiiaResident {
    /// A resident made from a legal entity and its status in the register.
    pub fn new(legal: &LegalTax, status: super::regime::DiiaCity) -> Self {
        DiiaResident {
            legal: *legal,
            status,
        }
    }

    /// The tax system of the resident.
    pub fn legal(&self) -> LegalTax {
        self.legal
    }

    /// The status of the register (the date of the entry, the startup, Дефенс Сіті).
    pub fn status(&self) -> super::regime::DiiaCity {
        self.status
    }
}

/// A profile field named by a rejection of [`ProfileRules::check`]; each surface maps it to its own
/// path (`draft.organization.taxSystem`, `data.taxSystem`, the header of the status).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProfileField {
    Kind,
    TaxSystem,
    Rate,
    VatPayer,
    HasEmployees,
    DiiaResident,
    DiiaStatusDate,
    DiiaSpecialFrom,
    /// The date the status takes effect (the document date, `accountingStartDate`).
    Date,
    Kveds,
}

/// A rejection or a warning from the profile rules: the fields it names and the text with its norm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileProblem {
    pub fields: Vec<ProfileField>,
    pub message: String,
    /// The catalogue code of a warning (the record is kept); `None` for a rejection.
    pub warning: Option<EngineRecordNotice>,
}

impl ProfileProblem {
    /// A rejection of a field.
    pub fn error(field: ProfileField, message: impl Into<String>) -> Self {
        ProfileProblem {
            fields: vec![field],
            message: message.into(),
            warning: None,
        }
    }

    /// A warning for a field, with its catalogue code.
    pub fn warning(
        code: EngineRecordNotice,
        field: ProfileField,
        message: impl Into<String>,
    ) -> Self {
        ProfileProblem {
            warning: Some(code),
            ..ProfileProblem::error(field, message)
        }
    }

    /// Whether the record is kept (a warning, not a refusal).
    pub fn is_warning(&self) -> bool {
        self.warning.is_some()
    }

    /// The problem at a surface's path: a warning becomes the notice of its code (with the action
    /// of the catalogue), a rejection becomes the error of the field.
    pub fn at(&self, path: impl Into<String>) -> FieldError {
        let e = FieldError::new(path, self.message.clone());
        match self.warning {
            Some(code) => Notice::on(code, e).into_field_error(),
            None => e,
        }
    }

    /// The notice of a warning at a surface's path; `None` for a rejection.
    pub fn notice(&self, path: impl Into<String>) -> Option<Notice> {
        self.warning
            .map(|code| Notice::on(code, FieldError::new(path, self.message.clone())))
    }

    /// Also attaches the same problem to another field.
    pub fn also(mut self, field: ProfileField) -> Self {
        self.fields.push(field);
        self
    }
}

/// The status of a Дія Сіті resident a surface sets (the wizard `draft.diiaCity`, the record of
/// the status).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiiaDraft {
    /// The date of entry in the register (`None` if not given).
    pub status_date: Option<NaiveDate>,
    /// The profit on the special conditions (the tax on withdrawn capital, п. 141.10 ПКУ).
    pub special: bool,
}

/// What a surface asks to record as the profile of an organization: the parts it has. It is the
/// shared input of [`ProfileRules::check`] for the wizard, the card, the document «Податковий
/// статус» and the status of a Дія Сіті resident.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the answers of a surface about the profile: a VAT payer, has employees, at the state registration, a forced transition — independent answers checked together by ProfileRules, read by name"
)]
pub struct ProfileDraft {
    pub kind: OrgKind,
    pub system: OrgTaxSystem,
    /// The rate of the 3rd group (`None` if not given, which means the ordinary rate of the VAT
    /// status).
    pub rate: Option<Rate3>,
    pub vat_payer: bool,
    /// The organization has employees (the card flag `hasEmployees`, the wizard).
    pub has_employees: bool,
    /// The status of a Дія Сіті resident (`None` if not a resident).
    pub diia: Option<DiiaDraft>,
    /// The date the profile takes effect: the date of the status document or the wizard's
    /// accounting start (`None` for the card, which has no date).
    pub date: Option<NaiveDate>,
    /// The profile in force before `date`. When a status changes, the group or the rate changes
    /// from the first day of a quarter; what counts is the difference between the profiles, not the
    /// name of the reason.
    pub previous: Option<OrgTax>,
    /// The profile begins at the state registration of a newly created person (a status with the
    /// reason «Державна реєстрація», or the wizard with a state registration date within the
    /// accounting): the rate 3 % of the 3rd group cannot be chosen on that day (пп. 298.1.2 абз. 2,
    /// пп. 4 п. 293.8 ПКУ).
    pub at_state_registration: bool,
    /// The status records a mandatory transition (the reason «Обов'язковий перехід»): after a
    /// decision to apply sanctions, a payer of the groups 1–2 leaves the single tax on the first
    /// day of a month (пп. 8 п. 299.10 ПКУ); every other transition happens on the first day of a
    /// quarter.
    pub forced_transition: bool,
    /// The day of the state registration recorded by the status in force before `date` (for a newly
    /// created person, its first status «Державна реєстрація»; `None` if there is none). A ФОП of
    /// the groups 1–2 is a single tax payer from the first day of the month after the month of its
    /// state registration, and on the general system before that (пп. 298.1.2 абз. 1 ПКУ).
    pub previous_registered_on: Option<NaiveDate>,
}

/// The norms the rules read on the date of the profile, filled in by the surface that owns them, so
/// the rules stay a pure function (a property test covers every combination). With `Default`, every
/// window is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProfileNorms {
    /// Whether the rate 2 % of the martial law may be chosen on the date: the norm
    /// `fop.g3_rate_martial` of `mod-fop` is in force on it (п. 9 підрозд. 8 розд. XX ПКУ;
    /// `NotInForce` outside 01.04.2022–31.07.2023).
    pub martial_rate_open: bool,
    /// The lower bounds of the accounting start (`None` if the surface has no start date, so no
    /// bound is checked).
    pub floors: Option<AccountingFloors>,
    /// How many calendar days before a quarter a single tax payer must apply: the norm
    /// `single_tax_vat_cancel_application_days` on the date (пп. 5 п. 293.8, абз. 2 п. 298.6 ПКУ).
    /// `None` if it is not in force or not read, and then there is no window of 3 % after the
    /// cancellation of the VAT.
    pub application_days: Option<kernel::Days>,
}

impl ProfileNorms {
    /// The term of the application for a cancellation of the VAT (the core norm
    /// `single_tax_vat_cancel_application_days`), with one rule for every reader. It is read on the
    /// first day without the VAT that the profile continues or enters after `previous`
    /// ([`vat_cancelled_since`]), else on `date` (the window that a status of 5 % after 3 % from
    /// `date` would open).
    pub fn application_days<C: crate::posting::BoundedReads + ?Sized>(
        ctx: &C,
        previous: Option<OrgTax>,
        date: NaiveDate,
    ) -> crate::error::Result<Option<kernel::Days>> {
        let on = match vat_cancelled_since(previous, Some(date)) {
            Some(since) => since,
            None => date,
        };
        crate::accounting::norms::keys::VAT_CANCEL_APPLICATION_DAYS.on(ctx, on)
    }

    /// Whether the rate 2 % of the martial law may be chosen on `on` (п. 9 підрозд. 8 розд. XX
    /// ПКУ): the module that keeps the rates of the 3rd group reports that the rate is in force on
    /// the date ([`crate::platform::setup::SetupStep::rate3_percent`], `fop.g3_rate_martial` of
    /// `mod-fop`). Without such a module the window is closed, and the core accepts 2 % on no date
    /// (every surface reads the window the same way).
    pub fn martial_rate_open(
        ctx: &dyn crate::posting::PostingReads,
        on: NaiveDate,
    ) -> crate::error::Result<bool> {
        for step in ctx.app().setup_steps() {
            if step
                .rate3_percent(ctx, Rate3::Martial2.code(), on)?
                .is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// The verdict of the rules: the profile when legal, the refusals and the warnings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileVerdict {
    /// The profile (`None` if rejected).
    pub tax: Option<OrgTax>,
    pub problems: Vec<ProfileProblem>,
}

impl ProfileVerdict {
    /// The refusals.
    pub fn errors(&self) -> impl Iterator<Item = &ProfileProblem> {
        self.problems.iter().filter(|p| !p.is_warning())
    }

    /// The warnings.
    pub fn warnings(&self) -> impl Iterator<Item = &ProfileProblem> {
        self.problems.iter().filter(|p| p.is_warning())
    }
}

/// The rules for the combinations of a profile that the law allows, in one function for every
/// surface.
pub struct ProfileRules;

impl ProfileRules {
    /// Checks a profile that a surface asks to record: the combination ([`OrgTax::of_parts`]), the
    /// rate of the martial law on the date, a group 1 with employees, a Дія Сіті resident, the date
    /// of a change of the group or the rate, and the lower bound of the accounting.
    pub fn check(draft: &ProfileDraft, norms: &ProfileNorms) -> ProfileVerdict {
        let mut problems = Vec::new();
        let tax = match OrgTax::of_parts(
            draft.kind,
            draft.system,
            draft.rate,
            draft.vat_payer,
            vat_cancelled_since(draft.previous, draft.date),
        ) {
            Ok(t) => Some(t),
            Err(p) => {
                problems.extend(p);
                None
            }
        };
        if let Some(t) = tax {
            if t.rate3() == Some(Rate3::Martial2) && !norms.martial_rate_open {
                problems.push(ProfileProblem::error(
                    ProfileField::Rate,
                    "Ставку 2 % (п. 9 підрозд. 8 розд. XX ПКУ) можна було обрати лише з 01.04.2022 по 31.07.2023: з 01.08.2023 платники повернулися на ставку, яку застосовували до переходу",
                ));
            }
            if draft.at_state_registration && t.rate3() == Some(Rate3::Vat3) {
                problems.push(rate3_at_state_registration());
            }
            if t == OrgTax::Fop(FopTax::Single1) && draft.has_employees {
                problems.push(
                    ProfileProblem::error(
                        ProfileField::HasEmployees,
                        "Платник єдиного податку першої групи не використовує праці найманих осіб (пп. 1 п. 291.4 ПКУ)",
                    )
                    .also(ProfileField::TaxSystem),
                );
            }
            if let Some(date) = draft.date {
                if let Some(floors) = norms.floors
                    && date < floors.of(t.tax_system())
                {
                    problems.push(ProfileProblem::error(
                        ProfileField::Date,
                        floors.refusal(t.tax_system()),
                    ));
                }
                if let Some(prev) = draft.previous
                    && changes_group_or_rate(prev, t)
                    && !is_quarter_start(date)
                {
                    // The lawful way after 3 % needs the window; before the norm is in force, only
                    // the rejection is given.
                    let hint = match norms.application_days {
                        Some(days) => rate3_until_quarter_hint(prev, t, date, days),
                        None => String::new(),
                    };
                    problems.push(ProfileProblem::error(
                        ProfileField::Date,
                        format!(
                            "Зміна групи чи ставки діє з першого числа кварталу (пп. 298.1.5, п. 298.6 ПКУ): вкажіть 1 січня, 1 квітня, 1 липня або 1 жовтня{hint}"
                        ),
                    ));
                }
                if let Some(prev) = draft.previous {
                    problems.extend(system_change(
                        prev,
                        t,
                        date,
                        draft.forced_transition,
                        draft.previous_registered_on,
                    ));
                    if let Some(days) = norms.application_days {
                        problems.extend(vat_cancellation(prev, t, date, days));
                    }
                }
            }
        }
        if let Some(diia) = draft.diia {
            if draft.kind == OrgKind::Fop {
                problems.push(ProfileProblem::error(
                    ProfileField::DiiaResident,
                    "Резидентом Дія Сіті може бути лише юридична особа (ст. 5 Закону № 1667-IX)",
                ));
            }
            if diia.status_date.is_none() {
                problems.push(ProfileProblem::error(
                    ProfileField::DiiaStatusDate,
                    "Вкажіть дату внесення організації до реєстру резидентів Дія Сіті",
                ));
            }
            if let (Some(on), Some(OrgTax::Legal(LegalTax::Single3(_)))) = (diia.status_date, tax) {
                problems.push(single_tax_of_resident(on, draft.date));
            }
        }
        ProfileVerdict {
            tax: tax.filter(|_| problems.iter().all(ProfileProblem::is_warning)),
            problems,
        }
    }
}

/// A legal entity on the single tax with the status of a Дія Сіті resident (the norm is direct).
/// The status may be acquired (ст. 5 Закону № 1667-IX names no ban on a single tax payer), but the
/// registration of the single tax payer is cancelled on the last day of the quarter in which it is
/// acquired (пп. 6 п. 299.10 ПКУ), and from the first day of the month after that quarter the
/// resident pays the profit tax on the general or, on application, on the special conditions
/// (пп. 10 пп. 298.2.3 ПКУ). A profile from that day on (`date`) is rejected; a profile before it,
/// or without a date (the record of the status), gets a warning that suggests recording the
/// transition.
fn single_tax_of_resident(status_date: NaiveDate, date: Option<NaiveDate>) -> ProfileProblem {
    let last = kernel::dates::last_day_of_quarter(status_date);
    let from = kernel::dates::next_day(last);
    match date {
        Some(d) if d >= from => ProfileProblem::error(
            ProfileField::TaxSystem,
            format!(
                "Резидент Дія Сіті не є платником єдиного податку з {}: статус набуто {}, реєстрацію платника єдиного податку анульовано {} (пп. 6 п. 299.10 ПКУ), з першого числа місяця після кварталу набуття статусу — податок на прибуток (пп. 10 пп. 298.2.3 ПКУ). Оберіть загальну систему",
                kernel::format_date_ua(from),
                kernel::format_date_ua(status_date),
                kernel::format_date_ua(last),
            ),
        )
        .also(ProfileField::DiiaStatusDate),
        Some(_) | None => ProfileProblem::warning(
            EngineRecordNotice::DiiaCitySingleTaxEnds,
            ProfileField::TaxSystem,
            format!(
                "Статус резидента Дія Сіті набуто {}: реєстрацію платника єдиного податку анулюють {} (пп. 6 п. 299.10 ПКУ), а з {} організація сплачує податок на прибуток — на загальних або, за заявою, на особливих умовах (пп. 10 пп. 298.2.3 ПКУ). Оформіть «Податковий статус» з підставою «Зміна системи оподаткування» з {}",
                kernel::format_date_ua(status_date),
                kernel::format_date_ua(last),
                kernel::format_date_ua(from),
                kernel::format_date_ua(from),
            ),
        ),
    }
}

/// After a status of 3 % of a VAT payer, a status of 5 % within the quarter is rejected by the
/// first-day-of-a-quarter rule; the hint names the lawful way: 3 % without the VAT to the end of
/// the cancellation window (пп. 5 п. 293.8 ПКУ). Empty for every other change.
fn rate3_until_quarter_hint(
    prev: OrgTax,
    now: OrgTax,
    date: NaiveDate,
    days: kernel::Days,
) -> String {
    let (Some(p), Some(Rate3::NoVat5)) = (prev.single3(), now.rate3()) else {
        return String::new();
    };
    // The cancellation in force, else the one that a status from `date` would record.
    let since = match p.vat() {
        Vat3Status::Cancelled { since } => since,
        Vat3Status::Payer => date,
        Vat3Status::NonPayer => return String::new(),
    };
    let window = VatCancelWindow::of(since, days);
    format!(
        ". Після анулювання реєстрації платника ПДВ до {} діє ставка 3 % без ПДВ (пп. 5 п. 293.8 ПКУ): залиште ставку 3 % і зніміть «Платник ПДВ», а ставку 5 % оформіть з {}",
        kernel::format_date_ua(window.last_day()),
        kernel::format_date_ua(window.five_from),
    )
}

/// A switch between the general system and the single tax on a day that is not the first day of a
/// quarter (норма пряма):
/// - the single tax → the general system: a voluntary opt-out takes effect «з першого числа місяця,
///   наступного за податковим (звітним) кварталом, у якому подано заяву» (пп. 298.2.2 ПКУ); a
///   mandatory one, from the first day of the month after the quarter in which the excess or the
///   violation occurred (пп. 298.2.3, п. 299.11). It is rejected; but a payer of the groups 1–2
///   forced out by a decision to apply sanctions loses the registration on the last day of the
///   month in which the decision is made (пп. 8 п. 299.10), so the first day of a month with the
///   reason «Обов'язковий перехід» gets a warning;
/// - the general system → the single tax: the application is due «не пізніше ніж за 15 календарних
///   днів до початку наступного календарного кварталу» (пп. 298.1.4 ПКУ), so it is rejected. A
///   newly created ФОП of the groups 1–2 is a single tax payer «з першого числа місяця, наступного
///   за місяцем, у якому відбулася державна реєстрація» (пп. 298.1.2 абз. 1): its general system
///   from the state registration (`registered_on`) and the group from the first day of the next
///   month are not a transition and are not rejected.
fn system_change(
    prev: OrgTax,
    now: OrgTax,
    date: NaiveDate,
    forced: bool,
    registered_on: Option<NaiveDate>,
) -> Option<ProfileProblem> {
    use chrono::Datelike;
    if is_quarter_start(date) {
        return None;
    }
    if let (TaxSystem::General, TaxSystem::SingleTax { group: 1 | 2 }, Some(r)) =
        (prev.tax_system(), now.tax_system(), registered_on)
        && date == kernel::dates::next_day(kernel::dates::last_day_of_month(r))
    {
        return None;
    }
    match (prev.tax_system(), now.tax_system()) {
        (TaxSystem::SingleTax { group }, TaxSystem::General) => {
            if forced && matches!(group, 1 | 2) && date.day() == 1 {
                return Some(ProfileProblem::warning(
                    EngineRecordNotice::ForcedGeneralFromMonth,
                    ProfileField::Date,
                    "Не з першого числа кварталу платник першої чи другої групи переходить на загальну систему лише після рішення про санкції: реєстрацію анулюють в останній день місяця рішення (пп. 8 п. 299.10 ПКУ). В інших випадках — з першого числа кварталу (пп. 298.2.3 ПКУ)",
                ));
            }
            Some(ProfileProblem::error(
                ProfileField::Date,
                "Перехід зі спрощеної системи на загальну діє з першого числа кварталу: добровільна відмова — з першого числа місяця, наступного за кварталом подання заяви (пп. 298.2.2 ПКУ), обов'язковий перехід — з першого числа місяця, наступного за кварталом порушення (пп. 298.2.3, п. 299.11 ПКУ). Вкажіть 1 січня, 1 квітня, 1 липня або 1 жовтня",
            ))
        }
        (TaxSystem::General, TaxSystem::SingleTax { .. }) => Some(ProfileProblem::error(
            ProfileField::Date,
            "Перехід із загальної системи на спрощену діє з першого числа кварталу: заяву подають не пізніше ніж за 15 календарних днів до початку наступного календарного кварталу (пп. 298.1.4 ПКУ). Вкажіть 1 січня, 1 квітня, 1 липня або 1 жовтня. Новоствореному платникові, який обрав спрощену систему під час реєстрації, оформіть статус з підставою «Державна реєстрація» (пп. 298.1.2 ПКУ)",
        )),
        (TaxSystem::General, TaxSystem::General)
        | (TaxSystem::SingleTax { .. }, TaxSystem::SingleTax { .. }) => None,
    }
}

/// The rules for the rate 3 % after the cancellation of the registration as a VAT payer (a
/// provisional decision), for a profile from `date` after `prev`:
/// - the cancellation (3 % of a VAT payer → 3 % without the VAT, on any day): a warning with the
///   last day of the application and the first day of 5 % (пп. 5 п. 293.8, абз. 2 п. 298.6 ПКУ);
/// - 3 % without the VAT continued from the first day of 5 % on: a warning. The payer is obliged to
///   move to 5 % or to the general system (пп. 5 п. 293.8 ПКУ), but the rate changes by
///   application, not by the lapse of the term (абз. 2 п. 298.6): a late application leaves 3 % in
///   the register, and the program does not know when it was filed;
/// - 5 % before that day (a cancellation less than 15 days before the quarter): a warning. It is
///   legal if the application was filed in time (ЗІР № 36986); otherwise the ДПС keeps 3 % for the
///   next quarter too (ЗІР № 41703, 41186).
fn vat_cancellation(
    prev: OrgTax,
    now: OrgTax,
    date: NaiveDate,
    days: kernel::Days,
) -> Vec<ProfileProblem> {
    let ua = kernel::format_date_ua;
    // Leaving the simplified system before the day the ДПС names (a cancellation less than 15 days
    // before the quarter) is treated like 5 %: legal if the application was filed in time.
    if let (Some(Vat3Status::Cancelled { since }), TaxSystem::General) =
        (prev.single3().map(Single3::vat), now.tax_system())
    {
        let w = VatCancelWindow::of(since, days);
        if date >= w.five_from {
            return Vec::new();
        }
        return vec![ProfileProblem::warning(
            EngineRecordNotice::VatCancelledLateInQuarter,
            ProfileField::Date,
            format!(
                "Реєстрацію платника ПДВ анульовано менш ніж за 15 календарних днів до {}. Загальна система з {} діє, якщо заяву про відмову від спрощеної системи подано до {} включно (пп. 5 п. 293.8 ПКУ; ЗІР № 36986); інакше, за позицією ДПС (ЗІР № 41703, 41186), до {} — єдиний податок за ставкою 3 %, а загальна система — з {}",
                ua(date),
                ua(date),
                ua(apply_by(date, days)),
                ua(w.last_day()),
                ua(w.five_from),
            ),
        )];
    }
    let (Some(p), Some(n)) = (prev.single3(), now.single3()) else {
        return Vec::new();
    };
    match (p.vat(), n.vat()) {
        (Vat3Status::Payer, Vat3Status::Cancelled { since }) => {
            let w = VatCancelWindow::of(since, days);
            let late = if w.late {
                " До наступного кварталу менше 15 днів, тож за позицією ДПС (ЗІР № 41703, 41186) ставка 3 % діє і в ньому."
            } else {
                ""
            };
            vec![ProfileProblem::warning(
                EngineRecordNotice::VatCancelledRate3Window,
                ProfileField::Rate,
                format!(
                    "Реєстрацію платника ПДВ анульовано: з {} — не платник ПДВ, ставка єдиного податку 3 % — до {} (пп. 5 п. 293.8 ПКУ; ЗІР № 37464).{late} Заяву про перехід на ставку 5 % або про відмову від спрощеної системи подайте не пізніше {} (пп. 5 п. 293.8, абз. 2 п. 298.6 ПКУ) і оформіть «Податковий статус» з {}",
                    ua(since),
                    ua(w.last_day()),
                    ua(w.apply_by),
                    ua(w.five_from),
                ),
            )]
        }
        (Vat3Status::Cancelled { since }, Vat3Status::Cancelled { .. }) => {
            let w = VatCancelWindow::of(since, days);
            if date < w.five_from {
                return Vec::new();
            }
            vec![
                ProfileProblem::warning(
                    EngineRecordNotice::Rate3AfterWindow,
                    ProfileField::Rate,
                    format!(
                        "Ставка 3 % без реєстрації платника ПДВ (не платник з {}) діяла до {}: з {} платник зобов'язаний перейти на ставку 5 % або відмовитися від спрощеної системи (пп. 5 п. 293.8 ПКУ). Проводьте статус, лише якщо так записано в реєстрі платників єдиного податку (заяву подано із запізненням): ставку для такого кварталу ПКУ прямо не називає",
                        ua(since),
                        ua(w.last_day()),
                        ua(w.five_from),
                    ),
                )
                .also(ProfileField::VatPayer),
            ]
        }
        (Vat3Status::Cancelled { since }, Vat3Status::NonPayer)
            if n.rate() == Rate3::NoVat5 && date < VatCancelWindow::of(since, days).five_from =>
        {
            let w = VatCancelWindow::of(since, days);
            vec![ProfileProblem::warning(
                EngineRecordNotice::VatCancelledLateInQuarter,
                ProfileField::Rate,
                format!(
                    "Реєстрацію платника ПДВ анульовано менш ніж за 15 календарних днів до {}. Ставка 5 % з {} діє, якщо заяву про зміну ставки подано до {} включно (пп. 5 п. 293.8, абз. 2 п. 298.6 ПКУ; ЗІР № 36986); інакше, за позицією ДПС (ЗІР № 41703, 41186), до {} — 3 %, а 5 % — з {}",
                    ua(date),
                    ua(date),
                    ua(apply_by(date, days)),
                    ua(w.last_day()),
                    ua(w.five_from),
                ),
            )]
        }
        (Vat3Status::Payer | Vat3Status::NonPayer | Vat3Status::Cancelled { .. }, _) => Vec::new(),
    }
}

/// Whether the first status of a new organization records its state registration, so that the
/// profile begins at it ([`ProfileDraft::at_state_registration`]): the date of the state
/// registration falls within the accounting, on or after `start` (the start of the accounting in
/// the wizard). The wizard step that posts the status (`mod-fop`) and the choice of the rates
/// (`setup.taxOption.list`) read it the same way.
pub fn begins_at_state_registration(registration: NaiveDate, start: NaiveDate) -> bool {
    registration >= start
}

/// The rejection of the rate 3 % of the 3rd group from the day of the state registration (the norm
/// is direct). A newly created person is a single tax payer from the day of its state registration
/// only at the rate of the 3rd group that «не передбачає сплату податку на додану вартість»
/// (пп. 298.1.2 абз. 2 ПКУ). пп. 4 п. 293.8 ПКУ names who may choose 3 %: a VAT payer moving to the
/// simplified system (пп. «а»), a payer of 5 % changing the rate from a quarter and registering as
/// a VAT payer (пп. «б»), and a non-payer moving to the simplified system or changing the group by
/// the registration as a VAT payer (пп. «в»). A person on the day of its state registration is not
/// among them, and the voluntary registration as a VAT payer begins on the first day of a month
/// (п. 183.9 ПКУ). The ДПС says the same (ЗІР 107.01.04 № 35291: «лише після здійснення реєстрації
/// платником податку на додану вартість»). The rejection covers the rate and the VAT status.
fn rate3_at_state_registration() -> ProfileProblem {
    ProfileProblem::error(
        ProfileField::Rate,
        "З дати державної реєстрації новостворений суб'єкт господарювання може обрати лише ставку групи 3 без ПДВ (пп. 298.1.2 ПКУ): ставку 3 % обирають після реєстрації платником ПДВ, з першого числа кварталу (пп. 4 п. 293.8 ПКУ). Оберіть 5 %, а перехід на 3 % оформіть «Податковим статусом» з підставою «Реєстрація платником ПДВ»",
    )
    .also(ProfileField::VatPayer)
}

/// Whether a change of the status changes the group of the single tax or its rate (such a change
/// takes effect from the first day of a quarter, пп. 298.1.5, п. 298.6 ПКУ), judged by the
/// difference between the two profiles, not by the name of the reason. A registration or a
/// cancellation of the VAT on the general system and a transition between the general system and
/// the single tax are not such changes.
pub fn changes_group_or_rate(before: OrgTax, after: OrgTax) -> bool {
    let (b, a) = (before.tax_system(), after.tax_system());
    match (b, a) {
        (TaxSystem::SingleTax { group: x }, TaxSystem::SingleTax { group: y }) => {
            x != y || before.rate3() != after.rate3()
        }
        (TaxSystem::General, _) | (_, TaxSystem::General) => false,
    }
}

fn is_quarter_start(d: NaiveDate) -> bool {
    use chrono::Datelike;
    d.day() == 1 && matches!(d.month(), 1 | 4 | 7 | 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    /// The norm `single_tax_vat_cancel_application_days` (пп. 5 п. 293.8, абз. 2 п. 298.6 ПКУ).
    const DAYS15: kernel::Days = kernel::Days::new(15);

    fn draft(kind: OrgKind, system: OrgTaxSystem, vat: bool) -> ProfileDraft {
        ProfileDraft {
            kind,
            system,
            rate: None,
            vat_payer: vat,
            has_employees: false,
            diia: None,
            date: None,
            previous: None,
            at_state_registration: false,
            forced_transition: false,
            previous_registered_on: None,
        }
    }

    #[test]
    fn a_legal_entity_has_no_groups_1_2() {
        for g in [OrgTaxSystem::Single1, OrgTaxSystem::Single2] {
            let v = ProfileRules::check(&draft(OrgKind::Legal, g, false), &ProfileNorms::default());
            assert!(v.tax.is_none());
            assert_eq!(v.errors().count(), 1);
        }
    }

    #[test]
    fn the_rate_of_the_3rd_group_decides_the_vat() {
        let mut d3 = draft(OrgKind::Fop, OrgTaxSystem::Single3, false);
        d3.rate = Some(Rate3::Vat3);
        let v = ProfileRules::check(&d3, &ProfileNorms::default());
        assert!(v.tax.is_none());
        assert_eq!(
            v.problems[0].fields,
            vec![ProfileField::Rate, ProfileField::VatPayer]
        );
        d3.vat_payer = true;
        let v = ProfileRules::check(&d3, &ProfileNorms::default());
        assert_eq!(v.tax.map(OrgTax::vat_payer), Some(true));
    }

    #[test]
    fn a_group_1_has_no_employees_and_no_vat() {
        let mut g1 = draft(OrgKind::Fop, OrgTaxSystem::Single1, true);
        g1.has_employees = true;
        let v = ProfileRules::check(&g1, &ProfileNorms::default());
        assert_eq!(
            v.errors().count(),
            1,
            "the VAT: of_parts stops before the rest"
        );
        g1.vat_payer = false;
        let v = ProfileRules::check(&g1, &ProfileNorms::default());
        assert_eq!(v.errors().count(), 1);
        assert_eq!(v.problems[0].fields[0], ProfileField::HasEmployees);
    }

    #[test]
    fn a_resident_of_diia_city_is_a_legal_entity() {
        let mut fop = draft(OrgKind::Fop, OrgTaxSystem::General, false);
        fop.diia = Some(DiiaDraft {
            status_date: Some(d("2026-01-15")),
            special: false,
        });
        let v = ProfileRules::check(&fop, &ProfileNorms::default());
        assert_eq!(v.problems[0].fields, vec![ProfileField::DiiaResident]);
    }

    /// Entry on 12.02.2027: the single tax ends on 31.03.2027, and the profit tax applies from
    /// 01.04.2027.
    #[test]
    fn a_resident_on_the_single_tax_passes_to_the_profit_tax_after_the_quarter() {
        let mut g3 = draft(OrgKind::Legal, OrgTaxSystem::Single3, false);
        g3.diia = Some(DiiaDraft {
            status_date: Some(d("2027-02-12")),
            special: false,
        });
        // The record of the status (no date): a warning with the day of the transition.
        let v = ProfileRules::check(&g3, &ProfileNorms::default());
        assert!(v.tax.is_some());
        assert_eq!(v.warnings().count(), 1);
        assert!(v.problems[0].message.contains("з 01.04.2027"));
        // A status in the quarter of the acquisition is still on the single tax and gets the
        // warning.
        g3.date = Some(d("2027-03-01"));
        let v = ProfileRules::check(&g3, &ProfileNorms::default());
        assert_eq!((v.errors().count(), v.warnings().count()), (0, 1));
        // From the first day of the month after the quarter: refused.
        g3.date = Some(d("2027-04-01"));
        let v = ProfileRules::check(&g3, &ProfileNorms::default());
        assert!(v.tax.is_none());
        assert_eq!(
            v.problems[0].fields,
            vec![ProfileField::TaxSystem, ProfileField::DiiaStatusDate]
        );
        // The general system of a resident: no problem.
        let mut general = draft(OrgKind::Legal, OrgTaxSystem::General, false);
        general.diia = g3.diia;
        general.date = g3.date;
        assert!(
            ProfileRules::check(&general, &ProfileNorms::default())
                .problems
                .is_empty()
        );
    }

    #[test]
    fn the_lower_bound_of_the_accounting() {
        // The bounds of the norms `accounting_floor` and `single_tax_accounting_floor`.
        let norms = ProfileNorms {
            floors: Some(AccountingFloors {
                general: d("2011-01-01"),
                single: d("2012-01-01"),
            }),
            ..ProfileNorms::default()
        };
        let mut g = draft(OrgKind::Legal, OrgTaxSystem::General, false);
        g.date = Some(d("2010-12-01"));
        assert_eq!(ProfileRules::check(&g, &norms).errors().count(), 1);
        g.date = Some(d("2011-01-01"));
        assert!(ProfileRules::check(&g, &norms).tax.is_some());
        let mut s = draft(OrgKind::Legal, OrgTaxSystem::Single3, false);
        s.date = Some(d("2011-12-01"));
        assert!(ProfileRules::check(&s, &norms).tax.is_none());
        s.date = Some(d("2012-01-01"));
        assert!(ProfileRules::check(&s, &norms).tax.is_some());
    }

    /// Runs the profile rules over every combination of the parts a surface sets (the kind, the
    /// system, the rate, the VAT status, the employees, a Дія Сіті resident, the date, the status
    /// before it): the verdict is a profile exactly when nothing is rejected, the profile keeps
    /// every part the surface gave, combinations that the law forbids are rejected whatever the
    /// rest, and every rejection of a combination names its norm.
    #[test]
    fn every_combination_has_one_verdict() {
        let kinds = [OrgKind::Legal, OrgKind::Fop];
        let systems = [
            OrgTaxSystem::General,
            OrgTaxSystem::Single1,
            OrgTaxSystem::Single2,
            OrgTaxSystem::Single3,
        ];
        let rates = [
            None,
            Some(Rate3::Vat3),
            Some(Rate3::NoVat5),
            Some(Rate3::Martial2),
        ];
        let diias = [
            None,
            Some(DiiaDraft {
                status_date: None,
                special: false,
            }),
            Some(DiiaDraft {
                status_date: Some(d("2027-02-12")),
                special: false,
            }),
        ];
        let dates = [
            None,
            Some(d("2011-12-01")),
            Some(d("2027-03-01")),
            Some(d("2027-04-01")),
        ];
        let previous = [
            None,
            Some(OrgTax::Fop(FopTax::Single2)),
            Some(OrgTax::Legal(LegalTax::Single3(Single3::of_rate(
                Rate3::NoVat5,
            )))),
            Some(OrgTax::Legal(LegalTax::General { vat: false })),
            // 3 % of a VAT payer, and 3 % without the VAT after the cancellation from 10.02.2027
            // (the window to 31.03.2027)
            Some(OrgTax::Fop(FopTax::Single3(Single3::of_rate(Rate3::Vat3)))),
            Some(OrgTax::Fop(FopTax::Single3(Single3::vat_cancelled(d(
                "2027-02-10",
            ))))),
        ];
        let floors = Some(AccountingFloors {
            general: d("2011-01-01"),
            single: d("2012-01-01"),
        });
        let mut checked = 0;
        for kind in kinds {
            for system in systems {
                for rate in rates {
                    for vat_payer in [false, true] {
                        for has_employees in [false, true] {
                            for diia in diias {
                                for date in dates {
                                    for prev in previous {
                                        for (
                                            martial_rate_open,
                                            at_state_registration,
                                            forced_transition,
                                        ) in [
                                            (false, false, false),
                                            (false, true, false),
                                            (true, false, false),
                                            (true, true, false),
                                            (false, false, true),
                                            (true, false, true),
                                        ] {
                                            let draft = ProfileDraft {
                                                kind,
                                                system,
                                                rate,
                                                vat_payer,
                                                has_employees,
                                                diia,
                                                date,
                                                previous: prev,
                                                at_state_registration,
                                                forced_transition,
                                                previous_registered_on: None,
                                            };
                                            let norms = ProfileNorms {
                                                martial_rate_open,
                                                floors,
                                                application_days: Some(DAYS15),
                                            };
                                            let v = ProfileRules::check(&draft, &norms);
                                            checked += 1;
                                            assert_eq!(
                                                v.tax.is_some(),
                                                v.errors().count() == 0,
                                                "{draft:?}"
                                            );
                                            if let Some(t) = v.tax {
                                                assert_eq!(t.kind(), kind, "{draft:?}");
                                                assert_eq!(t.system(), system, "{draft:?}");
                                                assert_eq!(t.vat_payer(), vat_payer, "{draft:?}");
                                                if rate.is_some() && system == OrgTaxSystem::Single3
                                                {
                                                    assert_eq!(t.rate3(), rate, "{draft:?}");
                                                }
                                            }
                                            let refused = (kind == OrgKind::Legal
                                                && matches!(
                                                    system,
                                                    OrgTaxSystem::Single1 | OrgTaxSystem::Single2
                                                ))
                                                || (kind == OrgKind::Fop && diia.is_some())
                                                || (system == OrgTaxSystem::Single1
                                                    && kind == OrgKind::Fop
                                                    && (has_employees || vat_payer))
                                                // пп. 298.1.2 абз. 2, пп. 4 п. 293.8 ПКУ
                                                || (at_state_registration
                                                    && system == OrgTaxSystem::Single3
                                                    && (rate == Some(Rate3::Vat3)
                                                        || (rate.is_none() && vat_payer)))
                                                // пп. 4, 5 п. 293.8 ПКУ: 3 % without the VAT only
                                                // after 3 % (a status of the cancellation is dated)
                                                || (system == OrgTaxSystem::Single3
                                                    && rate == Some(Rate3::Vat3)
                                                    && !vat_payer
                                                    && match prev.and_then(OrgTax::single3) {
                                                        Some(p) if p.rate() == Rate3::Vat3 => {
                                                            p.vat_cancelled_since().is_none()
                                                                && date.is_none()
                                                        }
                                                        Some(_) | None => true,
                                                    })
                                                // пп. 298.1.4, 298.2.2, 298.2.3 ПКУ: a switch
                                                // between the general system and the single tax
                                                // takes effect from the first day of a quarter;
                                                // пп. 8 п. 299.10: for a payer of the groups 1–2
                                                // forced out, from the first day of a month (a
                                                // warning).
                                                || (prev.is_some_and(|p| {
                                                    p.tax_system().is_general()
                                                        != (system == OrgTaxSystem::General)
                                                }) && date.is_some_and(|d| !is_quarter_start(d))
                                                    && !(forced_transition
                                                        && system == OrgTaxSystem::General
                                                        && prev.is_some_and(|p| {
                                                            matches!(
                                                                p.tax_system(),
                                                                TaxSystem::SingleTax { group: 1 | 2 }
                                                            )
                                                        })));
                                            if refused {
                                                assert!(v.tax.is_none(), "{draft:?}");
                                            }
                                            for p in v.errors() {
                                                // A required field names no norm.
                                                if p.fields == [ProfileField::DiiaStatusDate] {
                                                    continue;
                                                }
                                                assert!(
                                                    ["ПКУ", "Закону", "Податковим кодексом"]
                                                        .iter()
                                                        .any(|n| p.message.contains(n)),
                                                    "a refusal without its norm: {}",
                                                    p.message
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(checked, 2 * 4 * 4 * 2 * 2 * 3 * 4 * 6 * 6);
    }

    /// From the day of the state registration the 3rd group is allowed only at 5 % (пп. 298.1.2
    /// абз. 2, пп. 4 п. 293.8 ПКУ), for a ФОП and a legal entity alike; the rate 3 % without the
    /// state registration (a payer from before the accounting, a change from a quarter) is not
    /// rejected.
    #[test]
    fn the_rate_3_is_not_chosen_at_the_state_registration() {
        let norms = ProfileNorms::default();
        for kind in [OrgKind::Fop, OrgKind::Legal] {
            let mut vat3 = draft(kind, OrgTaxSystem::Single3, true);
            vat3.rate = Some(Rate3::Vat3);
            vat3.date = Some(d("2026-03-16"));
            assert!(ProfileRules::check(&vat3, &norms).tax.is_some());
            vat3.at_state_registration = true;
            let v = ProfileRules::check(&vat3, &norms);
            assert!(v.tax.is_none());
            let p: Vec<_> = v.errors().collect();
            assert_eq!(p.len(), 1);
            assert_eq!(p[0].fields, [ProfileField::Rate, ProfileField::VatPayer]);
            assert!(p[0].message.contains("пп. 298.1.2 ПКУ"));
            assert!(p[0].message.contains("пп. 4 п. 293.8 ПКУ"));
            // With no rate given, the rate that follows from the VAT status is the same 3 %.
            vat3.rate = None;
            assert!(ProfileRules::check(&vat3, &norms).tax.is_none());
            let mut novat5 = draft(kind, OrgTaxSystem::Single3, false);
            novat5.rate = Some(Rate3::NoVat5);
            novat5.at_state_registration = true;
            assert!(ProfileRules::check(&novat5, &norms).tax.is_some());
        }
        // The general system with the VAT from the registration is not this rule's.
        let mut general = draft(OrgKind::Fop, OrgTaxSystem::General, true);
        general.at_state_registration = true;
        assert!(ProfileRules::check(&general, &norms).tax.is_some());
    }

    /// Тимчасово (а): a payer of 3 % whose registration as a VAT payer is cancelled keeps 3 %
    /// without the VAT to the end of the quarter (пп. 5 п. 293.8 ПКУ) and has 5 % from the first
    /// day of the next one; with less than 15 days left before it, 5 % starts from the quarter
    /// after (ЗІР № 41703, 41186).
    #[test]
    fn the_vat_cancellation_keeps_3_to_the_quarter_end() {
        // The window: 15 whole days before 01.07, so the last day of the application is 15.06.
        let w = VatCancelWindow::of(d("2026-05-19"), DAYS15);
        assert_eq!(
            (w.apply_by, w.five_from, w.late, w.last_day()),
            (d("2026-06-15"), d("2026-07-01"), false, d("2026-06-30"))
        );
        // Cancelled on 15.06 (a non-payer from 16.06) is in time; cancelled on 16.06 is late.
        assert!(!VatCancelWindow::of(d("2026-06-16"), DAYS15).late);
        let late = VatCancelWindow::of(d("2026-06-17"), DAYS15);
        assert_eq!(
            (late.apply_by, late.five_from, late.late),
            (d("2026-09-15"), d("2026-10-01"), true)
        );
        // 01.01: the 16th day before it is 16.12
        assert_eq!(
            VatCancelWindow::of(d("2026-10-05"), DAYS15).apply_by,
            d("2026-12-16")
        );
        // The last quarter: 5 % from 01.01 of the next year.
        assert_eq!(
            VatCancelWindow::of(d("2026-12-20"), DAYS15).five_from,
            d("2027-04-01")
        );

        let norms = ProfileNorms {
            application_days: Some(DAYS15),
            ..ProfileNorms::default()
        };
        let payer3 = OrgTax::Fop(FopTax::Single3(Single3::of_rate(Rate3::Vat3)));
        let mut cancel = draft(OrgKind::Fop, OrgTaxSystem::Single3, false);
        cancel.rate = Some(Rate3::Vat3);
        cancel.date = Some(d("2026-05-19"));
        cancel.previous = Some(payer3);
        let v = ProfileRules::check(&cancel, &norms);
        let cancelled = OrgTax::Fop(FopTax::Single3(Single3::vat_cancelled(d("2026-05-19"))));
        assert_eq!(v.tax, Some(cancelled));
        assert!(!cancelled.vat_payer());
        assert_eq!(cancelled.rate3(), Some(Rate3::Vat3));
        assert_eq!(v.errors().count(), 0);
        let w: Vec<_> = v.warnings().collect();
        assert_eq!(w.len(), 1);
        assert!(w[0].message.contains("не пізніше 15.06.2026"));
        assert!(w[0].message.contains("з 01.07.2026"));
        // Not a change of the rate: the day is any.
        assert!(!changes_group_or_rate(payer3, cancelled));

        // 5 % from the day of the cancellation: the first day of a quarter, with the legal way
        let mut five = cancel.clone();
        five.rate = Some(Rate3::NoVat5);
        let v = ProfileRules::check(&five, &norms);
        assert!(v.tax.is_none());
        let e: Vec<_> = v.errors().collect();
        assert_eq!(e.len(), 1);
        assert!(e[0].message.contains("першого числа кварталу"));
        assert!(
            e[0].message
                .contains("до 30.06.2026 діє ставка 3 % без ПДВ")
        );

        // The state continued inside the window raises no problem; from the end of the window it
        // raises a warning (the rate changes by application, and a late one leaves 3 % in the
        // register).
        let mut cont = cancel.clone();
        cont.previous = Some(cancelled);
        cont.date = Some(d("2026-06-30"));
        assert!(ProfileRules::check(&cont, &norms).problems.is_empty());
        cont.date = Some(d("2026-07-01"));
        let v = ProfileRules::check(&cont, &norms);
        assert_eq!(v.tax, Some(cancelled));
        let w: Vec<_> = v.warnings().collect();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].fields, [ProfileField::Rate, ProfileField::VatPayer]);
        assert!(w[0].message.contains("діяла до 30.06.2026"));
        // 5 % and the VAT again from the end of the window: no problem
        five.previous = Some(cancelled);
        five.date = Some(d("2026-07-01"));
        assert!(ProfileRules::check(&five, &norms).problems.is_empty());
        let mut again = cont.clone();
        again.vat_payer = true;
        again.date = Some(d("2026-06-01"));
        let v = ProfileRules::check(&again, &norms);
        assert_eq!(v.tax, Some(payer3));
        assert!(v.problems.is_empty());

        // A late cancellation with 5 % from the next quarter gets a warning of the ДПС position.
        let late_since = d("2026-06-21");
        let mut early5 = five.clone();
        early5.previous = Some(OrgTax::Fop(FopTax::Single3(Single3::vat_cancelled(
            late_since,
        ))));
        let v = ProfileRules::check(&early5, &norms);
        assert!(v.tax.is_some());
        assert!(v.warnings().any(|p| p.message.contains("ЗІР № 41703")
            && p.message.contains("до 15.06.2026 включно")
            && p.message.contains("з 01.10.2026")));
        // The same late cancellation and the general system from 01.07 raise the same condition.
        let mut general = early5.clone();
        general.system = OrgTaxSystem::General;
        general.rate = None;
        let v = ProfileRules::check(&general, &norms);
        assert!(v.tax.is_some());
        let w: Vec<_> = v.warnings().collect();
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].fields, [ProfileField::Date]);
        assert!(
            w[0].message
                .contains("Загальна система з 01.07.2026 діє, якщо заяву")
        );
        assert!(w[0].message.contains("до 15.06.2026 включно"));
        // From the day the ДПС names there is no condition.
        general.date = Some(d("2026-10-01"));
        assert!(ProfileRules::check(&general, &norms).problems.is_empty());

        // Not entered from 5 %, nor without a status before (пп. 4 п. 293.8 ПКУ).
        let mut from5 = cancel.clone();
        from5.previous = Some(OrgTax::Fop(FopTax::Single3(Single3::of_rate(
            Rate3::NoVat5,
        ))));
        from5.date = Some(d("2026-07-01"));
        assert!(ProfileRules::check(&from5, &norms).tax.is_none());
        from5.previous = None;
        assert!(ProfileRules::check(&from5, &norms).tax.is_none());
    }

    /// A switch between the general system and the single tax takes effect from the first day of a
    /// quarter in both directions (пп. 298.1.4, 298.2.2, 298.2.3 ПКУ); a payer of the groups 1–2
    /// forced out by sanctions switches from the first day of a month, with a warning (пп. 8
    /// п. 299.10).
    #[test]
    fn a_change_of_the_system_from_the_first_day_of_a_quarter() {
        let norms = ProfileNorms::default();
        let mut general = draft(OrgKind::Fop, OrgTaxSystem::General, false);
        general.previous = Some(OrgTax::Fop(FopTax::Single2));
        general.date = Some(d("2026-05-01"));
        let v = ProfileRules::check(&general, &norms);
        assert!(v.tax.is_none());
        assert!(v.problems[0].message.contains("пп. 298.2.2 ПКУ"));
        general.forced_transition = true;
        let v = ProfileRules::check(&general, &norms);
        assert!(v.tax.is_some());
        assert!(
            v.warnings()
                .any(|p| p.message.contains("пп. 8 п. 299.10 ПКУ"))
        );
        // Not the first day of a month, or the 3rd group: refused even forced.
        general.date = Some(d("2026-05-15"));
        assert!(ProfileRules::check(&general, &norms).tax.is_none());
        general.date = Some(d("2026-05-01"));
        general.previous = Some(OrgTax::Fop(FopTax::Single3(Single3::of_rate(
            Rate3::NoVat5,
        ))));
        assert!(ProfileRules::check(&general, &norms).tax.is_none());
        general.date = Some(d("2026-07-01"));
        assert!(ProfileRules::check(&general, &norms).problems.is_empty());

        let mut single = draft(OrgKind::Legal, OrgTaxSystem::Single3, false);
        single.previous = Some(OrgTax::Legal(LegalTax::General { vat: false }));
        single.date = Some(d("2026-05-01"));
        let v = ProfileRules::check(&single, &norms);
        assert!(v.tax.is_none());
        assert!(v.problems[0].message.contains("пп. 298.1.4 ПКУ"));
        single.date = Some(d("2026-04-01"));
        assert!(ProfileRules::check(&single, &norms).problems.is_empty());

        // пп. 298.1.2 абз. 1: a new ФОП of the group 2 on the general system from its state
        // registration 10.05.2026 and in the group from 01.06.2026 makes no transition.
        let mut new2 = draft(OrgKind::Fop, OrgTaxSystem::Single2, false);
        new2.previous = Some(OrgTax::Fop(FopTax::General { vat: false }));
        new2.previous_registered_on = Some(d("2026-05-10"));
        new2.date = Some(d("2026-06-01"));
        assert!(ProfileRules::check(&new2, &norms).problems.is_empty());
        // Another day, or the 3rd group (a payer from the day of the registration), is rejected.
        new2.date = Some(d("2026-06-15"));
        assert!(ProfileRules::check(&new2, &norms).tax.is_none());
        new2.date = Some(d("2026-06-01"));
        new2.system = OrgTaxSystem::Single3;
        assert!(ProfileRules::check(&new2, &norms).tax.is_none());
        // Without the registration in the status before, it is rejected.
        new2.system = OrgTaxSystem::Single2;
        new2.previous_registered_on = None;
        assert!(ProfileRules::check(&new2, &norms).tax.is_none());
    }

    #[test]
    fn a_change_of_the_group_by_the_difference() {
        let g3 = OrgTax::Fop(FopTax::Single3(Single3::of_rate(Rate3::NoVat5)));
        let g2 = OrgTax::Fop(FopTax::Single2);
        let gen_vat = OrgTax::Fop(FopTax::General { vat: true });
        assert!(changes_group_or_rate(g3, g2));
        assert!(changes_group_or_rate(
            g3,
            OrgTax::Fop(FopTax::Single3(Single3::of_rate(Rate3::Vat3)))
        ));
        assert!(!changes_group_or_rate(g3, gen_vat));
        assert!(!changes_group_or_rate(
            OrgTax::Legal(LegalTax::General { vat: false }),
            OrgTax::Legal(LegalTax::General { vat: true })
        ));
    }
}
