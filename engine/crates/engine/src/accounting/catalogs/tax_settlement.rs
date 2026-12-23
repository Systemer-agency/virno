//! The settlement account of a tax: one source, read in one place.
//!
//! The source is the «Рахунок розрахунків» field of the tax card in the «Податки та збори» catalog.
//! Every module that accrues, withholds, pays, migrates or checks a tax reads it through
//! [`tax_settlement`] (or [`settlement_of`] for an item already loaded) and builds the side of the
//! entry with the «Податки» analytics from the [`TaxSettlement`] it gets. Its fields are private,
//! so no module can hard-code a tax account. The commit rule `engine.tax_entry_on_card_account`
//! (`accounting::invariants::tax_entries`) rejects any entry whose «Податки» analytics names a tax
//! on an account other than the one on its card, manual operations and opening balances included.
//!
//! The law limits where a card may point, by the kind of payment ([`TaxAccountRule`]): Інструкція
//! № 291, рах. 64: «На субрахунку 641 "Розрахунки за податками" ведеться облік податків … (податок
//! на прибуток, податок на додану вартість інші податки)»; «На субрахунку 642 "Розрахунки за
//! обов'язковими платежами" ведеться облік розрахунків за зборами (обов'язковими платежами) … облік
//! яких не ведеться на рахунку 65»; рах. 65: «На субрахунку 651 … ведеться облік розрахунків за
//! єдиним внеском …». A sub-account that the enterprise opens keeps the code of the Instruction's
//! sub-account (розд. I абз. 3: «із збереженням кодів (номерів) субрахунків цього Плану рахунків»;
//! вступ до Плану рахунків: підприємства «використовують субрахунки, визначені цією Інструкцією»):
//! 6421 «Розрахунки з військового збору» under 642 is lawful, 649 for the military levy is not.
//! Read on zakon.rada.gov.ua.

use super::TaxData;
use super::checks::data_error;
use crate::catalog::CatalogItem;
use crate::error::{Error, FieldError, Result};
use crate::kinds::Tax;
use crate::posting::{BoundedReads, PostingReads};
use crate::typed::{CardDraft, CatalogInvariants, Kind};

/// The sub-account of Інструкція № 291 on which a kind of payment is settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxRoot {
    /// 641 «Розрахунки за податками»: the taxes (ПКУ розд. I — ПДФО, ПДВ, податок на прибуток,
    /// місцеві податки, єдиний податок).
    Taxes,
    /// 642 «Розрахунки за обов'язковими платежами»: the levies (the military levy, ПКУ п. 16¹
    /// підрозд. 10 розд. XX: «встановлюється військовий збір»).
    Levies,
    /// 651 «За розрахунками із загальнообов'язкового державного соціального страхування»: ЄСВ.
    SocialSecurity,
}

impl TaxRoot {
    pub const ALL: [TaxRoot; 3] = [TaxRoot::Taxes, TaxRoot::Levies, TaxRoot::SocialSecurity];

    /// The code of the Instruction's sub-account (the chart's typed constants).
    pub const fn code(self) -> &'static str {
        match self {
            TaxRoot::Taxes => crate::acc::TAXES.code(),
            TaxRoot::Levies => crate::acc::MANDATORY_PAYMENTS.code(),
            TaxRoot::SocialSecurity => crate::acc::SOCIAL_SECURITY.code(),
        }
    }

    /// What is settled on it, for the texts of the errors.
    const fn kind_text(self) -> &'static str {
        match self {
            TaxRoot::Taxes => "податок",
            TaxRoot::Levies => "збір (обов'язковий платіж)",
            TaxRoot::SocialSecurity => "єдиний внесок",
        }
    }

    /// The root of `account`: the sub-account of the Instruction itself or a sub-account of the
    /// enterprise under it (its code keeps the code of the parent, розд. I абз. 3).
    pub fn of_account(account: &str) -> Option<TaxRoot> {
        TaxRoot::ALL
            .into_iter()
            .find(|r| account.starts_with(r.code()))
    }

    /// Whether the wizard lets the enterprise open sub-accounts under it: only the taxes read from
    /// their cards post to 642 and 651, while 641 also holds ПДВ, the profit tax and the local
    /// taxes, which stay on 641 itself ([`TaxAccountRule::Exactly`]).
    pub const fn opens_sub_accounts(self) -> bool {
        !matches!(self, TaxRoot::Taxes)
    }
}

/// Where the card of a tax may point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxAccountRule {
    /// The sub-account of the payment kind, or an enterprise sub-account under it.
    Under(TaxRoot),
    /// The sub-account itself: the modules of ПДВ, of the profit tax and of the local taxes
    /// compute them on 641 (the roles of 641 / 643 / 644, the declarations).
    Exactly(TaxRoot),
    /// A tax the core does not know (an item the accountant added) goes under one of the three.
    AnyRoot,
}

