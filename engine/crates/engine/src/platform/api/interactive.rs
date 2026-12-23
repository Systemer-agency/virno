//! The reads of an interactive read use case ([`InteractiveReads`]): a form, a list, a card, a
//! light signal. This is what `execute` of a [`crate::usecase::Fast`] use case gets instead of the
//! full [`ReadCtx`].
//!
//! There are two kinds of reads, both O(key) or O(result) whatever the size of the database:
//! - bounded reads of the books ([`BoundedReads`]: a document, a catalog item, a record of an
//!   information register by its key, the rows of one recorder, a key of a register);
//! - platform reads outside the books: the actor and its access, «today», the users, the interface
//!   settings and preferences, attachments, the versions of an object, explanations, the JSON of an
//!   object for the API, a page of a list by an index.
//!
//! A scan (the documents of a period, the movements of a register without its key, the entries of
//! an account without its subconto) does not compile in an interactive use case: it must be a
//! [`crate::usecase::SlowOnLargeData`] (a report over a period) or a read by key. Sealed: only the
//! engine can implement the supertrait [`BoundedReads`].

use crate::codes::CodeEnum;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::document::posting::BoundedReads;
use crate::platform::document::posting::reads::reads_of;

/// The reads of an interactive read use case (see the module docs). The methods have the same names
/// and signatures as those of [`ReadCtx`], so the body of a use case moves from `&ReadCtx` to
/// `&dyn InteractiveReads` unchanged.
pub trait InteractiveReads: BoundedReads {}

impl InteractiveReads for ReadCtx<'_> {}

/// A read use case called from a write (the response of `settings.set`, of `catalog.markDeleted`)
/// reads its response through the same view.
impl InteractiveReads for crate::ctx::WriteCtx<'_> {}

/// Book reads that an interactive use case makes from the folds of derived data
/// (`platform/ledger/totals.rs`): O(the open keys), however many years the books cover. Where the
/// folds cannot serve, the read is rejected, never replaced by a scan.
impl<'r> dyn InteractiveReads + 'r {
    /// The balance of an account at a moment: the «now» balance of its open keys minus its entries
    /// after that moment ([`ReadCtx::account_balance_by_folds`]). Used for the key balances of the
    /// dashboard at the end of the working period.
    pub fn account_balance_by_folds(
        &self,
        org: &kernel::Id,
        q: &crate::platform::ledger::gl::AccountQuery,
        at: kernel::MomentBound,
    ) -> Result<Vec<crate::platform::ledger::gl::AccBalanceRow>> {
        reads_of(self).account_balance_by_folds(org, q, at)
    }
}

/// The maximum number of rows a list page may request ([`InteractiveReads`]: `document_page`,
/// `catalog_page`): the bound of an interactive list (`DOC_LIST_MAX_LIMIT` of `doc.list`, the sums
/// and the order by the signed total of a journal, `SUMS_MAX_DOCUMENTS`).
pub const PAGE_MAX: i64 = 20_000;

/// A catalog page holds every requested row: `min(limit, total − offset)` rows. The catalog list
/// silently truncates a page above its own bound (10 000), but a page from the bounded reads is
/// complete or an error, never truncated without a sign.
pub(crate) fn page_complete(
    filter: &crate::platform::catalog::CatalogFilter,
    page: &(Vec<crate::CatalogItem>, i64),
) -> Result<()> {
    let (items, total) = page;
    if filter.around.is_some() {
        // A page opened on an item starts at its position, not at the offset.
        return Ok(());
    }
    // saturate: without an offset, start from the first item
    let left = (total - filter.offset.unwrap_or(0)).max(0);
    let want = filter.limit.map_or(left, |l| l.min(left)); // saturate: no limit — all that are left
    // saturate: a page with more rows than `i64` holds is not short
    if i64::try_from(items.len()).unwrap_or(i64::MAX) < want {
        return Err(crate::error::Error::business(format!(
            "Довідник «{}»: сторінка має {} із {want} рядків — більше, ніж читається за раз; \
             уточніть умову відбору",
            filter.catalog_type,
            items.len()
        )));
    }
    Ok(())
}

