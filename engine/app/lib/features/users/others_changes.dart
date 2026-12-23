import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/models/notification.dart';
import '../../core/ui_prefs.dart';
import '../../core/wire_enum.dart';
import 'presence.dart';

/// Whether to notify the user about [change]: true if it was made in another
/// session (not in this window, and not by «Система» without a session) and
/// «Сповіщати про зміни інших користувачів» is on.
bool isOthersChange(WidgetRef ref, ChangeNotification change) {
  final me = ref.read(ownSessionIdProvider);
  final by = change.by?.sessionId;
  if (me == null || by == null || by.isEmpty || by == me) return false;
  return ref.read(interfacePrefsProvider).notifyOthers;
}

/// The change feed actions that have their own wording; any other (`SAVED`,
/// `CHANGED`, an action of a module) reads as «змінив(-ла)».
enum _ChangeAction { posted, unposted, deleted, undeleted }

/// «Анна Коваль провів(-ла) «Реалізація товарів і послуг РН-000012 від
/// 20.01.2026»».
String othersChangeText(ChangeNotification change, String label) {
  final who = change.by?.name ?? '';
  final what = switch (parseWire(_ChangeAction.values, change.action)) {
    _ChangeAction.posted => 'провів(-ла)',
    _ChangeAction.unposted => 'скасував(-ла) проведення',
    _ChangeAction.deleted => 'позначив(-ла) на вилучення',
    _ChangeAction.undeleted => 'зняв(-ла) позначку на вилучення з',
    null => 'змінив(-ла)',
  };
  return '$who $what «$label»';
}
