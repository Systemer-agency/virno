//! The module's accounting policy options (`policy.retail`), one typed struct [`RetailPolicy`]: the
//! options on the policy form are the options the module reads.
//!
//! The options are stored in the organization's accounting policy under the key `retail` and, like
//! the rest of the policy, take effect from the first day of a month (the engine rejects a policy
//! that starts mid-month), so `markupScope` cannot change in the middle of a month.

use engine::acc;
use engine::app::{Policy, PolicyEntry};
use engine::policy::PolicySection;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum, FieldSet, PostingAccount};
use kernel::Days;

/// Key of the module's options in the accounting policy.
pub const POLICY_KEY: &str = RetailPolicy::KEY;

/// Scope of the average trade markup percentage (П(С)БО 9 п. 22). No default of the type:
/// the default is in the metadata of the option.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkupScope {
    /// One percentage per store (the standard's «по підприємству (магазину)»).
    #[value(code = "STORE", label = "Окремо за кожним магазином")]
    Store,
    /// A percentage per item of an itemised store; 285 is kept per item.
    #[value(code = "ITEM", label = "Окремо за кожним товаром")]
    Item,
}

/// Rounding of the average percentage.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PercentRounding {
    /// `K` is not rounded; only the amount is rounded to kopecks.
    #[value(code = "NONE", label = "Без округлення")]
    None,
    /// `K` is rounded to 0.01 % (the practice of manual accounting).
    #[value(code = "PERCENT2", label = "До 0,01 %")]
    Percent2,
}

/// How the markup of the goods sold is written off at the month end.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteoffStyle {
    /// Dt 285 Ct 282 and Dt 902 Ct 282 red storno (both correspondences of Інструкція 291).
    #[value(code = "SPLIT282", label = "Дт 285 Кт 282 і сторно Дт 902 Кт 282")]
    Split282,
    /// Dt 902 Ct 285 red storno.
    #[value(code = "STORNO285", label = "Сторно Дт 902 Кт 285")]
    Storno285,
}

/// Grouping of the daily tax invoices of type 11 (п. 201.4 ПКУ): the module tells the VAT module
/// the group of a Z-report ([`daily_invoice_group`], `engine::vat::daily_invoice`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxInvoiceGrouping {
    /// One tax invoice a day for the organization.
    #[value(code = "DAY_ORG", label = "Одна на день по підприємству")]
    DayOrg,
    /// One a day per store.
    #[value(code = "DAY_STORE", label = "Одна на день по магазину")]
    DayStore,
    /// One per Z-report.
    #[value(code = "Z_REPORT", label = "Одна на Z-звіт")]
    ZReport,
}

/// The option that groups the daily tax invoices (`retail.taxInvoiceGrouping`).
pub const TAX_INVOICE_GROUPING: &str = RetailPolicy::F.tax_invoice_grouping.name();

/// The group of the daily tax invoice of type 11 that the Z-report `z` belongs to under `policy`
/// (`engine::vat::DailyGroup`): the organization (an empty group), the store of the Z-report or the
/// Z-report itself, as the option `retail.taxInvoiceGrouping` says.
///
/// If the section does not parse (such a section is never stored, since `policy.set` rejects it),
/// the result is its error with the paths of the options. The grouping is the payer's choice in the
/// policy (п. 201.4 ПКУ gives the daily totals, not which Z-reports share an invoice), so it is
/// never guessed: generating the tax invoices stops on the error, and the accountant corrects the
/// policy.
pub fn daily_invoice_group(policy: &AccountingPolicy, z: &Document) -> Result<String> {
    let grouping = RetailPolicy::from_policy(policy)?.tax_invoice_grouping;
    Ok(match grouping {
        TaxInvoiceGrouping::DayOrg => String::new(),
        TaxInvoiceGrouping::DayStore => engine::typed::TypedRow::text_at(
            &z.header,
            <crate::documents::fields::StoreField as FieldSet>::F.store,
        )?,
        TaxInvoiceGrouping::ZReport => z.id.to_string(),
    })
}

/// VAT on shortages: which rows of a write-off get the conditional supply mark (п. 198.5 ПКУ)
/// automatically. The posting follows a row's mark; the accountant may clear it or set it in any
/// row except natural loss.
///
/// [`ShortageVat::ByKind`] is the default. The two older values remain for the policies that name
/// them.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortageVat {
    /// By the kind of the row: a shortage with no one at fault and, as a provisional decision, a
    /// shortage charged to a culpable person are marked; spoilage and natural loss within the norms
    /// are not.
    #[value(code = "BY_KIND", label = "За видом рядка: нестачі")]
    ByKind,
    /// No row is marked automatically.
    #[value(code = "NONE", label = "Не позначати")]
    None,
    /// Every row except natural loss is marked, spoilage included.
    #[value(
        code = "CONDITIONAL_SUPPLY",
        label = "Усі рядки, крім природного убутку"
    )]
    ConditionalSupply,
}