pub(crate) fn bounded_page(limit: Option<i64>) -> Result<()> {
    match limit {
        Some(n) if (0..=PAGE_MAX).contains(&n) => Ok(()),
        _ => Err(crate::error::Error::internal(format!(
            "a page of a list without a limit or above {PAGE_MAX} rows in an interactive read"
        ))),
    }
}

/// Platform reads that do not touch the books (see the module docs): each is O(key) or O(result) of
/// a platform table (users, roles, preferences, attachments, versions, the explanations of one
/// document, norms as metadata), never a scan of documents, movements or entries. The public ones
/// are those of [`ReadCtx`] with the same names; the `pub(crate)` ones belong to the engine (only
/// the engine reads a norm by its code).
impl<'r> dyn InteractiveReads + 'r {
    /// The caller's permissions ([`ReadCtx::access`]).
    pub fn access(&self) -> &crate::platform::access::AccessView {
        reads_of(self).access()
    }

    /// Who calls ([`ReadCtx::actor`]).
    pub fn actor(&self) -> &crate::Actor {
        reads_of(self).actor()
    }

    /// The business date ([`ReadCtx::today`]).
    pub fn today(&self) -> chrono::NaiveDate {
        reads_of(self).today()
    }

    /// The users of the database ([`ReadCtx::users`]).
    pub fn users(
        &self,
        filter: crate::platform::users::UserFilter,
    ) -> Result<Vec<crate::platform::users::User>> {
        reads_of(self).users(filter)
    }

    /// A user by id, 1004 when unknown ([`ReadCtx::user`]).
    pub fn user(&self, id: &kernel::Id) -> Result<crate::platform::users::User> {
        reads_of(self).user(id)
    }

    /// An agent token by its public id, 1004 when unknown ([`ReadCtx::agent_token`]).
    pub fn agent_token(&self, id: &str) -> Result<crate::platform::users::AgentToken> {
        reads_of(self).agent_token(id)
    }

    /// The agent tokens of a user or of all ([`ReadCtx::agent_tokens`]).
    pub fn agent_tokens(
        &self,
        user: Option<&kernel::Id>,
        include_revoked: bool,
    ) -> Result<Vec<crate::platform::users::AgentToken>> {
        reads_of(self).agent_tokens(user, include_revoked)
    }

    /// The caller's interface preferences ([`ReadCtx::ui_prefs`]).
    pub fn ui_prefs(
        &self,
        keys: Option<&[String]>,
    ) -> Result<serde_json::Map<String, serde_json::Value>> {
        reads_of(self).ui_prefs(keys)
    }

    /// A wizard draft ([`ReadCtx::setup_draft`]).
    pub fn setup_draft(&self, key: &str) -> Result<Option<(serde_json::Value, String)>> {
        reads_of(self).setup_draft(key)
    }

    /// What a new rate of a currency from a date changes ([`ReadCtx::rate_change`]): the rate it
    /// replaces (by its key) and the closed periods.
    pub fn rate_change(
        &self,
        currency: &str,
        date: chrono::NaiveDate,
        rate: Option<kernel::Rate>,
    ) -> Result<crate::platform::ledger::info::RateChange> {
        reads_of(self).rate_change(currency, date, rate)
    }

    /// The modules, with their versions, that wrote the book rows of `recorder`
    /// ([`ReadCtx::recorder_authors`]).
    pub fn recorder_authors(
        &self,
        recorder: &kernel::Id,
    ) -> Result<Vec<crate::platform::ledger::writer::author::ModuleRef>> {
        reads_of(self).recorder_authors(recorder)
    }

    /// The explanations of a document version ([`ReadCtx::explanation_set`]).
    pub fn explanation_set(
        &self,
        doc: &kernel::Id,
        version: i64,
    ) -> Result<Option<crate::platform::explain::store::ExplanationSet>> {
        reads_of(self).explanation_set(doc, version)
    }

