//! The input classes that a judgement reads, fixed while it computes.
//!
//! A judgement runs inside [`capturing`] (for the organization of the verdict). A typed read of the
//! core notes its class ([`typed`]: the records of an information register is `Info(r)`, the tables
//! of a module is `Module(m)`, …), and the reads it makes inside do not count again. Card and
//! document reads classify **themselves** by what they read ([`own`], then [`note_cards`] /
//! [`note_documents`] in the read of [`crate::ctx::ReadCtx`]): the catalog or document type, with
//! its organization. So a write of a card or document of another type does not cause the verdict to
//! be judged again. A read of another organization's rows (or of every organization's) is
//! [`What::OtherOrgs`]: the stamp knows only the counters of the verdict's organization and of the
//! database, so such a verdict is never taken. A card or document read that noted nothing (a card
//! not found, which may be created later) counts as every class of its kind. Any other read through
//! the context's connection while capturing ([`crate::ctx::ReadCtx`]'s connection, [`raw`]) is
//! [`What::OtherOrgs`]: its SQL names no organization, so it may read the rows of any; a change in
//! another organization is not in the stamp, and the verdict is never taken. Module tables work the
//! same way ([`module_tables`]): a statement of `own_tables_of(org)` reads the rows of `org` (the
//! core binds `:org`), and one of `own_tables()` reads the rows of every organization. So the set
//! is correct by construction: a read nobody classified makes the verdict more expensive, never
//! wrong.

use std::cell::RefCell;
use std::collections::BTreeSet;

use kernel::Id;
use rusqlite::Connection;

use super::{Input, Kind, What};
use crate::platform::ledger::writer::InputClass;

struct Frame {
    conn: usize,
    /// The organization of the verdict: the marks of its scope and of the database are checked.
    org: Id,
    inputs: BTreeSet<Input>,
    /// The number of open typed reads: their reads of the connection count as classified.
    typed: u32,
    /// The number of open self-classifying reads ([`own`]): what they note classifies their reads
    /// of the connection.
    own: u32,
    /// The number of notes made ([`note_cards`], [`note_documents`]): a self-classifying read that
    /// noted nothing counts as every class of its kind.
    notes: u64,
    /// The module tables read ([`note_module_tables`]): a verdict's class `Module(m)` has the
    /// granularity of a module, whereas a calculator declares the tables themselves
    /// (`Calculator::reads`, `platform::ledger::calc_reads`).
    tables: BTreeSet<String>,
    /// The run of a calculator ([`capturing_calculator`]): the documents read note what their
    /// bodies name ([`note_document_named`]).
    calculator: bool,
    /// The cards read by id, the catalogs read other than by id, and the ids that the documents
    /// read name: a calculator that reads the cards its documents name
    /// ([`crate::calc::Reads::ANY_POSTED`]) reads no other card
    /// (`platform::ledger::calc_reads::unnamed`). In test builds only.
    cards: CardsRead,
}

/// What a run of a calculator read of the cards ([`capturing_calculator`]; in a build of the
/// tests only).
#[derive(Debug, Default, Clone)]
pub(crate) struct CardsRead {
    /// The cards read by id: `(catalog, id)`.
    pub by_id: BTreeSet<(String, String)>,
    /// The catalogs read not by id (a list, a search by code or by owner).
    pub bulk: BTreeSet<String>,
    /// The catalogs read by the values of a field (`CatalogFilter::data_in`): `(catalog, field,
    /// value)`.
    pub by_field: BTreeSet<(String, String, String)>,
    /// The text values the bodies of the documents read hold (the ids of the cards they name).
    pub named: BTreeSet<String>,
}

impl CardsRead {
    fn extend(&mut self, other: CardsRead) {
        self.by_id.extend(other.by_id);
        self.bulk.extend(other.bulk);
        self.by_field.extend(other.by_field);
        self.named.extend(other.named);
    }
}

thread_local! {
    static FRAMES: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
}

fn key(conn: &Connection) -> usize {
    std::ptr::from_ref(conn).addr()
}

/// Runs `f` and returns the classes of the input it read on `conn`. Nested: an inner judgement's
/// classes are the outer's too.
pub(crate) fn capturing<R>(
    conn: &Connection,
    org: &Id,
    f: impl FnOnce() -> R,
) -> (R, BTreeSet<Input>) {
    let (value, inputs, _) = capturing_tables(conn, org, f);
    (value, inputs)
}

