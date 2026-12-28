// «ПДВ» on a phone and a tablet. The eight buttons of the registry would take
// four lines on a phone, so «Сформувати ПН за період» stays and the rest are in
// «⋮». On a phone the key columns of the registry and of the return make up
// their cards, and in a narrow table they stay in view. The desktop keeps every
// button and the columns in their order.
import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/app_fonts.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/test_app.dart';
import 'vat_page_harness.dart';
import 'vat_page_test.dart' show vatRpc;

FakeRpc _declarationRpc() => vatRpc()
  ..onValue('vat.declaration.get', {
    'periodLabel': 'березень 2026 року',
    'reportPeriod': '2026-03',
    'filingDeadline': '2026-04-20',
    'paymentDeadline': '2026-04-30',
    'lines': [
      {
        'code': '1.1',
        'label': 'Операції на митній території України за ставкою 20 %',
        'base': '10000.00',
        'vat': '2000.00',
      },
      {
        'code': '10.1',
        'label': 'Податковий кредит за ставкою 20 %',
        'base': '6000.00',
        'vat': '1200.00',
      },
    ],
    'payable': '800.00',
    'refundable': '0.00',
    'xml': '<DECLAR/>',
  });

Future<VatPageHarness> _open(
  WidgetTester tester,
  FakeRpc rpc,
  Size window, {
  String location = '/vat',
}) async {
  final app = await pumpApp(tester, rpc, location: location, window: window);
  return app.harness(VatPageHarness.kind);
}

void main() {
  // The widths of the columns follow their values, measured in the fonts of the
  // program.
  setUpAll(loadAppFonts);
  group('Реєстр ПН', () {
    testWidgets('a phone: the step of the period, «Сформувати ПН за період» '
        'and «⋮» with the other commands, without their keys under a finger', (
      tester,
    ) async {
      final registry = (await _open(
        tester,
        vatRpc(),
        WindowSize.phone,
      )).registry;
      expect(registry.submitAllButton, isShown);
      expect(registry.generateButton, isShown);
      expect(registry.submitButton, isNotShown);
      expect(registry.historyButton, isNotShown);
      final menu = await registry.moreActions.touchOpen();
      expect(menu.ids, [
        'medocExport',
        'submit',
        'explain',
        'buyerRegister',
        'history',
        'refresh',
      ]);
      expect(menu.labelOf('submit'), 'Надіслати в ЄРПН');
    });

    testWidgets('a phone: a card a tax invoice — the date and the number, the '
        'amount, the kind, the counterparty and the state', (tester) async {
      final registry = (await _open(
        tester,
        vatRpc(),
        WindowSize.phone,
      )).registry;
      final table = registry.table;
      expect(table.showsCards, isTrue);
      final card = table.card(1);
      expect(card.title, '20.03.2026 · ПН-000002');
      expect(card.detail, contains('ТОВ «Гамма»'));
      expect(card.detail, endsWith('Зареєстровано'));
    });

    testWidgets('a tablet held upright: «Стан ЄРПН» stays in view', (
      tester,
    ) async {
      final registry = (await _open(
        tester,
        vatRpc(),
        WindowSize.tablet,
      )).registry;
      final table = registry.table;
      expect(table.showsCards, isFalse);
      expect(table.shownColumns.take(6), [
        'Дата',
        'Номер',
        'Вид',
        'Контрагент',
        'Сума з ПДВ',
        'Стан ЄРПН',
      ]);
      // The step of the period stays a button.
      expect(registry.submitAllButton, isShown);
    });

    testWidgets('the desktop: the step of the period as a button, the commands '
        'of a row in «⋮», the columns in their order', (tester) async {
      final registry = (await _open(
        tester,
        vatRpc(),
        const Size(1280, 700),
      )).registry;
      expect(registry.submitAllButton, isShown);
      expect(registry.submitButton, isNotShown);
      final menu = await registry.moreActions.open();
      expect(menu.ids, containsAll(['submit', 'explain', 'history']));
      expect(menu.labelOf('submit'), 'Надіслати в ЄРПН (F7)');
      await registry.keys.escape();
      expect(registry.table.shownColumns, registry.table.columns);
    });
  });

  group('Декларація', () {
    testWidgets('a phone: «Рядок», «Показник» and «ПДВ» in view', (
      tester,
    ) async {
      final vat = await _open(
        tester,
        _declarationRpc(),
        WindowSize.phone,
        location: '/vat?tab=declaration',
      );
      final table = vat.declaration.table;
      // The columns are as wide as their values, so all four fit a phone; a
      // narrower screen puts the essential ones first, with the tax base behind
      // the scroll.
      expect(table.shownColumns.take(2), ['Рядок', 'Показник']);
      await table.ensureVisible();
      expect(
        table.rightEdgeOf('ПДВ, грн'),
        lessThanOrEqualTo(table.visibleWidth + 0.5),
      );
    });

    testWidgets('the desktop: the columns in their order', (tester) async {
      final vat = await _open(
        tester,
        _declarationRpc(),
        const Size(1280, 700),
        location: '/vat?tab=declaration',
      );
      expect(vat.declaration.table.shownColumns, [
        'Рядок',
        'Показник',
        'Обсяг (база), грн',
        'ПДВ, грн',
      ]);
    });
  });
}
