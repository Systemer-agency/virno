//! State Treasury accounts in м. Київ opened for the city as a whole, by budget classification code
//! and the dates they are in use. They are the default payee of a tax payment that the program
//! seeds into a tax card (`mod-cash` seeder `cash.tax_payees`, `mod-fop` seeder `fop.catalogs`) and
//! the account that a payment uses on its date (`mod-cash` `documents::bank_payment::tax_payee`).
//!
//! Source: ГУ ДПС у м. Києві, «Реквізити рахунків для сплати податків, зборів та платежів до
//! державного та місцевих бюджетів по місту Києву» (файл kyiv.tax.gov.ua/data/files/687700.xls,
//! збережено 31.05.2026), рядки «М.КИЇВ»: отримувач «ГУК у м.Києві/м.Київ/<код>», код отримувача
//! 37993783, банк «Казначейство України(ел. адм. подат.)», IBAN і примітка про строк дії. Прочитано
//! з копії Wayback Machine від 09.11.2026: сайт ДПС з мережі розробки відповідає 403 — звірити з
//! оригіналом і Електронним кабінетом (unverified). The accounts and their dates are data (the set
//! `engine.treasury_kyiv` of the reference data pack, like the core's classifiers): a new ДПС list
//! is a new version of the set, not a change of the program. Without the set the program seeds no
//! payee and checks no account by its date.
//!
//! The military levy accounts change with dates: «Діє до 01.07.2026 року, та з 01.01.2027 року» and
//! «Діє з 01.07.2026 по 31.12.2026 року» (the note of the file; the change of accounts follows
//! Закон від 10.06.2026 № 4908-IX on the State Budget 2026, but the law itself has not been read
//! (unverified)). So the payee of a payment is the account in use on the payment date
//! ([`on_date`]), not the one stored in the card.
//!
//! Only the accounts of the city as a whole are here: the military levy (11011000, 11011700,
//! 11011800; 11011001 is the account the Treasury opened for the levy that individuals pay on their
//! annual declaration, which the classification has no code for: the item «Військовий збір ФОП на
//! загальній системі» keeps 11011000 and is paid to it) and the VAT on goods produced in Ukraine
//! (14060100, the code of the budget revenue classification, наказ Мінфіну від 14.01.2011 № 11; the
//! former 14010100 was removed by наказ Мінфіну від 05.01.2016 № 2 (unverified; check on
//! zakon.rada.gov.ua), and the ДПС list has no account for it). The single tax (18050400,
//! 18050300), the PDFO (11010100, 11010500) and the profit tax (11021000) are credited to the
//! budgets of the districts of Kyiv: ten accounts, one per district («ГУК у
//! м.Києві/Печерс.р-н/18050400» …). The program does not know the payer's district, so it seeds
//! none of them, and the accountant enters the district's account in the tax card (a Treasury
//! account is a setting of the card, not a norm). The ЄСВ of an employer (symbol 201) is paid to an
//! account of the tax body, ГУ ДПС у м. Києві, which has one account for the whole city: the row
//! for the code of its card (71040000) names that payee and its ЄДРПОУ in the sixth column of the
//! data file.

use chrono::NaiveDate;

use crate::accounting::ports::TaxPayee;
use crate::error::Result;
use crate::platform::reference::{RefSet, ReferenceSetDef, RowType, SetRow, SetTarget};
use crate::posting::BoundedReads;

/// The data of a row of the set `engine.treasury_kyiv` (schema 1): the key is the IBAN, with the
/// first day of use (an account used in two periods is two rows).
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TreasuryRow {
    /// The budget revenue classification code that the account is opened for.
    pub budget_code: String,
    pub payee: String,
    /// The ЄДРПОУ of the payee: the Treasury body (ГУК у м.Києві, 37993783) for its accounts,
    /// the code of the tax body for an account of ЄСВ (ГУ ДПС у м. Києві, 44116011).
    pub payee_code: String,
    pub iban: String,
}

/// The set of the Treasury accounts in м. Київ (a database table).
pub const TREASURY_SET: ReferenceSetDef = ReferenceSetDef {
    code: "engine.treasury_kyiv",
    label: "Рахунки Казначейства (м. Київ)",
    schema: 1,
    target: SetTarget::Table,
    rows: RowType::of::<TreasuryRow>(),
    check: Some(check_accounts),
};

