// Tests the page of a schema of «Опис API» on real `api.schema` responses: the
// body of a document, a catalog item, the params of a report, a regulated form,
// a shared schema and the data of an error.
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../api_docs_fixtures.dart';
import 'api_schema_page_harness.dart';

const _invoice = '/api-docs/schema/doc%3Atrade.sales_invoice';

void main() {
  testWidgets('a document type: the header and the tables as a tree, what '
      'the type is, the purpose of the body', (tester) async {
    final rpc = apiDocsRpc();
    final app = await pumpApiDocs(tester, rpc: rpc, location: _invoice);
    final page = app.harness(ApiSchemaPageHarness.kind);
    expect(page.frame.title, 'Реалізація товарів і послуг');
    expect(
      page.frame.subtitle,
      'Тип документа · doc:trade.sales_invoice · модуль trade',
    );
    expect(page.facts, {
      'Проводиться': 'так',
      'Друковані форми':
          'trade.sales_waybill, trade.invoice, trade.services_act, '
          'generic_document',
    });
    // The body to save: what posting needs is marked, not required.
    expect(page.purpose.labels, ['Для запису', 'Для проведення']);
    expect(page.purpose.selectedLabel, 'Для запису');
    expect(rpc.lastParams('api.schema'), {
      'ref': 'doc:trade.sales_invoice',
      'purpose': 'SAVE',
      'ifNoneMatch': '-',
    });
    expect(
      page.tree.names,
      containsAllInOrder(['type', 'org', 'date', 'header', 'tables']),
    );
    expect(page.tree.paths, contains('header.counterparty'));
    expect(page.tree.paths, contains('tables.goods'));
    expect(page.tree.marksOf('header.counterparty'), [
      'обов\'язкове для проведення',
    ]);
    expect(page.tree.hasFocus, isTrue);

    await page.purpose.select('Для проведення');
    expect(rpc.lastParams('api.schema')['purpose'], 'POST');
    expect(page.tree.marksOf('header.counterparty'), ['обов\'язкове']);
  });

  testWidgets('the tables of a document: → opens the columns; Enter on a '
      'reference opens its catalog', (tester) async {
    final app = await pumpApiDocs(tester, location: _invoice);
    final page = app.harness(ApiSchemaPageHarness.kind);
    await page.tree.keys.end();
    expect(page.tree.currentPath, 'tables.services');
    await page.tree.keys.arrowUp();
    await page.tree.keys.arrowRight();
    expect(page.tree.isOpen('tables.goods'), isTrue);
    await page.tree.keys.arrowRight();
    expect(page.tree.currentPath, 'tables.goods[].item');
    expect(
      page.tree.row('tables.goods[].item'),
      showsText('Відкрити: довідник «item» (Enter)'),
    );
    await page.tree.keys.enter();
    expect(app.location, '/api-docs/schema/catalog%3Aitem');
    await app.screen.keys.escape();
    expect(app.location, _invoice);
    expect(
      app.harness(ApiSchemaPageHarness.kind).tree.currentPath,
      'tables.goods[].item',
    );
  });

  testWidgets('methods and relations of a document: what takes the body, '
      'what it is entered on the basis of', (tester) async {
    final app = await pumpApiDocs(tester, location: _invoice);
    final page = app.harness(ApiSchemaPageHarness.kind);
    expect(page.tabs.labels, [
      'Поля',
      'Методи і зв\'язки (6)',
      'Специфікація (JSON)',
    ]);
    await page.tabs.select('Методи і зв\'язки (6)');
    expect(page.related.columnTexts('Назва'), [
      'doc.new',
      'doc.recalculate',
      'doc.save',
      'doc.post',
      'doc.movements.get',
      'trade.customer_invoice',
    ]);
    expect(page.related.columnTexts('Зв\'язок').last, 'Вводиться на підставі');
    await page.related.rowWithText('doc.save').select();
    await page.related.openSelected();
    expect(app.location, '/api-docs/method/doc.save');
  });

  testWidgets('a catalog: an item by default, with groups', (tester) async {
    final rpc = apiDocsRpc();
    final app = await pumpApiDocs(
      tester,
      rpc: rpc,
      location: '/api-docs/schema/catalog%3Acounterparty',
    );
    final page = app.harness(ApiSchemaPageHarness.kind);
    expect(page.frame.title, 'Контрагент');
    expect(
      page.frame.subtitle,
      'Довідник · catalog:counterparty · модуль engine',
    );
    expect(rpc.lastParams('api.schema')['purpose'], 'ITEM');
    expect(page.purpose.labels, ['Елемент', 'Група']);
    expect(page.facts, {
      'З групами': 'так',
      'Окремо для кожної організації': 'ні',
    });
    expect(page.tree.marksOf('data.kind'), ['обов\'язкове']);
    // The contents keep the model under the cursor.
    final nav = page.frame.nav;
    expect(nav.row(nav.selectedPosition).cellTexts.first, 'Модель даних');
  });

  testWidgets('the params of a report: required ones and the values of an '
      'enumeration', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/schema/report%3Atrial_balance',
    );
    final page = app.harness(ApiSchemaPageHarness.kind);
    expect(page.frame.title, 'Оборотно-сальдова відомість');
    expect(page.hasPurpose, isFalse);
    expect(page.tree.names, containsAllInOrder(['org', 'from', 'to']));
    expect(page.tree.marksOf('from'), ['обов\'язкове']);
    expect(
      page.tree.row('detail1'),
      showsTextContaining('counterparty — Контрагенти'),
    );
    expect(page.tree.marksOf('bySubconto'), ['службове']);
    await page.tabs.select('Методи і зв\'язки (1)');
    expect(page.related.columnTexts('Назва'), ['report.run']);
  });

  testWidgets('a regulated form: the norm, the periods, its methods', (
    tester,
  ) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/schema/regform%3AJ0200126',
    );
    final page = app.harness(ApiSchemaPageHarness.kind);
    expect(
      page.frame.subtitle,
      'Регламентована форма · regform:J0200126 · модуль vat',
    );
    expect(
      page.facts['Норма'],
      startsWith('Наказ Мінфіну від 28.01.2016 № 21'),
    );
    expect(page.facts['Періоди'], 'MONTH');
    expect(page.facts['Діє'], 'з 2024-10');
    expect(page.tree.rootNames, ['params', 'values', 'annexes']);
    await page.tabs.select('Методи і зв\'язки (4)');
    expect(page.related.columnTexts('Зв\'язок').toSet(), {'Метод форми'});
  });

  testWidgets('the data of an error: the case, what to do next, the '
      'fields', (tester) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/schema/error%3AVALIDATION',
    );
    final page = app.harness(ApiSchemaPageHarness.kind);
    expect(page.frame.subtitle, 'Помилка · error:VALIDATION');
    expect(page.errorBanner.message, 'Код 1001 — Помилка перевірки полів');
    expect(page.errorBanner.details, [
      'Що робити: Виправте поля з data.messages (pointer) і повторіть',
    ]);
    expect(page.tree.rootNames, ['kind', 'messages']);
    expect(page.tree.row('messages'), showsText('array<FieldError>'));
    // No methods take the data of an error: the fields and the answer.
    expect(page.tabs.labels, ['Дані помилки', 'Специфікація (JSON)']);
  });

  testWidgets('a shared schema; an unknown one answers as the server does', (
    tester,
  ) async {
    final app = await pumpApiDocs(
      tester,
      location: '/api-docs/schema/schema%3ADocument',
    );
    var page = app.harness(ApiSchemaPageHarness.kind);
    expect(page.frame.title, 'Документ');
    expect(page.frame.subtitle, 'Спільна схема · schema:Document');
    expect(page.tree.names, containsAllInOrder(['id', 'type', 'status']));

    app.router.go('/api-docs/schema/doc%3Anope');
    await app.screen.settle();
    page = app.harness(ApiSchemaPageHarness.kind);
    expect(page.loadError.message, contains('Схему «doc:nope» не знайдено'));
    await page.frame.back();
    expect(app.location, '/api-docs/model?kind=documents');
  });

  for (final size in windowSizes) {
    testWidgets('fills ${size.width.toInt()}×${size.height.toInt()}', (
      tester,
    ) async {
      final app = await pumpApiDocs(tester, location: _invoice);
      await resizeWindow(tester, size);
      final page = app.harness(ApiSchemaPageHarness.kind);
      final sheet = app.shell.pageRect;
      expect(page.tree.rect.right, sheet.right);
      expect(page.tree.rect.bottom, sheet.bottom);
      await page.tree.expandAll();
      await page.tree.keys.end();
      expect(page.tree.rowAt(page.tree.rowCount - 1).isVisible, isTrue);
      expect(tester.takeException(), isNull);
    });
  }
}
