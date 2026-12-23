//! The reads a posting may do ([`PostingReads`]): the only interface through which
//! `DocumentType::post` and every helper it calls read data, as the compiler checks.
//!
//! It includes the static registry ([`PostingReads::app`], the chart of accounts, the ports through
//! `app().port()`), catalog items, rates and the accounting policy on a date (a norm of the
//! legislation is read by its typed key, `KEY.on(reads, date)`: `engine::norms::keys`; reading a
//! norm by its code is reserved to the engine), information registers, register balances, turnovers
//! and movements, the general ledger, other documents read by id or by a filter (those related to
//! the document: the based-on source and the documents named in its fields), and the module's own
//! tables ([`PostingReads::own_tables`], read-only: [`OwnTables`]). It leaves out the raw
//! connection to the core tables and `call_read` (those queries become typed methods here),
//! «today», the actor and the users, UI preferences and setup drafts, print sources, journals of
//! changes, integrity findings and the JSON representations of the API: any of these would make a
//! posting depend on more than the data as of the document.
//!
//! Implemented by [`ReadCtx`] (any read context, including `WriteCtx` and `PrintCtx`, so a helper
//! that takes `&dyn PostingReads` is called with a `&ReadCtx`) and by [`PostingCtx`] (the view of
//! the document being posted: its moment and organization). The trait is sealed: only the engine
//! implements it.
//!
//! A helper that a posting uses takes `&dyn PostingReads` (a single compiled copy, usable through
//! the ports, which are trait objects); a `&ReadCtx` or `&PostingCtx` coerces to it. The methods
//! have the names and signatures of the [`ReadCtx`] methods they delegate to, so a function body
//! moves from `&ReadCtx` to `&dyn PostingReads` unchanged.

use chrono::NaiveDate;
use kernel::{Amount, Id, MomentBound, Rate};

use super::PostingCtx;
use crate::app::App;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::document::{DocFilter, Document, Loc, StoredCostingRequest};
use crate::error::{Error, Result};
use crate::platform::catalog::{CatalogFilter, CatalogItem, Names};
use crate::platform::ledger::accounts::{Account, Chart};
use crate::platform::ledger::gl::{
    AccBalanceRow, AccTurnoverRow, AccountQuery, CorrDetailRow, CorrQuery, CorrRow, EntryQuery,
    StoredGlEntry, SubcontoKey,
};
use crate::platform::ledger::info::InfoRecord;
use crate::platform::ledger::negative::NegativeSpan;
use crate::platform::ledger::registers::{
    DimFilter, Exclude, MovementQuery, Periodicity, RegKey, RegRow, StoredMovement, TurnoverRow,
};
use crate::platform::ledger::saldo::AccountSaldo;
use crate::platform::policy::Policy;
use crate::platform::print::PrintCtx;
use crate::typed::AnyItemRef;

mod sealed {
    /// The key of [`super::PostingReads::read_ctx`]: only the engine can make one.
    pub struct Key(pub(in crate::platform::document::posting) ());

    /// The contexts that implement [`super::PostingReads`]: only the engine's.
    pub trait AsReadCtx {
        fn as_read(&self) -> &crate::ctx::ReadCtx<'_>;

        /// Whether the context is the view of a posting ([`crate::PostingCtx`]): a setting of
        /// the program is not read there ([`super::check_read_ctx`]).
        fn is_posting(&self) -> bool {
            false
        }
    }
}

use sealed::{AsReadCtx, Key};

/// The read context behind a [`PostingReads`], for the engine's own typed queries and for the
/// module callbacks that only the engine calls and that still take `&ReadCtx` (`SideRules` and the
/// functions of a mirror, `OpeningContributor`, the old closing hooks). A module cannot call it.
pub(crate) fn read_ctx<'r>(reads: &'r (dyn PostingReads + 'r)) -> &'r ReadCtx<'r> {
    reads.read_ctx(Key(()))
}

/// The read context behind a [`BoundedReads`]: for the engine's own typed queries (a typed
/// object by its reference).
pub(crate) fn bounded_read_ctx<'r>(reads: &'r (dyn BoundedReads + 'r)) -> &'r ReadCtx<'r> {
    reads.read_ctx(Key(()))
}

/// The read context behind the reads of a check, for reading a program setting
/// ([`crate::settings::Setting::get_in_check`]). A check is a hook that validates input or warns:
/// the `check` of a document type or of an extension, a check of the accounting policy, the
/// warnings of a form. It is `None` for the view of a posting ([`PostingCtx`]), because a setting
/// must not change any entry. The check hooks read through `&dyn PostingReads` just like a posting,
/// so the type cannot tell them apart. A posting that reads a setting directly does not compile
/// (`Setting::get` takes a `ReadCtx`), and one that reaches a setting through a check helper is
/// rejected here at run time.
pub(crate) fn check_read_ctx<'r>(reads: &'r (dyn BoundedReads + 'r)) -> Option<&'r ReadCtx<'r>> {
    (!reads.posting_view(Key(()))).then(|| reads.read_ctx(Key(())))
}

/// The read context behind any [`PostingReads`], sized or not: the typed keys of legislative norms
/// read their versions through it (`engine::norms::keys`). Reading a norm by its code is reserved
/// to the engine; a module reads a norm by its typed key (`engine-seal` `norm_read_by_code`).
pub(crate) fn reads_of<C: BoundedReads + ?Sized>(reads: &C) -> &ReadCtx<'_> {
    reads.read_ctx(Key(()))
}

