//! The table kinds and their fields, as the code reads them. The data is in `dict/columns.yaml`:
//! the headers of BAS / 1С for each field. A sheet field is a constant of its kind, never a string
//! at the place that reads it. The names of the constants are compared with the fields of
//! `columns.yaml` when the application is assembled ([`crate::check`]): a field that the dictionary
//! has but the code does not read, or the other way round, is a startup error, not a column that is
//! silently dropped.

use std::fmt;

/// A kind of table of a file (`sheets[].kind`): the code is that of `sheets[].kind` and the key
/// of `columns.yaml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, engine::CodeEnum)]
pub enum SheetKind {
    #[value(code = "counterparties")]
    Counterparties,
    #[value(code = "contracts")]
    Contracts,
    #[value(code = "items")]
    Items,
    #[value(code = "warehouses")]
    Warehouses,
    #[value(code = "persons")]
    Persons,
    #[value(code = "employees")]
    Employees,
    #[value(code = "fixed_assets")]
    FixedAssets,
    #[value(code = "bank_accounts")]
    BankAccounts,
    /// The flat table of balances (`columns.yaml`).
    #[value(code = "balances")]
    Balances,
    /// A flat table of income and expense account turnovers (classes 7–9) from 1 January to the
    /// balance date: the rows of «Обороти до початку обліку».
    #[value(code = "turnovers")]
    Turnovers,
    /// The cash flows by the items of the cash flow from 1 January to the date of the balances:
    /// the rows of the tab «Рух коштів» of «Обороти до початку обліку».
    #[value(code = "cash_flows")]
    CashFlows,
    /// The changes in equity by line and column of form № 4, from 1 January to the balance date:
    /// the rows of the «Власний капітал» tab of the same document.
    #[value(code = "equity")]
    Equity,
    /// «Оборотно-сальдова відомість по рахунку» of 1С (`sheet::osv`, no columns of its own).
    #[value(code = "trial_balance")]
    TrialBalance,
    /// The accountant chose not to read the sheet.
    #[value(code = "skip")]
    Skip,
}

impl SheetKind {
    /// The fields the code reads from a table of this kind; `None` if `columns.yaml` has no columns
    /// for the kind (an ОСВ, a skipped sheet).
    pub fn fields(self) -> Option<&'static [SheetField]> {
        match self {
            SheetKind::Counterparties => Some(counterparties::ALL),
            SheetKind::Contracts => Some(contracts::ALL),
            SheetKind::Items => Some(items::ALL),
            SheetKind::Warehouses => Some(warehouses::ALL),
            SheetKind::Persons => Some(persons::ALL),
            SheetKind::Employees => Some(employees::ALL),
            SheetKind::FixedAssets => Some(fixed_assets::ALL),
            SheetKind::BankAccounts => Some(bank_accounts::ALL),
            SheetKind::Balances => Some(balances::ALL),
            SheetKind::Turnovers => Some(turnovers::ALL),
            SheetKind::CashFlows => Some(cash_flows::ALL),
            SheetKind::Equity => Some(equity::ALL),
            SheetKind::TrialBalance | SheetKind::Skip => None,
        }
    }

    /// Whether the sheet holds balances (`balances`, `trial_balance`).
    pub fn is_balances(self) -> bool {
        match self {
            SheetKind::Balances | SheetKind::TrialBalance => true,
            SheetKind::Counterparties
            | SheetKind::Contracts
            | SheetKind::Items
            | SheetKind::Warehouses
            | SheetKind::Persons
            | SheetKind::Employees
            | SheetKind::FixedAssets
            | SheetKind::BankAccounts
            | SheetKind::Turnovers
            | SheetKind::CashFlows
            | SheetKind::Equity
            | SheetKind::Skip => false,
        }
    }
}

impl fmt::Display for SheetKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// A field of a table of a file: the key of a column in `columns.yaml` (`DataRow::text`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct SheetField(&'static str);

impl SheetField {
    const fn new(name: &'static str) -> Self {
        SheetField(name)
    }

    /// The key of the field in `columns.yaml` and in `sheets[].columns`.
    pub const fn name(self) -> &'static str {
        self.0
    }
}

