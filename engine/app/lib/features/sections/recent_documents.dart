import 'dart:math' as math;
import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/format/formatters.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/session_epoch.dart';
import '../../core/ui/actions/action_menu/action_menu.dart';
import '../../core/ui/dense_table/dense_table.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../shell/routes.dart';
import '../documents/document_picture.dart';
import '../documents/document_status.dart';
import 'sections_provider.dart';
import '../../core/ui/actions/push_page.dart';

/// Which documents a [RecentDocumentsTable] shows: the organization, the
/// document types joined with `,` (a string keeps the key comparable by value),
/// how many and, for the documents the user opened, their [ids] joined with `,`
/// in display order (`''` means the latest documents of these types by date).
typedef RecentDocumentsKey = ({
  String org,
  String types,
  int limit,
  String ids,
});

/// The documents of [RecentDocumentsKey]; follows server-side document changes.
/// Only of the types the user may view ([viewableDocumentTypes]: «у „Останніх
/// документах“ документів цього типу немає»; the server rejects a filter by a
/// type the user cannot view); if there are none, there are no documents.
///
/// Without ids, the latest by date, newest first. With ids, those documents in
/// the order of the ids (`doc.list {ids}`, at most 100, without the ones marked
/// for deletion): a document that was deleted, belongs to another organization
/// or can no longer be read by the user is not in the response and drops out
/// quietly.
///
/// The list is kept for the session: on returning to a section the rows are
/// shown immediately, and any change made meanwhile is loaded behind them.
final recentDocumentsProvider = FutureProvider.autoDispose
    .family<List<DocListItem>, RecentDocumentsKey>((ref, key) async {
      keepForSession(ref);
      reloadOnChanges(ref, (c) => c.entity == '*' || c.isDocument);
      final types = await viewableDocumentTypes(ref, key.types.split(','));
      if (types.isEmpty) return const [];
      final api = ref.watch(apiProvider);
      if (key.ids.isEmpty) {
        final page = await api.docList(
          org: key.org,
          types: types,
          limit: key.limit,
          ascending: false,
        );
        return page.items;
      }
      final ids = key.ids.split(',').take(recentIdsMax).toList();
      final page = await api.docList(
        org: key.org,
        ids: ids,
        types: types,
        limit: ids.length,
        includeDeleted: false,
      );
      final byId = {for (final d in page.items) d.id: d};
      return [for (final id in ids.take(key.limit)) ?byId[id]];
    });

/// The maximum number of ids `doc.list` accepts.
const recentIdsMax = 100;

/// A type name the columns «Вид» and «Контрагент» keep readable in a narrow
/// block.
const _readableName = 'Реалізація товарів і послуг';

/// The latest documents of the given [types] of an organization, newest first;
/// a double click or Enter opens the document. Follows server changes of
/// documents.
///
/// On a phone a row is a card of two lines: the number and the type with the
/// amount on the right, the date and the counterparty under them, the state as
/// its icon. The right button or a long press of a finger opens the menu of the
/// row: «Відкрити» and the copying of the table.
class RecentDocumentsTable extends ConsumerWidget {
  const RecentDocumentsTable({
    super.key,
    required this.org,
    required this.types,
    this.limit = 50,
    this.emptyText = 'Документів ще немає',
    this.focusNode,
    this.semanticsId,
    this.ids,
    this.cards = false,
    this.fitHeight = false,
    this.rows,
    this.columnsPrefsId = defaultColumnsId,
  });

  /// The user's choice of «Нещодавні» columns, shared by every section:
  /// `view.section.recent` in `ui.prefs`.
  static const defaultColumnsId = 'section.recent';

  /// Where the user's column choice is stored (`DenseTable.columnsPrefsId`).
  final String columnsPrefsId;

  /// As tall as its rows, up to this many (one row when empty), instead of
  /// filling a given height; `null` selects the other modes.
  final int? rows;

  final String org;
  final List<String> types;
  final int limit;
  final String emptyText;
  final FocusNode? focusNode;

  /// `grid:<id>` of the table.
  final String? semanticsId;

