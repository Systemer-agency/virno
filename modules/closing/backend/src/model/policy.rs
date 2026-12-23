//! Accounting-policy options of the closing steps: the section `closing` of the dated accounting
//! policy of the organization, one typed structure [`ClosingPolicy`]. Every option the closing
//! reads is an option of the policy form:
//!
//! ```json
//! {"closing": {
//!    "profitTaxPeriod": "QUARTER",
//!    "applyTaxDifferences": true,
//!    "doubtfulDebts": {"method": "AGING", "period": "YEAR",
//!                      "agingBuckets": [{"overDays": 90, "rate": 0.2}, {"overDays": 365, "rate": 1}],
//!                      "accounts": ["361", "362", "363"]},
//!    "deferredTax": true,
//!    "deferredTaxOnLosses": true}}
//! ```
//!
//! An option not set takes the default of its metadata (`AccountingPolicy::section`).
//!
//! The reserve for doubtful debts (`doubtfulDebts`) is a group of options of the form: the method,
//! the balance dates, the groups of the aging method (a table) and the receivable accounts. The
//! method needs a field on the form: without it a posted act «Оцінка сумнівної дебіторської
//! заборгованості» would give no reserve and nobody could switch it on.
//!
//! `profitTaxPeriod` and `applyTaxDifferences` are the payer's choice of ПКУ п. 137.4, 137.5 and
//! пп. 134.1.1, which [`crate::queries::profit_tax_regime`] combines with the law. They are keys of
//! this section and not of the core section, because an option is declared, checked and read by its
//! owner only.

use engine::PolicyIssues;
use engine::app::{Policy, PolicyEntry};
use engine::meta::Condition;
use engine::policy::PolicySection;
use engine::policy_checks::PolicyChecks;
use engine::prelude::*;
use engine::typed::{Account, DocFields, FieldEnum, TypedRow};
use kernel::Share;

use crate::domain::receivables::{ReserveArticle, capitalized};
use crate::queries::capital_tax::CapitalTaxCharge;

/// Key of the module's section of the policy.
pub const POLICY_KEY: &str = ClosingPolicy::KEY;

/// Title of the section on the policy form and in the printed order on the accounting policy.
pub const SECTION_LABEL: &str = "Закриття періоду";

/// Clause 12.1 of the order is fixed: it states the rule the step `closing.deferred_tax` applies
/// (`closing::deferred_tax::applies`), by the profile of the organization, on the annual balance
/// date (НП(С)БО 17 п. 2, 15; НП(С)БО 25 розд. II, III: the simplified statements show the current
/// tax only).
pub const DEFERRED_TAX_CLAUSE: &str = "Відстрочені податкові активи і відстрочені податкові зобов'язання визнавати на річну дату балансу, якщо підприємство є платником податку на прибуток і складає фінансову звітність за НП(С)БО 1; у спрощеній фінансовій звітності за НП(С)БО 25 відстрочені податки не визнавати";

/// The ground for the method «не створювати» (НП(С)БО 25 розд. I п. 7): only a micro-enterprise and
/// a non-entrepreneurial society may show the current receivables without the reserve. Clause 9.1,
/// on the reserve for vacations, rests on the same ground.
pub const NO_RESERVE_RIGHT: &str = "за розд. I п. 7 НП(С)БО 25 таке право мають лише мікропідприємства й непідприємницькі товариства";

/// What the step `closing.services_cost` does with the costs on 23 that have no object of costs (no
/// service or project in the analytics): a policy option with two values, (а) by default.
#[derive(
    FieldEnum,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    serde::Deserialize,
    serde::Serialize,
    PartialOrd,
    Ord,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UnassignedServiceCosts {
    /// (а) In a month with revenue from services (a credit turnover of 703) the whole remainder
    /// of the pool above its counted work in progress goes to 903, with a warning naming the
    /// amount (НП(С)БО 16 п. 7); without such revenue it stays on 23.
    #[default]
    #[value(
        code = "EXPENSE_WITH_REVENUE",
        label = "Списувати на собівартість у місяці з доходом від послуг"
    )]
    ExpenseWithRevenue,
    /// (б) The pool stays on 23 as the work in progress until the accountant names the object
    /// (НП(С)БО 9 п. 6); the closing warns about the balance.
    #[value(
        code = "KEEP_AS_WIP",
        label = "Лишати незавершеним виробництвом до зазначення об'єкта"
    )]
    KeepAsWip,
}

/// The reporting period of the profit tax that the payer chooses (ПКУ п. 137.4, п. 137.5): a year
/// for a payer whose income of the previous year does not exceed the limit, a quarter otherwise.
#[derive(
    FieldEnum,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProfitTaxPeriod {
    #[value(code = "QUARTER", label = "Квартал")]
    Quarter,
    #[value(code = "YEAR", label = "Рік")]
    Year,
}

