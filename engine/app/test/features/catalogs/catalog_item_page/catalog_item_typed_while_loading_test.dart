// Tests what is typed while a catalog card opens («жодна набрана літера не
// губиться»): the card loads its type, then the new item from `catalog.new`;
// until then there is no field. The spinners of the page keep what is typed
// (`TypedWhileLoading`) for the field the card focuses itself, «Назва».
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _list = '/catalogs/counterparty';
const _new = '/catalogs/counterparty/new';

/// `catalog.new` answers when [gate] opens.
FakeRpc _rpc(Completer<void> gate) => standardRpc()
  ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
  ..on('catalog.new', (_) async {
    await gate.future;
    return {
      'item': {
        'name': '',
        'parent': null,
        'isGroup': false,
        'data': {'kind': 'LEGAL', 'vatPayer': false},
      },
    };
  })
  ..on('catalog.get', (p) async {
    await gate.future;
    return counterparties.firstWhere((c) => c['id'] == p['id']);
  });

Future<void> _open(Completer<void> gate, TestApp app) async {
  gate.complete();
  HarnessSettle.reset();
  await app.screen.settle();
}

void main() {
  testWidgets('Ins in the list and a name at once: the new card has it', (
    tester,
  ) async {
    final gate = Completer<void>();
    final app = await pumpApp(tester, _rpc(gate), location: _list);
    HarnessSettle.framesOnly();
    await app.catalogList.create();
    expect(app.location, _new);
    await app.screen.keys.typeKeys('Бета');
    await _open(gate, app);
    final card = app.catalogItem;
    expect(card.name.hasFocus, isTrue);
    expect(card.name.text, 'Бета');
    expect(card.isDirty, isTrue);
  });

  testWidgets('a card by its address (the type and the item load one after '
      'the other): the typed goes to the end of «Назва», where the caret of '
      'the field is', (tester) async {
    final gate = Completer<void>();
    final app = await pumpApp(tester, _rpc(gate), location: _list);
    HarnessSettle.framesOnly();
    app.router.go('$_list/$alphaId');
    await app.screen.settle();
    await app.screen.keys.typeKeys(' плюс');
    await _open(gate, app);
    final card = app.catalogItem;
    expect(card.name.hasFocus, isTrue);
    expect(card.name.text, 'ТОВ «Альфа» плюс');
  });

  testWidgets('Ins and the name with no frame between: the new card has it', (
    tester,
  ) async {
    final gate = Completer<void>();
    final app = await pumpApp(tester, _rpc(gate), location: _list);
    HarnessSettle.framesOnly();
    await app.catalogList.keys.send(LogicalKeyboardKey.insert);
    await app.screen.keys.typeKeys('Бета', settle: false);
    await app.screen.settle();
    expect(app.location, _new);
    await _open(gate, app);
    expect(app.catalogItem.name.text, 'Бета');
  });

  testWidgets('Esc while the card loads closes it; the typed goes nowhere', (
    tester,
  ) async {
    final gate = Completer<void>();
    final app = await pumpApp(tester, _rpc(gate), location: _list);
    HarnessSettle.framesOnly();
    await app.catalogList.create();
    await app.screen.keys.typeKeys('Бета');
    await app.screen.keys.escape();
    await _open(gate, app);
    expect(app.location, _list);
    expect(app.screen, hidesTextContaining('Бета'));
    expect(app.catalogList.searchField.text, '');
  });
}
