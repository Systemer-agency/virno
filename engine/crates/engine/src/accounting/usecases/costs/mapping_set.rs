//! `costs.mapping.set {org, validFrom, expenseItem?, division?, expense?: {account, analytics?}}`
//! sets, from a date, the row of «Відповідність витрат класу 8» for an expense item, a division or
//! both: the cost address (the function account and the values of the types of analytics R on it).
//! Without an address the row ends from the date. The months before the date keep the rows they
//! were closed with; a date in a closed period is rejected (1002).

use crate::access::ProcAction;
use crate::accounting::costs::{MAPPING_PROCESSOR, MappingChange, MappingRow, set_mapping};
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::{Access, Code, Command};

crate::input! {
    #[derive(Debug)]
    pub struct MappingSetInput {
        org: ["required", "uuid"],
        validFrom: ["required", "date"],
        expenseItem: "uuid",
        division: "uuid",
        expense: {"nested_object": {
            account: ["required", "account"],
            analytics: "analytics",
        }},
    }
}

crate::receipt! {
    /// What `costs.mapping.set` wrote: the row of the key from the date.
    pub struct MappingWritten {
        pub expense_item: Option<kernel::Id>,
        pub division: Option<kernel::Id>,
        /// The function account of the address; if none, the row ends from `valid_from`.
        pub account: Option<Code>,
        /// The R values of the address.
        pub analytics: Vec<AddressValue>,
        pub valid_from: chrono::NaiveDate,
    }
}

crate::receipt! {
    /// A value in the address of a row: the code of the type of analytics and its value.
    pub struct AddressValue {
        pub kind: Code,
        pub value: kernel::Id,
    }
}

pub struct MappingSet;

impl Command for MappingSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const NAME: &'static str = "costs.mapping.set";
    const ACCESS: Access = Access::processor(MAPPING_PROCESSOR, ProcAction::Run);
    const DESCRIPTION: &'static str = "Рядок відповідності витрат класу 8 з дати";
    const DETAILS: &'static str = "Ключ рядка — стаття витрат (або її група) і підрозділ; хоча б одне з двох обов'язкове. Значення — адреса витрат: рахунок без субрахунків під 23 або 91–94 (Інструкція № 291, клас 8) і аналітика, яку організація веде на ньому на дату (закриття ставить її на сторону рахунку витрат). Запис того самого ключа й дати замінює попередній, запис з пізнішої дати — зміна з дати; запис без адреси завершує рядок з його дати. Місяці до дати лишаються закритими зі своїми рядками; дата в закритому періоді — 1002.";
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
    ];
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("validFrom", "Діє з"),
        ("expenseItem", "Стаття витрат"),
        ("division", "Підрозділ (центр витрат)"),
        ("expense", "Адреса витрат"),
    ];
    type Input = MappingSetInput;
    type Output = MappingWritten;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<MappingRow>()
    }

    /// The row written, as `costs.mapping.list` returns it.
    fn respond(
        &self,
        done: &MappingWritten,
        _ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        // The account the write checked against the chart, read back as stored.
        let analytics = crate::analytics::Analytics::of(
            done.analytics
                .iter()
                .map(|v| (v.kind.as_str(), Some(v.value))),
        )?;
        let expense = done.account.as_ref().map(|a| {
            crate::analytics::CostAddress::new(crate::typed::Account::stored(a.as_str()), analytics)
        });
        Ok(serde_json::to_value(MappingRow {
            expense_item: done.expense_item,
            division: done.division,
            expense,
            valid_from: done.valid_from,
        })?)
    }

    fn execute(&self, input: MappingSetInput, ctx: &mut WriteCtx<'_>) -> Result<MappingWritten> {
        let row = set_mapping(
            ctx,
            &MappingChange {
                org: *input.org,
                valid_from: *input.valid_from,
                expense_item: input.expense_item.map(|i| *i),
                division: input.division.map(|d| *d),
                account: input.expense.as_ref().map(|e| e.account.to_string()),
                analytics: match input.expense.and_then(|e| e.analytics) {
                    Some(a) => a,
                    None => crate::analytics::Analytics::new(),
                },
            },
        )?;
        let (account, analytics) = match row.expense {
            Some(e) => (
                Some(Code::new(e.account.code())?),
                e.analytics
                    .iter()
                    .map(|(kind, value)| {
                        Ok(AddressValue {
                            kind: Code::new(kind.as_str())?,
                            value: *value,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?,
            ),
            None => (None, Vec::new()),
        };
        Ok(MappingWritten {
            expense_item: row.expense_item,
            division: row.division,
            account,
            analytics,
            valid_from: row.valid_from,
        })
    }
}
