//! Accounting policy options that the VAT module reads (every module keeps its options under its
//! own key, here `vat`). The grouping of the retail tax invoices of type 11 is an option of the
//! Z-report module, which reports the group of a Z-report (`engine::vat::daily_invoice`).
//!
//! | Key | Values | Default | Meaning |
//! |---|---|---|---|
//! | `vat.taxInvoiceNumbering` | `year` / `month` | `year` | the numbering period of tax invoices and adjustments (HNUM; п. 6 Порядку № 1307: the payer chooses the period) |
//! | `vat.invoiceComposer` | `director` / `accountant` | `director` | who draws up tax invoices and adjustments: printed as «особа, яка склала» with the РНОКПП and written to `HBOS`/`HKBOS` of J1201016/J1201216 (Порядок № 1307: the form names the person who drew it up and that person's РНОКПП; an individual entrepreneur always draws them up personally) |
//! | `vat.previousYearShare` | 0–100, 2 decimals | — | the share of the taxable supplies of ст. 199 ПКУ (п. 199.2) for the year `vat.previousYearShareYear`, entered by a payer that starts in the program without that year's supplies in the database; [`crate::invoices::queries::compensating::taxable_share`] |
//! | `vat.previousYearShareYear` | year | — | the calendar year the entered share was computed for; it applies to the next year's purchases |
//! | `vat.erpnExternal` | `true` / `false` | `false` | who registers the issued tax invoices and adjustments in ЄРПН: the training simulator of the program, or the payer through M.E.Doc (or other software), in which case the program gives the XML and the accountant enters the registration number and date from the receipt; the deadlines and penalties of п. 201.10 and ст. 120-1 ПКУ run to that date |
//! | `vat.priceDecreaseAdjustmentDate` | `SETTLED` / `CHANGE` | `SETTLED` | the date of the decreasing adjustment for a price decrease after the supply («Коригування реалізації»): either the date the buyer's account at the new price is settled, by the last payment, the refund or the crediting of the overpayment (the position of the ДПС, ЗІР 101.15 № 43723), or the date of the price change (the letter of п. 192.1 ПКУ); the law names no date, so the payer chooses ([`PriceDecreaseDate`]) |
//! | `vat.singleTaxNonresidentServices` | `NO_VAT` / `RECIPIENT_VAT` | `NO_VAT` | services of a nonresident with the place of supply in Ukraine received by a payer of the single tax of groups 1–3 that is not a VAT payer: either no VAT of the recipient (пп. 3 п. 297.1 ПКУ, постанова Верховного Суду від 23.07.2025 у справі № 520/32392/24), with a warning, or the VAT of the recipient by the position of the ДПС (п. 208.2, 208.4 ПКУ; ЗІР 101.01 № 41990, 101.20 № 37020): Дт 93 (the expense of the services) Кт 641, the calculation of the liabilities and the deadlines ([`NonresidentServices`]) |
//! | `vat.refundPastAdjustmentTerm` | `SELF_INVOICE` / `LINE_15` | `SELF_INVOICE` | the supplier refunds a prepayment when its tax invoice on the advance is older than 1095 days, so that no adjustment to it can be registered (п. 192.1 абз. 2 ПКУ): either the liabilities by the mechanism of п. 198.5 ПКУ, with the consolidated tax invoice of the buyer «на себе» of type 13 on the last day of the month of the refund, line 4.1 (the position of the ДПС, ЗІР 101.15 № 41571), or line 15 with the accountant's statement and Д1, as Порядок № 21 розд. V п. 4 пп. 4 names it ([`RefundPastTerm`]) |
//! | `vat.returnPastAdjustmentTerm` | `SUPPLY` / `LINE_15` | `SUPPLY` | a return to the supplier of goods whose tax invoice is older than 1095 days, so that no adjustment to it can be registered (п. 192.1 абз. 2 ПКУ): either the buyer's own supply, with his tax invoice on the supplier, line 1.1, Дт 631 Кт 641, and the credit not corrected (the position of the ДПС, ЗІР 101.15 № 44888, № 40043, a provisional decision), or line 15 as for a younger invoice; the law reads both ways ([`ReturnPastTerm`]) |
//! | `vat.compensatingLiabilityTiming` | `CREDIT_RIGHT` / `USE_DATE` | `CREDIT_RIGHT` | the compensating liabilities of п. 198.5 ПКУ for goods used in an untaxed supply before the tax invoice of their purchase is registered: either in the period the right to the credit arose (the registration of the tax invoice; none while it is not registered; ЗІР 101.06 № 41102), or on the date of the use (the letter of абз. 9 п. 198.5) ([`COMPENSATING_TIMING_OPTION`]) |

use engine::app::{Policy, PolicyEntry};
use engine::policy::PolicySection;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum};
use kernel::VatCreditCoef;