/// How the reserve for doubtful debts is estimated (НП(С)БО 10 «Дебіторська заборгованість», п. 8).
/// The type has no default: the enterprise chooses the method (the wizard asks a legal entity for
/// it, and the order names it).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoubtfulMethod {
    /// No reserve is created: only a micro-enterprise and a non-entrepreneurial society have this
    /// right (НП(С)БО 25 розд. I п. 7). The step reminds about old receivables at the year end and
    /// warns about a posted act of assessment.
    #[value(code = "NONE", label = "Не створювати")]
    None,
    /// Absolute sum of the doubtful debt: the amounts of the posted act «Оцінка сумнівної
    /// дебіторської заборгованості» on the balance date.
    #[value(
        code = "ABSOLUTE",
        label = "За абсолютною сумою сумнівної заборгованості (акт оцінки)"
    )]
    Absolute,
    /// Coefficient of doubtfulness by the classification of receivables by the term of
    /// non-payment (НП(С)БО 10 п. 8, абз. «класифікація дебіторської заборгованості за строками
    /// непогашення»).
    #[value(
        code = "AGING",
        label = "За коефіцієнтом сумнівності — строки непогашення"
    )]
    Aging,
}

impl DoubtfulMethod {
    /// Whether the method creates the reserve.
    pub fn reserves(self) -> bool {
        match self {
            DoubtfulMethod::None => false,
            DoubtfulMethod::Absolute | DoubtfulMethod::Aging => true,
        }
    }
}

/// How often the reserve is reviewed.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewPeriod {
    /// On the annual balance date (31 December).
    #[value(code = "YEAR", label = "На річну дату балансу")]
    Year,
    /// On every quarterly balance date.
    #[value(code = "QUARTER", label = "На кожну квартальну дату балансу")]
    Quarter,
}

/// A group of the aging classification, one row of the table on the policy form: receivables unpaid
/// for more than `over_days` days get the coefficient `rate` (a share 0…1).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AgingBucket {
    #[field(label = "Понад, днів", min(0))]
    pub over_days: i64,
    /// The coefficient of doubtfulness as a share of the debt (П(С)БО 10 п. 8). Any number is read;
    /// one outside 0…1 is an error under the section rules, reported with its table row
    /// ([`DoubtfulDebts::problems`]), so every problem of the table is reported at once.
    #[field(label = "Коефіцієнт сумнівності (0–1)")]
    pub rate: Coefficient,
}
engine::policy_group!(AgingBucket);

impl AgingBucket {
    /// The coefficient as a share of the debt; `None` out of 0…1.
    pub fn share(&self) -> Option<Share> {
        // saturate: a coefficient out of 0…1 is no share (the policy refuses it on saving)
        Share::new(self.rate.0).ok()
    }
}

/// The coefficient of a group of the aging method as written in the policy (a number, or a text
/// with a decimal comma). Its range is checked by the rules of the section, not on reading.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(transparent)]
pub struct Coefficient(pub Decimal);

impl engine::typed::FieldValue for Coefficient {
    const KINDS: &'static [engine::meta::FieldKind] = &[engine::meta::FieldKind::Decimal];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::decimal(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        let text = match v {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::String(s)) if s.trim().is_empty() => return Ok(None),
            Some(Value::String(s)) => s.trim().replace(',', "."),
            Some(_) => String::new(),
        };
        text.parse::<Decimal>()
            .map(|d| Some(Coefficient(d)))
            .map_err(|_| Error::field(key, format!("Поле «{key}»: очікується число")))
    }
    fn write_value(&self) -> Value {
        Value::String(self.0.normalize().to_string())
    }
}

/// The options of the reserve for doubtful debts (step `closing.doubtful_debts_reserve`): an option
/// group of the form under `closing.doubtfulDebts`.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DoubtfulDebts {
    /// `None` means no method is chosen: there is no reserve, and the policy form, the act and the
    /// step say so.
    #[field(
        label = "Метод резерву сумнівних боргів",
        hint = "НП(С)БО 10 п. 8: за абсолютною сумою — за актом оцінки; за коефіцієнтом сумнівності — за групами строків непогашення. Не створювати — лише мікропідприємства й непідприємницькі товариства (НП(С)БО 25 розд. I п. 7)"
    )]
    pub method: Option<DoubtfulMethod>,
    /// The balance dates on which the reserve is determined (НП(С)БО 10 п. 7: «на дату балансу»).
    /// By default every quarterly one, for the interim balance sheet of any enterprise but a micro
    /// one. «на річну дату балансу» is only for an organization that compiles just the annual
    /// balance sheet: `policy.set` rejects it for any other ([`PERIOD_YEAR_REFUSED`]).
    #[field(
        label = "Перегляд резерву",
        default_value(json!(ReviewPeriod::Quarter.code()))
    )]
    pub period: ReviewPeriod,
    /// Groups of the aging method, any order.
    #[field(
        label = "Групи за строками непогашення",
        visible_when(Condition::field_in(Self::F.method, &[DoubtfulMethod::Aging.code()]))
    )]
    pub aging_buckets: Option<Vec<AgingBucket>>,
    /// The receivable accounts the reserve covers: the current receivables that are financial
    /// assets, that is, 34, 36, 37 except 371, 378, 379 (НП(С)БО 10 п. 7: «поточна дебіторська
    /// заборгованість, яка є фінансовим активом»; `crate::domain::receivables::ReserveArticle`). A
    /// group (`37`) covers its sub-accounts that are such receivables.
    #[field(
        label = "Рахунки дебіторської заборгованості",
        default_value(json!(["361", "362", "363"])),
        hint = "Поточна дебіторська заборгованість — фінансовий актив: 34, 36, 37, крім 371, 378, 379 (НП(С)БО 10 п. 7)"
    )]
    pub accounts: Option<Vec<Account>>,
}
engine::policy_group!(DoubtfulDebts);

