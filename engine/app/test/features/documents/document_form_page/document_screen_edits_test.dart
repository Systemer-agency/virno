// Tests the changes that a module puts into the open form of a document («Зміни
// у відкритій формі», the client half) through the screen context
// (`ScreenContextReader.applyEdits`), as if the user typed them: the same
// recalculation with the changed paths, the choice filter of a reference and
// the sums of the rows. All the changes apply or none; the changed fields are
// marked until the save; «Повернути, як було» and Ctrl+Z restore the form
// exactly; nothing is saved or posted.
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show Key;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/screen_edits.dart';
import 'package:oblik/shell/screen_context.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

const _contractAlpha = '0192f000-0000-7000-8000-00000000c0a1';
const _contractBeta = '0192f000-0000-7000-8000-00000000c0b1';

/// A contract of «Альфа» marked for deletion: the recalculation keeps it
/// without a warning, but the field's picker does not offer it.
const _contractAlphaOld = '0192f000-0000-7000-8000-00000000c0a2';

/// The contracts: the id → (counterparty, name).
const _contracts = {
  _contractAlpha: (alphaId, 'Договір № 1 з «Альфою»'),
  _contractBeta: (betaId, 'Договір № 7 з «Бетою»'),
  _contractAlphaOld: (alphaId, 'Договір № 0 з «Альфою» (старий)'),
};

/// `catalog.list` of contracts with the choice filter of the «Договір» field:
/// the contracts of the form's counterparty, none marked for deletion.
JsonMap _contractList(JsonMap params) {
  final choice = asJsonMap(params['choice']);
  final cp = asJsonMap(choice['values'])['counterparty'];
  return page([
    for (final MapEntry(:key, :value) in _contracts.entries)
      if (value.$1 == cp && key != _contractAlphaOld)
        {'id': key, 'code': key.substring(30), 'name': value.$2, 'data': {}},
  ]);
}

/// The sales invoice of the fixtures with «Договір» after «Контрагент».
final _meta = <String, Object?>{
  ...salesInvoiceMeta,
  'fields': [
    ...asJsonList(salesInvoiceMeta['fields']),
    {
      'name': 'contract',
      'label': 'Договір',
      'kind': 'REF',
      'refType': 'contract',
    },
  ],
};

/// The part of the server's `doc.recalculate` that the test needs: the sums of
/// the rows and the totals ([recalcInvoice]); a contract of another
/// counterparty is cleared when the counterparty changed (a link) and warned
/// about otherwise (its choice filter); and the names of the references.
JsonMap _recalc(JsonMap params) {
  final doc = recalcInvoice(asJsonMap(params['doc']));
  final changed = asJsonList(params['changed']).map((p) => '$p').toSet();
  final header = asJsonMap(doc['header']);
  final cp = header['counterparty'];
  final contract = _contracts[header['contract']];
  final warnings = <JsonMap>[];
  final notices = <JsonMap>[];
  if (contract != null && contract.$1 != cp) {
    if (changed.contains('counterparty')) {
      header
        ..['contract'] = null
        ..[r'contract$'] = null;
      notices.add({
        'field': 'contract',
        'message': 'Поле «Договір» очищено: договір іншого контрагента',
      });
    } else {
      warnings.add({
        'field': 'contract',
        'message': 'Поле «Договір»: договір іншого контрагента',
      });
    }
  }
  if (_contracts[header['contract']] case final c?) {
    header[r'contract$'] = c.$2;
  }
  if (cp == betaId) header[r'counterparty$'] = 'ТОВ «Бета»';
  for (final r in asJsonList(asJsonMap(doc['tables'])['goods'])) {
    final row = asJsonMap(r);
    for (final i in items) {
      if (i['id'] == row['item']) row[r'item$'] = i['name'];
    }
  }
  doc['header'] = header;
  return {
    ...doc,
    if (warnings.isNotEmpty) 'warnings': warnings,
    if (notices.isNotEmpty) 'choiceNotices': notices,
  };
}

