import 'package:flutter/foundation.dart' show listEquals;
import 'package:material_ui/material_ui.dart';

import '../format/decimal.dart';

/// One key of a [GridSort]: the column [key] and the direction.
@immutable
class GridSortKey {
  const GridSortKey(this.key, {this.ascending = true});

  final String key;
  final bool ascending;

  Map<String, Object?> toJson() => {'key': key, 'asc': ascending};

  static GridSortKey? fromJson(Object? json) {
    if (json is! Map) return null;
    final key = json['key'];
    if (key is! String || key.isEmpty) return null;
    final asc = json['asc'];
    return GridSortKey(key, ascending: asc is bool ? asc : true);
  }

  @override
  bool operator ==(Object other) =>
      other is GridSortKey && other.key == key && other.ascending == ascending;

  @override
  int get hashCode => Object.hash(key, ascending);

  @override
  String toString() => '$key ${ascending ? 'asc' : 'desc'}';
}

/// The sort state of a table: the column [key], the direction, and further keys
/// [then], which order in turn the rows equal by [key], as after successive
/// sorts in a spreadsheet.
///
/// For a server-sorted table [key] is the `orderBy` field of the RPC
/// (`GridColumn.sortKey`) and [then] is not used, since the server sorts by one
/// field ([single]). For a client-sorted one [key] is the column's `sortKey`
/// or, without it, its label.
///
/// The click rules (shared by every table: [cycle], [cycleAdded], [pick],
/// [picked]):
/// - a click sorts by the column; rows equal in it keep their previous order,
///   since the old keys become the next ones;
/// - a click on the first key reverses it, and the third click drops it;
/// - Shift+click adds the column as the next key (or reverses it, or drops it,
///   if it already is one);
/// - at most [maxKeys] keys; the oldest one goes first.
@immutable
class GridSort {
  const GridSort(this.key, {this.ascending = true, this.then = const []});

  final String key;
  final bool ascending;

  /// The next keys, in order of priority; never [key] again.
  final List<GridSortKey> then;

  /// The maximum number of sort keys, so that the number by the arrow stays a
  /// digit and the order stays readable.
  static const maxKeys = 3;

  /// All keys: [key] first, then [then].
  List<GridSortKey> get keys => [
    GridSortKey(key, ascending: ascending),
    ...then,
  ];

  /// The first key alone (a server-sorted table).
  GridSort get single => GridSort(key, ascending: ascending);

  /// The sort of [keys] in that order: repeated columns dropped (the first
  /// one wins), at most [maxKeys]; `null` for none.
  static GridSort? of(Iterable<GridSortKey> keys) {
    final seen = <String>{};
    final out = <GridSortKey>[
      for (final k in keys)
        if (seen.add(k.key)) k,
    ];
    if (out.isEmpty) return null;
    final kept = out.take(maxKeys).toList();
    return GridSort(
      kept.first.key,
      ascending: kept.first.ascending,
      then: List.unmodifiable(kept.skip(1)),
    );
  }

  /// The key of the column [column], `null` when it is not sorted.
  GridSortKey? keyOf(String column) =>
      keys.where((k) => k.key == column).firstOrNull;

  /// The rank (1, 2, 3) of the key of [column], shown by its arrow when the
  /// sort has more than one key; `null` otherwise.
  int? rankOf(String column) {
    if (then.isEmpty) return null;
    final i = keys.indexWhere((k) => k.key == column);
    return i < 0 ? null : i + 1;
  }

  /// The state after a click on the header of [column]: a new column sorts
  /// ascending with the old keys following it (ties keep their previous order);
  /// the first key turns descending and then is dropped (the next key becomes
  /// the first; with none left, the default order applies). With [single] (a
  /// server-sorted table) there is only one key: ascending → descending → none,
  /// and another column starts ascending.
  static GridSort? cycle(
    GridSort? current,
    String column, {
    bool single = false,
  }) {
    if (current == null) return GridSort(column);
    if (current.key == column) {
      if (current.ascending) {
        return GridSort(
          column,
          ascending: false,
          then: single ? const [] : current.then,
        );
      }
      return single ? null : of(current.then);
    }
    if (single) return GridSort(column);
    return of([GridSortKey(column), ...current.keys]);
  }

  /// The state after a Shift+click on the header of [column]: a column that is
  /// not a key is added as the last one (ascending; with [maxKeys] keys already
  /// it replaces the last); a key turns descending in place, then is dropped.
  static GridSort? cycleAdded(GridSort? current, String column) {
    if (current == null) return GridSort(column);
    final keys = current.keys;
    final i = keys.indexWhere((k) => k.key == column);
    if (i < 0) {
      final kept = keys.length >= maxKeys ? keys.take(maxKeys - 1) : keys;
      return of([...kept, GridSortKey(column)]);
    }
    if (keys[i].ascending) {
      keys[i] = GridSortKey(column, ascending: false);
      return of(keys);
    }
    keys.removeAt(i);
    return of(keys);
  }

