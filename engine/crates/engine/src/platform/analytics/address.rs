//! «Адреса витрат» is one platform group: the account and every analytics value by the code of its
//! type, with the account's subconto kinds (`expense_item`, `division`, `item`) and the R types in
//! one map. A document (a row or a header) and a card (an employee, a fixed asset, a vehicle, a
//! lease contract …) declare a `CostAddress` field instead of each module's four fields «рахунок ·
//! стаття · підрозділ · продукція». The client renders the account, the fields of the account's
//! subconto kinds and the fields of the enabled R types, one field per code (so «Підрозділ» is one
//! field that becomes a slot on 23 and a dimension on 92). The core decomposes the group on an
//! entry side ([`super::resolve`]) into a slot, the cost object or the set.

use kernel::Id;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::doc::Analytics;
use crate::error::{Error, Result};
use crate::fields::Row;
use crate::meta::{ADDRESS_ACCOUNT, FieldKind, FieldMeta};
use crate::platform::typed::{Account, FieldId, FieldValue};

/// Where an expense (or revenue) goes: the account and the analytics values by type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct CostAddress {
    #[schemars(with = "String")]
    pub account: Account,
    #[serde(default, skip_serializing_if = "Analytics::is_empty")]
    pub analytics: Analytics,
}

impl CostAddress {
    /// The address of `account` with `analytics`.
    pub fn new(account: Account, analytics: Analytics) -> Self {
        CostAddress { account, analytics }
    }

    /// The address of `account` with values keyed by kind code
    /// (`[(ExpenseItem::CODE, item), (Division::CODE, division)]`; a pair without a value is left
    /// out). A code that is not a kind code is an error.
    pub fn by_kind<'k>(
        account: Account,
        values: impl IntoIterator<Item = impl super::doc::KindValue<'k>>,
    ) -> Result<Self> {
        Ok(CostAddress {
            account,
            analytics: Analytics::of(values)?,
        })
    }

    /// Whether `e` (a body read error) is only the blank account of an address whose values are
    /// entered. A form keeps this shape until recalculation sets the account by its rule
    /// ([`Self::check_shape`]): the generic draft check before recalculation accepts it, and the
    /// read after it rejects it.
    pub(crate) fn is_blank_account(e: &crate::error::FieldError) -> bool {
        e.field.ends_with(&format!(".{ADDRESS_ACCOUNT}")) && e.message.ends_with(BLANK_ACCOUNT)
    }

    /// The JSON of the group as stored in a body: `{"account": "92", "analytics": {…}}`.
    fn read_json(key: &str, v: &Value) -> Result<Option<Self>> {
        let (account, analytics) = Self::parts(key, v)?;
        match account {
            Some(account) => Ok(Some(CostAddress { account, analytics })),
            None if analytics.is_empty() => Ok(None),
            None => Err(Error::field(format!("{key}.account"), BLANK_ACCOUNT)),
        }
    }

    /// The shape of the group as a form keeps it: the account may be blank while the values are
    /// entered, with the expense item and division chosen first. The document sets the account by
    /// its rule on recalculation, and reading the document requires it ([`Self::read_json`]).
    pub(crate) fn check_shape(key: &str, v: &Value) -> Result<()> {
        Self::parts(key, v).map(|_| ())
    }

    /// The group's account (`None` if blank) and values.
    fn parts(key: &str, v: &Value) -> Result<(Option<Account>, Analytics)> {
        let Value::Object(map) = v else {
            return Err(Error::field(
                key,
                "адреса витрат — рахунок і аналітика за видами",
            ));
        };
        let account = match map.get("account") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.trim().is_empty() => None,
            Some(Value::String(s)) => Some(Account::stored(s.trim())),
            Some(_) => {
                return Err(Error::field(
                    format!("{key}.account"),
                    "рахунок — код рахунку плану",
                ));
            }
        };
        let analytics = Analytics::read_block(&format!("{key}.analytics"), map.get("analytics"))?;
        Ok((account, analytics))
    }
}

/// The error for an address that has values but no account.
const BLANK_ACCOUNT: &str = "вкажіть рахунок адреси витрат";