/// Period of the sequential numbers of tax invoices (п. 6 Порядку № 1307: the payer chooses
/// the period). No default of the type: the default is in the metadata of the option.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Numbering {
    #[value(code = "YEAR", label = "З початку року")]
    Year,
    #[value(code = "MONTH", label = "З початку місяця")]
    Month,
}

/// The VAT on the services of a nonresident received by a payer of the single tax of groups 1–3
/// that is not a VAT payer (policy option `vat.singleTaxNonresidentServices`). The law reads two
/// ways: пп. 3 п. 297.1 ПКУ frees a payer of the single tax from VAT on supplies with the place of
/// supply in Ukraine, and ст. 208 ПКУ names no exception for him. The enterprise bears the risk, so
/// it makes the choice.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum NonresidentServices {
    /// The default: no VAT of the recipient (пп. 3 п. 297.1 ПКУ; постанова Верховного Суду від
    /// 23.07.2025 у справі № 520/32392/24, a ruling of a panel of judges, which does not free from
    /// the penalty, пп. 112.8.2, 112.8.3 ПКУ), with a warning about the position of the ДПС.
    #[value(code = "NO_VAT", label = "Не нараховувати (пп. 3 п. 297.1 ПКУ)")]
    NoVat,
    /// The VAT of the recipient at the basic rate by the position of the ДПС (п. 208.2, 208.4 ПКУ;
    /// ЗІР 101.01 № 41990): Дт 93 Кт 641 on the date of the act, the calculation of the liabilities
    /// within 20 days after the month, the payment within 10 more days (ЗІР 101.20 № 37020).
    #[value(
        code = "RECIPIENT_VAT",
        label = "Нараховувати ПДВ отримувача (ст. 208 ПКУ)"
    )]
    RecipientVat,
}

/// The date of the decreasing adjustment for a price decrease after the supply (policy option
/// `vat.priceDecreaseAdjustmentDate`). П. 192.1 ПКУ and п. 21, 23 Порядку № 1307 name no date for
/// such an adjustment (пп. «а» пп. 192.1.1: «за результатами податкового періоду, протягом якого
/// був проведений такий перерахунок»).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriceDecreaseDate {
    /// The default: the date the buyer's account at the new price is settled, by the payment that
    /// pays the debt at the new price in full, the refund of the overpayment or its crediting as an
    /// advance (ЗІР 101.15 № 43723: «на дату оплати покупцем товару за новою (зниженою) ціною»). A
    /// partial payment gives no adjustment; there is one adjustment, on the event that completes
    /// the settlement: the last payment, a netting or the refund of the overpayment.
    #[value(code = "SETTLED", label = "Датою розрахунку")]
    Settlement,
    /// The date of the price change, that of «Коригування реалізації» (the letter of п. 192.1 ПКУ:
    /// «будь-яка зміна суми компенсації»; it risks a dispute with the ДПС).
    #[value(code = "CHANGE", label = "Датою зміни ціни")]
    PriceChange,
}

/// A return to the supplier of goods whose tax invoice is older than 1095 days (policy option
/// `vat.returnPastAdjustmentTerm`): «Розрахунок коригування до податкової накладної не може бути
/// зареєстрований в Єдиному реєстрі податкових накладних пізніше 1095 календарних днів з дати
/// складання податкової накладної» (п. 192.1 абз. 2 ПКУ), and the law names no other way: пп. «б»
/// пп. 192.1.1 obliges the buyer to reduce the credit with no time limit (line 15), while passing
/// the goods back is «будь-яка передача права на розпоряджання товарами як власник» (пп. 14.1.191,
/// п. 185.1 «а» ПКУ). A refund of a prepayment is not a supply and stays in line 15.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnPastTerm {
    /// The default (a provisional decision): the buyer's own supply, Дт 631 Кт 641. His tax invoice
    /// on the supplier is dated with the first event of that supply (п. 187.1, 201.10 ПКУ; a second
    /// one of type 15 when the return price is below the purchase price, п. 188.1) and goes to line
    /// 1.1 of the return. The credit is not corrected, and line 15 and table 2.2 of Д1 are not
    /// filled. This has been the unanimous position of the ДПС since 2019: ЗІР 101.15 № 44888
    /// (November 2026), № 40043.
    #[value(code = "SUPPLY", label = "Постачання покупця")]
    Supply,
    /// Line 15 with the accountant's statement, as for a younger tax invoice. The ДПС reads the law
    /// otherwise, and a tax invoice not registered risks the penalty of 50 % of the VAT (п. 120-1.2
    /// ПКУ).
    #[value(code = "LINE_15", label = "Рядок 15")]
    Line15,
}