/// The rows of the set in a database.
pub const TREASURY: RefSet<TreasuryRow> = RefSet::new("engine.treasury_kyiv");

/// A Treasury account in м. Київ for a budget classification code, in use from `from` to `until`
/// inclusive (`None` means no bound).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreasuryAccount {
    pub budget_code: String,
    pub payee: String,
    /// The ЄДРПОУ of the payee ([`TreasuryRow::payee_code`]).
    pub payee_code: String,
    pub iban: String,
    from: Option<NaiveDate>,
    until: Option<NaiveDate>,
}

impl TreasuryAccount {
    /// Creates an account (module tests build their own lists).
    pub fn new(
        budget_code: &str,
        payee: &str,
        payee_code: &str,
        iban: &str,
        from: Option<NaiveDate>,
        until: Option<NaiveDate>,
    ) -> Self {
        TreasuryAccount {
            budget_code: budget_code.to_string(),
            payee: payee.to_string(),
            payee_code: payee_code.to_string(),
            iban: iban.to_string(),
            from,
            until,
        }
    }

    /// Whether the account is in use on `date`.
    pub fn in_use_on(&self, date: NaiveDate) -> bool {
        self.from.is_none_or(|f| date >= f) && self.until.is_none_or(|u| date <= u)
    }

    /// The account as the payee of a payment.
    pub fn payee(&self) -> TaxPayee {
        TaxPayee {
            name: self.payee.clone(),
            code: self.payee_code.clone(),
            iban: self.iban.clone(),
        }
    }
}

/// All the accounts of the set in the database (none if the set is not loaded).
pub fn accounts<C: BoundedReads + ?Sized>(reads: &C) -> Result<Vec<TreasuryAccount>> {
    Ok(TREASURY
        .rows(reads)?
        .into_iter()
        .map(|r| TreasuryAccount {
            budget_code: r.data.budget_code,
            payee: r.data.payee,
            payee_code: r.data.payee_code,
            iban: r.data.iban,
            from: r.valid_from,
            until: r.valid_to,
        })
        .collect())
}

/// Whether the account set is loaded into the database.
pub fn loaded<C: BoundedReads + ?Sized>(reads: &C) -> Result<bool> {
    TREASURY.applied(reads)
}

/// The city's account for `budget_code` in use on `date` among `accounts` (`None` if the code has
/// no account for the city as a whole).
pub fn account_on(
    accounts: &[TreasuryAccount],
    budget_code: &str,
    date: NaiveDate,
) -> Option<TreasuryAccount> {
    accounts
        .iter()
        .find(|a| a.budget_code == budget_code && a.in_use_on(date))
        .cloned()
}

/// When `iban` is one of `accounts`, the account in use on `date` for the budget classification
/// code that `iban` is opened for: a tax card keeps one of these accounts, and a payment uses the
/// one of its date. `None` if it is not an account of the set (the details entered by the
/// accountant are used as they are).
pub fn on_date(
    accounts: &[TreasuryAccount],
    iban: &str,
    date: NaiveDate,
) -> Option<TreasuryAccount> {
    let iban = iban.trim();
    let code = &accounts.iter().find(|a| a.iban == iban)?.budget_code;
    account_on(accounts, code, date)
}

