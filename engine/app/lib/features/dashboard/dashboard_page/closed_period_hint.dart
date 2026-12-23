import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/format/formatters.dart';
import '../../../core/format/period.dart';
import '../../../core/period_lock.dart';
import '../../../core/session.dart';
import '../../../core/ui/ds/ds.dart';
import '../../../core/ui_prefs.dart';
import '../../bases/bases_api.dart';
import '../../documents/period_note.dart' show periodGenitive;
import '../dashboard_data.dart';

// --- closed working period hint ----------------------------------------------

/// One-time hint: the working period is locked up to its end, so new documents
/// get today's date and do not appear in the working period's journals. Shown
/// until the accountant switches the period or dismisses the hint (`ui.prefs`
/// `hint.demoClosedYear`).
class ClosedPeriodHint extends ConsumerWidget {
  const ClosedPeriodHint({super.key, required this.org, required this.period});

  final String org;
  final Period period;

  static const _key = UiPrefKeys.hintDemoClosedYear;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final restored = ref.watch(layoutPrefsProvider.select((m) => m[_key]));
    final seen = restored ?? ref.read(layoutPrefsProvider.notifier).get(_key);
    if (seen == true) return const SizedBox.shrink();
    final lock = ref.watch(periodLockProvider(org));
    if (lock is! AsyncData<String?>) return const SizedBox.shrink();
    final today = ref.watch(businessTodayProvider);
    final day = Fmt.parseIso(today);
    if (day == null) return const SizedBox.shrink();
    final draft = draftDateFor(period, today, lock.value);
    if (!draft.outsidePeriod) return const SizedBox.shrink();
    final target = Period.ofDate(day);
    // Today's month itself is locked to its end, so switching would not help;
    // the form explains each new document's date (PeriodNote).
    if (target == period) return const SizedBox.shrink();
    final base = ref.watch(currentBaseProvider);
    // Says «Демо-рік … закрито» only when the lock reaches 31 December of that
    // year. A demo of the current year is closed only for the months that have
    // ended (it must not say «закрито» when only August–October are).
    final demoYear = base != null && base.isDemo
        ? base.templateYear ?? period.year
        : null;
    final head = demoYear != null && lock.value == '$demoYear-12-31'
        ? 'Демо-рік $demoYear закрито.'
        : 'Робочий період «${period.label}» закрито'
              '${lock.value == null ? '' : ' (дата заборони змін ${Fmt.date(lock.value)})'}.';
    void done() => ref.read(layoutPrefsProvider.notifier).set(_key, true);
    return Padding(
      padding: const EdgeInsets.only(bottom: DsSpace.lg),
      child: NoticeBanner(
        key: const Key('dash-closed-hint'),
        tone: StatusTone.info,
        icon: Icons.lightbulb_outline,
        text:
            '$head Нові документи матимуть дату ${Fmt.date(today)} — '
            'щоб бачити їх у журналах, перейдіть до «${target.label}».',
        actions: [
          TextButton(
            key: const Key('dash-closed-hint-switch'),
            onPressed: () {
              done();
              unawaited(ref.read(workingPeriodProvider.notifier).set(target));
            },
            child: Text('Перейти до ${periodGenitive(target)}'),
          ),
          TextButton(
            key: const Key('dash-closed-hint-dismiss'),
            onPressed: done,
            child: const Text('Зрозуміло'),
          ),
        ],
      ),
    );
  }
}