FakeRpc _rpc({String status = 'DRAFT'}) {
  final rpc = standardRpc()
    ..onValue('meta.documentTypes', [_meta, ...documentTypes.skip(1)])
    ..onValue('doc.get', {
      ...invoiceJson(status: status),
      'header': {...asJsonMap(invoiceJson()['header']), 'contract': null},
    })
    ..on('doc.recalculate', _recalc);
  final lists = rpc.handlerOf('catalog.list')!;
  return rpc..on(
    'catalog.list',
    (p) => switch (p['type']) {
      'contract' => _contractList(p),
      // «Бета» of the shared fixtures is marked for deletion; here it is a
      // counterparty in use (the picker offers it)
      'counterparty' => page([
        for (final c in counterparties) {...c, 'deletionMark': false},
      ]),
      _ => lists(p),
    },
  );
}

Future<(TestApp, DocumentFormHarness, FakeRpc)> _open(
  WidgetTester tester, {
  String status = 'DRAFT',
  bool panel = false,
}) async {
  final rpc = _rpc(status: status);
  if (panel) testPanelText.clear();
  final app = await pumpApp(
    tester,
    rpc,
    location: '/documents/$invoiceId',
    modules: panel ? withTestPanel() : null,
  );
  return (app, app.documentForm, rpc);
}

/// Ctrl+Shift+L moves the keyboard to «Тестова панель», as to the panel of the
/// assistant, and the editor of the form steps aside as it is.
Future<void> _toPanel(TestApp app) async {
  await app.shell.docks.keyThenType(LogicalKeyboardKey.keyL, '');
  await app.tester.pumpAndSettle();
}

ScreenContextReader _screen(TestApp app) =>
    app.container.read(screenContextProvider);

ScreenObject _object(TestApp app) => _screen(app).read().object!;

/// The changes for the form in its current state.
ScreenEdits _edits(
  TestApp app,
  List<ScreenEdit> edits, {
  String? id = invoiceId,
  String? stamp,
}) => ScreenEdits(
  target: ScreenEditTarget(
    kind: 'document',
    type: 'trade.sales_invoice',
    id: id,
  ),
  stamp: stamp ?? _object(app).stamp!,
  edits: edits,
  by: 'Помічник',
);

Future<ScreenEditResult> _apply(TestApp app, ScreenEdits edits) async {
  final result = await _screen(app).applyEdits(edits);
  await app.tester.pumpAndSettle();
  return result;
}

/// What the form holds, byte for byte, and whether it is changed.
String _state(TestApp app) {
  final o = _object(app);
  return '${jsonEncode(o.body)} unsaved=${o.unsaved}';
}