/// [`capturing`] that also returns the tables of the modules `f` read ([`note_module_tables`]).
pub(crate) fn capturing_tables<R>(
    conn: &Connection,
    org: &Id,
    f: impl FnOnce() -> R,
) -> (R, BTreeSet<Input>, BTreeSet<String>) {
    let (value, inputs, tables, _) = capture_frame(conn, org, false, f);
    (value, inputs, tables)
}

/// [`capturing_tables`] of a run of a calculator, which also returns what it read of the cards
/// ([`CardsRead`]: the documents read note the ids their bodies name).
pub(crate) fn capturing_calculator<R>(
    conn: &Connection,
    org: &Id,
    f: impl FnOnce() -> R,
) -> (R, BTreeSet<Input>, BTreeSet<String>, CardsRead) {
    capture_frame(conn, org, true, f)
}

/// [`capturing_tables`]; with `calculator`, [`capturing_calculator`].
fn capture_frame<R>(
    conn: &Connection,
    org: &Id,
    calculator: bool,
    f: impl FnOnce() -> R,
) -> (R, BTreeSet<Input>, BTreeSet<String>, CardsRead) {
    let k = key(conn);
    FRAMES.with(|fr| {
        fr.borrow_mut().push(Frame {
            conn: k,
            org: *org,
            inputs: BTreeSet::new(),
            typed: 0,
            own: 0,
            notes: 0,
            tables: BTreeSet::new(),
            calculator,
            cards: CardsRead::default(),
        })
    });
    struct Pop;
    impl Drop for Pop {
        fn drop(&mut self) {
            FRAMES.with(|fr| {
                let mut fr = fr.borrow_mut();
                if let Some(frame) = fr.pop()
                    && let Some(outer) = fr.iter_mut().rev().find(|o| o.conn == frame.conn)
                {
                    outer.inputs.extend(frame.inputs);
                    outer.tables.extend(frame.tables);
                    outer.cards.extend(frame.cards);
                }
            });
        }
    }
    let pop = Pop;
    let value = f();
    let (inputs, tables, cards) = FRAMES.with(|fr| {
        fr.borrow()
            .last()
            .map(|f| (f.inputs.clone(), f.tables.clone(), f.cards.clone()))
            // saturate: the frame pushed above stays the last one while `pop` lives; if there is
            // none, nothing was read
            .unwrap_or_default()
    });
    drop(pop);
    (value, inputs, tables, cards)
}

/// The card `id` of `catalog` was read by id on `conn`: noted in the innermost judgement
/// capturing on it ([`CardsRead::by_id`]). In a build of the tests only.
pub(crate) fn note_card_id(conn: &Connection, catalog: &str, id: &Id) {
    if !cfg!(debug_assertions) {
        return;
    }
    let k = key(conn);
    FRAMES.with(|fr| {
        if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.conn == k) {
            frame
                .cards
                .by_id
                .insert((catalog.to_string(), id.to_string()));
        }
    });
}

/// The cards of `catalog` were read not by id on `conn` ([`CardsRead::bulk`]). In a build of
/// the tests only.
pub(crate) fn note_cards_bulk(conn: &Connection, catalog: &str) {
    if !cfg!(debug_assertions) {
        return;
    }
    let k = key(conn);
    FRAMES.with(|fr| {
        if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.conn == k) {
            frame.cards.bulk.insert(catalog.to_string());
        }
    });
}

/// Notes that the cards of `catalog` were read on `conn` by the values of their fields `fields`
/// (`data_in` of a filter; a text value is a reference), in [`CardsRead::by_field`]. In test builds
/// only.
pub(crate) fn note_cards_by_field<'v>(
    conn: &Connection,
    catalog: &str,
    fields: impl IntoIterator<Item = (&'v String, &'v Vec<serde_json::Value>)>,
) {
    if !cfg!(debug_assertions) {
        return;
    }
    let k = key(conn);
    FRAMES.with(|fr| {
        if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.conn == k) {
            for (field, values) in fields {
                for v in values {
                    // A reference is a text; any other value as its JSON.
                    let v = v.as_str().map_or_else(|| v.to_string(), str::to_string);
                    frame
                        .cards
                        .by_field
                        .insert((catalog.to_string(), field.clone(), v));
                }
            }
        }
    });
}

