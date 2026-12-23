//! Balances → rows of the documents: the account map, the subconto by kind, the
//! aggregation by (account, subconto, currency), the route by our account, VAT inside debts and
//! advances, fixed assets.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use engine::acc;
use engine::core_catalogs::EquityMovement;
use engine::core_docs::{
    AccountLine as AccountRow, CashKind, CashLine, OpeningSide, SettlementLine, StockLine,
};
use engine::kinds::CashFlowItem;
use engine::opening::{OpeningDebt, debt_vat_default};
use engine::prelude::*;

use crate::report::{MigrationNotice as N, Noticed};
use engine::typed::{Account as AccountCode, Kind, Ref, SubcontoValue, TypedRow};
use kernel::{CurAmount, GrossAmount, Rounding};

use super::Run;
use super::chart::Mapped;
use super::documents::{DocRow, DocTable, Owed, Plan, settlement_account};
use super::refs::RowCtx;
use crate::dict::dict;
use crate::model::{Level, SubcontoKind};
use crate::report::{AccountLine, Issue, Place};
use crate::sheet::{BalanceRow, Sheet};

/// The chart's subconto kinds that are not transferred (their amounts are summed into the rest of
/// the row): the cash flow items, the equity movements and «Документи розрахунків» (a kind of the
/// core without a catalog marker).
const NOT_TRANSFERRED: &[&str] = &[
    CashFlowItem::CODE,
    EquityMovement::CODE,
    "settlement_document",
];

/// The subconto values of a row by the positions of our account: the items found or created.
pub(super) type Subs = [Option<Id>; 3];

/// Where a balance of our account goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Stock,
    Cash,
    Bank,
    Customer,
    Supplier,
    AssetCost,
    AssetDepreciation,
    Accounts,
}

/// The accounts of the settlements with customers: 361, 362 and the advances received 681.
const CUSTOMER: [&str; 3] = [
    acc::DOMESTIC_CUSTOMERS.code(),
    acc::FOREIGN_CUSTOMERS.code(),
    acc::ADVANCES_RECEIVED.code(),
];
/// The accounts of the settlements with suppliers: 631, 632 and the advances issued 371.
const SUPPLIER: [&str; 3] = [
    acc::SUPPLIERS.code(),
    acc::FOREIGN_SUPPLIERS.code(),
    acc::ADVANCES_ISSUED.code(),
];

/// The position of a kind of subconto on an account.
fn position(account: &Account, kind: SubcontoKind) -> Option<usize> {
    account.subconto.iter().position(|k| k == kind.code())
}

impl Run<'_> {
    pub(super) fn route(&self, account: &Account) -> Route {
        let a = account.code.as_str();
        let has = |k: SubcontoKind| position(account, k).is_some();
        if account.quantitative
            && has(SubcontoKind::Item)
            && has(SubcontoKind::Warehouse)
            && a.starts_with('2')
        {
            Route::Stock
        } else if a.starts_with("30") && has(SubcontoKind::CashDesk) {
            Route::Cash
        } else if a.starts_with("31") && has(SubcontoKind::BankAccount) {
            Route::Bank
        } else if CUSTOMER.contains(&a) {
            Route::Customer
        } else if SUPPLIER.contains(&a) {
            Route::Supplier
        } else if has(SubcontoKind::FixedAsset)
            && (a.starts_with("10") || a.starts_with("11") || a.starts_with("12"))
        {
            Route::AssetCost
        } else if has(SubcontoKind::FixedAsset) && a.starts_with("13") {
            Route::AssetDepreciation
        } else {
            Route::Accounts
        }
    }
}

/// A row's foreign currency: its card in the database and the amount in it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct InCurrency {
    /// The card of the currency.
    card: Id,
    /// The amount in the currency (zero when the file gives none).
    amount: CurAmount,
}

/// A balance row after the account map and the resolution of its subconto.
#[derive(Debug, Clone)]
pub(super) struct Line {
    pub(super) place: Place,
    pub(super) account: String,
    /// The items by the positions of our account.
    pub(super) subs: Subs,
    /// Dr − Cr, in hryvnias.
    amount: Amount,
    qty: Option<Qty>,
    /// A currency account's foreign currency (НП(С)БО 21 п. 4–7); `None` for hryvnias.
    cur: Option<InCurrency>,
    /// Values beyond the subconto of our account (batches, documents of settlements).
    extra: bool,
}

/// Lines with the same key, summed.
#[derive(Debug, Clone)]
struct Group {
    place: Place,
    account: String,
    subs: Subs,
    amount: Amount,
    qty: Qty,
    /// The sum in the currency of the key, signed as `amount`.
    cur: Option<InCurrency>,
    rows: usize,
    extra: bool,
}

fn signed_qty(q: Option<Qty>, negative: bool) -> Qty {
    // saturate: a blank quantity in the file counts as none
    let q = q.unwrap_or(Qty::ZERO).abs();
    if negative { -q } else { q }
}

/// The sum in the currency with the sign of the hryvnia amount of its row.
fn signed_cur(c: InCurrency, negative: bool) -> InCurrency {
    let a = c.amount.abs();
    InCurrency {
        card: c.card,
        amount: if negative {
            CurAmount::new(-a.amount(), a.currency())
        } else {
            a
        },
    }
}

/// Sums the lines with the same key (our account, subconto, currency) as Dt − Cr and drops the keys
/// whose sum is zero. Currency amounts are added only within their currency.
fn aggregate(lines: Vec<Line>) -> Result<Vec<Group>> {
    let mut groups: Vec<Group> = Vec::new();
    let mut index: std::collections::HashMap<(String, Subs, Option<Id>), usize> =
        std::collections::HashMap::new();
    for l in lines {
        let negative = l.amount.is_negative();
        let cur = l.cur.map(|c| signed_cur(c, negative));
        let key = (l.account.clone(), l.subs, l.cur.map(|c| c.card));
        match index.get(&key) {
            Some(&i) => {
                let g = &mut groups[i];
                g.amount += l.amount;
                g.qty += signed_qty(l.qty, negative);
                if let (Some(sum), Some(c)) = (g.cur.as_mut(), cur) {
                    sum.amount = sum.amount.checked_add(c.amount)?;
                }
                g.rows += 1;
                g.extra |= l.extra;
            }
            None => {
                index.insert(key, groups.len());
                groups.push(Group {
                    place: l.place.clone(),
                    account: l.account.clone(),
                    subs: l.subs,
                    amount: l.amount,
                    qty: signed_qty(l.qty, negative),
                    cur,
                    rows: 1,
                    extra: l.extra,
                });
            }
        }
    }
    groups.retain(|g| !g.amount.is_zero());
    Ok(groups)
}

