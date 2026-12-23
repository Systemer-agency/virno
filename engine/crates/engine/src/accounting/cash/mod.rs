//! «Гроші» (service `cash`): an organization's money in bank accounts and cash desks, with one
//! implementation that every module uses.
//!
//! | file | what |
//! |---|---|
//! | [`catalogs`] | the `bank_account` and `cash_desk` catalogs with their logic: the GL account by kind and currency, the overdraft of a bank account (the register's `negative_floor`) |
//! | [`register`] | the `cash` register, its «register = ledger» rule `engine.cash_matches_ledger` and the register side of a money account typed by the accountant |
//! | [`nature`] | what a money movement is ([`MoneyNature`]): the `money_nature` register, to which every `cash` movement writes its record, and the rule `engine.cash_has_nature` |
//! | [`orders`] | continuous numbering of cash orders (ПКО / ВКО) for documents of any module |
//! | [`treasury`] | the accounts of the State Treasury in м. Київ for the city as a whole, by budget code and dates: the default payee of a tax payment |
//! | [`receiving`] | the organization's bank account that receives a payment: the field on the documents that print payment details and on the contract, its choice rule and default |
//! | this file | a money holder ([`Holder`]: its kind, currency, GL account, limit, dates) and the movement of the register ([`CashMove`]) with its nature: the only constructor of a `cash` movement outside the core |
//!
//! Law: Інструкція № 291, рах. 30 «Готівка», 31 «Рахунки в банках»; Положення про ведення касових
//! операцій у національній валюті (постанова НБУ від 29.12.2017 № 148); Закон № 996-XIV ст. 9 ч. 3
//! (operations in a foreign currency are also recorded in the currency of payment).

pub mod catalogs;
pub mod nature;
pub mod orders;
pub mod receiving;
pub mod register;
pub mod treasury;
pub mod view;

use kernel::{Amount, CurAmount, Currency, Date, Id, Valued};
use serde_json::json;

use crate::accounting::fx;
use crate::catalog::CatalogItem;
use crate::document::Document;
use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::registers::{DimFilter, RegMovement};
use crate::typed::{RegisterRecord, TypedRow};

/// The `operation` header value of a money payment that pays a tax or fee to a budget (the «Сплата
/// податків і зборів» operation of the money documents): a field that another module adds to the
/// payment for this operation shows only for it (`AppBuilder::document_extension_after`).
pub const OP_TAX_PAYMENT: &str = "TAX_PAYMENT";

/// The `operation` header value of a money receipt «Оплата від покупця»: the VAT first event of a
/// prepayment (`mod-vat`: a document «на підставі» a receipt with another operation says why it
/// gives no tax invoice). The core owns it, as it does [`OP_TAX_PAYMENT`]: the money module writes
/// it, and other modules ask [`is_customer_payment`] (`coupling-enum-code`).
pub const OP_CUSTOMER_PAYMENT: &str = "CUSTOMER_PAYMENT";

/// Whether the money document `doc` is a receipt «Оплата від покупця» ([`OP_CUSTOMER_PAYMENT`]):
/// the code of its operation, read strictly (an object or a list is an error naming the field).
pub fn is_customer_payment(doc: &Document) -> Result<bool> {
    let op = crate::fields::value::text("operation", "Вид операції", doc.header.get("operation"))?;
    Ok(op.as_deref() == Some(OP_CUSTOMER_PAYMENT))
}

pub use catalogs::{
    BANK_ACCOUNT, BANK_ACCOUNT_KINDS, BankAccountCatalog, BankAccountData, BankAccountKind,
    CASH_DESK, CashDeskCatalog, CashDeskData, default_bank_gl, default_cash_gl, desk_cashier,
    iban_bank_code, normalize_iban, overdraft_floor, prro_is_valid,
};
pub use nature::{MoneyNature, NatureFacts, NatureRecord};
pub use orders::{
    CashOrderSeries, ORDER_KIND_FIELD, ORDER_NUMBER_FIELD, OrderKind, OrderSeries, book_number,
    require_order_number, reserve_order_number,
};
pub use register::{
    BANK_ACCOUNTS, CASH_DESK_ACCOUNTS, CashRecord, HolderRef, REGISTER, cash_matches_ledger,
};
pub use view::{
    BankHolderView, CashHolderView, DealView, MoneyDoc, MoneyDocView, PaidDealView, money_doc,
};

/// `bank` or `cash`: the `kind` dimension of the `cash` register.
#[derive(crate::typed::FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolderKind {
    #[value(code = "BANK", label = "Банківський рахунок")]
    Bank,
    #[value(code = "CASH", label = "Каса")]
    Cash,
}

