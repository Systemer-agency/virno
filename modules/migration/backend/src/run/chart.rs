//! Maps the accounts of BAS onto the program's chart of accounts.
//!
//! The leaves of the program's chart are the three-digit sub-accounts of Наказ Мінфіну № 291. The
//! four-digit sub-accounts that a BAS configuration opens below them (3771, 6411, 6851 …) are
//! folded into the parent leaf. A synthetic account (36), an unknown account and the auxiliary
//! account 00 are errors, which the accountant resolves with a mapping or an exclusion.

use engine::kinds::Tax;
use engine::prelude::*;

use crate::report::MigrationNotice as N;
use engine::typed::Kind;

use super::Run;
use crate::model::SubcontoKind;
use crate::report::Place;

/// How an account of the file maps.
#[derive(Debug, Clone, PartialEq)]
pub enum Mapped {
    /// Our leaf account and the rule (`user`, `same`, `parent`).
    To(String, &'static str),
    Skip,
    /// An error: its code and text (without the file / row prefix).
    Error(&'static str, String),
}

impl Run<'_> {
    /// Maps the file's account `code` to our account (rules 1–6).
    pub(super) fn map_account(&self, code: &str) -> Mapped {
        if let Some(m) = self.req.accounts.iter().find(|m| m.from == code) {
            if m.skip {
                return Mapped::Skip;
            }
            if let Some(to) = &m.to {
                return Mapped::To(to.clone(), "user");
            }
        }
        if code == crate::OPENING_ACCOUNT.code() {
            return Mapped::Error(
                "opening_account",
                "рахунок 00 — допоміжний; його сальдо в BAS означає, що залишки не збалансовані. Виключіть рахунок 00 на кроці «Рахунки»".into(),
            );
        }
        if self.chart.get(code).is_some() {
            if self.chart.is_leaf(code) {
                return Mapped::To(code.to_string(), "same");
            }
            return Mapped::Error(
                "synthetic_account",
                format!(
                    "рахунок {code} має субрахунки — сформуйте в BAS відомість із деталізацією «По субрахунках» або вкажіть відповідність рахунку"
                ),
            );
        }
        // The parent: the code without its last characters, one by one (a character, not a byte:
        // «301а» → «301», «Каса» → «Кас» → «Ка»).
        let mut prefix = code;
        while prefix.len() > 2 {
            let mut shorter = prefix.chars();
            shorter.next_back();
            prefix = shorter.as_str();
            if self.chart.get(prefix).is_some() {
                if self.chart.is_leaf(prefix) {
                    return Mapped::To(prefix.to_string(), "parent");
                }
                break;
            }
        }
        Mapped::Error(
            "unknown_account",
            format!(
                "рахунку {code} немає в плані рахунків — вкажіть відповідність на кроці «Рахунки»"
            ),
        )
    }

    /// Maps an account in a list column (the account of a fixed asset) to our account: the same
    /// mapping, but without errors.
    pub(super) fn map_simple(&self, code: &str) -> Option<String> {
        let code = crate::read::values::account_code(code)?;
        match self.map_account(&code) {
            Mapped::To(a, _) => Some(a),
            Mapped::Skip | Mapped::Error(..) => None,
        }
    }

    /// The tax of a row on an account with the subconto «Податки», taken from the accountant's
    /// mapping, the value of the subconto and the name of the account in the file. For a ФОП,
    /// `by_default` means that the entrepreneur's own tax or the employer's tax was chosen without
    /// a marker.
    pub(super) fn tax_of(
        &self,
        from: &str,
        value: Option<&str>,
        account_name: Option<&str>,
    ) -> Option<crate::dict::TaxFound> {
        if let Some(t) = self
            .req
            .accounts
            .iter()
            .find(|m| m.from == from)
            .and_then(|m| m.sub.tax.as_deref())
        {
            return Some(crate::dict::TaxFound {
                code: t.to_string(),
                by_default: false,
            });
        }
        let texts: Vec<&str> = value.into_iter().chain(account_name).collect();
        crate::dict::dict().tax_of(&texts, self.tax_payer())
    }

    /// The settlement account of a tax: the field «Рахунок розрахунків» of its card in the catalog
    /// «Податки та збори». The payroll, the closing of a ФОП and the program's payments accrue and
    /// pay the tax on this account (seeded: ПДФО, ПДВ, податок на прибуток on 641, військовий збір
    /// on 642, ЄСВ on 651: Інструкція № 291, рах. 64: на субрахунку 641 «ведеться облік податків…»,
    /// на 642 — «облік розрахунків за зборами (обов'язковими платежами)…»; рах. 65). Returns `Some`
    /// only if that account differs from `to` and takes the same analytics (a leaf of our chart
    /// with the subconto of `to`). So a balance of the military levy on BAS account 6412, folded
    /// into 641, lands on 642, where the payment of the levy closes it. `tax` is an item that
    /// `ref_tax` found; a malformed account on its card is an error, not a balance left on `to`.
    pub(super) fn tax_settlement(&self, tax: &Id, to: &str) -> Result<Option<Settlement>> {
        let item = self.tax_card(tax)?;
        let card = engine::core_catalogs::tax_account(item)?;
        Ok(
            settlement_account(&self.chart, &card, to).map(|account| Settlement {
                account: account.code.clone(),
                account_name: account.name.clone(),
                tax_name: item.name.clone(),
            }),
        )
    }

    /// The card of a tax that the run found by its code (`ref_tax`). The card is in the index the
    /// run read, so a missing tax means a broken run, not a card without a name.
    fn tax_card(&self, tax: &Id) -> Result<&CatalogItem> {
        self.get(Tax::CODE, tax)
            .ok_or_else(|| Error::internal(format!("податку {tax} немає в довіднику перенесення")))
    }

    /// Warns that a balance on a tax account was moved to the settlement account of its tax
    /// ([`Self::tax_settlement`]): one warning per account of the file.
    pub(super) fn tax_account_moved(&mut self, p: &Place, from: &str, to: &Settlement) {
        if self.report.warned(N::AccountByTax, Some(from)) {
            return;
        }
        let Settlement {
            account,
            account_name,
            tax_name,
        } = to;
        let mut w = p.notice_at(N::AccountByTax,
            format!(
                "рахунок BAS {from} перенесено на {account} «{account_name}» (Інструкція № 291): «{tax_name}» у довіднику «Податки та збори» веде рахунок {account} — на ньому програма нараховує й сплачує цей податок"
            ),
        );
        w.account = Some(from.to_string());
        self.report.notice(w);
    }

    /// A row error: the accountant mapped a balance of a tax to `to` instead of the settlement
    /// account of the tax `card` ([`Self::tax_settlement`]). A tax is settled only on the account
    /// of its card (the core's commit rule `engine.tax_entry_on_card_account`), so its payment
    /// would never close this balance.
    pub(super) fn tax_account_refused(
        &self,
        p: &Place,
        from: &str,
        to: &str,
        card: &Settlement,
    ) -> crate::report::Issue {
        let Settlement {
            account, tax_name, ..
        } = card;
        let mut i = p.at(
            "tax_account_user",
            format!(
                "у відповідності рахунок {from} перенесено на {to}, але «{tax_name}» у довіднику «Податки та збори» веде рахунок {account}: податок ведеться лише на рахунку своєї картки — змініть відповідність рахунку {from} або рахунок у картці податку"
            ),
        );
        i.account = Some(from.to_string());
        i
    }

    /// Who pays the taxes of the organization (`taxes.yaml`).
    pub(super) fn tax_payer(&self) -> crate::dict::TaxPayer {
        if self.org_fop() {
            crate::dict::TaxPayer::Fop {
                general: self.org_general,
            }
        } else {
            crate::dict::TaxPayer::Legal
        }
    }

    /// The tax derived from the mapping or the name of the account (shown in `accountMap`).
    pub(super) fn account_tax(&self, from: &str, account_name: Option<&str>) -> Option<String> {
        self.tax_of(from, None, account_name).map(|t| t.code)
    }

    pub(super) fn tax_unknown(
        &self,
        p: &Place,
        from: &str,
        to: &str,
        name: Option<&str>,
    ) -> crate::report::Issue {
        let mut i = p.at(
            "tax_unknown",
            format!(
                "не вдалося визначити податок для рахунку {to}{} — вкажіть податок у відповідності рахунку {from}",
                // saturate: an account without a name in the text shows none
                name.map(|n| format!(" («{n}»)")).unwrap_or_default()
            ),
        );
        i.account = Some(from.to_string());
        i
    }
}

/// The settlement account of a tax ([`Run::tax_settlement`]).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Settlement {
    /// The account on the card of the tax.
    pub account: String,
    /// Its name in our chart (Інструкція № 291).
    pub account_name: String,
    /// The name of the tax in the catalog «Податки та збори».
    pub tax_name: String,
}

