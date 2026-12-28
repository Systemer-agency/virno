// The one search of the program (Ctrl+K) in a section: what the section has
// comes first, the rest of the program after it; the documents are found by
// their number or counterparty.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/typed_ahead.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_workspace.dart';
import '../../../support/test_app.dart';

JsonMap _doc(String type, String label, String number) => {
  'id': '0192f000-0000-7000-8000-0000000000${number.substring(0, 2)}',
  'type': type,
  'typeLabel': label,
  'number': number,
  'date': '2026-03-18',
  'status': 'POSTED',
  'total': '24000.00',
  r'counterparty$': 'ТОВ «Альфа»',
};

/// A server with a document of «Продаж» and one of «Банк і каса».
FakeRpc _rpc() {
  final rpc = standardRpc()
    ..on('doc.list', (p) {
      if (p['search'] == null) return page(const []);
      final types = p['types'] as List<Object?>? ?? const [];
      return page([
        if (types.contains('trade.sales_invoice'))
          _doc(
            'trade.sales_invoice',
            'Реалізація товарів і послуг',
            'd1-000042',
          ),
        if (types.contains('cash.bank_receipt'))
          _doc('cash.bank_receipt', 'Надходження на рахунок', 'd2-000007'),
      ]);
    });
  fakeWorkspace(rpc);
  fakeSignals(rpc, {
    'trade.unpaid_invoices': signalView(
      'trade.unpaid_invoices',
      7,
      target: {'kind': 'REPORT', 'code': 'trade.settlements', 'run': true},
    ),
  });
  return rpc;
}

/// The answer about the documents: after the pause of the typing.
Future<void> _answered(WidgetTester tester, TestApp app) async {
  await tester.pump(DsDuration.searchDebounce * 2);
  await app.screen.settle();
}

void main() {
  testWidgets('in a section: its entries first, then the whole program, '
      'nothing twice; Enter opens the first over the page', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/section/sales');
    final palette = await app.shell.openPalette();
    expect(palette.hint, 'Спершу в розділі «Продаж», далі в усій програмі');
    await palette.search('рахунок');
    expect(palette.titles, ['У розділі «Продаж»', 'У всій програмі']);
    expect(palette.entries.first, startsWith('Рахунок покупцю'));
    expect(palette.entries.first, contains('Створити'));
    // The same command of the whole program is not repeated.
    expect(palette, hidesText('Створити: Рахунок покупцю'));
    await palette.runSelected();
    expect(app.location, '/documents/new/trade.customer_invoice');
    app.router.pop();
    await app.screen.settle();
    expect(app.location, '/section/sales');
  });

  testWidgets('what only the rest of the program has is found from a section '
      'too, and wins over a loose match of the section', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/section/sales');
    final palette = await app.shell.openPalette();
    await palette.search('вечірня');
    expect(palette.titles, ['У всій програмі']);
    expect(palette.entries.first, startsWith('Тема оформлення'));
    await palette.runSelected();
    expect(app.location, '/settings?tab=interface');
  });

  testWidgets('a signal of the section opens what it counts', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/section/sales');
    final palette = await app.shell.openPalette();
    await palette.search('рахунки без оплати');
    expect(palette.entries.first, contains('Потребує уваги'));
    await palette.runSelected();
    expect(app.location, startsWith('/reports/trade.settlements'));
  });

  testWidgets('the documents by number or counterparty: those of the section '
      'first, then the others; the cursor keeps its entry', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/section/sales');
    final palette = await app.shell.openPalette();
    await palette.search('альфа');
    await _answered(tester, app);
    expect(palette.titles, ['У розділі «Продаж»', 'У всій програмі']);
    expect(palette.entries.first, contains('d1-000042'));
    expect(palette.entries.first, contains('ТОВ «Альфа»'));
    expect(palette.entries[1], contains('d2-000007'));
    final asked = rpc.lastParams('doc.list');
    expect(asked['search'], 'альфа');
    expect(asked['limit'], 5);
    expect(asked['includeDeleted'], false);
    // ↓ passes over the title of the second group.
    await palette.keys.arrowDown();
    await palette.runSelected();
    expect(app.location, startsWith('/documents/0192f000'));
    expect(app.location, endsWith('d2'));
  });

  testWidgets('a number: the documents stand before what is found by its words '
      'alone', (tester) async {
    final rpc = _rpc()
      ..onValue('meta.catalogTypes', [
        ...catalogTypes,
        {
          'code': 'form.42',
          'label': 'Бланк',
          'labelPlural': 'Бланки',
          'hierarchical': false,
          'orgScoped': false,
          'fields': <Object>[],
        },
      ]);
    // The menu places it (Ctrl+K offers what the menu of the user has).
    final sections = rpc.handlerOf('meta.sections')!;
    rpc.on(
      'meta.sections',
      (p) async => [
        ...asJsonList(await sections(p), 'meta.sections'),
        {
          'code': 'forms',
          'label': 'Бланки',
          'order': 99,
          'groups': [
            {
              'code': 'catalogs',
              'label': 'Довідники',
              'items': [
                {'kind': 'CATALOG', 'code': 'form.42', 'label': 'Бланки'},
              ],
            },
          ],
        },
      ],
    );
    final app = await pumpApp(tester, rpc);
    final palette = await app.shell.openPalette();
    await palette.search('42');
    await _answered(tester, app);
    expect(palette.entries, hasLength(3));
    expect(palette.entries.first, contains('d1-000042'));
    expect(palette.entries.last, contains('Довідник: Бланки'));
  });

  testWidgets('outside a section the documents are found among all, without '
      'groups', (tester) async {
    final app = await pumpApp(tester, _rpc());
    final palette = await app.shell.openPalette();
    await palette.search('альфа');
    await _answered(tester, app);
    expect(palette.titles, isEmpty);
    expect(palette.entries, hasLength(2));
  });

  testWidgets('the server refused the documents: the search says so and keeps '
      'the rest', (tester) async {
    final rpc = _rpc()
      ..on('doc.list', (p) {
        if (p['search'] == null) return page(const []);
        throw const RpcException(code: -32000, message: 'refused');
      });
    final app = await pumpApp(tester, rpc, location: '/section/sales');
    final palette = await app.shell.openPalette();
    await palette.search('рахунок');
    await _answered(tester, app);
    expect(palette, showsText('Не вдалося знайти документи'));
    expect(palette.entries.first, startsWith('Рахунок покупцю'));
  });

  testWidgets('typed on the page with no frame between: no letter is lost, and '
      'Enter opens the first result', (tester) async {
    // As on the web, the page types a key whose text did not arrive.
    refKeepsTypedKeys = true;
    addTearDown(() => refKeepsTypedKeys = kIsWeb);
    final hasFocus = browserTextFieldHasFocus;
    browserTextFieldHasFocus = () => false;
    addTearDown(() => browserTextFieldHasFocus = hasFocus);
    final app = await pumpApp(tester, _rpc(), location: '/section/sales');
    await app.screen.keys.typeKeys('акт', settle: false);
    await app.screen.settle();
    expect(app.shell.palette.query.text, 'акт');
    expect(app.shell.palette.entries.first, startsWith('Акт звірки'));
    await app.screen.keys.send(LogicalKeyboardKey.enter);
    await app.screen.settle();
    expect(app.location, startsWith('/reports/trade.reconciliation_act'));
  });
}
