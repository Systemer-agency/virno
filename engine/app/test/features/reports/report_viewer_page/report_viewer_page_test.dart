import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../core/ui/table_selection/table_selection_harness.dart';
import '../report_list_page/report_list_page_harness.dart';

FakeRpc _rpc() => standardRpc()
  ..on(
    'report.run',
    (p) => switch (p['code']) {
      'trial_balance' => trialBalanceResult,
      'account_card' => accountCardResult,
      _ => throw const RpcException(
        code: RpcErrorCode.notFound,
        message: 'Звіт не знайдено',
      ),
    },
  )
  ..onValue('doc.get', invoiceJson(status: 'POSTED'));

void main() {
  testWidgets('report list groups by module and opens a report', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: '/reports');
    final list = app.harness(ReportListPageHarness.kind);
    expect(app.screen, showsText('Бухгалтерський облік', times: 2));
    // The module column and the «Склад» section of the navigation.
    expect(app.screen, showsText('Склад', times: 2));
    await list.search('залишки');
    expect(app.screen, hidesText('Оборотно-сальдова відомість'));
    await list.row('Залишки товарів').select();
    await list.keys.enter();
    expect(app.location, '/reports/inventory.stock_balance');
  });

  testWidgets('parameters default to the session; Сформувати runs report.run', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/reports/trial_balance');
    final report = app.harness(ReportViewerHarness.kind);
    expect(rpc.count('report.run'), 0);
    expect(
      app.screen,
      showsText('ТОВ «Приклад Трейд»', times: 2),
    ); // top bar + parameter
    expect(app.screen, showsText('01.03.2026'));
    expect(app.screen, showsText('31.03.2026'));

    await report.run();
    expect(rpc.lastParams('report.run'), {
      'code': 'trial_balance',
      'params': {
        'org': orgId,
        'from': '2026-03-01',
        'to': '2026-03-31',
        'showSubaccounts': true,
      },
    });
    expect(app.screen, showsText('01.03.2026–31.03.2026'));
    expect(app.screen, showsText('281'));
    // Totals row: 1000 + 0 = 1000; 500 + 1440 = 1940; 1200 + 1440 = 2640.
    final totals = report.table.totals;
    expect(totals, showsText('Разом'));
    expect(totals, showsText('1 940,00'));
    expect(totals, showsText('2 640,00'));
  });

  testWidgets('the field «Організація» follows the organization of the '
      'session that changes after the report was opened', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/reports/trial_balance');
    final report = app.harness(ReportViewerHarness.kind);
    await report.run();
    expect(rpc.lastParams('report.run')['params'], containsPair('org', orgId));

    await app.shell.organization.tap();
    await MenuHarness(tester).entry('ФОП Петренко').tap();
    expect(app.location, '/reports/trial_balance');
    expect(report.field('org').text, 'ФОП Петренко');
    expect(report.hasResult, isFalse);
    // The result of the previous organization is gone, so the report is formed
    // again.
    await report.run();
    expect(rpc.lastParams('report.run')['params'], containsPair('org', org2Id));
  });

  testWidgets('URL parameters and run=1 form the report immediately', (
    tester,
  ) async {
    final rpc = _rpc();
    await pumpApp(
      tester,
      rpc,
      location: '/reports/trial_balance?account=28&showSubaccounts=false&run=1',
    );
    final params = asJsonMap(rpc.lastParams('report.run')['params']);
    expect(params['account'], '28');
    expect(params['showSubaccounts'], false);
    expect(params.containsKey('run'), isFalse);
  });

  testWidgets('expand/collapse hierarchical rows by click and keyboard', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/trial_balance?run=1',
    );
    final report = app.harness(ReportViewerHarness.kind);
    expect(app.screen, showsText('281'));
    await report.table.toggle('0');
    expect(app.screen, hidesText('281'));
    await report.expandAll();
    expect(app.screen, showsText('281'));
    await report.collapseAll();
    expect(app.screen, hidesText('281'));
    // Keyboard: the first row is selected; "+" expands it again.
    await report.table.cellAt('0', 'openDr').tap();
    await report.keys.press(LogicalKeyboardKey.numpadAdd);
    expect(app.screen, showsText('281'));
  });

  // A flat report has nothing to fold.
  testWidgets('«Розгорнути все / Згорнути все» only for a hierarchy', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/trial_balance',
    );
    final report = app.harness(ReportViewerHarness.kind);
    // Nothing is formed yet, so there is nothing to fold.
    expect(report.expandAllButton, isNotShown);
    await report.run();
    expect(report.expandAllButton, isShown);
    expect(report.collapseAllButton, isShown);

    // The account card: a flat list of entries.
    final card = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/account_card?account=281&run=1',
    );
    final flat = card.harness(ReportViewerHarness.kind);
    expect(flat.hasResult, isTrue);
    expect(flat.expandAllButton, isNotShown);
    expect(flat.collapseAllButton, isNotShown);
  });

  // `*` expands every group, like «Розгорнути все»; the cursor stays on its row
  // while the rows above it open.
  testWidgets('«*» expands everything; the cursor keeps its row', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/reports/trial_balance?run=1',
    );
    final report = app.harness(ReportViewerHarness.kind);
    await report.collapseAll();
    expect(app.screen, hidesText('281'));
    // The cursor on 361, below the folded group 28.
    await report.table.cellAt('1', 'openDr').tap();
    // Shift+8: the key of the digit with the character «*»
    await report.keys.pressCharacter(LogicalKeyboardKey.digit8, '*');
    expect(app.screen, showsText('281'));
    expect(report.table.rowPaths, ['0', '0/0', '1']);
    // Enter drills the row under the cursor: still 361
    await report.keys.send(LogicalKeyboardKey.arrowRight);
    await report.keys.enter();
    expect(asJsonMap(rpc.lastParams('report.run')['params'])['account'], '361');
  });

  testWidgets('«*» of the number pad too', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/trial_balance?run=1',
    );
    final report = app.harness(ReportViewerHarness.kind);
    await report.collapseAll();
    await report.table.cellAt('0', 'openDr').tap();
    await report.keys.pressCharacter(LogicalKeyboardKey.numpadMultiply, '*');
    expect(app.screen, showsText('281'));
  });

  // On a phone the same rule applies to the entries of «⋮».
  testWidgets('a phone: «Розгорнути все / Згорнути все» in «⋮» only for '
      'a hierarchy', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/trial_balance',
      window: WindowSize.phone,
    );
    final report = app.harness(ReportViewerHarness.kind);
    var menu = await report.openMore();
    expect(menu.labels, isNot(contains('Розгорнути все')));
    expect(menu.labels, isNot(contains('Згорнути все')));
    await report.moreButton.tap(); // closes the menu
    await report.run();
    menu = await report.openMore();
    expect(menu.labels, containsAll(['Розгорнути все', 'Згорнути все']));

    final card = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/account_card?account=281&run=1',
      window: WindowSize.phone,
    );
    final flat = card.harness(ReportViewerHarness.kind);
    expect(flat.hasResult, isTrue);
    menu = await flat.openMore();
    expect(menu.labels, isNot(contains('Розгорнути все')));
    expect(menu.labels, isNot(contains('Згорнути все')));
    expect(menu.labels, contains('CSV'));
  });

  testWidgets('drill-down: report → report → document, with breadcrumbs back', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/reports/trial_balance?run=1',
    );
    final report = app.harness(ReportViewerHarness.kind);

    // A non-drillable cell does nothing.
    await report.table.cellAt('0/0', 'closeDr').tap();
    expect(rpc.count('report.run'), 1);

    await report.table.cellAt('0/0', 'turnDr').tap();
    expect(rpc.lastParams('report.run'), {
      'code': 'account_card',
      'params': {
        'org': orgId,
        'from': '2026-03-01',
        'to': '2026-03-31',
        'account': '281',
      },
    });
    expect(report.breadcrumbs, isShown);
    expect(app.screen, showsText('Оборотно-сальдова відомість', times: null));
    expect(app.screen, showsText('Картка рахунку 281'));
    expect(app.screen, showsText('Реалізація РН-000012'));

    // Keyboard drill: select the document cell and press Enter.
    await report.table.cellAt('0', 'cr').tap();
    await report.keys.send(LogicalKeyboardKey.arrowLeft);
    await report.keys.send(LogicalKeyboardKey.arrowLeft);
    await report.keys.enter();
    expect(app.location, '/documents/$invoiceId');
    // The form title shows the document type and its number separately.
    expect(app.screen, showsText('Реалізація товарів і послуг', times: null));
    expect(app.screen, showsTextContaining('РН-000012', times: null));

    // Back from the document returns to the drilled report (stack preserved).
    await app.screen.buttonWithTooltip('Назад (Esc)').tap();
    expect(app.location, '/reports/trial_balance?run=1');
    expect(app.screen, showsText('Реалізація РН-000012'));

    await report.backTo(0);
    expect(report.breadcrumbs, isNotShown);
    expect(app.screen, showsText('281'));
    expect(rpc.count('report.run'), 2); // the root result was kept, not re-run
  });

  // The page of the report is gone after using the menu; «назад» must not give
  // an empty form with the defaults.
  testWidgets('back in a report formed before: its parameters and its levels '
      'are as they were left, a quick one is formed again', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/reports/trial_balance');
    var report = app.harness(ReportViewerHarness.kind);
    await report.field('to').commitText('15.03.2026');
    await report.run();
    await report.table.cellAt('0/0', 'turnDr').tap();
    expect(rpc.lastParams('report.run')['code'], 'account_card');
    final card = rpc.lastParams('report.run');

    app.router.go('/reports');
    await app.screen.settle();
    final before = rpc.count('report.run');
    app.router.go('/reports/trial_balance');
    await app.screen.settle();
    report = app.harness(ReportViewerHarness.kind);
    expect(rpc.count('report.run'), before + 1);
    expect(rpc.lastParams('report.run'), card);
    expect(report.breadcrumbs, isShown);

    // The level above has no rows yet: it is formed with its parameters.
    await report.backTo(0);
    expect(rpc.lastParams('report.run')['code'], 'trial_balance');
    expect(
      asJsonMap(rpc.lastParams('report.run')['params'])['to'],
      '2026-03-15',
    );
    expect(report.table.rowPaths, isNotEmpty);
  });

  testWidgets('Esc steps back through the drill stack', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/trial_balance?run=1',
    );
    final report = app.harness(ReportViewerHarness.kind);
    await report.table.cellAt('1', 'turnDr').tap();
    expect(report.breadcrumbs, isShown);
    await report.keys.escape();
    expect(report.breadcrumbs, isNotShown);
    await report.keys.escape();
    expect(app.router.state.uri.path, '/reports');
    expect(app.screen, showsText('Залишки товарів'));
  });

  testWidgets('report errors are shown with retry', (tester) async {
    final rpc = _rpc()
      ..onError(
        'report.run',
        const RpcException(
          code: RpcErrorCode.invalidParams,
          message: 'Не вказано рахунок',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'account', 'message': 'Рахунок обов\'язковий'},
            ],
          },
        ),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/reports/account_card?run=1',
    );
    final report = app.harness(ReportViewerHarness.kind);
    expect(app.screen, showsText('Не вказано рахунок'));
    expect(app.screen, showsText('• Рахунок обов\'язковий'));
    rpc.on('report.run', (_) => accountCardResult);
    await report.first(ErrorPanelHarness.kind).retry();
    expect(app.screen, showsText('Реалізація РН-000012'));
  });

  testWidgets('account parameter is chosen from the chart of accounts', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/reports/account_card');
    final report = app.harness(ReportViewerHarness.kind);
    // F4: the chart of accounts (a click opens the list under the field).
    await report.field('account').openPicker();
    expect(app.screen, showsText('Вибір рахунку'));
    final picker = app.screen.picker;
    await picker.table
        .rowWithText('Розрахунки з вітчизняними покупцями')
        .select();
    await picker.chooseSelected();
    // After a choice in the last parameter Ctrl+Enter forms the report.
    await report.generate();
    final params = asJsonMap(rpc.lastParams('report.run')['params']);
    expect(params['account'], '361');
    expect(params.keys.any((k) => k.endsWith(r'$')), isFalse);
  });

  // A choice in the last parameter leaves the focus on the page (on
  // «Сформувати» before the report is formed, on the table after), so
  // Ctrl+Enter reaches the page. Otherwise the focus would fall past the end of
  // the page and be lost when the picker closes.
  testWidgets('after a choice in the last parameter the focus stays on the '
      'page and Ctrl+Enter forms the report', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/reports/account_card');
    final report = app.harness(ReportViewerHarness.kind);
    await report.field('account').openPicker();
    await app.screen.picker.table
        .rowWithText('Розрахунки з вітчизняними покупцями')
        .select();
    await app.screen.picker.chooseSelected();
    expect(report.runButton.hasFocus, isTrue);
    await report.generate();
    expect(rpc.count('report.run'), 1);

    // Once the report is formed, the next choice leaves the focus on the table.
    await report.field('account').openPicker();
    await app.screen.picker.table.rowWithText('Товари на складі').select();
    await app.screen.picker.chooseSelected();
    expect(report.table.hasFocus, isTrue);
    await report.generate();
    expect(rpc.count('report.run'), 2);
    expect(asJsonMap(rpc.lastParams('report.run')['params'])['account'], '281');
  });

  testWidgets(
    'keyboard only: Ctrl+Enter forms the report, arrows + Enter drill down, '
    'Esc returns with the focus on the table',
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/trial_balance',
      );
      final keys = app.screen.keys;
      expect(rpc.count('report.run'), 0);

      await keys.submit();
      expect(rpc.count('report.run'), 1);

      // Row 1 is account 281; column 2 is «Оборот Дт» (drillable).
      await keys.send(LogicalKeyboardKey.arrowDown);
      await keys.send(LogicalKeyboardKey.arrowRight);
      await keys.send(LogicalKeyboardKey.arrowRight);
      await keys.enter();
      expect(rpc.count('report.run'), 2);
      expect(rpc.lastParams('report.run')['code'], 'account_card');
      expect(
        asJsonMap(rpc.lastParams('report.run')['params'])['account'],
        '281',
      );

      // Back to the trial balance: the table has the focus again, so the
      // cursor (reset to the first cell) moves and drills without a click.
      await keys.escape();
      expect(app.harness(ReportViewerHarness.kind).breadcrumbs, isNotShown);
      await keys.send(LogicalKeyboardKey.arrowRight);
      await keys.send(LogicalKeyboardKey.arrowRight);
      await keys.enter();
      expect(rpc.count('report.run'), 3);
      expect(
        asJsonMap(rpc.lastParams('report.run')['params'])['account'],
        '28',
      );
    },
  );

  // A mouse press on the header asks for the keyboard, but a parameter that has
  // it gives it up on the same press (`onTapOutside`). Unless the table takes
  // it, the keyboard is left to nobody, and Ctrl+A and Ctrl+C do nothing until
  // a click on a cell.
  testWidgets('a click on a header from a parameter: Ctrl+A, Ctrl+C copy '
      'the sorted report at once', (tester) async {
    final clipboard = CopiedText(tester);
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/trial_balance',
    );
    final report = app.harness(ReportViewerHarness.kind);
    await report.generate();
    await report.field('to').focus();
    expect(report.table.hasFocus, isFalse);
    final header = report.table.header('Оборот Дт');
    await header.click();
    await header.click(); // ↓: 361 (1 440) first
    expect(report.table.hasFocus, isTrue);
    await app.screen.keys.selectAll();
    await app.screen.keys.copyCells();
    expect(clipboard.cells.first.first, '361');
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));
}