    /// The items of an explanation set ([`ReadCtx::explanation_items`]).
    pub fn explanation_items(
        &self,
        set: &crate::platform::explain::store::ExplanationSet,
    ) -> Result<Vec<crate::platform::explain::store::ExplanationItem>> {
        reads_of(self).explanation_items(set)
    }

    /// The explanation of one subject of a version of a document, by its key
    /// ([`ReadCtx::explanation`]).
    pub fn explanation(
        &self,
        doc: &kernel::Id,
        version: i64,
        subject: &str,
    ) -> Result<crate::platform::explain::Lookup> {
        reads_of(self).explanation(doc, version, subject)
    }

    /// Whether a version of a document explains the subject, by its key
    /// ([`ReadCtx::explanation_has`]).
    pub fn explanation_has(&self, doc: &kernel::Id, version: i64, subject: &str) -> Result<bool> {
        reads_of(self).explanation_has(doc, version, subject)
    }

    /// Whom a document concerns: the name of its deal party, otherwise of its employees
    /// ([`crate::platform::document::party::party_of`]); names are read by their keys.
    pub fn party_of(&self, doc: &crate::Document) -> Result<Option<String>> {
        crate::platform::document::party::party_of(reads_of(self), doc)
    }

    /// The display names of a row's references ([`ReadCtx::enrich_row`]).
    pub fn enrich_row(
        &self,
        fields: &[crate::meta::FieldMeta],
        row: &mut crate::platform::meta::fields::Row,
    ) -> Result<()> {
        reads_of(self).enrich_row(fields, row)
    }

    /// The API JSON of a document ([`ReadCtx::document_json`]).
    pub fn document_json(&self, doc: &crate::Document) -> Result<serde_json::Value> {
        reads_of(self).document_json(doc)
    }

    /// The API JSON of a catalog item ([`ReadCtx::catalog_item_json`]).
    pub fn catalog_item_json(&self, item: &crate::CatalogItem) -> Result<serde_json::Value> {
        reads_of(self).catalog_item_json(item)
    }

    /// The JSON of a catalog item as stored ([`ReadCtx::catalog_item_stored_json`]).
    pub fn catalog_item_stored_json(&self, item: &crate::CatalogItem) -> Result<serde_json::Value> {
        reads_of(self).catalog_item_stored_json(item)
    }

    /// A new unsaved draft of a form ([`ReadCtx::draft_new`], `doc.new`): a read.
    pub fn draft_new(
        &self,
        doc_type: &str,
        org: &kernel::Id,
        based_on: Option<crate::platform::typed::AnyDocRef>,
        date: Option<chrono::NaiveDate>,
    ) -> Result<crate::platform::document::posting::NewDraft> {
        reads_of(self).draft_new(doc_type, org, based_on, date)
    }

    /// Recomputes a form's document without saving, after applying the field links of the paths the
    /// user `changed` ([`ReadCtx::draft_recalc`], `doc.recalculate`; `&[]` applies no links).
    pub fn draft_recalc(
        &self,
        doc: crate::Document,
        changed: &[String],
    ) -> Result<(crate::Document, Vec<crate::error::FieldError>)> {
        reads_of(self).draft_recalc(doc, changed)
    }

    /// A new unsaved draft copied from a document ([`ReadCtx::draft_copy`], `doc.copy`).
    pub fn draft_copy(
        &self,
        id: &kernel::Id,
        date: Option<chrono::NaiveDate>,
    ) -> Result<crate::Document> {
        reads_of(self).draft_copy(id, date)
    }

    /// The response of a form command that builds a draft and stores nothing: the document as
    /// `doc.get` represents it ([`crate::actions::document_response`]), with notices for the fields
    /// the command filled itself (`choiceNotices`), if any.
    pub fn draft_response(
        &self,
        doc: &crate::Document,
        notices: &[crate::error::FieldError],
    ) -> Result<serde_json::Value> {
        let mut v = crate::actions::document_response(self, doc)?;
        if !notices.is_empty() {
            v["choiceNotices"] = serde_json::to_value(notices)?;
        }
        Ok(v)
    }

