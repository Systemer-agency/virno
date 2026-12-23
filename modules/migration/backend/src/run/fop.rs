//! The balances of an organization that is a ФОП (engine/docs/help/25-migration.md «Залишки ФОП»).
//! They go into the same documents «Введення залишків» as a legal entity's, with the addition that
//! manual entry of the balances of a ФОП makes (the «Нове підприємство» wizard, `mod-fop` step
//! `fop_own_funds`), so a migrated ФОП and a manually entered one end up the same:
//!
//! * **own funds**: an individual entrepreneur keeps no balance sheet (Закон № 996-XIV, ст. 2 names
//!   only legal entities), but the auxiliary account 00 of the entrepreneur's technical ledger must
//!   end at zero (`engine.opening_account_zero`). The difference of the opening balances is the
//!   entrepreneur's own funds, Кт 401 (Дт 401 when the liabilities are larger): one row of the
//!   document, recomputed on every migration into it. A 401 from the file is not transferred;
//! * **fixed assets** are transferred as for a legal entity (the area «ОЗ і НМА» applies to a ФОП
//!   with «Є основні засоби і НМА»; their value is part of the own funds);
//! * **taxes**: the entrepreneur's own taxes and those withheld from employees share 641, 642 and
//!   651 (`taxes.yaml`);
//! * the income since 1 January is not in the balances: the hint points to «Вступні дані єдиного
//!   податку».

use chrono::{Datelike, NaiveDate};
use engine::acc;
use engine::core_docs::{AccountLine as AccountRow, OpeningBalance};
use engine::kinds::Tax;
use engine::prelude::*;

use crate::report::{MigrationNotice as N, Noticed};
use engine::typed::{FieldSet, Kind, TypedRow};

use super::Run;
use super::documents::{DocRow, DocTable, Merge, contribution};
use crate::report::{Issue, Place};

/// The account of the entrepreneur's own funds in the technical ledger. The wizard uses the same
/// one: `domain::classify` of `mod-fop` reads 40–43 and 46 as «власні кошти».
pub const OWN_FUNDS_ACCOUNT: &str = acc::SHARE_CAPITAL.code();

