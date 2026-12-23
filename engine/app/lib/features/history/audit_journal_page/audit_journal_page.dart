import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/file_format.dart';
import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/rpc/rpc_exception.dart';
import '../../../core/session.dart';
import '../../../core/ui/actions/action_buttons/action_buttons.dart';
import '../../../core/ui/actions/action_host/action_host.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/app_dialog/app_dialog.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/error_view/error_view.dart';
import '../../../core/ui/file_saver.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../core/ui/split_pane/split_pane.dart';
import '../../../core/ui_prefs.dart';
import '../../../shell/routes.dart';
import '../../auth/auth_api.dart';
import '../../print/print_actions.dart';
import '../../reports/report_logic.dart';
import 'audit_verify_dialog/audit_verify_dialog.dart';
import '../compare_dialog/compare_dialog.dart';
import '../history_api.dart';
import '../../../core/format/plural.dart';

/// Code of the journal's server report; its PDF and CSV take the same filters
/// as the screen.
const auditJournalReport = 'audit_journal';

/// `ui.prefs` key of the journal filters.
const auditFilterPrefKey = 'audit.filter';

/// `audit.kind.list` (the fallback list for an older server).
final auditKindsProvider = FutureProvider.autoDispose<AuditKinds>((ref) async {
  try {
    return await ref.watch(historyApiProvider).auditKinds();
  } on RpcException {
    return AuditKinds.fallback;
  }
});

/// `audit.stats.get` for the status line.
final auditStatsProvider = FutureProvider.autoDispose<AuditStats>(
  (ref) => ref.watch(historyApiProvider).auditStats(),
);

/// `audit.operation.get {id}`: an operation with all its entries and parameters.
final auditOpProvider = FutureProvider.autoDispose.family<AuditOp, int>(
  (ref, id) => ref.watch(historyApiProvider).auditGet(id),
);

/// The users for the filter, including disabled ones (they remain in the
/// journal).
final _auditUsersProvider = FutureProvider.autoDispose<List<UserInfo>>((
  ref,
) async {
  try {
    return await ref.watch(authApiProvider).userList(includeDisabled: true);
  } on RpcException {
    return const [];
  }
});

/// The journal's operations for one filter: the first page plus those that
/// «Показати ще» added by cursor.
class AuditJournal {
  const AuditJournal(this.items, this.next, {this.loadingMore = false});

  final List<AuditOp> items;

  /// The cursor of the next page; `null` if there is nothing more.
  final int? next;

  /// «Показати ще» is loading.
  final bool loadingMore;
}

/// `audit.operation.list` of [AuditQuery] (without a cursor); [more] adds
/// the next page.
class AuditJournalNotifier extends AsyncNotifier<AuditJournal> {
  AuditJournalNotifier(this.query);

  final AuditQuery query;

  @override
  Future<AuditJournal> build() async {
    final page = await ref.watch(historyApiProvider).auditList(query);
    return AuditJournal(page.items, page.nextCursor);
  }

  /// The next page by the cursor, once at a time; a failure keeps the rows.
  Future<void> more() async {
    final current = state.value;
    final next = current?.next;
    if (current == null || next == null || current.loadingMore) return;
    state = AsyncData(AuditJournal(current.items, next, loadingMore: true));
    try {
      final page = await ref
          .read(historyApiProvider)
          .auditList(query.copyWith(cursor: () => next));
      if (!ref.mounted) return;
      state = AsyncData(
        AuditJournal([...current.items, ...page.items], page.nextCursor),
      );
    } on Object {
      if (ref.mounted) state = AsyncData(current);
      rethrow;
    }
  }
}

/// The journal for one filter.
final auditJournalProvider = AsyncNotifierProvider.autoDispose
    .family<AuditJournalNotifier, AuditJournal, AuditQuery>(
      AuditJournalNotifier.new,
    );

enum _PeriodMode { working, custom, all }

/// «Адміністрування → Журнал змін»: who changed what and when. Filters are on
/// the left (period, users, groups, object type, organization, search),
/// operations in the middle (more load with «Показати ще» or by moving past the
/// last row), and the selected operation's details on the right: the changed
/// objects with «Відкрити» and «Показати зміни», the «до/після» of settings and
/// the technical details. PDF / CSV are the report `audit_journal` with the
/// same filters; «Перевірити цілісність» runs `audit.chain.check`.
class AuditJournalPage extends ConsumerStatefulWidget {
  const AuditJournalPage({super.key, this.user, this.entity, this.entityId});

