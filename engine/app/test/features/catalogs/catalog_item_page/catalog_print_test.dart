import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/features/print/print_actions.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

FakeRpc _rpc({required bool forms}) => standardRpc()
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
  ..on(
    'print.form.list',
    (p) => forms && p['catalogType'] == 'counterparty'
        ? [
            {
              'code': 'counterparty_card',
              'label': 'Картка контрагента',
              'default': true,
            },
          ]
        : <Object>[],
  )
  ..onValue('print.catalogItem', {
    'fileName': 'Картка контрагента.pdf',
    'contentType': 'application/pdf',
    'pages': 1,
    'base64': base64Encode(utf8.encode('%PDF-1.7 test')),
  });

/// Opens the card of the counterparty «Альфа» over the catalog list.
Future<CatalogItemHarness> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('counterparty'),
    overrides: [
      pdfOpenerProvider.overrideWith(
        (ref) => FilePdfOpener(
          api: ref.watch(apiProvider),
          writeFile: (name, bytes) async => '/print/$name',
          launch: (_) async => true,
        ),
      ),
    ],
  );
  unawaited(app.router.push(AppRoutes.catalogItem('counterparty', alphaId)));
  await tester.pumpAndSettle();
  expect(app.catalogItem, isShown);
  return app.catalogItem;
}

void main() {
  testWidgets('a catalog type with print forms gets «Друк» (Ctrl+P)', (
    tester,
  ) async {
    final rpc = _rpc(forms: true);
    final card = await _open(tester, rpc);
    expect(card.printButton, isShown);
    await card.keys.printForm();
    expect(rpc.lastParams('print.catalogItem'), {
      'type': 'counterparty',
      'id': alphaId,
    });
  });

  testWidgets('without print forms the card has no «Друк»', (tester) async {
    final rpc = _rpc(forms: false);
    final card = await _open(tester, rpc);
    expect(card.printButton, isNotShown);
    expect(rpc.count('print.catalogItem'), 0);
  });
}