/// Revenue from goods (Інструкція 291: 702).
const REVENUE_702: &str = acc::REVENUE_GOODS.code();
/// Revenue from services (Інструкція 291: 703).
const REVENUE_703: &str = acc::REVENUE_SERVICES.code();
/// Cash in transit (Інструкція 291: 333).
const TRANSIT_333: &str = acc::CASH_IN_TRANSIT_UAH.code();
/// The buyers' money held by a payment agent (an aggregator, a delivery service collecting cash on
/// delivery) is a claim on the agent, 377 «Розрахунки з іншими дебіторами» (Інструкція № 291), not
/// cash in transit (рах. 33: «грошові суми, внесені в каси банків, ощадні каси або поштові
/// відділення»).
const OTHER_DEBTORS_377: &str = acc::OTHER_DEBTORS.code();

/// The `retail` section of the accounting policy: every field is an option on the policy form,
/// clauses 20.1–20.13 in field order ([`clauses`]). `policy.set` validates the values against the
/// metadata (the kind, the enumeration, an account that is in the chart and has no subaccounts, the
/// limits of `transitDays` and `vatToleranceUah`) and rejects any other key in the section.
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "retail", check = RetailPolicy::problems_of)]
pub struct RetailPolicy {
    #[field(
        label = "Середній відсоток торгової націнки",
        hint = "НП(С)БО 9 п. 22; змінюється лише з першого числа місяця",
        default_value(json!(MarkupScope::Store.code()))
    )]
    #[option(element)]
    pub markup_scope: MarkupScope,
    #[field(
        label = "Округлення середнього відсотка націнки",
        hint = "Суму округлюють до копійок завжди",
        default_value(json!(PercentRounding::None.code()))
    )]
    #[option(org_setting, amounts)]
    pub avg_percent_rounding: PercentRounding,
    #[field(
        label = "Списання торгової націнки на реалізовані товари",
        hint = "Інструкція № 291, субрахунок 285: Дт 285 Кт 282 або способом сторно",
        default_value(json!(WriteoffStyle::Split282.code()))
    )]
    #[option(org_setting, amounts)]
    pub markup_writeoff_style: WriteoffStyle,
    /// Revenue from goods (Інструкція 291: 702); blank means 702.
    #[field(
        label = "Дохід від реалізації товарів у роздрібній торгівлі",
        default_value(json!(REVENUE_702))
    )]
    #[option(org_setting)]
    pub revenue_account: Option<PostingAccount>,
    /// Revenue from services sold through the cash register; blank means 703.
    #[field(
        label = "Дохід від реалізації послуг через касу",
        default_value(json!(REVENUE_703))
    )]
    #[option(org_setting)]
    pub services_revenue_account: Option<PostingAccount>,
    /// Cash in transit from card payments (acquiring); blank means 333.
    #[field(
        label = "Гроші в дорозі: оплати платіжною карткою",
        default_value(json!(TRANSIT_333))
    )]
    #[option(org_setting)]
    pub card_transit_account: Option<PostingAccount>,
    /// «Інша форма оплати» of a Z-report (e.g. a transfer to an IBAN through the PRRO); blank means
    /// 333.
    #[field(label = "Інша форма оплати Z-звіту", default_value(json!(TRANSIT_333)))]
    #[option(org_setting)]
    pub other_payment_account: Option<PostingAccount>,
    /// A new price in a transfer into the store revalues the goods already there.
    #[field(
        label = "Нова ціна в переміщенні переоцінює товари, що вже є в магазині",
        default_value(json!(true))
    )]
    #[option(org_setting, amounts)]
    pub auto_revalue_on_receipt: bool,
    #[field(
        label = "Податкові накладні за щоденними підсумками операцій (тип причини 11)",
        hint = "ПКУ п. 201.4",
        default_value(json!(TaxInvoiceGrouping::DayOrg.code()))
    )]
    #[option(org_setting, amounts)]
    pub tax_invoice_grouping: TaxInvoiceGrouping,
    #[field(
        label = "ПЗ з ПДВ за п. 198.5 ПКУ у рядках списання",
        default_value(json!(ShortageVat::ByKind.code()))
    )]
    #[option(org_setting, amounts)]
    pub shortage_vat: ShortageVat,
    /// Allowed difference between the fiscal VAT of a Z-report and the computed one (0,05 грн).
    #[field(
        label = "Допустима різниця ПДВ Z-звіту, грн",
        hint = "Різниця між фіскальним і розрахованим ПДВ, у межах якої Z-звіт не має зауважень",
        default_value(json!(Amount::from_scaled(5).to_string())),
        min(0)
    )]
    #[option(org_setting)]
    pub vat_tolerance_uah: Amount,
    /// Days after which unrefunded card payments on 333 are reported.
    #[field(
        label = "Строк відшкодування оплат карткою, днів",
        hint = "Від 1 до 90; після нього невідшкодовані суми на 333 потрапляють у зауваження",
        default_value(json!(5)),
        range(1, 90)
    )]
    #[option(org_setting)]
    pub transit_days: Days,
    // The next option added takes the next number of its section: 20.14.
    /// Settlements with payment agents and delivery services until they transfer the buyers' money
    /// to the seller (377); blank means 377.
    #[field(
        label = "Розрахунки з платіжними агентами і службами доставки",
        hint = "Кошти покупців в агрегатора чи служби доставки до переказу продавцю — вимога до агента (Інструкція № 291, субрахунок 377), а не гроші в дорозі",
        default_value(json!(OTHER_DEBTORS_377))
    )]
    #[option(org_setting)]
    pub payment_agent_account: Option<PostingAccount>,
}

