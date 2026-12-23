// Tests the actions that modules put beside places of the document form («Дії
// біля місця»): beside the rejection of a save (in its banner) and beside
// «Провести». The client knows nothing about the module: it declares the places
// and gives each action a copy of what is there. Without a module nothing is
// drawn, and a module that throws does not break the form. The module here is
// «Тестова панель» (test/support/test_panel_module.dart).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/app_shell/shell_slots.dart';
import 'package:oblik/shell/place_actions/place_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../shell/place_actions/place_actions_harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/livr_meta.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

final _refusal = RpcException(
  code: RpcErrorCode.validation,
  message: 'Документ не може бути проведений',
  data: {
    'kind': 'VALIDATION',
    'messages': [
      {'field': 'goods[0].qty', 'message': 'Недостатньо залишку: є 1,000'},
      {'field': 'warehouse', 'message': 'Склад закрито для відвантаження'},
      {'field': '', 'message': 'Період закрито для документів продажу'},
    ],
  },
);

FakeRpc _rpc({JsonMap? doc, bool refuse = true}) {
  final rpc = standardRpc()
    ..onValue('doc.get', doc ?? invoiceJson())
    ..onValue('doc.new', invoiceJson(id: null))
    ..on('doc.recalculate', (p) => recalcInvoice(asJsonMap(p['doc'])));
  if (refuse) rpc.onError('doc.save', _refusal);
  return rpc;
}

Future<TestApp> _open(
  WidgetTester tester, {
  List<ClientModule>? modules,
  JsonMap? doc,
  bool isNew = false,
  Size window = const Size(1600, 1000),
}) {
  testPlaceRuns.clear();
  return pumpApp(
    tester,
    _rpc(doc: doc),
    location: isNew
        ? '/documents/new/trade.sales_invoice'
        : '/documents/$invoiceId',
    modules: modules ?? withTestPanel(),
    window: window,
  );
}

/// «Провести і закрити» refused: the banner of the error.
Future<DocumentFormHarness> _refused(TestApp app) async {
  final form = app.documentForm;
  await form.postButton.tap();
  await form.settle();
  expect(form.errorNote, isShown);
  return form;
}

PlaceActionsHarness _beside(Harness at) => at.first(PlaceActionsHarness.kind);

