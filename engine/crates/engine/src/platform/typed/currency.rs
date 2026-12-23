//! Amounts in a currency as structure fields or register resources:
//! `#[field(currency_of = Self::F.contract)] amount: CurAmount`,
//! `#[resource(currency_of = Self::F.currency)] cur_amount: CurAmount`.
//!
//! The JSON holds only the number (`"1250.50"`); the currency is a separate field, and reading
//! takes the currency from it:
//!
//! * a reference to the catalog `currency` (`Ref<Currency>`): its letter code; the amount's
//!   metadata has `currencyOf` (the client shows the code next to the amount), the same as the
//!   builder `FieldMeta::currency_of` sets;
//! * a reference to an object with a currency (`Ref<Contract>`, `Ref<BankAccount>`,
//!   `Ref<CashDesk>`: a card with the field `currency`): the currency of that object (derived; the
//!   metadata has no `currencyOf`, because the client does not look into the contract);
//! * the letter code itself (`Currency`: a code dimension `cash.currency`);
//! * a currency fixed by the declaration (`currency_of = Currency::EUR`: the euro rate of a record
//!   of Дія Сіті): no field and no `currencyOf` in the metadata.
//!
//! **Currency-denominated types** ([`InCurrency`]): [`CurAmount`] (the number is an [`Amount`]) and
//! [`FxRate`] (hryvnias per unit; the number is a decimal written without trailing zeros, the form
//! in which records store a rate: `"41.25"`). A blank currency of a rate means the hryvnia, whose
//! only rate is 1.
//!
//! A blank currency field means the hryvnia (a document in hryvnias, a contract without a
//! currency). A blank amount stays blank (`None`) in any currency.
//!
//! **Where the field is.** It is looked up first in the same row (a row currency), then in the
//! document header (a row amount in the currency of the header's contract, totals in the currency
//! of the header's bank account). `App::build` checks that the field exists in one of them but not
//! both, and that it is a currency, an object with a currency or a code.
//!
//! **How it is read.** The currency of a reference is stored in the database, so a structure with
//! an amount in a currency is read with [`Currencies`]:
//! `H::read_in(&doc.header, &Currencies::of(ctx))`, `doc.table_in(F.goods, &Currencies::of(ctx))`,
//! `ctx.load(r)` (the context supplies them itself), `doc_in::<K>(doc, &Currencies::of(ctx))`. The
//! plain `H::read(row)` reads a blank currency field as the hryvnia and rejects a filled one with a
//! message for the developer, so an amount in USD is never silently read as hryvnias.

use std::cell::RefCell;
use std::fmt;

use kernel::{Amount, CurAmount, Currency, Exact, FxRate, Id};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::fields::{Fields, Row};
use crate::meta::FieldMeta;

use super::refs::{Kind, Ref};
use super::set::FieldId;
use super::value::FieldValue;

/// A value in the currency of another field (`#[field(currency_of = …)]`, `#[value(currency_of =
/// …)]`): the JSON is its number only ([`InCurrency::Number`]), the currency is read from the
/// field named by `currency_of`.
pub trait InCurrency: Sized + Copy + fmt::Debug + PartialEq {
    /// The number the value is kept as: its JSON, its lenient reading, the kinds of its metadata.
    type Number: FieldValue;

    /// The metadata of a field of the type (`FieldMeta::amount` of an amount, `decimal` of a
    /// rate).
    fn number_meta(name: &str, label: &str) -> FieldMeta {
        <Self::Number as FieldValue>::field_meta(name, label)
    }

    /// The number of the value.
    fn number(&self) -> Self::Number;

    /// The value of a number in `currency`. A rate that is not positive, or a hryvnia rate other
    /// than 1, is an error bound to `key`.
    fn of_number(key: &str, number: Self::Number, currency: Currency) -> Result<Self>;

    /// The value of a blank `#[field(default)]` field in `currency`: zero for an amount. A rate has
    /// a default only for the hryvnia; otherwise it is `None`, reported as «Не заповнено поле».
    fn blank_in(currency: Currency) -> Option<Self>;

    /// The hryvnia value a reading with errors puts in place. It is never used, because the reading
    /// fails with the errors.
    fn placeholder() -> Self;
}

impl InCurrency for CurAmount {
    type Number = Amount;
    fn number(&self) -> Amount {
        self.amount()
    }
    fn of_number(_key: &str, number: Amount, currency: Currency) -> Result<Self> {
        Ok(CurAmount::new(number, currency))
    }
    fn blank_in(currency: Currency) -> Option<Self> {
        Some(CurAmount::zero(currency))
    }
    fn placeholder() -> Self {
        CurAmount::zero(Currency::UAH)
    }
}