    /// What can be entered on the basis of a document ([`ReadCtx::based_on_options`]).
    pub fn based_on_options(
        &self,
        id: &kernel::Id,
    ) -> Result<Vec<crate::platform::document::posting::BasedOnOption>> {
        reads_of(self).based_on_options(id)
    }

    /// An object's attachments ([`ReadCtx::attachments_of`]).
    pub fn attachments_of(
        &self,
        owner: &crate::platform::attachments::Owner,
    ) -> Result<Vec<crate::platform::attachments::Attachment>> {
        reads_of(self).attachments_of(owner)
    }

    /// An attachment with its bytes ([`ReadCtx::attachment`]).
    pub fn attachment(
        &self,
        id: &kernel::Id,
    ) -> Result<(crate::platform::attachments::Attachment, Vec<u8>)> {
        reads_of(self).attachment(id)
    }

    /// The object an attachment may belong to ([`ReadCtx::attachment_owner`]).
    pub fn attachment_owner(&self, id: &kernel::Id) -> Result<crate::platform::attachments::Owner> {
        reads_of(self).attachment_owner(id)
    }

    /// The attachment limits ([`ReadCtx::attachment_limits`]).
    pub fn attachment_limits(&self) -> Result<crate::platform::attachments::Limits> {
        reads_of(self).attachment_limits()
    }

    /// The permission tree ([`ReadCtx::access_tree`]).
    pub fn access_tree(
        &self,
        brick: Option<&str>,
    ) -> Result<crate::platform::access::roles::PermissionTree> {
        reads_of(self).access_tree(brick)
    }

    /// The roles ([`ReadCtx::access_roles`]).
    pub fn access_roles(
        &self,
        include_deleted: bool,
    ) -> Result<Vec<crate::platform::access::roles::RoleSummary>> {
        reads_of(self).access_roles(include_deleted)
    }

    /// A role by id or code ([`ReadCtx::access_role_ref`]).
    pub fn access_role_ref(
        &self,
        id: Option<&kernel::Id>,
        code: Option<&str>,
    ) -> Result<crate::platform::access::store::StoredRole> {
        reads_of(self).access_role_ref(id, code)
    }

    /// A role's view ([`ReadCtx::access_role_view`]).
    pub fn access_role_view(
        &self,
        role: &crate::platform::access::store::StoredRole,
    ) -> Result<crate::platform::access::roles::RoleView> {
        reads_of(self).access_role_view(role)
    }

    /// The effective permissions of a user ([`ReadCtx::access_effective`]).
    pub fn access_effective(
        &self,
        user: &kernel::Id,
        permission: Option<&str>,
    ) -> Result<crate::platform::access::roles::Effective> {
        reads_of(self).access_effective(user, permission)
    }

    /// A page of documents matching a filter, with the total ([`ReadCtx::documents_page`]: exact
    /// without a condition, «понад 10 000» with one). The filter's limit is at most [`PAGE_MAX`]
    /// rows: the page is read by the journal indexes, not from the whole journal.
    pub fn document_page(
        &self,
        filter: &crate::DocFilter,
    ) -> Result<crate::usecase::Page<crate::Document>> {
        bounded_page(filter.limit)?;
        reads_of(self).documents_page(filter)
    }

    /// The heads (header and totals, no rows) of a page of documents matching a filter, whose limit
    /// is at most [`PAGE_MAX`] rows.
    pub fn document_heads_page(&self, filter: &crate::DocFilter) -> Result<Vec<crate::Document>> {
        bounded_page(filter.limit)?;
        let (heads, _) = reads_of(self).document_heads_paged(filter)?;
        Ok(heads)
    }