impl fmt::Display for SheetField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// The fields of one kind: a constant per field and `ALL` in the order of `columns.yaml`.
macro_rules! sheet_fields {
    ($(#[$m:meta])* $module:ident { $($(#[$fm:meta])* $c:ident = $f:literal),* $(,)? }) => {
        $(#[$m])*
        pub mod $module {
            use super::SheetField;
            $($(#[$fm])* pub const $c: SheetField = SheetField::new($f);)*
            /// Every field of the kind.
            pub const ALL: &[SheetField] = &[$($c),*];
        }
    };
}

sheet_fields!(
    /// «Контрагенти».
    counterparties {
        NAME = "name",
        FULL_NAME = "fullName",
        /// ЄДРПОУ or РНОКПП.
        CODE = "code",
        IPN = "ipn",
        VAT_PAYER = "vatPayer",
        LEGAL_KIND = "legalKind",
        NONRESIDENT = "nonresident",
        IBAN = "iban",
        ADDRESS = "address",
        PHONE = "phone",
        EMAIL = "email",
    }
);

sheet_fields!(
    /// «Договори».
    contracts {
        NAME = "name",
        OWNER = "owner",
        OWNER_CODE = "ownerCode",
        ORGANIZATION = "organization",
        KIND = "kind",
        CURRENCY = "currency",
        NUMBER = "number",
        DATE = "date",
        PAYMENT_DAYS = "paymentDays",
    }
);

sheet_fields!(
    /// «Номенклатура».
    items {
        NAME = "name",
        /// Not transferred (the help says so): the card has no field for the BAS list to fill.
        FULL_NAME = "fullName",
        SKU = "sku",
        /// Not transferred: the code of the BAS element.
        CODE = "code",
        UNIT = "unit",
        KIND = "kind",
        SERVICE = "service",
        VAT_RATE = "vatRate",
        UKTZED = "uktzed",
        DKPP = "dkpp",
        PRICE = "price",
    }
);

sheet_fields!(
    /// «Склади».
    warehouses {
        NAME = "name",
        KIND = "kind",
        ADDRESS = "address",
        RESPONSIBLE = "responsible",
    }
);

sheet_fields!(
    /// «Фізичні особи». The person in a row of «Працівники» is read by the same names.
    persons {
        NAME = "name",
        LAST_NAME = "lastName",
        FIRST_NAME = "firstName",
        MIDDLE_NAME = "middleName",
        RNOKPP = "rnokpp",
        BIRTH_DATE = "birthDate",
        SEX = "sex",
        CITIZENSHIP = "citizenship",
        ADDRESS = "address",
        PHONE = "phone",
    }
);

sheet_fields!(
    /// «Працівники».
    employees {
        /// The personnel number.
        CODE = "code",
        NAME = "name",
        LAST_NAME = "lastName",
        FIRST_NAME = "firstName",
        MIDDLE_NAME = "middleName",
        RNOKPP = "rnokpp",
        BIRTH_DATE = "birthDate",
        SEX = "sex",
        HIRE_DATE = "hireDate",
        DISMISSAL_DATE = "dismissalDate",
        DIVISION = "division",
        POSITION = "position",
        SALARY = "salary",
        WORK_RATE = "workRate",
        EMPLOYMENT_TYPE = "employmentType",
        EXPENSE_ACCOUNT = "expenseAccount",
    }
);

sheet_fields!(
    /// «Основні засоби».
    fixed_assets {
        NAME = "name",
        INVENTORY_NUMBER = "inventoryNumber",
        ACCOUNT = "account",
        /// Not transferred: the card picks the depreciation account based on its own account.
        DEPRECIATION_ACCOUNT = "depreciationAccount",
        EXPENSE_ACCOUNT = "expenseAccount",
        COMMISSIONED_ON = "commissionedOn",
        USEFUL_LIFE = "usefulLife",
        USEFUL_LIFE_YEARS = "usefulLifeYears",
        METHOD = "method",
        RESIDUAL_VALUE = "residualValue",
        TAX_GROUP = "taxGroup",
        TAX_USEFUL_LIFE = "taxUsefulLife",
        TAX_COST = "taxCost",
        TAX_ACCUMULATED = "taxAccumulated",
        COST = "cost",
        ACCUMULATED = "accumulated",
        PRIOR_WRITEDOWNS = "priorWritedowns",
        PRIOR_IMPAIRMENT = "priorImpairment",
        SERIAL_NUMBER = "serialNumber",
        DIVISION = "division",
    }
);

sheet_fields!(
    /// «Банківські рахунки» of the organization.
    bank_accounts {
        IBAN = "iban",
        NAME = "name",
        BANK = "bank",
        MFO = "mfo",
        CURRENCY = "currency",
        KIND = "kind",
    }
);

sheet_fields!(
    /// The flat table of balances.
    balances {
        ACCOUNT = "account",
        ACCOUNT_NAME = "accountName",
        SUB1 = "sub1",
        SUB2 = "sub2",
        SUB3 = "sub3",
        SUB_KIND1 = "subKind1",
        SUB_KIND2 = "subKind2",
        SUB_KIND3 = "subKind3",
        DR = "dr",
        CR = "cr",
        QTY = "qty",
        CURRENCY = "currency",
        CUR_AMOUNT = "curAmount",
    }
);

sheet_fields!(
    /// A flat table of the turnovers of classes 7–9 from 1 January. The account and its subconto
    /// have the same names as in [`balances`], so one reader handles both; `dr` / `cr` are the
    /// turnovers of the period, not the balance.
    turnovers {
        ACCOUNT = "account",
        ACCOUNT_NAME = "accountName",
        SUB1 = "sub1",
        SUB2 = "sub2",
        SUB3 = "sub3",
        SUB_KIND1 = "subKind1",
        SUB_KIND2 = "subKind2",
        SUB_KIND3 = "subKind3",
        DR = "dr",
        CR = "cr",
    }
);

sheet_fields!(
    /// The cash flows by the items of the cash flow from 1 January: the item, the
    /// cash received and paid.
    cash_flows {
        ITEM = "item",
        INFLOW = "inflow",
        OUTFLOW = "outflow",
    }
);

sheet_fields!(
    /// The changes of equity from 1 January: the line and the column of form № 4, the
    /// change (an increase positive).
    equity {
        LINE = "line",
        COLUMN = "column",
        AMOUNT = "amount",
    }
);
