// Smoke scenarios on a real build against a live `ledgerd` with a fresh demo
// database, using the same harnesses as the widget tests and the same semantics
// identifiers as Playwright. They do not repeat every widget test, only make
// one pass through what an accountant does first.
//
// Run: `engine/app/tool/e2e.sh linux` (Linux desktop) or
// `engine/app/tool/e2e.sh web` (Chrome through chromedriver); both start the
// server through `tool/e2e.sh`.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';

import '../test/harness_core/harness.dart';
import 'support/live_app.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('sign in to the demo base', (tester) async {
    final app = await pumpLiveApp(tester);
    await app.signIn();
    for (final code in ['main', 'sales', 'cash', 'reporting', 'catalogs']) {
      expect(app.screen.hasId('section:$code'), isTrue, reason: code);
    }
  });

  testWidgets('a journal → a document: header, goods, postings', (
    tester,
  ) async {
    final app = await pumpLiveApp(
      tester,
      location: '/documents?type=trade.sales_invoice',
    );
    await app.signIn();
    final journal = app.screen.page('/documents');
    await app.waitUntil(
      () => app.screen.grid('journal.sales_invoice').rowCount > 0,
      what: 'документи журналу',
    );
    final table = app.screen.grid('journal.sales_invoice');
    expect(journal.title, 'Реалізації товарів і послуг');
    await table.select(0);
    await table.openSelected();
    await app.waitUntil(
      () => app.screen.hasId('page:/documents/:id'),
      what: 'форма документа',
    );
    final form = app.documentForm;
    await app.waitUntil(
      () => form.field('counterparty').text.isNotEmpty,
      what: 'шапка документа',
    );
    expect(form.title, 'Реалізація товарів і послуг');
    expect(form.field('warehouse').text, isNotEmpty);
    final goods = form.table('goods');
    expect(goods.cell(0, 'Номенклатура').text, isNotEmpty);
    // A posted document shows its entries under the form.
    await form.panels.showGl();
    await app.waitUntil(
      () => form.panels.glTable.rowCount > 0,
      what: 'проводки документа',
    );
    expect(form.panels.glTable.columns, contains('Дт'));
  });

  testWidgets('a cash receipt typed and posted from the keyboard', (
    tester,
  ) async {
    // From the journal, as an accountant does: Ins opens the new document.
    final app = await pumpLiveApp(
      tester,
      location: '/documents?type=cash.receipt',
    );
    await app.signIn();
    await app.waitUntil(
      () => app.screen.hasId('grid:journal.cash.receipt'),
      what: 'журнал прибуткових касових ордерів',
    );
    await app.journal.create();
    await app.waitUntil(
      () => app.screen.hasId('page:/documents/new/:type'),
      what: 'форма нового ордера',
    );
    final form = app.documentForm;
    await app.waitUntil(
      () => form.field('cashDesk').text.isNotEmpty,
      what: 'нова форма з касою за замовчуванням',
    );
    final counterparty = form.field('counterparty');
    await counterparty.focus();
    await app.screen.keys.typeText('Бета');
    await app.waitUntil(
      () => app.screen.hasRefSuggest,
      what: 'список під полем «Контрагент»',
    );
    await app.screen.keys.enter();
    await app.waitUntil(
      () => form.field('contract').text.isNotEmpty,
      what: 'договір за контрагентом',
    );
    expect(counterparty.text, contains('Бета'));
    final amount = form.field('amount');
    await amount.focus();
    await app.screen.keys.typeText('1500');
    await app.screen.keys.enter();
    // Ctrl+Enter posts and closes the form. The document is dated today,
    // outside the working period of the journal, so the strip says so, and
    // «Показати» puts the cursor on it.
    await form.post();
    final journal = app.journal;
    await app.waitUntil(
      () =>
          !app.screen.hasId('page:/documents/:id') &&
          app.screen.hasId('page:/documents') &&
          journal.outsideStrip.exists,
      what: 'журнал зі смугою «документ поза відбором» після проведення',
    );
    await journal.outsideShowButton.tap();
    final table = journal.table;
    await app.waitUntil(
      () =>
          table.rowCount > 0 &&
          table
              .row(table.selectedPosition)
              .cellTexts
              .any((t) => t.startsWith('ПКО-')),
      what: 'новий ордер під курсором журналу',
    );
    // The state is an icon in the journal: the opened document names it.
    await table.openSelected();
    await app.waitUntil(
      () => app.screen.hasId('page:/documents/:id'),
      what: 'форма проведеного ордера',
    );
    final posted = app.documentForm;
    await app.waitUntil(
      () => posted.status.label == 'Проведено',
      what: 'стан «Проведено»',
    );
    expect(posted.subtitle, startsWith('ПКО-'));
  });

  testWidgets('the trial balance → the postings of an account', (tester) async {
    final app = await pumpLiveApp(tester, location: '/reports/trial_balance');
    await app.signIn();
    final report = app.report;
    await app.waitUntil(
      () => report.field('from').text.isNotEmpty,
      what: 'параметри звіту',
    );
    await report.generate();
    await app.waitUntil(() => report.hasResult, what: 'оборотно-сальдова');
    final table = report.table;
    expect(table.rowCount, greaterThan(0));
    // A turnover of the first account opens its account card with the entries.
    final path = table.rowPaths.first;
    await table.cellAt(path, 'turnDr').tap();
    await app.waitUntil(
      () => report.breadcrumbs.exists && report.hasResult,
      what: 'картка рахунку',
    );
    expect(report.table.rowCount, greaterThan(0));
  });

  testWidgets('a catalog item created from the list', (tester) async {
    final app = await pumpLiveApp(tester, location: '/catalogs/counterparty');
    await app.signIn();
    final list = app.catalogList;
    await app.waitUntil(
      () => app.screen.grid('catalog.counterparty').rowCount > 0,
      what: 'список контрагентів',
    );
    await list.create();
    await app.waitUntil(
      () => app.screen.hasId('page:/catalogs/:type/new'),
      what: 'нова картка',
    );
    final card = app.catalogItem;
    const name = 'ТОВ «Е2Е Перевірка»';
    await card.name.enterText(name);
    await card.field('edrpou').enterText('39876543');
    await card.saveAndClose();
    await app.waitUntil(
      () =>
          app.location.startsWith('/catalogs/counterparty') &&
          app.screen.hasId('grid:catalog.counterparty'),
      what: 'повернення до списку',
    );
    await list.search('Е2Е');
    await app.waitUntil(
      () => list.table.rowCount == 1,
      what: 'створений елемент у списку',
    );
    expect(list.table.row(0).text, contains(name));
    // With the list keyboard, Enter opens the created item.
    await list.table.openSelected();
    await app.waitUntil(
      () => app.screen.hasId('field:name'),
      what: 'картка створеного елемента',
    );
    expect(app.catalogItem.name.text, name);
    await app.screen.keys.press(LogicalKeyboardKey.escape);
  });
}