macro_rules! posting_reads {
    (
        bounded {$(
            $(#[$bdoc:meta])*
            fn $bname:ident(&self $(, $barg:ident: $bty:ty)* $(,)?) -> $bret:ty;
        )*}
        scan {$(
            $(#[$doc:meta])*
            fn $name:ident(&self $(, $arg:ident: $ty:ty)* $(,)?) -> $ret:ty;
        )*}
    ) => {
        /// The bounded reads ([`BoundedReads`]): every method costs O(key) or O(result) whatever
        /// the size of the database (a document, a catalog item, a record of an information
        /// register by id or key, the rows of the books of one recorder, the first date of a key
        /// through an index). This is what a document's form, its warnings, the states of its
        /// fields, a signal and an interactive read get, so a scan of documents, of an account's
        /// entries without its subconto, or of a register's movements without its key does not
        /// compile there. The methods are those of [`ReadCtx`], with the same names and signatures.
        pub trait BoundedReads {
            $(
                $(#[$bdoc])*
                fn $bname(&self $(, $barg: $bty)*) -> $bret;
            )*

            /// The context's collector of calculation traces ([`ReadCtx::explain`]).
            fn explain(&self) -> crate::platform::explain::Explain<'_> {
                self.read_ctx(Key(())).explain()
            }

            /// The module's own tables (`<module>_*`: settings, filed declarations, the module's
            /// caches), read-only ([`OwnTables`]: no `execute`, and a statement that changes data
            /// is rejected before it runs, whether from a posting or from a use case). The core
            /// tables are read through the typed methods (`cargo xtask check-deps`, `raw-sql`).
            ///
            /// It is one of the bounded reads because the status of a document's filed declaration
            /// is read by the document's id. The type does not bound a module's SQL on its own
            /// tables, so a query from a form must read by an indexed key (the read budgets catch a
            /// scan, the compiler does not).
            ///
            /// No organization bounds its statements: inside a judgement that keeps a verdict it
            /// counts as a read of the rows of every organization (`What::OtherOrgs`), and that
            /// verdict is never reused. A judgement reads the rows of its own organization through
            /// [`BoundedReads::own_tables_of`].
            fn own_tables(&self) -> OwnTables<'_> {
                OwnTables {
                    conn: self.read_ctx(Key(())).capture_key(),
                    core: false,
                }
            }

            /// The module's own tables, for reading the rows of the organization `org`
            /// ([`OrgTables`]): a statement names its parameters (`:name`) and includes `:org`,
            /// which the core binds to `org`, while the module passes the rest. Inside a judgement
            /// it counts as a read of the module tables of `org`: writing another organization's
            /// rows leaves the verdict unchanged (`WriteCtx::write_own` marks a change in the scope
            /// of its organization), and reading the rows of an organization other than the
            /// verdict's is `What::OtherOrgs`.
            fn own_tables_of(&self, org: &Id) -> OrgTables<'_> {
                OrgTables {
                    conn: self.read_ctx(Key(())).capture_key(),
                    org: *org,
                }
            }

            /// The read context behind the view: engine only ([`read_ctx`]).
            #[doc(hidden)]
            fn read_ctx(&self, key: Key) -> &ReadCtx<'_>;

            /// Whether the reads are the view of a posting: engine only ([`check_read_ctx`]).
            #[doc(hidden)]
            fn posting_view(&self, key: Key) -> bool;
        }

        /// The reads a posting may do (module docs): the bounded reads plus scans of the books and
        /// documents. A posting, a check in [`crate::extension::Phase::Commit`] and a computation
        /// ([`crate::usecase::ReadClass`]) get them. The methods are those of [`ReadCtx`], with the
        /// same names and signatures.
        // The turnovers take the arguments of their `ReadCtx` methods.
        #[expect(clippy::too_many_arguments, reason = "the separate inputs of one step; grouping them is a separate refactor")]
        pub trait PostingReads: BoundedReads {
            $(
                $(#[$doc])*
                fn $name(&self $(, $arg: $ty)*) -> $ret;
            )*

        }

        /// The names of all methods of [`BoundedReads`] and [`PostingReads`]; each is classified
        /// for a judgement (`platform::verdict::capture::of_method`; the test is there).
        #[cfg(test)]
        pub(crate) const READ_METHODS: &[&str] = &[$(stringify!($bname),)* $(stringify!($name),)*];

        impl<T: AsReadCtx> BoundedReads for T {
            $(
                #[inline]
                fn $bname(&self $(, $barg: $bty)*) -> $bret {
                    // The class of the read for a judgement that captures its inputs.
                    let _read = crate::platform::verdict::capture::method(
                        self.as_read().capture_key(),
                        stringify!($bname),
                    );
                    ReadCtx::$bname(self.as_read() $(, $barg)*)
                }
            )*

            fn read_ctx(&self, _key: Key) -> &ReadCtx<'_> {
                self.as_read()
            }

            fn posting_view(&self, _key: Key) -> bool {
                self.is_posting()
            }
        }

        impl<T: AsReadCtx> PostingReads for T {
            $(
                #[inline]
                fn $name(&self $(, $arg: $ty)*) -> $ret {
                    let _read = crate::platform::verdict::capture::method(
                        self.as_read().capture_key(),
                        stringify!($name),
                    );
                    ReadCtx::$name(self.as_read() $(, $arg)*)
                }
            )*
        }
    };
}

