//! `rates.import {fileName?, base64, currencies?}` imports the official НБУ rates from a
//! bank.gov.ua file (JSON, XML or CSV of the service «Офіційний курс гривні щодо іноземних валют»,
//! [`crate::accounting::fx::nbu_file`]). Every rate of a currency of the catalog «Валюти» is set
//! from its date, as `rates.set` sets one (from a file, without the network). A call with the API's
//! `dryRun` (the transaction is rolled back) reports what would change (new rates, replaced ones,
//! closed periods) without writing; the client shows this and asks the accountant to confirm.

use std::collections::{BTreeMap, BTreeSet};

use base64::Engine as _;
use chrono::NaiveDate;
use kernel::Rate;

use crate::accounting::fx::nbu_file::{self, NbuRate};
use crate::ctx::WriteCtx;
use crate::error::{Error, FieldError, Result};
use crate::kinds::Currency;
use crate::typed::Kind;
use crate::usecase::{Code, Command, Notices};

crate::input! {
    #[derive(Debug)]
    pub struct RatesImportInput {
        fileName: ["trim", "string", {"max_length": 255}],
        // At most 16 MiB of a file: 4 · ⌈16 777 216 / 3⌉ = 22 369 624 characters of Base64.
        base64: ["required", "string", {"max_length": 22_369_624}],
        currencies: {"list_of": ["required", "trim", "string"]},
    }
}

crate::receipt! {
    /// What the file gave for one currency of the catalog.
    #[derive(PartialEq, schemars::JsonSchema)]
    #[schemars(rename = "RatesImportCurrency")]
    pub struct CurrencyImport {
        #[schemars(with = "String")]
        pub currency: Code,
        /// The first and the last date of its rates in the file.
        pub from: NaiveDate,
        pub to: NaiveDate,
        /// Rates from dates that had none.
        pub added: u32,
        /// Rates that replace another rate recorded from the same date.
        pub replaced: u32,
        /// Rates already recorded as they are.
        pub unchanged: u32,
    }
}

crate::receipt! {
    /// The result of the import (or of its preview with the API's `dryRun`), which is also its
    /// receipt: the counts of what it wrote, the codes skipped and the closed periods it found.
    #[derive(PartialEq, schemars::JsonSchema)]
    pub struct RatesImported {
        /// By currency, in the order of the codes.
        pub currencies: Vec<CurrencyImport>,
        pub added: u32,
        pub replaced: u32,
        pub unchanged: u32,
        /// The currencies in the file that are not in the catalog «Валюти» (or were not asked for):
        /// their rates are not set.
        #[schemars(with = "Vec<String>")]
        pub skipped: Vec<Code>,
        /// The closed periods the new rates fall into, one per currency and organization (the
        /// rates are set anyway; the months will need reclosing, as with `rates.set`).
        #[schemars(with = "crate::notice::Notices")]
        pub warnings: Notices,
    }
}

pub struct RatesImport;

impl Command for RatesImport {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "rates.import";
    /// A rate in the database is part of the accounting setup (`setup`), as with `rates.set`.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::SETUP);
    const DESCRIPTION: &'static str = "Курси НБУ з файлу bank.gov.ua";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("fileName", "Ім'я файлу"),
        ("base64", "Вміст файлу (Base64)"),
        (
            "currencies",
            "Валюти (коди); порожньо — усі валюти довідника",
        ),
    ];
    type Input = RatesImportInput;
    type Output = RatesImported;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: RatesImportInput, ctx: &mut WriteCtx<'_>) -> Result<RatesImported> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(input.base64.trim())
            .map_err(|_| Error::field("base64", "Вміст файлу має бути закодовано в Base64"))?;
        let rates = nbu_file::parse(&bytes).map_err(|e| Error::field("base64", e))?;
        // The foreign currencies in the catalog; the requested ones must be among them.
        let catalog: Vec<String> = ctx
            .catalog_items(Currency::CODE, None)?
            .into_iter()
            .map(|c| c.code.trim().to_uppercase())
            .filter(|c| c != crate::accounting::fx::UAH)
            .collect();
        let wanted: Vec<String> = match &input.currencies {
            Some(list) if !list.is_empty() => {
                let mut errors = Vec::new();
                let codes: Vec<String> = list.iter().flatten().map(|c| c.to_uppercase()).collect();
                for (i, c) in codes.iter().enumerate() {
                    if !catalog.contains(c) {
                        errors.push(FieldError::new(
                            format!("currencies[{i}]"),
                            format!("Валюти «{c}» немає в довіднику «Валюти»"),
                        ));
                    }
                }
                Error::check(errors)?;
                codes
            }
            _ => catalog,
        };
        apply(ctx, &rates, &wanted)
    }
}