/// A document with the body `body` (its JSON) was read while a calculator runs on this thread
/// ([`capturing_calculator`]). The text values it holds (the ids of the cards it names, which the
/// marking finds with `instr(body, id)`, `calc_reads::keys_of_documents_naming`) are noted in the
/// innermost run ([`CardsRead::named`]). In test builds only. The reader of document rows knows no
/// connection, so the run is found by the thread.
pub(crate) fn note_document_named(body: &serde_json::Value) {
    if !cfg!(debug_assertions) {
        return;
    }
    fn walk(v: &serde_json::Value, out: &mut BTreeSet<String>) {
        match v {
            serde_json::Value::String(s) => {
                out.insert(s.clone());
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            serde_json::Value::Object(o) => o.values().for_each(|x| walk(x, out)),
            serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
            }
        }
    }
    FRAMES.with(|fr| {
        if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.calculator) {
            walk(body, &mut frame.cards.named);
        }
    });
}

/// A statement `sql` on the tables of a module was taken on `conn` (`OwnTables::prepare_cached`).
/// `prepared` holds the module tables it read if it was prepared just now (the authorizer,
/// `write_guard::own_statement_reading`). It is empty if the statement came from the connection's
/// cache: then the tables of its first preparation apply, kept by its text (the same text reads the
/// same tables). They are noted in the innermost judgement capturing on `conn`, typed reads
/// included: what a calculator reads from module tables is checked against its declaration. In test
/// builds only, like that check (`WriteCtx::as_calculator`): a release keeps no text.
pub(crate) fn note_module_tables(conn: &Connection, sql: &str, prepared: Vec<String>) {
    use std::collections::HashMap;
    use std::sync::{LazyLock, Mutex, PoisonError};
    /// The tables of the modules each text of a statement read when it was prepared.
    static BY_TEXT: LazyLock<Mutex<HashMap<String, Vec<String>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    // A cached statement that reads outside a judgement leaves nothing to keep or note.
    let capturing = active(conn);
    if !cfg!(debug_assertions) || (prepared.is_empty() && !capturing) {
        return;
    }
    let tables = {
        let mut memo = BY_TEXT.lock().unwrap_or_else(PoisonError::into_inner);
        if prepared.is_empty() {
            match memo.get(sql) {
                Some(t) => t.clone(),
                None => return,
            }
        } else {
            memo.insert(sql.to_string(), prepared.clone());
            prepared
        }
    };
    if !capturing {
        return;
    }
    let k = key(conn);
    FRAMES.with(|fr| {
        if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.conn == k) {
            frame.tables.extend(tables);
        }
    });
}

/// Notes the input tables of the modules, `tables`, that a statement of [`OwnConn`] read when it
/// was prepared (`write_guard::own_statement_reading`; never cached: the authorizer judges each
/// one), in the innermost judgement capturing on `conn`, as [`note_module_tables`] does: what a
/// calculator reads inside the opening of its derived table is checked against its declaration too.
/// In test builds only.
///
/// [`OwnConn`]: crate::platform::ledger::writer::OwnConn
pub(crate) fn note_tables_read(conn: &Connection, tables: Vec<String>) {
    if !cfg!(debug_assertions) || tables.is_empty() {
        return;
    }
    let k = key(conn);
    FRAMES.with(|fr| {
        if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.conn == k) {
            frame.tables.extend(tables);
        }
    });
}

/// How a read through a method of [`crate::posting::PostingReads`] is classified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Class {
    /// A read of the static registry: no input.
    Static,
    /// The class the method names, of any date.
    Fixed(What),
    /// The read classifies itself by what it read ([`own`]): the cards or the documents of a
    /// type and an organization.
    Own(Kind),
    /// No class for the call itself: each read inside it is classified separately (an
    /// organization's profile reads its card and runs module hooks; the name resolver reads after
    /// the call).
    Transparent,
}

