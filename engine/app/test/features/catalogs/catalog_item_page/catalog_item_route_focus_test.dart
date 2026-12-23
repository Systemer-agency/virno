// Tests Ctrl+S / Ctrl+Enter in a catalog card reached from another section by
// an address or the browser history.
//
// Such a change builds the catalog list below the card in one pass; the list
// loads after the card, and its table's autofocus would take the focus into
// that hidden page, so the card's shortcuts would never get the keys (the
// checkbox does not take the focus on a click).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

// Desktop and web: a click outside a text field takes its focus away.
final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..onValue('doc.list', page([]))
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on(
    'catalog.get',
    (p) => counterparties.firstWhere((c) => c['id'] == p['id']),
  )
  ..on('catalog.save', (p) {
    final item = asJsonMap(p['item']);
    return {...item, 'isGroup': false, 'parent': null, 'deletionMark': false};
  });

/// What the browser does on a typed address or «Назад» / «Вперед».
Future<void> _browserGoesTo(WidgetTester tester, String location) async {
  final message = const JSONMethodCodec().encodeMethodCall(
    MethodCall('pushRouteInformation', {'location': location, 'state': null}),
  );
  await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
    'flutter/navigation',
    message,
    (_) {},
  );
  await tester.pumpAndSettle();
}

/// The title of the card while it has unsaved changes.
const _dirtyTitle = 'ТОВ «Альфа» *';

final _card = AppRoutes.catalogItem('counterparty', alphaId);

void main() {
  testWidgets('by address from the journal: checkbox, Ctrl+S, Ctrl+Enter', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents');
    await _browserGoesTo(tester, _card);
    final card = app.catalogItem;
    expect(card, isShown);
    expect(card.hasFocus, isTrue);

    await card.field('vatPayer').toggle();
    expect(app.screen, showsTextContaining(_dirtyTitle));
    await card.save();
    expect(rpc.count('catalog.save'), 1);
    expect(asJsonMap(rpc.lastParams('catalog.save')['item'])['data'], {
      ...asJsonMap(counterparties.first['data']),
      'vatPayer': false,
    });
    expect(app.screen, hidesTextContaining(_dirtyTitle));

    await card.field('vatPayer').toggle();
    await card.saveAndClose();
    expect(rpc.count('catalog.save'), 2);
    expect(app.catalogItem, isNotShown);
    expect(app.location, AppRoutes.catalog('counterparty'));
  }, variant: _desktop);

  testWidgets('by the browser history (Back, then Forward): Ctrl+S', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: _card);
    await _browserGoesTo(tester, '/documents');
    expect(app.catalogItem, isNotShown);
    await _browserGoesTo(tester, _card);
    final card = app.catalogItem;
    expect(card, isShown);

    await card.field('vatPayer').toggle();
    await card.save();
    expect(rpc.count('catalog.save'), 1);
    expect(app.screen, hidesTextContaining(_dirtyTitle));
  }, variant: _desktop);

  testWidgets('the list below the card gets the focus back on «←»', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(), location: '/documents');
    await _browserGoesTo(tester, _card);
    final close = app.catalogItem.closeButton;
    expect(close.tooltip, 'Назад (Esc)');
    await close.tap();
    expect(app.location, AppRoutes.catalog('counterparty'));
    // The list keeps the keyboard: ↓ and Enter open the next item.
    expect(app.catalogList.tableHasPrimaryFocus, isTrue);
  }, variant: _desktop);
}