/// A refund of a prepayment by the supplier when the supplier's tax invoice on the advance is older
/// than 1095 days (policy option `vat.refundPastAdjustmentTerm`): «Розрахунок коригування до
/// податкової накладної не може бути зареєстрований … пізніше 1095 календарних днів з дати
/// складання податкової накладної» (п. 192.1 абз. 2 ПКУ). The law names line 15 (Порядок № 21
/// розд. V п. 4 пп. 4: «у випадку повернення … суми попередньої оплати за відсутності реєстрації
/// розрахунку коригування»), the ДПС the mechanism of п. 198.5 ПКУ (ЗІР 101.15 № 41571). The tax is
/// the same either way, the enterprise makes the choice, and the default is the safer one.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefundPastTerm {
    /// The default: the liabilities by the mechanism of п. 198.5 ПКУ, with the consolidated tax
    /// invoice of the buyer «на себе» of type 13 (Порядок № 1307 п. 8, 11; тип причини 13 is
    /// **(unverified)**: the professional press names it, the norm gives no closer type). It is
    /// dated the last day of the month of the refund, is on the VAT that the credit of the advance
    /// held in the refunded part and goes to line 4.1 (4.2, 4.3 by the rate of the invoice). Line
    /// 15 and table 2.2 of Д1 are not filled for that part.
    #[value(code = "SELF_INVOICE", label = "ПН за п. 198.5")]
    SelfInvoice,
    /// Line 15 with the accountant's statement and Д1, as for a younger tax invoice. The ДПС reads
    /// the law otherwise; a tax invoice not registered risks the penalty of 5 % of the volume, at
    /// most 3 400 грн (абз. 4 п. 120-1.2 ПКУ), at worst 50 % of the VAT (абз. 1).
    #[value(code = "LINE_15", label = "Рядок 15")]
    Line15,
}

/// A write-off of a payable to a supplier whose VAT was in the tax credit (policy option
/// `vat.payableWriteOffLiability`). The law names no rule: п. 198.5 ПКУ does not list a write-off,
/// п. 192.1 speaks of a change of the compensation; the ДПС wants the liabilities by the mechanism
/// of п. 198.5 (ЗІР 101.24 № 43482), the Supreme Court — a correction of the credit (the panel of
/// КАС, 11.09.2018, № 804/4180/17). The choice is the enterprise's, the default is the safer one.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PayableWriteOff {
    /// The default, by the position of the ДПС: Дт 949 Кт 641, the consolidated tax invoice of the
    /// buyer «на себе» of type 13 on the last day of the month, line 4.1.
    #[value(code = "SELF_INVOICE", label = "ПН за п. 198.5")]
    SelfInvoice,
    /// The credit corrected by line 15 with the accountant's statement (п. 192.1): Дт 949 Кт 641,
    /// no tax invoice.
    #[value(code = "LINE_15", label = "Рядок 15")]
    Line15,
    /// Neither: the closing control warns.
    #[value(code = "NONE", label = "Без зобов'язань")]
    None,
}

/// Who draws up the tax invoices and adjustments of a legal entity.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvoiceComposer {
    /// The director (the signatory of the DPS forms: `HBOS`/`HKBOS`).
    #[value(code = "DIRECTOR", label = "Керівник")]
    Director,
    /// The chief accountant.
    #[value(code = "ACCOUNTANT", label = "Головний бухгалтер")]
    Accountant,
}

/// The period of the compensating liabilities of п. 198.5 ПКУ for goods used in an untaxed supply
/// before the tax invoice of their purchase is registered (the option
/// `vat.compensatingLiabilityTiming`, read through
/// `engine::ports::PurchaseTaxInvoices::compensating_timing` as
/// [`engine::ports::CompensatingTiming`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiabilityTiming {
    #[value(code = "CREDIT_RIGHT", label = "У періоді реєстрації ПН")]
    CreditRight,
    #[value(code = "USE_DATE", label = "На дату використання")]
    UseDate,
}

/// Who registers the issued tax invoices and adjustments in ЄРПН (the option `vat.erpnExternal`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErpnMode {
    /// The program's training simulator (`vat.erpn.submit`), with its own registration numbers,
    /// rejections and suspensions.
    Simulator,
    /// The payer registers them through M.E.Doc (or other software that signs and files): the
    /// program gives the XML (`regforms.documents.export`), the accountant enters the real
    /// registration number and date (`vat.erpn.record`).
    External,
}

