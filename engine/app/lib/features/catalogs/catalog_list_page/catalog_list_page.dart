import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/session.dart';
import '../../../core/ui/list_builder/list_builder.dart';
import '../../../core/ui/actions/app_action.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/async_view/async_view.dart';
import '../../../core/ui/catalog_columns.dart';
import '../../../core/ui/dense_table/dense_table.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui/page_frame/page_frame.dart';
import '../../../shell/routes.dart';
import 'catalog_list_source.dart';
import '../../../core/ui/actions/push_page.dart';

/// A generic catalog list: search, group navigation for hierarchical catalogs,
/// create (Ins), open (Enter/F2), copy (F9), mark for deletion (Del).
///
/// On return from an item card the list reads its rows again and shows that
/// item: for a created or copied item, the one row new to the list; for an
/// opened item, its row. The row glides into view and, if it is new or changed,
/// briefly carries the «just changed» mark (`DenseTableState.reveal`); so does
/// a row marked for deletion here.
class CatalogListPage extends ConsumerWidget {
  const CatalogListPage({super.key, required this.type});

  final String type;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final meta = ref.watch(catalogTypeProvider(type));
    return AsyncView<CatalogTypeMeta?>(
      value: meta,
      onRetry: () => ref.invalidate(catalogTypesProvider),
      data: (m) => m == null
          ? PageFrame(
              title: 'Довідник не знайдено',
              child: EmptyState(message: 'Сервер не містить довідника «$type»'),
            )
          : CatalogListView(meta: m),
    );
  }
}

class CatalogListView extends ConsumerStatefulWidget {
  const CatalogListView({
    super.key,
    required this.meta,
    this.subtype,
    this.title,
  });

  final CatalogTypeMeta meta;

  /// The items of one type of a subtyped catalog, that is, the values of an
  /// analytics type with its own list (the objects of «Проєкт»): the list shows
  /// them, and Ins creates them.
  final String? subtype;

  /// The title instead of the catalog's plural label («Проєкти»).
  final String? title;

  @override
  ConsumerState<CatalogListView> createState() => _CatalogListViewState();
}

class _CatalogListViewState extends ConsumerState<CatalogListView> {
  final _search = TextEditingController();
  final _tableKey = GlobalKey<DenseTableState<CatalogItem>>();
  final _tableFocus = FocusNode(debugLabel: 'catalog-list');
  Timer? _debounce;

  /// Opened groups (breadcrumbs) for hierarchical catalogs.
  final List<CatalogItem> _groups = [];
  bool _includeDeleted = false;
  String _searchText = '';
  int _pages = 1;
  int _revision = 0;

  /// The rows on the screen while the next answer loads.
  CatalogRows? _shown;

  /// The row to show once the rows of [_revision] arrive ([_resolveReveal]):
  /// the opened item (its id and how it looked, [_stamp]) or, for a new item,
  /// the ids the list had before.
  ({Object? key, Object? stamp, Set<Object?> before})? _pendingReveal;

  CatalogTypeMeta get meta => widget.meta;

  String get _sortPrefsId => catalogSortPrefsId(meta.code);

  @override
  void dispose() {
    _debounce?.cancel();
    _search.dispose();
    _tableFocus.dispose();
    super.dispose();
  }

  CatalogListQuery get _query => (
    type: meta.code,
    subtype: widget.subtype,
    org: meta.orgScoped ? ref.watch(activeOrgIdProvider) : null,
    search: _searchText,
    parent: meta.hierarchical && _groups.isNotEmpty ? _groups.last.id : null,
    includeDeleted: _includeDeleted,
    pages: _pages,
    revision: _revision,
  );

  /// Reloads the list from its first page.
  void _reload() {
    setState(() {
      _pages = 1;
      _revision++;
    });
  }

