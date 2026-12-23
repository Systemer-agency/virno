//! Accounting-policy options of the module, kept in the dated accounting policy of the organization
//! under the module code: nested `{"fuel": {"writeoffMethod": "NORM"}}` or flat
//! `"fuel.writeoffMethod"` keys (a nested key wins).
//!
//! * `writeoffMethod` — `actual` (default: the driver enters the fuel left on return, the
//!   consumption is the actual one) or `norm` (the fuel left is computed as departure + refuelled −
//!   norm; the real balance is found by measuring the tank, an inventory count);
//! * `overNormAccount` — `949` (default: «Інші витрати операційної діяльності») or `947` for an
//!   unjustified consumption above the norm;
//! * `overNormVat` — `true` (default): a VAT payer charges the tax liabilities of a conditional
//!   supply on an unjustified consumption above the norm (п. 198.5 «г» ПКУ — the position of the
//!   tax service, (unverified) the consultations);
//! * `normDecimals` — 2 (default: 0,01 l) or 3.
//!
//! One typed structure, [`FuelPolicy`], defines the options: the fields of the policy form, the
//! keys of the section and what the module reads; the values are enums of codes.

use engine::acc;
use engine::app::{Policy, PolicyEntry};
use engine::policy::PolicySection;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum};

use crate::domain::norms::NormPrecision;

/// Key of the module's section of the policy.
pub const POLICY_KEY: &str = FuelPolicy::KEY;

/// How the consumption of a waybill is determined (`fuel.writeoffMethod`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WriteoffMethod {
    #[value(
        code = "ACTUAL",
        label = "За фактом (залишок при поверненні вводить водій)"
    )]
    Actual,
    #[value(
        code = "NORM",
        label = "За нормою (залишок при поверненні розраховується)"
    )]
    Basis,
}

/// The account of an unjustified consumption above the norm (`fuel.overNormAccount`): the
/// sub-accounts 949 «Інші витрати операційної діяльності» and 947 «Нестачі і втрати від псування
/// цінностей» (Інструкція № 291, ред. від 23.12.2025).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverNormAccount {
    #[value(code = "949", label = "949 Інші витрати операційної діяльності")]
    OtherExpenses,
    #[value(code = "947", label = "947 Нестачі і втрати від псування цінностей")]
    Shortages,
}

impl OverNormAccount {
    /// The account of the chart.
    pub fn account(self) -> engine::typed::Account {
        match self {
            OverNormAccount::OtherExpenses => acc::OTHER_OPERATING_EXPENSE_ITEMS.account(),
            OverNormAccount::Shortages => acc::SHORTAGES_AND_SPOILAGE.account(),
        }
    }
}

/// The section `fuel` of the accounting policy: every field is an option of the policy form, and a
/// clause of section 11 of the order, in the order of the fields ([`clauses`]).
#[derive(DocFields, PolicySection, Debug, Clone, Copy, PartialEq, Eq)]
#[policy(section = "fuel")]
pub struct FuelPolicy {
    /// How the consumption of a waybill is determined: by the actual consumption (the driver enters
    /// the fuel left on return) or by the norm (the fuel left is computed; the real balance is
    /// found by measuring the tank, an inventory count).
    #[field(
        label = "Списання пального в подорожніх листах",
        default_value(json!(WriteoffMethod::Actual.code())),
        hint = "За нормою справжній залишок у баку показує замір — інвентаризація бака"
    )]
    #[option(element)]
    pub writeoff_method: WriteoffMethod,
    /// The account of an unjustified consumption above the norm (949).
    #[field(
        label = "Рахунок необґрунтованої перевитрати палива",
        default_value(json!(OverNormAccount::OtherExpenses.code())),
        hint = "Перевитрата понад норми без обґрунтування — інші операційні витрати (Інструкція № 291)"
    )]
    #[option(element)]
    pub over_norm_account: OverNormAccount,
    /// A VAT payer charges the tax liabilities of a conditional supply on an unjustified
    /// consumption above the norm: the default of a field of the waybill, a tax position — not an
    /// element of the accounting policy.
    #[field(
        label = "Нараховувати ПЗ з ПДВ на необґрунтовану перевитрату палива (п. 198.5 ПКУ)",
        default_value(json!(true)),
        hint = "Позиція ДПС: перевитрата понад норми — використання не в господарській діяльності (п. 198.5 «г» ПКУ); типове значення подорожнього листа, бухгалтер може його змінити"
    )]
    #[option(org_setting, amounts)]
    pub over_norm_vat: bool,
    /// The precision of the norm (0,01 l): the rounding, not an element of the accounting policy.
    #[field(
        label = "Точність норми витрати палива",
        default_value(json!(NormPrecision::Hundredths.code())),
        hint = "Кожна ділянка рахується з точністю 0,001 л, підсумок норми округлюється до цієї точності"
    )]
    #[option(org_setting, amounts)]
    pub norm_decimals: NormPrecision,
}