  /// `?user=` — «Журнал моїх змін».
  final String? user;

  /// `?entity=&entityId=` — «Усі зміни об'єкта в журналі».
  final String? entity;
  final String? entityId;

  @override
  ConsumerState<AuditJournalPage> createState() => _AuditJournalPageState();
}

class _AuditJournalPageState extends ConsumerState<AuditJournalPage> {
  _PeriodMode _mode = _PeriodMode.working;
  String? _from;
  String? _to;
  final Set<String> _users = {};
  final Set<String> _kinds = {};
  String? _objectType;
  String? _org;
  final _search = TextEditingController();
  Timer? _searchDebounce;

  /// The search the list is filtered by (the typed one after a pause).
  String _searched = '';
  int? _selectedId;

  /// The rows shown while the rows of a new filter load.
  AuditJournal? _shown;

  /// `null` means open on a wide window and folded on a narrow one.
  bool? _filtersOpen;
  final _tableFocus = FocusNode(debugLabel: 'audit-journal');
  final _host = GlobalKey<ActionHostState>();

  bool get _objectFilter => widget.entityId != null;

  @override
  void initState() {
    super.initState();
    _restoreFilters();
    if (widget.user case final u?) _users.add(u);
    if (_objectFilter) _mode = _PeriodMode.all;
    _searched = _search.text;
  }

  @override
  void dispose() {
    _search.dispose();
    _searchDebounce?.cancel();
    _tableFocus.dispose();
    super.dispose();
  }

  void _restoreFilters() {
    if (widget.user != null || _objectFilter) return;
    final stored = ref
        .read(layoutPrefsProvider.notifier)
        .get(auditFilterPrefKey);
    if (stored is! Map) return;
    final r = JsonReader(asJsonMap(stored));
    _mode = switch (r.optString('mode')) {
      'custom' => _PeriodMode.custom,
      'all' => _PeriodMode.all,
      _ => _PeriodMode.working,
    };
    if (_mode == _PeriodMode.custom) {
      _from = r.optString('from');
      _to = r.optString('to');
    }
    _users.addAll(r.stringList('users'));
    _kinds.addAll(r.stringList('kinds'));
    _objectType = r.optString('objectType');
    _org = r.optString('org');
    _search.text = r.stringOr('search', '');
  }

  void _storeFilters() {
    if (widget.user != null || _objectFilter) return;
    ref.read(layoutPrefsProvider.notifier).set(auditFilterPrefKey, {
      'mode': _mode.name,
      if (_mode == _PeriodMode.custom) 'from': ?_from,
      if (_mode == _PeriodMode.custom) 'to': ?_to,
      if (_users.isNotEmpty) 'users': _users.toList(),
      if (_kinds.isNotEmpty) 'kinds': _kinds.toList(),
      'objectType': ?_objectType,
      'org': ?_org,
      if (_search.text.trim().isNotEmpty) 'search': _search.text.trim(),
    });
  }

  /// The entity of the object type filter: a document type with the group
  /// «Документи» only, a catalog type with «Довідники» only.
  AuditEntity? get _objectEntity {
    if (_kinds.length != 1) return null;
    final kind = AuditKind.parse(_kinds.first);
    if (kind == AuditKind.document) return AuditEntity.document;
    if (kind == AuditKind.catalog) return AuditEntity.catalog;
    return null;
  }

  /// The screen's filter (`build` watches the working period).
  AuditQuery _query(Period period) {
    final (from, to) = switch (_mode) {
      _PeriodMode.working => (period.fromIso, period.toIso),
      _PeriodMode.custom => (_from, _to),
      _PeriodMode.all => (null, null),
    };
    final entity = _objectFilter ? widget.entity : _objectEntity?.wire;
    return AuditQuery(
      from: from,
      to: to,
      users: _users.toList(),
      kinds: _kinds.toList(),
      entity: entity,
      objectType: _objectFilter || entity == null ? null : _objectType,
      entityId: widget.entityId,
      org: _org,
      search: _searched,
    );
  }