/// The class of a read through [`crate::posting::PostingReads`] / [`crate::posting::BoundedReads`],
/// by the name of its method (the names say what the methods read). A method not named here counts
/// as any change, which is correct, only more expensive; the test
/// `every_method_of_the_reads_is_classified` requires a class for every method of the traits, so a
/// new one is classified here at once.
pub(crate) fn of_method(name: &str) -> Class {
    Class::Fixed(match name {
        "app" | "explain" => return Class::Static,
        // A stored set of dimensions never changes: its key is the hash of its pairs, written once
        // (`INSERT … ON CONFLICT DO NOTHING`), so it is no input.
        "dim_set_pairs" => return Class::Static,
        "chart" | "account" => What::Class(InputClass::Accounts),
        "gl_entries"
        | "account_balance"
        | "account_net"
        // core-code: the name of a method of PostingReads classified for a judgement, not the
        // report account_turnovers of report_builder
        | "account_turnovers"
        | "corr_turnovers"
        | "corr_turnovers_by_subconto"
        | "account_saldo"
        | "key_entries"
        | "account_net_of"
        | "recorder_entries"
        | "first_entry_date"
        | "account_balance_of"
        | "account_entries"
        | "account_net_by_second"
        | "account_turnover_by_third"
        // The balance by side and the net of a cost object: the entries and the folds
        // `BY_ANALYTICS` of the entries.
        | "account_balance_by_side"
        | "cost_object_net" => What::Class(InputClass::Entries),
        "balance"
        | "balance_excluding"
        | "balance_total"
        | "balance_total_excluding"
        | "turnovers"
        | "turnovers_excluding"
        | "movements"
        | "has_movements_with_dim"
        | "monthly_net_movements"
        | "negative_spans"
        | "key_balance"
        | "key_balance_excluding"
        | "movements_of_period"
        | "key_balance_total"
        | "key_balance_total_excluding"
        | "key_movements"
        | "recorder_movements"
        | "first_movement_date"
        // The costing requests are the movements of their register to be valued: written with its
        // class (`insert_costing_request`), read noting it (`ReadCtx::costing_requests`).
        | "costing_requests"
        | "costing_requests_at"
        | "recorder_costing_requests" => return Class::Own(Kind::Movements),
        "catalog_item_opt"
        | "catalog_item"
        | "catalog_item_of"
        | "catalog_by_code"
        | "require_catalog_by_code"
        | "organizations"
        | "catalog_items"
        | "catalog_list"
        | "catalog_by_org_code"
        | "catalog_items_of_owner"
        | "repr" => return Class::Own(Kind::Card),
        // Another document's judgement: it captures what it reads itself, and a kept verdict
        // supplies its classes ([`note_inputs`], `verdict::document`).
        "org_profile" | "names" | "document_judgement" => return Class::Transparent,
        // The accounting policy is the last record of its information register.
        "info_history" | "slice_last" | "policy_record" | "rate" | "rate_opt" | "to_uah" => {
            return Class::Own(Kind::Info);
        }
        "document_opt"
        | "document"
        | "document_title"
        | "document_type_of"
        | "document_saved_at"
        | "first_posted_document_date"
        | "last_document_date"
        | "all_documents"
        | "all_document_heads"
        | "documents"
        | "document_exists"
        | "first_document"
        | "documents_page"
        | "documents_of_period"
        | "documents_naming"
        | "documents_referring"
        | "posted_documents_of_party"
        | "posted_documents_of_period"
        | "posted_document_heads_of_period" => return Class::Own(Kind::Document),
        // The documents entered on the basis of one may be of any type.
        "documents_based_on" => What::Every(Kind::Document),
        "own_tables" => What::Every(Kind::Module),
        // Long-write tasks: their rows belong to the database, and the steps write them without a
        // mark for any organization, so the stamp cannot see them change; a verdict that read them
        // is never kept (it is judged again: correct, only more expensive).
        "job_view" | "job_views" => What::OtherOrgs,
        _ => What::AnyOfOrg,
    })
}

/// A read through a method of the posting reads on `conn` ([`of_method`]): a typed read of its
/// class, of any date.
pub(crate) fn method(conn: &Connection, name: &str) -> Typed {
    match of_method(name) {
        Class::Fixed(what) => typed(conn, Input::any_date(what)),
        Class::Own(kind) => own(conn, kind),
        // The static registry: no input, and nothing it reads counts.
        Class::Static => typed_none(conn),
        Class::Transparent => Typed {
            conn: None,
            own: None,
        },
    }
}

/// A read whose reads of `conn` count for nothing (the static registry, the document being judged).
pub(crate) fn typed_none(conn: &Connection) -> Typed {
    let k = key(conn);
    let open = FRAMES.with(|fr| {
        let mut fr = fr.borrow_mut();
        match fr.iter_mut().rev().find(|f| f.conn == k) {
            Some(frame) => {
                frame.typed += 1;
                true
            }
            None => false,
        }
    });
    Typed {
        conn: open.then_some(k),
        own: None,
    }
}

/// A card or document read that classifies itself ([`note_cards`], [`note_documents`] in the core
/// read): its reads of `conn` are not raw. If it noted nothing, it counts as every class of `kind`
/// when the guard is dropped. Inside a typed read it adds nothing (the outer read's class covers
/// it).
pub(crate) fn own(conn: &Connection, kind: Kind) -> Typed {
    let k = key(conn);
    let notes = FRAMES.with(|fr| {
        let mut fr = fr.borrow_mut();
        fr.iter_mut().rev().find(|f| f.conn == k).map(|frame| {
            frame.own += 1;
            frame.notes
        })
    });
    Typed {
        conn: notes.is_some().then_some(k),
        own: notes.map(|n| (kind, n)),
    }
}