/// All `accounts` opened for the same code as `iban` (`iban` itself included): a statement line
/// paid to any of them is a payment of that tax. Empty if `iban` is not an account of the set.
pub fn same_code(accounts: &[TreasuryAccount], iban: &str) -> Vec<String> {
    let iban = iban.trim();
    let Some(code) = accounts
        .iter()
        .find(|a| a.iban == iban)
        .map(|a| a.budget_code.as_str())
    else {
        return Vec::new();
    };
    let mut out: Vec<String> = accounts
        .iter()
        .filter(|a| a.budget_code == code)
        .map(|a| a.iban.clone())
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// МФО of the Treasury: the payment service provider of every budget account (Порядок,
/// затверджений наказом МФУ від 22.06.2012 № 758).
const TREASURY_MFO: &str = "899998";

/// The checks of the set as a whole: a row's key is its IBAN, every IBAN is a valid Treasury
/// account (МФО 899998), and a code has at most one account on any day.
fn check_accounts(rows: &[SetRow]) -> Vec<String> {
    let mut faults = Vec::new();
    for r in rows {
        let iban = r.text("iban");
        if iban != r.key {
            faults.push(format!("ключ рядка «{}» не є його IBAN «{iban}»", r.key));
        }
        if !crate::accounting::catalogs::iban_is_valid(iban)
            || iban.get(4..10) != Some(TREASURY_MFO)
        {
            faults.push(format!(
                "«{iban}» не є рахунком Казначейства (МФО {TREASURY_MFO})"
            ));
        }
    }
    for (i, a) in rows.iter().enumerate() {
        for b in rows.iter().skip(i + 1) {
            if a.text("budgetCode") != b.text("budgetCode") {
                continue;
            }
            // saturate: a missing first day means the start of the calendar, a missing last day its
            // end
            let start = a.valid_from.max(b.valid_from).unwrap_or(NaiveDate::MIN);
            let a_to = a.valid_to.unwrap_or(NaiveDate::MAX); // saturate: in force on
            let b_to = b.valid_to.unwrap_or(NaiveDate::MAX); // saturate: in force on
            let end = a_to.min(b_to);
            if start <= end {
                faults.push(format!(
                    "код {}: два рахунки діють одночасно ({} і {})",
                    a.text("budgetCode"),
                    a.key,
                    b.key
                ));
            }
        }
    }
    faults
}

/// The first level of a code by КАТОТТГ of м. Київ (a city with a special status, «80»; the
/// Кодифікатор, наказ Мінрегіону від 26.11.2020 № 290, [`kernel::Katottg::oblast`]).
const KYIV_OBLAST: &str = "80";

/// Whether a КАТОТТГ code belongs to м. Київ (the city or one of its districts).
pub fn in_kyiv(katottg: &kernel::Katottg) -> bool {
    katottg.oblast() == KYIV_OBLAST
}

/// Whether a tax payee is a body in м. Київ named by the accounts of the set (either the Treasury
/// body ГУК у м.Києві, whose code is the payee code of every Treasury account in the city, both
/// city-wide and district ones, or the tax body of an account of the set, ГУ ДПС у м. Києві, the
/// ЄСВ), or `iban` is an account of the set. Without the set (`accounts` empty) no payee is
/// recognized as one of Київ. An organization outside м. Київ pays its taxes to the accounts opened
/// for its own community's budget (Бюджетний кодекс, ст. 64; the accounts follow the payer's tax
/// address, unverified), so such a payee in a tax card is a setting left over from seeding a new
/// database.
pub fn is_kyiv_payee(accounts: &[TreasuryAccount], payee_code: &str, iban: &str) -> bool {
    let code = payee_code.trim();
    let iban = kernel::requisites::normalize_iban(iban);
    accounts
        .iter()
        .any(|a| (!code.is_empty() && a.payee_code == code) || (!iban.is_empty() && a.iban == iban))
}

/// The КАТОТТГ code of the organization `org` (its card field «Код за КАТОТТГ», else the code from
/// the parts of its address) when it is outside м. Київ; `None` if it is in Київ or no code is
/// known (the program does not guess the community). Only these two fields are read: a damaged one
/// gives an error that names it, and no other field of the card is judged here.
pub fn community_outside_kyiv(
    org: &crate::catalog::CatalogItem,
) -> crate::error::Result<Option<kernel::Katottg>> {
    use crate::typed::TypedRow;
    let f = crate::accounting::catalogs::OrganizationData::F;
    let code = match org.data.read(f.katottg)? {
        Some(code) => Some(code),
        None => org.data.read(f.address)?.and_then(|a| a.katottg()),
    };
    let Some(code) = code else {
        return Ok(None);
    };
    Ok((!in_kyiv(&code)).then_some(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn acc(
        code: &str,
        iban: &str,
        from: Option<NaiveDate>,
        until: Option<NaiveDate>,
    ) -> TreasuryAccount {
        TreasuryAccount {
            budget_code: code.into(),
            payee: format!("ГУК у м.Києві/м.Київ/{code}"),
            payee_code: "37993783".into(),
            iban: iban.into(),
            from,
            until,
        }
    }

    const REGULAR: &str = "UA328999980313020198000026001";
    const TEMPORARY: &str = "UA868999980313131029000026001";

    /// The military levy accounts from the note of the list: «Діє до 01.07.2026 року, та з
    /// 01.01.2027 року» / «Діє з 01.07.2026 по 31.12.2026 року».
    fn levy() -> Vec<TreasuryAccount> {
        vec![
            acc("11011700", REGULAR, None, Some(d(2026, 6, 30))),
            acc(
                "11011700",
                TEMPORARY,
                Some(d(2026, 7, 1)),
                Some(d(2026, 12, 31)),
            ),
            acc("11011700", REGULAR, Some(d(2027, 1, 1)), None),
        ]
    }

    #[test]
    fn the_military_levy_follows_the_date() {
        let all = levy();
        let on = |day| account_on(&all, "11011700", day).unwrap().iban;
        assert_eq!(on(d(2026, 6, 30)), REGULAR);
        assert_eq!(on(d(2026, 7, 1)), TEMPORARY);
        assert_eq!(on(d(2026, 12, 31)), TEMPORARY);
        assert_eq!(on(d(2027, 1, 1)), REGULAR);
        // The card keeps either of them, and the payment takes the one of its date.
        assert_eq!(
            on_date(&all, REGULAR, d(2026, 11, 20)).unwrap().iban,
            TEMPORARY
        );
        assert_eq!(
            on_date(&all, TEMPORARY, d(2027, 1, 20)).unwrap().iban,
            REGULAR
        );
        assert_eq!(same_code(&all, TEMPORARY), vec![REGULAR, TEMPORARY]);
        assert!(account_on(&all, "18050400", d(2026, 11, 20)).is_none());
        assert!(on_date(&all, "UA078999980333111011000026001", d(2026, 11, 20)).is_none());
    }

    fn row(iban: &str, code: &str, from: Option<&str>, to: Option<&str>) -> SetRow {
        SetRow {
            valid_from: from.map(|x| x.parse().unwrap()),
            valid_to: to.map(|x| x.parse().unwrap()),
            ..SetRow::of(
                iban,
                "",
                &TreasuryRow {
                    budget_code: code.into(),
                    payee: "x".into(),
                    payee_code: "37993783".into(),
                    iban: iban.into(),
                },
            )
            .unwrap()
        }
    }

    #[test]
    fn the_set_has_one_valid_account_of_a_code_on_a_day() {
        let good = [
            row(REGULAR, "11011700", None, Some("2026-06-30")),
            row(REGULAR, "11011700", Some("2027-01-01"), None),
            row(
                TEMPORARY,
                "11011700",
                Some("2026-07-01"),
                Some("2026-12-31"),
            ),
        ];
        assert_eq!(check_accounts(&good), Vec::<String>::new());
        let overlap = [
            row(REGULAR, "11011700", None, None),
            row(
                TEMPORARY,
                "11011700",
                Some("2026-07-01"),
                Some("2026-12-31"),
            ),
        ];
        assert!(check_accounts(&overlap)[0].contains("одночасно"));
        let not_treasury = [row("UA213223130000026007233566001", "11011700", None, None)];
        assert!(check_accounts(&not_treasury)[0].contains("Казначейства"));
    }

    #[test]
    fn a_payee_of_kyiv_is_known_by_its_code_or_its_account() {
        // The Treasury body of the city (the accounts of the districts too) and the ЄСВ of ГУ ДПС.
        let mut all = levy();
        all.push(TreasuryAccount {
            payee_code: "44116011".into(),
            ..acc("71040000", "UA888999980000355669201022615", None, None)
        });
        assert!(is_kyiv_payee(&all, "37993783", ""));
        assert!(is_kyiv_payee(&all, "44116011", ""));
        // An account of the set counts, whatever code was typed.
        assert!(is_kyiv_payee(&all, "", TEMPORARY));
        // A payee of another community is not recognized.
        assert!(!is_kyiv_payee(
            &all,
            "49990010",
            "UA378999980000000000000000101"
        ));
        assert!(!is_kyiv_payee(&all, "", ""));
        // Without the set, no payee is one of Київ.
        assert!(!is_kyiv_payee(&[], "37993783", REGULAR));
        let kyiv = kernel::Katottg::parse("UA80000000000719633").unwrap();
        let lviv = kernel::Katottg::parse("UA46060250010015970").unwrap();
        assert!(in_kyiv(&kyiv));
        assert!(!in_kyiv(&lviv));
    }
}