  /// A filter changed: it is stored and the list follows it.
  void _changed() {
    _storeFilters();
    setState(() => _searched = _search.text);
  }

  bool _periodPending = false;

  /// An end of «Період» typed or chosen: a ready period sets both ends,
  /// and the journal reads its rows once for the pair.
  void _onPeriod(String field, Object? value, {required bool commit}) {
    if (value == null || !commit) return;
    final v = value.toString();
    if (v == (field == 'from' ? _from : _to)) return;
    setState(() => field == 'from' ? _from = v : _to = v);
    if (_periodPending) return;
    _periodPending = true;
    scheduleMicrotask(() {
      _periodPending = false;
      if (mounted) _changed();
    });
  }

  void _onSearch(String _) {
    _searchDebounce?.cancel();
    _searchDebounce = Timer(DsDuration.searchDebounce, _changed);
  }

  Future<void> _more(AuditQuery query) async {
    try {
      await ref.read(auditJournalProvider(query).notifier).more();
    } on Object catch (e) {
      if (mounted) showErrorSnack(context, e);
    }
  }

  Future<String?> _exportPdf(AuditQuery query) async {
    await openPrintForm(
      context,
      ref.read(pdfOpenerProvider),
      ReportPrint(auditJournalReport, query.filters()),
    );
    return null;
  }

  Future<String?> _exportCsv(AuditQuery query) async {
    final params = query.filters();
    final result = await ref
        .read(apiProvider)
        .reportRun(auditJournalReport, params);
    return saveTextFile(
      csvFileName(auditJournalReport, params),
      reportToCsv(result),
      mimeType: FileFormat.csv.mimeType,
    );
  }

  Future<String?> _verify() async {
    await showAppDialog<void>(
      context,
      builder: (_) => const AuditVerifyDialog(),
    );
    return null;
  }

  List<AppAction> _actions(AuditQuery query, {required bool exportable}) => [
    // PDF / CSV are the server report `audit_journal`, so they appear only when
    // the server has it (not every version does).
    if (exportable) ...[
      AppAction(
        id: 'print',
        label: 'PDF',
        shortcut: AppCommands.print,
        hint: 'PDF з тим самим відбором',
        run: () => _exportPdf(query),
      ),
      AppAction(
        id: 'csv',
        label: FileFormat.csv.label,
        shortcut: const PrimaryActivator(LogicalKeyboardKey.keyE, shift: true),
        hint: '${FileFormat.csv.label} з тим самим відбором',
        run: () => _exportCsv(query),
      ),
    ],
    AppAction(
      id: 'verify',
      label: 'Перевірити цілісність',
      icon: Icons.verified_outlined,
      run: _verify,
    ),
    AppAction(
      id: 'refresh',
      label: 'Оновити',
      shortcut: AppCommands.refresh,
      run: () async {
        ref.invalidate(auditJournalProvider(query));
        return null;
      },
    ),
  ];