/// The section `vat` of the accounting policy: every field is an option of the policy form, clauses
/// 7.1–7.12 of the order in the order of the fields (permanent numbers, [`clauses`]). Section 7 of
/// the order (an organization that is not a VAT payer gets it as «не застосовується»). The base of
/// an export tax invoice at 0 % has no option: it is always valued at the NBU rate on the date of
/// the customs declaration (п. 187.1 «б», п. 187.11 ПКУ).
///
/// 7.2–7.6 are not elements of the accounting policy (Закон № 996-XIV ст. 1): a setting of the
/// declaration, the person who draws up a tax invoice, the integration, the share of п. 199.2 ПКУ
/// that is computed, not chosen, and its year — settings of the organization, numbered, not
/// printed. 7.1 and 7.7–7.12 — choices the law leaves to the payer — are decisions of the taxpayer,
/// printed in the tax block.
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "vat", check = VatPolicy::problems_of)]
pub struct VatPolicy {
    #[field(
        rename = "taxInvoiceNumbering",
        label = "Нумерація податкових накладних і розрахунків коригування",
        default_value(json!(Numbering::Year.code())),
        hint = "Період порядкових номерів ПН і РК обирає платник (п. 6 Порядку заповнення ПН, наказ Мінфіну № 1307)"
    )]
    #[option(tax_choice)]
    pub numbering: Numbering,
    /// The former option «Заповнювати р. 10.4 декларації з ПДВ закупівлями без ПДВ». It is not a
    /// choice: by Порядок № 21 розд. V п. 4 пп. 1 these purchases «включаються», so the line is
    /// mandatory and the return always fills it. The key stays declared so that the policy of a
    /// database that set it can still be saved; nothing reads its value. Clause 7.2 keeps its
    /// number ([`UNTAXED_PURCHASES_CLAUSE`]).
    #[field(label = "Р. 10.4 декларації з ПДВ (не діє)")]
    #[option(
        internal,
        reason = "Не діє з 12.12.2026: рядок 10.4 декларації з ПДВ заповнюється обсягами придбання без ПДВ завжди (Порядок № 21 розд. V п. 4 пп. 1)"
    )]
    pub untaxed_purchases_line: Option<bool>,
    #[field(
        label = "Особа, яка складає ПН і РК",
        default_value(json!(InvoiceComposer::Director.code())),
        hint = "Її ім'я та РНОКПП з картки організації друкуються у ПН і РК і записуються в XML (HBOS, HKBOS); ФОП складає документи сам"
    )]
    #[option(org_setting, no_amounts)]
    pub invoice_composer: InvoiceComposer,
    /// Who registers the issued tax invoices in ЄРПН ([`VatPolicy::erpn_mode`]).
    #[field(label = "ПН і РК реєструють через M.E.Doc", default_value(json!(false)))]
    #[option(org_setting, no_amounts)]
    pub erpn_external: bool,
    /// The entered share of the taxable supplies of the year `previous_year_share_year` (п. 199.2
    /// ПКУ), percent: 0–100 with at most 2 decimals ([`VatPolicy::entered_share`]).
    #[field(
        label = "Частка оподатковуваних операцій за попередній рік, %",
        range(0, 100),
        hint = "П. 199.2 ПКУ: частка оподатковуваних у всіх постачаннях попереднього року для придбань змішаного використання (ст. 199), якщо в базі немає постачань того року; 100 % — неоподатковуваних не було (п. 199.3)"
    )]
    #[option(org_setting)]
    previous_year_share: Option<Decimal>,
    /// The calendar year the entered share was computed for; it applies to the purchases of the
    /// next year.
    #[field(
        label = "Рік, за який розраховано частку",
        range(2000, 2100),
        hint = "Частку за цей рік застосовують до придбань наступного року"
    )]
    #[option(org_setting)]
    pub previous_year_share_year: Option<i64>,
    // No hint: the discovery of `policy.set` has a budget of 24 KiB; the details are in
    // engine/docs/help/03-sales.md.
    #[field(
        rename = "priceDecreaseAdjustmentDate",
        label = "Дата РК на знижку",
        default_value(json!(PriceDecreaseDate::Settlement.code()))
    )]
    #[option(tax_choice)]
    pub price_decrease_date: PriceDecreaseDate,
    // No hint: the discovery of `policy.set` has a budget of 24 KiB; the details are in
    // engine/docs/help/12-vat.md and in the warning of the purchase.
    #[field(
        rename = "singleTaxNonresidentServices",
        label = "ПДВ на послуги нерезидента в платника єдиного податку",
        default_value(json!(NonresidentServices::NoVat.code()))
    )]
    #[option(tax_choice)]
    pub nonresident_services: NonresidentServices,
    // The details are in engine/docs/help/12-vat.md and in the warning of the return; the discovery
    // of `policy.set` has a budget of 24 KiB.
    #[field(
        rename = "returnPastAdjustmentTerm",
        label = "Повернення постачальнику за ПН, складеною понад 1095 днів тому",
        default_value(json!(ReturnPastTerm::Supply.code()))
    )]
    #[option(tax_choice)]
    pub return_past_term: ReturnPastTerm,
    // The details are in engine/docs/help/12-vat.md and in the warning of the refund; the discovery
    // of `policy.set` has a budget of 24 KiB.
    #[field(
        rename = "refundPastAdjustmentTerm",
        label = "Повернення передоплати за ПН, складеною понад 1095 днів тому",
        default_value(json!(RefundPastTerm::SelfInvoice.code()))
    )]
    #[option(tax_choice)]
    pub refund_past_term: RefundPastTerm,
    // No hint: the discovery of `policy.set` has a budget of 24 KiB; the details are in
    // engine/docs/help/12-vat.md and in the warnings of the sale and the transfer.
    #[field(
        rename = "compensatingLiabilityTiming",
        label = "ПЗ за п. 198.5 ПКУ до реєстрації ПН",
        default_value(json!(LiabilityTiming::CreditRight.code()))
    )]
    #[option(tax_choice)]
    pub compensating_timing: LiabilityTiming,
    // The details are in engine/docs/help/12-vat.md; the discovery of `policy.set` has a budget of
    // 24 KiB.
    #[field(
        rename = "payableWriteOffLiability",
        label = "Списання боргу постачальникові, ПДВ з якого був у кредиті",
        default_value(json!(PayableWriteOff::SelfInvoice.code()))
    )]
    #[option(tax_choice)]
    pub payable_write_off: PayableWriteOff,
}

