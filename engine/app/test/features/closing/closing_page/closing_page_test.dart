import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/print/print_actions.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../closing_fixtures.dart';
import 'closing_page_harness.dart';

void main() {
  testWidgets('shows the months of the year, steps and diagnostics', (
    tester,
  ) async {
    final rpc = closingRpc();
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(rpc.lastParams('closing.month.list'), {'org': orgId, 'year': 2026});
    // The list of the year has the counts of the steps; the steps of the
    // selected month come with closing.month.get.
    expect(rpc.lastParams('closing.month.get'), {
      'org': orgId,
      'period': '2026-03',
    });
    for (var m = 1; m <= 12; m++) {
      expect(closing.month('2026-${m.toString().padLeft(2, '0')}'), isShown);
    }
    expect(closing.month('2026-01'), showsText('Закритий'));
    expect(closing.month('2026-01'), showsText('Заборона до 31.01.2026'));
    expect(closing.month('2026-03'), showsText('1 помилка'));
    expect(
      app.screen,
      showsText('Закрито 2 з 12 місяців · останній закритий: Лютий 2026'),
    );
    // The line starts at the margin of the page, like all of its content.
    expect(closing.yearSummary.rect.left - closing.rect.left, DsPage.gutter);
    // The working period (March) is selected; the step with the error is
    // focused first and its diagnostic explained.
    expect(app.screen, showsText('Березень 2026 — Відкритий'));
    expect(closing.monthTitle.text, 'Березень 2026 — Відкритий');
    expect(
      app.screen,
      showsText('Діагностика: Розподіл загальновиробничих витрат'),
    );
    expect(app.screen, showsTextContaining('Розподіл ЗВВ, березень'));
    expect(
      app.screen,
      // Cause is rendered with its «Причина:» prefix.
      hidesText('Стаття «Оплата праці виробничих» не має ознаки «пряма»'),
    );
    expect(app.screen, showsTextContaining('Причина: Стаття «Оплата праці'));
    expect(app.screen, showsTextContaining('Як виправити: Позначте статтю'));
    // Step table: labels and statuses.
    expect(app.screen, showsText('Контроль ПДВ'));
    expect(app.screen, showsText('Не виконано'));
    expect(
      app.screen,
      showsText(
        '02.04.2026 ${_localHm(DateTime.utc(2026, 4, 2, 9, 15))}',
        times: null,
      ),
    );

    // Selecting another step shows its diagnostics.
    await closing.selectStep('Контроль ПДВ');
    expect(app.screen, showsText('Діагностика: Контроль ПДВ'));
    expect(closing.diagnosticsTitle.value, 'Діагностика: Контроль ПДВ');
    expect(
      app.screen,
      showsText('Сальдо 643 не дорівнює сумі незакритих авансів'),
    );
    await closing.selectStep('Закриття доходів і витрат');
    expect(app.screen, showsText('Крок ще не виконувався'));
    expect(closing.diagnostics, showsText('Крок ще не виконувався'));
    // Nothing was checked yet: no tick of a step without remarks.
    expect(closing.diagnosticsAreClean, isFalse);
  });

  testWidgets('a step that had no data says so with a dash, a check that found '
      'nothing has the green tick', (tester) async {
    const reason = 'У місяці немає залишків в іноземній валюті';
    final rpc = closingRpc(
      status: {
        'months': [
          monthJson(
            '2026-03',
            'CLOSED',
            steps: [
              {
                ...stepJson('fx_revaluation', 'Переоцінка валют', 'SKIPPED'),
                'skipReason': reason,
              },
              {
                ...stepJson('period_checks', 'Контроль каси', 'SKIPPED'),
                'check': true,
                'skipReason': 'Перевірку виконано: зауважень немає',
              },
            ],
          ),
        ],
      },
    );
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.selectStep('Переоцінка валют');
    expect(closing.diagnostics, showsText(reason));
    expect(closing.diagnosticsAreClean, isFalse);
    expect(closing.diagnostics.hasIcon(DsIcons.remove), isTrue);

    await closing.selectStep('Контроль каси');
    expect(closing.diagnostics, showsText('Зауважень немає'));
    expect(closing.diagnosticsAreClean, isTrue);
  });

  // The dialogs of the closing, the steps and the result of a run carry
  // identifiers, so an agent that drives the screen does not confirm
  // blindly or read the screen from snapshots.
  testWidgets('the identifiers of the closing: the months, the steps and '
      'their cells, the dialogs and the result of a run are read by their '
      'addresses', (tester) async {
    final rpc = closingRpc()
      ..onValue('closing.month.preview', runResult())
      ..onValue('closing.month.close', runResult());
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    final screen = app.screen;
    expect(
      screen.semanticsIds,
      containsAll([
        'page:/closing',
        'action:closing-year-prev',
        'status:closing-year',
        'action:closing-year-next',
        'action:month-2026-01',
        'action:month-2026-12',
        'status:closing-year-summary',
        'status:month-title',
        'action:preview',
        'action:closeMonth',
        'action:closing-reports',
        'grid:closing.steps',
        'grid:closing.steps/0',
        'grid:closing.steps/0/step',
        'grid:closing.steps/0/status',
        'grid:closing.steps/0/ranAt',
        'grid:closing.steps/0/diagnostics',
        'status:diagnostics-title',
        'grid:closing.diagnostics',
        'grid:closing.diagnostics/0',
        'action:closing.diagnostics-open-0',
      ]),
    );
    expect(screen.semanticsTextOf('status:closing-year'), '2026');
    expect(
      screen.semanticsTextOf('status:month-title'),
      'Березень 2026 — Відкритий',
    );
    expect(
      screen.semanticsTextOf('action:month-2026-01'),
      allOf(contains('Січень'), contains('Закритий')),
    );
    // A step and its state by the address of the row and the column.
    final steps = closing.steps;
    final vat = [
      for (var r = 0; r < steps.rowCount; r++)
        if (closing.stepCell(r, 'step') == 'Контроль ПДВ') r,
    ].single;
    expect(closing.stepCell(vat, 'status'), 'Виконано');
    expect(closing.stepCell(vat, 'diagnostics'), '1 попередження');
    expect(
      screen.semanticsTextOf('grid:closing.diagnostics/0'),
      contains('Розподіл ЗВВ, березень'),
    );

    // The result of a preview shows its summary, steps and entries.
    await closing.previewButton.tap();
    final result = closing.resultDialog;
    const run = 'closing.run.2026-03';
    expect(
      result.semanticsIds,
      containsAll([
        'dialog:closing-result-dialog',
        'action:dialog-close',
        'status:$run.title',
        'status:$run.summary',
        'grid:$run.steps',
        'grid:$run.steps/0/step',
        'grid:$run.steps/0/status',
        'grid:$run.steps/0/entries',
        'grid:$run.assets.depreciation.entries',
        'grid:$run.assets.depreciation.entries/0/dr',
        'grid:$run.assets.depreciation.entries/0/cr',
        'grid:$run.assets.depreciation.entries/0/amount',
        'action:dismiss',
        'action:result-proceed',
      ]),
    );
    expect(
      screen.semanticsTextOf('status:$run.summary'),
      'Кроків: 3 · виконано 2 · пропущено 1 · проводок 5 · '
      'рухів регістрів 0',
    );
    expect(
      screen.semanticsTextOf('grid:$run.assets.depreciation.entries/0/amount'),
      isNotEmpty,
    );

    // Proceeding opens the confirmation of the closing.
    await result.proceed();
    final ask = closing.closeMonthDialog;
    expect(ask.semanticsIds, [
      'dialog:close-month-dialog',
      'field:lock',
      'action:dismiss',
      'action:close-month-confirm',
    ]);
    await ask.confirm();
    expect(rpc.count('closing.month.close'), 1);
  });

  testWidgets('diagnostic links open the document and the report', (
    tester,
  ) async {
    final rpc = closingRpc()..onValue('report.run', accountCardResult);
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(closing.diagnosticTiles.single.link.label, 'Відкрити документ');
    await closing.diagnosticTiles.single.openLink();
    expect(app.location, '/documents/$invoiceId');

    app.router.pop();
    await tester.pumpAndSettle();
    await closing.selectStep('Контроль ПДВ');
    expect(closing.diagnosticTiles.single.link.label, 'Відкрити звіт');
    await closing.diagnosticTiles.single.openLink();
    expect(
      app.location,
      '/reports/account_card?from=2026-03-01&to=2026-03-31&account=643&run=1',
    );
    expect(rpc.lastParams('report.run'), {
      'code': 'account_card',
      'params': {
        'org': orgId,
        'from': '2026-03-01',
        'to': '2026-03-31',
        'account': '643',
      },
    });
  });

  testWidgets('a month without recorded steps lists the planned steps', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      closingRpc(),
      location: '/closing?period=2026-06',
    );
    final closing = app.harness(ClosingPageHarness.kind);
    expect(app.screen, showsText('Червень 2026 — Відкритий'));
    expect(closing.monthTitle.text, 'Червень 2026 — Відкритий');
    // June shows the monthly steps and the quarter-end profit tax, in order,
    // but no year-end step.
    expect(app.screen, showsText('Переоцінка валютних коштів'));
    expect(app.screen, showsText('Податок на прибуток'));
    expect(app.screen, hidesText('Закриття рахунку 79'));
    expect(app.screen, showsText('Не виконано', times: 5));
  });

  testWidgets('preview shows the dry run and can proceed to closing', (
    tester,
  ) async {
    final rpc = closingRpc()
      ..onValue('closing.month.preview', runResult())
      ..onValue('closing.month.close', runResult());
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.previewButton.tap();
    expect(rpc.lastParams('closing.month.preview'), {
      'org': orgId,
      'period': '2026-03',
    });
    final dialog = closing.resultDialog;
    expect(dialog, showsText('Попередній перегляд закриття: Березень 2026'));
    expect(
      dialog,
      showsText(
        'Кроків: 3 · виконано 2 · пропущено 1 · проводок 5 · '
        'рухів регістрів 0',
      ),
    );
    // Labels of run results come from meta.closingSteps: the row of the
    // step and the title of its entries.
    expect(dialog, showsText('Нарахування амортизації', times: 2));
    expect(dialog.entries('assets.depreciation').rowCount, 2);
    expect(rpc.count('closing.month.close'), 0);

    await dialog.proceed();
    expect(closing.closeMonthDialog, isShown);
    await closing.closeMonthDialog.confirm();
    expect(rpc.paramsOf('closing.month.close'), [
      {'org': orgId, 'period': '2026-03', 'lock': true},
    ]);
    expect(app.screen, showsText('Місяць закрито: Березень 2026', times: null));
  });

  testWidgets('Ctrl+Enter opens «Закриття місяця» and the second Ctrl+Enter '
      'closes the month, also from the check box of the lock', (tester) async {
    final rpc = closingRpc(today: '2027-01-15')
      ..onValue('closing.month.close', runResult());
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-05');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.keys.ctrl(LogicalKeyboardKey.enter);
    final confirm = closing.closeMonthDialog;
    expect(confirm, isShown);
    // The keyboard on the check box «Встановити дату заборони…»
    await confirm.toggleLock();
    await confirm.toggleLock();
    expect(rpc.count('closing.month.close'), 0);
    await closing.keys.ctrl(LogicalKeyboardKey.enter);
    expect(rpc.count('closing.month.close'), greaterThan(0));
    expect(rpc.paramsOf('closing.month.close').first['lock'], true);
  });

  testWidgets('closing a later month closes earlier ones in order', (
    tester,
  ) async {
    final rpc = closingRpc(today: '2027-01-15')
      ..onValue('closing.month.close', runResult());
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-05');
    final closing = app.harness(ClosingPageHarness.kind);
    final statusCalls = rpc.count('closing.month.list');
    await closing.closeButton.tap();
    final confirm = closing.closeMonthDialog;
    // The dialog shows the server's plan word for word.
    expect(
      app.screen,
      showsTextContaining(
        'Місяці закриваються послідовно, по одному: Березень 2026, '
        'Квітень 2026, Травень 2026',
      ),
    );
    expect(app.screen, showsText('Закрити 3 місяці'));
    expect(confirm.confirmButton.label, 'Закрити 3 місяці');
    // Without the period lock.
    await confirm.toggleLock();
    await confirm.confirm();
    expect(rpc.paramsOf('closing.month.close'), [
      {'org': orgId, 'period': '2026-03', 'lock': false},
      {'org': orgId, 'period': '2026-04', 'lock': false},
      {'org': orgId, 'period': '2026-05', 'lock': false},
    ]);
    expect(rpc.count('closing.month.list'), greaterThan(statusCalls));
    final dialog = closing.resultDialog;
    expect(dialog, showsText('Закрито 3 місяці'));
    for (final m in ['Березень 2026', 'Квітень 2026', 'Травень 2026']) {
      expect(dialog, showsText(m));
    }
  });

  testWidgets('the sequence stops at a month with errors', (tester) async {
    final rpc = closingRpc(today: '2027-01-15')
      ..on(
        'closing.month.close',
        (p) => runResult(error: p['period'] == '2026-03'),
      );
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-05');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.closeButton.tap();
    await closing.closeMonthDialog.confirm();
    expect(rpc.paramsOf('closing.month.close'), [
      {'org': orgId, 'period': '2026-03', 'lock': true},
    ]);
    final dialog = closing.resultDialog;
    expect(dialog, showsText('Закриття не завершено'));
    expect(
      dialog,
      showsTextContaining('Закриття зупинено на місяці «Березень 2026»'),
    );
    // The result explains the failed step's diagnostic.
    expect(dialog, showsTextContaining('Розподіл ЗВВ, березень'));
    await dialog.closeResult();
    expect(closing.resultDialog, isNotShown);
  });

  testWidgets('a target month that stays open is not reported as closed', (
    tester,
  ) async {
    final rpc = closingRpc()
      ..on('closing.month.close', (_) => runResult(error: true));
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-03');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.closeButton.tap();
    await closing.closeMonthDialog.confirm();
    final dialog = closing.resultDialog;
    expect(dialog, showsText('Закриття не завершено'));
    expect(app.screen, hidesText('Місяць закрито: Березень 2026'));
    // The server's explanation is shown with the steps.
    expect(dialog.runError, isShown);
    expect(
      dialog,
      showsTextContaining(
        'Березень 2026 не закрито: крок «Розподіл ЗВВ» завершився з помилкою',
      ),
    );
    // The server's headline already carries the advice, so the client does not
    // repeat it.
    expect(
      dialog,
      hidesTextContaining('Усуньте помилки і повторіть закриття.'),
    );
  });

  testWidgets('a server error is reported in the result', (tester) async {
    final rpc = closingRpc()
      ..onError(
        'closing.month.close',
        const RpcException(
          code: RpcErrorCode.businessRule,
          message: 'Спершу закрийте грудень 2025 року',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.closeButton.tap();
    await closing.closeMonthDialog.confirm();
    expect(app.screen, showsText('Закриття не завершено'));
    expect(app.screen, showsText('Спершу закрийте грудень 2025 року'));
    expect(closing.resultDialog.title, 'Закриття не завершено');
  });

  testWidgets('a month that closes while the page goes: nothing is thrown, '
      'and the status of the year is read anew on the way back', (
    tester,
  ) async {
    // The closing responds after the user has left the page (Ctrl+K, the menu,
    // an address), as it can over the network.
    final hold = Completer<void>();
    final rpc = closingRpc()
      ..on('closing.month.close', (_) async {
        await hold.future;
        return runResult();
      });
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.closeButton.tap();
    // The page shows the closing under way until the answer: frames only.
    HarnessSettle.framesOnly();
    await closing.closeMonthDialog.confirm();
    expect(rpc.count('closing.month.close'), 1);
    app.router.go('/settings');
    await app.screen.settle();
    final statusCalls = rpc.count('closing.month.list');
    hold.complete();
    HarnessSettle.reset();
    await app.screen.settle();
    expect(app.location, startsWith('/settings'));
    // The year status is session state. The page that was left still dropped
    // the status it had, so the reopened page asks the server again.
    app.router.go('/closing');
    await app.screen.settle();
    expect(rpc.count('closing.month.list'), greaterThan(statusCalls));
  });

  testWidgets('cancelled confirmation does not call the server', (
    tester,
  ) async {
    final rpc = closingRpc()..onValue('closing.month.close', runResult());
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.closeButton.tap();
    expect(closing.closeMonthDialog.dismissButton.label, 'Скасувати');
    await closing.closeMonthDialog.dismiss();
    expect(rpc.count('closing.month.close'), 0);
  });

  testWidgets('a closed month cannot be closed again, only reopened', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      closingRpc(),
      location: '/closing?period=2026-01',
    );
    final closing = app.harness(ClosingPageHarness.kind);
    expect(app.screen, showsText('Січень 2026 — Закритий'));
    expect(app.screen, showsText('Дата заборони редагування: 31.01.2026'));
    expect(closing.closeButton.look, ButtonLook.filled);
    expect(closing.closeButton.isEnabled, isFalse);
    expect(closing.reopenButton.look, ButtonLook.outlined);
    expect(closing.reopenButton.isEnabled, isTrue);
  });

  testWidgets('reopening lists the later months and reports the result', (
    tester,
  ) async {
    final rpc = closingRpc(status: statusMayStale())
      ..onValue('closing.month.reopen', {
        'reopened': ['2026-05', '2026-04', '2026-03'],
      });
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-03');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.reopenButton.tap();
    final dialog = closing.reopenDialog;
    expect(dialog, isShown);
    expect(
      app.screen,
      showsTextContaining('пізніші закриті місяці: Квітень, Травень 2026'),
    );
    expect(app.screen, showsText('Відкрити 3 місяці'));
    await closing.reopenConfirmButton.tap();
    expect(rpc.lastParams('closing.month.reopen'), {
      'org': orgId,
      'period': '2026-03',
    });
    expect(app.screen, showsText('Відкрито: Березень, Квітень, Травень 2026'));
  });

  testWidgets('a month of a year with filed statements asks for the reason', (
    tester,
  ) async {
    const why =
        'Фінансову звітність за 2025 рік подано: рік умовно закрито. '
        'Помилку минулого року виправте в поточному періоді';
    // The server's plan says reopening requires a reason, so the user is asked
    // for it before the reopening runs.
    final rpc = closingRpc(status: statusMayStale(), reasonNeeded: why)
      ..on('closing.month.reopen', (p) {
        if (p['reason'] == null) {
          throw const RpcException(
            code: RpcErrorCode.validation,
            message: 'Помилка перевірки даних',
            data: {
              'messages': [
                {'field': 'reason', 'message': why},
              ],
            },
          );
        }
        return {
          'reopened': ['2026-03', '2026-04', '2026-05'],
        };
      });
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-03');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.reopenButton.tap();
    await closing.reopenConfirmButton.tap();
    final dialog = app.screen.first(FormDialogHarness.kind);
    expect(dialog.id, 'reopen-reason');
    expect(app.screen, showsTextContaining('рік умовно закрито'));
    await dialog.field('reason').enterText('Подаємо уточнену звітність');
    await dialog.saveButton.tap();
    expect(rpc.lastParams('closing.month.reopen'), {
      'org': orgId,
      'period': '2026-03',
      'reason': 'Подаємо уточнену звітність',
    });
    expect(app.screen.has(FormDialogHarness.kind), isFalse);
    expect(app.screen, showsText('Відкрито: Березень, Квітень, Травень 2026'));
  });

  testWidgets('a reopened month shows open at once; Ctrl+Shift+F5 rereads '
      'the year', (tester) async {
    final status = <String, Object?>{
      'months': [monthJson('2026-01', 'CLOSED', lockDate: '2026-01-31')],
    };
    final rpc = closingRpc(status: status)
      ..on('closing.month.reopen', (_) {
        status['months'] = [monthJson('2026-01', 'OPEN')];
        return {
          'reopened': ['2026-01'],
          'lockDate': null,
        };
      });
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-01');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(app.screen, showsText('Січень 2026 — Закритий'));
    await closing.reopenButton.tap();
    await closing.reopenConfirmButton.tap();
    expect(app.screen, showsText('Січень 2026 — Відкритий'));
    expect(closing.reopenButton.isEnabled, isFalse);
    expect(closing.closeButton.isEnabled, isTrue);

    // Another session closes it: the refresh key shows that.
    status['months'] = [monthJson('2026-01', 'CLOSED', lockDate: '2026-01-31')];
    await app.screen.keys.ctrlShift(LogicalKeyboardKey.f5);
    expect(app.screen, showsText('Січень 2026 — Закритий'));
  });

  testWidgets('«Відкрити місяць» waits for the year read again: it cannot be '
      'pressed on the old «Закритий»', (tester) async {
    final status = <String, Object?>{
      'months': [monthJson('2026-01', 'CLOSED', lockDate: '2026-01-31')],
    };
    final rpc = closingRpc(status: status);
    final list = rpc.handlerOf('closing.month.list')!;
    Completer<void>? slow;
    rpc
      ..on('closing.month.list', (p) async {
        await slow?.future;
        return list(p);
      })
      ..on('closing.month.reopen', (_) {
        status['months'] = [monthJson('2026-01', 'OPEN')];
        slow = Completer<void>();
        return {
          'reopened': ['2026-01'],
        };
      });
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-01');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.reopenButton.tap();
    await closing.reopenConfirmButton.tapWithoutSettle();
    for (var i = 0; i < 5; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    // The year is still coming: the page shows the old state, and the action is
    // not over.
    expect(app.screen, showsText('Січень 2026 — Закритий'));
    expect(closing.reopenButton.isEnabled, isFalse);
    slow!.complete();
    await tester.pumpAndSettle();
    expect(app.screen, showsText('Січень 2026 — Відкритий'));
    expect(closing.reopenButton.isEnabled, isFalse);
    expect(closing.closeButton.isEnabled, isTrue);
    expect(rpc.count('closing.month.reopen'), 1);
  });

  testWidgets('a stale month offers re-closing', (tester) async {
    final rpc = closingRpc(status: statusMayStale(), today: '2027-01-15')
      ..onValue('closing.month.close', runResult());
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-05');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(app.screen, showsText('Травень 2026 — Потребує перезакриття'));
    // The action label includes its shortcut (ActionButtons).
    expect(app.screen, showsText('Перезакрити місяць (Ctrl+Enter)'));
    expect(closing.closeButton.label, 'Перезакрити місяць (Ctrl+Enter)');
    await closing.closeButton.tap();
    expect(app.screen, showsText('Перезакриття місяця: Травень 2026'));
    expect(closing.closeMonthDialog.title, 'Перезакриття місяця: Травень 2026');
    await closing.closeMonthDialog.confirm();
    expect(rpc.paramsOf('closing.month.close'), [
      {'org': orgId, 'period': '2026-05', 'lock': true},
    ]);
  });

  testWidgets('closing the year warns about open months and shows checks', (
    tester,
  ) async {
    // The year answers its months and checks; the steps of December are read
    // after it (`closing.month.get`).
    final rpc = closingRpc(today: '2027-01-15')
      ..onValue('closing.year.close', {
        'org': orgId,
        'year': 2026,
        'closed': true,
        'months': <Object?>[],
        'checks': [
          {
            'severity': 'INFO',
            'code': 'statements.balance_ok',
            'message': 'Актив балансу дорівнює пасиву',
          },
        ],
      })
      ..onValue('closing.month.get', {
        'period': '2026-12',
        'status': 'CLOSED',
        'steps': [
          {
            'code': 'closing.profit_tax',
            'status': 'DONE',
            'movements': 1,
            'entries': [
              {'dr': '981', 'cr': '641', 'amount': '1800.00', 'content': ''},
            ],
          },
          {
            'code': 'close_79',
            'status': 'DONE',
            'movements': 1,
            'entries': [
              {'dr': '79', 'cr': '441', 'amount': '8200.00', 'content': ''},
            ],
          },
        ],
      });
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.closeYearButton.tap();
    expect(closing.closeYearDialog, isShown);
    expect(
      app.screen,
      showsTextContaining(
        'Не закрито: Березень, Квітень, Травень, Червень, Липень, '
        'Серпень, Вересень, Жовтень, Листопад, Грудень 2026. Спершу буде '
        'закрито ці місяці — по черзі, потім — рік',
      ),
    );
    // The button names what the server does.
    expect(closing.closeYearConfirmButton.text, 'Закрити 10 місяців і рік');
    await closing.closeYearConfirmButton.tap();
    expect(rpc.lastParams('closing.year.close'), {'org': orgId, 'year': 2026});
    final dialog = closing.resultDialog;
    expect(dialog, showsText('Рік закрито: 2026'));
    expect(dialog, showsText('Контрольні перевірки'));
    expect(dialog, showsText('Актив балансу дорівнює пасиву'));
    // 1 + 1 movements.
    expect(
      dialog,
      showsText(
        'Кроків: 2 · виконано 2 · пропущено 0 · проводок 2 · '
        'рухів регістрів 0',
      ),
    );
  });

  testWidgets('closing the year shows how far the server is (job.list)', (
    tester,
  ) async {
    // The closing of a year is a long operation of the server, a month a step:
    // the page reads its progress while the call waits.
    final year = Completer<Object?>();
    final rpc = closingRpc(today: '2027-01-15')
      ..on('closing.year.close', (_) => year.future)
      ..onValue('job.list', [
        {
          'id': '0193c4a1-0000-7000-8000-000000000001',
          'method': 'closing.year.close',
          'state': 'RUNNING',
          'done': 6,
          'total': 13,
        },
      ])
      ..onValue('closing.month.get', {
        'period': '2026-12',
        'status': 'CLOSED',
        'steps': <Object?>[],
      });
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    await closing.closeYearButton.tap();
    await closing.closeYearConfirmButton.tapWithoutSettle();
    // The one-second poll reads the progress. The confirmation dialog is gone a
    // few frames after it exits; while it is open, the progress line of the
    // page is hidden (`ActionHost.waitsForDialog`).
    await app.screen.pump(const Duration(seconds: 1));
    for (var i = 0; i < 5; i++) {
      await app.screen.pump(const Duration(milliseconds: 100));
    }
    expect(closing.busy, showsText('Закриття року… крок 7 з 13'));
    year.complete({
      'org': orgId,
      'year': 2026,
      'closed': true,
      'months': <Object?>[],
      'checks': <Object?>[],
    });
    await app.screen.settle();
    expect(closing.resultDialog, showsText('Рік закрито: 2026'));
    expect(closing.busy, isNotShown);
  });

  testWidgets('keyboard: arrows pick months, PgDn changes the year, '
      'Ctrl+Enter closes', (tester) async {
    final rpc = closingRpc()..onValue('closing.month.close', runResult());
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    final keys = closing.keys;
    await keys.arrowRight();
    expect(app.screen, showsText('Квітень 2026 — Відкритий'));
    await keys.send(LogicalKeyboardKey.arrowLeft);
    await keys.send(LogicalKeyboardKey.arrowLeft);
    await closing.settle();
    expect(app.screen, showsText('Лютий 2026 — Закритий'));

    await keys.pageDown();
    expect(rpc.lastParams('closing.month.list'), {'org': orgId, 'year': 2027});
    expect(app.screen, showsText('Лютий 2027 — Відкритий'));
    expect(closing.year, isShown);
    expect(closing.year.value, '2027');
    await keys.pageUp();

    await closing.selectMonth('2026-03');
    await keys.submit();
    expect(closing.closeMonthDialog, isShown);
  });

  testWidgets('the month follows the working period of the top bar', (
    tester,
  ) async {
    final app = await pumpApp(tester, closingRpc(), location: '/closing');
    await app.shell.buttonWithTooltip('Наступний місяць').tap();
    expect(app.screen, showsText('Квітень 2026 — Відкритий'));
    expect(
      app.harness(ClosingPageHarness.kind).monthTitle.text,
      'Квітень 2026 — Відкритий',
    );
  });

  testWidgets('reports of the month open with its interval', (tester) async {
    final rpc = closingRpc()..onValue('report.run', trialBalanceResult);
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-02');
    final menu = await app.harness(ClosingPageHarness.kind).openReports();
    // Only reports known to the server are offered.
    expect(app.screen, hidesText('Журнал закриття'));
    expect(menu.labels, isNot(contains('Журнал закриття')));
    await menu.entry('Оборотно-сальдова відомість').tap();
    expect(
      app.location,
      '/reports/trial_balance?from=2026-02-01&to=2026-02-28&run=1',
    );
  });

  testWidgets('«Звіти ▾» opened by a click is walked by the keyboard: ↓ to '
      'the first report, Enter opens it (KB2)', (tester) async {
    final rpc = closingRpc()..onValue('report.run', trialBalanceResult);
    final app = await pumpApp(tester, rpc, location: '/closing?period=2026-02');
    final menu = await app.harness(ClosingPageHarness.kind).openReports();
    expect(app.screen.arrowMenu.hasFocusInside, isTrue);
    final first = menu.labels.first;
    await menu.keys.arrowDown();
    await menu.keys.enter();
    expect(menu.isOpen, isFalse, reason: 'Enter ran «$first»');
    expect(app.location, startsWith('/reports/'));
  });

  testWidgets('a month picked on the grid loads its own steps', (tester) async {
    final rpc = closingRpc();
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    final calls = rpc.count('closing.month.get');
    await closing.selectMonth('2026-01');
    expect(rpc.count('closing.month.get'), greaterThan(calls));
    expect(rpc.lastParams('closing.month.get'), {
      'org': orgId,
      'period': '2026-01',
    });
    expect(closing.monthTitle.text, 'Січень 2026 — Закритий');
    expect(app.screen, showsText('Нарахування амортизації'));
  });

  testWidgets('a status error offers retry', (tester) async {
    final rpc = closingRpc()
      ..onError(
        'closing.month.list',
        const RpcException(
          code: RpcErrorCode.network,
          message: 'Сервер недоступний',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/closing');
    final closing = app.harness(ClosingPageHarness.kind);
    expect(app.screen, showsText('Сервер недоступний'));
    rpc.on('closing.month.list', (_) => compactStatus(statusMarchOpen()));
    expect(closing.error.retryButton.label, 'Повторити');
    await closing.error.retry();
    expect(app.screen, showsText('Березень 2026 — Відкритий'));
  });

  testWidgets('Ctrl+P prints «Довідка-розрахунок закриття місяця» of the '
      'month on the page; an open month says why', (tester) async {
    final rpc = closingRpc();
    final opener = _RecordingOpener();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/closing',
      overrides: [pdfOpenerProvider.overrideWithValue(opener)],
    );
    final closing = app.harness(ClosingPageHarness.kind);
    // March is open: no document of the closing yet
    await closing.keys.ctrl(LogicalKeyboardKey.keyP);
    expect(opener.targets, isEmpty);
    expect(app.screen, showsText('Довідка-розрахунок — після закриття місяця'));

    await closing.selectMonth('2026-01');
    await closing.keys.ctrl(LogicalKeyboardKey.keyP);
    expect(opener.targets, hasLength(1));
    final target = opener.targets.single as DocumentPrint;
    expect(target.docId, closingDocIdOf('2026-01'));
    expect(target.form, isNull, reason: 'the default form — the calculation');
  });
}

String _localHm(DateTime utc) {
  final l = utc.toLocal();
  String two(int v) => v.toString().padLeft(2, '0');
  return '${two(l.hour)}:${two(l.minute)}';
}

class _RecordingOpener implements PdfOpener {
  final targets = <PrintTarget>[];

  @override
  Future<String> open(PrintTarget target) async {
    targets.add(target);
    return 'Відкрито';
  }
}