impl DoubtfulDebts {
    /// The method chosen, `None` when it is not chosen or creates no reserve.
    pub fn reserving_method(&self) -> Option<DoubtfulMethod> {
        self.method.filter(|m| m.reserves())
    }

    /// The groups of the aging method.
    pub fn buckets(&self) -> &[AgingBucket] {
        // saturate: no groups of the aging method set — none
        self.aging_buckets.as_deref().unwrap_or_default()
    }

    /// The receivable accounts the reserve covers (their codes).
    pub fn account_codes(&self) -> Vec<String> {
        self.accounts
            .as_deref()
            // saturate: no accounts set — none
            .unwrap_or_default()
            .iter()
            .map(|a| a.code().to_string())
            .collect()
    }

    /// The coefficient for a debt unpaid for `days`: that of the bucket with the largest
    /// `over_days` below `days`, or zero for a debt younger than every bucket.
    pub fn rate_for(&self, days: i64) -> Share {
        self.buckets()
            .iter()
            .filter(|b| days > b.over_days)
            .max_by_key(|b| b.over_days)
            .and_then(AgingBucket::share)
            // saturate: a debt younger than every bucket, or a bucket without a share, gives a zero
            // coefficient
            .unwrap_or_default()
    }

    /// The rules between the options of the group (paths inside the section).
    fn problems(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        let path = |k: &str| format!("doubtfulDebts.{k}");
        for (i, b) in self.buckets().iter().enumerate() {
            if b.share().is_none() {
                errors.push(FieldError::new(
                    path(&format!("agingBuckets[{i}].rate")),
                    "Коефіцієнт сумнівності — частка від 0 до 1 (наприклад, 0.25 = 25 %)",
                ));
            }
        }
        let mut days: Vec<i64> = self.buckets().iter().map(|b| b.over_days).collect();
        days.sort_unstable();
        if days.windows(2).any(|w| w[0] == w[1]) {
            errors.push(FieldError::new(
                path("agingBuckets"),
                "Групи за строками непогашення мають різні межі днів",
            ));
        }
        if self.method == Some(DoubtfulMethod::Aging) && self.buckets().is_empty() {
            errors.push(FieldError::new(
                path("agingBuckets"),
                "Для методу «За коефіцієнтом сумнівності — строки непогашення» задайте групи: понад скільки днів і коефіцієнт сумнівності (НП(С)БО 10 п. 8)",
            ));
        }
        for (i, a) in self.account_codes().iter().enumerate() {
            if let Err(why) = ReserveArticle::of(a) {
                errors.push(FieldError::new(
                    path(&format!("accounts[{i}]")),
                    capitalized(&why.message(a)),
                ));
            }
        }
        errors
    }
}