  @override
  Widget build(BuildContext context) {
    final query = _query(ref.watch(workingPeriodProvider));
    final value = ref.watch(auditJournalProvider(query));
    final loaded = value.value;
    if (loaded != null && !identical(loaded, _shown)) {
      _shown = loaded;
      // A new list keeps the selected operation if it is there.
      if (!loaded.items.any((o) => o.id == _selectedId)) {
        _selectedId = loaded.items.firstOrNull?.id;
      }
    }
    final width = MediaQuery.sizeOf(context).width;
    final wide = width >= 1100;
    final showFilters = _filtersOpen ?? wide;
    // On a phone, the open filters take the width in place of the journal
    // (beside them, its columns would have room for a few letters only); the
    // filter button folds them back.
    final phone = DsBreakpoint.isPhone(width);
    final items = _shown?.items ?? const <AuditOp>[];
    final selected = items.where((o) => o.id == _selectedId).firstOrNull;
    final exportable =
        ref
            .watch(reportsMetaProvider)
            .value
            ?.any((r) => r.code == auditJournalReport) ??
        false;
    return ActionHost(
      key: _host,
      actions: _actions(query, exportable: exportable),
      child: PageFrame(
        // Tab and Enter move through the fields, then to the buttons
        fieldsFirst: true,
        title: 'Журнал змін',
        subtitle: _objectFilter
            ? 'Зміни одного об\'єкта'
            : 'Хто, що і коли змінив у базі',
        actions: [
          ToolbarIconButton(
            key: const Key('audit-filters-toggle'),
            tooltip: showFilters ? 'Сховати відбір' : 'Показати відбір',
            onPressed: () => setState(() => _filtersOpen = !showFilters),
            icon: showFilters ? Icons.filter_list_off : Icons.filter_list,
          ),
          ActionButtons(
            only: [
              if (exportable) ...['print', 'csv'],
              'verify',
            ],
          ),
          ToolbarIconButton(
            key: const Key('audit-refresh'),
            tooltip: AppCommands.withKey(
              context,
              'Оновити',
              AppCommands.refresh,
            ),
            onPressed: () => unawaited(_host.currentState?.run('refresh')),
            icon: Icons.refresh,
          ),
        ],
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (showFilters && phone)
              Expanded(child: _filters(context))
            else if (showFilters) ...[
              SizedBox(width: wide ? 280 : 240, child: _filters(context)),
              const VerticalDivider(width: 1),
            ],
            if (!(showFilters && phone))
              Expanded(
                child: SplitPane(
                  id: 'audit.details',
                  axis: Axis.horizontal,
                  initialSecond: 0.4,
                  minFirst: 320,
                  minSecond: 240,
                  first: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (_objectFilter)
                        _ObjectFilterStrip(
                          onClear: () => context.go(AppRoutes.adminAudit),
                        ),
                      BusyBar(
                        busy: value.isLoading || (loaded?.loadingMore ?? false),
                      ),
                      Expanded(child: _table(context, query, value)),
                      const _StatusLine(),
                    ],
                  ),
                  second: selected == null
                      ? const Center(child: Text('Виберіть операцію'))
                      : AuditOpDetails(
                          key: ValueKey('audit-op-${selected.id}'),
                          op: selected,
                        ),
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _table(
    BuildContext context,
    AuditQuery query,
    AsyncValue<AuditJournal> value,
  ) {
    final shown = _shown;
    final items = shown?.items ?? const <AuditOp>[];
    final loading = value.isLoading;
    if (value.error case final error? when !loading) {
      return ErrorPanel(
        error: error,
        onRetry: () => ref.invalidate(auditJournalProvider(query)),
      );
    }
    final index = items.indexWhere((o) => o.id == _selectedId);
    final more = shown?.next != null;
    return DenseTable<AuditOp>(
      key: const Key('audit-table'),
      // its cells addressed `grid:audit/<row>/<column>`
      semanticsId: 'audit',
      rows: items,
      focusNode: _tableFocus,
      autofocus: true,
      initialSelected: index < 0 ? 0 : index,
      rowKey: (o) => o.id,
      emptyText: loading ? 'Завантаження…' : 'За цим відбором змін немає',
      // The journal records the real time of changes, while the working period
      // is an accounting month (a demo year lies in the past), so all the
      // changes are one key away.
      emptyChild: loading || _mode == _PeriodMode.all
          ? null
          : EmptyState(
              key: const Key('audit-empty'),
              message: 'За цим відбором змін немає',
              icon: Icons.manage_search,
              action: TextButton(
                key: const Key('audit-show-all'),
                onPressed: () {
                  setState(() => _mode = _PeriodMode.all);
                  _changed();
                },
                child: const Text('Показати за весь час'),
              ),
            ),
      onSelectionChanged: (i, o) {
        setState(() => _selectedId = o.id);
        if (i >= items.length - 1 && more) unawaited(_more(query));
      },
      onActivate: (_, o) => setState(() => _selectedId = o.id),
      footer: !more
          ? null
          : GridFooter(
              children: [
                TextButton(
                  key: const Key('audit-more'),
                  onPressed: loading || (shown?.loadingMore ?? false)
                      ? null
                      : () => unawaited(_more(query)),
                  child: const Text('Показати ще'),
                ),
              ],
            ),
      columns: [
        GridColumn(
          id: 'at',
          role: ColumnRole.code,
          label: 'Час',
          value: (o) => Fmt.dateTime(o.at),
          sortValue: (o) => o.id,
        ),
        GridColumn(
          id: 'userName',
          label: 'Користувач',
          flex: 2,
          value: (o) => o.userName,
        ),
        // The action and the object, which identify a change, stay readable in
        // the narrow space beside the filters and the details; the user and the
        // organization give way first (otherwise the action reads «Створе…» at
        // 1280).
        GridColumn(
          id: 'title',
          role: ColumnRole.name,
          label: 'Дія',
          flex: 4,
          value: (o) => o.title,
        ),
        GridColumn(
          id: 'objectText',
          role: ColumnRole.name,
          label: 'Об\'єкт',
          flex: 4,
          value: (o) => o.objectText,
        ),
        GridColumn(
          id: 'orgName',
          label: 'Організація',
          flex: 2,
          value: (o) => o.orgName ?? '',
        ),
        GridColumn(
          id: 'computer',
          role: ColumnRole.code,
          label: 'Комп\'ютер',
          value: (o) => o.computer,
        ),
      ],
    );
  }

  Widget _filters(BuildContext context) {
    final kinds = ref.watch(auditKindsProvider).value ?? AuditKinds.fallback;
    final users = ref.watch(_auditUsersProvider).value ?? const <UserInfo>[];
    final orgs =
        ref.watch(organizationsProvider).value ?? const <CatalogItem>[];
    final period = ref.watch(workingPeriodProvider);
    final entity = _objectEntity;
    final types = <(String, String)>[
      if (entity == AuditEntity.document)
        for (final t
            in ref.watch(documentTypesProvider).value ??
                const <DocumentTypeMeta>[])
          (t.code, t.label),
      if (entity == AuditEntity.catalog)
        for (final t
            in ref.watch(catalogTypesProvider).value ??
                const <CatalogTypeMeta>[])
          (t.code, t.labelPlural.isNotEmpty ? t.labelPlural : t.label),
    ];
    Widget heading(String text) => Padding(
      padding: const EdgeInsets.only(top: DsSpace.lg, bottom: DsSpace.xs),
      child: SectionTitle.minor(text),
    );
    return FocusTraversalGroup(
      child: ListView(
        key: const Key('audit-filters'),
        padding: const EdgeInsets.all(DsSpace.lg),
        children: [
          DsSearchField(
            key: const Key('audit-search'),
            controller: _search,
            hint: 'Номер, назва, дія',
            onChanged: _onSearch,
            onSubmitted: (_) => _changed(),
            onClear: () {
              _search.clear();
              _changed();
            },
          ),
          heading('Період'),
          DsDropdownField<_PeriodMode>(
            key: const Key('audit-period-mode'),
            value: _mode,
            items: [
              DropdownMenuItem(
                value: _PeriodMode.working,
                child: Text('Робочий період: ${period.label}'),
              ),
              const DropdownMenuItem(
                value: _PeriodMode.custom,
                child: Text('Довільний'),
              ),
              const DropdownMenuItem(
                value: _PeriodMode.all,
                child: Text('Увесь час'),
              ),
            ],
            onChanged: (m) {
              if (m == null) return;
              setState(() {
                _mode = m;
                if (m == _PeriodMode.custom) {
                  _from ??= period.fromIso;
                  _to ??= period.toIso;
                }
              });
              _changed();
            },
          ),
          if (_mode == _PeriodMode.custom) ...[
            const SizedBox(height: DsSpace.md),
            // «Період» as in the parameters of a report:
            // one frame, short forms, F4 and the ready periods; the
            // ends keep `field:from` and `field:to`
            DsPeriodRangeField(
              key: const ValueKey('audit-period'),
              from: const FieldMeta(
                name: 'from',
                label: 'З',
                kind: FieldKind.date,
              ),
              to: const FieldMeta(
                name: 'to',
                label: 'По',
                kind: FieldKind.date,
              ),
              fromValue: _from,
              toValue: _to,
              onChanged: _onPeriod,
            ),
          ],
          if (orgs.length > 1) ...[
            heading('Організація'),
            DsDropdownField<String?>(
              key: const Key('audit-org'),
              value: _org,
              items: [
                const DropdownMenuItem(value: null, child: Text('Усі')),
                for (final o in orgs)
                  DropdownMenuItem(value: o.id, child: Text(o.display)),
              ],
              onChanged: (v) {
                setState(() => _org = v);
                _changed();
              },
            ),
          ],
          if (users.isNotEmpty) ...[
            heading('Користувачі'),
            for (final u in users)
              DsCheckboxField(
                key: Key('audit-user-${u.id}'),
                label: u.disabled ? '${u.name} (вимкнено)' : u.name,
                value: _users.contains(u.id),
                onChanged: (v) {
                  setState(() => v ? _users.add(u.id) : _users.remove(u.id));
                  _changed();
                },
              ),
          ],
          heading('Що змінювали'),
          for (final k in kinds.kinds)
            DsCheckboxField(
              key: Key('audit-kind-${k.code}'),
              label: k.label,
              value: _kinds.contains(k.code),
              onChanged: (v) {
                setState(() {
                  v ? _kinds.add(k.code) : _kinds.remove(k.code);
                  _objectType = null;
                });
                _changed();
              },
            ),
          if (types.isNotEmpty) ...[
            heading(
              entity == AuditEntity.document ? 'Вид документа' : 'Довідник',
            ),
            DsDropdownField<String?>(
              key: ValueKey('audit-type-${entity?.wire}'),
              value: _objectType,
              items: [
                const DropdownMenuItem(value: null, child: Text('Усі')),
                for (final (code, label) in types)
                  DropdownMenuItem(value: code, child: Text(label)),
              ],
              onChanged: (v) {
                setState(() => _objectType = v);
                _changed();
              },
            ),
          ],
          const SizedBox(height: DsSpace.lg),
          Align(
            alignment: Alignment.centerLeft,
            child: TextButton(
              key: const Key('audit-filters-clear'),
              onPressed: () {
                setState(() {
                  _mode = _PeriodMode.working;
                  _users.clear();
                  _kinds.clear();
                  _objectType = null;
                  _org = null;
                  _search.clear();
                });
                _changed();
              },
              child: const Text('Без відбору'),
            ),
          ),
        ],
      ),
    );
  }
}

/// «Показано зміни одного об'єкта» with «Усі зміни».
class _ObjectFilterStrip extends StatelessWidget {
  const _ObjectFilterStrip({required this.onClear});

  final VoidCallback onClear;

  @override
  Widget build(BuildContext context) => NoticeBanner(
    tone: StatusTone.info,
    strip: true,
    dense: true,
    icon: Icons.filter_alt_outlined,
    text: 'Показано зміни одного об\'єкта за весь час',
    actions: [
      TextButton(
        key: const Key('audit-object-clear'),
        onPressed: onClear,
        child: const Text('Усі зміни'),
      ),
    ],
  );
}

/// «Записи зберігаються без обмеження строку (мінімум — 1095 днів).
/// Операцій: 12 345, найдавніша — 03.01.2025».
class _StatusLine extends ConsumerWidget {
  const _StatusLine();

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final stats = ref.watch(auditStatsProvider).value;
    if (stats == null) return const SizedBox.shrink();
    final days = stats.retentionDays;
    final text = [
      days == null
          ? 'Записи зберігаються без обмеження строку.'
          : 'Записи зберігаються без обмеження строку '
                '(мінімум — ${counted(days, 'день', 'дні', 'днів')}).',
      'Операцій: ${stats.ops}'
          '${stats.oldestAt == null ? '' : ', найдавніша — ${Fmt.date(stats.oldestAt)}'}.',
    ].join(' ');
    return Padding(
      key: const Key('audit-status'),
      padding: const EdgeInsets.symmetric(
        horizontal: DsSpace.lg,
        vertical: DsSpace.xs,
      ),
      child: Text(text, style: Theme.of(context).textTheme.bodySmall),
    );
  }
}

/// The details of an operation (right pane): the changed objects with
/// «Відкрити» and «Показати зміни», «до/після» of small objects, «Технічні
/// деталі».
class AuditOpDetails extends ConsumerWidget {
  const AuditOpDetails({super.key, required this.op});

  /// The row of the list (shown while `audit.operation.get` loads).
  final AuditOp op;

  void _open(BuildContext context, AuditEntry e) {
    final kind = AuditEntity.parse(e.entity);
    if (kind == AuditEntity.document) {
      unawaited(context.push(AppRoutes.document(e.entityId)));
    } else if (kind == AuditEntity.catalog && e.objectType.isNotEmpty) {
      unawaited(context.push(AppRoutes.catalogItem(e.objectType, e.entityId)));
    }
  }

  void _diff(BuildContext context, WidgetRef ref, AuditEntry e) {
    final v = e.version;
    if (v == null || v < 2) return;
    final api = ref.read(historyApiProvider);
    unawaited(
      showAppDialog<void>(
        context,
        builder: (_) => VersionCompareDialog(
          title: '${e.display}: версії ${v - 1} і $v',
          tabs: [
            CompareTab(
              label: 'Зміни',
              load: () => e.entity == AuditEntity.document.wire
                  ? api.docDiff(e.entityId, from: v - 1, to: v)
                  : api.catalogDiff(e.entityId, from: v - 1, to: v),
            ),
          ],
        ),
      ),
    );
  }

  /// The label of a table part of the changed object by its code
  /// (`goods` → «Товари»), as the history of the object names it.
  static String Function(String) _tableLabelOf(WidgetRef ref, AuditEntry e) {
    final kind = AuditEntity.parse(e.entity);
    final TableMeta? Function(String)? of = kind == AuditEntity.document
        ? ref
              .watch(documentTypesProvider)
              .value
              ?.where((t) => t.code == e.objectType)
              .firstOrNull
              ?.table
        : kind == AuditEntity.catalog
        ? ref
              .watch(catalogTypesProvider)
              .value
              ?.where((t) => t.code == e.objectType)
              .firstOrNull
              ?.table
        : null;
    return (code) => of?.call(code)?.label ?? code;
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final full = ref.watch(auditOpProvider(op.id));
    final o = full.value ?? op;
    final theme = Theme.of(context);
    return ListView(
      key: const Key('audit-details'),
      padding: const EdgeInsets.all(DsSpace.lg),
      children: [
        SectionTitle(o.title, maxLines: 3),
        const SizedBox(height: DsSpace.xs),
        Text(
          [
            Fmt.dateTime(o.at),
            o.userName,
            o.computer,
            if (o.kindLabel.isNotEmpty) o.kindLabel,
            if (o.orgName != null && o.orgName!.isNotEmpty) o.orgName!,
          ].join(' · '),
          style: theme.textTheme.bodySmall,
        ),
        if (full.hasError) ...[
          const SizedBox(height: DsSpace.md),
          ErrorPanel(
            error: full.error!,
            compact: true,
            onRetry: () => ref.invalidate(auditOpProvider(op.id)),
          ),
        ],
        const SizedBox(height: DsSpace.lg),
        const SectionTitle.minor('Змінені об\'єкти'),
        const SizedBox(height: DsSpace.xs),
        if (o.entries.isEmpty)
          const Text('Операція не змінила окремих об\'єктів.'),
        for (final e in o.entries)
          _EntryCard(
            entry: e,
            tableLabel: _tableLabelOf(ref, e),
            onOpen: e.versioned && e.action != DocVersionAction.markDeleted.wire
                ? () => _open(context, e)
                : null,
            onDiff: e.versioned && (e.version ?? 0) > 1
                ? () => _diff(context, ref, e)
                : null,
          ),
        if (o.moreEntries > 0)
          Padding(
            padding: const EdgeInsets.only(top: DsSpace.xs),
            child: Text('…і ще ${o.moreEntries}'),
          ),
        if (o.method.isNotEmpty || o.params != null)
          ExpansionTile(
            key: const Key('audit-tech'),
            tilePadding: EdgeInsets.zero,
            title: const Text('Технічні деталі'),
            children: [
              Align(
                alignment: Alignment.centerLeft,
                child: Builder(
                  builder: (context) {
                    final text = [
                      'Метод: ${o.method}',
                      if (o.params != null)
                        const JsonEncoder.withIndent('  ').convert(o.params),
                    ].join('\n');
                    return SelectableText(
                      text,
                      semanticsLabel: text,
                      style: DsFieldStyle.codeText,
                    );
                  },
                ),
              ),
            ],
          ),
      ],
    );
  }
}

/// One changed object of an operation.
class _EntryCard extends StatelessWidget {
  const _EntryCard({
    required this.entry,
    required this.tableLabel,
    this.onOpen,
    this.onDiff,
  });

  final AuditEntry entry;

  /// The label of a table part of the object by its code.
  final String Function(String table) tableLabel;
  final VoidCallback? onOpen;
  final VoidCallback? onDiff;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final summary = entry.summary?.text(tableLabel: tableLabel) ?? '';
    final details = entry.details ?? const <String, Object?>{};
    final before = details['before'] ?? entry.summary?.before;
    final after = details['after'] ?? entry.summary?.after;
    return Card(
      key: Key('audit-entry-${entry.id}'),
      margin: const EdgeInsets.only(bottom: DsSpace.md),
      child: Padding(
        padding: const EdgeInsets.all(DsSpace.md),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(
              [
                if (entry.actionLabel.isNotEmpty) entry.actionLabel,
                if (entry.kindLabel.isNotEmpty) entry.kindLabel,
              ].join(' · '),
              style: theme.textTheme.bodySmall,
            ),
            Text(entry.display),
            if (entry.action == DocVersionAction.markDeleted.wire)
              const Align(
                alignment: Alignment.centerLeft,
                child: StatusPill(
                  tone: StatusTone.warning,
                  icon: Icons.delete_outline,
                  label: 'Позначено на вилучення',
                ),
              ),
            if (summary.isNotEmpty)
              Text(summary, style: theme.textTheme.bodySmall),
            if (before != null || after != null)
              Padding(
                padding: const EdgeInsets.only(top: DsSpace.xs),
                child: BeforeAfterTable(before: before, after: after),
              ),
            if (onOpen != null || onDiff != null)
              Wrap(
                spacing: DsSpace.md,
                children: [
                  if (onOpen != null)
                    TextButton(
                      key: Key('audit-open-${entry.id}'),
                      onPressed: onOpen,
                      child: const Text('Відкрити'),
                    ),
                  if (onDiff != null)
                    TextButton(
                      key: Key('audit-diff-${entry.id}'),
                      onPressed: onDiff,
                      child: const Text('Показати зміни'),
                    ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}

/// «до/після» of a parameter, a policy, a rate, the lock date, a user:
/// one row per key that differs.
class BeforeAfterTable extends StatelessWidget {
  const BeforeAfterTable({super.key, this.before, this.after});

  final Object? before;
  final Object? after;

  static String _text(Object? v) => switch (v) {
    null => '—',
    final String s when s.isEmpty => '—',
    final String s => _date(s),
    final bool b => b ? 'так' : 'ні',
    Map() || List() => jsonEncode(v),
    _ => v.toString(),
  };

  static String _date(String s) =>
      RegExp(r'^\d{4}-\d{2}-\d{2}$').hasMatch(s) ? Fmt.date(s) : s;

  @override
  Widget build(BuildContext context) {
    final rows = <(String, String, String)>[];
    final b = before;
    final a = after;
    if (b is Map || a is Map) {
      final bm = b is Map ? asJsonMap(b) : const <String, Object?>{};
      final am = a is Map ? asJsonMap(a) : const <String, Object?>{};
      for (final k in {...bm.keys, ...am.keys}) {
        if (jsonEncode(bm[k]) == jsonEncode(am[k])) continue;
        rows.add((k, _text(bm[k]), _text(am[k])));
      }
    } else {
      rows.add(('Значення', _text(b), _text(a)));
    }
    return SimpleTable(
      key: const Key('before-after'),
      columns: const [
        SimpleColumn('', width: FlexColumnWidth(2)),
        SimpleColumn('Було', width: FlexColumnWidth(3)),
        SimpleColumn('Стало', width: FlexColumnWidth(3)),
      ],
      rows: [
        for (final (k, bt, at) in rows)
          [SimpleCell(k), SimpleCell(bt), SimpleCell(at, emphasis: true)],
      ],
    );
  }
}
