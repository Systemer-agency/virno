//! `vat.declarationSettings.set {org, period, seaAmount?, taxDebt?, refundToAccount?,
//! refundBankAccount?, refundPayments?: [{tax, treasuryAccount, amount}]}`: stores a month's VAT
//! return settings. All field errors are reported together (1001).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::typed::TypedRow;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};

use crate::vat_return::registers::settings::{self, RefundPayment, ReturnSettings};

engine::input! {
    #[derive(Debug)]
    pub struct ReturnSettingsSetInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        seaAmount: "amount",
        taxDebt: "amount",
        refundToAccount: "amount",
        refundBankAccount: "uuid",
        refundPayments: {"list_of_objects": {
            tax: "uuid",
            treasuryAccount: "string",
            amount: "amount",
        }},
    }
}

pub struct DeclarationSettingsSet;

engine::receipt! {
    /// What `vat.declarationSettings.set` wrote: `org`'s return settings for `period`.
    pub struct SettingsWritten {
        pub org: Id,
        pub period: Period,
    }
}

const LABELS: &[(&str, &str)] = &[
    ("seaAmount", "Сума за п. 200¹.3 ПКУ на момент подання"),
    ("taxDebt", "Податковий борг з ПДВ"),
    (
        "refundToAccount",
        "Бюджетне відшкодування на рахунок у банку",
    ),
    (
        "refundBankAccount",
        "Рахунок у банку для бюджетного відшкодування",
    ),
    (
        "refundPayments",
        "Бюджетне відшкодування в рахунок інших платежів",
    ),
    ("refundPayments.tax", "Податок"),
    ("refundPayments.treasuryAccount", "Рахунок у Казначействі"),
    ("refundPayments.amount", "Сума"),
];

fn non_negative(errors: &mut Vec<FieldError>, field: &str, a: Option<Amount>) -> Amount {
    check_non_negative(errors, field, a);
    // saturate: a blank amount means nothing is claimed (a period without settings claims nothing)
    a.unwrap_or(Amount::ZERO)
}

/// Adds an error if the amount of `field` is negative; a blank amount is not negative.
fn check_non_negative(errors: &mut Vec<FieldError>, field: &str, a: Option<Amount>) {
    if a.is_some_and(Amount::is_negative) {
        errors.push(FieldError::new(field, "Сума не може бути від'ємною"));
    }
}

impl Command for DeclarationSettingsSet {
    const NAME: &'static str = "vat.declarationSettings.set";
    /// Writes the settings of the processor «Декларація з ПДВ»: `RUN`.
    const ACCESS: Access = Access::processor("vat.declaration.get", ProcAction::Run);
    const DESCRIPTION: &'static str = "Записати налаштування декларації з ПДВ за місяць (податковий борг, бюджетне відшкодування)";
    const LABELS: &'static [(&'static str, &'static str)] = LABELS;
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    /// It writes the month's return settings.
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = ReturnSettingsSetInput;
    /// The organization and the month written; the answer is the settings read again.
    type Output = SettingsWritten;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<ReturnSettings>()
    }

    fn respond(&self, done: &SettingsWritten, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(settings::load(
            ctx,
            &done.org,
            done.period,
        )?)?)
    }

    fn execute(
        &self,
        input: ReturnSettingsSetInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<SettingsWritten> {
        super::require_org(ctx, &input.org)?;
        let mut errors = Vec::new();
        let sea_amount = input.sea_amount.map(|a| *a);
        check_non_negative(&mut errors, "seaAmount", sea_amount);
        let tax_debt = non_negative(&mut errors, "taxDebt", input.tax_debt.map(|a| *a));
        let refund_to_account = non_negative(
            &mut errors,
            "refundToAccount",
            input.refund_to_account.map(|a| *a),
        );
        let refund_bank_account = input.refund_bank_account.map(|a| *a);
        match refund_bank_account {
            None if refund_to_account.is_positive() => errors.push(FieldError::new(
                "refundBankAccount",
                "Вкажіть рахунок у банку для бюджетного відшкодування",
            )),
            None => {}
            Some(id) => match ctx.catalog_item_opt(&id)? {
                Some(acc) if acc.catalog_type == "bank_account" => {
                    if crate::sea::is_sea_account(&acc.data)? {
                        errors.push(FieldError::new(
                            "refundBankAccount",
                            "Бюджетне відшкодування перераховується на поточний рахунок у банку, а не на рахунок СЕА ПДВ (Д3, пп. «а»)",
                        ));
                    } else if acc
                        .data
                        .read(engine::cash::BankAccountData::F.iban)?
                        .is_none_or(|i| i.trim().is_empty())
                    {
                        errors.push(FieldError::new(
                            "refundBankAccount",
                            "У картці рахунку немає IBAN",
                        ));
                    }
                }
                _ => errors.push(FieldError::new(
                    "refundBankAccount",
                    "Оберіть рахунок у банку з довідника «Банківські рахунки»",
                )),
            },
        }
        let mut refund_payments = Vec::new();
        for (i, p) in input
            .refund_payments
            // saturate: no payments of the refund listed: none
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            let path = |f: &str| format!("refundPayments[{i}].{f}");
            // saturate: the check above reports a blank payment amount; zero here
            let amount = p.amount.map(|a| *a).unwrap_or(Amount::ZERO);
            if !amount.is_positive() {
                errors.push(FieldError::new(
                    path("amount"),
                    "Сума має бути більшою за нуль",
                ));
            }
            let account = p
                .treasury_account
                // saturate: the field check reports a blank treasury account
                .unwrap_or_default()
                .trim()
                .replace(' ', "");
            if account.is_empty() {
                errors.push(FieldError::new(
                    path("treasuryAccount"),
                    "Вкажіть рахунок у Казначействі (IBAN)",
                ));
            }
            let tax = match p.tax.map(|t| *t) {
                None => {
                    errors.push(FieldError::new(
                        path("tax"),
                        "Вкажіть податок, у рахунок якого зараховується відшкодування",
                    ));
                    None
                }
                Some(id) => match ctx.catalog_item_opt(&id)? {
                    Some(t) if t.catalog_type == "tax" => {
                        if t.data
                            .read(engine::core_catalogs::TaxData::F.budget_code)?
                            .is_none_or(|c| c.trim().is_empty())
                        {
                            errors.push(FieldError::new(
                                path("tax"),
                                "У довіднику «Податки» не заповнено код бюджетної класифікації",
                            ));
                        }
                        Some(id)
                    }
                    _ => {
                        errors.push(FieldError::new(
                            path("tax"),
                            "Оберіть податок з довідника «Податки»",
                        ));
                        None
                    }
                },
            };
            if let Some(tax) = tax {
                refund_payments.push(RefundPayment {
                    tax,
                    treasury_account: account,
                    amount,
                });
            }
        }
        Error::check(errors)?;
        let s = ReturnSettings {
            sea_amount,
            tax_debt,
            refund_to_account,
            refund_bank_account,
            refund_payments,
        };
        settings::save(ctx, &input.org, *input.period, &s)?;
        Ok(SettingsWritten {
            org: *input.org,
            period: *input.period,
        })
    }
}