/// The `closing` section of the accounting policy: every field is an option of the policy form with
/// its own class, and each is a clause of section 12 of the order under a permanent number
/// ([`clauses`]).
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "closing", check = ClosingPolicy::problems_of)]
pub struct ClosingPolicy {
    /// The reporting period of the profit tax (ПКУ п. 137.4, п. 137.5). It is not a choice: the
    /// Code sets it by the income of the previous year. The value acts only while that income is
    /// unknown (a new organization without comparatives); once it is known, the period follows it
    /// either way ([`crate::queries::profit_tax_regime::regime`]), and `policy.set` rejects a value
    /// that contradicts it. It is not an element of the accounting policy. A new organization gets
    /// «рік» by default (п. 137.5 «а»: the year is set for the newly created).
    #[field(
        label = "Звітний період з податку на прибуток",
        default_value(json!(ProfitTaxPeriod::Year.code())),
        hint = "Рік — для платника з доходом за попередній рік до 40 млн грн (ПКУ п. 137.5)"
    )]
    #[option(org_setting, amounts, setup)]
    pub profit_tax_period: ProfitTaxPeriod,
    /// The payer adjusts the financial result by the tax differences (ПКУ пп. 134.1.1). `false` is
    /// the decision not to apply them, which is open to a payer with income up to the limit.
    #[field(
        label = "Застосовувати податкові різниці",
        default_value(json!(false)),
        hint = "Платник з доходом за попередній рік до 40 млн грн може не коригувати фінансовий результат на різниці (ПКУ пп. 134.1.1)"
    )]
    #[option(tax_choice, setup)]
    pub apply_tax_differences: bool,
    /// The reserve for doubtful debts (НП(С)БО 10 п. 7, 8): clause 12.4 in words.
    #[field(label = "Резерв сумнівних боргів")]
    #[option(element, setup, group)]
    pub doubtful_debts: DoubtfulDebts,
    /// The former option «Відстрочений податок на прибуток» (yes / no). It is not a choice: НП(С)БО
    /// 17 п. 2 binds a payer of the profit tax that compiles the full statements, and the
    /// simplified statements of НП(С)БО 25 show the current tax only. So the step
    /// `closing.deferred_tax` follows the profile (`closing::deferred_tax::applies`), and the order
    /// prints the fixed clause 12.1 ([`DEFERRED_TAX_CLAUSE`]). The key stays declared so that the
    /// policy of a database that set it can still be written; nothing reads its value.
    #[field(label = "Відстрочений податок на прибуток (не діє)")]
    #[option(
        internal,
        reason = "Не діє з 11.12.2026: відстрочений податок визнає платник податку на прибуток, що складає фінансову звітність за НП(С)БО 1 (НП(С)БО 17 п. 2), — за профілем організації, а не за обліковою політикою"
    )]
    pub deferred_tax: Option<bool>,
    /// Recognize a deferred tax asset for the loss carried forward (П(С)БО 17 п. 13); `false`
    /// when future taxable profit is not probable.
    #[field(
        label = "Визнавати відстрочений податковий актив на перенесений збиток",
        default_value(json!(true)),
        hint = "Вимкніть, якщо майбутній оподатковуваний прибуток не імовірний (НП(С)БО 17 п. 8, 13)"
    )]
    #[option(element)]
    pub deferred_tax_on_losses: bool,
    /// The debit account of the tax on withdrawn capital of a Дія Сіті resident on the special
    /// conditions (document `closing.capital_withdrawal`): `EXPENSE` posts Дт 981 Кт 641 (П(С)БО
    /// 17); `EQUITY` posts Дт 443 Кт 641 for the dividends only, and every other operation to Дт
    /// 981 with a warning of the document ([`CapitalTaxCharge::account_for`]; whether Дт 443 is
    /// legal for the dividends is an open reading). It is not an element of the policy. There is no
    /// hint: the labels of the values name the entries.
    #[field(
        label = "Податок на виведений капітал (Дія Сіті, особливі умови)",
        default_value(json!(CapitalTaxCharge::Expense.code()))
    )]
    #[option(org_setting, amounts)]
    pub capital_tax_charge: CapitalTaxCharge,
    /// The first year of the decision not to apply the differences (ПКУ пп. 134.1.1 абз. 8), for
    /// the field «Наявність рішення» of J0100130 (наказ № 897, примітка 19). These are details of
    /// the decision, not methods; see engine/docs/help/13-profit-tax.md.
    #[field(label = "Без різниць з року", range(2000, 2100))]
    #[option(org_setting)]
    pub no_differences_from_year: Option<i64>,
    /// The number of the order with that decision.
    #[field(label = "№ наказу без різниць")]
    #[option(org_setting)]
    pub no_differences_order_number: Option<String>,
    /// The date of the order with that decision.
    #[field(label = "Дата наказу без різниць")]
    #[option(org_setting)]
    pub no_differences_order_date: Option<Date>,
    /// The costs on 23 without an object of costs (step `closing.services_cost`);
    /// the hint names the norms and the consequence of each value.
    #[field(
        label = "Витрати на 23 без об'єкта витрат",
        default_value(json!(UnassignedServiceCosts::ExpenseWithRevenue.code())),
        hint = "Перше — на 903 у місяці з доходом від послуг (НП(С)БО 16 п. 7), з попередженням; друге — на 23, доки не вказано послугу чи проєкт (НП(С)БО 9 п. 6)"
    )]
    #[option(element)]
    pub unassigned_service_costs: UnassignedServiceCosts,
}

/// Option: the first year of the decision not to apply the differences.
pub const NO_DIFFERENCES_FROM_YEAR: &str = ClosingPolicy::F.no_differences_from_year.name();
/// Option: the number of the order with the decision not to apply the differences.
pub const NO_DIFFERENCES_NUMBER: &str = ClosingPolicy::F.no_differences_order_number.name();
/// Option: the date of the order with the decision not to apply the differences.
pub const NO_DIFFERENCES_DATE: &str = ClosingPolicy::F.no_differences_order_date.name();
/// The path of the reserve method in the policy (a warning links to the option by it).
pub const DOUBTFUL_METHOD_OPTION: &str = "closing.doubtfulDebts.method";
/// Option: the balance dates of the reserve for doubtful debts.
pub const DOUBTFUL_PERIOD_OPTION: &str = "closing.doubtfulDebts.period";

