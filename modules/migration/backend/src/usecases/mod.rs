//! Use cases of the module (`migration.*`).

mod analyze;
mod batch_list;
mod import;
mod preview;
mod template_get;

pub use analyze::{Analyze, AnalyzeInput};
pub use batch_list::{BatchesInput, MigrationBatchList};
pub use import::Import;
pub use preview::Preview;
pub use template_get::{TemplateGet, TemplateInput};

use engine::prelude::*;

use crate::model::{Level, LevelCode};
use crate::request::{AccountMapping, Options, Policy, Request, decode_files};
use crate::sheet::SheetOverride;
use crate::sheet::fields::SheetKind;

/// The table kinds the accountant can choose for a sheet (`sheets[].kind` of `migration.analyze`,
/// `.preview`, `.import`): the kinds of [`SheetKind`] except the turnovers, the cash flows and the
/// equity, which the program recognizes on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum SheetChoice {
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
    #[value(code = SheetKind::TrialBalance.code())]
    TrialBalance,
    #[value(code = SheetKind::Skip.code())]
    Skip,
}

impl SheetChoice {
    /// The table kind.
    pub fn kind(self) -> SheetKind {
        match self {
            SheetChoice::Counterparties => SheetKind::Counterparties,
            SheetChoice::Contracts => SheetKind::Contracts,
            SheetChoice::Items => SheetKind::Items,
            SheetChoice::Warehouses => SheetKind::Warehouses,
            SheetChoice::Persons => SheetKind::Persons,
            SheetChoice::Employees => SheetKind::Employees,
            SheetChoice::FixedAssets => SheetKind::FixedAssets,
            SheetChoice::BankAccounts => SheetKind::BankAccounts,
            SheetChoice::Balances => SheetKind::Balances,
            SheetChoice::TrialBalance => SheetKind::TrialBalance,
            SheetChoice::Skip => SheetKind::Skip,
        }
    }
}

/// The levels of an ОСВ that the accountant can specify (`sheets[].levels`): the codes of
/// [`LevelCode`] except `drop_warn`, which only the dictionary assigns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum LevelChoice {
    #[value(code = LevelCode::Counterparty.code())]
    Counterparty,
    #[value(code = LevelCode::Contract.code())]
    Contract,
    #[value(code = LevelCode::Item.code())]
    Item,
    #[value(code = LevelCode::Warehouse.code())]
    Warehouse,
    #[value(code = LevelCode::FixedAsset.code())]
    FixedAsset,
    #[value(code = LevelCode::Employee.code())]
    Employee,
    #[value(code = LevelCode::Tax.code())]
    Tax,
    #[value(code = LevelCode::BankAccount.code())]
    BankAccount,
    #[value(code = LevelCode::CashDesk.code())]
    CashDesk,
    #[value(code = LevelCode::ExpenseItem.code())]
    ExpenseItem,
    #[value(code = LevelCode::IncomeItem.code())]
    IncomeItem,
    #[value(code = LevelCode::Division.code())]
    Division,
    #[value(code = LevelCode::Currency.code())]
    Currency,
    #[value(code = LevelCode::Batch.code())]
    Batch,
    #[value(code = LevelCode::Drop.code())]
    Drop,
}

impl LevelChoice {
    /// The level.
    pub fn level(self) -> Level {
        let code = match self {
            LevelChoice::Counterparty => LevelCode::Counterparty,
            LevelChoice::Contract => LevelCode::Contract,
            LevelChoice::Item => LevelCode::Item,
            LevelChoice::Warehouse => LevelCode::Warehouse,
            LevelChoice::FixedAsset => LevelCode::FixedAsset,
            LevelChoice::Employee => LevelCode::Employee,
            LevelChoice::Tax => LevelCode::Tax,
            LevelChoice::BankAccount => LevelCode::BankAccount,
            LevelChoice::CashDesk => LevelCode::CashDesk,
            LevelChoice::ExpenseItem => LevelCode::ExpenseItem,
            LevelChoice::IncomeItem => LevelCode::IncomeItem,
            LevelChoice::Division => LevelCode::Division,
            LevelChoice::Currency => LevelCode::Currency,
            LevelChoice::Batch => LevelCode::Batch,
            LevelChoice::Drop => LevelCode::Drop,
        };
        code.level()
    }
}

/// The ОСВ levels of a sheet as the accountant specified them (a blank position means none).
pub(crate) fn levels(
    levels: Vec<Option<engine::usecase::OneOf<LevelChoice>>>,
) -> Vec<Option<Level>> {
    levels
        .into_iter()
        .flatten()
        .map(|l| Some(l.level()))
        .collect()
}

