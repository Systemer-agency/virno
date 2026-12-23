// Tests «Податок на виведений капітал (Дія Сіті)» (scenario
// `closing/diia-city-dividends-capital-tax`: dividends 1 000 000,00 → 9 % =
// 90 000,00): the year's kinds of operations, the totals and the deadlines.
// Enter opens the journal of the operations, Ins a new operation.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/notification.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/features/diia_city/capital_tax_page/capital_tax_page.dart';
import 'package:oblik/features/diia_city/diia_city_api.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/test_app.dart';
import '../diia_city_fixtures.dart';
import 'capital_tax_page_harness.dart';

final _summary = <String, Object?>{
  'special': true,
  'kinds': [
    {
      'kind': 'DIVIDENDS',
      'label': 'Виплата дивідендів',
      'base': '1000000.00',
      'credit': '0.00',
      'tax': '90000.00',
    },
  ],
  'base': '1000000.00',
  'credit': '0.00',
  'tax': '90000.00',
  'period': 'YEAR',
  'periodEnd': '2026-12-31',
  'filingDeadline': '2027-03-01',
  'paymentDeadline': '2027-03-11',
  'lossOfStatusEnd': null,
  'notes': <Object?>[],
};

FakeRpc _rpc(JsonMap summary) => diiaRpc()
  ..on('profitTax.capitalWithdrawalTax.get', (_) => summary)
  ..onValue('doc.list', {'items': <Object?>[], 'total': 0});

Future<TestApp> _pump(
  WidgetTester tester,
  JsonMap summary, {
  FakeRpc? rpc,
  Stream<ChangeNotification>? changes,
}) {
  return pumpApp(
    tester,
    rpc ?? _rpc(summary),
    location: '/diia-city/capital-tax',
    store: const {'session.period': '2026-11'},
    overrides: [
      if (changes != null) changesProvider.overrideWith((_) => changes),
    ],
  );
}

/// Why a role without «Створення» of the operations cannot add one.
const _noCreate =
    'Немає права «Створення» для документів «Операція, прирівняна до '
    'виведення капіталу». Ваші ролі: Керівник. Зверніться до '
    'адміністратора бази.';

void main() {
  testWidgets('without the right to create an operation «Нова операція» and '
      'Ins are disabled with the reason', (tester) async {
    final rpc = _rpc(_summary)
      ..on('doc.list', (p) {
        final types = asJsonList(p['types'] ?? const <Object?>[]);
        return {
          'items': <Object?>[],
          'total': 0,
          if (types.contains(capitalWithdrawalType))
            'availableActions': [
              {'id': 'create', 'enabled': false, 'reason': _noCreate},
            ],
        };
      });
    final app = await _pump(tester, _summary, rpc: rpc);
    final page = app.harness(CapitalTaxPageHarness.kind);
    expect(page.newButton.isEnabled, isFalse);
    expect(page.newButton.tooltip, contains(_noCreate));
    await page.kinds.insert();
    expect(app.location, '/diia-city/capital-tax');
    expect(app.screen, showsText(_noCreate));
  });

  testWidgets('the kinds of the year, the totals and the deadlines', (
    tester,
  ) async {
    final app = await _pump(tester, _summary);
    final page = app.harness(CapitalTaxPageHarness.kind);
    expect(page.page.title, 'Податок на виведений капітал (Дія Сіті)');
    expect(page.kinds.rowCount, 1);
    expect(page.kinds.cell(0, 'Вид операції').text, 'Виплата дивідендів');
    expect(page.kinds.cell(0, 'Податок').text, matches(RegExp(r'^90.000,00$')));
    expect(page.total, showsTextContaining('податок 90'));
    expect(page.deadlines, showsText('до 01.03.2027'));
    expect(page.deadlines, showsText('до 11.03.2027'));
    expect(page.deadlines, showsText('рік'));
  });

  testWidgets('Ins opens a new operation, Enter the journal', (tester) async {
    final app = await _pump(tester, _summary);
    final page = app.harness(CapitalTaxPageHarness.kind);
    await page.kinds.insert();
    expect(app.location, newCapitalWithdrawal);

    app.router.go('/diia-city/capital-tax');
    await tester.pumpAndSettle();
    await app.harness(CapitalTaxPageHarness.kind).kinds.openSelected();
    expect(app.location, capitalWithdrawalJournal);
  });

  testWidgets('outside the special conditions — the notice and the notes', (
    tester,
  ) async {
    final app = await _pump(tester, {
      ..._summary,
      'special': false,
      'kinds': <Object?>[],
      'notes': [
        {
          'code': 'closing.profit_tax_diia_city_regime_changed',
          'message': 'У 2026 році змінювався режим оподаткування прибутку',
          'fix': {'how': 'Перевірте історію режиму в картці організації'},
        },
      ],
    });
    final page = app.harness(CapitalTaxPageHarness.kind);
    expect(page.notSpecial, showsTextContaining('не на особливих умовах'));
    expect(
      page,
      showsText('У 2026 році змінювався режим оподаткування прибутку'),
    );
    // The notice from the catalog shows its fix under the text.
    expect(
      page,
      showsTextContaining('Перевірте історію режиму в картці організації'),
    );
    expect(page.kinds.emptyText, contains('Ins — нова операція'));
  });

  testWidgets('a change in the base forms the tax again', (tester) async {
    final changes = StreamController<ChangeNotification>.broadcast();
    addTearDown(changes.close);
    final rpc = _rpc(_summary);
    await _pump(tester, _summary, rpc: rpc, changes: changes.stream);
    final calls = rpc.count('profitTax.capitalWithdrawalTax.get');
    changes.add(const ChangeNotification(entity: 'DOCUMENT', id: 'd1'));
    await tester.pumpAndSettle();
    expect(rpc.count('profitTax.capitalWithdrawalTax.get'), calls + 1);
  });
}