/// The refusal of «на річну дату балансу» to an organization with the interim balance dates
/// (`engine::year_frame::category::annual_balance_only`).
pub const PERIOD_YEAR_REFUSED: &str = "Резерв сумнівних боргів обчислюється на кожну дату балансу (НП(С)БО 10 п. 7), а підприємство, крім мікропідприємства й непідприємницького товариства, складає баланс і на кінець I кварталу, півріччя, дев'яти місяців (Закон № 996-XIV ст. 13 ч. 1; НП(С)БО 1 розд. II п. 1). «На річну дату балансу» — лише для того, хто складає тільки річну звітність (Порядок № 419 п. 2): оберіть «На кожну квартальну дату балансу» або вкажіть у картці організації категорію «Мікропідприємство» чи склад звітності «Мікро»";

impl ClosingPolicy {
    /// The options of an accounting policy (`AccountingPolicy::section` is the only reader).
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<ClosingPolicy>()
    }

    /// Options of an organization on a date.
    pub fn for_org(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<Self> {
        Self::from_policy(&ctx.policy(org, date)?)
    }

    /// The rules of the section that go beyond the metadata of one option.
    fn problems_of(&self) -> Vec<FieldError> {
        self.doubtful_debts.problems()
    }
}

/// The clauses of section 12 of the order, each option under a permanent number. The norms are
/// those of the hints; they are not checked against the primary sources for the order yet
/// (unverified), except those marked verified. The norms of 12.8 `profitTaxPeriod` and 12.9
/// `applyTaxDifferences` are checked against the redaction of 01.11.2026. The method of the reserve
/// for doubtful debts is clause 12.4, which states the whole group in words
/// ([`describe_doubtful_debts`]); the other options of the group have no number of their own.
pub fn clauses(group: Option<&str>, o: FieldMeta) -> PolicyEntry {
    let f = ClosingPolicy::F;
    let d = DoubtfulDebts::F;
    let name = o.name.clone();
    if group == Some(f.doubtful_debts.name()) {
        if name != d.method.name() {
            return o.into();
        }
        // НП(С)БО 10 п. 7, 8 gives the choice (the absolute sum or the coefficient of
        // doubtfulness), so it is an element of the accounting policy (redaction of 03.11.2020).
        return o
            .clause(4)
            .norm_verified("НП(С)БО 10 «Дебіторська заборгованість»", "п. 7, 8", 2020, 11, 3)
            .describe(engine::DescribeValue(describe_doubtful_debts))
            // The clause is the whole group: its title, not the method label.
            .order_text("Резерв сумнівних боргів")
            // The form warns at once: only a micro-enterprise or a non-entrepreneurial society has
            // the right to «не створювати».
            .value_warning(
                DoubtfulMethod::None.code(),
                &format!("резерв сумнівних боргів не створюється; {NO_RESERVE_RIGHT}"),
            )
            .value_warning(
                "null",
                "метод не обрано — резерв сумнівних боргів не нараховується, а проведений акт оцінки не враховується",
            )
            .into();
    }
    if name == f.profit_tax_period.name() {
        // The tax period is set by ПКУ п. 137.4, 137.5 by the income, not by a choice.
        o.clause(8)
            .norm_verified("ПКУ", "п. 137.4, п. 137.5", 2026, 11, 1)
            .into()
    } else if name == f.apply_tax_differences.name() {
        // A decision of the payer under the Tax Code.
        o.clause(9)
            .norm_verified("ПКУ", "пп. 134.1.1 абз. 8", 2026, 11, 1)
            .into()
    } else if name == f.deferred_tax_on_losses.name() {
        // п. 8: «Якщо податкові збитки … перенесені на майбутні періоди, то відстрочений податковий
        // актив визнається у разі очікування у майбутньому прибутку, достатнього для відшкодування
        // цих збитків»; п. 13 covers its decrease (redaction of 17.02.2023).
        o.clause(2)
            .norm_verified("НП(С)БО 17 «Податок на прибуток»", "п. 8, 13", 2023, 2, 17)
            .into()
    } else if name == f.capital_tax_charge.name() {
        o.clause(3).into()
    } else if name == f.no_differences_from_year.name() {
        o.clause(5).into()
    } else if name == f.no_differences_order_number.name() {
        o.clause(6).into()
    } else if name == f.unassigned_service_costs.name() {
        // An element of the policy: the method of the work in progress of services (НП(С)БО 9 п. 6,
        // НП(С)БО 16 п. 7), not checked against the primary source for the order yet (unverified).
        o.clause(10).into()
    } else {
        // `noDifferencesOrderDate`
        o.clause(7).into()
    }
}

