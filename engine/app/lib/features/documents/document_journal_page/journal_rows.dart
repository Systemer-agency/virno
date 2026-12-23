import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/session.dart';
import '../../../core/ui/grid_sort.dart';

/// What the journal requests from `doc.list`: its filters and the sort. The
/// server does the sorting (`doc.list {orderBy, ascending}`), so «Завантажити
/// ще» continues in the same order.
typedef JournalQuery = ({
  String? type,

  /// Without [type]: the types of a section, joined with `,` (a string keeps
  /// the query comparable by value); `null` means every type.
  String? types,

  /// `false` excludes documents marked for deletion; `null` includes them.
  bool? includeDeleted,
  DocStatus? status,
  String from,
  String to,
  String search,
  GridSort? sort,
});

/// The rows the journal has loaded (its first pages) and how many documents
/// its filter has in all.
class JournalRows {
  const JournalRows(
    this.items,
    this.total, {
    this.actions = AvailableActions.unknown,
    this.next,
  });

  final List<DocListItem> items;

  /// How many documents the filter has, counted up to 10 000 by the server.
  final int total;

  /// The cursor of the page after these rows (`doc.list {next}`, ordered by the
  /// moment): «Завантажити ще» continues after the last row, regardless of what
  /// was added above it meanwhile.
  final String? next;

  /// The commands of the journal as a whole (`availableActions` of
  /// `doc.list`): «Створити» (one type), «Перепровести за період…», with the
  /// reason of a missing right.
  final AvailableActions actions;

  /// Whether «Завантажити ще» has more to load.
  bool get hasMore => next != null || items.length < total;
}

/// The rows of the document journal of the active organization: the first page
/// of the query the journal [JournalRowsNotifier.show]s (the family argument is
/// the query it starts with), with more pages on
/// [JournalRowsNotifier.loadMore]. It follows documents changed anywhere
/// ([reloadOnChanges]) and the organization chosen in the top bar; the old rows
/// stay on screen while new ones load.
final journalRowsProvider = AsyncNotifierProvider.autoDispose
    .family<JournalRowsNotifier, JournalRows, JournalQuery>(
      JournalRowsNotifier.new,
    );

class JournalRowsNotifier extends AsyncNotifier<JournalRows> {
  JournalRowsNotifier(this._query);

  /// Documents in one `doc.list` page.
  static const pageSize = 100;

  JournalQuery _query;

  /// The query the rows are (being) loaded for.
  JournalQuery get query => _query;

  /// The «Завантажити ще» load in progress: a second press waits for it.
  Future<bool>? _more;

  @override
  Future<JournalRows> build() async {
    reloadOnChanges(ref, (c) => c.isDocument);
    ref.watch(activeOrgIdProvider);
    final query = _query;
    final page = await _page(query, offset: 0);
    return JournalRows(
      page.items,
      page.total,
      actions: page.actions,
      next: page.next,
    );
  }

  /// Loads [query] from its first page. `true` when its rows are shown;
  /// `false` when a newer query replaced it or the load failed.
  Future<bool> show(JournalQuery query) async {
    _query = query;
    ref.invalidateSelf();
    try {
      await future;
    } on Object {
      return false;
    }
    return _query == query;
  }

  /// Adds the next page. `false` when there is none, it failed, or the rows
  /// were replaced while it loaded.
  Future<bool> loadMore() =>
      _more ??= _loadMore().whenComplete(() => _more = null);

  Future<bool> _loadMore() async {
    final rows = state.value;
    if (rows == null || !rows.hasMore) return false;
    final query = _query;
    final page = await _page(
      query,
      offset: rows.items.length,
      after: rows.next,
    );
    if (!identical(state.value, rows) || query != _query) return false;
    state = AsyncData(
      JournalRows(
        [...rows.items, ...page.items],
        page.total,
        actions: rows.actions,
        next: page.next,
      ),
    );
    return true;
  }

  Future<ChoicePaged<DocListItem>> _page(
    JournalQuery query, {
    required int offset,
    String? after,
  }) async {
    final org = await ref.read(activeOrganizationFutureProvider);
    final sort = query.sort;
    return ref
        .read(apiProvider)
        .docList(
          org: org?.id,
          types: query.type != null ? [query.type!] : query.types?.split(','),
          from: query.from,
          to: query.to,
          status: query.status,
          includeDeleted: query.includeDeleted,
          search: query.search,
          limit: pageSize,
          offset: offset,
          after: after,
          orderBy: sort?.key,
          ascending: sort?.ascending,
        );
  }
}