impl TaxAccountRule {
    /// The rule for a core tax, by its code; modules state the rules for their taxes in the
    /// extension of the card (`mod-fop`, `mod-localtax`).
    pub fn of_core(code: &str) -> TaxAccountRule {
        if code == Tax::PDFO.code() {
            TaxAccountRule::Under(TaxRoot::Taxes)
        } else if code == Tax::MILITARY_LEVY.code() {
            TaxAccountRule::Under(TaxRoot::Levies)
        } else if code == Tax::ESV.code() {
            TaxAccountRule::Under(TaxRoot::SocialSecurity)
        } else if code == Tax::VAT.code() || code == Tax::PROFIT_TAX.code() {
            TaxAccountRule::Exactly(TaxRoot::Taxes)
        } else {
            TaxAccountRule::AnyRoot
        }
    }

    /// The problem of `account` in the card of the tax `name`: the account of another kind of
    /// payment, not a leaf of the chart or without the analytics «Податки».
    pub fn problem(self, chart: &crate::Chart, name: &str, account: &str) -> Option<String> {
        let fits = match self {
            TaxAccountRule::Under(root) => chart.is_under(account, root.code()),
            TaxAccountRule::Exactly(root) => account == root.code(),
            TaxAccountRule::AnyRoot => TaxRoot::ALL
                .into_iter()
                .any(|r| chart.is_under(account, r.code())),
        };
        if !fits {
            return Some(match self {
                TaxAccountRule::Under(root) => format!(
                    "«{name}» — {}: за Інструкцією № 291 його рахунок — субрахунок {} «{}» або субрахунок підприємства до нього; рахунок {account} не підходить",
                    root.kind_text(),
                    root.code(),
                    root_name(chart, root)
                ),
                TaxAccountRule::Exactly(root) => format!(
                    "«{name}» Інструкція № 291 (рах. 64) прямо відносить до субрахунку {} «{}»; на ньому програма рахує й зводить цей податок — рахунок {account} не підходить",
                    root.code(),
                    root_name(chart, root)
                ),
                TaxAccountRule::AnyRoot => format!(
                    "рахунок {account} не підходить: податки ведуться на субрахунку 641, збори — на 642, єдиний внесок — на 651 (Інструкція № 291, рах. 64, 65) або на субрахунку підприємства до них"
                ),
            });
        }
        match chart.get(account) {
            None => Some(format!("рахунку {account} немає в плані рахунків")),
            Some(_) if !chart.is_leaf(account) => Some(format!(
                "рахунок {account} має субрахунки — виберіть у картці субрахунок"
            )),
            Some(a) if a.subconto_index(Tax::CODE).is_none() => Some(format!(
                "рахунок {account} не веде аналітику «Податки» — виберіть субрахунок з нею"
            )),
            Some(_) => None,
        }
    }
}

fn root_name(chart: &crate::Chart, root: TaxRoot) -> String {
    chart
        .get(root.code())
        .map(|a| a.name.clone())
        .unwrap_or_else(|| root.code().to_string())
}

/// Checks the card of a core tax ([`TaxAccountRule::of_core`]).
impl CatalogInvariants for Tax {
    type Reading = CardDraft<Tax>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let Some(account) = card.data.account.as_ref() else {
            return Ok(());
        };
        if let Some(problem) = TaxAccountRule::of_core(&card.item.code).problem(
            &ctx.chart()?,
            &card.item.name,
            account.code(),
        ) {
            errors.push(data_error(TaxData::F.account, problem));
        }
        Ok(())
    }
}

/// A tax from the «Податки та збори» catalog and its settlement account. Only reading the card
/// ([`tax_settlement`], [`settlement_of`]) builds it, so a module gets the account of a tax from
/// here, never from a constant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxSettlement {
    id: kernel::Id,
    account: String,
}

impl TaxSettlement {
    /// The catalog item: the value of the «Податки» analytics.
    pub fn id(&self) -> kernel::Id {
        self.id
    }

    /// The tax's settlement account.
    pub fn account(&self) -> &str {
        &self.account
    }

    /// Whether `account` is the account of the tax. An entry on a lower-level sub-account of it
    /// counts, but the card names a leaf, so in practice only the account itself matches.
    pub fn holds(&self, chart: &crate::Chart, account: &str) -> bool {
        chart.is_under(account, &self.account)
    }

    /// Дт `dr` Кт the account of the tax, the tax as the analytics of the credit (the only
    /// analytics of 64x / 65x).
    pub fn credit(&self, dr: &str, amount: kernel::Amount) -> crate::GlEntry {
        crate::GlEntry::between(
            crate::typed::Account::stored(dr),
            crate::typed::Account::stored(&self.account),
            amount,
        )
        .cr_subs([self.id])
    }

    /// The side of an entry on the account of the tax (`acc::entry(settlement.side(), …)`).
    pub fn side(&self) -> crate::accounting::chart::Side {
        crate::accounting::chart::Side::tax(crate::typed::Account::stored(&self.account), self.id)
    }

