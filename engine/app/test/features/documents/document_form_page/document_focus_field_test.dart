// A module moves the keyboard into a field of the open document form («Курсор у
// поле відкритої форми»): through the screen context
// (`ScreenContextReader.focusField`), by the path the form gives in the copy of
// a rejection, the way «Наступна помилка» (F8) leads to a place: a header
// field, a cell (its tab, its row; a phone expands the card of the row) or
// «Коментар». A form closed since the module read it returns `CLOSED`, a form
// under a card opened from its field returns `OTHER_FORM`, and nothing throws.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/screen_edits.dart';
import 'package:oblik/shell/screen_context.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

FakeRpc _rpc() => standardRpc()
  ..onValue('doc.get', invoiceJson())
  ..on('doc.recalculate', (p) => recalcInvoice(asJsonMap(p['doc'])))
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('choice.links.calculate', {
    'changes': <Object?>[],
    'notices': <Object?>[],
  })
  ..on(
    'catalog.get',
    (p) => [...counterparties, ...items].firstWhere((i) => i['id'] == p['id']),
  );

const _invoice = ScreenEditTarget(
  kind: 'document',
  type: 'trade.sales_invoice',
  id: invoiceId,
);

Future<TestApp> _open(
  WidgetTester tester, {
  Size window = const Size(1600, 1000),
  bool panel = false,
}) => pumpApp(
  tester,
  _rpc(),
  location: '/documents/$invoiceId',
  window: window,
  modules: panel ? withTestPanel() : null,
);

/// Calls [ScreenContextReader.focusField], then pumps the frames it asked for.
Future<ScreenFocusCode> _focus(
  TestApp app,
  String path, {
  ScreenEditTarget target = _invoice,
}) async {
  final code = app.container
      .read(screenContextProvider)
      .focusField(target, path);
  await app.screen.settle();
  return code;
}

void main() {
  testWidgets('a header field: the keyboard in it, also by the path with '
      'the envelope of the header', (tester) async {
    final app = await _open(tester);
    final form = app.documentForm;
    expect(await _focus(app, 'counterparty'), ScreenFocusCode.focused);
    expect(form.field('counterparty').hasFocus, isTrue);
    expect(await _focus(app, 'header.warehouse'), ScreenFocusCode.focused);
    expect(form.field('warehouse').hasFocus, isTrue);
    expect(form.field('counterparty').hasFocus, isFalse);
  });

  testWidgets('a cell: the grid of its table part takes the keyboard on the '
      'row and the column; a pointer of the server leads the same way', (
    tester,
  ) async {
    final app = await _open(tester);
    final form = app.documentForm;
    expect(await _focus(app, 'goods[0].qty'), ScreenFocusCode.focused);
    final goods = form.table('goods');
    expect(goods.hasFocus, isTrue);
    expect(goods.currentCell.$1, 0);
    expect(goods.currentColumn, startsWith('Кількість'));

    expect(await _focus(app, 'counterparty'), ScreenFocusCode.focused);
    expect(await _focus(app, '/tables/goods/0/price'), ScreenFocusCode.focused);
    expect(form.table('goods').hasFocus, isTrue);
    expect(form.table('goods').currentColumn, startsWith('Ціна'));
  });

  testWidgets('a table part on another tab: the tab opens and its grid takes '
      'the keyboard', (tester) async {
    final app = await _open(tester);
    final form = app.documentForm;
    expect(form.table().tableName, 'goods');
    expect(await _focus(app, 'services'), ScreenFocusCode.focused);
    expect(form.table('services').hasFocus, isTrue);
  });

  testWidgets('«Коментар» under the table parts', (tester) async {
    final app = await _open(tester);
    expect(await _focus(app, 'comment'), ScreenFocusCode.focused);
    expect(app.documentForm.comment.hasFocus, isTrue);
  });

  testWidgets('a path the form does not have: UNKNOWN_PATH, the keyboard '
      'stays where it was', (tester) async {
    final app = await _open(tester);
    final form = app.documentForm;
    expect(await _focus(app, 'warehouse'), ScreenFocusCode.focused);
    for (final path in [
      'nope',
      'goods[5].qty',
      'goods[0].nope',
      'payments[0].amount',
      'data.edrpou',
      '',
    ]) {
      expect(
        await _focus(app, path),
        ScreenFocusCode.unknownPath,
        reason: path,
      );
    }
    expect(form.field('warehouse').hasFocus, isTrue);
  });

  testWidgets('a card opened from the field over the form: OTHER_FORM for '
      'the form, the card takes its own path', (tester) async {
    final app = await _open(tester);
    await app.documentForm.field('counterparty').openItem();
    final card = app.screen.cardOf('counterparty');
    expect(card, isShown);
    expect(await _focus(app, 'counterparty'), ScreenFocusCode.otherForm);
    expect(
      await _focus(
        app,
        'data.edrpou',
        target: const ScreenEditTarget(
          kind: 'catalogItem',
          type: 'counterparty',
          id: alphaId,
        ),
      ),
      ScreenFocusCode.focused,
    );
    expect(card.form.field('edrpou').hasFocus, isTrue);
  });

  testWidgets('the form closed after the module read it: CLOSED, nothing '
      'throws', (tester) async {
    final app = await _open(tester);
    app.router.go('/catalogs/counterparty');
    await app.screen.settle();
    expect(app.location, '/catalogs/counterparty');
    expect(await _focus(app, 'counterparty'), ScreenFocusCode.closed);
    expect(await _focus(app, 'goods[0].qty'), ScreenFocusCode.closed);
  });

  testWidgets('another document on the screen is not the target: CLOSED', (
    tester,
  ) async {
    final app = await _open(tester);
    expect(
      await _focus(
        app,
        'counterparty',
        target: const ScreenEditTarget(
          kind: 'document',
          type: 'trade.sales_invoice',
          id: draftId,
        ),
      ),
      ScreenFocusCode.closed,
    );
  });

  testWidgets('a phone: a cell expands the card of its row with the keyboard '
      'in it', (tester) async {
    final app = await _open(tester, window: WindowSize.phone);
    expect(await _focus(app, 'goods[0].qty'), ScreenFocusCode.focused);
    final goods = app.documentForm.table('goods');
    expect(goods.showsCards, isTrue);
    expect(goods.expandedRow, 0);
    expect(goods.hasFocus, isTrue);
    expect(goods.currentColumn, startsWith('Кількість'));
  });

  testWidgets('from the panel of a module: the button there puts the '
      'keyboard into the field of the form beside it', (tester) async {
    final app = await _open(tester, panel: true);
    testPanelText.text = 'warehouse';
    await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, '');
    expect(app.shell.docks.panelHasFocus, isTrue);
    await app.screen
        .byKey(ButtonHarness.kind, const Key('test-panel-focus'))
        .tap();
    expect(testPanelResult, 'FOCUSED');
    expect(app.documentForm.field('warehouse').hasFocus, isTrue);
    expect(app.shell.docks.panelHasFocus, isFalse);
  });
}
