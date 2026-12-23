//! The base of the reserve for doubtful debts (step `closing.doubtful_debts_reserve`, the act
//! «Оцінка сумнівної дебіторської заборгованості», the accounting policy `closing.doubtfulDebts`):
//! which receivable accounts it covers, the balance sheet article each of them is shown in, and how
//! a debtor's reserve moves to its new size.
//!
//! * НП(С)БО 10 «Дебіторська заборгованість», п. 7: «Поточна дебіторська заборгованість, яка є
//!   фінансовим активом …, включається до підсумку балансу за чистою реалізаційною вартістю»; the
//!   reserve (п. 8) is created on such receivables only. A financial asset is a contract right to
//!   receive cash or another financial asset (НП(С)БО 13 «Фінансові інструменти», п. 4). An advance
//!   paid to a supplier (371) is settled by goods, works or services, not by cash, so it is not a
//!   financial asset and not a base of the reserve; a hopeless advance is written off directly, Дт
//!   944 Кт 371 (НП(С)БО 10 п. 11 абз. 2). Bills received (34) are both (приклад 4 of the standard;
//!   НП(С)БО 25 розд. II п. 2.9). The texts were read through
//!   zakon.rada.gov.ua/laws/show/z0725-99/print (ред. від 03.11.2020) and z1050-01/print (ред. від
//!   03.01.2024).
//! * 378 «Розрахунки з державними цільовими фондами» is not a base of the reserve: the debt of a
//!   state target fund (the Pension Fund for sick leave and maternity pay) arises from the law, not
//!   from a contract with another enterprise, so it is not a financial asset (НП(С)БО 13 п. 4) and
//!   п. 7 of НП(С)БО 10 does not apply to it; НП(С)БО 25 розд. II п. 2.10 puts it in the article
//!   «Дебіторська заборгованість за розрахунками з бюджетом» and, unlike п. 2.9 and 2.11, does not
//!   say «скоригована на резерв сумнівних боргів (нетто)». A hopeless sum is written off directly,
//!   Дт 944 Кт 378 (НП(С)БО 10 п. 11 абз. 2). 379 «Розрахунки за операціями з деривативами» is not
//!   one either: «В кінці місяця субрахунок закривається шляхом списання сальдо…» (Інструкція
//!   № 291, рахунок 37), so on the balance date it has no balance to reserve (п. 8: the reserve is
//!   not larger than the receivable). The texts were read.
//! * The reserve reduces the balance sheet article in which the receivable itself is shown
//!   (Методичні рекомендації № 433 п. 2.26, 2.27, 2.30, 2.32, 2.33; НП(С)БО 25 розд. II п. 2.9,
//!   2.11), so it is kept on 38 by debtor and by [`ReserveArticle`], the second analytics of 38,
//!   «Статті дебіторської заборгованості» (`engine::core_catalogs::RECEIVABLE_ITEMS`); the editions
//!   of the balance sheet map each article to its line.

use std::collections::{BTreeMap, BTreeSet};

use kernel::Amount;

/// The article of a current receivable that is a financial asset: the balance sheet article that
/// its reserve reduces (form № 1: 1120, 1125, 1140, 1155).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ReserveArticle {
    /// 34 «Короткострокові векселі одержані» — line 1120 of form № 1.
    Bills,
    /// 36 «Розрахунки з покупцями та замовниками» — line 1125.
    Trade,
    /// 373 «Розрахунки за нарахованими доходами» — line 1140.
    AccruedIncome,
    /// 372, 374–377 — line 1155 «Інша поточна дебіторська заборгованість».
    Other,
}

/// Why a receivable account is not a base of the reserve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotReserveBase {
    /// 371 — advances paid: not a financial asset.
    Advances,
    /// 378: settlements with state target funds arise from the law, not from a contract, so they
    /// are not a financial asset (НП(С)БО 13 п. 4; НП(С)БО 25 розд. II п. 2.10).
    StateFunds,
    /// 379: settlements on derivatives are closed at the end of every month (Інструкція № 291), so
    /// there is no balance on the balance date.
    Derivatives,
    /// Not a current receivable (34, 36, 37) at all.
    NotReceivable,
}

/// The base of the reserve in words (the hint of the policy and of the act).
pub const RESERVE_BASE: &str = "рахунки 34, 36, 37, крім 371, 378, 379";