posting_reads! {
    bounded {
    /// The application registry: metadata of documents, catalogs, registers, the ports.
    fn app(&self) -> &App;
    /// The chart of accounts ([`ReadCtx::chart`]).
    fn chart(&self) -> Result<Chart>;
    /// An account of the chart ([`ReadCtx::account`]).
    fn account(&self, code: &str) -> Result<Option<Account>>;
    /// A long write to the database, by id, as the screens show it ([`ReadCtx::job_view`]).
    fn job_view(&self, id: &Id) -> Result<Option<crate::platform::steps::JobView>>;
    /// The running long writes and the last `latest` others ([`ReadCtx::job_views`]).
    fn job_views(&self, latest: u32) -> Result<Vec<crate::platform::steps::JobView>>;
    /// A catalog item by id, `None` if missing ([`ReadCtx::catalog_item_opt`]).
    fn catalog_item_opt(&self, id: &Id) -> Result<Option<CatalogItem>>;
    /// A catalog item by id ([`ReadCtx::catalog_item`]).
    fn catalog_item(&self, id: &Id) -> Result<CatalogItem>;
    /// A catalog item of a given catalog ([`ReadCtx::catalog_item_of`]).
    fn catalog_item_of(&self, catalog_type: &str, id: &Id) -> Result<CatalogItem>;
    /// A catalog item by code ([`ReadCtx::catalog_by_code`]).
    fn catalog_by_code(&self, catalog_type: &str, code: &str) -> Result<Option<CatalogItem>>;
    /// A catalog item by code, an error if missing ([`ReadCtx::require_catalog_by_code`]).
    fn require_catalog_by_code(&self, catalog_type: &str, code: &str) -> Result<CatalogItem>;
    /// The profile of a stored organization with the derived fields of the core
    /// ([`ReadCtx::org_profile`]): the check of the accounting policy of `mod-payroll`.
    fn org_profile(&self, org: &Id) -> Result<Option<crate::platform::meta::sections::OrgProfile>>;
    /// The display name of an object ([`ReadCtx::repr`]).
    fn repr(&self, id: &str) -> Result<String>;
    /// A caching resolver of display names ([`ReadCtx::names`]).
    fn names(&self) -> Names<'_>;
    /// The pairs «type → value» of a stored set of dimensions by its key, O(pairs)
    /// ([`ReadCtx::dim_set_pairs`]).
    fn dim_set_pairs(
        &self,
        key: &crate::platform::analytics::DimSetKey,
    ) -> Result<std::collections::BTreeMap<String, Id>>;
    /// The last record of an information register on a date ([`ReadCtx::slice_last`]).
    fn slice_last(
        &self,
        register: &str,
        org: Option<&Id>,
        at: NaiveDate,
        dims: &[&str],
    ) -> Result<Option<InfoRecord>>;
    /// All records of an information register for a key ([`ReadCtx::info_history`]).
    fn info_history(
        &self,
        register: &str,
        org: Option<&Id>,
        dims: &[&str],
    ) -> Result<Vec<InfoRecord>>;
    /// The exchange rate on a date ([`ReadCtx::rate`]).
    fn rate(&self, currency: &str, date: NaiveDate) -> Result<Rate>;
    /// The exchange rate on a date, `None` if not set ([`ReadCtx::rate_opt`]).
    fn rate_opt(&self, currency: &str, date: NaiveDate) -> Result<Option<Rate>>;
    /// A currency amount in hryvnias on a date ([`ReadCtx::to_uah`]).
    fn to_uah(&self, currency: &str, amount: Amount, date: NaiveDate) -> Result<Amount>;
    /// The accounting policy record of an organization on a date ([`ReadCtx::policy_record`]).
    fn policy_record(&self, org: &Id, date: NaiveDate) -> Result<Policy>;
    /// The register movements of a recorder ([`ReadCtx::recorder_movements`]).
    fn recorder_movements(&self, recorder: &Id) -> Result<Vec<StoredMovement>>;
    /// The ledger entries of a recorder ([`ReadCtx::recorder_entries`]).
    fn recorder_entries(&self, recorder: &Id) -> Result<Vec<StoredGlEntry>>;
    /// A document by id, `None` if missing ([`ReadCtx::document_opt`]).
    fn document_opt(&self, id: &Id) -> Result<Option<Document>>;
    /// A document by id ([`ReadCtx::document`]).
    fn document(&self, id: &Id) -> Result<Document>;
    /// The title of a document («Видаткова накладна № 5 від …», [`ReadCtx::document_title`]).
    fn document_title(&self, id: &Id) -> Result<Option<String>>;
    /// The type code of a document ([`ReadCtx::document_type_of`]).
    fn document_type_of(&self, id: &Id) -> Result<Option<String>>;
    /// When a stored document was last saved ([`ReadCtx::document_saved_at`]). It is a fact of the
    /// storage, not of the books, meant only for a type's warnings (like «today»), for example
    /// whether a filed report already includes the saved document (`payroll.salary_payment`). A
    /// posting must not depend on it, or a repost would produce different movements.
    fn document_saved_at(&self, id: &Id) -> Result<Option<String>>;
    /// The judgement of a document's stored version: the rejection its posting will give, or a
    /// calculation that is out of date with its data ([`ReadCtx::document_judgement`], the
    /// document's kept verdict).
    fn document_judgement(&self, doc: &Document) -> Result<crate::DocJudgement>;
    /// The documents entered on the basis of a document ([`ReadCtx::documents_based_on`]).
    fn documents_based_on(&self, id: &Id) -> Result<Vec<Document>>;
    /// Documents of a type that reference `to` in a field, not marked for deletion, of any status,
    /// ordered by date ([`ReadCtx::documents_referring`]): a keyed read of the link index.
    fn documents_referring(&self, to: &Id, doc_type: &str, field: &str) -> Result<Vec<Document>>;
    /// An organization's documents of a type, of any status, not marked for deletion, that name a
    /// catalog item in one of the type's search keys (`#[field(key)]`) or in a party field, ordered
    /// by date ([`ReadCtx::documents_naming`]): a keyed read of the reference index. A field the
    /// index does not keep is an error.
    fn documents_naming(
        &self,
        org: &Id,
        item: AnyItemRef,
        doc_type: &str,
        field: &str,
    ) -> Result<Vec<Document>>;
    /// An organization's posted documents of the types `types` that name `party` in a party field,
    /// within a date window ([`ReadCtx::posted_documents_of_party`]): bounded by one party × the
    /// window, through the party index.
    fn posted_documents_of_party(
        &self,
        org: &Id,
        types: &[&str],
        party: AnyItemRef,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<Document>>;
    /// The posted documents of an organization of the types `types` of the accounting months
    /// `from..=to` (the header field `period`; [`ReadCtx::posted_documents_of_period`]).
    fn posted_documents_of_period(
        &self,
        org: &Id,
        types: &[&str],
        from: kernel::Period,
        to: kernel::Period,
    ) -> Result<Vec<Document>>;
    /// [`BoundedReads::posted_documents_of_period`] with the header and the totals only
    /// ([`ReadCtx::posted_document_heads_of_period`]).
    fn posted_document_heads_of_period(
        &self,
        org: &Id,
        types: &[&str],
        from: kernel::Period,
        to: kernel::Period,
    ) -> Result<Vec<Document>>;
    /// A catalog item of an organization by its code ([`ReadCtx::catalog_by_org_code`]).
    fn catalog_by_org_code(
        &self,
        catalog_type: &str,
        org: &Id,
        code: &str,
    ) -> Result<Option<CatalogItem>>;
    /// The posted documents of a type of an organization in a period, by date
    /// ([`ReadCtx::documents_of_period`]): bounded by the organization × the type × the period.
    fn documents_of_period(
        &self,
        org: &Id,
        doc_type: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<Document>>;
    /// Items of a subordinate catalog owned by `owner` (the contracts of a counterparty), not
    /// marked for deletion, ordered by name ([`ReadCtx::catalog_items_of_owner`]): a complete keyed
    /// read of the owner index.
    fn catalog_items_of_owner(&self, catalog_type: &str, owner: &Id) -> Result<Vec<CatalogItem>>;
    /// The date of the first posted document of a type ([`ReadCtx::first_posted_document_date`]).
    fn first_posted_document_date(&self, doc_type: &str, org: &Id) -> Result<Option<NaiveDate>>;
    /// The latest date of a document of a type, a draft too, not marked for deletion
    /// ([`ReadCtx::last_document_date`]).
    fn last_document_date(&self, doc_type: &str, org: &Id) -> Result<Option<NaiveDate>>;
    /// The date of the first movement of a register ([`ReadCtx::first_movement_date`]).
    fn first_movement_date(&self, register: &str, org: &Id) -> Result<Option<NaiveDate>>;
    /// The costing requests of a recorder ([`ReadCtx::recorder_costing_requests`]).
    fn recorder_costing_requests(&self, recorder: &Id) -> Result<Vec<StoredCostingRequest>>;
    /// The organizations of the database ([`ReadCtx::organizations`]).
    fn organizations(&self) -> Result<Vec<CatalogItem>>;
    /// The balance of one key of a register ([`ReadCtx::key_balance`]).
    fn key_balance(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        key: &RegKey,
        group_by: &[&str],
    ) -> Result<Vec<RegRow>>;
    /// The balance of one key of a register without some recorders
    /// ([`ReadCtx::key_balance_excluding`]).
    fn key_balance_excluding(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        key: &RegKey,
        group_by: &[&str],
        exclude: &Exclude,
    ) -> Result<Vec<RegRow>>;
    /// The total balance of one key of a register ([`ReadCtx::key_balance_total`]).
    fn key_balance_total(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        key: &RegKey,
    ) -> Result<RegRow>;
    /// The total balance of one key without some recorders
    /// ([`ReadCtx::key_balance_total_excluding`]).
    fn key_balance_total_excluding(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        key: &RegKey,
        exclude: &Exclude,
    ) -> Result<RegRow>;
    /// The movements of one key of a register ([`ReadCtx::key_movements`]).
    fn key_movements(
        &self,
        register: &str,
        org: &Id,
        key: &RegKey,
        after: Option<MomentBound>,
        through: Option<MomentBound>,
    ) -> Result<Vec<StoredMovement>>;
    /// The entries of one object of an account ([`ReadCtx::key_entries`]).
    fn key_entries(
        &self,
        org: &Id,
        key: &SubcontoKey,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<StoredGlEntry>>;
    /// The net balance of one object of an account ([`ReadCtx::account_net_of`]).
    fn account_net_of(&self, org: &Id, key: &SubcontoKey, at: MomentBound) -> Result<Amount>;
    /// An organization's register movements within a date window that match a filter
    /// ([`ReadCtx::movements_of_period`]): bounded by the window, through the date index (or the
    /// key index, when the filter fixes the first dimension).
    fn movements_of_period(
        &self,
        register: &str,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        filter: &DimFilter,
    ) -> Result<Vec<StoredMovement>>;
    /// The balance rows of one object of an account, broken down by currency on request
    /// ([`ReadCtx::account_balance_of`]).
    fn account_balance_of(
        &self,
        org: &Id,
        key: &SubcontoKey,
        by_currency: bool,
        at: MomentBound,
    ) -> Result<Vec<AccBalanceRow>>;
    /// An organization's entries on an account in a period, of one source if given
    /// ([`ReadCtx::account_entries`]): bounded by account × period, through the indexes of the
    /// sides `(org, account, date)`.
    fn account_entries(
        &self,
        org: &Id,
        account: &str,
        from: NaiveDate,
        to: NaiveDate,
        source: Option<&str>,
    ) -> Result<Vec<StoredGlEntry>>;
    /// The net balance of an account by its second subconto alone (on 282, a store's goods
    /// regardless of item; [`ReadCtx::account_net_by_second`]): read through the partial indexes of
    /// the `SECOND_SUBCONTO_KEYED` accounts; any other account is an error.
    fn account_net_by_second(
        &self,
        org: &Id,
        account: &str,
        second: AnyItemRef,
        at: MomentBound,
    ) -> Result<Amount>;
    /// An account's `(debit, credit)` turnovers by its third subconto alone within a window of
    /// moments (one cost object on 23; [`ReadCtx::account_turnover_by_third`]): read through the
    /// partial indexes of the `THIRD_SUBCONTO_KEYED` accounts; any other account is an error.
    /// `None` selects the entries without a third subconto (the «без об'єкта» pool).
    fn account_turnover_by_third(
        &self,
        org: &Id,
        account: &str,
        third: Option<AnyItemRef>,
        after: Option<MomentBound>,
        through: MomentBound,
    ) -> Result<(Amount, Amount)>;
    /// The net balance (debit − credit) of an account for one cost object up to the end of a day
    /// ([`ReadCtx::cost_object_net`]): whole months come from the `BY_ANALYTICS` member of the
    /// folds and the month of that day from its entries, so the cost is bounded by the number of
    /// months, not of entries.
    fn cost_object_net(
        &self,
        org: &Id,
        account: &str,
        object: crate::typed::AnyItemRef,
        through: NaiveDate,
    ) -> Result<Amount>;
    }
    scan {
    /// The items of a catalog ([`ReadCtx::catalog_items`]).
    fn catalog_items(&self, catalog_type: &str, org: Option<&Id>) -> Result<Vec<CatalogItem>>;
    /// The items of a catalog that match a filter ([`ReadCtx::catalog_list`]).
    fn catalog_list(&self, filter: &CatalogFilter) -> Result<(Vec<CatalogItem>, i64)>;
    /// Register balances at a moment ([`ReadCtx::balance`]).
    fn balance(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        filter: &DimFilter,
        group_by: &[&str],
    ) -> Result<Vec<RegRow>>;
    /// Register balances at a moment without some recorders ([`ReadCtx::balance_excluding`]).
    fn balance_excluding(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        filter: &DimFilter,
        group_by: &[&str],
        exclude: &Exclude,
    ) -> Result<Vec<RegRow>>;
    /// The total register balance at a moment ([`ReadCtx::balance_total`]).
    fn balance_total(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        filter: &DimFilter,
    ) -> Result<RegRow>;
    /// The total register balance without some recorders ([`ReadCtx::balance_total_excluding`]).
    fn balance_total_excluding(
        &self,
        register: &str,
        org: &Id,
        at: MomentBound,
        filter: &DimFilter,
        exclude: &Exclude,
    ) -> Result<RegRow>;
    /// Register turnovers for a period ([`ReadCtx::turnovers`]).
    fn turnovers(
        &self,
        register: &str,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        filter: &DimFilter,
        group_by: &[&str],
        periodicity: Periodicity,
    ) -> Result<Vec<TurnoverRow>>;
    /// Register turnovers without some recorders ([`ReadCtx::turnovers_excluding`]).
    fn turnovers_excluding(
        &self,
        register: &str,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        filter: &DimFilter,
        group_by: &[&str],
        periodicity: Periodicity,
        exclude: &Exclude,
    ) -> Result<Vec<TurnoverRow>>;
    /// Register movements by a query ([`ReadCtx::movements`]).
    fn movements(&self, q: &MovementQuery) -> Result<Vec<StoredMovement>>;
    /// Whether any movement of these registers has `value` in dimension number `dim`
    /// ([`ReadCtx::has_movements_with_dim`]); used to check a contract card whose currency already
    /// has settlements (`CatalogInvariants` of `contract`).
    fn has_movements_with_dim(&self, registers: &[&str], dim: usize, value: &str) -> Result<bool>;
    /// Net movements of a register month by month ([`ReadCtx::monthly_net_movements`]).
    fn monthly_net_movements(
        &self,
        register: &str,
        org: &Id,
        through: NaiveDate,
    ) -> Result<Vec<StoredMovement>>;
    /// The spans of a negative balance of a register ([`ReadCtx::negative_spans`]).
    fn negative_spans(
        &self,
        register: &str,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<NegativeSpan>>;
    /// Account balances at a moment ([`ReadCtx::account_balance`]).
    fn account_balance(
        &self,
        org: &Id,
        q: &AccountQuery,
        at: MomentBound,
    ) -> Result<Vec<AccBalanceRow>>;
    /// The balance rows of an account by side (slots, cost object, set) at a moment
    /// ([`ReadCtx::account_balance_by_side`], used by the closing steps).
    fn account_balance_by_side(
        &self,
        org: &Id,
        q: &AccountQuery,
        at: MomentBound,
    ) -> Result<Vec<crate::gl::SideBalanceRow>>;
    /// The net account balance at a moment ([`ReadCtx::account_net`]).
    fn account_net(&self, org: &Id, q: &AccountQuery, at: MomentBound) -> Result<Amount>;
    /// Account turnovers for a period ([`ReadCtx::account_turnovers`]).
    fn account_turnovers(
        &self,
        org: &Id,
        q: &AccountQuery,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<AccTurnoverRow>>;
    /// Turnovers of an account by corresponding accounts ([`ReadCtx::corr_turnovers`]).
    fn corr_turnovers(
        &self,
        org: &Id,
        account: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<CorrRow>>;
    /// Correspondence turnovers by subconto ([`ReadCtx::corr_turnovers_by_subconto`]).
    fn corr_turnovers_by_subconto(&self, org: &Id, q: &CorrQuery) -> Result<Vec<CorrDetailRow>>;
    /// The opening, turnovers and closing of an account ([`ReadCtx::account_saldo`]).
    fn account_saldo(
        &self,
        org: &Id,
        account: &str,
        from: NaiveDate,
        to: NaiveDate,
        chart: &Chart,
    ) -> Result<std::collections::BTreeMap<String, AccountSaldo>>;
    /// Ledger entries by a query ([`ReadCtx::gl_entries`]).
    fn gl_entries(&self, q: &EntryQuery) -> Result<Vec<StoredGlEntry>>;
    /// All documents by a filter ([`ReadCtx::all_documents`]).
    fn all_documents(&self, f: &DocFilter) -> Result<Vec<Document>>;
    /// All documents by a filter, the header and the totals only
    /// ([`ReadCtx::all_document_heads`]).
    fn all_document_heads(&self, f: &DocFilter) -> Result<Vec<Document>>;
    /// The first document of a filter in its order ([`ReadCtx::first_document`]).
    fn first_document(&self, f: &DocFilter) -> Result<Option<Document>>;
    /// Whether a document matches a filter ([`ReadCtx::document_exists`]).
    fn document_exists(&self, f: &DocFilter) -> Result<bool>;
    /// A page of documents by a filter and its total ([`ReadCtx::documents_page`]).
    fn documents_page(&self, f: &DocFilter) -> Result<crate::usecase::Page<Document>>;
    /// The date of the first entry of a correspondence ([`ReadCtx::first_entry_date`]).
    fn first_entry_date(&self, org: &Id, dr: &str, cr: &str) -> Result<Option<NaiveDate>>;
    /// Costing requests of an organization ([`ReadCtx::costing_requests`]).
    fn costing_requests(
        &self,
        org: &Id,
        location: Option<&Loc>,
        item: Option<AnyItemRef>,
        after: Option<MomentBound>,
    ) -> Result<Vec<StoredCostingRequest>>;
    /// Costing requests of a location and an item ([`ReadCtx::costing_requests_at`]).
    fn costing_requests_at(
        &self,
        org: &Id,
        register: &str,
        location: &Loc,
        item: AnyItemRef,
        after: Option<MomentBound>,
    ) -> Result<Vec<StoredCostingRequest>>;
    }
}

/// The module's own tables, read-only ([`PostingReads::own_tables`]): there is no `execute`, and a
/// statement is prepared only if it reads (`Statement::readonly`) and returns rows (`PRAGMA … = …`,
/// `SAVEPOINT` or `ATTACH` count as «read-only» for SQLite but change the connection, including the
/// `query_only` of a posting). `query_only` during a posting remains the third layer.
#[derive(Clone, Copy)]
pub struct OwnTables<'c> {
    conn: &'c rusqlite::Connection,
    /// Set for the engine's reads of core tables ([`OwnTables::core`]): those statements are not
    /// judged as reads of a module's own tables.
    core: bool,
}

impl<'c> OwnTables<'c> {
    /// The same read-only handle for the engine's own reads of core tables (a duplicate of a card's
    /// key, the policy, the applicability of a step). Only the `engine` crate can reach it, so
    /// modules still read no core table.
    pub(crate) fn core(self) -> OwnTables<'c> {
        OwnTables { core: true, ..self }
    }

    /// A cached statement for `sql` (like `Connection::prepare_cached`); `Error::Internal` if it
    /// would change data or the connection. Inside a judgement a module's statement counts as a
    /// read of the rows of every organization (`What::OtherOrgs`), and so does the engine's read of
    /// the core ([`OwnTables::core`], `capture::core_tables`), since its SQL may read any core
    /// table.
    pub fn prepare_cached(&self, sql: &str) -> Result<OwnStatement<'c>> {
        use crate::platform::verdict::capture;
        if self.core {
            capture::core_tables(self.conn);
        } else {
            capture::module_tables(self.conn, None);
        }
        Ok(OwnStatement {
            stmt: prepare_read(self.conn, self.core, sql)?,
        })
    }
}

/// A cached read-only statement for `sql` on `conn` ([`OwnTables::prepare_cached`],
/// [`OrgTables::prepare_cached`]), judged as a statement on a module's own tables unless `core`;
/// `Error::Internal` if it would change data or the connection.
fn prepare_read<'c>(
    conn: &'c rusqlite::Connection,
    core: bool,
    sql: &str,
) -> Result<rusqlite::CachedStatement<'c>> {
    let refused = || {
        Error::internal(format!(
            "own_tables() лише читає таблиці модуля: запит змінює дані чи стан з'єднання: {sql}"
        ))
    };
    let prepared = if core {
        conn.prepare_cached(sql)
    } else {
        // The tables of the modules it reads, for the reads of a calculator (`calc_reads`).
        let (prepared, read) =
            crate::platform::write_guard::own_statement_reading(|| conn.prepare_cached(sql));
        if prepared.is_ok() {
            crate::platform::verdict::capture::note_module_tables(conn, sql, read);
        }
        prepared
    };
    let stmt = match prepared {
        Ok(stmt) => stmt,
        // The write guard refused it when it was prepared (`PRAGMA query_only = 0`).
        Err(e)
            if e.sqlite_error_code()
                == Some(rusqlite::ErrorCode::AuthorizationForStatementDenied) =>
        {
            // Another module's table: the message of the guard of module tables.
            return Err(match crate::platform::write_guard::refusal(&e) {
                Some(r) if r.modules => crate::error::refused_statement(r),
                Some(r) => {
                    drop(crate::error::refused_statement(r));
                    refused()
                }
                None => refused(),
            });
        }
        Err(e) => return Err(e.into()),
    };
    if stmt.readonly() && stmt.column_count() > 0 {
        return Ok(stmt);
    }
    stmt.discard();
    Err(refused())
}

/// The module's own tables for reading the rows of one organization
/// ([`BoundedReads::own_tables_of`]). The organization belongs to the handle, not to the
/// statement's arguments: every parameter is named and the core binds `:org`, so a judgement that
/// read through it has read only that organization's rows (its marks have that scope,
/// `WriteCtx::write_own`).
#[derive(Clone, Copy)]
pub struct OrgTables<'c> {
    conn: &'c rusqlite::Connection,
    org: Id,
}

