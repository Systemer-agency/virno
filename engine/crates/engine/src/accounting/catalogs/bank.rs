//! [`BankAccountRef`]: a payment account's details as one value, the IBAN and the bank.
//! The МФО is not a separate field: it is the bank code inside a Ukrainian IBAN (positions 5–10,
//! постанова Правління НБУ від 28.12.2018 № 162 (unverified)), so it cannot disagree with the IBAN.

use kernel::{Iban, Mfo, ValueError};

use crate::error::Result;
use crate::platform::reference::{RefSet, ReferenceSetDef, RowType, SetRow, SetTarget};
use crate::posting::BoundedReads;

/// The data of a row of the `engine.banks` set (schema 1): the key is the МФО, the name is the
/// bank's name.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BankRow {
    /// The bank's short name (blank means use the name).
    #[serde(default)]
    pub short_name: Option<String>,
}

/// The set of banks by МФО (a database table), for the bank of a Ukrainian IBAN whose card keeps no
/// bank name.
pub const BANKS_SET: ReferenceSetDef = ReferenceSetDef {
    code: "engine.banks",
    label: "Банки за МФО",
    schema: 1,
    target: SetTarget::Table,
    rows: RowType::of::<BankRow>(),
    check: Some(check_banks),
};

/// The rows of the set in a database.
pub const BANKS: RefSet<BankRow> = RefSet::new("engine.banks");

/// A row's key is an МФО: six digits.
fn check_banks(rows: &[SetRow]) -> Vec<String> {
    rows.iter()
        .filter(|r| Mfo::parse(&r.key).is_err() || r.name.trim().is_empty())
        .map(|r| {
            format!(
                "рядок «{}»: ключ — МФО з шести цифр, назва банку обов'язкова",
                r.key
            )
        })
        .collect()
}

/// Bank names by МФО from a database's `engine.banks` set, read once for a form that names several
/// banks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BankNames(std::collections::BTreeMap<String, String>);

impl BankNames {
    /// The banks of the database (none if the set is not loaded).
    pub fn load<C: BoundedReads + ?Sized>(reads: &C) -> Result<BankNames> {
        Ok(BankNames(
            BANKS
                .rows(reads)?
                .into_iter()
                .map(|r| (r.key, r.name))
                .collect(),
        ))
    }

    /// The bank with this МФО.
    pub fn of_mfo(&self, mfo: &str) -> Option<&str> {
        self.0.get(mfo.trim()).map(String::as_str)
    }

    /// The bank of a Ukrainian IBAN by its МФО; blank if unknown, to be filled in by hand.
    pub fn of_iban(&self, iban: &str) -> String {
        crate::accounting::print_party::iban_mfo(iban)
            .and_then(|m| self.of_mfo(&m).map(str::to_string))
            // saturate: a bank not found by its МФО gets a blank name, to fill in by hand
            .unwrap_or_default()
    }
}

/// The name of the bank with the МФО `mfo` (from the `engine.banks` set); `None` if the set does
/// not name the bank or is not loaded, so the field stays blank for the accountant to fill and
/// nothing wrong is put in.
pub fn bank_by_mfo<C: BoundedReads + ?Sized>(reads: &C, mfo: &str) -> Result<Option<String>> {
    let mfo = mfo.trim();
    if mfo.is_empty() {
        return Ok(None);
    }
    Ok(BANKS.of_key(reads, mfo)?.into_iter().next().map(|r| r.name))
}

/// A bank account in payment details: a checked [`Iban`] and its bank's name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BankAccountRef {
    iban: Iban,
    bank: Option<String>,
}

impl BankAccountRef {
    /// The account of an IBAN (spaces and case ignored, by the single IBAN policy of
    /// `kernel::Iban`) with the bank as given (blank means none).
    pub fn parse(iban: &str, bank: Option<&str>) -> Result<Self, ValueError> {
        Ok(BankAccountRef {
            iban: Iban::parse(iban)?,
            bank: bank
                .map(str::trim)
                .filter(|b| !b.is_empty())
                .map(str::to_string),
        })
    }

    /// The IBAN.
    pub fn iban(&self) -> &Iban {
        &self.iban
    }

    /// The МФО of the bank: the bank code of a Ukrainian IBAN.
    pub fn mfo(&self) -> Option<Mfo> {
        self.iban.mfo()
    }

    /// The bank: the given name, else the bank known by the МФО of the IBAN ([`bank_by_mfo`]).
    pub fn bank<C: BoundedReads + ?Sized>(&self, reads: &C) -> Result<Option<String>> {
        if let Some(b) = &self.bank {
            return Ok(Some(b.clone()));
        }
        match self.mfo() {
            Some(m) => bank_by_mfo(reads, m.as_str()),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mfo_and_the_bank_follow_the_iban() {
        let a = BankAccountRef::parse("ua21 3223 1300 0002 6007 2335 6600 1", None).unwrap();
        assert_eq!(a.iban().as_str(), "UA213223130000026007233566001");
        assert_eq!(
            a.mfo().map(|m| m.as_str().to_string()).as_deref(),
            Some("322313")
        );
        let named =
            BankAccountRef::parse("UA213223130000026007233566001", Some(" АТ «Банк» ")).unwrap();
        assert_eq!(named.bank, Some("АТ «Банк»".to_string()));
        assert!(BankAccountRef::parse("UA213223130000026007233566002", None).is_err());
    }
}