    /// A page of catalog items matching a filter, with the total ([`ReadCtx::catalog_list`]). The
    /// filter's limit is at most [`PAGE_MAX`] rows.
    pub fn catalog_page(
        &self,
        filter: &crate::platform::catalog::CatalogFilter,
    ) -> Result<(Vec<crate::CatalogItem>, i64)> {
        bounded_page(filter.limit)?;
        let page = reads_of(self).catalog_list(filter)?;
        page_complete(filter, &page)?;
        Ok(page)
    }

    /// The items of a small catalog, complete or an error (`dyn BoundedReads::catalog_items_page`):
    /// the default a draft hook picks (the first warehouse, the only bank account).
    pub fn catalog_items_page(
        &self,
        catalog_type: &str,
        org: Option<&kernel::Id>,
    ) -> Result<Vec<crate::CatalogItem>> {
        let bounded: &dyn BoundedReads = self;
        bounded.catalog_items_page(catalog_type, org)
    }

    /// The print forms of a stored document ([`ReadCtx::print_forms_of_document`]).
    pub fn print_forms_of_document(
        &self,
        id: &kernel::Id,
    ) -> Result<Vec<crate::platform::print::PrintFormRef>> {
        reads_of(self).print_forms_of_document(id)
    }

    /// The print forms of a catalog type ([`ReadCtx::print_forms_of_catalog`]).
    pub fn print_forms_of_catalog(
        &self,
        catalog_type: &str,
    ) -> Result<Vec<crate::platform::print::PrintFormRef>> {
        reads_of(self).print_forms_of_catalog(catalog_type)
    }

    /// The date through which the periods of an organization are locked ([`ReadCtx::lock_date`]).
    pub fn lock_date(&self, org: &kernel::Id) -> Result<Option<chrono::NaiveDate>> {
        reads_of(self).lock_date(org)
    }

    /// The profile of an organization on a date the applicability reads
    /// ([`ReadCtx::profile_facts`]): the hook of the core reads its dated tax status and the flags
    /// of its card by their keys.
    pub fn profile_facts(
        &self,
        org: &kernel::Id,
        date: chrono::NaiveDate,
    ) -> Result<Option<Box<dyn crate::platform::meta::sections::ProfileFacts>>> {
        reads_of(self).profile_facts(org, date)
    }

    /// A user's name, or «Система» if there is no user ([`ReadCtx::user_name`]).
    pub fn user_name(&self, id: Option<&kernel::Id>) -> Result<String> {
        reads_of(self).user_name(id)
    }

    /// A setting's value with its origin (engine only).
    pub(crate) fn setting_value(
        &self,
        def: &crate::platform::settings::SettingDef,
        org: Option<&kernel::Id>,
    ) -> Result<crate::platform::settings::SettingCurrent> {
        reads_of(self).setting_value(def, org)
    }

    /// An object's current label: its type, label, organization and version (engine only).
    pub(crate) fn object_label(
        &self,
        entity: &str,
        id: &str,
    ) -> Result<(String, String, Option<kernel::Id>, Option<i64>)> {
        reads_of(self).object_label(entity, id)
    }

    /// The records of a change journal operation (engine only,
    /// [`crate::platform::audit::journal`]).
    pub(crate) fn journal_op_entries(
        &self,
        op: i64,
        limit: i64,
        each: crate::platform::audit::journal::EachRow<'_>,
    ) -> Result<()> {
        reads_of(self).journal_op_entries(op, limit, each)
    }

    /// How many records an operation of the journal has (engine only).
    pub(crate) fn journal_op_entry_count(&self, op: i64) -> Result<i64> {
        reads_of(self).journal_op_entry_count(op)
    }

    /// An object's history in the journal, by cursor (engine only).
    pub(crate) fn journal_entity_history(
        &self,
        entity: &str,
        entity_id: &str,
        cursor: Option<i64>,
        limit: i64,
        each: crate::platform::audit::journal::EachRow<'_>,
    ) -> Result<()> {
        reads_of(self).journal_entity_history(entity, entity_id, cursor, limit, each)
    }

