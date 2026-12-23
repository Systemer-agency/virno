// Tests the card of a catalog item in a dialog (`CatalogItemDialog`):
// Ctrl+Shift+F4 in a filled reference field opens the chosen item over the
// form; Esc without changes closes it, nothing is saved and the field keeps the
// focus.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('choice.links.calculate', {
    'changes': <Object?>[],
    'notices': <Object?>[],
  })
  ..on(
    'catalog.get',
    (p) => [...counterparties, ...items].firstWhere((i) => i['id'] == p['id']),
  )
  ..on('catalog.save', (p) => asJsonMap(p['item']));

/// The top-most dialog card.
CatalogItemDialogHarness _card(TestApp app) => app.screen.card;

void main() {
  testWidgets('Ctrl+Shift+F4 opens the chosen counterparty in a dialog card', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    await app.documentForm.field('counterparty').openItem();

    final card = app.screen.cardOf('counterparty');
    expect(card, isShown);
    expect(card.type, 'counterparty');
    expect(rpc.lastParams('catalog.get')['id'], alphaId);
    expect(card.form.field('name').text, 'ТОВ «Альфа»');
    // The dialog card is the top-most one.
    expect(_card(app).type, 'counterparty');
  });

  testWidgets('Ctrl+Shift+F4 on a reference cell of a table part opens the '
      'chosen item; a new name saved there comes into the cell', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = app.documentForm.table('goods');
    await goods.select(0, 'Номенклатура');
    final before = goods.cellTextOf(0, 'Номенклатура');
    await goods.openItem();
    final card = app.screen.cardOf('item');
    expect(card, isShown);
    expect(rpc.lastParams('catalog.get')['id'], itemChairId);
    expect(card.form.field('name').text, before);
    await card.form.field('name').typeText('$before нова');
    await card.form.saveAndCloseButton.tap();
    expect(card, isNotShown);
    expect(rpc.count('catalog.save'), 1);
    expect(goods.cellTextOf(0, 'Номенклатура'), '$before нова');
    // The keyboard is back on the cell.
    expect(goods.currentCell.$1, 0);
    expect(goods.currentColumn, startsWith('Номенклатура'));
    expect(goods.hasFocus, isTrue);
  });

  // The name of a reference does not change the document: a saved document with
  // an item renamed in its card stays saved (no « *», no «Зберегти зміни?» on
  // closing, no recalculation).
  testWidgets('a new name from the card of a header field leaves the saved '
      'document unchanged', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    expect(form.isDirty, isFalse);
    final field = form.field('counterparty');
    await field.openItem();
    final card = app.screen.cardOf('counterparty');
    await card.form.field('name').typeText('ТОВ «Альфа-Нова»');
    await card.form.saveAndCloseButton.tap();
    expect(card, isNotShown);
    expect(field.text, 'ТОВ «Альфа-Нова»');
    expect(form.isDirty, isFalse);
    expect(rpc.count('doc.recalculate'), 0);
  });

  testWidgets('a new name from the card of a cell leaves the saved document '
      'unchanged', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    final goods = form.table('goods');
    await goods.select(0, 'Номенклатура');
    final before = goods.cellTextOf(0, 'Номенклатура');
    await goods.openItem();
    final card = app.screen.cardOf('item');
    await card.form.field('name').typeText('$before нова');
    await card.form.saveAndCloseButton.tap();
    expect(goods.cellTextOf(0, 'Номенклатура'), '$before нова');
    expect(form.isDirty, isFalse);
    expect(rpc.count('doc.recalculate'), 0);
  });

  testWidgets('a new name from the card of a reference of a card leaves the '
      'saved card unchanged', (tester) async {
    // A warehouse that names its supplier: a reference inside a card.
    const warehouseId = '0192f000-0000-7000-8000-0000000000b1';
    final warehouse = <String, Object?>{
      'id': warehouseId,
      'code': 'С-001',
      'name': 'Основний склад',
      'isGroup': false,
      'parent': null,
      'deletionMark': false,
      'data': {'supplier': alphaId, r'supplier$': 'ТОВ «Альфа»'},
    };
    final types = [
      for (final t in catalogTypes)
        t['code'] == 'warehouse'
            ? {
                ...t,
                'fields': [
                  {
                    'name': 'supplier',
                    'label': 'Постачальник',
                    'kind': 'REF',
                    'refType': 'counterparty',
                  },
                ],
              }
            : t,
    ];
    final rpc = _rpc()
      ..onValue('meta.catalogTypes', types)
      ..on(
        'catalog.get',
        (p) => [
          warehouse,
          ...counterparties,
        ].firstWhere((i) => i['id'] == p['id']),
      );
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/warehouse/$warehouseId',
    );
    final page = app.catalogItem;
    expect(page.isDirty, isFalse);
    final field = page.field('supplier');
    await field.openItem();
    final card = app.screen.cardOf('counterparty');
    await card.form.field('name').typeText('ТОВ «Альфа-Нова»');
    await card.form.saveAndCloseButton.tap();
    expect(card, isNotShown);
    expect(field.text, 'ТОВ «Альфа-Нова»');
    expect(page.isDirty, isFalse);
  });

  testWidgets('Ctrl+Shift+F4 on a cell that is no reference does nothing', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = app.documentForm.table('goods');
    await goods.select(0, 'Кількість');
    await goods.openItem();
    expect(app.screen.card, isNotShown);
    expect(rpc.count('catalog.get'), 0);
  });

  testWidgets('Esc without changes closes the card; nothing is saved', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final field = app.documentForm.field('counterparty');
    await field.openItem();
    final card = _card(app);
    expect(card, isShown);

    await card.form.close();
    expect(card, isNotShown);
    expect(rpc.count('catalog.save'), 0);
    expect(field.text, 'ТОВ «Альфа»');
    expect(field.hasFocus, isTrue);
  });

  testWidgets('Tab from the last field goes to «Записати і закрити», then '
      '«Записати», then «Скасувати»', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    await app.documentForm.field('counterparty').openItem();
    final card = _card(app);
    await card.form.field('address').tap();
    await card.keys.tab();
    expect(card.form.saveAndCloseButton.hasFocus, isTrue);
    // «▾» of «Записати і закрити ▾»: «Записати» is in its menu
    await card.keys.tab();
    expect(card.form.saveSplit.arrow.hasFocus, isTrue);
    await card.keys.tab();
    expect(card.cancelButton.hasFocus, isTrue);
  });

  group('a phone', () {
    testWidgets('the card is a page: a finger edits it, «Записати і '
        'закрити» at the bottom saves, the field gets the item', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents/$invoiceId',
        window: WindowSize.phone,
      );
      final field = app.documentForm.field('counterparty');
      await field.openItem();
      final card = _card(app);
      expect(card.container.isPage, isTrue);
      expect(card.container.header, endsWith(card.container.title));
      final name = card.form.field('name');
      // A field takes the focus with its text selected: typing replaces it.
      await name.touch();
      await name.typeText('ТОВ «Альфа плюс»');
      expect(card.container.isChanged, isTrue);
      final save = card.form.saveAndCloseButton;
      expect(
        save.rect.bottom,
        greaterThan(WindowSize.phone.height - 120),
        reason: 'the commands stand at the bottom',
      );
      await save.touch();
      expect(card, isNotShown);
      expect(rpc.count('catalog.save'), 1);
      expect(field.text, 'ТОВ «Альфа плюс»');
    });

    testWidgets('«Назад» on top closes an unchanged card; nothing is saved', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/documents/$invoiceId',
        window: WindowSize.phone,
      );
      await app.documentForm.field('counterparty').openItem();
      final card = _card(app);
      // The row's «Скасувати» is «Назад» at the top, and its key moves with it.
      final back = card.cancelButton;
      expect(back.look, ButtonLook.icon);
      expect(back.tooltip, 'Скасувати');
      expect(back.rect.top, lessThan(DsPage.titleBarHeight));
      await back.touch();
      expect(card, isNotShown);
      expect(rpc.count('catalog.save'), 0);
    });
  });
}