impl<'c> OrgTables<'c> {
    /// The name of the organization parameter in a statement.
    pub const ORG: &'static str = ":org";

    /// A cached read-only statement for `sql` (like [`OwnTables::prepare_cached`]) whose parameters
    /// are named (`:year`, not `?2`) and include [`Self::ORG`]; `Error::Internal` otherwise.
    pub fn prepare_cached(&self, sql: &str) -> Result<OrgStatement<'c>> {
        crate::platform::verdict::capture::module_tables(self.conn, Some(&self.org));
        let stmt = prepare_read(self.conn, false, sql)?;
        let named = (1..=stmt.parameter_count())
            .all(|i| stmt.parameter_name(i).is_some_and(|n| n.starts_with(':')));
        if !named || stmt.parameter_index(Self::ORG)?.is_none() {
            stmt.discard();
            return Err(Error::internal(format!(
                "own_tables_of(): у запиті лише іменовані параметри (:назва), серед них {}: {sql}",
                Self::ORG
            )));
        }
        Ok(OrgStatement {
            stmt,
            org: self.org,
        })
    }
}

/// A statement from [`OrgTables`]: parameters are passed by name, and `:org` is the handle's
/// organization.
pub struct OrgStatement<'c> {
    stmt: rusqlite::CachedStatement<'c>,
    org: Id,
}