/// Notes what a self-classifying read has read: `classes` of the rows of `org` (`None`: of every
/// organization; a card shared by the organizations belongs to the database and passes
/// `Some(org of the verdict)`). Inside a typed read nothing is noted (its class covers it). A read
/// of another organization's rows is [`What::OtherOrgs`].
fn note(conn: &Connection, classes: impl IntoIterator<Item = What>, org: Option<&Id>) {
    let k = key(conn);
    FRAMES.with(|fr| {
        if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.conn == k)
            && frame.typed == 0
        {
            frame.notes += 1;
            if org != Some(&frame.org) {
                frame.inputs.insert(Input::any_date(What::OtherOrgs));
            }
            for what in classes {
                frame.inputs.insert(Input::any_date(what));
            }
        }
    });
}

/// Whether a judgement is capturing on `conn` now: self-classifying reads note only then.
pub(crate) fn active(conn: &Connection) -> bool {
    let k = key(conn);
    FRAMES.with(|fr| fr.borrow().iter().any(|f| f.conn == k))
}

/// Whose rows were read (cards, register records).
#[derive(Debug, Clone, Copy)]
pub(crate) enum Rows<'a> {
    /// Cards shared by the organizations (they belong to the database: their marks are in
    /// `Scope::Global`).
    Base,
    /// The cards of an organization.
    Org(&'a Id),
    /// The cards of every organization (an organization-scoped catalog read without an
    /// organization).
    EveryOrg,
}

impl<'a> Rows<'a> {
    /// Whose cards a read of a catalog with `org` covers (`None`: no organization filter);
    /// `org_scoped` says whether the cards of the catalog belong to organizations.
    pub(crate) fn of(org_scoped: bool, org: Option<&'a Id>) -> Rows<'a> {
        match (org_scoped, org) {
            (_, Some(o)) => Rows::Org(o),
            (false, None) => Rows::Base,
            (true, None) => Rows::EveryOrg,
        }
    }

    /// The owner of a single card: the organization `org`, or shared (`None`).
    pub(crate) fn of_card(org: Option<&'a Id>) -> Rows<'a> {
        match org {
            Some(o) => Rows::Org(o),
            None => Rows::Base,
        }
    }
}

/// Notes a read of the cards of `catalog` owned by `whose`.
pub(crate) fn note_cards(conn: &Connection, catalog: &str, whose: Rows<'_>) {
    note_class(
        conn,
        What::Class(InputClass::Card(catalog.to_string())),
        whose,
    );
}

/// Notes a read of the movements of `register` for the organization `org`.
pub(crate) fn note_movements(conn: &Connection, register: &str, org: &Id) {
    note_class(
        conn,
        What::Class(InputClass::Movements(register.to_string())),
        Rows::Org(org),
    );
}

/// Notes a read of the movements of `registers` for every organization.
pub(crate) fn note_movements_of_every_org(conn: &Connection, registers: &[&str]) {
    for r in registers {
        note_class(
            conn,
            What::Class(InputClass::Movements((*r).to_string())),
            Rows::EveryOrg,
        );
    }
}

/// Notes a read of the records of information register `register`: for the organization `org` (and
/// the database), or for the database (`None`).
pub(crate) fn note_info(conn: &Connection, register: &str, org: Option<&Id>) {
    note_class(
        conn,
        What::Class(InputClass::Info(register.to_string())),
        Rows::of_card(org),
    );
}

/// Notes a read of `what` owned by `whose`.
fn note_class(conn: &Connection, what: What, whose: Rows<'_>) {
    if !active(conn) {
        return;
    }
    let k = key(conn);
    let of_verdict = FRAMES.with(|fr| {
        fr.borrow()
            .iter()
            .rev()
            .find(|f| f.conn == k)
            .map(|f| f.org)
    });
    let org = match whose {
        // A database-level card is checked by the database marks.
        Rows::Base => of_verdict,
        Rows::Org(o) => Some(*o),
        Rows::EveryOrg => None,
    };
    note(conn, [what], org.as_ref());
}

/// Notes a read of every card (a document search compares against the card names).
pub(crate) fn note_every_card(conn: &Connection) {
    if !active(conn) {
        return;
    }
    let k = key(conn);
    let org = FRAMES.with(|fr| {
        fr.borrow()
            .iter()
            .rev()
            .find(|f| f.conn == k)
            .map(|f| f.org)
    });
    note(conn, [What::Every(Kind::Card)], org.as_ref());
}

/// Notes a read of the documents of `types` (`None`: of every type) of the organization `org`
/// (`None`: of every organization).
pub(crate) fn note_documents(conn: &Connection, types: Option<&[String]>, org: Option<&Id>) {
    if !active(conn) {
        return;
    }
    match types {
        Some(types) if !types.is_empty() => note(
            conn,
            types
                .iter()
                .map(|t| What::Class(InputClass::Document(t.clone()))),
            org,
        ),
        _ => note(conn, [What::Every(Kind::Document)], org),
    }
}

/// A typed read of `input` on `conn`: it is noted, and until the guard is dropped, reads of the
/// connection belong to it.
pub(crate) fn typed(conn: &Connection, input: Input) -> Typed {
    let k = key(conn);
    let open = FRAMES.with(|fr| {
        let mut fr = fr.borrow_mut();
        match fr.iter_mut().rev().find(|f| f.conn == k) {
            Some(frame) => {
                if frame.typed == 0 {
                    frame.inputs.insert(input);
                }
                frame.typed += 1;
                true
            }
            None => false,
        }
    });
    Typed {
        conn: open.then_some(k),
        own: None,
    }
}

/// A read of module tables by a module statement (`own_tables()`: `org` is `None`, bounded by no
/// organization; `own_tables_of(org)`: the rows of `org`), noted as every class of module tables,
/// of any date. A read of rows of an organization other than the verdict's, or of every
/// organization, is [`What::OtherOrgs`], because a write to a module table is marked in the scope
/// of its organization (`WriteCtx::write_own`). Inside a typed read nothing is noted (its class
/// covers it).
pub(crate) fn module_tables(conn: &Connection, org: Option<&Id>) {
    let k = key(conn);
    FRAMES.with(|fr| {
        if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.conn == k)
            && frame.typed == 0
        {
            frame
                .inputs
                .insert(Input::any_date(What::Every(Kind::Module)));
            if org != Some(&frame.org) {
                frame.inputs.insert(Input::any_date(What::OtherOrgs));
            }
        }
    });
}

/// A read of core tables by an engine statement (`own_tables().core()`: the policy, the duplicate
/// of a card key, whether a closing step applies). Its SQL is not a typed read, so it may read any
/// core table and the rows of any organization: outside a typed read it is [`What::OtherOrgs`] and
/// the verdict is never taken (more expensive, never wrong). It does not count as «the tables of
/// the modules»: a change to a document, a movement or an information register record must not
/// leave such a verdict standing. The same applies inside a self-classifying read ([`own`]): its
/// notes cover the cards or documents it read, not this statement. Inside a typed read nothing is
/// noted (its class covers it).
pub(crate) fn core_tables(conn: &Connection) {
    let k = key(conn);
    FRAMES.with(|fr| {
        if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.conn == k)
            && frame.typed == 0
        {
            frame.inputs.insert(Input::any_date(What::OtherOrgs));
        }
    });
}

