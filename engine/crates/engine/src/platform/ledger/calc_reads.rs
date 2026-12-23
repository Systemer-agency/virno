//! What the calculators read besides the books ([`Reads`], `Calculator::reads`) and the keys that a
//! change of it makes dirty.
//!
//! A calculator replays a key against the books before each of its documents. The books are rows of
//! recorders, so their changes make the keys dirty by themselves. What it reads besides them (the
//! records of an information register, such as the exchange rates and the accounting policy, and
//! the cards of a catalog, such as the kind of a counterparty or the currency of a contract)
//! changes without a row. Without this module such a change would leave the derived rows as they
//! were (a back-dated rate would leave the claim of a return over the debt at the old rate), and
//! only a repost of an earlier document of the key would replay it. The early cutoff of a repost
//! ([`super::cutoff`]) stops even that, so the rule lives here, where the change is written:
//!
//! * a record, valid from a day, of an information register that a calculator declares
//!   ([`Reads::info`]) makes every key of the watched registers dirty from that day for the
//!   organization of the record (for every organization if the record is database-wide):
//!   [`WriteCtx::dirty_info_readers`], which the writer of the records calls for every write and
//!   deletion;
//! * a change of the fields that the books read (`DataClass::ClosingInput` or `PostingInput`; every
//!   field of a catalog without classes) on a card of a catalog that a calculator declares
//!   ([`Reads::cards`]) makes dirty, from the first open day, the keys that name the card in a
//!   dimension of that catalog (every key of a watched register without such a dimension):
//!   [`WriteCtx::dirty_card_readers`], which the update of a card calls. For a catalog it reads the
//!   way a posting reads it ([`Reads::posted_cards`]: the item of a line of a posting it rebuilds),
//!   these are the keys moved by the documents that name the card, from the first open day
//!   (`keys_of_documents_naming`);
//! * a write, for an organization (for every organization if the rows have none) from a day, to a
//!   module table that a calculator reads across documents ([`Reads::tables`]) makes every key of
//!   the watched registers dirty from that day (from the first open day of the books for a table
//!   without a date): [`WriteCtx::dirty_table_readers`], which [`WriteCtx::write_own`], the only
//!   way to write such a table, calls; the module that writes it calls nothing. For the rows of one
//!   document in a table keyed by documents, written by [`WriteCtx::write_own_of`]
//!   ([`WriteCtx::dirty_document_table_readers`]), a calculator that reads them only as facts of
//!   the document of its step ([`Reads::document_tables`]) gets the keys the document moves, and
//!   one that reads the table across documents ([`Reads::tables`]: the registrations of the
//!   adjustments of a month in the share of ст. 199 ПКУ) gets every key of the organization, as
//!   above. A state of the document that no reader across documents sees (the state «не подано»
//!   kept in step with the posting of a tax invoice: they read only the states of a submission),
//!   written by [`WriteCtx::keep_own_of`], makes dirty only the keys of the readers of its rows.
//!
//! The days of a locked period are left as they are (the closing reports the months as needing a
//! reclose, as for a document): the keys are dirty from the day after the lock date.
//!
//! **The run checks the declaration instead of trusting it:** while a calculator runs, its reads
//! are captured by the classes of the judgements (`platform::verdict::capture`; module tables by
//! their names, as the authorizer saw the statements of `own_tables()`). Reading an information
//! register, a catalog or a module table that it does not declare is a program error
//! ([`undeclared`], `WriteCtx::as_calculator`) in every test build (the cases, the gate), so a new
//! read without its declaration fails its first case.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use kernel::{Id, Moment};
use serde_json::Value;

use crate::calc::{Calculator, Reads};
use crate::catalog::CatalogItem;
use crate::ctx::{DirtyEntry, WriteCtx};
use crate::error::Result;
use crate::fields::Row;
use crate::platform::analytics::resolve::{WRITE_READS_CARDS, WRITE_READS_INFO};
use crate::platform::ledger::columns::DataClass;
use crate::platform::ledger::writer::{ChangeFrom, InputClass};
use crate::platform::verdict::{Input, What};