    /// One operation of the journal (engine only).
    pub(crate) fn journal_operation(
        &self,
        id: i64,
        each: crate::platform::audit::journal::EachRow<'_>,
    ) -> Result<()> {
        reads_of(self).journal_operation(id, each)
    }

    /// Journal operations matching the filters of `audit.operation.list` (engine only).
    pub(crate) fn journal_operations(
        &self,
        input: &crate::rpc::usecases::audit::AuditListInput,
        cursor: Option<i64>,
        limit: i64,
        each: crate::platform::audit::journal::EachRow<'_>,
    ) -> Result<()> {
        reads_of(self).journal_operations(input, cursor, limit, each)
    }

    /// The database generation (engine only, `changes.since`).
    pub(crate) fn base_generation(&self) -> Result<String> {
        reads_of(self).base_generation()
    }

    /// Records the presence of a login session on the process board (engine only, `presence.set`):
    /// reads the database generation and writes nothing to the database
    /// ([`crate::platform::presence::set`]).
    pub(crate) fn presence_set(
        &self,
        session: &str,
        object: Option<&str>,
        mode: &str,
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<()> {
        crate::platform::presence::set(reads_of(self).conn(), session, object, mode, now)
    }

    /// The head of the change feed (engine only).
    pub(crate) fn feed_head(&self) -> Result<i64> {
        reads_of(self).feed_head()
    }

    /// Change feed entries after a cursor, at most `limit` (engine only).
    pub(crate) fn feed_since(
        &self,
        cursor: i64,
        limit: usize,
    ) -> Result<crate::platform::change_feed::Since> {
        crate::platform::change_feed::since(reads_of(self).conn(), cursor, limit)
    }

    /// Who has the watched objects open (engine only).
    pub(crate) fn presence_of(
        &self,
        watch: &[String],
        now: chrono::DateTime<chrono::Utc>,
    ) -> Result<Vec<crate::platform::presence::ObjectPresence>> {
        crate::platform::presence::of_objects(reads_of(self).conn(), watch, now)
    }

    /// Who created and changed each document of a page, and when: one query by the ids of the page
    /// (engine only, `doc.list`).
    pub(crate) fn document_stamps(
        &self,
        ids: &std::collections::HashSet<kernel::Id>,
    ) -> Result<Vec<crate::platform::document::DocStampRow>> {
        reads_of(self).document_stamps(ids)
    }

    /// The stored versions of the norms, of one code by its key (engine only).
    pub(crate) fn norm_version_rows(
        &self,
        code: Option<&str>,
    ) -> Result<Vec<crate::platform::ledger::norms::NormVersion>> {
        reads_of(self).norm_version_rows(code)
    }

    /// A norm's values by month (engine only).
    pub(crate) fn norm_series(
        &self,
        code: &str,
        from: kernel::Period,
        to: kernel::Period,
        with_proposed: bool,
    ) -> Result<Vec<crate::platform::ledger::norms::SeriesPoint>> {
        reads_of(self).norm_series(code, from, to, with_proposed)
    }

    /// The version of a norm in force on a date, by its key (engine only).
    pub(crate) fn norm_version(
        &self,
        code: &str,
        date: chrono::NaiveDate,
    ) -> Result<Option<crate::platform::ledger::norms::NormVersion>> {
        reads_of(self).norm_version(code, date)
    }
}

/// The ports through the reads of an interactive use case (as for [`BoundedReads`]).
impl<'r> dyn InteractiveReads + 'r {
    /// The service `P` ([`crate::app::App::service`]).
    pub fn service<P: ?Sized + crate::app::Point<Arity = crate::app::One>>(
        &self,
    ) -> Result<&P::Item> {
        self.app().service::<P>()
    }

    /// The optional point `P` ([`crate::app::App::port`]).
    pub fn port<P: ?Sized + crate::app::Point<Arity = crate::app::Optional>>(
        &self,
    ) -> Option<&P::Item> {
        self.app().port::<P>()
    }