impl NotReserveBase {
    /// The message for the account `account` (lowercase: a row of a table, a field).
    pub fn message(self, account: &str) -> String {
        match self {
            NotReserveBase::Advances => "резерв сумнівних боргів створюється на поточну дебіторську заборгованість, яка є фінансовим активом; аванси видані (371) нею не є (НП(С)БО 10 п. 7, НП(С)БО 13 п. 4): безнадійний аванс списується прямо, Дт 944 Кт 371".to_string(),
            NotReserveBase::StateFunds => "резерв сумнівних боргів створюється на поточну дебіторську заборгованість, яка є фінансовим активом; розрахунки з державними цільовими фондами (378) нею не є — вони виникають із закону, а не з контракту (НП(С)БО 10 п. 7, НП(С)БО 13 п. 4; НП(С)БО 25 п. 2.10): безнадійна сума списується прямо, Дт 944 Кт 378".to_string(),
            NotReserveBase::Derivatives => "резерв сумнівних боргів створюється на поточну дебіторську заборгованість на дату балансу; субрахунок 379 закривається наприкінці кожного місяця (Інструкція № 291), на дату балансу заборгованості на ньому немає".to_string(),
            NotReserveBase::NotReceivable => format!(
                "резерв сумнівних боргів створюється на поточну дебіторську заборгованість, яка є фінансовим активом ({RESERVE_BASE}), а не на рахунок {account}"
            ),
        }
    }
}

/// `text` with its first letter capitalized (a field of the policy; a row of a table keeps the
/// lowercase message).
pub fn capitalized(text: &str) -> String {
    let mut c = text.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        // saturate: an empty text has no first letter
        .unwrap_or_default()
}

impl ReserveArticle {
    pub const ALL: [ReserveArticle; 4] = [
        ReserveArticle::Bills,
        ReserveArticle::Trade,
        ReserveArticle::AccruedIncome,
        ReserveArticle::Other,
    ];

    /// The article of a receivable account of the chart or of the policy (a group `37` too: its
    /// sub-accounts but 371, 378, 379).
    pub fn of(account: &str) -> Result<ReserveArticle, NotReserveBase> {
        if account.starts_with(engine::acc::ADVANCES_ISSUED.code()) {
            Err(NotReserveBase::Advances)
        } else if account.starts_with(engine::acc::STATE_FUNDS_RECEIVABLE.code()) {
            Err(NotReserveBase::StateFunds)
        } else if account.starts_with(engine::accounting::chart::instruction291::DERIVATIVES) {
            Err(NotReserveBase::Derivatives)
        } else if account.starts_with(engine::acc::SHORT_TERM_BILLS_RECEIVED.code()) {
            Ok(ReserveArticle::Bills)
        } else if account.starts_with(engine::acc::CUSTOMERS.code()) {
            Ok(ReserveArticle::Trade)
        } else if account.starts_with(engine::acc::ACCRUED_INCOME.code()) {
            Ok(ReserveArticle::AccruedIncome)
        } else if account.starts_with(engine::acc::OTHER_DEBTORS_GROUP.code()) {
            // 372, 374–377 (and the group 37 itself)
            Ok(ReserveArticle::Other)
        } else {
            Err(NotReserveBase::NotReceivable)
        }
    }

    /// The code of the article's item in the catalog `receivable_item`
    /// (`engine::core_catalogs::RECEIVABLE_ITEMS`).
    pub fn code(self) -> &'static str {
        match self {
            ReserveArticle::Bills => "bills",
            ReserveArticle::Trade => "trade",
            ReserveArticle::AccruedIncome => "accrued_income",
            ReserveArticle::Other => "other",
        }
    }

    /// The article with this code in the catalog; `None` for any other code.
    pub fn from_code(code: &str) -> Option<ReserveArticle> {
        ReserveArticle::ALL.into_iter().find(|a| a.code() == code)
    }

    /// The article name.
    pub fn label(self) -> &'static str {
        match self {
            ReserveArticle::Bills => "Векселі одержані",
            ReserveArticle::Trade => "За продукцію, товари, роботи, послуги",
            ReserveArticle::AccruedIncome => "Нараховані доходи",
            ReserveArticle::Other => "Інша поточна дебіторська заборгованість",
        }
    }
}

/// A change to one debtor's reserve on 38.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReserveMove<K> {
    /// Дт 944 Кт 38 [k] — the reserve grows (НП(С)БО 10 п. 10).
    Create(K, Amount),
    /// Дт 38 [k] Кт 719 — the excess is released (other operating income).
    Release(K, Amount),
    /// Дт 38 [from] Кт 38 [to]: the debtor's reserve moves between articles (the debt moved, for
    /// example to a claim on 374 instead of 361, or a write-off carried no article).
    Reclass { from: K, to: K, amount: Amount },
}

