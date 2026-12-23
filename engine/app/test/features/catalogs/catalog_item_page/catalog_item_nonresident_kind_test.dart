// Tests «Вид нерезидента» on the counterparty card: a field of the metadata
// with `visibleWhen kind = NONRESIDENT`, so the card shows it only to a
// nonresident (the cash limit of 50 000 грн with a foreign individual).
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _id = 'cp-nonresident-kind';

/// The catalog types of the fixtures with the field «Вид нерезидента» on the
/// card of a counterparty, as the server describes it.
List<JsonMap> _types() => [
  for (final t in catalogTypes)
    if (t['code'] == 'counterparty')
      {
        ...t,
        'fields': [
          ...(t['fields']! as List).cast<JsonMap>(),
          {
            'name': 'nonresidentKind',
            'label': 'Вид нерезидента',
            'kind': 'ENUM',
            'enumValues': [
              {'value': 'LEGAL', 'label': 'Юридична особа'},
              {'value': 'PERSON', 'label': 'Фізична особа'},
            ],
            'visibleWhen': {
              'field': 'kind',
              'in': ['NONRESIDENT'],
            },
          },
        ],
      }
    else
      t,
];

FakeRpc _rpc(String kind) => standardRpc()
  ..onValue('meta.catalogTypes', _types())
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on(
    'catalog.get',
    (_) => {
      'id': _id,
      'code': 'К-009',
      'name': 'Джон Сміт',
      'isGroup': false,
      'parent': null,
      'deletionMark': false,
      'data': {'edrpou': '', 'kind': kind},
      'fieldStates': const <String, Object?>{},
    },
  );

Future<TestApp> _open(WidgetTester tester, String kind) async {
  final app = await pumpApp(
    tester,
    _rpc(kind),
    location: AppRoutes.catalog('counterparty'),
  );
  unawaited(app.router.push(AppRoutes.catalogItem('counterparty', _id)));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app;
}

void main() {
  testWidgets('a nonresident has the field «Вид нерезидента»', (tester) async {
    final app = await _open(tester, 'NONRESIDENT');
    expect(app.catalogItem.field('nonresidentKind').exists, isTrue);
  });

  testWidgets('a resident has not', (tester) async {
    final app = await _open(tester, 'LEGAL');
    expect(app.catalogItem.field('nonresidentKind').exists, isFalse);
    expect(app.catalogItem.field('edrpou').exists, isTrue);
  });
}
