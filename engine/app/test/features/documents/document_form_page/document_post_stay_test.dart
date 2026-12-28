// Tests the single main button «Провести ▾». Its main part runs «Провести і
// закрити» (Ctrl+Enter) or, with «Після проведення лишатися в документі»
// (Налаштування → Інтерфейс), «Провести», which keeps the form open (also
// Ctrl+Enter); its menu names both variants, the main one in bold, and
// «Записати» (Ctrl+S). «Провести» keeps the document open (accountants usually
// want to check everything): Ctrl+Shift+Enter or the menu entry posts and keeps
// the form. «Документ проведено», the status and « *» follow, the postings
// panel opens on what the posting made, and the keyboard stays where it was. A
// type that is not posted has «Записати і закрити ▾» with «Записати» in its
// menu. A phone has the same single button.
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// The posted layout stored collapsed: «Провести» opens it.
const _collapsed = {'f': 0.3, 'c': true};

FakeRpc _rpc({
  String status = 'DRAFT',
  List<JsonMap> warnings = const [],
  bool postable = true,
  String? postHint,
}) => standardRpc()
  ..onValue('meta.documentTypes', [
    for (final t in documentTypes)
      t['code'] == 'trade.sales_invoice' && !postable
          ? {...t, 'postable': false}
          : t['code'] == 'trade.sales_invoice' && postHint != null
          ? {
              ...t,
              'actions': [
                for (final a in serverDocumentActions())
                  a['id'] == 'post' ? {...a, 'hint': postHint} : a,
              ],
            }
          : t,
  ])
  ..onValue('ui.prefs.get', {'split.docForm.bottom': _collapsed})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('doc.new', invoiceJson(id: null))
  ..onValue('doc.get', invoiceJson(status: status))
  ..on('doc.recalculate', (p) => recalcInvoice(asJsonMap(p['doc'])))
  ..onValue('doc.movements.get', movementsJson)
  ..onValue('links.get', relatedJson)
  ..on('doc.save', (p) {
    final doc = recalcInvoice(asJsonMap(p['doc']));
    final number = doc['number']?.toString() ?? '';
    return {
      ...doc,
      'id': invoiceId,
      'number': number.isEmpty ? 'РН-000013' : number,
      'version': ((doc['version'] as int?) ?? 0) + 1,
      'status': p['post'] == true ? 'POSTED' : 'DRAFT',
      if (p['post'] == true) 'warnings': warnings,
    };
  });

Map<String, String> _store({bool stay = false}) => {
  'session.period': '2026-03',
  'ui.pref.split.docForm.bottom': '{"f":0.3,"c":true}',
  if (stay) 'ui.stayAfterPost': 'true',
};

Future<TestApp> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  bool stay = false,
  String location = '/documents/$invoiceId',
  Size window = const Size(1600, 1000),
}) => pumpApp(
  tester,
  rpc,
  location: location,
  store: _store(stay: stay),
  window: window,
);

