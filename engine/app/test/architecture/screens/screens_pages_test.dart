// The screen run over every page of the app: every route of the router
// (screen_routes.dart), every section of the menu and every processor in it
// (with its tab: `/vat?tab=registry`), and every route with a parameter at a
// value from the fixture (screen_run.dart). The documents, the catalogs and the
// reports have their own runs. A route this run does not know fails the test of
// the routes, so a new page joins the run together with its route.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../support/fixtures_sections.dart';
import '../../support/screen_fixtures.dart';
import 'screen_routes.dart';
import 'screen_run.dart';

/// The routes the runs of the documents, the catalogs and the reports open.
const _ownRuns = {
  '/documents/:id',
  '/catalogs/:type',
  '/catalogs/:type/:id',
  '/reports/:code',
};

/// The menu sections of the fixture (`meta.sections` of the demo database of a
/// ТОВ, test/support/meta/sections_trade.json).
List<JsonMap> get _sections => recordedSections('trade');

/// The processors of the menu: `(section, code, route)`.
List<(String, String, String?)> get _processors => [
  for (final s in _sections)
    for (final g in asJsonList(s['groups']))
      for (final i in asJsonList(asJsonMap(g)['items']))
        if (asJsonMap(i)['kind'] == 'PROCESSOR')
          (
            s['code']! as String,
            asJsonMap(i)['code']! as String,
            asJsonMap(i)['route'] as String?,
          ),
];

/// The parameter values of the routes that this run opens.
final _params = <String, List<String>>{
  '/documents/new/:type': ['/documents/new/trade.sales_invoice'],
  '/catalogs/:type/new': ['/catalogs/counterparty/new'],
  '/catalogs/analytics/:type': ['/catalogs/analytics/cost_object'],
  '/reports/builder/:id': ['/reports/builder/${sampleId(0x5a, 1)}'],
  '/settings/norms/:code': ['/settings/norms/minimum_wage'],
  '/section/:code': [for (final s in _sections) '/section/${s['code']}'],
  '/processor/:section': {
    for (final (s, _, route) in _processors)
      if (route == null) '/processor/$s',
  }.toList(),
  '/processor/:section/:code': [
    for (final (s, c, route) in _processors)
      if (route == null) '/processor/$s/$c',
  ],
  '/help/book/:area/:part': ['/help/book/trade/sales'],
  '/help/book/:area': ['/help/book/trade'],
  '/help/:id': ['/help/01-platform'],
  '/admin/roles/:id': ['/admin/roles/${sampleId(0x5a, 2)}'],
  '/api-docs/module/:code': ['/api-docs/module/trade'],
  '/api-docs/method/:name': ['/api-docs/method/doc.get'],
  '/api-docs/schema/:ref': ['/api-docs/schema/Document'],
  '/api-docs/guides/:topic': ['/api-docs/guides/start'],
};

void main() {
  // The router is built before the tests: the binding of the tests first.
  TestWidgetsFlutterBinding.ensureInitialized();
  final paths = routePaths();

  test('every route of the app is in a run of the screens', () {
    expect(
      [
        for (final p in paths)
          if (p.contains(':') &&
              !_ownRuns.contains(p) &&
              !_params.containsKey(p))
            p,
      ],
      isEmpty,
      reason:
          'маршрут без фікстури прогону екранів: додайте значення в _params',
    );
  });

  final locations = <String>{
    for (final p in paths)
      if (!p.contains(':')) p,
    for (final p in paths) ...?_params[p],
    for (final (_, _, route) in _processors) ?route,
  };
  runScreens([for (final l in locations) ScreenCase('page:$l', l)], screenRpc);
}