/// The moves that bring one debtor's reserve from `have` to `need` (by article). Only the net
/// change of the debtor's reserve is an expense or an income. What one article needs more and
/// another needs less is first moved between them, so a written-off bad debt or a debt that passed
/// to another account does not create a new expense and a release at the same time; the rest is
/// created or released.
pub fn reserve_moves<K: Ord + Copy>(
    need: &BTreeMap<K, Amount>,
    have: &BTreeMap<K, Amount>,
) -> Vec<ReserveMove<K>> {
    let keys: BTreeSet<K> = need.keys().chain(have.keys()).copied().collect();
    let mut up: Vec<(K, Amount)> = Vec::new();
    let mut down: Vec<(K, Amount)> = Vec::new();
    for k in keys {
        let d =
            // saturate: a key on one side only means zero on the other: no reserve is needed (or
            // held) there
            need.get(&k).copied().unwrap_or_default() - have.get(&k).copied().unwrap_or_default();
        if d.is_positive() {
            up.push((k, d));
        } else if d.is_negative() {
            down.push((k, -d));
        }
    }
    let mut moves = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < up.len() && j < down.len() {
        let amount = up[i].1.min_of(down[j].1);
        moves.push(ReserveMove::Reclass {
            from: down[j].0,
            to: up[i].0,
            amount,
        });
        up[i].1 -= amount;
        down[j].1 -= amount;
        if up[i].1.is_zero() {
            i += 1;
        }
        if down[j].1.is_zero() {
            j += 1;
        }
    }
    moves.extend(
        up.into_iter()
            .skip(i)
            .filter(|(_, a)| a.is_positive())
            .map(|(k, a)| ReserveMove::Create(k, a)),
    );
    moves.extend(
        down.into_iter()
            .skip(j)
            .filter(|(_, a)| a.is_positive())
            .map(|(k, a)| ReserveMove::Release(k, a)),
    );
    moves
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn the_article_follows_the_receivable_account() {
        use ReserveArticle::*;
        assert_eq!(ReserveArticle::of("341"), Ok(Bills));
        assert_eq!(ReserveArticle::of("34"), Ok(Bills));
        assert_eq!(ReserveArticle::of("361"), Ok(Trade));
        assert_eq!(ReserveArticle::of("36"), Ok(Trade));
        assert_eq!(ReserveArticle::of("373"), Ok(AccruedIncome));
        assert_eq!(ReserveArticle::of("372"), Ok(Other));
        assert_eq!(ReserveArticle::of("377"), Ok(Other));
        assert_eq!(ReserveArticle::of("37"), Ok(Other));
        assert_eq!(ReserveArticle::of("371"), Err(NotReserveBase::Advances));
        assert_eq!(ReserveArticle::of("3711"), Err(NotReserveBase::Advances));
        assert_eq!(ReserveArticle::of("378"), Err(NotReserveBase::StateFunds));
        assert_eq!(ReserveArticle::of("3781"), Err(NotReserveBase::StateFunds));
        assert_eq!(ReserveArticle::of("379"), Err(NotReserveBase::Derivatives));
        assert_eq!(
            ReserveArticle::of("631"),
            Err(NotReserveBase::NotReceivable)
        );
        assert_eq!(ReserveArticle::of("3"), Err(NotReserveBase::NotReceivable));
        for x in ReserveArticle::ALL {
            assert_eq!(ReserveArticle::from_code(x.code()), Some(x));
        }
    }

    #[test]
    fn the_articles_are_the_items_of_the_core_catalog() {
        let core: Vec<&str> = engine::core_catalogs::RECEIVABLE_ITEMS
            .iter()
            .map(|(c, _)| *c)
            .collect();
        let ours: Vec<&str> = ReserveArticle::ALL.iter().map(|x| x.code()).collect();
        assert_eq!(core.len(), ours.len());
        for c in ours {
            assert!(core.contains(&c), "{c}");
        }
    }

    #[test]
    fn a_write_off_without_the_article_is_not_an_expense() {
        // The reserve 8 000 (trade) less a write-off 6 000 kept as trade: release 2 000 only.
        let need = BTreeMap::new();
        let have = BTreeMap::from([(1, a("2000"))]);
        assert_eq!(
            reserve_moves(&need, &have),
            [ReserveMove::Release(1, a("2000"))]
        );
    }

    #[test]
    fn a_debt_moved_to_another_article_moves_its_reserve() {
        // Trade had 5 000; now other needs 3 000 and trade 0: move 3 000, release 2 000.
        let need = BTreeMap::from([(2, a("3000"))]);
        let have = BTreeMap::from([(1, a("5000"))]);
        assert_eq!(
            reserve_moves(&need, &have),
            [
                ReserveMove::Reclass {
                    from: 1,
                    to: 2,
                    amount: a("3000")
                },
                ReserveMove::Release(1, a("2000")),
            ]
        );
        // Other needs 7 000: move 5 000, create 2 000.
        let need = BTreeMap::from([(2, a("7000"))]);
        assert_eq!(
            reserve_moves(&need, &have),
            [
                ReserveMove::Reclass {
                    from: 1,
                    to: 2,
                    amount: a("5000")
                },
                ReserveMove::Create(2, a("2000")),
            ]
        );
    }

    #[test]
    fn one_article_creates_or_releases() {
        let need = BTreeMap::from([(1, a("700")), (2, a("100"))]);
        let have = BTreeMap::from([(1, a("500"))]);
        assert_eq!(
            reserve_moves(&need, &have),
            [
                ReserveMove::Create(1, a("200")),
                ReserveMove::Create(2, a("100"))
            ]
        );
        assert!(reserve_moves(&have, &have).is_empty());
    }
}