void main() {
  testWidgets('a draft: one filled «Провести ▾» that posts and closes '
      '(Ctrl+Enter); its menu — «Провести і закрити» in bold, «Провести» '
      '(Ctrl+Shift+Enter), «Записати» (Ctrl+S); «⋮» repeats none', (
    tester,
  ) async {
    final app = await _open(tester, _rpc());
    final form = app.documentForm;
    expect(form.toolbarLabels, ['Провести', 'Ще: Провести, Записати']);
    expect(form.mainButton.look, ButtonLook.filled);
    expect(form.postButton.label, 'Провести');
    expect(form.postButton.tooltip, 'Провести і закрити (Ctrl+Enter)');
    final menu = await form.openMainMenu();
    expect(menu.labels, [
      'Провести і закрити Ctrl+Enter',
      'Провести Ctrl+Shift+Enter',
      'Записати Ctrl+S',
    ]);
    // The variant that the main part runs has its own entry.
    expect(menu.item(const Key('action-post-entry')), isShown);
    await menu.keys.escape();
    final more = await form.openMore();
    expect(more.labels, isNot(contains(startsWith('Записати'))));
    expect(more.labels, isNot(contains(startsWith('Провести'))));
    await more.keys.escape();
    // The panel of a draft offers the same «Провести», with its shortcut.
    expect(form.panels.postButton.label, 'Провести (Ctrl+Shift+Enter)');
  });

  // The server's hint for `post` is «Записати рухи документа (Ctrl+Enter)»
  // (meta/actions.rs). The variants have their own shortcuts here, so that key
  // is not repeated: the tooltip names the variant with its shortcut, then the
  // hint. Neither the button nor the Ctrl+Shift+Enter «Провести» shows
  // «Записати рухи документа (Ctrl+Enter)» alone.
  for (final stay in [false, true]) {
    testWidgets('the hint of the server without its key, '
        '${stay ? 'with' : 'without'} the setting', (tester) async {
      const hint = 'Записати рухи документа (Ctrl+Enter)';
      final app = await _open(tester, _rpc(postHint: hint), stay: stay);
      expect(
        app.documentForm.mainButton.tooltip,
        stay
            ? 'Провести (Ctrl+Enter). Записати рухи документа'
            : 'Провести і закрити (Ctrl+Enter). Записати рухи документа',
      );
    });
  }

  testWidgets('the main part posts and closes, as Ctrl+Enter', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    await app.documentForm.postButton.tap();
    expect(rpc.lastParams('doc.save')['post'], isTrue);
    expect(app.documentForm, isNotShown);
    expect(app.screen.snack.message, 'Документ проведено');
  });

  testWidgets('«Записати» of the menu saves and keeps the form', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final form = app.documentForm;
    await form.comment.focus();
    await form.comment.enterText('Записати');
    await form.saveFromMenu();
    expect(rpc.lastParams('doc.save')['post'], isFalse);
    expect(app.screen.snack.message, 'Документ записано');
    expect(form, isShown);
    expect(form.status.label, 'Чернетка');
    expect(form.isDirty, isFalse);
  });

  testWidgets('the menu without the mouse: Tab onto «▾», Enter, ↓ onto an '
      'entry, Enter', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final form = app.documentForm;
    await form.mainButton.arrow.focus();
    await form.keys.enter();
    final menu = MenuHarness(tester);
    expect(menu.isOpen, isTrue);
    await form.keys.arrowDown();
    await form.keys.arrowDown();
    expect(menu.item(const Key('action-postStay')).hasFocus, isTrue);
    await form.keys.enter();
    expect(rpc.lastParams('doc.save')['post'], isTrue);
    expect(form, isShown);
    expect(form.status.label, 'Проведено');
    // The keyboard is back on the button the menu was chosen from.
    expect(form.mainButton.main.hasFocus, isTrue);
  });

  testWidgets('Esc in the menu opened from the keyboard closes the menu '
      'only: the form stays, the keyboard on «▾»', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final form = app.documentForm;
    await form.mainButton.arrow.focus();
    await form.keys.enter();
    final menu = MenuHarness(tester);
    expect(menu.isOpen, isTrue);
    await form.keys.arrowDown();
    await form.keys.escape();
    expect(menu.isOpen, isFalse);
    expect(form, isShown);
    expect(form.mainButton.arrow.hasFocus, isTrue);
    expect(rpc.count('doc.save'), 0);
  });

  testWidgets('Ctrl+Shift+Enter posts and keeps the form: «Документ '
      'проведено», the status, the postings panel opened on the entries, the '
      'keyboard in its field', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final form = app.documentForm;
    expect(form.split.isCollapsed, isFalse, reason: 'a draft has its own');
    await form.comment.focus();
    await form.comment.enterText('Перевірити');
    expect(form.isDirty, isTrue);
    await form.postAndStay();
    expect(rpc.lastParams('doc.save')['post'], isTrue);
    expect(app.location, AppRoutes.document(invoiceId));
    expect(app.screen.snack.message, 'Документ проведено');
    expect(form, isShown);
    expect(form.status.label, 'Проведено');
    expect(form.isDirty, isFalse);
    // The posted layout was stored collapsed: posting opens it.
    expect(form.split.id, 'docForm.bottom');
    expect(form.split.isCollapsed, isFalse);
    expect(rpc.lastParams('doc.movements.get'), {'id': invoiceId});
    expect(form.panels.content, showsText('ТОВ «Альфа» / Договір № 5'));
    expect(form.comment.hasFocus, isTrue);
  });

  testWidgets('«Провести» of the menu does the same; another «Провести» '
      'after an edit re-posts', (tester) async {
    final rpc = _rpc();
    final app = await _open(tester, rpc);
    final form = app.documentForm;
    await form.postStayFromMenu();
    expect(form, isShown);
    expect(form.status.label, 'Проведено');
    expect(form.split.isCollapsed, isFalse);
    await form.comment.focus();
    await form.comment.enterText('Друга редакція');
    await form.postStayFromMenu();
    expect(rpc.count('doc.save'), 2);
    final sent = asJsonMap(rpc.lastParams('doc.save')['doc']);
    expect(sent['comment'], 'Друга редакція');
    expect(rpc.lastParams('doc.save')['post'], isTrue);
    expect(form, isShown);
  });

  testWidgets('a tab that is not the result of posting (the related '
      'documents) gives way to the entries', (tester) async {
    final app = await _open(tester, _rpc());
    final form = app.documentForm;
    await form.openPanel('related');
    await form.postAndStay();
    expect(form.panels.tabs.selectedLabel, startsWith('Дт/Кт'));
  });

  testWidgets('the warnings of the posted document are in the snack bar of '
      'a form that stays', (tester) async {
    const limit = 'Використано 94,14 % ліміту доходу 3 групи';
    final app = await _open(
      tester,
      _rpc(
        warnings: [
          {'field': 'amount', 'message': limit},
        ],
      ),
    );
    await app.documentForm.postAndStay();
    expect(
      app.screen.snack.message,
      'Документ проведено з попередженням: $limit',
    );
    expect(app.documentForm, isShown);
  });

  // A post that the server rejects stays in the form with its errors, whichever
  // key requested it, with the keyboard on the place of the first error.
  testWidgets('a post the server refuses keeps the form with its errors: '
      'the banner, the cell, the focus there; no «Документ проведено»', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onError(
        'doc.save',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Документ не може бути проведений',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {
                'field': 'goods[0].qty',
                'message': 'Недостатньо залишку: є 1,000',
              },
            ],
          },
        ),
      );
    final app = await _open(tester, rpc);
    final form = app.documentForm;
    await form.comment.focus();
    await form.postAndStay();
    expect(rpc.lastParams('doc.save')['post'], isTrue);
    expect(form, isShown);
    expect(form.status.label, 'Чернетка');
    expect(form.banner.message, 'Документ не може бути проведений');
    final goods = form.table('goods');
    expect(goods.cellError(0, 'Кількість'), 'Недостатньо залишку: є 1,000');
    expect(goods.hasFocus, isTrue);
    expect(app.screen, hidesText('Документ проведено'));
  });

  testWidgets('a new document: Ctrl+Shift+Enter gives it its address, the '
      'form there shows the postings and keeps the keyboard', (tester) async {
    final rpc = _rpc();
    final app = await _open(
      tester,
      rpc,
      location: AppRoutes.newDocument('trade.sales_invoice'),
    );
    await app.documentForm.comment.focus();
    await app.documentForm.postAndStay();
    expect(app.location, AppRoutes.document(invoiceId));
    final form = app.documentForm;
    expect(form.status.label, 'Проведено');
    expect(form.split.isCollapsed, isFalse);
    expect(form.panels.content, showsText('ТОВ «Альфа» / Договір № 5'));
    expect(form.comment.hasFocus, isTrue);
  });

  testWidgets('Ctrl+Enter still posts and closes', (tester) async {
    final app = await _open(tester, _rpc());
    await app.documentForm.post();
    expect(app.documentForm, isNotShown);
    expect(app.screen.snack.message, 'Документ проведено');
  });

  group('«Після проведення лишатися в документі»', () {
    testWidgets('the main part of «Провести ▾» keeps the form, as Ctrl+Enter '
        'does; «Провести і закрити», without a key, is an entry of its menu', (
      tester,
    ) async {
      final rpc = _rpc();
      final app = await _open(tester, rpc, stay: true);
      final form = app.documentForm;
      expect(form.toolbarLabels, [
        'Провести',
        'Ще: Провести і закрити, Записати',
      ]);
      expect(form.postStayButton.look, ButtonLook.filled);
      expect(form.postStayButton.tooltip, 'Провести (Ctrl+Enter)');
      expect(form.postButton, isNotShown);
      expect(form.panels.postButton.label, 'Провести (Ctrl+Enter)');
      final menu = await form.openMainMenu();
      expect(menu.labels, [
        'Провести і закрити',
        'Провести Ctrl+Enter',
        'Записати Ctrl+S',
      ]);
      expect(menu.item(const Key('action-postStay-entry')), isShown);
      await menu.keys.escape();
      await form.post();
      expect(form, isShown);
      expect(form.status.label, 'Проведено');
      expect(form.split.isCollapsed, isFalse);
      // Ctrl+Shift+Enter keeps its meaning
      await form.comment.focus();
      await form.comment.enterText('Ще раз');
      await form.postAndStay();
      expect(rpc.count('doc.save'), 2);
      expect(form, isShown);
      // The main part keeps the form too.
      await form.comment.enterText('Утретє');
      await form.postStayButton.tap();
      expect(rpc.count('doc.save'), 3);
      expect(form, isShown);
      // «⋮» does not repeat the menu
      final more = await form.openMore();
      expect(more.labels, isNot(contains(startsWith('Провести'))));
      await more.keys.escape();
      // The menu → «Провести і закрити».
      await (await form.mainEntry('post')).tap();
      expect(app.documentForm, isNotShown);
    });
  });

  group('a type that is not posted', () {
    testWidgets('«Записати і закрити ▾» (Ctrl+Enter) with «Записати» in its '
        'menu; Ctrl+Shift+Enter saves and keeps the form', (tester) async {
      final rpc = _rpc(postable: false);
      final app = await _open(tester, rpc);
      final form = app.documentForm;
      expect(form.toolbarLabels, ['Записати і закрити', 'Ще: Записати']);
      // A saved document with no changes: nothing is left to do, so the button
      // is not filled.
      expect(form.mainButton.look, ButtonLook.outlined);
      expect(form.mainButton.tooltip, 'Записати і закрити (Ctrl+Enter)');
      final menu = await form.openMainMenu();
      expect(menu.labels, ['Записати Ctrl+S']);
      await menu.keys.escape();
      await form.comment.focus();
      await form.comment.enterText('Чернетка');
      expect(form.mainButton.look, ButtonLook.filled);
      await form.postAndStay();
      expect(rpc.lastParams('doc.save')['post'], isFalse);
      expect(app.screen.snack.message, 'Документ записано');
      expect(form, isShown);
      expect(form.comment.hasFocus, isTrue);
      final more = await form.openMore();
      expect(more.labels, isNot(contains(startsWith('Записати'))));
      await more.keys.escape();
      await form.comment.enterText('Ще');
      await form.saveFromMenu();
      expect(rpc.count('doc.save'), 2);
      expect(form, isShown);
      await form.post();
      expect(app.documentForm, isNotShown);
    });

    testWidgets('a saved document is «Записано»', (tester) async {
      final saved = await _open(tester, _rpc(postable: false));
      expect(saved.documentForm.status.label, 'Записано');
    });

    testWidgets('a new document is a draft until it is saved', (tester) async {
      final app = await _open(
        tester,
        _rpc(postable: false),
        location: '/documents/new/trade.sales_invoice',
      );
      final form = app.documentForm;
      expect(form.status.label, 'Чернетка');
      await form.comment.focus();
      await form.comment.enterText('Рахунок');
      await form.postAndStay();
      expect(form.status.label, 'Записано');
    });

    testWidgets('the main part saves and closes', (tester) async {
      final rpc = _rpc(postable: false);
      final app = await _open(tester, rpc);
      await app.documentForm.mainButton.tap();
      expect(rpc.lastParams('doc.save')['post'], isFalse);
      expect(app.documentForm, isNotShown);
    });

    testWidgets('with the setting Ctrl+Enter saves and keeps the form; '
        '«Записати і закрити ▾» has no key', (tester) async {
      final rpc = _rpc(postable: false);
      final app = await _open(tester, rpc, stay: true);
      final form = app.documentForm;
      // With no shortcut to name, there is no tooltip besides the label.
      expect(form.mainButton.tooltip, isNull);
      await form.comment.focus();
      await form.comment.enterText('Чернетка');
      await form.post();
      expect(rpc.lastParams('doc.save')['post'], isFalse);
      expect(form, isShown);
      await form.mainButton.tap();
      expect(app.documentForm, isNotShown);
    });
  });

  group('a phone', () {
    testWidgets('the same one «Провести ▾»; «Провести» of its menu keeps the '
        'form', (tester) async {
      final app = await _open(tester, _rpc(), window: WindowSize.phone);
      final form = app.documentForm;
      expect(form.toolbarLabels.first, 'Провести');
      expect(form.mainButton.look, ButtonLook.filled);
      final menu = await form.openMainMenu();
      expect(menu.labels, [
        startsWith('Провести і закрити'),
        startsWith('Провести'),
        startsWith('Записати'),
      ]);
      await menu.choose(const Key('action-postStay'));
      expect(form, isShown);
      expect(form.status.label, 'Проведено');
    });

    testWidgets('with the setting the main part keeps the form, «Провести і '
        'закрити» is the entry', (tester) async {
      final app = await _open(
        tester,
        _rpc(),
        stay: true,
        window: WindowSize.phone,
      );
      final form = app.documentForm;
      expect(form.postStayButton, isShown);
      expect(form.postButton, isNotShown);
      final menu = await form.openMainMenu();
      expect(menu.item(const Key('action-post')), isShown);
    });
  });
}
