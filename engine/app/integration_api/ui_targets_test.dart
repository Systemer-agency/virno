// The server's targets read in the client («Ціль і форма з готовим вмістом»):
// every target that `ui.target.resolve` returns, and its link `/#/open?t=…`, is
// read into the client's sealed `Target` as the same target and has a screen in
// this client. So does the `target` of what `api.search` finds (the search of
// the menu and of the screens, with every kind).
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/core/models/target.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/features/sections/section_slots.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/client_screens.dart';
import 'package:oblik/shell/target_place.dart';

import 'support/live_server.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  late List<SectionInfo> sections;
  late Set<String> screens;
  final modules = ActiveModules(clientModules);

  TargetPlace place(Target t) => targetPlace(
    t,
    sections: sections,
    screens: screens,
    moduleScreen: (code, period) => processorScreenOf(
      modules,
      code,
    )?.location(period: Period.tryParse(period)),
  );

  setUpAll(() async {
    if (server == null) return;
    sections = [
      for (final j in await server.callList('meta.sections', {
        'org': await server.orgId(),
        'all': true,
      }))
        SectionInfo.fromJson(j),
    ];
    screens = clientScreensOf(modules);
  });

  test('every target ui.target.resolve gives back, and its link, is the same '
      'target in the client and has a screen', () async {
    final s = server!;
    final org = await s.orgId();
    final sale = asJsonList(
      (await s.callMap('doc.list', {
        'types': ['trade.sales_invoice'],
        'limit': 1,
      }))['items'],
    ).map(asJsonMap).firstOrNull;
    final asked = <JsonMap>[
      {'kind': 'DASHBOARD'},
      {'kind': 'DOCUMENT_JOURNAL', 'type': 'trade.sales_invoice'},
      {'kind': 'DOCUMENT_JOURNAL'},
      if (sale != null) {'kind': 'DOCUMENT', 'id': sale['id']},
      {'kind': 'NEW_DOCUMENT', 'type': 'trade.sales_invoice'},
      {'kind': 'CATALOG', 'type': 'counterparty'},
      {'kind': 'NEW_CATALOG_ITEM', 'type': 'counterparty'},
      {
        'kind': 'REPORT',
        'code': 'trial_balance',
        'params': {'org': org, 'from': '2026-01-01', 'to': '2026-01-31'},
        'run': true,
      },
      {'kind': 'SECTION', 'code': 'closing'},
      {'kind': 'PROCESSOR', 'code': 'closing.month'},
      {'kind': 'REGFORM', 'form': 'J0200126', 'period': '2026-01'},
      {'kind': 'CLOSING', 'period': '2026-01'},
      {'kind': 'CLOSING', 'year': 2026},
      {'kind': 'CHART_OF_ACCOUNTS'},
      {'kind': 'SETTINGS', 'tab': 'NORMS', 'norm': 'pdfo_rate'},
      {'kind': 'SETTINGS', 'tab': 'INTERFACE'},
      {'kind': 'AUDIT_JOURNAL', 'entity': 'DOCUMENT'},
    ];
    final answer = await s.callMap('ui.target.resolve', {
      'targets': asked,
      'org': org,
    });
    final items = [for (final i in asJsonList(answer['items'])) asJsonMap(i)];
    expect(items, hasLength(asked.length));
    final kinds = <String>{};
    for (final item in items) {
      final target = Target.parse(item['target']);
      kinds.add(target.kind.wire);
      expect(target.toJson(), item['target'], reason: '${item['target']}');
      expect(place(target), isA<TargetRoute>(), reason: '$target');
      if (item['available'] != true) continue;
      final link = item['link'] as String;
      expect(link, startsWith('/#/open?t='));
      final t = Uri.parse(link.substring('/#'.length)).queryParameters['t']!;
      expect(Target.fromParam(t), target, reason: link);
      expect(target.toParam(), t, reason: 'the client writes the same link');
    }
    expect(kinds, hasLength(greaterThanOrEqualTo(14)));
  }, skip: skip);

  test('the target of everything api.search finds is a target of the client '
      'with a screen', () async {
    final s = server!;
    var seen = 0;
    for (final query in [
      'аудит',
      'курси валют',
      'облікова політика',
      'ПДФО',
      'податкова накладна',
      'закриття місяця',
    ]) {
      final found = await s.callMap('api.search', {
        'query': query,
        'limit': 50,
      });
      for (final raw in asJsonList(found['items'])) {
        final target = asJsonMap(raw)['target'];
        if (target == null) continue;
        final t = Target.parse(target);
        expect(place(t), isNot(isA<TargetNowhere>()), reason: '$query: $t');
        seen++;
      }
    }
    expect(seen, greaterThan(10));
  }, skip: skip);
}
