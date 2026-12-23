import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'format/formatters.dart';
import 'format/period.dart';
import 'json.dart';
import 'providers.dart';
import 'models/server_enums.g.dart';

/// The date up to which an organization's data is locked (`period.lock.get`),
/// or `null` if there is no lock. Refreshes itself when the server reports a
/// change of the lock (closing or reopening a month, «Дата заборони змін» in
/// the settings) or a database reset.
final lockDateProvider = FutureProvider.family<String?, String>((
  ref,
  org,
) async {
  ref.listen(changesProvider, (_, next) {
    final change = next.value;
    if (change == null) return;
    if (change.kind == AuditEntity.period ||
        change.kind == AuditEntity.system) {
      ref.invalidateSelf();
    }
  });
  final r = JsonReader(
    asJsonMap(
      await ref.watch(rpcProvider).call('period.lock.get', {'org': org}),
      'period.lock.get',
    ),
  );
  final lock = r.optString('lockDate');
  return lock == null || lock.isEmpty ? null : lock;
});

/// Whether a document dated [date] (`YYYY-MM-DD`) falls into the locked
/// period ending on [lockDate].
bool isDateLocked(String date, String? lockDate) =>
    lockDate != null && lockDate.isNotEmpty && date.compareTo(lockDate) <= 0;

/// Whether [date] (`YYYY-MM-DD`) lies within the month [period].
bool isDateInPeriod(String date, Period period) =>
    date.compareTo(period.fromIso) >= 0 && date.compareTo(period.toIso) <= 0;

/// Result of [draftDateFor]: the date to send in `doc.new {date}` / `doc.copy
/// {date}` and whether the new document will fall outside the working
/// period.
class DraftDate {
  const DraftDate(this.date, {this.outsidePeriod = false, this.reason});

  /// Reason code: every day of the working period up to its end is locked.
  static const periodLocked = 'periodLocked';

  /// `YYYY-MM-DD` to pass to the server; `null` lets the server date the
  /// draft (today, the first open day).
  final String? date;

  /// The new document will not be dated within the working period, so the
  /// form explains it ([PeriodNote]) and the journal may not show it.
  final bool outsidePeriod;

  /// [periodLocked] or `null`.
  final String? reason;

  @override
  bool operator ==(Object other) =>
      other is DraftDate &&
      other.date == date &&
      other.outsidePeriod == outsidePeriod &&
      other.reason == reason;

  @override
  int get hashCode => Object.hash(date, outsidePeriod, reason);

  @override
  String toString() =>
      'DraftDate($date, outsidePeriod: $outsidePeriod, reason: $reason)';
}

/// «Робоча дата» of a new draft (1C «рабочая дата») in the working [period]:
/// 1. [today] (`YYYY-MM-DD`, the server business date) clamped into the period:
///    today itself, the last day of a past month, the first day of a future
///    one;
/// 2. when that day is locked (`<= lockDate`), the first open day
///    `lockDate + 1`, if it still lies within the period;
/// 3. otherwise the whole rest of the period is locked: `date: null`,
///    `outsidePeriod: true`, `reason: periodLocked`. The server then dates the
///    draft (today) and the form shows [PeriodNote].
DraftDate draftDateFor(Period period, String today, String? lockDate) {
  final first = period.fromIso;
  final last = period.toIso;
  final clamped = today.compareTo(first) < 0
      ? first
      : today.compareTo(last) > 0
      ? last
      : today;
  if (!isDateLocked(clamped, lockDate)) return DraftDate(clamped);
  final lock = Fmt.parseIso(lockDate);
  if (lock != null) {
    final open = Fmt.iso(DateTime(lock.year, lock.month, lock.day + 1));
    if (isDateInPeriod(open, period)) {
      return DraftDate(open);
    }
  }
  return const DraftDate(
    null,
    outsidePeriod: true,
    reason: DraftDate.periodLocked,
  );
}

/// The date of a document entered «на підставі» a document dated [sourceDate]
/// (the same rule for every type): the date of a new draft ([draftDate] of
/// [draftDateFor]), but no earlier than the base document, so a return is no
/// earlier than its sale, and a customs declaration no earlier than its
/// receipt. If the working period is locked ([draftDate] is `null`), it is the
/// base document's date, and a locked day is replaced by the first open one,
/// `lockDate + 1`. The server keeps the same lower bound (`doc.new {basedOn}`).
String? basedOnDraftDate(
  String? draftDate,
  String sourceDate,
  String? lockDate,
) {
  if (sourceDate.isEmpty) return draftDate;
  var date = draftDate ?? sourceDate;
  if (date.compareTo(sourceDate) < 0) date = sourceDate;
  if (isDateLocked(date, lockDate)) {
    final lock = Fmt.parseIso(lockDate);
    if (lock == null) return draftDate;
    date = Fmt.iso(DateTime(lock.year, lock.month, lock.day + 1));
  }
  return date;
}

/// The last day of the month before [start], the usual date of the balances
/// (the day before accounting starts). It dates the opening balances of
/// «Перенесення з BAS / 1С» and of a new «Введення залишків необоротних
/// активів».
String defaultOpeningDate(DateTime start) {
  final d = DateTime(start.year, start.month, 0);
  return Fmt.iso(d);
}