impl HolderKind {
    pub fn catalog(self) -> &'static str {
        match self {
            HolderKind::Bank => BANK_ACCOUNT,
            HolderKind::Cash => CASH_DESK,
        }
    }

    /// Header field of money documents that holds the reference.
    pub fn field(self) -> &'static str {
        match self {
            HolderKind::Bank => "bankAccount",
            HolderKind::Cash => "cashDesk",
        }
    }
}

/// A bank account or a cash desk resolved from the catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct Holder {
    pub kind: HolderKind,
    pub id: Id,
    pub name: String,
    /// Currency code (`UAH`, `USD`, …).
    pub currency: String,
    /// GL account the money is kept on (311, 312, 301, …).
    pub gl: String,
    /// Bank account kind (`current`, `vat`, `deposit`); empty for cash desks.
    pub bank_kind: String,
    pub iban: String,
    /// The cash desk limit (zero means no limit).
    pub limit: Amount,
    /// Bank account opening and closing dates from the catalog (`openedOn`, `closedOn`).
    pub opened_on: Option<Date>,
    pub closed_on: Option<Date>,
}

impl Holder {
    /// Loads a holder and checks that it belongs to the organization.
    pub fn load(
        ctx: &dyn crate::posting::BoundedReads,
        kind: HolderKind,
        org: &Id,
        holder: HolderRef,
    ) -> Result<Holder> {
        let id = &holder.id();
        let item = ctx.catalog_item_of(kind.catalog(), id)?;
        if item.org.as_ref() != Some(org) {
            return Err(Error::field(
                kind.field(),
                format!(
                    "{} «{}» належить іншій організації",
                    kind.label(),
                    item.name
                ),
            ));
        }
        Self::from_item(ctx, kind, &item)
    }

    pub fn from_item(
        ctx: &dyn crate::posting::BoundedReads,
        kind: HolderKind,
        item: &CatalogItem,
    ) -> Result<Holder> {
        let currency = fx::currency_of(ctx, item)?;
        let foreign = fx::is_foreign(&currency);
        // The card of its catalog: a bank account has its kind, IBAN and dates, a cash desk its
        // limit.
        let (bank_kind, account, iban, limit, opened_on, closed_on) = match kind {
            HolderKind::Bank => {
                let f = BankAccountData::F;
                (
                    item.data_draft::<BankAccountData>().strict()?.kind,
                    item.data.read(f.account)?,
                    // saturate: a card without an IBAN has none on the print form
                    item.data.read(f.iban)?.unwrap_or_default(),
                    Amount::ZERO,
                    item.data.read(f.opened_on)?,
                    item.data.read(f.closed_on)?,
                )
            }
            HolderKind::Cash => {
                let f = CashDeskData::F;
                (
                    None,
                    item.data.read(f.account)?,
                    String::new(),
                    // saturate: no limit given: an overdraft of zero
                    item.data.read(f.limit)?.unwrap_or(Amount::ZERO),
                    None,
                    None,
                )
            }
        };
        // saturate: a holder that is no bank account has no kind of one
        let bank_kind = bank_kind.map_or("", BankAccountKind::code);
        let gl = account.map_or_else(
            || {
                match kind {
                    HolderKind::Bank => default_bank_gl(bank_kind, foreign),
                    HolderKind::Cash => default_cash_gl(foreign),
                }
                .to_string()
            },
            |a| a.code().to_string(),
        );
        Ok(Holder {
            kind,
            id: item.id,
            name: item.name.clone(),
            currency,
            gl,
            bank_kind: bank_kind.to_string(),
            iban,
            limit,
            opened_on,
            closed_on,
        })
    }

    /// Why the account cannot carry an operation dated `date`: a bank serves an account only
    /// between its opening and its closing (Інструкція про порядок відкриття і закриття рахунків
    /// клієнтів банків, постанова Правління НБУ від 12.11.2003 № 492 (unverified: the item): a
    /// closed account has no transactions), so a payment dated outside that period has a wrong date
    /// or account.
    pub fn inactive_on(&self, date: Date) -> Option<String> {
        if let Some(closed) = self.closed_on
            && date > closed
        {
            return Some(format!(
                "Рахунок «{}» закрито {}; операції після дати закриття неможливі — перевірте дату документа або оберіть інший рахунок",
                self.name,
                kernel::format_date_ua(closed)
            ));
        }
        if let Some(opened) = self.opened_on
            && date < opened
        {
            return Some(format!(
                "Рахунок «{}» відкрито {}; операції до дати відкриття неможливі — перевірте дату документа або оберіть інший рахунок",
                self.name,
                kernel::format_date_ua(opened)
            ));
        }
        None
    }