  /// A choice in «Сортувати за…»: [column] in the direction [ascending]
  /// becomes the first key, the old keys follow it ([cycle]).
  static GridSort pick(GridSort? current, String column, bool ascending) =>
      of([GridSortKey(column, ascending: ascending), ...?current?.keys])!;

  /// A choice with Shift in «Сортувати за…»: [column] in the direction
  /// [ascending] is a key in its place, or the last one ([cycleAdded]).
  static GridSort picked(GridSort? current, String column, bool ascending) {
    final keys = current?.keys ?? <GridSortKey>[];
    final key = GridSortKey(column, ascending: ascending);
    final i = keys.indexWhere((k) => k.key == column);
    if (i >= 0) {
      keys[i] = key;
      return of(keys)!;
    }
    final kept = keys.length >= maxKeys ? keys.take(maxKeys - 1) : keys;
    return of([...kept, key])!;
  }

  /// `{"key":"total","asc":false}`: the value of `sort.<id>` in `ui.prefs`;
  /// further keys, if any, are in `then`: `[{"key":"date","asc":true}]`.
  Map<String, Object?> toJson() => {
    'key': key,
    'asc': ascending,
    if (then.isNotEmpty) 'then': [for (final k in then) k.toJson()],
  };

  static GridSort? fromJson(Object? json) {
    final first = GridSortKey.fromJson(json);
    if (first == null) return null;
    final rest = (json as Map)['then'];
    return of([
      first,
      if (rest is List)
        for (final k in rest) ?GridSortKey.fromJson(k),
    ]);
  }

  @override
  bool operator ==(Object other) =>
      other is GridSort &&
      other.key == key &&
      other.ascending == ascending &&
      listEquals(other.then, then);

  @override
  int get hashCode => Object.hash(key, ascending, Object.hashAll(then));

  @override
  String toString() =>
      'GridSort(${[for (final k in keys) k.toString()].join(', ')})';
}

/// The collation of lists: the Ukrainian alphabet with the Russian letters of
/// old names in their usual places. It matches the server's
/// `engine::catalog::uk_sort_key` (`catalog.list {orderBy}`), so a paged list
/// sorted by the server and the same list sorted here agree.
const _collation = 'абвгґдеёєжзиіїйклмнопрстуфхцчшщьъыэюя';

final Map<int, int> _ukRank = {
  for (var i = 0; i < _collation.length; i++) _collation.codeUnitAt(i): i,
};

/// Sorting ignores apostrophes, as Ukrainian dictionaries do («м'ята» sorts as
/// «мята»), whichever character stands for one. The set is the one search uses
/// ([apostrophes] of `search_text.dart`, `kernel::search::APOSTROPHES` of the
/// server).
const _apostrophes = {
  0x27, 0x2BC, 0x2019, 0x2018, 0x60, 0xB4, 0x2B9, 0x2032, //
};

int _rank(int unit) {
  final uk = _ukRank[unit];
  // Every other character (digits, punctuation, «№», Latin letters) comes
  // before the alphabet, in code order — as on the server.
  if (uk != null) return 0x10000 + uk;
  return unit;
}

/// Case-insensitive comparison in the Ukrainian alphabet order. Equal
/// strings up to case are ordered by their raw text, so the order is total
/// and deterministic.
int compareUk(String a, String b) {
  final c = compareUkFolded(a, b);
  return c != 0 ? c : a.compareTo(b);
}

/// [compareUk] without its last step: texts that differ only in case or in the
/// apostrophe («Комп'ютер», «КОМПʼЮТЕР») compare as equal, 0. Table sorting
/// uses it, so such rows tie: the next key orders them, and after the last key
/// they keep their order.
int compareUkFolded(String a, String b) {
  final x = a.toLowerCase();
  final y = b.toLowerCase();
  var i = 0;
  var j = 0;
  while (true) {
    while (i < x.length && _apostrophes.contains(x.codeUnitAt(i))) {
      i++;
    }
    while (j < y.length && _apostrophes.contains(y.codeUnitAt(j))) {
      j++;
    }
    if (i >= x.length || j >= y.length) break;
    final c = _rank(x.codeUnitAt(i)).compareTo(_rank(y.codeUnitAt(j)));
    if (c != 0) return c;
    i++;
    j++;
  }
  return (x.length - i).compareTo(y.length - j);
}

final RegExp _displayDate = RegExp(
  r'^(\d{2})\.(\d{2})\.(\d{4})(?:\s+(\d{2}):(\d{2}))?$',
);
final RegExp _displayPeriod = RegExp(r'^(\d{2})\.(\d{4})$');
final RegExp _isoDate = RegExp(r'^\d{4}-\d{2}(?:-\d{2})?(?:[T ][\d:.]+Z?)?$');

