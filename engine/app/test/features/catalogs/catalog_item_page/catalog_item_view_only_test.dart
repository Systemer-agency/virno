// Tests a card of a catalog the user may only view («Довідник»): the server
// makes the whole card read-only with the rejection text of «Записати»
// (`fieldStates[""]`, the `reason` of `availableActions[id=edit]`); the card
// shows that reason above the fields, the fields do not change, Ctrl+S sends
// nothing and Esc closes without a question.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _noEdit =
    'Немає права «Зміна» для довідника «Контрагент». Ваші ролі: Керівник. '
    'Право дають ролі «Адміністратор», «Головний бухгалтер». Зверніться до '
    'адміністратора бази.';

FakeRpc _rpc({required bool viewOnly}) => standardRpc()
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on(
    'catalog.get',
    (p) => {
      ...counterparties.firstWhere((c) => c['id'] == p['id']),
      if (viewOnly) ...<String, Object?>{
        'fieldStates': {
          '': {'readOnly': true, 'hint': _noEdit},
          'code': {'readOnly': true},
          'name': {'readOnly': true},
          'edrpou': {'readOnly': true},
          'iban': {'readOnly': true},
          'vatPayer': {'readOnly': true},
        },
        'availableActions': [
          for (final id in ['create', 'edit', 'markDeletion'])
            {'id': id, 'enabled': false, 'reason': _noEdit},
        ],
      },
    },
  );

Future<TestApp> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('counterparty'),
  );
  unawaited(app.router.push(AppRoutes.catalogItem('counterparty', alphaId)));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app;
}

void main() {
  testWidgets('the card says why and its fields do not change', (tester) async {
    final rpc = _rpc(viewOnly: true);
    final app = await _open(tester, rpc);
    final card = app.catalogItem;
    expect(card.readOnlyNote, isShown);
    expect(card.readOnlyNote.message, _noEdit);
    expect(card.name.isReadOnly, isTrue);
    expect(card.code.isReadOnly, isTrue);
    expect(card.field('edrpou').isReadOnly, isTrue);
    expect(card.field('iban').isReadOnly, isTrue);
    expect(card.saveAndCloseButton.isEnabled, isFalse);
    expect(card.saveSplit.canOpenMenu, isFalse);

    await card.save();
    expect(rpc.count('catalog.save'), 0);

    // Nothing was changed, so Esc closes the card without a question.
    await card.close();
    expect(app.screen.unsavedDialog(prefix: 'catalog-leave'), isNotShown);
    expect(app.catalogItem, isNotShown);
    expect(app.location, AppRoutes.catalog('counterparty'));
  });

  testWidgets('a card the user may change has no strip', (tester) async {
    final app = await _open(tester, _rpc(viewOnly: false));
    expect(app.catalogItem.readOnlyNote, isNotShown);
    expect(app.catalogItem.field('edrpou').isReadOnly, isFalse);
  });
}