impl OrgStatement<'_> {
    /// Binds `:org` and `params` (each parameter of the statement but `:org`, once).
    fn bind(&mut self, params: &[(&str, &dyn rusqlite::ToSql)]) -> rusqlite::Result<()> {
        self.stmt.clear_bindings();
        self.stmt.raw_bind_parameter(OrgTables::ORG, self.org)?;
        let mut bound = std::collections::BTreeSet::from([OrgTables::ORG]);
        for (name, value) in params {
            if !bound.insert(*name) {
                return Err(rusqlite::Error::InvalidParameterName((*name).to_string()));
            }
            self.stmt.raw_bind_parameter(*name, *value)?;
        }
        let count = self.stmt.parameter_count();
        if bound.len() != count {
            return Err(rusqlite::Error::InvalidParameterCount(bound.len(), count));
        }
        Ok(())
    }

    /// The first row mapped by `f` (`QueryReturnedNoRows` if none, as `Statement::query_row`).
    pub fn query_row<T, F>(
        &mut self,
        params: &[(&str, &dyn rusqlite::ToSql)],
        f: F,
    ) -> rusqlite::Result<T>
    where
        F: FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    {
        self.bind(params)?;
        let mut rows = self.stmt.raw_query();
        match rows.next()? {
            Some(row) => f(row),
            None => Err(rusqlite::Error::QueryReturnedNoRows),
        }
    }

    /// Every row mapped by `f` (as `Statement::query_map`).
    pub fn query_map<T, F>(
        &mut self,
        params: &[(&str, &dyn rusqlite::ToSql)],
        f: F,
    ) -> rusqlite::Result<rusqlite::MappedRows<'_, F>>
    where
        F: FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    {
        self.bind(params)?;
        Ok(self.stmt.raw_query().mapped(f))
    }

    /// Whether the query returns a row (as `Statement::exists`).
    pub fn exists(&mut self, params: &[(&str, &dyn rusqlite::ToSql)]) -> rusqlite::Result<bool> {
        self.bind(params)?;
        Ok(self.stmt.raw_query().next()?.is_some())
    }
}

