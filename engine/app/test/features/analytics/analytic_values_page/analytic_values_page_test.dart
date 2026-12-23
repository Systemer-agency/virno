// Tests the list of the values of an analytics type: the type's row on
// «Довідники → Аналітика» and a module's shortcut open it. An own list shows
// only the objects of the type and creates objects of the type; a type of a
// catalog shows that catalog; an unknown type says so. Enter on a value opens
// its card with «Проводки» (`subconto_card`) of the value by its type: the
// objects of every own list share one catalog (`analytic_object`), and the type
// of an object is its `subtype` (the card asks the report with «Вид аналітики»,
// never without it, otherwise 1001).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Size;
import 'package:oblik/core/rpc/rpc_exception.dart';

import '../../../harness_core/harness.dart';
import '../../catalogs/catalog_item_page/object_entries_harness.dart';
import '../../../support/test_app.dart';
import '../analytics_fixtures.dart';
import 'analytic_values_page_harness.dart';

void main() {
  group('Значення виду аналітики', () {
    testWidgets('an own list: the objects of the type, titled by its values; '
        'Ins — a new object of the type', (tester) async {
      final rpc = analyticsRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/catalogs/analytics/cost_object',
      );
      final page = app.harness(AnalyticValuesPageHarness.kind);
      expect(page.title, 'Об\'єкти витрат');
      expect(rpc.lastParams('catalog.list')['subtype'], 'cost_object');
      expect(page.names, ['Альфа: мобільний застосунок', 'Бета: сайт']);
      await page.create();
      expect(app.location, '/catalogs/analytic_object/new?subtype=cost_object');
    });

    testWidgets('a type of a catalog: the items of that catalog', (
      tester,
    ) async {
      final rpc = analyticsRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/catalogs/analytics/division',
      );
      final page = app.harness(AnalyticValuesPageHarness.kind);
      expect(page.title, 'Підрозділи');
      final params = rpc.lastParams('catalog.list');
      expect(params['type'], 'division');
      expect(params.containsKey('subtype'), isFalse);
    });

    testWidgets('an unknown type says so', (tester) async {
      final app = await pumpApp(
        tester,
        analyticsRpc(),
        location: '/catalogs/analytics/user.t99',
      );
      final page = app.harness(AnalyticValuesPageHarness.kind);
      expect(page.emptyMessage, 'У базі немає виду аналітики «user.t99»');
    });
    testWidgets('Enter on a value of an own list: its card has «Проводки» — '
        '«Картка аналітики» of the type of the value', (tester) async {
      final rpc = analyticsEntriesRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/catalogs/analytics/$directionType',
        window: const Size(1600, 1000),
      );
      await app.harness(AnalyticValuesPageHarness.kind).open('Мобільні');
      expect(app.location, '/catalogs/analytic_object/$mobileDirection');
      final sent = rpc.lastParams('report.run');
      expect(sent['code'], 'subconto_card');
      expect(sent['params'], {
        'org': analyticsOrg,
        'from': '2026-01-01',
        'to': '2026-03-31',
        'kind': directionType,
        'value': mobileDirection,
      });
      final panel = app.harness(ObjectEntriesPanelHarness.kind);
      expect(panel, showsText('Картка аналітики «Напрям бізнесу»: Мобільні'));
    });

    testWidgets('a value of another own list in the same catalog: the kind is '
        'its own type', (tester) async {
      final rpc = analyticsEntriesRpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/catalogs/analytics/cost_object',
        window: const Size(1600, 1000),
      );
      await app.harness(AnalyticValuesPageHarness.kind).open('Бета: сайт');
      final sent = rpc.lastParams('report.run');
      expect((sent['params']! as Map)['kind'], 'cost_object');
      expect((sent['params']! as Map)['value'], betaObject);
    });

    testWidgets('a refusal of the report is in sight in «Проводки», with the '
        'message of its field', (tester) async {
      final rpc = analyticsEntriesRpc(
        report: (_) => throw const RpcException(
          code: 1001,
          message: 'Не заповнено поле «Вид аналітики»',
          data: {
            'kind': 'VALIDATION',
            'messages': [
              {'field': 'kind', 'message': 'Не заповнено поле «Вид аналітики»'},
            ],
          },
        ),
      );
      final app = await pumpApp(
        tester,
        rpc,
        location: '/catalogs/analytics/$directionType',
        window: const Size(1600, 1000),
      );
      await app.harness(AnalyticValuesPageHarness.kind).open('Мобільні');
      final panel = app.harness(ObjectEntriesPanelHarness.kind);
      expect(panel, showsText('Не заповнено поле «Вид аналітики»'));
    });
  });
}
