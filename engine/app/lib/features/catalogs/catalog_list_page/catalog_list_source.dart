import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/reload_on_changes.dart';
import '../../../core/rpc/rpc_client.dart';
import '../../../core/ui/catalog_columns.dart';
import '../../../core/ui/grid_sort.dart';
import '../../../core/ui_prefs.dart';

/// Rows of a catalog list per request.
const catalogListPageSize = 100;

/// What a catalog list shows: the type, the organization of an
/// `orgScoped` catalog, the search, the open group, the items marked for
/// deletion, how many pages («Завантажити ще») and a [revision] the screen
/// bumps when the user changes the server sort.
typedef CatalogListQuery = ({
  String type,
  String? subtype,
  String? org,
  String search,
  String? parent,
  bool includeDeleted,
  int pages,
  int revision,
});

/// One answer of a catalog list.
class CatalogRows {
  const CatalogRows({
    required this.items,
    required this.total,
    this.clientSortOnly = false,
    this.actions = AvailableActions.unknown,
  });

  final List<CatalogItem> items;
  final int total;

  /// The commands of the list as a whole (`availableActions` of
  /// `catalog.list`): «Створити», «Скопіювати» with the reason of a missing
  /// right.
  final AvailableActions actions;

  /// The server rejected `orderBy` (an older `ledgerd`): the table sorts
  /// the loaded rows itself.
  final bool clientSortOnly;

  /// Whether every item of the list is loaded.
  bool get complete => items.length >= total;
}

/// The id of the stored sort of [type]'s list (`sort.catalog.<type>`).
String catalogSortPrefsId(String type) => 'catalog.$type';

/// The rows of a catalog list (`catalog.list`), reloaded on a change of
/// any catalog the server pushes ([reloadOnChanges]).
final catalogListProvider = FutureProvider.autoDispose
    .family<CatalogRows, CatalogListQuery>((ref, q) async {
      reloadOnChanges(ref, (c) => c.isCatalog || c.entity == q.type);
      final meta = await ref.watch(catalogTypeProvider(q.type).future);
      return _pages(ref, q, _serverSort(ref, q, meta), q.pages);
    });

/// The first [pages] pages of the list.
///
/// A fully loaded list comes in the server's default order, and the table sorts
/// it (by any column; its «unsorted» state is then the default order). A paged
/// list comes in the server order of the stored [sort], each page continuing
/// the previous one; when the last page arrives, the whole list is loaded again
/// in the default order, and the table keeps showing the same sort.
Future<CatalogRows> _pages(
  Ref ref,
  CatalogListQuery q,
  GridSort? sort,
  int pages,
) async {
  if (pages > 1) {
    final previous = await _pages(ref, q, sort, pages - 1);
    if (previous.complete) return previous;
    final next = await _request(
      ref,
      q,
      offset: previous.items.length,
      limit: catalogListPageSize,
      sort: previous.clientSortOnly ? null : sort,
    );
    final all = CatalogRows(
      items: [...previous.items, ...next.items],
      total: next.total,
      clientSortOnly: previous.clientSortOnly || next.clientSortOnly,
      actions: next.actions,
    );
    if (sort == null || !all.complete) return all;
    return _request(ref, q, offset: 0, limit: all.total);
  }
  final first = await _request(ref, q, offset: 0, limit: catalogListPageSize);
  if (sort == null || first.complete) return first;
  // A paged list: the first page in the stored order.
  return _request(ref, q, offset: 0, limit: catalogListPageSize, sort: sort);
}

/// The stored sort, if the server can apply it: the key of a list column (the
/// code, the name or an attribute; the server orders the whole catalog by any
/// of them).
GridSort? _serverSort(Ref ref, CatalogListQuery q, CatalogTypeMeta? meta) {
  final sort = GridSort.fromJson(
    ref
        .read(layoutPrefsProvider.notifier)
        .get(UiPrefKeys.sort(catalogSortPrefsId(q.type))),
  );
  if (sort == null || meta == null) return null;
  final keys = {for (final c in catalogColumns(meta)) ?c.sortKey};
  return keys.contains(sort.key) ? sort : null;
}

Future<CatalogRows> _request(
  Ref ref,
  CatalogListQuery q, {
  required int offset,
  required int limit,
  GridSort? sort,
}) async {
  Future<ChoicePaged<CatalogItem>> run(GridSort? sort) => ref
      .read(apiProvider)
      .catalogList(
        type: q.type,
        subtype: q.subtype,
        org: q.org,
        search: q.search,
        parent: q.parent,
        includeDeleted: q.includeDeleted,
        limit: limit,
        offset: offset,
        orderBy: sort?.key,
        ascending: sort?.ascending ?? true,
      );
  try {
    final page = await run(sort);
    return CatalogRows(
      items: page.items,
      total: page.total,
      actions: page.actions,
    );
  } on RpcException catch (e) {
    final rejected =
        sort != null &&
        (e.code == RpcErrorCode.validation ||
            e.code == RpcErrorCode.invalidParams);
    if (!rejected) rethrow;
    // An older server rejects `orderBy`: sort on the client instead.
    final page = await run(null);
    return CatalogRows(
      items: page.items,
      total: page.total,
      clientSortOnly: true,
      actions: page.actions,
    );
  }
}
