import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/models/server_enums.g.dart';

/// The method that sets «Початковий номер»: the page asks the server whether
/// the user may call it (`api.method`).
const numberingStartSetMethod = 'numbering.start.set';

/// The numbering of one document type of an organization in a year
/// (`numbering.list`, `NumberingRow` of the server).
class NumberingRow {
  const NumberingRow({
    required this.type,
    required this.label,
    required this.prefix,
    required this.next,
    this.last,
    this.start,
  });

  factory NumberingRow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return NumberingRow(
      type: r.requireString('type'),
      label: r.requireString('label'),
      prefix: r.stringOr('prefix', ''),
      next: r.stringOr('next', ''),
      last: r.optInt('last'),
      start: r.optInt('start'),
    );
  }

  /// The document type (`cash.receipt`).
  final String type;

  /// Its name in the plural («Прибуткові касові ордери»).
  final String label;

  /// The prefix of its numbers (`ПКО-`).
  final String prefix;

  /// The number of the next new document of the year (`ПКО-000458`).
  final String next;

  /// The last number of the sequence in the program for the year: the largest
  /// one that a document holds or that the program gave, even if below [start].
  /// `null` if there is none yet (the number just below [start] was given by
  /// the program the books came from, not by this one).
  final int? last;

  /// «Початковий номер»; `null` means from 1.
  final int? start;

  /// «ПКО-000459» of [last], empty when there is none.
  String get lastText => last == null ? '' : numberOf(prefix, last!);

  /// «ПКО-000458» of [start], empty when there is none.
  String get startText => start == null ? '' : numberOf(prefix, start!);

  /// A number of the sequence as the program gives it: the prefix and six
  /// digits.
  static String numberOf(String prefix, int n) =>
      '$prefix${n.toString().padLeft(6, '0')}';
}

/// Whether the user may set «Початковий номер» (the accounting setup right,
/// `special:setup`): the server's verdict for [numberingStartSetMethod]. Until
/// it says otherwise, the answer is yes (the server rejects the call anyway).
class NumberingWriteAccess {
  const NumberingWriteAccess({required this.granted, this.refusal});

  static const unknown = NumberingWriteAccess(granted: true);

  final bool granted;
  final String? refusal;

  /// Why «Змінити початковий номер» is off.
  String get reason =>
      refusal ??
      'Початковий номер задає той, хто має право «Налаштування обліку».';
}

class NumberingApi {
  const NumberingApi(this.rpc);

  final Rpc rpc;

  /// `numbering.list {org, year}`.
  Future<List<NumberingRow>> list(String org, int year) async {
    final r = JsonReader(
      asJsonMap(
        await rpc.call('numbering.list', {'org': org, 'year': year}),
        'numbering.list',
      ),
    );
    return [for (final j in r.mapList('rows')) NumberingRow.fromJson(j)];
  }

  /// `numbering.start.set {org, type, year, start}` → the updated row.
  Future<NumberingRow> setStart(
    String org,
    String type,
    int year,
    int start,
  ) async => NumberingRow.fromJson(
    asJsonMap(
      await rpc.call(numberingStartSetMethod, {
        'org': org,
        'type': type,
        'year': year,
        'start': start,
      }),
      numberingStartSetMethod,
    ),
  );

  /// The verdict of `api.method` for [numberingStartSetMethod].
  Future<NumberingWriteAccess> writeAccess() async {
    final JsonMap json;
    try {
      json = asJsonMap(
        await rpc.call('api.method', {'name': numberingStartSetMethod}),
        'api.method',
      );
    } on Object {
      return NumberingWriteAccess.unknown;
    }
    final r = JsonReader(json);
    if (!r.has('available') || r.boolOr('available', true)) {
      return NumberingWriteAccess.unknown;
    }
    return NumberingWriteAccess(granted: false, refusal: r.optString('reason'));
  }
}

final numberingApiProvider = Provider<NumberingApi>(
  (ref) => NumberingApi(ref.watch(rpcProvider)),
);

/// The numbering of an organization in a year, read again when a document
/// or the organization changes (a new number, a start).
final numberingProvider = FutureProvider.autoDispose
    .family<List<NumberingRow>, ({String org, int year})>((ref, key) {
      reloadOnChanges(
        ref,
        (c) =>
            c.kind == AuditEntity.document ||
            c.kind == AuditEntity.organization ||
            c.entity == '*',
      );
      return ref.watch(numberingApiProvider).list(key.org, key.year);
    });

final numberingWriteAccessProvider =
    FutureProvider.autoDispose<NumberingWriteAccess>((ref) {
      reloadOnChanges(
        ref,
        (c) =>
            c.kind == AuditEntity.access ||
            c.kind == AuditEntity.user ||
            c.entity == '*',
      );
      return ref.watch(numberingApiProvider).writeAccess();
    });