    /// Holder referenced by a document header field (`bankAccount` / `cashDesk`).
    pub fn of_doc(
        ctx: &dyn crate::posting::BoundedReads,
        kind: HolderKind,
        doc: &Document,
    ) -> Result<Holder> {
        let id = doc.header.req_id(kind.field(), kind.label())?;
        Self::load(ctx, kind, &doc.org, crate::cash::HolderRef::new(id))
    }

    pub fn is_foreign(&self) -> bool {
        fx::is_foreign(&self.currency)
    }

    pub fn is_vat_account(&self) -> bool {
        self.kind == HolderKind::Bank && self.bank_kind == BankAccountKind::Vat.code()
    }

    /// A change of this holder's money with the given `nature`.
    pub fn moves(&self, nature: impl Into<NatureFacts>) -> Result<CashMove> {
        CashMove::of_code(self.kind, Some(self.holder_ref()), &self.currency, nature)
    }

    /// A `cash` register movement (`sign` +1 receipt, −1 expense) of an amount in the holder's
    /// currency with its hryvnias, plus the record of its nature (a module cannot move money
    /// without saying what it is); another currency is an error.
    pub fn cash_movement(
        &self,
        sign: i8,
        valued: Valued,
        nature: impl Into<NatureFacts>,
    ) -> Result<CashMovements> {
        self.valued_movement(sign, valued, nature)
    }

    /// A `cash` register movement of one sum of money that has several natures (a repayment under a
    /// financial contract: the principal and the interest, ЦКУ ст. 534): `parts` gives the nature
    /// of each part with its hryvnias; their sum is the hryvnias of `valued`.
    pub fn cash_movement_parts(
        &self,
        sign: i8,
        valued: Valued,
        parts: Vec<(NatureFacts, Amount)>,
    ) -> Result<CashMovements> {
        let Some((first, _)) = parts.iter().find(|(_, a)| !a.is_zero()) else {
            return self.cash_movement(sign, valued, MoneyNature::NeedsDecision);
        };
        self.moves(first.clone())?
            .sign(sign)
            .valued(valued)?
            .movements_parts(parts)
    }

    /// Filter of the `cash` register for this holder.
    pub fn cash_filter(&self) -> DimFilter {
        let f = CashRecord::F;
        DimFilter::new()
            .eq(f.kind.name(), self.kind.code())
            .eq(f.account.name(), self.id)
            .eq(f.currency.name(), &self.currency)
    }

    /// This holder's dimensions for the negative balance control (`kind`, `account`, `currency`),
    /// as [`overdraft_floor`] reads them.
    pub fn control_dims(&self) -> serde_json::Map<String, serde_json::Value> {
        let f = CashRecord::F;
        let mut dims = serde_json::Map::new();
        dims.insert(f.kind.name().into(), json!(self.kind.code()));
        dims.insert(f.account.name().into(), json!(self.id));
        dims.insert(f.currency.name().into(), json!(self.currency));
        dims
    }

    /// The holder's currency (`None` if the catalog code is not an ISO 4217 code).
    pub fn currency_code(&self) -> Option<Currency> {
        // saturate: a currency that does not parse counts as none (`None` from the API, which the
        // caller rejects)
        Currency::parse(&self.currency).ok()
    }

    /// The holder's currency. A catalog code that is not on the ISO 4217 list (a card of an old
    /// database saved before the catalog check) is an error that says where to fix it, the same as
    /// [`CashMove::of_code`].
    pub fn iso_currency(&self) -> Result<Currency> {
        Currency::parse(self.currency.trim()).map_err(|_| not_iso(&self.currency))
    }

    /// The holder in the dimension `account` of `cash`.
    pub fn holder_ref(&self) -> HolderRef {
        HolderRef::new(self.id)
    }

    /// A `cash` register movement (`sign` +1 receipt, −1 expense) of an amount in the holder's
    /// currency with its hryvnias, plus the record of its nature; another currency is an error.
    pub fn valued_movement(
        &self,
        sign: i8,
        valued: Valued,
        nature: impl Into<NatureFacts>,
    ) -> Result<CashMovements> {
        Ok(self.moves(nature)?.sign(sign).valued(valued)?.movements())
    }
}

