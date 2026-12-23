// Checks the question before changing the versions of a norm
// (`NormClosedMonthsDialog`): the server's warning with the closed months; a
// dangerous change keeps the focus on «Скасувати»; without the right the write
// is disabled with the server's reason.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/app_dialog/app_dialog.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/settings/settings_api.dart';
import 'package:oblik/features/settings/settings_page/norms_view/norm_closed_months_dialog/norm_closed_months_dialog.dart';

import '../../../../../harness_core/harness.dart';
import '../../../../../support/dialog_host.dart';
import '../../../settings_fixtures.dart';
import 'norm_closed_months_dialog_harness.dart';

Future<(DialogAnswer<bool>, NormClosedMonthsDialogHarness)> _ask(
  WidgetTester tester,
  NormWriteResult trial, {
  bool destructive = false,
}) async {
  final answer = await openDialog<bool>(
    tester,
    (c) => showAppDialog<bool>(
      c,
      builder: (_) => NormClosedMonthsDialog(
        title: 'Записати версію в закритий період?',
        what: '«Ставка ЄСВ» з 01.03.2026: 0,23',
        trial: trial,
        confirmLabel: 'Записати',
        destructive: destructive,
      ),
    ),
  );
  return (
    answer,
    ScreenHarness(tester).first(NormClosedMonthsDialogHarness.kind),
  );
}

void main() {
  group('NormClosedMonthsDialog', () {
    testWidgets('the closed months of the server; «Скасувати» has the focus, '
        'Enter refuses', (tester) async {
      final (answer, ask) = await _ask(
        tester,
        NormWriteResult.fromJson(
          normWrite({'trial': true}, months: marchClosed),
        ),
      );
      expect(ask.what, '«Ставка ЄСВ» з 01.03.2026: 0,23');
      final [notice] = ask.warning.banners;
      expect(ask.warning.codes, ['engine.norm_change_touches_closed_months']);
      expect(notice.tone, StatusTone.warning);
      expect(
        notice.message,
        'Після збереження «потребує перезакриття»: ТОВ «Ромашка» — березень '
        '2026',
      );
      // What to do: the action of the catalogue.
      expect(notice.details, [
        'Підтвердьте запис і перезакрийте названі місяці',
      ]);
      expect(ask.cancelHasFocus, isTrue);
      expect(ask.has(NoticeBannerHarness.kind), isTrue);
      await ask.keys.enter();
      expect(answer.value, isFalse);
      expect(ask, isNotShown);
    });

    testWidgets('Tab to the red button and Enter confirm', (tester) async {
      final (answer, ask) = await _ask(
        tester,
        NormWriteResult.fromJson(
          normWrite({'trial': true}, months: marchClosed),
        ),
      );
      await ask.keys.tab();
      await ask.keys.enter();
      expect(answer.value, isTrue);
      expect(ask, isNotShown);
    });

    testWidgets('without the right the write stays disabled with the reason', (
      tester,
    ) async {
      const reason =
          'Немає права «Версія норми в закритому періоді». Ваші ролі: Норми.';
      final (_, ask) = await _ask(
        tester,
        NormWriteResult.fromJson(
          normWrite(
            {'trial': true},
            months: marchClosed,
            mayTouchClosed: false,
            reason: reason,
          ),
        ),
      );
      expect(ask.okButton.isEnabled, isFalse);
      expect(ask.refusal.tone, StatusTone.error);
      expect(ask.refusal.message, reason);
      expect(ask, showsText(reason));
    });

    testWidgets('nothing closed: the confirmation is the default', (
      tester,
    ) async {
      final (answer, ask) = await _ask(
        tester,
        const NormWriteResult(trial: true),
      );
      expect(ask.cancelHasFocus, isFalse);
      expect(ask.has(NoticeBannerHarness.kind), isFalse);
      await ask.keys.enter();
      expect(answer.value, isTrue);
    });

    testWidgets('a withdrawal is dangerous even without closed months', (
      tester,
    ) async {
      final (answer, ask) = await _ask(
        tester,
        const NormWriteResult(trial: true),
        destructive: true,
      );
      expect(ask.cancelHasFocus, isTrue);
      await ask.keys.enter();
      expect(answer.value, isFalse);
    });
  });
}
