// Tests leaving a document with unsaved changes.
//
// * The side menu, Ctrl+K and Alt+digit replace the route stack with
//   `context.go`, which never runs the form's `PopScope`, so the document
//   routes also ask through `GoRoute.onExit`, as «←» does; otherwise a typed
//   document would vanish without a question.
// * «Закрити документ?» offers «Записати і закрити» (BAS: Так / Ні /
//   Скасувати).
// * Esc on a selected grid cell (no edit open) closes the form.
// * The number and date of the document stay visible however many buttons the
//   toolbar has.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc({String status = 'DRAFT'}) => standardRpc()
  ..onValue('doc.get', invoiceJson(status: status))
  ..onValue('doc.list', page([]))
  ..onValue('doc.movements.get', movementsJson);

const _ask = 'Закрити документ?';

Future<DocumentFormHarness> _open(TestApp app, String location) async {
  unawaited(app.router.push<Object?>(location));
  await app.screen.settle();
  return app.harness(DocumentFormHarness.kind);
}

Future<void> _makeDirty(DocumentFormHarness form) =>
    form.comment.enterText('Уточнити ціну');

void main() {
  group('a changed document asks before any route change', () {
    testWidgets('the side menu: «Продовжити редагування» keeps the form', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents');
      final form = await _open(app, '/documents/$invoiceId');
      await _makeDirty(form);

      await app.shell.openSection('main');
      expect(form.leaveDialog.title, _ask);
      expect(app.location, '/documents/$invoiceId');

      await form.leaveDialog.stay();
      expect(app.location, '/documents/$invoiceId');
      expect(form.comment.text, 'Уточнити ціну');
      expect(rpc.count('doc.save'), 0);

      // When asked again, «Закрити без запису» lets the menu navigation
      // proceed.
      await app.shell.openSection('main');
      await form.leaveDialog.discard();
      expect(app.location, '/');
      expect(app.screen, hidesText(_ask));
      expect(rpc.count('doc.save'), 0);
    });

    testWidgets('`go` (Ctrl+K, Alt+digit) on a new document asks too', (
      tester,
    ) async {
      final rpc = _rpc()..onValue('doc.new', invoiceJson(id: null));
      final app = await pumpApp(tester, rpc, location: '/documents');
      final form = await _open(app, '/documents/new/trade.sales_invoice');
      await _makeDirty(form);

      app.router.go('/catalogs');
      await app.screen.settle();
      expect(form.leaveDialog.title, _ask);
      expect(app.location, '/documents/new/trade.sales_invoice');
      await app.screen.keys.escape(); // = stay
      expect(app.screen, hidesText(_ask));
      expect(app.location, '/documents/new/trade.sales_invoice');
    });

    testWidgets('«Записати і закрити» saves, then the menu goes on', (
      tester,
    ) async {
      final rpc = _rpc()..onValue('doc.save', invoiceJson());
      final app = await pumpApp(tester, rpc, location: '/documents');
      final form = await _open(app, '/documents/$invoiceId');
      await _makeDirty(form);

      await app.shell.openSection('main');
      await form.leaveDialog.saveAndClose();
      expect(rpc.count('doc.save'), 1);
      expect(
        asJsonMap(rpc.lastParams('doc.save')['doc'])['comment'],
        'Уточнити ціну',
      );
      expect(app.location, '/');
    });

    testWidgets('a failed save keeps the form open', (tester) async {
      final rpc = _rpc()
        ..onError(
          'doc.save',
          const RpcException(
            code: RpcErrorCode.businessRule,
            message: 'Не заповнено «Склад»',
          ),
        );
      final app = await pumpApp(tester, rpc, location: '/documents');
      final form = await _open(app, '/documents/$invoiceId');
      await _makeDirty(form);

      app.router.go('/catalogs');
      await app.screen.settle();
      await form.leaveDialog.saveAndClose();
      expect(rpc.count('doc.save'), 1);
      expect(app.location, '/documents/$invoiceId');
      expect(form.comment.text, 'Уточнити ціну');
    });

    testWidgets(
      'an address typed while «Закрити документ?» of Esc is open waits for its answer: the question does not stay over the next page',
      (tester) async {
        final rpc = _rpc();
        final app = await pumpApp(tester, rpc, location: '/documents');
        final form = await _open(app, '/documents/$invoiceId');
        await _makeDirty(form);

        await app.screen.keys.escape();
        expect(form.leaveDialog.title, _ask);
        await app.typeAddress('/catalogs');
        // The form is still there under the single question.
        expect(app.location, '/documents/$invoiceId');
        expect(app.screen, showsText(_ask));
        await form.leaveDialog.stay();
        expect(app.location, '/documents/$invoiceId');
        expect(app.screen, hidesText(_ask));
        expect(form.comment.text, 'Уточнити ціну');

        // «Закрити без запису»: the typed address, not the journal of Esc.
        await app.screen.keys.escape();
        await app.typeAddress('/catalogs');
        await form.leaveDialog.discard();
        expect(app.location, '/catalogs');
        expect(app.screen, hidesText(_ask));
        expect(rpc.count('doc.save'), 0);
      },
    );

    testWidgets('a second navigation while the question of the first one is '
        'open asks nothing more; its address wins', (tester) async {
      final rpc = _rpc()..onValue('doc.save', invoiceJson());
      final app = await pumpApp(tester, rpc, location: '/documents');
      final form = await _open(app, '/documents/$invoiceId');
      await _makeDirty(form);

      await app.shell.openSection('main');
      expect(form.leaveDialog.title, _ask);
      await app.typeAddress('/catalogs');
      expect(app.screen, showsText(_ask));
      await form.leaveDialog.saveAndClose();
      expect(rpc.count('doc.save'), 1);
      expect(app.location, '/catalogs');
      expect(app.screen, hidesText(_ask));
    });

    testWidgets('a clean document leaves at once', (tester) async {
      final app = await pumpApp(tester, _rpc(), location: '/documents');
      await _open(app, '/documents/$invoiceId');
      await app.shell.openSection('main');
      expect(app.screen, hidesText(_ask));
      expect(app.location, '/');
    });
  });

  testWidgets('a navigation a card below cancels: the form still closes and '
      'asks again', (tester) async {
    final rpc = _rpc()
      ..on(
        'catalog.get',
        (p) => counterparties.firstWhere((c) => c['id'] == p['id']),
      )
      ..onValue('ui.prefs.get', const <String, Object?>{})
      ..on('ui.prefs.set', (_) => null)
      ..on(
        'choice.links.calculate',
        (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
      );
    final card = '/catalogs/counterparty/$alphaId';
    final app = await pumpApp(tester, rpc, location: '/catalogs/counterparty');
    unawaited(app.router.push<Object?>(card));
    await app.screen.settle();
    await app.catalogItem
        .field('iban')
        .enterText('UA903052992990004149123456789');
    final form = await _open(app, '/documents/$invoiceId');
    await _makeDirty(form);

    app.router.go('/');
    await app.screen.settle();
    // The form agrees («Закрити без запису»), the card below keeps its
    // changes («Продовжити редагування»): the navigation is cancelled.
    await form.leaveDialog.discard();
    await app.screen.unsavedDialog(prefix: 'catalog-leave').stay();
    expect(app.location, '/documents/$invoiceId');

    await form.backButton.tap();
    expect(form.leaveDialog.title, _ask);
    await form.leaveDialog.discard();
    expect(app.location, card);
  });

  group('«←» and Esc', () {
    testWidgets('«←»: one question, «Закрити без запису» returns once', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc, location: '/documents');
      final form = await _open(app, '/documents/$invoiceId');
      await _makeDirty(form);

      expect(form.backButton.tooltip, 'Назад (Esc)');
      await form.backButton.tap();
      expect(form.leaveDialog.title, _ask);
      expect(form.leaveDialog.saveButton.label, 'Записати і закрити');
      await form.leaveDialog.discard();
      // The route's onExit does not ask a second time.
      expect(app.screen, hidesText(_ask));
      expect(app.location, '/documents');
    });

    testWidgets('«←» then «Записати і закрити» saves and returns', (
      tester,
    ) async {
      final rpc = _rpc()..onValue('doc.save', invoiceJson());
      final app = await pumpApp(tester, rpc, location: '/documents');
      final form = await _open(app, '/documents/$invoiceId');
      await _makeDirty(form);

      await form.backButton.tap();
      await form.leaveDialog.saveAndClose();
      expect(rpc.count('doc.save'), 1);
      expect(app.screen, hidesText(_ask));
      expect(app.location, '/documents');
    });

    testWidgets('a clean document: «←» returns without a question', (
      tester,
    ) async {
      final app = await pumpApp(tester, _rpc(), location: '/documents');
      final form = await _open(app, '/documents/$invoiceId');
      await form.backButton.tap();
      expect(app.screen, hidesText(_ask));
      expect(app.location, '/documents');
    });

    testWidgets('Esc on a selected grid cell closes the form', (tester) async {
      final app = await pumpApp(tester, _rpc(), location: '/documents');
      final form = await _open(app, '/documents/$invoiceId');
      final goods = form.table('goods');
      expect(goods.cell(0, 'Кількість').text, '2,000');
      await goods.select(0, 'Кількість');
      expect(goods.editor, isNotShown);

      await goods.keys.escape();
      expect(app.location, '/documents');
    });

    testWidgets('Esc that carries a control character (GTK: «\\x1b») does not '
        'open a cell editor', (tester) async {
      final app = await pumpApp(tester, _rpc(), location: '/documents');
      final form = await _open(app, '/documents/$invoiceId');
      final goods = form.table('goods');
      await goods.select(0, 'Кількість');
      await goods.keys.down(LogicalKeyboardKey.escape, character: '\u001b');
      await goods.keys.up(LogicalKeyboardKey.escape);
      await app.screen.settle();
      expect(goods.editor, isNotShown);
      expect(app.location, '/documents');
    });

    testWidgets('Esc in a cell editor cancels it; the next Esc closes', (
      tester,
    ) async {
      final app = await pumpApp(tester, _rpc(), location: '/documents');
      final form = await _open(app, '/documents/$invoiceId');
      final goods = form.table('goods');
      await goods.select(0, 'Кількість');
      await goods.edit();
      expect(goods.editor, isShown);

      await goods.keys.escape();
      expect(goods.editor, isNotShown);
      expect(app.location, '/documents/$invoiceId');

      await goods.keys.escape();
      expect(app.location, '/documents');
    });

    testWidgets('a changed row: Esc on the grid asks to save', (tester) async {
      final app = await pumpApp(tester, _rpc(), location: '/documents');
      final form = await _open(app, '/documents/$invoiceId');
      final goods = form.table('goods');
      await goods.select(0, 'Кількість');
      await goods.edit();
      await goods.editor.enterText('3');
      await goods.enter();
      expect(goods.editor, isNotShown);

      await goods.keys.escape();
      expect(form.leaveDialog.title, _ask);
      expect(app.location, '/documents/$invoiceId');
    });
  });

  testWidgets('the number and date have a line of their own', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(status: 'POSTED'),
      location: '/documents',
    );
    // 1440 wide: five buttons in the toolbar of a posted document.
    tester.view.physicalSize = const Size(1440, 900);
    await app.screen.settle();
    final form = await _open(app, '/documents/$invoiceId');
    expect(app.screen, showsText('Реалізація товарів і послуг'));
    // A separate Text under the kind, so that the ellipsis of a long kind
    // cannot swallow it (the width with real fonts is checked with Playwright).
    expect(app.screen, showsText('РН-000012 від 15.03.2026'));
    expect(form.titleText.value, 'Реалізація товарів і послуг');
    expect(form.subtitleText.value, 'РН-000012 від 15.03.2026');
    final kind = form.titleText.rect;
    final number = form.subtitleText.rect;
    expect(number.top, greaterThanOrEqualTo(kind.bottom));
  });
}