    /// The contributions to `P` ([`crate::app::App::contributions`]).
    pub fn contributions<P: ?Sized + crate::app::Point<Arity = crate::app::Many>>(
        &self,
    ) -> &[crate::app::Contribution<P::Item>] {
        self.app().contributions::<P>()
    }
}

/// The read context behind an interactive view, for platform machinery that an interactive read
/// reaches outside the books: the windows of module hooks (`query_only`; the hooks themselves take
/// `&dyn BoundedReads`), queries of platform tables (versions, the change journal, report variants,
/// users) and `availableActions` rules (their scans are kept as marks by key,
/// `platform::withdraw`). Never use it in a read use case: the test
/// `interactive_use_cases_read_through_their_class` keeps it out of use case files. A use case
/// reads through a method of [`InteractiveReads`] or a helper that takes it.
pub(crate) fn platform_reads<'r>(reads: &'r (dyn InteractiveReads + 'r)) -> &'r ReadCtx<'r> {
    reads_of(reads)
}

/// Whether `code` is a card or document type of an over-ledger module missing from the build
/// ([`crate::platform::modules_seen::is_absent_type`]): `catalog.get` reads such a card as stored,
/// without checking its type code.
pub(crate) fn absent_module_type(reads: &dyn InteractiveReads, code: &str) -> Result<bool> {
    let ctx = reads_of(reads);
    crate::platform::modules_seen::is_absent_type(ctx.conn(), ctx.app(), code)
}

/// Platform reads that a computation (`&ReadCtx`) makes through methods, not through the connection
/// (no raw SQL in a use case): the change feed, the database generation, the version of the
/// permissions and the location of the database (the key of a kept artifact,
/// `platform::artifacts`), the norm memo of one pass, the last closed month and a rolled-back trial
/// write.
impl<'a> ReadCtx<'a> {
    /// The head of the change feed.
    pub(crate) fn feed_head(&self) -> Result<i64> {
        crate::platform::change_feed::head(self.conn())
    }

    /// The versions of the norms read once for this pass, until the guard is dropped
    /// ([`crate::platform::ledger::norms::NormMemo`]).
    pub(crate) fn memo_norms(&self) -> crate::platform::ledger::norms::NormMemo {
        crate::platform::ledger::norms::NormMemo::enter(self.conn())
    }

    /// The database generation ([`crate::platform::base_meta::generation`]): a copy of a database
    /// has its own.
    pub(crate) fn base_generation(&self) -> Result<String> {
        crate::platform::base_meta::generation(self.conn())
    }

    /// The version of the database permissions ([`crate::platform::base_meta::access_version`]).
    pub(crate) fn access_version(&self) -> Result<i64> {
        crate::platform::base_meta::access_version(self.conn())
    }

    /// Where the database is, for process caches keyed by database
    /// ([`crate::platform::access::base_place`]); `None` for an in-memory database without a
    /// location.
    pub(crate) fn base_place(&self) -> Option<String> {
        crate::platform::access::base_place(self.conn())
    }