/// The account that an option names; blank means the chart account the option defaults to.
fn account_or<'a>(account: &'a Option<PostingAccount>, default: &'static str) -> &'a str {
    // Blank is a value of the option with its own meaning (see each field's doc), not an error.
    match account {
        Some(a) => a.code(),
        None => default,
    }
}

impl RetailPolicy {
    /// The options in effect under a policy. `AccountingPolicy::section` is the only reader: keys
    /// that are not set get the metadata defaults.
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<RetailPolicy>()
    }

    /// Options of an organization on a date.
    pub fn for_org(ctx: &dyn engine::BoundedReads, org: &Id, date: Date) -> Result<Self> {
        Self::from_policy(&ctx.policy(org, date)?)
    }

    /// Whether 285 of an itemised store is kept per item.
    pub fn per_item(&self, item_accounting: bool) -> bool {
        item_accounting && self.markup_scope == MarkupScope::Item
    }

    /// Revenue from goods (702 unless the policy names another).
    pub fn revenue_account(&self) -> &str {
        account_or(&self.revenue_account, REVENUE_702)
    }

    /// Revenue from services sold through the cash register (703 unless the policy names another).
    pub fn services_revenue_account(&self) -> &str {
        account_or(&self.services_revenue_account, REVENUE_703)
    }

    /// Cash in transit of card payments (333 unless the policy names another).
    pub fn card_transit_account(&self) -> &str {
        account_or(&self.card_transit_account, TRANSIT_333)
    }

    /// «Інша форма оплати» of a Z-report (333 unless the policy names another).
    pub fn other_payment_account(&self) -> &str {
        account_or(&self.other_payment_account, TRANSIT_333)
    }

    /// The settlements with payment agents (377 unless the policy names another).
    pub fn payment_agent_account(&self) -> &str {
        account_or(&self.payment_agent_account, OTHER_DEBTORS_377)
    }

    /// The limits of `vatToleranceUah` and `transitDays` for a record read past `policy.set`
    /// (which refuses them by the metadata first): the paths inside the section.
    fn problems_of(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        if self.vat_tolerance_uah.is_negative() {
            errors.push(FieldError::new(
                Self::F.vat_tolerance_uah.name(),
                "Допустима різниця ПДВ Z-звіту не може бути від'ємною",
            ));
        }
        if !(1..=90).contains(&self.transit_days.get()) {
            errors.push(FieldError::new(
                Self::F.transit_days.name(),
                "Строк відшкодування еквайрингу — від 1 до 90 днів",
            ));
        }
        errors
    }
}

/// The number of the section «Роздрібна торгівля» in the order on the accounting policy.
pub const SECTION_NO: u16 = 20;

/// The title of the section on the policy form.
pub const SECTION_LABEL: &str = "Роздрібна торгівля";

/// Registers the section [`POLICY_KEY`] and its options ([`RetailPolicy`]): clauses 20.1–20.13,
/// numbered; the order prints 20.1 ([`clauses`]).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.policy(Policy::section(
        // Printed for an organization with retail trade (the profile flag `hasRetail`): its clause
        // 20.1 is the method of valuing the goods of the stores at sale prices.
        PolicyOrderSection::new(POLICY_KEY, SECTION_NO, SECTION_LABEL)
            .applies(engine::Visibility::flag(engine::ProfileFlag::HasRetail)),
    ));
    m.policy(Policy::typed::<RetailPolicy>(clauses));
}

