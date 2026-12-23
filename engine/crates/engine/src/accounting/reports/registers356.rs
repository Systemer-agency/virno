//! Registers of the journal-order form: «Методичні рекомендації по застосуванню регістрів
//! бухгалтерського обліку», наказ Мінфіну від 29.12.2000 № 356 (п. 16 — перелік журналів і
//! відомостей; п. 18–45 — їх будова). Every form is a [`JournalSpec`] built by the common builder.
//!
//! The account lists follow the edition of 06.11.2023 (наказ Мінфіну № 617), checked against
//! zakon.rada.gov.ua/laws/show/v0356201-00: п. 16, 27 (Журнал 3 — 18 крім субрахунку 184), п. 31
//! (Журнал 4 — 10–13, 16, 19; розділ II — 14, 15, 35, субрахунок 184), п. 29.5 (Відомість 3.4 —
//! 182, 34, 51, 62), п. 39–40 (Журнал 5 / 5А, розділ III — з 21 і 27). The structure of Журнал 5
//! follows its form in the edition of наказ № 408 від 21.07.2021 (f79097n223). Accounts missing
//! from the organization's chart are skipped.

use super::journal::{AccLevel, BalanceMode, Inflow, JournalSpec, RowAxis, SideCols, SubcontoPos};
use crate::acc;
use crate::accounting::assets::FIXED_ASSET;
use crate::registers::Periodicity;

/// A form of the наказ № 356.
pub struct Form356 {
    pub code: &'static str,
    /// Title of the register («Журнал 3, розділ I»).
    pub title: &'static str,
    /// Label in the list of the forms (the title with the accounts).
    pub label: &'static str,
    /// Basis (points of the наказ № 356).
    pub norm: &'static str,
    /// Whether the rows are dates (Ж1, відомості 1.x): the parameter `rows` (`day` / `month`)
    /// applies.
    pub dated: bool,
    spec: fn() -> JournalSpec,
}

impl Form356 {
    /// The specification of the form with the rows by days or by months (dated forms only).
    pub fn spec(&self, by_month: bool) -> JournalSpec {
        let mut spec = (self.spec)().norm(format!("Наказ Мінфіну № 356, {}", self.norm));
        if self.dated && by_month {
            for axis in &mut spec.rows {
                if let RowAxis::Period(p) = axis {
                    *p = Periodicity::Month;
                }
            }
        }
        spec
    }

    /// The form's own accounts (for the subtitle: «за кредитом рахунків 16, 34, 36…»).
    pub fn accounts(&self) -> Vec<String> {
        (self.spec)().own
    }
}

const SYN: AccLevel = AccLevel::Synthetic;
const SUB: AccLevel = AccLevel::Subaccount;

fn own_axis(level: AccLevel) -> RowAxis {
    RowAxis::OwnAccount { level }
}

fn corr_axis() -> RowAxis {
    RowAxis::CorrAccount { level: SYN }
}

fn kind(k: &str) -> RowAxis {
    RowAxis::SubcontoKind(k.to_string())
}

/// Journal matrix: the rows are the debited accounts, the columns are the credited accounts of the
/// journal.
fn matrix(title: &str, own: &[&str]) -> JournalSpec {
    JournalSpec::new(title, own)
        .rows(vec![corr_axis()])
        .credit(SideCols::ByOwn)
}

/// Відомість аналітичного обліку: rows by the analytics, debit and credit by corresponding
/// accounts, balances at the beginning and at the end.
fn statement(title: &str, own: &[&str], rows: Vec<RowAxis>) -> JournalSpec {
    JournalSpec::new(title, own)
        .rows(rows)
        .debit(SideCols::ByCorr)
        .credit(SideCols::ByCorr)
        .balance(BalanceMode::Columns)
}

/// Відомість 1.x: debit of a cash account by days, total of the credit, balances (п. 19, 22).
fn cash_statement(title: &str, own: &str) -> JournalSpec {
    JournalSpec::new(title, &[own])
        .rows(vec![RowAxis::Period(Periodicity::Day)])
        .debit(SideCols::ByCorr)
        .credit(SideCols::Total)
        .balance(BalanceMode::Rows)
}

