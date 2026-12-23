import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/localtax/tax_object_from_asset.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';
import 'localtax_calendar_page/localtax_calendar_page_harness.dart';

/// Runs [createTaxObject] for asset `asset-1` from a screen of the app (the
/// calendar; any widget of the app provides the context and the ref) and
/// chooses [kind] in the menu of kinds; returns the snack text.
Future<(TestApp, String?)> _create(
  WidgetTester tester,
  FakeRpc rpc,
  String kind,
) async {
  rpc.onValue('localtax.calendar.get', const <Object?>[]);
  final app = await pumpApp(tester, rpc, location: '/localtax/calendar');
  final page = app.harness(LocalTaxCalendarPageHarness.kind);
  final ref = page.element as WidgetRef;
  String? message;
  unawaited(
    createTaxObject(page.element, ref, 'asset-1').then((m) => message = m),
  );
  await tester.pumpAndSettle();
  final menu = app.screen.byKey(
    DrillMenuDialogHarness.kind,
    const Key('tax-object-kind'),
  );
  await menu.choose(kind);
  return (app, message);
}

void main() {
  test('the draft of an object fills the new card through its address', () {
    // localtax.taxObject.new {asset, kind}: the link to the asset and the
    // expense account of the card; empty and non-text values are left out
    final location = taxObjectLocation('localtax.real_estate', {
      'org': 'org-1',
      'asset': 'asset-1',
      'expenseAccount': '92',
      'division': '',
      'brand': null,
    });
    expect(
      location,
      '/catalogs/localtax.real_estate/new?org=org-1&asset=asset-1&expenseAccount=92',
    );
    // Flags of the draft (a vehicle: «Транспортний податок» on, waybills off).
    expect(
      taxObjectLocation('vehicle', {
        'asset': 'asset-2',
        'transportTax': true,
        'fuelAccounting': false,
      }),
      '/catalogs/vehicle/new?asset=asset-2&transportTax=true&fuelAccounting=false',
    );
    expect(taxObjectKinds.map((k) => k.$1), [
      'localtax.land_plot',
      'localtax.real_estate',
      'vehicle',
    ]);
  });

  test('an asset that already has a vehicle card opens that card', () {
    // One card of a vehicle for the waybills and the transport tax.
    expect(
      taxObjectDraftLocation('vehicle', {
        'id': 'veh-1',
        'type': 'vehicle',
        'data': {'transportTax': true},
      }),
      '/catalogs/vehicle/veh-1',
    );
    expect(
      taxObjectDraftLocation('localtax.land_plot', {
        'type': 'localtax.land_plot',
        'data': {'asset': 'asset-1'},
      }),
      '/catalogs/localtax.land_plot/new?asset=asset-1',
    );
  });

  testWidgets('createTaxObject: the chosen kind and the asset go to the '
      'draft; a new card opens filled from it', (tester) async {
    final rpc = standardRpc()
      ..onValue('localtax.taxObject.new', {
        'type': 'localtax.land_plot',
        'data': {'asset': 'asset-1', 'expenseAccount': '92'},
      });
    final (app, message) = await _create(tester, rpc, 'Земельна ділянка');
    expect(rpc.lastParams('localtax.taxObject.new'), {
      'asset': 'asset-1',
      'kind': 'localtax.land_plot',
    });
    expect(
      app.location,
      '/catalogs/localtax.land_plot/new?asset=asset-1&expenseAccount=92',
    );
    expect(message, isNull);
  });

  testWidgets('createTaxObject: a vehicle that already has a card opens it '
      'and says what to fill', (tester) async {
    final rpc = standardRpc()
      ..onValue('localtax.taxObject.new', {
        'id': 'veh-1',
        'type': 'vehicle',
        'data': {'transportTax': true},
      });
    final (app, message) = await _create(tester, rpc, 'Легковий автомобіль');
    expect(app.location, '/catalogs/vehicle/veh-1');
    expect(message, contains('Картка цього транспортного засобу вже є'));
  });
}
