import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/json.dart';
import '../../core/providers.dart';
import '../../core/reload_on_changes.dart';
import '../../core/rpc/rpc_client.dart';
import '../../core/models/server_enums.g.dart';

/// Field of the contract card that makes a contract a financial one
/// (without it the contract is an ordinary one).
const financeKindField = 'finKind';

/// Document «Графік платежів» (`mod-finance`).
const financeScheduleDoc = 'finance.schedule';

/// Whether the contract [data] has financial terms (a `finKind` is chosen).
bool hasFinanceTerms(Object? data) {
  if (data is! Map) return false;
  final kind = data[financeKindField];
  return kind is String && kind.isNotEmpty;
}

/// The `terms` of `finance.schedule.calculate` from the contract card's data:
/// the fields of «Фінансові умови» as the card holds them, without the display
/// texts of references (`<name>$`).
JsonMap financeTermsOf(JsonMap data) => {
  for (final e in data.entries)
    if (!e.key.endsWith(r'$') && e.value != null) e.key: e.value,
};

/// The card field an error of `finance.schedule.calculate` points at:
/// `terms.principal` → `principal`.
String financeFieldOf(String path) {
  for (final prefix in const ['terms.', 'data.']) {
    if (path.startsWith(prefix)) return path.substring(prefix.length);
  }
  return path;
}

/// One payment of a schedule (`finance.schedule.calculate`).
class FinanceScheduleRow {
  const FinanceScheduleRow({
    required this.number,
    required this.date,
    required this.days,
    required this.principal,
    required this.interest,
    required this.total,
    required this.balance,
  });

  factory FinanceScheduleRow.fromJson(int number, JsonMap json) {
    final r = JsonReader(json);
    String a(String k) => r.optString(k) ?? '0.00';
    return FinanceScheduleRow(
      number: number,
      date: r.stringOr('date', ''),
      days: r.optInt('days'),
      principal: a('principal'),
      interest: a('interest'),
      total: a('total'),
      balance: a('balance'),
    );
  }

  /// Number of the payment, from 1.
  final int number;

  /// ISO date of the payment.
  final String date;

  /// Days of the interest period.
  final int? days;
  final String principal;
  final String interest;
  final String total;

  /// Principal left after the payment.
  final String balance;
}

/// `finance.schedule.calculate`: payments by the terms, not recorded.
class FinanceSchedule {
  const FinanceSchedule({
    required this.rows,
    required this.principal,
    required this.interest,
    required this.total,
  });

  factory FinanceSchedule.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final totals = JsonReader(r.mapOr('totals'));
    final rows = r.mapList('rows');
    return FinanceSchedule(
      rows: [
        for (var i = 0; i < rows.length; i++)
          FinanceScheduleRow.fromJson(i + 1, rows[i]),
      ],
      principal: totals.optString('principal') ?? '0.00',
      interest: totals.optString('interest') ?? '0.00',
      total: totals.optString('total') ?? '0.00',
    );
  }

  final List<FinanceScheduleRow> rows;
  final String principal;
  final String interest;
  final String total;
}

/// The next payment of a contract by its schedule.
class FinanceNextPayment {
  const FinanceNextPayment({
    required this.date,
    required this.principal,
    required this.interest,
    required this.total,
  });

  factory FinanceNextPayment.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return FinanceNextPayment(
      date: r.stringOr('date', ''),
      principal: r.optString('principal') ?? '0.00',
      interest: r.optString('interest') ?? '0.00',
      total: r.optString('total') ?? '0.00',
    );
  }

  final String date;
  final String principal;
  final String interest;
  final String total;
}

/// `finance.contractState.get`: a financial contract at the end of a day, in
/// the contract currency.
class FinanceContractState {
  const FinanceContractState({
    required this.currency,
    required this.date,
    required this.principal,
    required this.principalCurrent,
    required this.principalLongTerm,
    required this.overdue,
    required this.interestAccrued,
    required this.interestToDate,
    this.overdueSince,
    this.next,
    this.scheduleDoc,
    this.scheduleDate,
  });

  factory FinanceContractState.fromJson(JsonMap json) {
    final r = JsonReader(json);
    String a(String k) => r.optString(k) ?? '0.00';
    final schedule = r.optMap('schedule');
    final next = r.optMap('next');
    return FinanceContractState(
      currency: r.stringOr('currency', ''),
      date: r.stringOr('date', ''),
      principal: a('principal'),
      principalCurrent: a('principalCurrent'),
      principalLongTerm: a('principalLongTerm'),
      overdue: a('overdue'),
      overdueSince: r.optString('overdueSince'),
      interestAccrued: a('interestAccrued'),
      interestToDate: a('interestToDate'),
      next: next == null ? null : FinanceNextPayment.fromJson(next),
      scheduleDoc: schedule == null
          ? null
          : JsonReader(schedule).optString('docId'),
      scheduleDate: schedule == null
          ? null
          : JsonReader(schedule).optString('date'),
    );
  }

  final String currency;
  final String date;

  /// Principal outstanding, with the overdue part.
  final String principal;
  final String principalCurrent;
  final String principalLongTerm;
  final String overdue;
  final String? overdueSince;

  /// Interest accrued and not paid.
  final String interestAccrued;

  /// The accrued interest plus the interest of the days not accrued yet.
  final String interestToDate;
  final FinanceNextPayment? next;

  /// The schedule in force: its document (none for a schedule by the
  /// terms of the card) and the date it applies from.
  final String? scheduleDoc;
  final String? scheduleDate;

  bool get hasOverdue => (double.tryParse(overdue) ?? 0) != 0;
}

/// `finance.schedule.calculate` for the saved [contract] or for the card's
/// [terms] (one of the two).
Future<FinanceSchedule> buildFinanceSchedule(
  Rpc rpc, {
  String? contract,
  JsonMap? terms,
}) async {
  final json = await rpc.call('finance.schedule.calculate', {
    'contract': ?contract,
    if (contract == null) 'terms': terms ?? const <String, Object?>{},
  });
  return FinanceSchedule.fromJson(
    asJsonMap(json, 'finance.schedule.calculate'),
  );
}

final financeContractStateProvider = FutureProvider.autoDispose
    .family<FinanceContractState, ({String contract, String date})>((
      ref,
      key,
    ) async {
      // Payments, accruals and schedules change the state.
      reloadOnChanges(
        ref,
        (c) =>
            c.isDocument ||
            c.kind == AuditEntity.closing ||
            c.id == key.contract,
      );
      final json = await ref.watch(rpcProvider).call(
        'finance.contractState.get',
        {'contract': key.contract, 'date': key.date},
      );
      return FinanceContractState.fromJson(
        asJsonMap(json, 'finance.contractState.get'),
      );
    });