impl VatPolicy {
    /// The options of a policy, through the only reader, `AccountingPolicy::section` (the defaults
    /// of the metadata, the rules of the entered share).
    pub fn from_policy(policy: &AccountingPolicy) -> Result<VatPolicy> {
        policy.section::<VatPolicy>()
    }

    /// The options of `org` on `date`.
    pub fn load(ctx: &dyn engine::BoundedReads, org: &Id, date: Date) -> Result<VatPolicy> {
        Self::from_policy(&ctx.policy(org, date)?)
    }

    /// Who registers the issued tax invoices in ЄРПН.
    pub fn erpn_mode(&self) -> ErpnMode {
        if self.erpn_external {
            ErpnMode::External
        } else {
            ErpnMode::Simulator
        }
    }

    /// The entered share of the taxable supplies of a year (п. 199.2 ПКУ): `(year, share)`; the
    /// rules of the section ([`VatPolicy::problems_of`]) refused a share without its year or out
    /// of its limits.
    pub fn entered_share(&self) -> Option<(i32, VatCreditCoef)> {
        let share = VatCreditCoef::new(self.previous_year_share?).ok()?;
        let year = i32::try_from(self.previous_year_share_year?).ok()?;
        Some((year, share))
    }

    /// The period of the compensating liabilities of п. 198.5 ПКУ.
    pub fn compensating_timing(&self) -> engine::ports::CompensatingTiming {
        match self.compensating_timing {
            LiabilityTiming::CreditRight => engine::ports::CompensatingTiming::CreditRight,
            LiabilityTiming::UseDate => engine::ports::CompensatingTiming::UseDate,
        }
    }

    /// The rules for the entered share (the policy messages, without the value in quotes): 0–100 %
    /// with at most 2 decimals ([`VatCreditCoef`]), and the year given with the share (2000–2100).
    /// Paths are relative to the section.
    fn problems_of(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        let Some(p) = self.previous_year_share else {
            return errors;
        };
        let f = Self::F;
        if VatCreditCoef::new(p).is_err() {
            let text =
                if (VatCreditCoef::ZERO.value()..=VatCreditCoef::HUNDRED.value()).contains(&p) {
                    "Частку оподатковуваних операцій вводять з точністю до двох знаків після коми"
                } else {
                    "Частка оподатковуваних операцій має бути від 0 до 100 %"
                };
            errors.push(FieldError::new(f.previous_year_share.name(), text));
        }
        match self.previous_year_share_year {
            None => errors.push(FieldError::new(
                f.previous_year_share_year.name(),
                "Вкажіть рік, за який розраховано частку оподатковуваних операцій",
            )),
            Some(y) if !(2000..=2100).contains(&y) => errors.push(FieldError::new(
                f.previous_year_share_year.name(),
                "Некоректний рік (очікується, наприклад, 2025)",
            )),
            Some(_) => {}
        }
        errors
    }
}

/// Option of who registers the issued tax invoices in ЄРПН ([`ErpnMode`]).
pub const ERPN_MODE_OPTION: &str = VatPolicy::F.erpn_external.name();

/// The option for the date of the decreasing adjustment for a price decrease
/// ([`PriceDecreaseDate`]).
pub const PRICE_DECREASE_DATE_OPTION: &str = VatPolicy::F.price_decrease_date.name();

/// The option for the VAT on the services of a nonresident for a payer of the single tax
/// ([`NonresidentServices`]).
pub const NONRESIDENT_SERVICES_OPTION: &str = VatPolicy::F.nonresident_services.name();

/// Option of a return to the supplier past the term of an adjustment ([`ReturnPastTerm`]).
pub const RETURN_PAST_TERM_OPTION: &str = VatPolicy::F.return_past_term.name();

/// Option of a refund of a prepayment past the term of an adjustment ([`RefundPastTerm`]).
pub const REFUND_PAST_TERM_OPTION: &str = VatPolicy::F.refund_past_term.name();

/// Option of the entered share of the previous year, percent.
pub const SHARE_OPTION: &str = VatPolicy::F.previous_year_share.name();
/// Option of the year the entered share was computed for.
pub const SHARE_YEAR_OPTION: &str = VatPolicy::F.previous_year_share_year.name();