  /// The documents the user opened, in this order (at most [recentIdsMax]);
  /// `null` means the latest of [types] by date.
  final List<String>? ids;

  /// At most [limit] rows as cards at their natural height, with no separate
  /// scrolling, no «Сортувати» bar and no «Таблиця / Картки» switch: a finger
  /// on them scrolls the page («Нещодавні» on a phone).
  final bool cards;

  /// Shows as many rows as fit the height and leaves out the rest, so the table
  /// does not scroll inside a scrolling page (a finger on a tablet).
  final bool fitHeight;

  RecentDocumentsKey get _key => (
    org: org,
    types: types.join(','),
    limit: limit,
    ids: ids?.take(recentIdsMax).join(',') ?? '',
  );

  Future<void> _open(BuildContext context, WidgetRef ref, DocListItem d) async {
    await pushPage(context, AppRoutes.document(d.id));
    if (context.mounted) ref.invalidate(recentDocumentsProvider(_key));
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final value = ref.watch(recentDocumentsProvider(_key));
    final items = value.value;
    if (value.hasError && items == null) {
      return ErrorPanel(
        error: value.error!,
        onRetry: () => ref.invalidate(recentDocumentsProvider(_key)),
      );
    }
    // While the rows load, the table stays on screen, empty, with
    // «Завантаження…».
    final rows = items ?? const <DocListItem>[];
    if (this.rows case final most? when !cards) {
      final shown = rows.length > most ? rows.sublist(0, most) : rows;
      return _table(
        context,
        ref,
        shown,
        items,
        rowsShown: math.max(1, shown.length),
      );
    }
    if (fitHeight && !cards) {
      return LayoutBuilder(
        builder: (context, box) {
          if (!box.hasBoundedHeight) return _table(context, ref, rows, items);
          final fit = DenseTable.rowsIn(box.maxHeight, DsGridSize.of(context));
          // With fewer documents than the height holds, the table is as tall as
          // its rows (and the line of an empty table), with no empty card
          // below; while they load, it takes the whole height.
          final shown = math.max(rows.length, DsWorkspace.recentEmptyRows);
          final few = items != null && shown < fit;
          return _table(
            context,
            ref,
            rows.length > fit ? rows.sublist(0, fit) : rows,
            items,
            rowsShown: few ? shown : null,
          );
        },
      );
    }
    return _table(
      context,
      ref,
      cards && rows.length > limit ? rows.sublist(0, limit) : rows,
      items,
    );
  }