/// The clauses of the section's options, in the order of [`RetailPolicy`]: 20.1–20.13.
///
/// The order on the accounting policy prints only 20.1, the method of valuing goods at sale prices
/// with the level of the average markup percentage, an element of the accounting policy (НП(С)БО 9
/// п. 16, 22; МР № 635 п. 2.1). The rest are settings of the organization
/// (`#[option(org_setting)]`): the chart accounts, the precision and technique of a record, and the
/// settings and controls of the program. `UNPRINTED` in the test `policy_clauses` gives the
/// reasons.
pub fn clauses(_group: Option<&str>, f: FieldMeta) -> PolicyEntry {
    // The clause number is the position of the option among the fields of the section. Every option
    // is a field; an entry that is not one gets no number.
    let Some((no, _)) = (1u16..)
        .zip(RetailPolicy::field_metas())
        .find(|(_, x)| x.name == f.name)
    else {
        return f.into();
    };
    if f.name == RetailPolicy::F.markup_scope.name() {
        f.clause(no)
            .order_text(MARKUP_SCOPE_ORDER_TEXT)
            .value_note(MarkupScope::Item.code(), MARKUP_SCOPE_ITEM_NOTE)
            // The method «ціни продажу» is п. 16, the average markup percentage «по підприємству
            // (магазину)» is п. 22; redaction of 01.01.2023.
            .norm_verified("НП(С)БО 9 «Запаси»", "п. 16, 22", 2023, 1, 1)
            .into()
    } else {
        f.clause(no).into()
    }
}

/// The clause 20.1 in the order: the method of the valuation, not the form label.
const MARKUP_SCOPE_ORDER_TEXT: &str = "Товари в магазинах, облік яких ведеться за цінами продажу, оцінювати при вибутті за цінами продажу; середній відсоток торговельної націнки визначати";