/// The reads in `inputs` and `tables` (captured while a calculator ran) that `reads` does not
/// declare: records of information registers, cards of catalogs and module tables, by their codes
/// (`Info:<register>`, `Card:<catalog>`, `Table:<name>`). The books and the documents are not
/// listed: their changes are rows of recorders.
pub(crate) fn undeclared(
    reads: Reads,
    inputs: &BTreeSet<Input>,
    tables: &BTreeSet<String>,
) -> Vec<String> {
    let tables = tables
        .iter()
        .filter(|t| {
            !reads.tables.contains(&t.as_str()) && !reads.document_tables.contains(&t.as_str())
        })
        .map(|t| format!("Table:{t}"));
    inputs
        .iter()
        .filter_map(|i| match &i.what {
            What::Class(c) => match c {
                InputClass::Info(r)
                    if !reads.info.contains(&r.as_str())
                        && !WRITE_READS_INFO.contains(&r.as_str()) =>
                {
                    Some(c.code())
                }
                InputClass::Card(k)
                    if !reads.cards.contains(&k.as_str())
                        && !reads.reads_posted(k)
                        && !WRITE_READS_CARDS.contains(&k.as_str()) =>
                {
                    Some(c.code())
                }
                // The books, the documents and the rest: their changes are rows of recorders.
                InputClass::Info(_)
                | InputClass::Card(_)
                | InputClass::Entries
                | InputClass::Movements(_)
                | InputClass::Document(_)
                | InputClass::Module(_)
                | InputClass::Norms
                | InputClass::Reference
                | InputClass::ClosingRecord
                | InputClass::Lock
                | InputClass::Accounts
                | InputClass::Settings => None,
            },
            What::Every(_) | What::AnyOfOrg | What::OtherOrgs => None,
        })
        .chain(tables)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// For a calculator that reads the cards its documents name ([`Reads::ANY_POSTED`]): the cards it
/// read although no document it read names them, of the catalogs it does not declare by name
/// ([`Reads::cards`], [`Reads::posted_cards`]). They are cards read by id (`Card:<catalog>#<id>`: a
/// card found through another card, the cash desk of a store), reads not by id (`Card:<catalog>`: a
/// list, a code), and reads by the value of a field (`Card:<catalog>.<field>`) that its catalog
/// does not declare it is found by (`CatalogTypeMeta::found_by`) or that no document names. A
/// change of such a card replays the keys of the documents that name it or the value it is found by
/// ([`WriteCtx::dirty_card_readers`]), so a change of a card that none of them names would replay
/// nothing. Any other calculator names its catalogs ([`undeclared`]).
pub(crate) fn unnamed(
    reads: Reads,
    cards: &crate::platform::verdict::capture::CardsRead,
    found_by: &dyn Fn(&str, &str) -> bool,
) -> Vec<String> {
    if !reads.posted_cards.contains(&Reads::ANY_POSTED) {
        return Vec::new();
    }
    let declared = |k: &str| reads.cards.contains(&k) || reads.posted_cards.contains(&k);
    cards
        .by_id
        .iter()
        .filter(|(k, id)| !declared(k) && !cards.named.contains(id))
        .map(|(k, id)| format!("Card:{k}#{id}"))
        .chain(
            cards
                .bulk
                .iter()
                .filter(|k| !declared(k))
                .map(|k| format!("Card:{k}")),
        )
        .chain(
            cards
                .by_field
                .iter()
                .filter(|(k, f, v)| !declared(k) && !(found_by(k, f) && cards.named.contains(v)))
                .map(|(k, f, _)| format!("Card:{k}.{f}")),
        )
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Whether changing a card of `catalog` from `old` to `new` changes what the books read: a field of
/// the class `ClosingInput` or `PostingInput` (the kind of an item, which its postings turn into
/// accounts), or any field of a catalog without classes (and a field of a classified catalog that
/// no module classified). A `Protected` or `Technical` field (the SKU of an item, its name in
/// English) replays nothing: if it did, a change of one item's SKU in the full `demo_trade` with
/// its history open would replay the settlements of every buyer of the item for 10 minutes.
fn input_changed(app: &crate::App, catalog: &str, old: &Row, new: &Row) -> bool {
    let classes: Vec<_> = app.card_field_classes(catalog).collect();
    // saturate: a field the card does not hold is blank
    let field = |v: &Row, k: &str| v.get(k).cloned().unwrap_or(Value::Null);
    let keys: BTreeSet<&str> = [old, new]
        .iter()
        .flat_map(|m| m.keys().map(String::as_str))
        .collect();
    keys.into_iter().any(|k| {
        let read = classes
            .iter()
            .find(|c| c.key == k)
            .is_none_or(|c| matches!(c.class, DataClass::ClosingInput | DataClass::PostingInput));
        read && field(old, k) != field(new, k)
    })
}

/// The calculators of `app` that declare a read `pick` ([`Reads`]).
fn readers(app: &crate::App, pick: impl Fn(Reads) -> bool) -> Vec<&std::sync::Arc<dyn Calculator>> {
    app.calculators()
        .iter()
        .filter(|c| pick(c.reads()))
        .collect()
}

impl WriteCtx<'_> {
    /// The organizations that a change of `org` touches: that one, or every organization for a
    /// database-wide change.
    fn touched_orgs(&self, org: Option<&Id>) -> Result<Vec<Id>> {
        Ok(match org {
            Some(o) => vec![*o],
            None => self.read().organizations()?.iter().map(|o| o.id).collect(),
        })
    }

    /// The first day of `org`, not before `from`, that a recalculation may change: a date in the
    /// locked period moves to the day after the lock date (`None` if there is no such day, as the
    /// lock date is the last day).
    fn open_from(&self, org: &Id, from: NaiveDate) -> Result<Option<NaiveDate>> {
        Ok(match self.lock_date(org)? {
            Some(lock) if from <= lock => lock.succ_opt(),
            _ => Some(from),
        })
    }

    /// Marks `keys` dirty for `calc` and delivers them to it alone (the others did not read what
    /// changed). They have no recorder, so the cutoff of a repost never applies to them.
    fn mark_for(&mut self, calc: &dyn Calculator, keys: Vec<DirtyEntry>) {
        for mut e in keys {
            e.for_calculator = Some(calc.code().to_string());
            self.mark_dirty(e);
        }
    }

    /// A record of the information register `register` of `org` (`None` if database-wide), valid
    /// from `from`, was written or deleted: every calculator that reads the register
    /// ([`Reads::info`]) gets the keys of the watched registers from `from` (module docs).
    pub(crate) fn dirty_info_readers(
        &mut self,
        register: &str,
        org: Option<&Id>,
        from: NaiveDate,
    ) -> Result<()> {
        // The rules that the write path reads for every calculator (`resolve::WRITE_READS_INFO`).
        let core = WRITE_READS_INFO.contains(&register);
        let readers = readers(self.app(), |r| core || r.info.contains(&register));
        self.dirty_watched(&readers, org, ChangeFrom::Date(from))
    }

    /// The module table `table` was written (`write_own`) for `org` (`None` for rows of no
    /// organization) from `from`: every calculator that reads it ([`Reads::tables`], and
    /// [`Reads::document_tables`], since these rows belong to no particular document) gets the keys
    /// of the watched registers from that day, or from the first day of the books for a table
    /// without a date (module docs).
    pub(crate) fn dirty_table_readers(
        &mut self,
        table: &str,
        org: Option<&Id>,
        from: ChangeFrom,
    ) -> Result<()> {
        let readers = readers(self.app(), |r| {
            r.tables.contains(&table) || r.document_tables.contains(&table)
        });
        self.dirty_watched(&readers, org, from)
    }

    /// The rows of the document `doc` of `org` in the module table `table` were written
    /// (`write_own_of`) from `from`. A calculator that reads them as facts of the document of its
    /// step ([`Reads::document_tables`]) gets the keys of the watched registers that the document
    /// moves, from `from` but not before the first open day. One that reads the table across
    /// documents ([`Reads::tables`]) gets every key of the organization from `from`, unless `seen`
    /// is false: a state that no reader across documents sees (`keep_own_of`, module docs).
    pub(crate) fn dirty_document_table_readers(
        &mut self,
        table: &str,
        org: &Id,
        doc: &Id,
        from: ChangeFrom,
        seen: bool,
    ) -> Result<()> {
        if seen {
            let across = readers(self.app(), |r| r.tables.contains(&table));
            self.dirty_watched(&across, Some(org), from)?;
        }
        let readers = readers(self.app(), |r| r.document_tables.contains(&table));
        if readers.is_empty() {
            return Ok(());
        }
        let org = *org;
        let start = match from {
            ChangeFrom::Date(day) => day,
            ChangeFrom::Start => match self.first_movement_date(&org)? {
                Some(first) => first,
                None => return Ok(()),
            },
        };
        let Some(from) = self.open_from(&org, start)? else {
            return Ok(());
        };
        let app = self.app();
        for calc in &readers {
            let mut keys = Vec::new();
            for register in crate::calc::watched(app, calc.as_ref()) {
                let width = app.register_def(register)?.dims.len();
                let mut stmt = self.conn().prepare_cached(
                    "SELECT DISTINCT d1, d2, d3, d4, d5, d6 FROM led_core_reg_movements
                      WHERE org_id = ?1 AND recorder_id = ?2 AND register = ?3",
                )?;
                let rows = stmt.query_map(rusqlite::params![org, doc, register], |r| {
                    (0..6)
                        .map(|i| r.get::<_, Option<String>>(i))
                        .collect::<rusqlite::Result<Vec<_>>>()
                })?;
                for dims in rows {
                    let mut dims = dims?;
                    dims.truncate(width);
                    keys.push(DirtyEntry {
                        register: register.to_string(),
                        org,
                        dims,
                        moment: Moment::start_of(from),
                        part: "primary".into(),
                        by_engine: true,
                        for_calculator: None,
                        recorder: None,
                    });
                }
            }
            self.mark_for(calc.as_ref(), keys);
        }
        Ok(())
    }

    /// Marks every key of the registers that `readers` watch dirty for each of them, for `org`
    /// (`None`: every organization), from `from` but not before the first open day.
    fn dirty_watched(
        &mut self,
        readers: &[&std::sync::Arc<dyn Calculator>],
        org: Option<&Id>,
        from: ChangeFrom,
    ) -> Result<()> {
        if readers.is_empty() {
            return Ok(());
        }
        let app = self.app();
        for org in self.touched_orgs(org)? {
            let start = match from {
                ChangeFrom::Date(day) => day,
                // From the first day of its books; without movements there is nothing to replay.
                ChangeFrom::Start => match self.first_movement_date(&org)? {
                    Some(first) => first,
                    None => continue,
                },
            };
            let Some(from) = self.open_from(&org, start)? else {
                continue;
            };
            for calc in readers {
                let watched: BTreeSet<&str> = crate::calc::watched(app, calc.as_ref())
                    .into_iter()
                    .collect();
                let keys = self.calculated_keys(&org, from, &watched)?;
                self.mark_for(calc.as_ref(), keys);
            }
        }
        Ok(())
    }

    /// A card changed from `old` to `new`. If a field that the books read changed
    /// ([`input_changed`]), every calculator that reads the catalog ([`Reads::cards`]) gets, from
    /// the first open day, the keys that name the card in a dimension of the catalog, or every key
    /// of a watched register without such a dimension (module docs).
    pub(crate) fn dirty_card_readers(
        &mut self,
        old: &CatalogItem,
        new: &CatalogItem,
    ) -> Result<()> {
        let _perf = store::perf::span("card:dirty");
        let catalog = new.catalog_type.as_str();
        // A catalog of the key is replayed by its keys, not by the documents that name it.
        let posted = readers(self.app(), |r| {
            r.reads_posted(catalog) && !r.cards.contains(&catalog)
        });
        // The cards that the write path reads for every calculator (`resolve::WRITE_READS_CARDS`).
        let core = WRITE_READS_CARDS.contains(&catalog);
        let readers = readers(self.app(), |r| core || r.cards.contains(&catalog));
        if (readers.is_empty() && posted.is_empty())
            || !input_changed(self.app(), catalog, &old.data, &new.data)
        {
            return Ok(());
        }
        let app = self.app();
        let mut orgs = self.touched_orgs(new.org.as_ref())?;
        if old.org != new.org {
            orgs.extend(self.touched_orgs(old.org.as_ref())?);
        }
        orgs.sort_unstable();
        orgs.dedup();
        let card = new.id.to_string();
        // The values a posting finds the card by (`CatalogTypeMeta::found_by`), before and after.
        let through: BTreeSet<String> = app
            .catalog_meta(catalog)
            .into_iter()
            .flat_map(|m| m.found_by.iter())
            .flat_map(|f| [old.data.get(f), new.data.get(f)])
            .filter_map(|v| v.and_then(Value::as_str).map(str::to_string))
            .filter(|v| !v.is_empty())
            .collect();
        for org in orgs {
            // From the first day of its books; without movements there is nothing to replay.
            let Some(first) = self.first_movement_date(&org)? else {
                continue;
            };
            let Some(from) = self.open_from(&org, first)? else {
                continue;
            };
            for calc in &readers {
                let watched = crate::calc::watched(app, calc.as_ref());
                // The dimensions of the catalog in the registers it watches (0-based).
                let naming: Vec<(&str, usize, Vec<usize>)> = watched
                    .iter()
                    // saturate: a watched register this build does not define has no keys
                    .filter_map(|r| app.register_def(r).ok().map(|d| (*r, d)))
                    .map(|(r, d)| {
                        let dims = d
                            .dims
                            .iter()
                            .enumerate()
                            .filter(|(_, x)| x.ref_type.as_deref() == Some(catalog))
                            .map(|(i, _)| i)
                            .collect();
                        (r, d.dims.len(), dims)
                    })
                    .collect();
                let mut keys = Vec::new();
                if naming.iter().any(|(_, _, dims)| !dims.is_empty()) {
                    // A card of a key dimension: the keys that name it.
                    for (register, width, dims) in &naming {
                        keys.extend(self.keys_naming(register, *width, &org, from, dims, &card)?);
                    }
                } else {
                    // A classified card that is in no key (`placement_errors`): every key.
                    let all: BTreeSet<&str> = watched.into_iter().collect();
                    keys.extend(self.calculated_keys(&org, from, &all)?);
                }
                self.mark_for(calc.as_ref(), keys);
            }
            for calc in &posted {
                let mut keys = Vec::new();
                for register in crate::calc::watched(app, calc.as_ref()) {
                    keys.extend(self.keys_of_documents_naming(register, &org, from, &card)?);
                    // A card found by the value of its field: the documents name the value.
                    for value in &through {
                        keys.extend(self.keys_of_documents_naming(register, &org, from, value)?);
                    }
                }
                self.mark_for(calc.as_ref(), keys);
            }
        }
        Ok(())
    }

    /// The keys of `register` for `org` moved on or after `from` by documents whose body names
    /// `card` (a line of goods names its item), each dirty from the start of the first day such a
    /// document moved it. A calculator reads a card of [`Reads::posted_cards`] while rebuilding the
    /// posting of such a document (`settlement_split`, `Writes::reposts`), so only their keys
    /// change. No document names a classifier found by its code (a tax, an expense item): a posting
    /// uses only its id (a subconto), none of its fields.
    fn keys_of_documents_naming(
        &self,
        register: &str,
        org: &Id,
        from: NaiveDate,
        card: &str,
    ) -> Result<Vec<DirtyEntry>> {
        let width = self.app().register_def(register)?.dims.len();
        let mut stmt = self.conn().prepare_cached(
            "SELECT m.d1, m.d2, m.d3, m.d4, m.d5, m.d6, MIN(m.date)
               FROM led_core_reg_movements m
               JOIN pri_core_documents d ON d.id = m.recorder_id
              WHERE m.register = ?1 AND m.org_id = ?2 AND m.date >= ?3
                AND instr(d.body, ?4) > 0
              GROUP BY m.d1, m.d2, m.d3, m.d4, m.d5, m.d6",
        )?;
        let rows = stmt.query_map(rusqlite::params![register, org, from, card], |r| {
            let dims = (0..6)
                .map(|i| r.get::<_, Option<String>>(i))
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok((dims, r.get::<_, NaiveDate>(6)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (mut dims, first) = row?;
            dims.truncate(width);
            out.push(DirtyEntry {
                register: register.to_string(),
                org: *org,
                dims,
                moment: Moment::start_of(first),
                part: "primary".into(),
                by_engine: true,
                for_calculator: None,
                recorder: None,
            });
        }
        Ok(out)
    }

    /// The keys of `register` (`width` dimensions) for `org` that have movements on or after `from`
    /// and hold `card` in one of the dimensions `dims` (0-based), dirty from the start of `from`.
    fn keys_naming(
        &self,
        register: &str,
        width: usize,
        org: &Id,
        from: NaiveDate,
        dims: &[usize],
        card: &str,
    ) -> Result<Vec<DirtyEntry>> {
        let mut out = Vec::new();
        for &d in dims {
            // The column of the dimension: `d1`..`d6`, by its position in the declaration.
            let sql = format!(
                "SELECT DISTINCT d1, d2, d3, d4, d5, d6 FROM led_core_reg_movements
                 WHERE register = ?1 AND org_id = ?2 AND date >= ?3 AND d{} = ?4",
                crate::platform::sql::int(d + 1)
            );
            let mut stmt = self.conn().prepare_cached(&sql)?;
            let rows = stmt.query_map(rusqlite::params![register, org, from, card], |r| {
                (0..6)
                    .map(|i| r.get::<_, Option<String>>(i))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })?;
            for dims in rows {
                let mut dims = dims?;
                dims.truncate(width);
                out.push(DirtyEntry {
                    register: register.to_string(),
                    org: *org,
                    dims,
                    moment: Moment::start_of(from),
                    part: "primary".into(),
                    by_engine: true,
                    for_calculator: None,
                    recorder: None,
                });
            }
        }
        Ok(out)
    }
}

/// Postings read the field they find a card by (`CatalogTypeMeta::found_by`: `found_by` holds
/// catalog-field pairs). On a classified card such a field must be `closing_input` or
/// `posting_input` (`class_of` gives the class of the field; `None` is a catalog or a field without
/// a class, which every change replays). Otherwise a change of it would replay nothing
/// ([`input_changed`]) and the documents of the old and the new value would keep stale postings
/// (D05, `AppBuilder::build`).
pub(crate) fn found_by_errors<'a>(
    found_by: impl Iterator<Item = (&'a str, &'a str)>,
    class_of: &dyn Fn(&str, &str) -> Option<DataClass>,
) -> Vec<String> {
    found_by
        .filter_map(|(catalog, field)| match class_of(catalog, field) {
            Some(class @ (DataClass::Protected | DataClass::Technical | DataClass::Analytic)) => {
                Some(format!(
                    "D05 довідник «{catalog}»: поле «{field}», за яким проведення знаходить картку, \
                     має клас {} — проведення його читає: клас «вхід закриття» або «вхід \
                     проведення»",
                    class.code()
                ))
            }
            _ => None,
        })
        .collect()
}

/// Checks where each catalog declared by a calculator goes (`AppBuilder::build`):
///
/// * a catalog of [`Reads::cards`] is a dimension of a watched register (`key_catalogs`: the keys
///   that name a card are replayed) or is classified (only a change of a `ClosingInput` or
///   `PostingInput` field replays every key of the organization, so the phone of a card causes no
///   full replay);
/// * a catalog of [`Reads::posted_cards`] is not in a key and is not a card that the closing reads
///   (`closing_card`: a `ClosingInput` field; the organization, which no document body names, is
///   replayed whole). Its change replays the keys of the documents that name the card, not those of
///   the card or of the organization. An item, classified by what its postings read
///   (`PostingInput`), is such a catalog;
/// * a table of [`Reads::tables`] or [`Reads::document_tables`] is an input table of a module
///   (`input_table`: of the tiers `pri` and `led`, written only by `write_own`; nothing writes the
///   table of a module that is not in the build), otherwise no write to it would replay the keys;
/// * a table of [`Reads::document_tables`] is keyed by a document (`document_table`: its rows are
///   written by `write_own_of`) and is not also read across documents.
#[expect(
    clippy::too_many_arguments,
    reason = "the build passes what it knows of the catalogs and the tables, one closure each"
)]
pub(crate) fn placement_errors(
    code: &str,
    module: &str,
    reads: Reads,
    reposts: bool,
    key_catalogs: &[&str],
    classified: &dyn Fn(&str) -> bool,
    closing_card: &dyn Fn(&str) -> bool,
    input_table: &dyn Fn(&str) -> bool,
    document_table: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut out = Vec::new();
    if reads.posted_cards.contains(&Reads::ANY_POSTED) && !reposts {
        out.push(format!(
            "D05 [{module}] калькулятор «{code}»: «будь-який довідник, який називає документ» \
             оголошує лише калькулятор, що перебудовує проведення документів; інший називає свої \
             довідники"
        ));
    }
    for (field, t) in reads.tables.iter().map(|t| ("Reads::tables", t)).chain(
        reads
            .document_tables
            .iter()
            .map(|t| ("Reads, рядки документа", t)),
    ) {
        if !input_table(t) {
            out.push(format!(
                "D05 [{module}] калькулятор «{code}»: таблиця «{t}» ({field}) не є таблицею \
                 модуля шару pri чи led — її запис не зробив би його ключі брудними"
            ));
        }
    }
    for t in reads.document_tables {
        if !document_table(t) {
            out.push(format!(
                "D05 [{module}] калькулятор «{code}»: таблиця «{t}» (Reads, рядки документа) не \
                 має ключа, що посилається на документи, — її рядки не є фактами документа"
            ));
        }
        if reads.tables.contains(t) {
            out.push(format!(
                "D05 [{module}] калькулятор «{code}»: таблицю «{t}» оголошено і як прочитану \
                 через документи організації, і як факт документа свого кроку — оберіть одне"
            ));
        }
    }
    for c in reads.cards {
        if !key_catalogs.contains(c) && !classified(c) {
            out.push(format!(
                "D05 [{module}] калькулятор «{code}»: довідник «{c}» (Reads::cards) не є виміром \
                 регістра, за яким він стежить, і його поля не класифіковано — зміна будь-якого поля \
                 перерахувала б усю організацію; такий довідник оголошують серед \
                 прочитаних як проведення"
            ));
        }
    }
    for c in reads
        .posted_cards
        .iter()
        .filter(|c| **c != Reads::ANY_POSTED)
    {
        if key_catalogs.contains(c) || closing_card(c) || reads.cards.contains(c) {
            out.push(format!(
                "D05 [{module}] калькулятор «{code}»: довідник «{c}», прочитаний як проведення, \
                 є виміром його ключа або його поля читає закриття (клас «вхід закриття») — його зміну \
                 калькулятор має відпрацювати сам (Reads::cards)"
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::verdict::capture::CardsRead;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    /// A calculator that reads the cards its documents name (`Reads::ANY_POSTED`) must not read a
    /// card that none of the documents it read names (such as the cash desk of a store, found
    /// through the store), nor a catalog other than by id, unless it names the catalog.
    #[test]
    fn a_calculator_of_the_cards_its_documents_name_reads_no_other_card() {
        const ANY: Reads = Reads {
            cards: &["contract"],
            posted_cards: &[Reads::ANY_POSTED, "tax"],
            ..Reads::NOTHING
        };
        let cards = CardsRead {
            by_id: [
                ("item", "i1"),
                ("retail.store", "s1"),
                ("cash_desk", "c1"),
                ("contract", "k1"),
                ("tax", "t1"),
            ]
            .iter()
            .map(|(k, id)| ((*k).to_string(), (*id).to_string()))
            .collect(),
            bulk: set(&["expense_item", "tax"]),
            // The store of a warehouse the receipt names (declared), of another one, and a cash
            // desk by a field nobody declared.
            by_field: [
                ("retail.store", "warehouse", "w1"),
                ("retail.store", "warehouse", "w2"),
                ("cash_desk", "store", "s1"),
            ]
            .iter()
            .map(|(k, f, v)| ((*k).to_string(), (*f).to_string(), (*v).to_string()))
            .collect(),
            // The Z-report names its store, its warehouse and its item, not the cash desk.
            named: set(&["i1", "s1", "w1", "2026-03-05"]),
        };
        let found_by = |k: &str, f: &str| k == "retail.store" && f == "warehouse";
        assert_eq!(
            unnamed(ANY, &cards, &found_by),
            vec![
                "Card:cash_desk#c1".to_string(),
                "Card:cash_desk.store".to_string(),
                "Card:expense_item".to_string(),
                "Card:retail.store.warehouse".to_string(),
            ]
        );
        // A calculator that names its catalogs: `undeclared` judges it, not this.
        let named = Reads {
            posted_cards: &["item"],
            ..ANY
        };
        let named = Reads {
            posted_cards: &["item", "cash_desk", "expense_item", "retail.store"],
            ..named
        };
        assert!(unnamed(named, &cards, &found_by).is_empty());
    }

    /// A field by which a posting finds a classified card must not be `protected`, `technical` or
    /// `analytic`: a change of it would replay nothing.
    #[test]
    fn a_field_a_posting_finds_a_card_by_is_read_by_the_postings() {
        let class_of = |k: &str, f: &str| match (k, f) {
            ("item", "sku") => Some(DataClass::Protected),
            ("item", "uktzed") => Some(DataClass::PostingInput),
            ("organization", "edrpou") => Some(DataClass::ClosingInput),
            ("org_note", "stamp") => Some(DataClass::Technical),
            ("account_view", "cut") => Some(DataClass::Analytic),
            // A catalog without classes: every change of it replays.
            _ => None,
        };
        let pairs = [
            ("item", "sku"),
            ("item", "uktzed"),
            ("organization", "edrpou"),
            ("org_note", "stamp"),
            ("account_view", "cut"),
            ("retail.store", "warehouse"),
        ];
        let errors = found_by_errors(pairs.into_iter(), &class_of);
        let fields: Vec<&str> = errors
            .iter()
            .map(|e| {
                e.split('«')
                    .nth(2)
                    .and_then(|x| x.split('»').next())
                    .unwrap_or("")
            })
            .collect();
        assert_eq!(fields, vec!["sku", "stamp", "cut"], "{errors:#?}");
        assert!(
            errors[0].starts_with("D05 довідник «item»: поле «sku»"),
            "{}",
            errors[0]
        );
        assert!(errors[0].contains("має клас protected"), "{}", errors[0]);
    }
}
