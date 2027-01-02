import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart' hide LoadingIndicator;

import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/models/document_picture.dart';
import '../../../core/models/models.dart';
import '../../../core/models/sections.dart';
import '../../../core/modules/active_modules.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../core/ui/actions/action_target/action_target.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/outcome_tone.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/typed_ahead.dart';
import '../../../core/ui_prefs.dart';
import '../../../shell/routes.dart';
import '../../print/print_actions.dart';
import '../../print/print_button.dart';
import '../../sections/sections_provider.dart';
import '../../users/others_changes.dart';
import '../document_form_page/document_form_page.dart' show newDraftDate;
import '../document_slots.dart';
import '../document_status.dart';
import '../period_note.dart' show periodGenitive;
import 'create_type_dialog/create_type_dialog.dart';
import 'journal_filters.dart';
import 'journal_rows.dart';
import 'repost_dialog/repost_dialog.dart';
import '../../../core/ui/actions/push_page.dart';

export 'journal_filters.dart'
    show JournalDateMode, JournalFilter, JournalFilterBar, parseJournalFilter;

part 'journal_actions.dart';

/// The document the journal has to show after its form closed.
typedef _Target = ({
  String id,
  String? number,
  String date,
  String type,
  DocStatus status,
});

/// Journal of documents with filters by type, dates, status and text.
///
/// After a form opened from the journal closes, the journal puts the cursor on
/// that document (loading up to [maxRevealPages] pages); if the document is
/// outside the filter, a strip says so and offers to show it. The row glides
/// into view once the form is gone and, if the document was saved, posted or
/// created there, carries the mark «just changed» for a moment
/// (`DenseTableState.reveal`); so does a row posted, unposted or marked for
/// deletion from the journal itself. The server sorts
/// (`doc.list {orderBy, ascending}`), so «Завантажити ще» continues in the same
/// order. The rows come from [journalRowsProvider], the filters are in
/// [JournalFilterBar], and the commands are in `journal_actions.dart`, in an
/// [ActionHost] over the whole page. The page is not a `ListBuilder`: the
/// commands are in the page header with the print button (its menu of forms)
/// and the refresh icon; «Відкрити» (F2), «Скопіювати» (F9) and «Позначити на
/// вилучення» (Del) are in «⋮» ([ActionMoreButton]) and in the menu of a row
/// (right click, long press); and the cursor is put on a document after its
/// form closes (the focus node of the table).
class DocumentJournalPage extends ConsumerStatefulWidget {
  const DocumentJournalPage({
    super.key,
    this.type,
    this.query = const <String, String>{},
  });

  /// Initial type filter (from `?type=`).
  final String? type;

  /// The query of the address: `status=draft|posted` and `from` / `to`
  /// (`YYYY-MM-DD`), a one-off filter, e.g. from the dashboard. The route
  /// passes it in, as it passes [type]: the journal does not read the router
  /// state with a dependency, because that would rebuild it on every change of
  /// the address and of the page over it.
  final Map<String, String> query;

  /// `?section=<code>`: without [type] the journal lists every type of the
  /// section that the user may view («Усі документи розділу» on a section page,
  /// the signals of its workplace).
  String? get section => query['section'];

  /// `?postable=true`: only the types of the [section] that are posted, as
  /// «Непроведені документи» counts them (`Target`
  /// `DOCUMENT_JOURNAL.postable`).
  bool get postable => query['postable'] == 'true';

  /// `?includeDeleted=false`: leaves out the documents marked for deletion, as
  /// the counters do (`doc.list {includeDeleted}`). `null` includes them, as
  /// the journal always does.
  bool? get includeDeleted => switch (query['includeDeleted']) {
    'false' => false,
    _ => null,
  };

  /// Pages of 100 documents the journal loads at most to find the
  /// document to select.
  static const maxRevealPages = 10;

  @override
  ConsumerState<DocumentJournalPage> createState() =>
      _DocumentJournalPageState();
}

/// The words «Вид документа» and «Контрагент» of the journal keep readable
/// in a narrow window (they were cut to a few letters at 1280×700).
const _readableName = 'Реалізація товарів';