/// One change of a holder's money: the `cash` register movement (`+` receipt, `−` expense) in
/// hryvnias and in the holder's currency ([`CashRecord`]), plus the record of its nature in
/// `money_nature` ([`nature`]). It is the only way a module builds a `cash` movement: a module
/// cannot fill the fields of [`CashRecord`] (`engine-seal`, `cash_record_forged.rs`), and every
/// constructor here takes the nature.
#[derive(Debug, Clone, PartialEq)]
pub struct CashMove {
    record: CashRecord,
    nature: NatureFacts,
    sign: i8,
}

/// The error for money in a currency whose code in the «Валюти» catalog is not an ISO 4217 code.
fn not_iso(code: &str) -> Error {
    Error::validation(format!(
        "Код валюти «{code}» у довіднику «Валюти» відсутній у переліку валют ISO 4217 (наприклад, USD) — виправте код валюти рахунку чи каси"
    ))
}

impl CashMove {
    /// A change of a holder's money (holder `None` if unknown: a balance entered without the
    /// subconto) in the catalog currency `currency` (`+`, zero amounts). A code that is not on the
    /// ISO 4217 list (a card of an old database saved before the check of the «Валюти» catalog) is
    /// a posting error, because the register keeps the amount with its currency.
    pub fn of_code(
        kind: HolderKind,
        account: Option<HolderRef>,
        currency: &str,
        nature: impl Into<NatureFacts>,
    ) -> Result<Self> {
        let code = Currency::parse(currency.trim()).map_err(|_| not_iso(currency))?;
        Ok(Self::of(kind, account, code, nature))
    }

    /// A change of a holder's money in its currency (`+`, zero amounts) with the given `nature`.
    pub fn of(
        kind: HolderKind,
        holder: Option<HolderRef>,
        currency: Currency,
        nature: impl Into<NatureFacts>,
    ) -> Self {
        CashMove {
            record: CashRecord {
                kind,
                account: holder,
                currency,
                amount: Amount::ZERO,
                cur_amount: CurAmount::zero(currency),
            },
            nature: nature.into(),
            sign: 1,
        }
    }

    /// `+1` receipt, `−1` expense.
    pub fn sign(mut self, sign: i8) -> Self {
        self.sign = if sign < 0 { -1 } else { 1 };
        self
    }

    /// Sets the amount in the holder's currency with its hryvnias. A currency other than the
    /// holder's is an error (the kernel's «Курс USD не застосовується до суми в EUR» is the same
    /// rule for a rate).
    pub fn valued(mut self, valued: Valued) -> Result<Self> {
        if valued.currency() != self.record.currency {
            return Err(Error::internal(format!(
                "рух «Грошові кошти»: сума в {} на рахунку в {}",
                valued.currency(),
                self.record.currency
            )));
        }
        self.record.amount = valued.uah();
        self.record.cur_amount = valued.cur();
        Ok(self)
    }

    /// The movement of the register `cash` and the record of its nature.
    pub fn movements(&self) -> CashMovements {
        CashMovements {
            cash: self.movement(),
            natures: vec![
                self.nature
                    .record(self.record.account, self.record.amount)
                    .movement(self.sign),
            ],
        }
    }

    /// The `cash` register movement and the nature records of its parts, for one sum of money with
    /// several natures or payees (the principal and the interest of a repayment, the wages of
    /// several employees). `parts` gives the nature of each part with its hryvnias; their sum is
    /// the hryvnias of the movement.
    pub fn movements_parts(&self, parts: Vec<(NatureFacts, Amount)>) -> Result<CashMovements> {
        let sum: Amount = parts.iter().map(|(_, a)| *a).sum();
        if sum != self.record.amount {
            return Err(Error::internal(format!(
                "частини природи руху коштів ({sum}) не дорівнюють сумі руху ({})",
                self.record.amount
            )));
        }
        let natures: Vec<RegMovement> = parts
            .into_iter()
            .filter(|(_, a)| !a.is_zero())
            .map(|(facts, amount)| {
                facts
                    .record(self.record.account, amount)
                    .movement(self.sign)
            })
            .collect();
        if natures.is_empty() {
            return Ok(self.movements());
        }
        Ok(CashMovements {
            cash: self.movement(),
            natures,
        })
    }

    /// The movement of the register `cash` alone (the core: the side of a typed entry writes its
    /// nature itself, `register_side`).
    pub(crate) fn movement(&self) -> RegMovement {
        self.record.movement(self.sign)
    }
}

/// The movement of `cash` of one change of money and the record of its nature: what a document
/// writes (`for m in holder.cash_movement(…) { set.movement(m) }`, `regs.extend(…)`).
#[derive(Debug, Clone, PartialEq)]
#[must_use = "a movement of money is written with its nature"]
pub struct CashMovements {
    cash: RegMovement,
    /// One record, or one per part of a sum of several natures
    /// ([`Holder::cash_movement_parts`]).
    natures: Vec<RegMovement>,
}