/// A currency rate in hryvnias per unit, kept as a decimal without trailing zeros (the form in
/// which records store it, `"41.25"`). [`FxRate::parse`] creates only valid rates (positive, 1 for
/// the hryvnia).
impl InCurrency for FxRate {
    type Number = Exact;
    fn number(&self) -> Exact {
        Exact::new(self.rate().decimal().normalize())
    }
    fn of_number(key: &str, number: Exact, currency: Currency) -> Result<Self> {
        FxRate::parse(currency, &number.to_string(), None)
            .map_err(|e| Error::field(key, e.to_string()))
    }
    fn blank_in(currency: Currency) -> Option<Self> {
        currency.is_uah().then(FxRate::uah)
    }
    fn placeholder() -> Self {
        FxRate::uah()
    }
}

/// The code of the currency catalog.
const CURRENCY_CATALOG: &str = "currency";

/// What the field holding the currency of an amount is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurrencyField {
    /// A reference to the catalog `currency`.
    Currency,
    /// A reference to an item of the catalog (`contract`, `bank_account`, `cash_desk`) whose
    /// card has the field `currency`.
    Object(&'static str),
    /// The letter code of the currency (`USD`).
    Code,
    /// The letter code of the currency or a reference to the catalog `currency`, whichever the
    /// input holds (a row of the `org.create` wizard: `"USD"` or the card's id).
    CodeOrCurrency,
    /// The currency fixed by the declaration (`currency_of = Currency::EUR`): no field.
    Fixed(Currency),
}

/// The field (or the dimension) holding the currency of an amount: its key and what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurrencySource {
    pub key: &'static str,
    pub field: CurrencyField,
}

impl CurrencySource {
    /// Whether the field is a reference to the catalog `currency`; if so, the amount's metadata has
    /// `currencyOf`.
    pub fn is_currency_reference(self) -> bool {
        self.field == CurrencyField::Currency
    }
}

/// What `currency_of = …` may name: the identifier of a field (or a dimension) that is a
/// reference to a currency, to an object with a currency, or a letter code.
#[diagnostic::on_unimplemented(
    message = "`currency_of` names the field holding the currency: `Self::F.<field>` of a `Ref<Currency>`, of a `Ref<K>` of a card with a currency (a contract, a bank account, a cash desk) or of a `Currency` code",
    label = "not the identifier of a currency field"
)]
pub trait CurrencyOf {
    /// The source of the currency.
    fn currency_source(self) -> CurrencySource;
}

impl<K: Kind, O> CurrencyOf for FieldId<Ref<K>, O> {
    fn currency_source(self) -> CurrencySource {
        CurrencySource {
            key: self.name(),
            field: if K::CODE == CURRENCY_CATALOG {
                CurrencyField::Currency
            } else {
                CurrencyField::Object(K::CODE)
            },
        }
    }
}

impl<O> CurrencyOf for FieldId<Currency, O> {
    fn currency_source(self) -> CurrencySource {
        CurrencySource {
            key: self.name(),
            field: CurrencyField::Code,
        }
    }
}

/// A currency fixed by the declaration: `currency_of = Currency::EUR` (the source has no key).
impl CurrencyOf for Currency {
    fn currency_source(self) -> CurrencySource {
        CurrencySource {
            key: "",
            field: CurrencyField::Fixed(self),
        }
    }
}

impl CurrencyOf for CurrencySource {
    fn currency_source(self) -> CurrencySource {
        self
    }
}

/// Resolves the currencies of a structure's amounts in a currency from database reads (the currency
/// of a reference) and the document header (the source for a field of a row or of the totals). One
/// `Currencies` caches the currencies it has found, so a contract used in a hundred rows is read
/// once.
pub struct Currencies<'a> {
    reads: Option<&'a dyn crate::posting::BoundedReads>,
    header: Option<&'a Row>,
    found: RefCell<Vec<(Id, Currency)>>,
}

impl fmt::Debug for Currencies<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Currencies")
            .field("reads", &self.reads.is_some())
            .field("header", &self.header.is_some())
            .finish()
    }
}

impl<'a> Currencies<'a> {
    /// The currencies of the references read from `reads` (`ReadCtx`, `PostingCtx`, `WriteCtx`,
    /// `PrintCtx`).
    pub fn of(reads: &'a dyn crate::posting::BoundedReads) -> Self {
        Currencies {
            reads: Some(reads),
            header: None,
            found: RefCell::new(Vec::new()),
        }
    }