class _DocumentJournalPageState extends ConsumerState<DocumentJournalPage>
    with PrintingState<DocumentJournalPage> {
  final _search = TextEditingController();
  final _host = GlobalKey<ActionHostState>();
  final _tableKey = GlobalKey<DenseTableState<DocListItem>>();
  final _tableFocus = FocusNode(debugLabel: 'journal');
  Timer? _debounce;

  late String? _type = widget.type;
  DocStatus? _status;
  late String _from;
  late String _to;
  JournalDateMode _mode = JournalDateMode.period;
  GridSort? _sort;

  /// Query string of the route last applied (`status`, `from`, `to`).
  String? _appliedQuery;

  /// The dates come from the route (a one-off dashboard filter): a saved filter
  /// restored from the database does not replace them.
  bool _routeDates = false;

  /// The query the rows of this page started with: the argument of
  /// [journalRowsProvider] (later queries go to [JournalRowsNotifier.show]).
  JournalQuery? _started;

  /// Mirror of the table's selected row for the toolbar (the table state
  /// still has the previous rows while this page is being built).
  int _selectedIndex = 0;

  /// A form opened from the journal is still open.
  bool _awaitingForm = false;

  /// The row that the open form was opened from (`null` for a new document or a
  /// copy): after the form, the journal compares it with the row to tell
  /// whether the document changed there ([_changed]).
  DocListItem? _formFrom;

  /// Saved document outside the filter (the strip above the table).
  _Target? _outside;

  @override
  void initState() {
    super.initState();
    _applyStoredFilter();
    _takeRouteQuery();
  }

  /// Applies the filter of the address ([DocumentJournalPage.query]) when it is
  /// new: at the start, and when the address of the same page changes it. In
  /// the latter case the rows are loaded again after the build: the rows are a
  /// provider, and a provider may not change while the router builds.
  void _takeRouteQuery() {
    final query = _routeQuery();
    if (query == _appliedQuery) return;
    final first = _appliedQuery == null;
    _appliedQuery = query;
    _applyRouteQuery();
    if (!first) _reloadAfterBuild();
  }

  /// A reload requested while the page is being built (a new kind or filter in
  /// the address) runs once, after the build.
  bool _reloadAsked = false;
  void _reloadAfterBuild() {
    if (_reloadAsked) return;
    _reloadAsked = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _reloadAsked = false;
      if (mounted) unawaited(_reload());
    });
  }

  @override
  void didUpdateWidget(DocumentJournalPage old) {
    super.didUpdateWidget(old);
    if (old.type != widget.type) {
      _type = widget.type;
      _applyStoredFilter();
      // The address filter overrides the saved filter of the new kind, even if
      // it is the same as before (`?type=a&from=…` → `?type=b&from=…`).
      _appliedQuery = null;
      // The reload waits until after the build: the rows are a provider, and a
      // form opened directly goes back to the journal of its kind on the same
      // page (`/documents` → `/documents?type=…`) while the router builds.
      _reloadAfterBuild();
    }
    _takeRouteQuery();
  }

  @override
  void dispose() {
    _debounce?.cancel();
    _search.dispose();
    _tableFocus.dispose();
    super.dispose();
  }

  // --- filter ----------------------------------------------------------------

  String get _prefsSuffix =>
      _type ?? (widget.section == null ? 'all' : 'section.${widget.section}');

  /// The section of `?section=` from the menu; `null` if there is none or it is
  /// unknown.
  SectionInfo? get _section {
    final code = widget.section;
    if (code == null) return null;
    final sections = ref.read(sectionsProvider).value ?? const [];
    return sections.where((s) => s.code == code).firstOrNull;
  }

  /// The document types of [_section] joined with `,`; `null` if there is no
  /// section. The menu has only the types the user may view; with
  /// `?postable=true`, only those that are posted (`meta.documentTypes`) are
  /// taken, the types that «Непроведені документи» counts.
  String? get _sectionTypes {
    final s = _section;
    if (s == null) return null;
    final posted = widget.postable
        ? {
            for (final t
                in ref.read(documentTypesProvider).value ??
                    const <DocumentTypeMeta>[])
              if (t.postable && !t.system) t.code,
          }
        : null;
    return [
      for (final i in s.items)
        if (i.kind == MenuItemKind.document &&
            (posted == null || posted.contains(i.code)))
          i.code,
    ].join(',');
  }

  /// The types that are never posted ([recordedTypesProvider]): their documents
  /// are not drafts.
  Set<String> _recorded = const {};

  String get _sortPrefsId => 'journal.$_prefsSuffix';

  String _routeQuery() {
    final q = widget.query;
    return [
      for (final k in const [
        'section',
        'postable',
        'includeDeleted',
        'status',
        'from',
        'to',
      ])
        if (q[k] case final v?) '$k=$v',
    ].join('&');
  }

  /// `?status=…&from=…&to=…` of the route: a one-off filter that is not saved.
  /// The address holds the whole filter: a part that the new address lacks is
  /// reset, the state to «усі» and the dates to the saved filter of the kind.
  /// Otherwise a journal opened from the dashboard with `status=draft` and then
  /// from the menu without it would show drafts only.
  void _applyRouteQuery() {
    final q = widget.query;
    _status = switch (q['status']) {
      'draft' => DocStatus.draft,
      'posted' => DocStatus.posted,
      _ => null,
    };
    _outside = null;
    final from = q['from'];
    final to = q['to'];
    if (from != null &&
        to != null &&
        Fmt.parseIso(from) != null &&
        Fmt.parseIso(to) != null) {
      _mode = JournalDateMode.custom;
      _from = from;
      _to = to;
      _routeDates = true;
    } else if (_routeDates) {
      _routeDates = false;
      _applyStoredFilter();
    }
  }

  /// The saved date filter and sort of the current type.
  void _applyStoredFilter() {
    final prefs = ref.read(layoutPrefsProvider.notifier);
    final stored = parseJournalFilter(
      prefs.get(UiPrefKeys.journalFilter(_prefsSuffix)),
    );
    _sort = readGridSort(ref, _sortPrefsId);
    if (stored != null && stored.mode == JournalDateMode.custom) {
      _mode = JournalDateMode.custom;
      _from = stored.from!;
      _to = stored.to!;
    } else {
      _mode = JournalDateMode.period;
      _applyPeriod(ref.read(workingPeriodProvider));
    }
  }

  /// The saved filter of this journal changed outside the journal: the database
  /// values arrived after the page had started from the browser cache (the
  /// filter was changed on another computer). The journal's own saves give the
  /// same values and change nothing.
  void _onStoredFilter(Object? json) {
    if (_routeDates) return;
    final stored = parseJournalFilter(json);
    if (stored == null) return;
    final custom = stored.mode == JournalDateMode.custom;
    final same = custom
        ? _mode == JournalDateMode.custom &&
              _from == stored.from &&
              _to == stored.to
        : _mode == JournalDateMode.period;
    if (same) return;
    setState(() {
      _mode = stored.mode;
      if (custom) {
        _from = stored.from!;
        _to = stored.to!;
      } else {
        _applyPeriod(ref.read(workingPeriodProvider));
      }
      _outside = null;
    });
    unawaited(_reload());
  }

  /// The saved sort restored from the database after the start (see
  /// [_onStoredFilter]).
  void _onStoredSort(Object? json) {
    final sort = GridSort.fromJson(json);
    if (sort == _sort) return;
    setState(() => _sort = sort);
    unawaited(_reload());
  }

  void _saveFilter() {
    ref.read(layoutPrefsProvider.notifier).set(
      UiPrefKeys.journalFilter(_prefsSuffix),
      {
        'mode': _mode.name,
        if (_mode == JournalDateMode.custom) 'from': _from,
        if (_mode == JournalDateMode.custom) 'to': _to,
      },
    );
  }

  void _applyPeriod(Period p) {
    _from = p.fromIso;
    _to = p.toIso;
  }

  void _setType(String? type) {
    setState(() {
      _type = type;
      _outside = null;
      _applyStoredFilter();
    });
    unawaited(_reload());
  }

  void _setMode(JournalDateMode mode) {
    setState(() {
      _routeDates = false;
      _mode = mode;
      if (mode == JournalDateMode.period) {
        _applyPeriod(ref.read(workingPeriodProvider));
      }
      _outside = null;
    });
    _saveFilter();
    unawaited(_reload());
  }

  /// A date typed by hand switches the filter to «Довільний».
  void _setDates({String? from, String? to}) {
    setState(() {
      _routeDates = false;
      _from = from ?? _from;
      _to = to ?? _to;
      _mode = JournalDateMode.custom;
      _outside = null;
    });
    _saveFilter();
    unawaited(_reload());
  }

  void _setStatus(DocStatus? status) {
    setState(() {
      _status = status;
      _outside = null;
    });
    unawaited(_reload());
  }

  void _onSearch(String _) {
    _debounce?.cancel();
    _debounce = Timer(DsDuration.searchDebounce, () => unawaited(_reload()));
  }

  void _onSort(GridSort? sort) {
    setState(() => _sort = sort);
    unawaited(_reload());
  }

  // --- the rows --------------------------------------------------------------

  JournalQuery get _query => (
    type: _type,
    types: _type == null ? _sectionTypes : null,
    includeDeleted: widget.includeDeleted,
    status: _status,
    from: _from,
    to: _to,
    search: _search.text.trim(),
    sort: _sort,
  );

  JournalRows? get _rows =>
      _started == null ? null : ref.read(journalRowsProvider(_started!)).value;

  List<DocListItem> get _items => _rows?.items ?? const [];

  int get _total => _rows?.total ?? 0;

  /// Loads the first page of the current filter. Returns `false` if a newer
  /// load replaced this one, it failed or the page is gone meanwhile. Every
  /// caller goes on only on `true`, so a page that has left (a form over the
  /// journal that went to another page takes the journal with it) never reads
  /// its `ref` after the rows arrive.
  Future<bool> _reload() async {
    final started = _started;
    if (started == null) return false;
    final shown = await ref
        .read(journalRowsProvider(started).notifier)
        .show(_query);
    return shown && mounted;
  }

  /// «Завантажити ще»: the next page; `false` as in [_reload].
  Future<bool> _loadMore() async {
    final started = _started;
    if (started == null) return false;
    try {
      final more = await ref
          .read(journalRowsProvider(started).notifier)
          .loadMore();
      return more && mounted;
    } on Object catch (e) {
      if (mounted) showErrorSnack(context, e);
      return false;
    }
  }

  // --- the document of a closed form -------------------------------------------

  /// Opens a form and, when it closes, shows the document it was closed
  /// with ([fallback]: the row the form was opened from).
  Future<void> _openForm(
    String location, {
    DocListItem? fallback,
    Object? extra,
  }) async {
    ref.read(closedDocumentProvider.notifier).take();
    _awaitingForm = true;
    _formFrom = fallback;
    final result = await pushPage<Object?>(context, location, extra: extra);
    if (!mounted || !_awaitingForm) return;
    _awaitingForm = false;
    final reported = ref.read(closedDocumentProvider.notifier).take();
    final doc = result is Document ? result : reported;
    await _afterForm(doc, fallback);
  }

  /// The form reported the document it closed with, before its route went
  /// (the future of the `push` of a new document never completes): the
  /// row it was opened from is [_formFrom].
  void _onClosedDocument(Document? doc) {
    if (doc == null || !_awaitingForm) return;
    _awaitingForm = false;
    ref.read(closedDocumentProvider.notifier).take();
    unawaited(_afterForm(doc, _formFrom));
  }

  /// What a journal row shows of its document, and when the document was last
  /// changed: if two stamps are equal, the document did not change.
  static Object _stamp(DocListItem d) => (
    d.updatedAt,
    d.status,
    d.deletionMark,
    d.number,
    d.date,
    d.total,
    d.currency,
    d.counterparty,
    d.comment,
    d.businessState?.label,
    d.damaged.length,
  );

  /// Whether the document of [now] changed since the row [before] (`null` if it
  /// was not in the journal before: a new document, a copy).
  static bool _changed(DocListItem? before, DocListItem now) =>
      before == null || _stamp(before) != _stamp(now);

  /// After a form closes, moves the keyboard to the table, whatever had the
  /// focus when the form opened (a toolbar or shell button clicked in the web's
  /// semantics mode, the strip «не входить у відбір»), so ↓ and Enter go
  /// through the documents, not to «Створити» or «Наступний місяць».
  /// [_selectLoaded] puts the cursor on the document itself.
  Future<void> _afterForm(Document? doc, DocListItem? fallback) async {
    await _revealAfterForm(doc, fallback);
    if (!mounted) return;
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted || !(ModalRoute.of(context)?.isCurrent ?? true)) return;
    _tableFocus.requestFocus();
  }

  Future<void> _revealAfterForm(Document? doc, DocListItem? fallback) async {
    final id = doc?.id;
    if (doc != null && id != null) {
      await _reveal((
        id: id,
        number: doc.number,
        date: doc.date,
        type: doc.type,
        status: doc.status,
      ), before: fallback?.id == id ? fallback : null);
    } else if (fallback != null) {
      await _reveal((
        id: fallback.id,
        number: fallback.number,
        date: fallback.date,
        type: fallback.type,
        status: fallback.status,
      ), before: fallback);
    } else {
      await _reload();
    }
  }

  /// Why [t] is not in the journal: parts of «не входить у відбір …».
  /// With [searched] the search is named too (the document was not found
  /// although the other filters let it through).
  List<String> _mismatches(_Target t, {bool searched = false}) => [
    if (_dateOutside(t)) '${Fmt.date(_from)}–${Fmt.date(_to)}',
    if (_type != null && t.type != _type) 'за видом «${_typeLabel ?? _type}»',
    if (_status != null && t.status != _status)
      'за станом «${_status == DocStatus.draft ? 'Чернетки' : 'Проведені'}»',
    if (searched && _search.text.trim().isNotEmpty)
      'за пошуком «${_search.text.trim()}»',
  ];

  bool _dateOutside(_Target t) =>
      t.date.compareTo(_from) < 0 || t.date.compareTo(_to) > 0;

  /// Selects [t] in the journal, or shows the strip if it is outside the
  /// filter. [before] is its row if the form was opened from it.
  Future<void> _reveal(_Target t, {DocListItem? before}) async {
    setState(() => _outside = null);
    if (_mismatches(t).isNotEmpty) {
      await _reload();
      if (mounted) setState(() => _outside = t);
      return;
    }
    if (!await _reload()) return;
    if (!await _selectLoaded(t.id, before: before) && mounted) {
      // Within the dates, type and status: hidden by the search, or beyond
      // the pages the journal loads.
      setState(() => _outside = t);
    }
  }

  /// Puts the cursor on the document [id], loading more pages (at most
  /// [DocumentJournalPage.maxRevealPages] in all) while it is not there. The
  /// row glides into view and, if the document changed since its row [before]
  /// (or was not in the journal), carries the mark «just changed». With [mark]
  /// `false` it only moves the cursor, whatever changed.
  Future<bool> _selectLoaded(
    String id, {
    DocListItem? before,
    bool mark = true,
  }) async {
    for (var page = 1; ; page++) {
      if (!mounted) return false;
      final i = _items.indexWhere((d) => d.id == id);
      if (i >= 0) {
        final changed = mark && _changed(before, _items[i]);
        await WidgetsBinding.instance.endOfFrame;
        if (!mounted) return true;
        _tableKey.currentState?.reveal(i, mark: changed);
        _tableFocus.requestFocus();
        return true;
      }
      if (page >= DocumentJournalPage.maxRevealPages ||
          _items.length >= _total) {
        return false;
      }
      if (!await _loadMore()) return false;
    }
  }

  /// «Показати»: changes the filter so that [t] is in it and selects it.
  /// In the «Робочий період» mode the date part switches the working period
  /// to the month of the document.
  Future<void> _showOutside(_Target t, {required bool widen}) async {
    final day = Fmt.parseIso(t.date);
    if (_type != null && t.type != _type) _type = null;
    if (_status != null && t.status != _status) _status = null;
    // The search cannot be checked here: the accountant asked to see the
    // document, so the search is cleared.
    _search.clear();
    if (day != null && _dateOutside(t)) {
      if (widen || _mode == JournalDateMode.custom) {
        final month = Period.ofDate(day);
        _mode = JournalDateMode.custom;
        if (widen) {
          if (t.date.compareTo(_from) < 0) _from = t.date;
          if (t.date.compareTo(_to) > 0) _to = t.date;
        } else {
          _applyPeriod(month);
        }
        _saveFilter();
      } else {
        // The working period of the whole program follows; the listener
        // below must not reload before the selection.
        final month = Period.ofDate(day);
        _applyPeriod(month);
        await ref.read(workingPeriodProvider.notifier).set(month);
      }
    }
    if (!mounted) return;
    setState(() => _outside = null);
    if (!await _reload()) return;
    await _selectLoaded(t.id);
  }

  String? get _typeLabel {
    final types =
        ref.read(documentTypesProvider).value ?? const <DocumentTypeMeta>[];
    return types
        .where((t) => t.code == _type)
        .map((t) => t.labelPlural)
        .firstOrNull;
  }

  /// The row under the cursor of the table.
  DocListItem? get _current {
    final i = _tableKey.currentState?.selected ?? -1;
    final items = _items;
    return (i >= 0 && i < items.length) ? items[i] : null;
  }

  /// If a colleague changed a document of this journal, a snack bar says who
  /// did what. The rows reload by themselves ([journalRowsProvider]).
  void _announce(ChangeNotification change) {
    final i = _items.indexWhere((d) => d.id == change.id);
    if (i < 0 || !isOthersChange(ref, change)) return;
    final d = _items[i];
    showSnack(
      context,
      othersChangeText(
        change,
        '${d.typeLabel} ${d.number} від ${Fmt.date(d.date)}',
      ),
    );
  }

  /// [v] has neither a value nor an error yet.
  static bool _waiting(AsyncValue<Object?> v) => !v.hasValue && !v.hasError;

  @override
  Widget build(BuildContext context) {
    _recorded = ref.watch(recordedTypesProvider);
    // A section's journal needs the section's types: first the menu (read once
    // per session, so it is missing only at the very start) and, for
    // `postable`, the schema of the types.
    if (widget.section != null &&
        _started == null &&
        (_waiting(ref.watch(sectionsProvider)) ||
            (widget.postable && _waiting(ref.watch(documentTypesProvider))))) {
      return const LoadingIndicator();
    }
    final started = _started ??= _query;
    // Only the snack bar about a colleague's change; the rows follow the
    // changes in their provider.
    followChangesOnScreen(ref, (c) => c.isDocument, (change) {
      if (change.isDocument) _announce(change);
    });
    ref.listen(workingPeriodProvider, (prev, next) {
      if (_mode != JournalDateMode.period) return;
      final same = _from == next.fromIso && _to == next.toIso;
      setState(() {
        _applyPeriod(next);
        _outside = null;
      });
      // «Показати» has already applied the period and loads itself.
      if (!same) unawaited(_reload());
    });
    ref.listen(closedDocumentProvider, (_, next) => _onClosedDocument(next));
    ref.listen(
      layoutPrefsProvider.select(
        (m) => m[UiPrefKeys.journalFilter(_prefsSuffix)],
      ),
      (_, next) => _onStoredFilter(next),
    );
    ref.listen(
      layoutPrefsProvider.select((m) => m[UiPrefKeys.sort(_sortPrefsId)]),
      (_, next) => _onStoredSort(next),
    );
    final rows = ref.watch(journalRowsProvider(started));
    final types =
        ref.watch(documentTypesProvider).value ?? const <DocumentTypeMeta>[];
    final section = _section;
    final typeLabel = _type == null
        ? (section == null ? null : 'Документи розділу «${section.label}»')
        : types
              .where((t) => t.code == _type)
              .map((t) => t.labelPlural)
              .firstOrNull;
    final items = rows.value?.items ?? const <DocListItem>[];
    final current = items.isEmpty
        ? null
        : items[_selectedIndex.clamp(0, items.length - 1)];
    final actions = _actions(current, types);
    final print = actions.firstWhere((a) => a.id == 'print');
    // The commands that modules add to this type's journal stay buttons
    // (`documentJournal`: the import of incoming tax invoices).
    final moduleCommands = [
      if (_type case final type?)
        for (final c in journalCommandsOf(
          ref.watch(activeModulesProvider),
          type,
        ))
          c.id,
    ];

    return ActionHost(
      key: _host,
      actions: actions,
      child: PageFrame(
        title: typeLabel ?? 'Журнал документів',
        subtitle: rows.isLoading
            ? 'Завантаження…'
            : widget.includeDeleted == false
            ? 'Документів: ${rows.value?.total ?? 0}, без позначених на '
                  'вилучення'
            : 'Документів: ${rows.value?.total ?? 0}',
        actions: [
          const ActionButtons(only: ['post', 'unpost']),
          // «Зберегти PDF» is an entry of its menu of forms
          ActionTarget(
            ids: const {'print', 'print-save'},
            child: PrintButton(
              key: const Key('journal-print'),
              idPrefix: 'journal-print',
              forms: _formsOf(current, watch: true),
              enabled: print.enabled,
              busy: printing,
              onPrint: (f) => unawaited(_print(f)),
            ),
          ),
          const ActionButtons(only: ['repost']),
          ActionTarget(
            ids: const {'refresh'},
            // Under the host: the key it names is the host's.
            child: Builder(
              builder: (context) => ToolbarIconButton(
                tooltip: withHostKey(context, 'Оновити', AppCommands.refresh),
                onPressed: () => unawaited(_host.currentState?.run('refresh')),
                icon: DsIcons.refresh,
              ),
            ),
          ),
          if (moduleCommands.isNotEmpty) ActionButtons(only: moduleCommands),
          const ActionButtons(only: ['create']),
          // «Відкрити», «Скопіювати», «Позначити на вилучення»
          const ActionMoreButton(),
        ],
        child: Padding(
          padding: DsPage.body,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              JournalFilterBar(
                types: switch (_sectionTypes?.split(',')) {
                  final codes? => [
                    for (final t in types)
                      if (codes.contains(t.code)) t,
                  ],
                  null => types,
                },
                type: _type,
                onType: _setType,
                allTypes: widget.postable && section != null
                    ? 'Усі види, що проводяться'
                    : 'Усі види',
                from: _from,
                to: _to,
                onDates: _setDates,
                mode: _mode,
                onMode: _setMode,
                status: _status,
                onStatus: _setStatus,
                search: _search,
                onSearch: _onSearch,
                searchList: _tableFocus,
              ),
              if (_outside case final t?) ...[
                const SizedBox(height: 8),
                JournalOutsideStrip(
                  text: _outsideText(t),
                  showLabel: _dateOutside(t) && _mode == JournalDateMode.period
                      ? 'Перейти до ${_monthOf(t.date)}'
                      : 'Показати',
                  canWiden: _dateOutside(t),
                  onShow: () => unawaited(_showOutside(t, widen: false)),
                  onWiden: () => unawaited(_showOutside(t, widen: true)),
                  onClose: () => setState(() => _outside = null),
                ),
              ],
              const SizedBox(height: 12),
              Expanded(
                child: DsCard(
                  clipBehavior: Clip.antiAlias,
                  child: AsyncView<JournalRows>(
                    value: rows,
                    onRetry: () => unawaited(_reload()),
                    data: (data) => _table(data, loading: rows.isLoading),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _table(JournalRows data, {required bool loading}) =>
      DenseTable<DocListItem>(
        key: _tableKey,
        focusNode: _tableFocus,
        // No autofocus while the user types in a module's panel
        // (`PageKeyboard`).
        autofocus: PageKeyboard.isWithPages(context),
        rows: data.items,
        rowKey: (d) => d.id,
        // The rows on the screen are read again: a quiet line under the header.
        reloading: loading,
        sort: _sort,
        onSortChanged: _onSort,
        sortPrefsId: _sortPrefsId,
        // The user shows, hides and reorders the columns of this kind's journal
        // («Колонки…» in the header menu or a row menu, Shift+F10); the choice
        // is kept with the column widths.
        columnsPrefsId: _sortPrefsId,
        // Enter, F2, a double click and one touch of a finger: «Відкрити»
        // of the host.
        onActivate: (_, _) => unawaited(_host.currentState?.run('open')),
        onSelectionChanged: (i, _) => setState(() => _selectedIndex = i),
        onContextMenu: _rowMenu,
        emptyText:
            'Документів за відбором '
            '${Fmt.date(_from)}–${Fmt.date(_to)} немає',
        rowTextStyle: (context, d) =>
            d.deletionMark ? GridStyle.of(context).deletedRowText : null,
        footer: data.hasMore
            ? TextButton(
                onPressed: loading ? null : () => unawaited(_loadMore()),
                child: Text(
                  'Завантажити ще (показано ${data.items.length} з '
                  '${data.total})',
                ),
              )
            : null,
        columns: [
          GridColumn(
            role: docStateRole(
              data.items.any(
                (d) =>
                    !d.deletionMark &&
                    docListState(
                      d.status,
                      postable: !_recorded.contains(d.type),
                    ).isNotEmpty,
              ),
            ),
            id: 'state',
            label: '',
            title: 'Стан',
            value: (d) => d.deletionMark
                ? ''
                : docListState(d.status, postable: !_recorded.contains(d.type)),
            sortKey: 'status',
            tooltip: (d) => docStatusLook(
              d.status,
              deletionMark: d.deletionMark,
              postable: !_recorded.contains(d.type),
            ).label,
            // A narrow window keeps the state, date, number, counterparty and
            // amount in view; the rest goes behind the horizontal scroll.
            essential: true,
            builder: (context, d) => DocStatusBadge(
              status: d.status,
              deletionMark: d.deletionMark,
              postable: !_recorded.contains(d.type),
              listed: true,
              withTooltip: false,
            ),
          ),
          GridColumn(
            role: ColumnRole.date,
            id: 'date',
            label: 'Дата',
            value: (d) => Fmt.date(d.date),
            sortKey: 'date',
            essential: true,
          ),
          GridColumn(
            role: ColumnRole.code,
            id: 'number',
            label: DocNumber.label,
            value: (d) => d.number,
            sortKey: 'number',
            essential: true,
          ),
          GridColumn(
            id: 'type',
            role: ColumnRole.name,
            label: 'Вид документа',
            value: (d) => d.typeLabel,
            picture: (d) => documentPicture(d.type),
            sortKey: 'type',
            flex: 3,
            // In the journal of one kind every row would repeat the title of
            // the page; «Колонки…» brings it back.
            hiddenByDefault: _type != null,
            // A narrow window keeps the kind readable; the comment and the
            // state give way first.
            sample: _readableName,
          ),
          // The operation kind (`operation$`) is shown only if some row on the
          // page has one: most document kinds have none.
          if (data.items.any((d) => d.operationLabel != null))
            GridColumn(
              id: 'operation',
              label: 'Вид операції',
              value: (d) => d.operationLabel ?? '',
              sortKey: 'operation',
              flex: 2,
            ),
          // Whom the documents concern, as the rows on the page tell:
          // «Контрагент», «Працівник» (a payroll document without a
          // counterparty), «Контрагент або працівник». The column stays when
          // nobody is named, since its sort and width belong to the journal.
          GridColumn(
            id: 'party',
            role: ColumnRole.name,
            label: DocListItem.partyColumnLabel(data.items) ?? 'Контрагент',
            value: (d) => d.counterparty ?? '',
            sortKey: 'counterparty',
            flex: 3,
            essential: true,
            sample: _readableName,
          ),
          // The counterparty's role in the document: «Покупець»,
          // «Постачальник», «Казначейство» (the row's `counterparty$role$`).
          // The column appears only if some row on the page has one: an older
          // server sends no roles.
          if (data.items.any((d) => d.partyRoleLabel != null))
            GridColumn(
              id: 'role',
              // A word of a closed list, whole in every window.
              role: ColumnRole.code,
              label: 'Роль',
              value: (d) => d.partyRoleLabel ?? '',
            ),
          GridColumn(
            role: ColumnRole.amount,
            id: 'total',
            label: 'Сума',
            value: (d) => Fmt.amountIn(d.total, d.currency),
            sortKey: 'total',
            essential: true,
          ),
          // The column beside the status shows the state in the books
          // (`businessState`), such as «Не підтверджена обліковими даними» of
          // an incoming tax invoice. It appears only when a row of the page has
          // one. A damaged document is reported in the same column: its row
          // stays and opens, and the amount that cannot be read is blank.
          if (data.items.any(
            (d) => d.businessState != null || d.damaged.isNotEmpty,
          ))
            GridColumn(
              id: 'businessState',
              label: 'Стан обліку',
              value: (d) => d.damaged.isNotEmpty
                  ? damagedLabel
                  : d.businessState?.label ?? '',
              tooltip: (d) => d.damaged.isNotEmpty
                  ? damagedHint(d.damaged)
                  : d.businessState?.hint ?? '',
              // A share, not a fixed 210 px: the column is empty in most rows,
              // and its pill keeps its whole text in the tooltip.
              flex: 2,
              builder: (context, d) => switch (d.businessState) {
                _ when d.damaged.isNotEmpty => StatusPill(
                  key: const Key('journal-damaged'),
                  tone: StatusTone.error,
                  label: damagedLabel,
                  tooltip: damagedHint(d.damaged),
                ),
                final s? => StatusPill(
                  tone: toneOfOutcome(s.outcome),
                  label: s.label,
                  tooltip: s.hint,
                ),
                null => const SizedBox.shrink(),
              },
            ),
          GridColumn(
            id: 'comment',
            label: 'Коментар',
            value: (d) => d.comment,
            sortKey: 'comment',
            flex: 2,
          ),
          // Shows who created the document («Автор»); «Змінив» shows who
          // changed it last.
          GridColumn(
            id: 'author',
            label: 'Автор',
            value: (d) => d.createdBy ?? '',
            tooltip: (d) => d.createdAt == null
                ? ''
                : '${d.createdBy ?? 'Створено'}, '
                      '${Fmt.dateTime(d.createdAt!)}',
            sortKey: 'author',
            // A share too: a name fits 100 px on a laptop and grows on a wide
            // window.
            flex: 1,
          ),
          // On request («Колонки…»): when it was created, who changed it last.
          GridColumn(
            role: ColumnRole.date,
            id: 'createdAt',
            label: 'Дата створення',
            value: (d) => Fmt.dateTime(d.createdAt),
            sortKey: 'createdAt',
            hiddenByDefault: true,
          ),
          GridColumn(
            id: 'changedBy',
            label: 'Змінив',
            value: (d) => d.updatedBy ?? '',
            tooltip: (d) => d.updatedAt == null
                ? ''
                : '${d.updatedBy ?? 'Змінено'}, '
                      '${Fmt.dateTime(d.updatedAt!)}',
            sortKey: 'changedBy',
            flex: 1,
            hiddenByDefault: true,
          ),
        ],
      );

  /// Shows the commands of row [i] on a right click or a long press. The host
  /// gets that row's commands immediately, before the page rebuilds for the
  /// moved cursor.
  void _rowMenu(
    int i,
    DocListItem row,
    Offset position,
    List<ActionMenuEntry> copy, // the copying of the table
  ) {
    final host = _host.currentState;
    if (host == null) return;
    final types =
        ref.read(documentTypesProvider).value ?? const <DocumentTypeMeta>[];
    host.update(_actions(row, types));
    unawaited(
      showActionMenu(context, host: host, position: position, extra: copy),
    );
  }

  String _outsideText(_Target t) {
    final parts = _mismatches(t, searched: true);
    final number = t.number == null || t.number!.isEmpty
        ? 'без номера'
        : t.number!;
    final what = 'Записаний документ $number від ${Fmt.date(t.date)}';
    if (parts.isEmpty) {
      return '$what не знайдено серед перших '
          '${DocumentJournalPage.maxRevealPages * JournalRowsNotifier.pageSize}'
          ' документів відбору.';
    }
    return '$what не входить у відбір ${parts.join(', ')}.';
  }

  static String _monthOf(String date) {
    final d = Fmt.parseIso(date);
    return d == null ? date : periodGenitive(Period.ofDate(d));
  }
}