/// Accounts of the class 8 (costs by elements) for the Журнал 5А, розділ III Б. (85 «Інші затрати»
/// excluded from the chart of accounts by the order of Мінфін № 148 of 26.05.2022.)
const CLASS_8: &[&str] = &[
    acc::MATERIAL_COSTS.code(),
    acc::LABOR_COSTS.code(),
    acc::SOCIAL_CONTRIBUTIONS.code(),
    acc::AMORTIZATION.code(),
    acc::OTHER_OPERATING_COSTS.code(),
];

/// All the forms in the order of the наказ.
pub const FORMS_356: &[Form356] = &[
    Form356 {
        code: "ZH1",
        title: "Журнал 1",
        label: "Журнал 1 (з кредиту рахунків 30, 31, 33)",
        norm: "п. 19–20",
        dated: true,
        spec: || {
            JournalSpec::new("Журнал 1", &["30", "31", "33"])
                .rows(vec![own_axis(SYN), RowAxis::Period(Periodicity::Day)])
                .credit(SideCols::ByCorr)
        },
    },
    Form356 {
        code: "V1_1",
        title: "Відомість 1.1",
        label: "Відомість 1.1 (в дебет рахунку 30 «Готівка»)",
        norm: "п. 19, 22",
        dated: true,
        spec: || cash_statement("Відомість 1.1", "30"),
    },
    Form356 {
        code: "V1_2",
        title: "Відомість 1.2",
        label: "Відомість 1.2 (в дебет рахунку 31 «Рахунки в банках»)",
        norm: "п. 19, 22",
        dated: true,
        spec: || cash_statement("Відомість 1.2", "31"),
    },
    Form356 {
        code: "V1_3",
        title: "Відомість 1.3",
        label: "Відомість 1.3 (в дебет рахунку 33 «Інші кошти»)",
        norm: "п. 19, 22",
        dated: true,
        spec: || cash_statement("Відомість 1.3", "33"),
    },
    Form356 {
        code: "ZH2",
        title: "Журнал 2",
        label: "Журнал 2 (з кредиту рахунків 50, 60)",
        norm: "п. 23–24",
        dated: false,
        spec: || matrix("Журнал 2", &["50", "60"]),
    },
    Form356 {
        code: "ZH2_3",
        title: "Журнал 2, розділ III",
        label: "Журнал 2, розділ III (аналітичні дані до рахунків 50, 60)",
        norm: "п. 25",
        dated: false,
        spec: || {
            JournalSpec::new("Журнал 2, розділ III", &["50", "60"])
                .rows(vec![own_axis(SUB), RowAxis::Subconto(SubcontoPos::First)])
                .debit(SideCols::Total)
                .credit(SideCols::Total)
                .balance(BalanceMode::Columns)
        },
    },
    Form356 {
        code: "ZH3_1",
        title: "Журнал 3, розділ I",
        label: "Журнал 3, розділ I (з кредиту рахунків 18 (крім 184), 34, 36, 37, 38, 51, 62, 63, 68)",
        norm: "п. 27",
        dated: false,
        spec: || {
            matrix(
                "Журнал 3, розділ I",
                // 18 without the subaccount 184 (п. 27): 184 is in Журнал 4, розділ II
                &[
                    "181", "182", "183", "34", "36", "37", "38", "51", "62", "63", "68",
                ],
            )
        },
    },
    Form356 {
        code: "ZH3_2",
        title: "Журнал 3, розділ II",
        label: "Журнал 3, розділ II (з кредиту рахунків 17, 52, 53, 54, 55, 61, 64, 67, 69)",
        norm: "п. 27, 30",
        dated: false,
        spec: || {
            matrix(
                "Журнал 3, розділ II",
                &["17", "52", "53", "54", "55", "61", "64", "67", "69"],
            )
        },
    },
    Form356 {
        code: "V3_1",
        title: "Відомість 3.1",
        label: "Відомість 3.1 (розрахунки з покупцями, рахунок 36)",
        norm: "п. 29.1",
        dated: false,
        spec: || statement("Відомість 3.1", &["36"], vec![kind("counterparty")]),
    },
    Form356 {
        code: "V3_2",
        title: "Відомість 3.2",
        label: "Відомість 3.2 (розрахунки з різними дебіторами, рахунок 37)",
        norm: "п. 29.2",
        dated: false,
        spec: || {
            statement(
                "Відомість 3.2",
                &["37"],
                vec![own_axis(SUB), RowAxis::Subconto(SubcontoPos::First)],
            )
        },
    },
    Form356 {
        code: "V3_3",
        title: "Відомість 3.3",
        label: "Відомість 3.3 (розрахунки з постачальниками, рахунок 63)",
        norm: "п. 29.3–29.4",
        dated: false,
        spec: || statement("Відомість 3.3", &["63"], vec![kind("counterparty")]),
    },
    Form356 {
        code: "V3_4",
        title: "Відомість 3.4",
        label: "Відомість 3.4 (векселі одержані й видані, рахунки 182, 34, 51, 62)",
        norm: "п. 29.5",
        dated: false,
        spec: || {
            statement(
                "Відомість 3.4",
                &["182", "34", "51", "62"],
                vec![own_axis(SYN), RowAxis::Subconto(SubcontoPos::First)],
            )
        },
    },
    Form356 {
        code: "V3_5",
        title: "Відомість 3.5",
        label: "Відомість 3.5 (розрахунки за іншими операціями, рахунок 68)",
        norm: "п. 29.6",
        dated: false,
        spec: || {
            statement(
                "Відомість 3.5",
                &["68"],
                vec![own_axis(SUB), RowAxis::Subconto(SubcontoPos::First)],
            )
        },
    },
    Form356 {
        code: "V3_6",
        title: "Відомість 3.6",
        label: "Відомість 3.6 (розрахунки з бюджетом, рахунок 64)",
        norm: "п. 30.1",
        dated: false,
        spec: || {
            statement(
                "Відомість 3.6",
                &["64"],
                vec![own_axis(SUB), RowAxis::Subconto(SubcontoPos::First)],
            )
        },
    },
    Form356 {
        code: "ZH4_1",
        title: "Журнал 4, розділ I",
        label: "Журнал 4, розділ I (з кредиту рахунків 10, 11, 12, 13, 16, 19)",
        norm: "п. 31, 33",
        dated: false,
        spec: || matrix("Журнал 4, розділ I", &["10", "11", "12", "13", "16", "19"]),
    },
    Form356 {
        code: "ZH4_2",
        title: "Журнал 4, розділ II",
        label: "Журнал 4, розділ II (з кредиту рахунків 14, 15, 35 і субрахунку 184)",
        norm: "п. 31, 35",
        dated: false,
        spec: || matrix("Журнал 4, розділ II", &["14", "15", "35", "184"]),
    },
    Form356 {
        code: "V4_1",
        title: "Відомість 4.1",
        label: "Відомість 4.1 (капітальні інвестиції, рахунок 15)",
        norm: "п. 35.1",
        dated: false,
        spec: || {
            JournalSpec::new("Відомість 4.1", &["15"])
                .rows(vec![own_axis(SUB), kind(FIXED_ASSET)])
                .debit(SideCols::ByCorr)
                .credit(SideCols::Total)
                .balance(BalanceMode::Columns)
        },
    },
    Form356 {
        code: "V4_2",
        title: "Відомість 4.2",
        label: "Відомість 4.2 (фінансові інвестиції, рахунки 14, 35)",
        norm: "п. 35.1",
        dated: false,
        spec: || {
            statement(
                "Відомість 4.2",
                &["14", "35"],
                vec![own_axis(SUB), RowAxis::Subconto(SubcontoPos::First)],
            )
        },
    },
    Form356 {
        code: "V4_3",
        title: "Відомість 4.3",
        label: "Відомість 4.3 (нематеріальні активи, рахунки 12, 133)",
        norm: "п. 35.1 (позиційну форму бланка спрощено до сальдо й оборотів)",
        dated: false,
        spec: || {
            JournalSpec::new("Відомість 4.3", &["12", "133"])
                .rows(vec![own_axis(AccLevel::Leaf), kind(FIXED_ASSET)])
                .debit(SideCols::Total)
                .credit(SideCols::Total)
                .balance(BalanceMode::Columns)
        },
    },
    Form356 {
        code: "ZH5_1",
        title: "Журнал 5, розділ I",
        label: "Журнал 5, розділ I (з кредиту рахунків класу 9)",
        norm: "п. 36",
        dated: false,
        spec: || {
            matrix(
                "Журнал 5, розділ I",
                &["90", "92", "93", "94", "95", "96", "97", "98"],
            )
        },
    },
    Form356 {
        code: "ZH5_2",
        title: "Журнал 5, розділ II",
        label: "Журнал 5, розділ II (фінансові, інші витрати і податок на прибуток, рахунки 95–98)",
        norm: "п. 36; форма Журналу 5 (ред. № 408)",
        dated: false,
        // The form of Журнал 5, розділ II «Витрати з податку на прибуток, витрати фінансової та
        // інвестиційної діяльності, інші витрати» (наказ № 356 у ред. № 408): the rows are 95 (951,
        // 952), 96, 97 (970–977) and 98 with the totals of the accounts; the columns are «Кредит
        // рахунків з журналів 1, 2, 3, 4, 6» (no Журнал 7). The debit of 23, 91–94 from the other
        // journals is in розділ III (п. 39 абз. 2).
        spec: || {
            JournalSpec::new("Журнал 5, розділ II", &["95", "96", "97", "98"])
                .rows(vec![own_axis(SYN), own_axis(SUB)])
                .debit(SideCols::ByCorr)
                .corr_filter(accounts_of_journals(&["1", "2", "3", "4", "6"]))
        },
    },
    Form356 {
        code: "ZH5_3",
        title: "Журнал 5, розділ III",
        label: "Журнал 5, розділ III (з кредиту рахунків витрат діяльності і з журналів 1, 2, 3, 4, 6, 7)",
        norm: "п. 36, 39",
        dated: false,
        spec: || {
            matrix(
                "Журнал 5, розділ III",
                &[
                    "20", "21", "22", "23", "24", "25", "26", "27", "28", "39", "65", "66", "91",
                ],
            )
            // Per п. 39 абз. 2 and the form (ред. № 408), the графи «З журналів 1, 2, 3, 4, 6, 7»
            // before «Разом витрат за місяць» hold the debit of the cost accounts of rows 1–6 (23,
            // 90–94) from the credit of the other journals' accounts. The program gives these
            // columns only to these rows: the debit of 95–98 from the other journals belongs to
            // розділ II, and the other rows (7: 11, 15, 20…) are not costs of the month.
            .inflow(Inflow {
                rows: [
                    acc::PRODUCTION.code(),
                    acc::COST_OF_SALES.code(),
                    acc::OVERHEADS.code(),
                    acc::ADMINISTRATIVE_EXPENSES.code(),
                    acc::SELLING_EXPENSES.code(),
                    acc::OTHER_OPERATING_EXPENSES.code(),
                ]
                .iter()
                .map(|s| s.to_string())
                .collect(),
                from: accounts_of_journals(&["1", "2", "3", "4", "6", "7"]),
                group: "З журналів 1, 2, 3, 4, 6, 7".to_string(),
            })
        },
    },
    Form356 {
        code: "ZH5A_3A",
        title: "Журнал 5А, розділ III А",
        label: "Журнал 5А, розділ III А (з кредиту рахунків витрат діяльності і класу 8)",
        norm: "п. 40",
        dated: false,
        spec: || {
            matrix(
                "Журнал 5А, розділ III А",
                &[
                    "20", "21", "22", "23", "24", "25", "26", "27", "28", "39", "65", "66", "80",
                    "81", "82", "83", "84",
                ],
            )
        },
    },
    Form356 {
        code: "ZH5A_3B",
        title: "Журнал 5А, розділ III Б",
        label: "Журнал 5А, розділ III Б (витрати за елементами, в дебет рахунків класу 8)",
        norm: "п. 40",
        dated: false,
        spec: || {
            matrix(
                "Журнал 5А, розділ III Б",
                &["20", "21", "22", "39", "65", "66"],
            )
            .corr_filter(CLASS_8.iter().map(|s| s.to_string()).collect())
        },
    },
    Form356 {
        code: "ZH5_4",
        title: "Журнал 5, розділ IV",
        label: "Журнал 5, розділ IV (аналітичні дані до рахунку 28)",
        norm: "п. 41",
        dated: false,
        spec: || statement("Журнал 5, розділ IV", &["28"], vec![own_axis(SUB)]),
    },
    Form356 {
        code: "V5_1",
        title: "Відомість 5.1",
        label: "Відомість 5.1 (аналітичний облік запасів, рахунки 20, 22, 25, 26, 27, 28)",
        norm: "п. 42 (кількість — у наступному етапі)",
        dated: false,
        spec: || {
            JournalSpec::new("Відомість 5.1", &["20", "22", "25", "26", "27", "28"])
                .rows(vec![own_axis(SUB), kind("warehouse")])
                .debit(SideCols::Total)
                .credit(SideCols::ByCorr)
                .balance(BalanceMode::Columns)
        },
    },
    Form356 {
        code: "ZH6",
        title: "Журнал 6",
        label: "Журнал 6 (з кредиту рахунків доходів і результатів 70–79)",
        norm: "п. 43",
        dated: false,
        spec: || matrix("Журнал 6", &["70", "71", "72", "73", "74", "76", "79"]),
    },
    Form356 {
        code: "ZH6_2",
        title: "Журнал 6, розділ II",
        label: "Журнал 6, розділ II (аналітичні дані про доходи)",
        norm: "п. 43",
        dated: false,
        spec: || {
            JournalSpec::new("Журнал 6, розділ II", &["70", "71", "72", "73", "74"])
                .rows(vec![own_axis(SUB)])
                .credit(SideCols::ByCorr)
        },
    },
    Form356 {
        code: "ZH7",
        title: "Журнал 7",
        label: "Журнал 7 (з кредиту рахунків власного капіталу і забезпечень 40–49)",
        norm: "п. 44",
        dated: false,
        spec: || {
            matrix(
                "Журнал 7",
                &["40", "41", "42", "43", "44", "45", "46", "47", "48", "49"],
            )
        },
    },
    Form356 {
        code: "V7_1",
        title: "Відомість 7.1",
        label: "Відомість 7.1 (рахунок 42)",
        norm: "п. 44",
        dated: false,
        spec: || statement("Відомість 7.1", &["42"], vec![own_axis(SUB)]),
    },
    Form356 {
        code: "V7_2",
        title: "Відомість 7.2",
        label: "Відомість 7.2 (рахунок 44)",
        norm: "п. 44",
        dated: false,
        spec: || {
            statement(
                "Відомість 7.2",
                &["44"],
                vec![own_axis(SUB), kind("equity_movement")],
            )
        },
    },
    Form356 {
        code: "V7_3",
        title: "Відомість 7.3",
        label: "Відомість 7.3 (рахунок 47)",
        norm: "п. 44",
        dated: false,
        spec: || statement("Відомість 7.3", &["47"], vec![own_axis(SUB)]),
    },
    Form356 {
        code: "V8",
        title: "Відомість 8",
        label: "Відомість 8 (позабалансовий облік, рахунки 01–09)",
        norm: "п. 45 (позиційну форму бланка спрощено до сальдо й оборотів)",
        dated: false,
        spec: || {
            JournalSpec::new(
                "Відомість 8",
                &["01", "02", "03", "04", "05", "06", "07", "08", "09"],
            )
            .rows(vec![own_axis(SUB), RowAxis::Subconto(SubcontoPos::First)])
            .debit(SideCols::Total)
            .credit(SideCols::Total)
            .balance(BalanceMode::Columns)
        },
    },
];