impl Run<'_> {
    /// Warns that the tax of a ФОП was chosen without a marker, so that the accountant checks it,
    /// once per account and value.
    pub(super) fn fop_tax_default(
        &mut self,
        place: &Place,
        from: &str,
        value: Option<&str>,
        tax: Id,
    ) {
        let name = self
            .get(Tax::CODE, &tax)
            .map(|t| t.name.clone())
            // saturate: a tax without a card shows blank
            .unwrap_or_default();
        // saturate: a blank value is left out of the text
        let shown = value.map(|v| format!(" «{v}»")).unwrap_or_default();
        let message = format!(
            "рахунок {from}{shown}: для ФОП узято податок «{name}» — на цьому рахунку бувають і власні податки підприємця, і податки за працівників; якщо це інший податок, виберіть його у відповідності рахунку {from} на кроці «Рахунки»"
        );
        if self.report.warnings.iter().any(|w| {
            w.code == engine::notice::NoticeCatalog::code(N::FopTaxDefault)
                && w.message.ends_with(&message)
        }) {
            return;
        }
        let mut w = place.notice_at(N::FopTaxDefault, message);
        w.account = Some(from.to_string());
        self.report.notice(w);
    }

    /// Writes the entrepreneur's own funds (see the module documentation): replaces the 401 rows of
    /// the opening document with one row that brings account 00 of both documents to zero. `merges`
    /// are the merged documents of the run (type, merge).
    pub(super) fn fop_own_funds(&mut self, merges: &mut [(String, Merge)]) -> Result<()> {
        let mut dr = Amount::ZERO;
        let mut cr = Amount::ZERO;
        let own = OWN_FUNDS_ACCOUNT;
        for (_, m) in merges.iter() {
            for r in &m.rows {
                for c in contribution(self, r.table, &r.key, &r.row)? {
                    if c.account.is_empty()
                        || c.account == own
                        || self.chart.get(&c.account).is_some_and(|a| a.off_balance)
                    {
                        continue;
                    }
                    dr += c.dr;
                    cr += c.cr;
                }
            }
        }
        let Some((_, opening)) = merges.iter_mut().find(|(t, _)| t == OpeningBalance::CODE) else {
            return Ok(());
        };
        let is_own = |r: &DocRow| r.table == DocTable::Accounts && r.key == own;
        let old: Vec<DocRow> = opening.rows.iter().filter(|r| is_own(r)).cloned().collect();
        opening.rows.retain(|r| !is_own(r));
        // The difference of the debits and the credits of all the accounts but its own is the own
        // funds.
        let diff = dr - cr;
        let new = (!diff.is_zero()).then(|| {
            let f = AccountRow::F;
            let mut row = Row::new();
            row.write(f.account, acc::SHARE_CAPITAL.account());
            if diff.is_positive() {
                row.write(f.cr, diff.abs());
            } else {
                row.write(f.dr, diff.abs());
            }
            DocRow::new(DocTable::Accounts, own, row, Place::default())
        });
        let net = |rows: &[DocRow]| -> Amount {
            rows.iter()
                .map(|r| {
                    // saturate(own_value): the rows were written right above by this migration
                    let line = AccountRow::read_draft(&r.row).value;
                    // saturate: a blank value in the file means none
                    line.cr.unwrap_or(Amount::ZERO) - line.dr.unwrap_or(Amount::ZERO)
                })
                .sum()
        };
        let before = net(&old);
        let after = new
            .as_ref()
            .map(|r| net(std::slice::from_ref(r)))
            // saturate: a new document has no number yet
            .unwrap_or_default();
        let same = before == after && old.len() == usize::from(new.is_some());
        let a = &mut opening.accounts;
        for list in [&mut a.added, &mut a.replaced, &mut a.kept] {
            list.retain(|k| k != own);
        }
        if let Some(r) = new {
            opening.rows.push(r);
            match (old.is_empty(), same) {
                (_, true) => a.kept.push(own.into()),
                (true, false) => a.added.push(own.into()),
                (false, false) => a.replaced.push(own.into()),
            }
        } else if !old.is_empty() {
            a.replaced.push(own.into());
        }
        if !same {
            opening.changed = true;
        }
        if let Some(file) = self.fop_file_own_funds
            && file != after
        {
            self.report.notice(Noticed::of(N::FopOwnFundsFile, Issue {
                account: Some(own.into()),
                message: format!(
                    "Сальдо рахунку 401 з файлу ({}) не перенесено: власні кошти ФОП — це різниця вступних залишків ({})",
                    side_text(file),
                    side_text(after)
                ),
                ..Default::default()
            }));
        }
        if !after.is_zero() {
            self.report.notice(Noticed::of(N::FopOwnFunds, Issue {
                account: Some(own.into()),
                message: format!(
                    "Різницю вступних залишків {} записано як власні кошти підприємця ({} 401) у документі «Введення залишків»: для ФОП це не помилка — бухгалтерський баланс ФОП не складає",
                    kernel::format_amount_ua(after.abs()),
                    if after.is_positive() { "Кт" } else { "Дт" }
                ),
                ..Default::default()
            }));
        }
        Ok(())
    }

    /// Reminds a single tax payer whose accounting starts after 1 January about the income since
    /// that date: the balances do not carry it, but the income limit (п. 291.4 ПКУ) and the return
    /// (п. 296.7 ПКУ, наростаючим підсумком) need it.
    pub(super) fn fop_income_hint(&mut self, date: NaiveDate) {
        if self.org_general || date.month() == 12 && date.day() == 31 {
            return;
        }
        // saturate: the last representable day has no next one
        let start = date.succ_opt().unwrap_or(date);
        self.report.notice(Noticed::of(N::FopIncomeYtd, Issue {
            message: format!(
                "Облік починається з {}: дохід з 1 січня {} року до цієї дати (з книги обліку доходів) і податок останньої декларації введіть документом «Вступні дані єдиного податку» (Звітність → Вступні дані єдиного податку), якщо ще не ввели — інакше ліміт доходу (п. 291.4 ПКУ) і декларація (п. 296.7 ПКУ) рахуватимуться лише з {}",
                kernel::format_date_ua(start),
                start.year(),
                kernel::format_date_ua(start)
            ),
            ..Default::default()
        }));
    }
}

/// «Кт 56 000,00» / «Дт 1 000,00» / «0,00» of a net credit amount.
fn side_text(net_cr: Amount) -> String {
    if net_cr.is_zero() {
        return "0,00".into();
    }
    format!(
        "{} {}",
        if net_cr.is_positive() { "Кт" } else { "Дт" },
        kernel::format_amount_ua(net_cr.abs())
    )
}