/// The refusal of a policy that chooses «не створювати» the reserve, to an organization that has
/// no right to it (НП(С)БО 25 розд. I п. 7).
pub const NO_METHOD_REFUSED: &str = "Резерв сумнівних боргів не створюється, а в картці організації не вказано, що це мікропідприємство: показувати поточну дебіторську заборгованість без резерву можуть лише мікропідприємства й непідприємницькі товариства (НП(С)БО 25 розд. I п. 7), іншим — за чистою реалізаційною вартістю (НП(С)БО 10 п. 7). Оберіть метод резерву або вкажіть у картці організації категорію «Мікропідприємство» чи склад звітності «Мікро»";

/// The `closing` section of the accounting policy: the options on the policy form (typed,
/// [`ClosingPolicy`]) and the checks of `policy.set`. A profit tax period that the known income of
/// the previous year contradicts is rejected. A decision not to apply the differences with income
/// above 40 млн грн is only a warning (ПКУ пп. 134.1.1, п. 137.5). An organization that is not a
/// micro-enterprise may not choose the method that creates no reserve, or the reserve on the annual
/// balance date only.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // Section 12 of the order on the accounting policy.
    m.policy(Policy::section(PolicyOrderSection::new(
        POLICY_KEY,
        12,
        SECTION_LABEL,
    )));
    m.policy(Policy::typed::<ClosingPolicy>(clauses));
    // 12.1 is a fixed clause (the former option `deferredTax`, its number kept): п. 2 says who
    // applies the standard, п. 15 covers the recalculation on the annual balance date (redaction of
    // 17.02.2023).
    m.policy(Policy::statement(
        POLICY_KEY,
        1,
        "deferredTax",
        DEFERRED_TAX_CLAUSE,
        Some(engine::Basis::verified(
            "НП(С)БО 17 «Податок на прибуток»",
            "п. 2, 15",
            2023,
            2,
            17,
        )),
    ));
    m.contribute_arc::<PolicyChecks>(std::sync::Arc::new(|ctx, req, issues| {
        no_reserve_refused(ctx, req, issues)?;
        year_period_refused(ctx, req, issues)?;
        crate::queries::profit_tax_regime::policy_warnings(ctx, req, issues)
    }));
}

/// [`PERIOD_YEAR_REFUSED`]: «на річну дату балансу» chosen by an organization that has interim balance dates in the year the policy applies from is an error, not a warning, because the value is not a legal variant for it.
fn year_period_refused(
    ctx: &dyn PostingReads,
    req: &engine::policy_checks::PolicyCheckRequest<'_>,
    issues: &mut PolicyIssues,
) -> Result<()> {
    let Ok(options) = ClosingPolicy::from_policy(req.policy) else {
        return Ok(());
    };
    if options.doubtful_debts.period == ReviewPeriod::Year
        && !engine::year_frame::category::annual_balance_only(
            ctx,
            &req.org,
            kernel::Year::of(req.valid_from),
        )?
    {
        issues.error(
            format!("policy.{DOUBTFUL_PERIOD_OPTION}"),
            PERIOD_YEAR_REFUSED,
        );
    }
    Ok(())
}

/// [`NO_METHOD_REFUSED`] at the method of the reserve (`policy.closing.doubtfulDebts.method`).
fn no_reserve_refused(
    ctx: &dyn PostingReads,
    req: &engine::policy_checks::PolicyCheckRequest<'_>,
    issues: &mut PolicyIssues,
) -> Result<()> {
    // The errors of the section are refused by its reader; no warning from options not saved.
    let Ok(options) = ClosingPolicy::from_policy(req.policy) else {
        return Ok(());
    };
    // An explicit «не створювати» by an organization without the right to it is rejected, as it is
    // not a legal variant for it (an edition already written keeps its value, see `check_policy`).
    // A method not chosen yet is reported by the form (the note of the empty value) and, when an
    // act is posted, by the act and the step 46, not on every write.
    if options.doubtful_debts.method == Some(DoubtfulMethod::None)
        && !engine::year_frame::category::annual_balance_only(
            ctx,
            &req.org,
            kernel::Year::of(req.valid_from),
        )?
    {
        issues.error(
            format!("policy.{DOUBTFUL_METHOD_OPTION}"),
            NO_METHOD_REFUSED,
        );
    }
    Ok(())
}