/// A cost address as a form keeps it in a draft's row or header, where the account may be blank
/// while the values are entered ([`CostAddress::check_shape`]). A document's or card's `fill` and
/// `fields_changed` read and write its parts (the account that a rule gives, the expense item that
/// a reason suggests). A malformed part reads as blank (saving rejects it).
pub trait DraftAddress {
    /// The account of the address `field`, or `None` if blank.
    fn address_account(&self, field: FieldId<CostAddress, impl Sized>) -> Option<&str>;
    /// The value of kind `kind` in the address `field`, or `None` if blank.
    fn address_value(&self, field: FieldId<CostAddress, impl Sized>, kind: &str) -> Option<Id>;
    /// Writes the account of the address `field`, or removes it on `None`; the values stay.
    fn set_address_account(
        &mut self,
        field: FieldId<CostAddress, impl Sized>,
        account: Option<&str>,
    );
    /// Writes the value of kind `kind` in the address `field`, or removes it on `None`.
    fn set_address_value(
        &mut self,
        field: FieldId<CostAddress, impl Sized>,
        kind: &str,
        value: Option<Id>,
    );
}

impl DraftAddress for Row {
    fn address_account(&self, field: FieldId<CostAddress, impl Sized>) -> Option<&str> {
        self.get(field.name())?
            .get(ADDRESS_ACCOUNT)?
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
    fn address_value(&self, field: FieldId<CostAddress, impl Sized>, kind: &str) -> Option<Id> {
        self.get(field.name())?
            .get("analytics")?
            .get(kind)?
            .as_str()
            // saturate: a part of a stored address is an id as text (`set_address_value`); text
            // that is not an id is not a value of the part
            .and_then(|s| s.trim().parse().ok())
    }
    fn set_address_account(
        &mut self,
        field: FieldId<CostAddress, impl Sized>,
        account: Option<&str>,
    ) {
        let Some(map) = object_at(self, field.name()) else {
            return;
        };
        match account {
            Some(a) => {
                map.insert(ADDRESS_ACCOUNT.to_string(), Value::String(a.to_string()));
            }
            None => {
                map.remove(ADDRESS_ACCOUNT);
            }
        }
    }
    fn set_address_value(
        &mut self,
        field: FieldId<CostAddress, impl Sized>,
        kind: &str,
        value: Option<Id>,
    ) {
        let Some(map) = object_at(self, field.name()) else {
            return;
        };
        let Some(block) = object_at(map, "analytics") else {
            return;
        };
        match value {
            Some(v) => {
                block.insert(kind.to_string(), Value::String(v.to_string()));
            }
            None => {
                block.remove(kind);
            }
        }
        if block.is_empty() {
            map.remove("analytics");
        }
    }
}

/// The object under `key` of `map`: a blank or malformed value becomes an empty object.
fn object_at<'m>(map: &'m mut Map<String, Value>, key: &str) -> Option<&'m mut Map<String, Value>> {
    let slot = map
        .entry(key.to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !slot.is_object() {
        *slot = Value::Object(Map::new());
    }
    slot.as_object_mut()
}

/// The account is read back as stored. The generic field check compares it with the chart (as for
/// an `account` field), and the decomposition on the entry side compares it with the account of the
/// entry.
impl<'de> Deserialize<'de> for CostAddress {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        CostAddress::read_json("address", &v)
            .map_err(serde::de::Error::custom)?
            .ok_or_else(|| serde::de::Error::custom("адреса витрат без рахунку"))
    }
}

/// A field `#[cost_address]` of the platform: the kind `COST_ADDRESS`.
impl FieldValue for CostAddress {
    const KINDS: &'static [FieldKind] = &[FieldKind::CostAddress];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::new(name, label, FieldKind::CostAddress)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        match v {
            None | Some(Value::Null) => Ok(None),
            Some(v) => CostAddress::read_json(key, v),
        }
    }
    fn write_value(&self) -> Value {
        // The serde shape: the account by its code, the block left out when empty.
        let mut out = serde_json::Map::new();
        out.insert(
            "account".to_string(),
            Value::String(self.account.code().to_string()),
        );
        if !self.analytics.is_empty() {
            out.insert("analytics".to_string(), self.analytics.to_json());
        }
        Value::Object(out)
    }
}

#[cfg(test)]
mod tests {
    use kernel::Id;

    use super::*;

    #[test]
    fn the_address_reads_its_account_and_analytics() {
        let item = Id::from_u128(7);
        let v =
            serde_json::json!({"account": "92", "analytics": {"expense_item": item.to_string()}});
        let a = CostAddress::read_value("expense", Some(&v))
            .unwrap()
            .unwrap();
        assert_eq!(a.account.code(), "92");
        assert_eq!(a.analytics.get("expense_item"), Some(item));
        assert_eq!(a.write_value(), v);
        let no_account = serde_json::json!({"analytics": {"expense_item": item.to_string()}});
        let e = CostAddress::read_value("expense", Some(&no_account)).unwrap_err();
        assert!(e.to_string().contains("рахунок"), "{e}");
        assert_eq!(
            CostAddress::read_value("expense", Some(&serde_json::json!({}))).unwrap(),
            None
        );
    }
}
