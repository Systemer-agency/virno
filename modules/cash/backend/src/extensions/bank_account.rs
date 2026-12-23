//! Extends «Банківський рахунок» (the core's `bank_account`) with the template of the CSV file of
//! payment instructions for the client-bank (the file is «1С — Клієнт банку» by default, or CSV by
//! the bank's template). The template is the order of the columns that the account's bank reads
//! ([`crate::domain::client_bank::CsvColumn`]); if it is blank, every column goes in the default
//! order.

use engine::extension::{Checks, Draft, Extension, Of, Phase, Read};
use engine::kinds::BankAccount;
use engine::prelude::*;
use engine::typed::{CatalogFields, NoTables, TypedRow};

use crate::domain::client_bank::parse_template;

/// The client-bank section of a bank account card.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct BankAccountExportData {
    #[field(
        label = "Шаблон CSV для клієнт-банку",
        hint = "Колонки файла CSV платежів у порядку, який приймає банк, через «;»: Номер;Дата;Сума;Платник;КодПлатника;РахунокПлатника;БанкПлатника;МФОПлатника;Отримувач;КодОтримувача;РахунокОтримувача;БанкОтримувача;МФООтримувача;Призначення. Порожньо — усі колонки в цьому порядку"
    )]
    pub csv_template: Option<String>,
}

/// Returns the card's CSV file template; blank means the default.
pub fn csv_template(item: &CatalogItem) -> Result<String> {
    let template = item
        .data_draft::<BankAccountExportData>()
        .strict()?
        .csv_template;
    // saturate: a card without a template uses the default columns
    Ok(template.unwrap_or_default())
}

/// The extension of «Банківський рахунок» (`Of<BankAccount>`).
pub struct ExportOnBankAccount;

impl Extension for ExportOnBankAccount {
    type On = Of<BankAccount>;
    type Fields = BankAccountExportData;
    type Tables = NoTables;

    /// The template names known columns only (on saving the card).
    fn check(
        _r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        let f = BankAccountExportData::F;
        match phase {
            Phase::Commit => {
                if let Some(t) = on.item.data.read(f.csv_template)?
                    && let Err(e) = parse_template(&t)
                {
                    out.error(f.csv_template, &e);
                }
            }
            Phase::Edit | Phase::Withdraw => {}
        }
        Ok(())
    }
}
