// Tests «Проводки» in the card of an item that is analytics: the server links
// «Картка аналітики» (`subconto_card`) to every catalog type of an analytics
// kind (`related`), and the card shows its entries for a period, beside the
// tabs the type has; the buttons open the reports about the item, formed for
// it. Without the right to the report there is no tab.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Key;
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/catalogs/catalog_item_page/object_entries_panel.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/choice_fixtures.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'object_entries_harness.dart';

const _saleId = '0192f000-0000-7000-8000-000000000911';

/// The params of «Картка аналітики» and «Аналіз аналітики»: the period,
/// «Вид аналітики» and «Значення» whose type follows it.
final _kindParams = <JsonMap>[
  {
    'name': 'org',
    'label': 'Організація',
    'kind': 'REF',
    'refType': 'organization',
  },
  {'name': 'from', 'label': 'З', 'kind': 'DATE', 'required': true},
  {'name': 'to', 'label': 'По', 'kind': 'DATE', 'required': true},
  {
    'name': 'kind',
    'label': 'Вид аналітики',
    'kind': 'ENUM',
    'required': true,
    'enumValues': [
      {'value': 'counterparty', 'label': 'Контрагенти'},
    ],
  },
  {
    'name': 'value',
    'label': 'Значення',
    'kind': 'REF',
    'refTypeOf': 'kind',
    'required': true,
  },
];

final _reports = <JsonMap>[
  ...reportsMeta,
  {
    'code': 'subconto_card',
    'label': 'Картка аналітики',
    'module': 'engine',
    'sortable': false,
    'params': _kindParams,
  },
  {
    'code': 'subconto_analysis',
    'label': 'Аналіз аналітики',
    'module': 'engine',
    'params': _kindParams,
  },
  // Opens only from another report: no button in a card.
  {
    'code': 'drill_only_report',
    'label': 'Розшифровка',
    'module': 'engine',
    'drillOnly': true,
    'params': _kindParams,
  },
];

/// The counterparty type as the server gives it: the reports about a value of
/// an analytics kind are its `related`.
List<JsonMap> _types() => [
  for (final t in catalogTypes)
    if (t['code'] == 'counterparty')
      {
        ...t,
        'related': [
          {
            'kind': 'REPORT',
            'code': 'subconto_analysis',
            'param': 'value',
            'label': 'Аналіз аналітики',
          },
          {
            'kind': 'REPORT',
            'code': 'subconto_card',
            'param': 'value',
            'label': 'Картка аналітики',
          },
          {
            'kind': 'REPORT',
            'code': 'drill_only_report',
            'param': 'value',
            'label': 'Розшифровка',
          },
        ],
      }
    else
      t,
  contractType,
];

final _entries = <String, Object?>{
  'title': 'Картка аналітики «Контрагенти»: ТОВ «Альфа»',
  'subtitle': 'ТОВ «Приклад Трейд», 01.01.2026–31.03.2026',
  'columns': [
    {'key': 'date', 'label': 'Дата', 'type': 'date'},
    {'key': 'document', 'label': 'Документ', 'type': 'string'},
    {'key': 'dr', 'label': 'Дт', 'type': 'string'},
    {'key': 'cr', 'label': 'Кт', 'type': 'string'},
    {'key': 'debit', 'label': 'Дебет', 'type': 'amount'},
    {'key': 'credit', 'label': 'Кредит', 'type': 'amount'},
  ],
  'rows': [
    {
      'level': 0,
      'cells': {
        'date': '2026-03-15',
        'document': 'Реалізація РН-000012',
        'dr': '361',
        'cr': '702',
        'debit': '1440.00',
      },
      // The server drills every cell of the entry down into its document.
      'drill': {
        'date': {'kind': 'DOCUMENT', 'id': _saleId},
        'document': {'kind': 'DOCUMENT', 'id': _saleId},
      },
    },
    {
      'level': 0,
      'style': 'TOTAL',
      'cells': {'document': 'Обороти за період', 'debit': '1440.00'},
    },
  ],
  'totals': {'debit': '1440.00', 'credit': '0.00', 'count': 1},
};

