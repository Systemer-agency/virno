import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/pickers/pickers.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/choice_fixtures.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'pickers_harness.dart';

FakeRpc _rpc() {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', [...catalogTypes, contractType])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on(
      'choice.links.calculate',
      (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
    )
    ..on('catalog.get', (p) => contracts.firstWhere((c) => c['id'] == p['id']));
  final base = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) {
    if (p['type'] == 'counterparty') return page(choiceCounterparties);
    return contractChoiceList(base)(p);
  });
  return rpc;
}

/// The contract form over the list of contracts, with the counterparty
/// picker open.
Future<TestApp> _openPicker(WidgetTester tester) async {
  final app = await pumpApp(
    tester,
    _rpc(),
    location: AppRoutes.catalog('contract'),
  );
  unawaited(
    app.router.push(AppRoutes.catalogItem('contract', contractOfficeSaleId)),
  );
  await tester.pumpAndSettle();
  // F4: the full picker (a click opens the list under the field).
  await app.catalogItem.field('counterparty').openPicker();
  expect(app.screen.catalogPicker, isShown);
  return app;
}

/// What the browser does on «Назад» or a typed address: the engine sends
/// the new location of the page.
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

void main() {
  testWidgets('the picker closes when the page under it is popped (Back)', (
    tester,
  ) async {
    final app = await _openPicker(tester);
    await _browserGoesTo(tester, AppRoutes.catalog('contract'));
    expect(app.screen.catalogPicker, isNotShown);
    expect(app.screen.first(CatalogItemHarness.kind), isNotShown);
    expect(app.location, AppRoutes.catalog('contract'));
    expect(tester.takeException(), isNull);
  });

  testWidgets('the picker closes when another address is opened', (
    tester,
  ) async {
    final app = await _openPicker(tester);
    await _browserGoesTo(tester, AppRoutes.catalog('counterparty'));
    expect(app.screen.catalogPicker, isNotShown);
    expect(app.location, AppRoutes.catalog('counterparty'));
    // Nothing is left on top of the new page, so the keyboard works there.
    await app.screen.keys.escape();
    expect(tester.takeException(), isNull);
  });

  testWidgets('the picker stays while the page does not change', (
    tester,
  ) async {
    final app = await _openPicker(tester);
    final picker = app.screen.catalogPicker;
    await picker.keys.arrowDown();
    expect(picker, isShown);
    await picker.chooseSelected();
    expect(picker, isNotShown);
    expect(app.screen, showsText('ТОВ «Солодкий світ»'));
    expect(app.catalogItem.field('counterparty').text, 'ТОВ «Солодкий світ»');
  });

  testWidgets('showPageBoundDialog without a router is a plain dialog', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            key: const Key('open'),
            onPressed: () => unawaited(
              showPageBoundDialog<void>(
                context,
                builder: (_) => const AlertDialog(content: Text('Діалог')),
              ),
            ),
            child: const Text('open'),
          ),
        ),
      ),
    );
    final screen = ScreenHarness(tester);
    await screen.button(const Key('open')).tap();
    expect(screen, showsText('Діалог'));
  });
}
