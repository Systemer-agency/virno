// Tests the keys pressed while a catalog list opens (as the page of a section):
// the page is there with its buttons, but its rows are still coming from the
// server. Ins pressed then must not be lost (otherwise the user sees «Ins не
// виконано: сторінка ще відкривалася» and gets no card, as when the driver
// presses Ins right after opening `/catalogs/contract`). The keys of a page of
// a section belong to that page: they act once its rows are there, in their
// order.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _list = '/catalogs/counterparty';
const _new = '/catalogs/counterparty/new';

/// Two rows: «Альфа», then «Бета».
final _rows = [
  for (final c in counterparties) {...c, 'deletionMark': false},
];

/// The rows of the list arrive when [gate] opens; the rest of the program is
/// there (its organization), and `catalog.new` answers immediately.
FakeRpc _rpc(Completer<void> gate) {
  final rpc = standardRpc();
  final standard = rpc.handlerOf('catalog.list')!;
  return rpc
    ..onValue('ui.prefs.set', {'values': <String, Object?>{}})
    ..on('catalog.list', (p) async {
      if (p['type'] != 'counterparty') return standard(p);
      await gate.future;
      final search = (p['search'] as String?)?.toLowerCase();
      return page([
        for (final c in _rows)
          if (search == null ||
              c['name'].toString().toLowerCase().contains(search))
            c,
      ]);
    })
    ..onValue('catalog.new', {
      'item': {
        'name': '',
        'parent': null,
        'isGroup': false,
        'data': {'kind': 'LEGAL', 'vatPayer': false},
      },
    });
}

/// The list is opened by its address; its rows are still on the way.
Future<TestApp> _opening(WidgetTester tester, Completer<void> gate) async {
  final app = await pumpApp(tester, _rpc(gate));
  HarnessSettle.framesOnly();
  app.router.go(_list);
  await app.screen.settle();
  expect(app.location, _list);
  expect(app.catalogList.table.exists, isFalse);
  return app;
}

Future<void> _load(Completer<void> gate, TestApp app) async {
  gate.complete();
  HarnessSettle.reset();
  await app.screen.settle();
}

void main() {
  testWidgets('Ins while the list loads opens the card of a new item once '
      'the list is there; the name typed after it goes into «Назва»', (
    tester,
  ) async {
    final gate = Completer<void>();
    final app = await _opening(tester, gate);
    await app.screen.keys.send(LogicalKeyboardKey.insert);
    await app.screen.keys.typeKeys('Бета');
    expect(app.screen, hidesTextContaining('не виконано'));
    await _load(gate, app);
    expect(app.location, _new);
    final card = app.catalogItem;
    expect(card.name.hasFocus, isTrue);
    expect(card.name.text, 'Бета');
    expect(app.screen, hidesTextContaining('не виконано'));
  });

  testWidgets('Ins and the name with no frame between, while the list '
      'loads: the card has the name', (tester) async {
    final gate = Completer<void>();
    final app = await _opening(tester, gate);
    await app.screen.keys.send(LogicalKeyboardKey.insert);
    await app.screen.keys.typeKeys('Бета', settle: false);
    await _load(gate, app);
    expect(app.location, _new);
    expect(app.catalogItem.name.text, 'Бета');
  });

  testWidgets('↓ and Enter while the list loads open its second row', (
    tester,
  ) async {
    final gate = Completer<void>();
    final app = await _opening(tester, gate);
    await app.screen.keys.send(LogicalKeyboardKey.arrowDown);
    await app.screen.keys.send(LogicalKeyboardKey.enter);
    await _load(gate, app);
    expect(app.location, '$_list/$betaId');
  });

  testWidgets('a combination while the list loads (Ctrl+Enter) is not done '
      'later, and the person is told so at once', (tester) async {
    final gate = Completer<void>();
    final app = await _opening(tester, gate);
    await app.screen.keys.primary(LogicalKeyboardKey.enter);
    expect(
      app.screen,
      showsTextContaining('Ctrl+Enter не виконано: сторінка ще відкривалася'),
    );
    await app.screen.keys.send(LogicalKeyboardKey.insert);
    await _load(gate, app);
    expect(app.location, _list);
  });

  testWidgets('Ins while the list loads, then a click: not done, and the '
      'person is told so', (tester) async {
    final gate = Completer<void>();
    final app = await _opening(tester, gate);
    await app.screen.keys.send(LogicalKeyboardKey.insert);
    expect(app.screen, hidesTextContaining('не виконано'));
    await app.catalogList.page.tapTitle();
    expect(
      app.screen,
      showsTextContaining('Ins не виконано: сторінка ще відкривалася'),
    );
    await _load(gate, app);
    expect(app.location, _list);
  });
}