/// The rates of the `wanted` currencies by currency and date (for one date, the last one in the
/// file wins); the rest are returned as skipped codes.
fn by_currency(
    rates: &[NbuRate],
    wanted: &[String],
) -> (BTreeMap<String, BTreeMap<NaiveDate, Rate>>, Vec<String>) {
    let mut taken: BTreeMap<String, BTreeMap<NaiveDate, Rate>> = BTreeMap::new();
    let mut skipped: BTreeSet<String> = BTreeSet::new();
    for r in rates {
        if wanted.contains(&r.currency) {
            taken
                .entry(r.currency.clone())
                .or_default()
                .insert(r.date, r.rate);
        } else if !skipped.contains(&r.currency) {
            skipped.insert(r.currency.clone());
        }
    }
    (taken, skipped.into_iter().collect())
}

fn apply(ctx: &mut WriteCtx<'_>, rates: &[NbuRate], wanted: &[String]) -> Result<RatesImported> {
    let (taken, skipped) = by_currency(rates, wanted);
    if taken.is_empty() {
        return Err(Error::field(
            "base64",
            format!(
                "У файлі немає курсів валют довідника «Валюти» ({}){}",
                if wanted.is_empty() {
                    "іноземних валют у довіднику немає".to_string()
                } else {
                    wanted.join(", ")
                },
                if skipped.is_empty() {
                    String::new()
                } else {
                    format!(": у файлі — {}", skipped.join(", "))
                }
            ),
        ));
    }
    let mut out = RatesImported {
        currencies: Vec::new(),
        added: 0,
        replaced: 0,
        unchanged: 0,
        skipped: skipped
            .into_iter()
            .map(Code::new)
            .collect::<Result<Vec<_>>>()?,
        warnings: Notices::default(),
    };
    let mut warnings = crate::notice::Notices::default();
    for (currency, dates) in &taken {
        let (Some(from), Some(to)) = (
            dates.keys().next().copied(),
            dates.keys().next_back().copied(),
        ) else {
            continue;
        };
        let mut row = CurrencyImport {
            currency: Code::new(currency.as_str())?,
            from,
            to,
            added: 0,
            replaced: 0,
            unchanged: 0,
        };
        // The earliest date whose rate changes, for finding the closed periods it falls into.
        let mut first_change: Option<NaiveDate> = None;
        for (date, rate) in dates {
            match ctx.rate_recorded_on(currency, *date)? {
                Some(before) if before == *rate => {
                    row.unchanged += 1;
                    continue;
                }
                Some(_) => row.replaced += 1,
                None => row.added += 1,
            }
            first_change.get_or_insert(*date);
            ctx.set_rate(currency, *date, *rate)?;
        }
        if let Some(date) = first_change {
            let change = ctx.rate_change(currency, date, None)?;
            warnings.append(change.warnings);
        }
        out.added += row.added;
        out.replaced += row.replaced;
        out.unchanged += row.unchanged;
        out.currencies.push(row);
    }
    out.warnings = warnings.into();
    Ok(out)
}
