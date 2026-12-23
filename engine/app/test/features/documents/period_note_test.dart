import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/features/documents/period_note.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';

/// The strip above a new document dated outside the working period.
void main() {
  test('text names the date, the period and the lock', () {
    expect(
      periodNoteText(
        date: '2026-10-30',
        period: Period(2025, 12),
        lockDate: '2025-12-31',
      ),
      'Дата документа 30.10.2026 поза робочим періодом «Грудень 2025» '
      '(період закрито до 31.12.2025).',
    );
    // A lock before the period is not mentioned.
    expect(
      periodNoteText(
        date: '2026-10-30',
        period: Period(2026, 3),
        lockDate: '2026-02-28',
      ),
      'Дата документа 30.10.2026 поза робочим періодом «Березень 2026».',
    );
    expect(
      periodNoteText(date: '2026-01-05', period: Period(2026, 3)),
      'Дата документа 05.01.2026 поза робочим періодом «Березень 2026».',
    );
    expect(periodGenitive(Period(2026, 10)), 'жовтня 2026');
    expect(periodGenitive(Period(2026, 1)), 'січня 2026');
  });

  Future<(ProviderContainer, List<String>)> pump(
    WidgetTester tester, {
    required String date,
    String? lockDate,
  }) async {
    final events = <String>[];
    final rpc = FakeRpc()..onValue('ui.prefs.set', {});
    final container = ProviderContainer(
      overrides: [
        rpcProvider.overrideWithValue(rpc),
        keyValueStoreProvider.overrideWithValue(
          MemoryKeyValueStore({'session.period': '2025-12'}),
        ),
      ],
    );
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          home: Scaffold(
            body: Consumer(
              builder: (context, ref, _) => PeriodNote(
                date: date,
                period: ref.watch(workingPeriodProvider),
                lockDate: lockDate,
                onSwitch: () => events.add('switch'),
                onDismiss: () => events.add('dismiss'),
              ),
            ),
          ),
        ),
      ),
    );
    return (container, events);
  }

  testWidgets('«Перейти до …» switches the working period to the month of '
      'the document', (tester) async {
    final (container, events) = await pump(
      tester,
      date: '2026-10-30',
      lockDate: '2025-12-31',
    );
    final screen = ScreenHarness(tester);
    final note = screen.byKey(
      NoticeBannerHarness.kind,
      const Key('period-note'),
    );
    const text =
        'Дата документа 30.10.2026 поза робочим періодом «Грудень 2025» '
        '(період закрито до 31.12.2025).';
    expect(note.message, text);
    expect(screen, showsText(text));
    final switchButton = note.button(const Key('period-note-switch'));
    expect(switchButton.label, 'Перейти до жовтня 2026');
    await switchButton.tap();
    expect(container.read(workingPeriodProvider), Period(2026, 10));
    expect(events, ['switch']);
    // Now the date is within the period: the strip is gone.
    expect(note, isNotShown);
  });

  testWidgets('«Залишити» keeps the period', (tester) async {
    final (container, events) = await pump(tester, date: '2026-10-30');
    final dismiss = ScreenHarness(tester)
        .button(const Key('period-note-dismiss'));
    expect(dismiss.label, 'Залишити');
    await dismiss.tap();
    expect(container.read(workingPeriodProvider), Period(2025, 12));
    expect(events, ['dismiss']);
  });

  testWidgets('a date within the working period: nothing is shown', (
    tester,
  ) async {
    await pump(tester, date: '2025-12-15');
    expect(
      ScreenHarness(tester)
          .byKey(NoticeBannerHarness.kind, const Key('period-note')),
      isNotShown,
    );
  });
}
