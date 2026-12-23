//! The salary project on a bank account card (`bank_account` of the core). It holds the number and
//! date of the organization's contract with the bank that pays the wages to the card accounts of
//! the employees, printed in the register «Реєстр на зарахування коштів на картрахунки
//! працівників», and the file template of the register that the bank takes
//! ([`crate::payroll::domain::salary_register::parse_template`]; blank gives the general format).

use engine::extension::{Checks, Draft, Extension, Of, Phase, Read};
use engine::kinds::BankAccount;
use engine::prelude::*;
use engine::typed::{CatalogFields, NoTables, TypedRow};

use crate::payroll::domain::salary_register::parse_template;

/// «Зарплатний проєкт» on a bank account card.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct SalaryProjectData {
    #[field(
        label = "Договір зарплатного проєкту: номер",
        hint = "Договір з банком про виплату зарплати на картрахунки працівників; друкується в реєстрі для банку",
        facet = "Зарплатний проєкт"
    )]
    pub salary_project_number: Option<String>,
    #[field(
        label = "Договір зарплатного проєкту: дата",
        facet = "Зарплатний проєкт"
    )]
    pub salary_project_date: Option<Date>,
    #[field(
        label = "Шаблон файла реєстру зарплатного проєкту",
        hint = "Колонки файла CSV реєстру в порядку, який приймає банк, через «;»: Номер;ТабельнийНомер;ПІБ;Прізвище;Ім'я;ПоБатькові;РНОКПП;IBAN;Сума. Заголовок банку — після «=»: ПІБ=FIO;IBAN=IBAN;Сума=SUM. Порожньо — загальний формат Номер;ПІБ;РНОКПП;IBAN;Сума",
        facet = "Зарплатний проєкт"
    )]
    pub salary_register_template: Option<String>,
}

/// The salary project of a card of a bank account.
#[derive(Debug, Clone, PartialEq)]
pub struct SalaryProject {
    /// The contract number; blank if it is not on the card (a line to fill in by hand).
    pub number: String,
    pub date: Option<Date>,
    /// The file template; blank for the general format.
    pub template: String,
}

/// The salary project of a card of a bank account.
pub fn salary_project(item: &CatalogItem) -> Result<SalaryProject> {
    let d = item.data_draft::<SalaryProjectData>().strict()?;
    Ok(SalaryProject {
        // saturate: no contract on the card gives a blank contract line
        number: d.salary_project_number.unwrap_or_default(),
        date: d.salary_project_date,
        // saturate: no template on the card gives the general format
        template: d.salary_register_template.unwrap_or_default(),
    })
}

/// The extension of «Банківський рахунок» (`Of<BankAccount>`).
pub struct SalaryProjectOnBankAccount;

impl Extension for SalaryProjectOnBankAccount {
    type On = Of<BankAccount>;
    type Fields = SalaryProjectData;
    type Tables = NoTables;

    /// The template names known columns only (on saving the card).
    fn check(
        _r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        let f = SalaryProjectData::F;
        match phase {
            Phase::Commit => {
                if let Some(t) = on.item.data.read(f.salary_register_template)?
                    && let Err(e) = parse_template(&t)
                {
                    out.error(f.salary_register_template, &e);
                }
            }
            Phase::Edit | Phase::Withdraw => {}
        }
        Ok(())
    }
}
