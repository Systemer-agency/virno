import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/features/closing/closing_api.dart';
import 'package:oblik/features/closing/closing_models.dart';

import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import '../closing_fixtures.dart';
import 'closing_page_harness.dart';

ClosingYearStatus _status(Map<int, String> statuses) =>
    ClosingYearStatus.fromJson(
      2026,
      compactStatus({
        'months': [
          for (final e in statuses.entries)
            monthJson('2026-${e.key.toString().padLeft(2, '0')}', e.value),
        ],
      }),
    );

void main() {
  // The server decides the order of the closing: the screen shows the reason
  // from `availableActions.preview` and has no separate rule.
  group('preview says the reason of the server', () {
    test('enabled — no reason', () {
      final s = _status({1: 'CLOSED', 2: 'CLOSED'});
      expect(previewBlockedReason(s, Period(2026, 3)), isNull);
      expect(previewBlockedReason(s, Period(2026, 2)), isNull);
    });

    test('disabled — the words of the server', () {
      final s = ClosingYearStatus.fromJson(2026, {
        'months': [
          {
            ...monthJson('2026-04', 'OPEN'),
            'availableActions': [
              {
                'id': 'preview',
                'enabled': false,
                'reason': 'Місяці закриваються послідовно: спершу закрийте лютий 2026',
              },
            ],
          },
        ],
      });
      expect(
        previewBlockedReason(s, Period(2026, 4)),
        'Місяці закриваються послідовно: спершу закрийте лютий 2026',
      );
    });

    test('a year is closed when every month has a closing', () {
      expect(
        yearClosed(_status({for (var m = 1; m <= 12; m++) m: 'CLOSED'})),
        isTrue,
      );
      expect(
        yearClosed(
          _status({
            for (var m = 1; m <= 12; m++)
              m: m == 7 ? 'NEEDS_RECLOSE' : 'CLOSED',
          }),
        ),
        isTrue,
      );
      expect(yearClosed(_status({1: 'CLOSED'})), isFalse);
    });
  });

  testWidgets('a closed month before closed months: preview is disabled and '
      'F9 explains why', (tester) async {
    final rpc = closingRpc();
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-01');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(closing.previewButton.look, ButtonLook.outlined);
    expect(closing.previewButton.isEnabled, isFalse);
    await closing.keys.press(LogicalKeyboardKey.f9);
    expect(rpc.count('closing.month.preview'), 0);
    expect(
      app.screen,
      showsTextContaining(
        'щоб перезакрити його, відкрийте лютий 2026',
        times: null,
      ),
    );
  });

  testWidgets('an already closed year cannot be closed again', (tester) async {
    final rpc = closingRpc(
      status: {
        'months': [
          for (var m = 1; m <= 12; m++)
            monthJson(
              '2026-${m.toString().padLeft(2, '0')}',
              'CLOSED',
              lockDate: '2026-12-31',
            ),
        ],
      },
    );
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-10');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(closing.closeYearButton.look, ButtonLook.filled);
    expect(closing.closeYearButton.isEnabled, isFalse);
    expect(app.screen, showsText('2026 рік закрито'));
    expect(closing.closeYearButton.label, '2026 рік закрито');
  });
}
