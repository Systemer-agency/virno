// Tests «IMEI на одиницю» on the card of an item: a number of the metadata with
// `visibleWhen uktzed in [8517130000, 8517140000]`. The field appears as soon as
// the code of a phone is typed, Enter goes to it, and the number is saved.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _id = 'item-phone';

/// The catalog types of the fixtures with the two fields on the card of an item,
/// as the server describes them.
List<JsonMap> _types() => [
  for (final t in catalogTypes)
    if (t['code'] == 'item')
      {
        ...t,
        'fields': [
          {'name': 'uktzed', 'label': 'Код УКТ ЗЕД', 'kind': 'STRING'},
          {
            'name': 'imeiPerUnit',
            'label': 'IMEI на одиницю',
            'kind': 'INT',
            'constraints': {'min': 1},
            'visibleWhen': {
              'field': 'uktzed',
              'in': ['8517130000', '8517140000'],
            },
          },
          ...(t['fields']! as List).cast<JsonMap>(),
        ],
      }
    else
      t,
];

JsonMap _item(JsonMap data) => {
  'id': _id,
  'code': 'Т-009',
  'name': 'Смартфон',
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'data': data,
  'fieldStates': const <String, Object?>{},
};

FakeRpc _rpc(JsonMap data) => standardRpc()
  ..onValue('meta.catalogTypes', _types())
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on('catalog.get', (_) => _item(data))
  ..on('catalog.save', (p) => _item(asJsonMap(asJsonMap(p['item'])['data'])));

Future<TestApp> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(tester, rpc, location: AppRoutes.catalog('item'));
  unawaited(app.router.push(AppRoutes.catalogItem('item', _id)));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app;
}

void main() {
  testWidgets('the code of a phone shows the field; Enter goes to it, the '
      'number is saved', (tester) async {
    final rpc = _rpc({'kind': 'GOODS', 'uktzed': ''});
    final card = (await _open(tester, rpc)).catalogItem;
    expect(card.field('imeiPerUnit').exists, isFalse);

    await card.field('uktzed').enterText('8517130000');
    await tester.pumpAndSettle();
    expect(card.field('imeiPerUnit').exists, isTrue);

    await card.keys.enterAsTheBrowser();
    expect(card.field('imeiPerUnit').hasFocus, isTrue);
    await card.field('imeiPerUnit').enterText('2');
    await card.save();
    expect(rpc.count('catalog.save'), 1);
    final data = asJsonMap(
      asJsonMap(rpc.lastParams('catalog.save')['item'])['data'],
    );
    expect('${data['imeiPerUnit']}', '2');
  });

  testWidgets('goods of another code have no such field', (tester) async {
    final rpc = _rpc({'kind': 'GOODS', 'uktzed': '8517620000'});
    final card = (await _open(tester, rpc)).catalogItem;
    expect(card.field('uktzed').exists, isTrue);
    expect(card.field('imeiPerUnit').exists, isFalse);
  });
}