impl FuelPolicy {
    /// The options of an accounting policy (read by the one reader, `AccountingPolicy::section`);
    /// the errors have the paths `policy.fuel.<key>`.
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<FuelPolicy>()
    }

    /// The options of an organization on a date. `policy.set` rejects a section that its reader
    /// rejects, so such a section read from the books (written around `policy.set`) is an error
    /// with the paths `policy.fuel.<key>`, not a reason to take the defaults: a waybill is not
    /// posted with options that the accountant did not choose.
    pub fn of(ctx: &dyn engine::BoundedReads, org: &Id, date: Date) -> Result<Self> {
        Self::from_policy(&ctx.policy(org, date)?)
    }
}

/// Title of the section on the policy form and in the printed order on the accounting policy.
pub const SECTION_LABEL: &str = "Транспорт і ПММ";

/// Registers the options of the section (typed, drawn on the policy form; `policy.set` rejects what
/// their reader rejects). Section 11 of the order on the accounting policy: an organization without
/// inventories gets it as «не застосовується» (fuel is a part of the section «Склад»).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.policy(Policy::section(
        PolicyOrderSection::new(POLICY_KEY, 11, SECTION_LABEL)
            .applies(Visibility::flag(engine::ProfileFlag::HasInventory)),
    ));
    m.policy(Policy::typed::<FuelPolicy>(clauses));
}

/// The clauses of the order on the accounting policy under permanent numbers — the fields of
/// [`FuelPolicy`] in their order, 11.1–11.4; the norms are checked against the primary sources.
/// 11.3 (the default of a field of the waybill, a tax position) and 11.4 (the rounding) are not
/// elements of the accounting policy: they are numbered but not printed (`org_setting`).
pub fn clauses(_group: Option<&str>, o: FieldMeta) -> PolicyEntry {
    let f = FuelPolicy::F;
    let name = o.name.clone();
    if name == f.writeoff_method.name() {
        o.clause(1).into()
    } else if name == f.over_norm_account.name() {
        // The two variants are the sub-accounts 947 «Нестачі і втрати від псування цінностей» and
        // 949 «Інші витрати операційної діяльності» (redaction of 23.12.2025).
        o.clause(2)
            .norm_verified("Інструкція № 291", "субрахунки 947, 949", 2025, 12, 23)
            .into()
    } else if name == f.over_norm_vat.name() {
        o.clause(3)
            .norm_verified("ПКУ", "п. 198.5 «г»", 2026, 11, 1)
            .into()
    } else {
        // `normDecimals`
        o.clause(4).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    /// The section as the database keeps it: the values of the options by their fields, including a
    /// retired or a damaged value.
    fn stored(values: &[(&str, Value)]) -> Value {
        Value::Object(
            values
                .iter()
                .map(|(field, v)| ((*field).to_string(), v.clone()))
                .collect(),
        )
    }

    fn policy(section: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(POLICY_KEY, section);
        p
    }

    #[test]
    fn defaults_and_options() {
        let d = FuelPolicy::from_policy(&AccountingPolicy::default()).unwrap();
        assert_eq!(
            d,
            FuelPolicy {
                writeoff_method: WriteoffMethod::Actual,
                over_norm_account: OverNormAccount::OtherExpenses,
                over_norm_vat: true,
                norm_decimals: NormPrecision::Hundredths,
            }
        );
        let f = FuelPolicy::F;
        let p = FuelPolicy::from_policy(&policy(stored(&[
            (f.writeoff_method.name(), Value::from("NORM")),
            (f.over_norm_vat.name(), Value::Bool(false)),
        ])))
        .unwrap();
        assert_eq!(p.writeoff_method, WriteoffMethod::Basis);
        assert!(!p.over_norm_vat);
        let p = FuelPolicy::from_policy(&policy(stored(&[
            (f.norm_decimals.name(), Value::from("3")),
            (f.over_norm_account.name(), Value::from("947")),
        ])))
        .unwrap();
        assert_eq!(
            (p.norm_decimals, p.over_norm_account.account()),
            (
                NormPrecision::Thousandths,
                engine::acc::SHORTAGES_AND_SPOILAGE.account()
            )
        );
        let e = FuelPolicy::from_policy(&policy(stored(&[(
            f.over_norm_account.name(),
            Value::from("92"),
        )])))
        .unwrap_err();
        assert!(e.to_string().contains("«92»"), "{e}");
    }

    #[test]
    fn the_clauses_of_the_section() {
        let clauses: Vec<(String, u16)> = FuelPolicy::field_metas()
            .into_iter()
            .filter_map(|o| match clauses(None, o) {
                PolicyEntry::Numbered(n) => Some((n.field.name, n.no)),
                PolicyEntry::Plain(_) => None,
            })
            .collect();
        assert_eq!(
            clauses,
            [
                ("writeoffMethod".to_string(), 1),
                ("overNormAccount".to_string(), 2),
                ("overNormVat".to_string(), 3),
                ("normDecimals".to_string(), 4)
            ]
        );
    }
}