impl Run<'_> {
    pub(super) fn balances(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        sheets: &[Sheet],
        date: NaiveDate,
    ) -> Result<()> {
        let rows: Vec<BalanceRow> = sheets
            .iter()
            .filter(|s| s.is_balances())
            .flat_map(|s| s.balances.clone())
            .collect();
        let mut map: BTreeMap<String, AccountLine> = BTreeMap::new();
        let mut order: Vec<String> = Vec::new();
        let mut lines = Vec::new();
        for row in &rows {
            let line = self.line(ctx, row, date, &mut map, &mut order)?;
            if let Some(l) = line {
                lines.push(l);
            }
        }
        self.report.account_map = order.iter().filter_map(|k| map.remove(k)).collect();
        let groups = aggregate(lines)?;
        let mut plan = self.plan(ctx, &groups, date)?;
        // The data from 1 January (the turnovers of classes 7–9, the cash flows, the changes of
        // equity) go into one document, «Обороти до початку обліку».
        let turnovers = self.turnover_rows(ctx, sheets, date)?;
        let with_turnovers = !turnovers.is_empty() || self.turnovers_entered(ctx, date)?;
        plan.pre_start = turnovers;
        plan.pre_start
            .extend(self.cash_flow_rows(ctx, sheets, date, with_turnovers)?);
        plan.pre_start.extend(self.equity_rows(sheets, date)?);
        self.write_documents(ctx, plan, date)
    }

    /// One balance row: the account map, the checks, the subconto values (also one side of a
    /// row of the turnovers, `run/turnovers.rs`).
    pub(super) fn line(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        row: &BalanceRow,
        date: NaiveDate,
        map: &mut BTreeMap<String, AccountLine>,
        order: &mut Vec<String>,
    ) -> Result<Option<Line>> {
        let place = Place {
            file: row.file.clone(),
            sheet: row.sheet,
            row: row.row,
        };
        let mapped = self.map_account(&row.account);
        let from = row.account.clone();
        // The accountant's mapping is kept as given; otherwise a tax moves to its settlement
        // account.
        let by_user = matches!(&mapped, Mapped::To(_, "user"));
        if !map.contains_key(&from) {
            order.push(from.clone());
            let (mut to, mut rule) = match &mapped {
                Mapped::To(a, r) => (Some(a.clone()), *r),
                Mapped::Skip => (None, "skip"),
                Mapped::Error(..) => (None, "error"),
            };
            let tax = match &mapped {
                Mapped::To(a, _)
                    if self
                        .chart
                        .get(a)
                        .is_some_and(|acc| position(acc, SubcontoKind::Tax).is_some()) =>
                {
                    self.account_tax(&from, row.account_name.as_deref())
                }
                Mapped::To(..) | Mapped::Skip | Mapped::Error(..) => None,
            };
            if let (Some(t), Mapped::To(a, _)) = (&tax, &mapped)
                && !by_user
                && let Some(id) = self.ref_tax(&ctx.read(), t)?
                && let Some(settlement) = self.tax_settlement(&id, a)?
            {
                to = Some(settlement.account);
                rule = "tax";
            }
            map.insert(
                from.clone(),
                AccountLine {
                    from: from.clone(),
                    from_name: row.account_name.clone(),
                    to,
                    rule: rule.to_string(),
                    sub: tax.map(|t| {
                        let mut sub = Row::new();
                        sub.insert(SubcontoKind::Tax.code().to_string(), json!(t));
                        Value::Object(sub)
                    }),
                    dr: Amount::ZERO,
                    cr: Amount::ZERO,
                },
            );
        }
        if let Some(m) = map.get_mut(&from) {
            m.dr += row.dr;
            m.cr += row.cr;
        }
        let to = match mapped {
            Mapped::Skip => return Ok(None),
            Mapped::Error(code, text) => {
                let mut i = place.at(code, text);
                i.account = Some(from);
                self.report.error(i);
                return Ok(None);
            }
            Mapped::To(a, _) => a,
        };
        let amount = row.dr - row.cr;
        if amount.is_zero() {
            return Ok(None);
        }
        let Some(account) = self.chart.get(&to).cloned() else {
            return Ok(None);
        };
        let route = self.route(&account);
        let err = |code: &str, text: String| {
            let mut i = place.at(code, text);
            i.account = Some(to.clone());
            i
        };
        // The subconto values by kind.
        let kinds = &account.subconto;
        let mut placed: [Option<String>; 3] = [None, None, None];
        let mut extra = false;
        let mut currency_text = row.currency.clone();
        let mut dropped_warn = false;
        match &row.kinds {
            Some(file_kinds) => {
                for (i, v) in row.subs.iter().enumerate() {
                    let Some(v) = v else { continue };
                    match file_kinds.get(i).copied().flatten() {
                        Some(Level::Currency) => {
                            if currency_text.is_none() {
                                currency_text = Some(v.clone());
                            }
                        }
                        Some(Level::Drop) | None => {}
                        Some(Level::Batch) => extra = true,
                        // «Документи розрахунків»: summed, with a warning
                        Some(Level::DropWarn) => {
                            extra = true;
                            dropped_warn = true;
                        }
                        Some(Level::Kind(k)) => match position(&account, k) {
                            Some(j) if j < 3 => placed[j] = Some(v.clone()),
                            _ => {
                                extra = true;
                                dropped_warn = true;
                            }
                        },
                    }
                }
            }
            None => {
                for (i, v) in row.subs.iter().enumerate() {
                    let Some(v) = v else { continue };
                    if i < kinds.len().min(3) {
                        placed[i] = Some(v.clone());
                    } else {
                        extra = true;
                        dropped_warn = true;
                    }
                }
            }
        }
        if dropped_warn && route != Route::Stock && !self.report.warned(N::LevelDropped, Some(&to))
        {
            let mut w = place.notice_at(N::LevelDropped,
                format!(
                    "рахунок {to} нашого плану не має такої аналітики (наприклад, «Документи розрахунків») — суми за ним додано"
                ),
            );
            w.account = Some(to.clone());
            self.report.notice(w);
        }
        // checks of the row
        if route == Route::Stock && row.qty.is_none() {
            self.report.error(err(
                "missing_qty",
                format!(
                    "рахунок {to} веде кількісний облік — вкажіть кількість (колонка «Кількість»)"
                ),
            ));
            return Ok(None);
        }
        let foreign_only = dict().foreign_currency_accounts.contains(&to);
        let currency: Option<Id> = match currency_text
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
        {
            Some(c) => match self.currency(&ctx.read(), c)? {
                Ok(id) => id,
                Err(()) => {
                    self.report
                        .error(err("currency_unknown", format!("невідома валюта «{c}»")));
                    return Ok(None);
                }
            },
            None => None,
        };
        if foreign_only && (currency.is_none() || row.cur_amount.is_none()) {
            self.report.error(err(
                "missing_currency",
                format!("рахунок {to} веде валютний облік — вкажіть валюту і суму у валюті"),
            ));
            return Ok(None);
        }
        let currency = currency.filter(|_| account.currency || foreign_only);
        // The amount in the row's currency; the hryvnias stay those of the file.
        let cur = currency.map(|card| {
            let code = self.currency_of(Some(&card));
            InCurrency {
                card,
                amount: row
                    .cur_amount
                    // saturate: a row without a currency amount has none in its currency
                    .map_or(CurAmount::zero(code), |c| c.in_currency(code)),
            }
        });
        if let Some(c) = cur.filter(|_| row.cur_amount.is_some()) {
            let code = c.amount.currency();
            if let Some(rate) = ctx.rates().opt(code, date)? {
                let expected = rate.convert(c.amount.abs())?;
                // A one-kopeck rounding difference in the file does not count.
                if (expected - amount.abs()).abs() > Amount::from_scaled(1) {
                    self.report.notice(Noticed::of(N::RateMismatch, err(
                        "",
                        format!(
                            "{} {code} за курсом НБУ {} на {} — {}, у файлі {} (НП(С)БО 21 п. 5–7); сума в гривні взята з файлу",
                            kernel::format_amount_ua(c.amount.abs().amount()),
                            rate.rate(),
                            kernel::format_date_ua(date),
                            kernel::format_amount_ua(expected),
                            kernel::format_amount_ua(amount.abs())
                        ),
                    )));
                }
            }
        }
        // the values → objects
        let rc = RowCtx {
            place: &place,
            account: &to,
            currency,
        };
        let mut subs: Subs = [None; 3];
        let mut cp: Option<Id> = None;
        // The settlement account of the row's tax, if it is not `to`: the analytics are the same,
        // so the values placed for `to` still apply.
        let mut moved: Option<String> = None;
        for (j, kind) in kinds.iter().enumerate().take(3) {
            let value = placed[j].as_deref();
            let r = match SubcontoKind::parse(kind) {
                Some(SubcontoKind::Counterparty) => match value {
                    Some(v) => match self.ref_counterparty(ctx, &rc, v)? {
                        Ok(id) => {
                            cp = Some(id);
                            Some(id)
                        }
                        Err(e) => {
                            self.report.error(e);
                            return Ok(None);
                        }
                    },
                    None if matches!(route, Route::Customer | Route::Supplier) => {
                        self.report.error(err(
                            "not_found",
                            format!(
                                "рахунок {to}: не вказано контрагента (аналітика «Контрагенти»)"
                            ),
                        ));
                        return Ok(None);
                    }
                    None => None,
                },
                Some(SubcontoKind::Contract) => match cp {
                    Some(c) => match self.ref_contract(ctx, &rc, &c, value)? {
                        Ok(id) => Some(id),
                        Err(e) => {
                            self.report.error(e);
                            return Ok(None);
                        }
                    },
                    None => None,
                },
                Some(SubcontoKind::Item) => match value {
                    Some(v) => match self.ref_item(ctx, &rc, v)? {
                        Ok(id) => Some(id),
                        Err(e) => {
                            self.report.error(e);
                            return Ok(None);
                        }
                    },
                    None if route == Route::Stock => {
                        self.report
                            .error(err("not_found", "не вказано номенклатуру".to_string()));
                        return Ok(None);
                    }
                    None => None,
                },
                Some(SubcontoKind::Warehouse) => match value {
                    Some(v) => match self.ref_warehouse(ctx, &rc, v)? {
                        Ok(id) => Some(id),
                        Err(e) => {
                            self.report.error(e);
                            return Ok(None);
                        }
                    },
                    None if route == Route::Stock => {
                        self.report
                            .error(err("not_found", "не вказано склад".to_string()));
                        return Ok(None);
                    }
                    None => None,
                },
                Some(SubcontoKind::FixedAsset) => match value {
                    Some(v) => match self.ref_asset(&ctx.read(), &rc, v)? {
                        Ok(id) => Some(id),
                        Err(e) => {
                            self.report.error(e);
                            return Ok(None);
                        }
                    },
                    None if matches!(route, Route::AssetCost | Route::AssetDepreciation) => {
                        self.report.error(err(
                            "asset_card_missing",
                            "не вказано необоротний актив (аналітика «Основні засоби»)".to_string(),
                        ));
                        return Ok(None);
                    }
                    None => None,
                },
                Some(SubcontoKind::Employee) => match value {
                    Some(v) => match self.ref_employee(&ctx.read(), &rc, v)? {
                        Ok(id) => Some(id),
                        Err(e) => {
                            self.report.error(e);
                            return Ok(None);
                        }
                    },
                    None => None,
                },
                Some(SubcontoKind::BankAccount) => {
                    if value.is_none() && route != Route::Bank {
                        None
                    } else {
                        match self.ref_bank_account(ctx, &rc, value)? {
                            Ok(id) => Some(id),
                            Err(e) => {
                                self.report.error(e);
                                return Ok(None);
                            }
                        }
                    }
                }
                Some(SubcontoKind::CashDesk) => {
                    if value.is_none() && route != Route::Cash {
                        None
                    } else {
                        match self.ref_cash_desk(ctx, &rc, value)? {
                            Ok(id) => Some(id),
                            Err(e) => {
                                self.report.error(e);
                                return Ok(None);
                            }
                        }
                    }
                }
                Some(SubcontoKind::Tax) => {
                    let Some(found) = self.tax_of(&from, value, row.account_name.as_deref()) else {
                        let i = self.tax_unknown(&place, &from, &to, row.account_name.as_deref());
                        self.report.error(i);
                        return Ok(None);
                    };
                    match self.ref_tax(&ctx.read(), &found.code)? {
                        Some(id) => {
                            if found.by_default {
                                self.fop_tax_default(&place, &from, value, id);
                            }
                            if let Some(settlement) = self.tax_settlement(&id, &to)? {
                                if by_user {
                                    let i =
                                        self.tax_account_refused(&place, &from, &to, &settlement);
                                    self.report.error(i);
                                    return Ok(None);
                                } else {
                                    self.tax_account_moved(&place, &from, &settlement);
                                    moved = Some(settlement.account);
                                }
                            }
                            Some(id)
                        }
                        None => {
                            let i =
                                self.tax_unknown(&place, &from, &to, row.account_name.as_deref());
                            self.report.error(i);
                            return Ok(None);
                        }
                    }
                }
                // The items of a catalog by name or code: expense and income items, divisions, the
                // kinds of the modules.
                Some(
                    SubcontoKind::ExpenseItem | SubcontoKind::IncomeItem | SubcontoKind::Division,
                ) => match value {
                    Some(v) => self.ref_plain(&ctx.read(), kind, v)?,
                    None => None,
                },
                // «Вид залишку ПДВ» by the sub-account of BAS the balance came
                // from (6431 / 6432 / …), before it collapsed into 643
                None if kind == engine::vat::balance_kind::VAT_BALANCE_KIND => {
                    self.vat643_kind(&ctx.read(), &from, &place, value, amount, subs[1])?
                }
                None if NOT_TRANSFERRED.contains(&kind.as_str()) => None,
                None => match value {
                    Some(v) => self.ref_plain(&ctx.read(), kind, v)?,
                    None => None,
                },
            };
            subs[j] = r;
        }
        // The row moved to the settlement account of its tax.
        let account = match moved {
            Some(settlement) => settlement,
            None => to,
        };
        Ok(Some(Line {
            place,
            account,
            subs,
            amount,
            qty: row.qty,
            cur,
            extra,
        }))
    }

    /// The kind of a 643 balance. If the file value names a kind (a file prepared for the program),
    /// that kind. Otherwise it follows the BAS sub-account: 6432 on the debit is «зменшення, що
    /// чекає реєстрації РК» (in BAS, a tax invoice without an event document or a return without
    /// «Додаток 2»; the accountant confirms it); 6433–6435 are normally zero, so they get «не
    /// визначено» with a warning; 6431 and 643 itself get the typical kind of opening balances
    /// («ПДВ авансу», or «товари в комісіонера» for a contract with a commission agent,
    /// `balance_kind::default_kind`). The names of the BAS sub-accounts come from secondary sources
    /// **(unverified)**; the credit of 6432 is an open question, not a kind.
    fn vat643_kind(
        &mut self,
        ctx: &ReadCtx<'_>,
        from: &str,
        place: &Place,
        value: Option<&str>,
        amount: Amount,
        contract: Option<Id>,
    ) -> Result<Option<Id>> {
        use engine::vat::balance_kind::{Kind643, VAT_BALANCE_KIND, default_kind, kind_ref};
        if let Some(v) = value
            && let Some(id) = self.ref_plain(ctx, VAT_BALANCE_KIND, v)?
        {
            return Ok(Some(id));
        }
        let code = from.replace('.', "");
        let bas_kind = crate::dict::dict().vat_643_kind(&code);
        let (kind, text) = if bas_kind == Some(Kind643::PendingAdjustment) && amount.is_positive() {
            (
                Kind643::PendingAdjustment,
                format!(
                    "дебетове сальдо {from} перенесено на 643 з видом «Зменшення, що чекає реєстрації РК»: у BAS це ПДВ повернення або зменшення ціни без зареєстрованого розрахунку коригування — підтвердіть це після реєстрації РК"
                ),
            )
        } else if bas_kind == Some(Kind643::Undefined) {
            (
                Kind643::Undefined,
                format!(
                    "сальдо {from} перенесено на 643 з видом «Не визначено»: у BAS цей субрахунок зазвичай нульовий — визначте, що це за залишок, і перенесіть його ручною операцією Дт 643 <вид> Кт 643 «Не визначено»"
                ),
            )
        } else {
            let kind = default_kind(
                ctx,
                !amount.is_negative(),
                engine::core_docs::OPENING_ACCOUNT,
                contract.as_ref(),
            )?;
            return Ok(Some(kind_ref(ctx, kind)?.id()));
        };
        let mut w = place.notice_at(N::Vat643Kind, text);
        w.account = Some(from.to_string());
        self.report.notice(w);
        Ok(Some(kind_ref(ctx, kind)?.id()))
    }

    /// Routes the groups into rows of the two documents.
    fn plan(&mut self, ctx: &mut WriteCtx<'_>, groups: &[Group], date: NaiveDate) -> Result<Plan> {
        let mut plan = Plan::default();
        // VAT of advances: Dt 643 / Ct 644 of the same counterparty and contract. A 643 balance of
        // a kind other than «ПДВ авансу» is not the VAT of an advance (644 has no kind).
        let advance_kind = Some(
            engine::vat::balance_kind::kind_ref(&ctx.read(), engine::vat::Kind643::Advance)?.id(),
        );
        let of_advance = |g: &Group| g.subs[2].is_none() || g.subs[2] == advance_kind;
        let vat_of = |acc: &str, cp: Option<Id>, contract: Option<Id>, negative: bool| {
            groups
                .iter()
                .find(|g| {
                    g.account == acc
                        && g.subs[0] == cp
                        && g.subs[1] == contract
                        && of_advance(g)
                        && g.cur.is_none()
                        && g.amount.is_negative() == negative
                })
                .map(|g| g.amount.abs())
        };
        let (advance_vat, credit_vat) = (acc::TAX_LIABILITIES.code(), acc::TAX_CREDIT.code());
        let mut used_vat: Vec<(&str, Option<Id>, Option<Id>)> = Vec::new();
        // The basic rate on the date of the balances (the row «основна» of the list `vat_rates`).
        let vat_rate = engine::vat::VatRates::on(&ctx.read(), date)?.standard_percent()?;
        for g in groups {
            let Some(account) = self.chart.get(&g.account).cloned() else {
                continue;
            };
            let route = self.route(&account);
            let negative = g.amount.is_negative();
            let abs = g.amount.abs();
            let our_account = AccountCode::new(g.account.clone());
            match route {
                Route::Stock => {
                    if negative {
                        let mut i = g.place.at(
                            "negative_stock",
                            format!(
                                "кредитове (від'ємне) сальдо запасів на рахунку {} не переноситься — виправте залишок у BAS",
                                g.account
                            ),
                        );
                        i.account = Some(g.account.clone());
                        self.report.error(i);
                        continue;
                    }
                    self.area_profile_hint(HiddenArea::Stock, AreaHintAt::Place(&g.place));
                    // saturate: the map of the account names its subconto of the item; an account without one has it first
                    let item_pos = position(&account, SubcontoKind::Item).unwrap_or(0);
                    // saturate: the map of the account names its subconto of the warehouse; an account without one has it second
                    let wh_pos = position(&account, SubcontoKind::Warehouse).unwrap_or(1);
                    if g.rows > 1 && g.extra {
                        let item = self.name_of(g.subs[item_pos]);
                        let wh = self.name_of(g.subs[wh_pos]);
                        let price = abs
                            .unit_price(g.qty.abs())
                            .map(|p| p.to_string())
                            // saturate: a zero quantity has no price
                            .unwrap_or_default();
                        let mut w = g.place.notice_at(N::BatchesMerged,
                            format!(
                                "{} партії «{item}» на складі «{wh}» зведено в одну: {} на {}, {} за одиницю — далі ФІФО рахує від середньої ціни залишку",
                                g.rows,
                                g.qty.abs(),
                                kernel::format_amount_ua(abs),
                                price.replace('.', ",")
                            ),
                        );
                        w.account = Some(g.account.clone());
                        self.report.notice(w);
                    }
                    let f = StockLine::F;
                    let mut row = Row::new();
                    row.write_opt(f.warehouse, g.subs[wh_pos].map(Ref::new));
                    row.write_opt(f.item, g.subs[item_pos].map(Ref::new));
                    row.write(f.qty, g.qty.abs());
                    row.write(f.amount, abs);
                    row.write_opt(f.account, Some(our_account));
                    plan.opening.push(DocRow::new(
                        DocTable::Stock,
                        &g.account,
                        row,
                        g.place.clone(),
                    ));
                }
                Route::Cash | Route::Bank if !negative => {
                    let f = CashLine::F;
                    let (kind, holder) = if route == Route::Bank {
                        (CashKind::Bank, SubcontoKind::BankAccount)
                    } else {
                        (CashKind::Cash, SubcontoKind::CashDesk)
                    };
                    // saturate: the map of the account names the subconto of the holder; an account without one has it first
                    let pos = position(&account, holder).unwrap_or(0);
                    let mut row = Row::new();
                    row.write(f.kind, kind);
                    row.write(f.amount, abs);
                    row.write_opt(f.account, Some(our_account));
                    match kind {
                        CashKind::Bank => row.write_opt(f.bank_account, g.subs[pos].map(Ref::new)),
                        CashKind::Cash => row.write_opt(f.cash_desk, g.subs[pos].map(Ref::new)),
                    }
                    if let Some(c) = g.cur {
                        row.write(f.currency, Ref::new(c.card));
                        row.write_cur_opt(f.cur_amount, Some(c.amount.abs()));
                    }
                    plan.opening.push(DocRow::new(
                        DocTable::Cash,
                        &g.account,
                        row,
                        g.place.clone(),
                    ));
                }
                Route::Customer | Route::Supplier => {
                    let side = if route == Route::Customer {
                        OpeningSide::Customer
                    } else {
                        OpeningSide::Supplier
                    };
                    // A debt is Dt for a customer and Ct for a supplier; an advance or overpayment
                    // is the opposite side.
                    let owed = match (side, negative) {
                        (OpeningSide::Customer, false) | (OpeningSide::Supplier, true) => {
                            Owed::Debt
                        }
                        (OpeningSide::Customer, true) | (OpeningSide::Supplier, false) => {
                            Owed::Advance
                        }
                    };
                    let amount = if owed == Owed::Debt { abs } else { -abs };
                    let contract = g.subs[1];
                    let Some(cp) = g.subs[0] else {
                        continue;
                    };
                    let currency = g.cur.map(|c| c.card);
                    let vat = if !self.org_vat_payer {
                        Amount::ZERO
                    } else if owed == Owed::Debt {
                        debt_vat_default(
                            &ctx.read(),
                            &OpeningDebt {
                                org_vat_payer: self.org_vat_payer,
                                counterparty: &cp,
                                contract: contract.as_ref(),
                                side: side.code(),
                                currency: currency.as_ref(),
                                amount: abs,
                                on: date,
                            },
                        )?
                    } else if side == OpeningSide::Customer {
                        // An advance received: its VAT is the Dt 643 of the same contract (ПКУ
                        // п. 187.1).
                        let v = vat_of(advance_vat, g.subs[0], g.subs[1], false)
                            // saturate: an advance VAT missing from the file counts as zero
                            .unwrap_or(Amount::ZERO);
                        if !v.is_zero() {
                            used_vat.push((advance_vat, g.subs[0], g.subs[1]));
                            // The VAT inside the advance at the standard rate, to the kopeck (п. 4
                            // абз. 2 Порядку № 1307).
                            let expected = GrossAmount::from_amount(abs)
                                .split_vat(vat_rate, Rounding::Kopeck)
                                .vat();
                            if v != expected {
                                let mut w = g.place.notice_at(N::AdvanceVatMismatch,
                                    format!(
                                        "ПДВ з авансу {} (сальдо 643) не дорівнює {} × 20/120 = {} (ПКУ п. 187.1)",
                                        kernel::format_amount_ua(v),
                                        kernel::format_amount_ua(abs),
                                        kernel::format_amount_ua(expected)
                                    ),
                                );
                                w.account = Some(g.account.clone());
                                self.report.notice(w);
                            }
                        }
                        v
                    } else {
                        // The advance paid: VAT = Ct 644 (the tax credit of a registered tax
                        // invoice, ПКУ п. 198.6).
                        let v =
                            // saturate: a VAT credit missing from the file counts as zero
                            vat_of(credit_vat, g.subs[0], g.subs[1], true).unwrap_or(Amount::ZERO);
                        if !v.is_zero() {
                            used_vat.push((credit_vat, g.subs[0], g.subs[1]));
                        }
                        v
                    };
                    // «Введення залишків» picks the default account by the counterparty, not the
                    // currency: 362 / 632 for a nonresident, 361 / 631 for a domestic party, even
                    // in a foreign currency. Any other account is stored explicitly.
                    let party = engine::settlements::foreign_accounts(&ctx.read(), &cp)?;
                    let default_account = settlement_account(side, owed, party);
                    let f = SettlementLine::F;
                    let mut row = Row::new();
                    row.write(f.counterparty, Ref::new(cp));
                    row.write(f.side, side);
                    row.write(f.amount, amount);
                    row.write(f.vat_amount, vat);
                    row.write_opt(f.contract, contract.map(Ref::new));
                    if let Some(c) = g.cur {
                        row.write(f.currency, Ref::new(c.card));
                        let cur = signed_cur(c, amount.is_negative()).amount;
                        row.write_cur_opt(f.cur_amount, Some(cur));
                    }
                    if g.account != default_account {
                        row.write_opt(f.account, Some(our_account));
                    }
                    plan.opening.push(DocRow::new(
                        DocTable::Settlements,
                        &g.account,
                        row,
                        g.place.clone(),
                    ));
                }
                Route::AssetCost | Route::AssetDepreciation => {
                    self.area_profile_hint(HiddenArea::Assets, AreaHintAt::Place(&g.place));
                    // saturate: the map of the account names the subconto of the asset; an account without one has it first
                    let pos = position(&account, SubcontoKind::FixedAsset).unwrap_or(0);
                    let Some(asset) = g.subs[pos] else {
                        continue;
                    };
                    let e = plan.assets.entry(asset).or_default();
                    if route == Route::AssetCost {
                        e.cost += g.amount;
                        e.cost_place.get_or_insert(g.place.clone());
                    } else {
                        e.accumulated += -g.amount;
                        e.acc_place.get_or_insert(g.place.clone());
                    }
                }
                // The own funds of a ФОП are the difference of the balances (run/fop.rs).
                Route::Cash | Route::Bank | Route::Accounts
                    if self.org_fop() && g.account == super::fop::OWN_FUNDS_ACCOUNT =>
                {
                    // saturate: a blank amount of own funds in the file counts as zero
                    let net = self.fop_file_own_funds.unwrap_or(Amount::ZERO) - g.amount;
                    self.fop_file_own_funds = Some(net);
                }
                // A credit balance of money and every other account go to «Залишки по рахунках».
                Route::Cash | Route::Bank | Route::Accounts => {
                    let f = AccountRow::F;
                    let mut row = Row::new();
                    row.write(f.account, our_account);
                    for (field, s) in [f.sub1, f.sub2, f.sub3].into_iter().zip(g.subs) {
                        row.write_opt(field, s.map(SubcontoValue::Ref));
                    }
                    if negative {
                        row.write(f.cr, abs);
                    } else {
                        row.write(f.dr, abs);
                    }
                    if !g.qty.is_zero() {
                        row.write_opt(f.qty, Some(g.qty.abs()));
                    }
                    if let Some(c) = g.cur {
                        row.write(f.currency, Ref::new(c.card));
                        row.write_cur_opt(f.cur_amount, Some(c.amount.abs()));
                    }
                    if g.account == credit_vat && !negative {
                        let mut w = g.place.notice_at(N::VatUnconfirmed,
                            "дебетове сальдо 644 (податковий кредит без зареєстрованої ПН) перенесено як є — перевірте його після реєстрації ПН",
                        );
                        w.account = Some(credit_vat.into());
                        self.report.notice(w);
                    }
                    plan.opening.push(DocRow::new(
                        DocTable::Accounts,
                        &g.account,
                        row,
                        g.place.clone(),
                    ));
                }
            }
        }
        // Warns about a 643 balance with no advance received on the same contract.
        for g in groups
            .iter()
            .filter(|g| g.account == advance_vat && !g.amount.is_negative() && of_advance(g))
        {
            if !used_vat
                .iter()
                .any(|(a, c, k)| *a == advance_vat && *c == g.subs[0] && *k == g.subs[1])
            {
                let mut w = g.place.notice_at(
                    N::VatWithoutAdvance,
                    "сальдо 643 без авансу одержаного (681) того самого договору — перенесено як є",
                );
                w.account = Some(advance_vat.into());
                self.report.notice(w);
            }
        }
        self.asset_rows(&mut plan);
        Ok(plan)
    }

    /// Balances or a list of an area that the organization's profile switches off are transferred,
    /// but the section of the area is hidden: the accountant switches the flag on in the card. The
    /// flag is read from the card's profile with the defaults for the kind of person
    /// (`engine::tax_profile::complete_profile`): stock is «так» for a card without the key; the
    /// fixed assets are «ні» for a ФОП (the area is a ФОП's too, by the flag), so a ФОП who
    /// migrates fixed assets from BAS learns why «ОЗ і НМА» stays hidden.
    pub(super) fn area_profile_hint(&mut self, area: HiddenArea, at: AreaHintAt<'_>) {
        let (code, text) = area.warning();
        if self.org_profile.flag(area.flag().code()) || self.report.warned(code, None) {
            return;
        }
        let w = match at {
            AreaHintAt::Place(place) => place.notice_at(code, text),
            AreaHintAt::File(file) => Noticed::of(
                code,
                Issue {
                    file: Some(file.to_string()),
                    message: text.into(),
                    ..Default::default()
                },
            ),
        };
        self.report.notice(w);
    }

    fn name_of(&self, id: Option<Id>) -> String {
        let Some(id) = id else {
            return String::new();
        };
        self.cache
            .values()
            .flat_map(|v| v.iter())
            .find(|i| i.id == id)
            .map(|i| i.name.clone())
            // saturate: a key not seen yet has none in the cache
            .unwrap_or_default()
    }

    /// Rows of `assets.opening`: amounts from the balances of 10x–13x or from the list.
    fn asset_rows(&mut self, plan: &mut Plan) {
        let mut ids: Vec<Id> = plan.assets.keys().copied().collect();
        for id in self.assets.keys() {
            if !ids.contains(id) {
                ids.push(*id);
            }
        }
        let has_balances = !plan.assets.is_empty();
        let mut tax_default = false;
        for id in ids {
            let info = self.assets.get(&id).cloned();
            let from_balances = plan.assets.get(&id).cloned();
            let name = self.name_of(Some(id));
            let place = from_balances
                .as_ref()
                .and_then(|b| b.cost_place.clone().or(b.acc_place.clone()))
                .or_else(|| info.as_ref().map(|i| i.place.clone()))
                // saturate: a place not in the balances has none
                .unwrap_or_default();
            let (cost, accumulated) = match (&from_balances, &info) {
                (Some(b), Some(i)) => {
                    for (given, actual, what) in [
                        (i.cost, b.cost, "первісна вартість"),
                        (i.accumulated, b.accumulated, "знос"),
                    ] {
                        if let Some(g) = given
                            && g != actual
                        {
                            self.report.error(i.place.at(
                                "asset_amount_mismatch",
                                format!(
                                    "«{name}»: {what} у списку ОЗ {} не дорівнює сальдо {}",
                                    kernel::format_amount_ua(g),
                                    kernel::format_amount_ua(actual)
                                ),
                            ));
                        }
                    }
                    (b.cost, b.accumulated)
                }
                (Some(b), None) => (b.cost, b.accumulated),
                (None, Some(i)) if !has_balances => (
                    // saturate: a blank cost in the file counts as zero
                    i.cost.unwrap_or(Amount::ZERO),
                    // saturate: a blank accumulated depreciation in the file counts as zero
                    i.accumulated.unwrap_or(Amount::ZERO),
                ),
                _ => (Amount::ZERO, Amount::ZERO),
            };
            if cost.is_zero() {
                if info.is_some() {
                    self.report.notice(place.notice_at(N::AssetWithoutBalance,
                        format!("«{name}»: залишку первісної вартості немає — картку створено, у введення залишків ОЗ не включено"),
                    ));
                }
                continue;
            }
            let Some(commissioned) = info.as_ref().and_then(|i| i.commissioned_on) else {
                self.report.error(place.at(
                    "asset_card_missing",
                    format!("необоротний актив «{name}»: невідома дата введення в експлуатацію — додайте файл зі списком ОЗ (дата введення, строк, метод)"),
                ));
                continue;
            };
            // If the file gives no accumulated tax depreciation, it stays empty, and «Введення
            // залишків необоротних активів» fills it by its own rule: the accounting one when the
            // tax estimates match the accounting ones, otherwise the planned one by the tax
            // estimates, with a warning. The document and the import share this rule; whether to
            // block the row for a payer of the differences is an open question.
            let (tax_cost, tax_acc) = match &info {
                Some(i) if i.tax_cost.is_some() || i.tax_accumulated.is_some() => {
                    if i.tax_accumulated.is_none() {
                        tax_default = true;
                    }
                    // saturate: a blank tax cost takes the accounting one (the hint of the field)
                    (i.tax_cost.unwrap_or(cost), i.tax_accumulated)
                }
                _ => {
                    tax_default = true;
                    (cost, None)
                }
            };
            // A row of the document of the assets module (`Cap::AssetOpening`): its fields are that
            // module's data (`documents::asset_row`).
            use super::documents::asset_row as ar;
            let mut row = Row::new();
            row.insert(ar::ASSET.into(), json!(id));
            row.insert(ar::COMMISSIONED_ON.into(), json!(commissioned));
            row.insert(ar::COST.into(), json!(cost));
            row.insert(ar::ACCUMULATED.into(), json!(accumulated));
            row.insert(ar::TAX_COST.into(), json!(tax_cost));
            if let Some(v) = tax_acc {
                row.insert(ar::TAX_ACCUMULATED.into(), json!(v));
            }
            // The limits of п. 138.2 абз. 4, 5 ПКУ before the balances.
            for (key, v) in [
                (
                    ar::PRIOR_WRITEDOWNS,
                    info.as_ref().and_then(|i| i.prior_writedowns),
                ),
                (
                    ar::PRIOR_IMPAIRMENT,
                    info.as_ref().and_then(|i| i.prior_impairment),
                ),
            ] {
                if let Some(v) = v.filter(|v| !v.is_zero()) {
                    row.insert(key.into(), json!(v));
                }
            }
            plan.opening_assets
                .push(DocRow::new(DocTable::Assets, &id.to_string(), row, place));
        }
        if tax_default {
            self.report.notice(Noticed::of(N::TaxAmountsDefault, Issue {
                message: "накопичена податкова амортизація у файлах не задана — у введенні залишків ОЗ вона дорівнює бухгалтерському зносу, коли податкові вартість, метод, строк і ліквідаційна вартість картки ті самі, інакше — плановій за податковим строком картки (перевірте, якщо в BAS вона відрізнялася)".into(),
                ..Default::default()
            }));
        }
    }

    /// The controls that do not block the migration.
    pub(super) fn controls(
        &mut self,
        ctx: &ReadCtx<'_>,
        date: NaiveDate,
        ours: &[Id],
    ) -> Result<()> {
        let (dr, cr) = (self.report.balances.dr, self.report.balances.cr);
        if dr != cr {
            let diff = dr - cr;
            self.report.notice(Noticed::of(N::Unbalanced, Issue {
                message: format!(
                    "Залишки не збалансовані: Дт {}, Кт {}, різниця Дт − Кт {} — на рахунку 00 лишиться сальдо (часткове перенесення — нормальна ситуація)",
                    kernel::format_amount_ua(dr),
                    kernel::format_amount_ua(cr),
                    kernel::format_amount_ua(diff)
                ),
                ..Default::default()
            }));
        }
        let others = ctx.all_documents(&DocFilter {
            org: Some(self.org_id),
            types: Some(super::documents::opening_types(ctx.app())),
            from: Some(date),
            to: Some(date),
            status: Some(DocStatus::Posted),
            ..Default::default()
        })?;
        for d in others.iter().filter(|d| !ours.contains(&d.id)) {
            self.report.notice(Noticed::of(N::OpeningExists, Issue {
                message: format!(
                    "В організації вже є проведений документ «{}» {} від {} — перевірте, чи залишки не задвоюються",
                    if d.doc_type == engine::core_docs::OpeningBalance::CODE {
                        "Введення залишків"
                    } else {
                        "Введення залишків необоротних активів"
                    },
                    d.number,
                    kernel::format_date_ua(d.date)
                ),
                ..Default::default()
            }));
        }
        // The counts of filtered lists are capped at «понад 10 000».
        let before = ctx
            .documents_page(&DocFilter {
                org: Some(self.org_id),
                to: Some(date),
                status: Some(DocStatus::Posted),
                limit: Some(1),
                ..Default::default()
            })?
            .total;
        let openings = ctx
            .documents_page(&DocFilter {
                org: Some(self.org_id),
                types: Some(super::documents::opening_types(ctx.app())),
                to: Some(date),
                status: Some(DocStatus::Posted),
                limit: Some(1),
                ..Default::default()
            })?
            .total;
        let more = if before.is_exact() { "" } else { "понад " };
        let n = i64::try_from(before.count().saturating_sub(openings.count()))
            .map_err(|e| Error::internal(e.to_string()))?;
        if n > 0 {
            self.report.notice(Noticed::of(N::DocumentsBefore, Issue {
                message: format!(
                    "В організації є {more}{} до {} включно — залишки на цю дату вже можуть їх враховувати",
                    kernel::words::counted(
                        n,
                        [
                            "проведений документ, датований",
                            "проведені документи, датовані",
                            "проведених документів, датованих"
                        ]
                    ),
                    kernel::format_date_ua(date)
                ),
                ..Default::default()
            }));
        }
        Ok(())
    }

    /// `class_7_9`: a balance of the accounts 70–98 on the end of a year (they are closed on 79).
    pub(super) fn class_7_9(&mut self, rows: &[DocRow], date: NaiveDate) {
        if !(date.month() == 12 && date.day() == 31) {
            return;
        }
        for r in rows {
            if r.table == DocTable::Accounts
                && matches!(r.key.chars().next(), Some('7' | '8' | '9'))
            {
                let mut w = r.place.notice_at(N::Class79,
                    format!(
                        "сальдо рахунку {} на кінець року — рахунки 70–98 наприкінці року закриваються на 79; перевірте закриття року в BAS",
                        r.key
                    ),
                );
                w.account = Some(r.key.clone());
                self.report.notice(w);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn line(account: &str, sub: Option<Id>, cents: i64) -> Line {
        Line {
            place: Place::default(),
            account: account.to_string(),
            subs: [sub, None, None],
            amount: Amount::from_scaled(cents),
            qty: None,
            cur: None,
            extra: false,
        }
    }

    proptest! {
        /// Aggregation keeps the Σ (Dt − Cr) of every account (dropping zero keys drops only zeros)
        /// and is idempotent: aggregating the groups again changes nothing.
        #[test]
        fn aggregation_keeps_the_sums(rows in proptest::collection::vec(
            (0usize..3, 0usize..3, -1_000_000i64..1_000_000), 0..60)
        ) {
            let accounts = ["361", "631", "281"];
            let subs = [Id::new(), Id::new(), Id::new()];
            let lines: Vec<Line> = rows
                .iter()
                .map(|(a, s, c)| line(accounts[*a], Some(subs[*s]), *c))
                .collect();
            let groups = aggregate(lines.clone()).expect("hryvnias only");
            for acc in accounts {
                let before: Amount = lines.iter().filter(|l| l.account == acc).map(|l| l.amount).sum();
                let after: Amount = groups.iter().filter(|g| g.account == acc).map(|g| g.amount).sum();
                prop_assert_eq!(before, after);
            }
            let again = aggregate(
                groups
                    .iter()
                    .map(|g| line(&g.account, g.subs[0], g.amount.to_scaled()))
                    .collect(),
            )
            .expect("hryvnias only");
            prop_assert_eq!(again.len(), groups.len());
            for (x, y) in again.iter().zip(&groups) {
                prop_assert_eq!(x.amount, y.amount);
                prop_assert_eq!(&x.account, &y.account);
            }
        }
    }
}

/// An area of the profile a migration may fill while the card switches it off (a closed list: a
/// new area does not compile without its warning).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HiddenArea {
    /// «Склад», flag «Є запаси».
    Stock,
    /// «ОЗ і НМА», flag «Є основні засоби і НМА» (for a ФОП too).
    Assets,
}

impl HiddenArea {
    /// The card flag that opens the area.
    fn flag(self) -> engine::ProfileFlag {
        match self {
            HiddenArea::Stock => engine::ProfileFlag::HasInventory,
            HiddenArea::Assets => engine::ProfileFlag::HasFixedAssets,
        }
    }

    /// The code and the text of the warning.
    fn warning(self) -> (N, &'static str) {
        match self {
            HiddenArea::Stock => (
                N::StockProfile,
                "залишки запасів перенесено, але в профілі організації вимкнено «Є запаси» — розділ «Склад» прихований; увімкніть «Є запаси» в картці організації",
            ),
            HiddenArea::Assets => (
                N::AssetsProfile,
                "основні засоби й НМА перенесено, але в профілі організації вимкнено «Є основні засоби і НМА» — розділ «ОЗ і НМА» прихований, амортизація нараховується з попередженням; увімкніть «Є основні засоби і НМА» в картці організації",
            ),
        }
    }
}

/// Where the warning of a hidden area points: a row of the balances or a file of a list.
pub(super) enum AreaHintAt<'a> {
    Place(&'a Place),
    File(&'a str),
}