impl CashMovements {
    /// Both movements at `moment` (a Z-report of several days moves money on the day of its
    /// checks).
    pub fn at(mut self, moment: kernel::Moment) -> Self {
        self.cash.moment = Some(moment);
        for n in &mut self.natures {
            n.moment = Some(moment);
        }
        self
    }

    /// The money settles currency items at the rate of its date: the declaration
    /// ([`crate::accounting::fx::debt::FX_DEBT`]) by which the calculator `fx_settlement` books
    /// the exchange differences of the items the document posts the money against.
    pub fn settling(mut self, value: crate::accounting::fx::debt::DebtValue) -> Self {
        self.cash = value.stamp(self.cash);
        self
    }

    /// The `cash` movement, for reading its dimensions and amounts.
    pub fn cash(&self) -> &RegMovement {
        &self.cash
    }

    /// The nature records.
    pub fn natures(&self) -> &[RegMovement] {
        &self.natures
    }
}

impl IntoIterator for CashMovements {
    type Item = RegMovement;
    type IntoIter = std::iter::Chain<std::iter::Once<RegMovement>, std::vec::IntoIter<RegMovement>>;

    fn into_iter(self) -> Self::IntoIter {
        std::iter::once(self.cash).chain(self.natures)
    }
}

/// Registers the service: the catalogs of the money holders, the choice predicate of an open
/// bank account and the overdraft floor of the register `cash`.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.catalog(BankAccountCatalog)
        .typed::<crate::kinds::BankAccount>()
        .invariants();
    app.catalog(CashDeskCatalog)
        .typed::<crate::kinds::CashDesk>()
        .invariants();
    // The derived «Валюта» of the money holders: the hryvnia until another is chosen.
    app.derive_rule(
        catalogs::NATIONAL_CURRENCY_RULE,
        crate::meta::derived::or_undecided(catalogs::national_currency),
    );
    // The bank accounts open on the date of a form (`@bankAccountOpenOn`).
    app.contribute::<crate::platform::app::ChoicePredicates>(receiving::OPEN_ON);
    // A bank account with an overdraft may go below zero down to its limit.
    app.negative_floor(REGISTER, |ctx, org, dims| overdraft_floor(ctx, org, dims));
    // A type that moves the money of `cash` writes the nature of every such movement (`CashMove`),
    // so `money_nature` joins its `related` after `cash`.
    app.moves_with(
        crate::extension::RegisterKey::of::<CashRecord>(),
        &[crate::extension::RegisterKey::of::<NatureRecord>()],
    );
    // Registers the core's views, so module documents have the view fields that their consumers
    // read (`build` checks this in `platform::declare::cap_view`).
    crate::accounting::caps::register_views(app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::CurAmount;

    #[test]
    fn cash_move_of_a_holder() {
        let id = Id::new();
        let usd = Valued::new(
            CurAmount::new(Amount::from_int(100), Currency::USD),
            Amount::from_int(4100),
        )
        .unwrap();
        let ms = CashMove::of(
            HolderKind::Bank,
            Some(HolderRef::new(id)),
            Currency::USD,
            MoneyNature::Purchase,
        )
        .sign(-1)
        .valued(usd)
        .unwrap()
        .movements();
        let m = ms.cash();
        assert_eq!((m.register.as_str(), m.sign), ("cash", -1));
        // The nature is written with the money, in hryvnias and with the sign of the money.
        let n = &ms.natures()[0];
        assert_eq!((n.register.as_str(), n.sign), ("money_nature", -1));
        assert!(n.dims.iter().any(|(d, v)| d == "nature" && v == "PURCHASE"));
        let k = CashMove::of_code(HolderKind::Cash, None, "UAH", MoneyNature::Opening)
            .unwrap()
            .movement();
        assert!(k.dims.iter().all(|(n, _)| n != "account"));
    }

    /// A code of an old database that is not on the ISO 4217 list (not three Latin letters, or
    /// three letters that are no code on the list) moves no money, because the register keeps the
    /// amount with its currency.
    #[test]
    fn a_code_outside_iso_4217_moves_no_money() {
        for code in ["ЗЛТ", "XYZ"] {
            let err = CashMove::of_code(HolderKind::Cash, None, code, MoneyNature::Opening)
                .unwrap_err()
                .to_string();
            assert!(
                err.contains(&format!(
                    "Код валюти «{code}» у довіднику «Валюти» відсутній у переліку валют ISO 4217"
                )),
                "{err}"
            );
        }
    }
}