    /// An organization's last closed month (`None` if none is closed).
    pub(crate) fn last_closed_period(&self, org: &kernel::Id) -> Result<Option<String>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT MAX(period) FROM pri_core_closing_periods WHERE org_id = ?1 AND state = ?2",
            )?
            .query_row(
                rusqlite::params![org, crate::platform::closing::ClosingState::Closed.sql()],
                |r| r.get(0),
            )?)
    }

    /// A write by the same caller on the same connection, rolled back regardless of what `f` does:
    /// a trial computation (`integrity.repost.start`).
    pub(crate) fn trial_write<R>(
        &self,
        f: impl FnOnce(&mut crate::ctx::WriteCtx<'_>) -> Result<R>,
    ) -> Result<R> {
        let mut tx = crate::ctx::WriteCtx::with_actor(self.app(), self.conn(), self.actor());
        tx.probe(f)
    }

    /// A recorder's book digests by source ([`crate::platform::ledger::digest::recorder_digests`]).
    pub(crate) fn recorder_digests(
        &self,
        recorder: &kernel::Id,
    ) -> Result<std::collections::BTreeMap<String, String>> {
        crate::platform::ledger::digest::recorder_digests(self.conn(), recorder)
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// A page from the bounded reads is complete or an error, never silently the first rows (a
    /// truncated page must not change the result): a catalog longer than the list reads at once
    /// (10 000) gives an error to the draft hook that picks from it, and a short one is returned
    /// whole.
    #[test]
    fn a_page_of_a_catalog_is_whole_or_an_error() {
        use crate::posting::BoundedReads;
        let t = crate::testing::TestApp::new();
        let insert = |n: usize| {
            crate::platform::write_guard::platform_write(|| {
                let tx = t.conn.unchecked_transaction()?;
                {
                    let mut st = tx.prepare(
                        "INSERT INTO pri_core_catalog_items(id, type, code, name, name_key, \
                         created_at, updated_at, created_by, updated_by) \
                         VALUES (?1, 'counterparty', ?2, ?3, ukey(?3), '2026-01-01', \
                         '2026-01-01', ?4, ?4)",
                    )?;
                    for i in 0..n {
                        st.execute(rusqlite::params![
                            kernel::Id::new().to_string(),
                            format!("B{i:05}"),
                            format!("Контрагент {i:05}"),
                            kernel::Id::from_u128(1).to_string()
                        ])?;
                    }
                }
                tx.commit()
            })
            .unwrap();
        };
        let page = |t: &crate::testing::TestApp| {
            t.read(|ctx| {
                let r: &dyn BoundedReads = ctx;
                Ok(r.catalog_items_page("counterparty", None).map(|v| v.len()))
            })
        };
        let before = page(&t).unwrap();
        insert(3);
        assert_eq!(page(&t).unwrap(), before + 3);
        insert(10_001);
        let err = page(&t).unwrap_err().to_string();
        assert!(err.contains("більше, ніж читається"), "{err}");
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// The read class of a use case is its type: a read use case does not reach the connection (its
    /// SQL is a platform method), and an interactive one does not unwrap its view into the full
    /// read context. The test reads the sources (`src/`) of every crate of the program: the type
    /// stops modules, and this test covers the engine's own use cases. The program is its own tree
    /// (`ce/` of the monorepo, the root of its own repository); crates of other workspaces enforce
    /// the rule in their own tests.
    #[test]
    fn interactive_use_cases_read_through_their_class() {
        // The program root (this crate is `<root>/engine/crates/engine`).
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let mut files = Vec::new();
        let mut crates = 0;
        for (folder, below) in [("engine/crates", ""), ("modules", "backend")] {
            let entries = std::fs::read_dir(repo.join(folder))
                .unwrap_or_else(|e| panic!("{folder} of the program: {e}"));
            for c in entries.flatten() {
                let src = c.path().join(below).join("src");
                if src.is_dir() {
                    crates += 1;
                    rust_files(&src, &mut files);
                }
            }
        }
        assert!(crates > 10, "the crates of the workspace: {crates}");
        let mut found = Vec::new();
        for f in files {
            let text = std::fs::read_to_string(&f).expect("a source file");
            if !text.contains("Query for")
                || f.ends_with("platform/api/usecase.rs")
                || f.ends_with("platform/api/interactive.rs")
            {
                continue;
            }
            let name = f.strip_prefix(&repo).unwrap_or(&f).display().to_string();
            if text.contains(".conn()") {
                found.push(format!("{name}: the connection in a read use case"));
            }
            if text.contains("usecase::Fast;") {
                for unwrap in [
                    "platform_reads(",
                    "reads_of(",
                    "bounded_read_ctx(",
                    "read_ctx(",
                ] {
                    if text.contains(unwrap) {
                        found.push(format!(
                            "{name}: `{unwrap}` in an interactive read use case"
                        ));
                    }
                }
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
}
