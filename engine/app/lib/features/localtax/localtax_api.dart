import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/models/server_enums.g.dart';
import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';

/// A budget of a local tax within a calendar obligation.
class LocalTaxCommunityPart {
  const LocalTaxCommunityPart({
    required this.community,
    required this.name,
    required this.accrued,
    required this.paid,
    required this.balance,
  });

  factory LocalTaxCommunityPart.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return LocalTaxCommunityPart(
      community: r.stringOr('community', ''),
      name: r.stringOr('name', ''),
      accrued: r.stringOr('accrued', '0'),
      paid: r.stringOr('paid', '0'),
      balance: r.stringOr('balance', '0'),
    );
  }

  final String community;
  final String name;
  final String accrued;
  final String paid;
  final String balance;
}

/// One line of the tax calendar of local taxes (`localtax.calendar.get`).
class LocalTaxObligation {
  const LocalTaxObligation({
    required this.key,
    required this.kind,
    required this.tax,
    required this.taxLabel,
    required this.form,
    required this.period,
    required this.label,
    required this.due,
    required this.dueNominal,
    required this.weekend,
    required this.dueNote,
    required this.accrued,
    required this.paid,
    required this.balance,
    required this.status,
    required this.communities,
  });

  factory LocalTaxObligation.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return LocalTaxObligation(
      key: r.stringOr('key', ''),
      kind: LocalTaxObligationKind.parse(r.optString('kind')),
      tax: r.stringOr('tax', ''),
      taxLabel: r.stringOr('taxLabel', ''),
      form: r.stringOr('form', ''),
      period: r.stringOr('period', ''),
      label: r.stringOr('label', ''),
      due: r.stringOr('due', ''),
      dueNominal: r.stringOr('dueNominal', ''),
      weekend: json['weekend'] == true,
      dueNote: r.stringOr('dueNote', ''),
      accrued: r.stringOr('accrued', '0'),
      paid: r.stringOr('paid', '0'),
      balance: r.stringOr('balance', '0'),
      status: LocalTaxObligationStatus.parse(r.optString('status')),
      communities: [
        for (final c in (json['communities'] as List?) ?? const [])
          LocalTaxCommunityPart.fromJson(asJsonMap(c, 'communities')),
      ],
    );
  }

  final String key;

  /// `DECLARATION` or `PAYMENT`; `null` for a code from a newer server.
  final LocalTaxObligationKind? kind;
  final String tax;
  final String taxLabel;

  /// Code of the declaration form (`J0602008`), empty for a payment.
  final String form;

  /// `2026`, `2026-Q1`, `2026-01`.
  final String period;
  final String label;
  final String due;

  /// The deadline by the norm before it moved off a day off.
  final String dueNominal;

  /// The deadline by the norm falls on a day off (ПКУ п. 49.20, 57.1).
  final bool weekend;
  final String dueNote;
  final String accrued;
  final String paid;
  final String balance;

  /// Done, due or overdue; `null` for a code from a newer server.
  final LocalTaxObligationStatus? status;
  final List<LocalTaxCommunityPart> communities;

  bool get isDeclaration => kind == LocalTaxObligationKind.declaration;

  /// The deadline's month, `2026-03`, for grouping.
  String get dueMonth => due.length >= 7 ? due.substring(0, 7) : due;

  /// The regulated report period of a declaration: `2026`, `2026-Q1`.
  String get reportPeriod => period;

  String get statusLabel => switch (status) {
    LocalTaxObligationStatus.done => isDeclaration ? 'подано' : 'сплачено',
    LocalTaxObligationStatus.overdue => 'прострочено',
    LocalTaxObligationStatus.due => isDeclaration ? 'подати' : 'до сплати',
    null => '',
  };

  /// Communities of a payment in one line: «Київська … 2 520,00».
  String communitiesText(String Function(String) amount) =>
      [for (final c in communities) '${c.name}: ${amount(c.balance)}']
          .join('; ');
}

/// Typed calls of the `localtax.*` methods.
class LocalTaxApi {
  const LocalTaxApi(this.rpc);

  final Rpc rpc;

  Future<List<LocalTaxObligation>> calendar(String org, int year) async => [
    for (final j in asJsonList(
      await rpc.call('localtax.calendar.get', {'org': org, 'year': year}),
      'localtax.calendar.get',
    ))
      LocalTaxObligation.fromJson(asJsonMap(j, 'localtax.calendar.get')),
  ];
}

final localTaxApiProvider = Provider<LocalTaxApi>(
  (ref) => LocalTaxApi(ref.watch(rpcProvider)),
);

/// A year's calendar; closings, payments and new objects of taxation change it,
/// so any change reloads it.
final localTaxCalendarProvider = FutureProvider.autoDispose
    .family<List<LocalTaxObligation>, ({String org, int year})>((ref, key) {
      reloadOnChanges(ref, (_) => true);
      return ref.watch(localTaxApiProvider).calendar(key.org, key.year);
    });