engine::input! {
    #[derive(Debug)]
    pub struct MigrationInput {
        org: ["required", "uuid"],
        date: "date",
        files: ["required", "not_empty_list", {"list_of_objects": {
            name: ["required", "trim", "string", {"max_length": 255}],
            content: ["required", "string"],
        }}],
        sheets: {"list_of_objects": {
            file: ["required", "integer"],
            sheet: [{"default": 0}, "integer"],
            kind: {"one_of": SheetChoice},
            columns: "object",
            levels: {"list_of": {"one_of": LevelChoice}},
            account: "account",
        }},
        accounts: {"list_of_objects": {
            from: ["required", "trim", "string", {"max_length": 10}],
            to: "account",
            skip: "boolean",
            sub: "object",
        }},
        options: {"nested_object": {
            update: [{"default": "FILL_EMPTY"}, {"one_of": Policy}],
            createMissing: [{"default": true}, "boolean"],
            replaceBalances: [{"default": false}, "boolean"],
        }},
        expectedHash: "string",
    }
    objects { "accounts.sub": crate::request::SubcontoMapping }
    by_metadata { "sheets.columns": crate::request::ColumnMap }
}

/// Labels of the fields for the messages.
pub const LABELS: &[(&str, &str)] = &[
    ("files", "Файли"),
    ("files.name", "Назва файлу"),
    ("files.content", "Вміст файлу"),
    ("date", "Дата залишків"),
    ("sheets", "Таблиці"),
    ("sheets.kind", "Вид таблиці"),
    ("sheets.file", "Файл"),
    ("accounts", "Відповідність рахунків"),
    ("accounts.from", "Рахунок BAS"),
    ("accounts.to", "Рахунок"),
    ("options.update", "Оновлення наявних"),
    ("expectedHash", "Відбиток перегляду"),
];

/// The request of a run from the input; the accounts of the mapping are checked against the
/// chart (1001 `accounts[i].to`).
pub(crate) fn request(ctx: &ReadCtx<'_>, input: MigrationInput, preview: bool) -> Result<Request> {
    let files: Vec<(String, String)> = input
        .files
        .into_iter()
        // saturate: a file without a name gets a blank one
        .map(|f| (f.name.unwrap_or_default(), f.content))
        .collect();
    let files = decode_files(&files)?;
    let chart = ctx.chart()?;
    let mut errors = Vec::new();
    let accounts: Vec<AccountMapping> = input
        .accounts
        // saturate: no account mapping means none
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .map(|(i, a)| {
            if let Some(to) = &a.to
                && !chart.get(to).is_some_and(|_| chart.is_leaf(to))
            {
                errors.push(FieldError::new(
                    format!("accounts[{i}].to"),
                    format!(
                        "Відповідність рахунків, рядок {}: рахунок {to} має бути субрахунком (листом) плану рахунків",
                        i + 1
                    ),
                ));
            }
            if a.to.is_none() && a.skip != Some(true) {
                errors.push(FieldError::new(
                    format!("accounts[{i}].to"),
                    format!(
                        "Відповідність рахунків, рядок {}: вкажіть рахунок або «Не переносити»",
                        i + 1
                    ),
                ));
            }
            // The analytics as its type reads it (the input was checked by it).
            let sub = match a.sub.map(|m| {
                engine::usecase::read_object::<crate::request::SubcontoMapping>(
                    &Value::Object(m),
                    &format!("accounts[{i}].sub"),
                )
            }) {
                None => crate::request::SubcontoMapping::default(),
                Some(Ok(sub)) => sub,
                Some(Err(Error::Validation { messages })) => {
                    errors.extend(messages);
                    crate::request::SubcontoMapping::default()
                }
                Some(Err(other)) => {
                    errors.push(FieldError::new(format!("accounts[{i}].sub"), other.to_string()));
                    crate::request::SubcontoMapping::default()
                }
            };
            AccountMapping {
                // saturate: a mapping without a source gets a blank one
                from: a.from.unwrap_or_default(),
                to: a.to,
                skip: a.skip == Some(true),
                sub,
            }
        })
        .collect();
    Error::check(errors)?;
    let sheets = input
        .sheets
        // saturate: no sheet overrides means none
        .unwrap_or_default()
        .into_iter()
        .map(|s| SheetOverride {
            // saturate: a negative number of a file names none (beyond the files)
            file: usize::try_from(s.file).unwrap_or(usize::MAX),
            // saturate: a negative number of a sheet is the first
            sheet: usize::try_from(s.sheet).unwrap_or(0),
            kind: s.kind.map(|k| k.kind()),
            // saturate: if no columns are given, there are none
            columns: s.columns.unwrap_or_default(),
            levels: s.levels.map(levels),
            account: s.account,
        })
        .collect();
    let options = match input.options {
        Some(o) => Options {
            update: o.update.get(),
            create_missing: o.create_missing,
            replace_balances: o.replace_balances,
        },
        None => Options::default(),
    };
    Ok(Request {
        org: *input.org,
        date: input.date.map(Valid::into_inner),
        files,
        sheets,
        accounts,
        options,
        preview,
    })
}

/// The title of the operation: «Перенесення з BAS: N файлів, залишки на ДД.ММ.РРРР».
pub(crate) fn title(input: &MigrationInput) -> String {
    let n = input.files.len();
    let files = kernel::words::plural(n, ["файл", "файли", "файлів"]);
    match &input.date {
        Some(d) => format!(
            "Перенесення з BAS: {n} {files}, залишки на {}",
            kernel::format_date_ua(**d)
        ),
        None => format!("Перенесення з BAS: {n} {files}, довідники"),
    }
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(Analyze)
        .usecase(Preview)
        .usecase(Import)
        .usecase(MigrationBatchList)
        .usecase(TemplateGet);
}
