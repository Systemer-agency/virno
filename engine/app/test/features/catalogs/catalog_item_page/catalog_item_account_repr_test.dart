// The name of a chosen account follows the account, as in the header of a
// document and a simple form. The card of an employee reads «Рахунок витрат»
// with its name (`expenseAccount$` «Адміністративні витрати», as the server
// gives it); after «93» is typed and Enter saves the account 93, the field must
// not still show «93 Адміністративні витрати», as it would if the card renewed
// `<name>$` for catalog references only.
import 'dart:async';

import 'package:flutter/services.dart';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

final _desktop = TargetPlatformVariant.only(TargetPlatform.linux);

final _workerType = <String, Object?>{
  'code': 'worker',
  'label': 'Працівник',
  'labelPlural': 'Працівники',
  'fields': [
    {'name': 'expenseAccount', 'label': 'Рахунок витрат', 'kind': 'ACCOUNT'},
  ],
};

const _accounts = [
  {'code': '92', 'name': 'Адміністративні витрати', 'kind': 'A'},
  {'code': '93', 'name': 'Витрати на збут', 'kind': 'A'},
];

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.catalogTypes', [...catalogTypes, _workerType])
  ..onValue('ui.prefs.get', const <String, Object?>{})
  ..on('ui.prefs.set', (_) => null)
  ..on(
    'catalog.new',
    (_) => {
      'item': {
        'name': '',
        'parent': null,
        'isGroup': false,
        'data': {
          'expenseAccount': '92',
          r'expenseAccount$': 'Адміністративні витрати',
        },
      },
    },
  )
  ..on(
    'choice.links.calculate',
    (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
  )
  ..on('meta.accounts', (p) {
    final search = (p['search'] ?? '').toString();
    return [
      for (final a in _accounts)
        if (a['code']!.startsWith(search) || a['name']!.contains(search)) a,
    ];
  });

void main() {
  testWidgets('«93» and Enter in an account field of a card show «93 Витрати '
      'на збут», not the name of the account before', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: AppRoutes.catalog('worker'),
    );
    unawaited(app.router.push(AppRoutes.newCatalogItem('worker')));
    await tester.pumpAndSettle();
    final field = app.catalogItem.field('expenseAccount');
    expect(field.text, '92 Адміністративні витрати');
    await field.focus();
    await field.keys.typeText('93');
    await field.awaitRefSuggest();
    await field.keys.enter();
    expect(field.text, '93 Витрати на збут');
    // The card values the server gets: the account with its own name.
    final values = asJsonMap(
      rpc.lastParams('choice.links.calculate')['values'],
    );
    expect(values['expenseAccount'], '93');
    expect(values[r'expenseAccount$'], 'Витрати на збут');
  }, variant: _desktop);
}
