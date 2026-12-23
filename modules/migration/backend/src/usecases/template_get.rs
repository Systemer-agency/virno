//! `migration.template.get {kinds?}` returns an XLSX workbook with the canonical sheets of the
//! migration, one sheet per kind with the headers the program recognizes, for an accountant who
//! fills in the tables by hand or copies them from other programs.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use crate::access::PROCESSOR;
use crate::sheet::fields::SheetKind;

/// The kinds of a table the template has a sheet for (`kinds`): the catalogs and the flat table
/// of balances of [`SheetKind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum TemplateKind {
    #[value(code = SheetKind::Counterparties.code())]
    Counterparties,
    #[value(code = SheetKind::Contracts.code())]
    Contracts,
    #[value(code = SheetKind::Items.code())]
    Items,
    #[value(code = SheetKind::Warehouses.code())]
    Warehouses,
    #[value(code = SheetKind::Persons.code())]
    Persons,
    #[value(code = SheetKind::Employees.code())]
    Employees,
    #[value(code = SheetKind::FixedAssets.code())]
    FixedAssets,
    #[value(code = SheetKind::BankAccounts.code())]
    BankAccounts,
    #[value(code = SheetKind::Balances.code())]
    Balances,
}

engine::input! {
    #[derive(Debug)]
    pub struct TemplateInput {
        kinds: {"list_of": {"one_of": TemplateKind}},
    }
}

pub struct TemplateGet;

impl Query for TemplateGet {
    const NAME: &'static str = "migration.template.get";
    const DESCRIPTION: &'static str = "XLSX-шаблон таблиць перенесення";
    /// The template of the tables, downloaded from the screen of the processor: its `VIEW`.
    const ACCESS: Access = Access::processor(PROCESSOR, ProcAction::View);
    const LABELS: &'static [(&'static str, &'static str)] = &[("kinds", "Види таблиць")];
    type Speed = engine::usecase::Fast;
    type Input = TemplateInput;
    type Output = crate::template::TemplateFile;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: TemplateInput,
        _ctx: &dyn engine::InteractiveReads,
    ) -> Result<crate::template::TemplateFile> {
        let kinds: Vec<String> = input
            .kinds
            .map(|k| {
                k.into_iter()
                    .flatten()
                    .map(|k| k.code().to_string())
                    .collect()
            })
            // saturate: a template without columns has none
            .unwrap_or_default();
        crate::template::workbook(&kinds)
    }
}