/// A read-only statement on the module's own tables ([`OwnTables::prepare_cached`]).
pub struct OwnStatement<'c> {
    stmt: rusqlite::CachedStatement<'c>,
}

impl OwnStatement<'_> {
    /// `Statement::query_row`: the first row mapped by `f` (`QueryReturnedNoRows` if none,
    /// `rusqlite::OptionalExtension::optional` turns it into `None`).
    pub fn query_row<T, P, F>(&mut self, params: P, f: F) -> rusqlite::Result<T>
    where
        P: rusqlite::Params,
        F: FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    {
        self.stmt.query_row(params, f)
    }

    /// `Statement::query_map`: every row mapped by `f`.
    pub fn query_map<T, P, F>(
        &mut self,
        params: P,
        f: F,
    ) -> rusqlite::Result<rusqlite::MappedRows<'_, F>>
    where
        P: rusqlite::Params,
        F: FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    {
        self.stmt.query_map(params, f)
    }

    /// `Statement::exists`: whether the query returns a row.
    pub fn exists<P: rusqlite::Params>(&mut self, params: P) -> rusqlite::Result<bool> {
        self.stmt.exists(params)
    }
}

impl AsReadCtx for ReadCtx<'_> {
    fn as_read(&self) -> &ReadCtx<'_> {
        self
    }
}