/// Returns the tax's settlement account `card` to use instead of the mapped account `to`
/// ([`Run::tax_settlement`]). It does so only if `card` is a different leaf of `chart` with the
/// same subconto, so the values placed for `to` stay valid.
fn settlement_account<'c>(chart: &'c engine::Chart, card: &str, to: &str) -> Option<&'c Account> {
    if card == to {
        return None;
    }
    let (Some(ours), Some(target)) = (chart.get(to), chart.get(card)) else {
        return None;
    };
    (chart.is_leaf(card) && same_tax_analytics(&target.subconto, &ours.subconto)).then_some(target)
}

/// Whether two accounts keep the tax in the same subconto position: the kinds they share, counting
/// from the first, are identical, and the first is «Податки». An extra kind on one of them is a
/// value that a tax balance does not carry, so it does not block the move. An example is «Місце
/// торгівлі» on 641 (mod-retail: a side of any tax other than the retail excise leaves it empty).
fn same_tax_analytics(target: &[String], ours: &[String]) -> bool {
    target
        .first()
        .is_some_and(|k| k == SubcontoKind::Tax.code())
        && target.iter().zip(ours).all(|(a, b)| a == b)
}

#[cfg(test)]
mod tests {
    use super::settlement_account;

    /// Інструкція № 291, рах. 64–65: the military levy (a levy, 642) and ЄСВ (651) folded into 641
    /// move to their own accounts. The same account, an account with different analytics (643 has
    /// no subconto «Податки») and a group stay where the mapping put them.
    #[test]
    fn a_tax_moves_to_the_account_of_its_settlements() {
        let chart = engine::Chart::from_accounts(engine::accounts::chart_291());
        let to = |card: &str, mapped: &str| {
            settlement_account(&chart, card, mapped).map(|a| a.code.as_str())
        };
        assert_eq!(to("642", "641"), Some("642"));
        assert_eq!(to("651", "641"), Some("651"));
        assert_eq!(to("641", "642"), Some("641"));
        assert_eq!(to("641", "641"), None);
        assert_eq!(to("643", "641"), None);
        assert_eq!(to("64", "641"), None);
        assert_eq!(to("999", "641"), None);
        // 641 with the second analytics «Місце торгівлі» of mod-retail: the levy folded
        // into it still moves to 642, ПДФО of 642 to it
        let mut accounts = engine::accounts::chart_291();
        for a in accounts.iter_mut().filter(|a| a.code == "641") {
            a.subconto.push("warehouse".to_string());
        }
        let chart = engine::Chart::from_accounts(accounts);
        let to = |card: &str, mapped: &str| {
            settlement_account(&chart, card, mapped).map(|a| a.code.as_str())
        };
        assert_eq!(to("642", "641"), Some("642"));
        assert_eq!(to("641", "642"), Some("641"));
        assert_eq!(to("643", "641"), None);
    }
}