/// The form by its code.
pub fn form_356(code: &str) -> Option<&'static Form356> {
    FORMS_356.iter().find(|f| f.code == code)
}

/// Returns the journal of наказ № 356 that records the credit of a (synthetic) account, for the «за
/// Журналом № N» caption of the general ledger (п. 10–11). The account sets of each journal are in
/// п. 16, 19, 23, 27, 31, 36, 39, 43, 44 (редакція від 06.11.2023).
pub fn journal_of(account: &str) -> Option<&'static str> {
    // Subaccount 184 «Інші необоротні активи» goes to Журнал 4, розділ II (п. 31), and the rest of
    // account 18 to Журнал 3, розділ I (п. 27).
    if account.starts_with(crate::acc::OTHER_NONCURRENT_ASSETS.code()) {
        return Some("4");
    }
    let syn: String = account.chars().take(2).collect();
    let n: u32 = syn.parse().ok()?;
    Some(match n {
        30 | 31 | 33 => "1",
        50 | 60 => "2",
        17 | 18 | 34 | 36 | 37 | 38 | 51..=55 | 61..=64 | 67..=69 => "3",
        10..=16 | 19 | 35 => "4",
        20..=28 | 39 | 65 | 66 | 80..=85 | 90..=98 => "5",
        70..=79 => "6",
        40..=49 => "7",
        _ => return None,
    })
}