/// The classes of a kept verdict taken inside a judgement (the verdict of a document that a closing
/// step reads): the outer judgement read them through it. Inside a typed read nothing is noted.
pub(crate) fn note_inputs(conn: &Connection, inputs: &BTreeSet<Input>) {
    let k = key(conn);
    FRAMES.with(|fr| {
        if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.conn == k)
            && frame.typed == 0
        {
            frame.inputs.extend(inputs.iter().cloned());
        }
    });
}

/// A read of a setting (`Settings`, of any date): for the organization `org` and the database, or
/// for the database alone (`None`). A setting of an organization other than the judgement's is
/// [`What::OtherOrgs`]: its mark is in that organization's scope.
pub(crate) fn settings(conn: &Connection, org: Option<&Id>) -> Typed {
    let k = key(conn);
    let open = FRAMES.with(|fr| {
        let mut fr = fr.borrow_mut();
        match fr.iter_mut().rev().find(|f| f.conn == k) {
            Some(frame) => {
                if frame.typed == 0 {
                    frame
                        .inputs
                        .insert(Input::any_date(What::Class(InputClass::Settings)));
                    if org.is_some_and(|o| *o != frame.org) {
                        frame.inputs.insert(Input::any_date(What::OtherOrgs));
                    }
                }
                frame.typed += 1;
                true
            }
            None => false,
        }
    });
    Typed {
        conn: open.then_some(k),
        own: None,
    }
}

/// A read of the versions of legislative norms (`Norms`, of any date: reading the version in force
/// on a date reads the later versions too).
pub(crate) fn norms(conn: &Connection) -> Typed {
    typed(conn, Input::any_date(What::Class(InputClass::Norms)))
}