void main() {
  testWidgets('without a module beside the places nothing is drawn: no '
      'button in the banner of the refusal, none beside «Провести», no entry '
      'of «⋮»', (tester) async {
    final app = await _open(tester, modules: clientModules);
    final form = await _refused(app);
    expect(form.has(PlaceActionsHarness.kind), isFalse);
    expect([
      for (final id in app.screen.semanticsIds)
        if (id.startsWith('action:place-')) id,
    ], isEmpty);
    // The keys of the places do nothing: the form and its error remain, and
    // there is no snack bar.
    await form.keys.ctrlShift(LogicalKeyboardKey.f8);
    await form.keys.alt(LogicalKeyboardKey.enter);
    expect(form.errorNote.message, 'Документ не може бути проведений');
    expect(app.screen.has(SnackHarness.kind), isFalse);
    final menu = await form.openMore();
    expect(menu.labels.where((l) => l.contains('(тест)')), isEmpty);
  });

  testWidgets('the same form with and without a module beside the places: '
      'the same buttons of the title bar', (tester) async {
    final without = (await _open(
      tester,
      modules: withTestPanel(places: false),
    )).documentForm.toolbarLabels;
    final app = await _open(tester);
    expect(app.documentForm.toolbarLabels, without);
  });

  testWidgets('beside the refusal: the button of the module with its key; '
      'Ctrl+Shift+F8 runs it with a copy of the refusal', (tester) async {
    final app = await _open(tester);
    final form = await _refused(app);
    final place = _beside(form.errorNote);
    expect(place.labels, ['Пояснити відмову (тест) (Ctrl+Shift+F8)']);
    expect(place.button('refusal', 'explain'), isShown);

    await form.keys.ctrlShift(LogicalKeyboardKey.f8);
    expect(app.shell.docks.shownDock, 'test_panel');
    final refusal = testPlaceRuns.single as RefusalPlace;
    expect(refusal.object, PlaceObjectKind.document);
    expect(refusal.type, 'trade.sales_invoice');
    expect(refusal.id, invoiceId);
    expect(refusal.method, 'doc.save');
    expect(refusal.posting, isTrue);
    expect(refusal.local, isFalse);
    expect(refusal.code, RpcErrorCode.validation);
    expect(refusal.kind, 'VALIDATION');
    expect(refusal.message, 'Документ не може бути проведений');
    expect(
      [for (final f in refusal.fields) f.path],
      ['goods[0].qty', 'warehouse', null],
    );
    expect(refusal.fields.first.message, 'Недостатньо залишку: є 1,000');
    // A copy for reading: the module cannot change what the form shows.
    expect(
      () => refusal.fields.add(const RefusalField(message: 'ще')),
      throwsUnsupportedError,
    );
    // What a module sends to its service.
    expect(testPanelText.text, contains('"method":"doc.save"'));
    expect(testPanelText.text, contains('"field":"goods[0].qty"'));
  });

  testWidgets('the button beside the refusal runs the same action; a refusal '
      'the form found itself says so', (tester) async {
    testPlaceRuns.clear();
    // An invoice without a counterparty: the rules of the type refuse to post
    // it without the server (document_client_validation_test.dart).
    final doc = invoiceJson();
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', [
        for (final t in documentTypes) withDocumentLivr(t),
      ])
      ..onValue('doc.get', {
        ...doc,
        'header': {...asJsonMap(doc['header'])}
          ..remove('counterparty')
          ..remove(r'counterparty$'),
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      modules: withTestPanel(),
    );
    final form = app.documentForm;
    await form.post();
    expect(rpc.count('doc.save'), 0);
    await _beside(form.errorNote).button('refusal', 'explain').tap();
    final refusal = testPlaceRuns.single as RefusalPlace;
    expect(refusal.local, isTrue);
    expect(refusal.method, 'doc.save');
    expect(refusal.fields.map((f) => f.path), contains('counterparty'));
  });

  testWidgets('beside «Провести»: the icon right after it, Alt+Enter '
      'from a field runs it with a copy of the state', (tester) async {
    final app = await _open(tester, isNew: true);
    final form = app.documentForm;
    final place = _beside(form.page);
    expect(place.labels, ['Перевірити перед проведенням (тест) (Alt+Enter)']);
    final icon = place.button('post', 'review');
    expect(icon.rect.left, greaterThan(form.postButton.rect.right));

    await form.field('comment').enterText('Перевірка');
    await form.keys.alt(LogicalKeyboardKey.enter);
    expect(app.shell.docks.shownDock, 'test_panel');
    final post = testPlaceRuns.single as PostPlace;
    expect(post.type, 'trade.sales_invoice');
    expect(post.posted, isFalse);
    expect(post.unsaved, isTrue);
    expect(post.isNew, isTrue);
    expect(post.deletionMark, isFalse);
    // The form carried on: the comment is still there, and nothing was saved.
    expect(form.field('comment').text, 'Перевірка');
  });

  // The cell must not take Alt+Enter for Enter, which would commit the value,
  // move on and never run the action.
  testWidgets('Alt+Enter from a cell being typed in: the value is '
      'committed, the action beside «Провести» runs once', (tester) async {
    final app = await _open(tester);
    final form = app.documentForm;
    final goods = form.table('goods');
    await goods.select(0, 'Кількість');
    await goods.edit();
    await goods.editor.enterText('7');
    await form.keys.alt(LogicalKeyboardKey.enter);
    expect(testPlaceRuns, hasLength(1));
    expect((testPlaceRuns.single as PostPlace).unsaved, isTrue);
    expect(goods.isEditing, isFalse);
    expect(goods.cell(0, 'Кількість').text, '7,000');
    expect(goods.currentCell, (0, goods.columnIndex('Кількість')));
  });

  testWidgets('Alt+Enter from a cell out of its edit runs the action beside '
      '«Провести»; no edit of the cell begins', (tester) async {
    final app = await _open(tester);
    final goods = app.documentForm.table('goods');
    await goods.select(0, 'Кількість');
    await app.documentForm.keys.alt(LogicalKeyboardKey.enter);
    expect(testPlaceRuns, hasLength(1));
    expect(goods.isEditing, isFalse);
  });

  testWidgets('the copy is of the moment of the press: a date typed into a '
      'saved document and not committed yet, then Alt+Enter — the '
      'module hears the document changed', (tester) async {
    final app = await _open(tester);
    final form = app.documentForm;
    await form.field('date').enterText('221225');
    await form.keys.alt(LogicalKeyboardKey.enter);
    final post = testPlaceRuns.single as PostPlace;
    expect(post.isNew, isFalse);
    expect(post.unsaved, isTrue);
  });

  testWidgets('the module decides where its action is offered: none beside '
      '«Провести» of a posted document', (tester) async {
    final app = await _open(tester, doc: invoiceJson(status: 'POSTED'));
    final form = app.documentForm;
    expect(form.has(PlaceActionsHarness.kind), isFalse);
    final menu = await form.openMore();
    expect(menu.labels.where((l) => l.contains('(тест)')), isEmpty);
  });

  testWidgets('a phone: the action beside «Провести» is an entry of «⋮», '
      'the bar keeps its buttons', (tester) async {
    final app = await _open(tester, isNew: true, window: const Size(390, 844));
    final form = app.documentForm;
    expect(form.page.has(PlaceActionsHarness.kind), isFalse);
    final menu = await form.openMore();
    expect(
      menu.labels,
      contains(startsWith('Перевірити перед проведенням (тест)')),
    );
  });

  group('a module that fails does not break the form', () {
    final broken = ClientModule(
      'broken',
      label: 'Зламаний модуль',
      contributes: [
        refusalPlace.add(
          PlaceAction(
            id: 'bad_shown',
            label: 'Не показується',
            icon: Icons.error_outline,
            shown: (_) => throw StateError('shown failed'),
            run: (_) {},
          ),
        ),
        refusalPlace.add(
          PlaceAction(
            id: 'bad_run',
            label: 'Не виконується',
            icon: Icons.error_outline,
            run: (_) => throw StateError('run failed'),
          ),
        ),
      ],
    );

    testWidgets('an exception of `shown` hides its action, one of `run` '
        'says «не вдалася»; both are reported', (tester) async {
      final app = await _open(tester, modules: [...clientModules, broken]);
      final form = await _refused(app);
      expect(tester.takeException(), isA<StateError>());
      final place = _beside(form.errorNote);
      expect(place.hasButton('refusal', 'bad_shown'), isFalse);
      // The next one has the key of the place.
      expect(place.labels, ['Не виконується (Ctrl+Shift+F8)']);

      await form.keys.ctrlShift(LogicalKeyboardKey.f8);
      expect(tester.takeException(), isA<StateError>());
      expect(
        app.screen.first(SnackHarness.kind).message,
        startsWith('Дія «Не виконується» не вдалася'),
      );
      // The form is whole: its error, its buttons, its keys.
      expect(form.errorNote.message, 'Документ не може бути проведений');
      await form.nextError();
      expect(form.table('goods').hasFocus, isTrue);
    });

    testWidgets('a face that fails gives the plain icon', (tester) async {
      final app = await _open(
        tester,
        isNew: true,
        modules: [
          ...clientModules,
          ClientModule(
            'broken',
            label: 'Зламаний модуль',
            contributes: [
              postPlace.add(
                PlaceAction(
                  id: 'bad_face',
                  label: 'Без обличчя',
                  icon: Icons.fact_check_outlined,
                  mark: ShellMark((_, _) => throw StateError('face failed')),
                  run: (_) {},
                ),
              ),
            ],
          ),
        ],
      );
      expect(tester.takeException(), isA<StateError>());
      final icon = _beside(app.documentForm.page).button('post', 'bad_face');
      expect(icon, isShown);
      expect(icon.tooltip, 'Без обличчя (Alt+Enter)');
    });
  });

  test('the start refuses actions of a place with one id or a wrong id', () {
    PlaceAction<RefusalPlace> action(String id) =>
        PlaceAction(id: id, label: id, icon: Icons.help, run: (_) {});
    for (final ids in [
      ['explain', 'explain'],
      ['Explain'],
    ]) {
      expect(
        () => PlaceContributions.check(
          ActiveModules([
            ClientModule(
              'm',
              label: 'm',
              contributes: [for (final id in ids) refusalPlace.add(action(id))],
            ),
          ]),
        ),
        throwsStateError,
      );
    }
  });
}
