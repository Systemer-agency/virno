import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:intl/date_symbol_data_local.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/bootstrap.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/session.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/features/help/help_source.dart';
import 'package:oblik/features/sections/sections_provider.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/router.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_help.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

// Side navigation highlights the section the user came from. The layout below
// follows `engine/src/sections.rs`: the register of order № 356 is in
// «Звітність» without a preset and in «Продаж» with the preset of Відомість
// 3.1; the counterparties are in «Продаж» and «Довідники»; the incoming tax
// invoice is only in «ПДВ».

JsonMap _item(String kind, String code, [JsonMap params = const {}]) => {
  'kind': kind,
  'code': code,
  'label': code,
  if (params.isNotEmpty) 'params': params,
};

JsonMap _section(String code, int order, List<JsonMap> items) => {
  'code': code,
  'label': 'Розділ $code',
  'order': order,
  'groups': [
    {'code': 'g', 'label': 'Група', 'items': items},
  ],
};

final _sections = [
  _section('main', 1, []),
  _section('sales', 2, [
    _item('DOCUMENT', 'trade.sales_invoice'),
    _item('CATALOG', 'counterparty'),
    _item('REPORT', 'register_356', {'form': 'V3_1'}),
  ]),
  _section('purchases', 3, [
    _item('DOCUMENT', 'trade.purchase_receipt'),
    _item('CATALOG', 'counterparty'),
  ]),
  _section('vat', 11, [_item('DOCUMENT', 'vat.incoming_tax_invoice')]),
  _section('reporting', 12, [
    _item('REPORT', 'trial_balance'),
    _item('REPORT', 'register_356'),
  ]),
  _section('catalogs', 14, [_item('CATALOG', 'counterparty')]),
  _section('admin', 15, []),
];

FakeRpc _rpc() => standardRpc()..onValue('meta.sections', _sections);

/// Like [pumpApp], but the router reports closed pages to the section trail
/// as the application router does ([routerProvider]).
Future<GoRouter> _pump(
  WidgetTester tester, {
  String location = '/',
  Map<String, String> store = const {},
}) async {
  await initializeDateFormatting('uk_UA');
  tester.view.physicalSize = const Size(1600, 1000);
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  WorkingPeriodNotifier.now = () => DateTime(2026, 3, 20);
  final trail = SectionTrail();
  final router = createRouter(
    initialLocation: location,
    shellObservers: [trail.observer],
    modules: ActiveModules(clientModules),
  );
  addTearDown(router.dispose);
  // Starts as runOblik does (`clientApp`), with this test's environment.
  await tester.pumpWidget(
    clientApp(
      modules: clientModules,
      overrides: [
        rpcProvider.overrideWithValue(_rpc()),
        keyValueStoreProvider.overrideWithValue(
          MemoryKeyValueStore({'session.period': '2026-03', ...store}),
        ),
        routerProvider.overrideWithValue(router),
        sectionTrailProvider.overrideWithValue(trail),
        helpSourceProvider.overrideWithValue(FakeHelpSource()),
      ],
    ),
  );
  await tester.pumpAndSettle();
  return router;
}

String? _highlighted(WidgetTester tester) =>
    ScreenHarness(tester).sideNavigation.selected;

void main() {
  testWidgets('«Регістри обліку» opened from «Звітність» highlight '
      '«Звітність», not «Продаж» of the preset (Q-16 а)', (tester) async {
    final router = await _pump(tester, location: '/section/reporting');
    expect(_highlighted(tester), 'reporting');
    unawaited(router.push('/reports/register_356'));
    await tester.pumpAndSettle();
    expect(_highlighted(tester), 'reporting');

    // The «Продаж» preset keeps «Продаж».
    router.go('/section/sales');
    await tester.pumpAndSettle();
    unawaited(router.push('/reports/register_356?form=V3_1'));
    await tester.pumpAndSettle();
    expect(_highlighted(tester), 'sales');
  });

  testWidgets('«Довідники → Контрагенти» highlight «Адміністрування»; from '
      '«Продаж» — «Продаж» (Q-16 г)', (tester) async {
    final router = await _pump(tester, location: '/section/sales');
    unawaited(router.push('/catalogs/counterparty'));
    await tester.pumpAndSettle();
    expect(_highlighted(tester), 'sales');

    router.go('/section/catalogs');
    await tester.pumpAndSettle();
    expect(_highlighted(tester), 'admin');
    unawaited(router.push('/catalogs/counterparty'));
    await tester.pumpAndSettle();
    expect(_highlighted(tester), 'admin');
  });

  testWidgets('«Довідники» remembered as the last section by an earlier '
      'version highlight «Адміністрування»', (tester) async {
    await _pump(
      tester,
      location: '/documents',
      store: {LastSectionNotifier.storeKey: 'catalogs'},
    );
    expect(_highlighted(tester), 'admin');
  });

  testWidgets('closing a page opened on top restores the section of the page '
      'below (Q-16 в)', (tester) async {
    final router = await _pump(tester, location: '/section/purchases');
    unawaited(router.push('/documents'));
    await tester.pumpAndSettle();
    // «Усі документи» keeps the section it was opened from.
    expect(_highlighted(tester), 'purchases');
    unawaited(router.push('/documents?type=vat.incoming_tax_invoice'));
    await tester.pumpAndSettle();
    expect(_highlighted(tester), 'vat');
    // Before: the page below does not tell its section, so the section of
    // the closed page («ПДВ») stayed highlighted.
    router.pop();
    await tester.pumpAndSettle();
    expect(router.state.uri.toString(), '/documents');
    expect(_highlighted(tester), 'purchases');
  });

  testWidgets('a reload (F5) keeps the section of «Усі документи» '
      '(Q-16 б)', (tester) async {
    await _pump(tester, location: '/section/sales');
    expect(_highlighted(tester), 'sales');
    // A new application with the same browser storage at «/documents».
    final store = {LastSectionNotifier.storeKey: 'sales'};
    await tester.pumpWidget(const SizedBox());
    await _pump(tester, location: '/documents', store: store);
    expect(_highlighted(tester), 'sales');
  });

  testWidgets('the shell remembers the highlighted section in the browser '
      'storage', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/section/vat',
      pinnedMenu: true,
    );
    expect(app.store.getString(LastSectionNotifier.storeKey), 'vat');
    app.router.go('/section/reporting');
    await tester.pumpAndSettle();
    expect(app.store.getString(LastSectionNotifier.storeKey), 'reporting');
  });
}
