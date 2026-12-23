// Tests that what `catalog.save` and `catalog.get` warn about without rejecting
// (`warnings: [{field, message}]`) reaches the accountant in every catalog
// card: under the field the server names, as a line that is not an error (like
// the check digit of ЄДРПОУ in the wizard), until the field changes; a warning
// about no field of the card above the fields; the snack says «Записано» with
// the warning. The save is a success.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _savedId = '0192f000-0000-7000-8000-0000000000b7';
const _digit =
    'Код ЄДРПОУ 45612030: контрольний розряд не збігається — '
    'перевірте код';
const _general = 'Елемент збігається з іншим за назвою';

final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

FakeRpc _rpc({List<JsonMap> warnings = const []}) {
  JsonMap? stored;
  return standardRpc()
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on(
      'choice.links.calculate',
      (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
    )
    ..on(
      'catalog.new',
      (_) => {
        'item': {
          'name': '',
          'parent': null,
          'isGroup': false,
          'data': {'kind': 'LEGAL'},
        },
      },
    )
    ..on('catalog.get', (p) => stored!)
    ..on('catalog.save', (p) {
      final item = asJsonMap(p['item']);
      return stored = {
        ...item,
        'id': item['id'] ?? _savedId,
        'type': 'counterparty',
        'isGroup': false,
        'parent': null,
        'deletionMark': false,
        'version': 1,
        'warnings': warnings,
      };
    });
}

Future<TestApp> _openNew(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('counterparty'),
  );
  unawaited(app.router.push(AppRoutes.newCatalogItem('counterparty')));
  await tester.pumpAndSettle();
  return app;
}

void main() {
  testWidgets('the check digit of ЄДРПОУ: the item is saved, the warning '
      'stays under the field, the snack says it', (tester) async {
    final rpc = _rpc(
      warnings: [
        {'field': 'data.edrpou', 'message': _digit},
      ],
    );
    final app = await _openNew(tester, rpc);
    final card = app.catalogItem;
    await card.name.enterText('ТОВ Тест Плейн');
    await card.field('edrpou').enterText('45612030');
    await card.save();
    expect(rpc.count('catalog.save'), 1);
    expect(app.location, AppRoutes.catalogItem('counterparty', _savedId));
    final after = app.catalogItem;
    expect(after.field('edrpou').stateHint, _digit);
    expect(app.screen, showsText('Записано: ТОВ Тест Плейн. $_digit'));

    // When the code changes, what the server said about it disappears.
    await after.field('edrpou').enterText('45612038');
    expect(after.field('edrpou').stateHint, isNull);
  }, variant: _desktop);

  testWidgets('a warning about no field of the card is over the fields', (
    tester,
  ) async {
    final rpc = _rpc(
      warnings: [
        {'field': '', 'message': _general},
      ],
    );
    final app = await _openNew(tester, rpc);
    final card = app.catalogItem;
    await card.name.enterText('ТОВ Двійник');
    await card.field('edrpou').enterText('44000071');
    await card.save();
    expect(app.location, AppRoutes.catalogItem('counterparty', _savedId));
    expect(app.screen, showsText(_general));
  }, variant: _desktop);
}