/// The option for the period of the compensating liabilities of п. 198.5 ПКУ for goods used in an
/// untaxed supply before the tax invoice of their purchase is registered ([`LiabilityTiming`]).
pub const COMPENSATING_TIMING_OPTION: &str = VatPolicy::F.compensating_timing.name();

/// The option [`COMPENSATING_TIMING_OPTION`] of a policy.
pub fn compensating_timing(policy: &AccountingPolicy) -> Result<engine::ports::CompensatingTiming> {
    Ok(VatPolicy::from_policy(policy)?.compensating_timing())
}

/// Title of the section on the policy form and in the printed order on the accounting policy.
pub const SECTION_LABEL: &str = "ПДВ";

/// Declares section 7 of the order and the options of the `vat` section on the policy form
/// (`meta.policyOptions`, [`VatPolicy`]): `policy.set` checks their values by this metadata and
/// the reader of the section. 7.1–7.7 and 7.9–7.12 apply to a VAT payer; 7.8 — the VAT of the
/// services of a nonresident — to a payer of the single tax of groups 1–3 that is
/// not a VAT payer, so the section applies to both.
pub fn register_options(m: &mut engine::ModuleBuilder<'_>) {
    m.policy(Policy::section(
        engine::PolicyOrderSection::new(super::MODULE, 7, SECTION_LABEL).applies(
            engine::Visibility::any(vec![
                engine::Visibility::flag(engine::ProfileFlag::VatPayer),
                single_tax_non_payer(),
            ]),
        ),
    ));
    m.policy(Policy::typed::<VatPolicy>(clauses));
    // Clause 7.2 is fixed (the former option `untaxedPurchasesLine`; its number is kept because no
    // number is freed before a new epoch); Порядок № 21 розд. V п. 4 пп. 1 (redaction of
    // 01.10.2024).
    m.policy(
        Policy::statement(
            super::MODULE,
            2,
            "untaxedPurchasesLine",
            UNTAXED_PURCHASES_CLAUSE,
            Some(engine::Basis::verified(
                "Порядок заповнення і подання податкової звітності з ПДВ (наказ Мінфіну № 21)",
                "розд. V п. 4 пп. 1",
                2024,
                10,
                1,
            )),
        )
        // Not printed, as the option was not: a rule of filling the return, not a method of
        // accounting.
        .unprinted(),
    );
}

/// Clause 7.2 of the order, fixed: line 10.4 of the VAT return.
pub const UNTAXED_PURCHASES_CLAUSE: &str = "Рядок 10.4 податкової декларації з ПДВ заповнювати обсягами придбання без податку на додану вартість: за зареєстрованими вхідними податковими накладними за ставкою 0 % і без ПДВ, а також придбання в осіб, що не є платниками ПДВ";