  /// Reloads the list and, once the rows arrive, shows the item [opened] in it
  /// (`null` means the item new to the list: created or copied).
  void _reloadRevealing([CatalogItem? opened]) {
    final ids = {for (final x in _shown?.items ?? const <CatalogItem>[]) x.id};
    setState(() {
      _pages = 1;
      _revision++;
      _pendingReveal = (
        key: opened?.id,
        stamp: opened == null ? null : _stamp(opened),
        before: ids,
      );
    });
  }

  /// What a row shows of its item, plus its version: if two stamps are equal,
  /// the item did not change.
  static Object _stamp(CatalogItem item) => (
    item.version,
    item.code,
    item.name,
    item.isGroup,
    item.deletionMark,
    jsonEncode(item.data),
  );

  /// The rows requested by [_reloadRevealing] arrived: the row to show is
  /// selected, glides into view and, if new or changed, carries the mark.
  /// Returns `false` if there is nothing to show (the item is not among the
  /// rows: the search, the group or the pages do not have it).
  bool _resolveReveal(CatalogRows rows) {
    final r = _pendingReveal;
    if (r == null) return false;
    _pendingReveal = null;
    final items = rows.items;
    final int i;
    final bool changed;
    if (r.key != null) {
      i = items.indexWhere((x) => x.id == r.key);
      changed = i >= 0 && _stamp(items[i]) != r.stamp;
    } else {
      i = items.indexWhere((x) => !r.before.contains(x.id));
      changed = true;
    }
    if (i < 0) return false;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _tableKey.currentState?.reveal(i, mark: changed);
    });
    return true;
  }

  void _onSearch(String text) {
    _debounce?.cancel();
    _debounce = Timer(DsDuration.searchDebounce, () {
      if (!mounted) return;
      setState(() {
        _searchText = text.trim();
        _pages = 1;
      });
    });
  }

  CatalogItem? get _current {
    final rows = _shown?.items ?? const <CatalogItem>[];
    final i = _tableKey.currentState?.selected ?? -1;
    return i < 0 || i >= rows.length ? null : rows[i];
  }

  Future<String?> _create({bool group = false}) async {
    await pushPage(
      context,
      AppRoutes.newCatalogItem(
        meta.code,
        parent: meta.hierarchical && _groups.isNotEmpty
            ? _groups.last.id
            : null,
        group: group,
        subtype: widget.subtype,
      ),
    );
    if (mounted) _reloadRevealing();
    return null;
  }

  /// F9: a new item with the data of [item], opened as a new card by the
  /// client, since catalogs have no copy command on the server.
  Future<String?> _copy(CatalogItem item) async {
    await pushPage(
      context,
      AppRoutes.newCatalogItem(
        meta.code,
        copyOf: item.id,
        group: item.isGroup,
        subtype: widget.subtype,
      ),
    );
    if (mounted) _reloadRevealing();
    return null;
  }

  /// Enter, F2 or a double click: a group opens in the list, an item opens its
  /// card.
  Future<String?> _open(CatalogItem item) async {
    if (meta.hierarchical && item.isGroup) {
      setState(() {
        _groups.add(item);
        _pages = 1;
      });
      return null;
    }
    await pushPage(context, AppRoutes.catalogItem(meta.code, item.id!));
    if (mounted) _reloadRevealing(item);
    return null;
  }

  void _openGroup(int depth) {
    setState(() {
      _groups.removeRange(depth, _groups.length);
      _pages = 1;
    });
  }

  Future<String?> _toggleDeletion(CatalogItem item) async {
    await ref
        .read(apiProvider)
        .catalogMarkDeleted(meta.code, item.id!, !item.deletionMark);
    if (mounted) _reloadRevealing(item);
    return null;
  }

  /// The list's actions for the selected [item]: the model's «Створити» and
  /// «Позначити на вилучення» (`CREATE`, `MARK_DELETION`); «Група», «Відкрити»,
  /// «Скопіювати» and «Оновити» are the client's own. The server decides
  /// whether they can run: the row's commands, when an older response gives
  /// them, take precedence, and the rest come from the list as a whole
  /// (`catalog.list … availableActions`: an item has no separate state that
  /// changes them), so a missing right states its own reason.
  List<AppAction> _actions(CatalogItem? item) {
    final create = meta.action(StandardCommand.create.id);
    final mark = meta.action(StandardCommand.markDeletion.id);
    final marked = item?.deletionMark ?? false;
    final list = _shown?.actions ?? AvailableActions.unknown;
    final row = (item?.availableActions ?? AvailableActions.unknown).over(list);
    final createId = create?.id ?? StandardCommand.create.id;
    final markId = mark?.id ?? StandardCommand.markDeletion.id;
    final canCreate = list.isEnabled(createId);
    return [
      AppAction(
        id: createId,
        label: create?.label ?? 'Створити',
        icon: DsIcons.add,
        shortcut: AppCommands.create,
        primary: true,
        enabled: canCreate,
        disabledReason: list.reasonOf(createId),
        run: _create,
      ),
      if (meta.hierarchical)
        AppAction(
          id: 'createGroup',
          label: 'Група',
          icon: DsIcons.folderAdd,
          enabled: canCreate,
          disabledReason: list.reasonOf(createId),
          run: () => _create(group: true),
        ),
      AppAction(
        id: 'open',
        label: 'Відкрити',
        shortcut: AppCommands.open,
        enabled: item != null,
        run: () => _open(item!),
      ),
      AppAction(
        id: 'copy',
        label: 'Скопіювати',
        icon: DsIcons.copy,
        shortcut: AppCommands.copy,
        // This is the client's «Створити» with the values of the row (a catalog
        // has no separate `copy` command).
        enabled: item != null && canCreate,
        disabledReason: item == null ? null : list.reasonOf(createId),
        run: () => _copy(item!),
      ),
      AppAction(
        id: markId,
        label: marked
            ? 'Зняти позначку'
            : (mark?.label ?? 'Позначити на вилучення'),
        shortcut: AppCommands.markDeletion,
        enabled: item != null && row.isEnabled(markId),
        disabledReason: item == null ? null : row.reasonOf(markId),
        destructive: !marked,
        confirm: item == null
            ? null
            : marked
            ? '«${item.display}»: зняти позначку на вилучення?'
            : '«${item.display}»: '
                  '${mark?.confirm ?? 'Позначити елемент на вилучення?'}',
        run: () => _toggleDeletion(item!),
      ),
      AppAction(
        id: 'refresh',
        label: 'Оновити',
        shortcut: AppCommands.refresh,
        run: () async {
          _reload();
          return null;
        },
      ),
    ];
  }

  KeyEventResult _onKey(KeyEvent event, int selected) {
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    if (event.logicalKey == LogicalKeyboardKey.backspace &&
        _groups.isNotEmpty) {
      _openGroup(_groups.length - 1);
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  /// Keeps the cursor on the same item when the rows are reloaded.
  void _keepCursor(CatalogRows rows) {
    final keep = _current?.id;
    final i = keep == null ? -1 : rows.items.indexWhere((x) => x.id == keep);
    if (i < 0) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _tableKey.currentState?.select(i);
    });
  }

  @override
  Widget build(BuildContext context) {
    final value = ref.watch(catalogListProvider(_query));
    if (value.value case final rows? when !identical(rows, _shown)) {
      if (!_resolveReveal(rows)) _keepCursor(rows);
      _shown = rows;
    }
    final page = _shown;
    final scheme = Theme.of(context).colorScheme;
    // If every item is loaded, the table sorts by any column itself (references
    // and enums too); otherwise paging needs the server order.
    final sortOnClient = page == null || page.clientSortOnly || page.complete;
    return PageFrame(
      title: widget.title ?? meta.labelPlural,
      subtitle: value.isLoading || page == null
          ? 'Завантаження…'
          : 'Записів: ${page.total}',
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (meta.hierarchical && _groups.isNotEmpty) _breadcrumbs(),
          Expanded(
            child: ListBuilder<CatalogItem>(
              id: _sortPrefsId,
              tableKey: _tableKey,
              focusNode: _tableFocus,
              // The rows on the screen stay while the next query loads.
              value: page != null && !value.hasValue && !value.hasError
                  ? AsyncData(page.items)
                  : value.whenData((r) => r.items),
              onRetry: _reload,
              // While the next query loads, the rows above are passed as data,
              // and the line under the header says so.
              reloading: value.isLoading && page != null,
              rowKey: (item) => item.id,
              actions: _actions,
              // «Створити», and for the chosen row «Відкрити» and
              // «Скопіювати»; «Група», the deletion mark and «Оновити» are
              // in «⋮».
              buttons: (item) => [
                meta.action(StandardCommand.create.id)?.id ??
                    StandardCommand.create.id,
                if (item != null) ...['open', 'copy'],
              ],
              filters: _filters(),
              emptyText: value.isLoading
                  ? 'Завантаження…'
                  : AppCommands.byInput(
                      context,
                      keys:
                          'Записів немає. Натисніть ${AppCommands.createKey}, щоб створити.',
                      touch: 'Записів немає. Новий запис — кнопкою «Створити».',
                    ),
              onKey: _onKey,
              sort: readGridSort(ref, _sortPrefsId),
              onSortChanged: sortOnClient
                  ? null
                  : (_) => setState(() {
                      _pages = 1;
                      _revision++;
                    }),
              rowTextStyle: (context, item) => item.deletionMark
                  ? GridStyle.of(context).deletedRowText
                  : (item.isGroup
                        ? const TextStyle(fontWeight: DsFontWeight.strong)
                        : null),
              footer: page == null || page.complete
                  ? null
                  : TextButton(
                      onPressed: value.isLoading
                          ? null
                          : () => setState(() => _pages++),
                      child: Text(
                        'Завантажити ще (показано ${page.items.length} з '
                        '${page.total})',
                      ),
                    ),
              // Uses the same columns as the selection dialog
              // (catalog_columns.dart).
              columns: catalogColumns(
                meta,
                leading: [
                  GridColumn(
                    id: 'mark',
                    role: ColumnRole.mark,
                    label: '',
                    value: (_) => '',
                    sortable: false,
                    builder: (context, item) => Icon(
                      item.deletionMark
                          ? DsIcons.delete
                          : (item.isGroup ? DsIcons.folder : DsIcons.doc),
                      size: 16,
                      color: item.deletionMark
                          ? scheme.error
                          : scheme.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  /// The search and the filter after the buttons of the list.
  Widget _filters() => Wrap(
    spacing: ActionBar.spacing,
    runSpacing: DsSpace.md,
    crossAxisAlignment: WrapCrossAlignment.end,
    children: [
      SizedBox(
        width: 360,
        child: DsSearchField(
          key: const Key('catalog-search'),
          controller: _search,
          onChanged: _onSearch,
          list: _tableFocus,
          // A short hint that is never cut; the tooltip names every field.
          hint: 'Пошук: ${catalogSearchShortHint(meta)}',
          tooltip: 'Пошук: ${catalogSearchHint(meta)}',
        ),
      ),
      DsCheckboxField.inline(
        label: 'Позначені на вилучення',
        value: _includeDeleted,
        onChanged: (v) => setState(() {
          _includeDeleted = v;
          _pages = 1;
        }),
      ),
    ],
  );

  Widget _breadcrumbs() => Padding(
    padding: const EdgeInsets.fromLTRB(DsSpace.xl, DsSpace.md, DsSpace.xl, 0),
    child: Wrap(
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        TextButton.icon(
          onPressed: () => _openGroup(0),
          icon: const Icon(DsIcons.folderOpen),
          label: Text(widget.title ?? meta.labelPlural),
        ),
        for (var i = 0; i < _groups.length; i++) ...[
          const Icon(DsIcons.chevronRight, size: 18),
          TextButton(
            onPressed: () => _openGroup(i + 1),
            child: Text(_groups[i].display),
          ),
        ],
      ],
    ),
  );
}
