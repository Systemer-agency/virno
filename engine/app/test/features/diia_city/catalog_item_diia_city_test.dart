// The organization card shows «Дія Сіті» under the fields, because the status
// is a periodic record, not a field. A ФОП cannot be a resident (ст. 5 Закону
// № 1667-IX), so it has no panel.
import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Size;
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/routes.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';
import 'diia_city_fixtures.dart';
import 'diia_city_status_panel/diia_city_status_panel_harness.dart';

Future<TestApp> _open(
  WidgetTester tester,
  String id, {
  Size window = const Size(1600, 1000),
  JsonMap prefs = const {},
}) async {
  final rpc = diiaRpc(history: diiaHistory)
    ..onValue('ui.prefs.get', prefs)
    ..on(
      'choice.links.calculate',
      (_) => {'changes': <Object?>[], 'notices': <Object?>[]},
    )
    ..on(
      'catalog.get',
      (p) => {
        ...organizations.firstWhere((o) => o['id'] == p['id']),
        'data': {
          ...organizations.firstWhere((o) => o['id'] == p['id'])['data']!
              as Map<String, Object?>,
          'kind': p['id'] == orgId ? 'LEGAL' : 'FOP',
        },
      },
    );
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('organization'),
    window: window,
  );
  unawaited(app.router.push(AppRoutes.catalogItem('organization', id)));
  await tester.pumpAndSettle();
  return app;
}

void main() {
  testWidgets('a legal entity: the status and the history under the card', (
    tester,
  ) async {
    final app = await _open(tester, orgId);
    final panel = app.harness(DiiaCityStatusPanelHarness.kind);
    expect(panel.history.rowCount, 2);
    expect(panel.current.label, startsWith('Резидент з 14.03.2025'));
  });

  testWidgets('a ФОП: no «Дія Сіті»', (tester) async {
    final app = await _open(tester, org2Id);
    expect(app.catalogItem, isShown);
    expect(app.screen.has(DiiaCityStatusPanelHarness.kind), isFalse);
  });

  // On 1280×700, if «Дія Сіті» under the card took the height of a panel with
  // tabs and controls (DsForm.panelInSight), it would be half empty and leave
  // the fields with the table of the КВЕД only some 290 px.
  testWidgets('on 1280×700 «Дія Сіті» keeps its title and three rows, not '
      'the height of a panel with tabs: the fields keep the rest', (
    tester,
  ) async {
    final app = await _open(
      tester,
      orgId,
      window: const Size(1280, 700),
      // The divider was dragged low earlier.
      prefs: {
        'split.catalogCard.organization': {'f': 0.1, 'c': false},
      },
    );
    final split = app.screen.first(SplitPaneHarness.kind);
    expect(split.id, 'catalogCard.organization');
    expect(split.isCollapsed, isFalse);
    expect(split.secondSize.height, DsForm.statusPanelInSight);
    expect(DsForm.statusPanelInSight, lessThan(DsForm.panelInSight));
    final panel = app.harness(DiiaCityStatusPanelHarness.kind);
    expect(panel.history.rowCount, 2);
  });
}