    /// Дт the account of the tax Кт `cr`, the tax as the analytics of the debit.
    pub fn debit(&self, cr: &str, amount: kernel::Amount) -> crate::GlEntry {
        crate::GlEntry::between(
            crate::typed::Account::stored(&self.account),
            crate::typed::Account::stored(cr),
            amount,
        )
        .dr_subs([self.id])
    }
}

/// The account of a tax item card, «Рахунок розрахунків». If it is blank or outside 641 / 642 / 651
/// and their sub-accounts, it is an error, never a fallback to a fixed account.
pub fn tax_account(item: &CatalogItem) -> Result<String> {
    use crate::typed::TypedRow;
    match item.data.read(TaxData::F.account)? {
        Some(account) if TaxRoot::of_account(account.code()).is_some() => {
            Ok(account.code().to_string())
        }
        Some(account) => Err(Error::business(format!(
            "У картці податку «{}» (довідник «Податки та збори») рахунок розрахунків {} — не 641, 642, 651 і не їхній субрахунок (Інструкція № 291, рах. 64, 65)",
            item.name,
            account.code()
        ))),
        None => Err(Error::business(format!(
            "У картці податку «{}» (довідник «Податки та збори») не заповнено «Рахунок розрахунків»",
            item.name
        ))),
    }
}

/// The settlement of an already loaded tax item.
pub fn settlement_of(item: &CatalogItem) -> Result<TaxSettlement> {
    Ok(TaxSettlement {
        id: item.id,
        account: tax_account(item)?,
    })
}

/// The tax with code `code` ([`Tax`] predefined codes: `pdfo`, `military_levy`, `esv` …, and the
/// codes the modules seed) and its settlement account; `None` when the database has no such item.
pub fn tax_settlement(ctx: &dyn BoundedReads, code: &str) -> Result<Option<TaxSettlement>> {
    ctx.catalog_by_code(Tax::CODE, code)?
        .map(|item| settlement_of(&item))
        .transpose()
}

/// [`tax_settlement`] of a tax the database must have (the taxes that the core and the modules
/// seed): `NotFound` when it is missing.
pub fn require_tax_settlement(ctx: &dyn BoundedReads, code: &str) -> Result<TaxSettlement> {
    settlement_of(&ctx.require_catalog_by_code(Tax::CODE, code)?)
}

/// The account groups for tax settlements: рах. 64 «Розрахунки за податками й платежами», рах. 65
/// «Розрахунки за страхуванням». A calculator, a closing step or a rule that posts or reads a tax
/// read from its card declares these groups, not the seeded leaf accounts.
pub const TAX_ACCOUNT_GROUPS: &[&str] = &[TAX_GROUP, INSURANCE_GROUP];

/// Рахунок 64 «Розрахунки за податками й платежами» (Інструкція № 291).
pub const TAX_GROUP: &str = crate::acc::TAX_SETTLEMENTS.code();

/// Рахунок 65 «Розрахунки за страхуванням» (Інструкція № 291).
pub const INSURANCE_GROUP: &str = crate::acc::INSURANCE_SETTLEMENTS.code();

/// The scope of a rule or a calculator that reads or writes the settlements of taxes: the
/// groups [`TAX_ACCOUNT_GROUPS`] and `extra`.
pub fn tax_account_scope(extra: &[&'static str]) -> Vec<&'static str> {
    TAX_ACCOUNT_GROUPS.iter().chain(extra).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Інструкція № 291, рах. 64, 65: each kind of payment on its sub-account or under it.
    #[test]
    fn a_card_points_to_the_sub_account_of_its_kind() {
        let mut accounts = crate::accounting::chart::chart_291();
        let levy = accounts
            .iter()
            .find(|a| a.code == "642")
            .cloned()
            .map(|mut a| {
                a.code = "6421".into();
                a.name = "Розрахунки з військового збору".into();
                a.parent_code = Some("642".into());
                a
            });
        accounts.extend(levy);
        let chart = crate::Chart::from_accounts(accounts);
        let fits = |code: &str, account: &str| {
            TaxAccountRule::of_core(code)
                .problem(&chart, "Податок", account)
                .is_none()
        };
        assert!(fits("pdfo", "641"));
        assert!(!fits("pdfo", "642"));
        assert!(fits("military_levy", "6421"));
        assert!(!fits("military_levy", "641"));
        assert!(!fits("military_levy", "642"), "642 has a sub-account now");
        assert!(fits("esv", "651"));
        assert!(!fits("esv", "652"));
        assert!(fits("vat", "641"));
        assert!(!fits("vat", "6421"));
        assert!(fits("someone_s_own", "6421"));
        assert!(!fits("someone_s_own", "685"));
        assert_eq!(TaxRoot::of_account("6421"), Some(TaxRoot::Levies));
        assert_eq!(TaxRoot::of_account("643"), None);
    }
}
