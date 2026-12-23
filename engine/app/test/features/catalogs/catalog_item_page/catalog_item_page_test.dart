import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

// On desktop and web a click outside a text field takes its focus away
// (EditableText.onTapOutside), which is how the focus can leave the form.
final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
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
    return {
      ...item,
      'id': item['id'] ?? '0192f000-0000-7000-8000-0000000000a9',
      'isGroup': false,
      'parent': null,
      'deletionMark': false,
    };
  });

Future<TestApp> _open(WidgetTester tester, FakeRpc rpc, String location) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('counterparty'),
  );
  unawaited(app.router.push(location));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app;
}

void main() {
  // A new card starts from `catalog.new` with the active organization; enum
  // values that the server does not offer it (`fieldStates.options`) are not in
  // the list, and the list explains the value under the cursor.
  testWidgets('a new item offers only the values of its organization', (
    tester,
  ) async {
    final rpc = _rpc()
      ..on(
        'catalog.new',
        (p) => {
          'item': {
            'name': '',
            'parent': null,
            'isGroup': false,
            'data': {'kind': 'LEGAL'},
          },
          'repr': {'kind': 'Юридична особа'},
          'fieldStates': {
            'kind': {
              'options': ['LEGAL', 'FOP'],
            },
          },
        },
      );
    final app = await _open(
      tester,
      rpc,
      AppRoutes.newCatalogItem('counterparty'),
    );
    expect(rpc.lastParams('catalog.new')['org'], orgId);
    final kind = app.catalogItem.field('kind').dropdown;
    expect(kind.value, 'Юридична особа');
    expect(kind.options, ['Юридична особа', 'ФОП']);
  });

  // «Записати» is an entry of «Записати і закрити ▾». Chosen from the keyboard,
  // it must not leave the keyboard nowhere once saved (saving takes the focus
  // to commit a field).
  testWidgets('«Записати» of the menu from the keyboard: saved, the card '
      'stays, the keyboard is on «Записати і закрити»', (tester) async {
    final rpc = _rpc();
    final app = await _open(
      tester,
      rpc,
      AppRoutes.catalogItem('counterparty', alphaId),
    );
    final card = app.catalogItem;
    await card.field('vatPayer').toggle();
    await card.saveSplit.arrow.focus();
    await card.keys.enter();
    await card.keys.arrowDown();
    expect(MenuHarness(tester).item(const Key('action-edit')).hasFocus, isTrue);
    await card.keys.enter();
    expect(rpc.count('catalog.save'), 1);
    expect(card, isShown);
    expect(card.saveAndCloseButton.hasFocus, isTrue);
    // And Enter there closes the card.
    await card.keys.enter();
    expect(card, isNotShown);
  }, variant: _desktop);

  testWidgets('Ctrl+S saves after a click on a checkbox', (tester) async {
    final rpc = _rpc();
    final app = await _open(
      tester,
      rpc,
      AppRoutes.catalogItem('counterparty', alphaId),
    );
    final card = app.catalogItem;
    // The name field has the focus; a click on the checkbox takes it away.
    await card.field('vatPayer').toggle();
    expect(app.screen, showsTextContaining('ТОВ «Альфа» *'));

    await card.save();
    expect(rpc.count('catalog.save'), 1);
    final saved = asJsonMap(rpc.lastParams('catalog.save')['item']);
    expect(asJsonMap(saved['data'])['vatPayer'], false);
    expect(app.screen, hidesTextContaining('ТОВ «Альфа» *'));

    // Saving drops the focus too, yet the next Ctrl+S still reaches the form.
    await card.field('vatPayer').toggle();
    await card.save();
    expect(rpc.count('catalog.save'), 2);
  }, variant: _desktop);

  testWidgets(
    'Ctrl+Enter saves and closes a new item after a click on a checkbox',
    (tester) async {
      final rpc = _rpc();
      final app = await _open(
        tester,
        rpc,
        AppRoutes.newCatalogItem('counterparty'),
      );
      final card = app.catalogItem;
      await card.field('name').enterText('ТОВ «Гамма»');
      await card.field('edrpou').enterText('30000003');
      await card.field('kind').choose('Юридична особа');
      await card.field('vatPayer').toggle();

      await card.saveAndClose();
      expect(rpc.count('catalog.save'), 1);
      final saved = asJsonMap(rpc.lastParams('catalog.save')['item']);
      expect(asJsonMap(saved['data'])['vatPayer'], true);
      expect(app.catalogItem, isNotShown);
      expect(app.location, AppRoutes.catalog('counterparty'));
    },
    variant: _desktop,
  );

  testWidgets('Ctrl+S works while the checkbox itself has the focus', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await _open(
      tester,
      rpc,
      AppRoutes.catalogItem('counterparty', alphaId),
    );
    final card = app.catalogItem;
    final keys = card.keys;
    // Tab from the name field to the checkbox, as a keyboard user does.
    for (var i = 0; i < 10 && !card.focusOnCheckbox; i++) {
      await keys.tab();
    }
    expect(card.focusOnCheckbox, isTrue);
    await keys.space();
    expect(app.screen, showsTextContaining('ТОВ «Альфа» *'));
    await card.save();
    expect(rpc.count('catalog.save'), 1);
    await keys.space();
    await keys.ctrl(LogicalKeyboardKey.numpadEnter);
    expect(rpc.count('catalog.save'), 2);
  }, variant: _desktop);
}