/// The clauses 7.1–7.12 of the options of [`VatPolicy`]: the numbers are permanent; the norms of
/// 7.1, 7.5 and 7.8–7.12 are checked against the primary sources.
pub fn clauses(_group: Option<&str>, o: FieldMeta) -> PolicyEntry {
    let f = VatPolicy::F;
    let payer = || engine::Visibility::flag(engine::ProfileFlag::VatPayer);
    let name = o.name.clone();
    if name == f.numbering.name() {
        o.clause(1)
            .applies(payer())
            // «Облік (нумерація) складених податкових накладних ведеться платником … у довільних
            // формі та порядку» (п. 6 абз. 5, redaction of 01.10.2024)
            .norm_verified(
                "Порядок заповнення податкової накладної (наказ Мінфіну № 1307)",
                "п. 6",
                2024,
                10,
                1,
            )
            .into()
    } else if name == f.invoice_composer.name() {
        o.clause(3).applies(payer()).into()
    } else if name == f.erpn_external.name() {
        o.clause(4).applies(payer()).into()
    } else if name == f.previous_year_share.name() {
        o.clause(5)
            .applies(payer())
            .norm_verified("ПКУ", "п. 199.2", 2026, 11, 1)
            .into()
    } else if name == f.previous_year_share_year.name() {
        o.clause(6).applies(payer()).into()
    } else if name == f.price_decrease_date.name() {
        o.clause(7).applies(payer()).norm("ПКУ", "п. 192.1").into()
    } else if name == f.nonresident_services.name() {
        o.clause(8)
            // A choice only for a payer of the single tax of groups 1–3 that is not a VAT payer.
            .applies(single_tax_non_payer())
            .value_warning(
                NonresidentServices::NoVat.code(),
                "позиція ґрунтується на постанові Верховного Суду від 23.07.2025 у справі № 520/32392/24; ДПС вимагає нарахувати ПДВ за ст. 208 ПКУ (ЗІР 101.01 № 41990), постанова колегії суддів від штрафу не звільняє (пп. 112.8.2, 112.8.3 ПКУ)",
            )
            .value_note(
                NonresidentServices::RecipientVat.code(),
                "ПДВ 20 % нараховується на дату акта (Дт 93 Кт 641), розрахунок податкових зобов'язань подається протягом 20 днів після місяця, сплата — ще 10 днів (п. 208.4 ПКУ; ЗІР 101.20 № 37020)",
            )
            .norm_verified("ПКУ", "пп. 3 п. 297.1, п. 208.2, 208.4", 2026, 11, 1)
            .into()
    } else if name == f.return_past_term.name() {
        o.clause(9)
            .applies(payer())
            .value_note(
                ReturnPastTerm::Supply.code(),
                "ПН на постачальника, рядок 1.1 (ЗІР 101.15 № 44888)",
            )
            .value_warning(
                ReturnPastTerm::Line15.code(),
                "ДПС вимагає ПН покупця; штраф 50 % ПДВ (п. 120-1.2 ПКУ)",
            )
            .norm_verified("ПКУ", "п. 192.1, пп. 14.1.191", 2026, 11, 1)
            .into()
    } else if name == f.refund_past_term.name() {
        o.clause(10)
            .applies(payer())
            .value_note(
                RefundPastTerm::SelfInvoice.code(),
                "рядок 4.1 (ЗІР 101.15 № 41571)",
            )
            .value_warning(RefundPastTerm::Line15.code(), "ДПС вимагає ПН за п. 198.5")
            .norm_verified("ПКУ", "п. 192.1, 198.5", 2026, 11, 1)
            .into()
    } else if name == f.payable_write_off.name() {
        o.clause(12)
            .applies(payer())
            .value_note(
                PayableWriteOff::SelfInvoice.code(),
                "рядок 4.1 (ЗІР 101.24 № 43482)",
            )
            .value_warning(
                PayableWriteOff::Line15.code(),
                "за Верховним Судом (№ 804/4180/17); ДПС вимагає ПН за п. 198.5",
            )
            .value_warning(
                PayableWriteOff::None.code(),
                "п. 198.5 списання не називає, але ДПС вимагає ПН, Верховний Суд — зменшення кредиту",
            )
            .norm_verified("ПКУ", "п. 192.1, 198.5", 2026, 12, 13)
            .into()
    } else {
        // `compensatingLiabilityTiming`. The law reads two ways: абз. 9 п. 198.5 ПКУ dates the
        // liabilities by the use («на дату початку їх фактичного використання»), while ст. 198 as a
        // whole compensates a credit that arose, so the ДПС (ЗІР 101.06 № 41102, 101.14 № 35191,
        // 101.13 № 40501, 101.16 № 43239) dates them by the period in which the right to the credit
        // arose (the registration of the tax invoice, п. 198.6). The payer chooses; the default is
        // by the right to the credit.
        o.clause(11)
            .applies(payer())
            .norm_verified("ПКУ", "п. 198.5, 198.6", 2026, 11, 1)
            .into()
    }
}