impl AsReadCtx for PostingCtx<'_> {
    fn as_read(&self) -> &ReadCtx<'_> {
        self.read()
    }

    fn is_posting(&self) -> bool {
        true
    }
}

/// A write context reads like a read one (a helper of a posting called from a use case).
impl AsReadCtx for WriteCtx<'_> {
    fn as_read(&self) -> &ReadCtx<'_> {
        self
    }
}

/// A calculator's context reads like a read one (a helper of a posting called from a
/// calculator: the split of settlements resolves the accounts of the side).
impl AsReadCtx for crate::platform::ledger::derived::DerivedTx<'_, '_> {
    fn as_read(&self) -> &ReadCtx<'_> {
        self
    }
}

/// A print context reads like a read one (a helper of a posting called from a print form).
impl AsReadCtx for PrintCtx<'_> {
    fn as_read(&self) -> &ReadCtx<'_> {
        self
    }
}

impl<'r> dyn BoundedReads + 'r {
    /// A page of catalog items matching a filter, with the total count ([`ReadCtx::catalog_list`]).
    /// The filter's limit is at most [`crate::platform::api::interactive::PAGE_MAX`] rows: this is
    /// the bounded read of a catalog by a condition (such as a counterparty's main contract), the
    /// way a form's list reads it. To read a whole catalog use [`PostingReads::catalog_items`],
    /// which is a scan.
    pub fn catalog_page(&self, filter: &CatalogFilter) -> Result<(Vec<CatalogItem>, i64)> {
        crate::platform::api::interactive::bounded_page(filter.limit)?;
        let ctx = self.read_ctx(Key(()));
        // For a judgement this is a read of cards: it classifies itself by what it lists, as the
        // `catalog_list` read method does (`platform::verdict::capture`).
        let _read = crate::platform::verdict::capture::method(ctx.capture_key(), "catalog_list");
        let page = ctx.catalog_list(filter)?;
        crate::platform::api::interactive::page_complete(filter, &page)?;
        Ok(page)
    }