/// What the order says about `closing.doubtfulDebts` (clause 12.4): the method, the groups of the
/// aging method, the balance dates and the accounts, each an option of the form. `section` is the
/// section as its owner reads it (the defaults filled). A blank group prints as «не встановлено»; a
/// damaged one (never stored, because `policy.set` rejects it) prints the error of its field, so
/// the order shows the damage, not a blank (the describer of the engine returns a text).
pub fn describe_doubtful_debts(section: &serde_json::Map<String, Value>) -> String {
    let d = match section.read(ClosingPolicy::F.doubtful_debts) {
        Ok(Some(d)) => d,
        Ok(None) => return "не встановлено".to_string(),
        Err(e) => return e.to_string(),
    };
    let percent = |rate: Coefficient| {
        let p = (rate.0 * Decimal::ONE_HUNDRED).normalize();
        format!("{} %", p.to_string().replace('.', ","))
    };
    let method = match d.method {
        // НП(С)БО 25 розд. I п. 7: only a micro enterprise and a non-profit association may skip
        // the reserve (the same ground as clause 9.1 of the reserve for vacations).
        Some(DoubtfulMethod::None) => {
            return format!("не створювати — {NO_RESERVE_RIGHT}");
        }
        None => {
            return "метод не обрано — резерв сумнівних боргів не нараховується".to_string();
        }
        Some(DoubtfulMethod::Absolute) => {
            "визначати за абсолютною сумою сумнівної заборгованості — на підставі аналізу платоспроможності окремих дебіторів".to_string()
        }
        Some(DoubtfulMethod::Aging) => {
            let mut buckets = d.buckets().to_vec();
            buckets.sort_by_key(|b| b.over_days);
            let groups = buckets
                .iter()
                .map(|b| {
                    format!(
                        "понад {} — {}",
                        kernel::words::counted(
                            // `overDays` is at least 0 (`min(0)` of its field)
                            b.over_days.unsigned_abs(),
                            ["день", "дні", "днів"]
                        ),
                        percent(b.rate)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "визначати за коефіцієнтом сумнівності — класифікацією дебіторської заборгованості за строками непогашення ({groups})"
            )
        }
    };
    let when = match d.period {
        ReviewPeriod::Year => "на річну дату балансу",
        ReviewPeriod::Quarter => "на кожну квартальну дату балансу",
    };
    // A group 37 covers its sub-accounts except 371 and 378 (НП(С)БО 10 п. 7: advances paid and the
    // settlements with state target funds are not a financial asset) and 379 (closed every month,
    // Інструкція № 291), see `crate::domain::receivables`.
    let accounts = d.account_codes();
    let advances = if accounts.iter().any(|a| "371".starts_with(a.as_str())) {
        " (крім 371, 378, 379)"
    } else {
        ""
    };
    format!(
        "{method}; величину резерву визначати {when} за рахунками {}{advances}",
        accounts.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;
    use rust_decimal_macros::dec;

    fn policy(section: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(POLICY_KEY, section);
        p
    }

    /// Every field of the section is an option of the form (the group's parts each at its path):
    /// the derive rejects a field without `#[option]`. Only `deferredTax`, which nothing reads, is
    /// internal.
    #[test]
    fn every_option_the_closing_reads_is_on_the_form() {
        let uses = ClosingPolicy::options();
        assert_eq!(uses.len(), ClosingPolicy::field_metas().len());
        // The only key off the form is the former option `deferredTax`, which nothing reads.
        let internal: Vec<&str> = uses
            .iter()
            .filter(|(_, u)| matches!(u, engine::policy::OptionUse::Internal { .. }))
            .map(|(f, _)| f.name.as_str())
            .collect();
        assert_eq!(internal, ["deferredTax"]);
        let (group, use_) = uses
            .iter()
            .find(|(f, _)| f.name == "doubtfulDebts")
            .unwrap();
        assert_eq!(
            *use_,
            engine::policy::OptionUse::Form {
                class: engine::policy::OptionClass::Element,
                setup: true,
                group: true,
                amounts: None
            }
        );
        let parts: Vec<&str> = group.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(parts, ["method", "period", "agingBuckets", "accounts"]);
    }

    /// Clause 12.4 of the order: the reserve for doubtful debts in words (НП(С)БО 10 п. 7, 8).
    #[test]
    fn the_order_describes_the_reserve_for_doubtful_debts() {
        let section = |v: Value| {
            // As the order reads it: the defaults of the metadata filled.
            let mut m = v.as_object().unwrap().clone();
            engine::platform::policy::with_defaults(&ClosingPolicy::field_metas(), &mut m);
            m
        };
        assert_eq!(
            describe_doubtful_debts(&section(json!({}))),
            "метод не обрано — резерв сумнівних боргів не нараховується"
        );
        assert!(
            describe_doubtful_debts(&section(json!({"doubtfulDebts": {"method": "NONE"}})))
                .starts_with("не створювати — за розд. I п. 7 НП(С)БО 25")
        );
        assert_eq!(
            describe_doubtful_debts(&section(json!({"doubtfulDebts": {"method": "ABSOLUTE"}}))),
            "визначати за абсолютною сумою сумнівної заборгованості — на підставі аналізу платоспроможності окремих дебіторів; величину резерву визначати на кожну квартальну дату балансу за рахунками 361, 362, 363"
        );
        assert_eq!(
            describe_doubtful_debts(&section(
                json!({"doubtfulDebts": {"method": "AGING", "period": "QUARTER",
                "agingBuckets": [{"overDays": 365, "rate": 1}, {"overDays": 90, "rate": 0.2}],
                "accounts": ["361"]}})
            )),
            "визначати за коефіцієнтом сумнівності — класифікацією дебіторської заборгованості за строками непогашення (понад 90 днів — 20 %, понад 365 днів — 100 %); величину резерву визначати на кожну квартальну дату балансу за рахунками 361"
        );
    }

    #[test]
    fn defaults_without_options() {
        let p = ClosingPolicy::from_policy(&AccountingPolicy::default()).unwrap();
        assert_eq!(p.doubtful_debts.method, None);
        assert_eq!(p.doubtful_debts.reserving_method(), None);
        // Every balance date of an enterprise that has interim statements.
        assert_eq!(p.doubtful_debts.period, ReviewPeriod::Quarter);
        assert_eq!(p.doubtful_debts.account_codes(), ["361", "362", "363"]);
        assert_eq!(p.deferred_tax, None);
        assert!(p.deferred_tax_on_losses);
        assert_eq!(p.profit_tax_period, ProfitTaxPeriod::Year);
        assert_eq!(p.capital_tax_charge, CapitalTaxCharge::Expense);
    }

    #[test]
    fn aging_rate_takes_the_oldest_matching_bucket() {
        let p = ClosingPolicy::from_policy(&policy(json!({"doubtfulDebts": {
            "method": "AGING",
            "agingBuckets": [{"overDays": 365, "rate": 1}, {"overDays": 90, "rate": "0.2"},
                             {"overDays": 180, "rate": 0.5}]}})))
        .unwrap();
        let d = &p.doubtful_debts;
        assert_eq!(
            d.rate_for(90),
            Share::ZERO,
            "exactly 90 days is not over 90"
        );
        assert_eq!(d.rate_for(91).value(), dec!(0.2));
        assert_eq!(d.rate_for(200).value(), dec!(0.5));
        assert_eq!(d.rate_for(400), Share::WHOLE);
    }

    #[test]
    fn every_problem_is_reported_with_its_path() {
        let fields = |v: Value| -> Vec<String> {
            match ClosingPolicy::from_policy(&policy(v)).unwrap_err() {
                Error::Validation { messages } => messages.into_iter().map(|e| e.field).collect(),
                e => panic!("{e}"),
            }
        };
        assert_eq!(
            fields(json!({"doubtfulDebts": {
                "method": "AGING", "accounts": ["631"],
                "agingBuckets": [{"overDays": 90, "rate": 0.3}, {"overDays": 90, "rate": 0.1}]}})),
            [
                "policy.closing.doubtfulDebts.agingBuckets",
                "policy.closing.doubtfulDebts.accounts[0]"
            ]
        );
        assert_eq!(
            fields(json!({"doubtfulDebts": {"method": "AGING"}})),
            ["policy.closing.doubtfulDebts.agingBuckets"]
        );
        assert_eq!(
            fields(json!({"doubtfulDebts": {"method": "x"}})),
            ["policy.closing.doubtfulDebts.method"]
        );
    }

    /// 371, 378, 379 and an account outside 34, 36, 37 are not a base of the reserve.
    #[test]
    fn accounts_outside_the_base_of_the_reserve_are_refused() {
        let stored = |accounts: &[&str]| {
            policy(json!({"doubtfulDebts": {"method": "ABSOLUTE", "accounts": accounts}}))
        };
        let messages =
            match ClosingPolicy::from_policy(&stored(&["361", "378", "379", "37"])).unwrap_err() {
                Error::Validation { messages } => messages,
                e => panic!("{e}"),
            };
        let fields: Vec<&str> = messages.iter().map(|e| e.field.as_str()).collect();
        assert_eq!(
            fields,
            [
                "policy.closing.doubtfulDebts.accounts[1]",
                "policy.closing.doubtfulDebts.accounts[2]"
            ]
        );
        assert!(
            messages[0]
                .message
                .contains("державними цільовими фондами (378) нею не є"),
            "{:?}",
            messages[0]
        );
        let err = ClosingPolicy::from_policy(&stored(&["371"])).unwrap_err();
        assert!(err.to_string().contains("аванси видані (371)"));
        let mut group = json!({"doubtfulDebts": {"method": "ABSOLUTE", "accounts": ["37"]}})
            .as_object()
            .unwrap()
            .clone();
        engine::platform::policy::with_defaults(&ClosingPolicy::field_metas(), &mut group);
        assert!(describe_doubtful_debts(&group).ends_with("за рахунками 37 (крім 371, 378, 379)"));
    }
}
