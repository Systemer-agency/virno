// Tests that a module can put the keyboard into a field of the open card of a
// catalog item («Курсор у поле відкритої форми»): by the path the card gives in
// the copy of a rejection (`data.edrpou`, `name`, `data.materials[0].qty`), the
// same way «Наступна помилка» (F8) leads there; a card that has since closed
// gives `CLOSED`.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/screen_edits.dart';
import 'package:oblik/shell/routes.dart';
import 'package:oblik/shell/screen_context.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_catalog_tables.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.catalogTypes', [...catalogTypes, bomType])
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('doc.list', page([]))
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on('catalog.get', (p) {
    if (p['id'] == bomId) return bomJson();
    return [
      ...counterparties,
      ...items,
      ...materials,
    ].firstWhere((i) => i['id'] == p['id']);
  });

const _alpha = ScreenEditTarget(
  kind: 'catalogItem',
  type: 'counterparty',
  id: alphaId,
);

const _bom = ScreenEditTarget(
  kind: 'catalogItem',
  type: 'production.bom',
  id: bomId,
);

Future<ScreenFocusCode> _focus(
  TestApp app,
  ScreenEditTarget target,
  String path,
) async {
  final code = app.container
      .read(screenContextProvider)
      .focusField(target, path);
  await app.screen.settle();
  return code;
}

void main() {
  testWidgets('a field of the card by the path of the server: the keyboard '
      'in it; a path the card does not have — UNKNOWN_PATH', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: AppRoutes.catalogItem('counterparty', alphaId),
    );
    final card = app.catalogItem;
    expect(await _focus(app, _alpha, 'data.edrpou'), ScreenFocusCode.focused);
    expect(card.field('edrpou').hasFocus, isTrue);
    expect(await _focus(app, _alpha, 'name'), ScreenFocusCode.focused);
    expect(card.name.hasFocus, isTrue);
    for (final path in ['data.nope', 'counterparty', 'data.goods[0].qty']) {
      expect(
        await _focus(app, _alpha, path),
        ScreenFocusCode.unknownPath,
        reason: path,
      );
    }
    expect(card.name.hasFocus, isTrue);
  });

  testWidgets('a cell of a table part of the card: its grid takes the '
      'keyboard on the row and the column; a row it has not — UNKNOWN_PATH', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: AppRoutes.catalogItem('production.bom', bomId),
    );
    final card = app.catalogItem;
    expect(
      await _focus(app, _bom, 'data.materials[0].qty'),
      ScreenFocusCode.focused,
    );
    final grid = card.tables.grid;
    expect(grid.tableName, 'materials');
    expect(grid.hasFocus, isTrue);
    expect(grid.currentCell.$1, 0);
    expect(grid.currentColumn, startsWith('Норма'));
    expect(
      await _focus(app, _bom, 'data.materials[3].qty'),
      ScreenFocusCode.unknownPath,
    );
    expect(
      await _focus(app, _bom, 'data.materials[0].nope'),
      ScreenFocusCode.unknownPath,
    );
    // The other table part: its tab opens.
    expect(await _focus(app, _bom, 'data.waste'), ScreenFocusCode.focused);
    expect(card.tables.grid.tableName, 'waste');
    expect(card.tables.grid.hasFocus, isTrue);
  });

  testWidgets('the card of a field closed after the module read it: CLOSED', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc()..onValue('doc.get', invoiceJson()),
      location: '/documents/$invoiceId',
    );
    await app.documentForm.field('counterparty').openItem();
    final card = app.screen.cardOf('counterparty');
    expect(card, isShown);
    expect(await _focus(app, _alpha, 'data.edrpou'), ScreenFocusCode.focused);
    await card.keys.escape();
    expect(card.exists, isFalse);
    expect(await _focus(app, _alpha, 'data.edrpou'), ScreenFocusCode.closed);
    // The form under it uses its own path again.
    expect(
      await _focus(
        app,
        const ScreenEditTarget(
          kind: 'document',
          type: 'trade.sales_invoice',
          id: invoiceId,
        ),
        'warehouse',
      ),
      ScreenFocusCode.focused,
    );
    expect(app.documentForm.field('warehouse').hasFocus, isTrue);
  });
}