    /// The items of a catalog (of `org`, when given) that are neither marked for deletion nor
    /// groups, ordered by name: [`PostingReads::catalog_items`] as a bounded page
    /// ([`Self::catalog_page`], at most [`crate::platform::api::interactive::PAGE_MAX`] rows), for
    /// the small catalogs from which a draft hook picks its default (an organization's warehouses,
    /// bank accounts, divisions). The result is complete or an error: a catalog with more items
    /// than one page gives an error, never silently the first page, because a choice made over a
    /// truncated catalog (the only suitable account, the most specific row of a mapping) would be
    /// wrong with no sign of it.
    pub fn catalog_items_page(
        &self,
        catalog_type: &str,
        org: Option<&Id>,
    ) -> Result<Vec<CatalogItem>> {
        let filter = CatalogFilter {
            catalog_type: catalog_type.to_string(),
            org: org.copied(),
            is_group: Some(false),
            limit: Some(crate::platform::api::interactive::PAGE_MAX),
            ..Default::default()
        };
        let (items, total) = self.catalog_page(&filter)?;
        // saturate: a count that does not fit a `usize` is more than any page
        if usize::try_from(total).map_or(true, |t| t > items.len()) {
            return Err(Error::business(format!(
                "Довідник «{catalog_type}» має {total} елементів — більше, ніж читається у формі \
                 за раз ({}): заповніть поле вручну",
                items.len()
            )));
        }
        Ok(items)
    }

    /// The service `P` ([`App::service`]).
    pub fn service<P: ?Sized + crate::app::Point<Arity = crate::app::One>>(
        &self,
    ) -> Result<&P::Item> {
        self.app().service::<P>()
    }

    /// The optional extension point `P` ([`App::port`]; `None` means the concept is absent from
    /// this build).
    pub fn port<P: ?Sized + crate::app::Point<Arity = crate::app::Optional>>(
        &self,
    ) -> Option<&P::Item> {
        self.app().port::<P>()
    }

    /// The contributions to `P` ([`App::contributions`]).
    pub fn contributions<P: ?Sized + crate::app::Point<Arity = crate::app::Many>>(
        &self,
    ) -> &[crate::app::Contribution<P::Item>] {
        self.app().contributions::<P>()
    }
}

/// The same ports, reachable through the reads of a posting.
impl<'r> dyn PostingReads + 'r {
    /// The service `P` ([`App::service`]).
    pub fn service<P: ?Sized + crate::app::Point<Arity = crate::app::One>>(
        &self,
    ) -> Result<&P::Item> {
        self.app().service::<P>()
    }

    /// The optional extension point `P` ([`App::port`]; `None` means the concept is absent from
    /// this build).
    pub fn port<P: ?Sized + crate::app::Point<Arity = crate::app::Optional>>(
        &self,
    ) -> Option<&P::Item> {
        self.app().port::<P>()
    }

    /// The contributions to `P` ([`App::contributions`]).
    pub fn contributions<P: ?Sized + crate::app::Point<Arity = crate::app::Many>>(
        &self,
    ) -> &[crate::app::Contribution<P::Item>] {
        self.app().contributions::<P>()
    }
}