/// What the order adds to the level «за товаром» (`ITEM`): a percentage per item requires
/// accounting for the goods by name and quantity (АТТ); a store without it keeps a single
/// percentage.
const MARKUP_SCOPE_ITEM_NOTE: &str =
    "у магазинах з обліком товарів за найменуваннями й кількістю; в інших магазинах — за магазином";

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::TypedRow;
    use pretty_assertions::assert_eq;

    fn policy(section: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(POLICY_KEY, section);
        p
    }

    /// Every option the module reads is on the form, with nothing internal; clauses 20.1–20.13 keep
    /// their numbers, and the limits are in the metadata.
    #[test]
    fn every_option_read_is_an_option() {
        let uses = RetailPolicy::options();
        assert_eq!(uses.len(), RetailPolicy::field_metas().len());
        assert!(
            uses.iter()
                .all(|(_, u)| matches!(u, engine::policy::OptionUse::Form { .. }))
        );
        let numbers: Vec<(String, u16)> = RetailPolicy::field_metas()
            .into_iter()
            .map(|f| match clauses(None, f.clone()) {
                PolicyEntry::Numbered(n) => (f.name, n.no),
                PolicyEntry::Plain(_) => (f.name, 0),
            })
            .collect();
        assert_eq!(numbers[0], ("markupScope".to_string(), 1));
        assert_eq!(numbers[11], ("transitDays".to_string(), 12));
        assert_eq!(numbers[12], ("paymentAgentAccount".to_string(), 13));
        let limits = |name: &str| {
            RetailPolicy::field_metas()
                .into_iter()
                .find(|o| o.name == name)
                .and_then(|o| o.constraints)
                .map(|c| (c.min, c.max))
        };
        assert_eq!(limits("transitDays"), Some((Some(1), Some(90))));
        assert_eq!(limits("vatToleranceUah"), Some((Some(0), None)));
    }

    #[test]
    fn defaults_follow_the_specification() {
        let p = RetailPolicy::from_policy(&AccountingPolicy::default()).unwrap();
        assert_eq!(p.markup_scope, MarkupScope::Store);
        assert_eq!(p.avg_percent_rounding, PercentRounding::None);
        assert_eq!(p.markup_writeoff_style, WriteoffStyle::Split282);
        assert_eq!(p.revenue_account(), "702");
        assert_eq!(p.services_revenue_account(), "703");
        assert_eq!(p.card_transit_account(), "333");
        assert_eq!(p.other_payment_account(), "333");
        assert_eq!(p.payment_agent_account(), "377");
        assert!(p.auto_revalue_on_receipt);
        assert_eq!(p.tax_invoice_grouping, TaxInvoiceGrouping::DayOrg);
        assert_eq!(p.shortage_vat, ShortageVat::ByKind);
        assert_eq!(p.vat_tolerance_uah.to_string(), "0.05");
        assert_eq!(p.transit_days, Days::new(5));
    }

    /// A blank account means the chart account the option defaults to.
    #[test]
    fn a_blank_account_is_the_default_of_the_chart() {
        let p = RetailPolicy::from_policy(&policy(json!({"revenueAccount": ""}))).unwrap();
        assert_eq!(p.revenue_account(), "702");
        let p = RetailPolicy::from_policy(&policy(json!({"revenueAccount": "7021"}))).unwrap();
        assert_eq!(p.revenue_account(), "7021");
    }

    #[test]
    fn the_group_of_a_z_report_follows_the_grouping() {
        let mut z = Document::new(
            "retail.sales_report",
            Id::new(),
            "2026-11-10".parse().unwrap(),
        );
        z.header.insert(
            crate::documents::common::store_field_name().to_string(),
            Value::from("store-1"),
        );
        let group = |g: TaxInvoiceGrouping| {
            let mut section = Row::new();
            section.write(RetailPolicy::F.tax_invoice_grouping, g);
            daily_invoice_group(&policy(Value::Object(section)), &z).unwrap()
        };
        assert_eq!(
            daily_invoice_group(&AccountingPolicy::default(), &z).unwrap(),
            ""
        );
        assert_eq!(group(TaxInvoiceGrouping::DayOrg), "");
        assert_eq!(group(TaxInvoiceGrouping::DayStore), "store-1");
        assert_eq!(group(TaxInvoiceGrouping::ZReport), z.id.to_string());
        // An unknown grouping is the error of its option, not the grouping by the organization.
        let mut unknown = Row::new();
        unknown.insert(
            RetailPolicy::F.tax_invoice_grouping.name().to_string(),
            Value::from("WEEK"),
        );
        match daily_invoice_group(&policy(Value::Object(unknown)), &z).unwrap_err() {
            Error::Validation { messages } => {
                assert_eq!(messages[0].field, "policy.retail.taxInvoiceGrouping");
            }
            e => panic!("{e}"),
        }
    }

    /// by the row kind; the older values as they were.
    #[test]
    fn shortage_vat_marks_rows() {
        let mut section = Row::new();
        section.write(RetailPolicy::F.shortage_vat, ShortageVat::ByKind);
        let p = policy(Value::Object(section));
        assert_eq!(
            RetailPolicy::from_policy(&p).unwrap().shortage_vat,
            ShortageVat::ByKind
        );
    }

    #[test]
    fn options_are_read_from_the_policy() {
        let p = RetailPolicy::from_policy(&policy(json!({
            "markupScope": "ITEM", "avgPercentRounding": "PERCENT2",
            "markupWriteoffStyle": "STORNO285", "taxInvoiceGrouping": "DAY_STORE",
            "vatToleranceUah": "0.10"
        })))
        .unwrap();
        assert_eq!(p.markup_scope, MarkupScope::Item);
        assert_eq!(p.avg_percent_rounding, PercentRounding::Percent2);
        assert_eq!(p.markup_writeoff_style, WriteoffStyle::Storno285);
        assert_eq!(p.tax_invoice_grouping, TaxInvoiceGrouping::DayStore);
        assert_eq!(p.vat_tolerance_uah.to_string(), "0.10");
        assert!(p.per_item(true));
        assert!(
            !p.per_item(false),
            "a store without items keeps one percentage"
        );
    }

    /// An invalid value is a validation error (1001) at the path of the option.
    #[test]
    fn invalid_options_are_errors_of_their_fields() {
        for (bad, field) in [
            (json!({"markupScope": "shop"}), "policy.retail.markupScope"),
            (
                json!({"vatToleranceUah": "-1"}),
                "policy.retail.vatToleranceUah",
            ),
            (json!({"transitDays": 0}), "policy.retail.transitDays"),
            (json!("store"), "policy.retail"),
        ] {
            let err = RetailPolicy::from_policy(&policy(bad.clone())).unwrap_err();
            let fields: Vec<String> = match &err {
                Error::Validation { messages } => {
                    messages.iter().map(|e| e.field.clone()).collect()
                }
                e => panic!("{bad}: {e}"),
            };
            assert_eq!(fields, [field], "{bad}");
        }
    }
}