  Widget _table(
    BuildContext context,
    WidgetRef ref,
    List<DocListItem> rows,
    List<DocListItem>? items, {
    int? rowsShown,
  }) {
    final recorded = ref.watch(recordedTypesProvider);
    final pictureOf = ref.watch(documentPictureProvider);
    return DenseTable<DocListItem>(
      rows: rows,
      maxVisibleRows: cards ? limit : rowsShown,
      layout: cards ? GridLayout.cards : GridLayout.auto,
      fixedLayout: cards || fitHeight,
      emptyText: items == null ? 'Завантаження…' : emptyText,
      onActivate: (_, d) => unawaited(_open(context, ref, d)),
      onContextMenu: (_, d, position, copy) => unawaited(
        showEntryMenu(
          context,
          position: position,
          entries: [
            ActionMenuEntry(
              id: 'recent-open',
              label: 'Відкрити',
              icon: DsIcons.open,
              onPressed: () => unawaited(_open(context, ref, d)),
            ),
            for (final (i, e) in copy.indexed)
              i == 0
                  ? ActionMenuEntry(
                      id: e.id,
                      label: e.label,
                      icon: e.icon,
                      onPressed: e.onPressed,
                      disabledReason: e.disabledReason,
                      hint: e.hint,
                      keys: e.keys,
                      children: e.children,
                      dividerBefore: true,
                    )
                  : e,
          ],
        ),
      ),
      rowKey: (d) => d.id,
      focusNode: focusNode,
      semanticsId: semanticsId,
      // The user shows, hides and reorders the columns («Колонки…» in the
      // header or row menu, Shift+F10), but not on cards.
      columnsPrefsId: columnsPrefsId,
      rowTextStyle: (context, d) =>
          d.deletionMark ? GridStyle.of(context).deletedRowText : null,
      // Column order: date, number, operation kind, amount, counterparty,
      // comment («Вид», in a section with several kinds, comes after the
      // number; «Дата створення», «Автор» and «Змінив» on request: the block
      // says what the documents are, and with every column it would cut the
      // kind and the counterparty). A narrow window keeps the card's columns in
      // view, and the rest move behind horizontal scrolling.
      columns: [
        GridColumn(
          role: docStateRole(
            rows.any(
              (d) =>
                  !d.deletionMark &&
                  docListState(
                    d.status,
                    postable: !recorded.contains(d.type),
                  ).isNotEmpty,
            ),
          ),
          id: 'state',
          label: '',
          title: 'Стан',
          value: (d) => d.deletionMark
              ? ''
              : docListState(d.status, postable: !recorded.contains(d.type)),
          sortable: false,
          card: RowCardPlace.state,
          builder: (context, d) => DocStatusBadge(
            status: d.status,
            deletionMark: d.deletionMark,
            postable: !recorded.contains(d.type),
            listed: true,
          ),
        ),
        GridColumn(
          role: ColumnRole.date,
          id: 'date',
          label: 'Дата',
          value: (d) => Fmt.date(d.date),
          card: RowCardPlace.detail,
        ),
        GridColumn(
          role: ColumnRole.code,
          id: 'number',
          label: DocNumber.label,
          value: (d) => d.number,
          card: RowCardPlace.title,
        ),
        if (types.length > 1)
          GridColumn(
            id: 'type',
            role: ColumnRole.name,
            label: 'Вид',
            value: (d) => d.typeLabel,
            picture: (d) => pictureOf(d.type),
            flex: 3,
            card: RowCardPlace.title,
            // Readable in a narrow block.
            sample: _readableName,
          ),
        // The operation column for a kind that has one (`operation$`): omitted
        // if no row has it.
        if (rows.any((d) => d.operationLabel != null))
          GridColumn(
            id: 'operation',
            label: 'Вид операції',
            value: (d) => d.operationLabel ?? '',
            flex: 2,
            card: RowCardPlace.hidden,
          ),
        GridColumn(
          role: ColumnRole.amount,
          id: 'total',
          label: 'Сума',
          value: (d) => d.total == null ? '' : Fmt.amount(d.total.toString()),
          card: RowCardPlace.amount,
        ),
        // Whom the documents concern, as their rows say: «Контрагент»,
        // «Працівник» (a payroll document), none when nobody is named.
        if (DocListItem.partyColumnLabel(rows) case final party?)
          GridColumn(
            id: 'party',
            role: ColumnRole.name,
            label: party,
            value: (d) => d.counterparty ?? '',
            sample: _readableName,
            flex: 3,
            card: RowCardPlace.detail,
          ),
        GridColumn(
          role: ColumnRole.date,
          id: 'createdAt',
          label: 'Дата створення',
          value: (d) => Fmt.dateTime(d.createdAt),
          sortValue: (d) => d.createdAt,
          hiddenByDefault: true,
          card: RowCardPlace.hidden,
        ),
        GridColumn(
          id: 'author',
          label: 'Автор',
          value: (d) => d.createdBy ?? '',
          flex: 1,
          hiddenByDefault: true,
          card: RowCardPlace.hidden,
        ),
        // Omitted if no row has a comment: the kind and the party get its room.
        if (rows.any((d) => d.comment.isNotEmpty))
          GridColumn(
            id: 'comment',
            label: 'Коментар',
            value: (d) => d.comment,
            flex: 2,
            card: RowCardPlace.hidden,
          ),
        GridColumn(
          id: 'changedBy',
          label: 'Змінив',
          value: (d) => d.updatedBy ?? '',
          tooltip: (d) => d.updatedAt == null
              ? ''
              : '${d.updatedBy ?? 'Змінено'}, ${Fmt.dateTime(d.updatedAt!)}',
          flex: 1,
          hiddenByDefault: true,
          card: RowCardPlace.hidden,
        ),
      ],
    );
  }
}