/// A payer of the single tax of groups 1–3 that is not a VAT payer: the organizations the option
/// [`NONRESIDENT_SERVICES_OPTION`] applies to (the profile fields `vatPayer`, `taxSystem`).
fn single_tax_non_payer() -> engine::Visibility {
    engine::Visibility::all(vec![
        engine::Visibility::flag(engine::ProfileFlag::VatPayer).not(),
        engine::Visibility::single_tax(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::{FieldSet, TypedRow};

    fn policy(section: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(super::super::MODULE, section);
        p
    }

    fn fields(v: Value) -> Vec<String> {
        match VatPolicy::from_policy(&policy(v)).unwrap_err() {
            Error::Validation { messages } => messages.into_iter().map(|e| e.field).collect(),
            e => panic!("{e}"),
        }
    }

    /// Every option the module reads is an option of the form, clauses 7.1 and 7.3–7.12
    /// in the order of the fields, the JSON keys as before; the former `untaxedPurchasesLine` is
    /// the one internal key (7.2 — a fixed clause).
    #[test]
    fn every_option_is_on_the_form_under_its_clause() {
        let uses = VatPolicy::options();
        assert_eq!(uses.len(), VatPolicy::field_metas().len());
        let internal: Vec<String> = uses
            .iter()
            .filter(|(_, u)| matches!(u, engine::policy::OptionUse::Internal { .. }))
            .map(|(f, _)| f.name.clone())
            .collect();
        assert_eq!(internal, ["untaxedPurchasesLine"]);
        let numbered: Vec<(String, u16)> = uses
            .into_iter()
            .filter(|(_, u)| matches!(u, engine::policy::OptionUse::Form { .. }))
            .map(|(f, _)| match clauses(None, f.clone()) {
                PolicyEntry::Numbered(n) => (f.name, n.no),
                PolicyEntry::Plain(_) => (f.name, 0),
            })
            .collect();
        let names: Vec<&str> = numbered.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "taxInvoiceNumbering",
                "invoiceComposer",
                "erpnExternal",
                "previousYearShare",
                "previousYearShareYear",
                "priceDecreaseAdjustmentDate",
                "singleTaxNonresidentServices",
                "returnPastAdjustmentTerm",
                "refundPastAdjustmentTerm",
                "compensatingLiabilityTiming",
                "payableWriteOffLiability"
            ]
        );
        let numbers: Vec<u16> = numbered.iter().map(|(_, n)| *n).collect();
        assert_eq!(numbers, [1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    }

    #[test]
    fn defaults_and_options() {
        let d = VatPolicy::from_policy(&AccountingPolicy::default()).unwrap();
        assert_eq!(d.numbering, Numbering::Year);
        // Line 10.4 is no option.
        assert_eq!(d.untaxed_purchases_line, None);
        assert_eq!(d.invoice_composer, InvoiceComposer::Director);
        assert_eq!(d.entered_share(), None);
        assert_eq!(d.erpn_mode(), ErpnMode::Simulator);
        assert_eq!(d.price_decrease_date, PriceDecreaseDate::Settlement);
        assert_eq!(d.nonresident_services, NonresidentServices::NoVat);
        // The buyer's supply by default.
        assert_eq!(d.return_past_term, ReturnPastTerm::Supply);
        // The liabilities by п. 198.5 by default.
        assert_eq!(d.refund_past_term, RefundPastTerm::SelfInvoice);
        assert_eq!(
            d.compensating_timing(),
            engine::ports::CompensatingTiming::CreditRight
        );
        // The position of the ДПС by default.
        assert_eq!(d.payable_write_off, PayableWriteOff::SelfInvoice);
        let f = VatPolicy::F;
        let mut section = Row::new();
        section.write(f.numbering, Numbering::Month);
        section.write(f.invoice_composer, InvoiceComposer::Accountant);
        section.write(f.nonresident_services, NonresidentServices::RecipientVat);
        section.write(f.return_past_term, ReturnPastTerm::Line15);
        section.write(f.refund_past_term, RefundPastTerm::Line15);
        section.write(f.price_decrease_date, PriceDecreaseDate::PriceChange);
        section.write(f.compensating_timing, LiabilityTiming::UseDate);
        section.write(f.payable_write_off, PayableWriteOff::None);
        section.write(f.erpn_external, true);
        let p = VatPolicy::from_policy(&policy(Value::Object(section))).unwrap();
        assert_eq!(p.payable_write_off, PayableWriteOff::None);
        assert_eq!(p.numbering, Numbering::Month);
        assert_eq!(p.invoice_composer, InvoiceComposer::Accountant);
        assert_eq!(p.nonresident_services, NonresidentServices::RecipientVat);
        assert_eq!(p.return_past_term, ReturnPastTerm::Line15);
        assert_eq!(p.refund_past_term, RefundPastTerm::Line15);
        assert_eq!(p.price_decrease_date, PriceDecreaseDate::PriceChange);
        assert_eq!(
            p.compensating_timing(),
            engine::ports::CompensatingTiming::UseDate
        );
        assert_eq!(p.erpn_mode(), ErpnMode::External);
        // An unknown value is an error of its field (no silent default).
        let mut unknown = Row::new();
        unknown.insert(f.nonresident_services.name().to_string(), Value::from("x"));
        assert_eq!(
            fields(Value::Object(unknown)),
            ["policy.vat.singleTaxNonresidentServices"]
        );
    }

    #[test]
    fn entered_share_of_the_previous_year() {
        // The share with its year, a comma accepted.
        let p = VatPolicy::from_policy(&policy(
            json!({"previousYearShare": "52,94", "previousYearShareYear": 2025}),
        ))
        .unwrap();
        assert_eq!(
            p.entered_share(),
            Some((2025, VatCreditCoef::percent(5294, 2)))
        );
        // A blank value means no share, so no year is needed.
        let p = VatPolicy::from_policy(&policy(
            json!({"previousYearShare": "", "previousYearShareYear": null}),
        ))
        .unwrap();
        assert_eq!(p.entered_share(), None);
        // A share without its year, out of its limits, too precise; a year out of its limits.
        assert_eq!(
            fields(json!({"previousYearShare": 30})),
            ["policy.vat.previousYearShareYear"]
        );
        assert_eq!(
            fields(json!({"previousYearShare": "101", "previousYearShareYear": 1999})),
            [
                "policy.vat.previousYearShare",
                "policy.vat.previousYearShareYear"
            ]
        );
        let e = VatPolicy::from_policy(&policy(
            json!({"previousYearShare": "12.345", "previousYearShareYear": 2025}),
        ))
        .unwrap_err()
        .to_string();
        assert!(e.contains("двох знаків після коми"), "{e}");
        let e = VatPolicy::from_policy(&policy(
            json!({"previousYearShare": "130", "previousYearShareYear": 2025}),
        ))
        .unwrap_err()
        .to_string();
        assert!(e.contains("від 0 до 100 %"), "{e}");
    }
}