/// The server's menu with the reports of the card in «Звітність» (the recorded
/// menu predates «Картка аналітики»). [withReport] `false` means a user without
/// the right to it, so the server leaves it out of the menu.
Object? _sections(Object? recorded, {required bool withReport}) => [
  for (final s in asJsonList(recorded, 'sections'))
    if (asJsonMap(s)['code'] == 'reporting')
      {
        ...asJsonMap(s),
        'groups': [
          ...asJsonList(asJsonMap(s)['groups'], 'groups'),
          {
            'code': 'u9',
            'label': 'Звіти про об\'єкт',
            'items': [
              if (withReport)
                {
                  'kind': 'REPORT',
                  'code': 'subconto_card',
                  'label': 'Картка аналітики',
                },
              {
                'kind': 'REPORT',
                'code': 'drill_only_report',
                'label': 'Розшифровка',
              },
            ],
          },
        ],
      }
    else
      s,
];

FakeRpc _rpc({bool withReport = true}) {
  final rpc = standardRpc()
    ..onValue('meta.catalogTypes', _types())
    // All the reports of the build, as the server gives them to anybody.
    ..onValue('meta.reports', _reports)
    ..onValue('meta.subcontoKinds', [
      {
        'code': 'counterparty',
        'label': 'Контрагенти',
        'refType': 'counterparty',
      },
      {'code': 'contract', 'label': 'Договори', 'refType': 'contract'},
    ])
    ..onValue('ui.prefs.get', const <String, Object?>{})
    ..on('ui.prefs.set', (_) => null)
    ..on('catalog.get', (p) {
      final all = [...counterparties, ...contracts];
      return all.firstWhere((c) => c['id'] == p['id']);
    })
    ..on('doc.list', (_) => {'items': <Object?>[], 'total': 0})
    ..on('report.run', (_) => _entries);
  final sections = rpc.handlerOf('meta.sections')!;
  rpc.on(
    'meta.sections',
    (p) async => _sections(await sections(p), withReport: withReport),
  );
  final base = rpc.handlerOf('catalog.list')!;
  rpc.on('catalog.list', (p) {
    if (p['type'] == 'contract') return page(const []);
    return base(p);
  });
  return rpc;
}

Future<TestApp> _card(
  WidgetTester tester,
  FakeRpc rpc, {
  Size window = const Size(1600, 1000),
}) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: AppRoutes.catalog('counterparty'),
    window: window,
  );
  unawaited(app.router.push(AppRoutes.catalogItem('counterparty', alphaId)));
  await tester.pumpAndSettle();
  return app;
}

/// The counterparty card with its tab «Проводки» open.
Future<(TestApp, ObjectEntriesPanelHarness)> _entriesOf(
  WidgetTester tester,
  FakeRpc rpc, {
  Size window = const Size(1600, 1000),
}) async {
  final app = await _card(tester, rpc, window: window);
  final tabs = app.screen.first(SectionTabsHarness.kind);
  await tabs.select('Проводки');
  return (app, app.harness(ObjectEntriesPanelHarness.kind));
}

ReportMeta _meta(String code) =>
    ReportMeta.fromJson(_reports.firstWhere((r) => r['code'] == code));

