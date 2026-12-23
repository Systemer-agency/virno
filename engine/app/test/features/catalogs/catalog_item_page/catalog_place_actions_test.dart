// Tests the action a module puts beside the rejection of a save in the card of
// a catalog item («Дії біля місця»): a button in the error banner,
// Ctrl+Shift+F8, and a copy of the rejection for the module. Without a module
// there is nothing. The module here is «Тестова панель»
// (test/support/test_panel_module.dart).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/place_actions/place_slots.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../shell/place_actions/place_actions_harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

final _id = counterparties.first['id']! as String;

FakeRpc _rpc() => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on('catalog.get', (p) => counterparties.firstWhere((c) => c['id'] == _id))
  ..onError(
    'catalog.save',
    const RpcException(
      code: RpcErrorCode.validation,
      message: 'Перевірте заповнення полів',
      data: {
        'kind': 'VALIDATION',
        'messages': [
          {'field': 'data.edrpou', 'message': 'Код ЄДРПОУ має 8 цифр'},
        ],
      },
    ),
  );

final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

void main() {
  testWidgets('a refused save: the button of the module in the banner, '
      'Ctrl+Shift+F8 runs it with a copy of the refusal', (tester) async {
    testPlaceRuns.clear();
    final app = await pumpApp(
      tester,
      _rpc(),
      location: AppRoutes.catalogItem('counterparty', _id),
      modules: withTestPanel(),
    );
    final card = app.catalogItem;
    await card.field('edrpou').enterText('123');
    await card.save();
    final note = card.first(FormErrorNoteHarness.kind);
    final place = note.first(PlaceActionsHarness.kind);
    expect(place.labels, ['Пояснити відмову (тест) (Ctrl+Shift+F8)']);
    // The card's own buttons do not take it.
    expect([
      for (final b in card.all(ActionButtonsHarness.kind)) ...b.labels,
    ], isNot(contains(startsWith('Пояснити відмову'))));

    await card.keys.ctrlShift(LogicalKeyboardKey.f8);
    expect(app.shell.docks.shownDock, 'test_panel');
    final refusal = testPlaceRuns.single as RefusalPlace;
    expect(refusal.object, PlaceObjectKind.catalogItem);
    expect(refusal.type, 'counterparty');
    expect(refusal.id, _id);
    expect(refusal.method, 'catalog.save');
    expect(refusal.code, RpcErrorCode.validation);
    expect(refusal.message, 'Перевірте заповнення полів');
    expect([for (final f in refusal.fields) f.path], ['data.edrpou']);
    expect(refusal.posting, isFalse);
  }, variant: _desktop);

  testWidgets('without a module the banner has no button of a place', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: AppRoutes.catalogItem('counterparty', _id),
      modules: clientModules,
    );
    final card = app.catalogItem;
    await card.field('edrpou').enterText('123');
    await card.save();
    final note = card.first(FormErrorNoteHarness.kind);
    expect(note.message, 'Перевірте заповнення полів');
    expect(note.has(PlaceActionsHarness.kind), isFalse);
  }, variant: _desktop);
}
