// Tests that the preview of a month offers no «Закрити місяць» that the server
// rejects, and that the texts of a step's diagnostics can be read from the
// preview.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/test_app.dart';
import '../closing_fixtures.dart';
import 'closing_page_harness.dart';

const _decemberRefused =
    'Грудень 2026 ще не настав (сьогодні 13.11.2026): закриття записує '
    'амортизацію, курсові різниці на 31.12.2026 і фінансовий результат — '
    'події, яких ще не було';

/// November (the current month) and December as `closing.month.list` returns
/// them on 13.11.2026: December cannot be closed, but its preview runs.
JsonMap _novemberDecember() => {
  'months': [
    for (var m = 1; m <= 10; m++)
      monthJson(
        '2026-${m.toString().padLeft(2, '0')}',
        'CLOSED',
        lockDate: '2026-10-31',
      ),
    {
      ...monthJson('2026-11', 'OPEN'),
      'availableActions': [
        {'id': 'preview', 'enabled': true},
        {'id': 'close', 'enabled': true},
        {'id': 'reopen', 'enabled': false, 'reason': 'не закрито'},
      ],
      'closeNotice':
          'Листопад 2026 ще не закінчився (сьогодні 13.11.2026). Закриття '
          'запише амортизацію',
    },
    {
      ...monthJson('2026-12', 'OPEN'),
      'availableActions': [
        {'id': 'preview', 'enabled': true},
        {'id': 'close', 'enabled': false, 'reason': _decemberRefused},
        {'id': 'reopen', 'enabled': false, 'reason': 'не закрито'},
      ],
    },
  ],
  'availableActions': [
    {
      'id': 'closeYear',
      'enabled': false,
      'reason': '2026 рік ще не закінчився (сьогодні 13.11.2026)',
    },
  ],
};

final _diiaWarning = <String, Object?>{
  'severity': 'WARNING',
  'code': 'diia_city_requirements',
  'message':
      'Вимог Дія Сіті за грудень 2026 не виконано: спеціалістів 6 менше 9',
};

/// A preview in which a step not yet run on the page has a warning.
JsonMap _previewWithWarning() => {
  'closed': false,
  'preview': true,
  'steps': [
    {
      'code': 'close_income_expense',
      'label': 'Закриття доходів і витрат',
      'status': 'DONE',
      'movements': 1,
      'entries': [
        {
          'lineNo': 1,
          'dr': '79',
          'cr': '92',
          'amount': '1000.00',
          'content': 'Закриття витрат',
        },
      ],
      'diagnostics': [_diiaWarning],
    },
  ],
};

void main() {
  testWidgets('the preview of a month that has not begun '
      'does not offer «Закрити місяць» and says why in the words of the '
      'server', (tester) async {
    final rpc = closingRpc(status: _novemberDecember(), today: '2026-11-13')
      ..onValue('closing.month.preview', runResult());
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-12');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(closing.closeButton.isEnabled, isFalse);
    expect(closing.closeYearButton.isEnabled, isFalse);
    expect(closing.previewButton.isEnabled, isTrue);

    await closing.previewButton.tap();
    final dialog = closing.resultDialog;
    expect(dialog.proceedButton, isNotShown);
    expect(dialog.proceedBlocked, showsTextContaining(_decemberRefused));
    await dialog.closeResult();
    expect(rpc.count('closing.month.close'), 0);

    // Ctrl+Enter of the page does not close it either
    await closing.keys.ctrl(LogicalKeyboardKey.enter);
    expect(closing.closeMonthDialog, isNotShown);
    expect(rpc.count('closing.month.close'), 0);
  });

  testWidgets('the current month closes with the '
      'server\'s warning that it has not ended', (tester) async {
    final rpc = closingRpc(status: _novemberDecember(), today: '2026-11-13')
      ..onValue('closing.month.preview', runResult());
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-11');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.previewButton.tap();
    final dialog = closing.resultDialog;
    expect(dialog.proceedBlocked, isNotShown);
    await dialog.proceed();
    expect(
      closing.closeMonthDialog,
      showsTextContaining('Листопад 2026 ще не закінчився'),
    );
  });

  testWidgets('the preview leads to the texts of a step, '
      'and the page keeps them for a step not run yet', (tester) async {
    final rpc = closingRpc()
      ..onValue('closing.month.preview', _previewWithWarning());
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.selectStep('Закриття доходів і витрат');
    expect(closing.diagnostics, showsText('Крок ще не виконувався'));

    await closing.previewButton.tap();
    final dialog = closing.resultDialog;
    expect(dialog.detailsHint, isShown);
    expect(dialog, showsTextContaining('Вимог Дія Сіті за грудень 2026'));
    await dialog.closeResult();

    await closing.selectStep('Закриття доходів і витрат');
    expect(
      closing.previewedNote,
      showsTextContaining('За попереднім переглядом: виконано, проводок 1'),
    );
    expect(
      closing.diagnostics,
      showsTextContaining('Вимог Дія Сіті за грудень 2026 не виконано'),
    );
  });
}
