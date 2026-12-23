import 'package:flutter/foundation.dart' show mapEquals;
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../../core/json.dart';
import '../../../core/session_epoch.dart';

/// One level of a report as it was left: its code and its parameters.
typedef ReportLevel = ({String code, JsonMap params});

/// How a formed report was left: the parameters it was opened with, the
/// levels of the drill-down, whether the last one was formed quickly.
class ReportVisit {
  const ReportVisit({
    required this.opened,
    required this.levels,
    required this.quick,
  });

  /// What the page passed to the report: the organization and the working
  /// period of the session. If these differ now, the report starts from the new
  /// ones, not from the visit.
  final JsonMap opened;
  final List<ReportLevel> levels;

  /// Whether the last level took no longer than [quickTime], in which case it
  /// is generated again on the way back. A slower one waits for «Сформувати».
  final bool quick;

  static const quickTime = Duration(seconds: 2);
}

/// The reports generated in this session, by their address: returning to a
/// report (the browser's «Назад», the menu) shows its parameters and drill-down
/// levels as they were left. Kept only in the memory of the window: another
/// user or another database starts without them.
class ReportVisits {
  /// The addresses kept, the last ones.
  static const most = 30;

  final _visits = <String, ReportVisit>{};

  /// The visit of [address] opened with [opened]; `null` if there is none.
  ReportVisit? of(String address, JsonMap opened) {
    final visit = _visits[address];
    return visit != null && mapEquals(visit.opened, opened) ? visit : null;
  }

  void keep(String address, ReportVisit visit) {
    _visits
      ..remove(address)
      ..[address] = visit;
    if (_visits.length > most) _visits.remove(_visits.keys.first);
  }
}

final reportVisitsProvider = Provider<ReportVisits>((ref) {
  ref.watch(sessionEpochProvider);
  return ReportVisits();
});