/// The kind of a column's values for client-side sorting, detected from the
/// texts: numeric if all non-empty values are numbers, by date if all are
/// dates, otherwise text.
enum SortValueKind { number, date, text }

/// The date of a display text (`30.10.2026`, `30.10.2026 14:05`, `10.2026`,
/// ISO) as an ISO-like string that sorts chronologically, or `null`.
String? sortableDate(String text) {
  final s = text.trim();
  final d = _displayDate.firstMatch(s);
  if (d != null) {
    final time = d.group(4) == null ? '' : ' ${d.group(4)}:${d.group(5)}';
    return '${d.group(3)}-${d.group(2)}-${d.group(1)}$time';
  }
  final p = _displayPeriod.firstMatch(s);
  if (p != null) return '${p.group(2)}-${p.group(1)}';
  if (_isoDate.hasMatch(s)) return s;
  return null;
}

/// A display number (`1 234,50`, `-0,5`, `20000.00`, `12 %`) as a
/// [Decimal], or `null`.
Decimal? sortableNumber(String text) {
  var s = text.trim();
  if (s.endsWith('%')) s = s.substring(0, s.length - 1);
  s = s.replaceAll('−', '-'); // «−» minus sign
  return Decimal.tryParse(s);
}

/// Detects the [SortValueKind] of [texts] (empty values are ignored).
SortValueKind detectSortKind(Iterable<String> texts, {bool numeric = false}) {
  var anyNumber = true;
  var anyDate = true;
  var seen = false;
  for (final t in texts) {
    if (t.trim().isEmpty) continue;
    seen = true;
    if (anyNumber && sortableNumber(t) == null) anyNumber = false;
    if (anyDate && sortableDate(t) == null) anyDate = false;
    if (!anyNumber && !anyDate) break;
  }
  if (!seen) return numeric ? SortValueKind.number : SortValueKind.text;
  if (anyNumber) return SortValueKind.number;
  if (anyDate) return SortValueKind.date;
  return SortValueKind.text;
}

/// Compares two sort values; `null` and empty strings are "empty". The caller
/// applies the direction, except that empty values always go last. Texts equal
/// up to case and the apostrophe are equal ([compareUkFolded]): a tie for the
/// next sort key.
int compareSortValues(Object? a, Object? b) {
  if (a is String && b is String) return compareUkFolded(a, b);
  if (a is num && b is num) return a.compareTo(b);
  if (a is Comparable && b != null && a.runtimeType == b.runtimeType) {
    return a.compareTo(b);
  }
  return compareUkFolded('$a', '$b');
}

bool isEmptySortValue(Object? v) => v == null || (v is String && v.isEmpty);

/// A stable sort of `0..count-1` by [valueOf]: empty values last in both
/// directions, ties keep the original order.
List<int> sortedOrder(
  int count,
  Object? Function(int index) valueOf, {
  bool ascending = true,
}) => sortedOrderBy(count, [(valueOf, ascending)]);

/// One key of [sortedOrderBy]: the sort value of a row and the direction.
typedef SortCriterion = (Object? Function(int index) valueOf, bool ascending);

/// Stably sorts `0..count-1` by several [criteria] in turn: rows equal by the
/// first are ordered by the second, and so on. For each key empty values go
/// last in both directions, and full ties keep the original order.
List<int> sortedOrderBy(int count, List<SortCriterion> criteria) {
  final values = [
    for (final (valueOf, _) in criteria) List<Object?>.generate(count, valueOf),
  ];
  final order = List<int>.generate(count, (i) => i);
  order.sort((i, j) {
    for (var k = 0; k < criteria.length; k++) {
      final a = values[k][i];
      final b = values[k][j];
      final ea = isEmptySortValue(a);
      final eb = isEmptySortValue(b);
      if (ea || eb) {
        if (ea && eb) continue;
        return ea ? 1 : -1;
      }
      final c = compareSortValues(a, b);
      if (c != 0) return criteria[k].$2 ? c : -c;
    }
    return i.compareTo(j);
  });
  return order;
}

/// Sort values of display [texts] as detected by [detectSortKind]: numbers
/// as [Decimal], dates as ISO strings, the rest as text.
List<Object?> sortValuesOfTexts(List<String> texts, {bool numeric = false}) {
  final kind = detectSortKind(texts, numeric: numeric);
  return [
    for (final t in texts)
      if (t.trim().isEmpty)
        null
      else
        switch (kind) {
          SortValueKind.number => sortableNumber(t),
          SortValueKind.date => sortableDate(t),
          SortValueKind.text => t.trim(),
        },
  ];
}