    /// Without the database (the plain `read`): a blank currency field means the hryvnia, a code
    /// gives its currency, and a filled reference is an error.
    pub fn none() -> Self {
        Currencies {
            reads: None,
            header: None,
            found: RefCell::new(Vec::new()),
        }
    }

    /// The same resolver, with the document header for the fields of rows and totals.
    pub fn with_header<'b>(&'b self, header: &'b Row) -> Currencies<'b>
    where
        'a: 'b,
    {
        Currencies {
            reads: self.reads,
            header: Some(header),
            found: RefCell::new(self.found.borrow().clone()),
        }
    }

    /// The header set by `with_header`.
    pub fn header(&self) -> Option<&'a Row> {
        self.header
    }

    /// The currency `src` names for the amounts of `row`, read from the row's field, else from the
    /// header's.
    pub fn currency(&self, row: &Row, src: CurrencySource) -> Result<Currency> {
        if let CurrencyField::Fixed(c) = src.field {
            return Ok(c);
        }
        let value = match row.get(src.key) {
            Some(v) => Some(v),
            None => self.header.and_then(|h| h.get(src.key)),
        };
        self.of_value(src, value)
    }

    /// The currency given by the value of the field `src` (blank means the hryvnia).
    pub fn of_value(&self, src: CurrencySource, value: Option<&Value>) -> Result<Currency> {
        if let CurrencyField::Fixed(c) = src.field {
            return Ok(c);
        }
        match crate::fields::value::text(src.key, src.key, value)? {
            None => Ok(Currency::UAH),
            Some(text) => self.of_text(src, &text),
        }
    }

    /// The currency of a register dimension `src` (empty means the hryvnia).
    pub fn of_dim(&self, src: CurrencySource, text: Option<&str>) -> Result<Currency> {
        if let CurrencyField::Fixed(c) = src.field {
            return Ok(c);
        }
        match text.map(str::trim).filter(|t| !t.is_empty()) {
            None => Ok(Currency::UAH),
            Some(t) => self.of_text(src, t),
        }
    }

    fn of_text(&self, src: CurrencySource, text: &str) -> Result<Currency> {
        let text = text.trim();
        let id = match src.field {
            CurrencyField::Code => {
                return Currency::parse(text).map_err(|e| Error::field(src.key, e.to_string()));
            }
            CurrencyField::CodeOrCurrency => match Id::parse(text) {
                Ok(id) => id,
                Err(_) => {
                    return Currency::parse(text).map_err(|e| Error::field(src.key, e.to_string()));
                }
            },
            CurrencyField::Fixed(c) => return Ok(c),
            CurrencyField::Currency | CurrencyField::Object(_) => Id::parse(text)
                .map_err(|e| Error::field(src.key, format!("Поле «{}»: {e}", src.key)))?,
        };
        if let Some((_, c)) = self.found.borrow().iter().find(|(i, _)| *i == id) {
            return Ok(*c);
        }
        let Some(reads) = self.reads else {
            return Err(Error::internal(format!(
                "the amount in the currency of the field `{}` is read without the database: read the structure with `read_in(row, &Currencies::of(ctx))` (`engine::typed::Currencies`)",
                src.key
            )));
        };
        let currency = match src.field {
            CurrencyField::Currency | CurrencyField::CodeOrCurrency => {
                code_of(reads, &id, src.key)?
            }
            // The currency of an object, lenient like `fx::contract_currency`: a missing object or
            // a card without a currency means the hryvnia.
            CurrencyField::Object(_) => match reads.catalog_item_opt(&id)? {
                None => Currency::UAH,
                Some(item) => match item.data.get_id(CURRENCY_CATALOG)? {
                    None => Currency::UAH,
                    Some(cur) => code_of(reads, &cur, src.key)?,
                },
            },
            CurrencyField::Code | CurrencyField::Fixed(_) => Currency::UAH,
        };
        self.found.borrow_mut().push((id, currency));
        Ok(currency)
    }
}

/// The letter code of an item of the catalog `currency`. As in `fx::currency`, an item that does
/// not exist or whose code is not an ISO 4217 code is an error.
fn code_of(reads: &dyn crate::posting::BoundedReads, id: &Id, key: &str) -> Result<Currency> {
    let item = reads.catalog_item_of(CURRENCY_CATALOG, id)?;
    Currency::parse(item.code.trim()).map_err(|e| {
        Error::field(
            key,
            format!(
                "{e} — виправте код валюти «{}» у довіднику «Валюти»",
                item.name
            ),
        )
    })
}

impl<'c> crate::ctx::ReadCtx<'c> {
    /// The currency resolver for structures read in this context ([`Currencies::of`]).
    pub fn currencies(&self) -> Currencies<'_> {
        Currencies::of(self)
    }
}
