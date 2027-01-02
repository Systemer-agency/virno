// Tests the page of a module of «Опис API» on real `api.module` responses: the
// methods with their marks, the filter by effect, the sort, the model, the
// namespaces of a big module, the keys and the window sizes.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_fixtures.dart';
import '../api_docs_frame/api_docs_frame_harness.dart';
import 'api_module_page_harness.dart';

void main() {
  testWidgets('a module with full descriptions (vat): the methods, what '
      'each does to the base, «бета»', (tester) async {
    final rpc = apiDocsRpc();
    final app = await pumpApiDocs(
      tester,
      rpc: rpc,
      location: '/api-docs/module/vat',
    );
    final page = app.harness(ApiModulePageHarness.kind);
    // The page asks for the full descriptions because the marks come from them
    // (an artifact: the first read uses ifNoneMatch «-»).
    expect(rpc.lastParams('api.module'), {
      'code': 'vat',
      'detail': 'FULL',
      'ifNoneMatch': '-',
    });
    expect(page.frame.title, 'ПДВ');
    expect(
      page.frame.subtitle,
      'Модуль vat · 18 методів · Податкові накладні, ЄРПН, декларація',
    );
    expect(page.tabs.labels, [
      'Методи (18)',
      'Документи (7)',
      'Звіти (5)',
      'Регламентовані форми (8)',
      'Регістри (1)',
      'Рецепти (3)',
      'Специфікація (JSON)',
    ]);
    expect(page.methods.columns, [
      'Метод',
      'Що робить',
      'Вид',
      'Ефект',
      'Позначки',
    ]);
    expect(page.methods.rowCount, 18);
    expect(page.effectOf('vat.dataTable.get'), 'лише читає');
    expect(page.kindOf('vat.dataTable.get'), 'запит, довго на великих даних');
    expect(page.effectOf('vat.dataTable.set'), 'записує дані');
    expect(page.kindOf('vat.dataTable.set'), 'команда');
    expect(page.effectOf('vat.taxInvoice.generate'), 'записує проводки');
    expect(page.marksOf('vat.erpn.submit'), ['бета']);
    expect(page.marksOf('vat.dataTable.get'), isEmpty);
  });

  testWidgets('a query says its speed (from its Method Object); a method '
      'that returns an unsaved document only reads, whatever its name', (
    tester,
  ) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    final page = app.harness(ApiModulePageHarness.kind);
    expect(page.kindOf('vat.incomingInvoice.fill'), 'запит, швидко');
    expect(page.effectOf('vat.incomingInvoice.fill'), 'лише читає');
    expect(page.kindOf('vat.dataTable.get'), 'запит, довго на великих даних');
    expect(page.kindOf('vat.dataTable.set'), 'команда');
    // It writes nothing, so a «Лише читання» token may call it.
    await page.effectFilter.choose('Лише читає');
    expect(page.methodNames, contains('vat.incomingInvoice.fill'));
  });

  testWidgets('?effect=NONE opens the list on the methods that only read '
      '(what a token «Лише читання» may call)', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/module/vat?effect=NONE',
    );
    final page = app.harness(ApiModulePageHarness.kind);
    expect(page.effectFilter.value, 'Лише читає');
    expect(page.methods.rowCount, 11);
    // vat.incomingInvoice.fill writes nothing either.
    expect(page.methods.columnTexts('Ефект').toSet(), {'лише читає'});
    // The contents keep the module under the cursor.
    final nav = page.frame.nav;
    expect(nav.row(nav.selectedPosition).cell('Код').text, 'vat');
  });

  testWidgets('the filter by effect and the sort by a column', (tester) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    final page = app.harness(ApiModulePageHarness.kind);
    expect(page.effectFilter.value, 'Усі методи');
    expect(page.effectFilter.options, [
      'Усі методи',
      'Лише читає',
      'Записує (будь-що)',
      'Ефект: записує дані',
      'Ефект: записує проводки',
    ]);
    await page.effectFilter.choose('Лише читає');
    expect(page.methods.rowCount, 11);
    // vat.incomingInvoice.fill writes nothing either.
    expect(page.methods.columnTexts('Ефект').toSet(), {'лише читає'});
    await page.effectFilter.choose('Записує (будь-що)');
    expect(page.methods.rowCount, 7);
    await page.effectFilter.choose('Ефект: записує проводки');
    expect(page.methodNames, [
      'vat.erpn.record',
      'vat.erpn.registerByBuyer',
      'vat.erpn.submit',
      'vat.incomingInvoice.import',
      'vat.taxInvoice.generate',
    ]);
    // A click on a header sorts; a second click sorts the other way.
    await page.methods.sortBy('Метод');
    await page.methods.sortBy('Метод');
    expect(page.methodNames.first, 'vat.taxInvoice.generate');
    await page.effectFilter.choose('Усі методи');
    expect(page.methods.rowCount, 18);
  });

  testWidgets('keys: Enter opens the method, Esc returns to its row, '
      'Ctrl+C copies its name', (tester) async {
    final copied = captureClipboard(tester);
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    var page = app.harness(ApiModulePageHarness.kind);
    expect(page.methods.hasFocus, isTrue);
    await page.keys.end();
    await page.copyName();
    expect(copied, ['vat.taxInvoice.generate']);
    expect(app.screen.snack.message, 'Скопійовано: vat.taxInvoice.generate');

    await page.methods.rowWithText('vat.erpnStatus.list').select();
    await page.keys.enter();
    expect(app.location, '/api-docs/method/vat.erpnStatus.list');
    await app.screen.keys.escape();
    expect(app.location, '/api-docs/module/vat');
    page = app.harness(ApiModulePageHarness.kind);
    expect(
      page.methods.row(page.methods.selectedPosition).cell('Метод').text,
      'vat.erpnStatus.list',
    );
    expect(page.methods.hasFocus, isTrue);
  });

  testWidgets('the model of a module: documents with the commands of their '
      'forms, reports, forms; Enter opens the schema', (tester) async {
    final copied = captureClipboard(tester);
    final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
    final page = app.harness(ApiModulePageHarness.kind);
    await page.tabs.select('Документи (7)');
    final documents = page.model('documents');
    expect(documents.columns, ['Код', 'Назва', 'Проводиться', 'Команди форми']);
    final incoming = documents.rowWithText('vat.incoming_tax_invoice');
    expect(incoming.cell('Назва').text, 'Вхідна податкова накладна');
    expect(incoming.cell('Проводиться').text, 'так');
    expect(incoming.cell('Команди форми').text, 'Заповнити за надходженням');
    await documents.rowWithText('vat.tax_invoice').select();
    await documents.keys.ctrl(LogicalKeyboardKey.keyC);
    expect(copied, ['doc:vat.tax_invoice']);
    await documents.openSelected();
    expect(app.location, '/api-docs/schema/doc%3Avat.tax_invoice');
    await app.screen.keys.escape();

    await page.tabs.select('Регламентовані форми (8)');
    expect(page.model('regforms').columnTexts('Код'), contains('J0200126'));
    // Registers have no schema: a list to read, without «Поля».
    await page.tabs.select('Регістри (1)');
    expect(page.model('registers').rowCount, 1);
    expect(app.screen.hasId('action:open'), isFalse);
    await page.tabs.select('Рецепти (3)');
    // `api.module` does not say which recipes only read: the list of
    // `api.guide` does.
    expect(page.guides.columnTexts('Доступ'), [
      'лише читає',
      'записує',
      'записує',
    ]);
    await page.guides.rowWithText('vat_declaration').select();
    await page.guides.openSelected();
    expect(app.location, '/api-docs/guides/vat_declaration');
  });

  testWidgets('the reports of a module say the params they cannot be run '
      'without (`required` of api.module)', (tester) async {
    final fop = Map<String, Object?>.of(
      apiFixture('api.module.summaries')['fop']! as Map<String, Object?>,
    );
    final model = Map<String, Object?>.of(
      fop['model']! as Map<String, Object?>,
    );
    // The server gives `required` for every report; a report without it (a
    // server older than the key) shows an empty cell.
    model['reports'] = [
      for (final r in model['reports']! as List<Object?>)
        if (r case {'code': 'fop.income_book'})
          {...r as Map<String, Object?>}..remove('required')
        else
          r,
    ];
    fop['model'] = model;
    final rpc = apiDocsRpc()..onValue('api.module', fop);
    final app = await pumpApiDocs(
      tester,
      rpc: rpc,
      location: '/api-docs/module/fop',
    );
    final page = app.harness(ApiModulePageHarness.kind);
    await page.tabs.select('Звіти (6)');
    final reports = page.model('reports');
    expect(reports.columns, ['Код', 'Назва', 'Обов\'язкові параметри']);
    expect(
      reports
          .rowWithText('fop.limit_monitor')
          .cell('Обов\'язкові параметри')
          .text,
      'org, year',
    );
    expect(
      reports
          .rowWithText('fop.declaration_preview')
          .cell('Обов\'язкові параметри')
          .text,
      'org, year, period',
    );
    expect(
      reports
          .rowWithText('fop.income_book')
          .cell('Обов\'язкові параметри')
          .text,
      '',
    );
  });

  testWidgets('a module too big for full descriptions (engine): its '
      'namespaces, the irreversible methods, the plumbing of the interface', (
    tester,
  ) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/module/engine');
    final page = app.harness(ApiModulePageHarness.kind);
    expect(page.frame.title, 'Ядро');
    expect(page.byNamespaceBanner.message, startsWith('Модуль великий'));
    expect(page.tabs.labels.take(2), ['Методи (115)', 'Простори (19)']);
    // The methods a user confirms first; among them, the one that cannot be
    // undone the usual way (x-irreversible).
    await page.effectFilter.choose('За згодою людини');
    expect(page.methods.rowCount, 11);
    expect(page.methodNames, contains('closing.month.close'));
    expect(page.marksOf('doc.markDeleted'), ['за згодою людини']);
    await page.effectFilter.choose('Незворотні');
    expect(page.methodNames, ['system.reset']);
    expect(page.marksOf('system.reset'), ['незворотний']);
    await page.effectFilter.choose('За згодою людини');
    // The kind of a method comes with its one-line record.
    expect(page.kindOf('closing.month.close'), 'команда');
    expect(page.kindOf('system.reset'), 'адміністрування');
    expect(page.effectOf('system.reset'), 'адміністрування');
    expect(page.effectOf('user.agentToken.revoke'), 'змінює доступ');
    // The internal methods of the interface are named by the server but not
    // described.
    await page.effectFilter.choose('Усі методи');
    await page.methods.focus();
    await page.keys.end();
    expect(page.methodNames.last, 'ui.prefs.set');
    expect(page.marksOf('ui.prefs.set'), ['лише для інтерфейсу']);
    expect(page.effectOf('ui.prefs.set'), isEmpty);
    expect(page.kindOf('ui.prefs.set'), isEmpty);

    await page.tabs.select('Простори (19)');
    expect(page.namespaces.columnTexts('Простір'), contains('doc.*'));
    await page.namespaces.rowWithText('doc.*').select();
    await page.namespaces.openSelected();
    expect(app.location, '/api-docs/module/ns.doc');
  });

  testWidgets(
    'no mark «персональні дані»: an agent reads what the person who issued its token reads',
    (tester) async {
      final app = await pumpApiDocs(
        tester,
        location: '/api-docs/module/payroll',
      );
      final page = app.harness(ApiModulePageHarness.kind);
      expect(page.frame.title, 'Зарплата і кадри');
      expect(page.marksOf('hr.event.list'), isEmpty);
      expect(page.marksOf('payroll.calculate'), isEmpty);
    },
  );

  testWidgets('an unknown module: the answer of the server, «Назад» works', (
    tester,
  ) async {
    final app = await pumpApiDocs(tester, location: '/api-docs/module/nope');
    final page = app.harness(ApiModulePageHarness.kind);
    expect(page.frame.title, 'nope');
    expect(page, showsTextContaining('Модуль «nope» не знайдено'));
    await page.frame.back();
    expect(app.location, '/api-docs');
  });

  for (final size in windowSizes) {
    testWidgets('fills ${size.width.toInt()}×${size.height.toInt()}', (
      tester,
    ) async {
      final app = await pumpApiDocs(tester, location: '/api-docs/module/vat');
      await resizeWindow(tester, size);
      final page = app.harness(ApiModulePageHarness.kind);
      final sheet = app.shell.pageRect;
      // The list lies on its sheet at the margins of the page.
      expect(page.methods.rect.right, sheet.right - DsPage.gutter);
      expect(page.methods.rect.bottom, sheet.bottom - DsPage.gutter);
      // Every method is on the screen or one scroll away: no empty band. Nine
      // rows of «Звичайна» density fit even the lowest window.
      expect(page.methods.rowsShown, greaterThanOrEqualTo(9));
      await page.tabs.select('Документи (7)');
      expect(page.model('documents').rect.bottom, sheet.bottom - DsPage.gutter);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('wider than a phone the subtitle has one line: when it cuts '
      'what the module does, the line is said whole under it, wrapped; a '
      'subtitle that fits keeps it alone, and on a phone the subtitle wraps '
      'itself — the line is not said twice', (tester) async {
    const line =
        'Передача комісіонеру, його звіт і повернення, давальницька '
        'сировина, запаси в агентів';
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/module/consignment',
    );
    await resizeWindow(tester, const Size(2560, 1440));
    var page = app.harness(ApiModulePageHarness.kind);
    final subtitle = page.frame.subtitle!;
    expect(subtitle, endsWith(line));
    expect(textIsCut(page.frame.page, subtitle), isFalse);
    expect(page.frame.page, isNot(showsText(line)));
    await resizeWindow(tester, const Size(1280, 700));
    page = app.harness(ApiModulePageHarness.kind);
    expect(textIsCut(page.frame.page, subtitle), isTrue);
    expect(page.frame.page, showsText(line));
    expect(textIsCut(page.frame.page, line), isFalse);
    await resizeWindow(tester, WindowSize.phone);
    page = app.harness(ApiModulePageHarness.kind);
    expect(textIsCut(page.frame.page, subtitle), isFalse);
    expect(page.frame.page, isNot(showsText(line)));
    expect(tester.takeException(), isNull);
  });
}