/// A read of the rows of reference data sets (`Reference`, of any date: a set has rows of every
/// date).
pub(crate) fn reference(conn: &Connection) -> Typed {
    typed(conn, Input::any_date(What::Class(InputClass::Reference)))
}

/// The guard of [`typed`] and [`own`].
pub(crate) struct Typed {
    conn: Option<usize>,
    /// A read that classifies itself: its kind and the notes before it.
    own: Option<(Kind, u64)>,
}

impl Drop for Typed {
    fn drop(&mut self) {
        if let Some(k) = self.conn {
            FRAMES.with(|fr| {
                if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.conn == k) {
                    match self.own {
                        Some((kind, before)) => {
                            frame.own = frame.own.saturating_sub(1);
                            if frame.typed == 0 && frame.notes == before {
                                frame.inputs.insert(Input::any_date(What::Every(kind)));
                            }
                        }
                        None => frame.typed = frame.typed.saturating_sub(1),
                    }
                }
            });
        }
    }
}

/// A read through the context's connection: while capturing outside a typed read it is unclassified
/// and counts as the rows of any organization ([`What::OtherOrgs`]: its SQL is not bound to the
/// verdict's organization, so a change in another organization must not be missed).
pub(crate) fn raw(conn: &Connection) {
    let k = key(conn);
    FRAMES.with(|fr| {
        if let Some(frame) = fr.borrow_mut().iter_mut().rev().find(|f| f.conn == k)
            && frame.typed == 0
            && frame.own == 0
        {
            frame.inputs.insert(Input::any_date(What::OtherOrgs));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every method of the posting reads names what it reads: a method missing from [`of_method`]
    /// would have each verdict that reads it judged again after any write in its organization,
    /// which is correct, but the verdict would never be kept.
    #[test]
    fn every_method_of_the_reads_is_classified() {
        let unclassified: Vec<&str> = crate::platform::document::posting::reads::READ_METHODS
            .iter()
            .copied()
            .filter(|m| of_method(m) == Class::Fixed(What::AnyOfOrg))
            .collect();
        assert!(unclassified.is_empty(), "{unclassified:?}");
    }
    use crate::platform::ledger::writer::InputClass;

    #[test]
    fn a_typed_read_is_its_class_and_a_raw_one_of_any_organization() {
        let conn = Connection::open_in_memory().expect("conn");
        let org = Id::new();
        let ((), only_typed) = capturing(&conn, &org, || {
            let _t = typed(
                &conn,
                Input::any_date(What::Class(InputClass::Card("vehicles".into()))),
            );
            raw(&conn);
        });
        assert_eq!(
            only_typed,
            [Input::any_date(What::Class(InputClass::Card(
                "vehicles".into()
            )))]
            .into()
        );
        let ((), with_raw) = capturing(&conn, &org, || {
            let ((), inner) = capturing(&conn, &org, || {
                let _t = typed(&conn, Input::dated(What::Class(InputClass::Norms)));
            });
            assert_eq!(inner, [Input::dated(What::Class(InputClass::Norms))].into());
            raw(&conn);
        });
        assert_eq!(
            with_raw,
            [
                Input::dated(What::Class(InputClass::Norms)),
                Input::any_date(What::OtherOrgs)
            ]
            .into()
        );
        // Nothing captures outside: no frame to note into.
        raw(&conn);
    }

    /// A read of core tables by the engine (`own_tables().core()`) counts as the rows of any
    /// organization (`OtherOrgs`, so the verdict is never taken) outside a typed read, inside a
    /// self-classifying read too; inside a typed read, that read's class covers it.
    #[test]
    fn a_read_of_the_core_tables_is_of_every_organization() {
        let conn = Connection::open_in_memory().expect("conn");
        let org = Id::new();
        let other_orgs = Input::any_date(What::OtherOrgs);
        let ((), alone) = capturing(&conn, &org, || core_tables(&conn));
        assert_eq!(alone, [other_orgs.clone()].into());
        let ((), in_own) = capturing(&conn, &org, || {
            let _o = own(&conn, Kind::Document);
            note_documents(&conn, Some(&["sales_invoice".to_string()]), Some(&org));
            core_tables(&conn);
        });
        assert!(
            in_own.contains(&other_orgs),
            "inside an own read: {in_own:?}"
        );
        let norms = Input::any_date(What::Class(InputClass::Norms));
        let ((), in_typed) = capturing(&conn, &org, || {
            let _t = typed(&conn, norms.clone());
            core_tables(&conn);
        });
        assert_eq!(in_typed, [norms].into(), "inside a typed read");
    }

    /// What the type of `own_tables_of(org)` guarantees and what it does not. It rejects a
    /// statement without `:org`, a positional parameter, and an unbound, unknown or repeated one
    /// (`:org` given by the module); a read through another organization's handle or through
    /// `own_tables()` is `OtherOrgs`. It does not check that `:org` bounds the rows: a statement
    /// that names `:org` without filtering by it reads the rows of every organization and is
    /// classified as the rows of the verdict's organization.
    #[test]
    fn own_tables_of_binds_org_but_does_not_bound_the_rows() {
        use crate::posting::BoundedReads;
        let t = crate::testing::TestApp::new();
        crate::testing::unguarded(|| {
            t.conn.execute_batch(
                "CREATE TABLE pri_test_rows (org_id TEXT NOT NULL, year INTEGER, amount INTEGER);",
            )
        })
        .expect("table");
        let org = Id::new();
        let other = Id::new();
        crate::testing::unguarded(|| {
            t.conn.execute(
                "INSERT INTO pri_test_rows VALUES (?1, 2026, 1), (?2, 2026, 10)",
                rusqlite::params![org, other],
            )
        })
        .expect("rows");
        let bounded = "SELECT COUNT(*) FROM pri_test_rows WHERE org_id = :org AND year = :year";
        t.read(|r| {
            let tables = BoundedReads::own_tables_of(r, &org);
            for sql in [
                "SELECT COUNT(*) FROM pri_test_rows WHERE year = :year",
                "SELECT COUNT(*) FROM pri_test_rows WHERE org_id = :org AND year = ?2",
                "SELECT COUNT(*) FROM pri_test_rows WHERE org_id = @org",
            ] {
                assert!(tables.prepare_cached(sql).is_err(), "accepted: {sql}");
            }
            let mut s = tables.prepare_cached(bounded)?;
            assert!(s.exists(&[]).is_err(), ":year unbound");
            assert!(
                s.exists(&[(":year", &2026), (":x", &1)]).is_err(),
                "unknown parameter"
            );
            assert!(
                s.exists(&[(":org", &other), (":year", &2026)]).is_err(),
                "the module gave :org"
            );
            let n: i64 = s.query_row(&[(":year", &2026)], |r| r.get(0))?;
            assert_eq!(n, 1, "the rows of the handle's organization");
            // The hole: `:org` is named but bounds nothing, so the rows of both organizations come
            // back.
            let all: i64 = tables
                .prepare_cached("SELECT COUNT(*) FROM pri_test_rows WHERE :org IS NOT NULL")?
                .query_row(&[], |r| r.get(0))?;
            assert_eq!(
                all, 2,
                "a statement that names :org reads every organization"
            );

            let conn = r.capture_key();
            let other_orgs = Input::any_date(What::OtherOrgs);
            let module = Input::any_date(What::Every(Kind::Module));
            let ((), own) = capturing(conn, &org, || {
                drop(BoundedReads::own_tables_of(r, &org).prepare_cached(bounded));
            });
            assert_eq!(own, [module.clone()].into(), "own organization");
            let ((), unbounding) =
                capturing(conn, &org, || {
                    drop(BoundedReads::own_tables_of(r, &org).prepare_cached(
                        "SELECT COUNT(*) FROM pri_test_rows WHERE :org IS NOT NULL",
                    ));
                });
            assert_eq!(
                unbounding,
                [module.clone()].into(),
                "a statement not bounded by :org is classified as the verdict's organization"
            );
            let ((), of_other) = capturing(conn, &org, || {
                drop(BoundedReads::own_tables_of(r, &other).prepare_cached(bounded));
            });
            assert!(
                of_other.contains(&other_orgs),
                "another organization: {of_other:?}"
            );
            let ((), any) = capturing(conn, &org, || {
                drop(
                    BoundedReads::own_tables(r)
                        .prepare_cached("SELECT COUNT(*) FROM pri_test_rows"),
                );
            });
            assert!(any.contains(&other_orgs), "own_tables(): {any:?}");
            // The core's reads: core tables of any organization are `OtherOrgs`, not «the tables of
            // the modules».
            let ((), core) = capturing(conn, &org, || {
                drop(
                    BoundedReads::own_tables(r)
                        .core()
                        .prepare_cached("SELECT COUNT(*) FROM pri_core_documents"),
                );
            });
            assert_eq!(core, [other_orgs].into(), "own_tables().core(): {core:?}");
            Ok(())
        });
    }
}