void main() {
  testWidgets('a contract of the same counterparty goes into the field as '
      'if chosen: named by the server, marked, the form changed and not '
      'saved, the strip with «Повернути, як було»', (tester) async {
    final (app, form, rpc) = await _open(tester);
    expect(form.isDirty, isFalse);
    final result = await _apply(
      app,
      _edits(app, [const ScreenEdit.set('contract', _contractAlpha)]),
    );
    expect(result.code, ScreenEditCode.applied, reason: '$result');
    expect(result.applied, ['contract']);
    expect(result.message, 'Помічник заповнив 1 поле');
    // It makes the same call as a typed value does: the path is in `changed`.
    expect(rpc.lastParams('doc.recalculate')['changed'], contains('contract'));
    expect(form.field('contract').text, 'Договір № 1 з «Альфою»');
    expect(form.markedFields(['counterparty', 'contract']), ['contract']);
    expect(form.isDirty, isTrue);
    expect(_object(app).unsaved, isTrue);
    expect(form.assistedNote.message, 'Помічник заповнив 1 поле');
    expect(rpc.count('doc.save'), 0);
    // The stamp of the changed form no longer matches the one that was read.
    expect(_object(app).stamp, isNot('v3'));
  });

  testWidgets('a contract of another counterparty is refused with the words '
      'of the server, and so is the whole set: the form stays as it was', (
    tester,
  ) async {
    final (app, form, _) = await _open(tester);
    final before = _state(app);
    final result = await _apply(
      app,
      _edits(app, [
        const ScreenEdit.set('goods[0].qty', '5'),
        const ScreenEdit.set('contract', _contractBeta),
      ]),
    );
    expect(result.code, ScreenEditCode.referenceFiltered);
    expect(result.refusals.single.path, 'contract');
    expect(
      result.refusals.single.message,
      'Поле «Договір»: договір іншого контрагента',
    );
    expect(_state(app), before);
    expect(form.isDirty, isFalse);
    expect(form.field('contract').text, isEmpty);
    expect(form.assistedNote.exists, isFalse);
  });

  testWidgets('a contract the recalculation keeps silently and the picker '
      'of the field does not offer is refused: the same query of the choice '
      'as the picker, on the form the server answered', (tester) async {
    final (app, form, rpc) = await _open(tester);
    final before = _state(app);
    final result = await _apply(
      app,
      _edits(app, [const ScreenEdit.set('contract', _contractAlphaOld)]),
    );
    expect(result.code, ScreenEditCode.referenceFiltered, reason: '$result');
    expect(
      result.refusals.single.message,
      'Значення поля «Договір» не підходить за умовами вибору',
    );
    expect(_state(app), before);
    final asked = rpc.lastParams('catalog.list');
    expect(asked['type'], 'contract');
    expect(asked['around'], _contractAlphaOld);
    final choice = asJsonMap(asked['choice']);
    expect(choice['form'], 'document:trade.sales_invoice');
    expect(choice['field'], 'contract');
    expect(asJsonMap(choice['values'])['counterparty'], alphaId);
    expect(form.field('contract').text, isEmpty);
  });

  testWidgets('another counterparty with its own contract: the link of the '
      'server keeps the contract that fits the new counterparty', (
    tester,
  ) async {
    final (app, form, _) = await _open(tester);
    final result = await _apply(
      app,
      _edits(app, [
        const ScreenEdit.set('counterparty', betaId),
        const ScreenEdit.set('contract', _contractBeta),
      ]),
    );
    expect(result.code, ScreenEditCode.applied, reason: '$result');
    expect(form.field('counterparty').text, 'ТОВ «Бета»');
    expect(form.field('contract').text, 'Договір № 7 з «Бетою»');
    expect(form.assistedNote.message, 'Помічник заповнив 2 поля');
  });

  testWidgets('the form changed by the person after it was read: «змінився», '
      'nothing put over what they typed — also in a form already changed', (
    tester,
  ) async {
    final (app, form, _) = await _open(tester);
    final stamp = _object(app).stamp!;
    await form.comment.enterText('Набрала людина');
    await tester.pumpAndSettle();
    final first = await _apply(
      app,
      _edits(app, [
        const ScreenEdit.set('contract', _contractAlpha),
      ], stamp: stamp),
    );
    expect(first.code, ScreenEditCode.changed);
    expect(form.field('contract').text, isEmpty);
    // Read again in the changed form, then typed further: still «змінився».
    final again = _object(app).stamp!;
    await form.comment.enterText('Набрала людина ще');
    await tester.pumpAndSettle();
    expect(_object(app).stamp, isNot(again));
    final second = await _apply(
      app,
      _edits(app, [
        const ScreenEdit.set('contract', _contractAlpha),
      ], stamp: again),
    );
    expect(second.code, ScreenEditCode.changed);
    expect(form.comment.text, 'Набрала людина ще');
  });

  testWidgets('«Повернути, як було» brings the body back byte for byte; '
      'Ctrl+Z out of a text field does the same', (tester) async {
    final (app, form, _) = await _open(tester);
    final before = _state(app);
    final stamp = _object(app).stamp;
    final total = form.total('total');
    List<ScreenEdit> edits() => [
      const ScreenEdit.set('contract', _contractAlpha),
      const ScreenEdit.set('goods[0].qty', '3'),
      ScreenEdit.addRow('goods', {'item': itemTableId, 'qty': '1'}),
      const ScreenEdit.set('comment', 'Заповнено за договором'),
    ];
    expect(
      (await _apply(app, _edits(app, edits()))).code,
      ScreenEditCode.applied,
    );
    expect(_state(app), isNot(before));
    expect(form.assistedNote.message, 'Помічник заповнив 5 полів');
    await form.assistedUndoButton.tap();
    await tester.pumpAndSettle();
    expect(_state(app), before);
    expect(_object(app).stamp, stamp);
    expect(form.isDirty, isFalse);
    expect(form.total('total'), total);
    expect(form.assistedNote.exists, isFalse);
    expect(form.markedFields(['contract', 'comment']), isEmpty);

    // Again, and Ctrl+Z on the grid (not a text field).
    expect(
      (await _apply(app, _edits(app, edits()))).code,
      ScreenEditCode.applied,
    );
    await form.table('goods').select(0, 'Кількість');
    await form.keys.ctrl(LogicalKeyboardKey.keyZ);
    await tester.pumpAndSettle();
    expect(_state(app), before);
  });

  testWidgets(
    'Ctrl+Z in the field the module filled and the cursor was put '
    'into, nothing typed in it: «Повернути, як було» for the whole set; '
    '⌘Z on a Mac',
    (tester) async {
      final (app, form, _) = await _open(tester);
      final before = _state(app);
      expect(
        (await _apply(
          app,
          _edits(app, [
            const ScreenEdit.set('contract', _contractAlpha),
            const ScreenEdit.set('comment', 'Заповнено за договором'),
          ]),
        )).code,
        ScreenEditCode.applied,
      );
      // The panel puts the cursor into the field, its text selected.
      expect(
        _screen(app).focusField(
          const ScreenEditTarget(
            kind: 'document',
            type: 'trade.sales_invoice',
            id: invoiceId,
          ),
          'contract',
        ),
        ScreenFocusCode.focused,
      );
      await tester.pumpAndSettle();
      expect(app.screen.focusedFieldName, 'contract');
      await form.keys.primary(LogicalKeyboardKey.keyZ);
      await tester.pumpAndSettle();
      expect(_state(app), before);
      expect(form.assistedNote.exists, isFalse);
      expect(form.field('contract').text, isEmpty);
      expect(app.screen.focusedFieldName, 'contract');

      // Ctrl+Z does the same from «Коментар», a plain text field.
      await _apply(
        app,
        _edits(app, [const ScreenEdit.set('comment', 'Заповнено')]),
      );
      await form.comment.focus();
      await form.keys.primary(LogicalKeyboardKey.keyZ);
      await tester.pumpAndSettle();
      expect(_state(app), before);
      expect(form.comment.text, isEmpty);
    },
    variant: TargetPlatformVariant({
      TargetPlatform.linux,
      TargetPlatform.macOS,
    }),
  );

  testWidgets('Ctrl+Z in a field typed into after the change is the field\'s '
      'own: only the typing is undone, the change of the module stays', (
    tester,
  ) async {
    final (app, form, _) = await _open(tester);
    await _apply(
      app,
      _edits(app, [
        const ScreenEdit.set('contract', _contractAlpha),
        const ScreenEdit.set('comment', 'Від помічника'),
      ]),
    );
    final applied = _state(app);
    await form.comment.focus();
    // A text field adds a value to its undo history after a pause.
    await tester.pump(const Duration(seconds: 1));
    await app.shell.keys.typeAtCaret('!');
    expect(form.comment.text, 'Від помічника!');
    await tester.pump(const Duration(seconds: 1));
    await form.keys.ctrl(LogicalKeyboardKey.keyZ);
    await tester.pumpAndSettle();
    expect(form.comment.text, 'Від помічника');
    expect(_object(app).body!['comment'], 'Від помічника');
    expect(asJsonMap(_object(app).body!['header'])['contract'], _contractAlpha);
    expect(form.field('contract').text, 'Договір № 1 з «Альфою»');
    expect(_state(app), applied);

    // A search typed into the reference field that the module filled: Ctrl+Z is
    // the field's own here too, and the value stays.
    await form.field('contract').focus();
    await app.shell.keys.typeText('Дог');
    await tester.pump(const Duration(seconds: 1));
    await form.keys.ctrl(LogicalKeyboardKey.keyZ);
    await tester.pumpAndSettle();
    expect(asJsonMap(_object(app).body!['header'])['contract'], _contractAlpha);
  });

  testWidgets('an edit of the person after the change takes «Повернути» away '
      'and keeps the marks until the save; the save clears them', (
    tester,
  ) async {
    final (app, form, rpc) = await _open(tester);
    rpc.on('doc.save', (p) => {...asJsonMap(p['doc']), 'version': 4});
    await _apply(
      app,
      _edits(app, [const ScreenEdit.set('contract', _contractAlpha)]),
    );
    await form.comment.commitText('Своє');
    await tester.pumpAndSettle();
    expect(form.assistedNote.exists, isFalse);
    expect(form.markedFields(['contract']), ['contract']);
    final unsaved = _object(app).stamp;
    expect(unsaved, startsWith('v3-'));
    await form.save();
    await tester.pumpAndSettle();
    expect(form.markedFields(['contract']), isEmpty);
    // Saved: the stamp is that of the new version, and the old one no longer
    // applies.
    expect(_object(app).stamp, 'v4');
    expect(
      (await _apply(
        app,
        _edits(app, [const ScreenEdit.set('comment', 'Ще')], stamp: unsaved),
      )).code,
      ScreenEditCode.changed,
    );
  });

  testWidgets('a posted document is refused whole', (tester) async {
    final (app, form, rpc) = await _open(tester, status: 'POSTED');
    final before = _state(app);
    final result = await _apply(
      app,
      _edits(app, [const ScreenEdit.set('contract', _contractAlpha)]),
    );
    expect(result.code, ScreenEditCode.notEditable);
    expect(result.message, startsWith('Документ проведено'));
    expect(_state(app), before);
    expect(rpc.count('doc.recalculate'), 0);
  });

  testWidgets('a row added: the server sums it, the totals follow, its cells '
      'are marked', (tester) async {
    final (app, form, _) = await _open(tester);
    // 2 × 600 + 20 % ПДВ
    expect(_spaced(form.total('total')), '1 440,00');
    final result = await _apply(
      app,
      _edits(app, [
        ScreenEdit.addRow('goods', {
          'item': itemTableId,
          'qty': '1',
          'price': '100.00',
        }),
      ]),
    );
    expect(result.code, ScreenEditCode.applied, reason: '$result');
    expect(result.applied, ['goods[1].item', 'goods[1].qty', 'goods[1].price']);
    final goods = form.table('goods');
    expect(goods.rowCount, 2);
    expect(goods.cell(1, 'Номенклатура').text, 'Стіл письмовий');
    // (1 200 + 100) + 20 %
    expect(_spaced(form.total('total')), '1 560,00');
    expect((await goods.marksOf(1, 'Кількість')).assisted, isTrue);
    expect((await goods.marksOf(0, 'Кількість')).assisted, isFalse);
  });

  testWidgets('unknown paths, a calculated field, a removed row, a value of '
      'the wrong shape: every one refused and listed, nothing changes', (
    tester,
  ) async {
    final (app, _, rpc) = await _open(tester);
    final before = _state(app);
    final result = await _apply(
      app,
      _edits(app, [
        const ScreenEdit.set('discount', '5'),
        const ScreenEdit.set('goods[5].qty', '1'),
        const ScreenEdit.set('goods[0].amount', '1.00'),
        ScreenEdit.removeRow('goods', 0),
        const ScreenEdit.set('warehouse', {'id': warehouseId}),
      ]),
    );
    expect(
      [for (final r in result.refusals) r.code],
      [
        ScreenEditCode.unknownPath,
        ScreenEditCode.unknownPath,
        ScreenEditCode.readOnlyField,
        ScreenEditCode.rowDeleteUnsupported,
        ScreenEditCode.invalidValue,
      ],
    );
    expect(result.code, ScreenEditCode.unknownPath);
    expect(_state(app), before);
    expect(rpc.count('doc.recalculate'), 0);
  });

  testWidgets('changes for another document or with the JSON of a service', (
    tester,
  ) async {
    final (app, form, _) = await _open(tester);
    final other = await _apply(
      app,
      _edits(app, const [
        ScreenEdit.set('contract', _contractAlpha),
      ], id: paymentId),
    );
    expect(other.code, ScreenEditCode.otherForm);
    final json = await _apply(
      app,
      ScreenEdits.fromJson({
        'target': {
          'kind': 'document',
          'type': 'trade.sales_invoice',
          'id': invoiceId,
        },
        'stamp': _object(app).stamp,
        'by': 'Помічник',
        'edits': [
          {'path': 'header.contract', 'value': _contractAlpha},
          {
            'op': 'ADD_ROW',
            'path': 'goods',
            'value': {'item': itemChairId, 'qty': '1', 'price': '600.0000'},
          },
        ],
      }),
    );
    expect(json.code, ScreenEditCode.applied, reason: '$json');
    expect(json.toJson()['status'], 'APPLIED');
    expect(form.field('contract').text, 'Договір № 1 з «Альфою»');
  });

  testWidgets('a field being typed and stepped aside for the panel: the '
      'change of the same field is refused, the typed text stays the '
      'person\'s', (tester) async {
    final (app, form, _) = await _open(tester, panel: true);
    await form.comment.focus();
    await app.shell.keys.typeText('Своє');
    await _toPanel(app);
    expect(app.shell.docks.panelHasFocus, isTrue);
    final result = await _apply(
      app,
      _edits(app, [const ScreenEdit.set('comment', 'Від помічника')]),
    );
    expect(result.code, ScreenEditCode.changed, reason: '$result');
    expect(result.message, contains('«Коментар»'));
    await app.shell.keys.escape();
    await app.shell.keys.typeAtCaret('!');
    await app.shell.keys.tab();
    await tester.pumpAndSettle();
    expect(_object(app).body!['comment'], 'Своє!');
  });

  testWidgets('a reference field with a search being typed: the change of '
      'that field is refused whole, the search stays the person\'s', (
    tester,
  ) async {
    final (app, form, _) = await _open(tester, panel: true);
    final before = _state(app);
    await form.field('contract').focus();
    await app.shell.keys.typeText('Дог');
    await _toPanel(app);
    expect(app.shell.docks.panelHasFocus, isTrue);
    final result = await _apply(
      app,
      _edits(app, [
        const ScreenEdit.set('comment', 'Від помічника'),
        const ScreenEdit.set('contract', _contractAlpha),
      ]),
    );
    expect(result.code, ScreenEditCode.changed, reason: '$result');
    expect(
      result.message,
      'У полі «Договір» ще набирають — завершіть набір і запитайте ще раз',
    );
    expect(_state(app), before);
    await app.shell.keys.escape();
    await tester.pumpAndSettle();
    expect(form.field('contract').text, 'Дог');

    // The same happens with the focus still in the field (no panel in between).
    final again = await _apply(
      app,
      _edits(app, [const ScreenEdit.set('contract', _contractAlpha)]),
    );
    expect(again.code, ScreenEditCode.changed, reason: '$again');
    expect(form.field('contract').text, 'Дог');
    expect(_state(app), before);
  });

  testWidgets('a search typed into a reference field and the button of the '
      'panel pressed with the mouse: the same refusal', (tester) async {
    final (app, form, _) = await _open(tester, panel: true);
    final before = _state(app);
    testPanelText.text = jsonEncode({
      'edits': [
        {'path': 'contract', 'value': _contractAlpha},
      ],
    });
    // The panel is open beside the form, and the keyboard is back in the form.
    await _toPanel(app);
    await app.shell.keys.escape();
    await tester.pumpAndSettle();
    await form.field('contract').tap();
    await app.shell.keys.typeText('Дог');
    await app.screen
        .byKey(ButtonHarness.kind, const Key('test-panel-apply'))
        .tap();
    await tester.pumpAndSettle();
    expect(testPanelResult, contains('"CHANGED"'));
    expect(testPanelResult, contains('У полі «Договір» ще набирають'));
    expect(_state(app), before);
    expect(form.field('contract').text, 'Дог');
  });

  testWidgets('a cell being typed and stepped aside for the panel: the '
      'change of the same cell is refused, another cell goes in', (
    tester,
  ) async {
    final (app, form, _) = await _open(tester, panel: true);
    final goods = form.table('goods');
    await goods.select(0, 'Кількість');
    await app.shell.keys.typeKeys('7');
    expect(goods.isEditing, isTrue);
    await _toPanel(app);
    final same = await _apply(
      app,
      _edits(app, [const ScreenEdit.set('goods[0].qty', '3')]),
    );
    expect(same.code, ScreenEditCode.changed, reason: '$same');
    final other = await _apply(
      app,
      _edits(app, [const ScreenEdit.set('comment', 'Від помічника')]),
    );
    expect(other.code, ScreenEditCode.applied, reason: '$other');
    await app.shell.keys.escape();
    await app.shell.keys.enter();
    await tester.pumpAndSettle();
    final rows = asJsonList(asJsonMap(_object(app).body!['tables'])['goods']);
    expect('${asJsonMap(rows.first)['qty']}', startsWith('7'));
    expect(_object(app).body!['comment'], 'Від помічника');
  });

  testWidgets('a field with the focus and nothing typed in it shows the value '
      'put into it, and typing goes on from that value', (tester) async {
    final (app, form, _) = await _open(tester, panel: true);
    await form.comment.focus();
    await _toPanel(app);
    final result = await _apply(
      app,
      _edits(app, [const ScreenEdit.set('comment', 'Від помічника')]),
    );
    expect(result.code, ScreenEditCode.applied, reason: '$result');
    expect(form.comment.text, 'Від помічника');
    await app.shell.keys.escape();
    expect(form.comment.text, 'Від помічника');
    await app.shell.keys.typeAtCaret('!');
    await app.shell.keys.tab();
    await tester.pumpAndSettle();
    expect(_object(app).body!['comment'], 'Від помічника!');
  });

  test('the stamp: the same values in any order of the keys give the same '
      'stamp; a name or a total beside them does not change it', () {
    final a = {
      'version': 3,
      'header': {'b': 1, 'a': 'x', r'a$': 'Назва'},
      'totals': {'total': '1'},
    };
    final b = {
      'header': {'a': 'x', 'b': 1},
      'totals': {'total': '2'},
      'version': 3,
    };
    expect(screenStamp(a, unsaved: true), screenStamp(b, unsaved: true));
    expect(screenStamp(a, unsaved: false), 'v3');
    expect(
      screenStamp({
        ...a,
        'header': {'a': 'y', 'b': 1},
      }, unsaved: true),
      isNot(screenStamp(a, unsaved: true)),
    );
  });
}

/// A number as shown, with plain spaces between its groups.
String _spaced(String text) => text.replaceAll(RegExp(r'\s'), ' ');