void main() {
  group('the reports about an item', () {
    final type = CatalogTypeMeta.fromJson(_types()[1]);

    test('are the related reports the user may form, in their order, '
        'without the drill-only ones', () {
      final all = [for (final r in _reports) ReportMeta.fromJson(r)];
      bool any(String _) => true;
      expect(
        [
          for (final r in objectReports(type, all, runnable: any))
            r.report.code,
        ],
        ['subconto_analysis', 'subconto_card'],
      );
      expect(objectEntriesShown(type, all, runnable: any), isTrue);
      // Without the right to «Картка аналітики», the server's menu leaves it
      // out.
      expect(
        objectEntriesShown(
          type,
          all,
          runnable: (code) => code != objectEntriesReport,
        ),
        isFalse,
      );
      expect(
        [
          for (final r in objectReports(
            type,
            all,
            runnable: (code) => code != 'subconto_analysis',
          ))
            r.report.code,
        ],
        ['subconto_card'],
      );
      // not read yet
      expect(objectEntriesShown(type, null, runnable: any), isFalse);
      // A type that is not analytics has no link.
      final org = CatalogTypeMeta.fromJson(catalogTypes.first);
      expect(objectEntriesShown(org, all, runnable: any), isFalse);
    });

    test('get the item, its analytics kind and the period', () {
      final report = (
        link: type.related[1],
        report: _meta(objectEntriesReport),
      );
      final params = objectReportParams(
        report,
        type: 'counterparty',
        item: alphaId,
        period: Period(2026, 3),
        kinds: const {
          'contract': SubcontoKind(
            code: 'contract',
            label: 'Договори',
            refType: 'contract',
          ),
          'counterparty': SubcontoKind(
            code: 'counterparty',
            label: 'Контрагенти',
            refType: 'counterparty',
          ),
        },
        org: orgId,
        from: '2026-01-01',
      );
      expect(params, {
        'org': orgId,
        'from': '2026-01-01',
        'to': '2026-03-31',
        'kind': 'counterparty',
        'value': alphaId,
      });
    });
  });

  test('start from the 1st of January of the year of their end', () {
    expect(objectEntriesFrom('2026-03-31'), '2026-01-01');
    // «На дату» of a fixed asset card in a year before the working period:
    // the period does not start after its end
    expect(objectEntriesFrom('2025-06-30'), '2025-01-01');
  });

  testWidgets('the counterparty card has «Проводки» after its own tabs: '
      '«Картка аналітики» of the counterparty from the start of the year', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await _card(tester, rpc);
    final tabs = app.screen.first(SectionTabsHarness.kind);
    expect(tabs.labels, ['Договори', 'Документи', 'Проводки']);
    expect(tabs.selectedLabel, 'Договори');
    await tabs.select('Проводки');
    final panel = app.harness(ObjectEntriesPanelHarness.kind);
    final sent = rpc.lastParams('report.run');
    expect(sent['code'], objectEntriesReport);
    expect(sent['params'], {
      'org': orgId,
      // The year of the working period, up to the end of that period.
      'from': '2026-01-01',
      'to': '2026-03-31',
      'kind': 'counterparty',
      'value': alphaId,
    });
    expect(panel.from.text, '01.01.2026');
    expect(panel.to.text, '31.03.2026');
    expect(panel, showsText('Картка аналітики «Контрагенти»: ТОВ «Альфа»'));
    expect(panel.table.rowCount, 2);
    expect(panel.table.rowTexts(0), contains('Реалізація РН-000012'));
  });

  testWidgets('a row of the entries opens its document', (tester) async {
    final rpc = _rpc();
    final (app, panel) = await _entriesOf(tester, rpc);
    await panel.table.drill(0, 'Документ');
    expect(app.location, AppRoutes.document(_saleId));
  });

  testWidgets('«З» changes the period of the entries', (tester) async {
    final rpc = _rpc();
    final (_, panel) = await _entriesOf(tester, rpc);
    await panel.from.commitText('01.02.2026');
    expect(
      (rpc.lastParams('report.run')['params'] as Map)['from'],
      '2026-02-01',
    );
  });

  testWidgets('«Інші звіти» opens a report about the counterparty, formed '
      'for it; a drill-only report is not there', (tester) async {
    final rpc = _rpc();
    final (app, panel) = await _entriesOf(tester, rpc);
    await panel.otherReports.tap();
    expect(panel.menuLists('drill_only_report'), isFalse);
    expect(panel.menuLists('subconto_analysis'), isTrue);
    await panel.keys.press(LogicalKeyboardKey.escape);
    await panel.chooseReport('subconto_analysis');
    final uri = Uri.parse(app.location);
    expect(uri.path, AppRoutes.report('subconto_analysis').split('?').first);
    expect(uri.queryParameters, {
      'org': orgId,
      'from': '2026-01-01',
      'to': '2026-03-31',
      'kind': 'counterparty',
      'value': alphaId,
      'run': '1',
    });
  });

  testWidgets('«Відкрити у звітах» opens the same entries in the viewer', (
    tester,
  ) async {
    final rpc = _rpc();
    final (app, panel) = await _entriesOf(tester, rpc);
    await panel.openInReports.tap();
    final uri = Uri.parse(app.location);
    expect(uri.path, AppRoutes.report(objectEntriesReport).split('?').first);
    expect(uri.queryParameters['value'], alphaId);
    expect(uri.queryParameters['kind'], 'counterparty');
  });

  testWidgets('without the right to «Картка аналітики» the card has no '
      '«Проводки»', (tester) async {
    final rpc = _rpc(withReport: false);
    final app = await _card(tester, rpc);
    final tabs = app.screen.first(SectionTabsHarness.kind);
    expect(tabs.labels, ['Договори', 'Документи']);
    expect(rpc.paramsOf('report.run'), isEmpty);
  });

  testWidgets('on 1280×700 the panel keeps its tabs, controls and three '
      'rows in sight, also after the divider was dragged low', (tester) async {
    final rpc = _rpc()
      // The user had dragged the panel down to a tenth of the card.
      ..onValue('ui.prefs.get', {
        'split.catalogCard.counterparty': {'f': 0.1, 'c': false},
      });
    final app = await _card(tester, rpc, window: const Size(1280, 700));
    final split = app.screen.first(SplitPaneHarness.kind);
    expect(split.id, 'catalogCard.counterparty');
    expect(split.isCollapsed, isFalse);
    expect(split.secondSize.height, DsForm.panelInSight);
  });

  testWidgets('without the mouse: Ctrl+PgDn from the documents to '
      '«Проводки», the keyboard follows into the entries, Enter opens', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await _card(tester, rpc);
    final tabs = app.screen.first(SectionTabsHarness.kind);
    await tabs.select('Документи');
    await tabs.tabBar.next();
    expect(tabs.selectedLabel, 'Проводки');
    final panel = app.harness(ObjectEntriesPanelHarness.kind);
    await panel.table.focus();
    await panel.keys.enter();
    expect(app.location, AppRoutes.document(_saleId));
  });

  // On a phone the period, «Відкрити у звітах», «Інші
  // звіти», the title of the report and «CSV» took four lines over the
  // table, and no row of it was in sight.
  group('a phone: the head of the panel is one row', () {
    testWidgets('the period and «⋮» in one row, the table without the title '
        'of the report, its first row in sight', (tester) async {
      final (_, panel) = await _entriesOf(
        tester,
        _rpc(),
        window: WindowSize.phone,
      );
      final row = panel.from.rect;
      expect(panel.to.rect.top, row.top);
      expect(panel.to.rect.left, greaterThan(row.right));
      expect(panel.phoneMenu.rect.center.dy, closeTo(row.center.dy, 1));
      expect(panel.phoneMenu.rect.right, lessThanOrEqualTo(panel.rect.right));
      expect(panel, hidesText('Картка аналітики «Контрагенти»: ТОВ «Альфа»'));
      expect(panel.openInReports, isNotShown);
      expect(panel.otherReports, isNotShown);
      // The table starts right under the period row.
      expect(
        panel.table.rect.top - row.bottom,
        lessThanOrEqualTo(2 * DsSpace.lg),
      );
    });

    testWidgets('«⋮» of the panel: «Відкрити у звітах», the other reports '
        'and «Зберегти CSV»', (tester) async {
      final rpc = _rpc();
      final (app, panel) = await _entriesOf(
        tester,
        rpc,
        window: WindowSize.phone,
      );
      // The menu has its own identifier, not that of the card's «⋮», which the
      // card does not have here: «Записати» is in the menu of «Записати і
      // закрити ▾», and the one action left to fold stays a button.
      expect(app.screen.hasId('action:object-entries-menu'), isTrue);
      expect(app.screen.hasId('action:more-actions'), isFalse);
      var menu = await panel.openPhoneMenu();
      expect(menu.labels, [
        'Відкрити у звітах',
        'Аналіз аналітики',
        'Зберегти CSV',
      ]);
      expect(menu.item(const Key('object-entries-csv')).isEnabled, isTrue);
      await menu.choose(const Key('object-report-subconto_analysis'));
      final uri = Uri.parse(app.location);
      expect(uri.path, AppRoutes.report('subconto_analysis').split('?').first);
      expect(uri.queryParameters['value'], alphaId);

      app.router.pop();
      await tester.pumpAndSettle();
      menu = await panel.openPhoneMenu();
      await menu.choose(const Key('object-report-$objectEntriesReport'));
      expect(
        Uri.parse(app.location).path,
        AppRoutes.report(objectEntriesReport).split('?').first,
      );
    });
  });
}