/// Returns the synthetic accounts whose credit is recorded in the given journals (Ж5, розділи II і
/// III).
fn accounts_of_journals(journals: &[&str]) -> Vec<String> {
    (10..100)
        .map(|n| n.to_string())
        .filter(|a| journal_of(a).is_some_and(|j| journals.contains(&j)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_account_of_a_journal_matrix_is_recorded_in_that_journal() {
        for (code, j) in [
            ("ZH2", "2"),
            ("ZH3_1", "3"),
            ("ZH3_2", "3"),
            ("ZH4_1", "4"),
            ("ZH4_2", "4"),
            ("ZH5_1", "5"),
            ("ZH5_3", "5"),
            ("ZH6", "6"),
            ("ZH7", "7"),
        ] {
            for a in form_356(code).unwrap().accounts() {
                assert_eq!(journal_of(&a), Some(j), "{code}: {a}");
            }
        }
        assert_eq!(journal_of("311"), Some("1"));
        // наказ № 356 у ред. № 408: п. 27 — 18 без 184 у Журналі 3; п. 31 — 16 і 184 у Журналі 4
        assert_eq!(journal_of("161"), Some("4"));
        assert_eq!(journal_of("182"), Some("3"));
        assert_eq!(journal_of("184"), Some("4"));
        assert_eq!(journal_of("701"), Some("6"));
        assert_eq!(journal_of("00"), None);
        // наказ № 356 у ред. від 06.11.2023: 16 — Журнал 4, 18 — Журнал 3, крім 184
        assert_eq!(journal_of("161"), Some("4"));
        assert_eq!(journal_of("182"), Some("3"));
        assert_eq!(journal_of("184"), Some("4"));
        assert_eq!(journal_of("211"), Some("5"));
    }

    #[test]
    fn codes_are_unique_and_dated_forms_switch_to_months() {
        let mut codes: Vec<&str> = FORMS_356.iter().map(|f| f.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), FORMS_356.len());
        let zh1 = form_356("ZH1").unwrap().spec(true);
        assert!(zh1.rows.contains(&RowAxis::Period(Periodicity::Month)));
        let zh3 = form_356("ZH3_1").unwrap().spec(true);
        assert_eq!(zh3.rows, vec![corr_axis()]);
        assert!(zh3.norm.unwrap().contains("п. 27"));
        // Журнал 5, розділ II (ред. № 408): кредит рахунків журналів 1, 2, 3, 4, 6, без 7
        let zh5_2 = form_356("ZH5_2").unwrap().spec(false);
        assert_eq!(zh5_2.own, ["95", "96", "97", "98"]);
        let corr = zh5_2.corr_filter.unwrap();
        assert!(corr.contains(&"31".to_string()) && corr.contains(&"63".to_string()));
        assert!(corr.contains(&"70".to_string()) && corr.contains(&"13".to_string()));
        assert!(!corr.contains(&"23".to_string()) && !corr.contains(&"47".to_string()));
        // розділ III: графи «З журналів 1, 2, 3, 4, 6, 7» — з журналом 7
        let inflow = form_356("ZH5_3").unwrap().spec(false).inflow.unwrap();
        assert!(inflow.from.contains(&"47".to_string()) && inflow.from.contains(&"68".to_string()));
        assert!(!inflow.from.contains(&"66".to_string()));
    }
}
