import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/dashboard/dashboard_data.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart' show testServer;
import '../../../support/fixtures_workspace.dart';
import '../../../support/test_app.dart';
import '../../closing/closing_fixtures.dart';
import 'dashboard_page_harness.dart';

/// The top row of equal panels and the short organization card, the date
/// of new documents and the hint about a closed working period, drafts
/// outside the working period.
JsonMap _draft(String id, String number, String date) => {
  'id': id,
  'type': 'trade.sales_invoice',
  'typeLabel': 'Реалізація товарів і послуг',
  'number': number,
  'date': date,
  'status': 'DRAFT',
  'deletionMark': false,
  'total': '100.00',
  r'counterparty$': 'ТОВ «Альфа»',
  'comment': '',
};

/// An organization with many details: the card shows the key ones.
final _orgMeta = <JsonMap>[
  {
    'code': 'organization',
    'label': 'Організація',
    'labelPlural': 'Організації',
    'hierarchical': false,
    'orgScoped': false,
    'fields': [
      {'name': 'fullName', 'label': 'Повне найменування', 'kind': 'STRING'},
      {'name': 'edrpou', 'label': 'Код ЄДРПОУ / РНОКПП', 'kind': 'STRING'},
      {'name': 'ipn', 'label': 'ІПН платника ПДВ', 'kind': 'STRING'},
      {'name': 'vatPayer', 'label': 'Платник ПДВ', 'kind': 'BOOL'},
      {
        'name': 'taxSystem',
        'label': 'Система оподаткування',
        'kind': 'ENUM',
        'enumValues': [
          {'value': 'GENERAL', 'label': 'Загальна'},
        ],
      },
      {
        'name': 'taxOffice',
        'label': 'Контролюючий орган (ДПІ)',
        'kind': 'REF',
        'refType': 'tax_office',
      },
      {'name': 'address', 'label': 'Адреса', 'kind': 'TEXT'},
      {'name': 'phone', 'label': 'Телефон', 'kind': 'STRING'},
      {
        'name': 'director',
        'label': "Керівник (прізвище, ім'я, по батькові)",
        'kind': 'STRING',
      },
      {
        'name': 'directorName',
        'label': 'Керівник для підпису',
        'kind': 'STRING',
      },
      {
        'name': 'accountantName',
        'label': 'Головний бухгалтер для підпису',
        'kind': 'STRING',
      },
      {'name': 'kved', 'label': 'Код за КВЕД (основний)', 'kind': 'STRING'},
    ],
  },
  ...catalogTypes.skip(1),
];

final _org = <String, Object?>{
  ...organizations.first,
  'data': {
    'fullName': 'Товариство з обмеженою відповідальністю «Приклад Трейд»',
    'edrpou': '12345678',
    'ipn': '123456789012',
    'vatPayer': true,
    'taxSystem': 'GENERAL',
    'taxOffice': '0192f000-0000-7000-8000-0000000000f1',
    r'taxOffice$': 'ГУ ДПС у м. Києві',
    'address': 'м. Київ, вул. Прикладна, 1',
    'phone': '+380 44 555 01 00',
    'director': 'Іваненко Іван Іванович',
    'directorName': 'І. Іваненко',
    'accountantName': 'О. Петренко',
    'kved': '46.90',
  },
};

FakeRpc _rpc({
  String? lockDate = '2026-02-28',
  Object? Function(JsonMap)? docList,
  JsonMap? bases,
}) {
  final rpc = closingRpc()
    ..onValue('meta.catalogTypes', _orgMeta)
    ..on('closing.month.list', (_) => compactStatus(statusMarchOpen()))
    ..on(
      'doc.list',
      docList ??
          (p) => {
            'items': [_draft(invoiceId, 'РН-000031', '2026-03-12')],
            'total': 1,
          },
    )
    ..onValue('period.lock.get', {'org': orgId, 'lockDate': lockDate})
    ..onValue('vat.deadline.list', <Object?>[])
    ..on('report.run', (_) => trialBalanceResult);
  final orgCatalog = rpc.handlerOf('catalog.list');
  rpc.on(
    'catalog.list',
    (p) => p['type'] == 'organization'
        ? page([_org, ...organizations.skip(1)])
        : orgCatalog!(p),
  );
  if (bases != null) rpc.onValue('infobase.list', bases);
  return rpc;
}

void main() {
  test('Ukrainian plural of «чернетка»', () {
    expect(draftsWord(1), 'чернетка');
    expect(draftsWord(3), 'чернетки');
    expect(draftsWord(5), 'чернеток');
    expect(draftsWord(11), 'чернеток');
    expect(draftsWord(14), 'чернеток');
    expect(draftsWord(21), 'чернетка');
    expect(draftsWord(22), 'чернетки');
    expect(draftsWord(112), 'чернеток');
  });

  test('journal location of the dashboard links', () {
    expect(
      journalLocation(from: '2026-03-01', to: '2026-03-31'),
      '/documents?from=2026-03-01&to=2026-03-31',
    );
    expect(shiftIsoDate('2026-03-01', -1), '2026-02-28');
    expect(shiftIsoDate('2025-12-31', 1), '2026-01-01');
  });

  testWidgets(
    '1440×900: the month first, across the window, under it the three '
    'figures side by side; then what waits for the accountant, and beside it, '
    'narrower, what one looks up',
    (tester) async {
      final app = await pumpApp(tester, _rpc());
      tester.view.physicalSize = const Size(1440, 900);
      await tester.pumpAndSettle();
      final dash = app.harness(DashboardPageHarness.kind);
      final closing = dash.card('dash-closing').rect;
      final balances = dash.balancesCard.rect;
      final period = dash.card('dash-period').rect;
      final unposted = dash.card('dash-unposted').rect;
      final favourites = dash.card('dash-favourites').rect;
      final org = dash.card('dash-org').rect;
      expect(closing.bottom, lessThan(balances.top));
      expect((closing.left, closing.right), (balances.left, balances.right));
      // The figures: equal tiles in one row.
      final figures = [
        for (final t in [
          dash.moneyTile,
          dash.receivablesTile,
          dash.payablesTile,
        ])
          t.rect,
      ];
      expect({for (final f in figures) (f.top, f.bottom)}, hasLength(1));
      expect(figures[1].width, closeTo(figures[0].width, 0.1));
      expect(figures[1].left - figures[0].right, closeTo(DsPage.gap, 0.1));
      expect(figures[2].right, closeTo(balances.right, 0.1));
      // The wide side and the narrow one, from the same line.
      expect(balances.bottom, lessThan(unposted.top));
      expect(unposted.top, period.top);
      expect(unposted.right, lessThan(period.left));
      expect(unposted.width, greaterThan(period.width));
      expect(unposted.bottom, lessThan(org.top));
      expect((org.left, org.right), (unposted.left, unposted.right));
      expect(period.bottom, lessThan(favourites.top));
      expect((favourites.left, favourites.right), (period.left, period.right));
      // What needs an answer is on the first screen.
      expect(unposted.bottom, lessThanOrEqualTo(900));
    },
  );

  testWidgets('1440×900: what to do stands beside the year, as high as it is, '
      'and the rest keeps its places', (tester) async {
    final rpc = _rpc();
    fakeWorkspace(rpc);
    fakeSignals(rpc, {
      'engine.unposted_documents': signalView('engine.unposted_documents', 1),
    });
    final app = await pumpApp(tester, rpc);
    tester.view.physicalSize = const Size(1440, 900);
    await tester.pumpAndSettle();
    final dash = app.harness(DashboardPageHarness.kind);
    final tasks = dash.tasksCard.rect;
    final closing = dash.card('dash-closing').rect;
    final balances = dash.balancesCard.rect;
    expect((tasks.top, tasks.bottom), (closing.top, closing.bottom));
    expect(closing.left - tasks.right, closeTo(DsPage.gap, 0.1));
    expect(tasks.width, greaterThan(closing.width));
    expect((tasks.left, closing.right), (balances.left, balances.right));
    expect(closing.bottom, lessThan(balances.top));
    expect(
      dash.card('dash-unposted').rect.top,
      dash.card('dash-period').rect.top,
    );
    // What needs an answer is on the first screen.
    expect(closing.bottom, lessThanOrEqualTo(900));
  });

  testWidgets('the organization card shows the key requisites and links to '
      'all of them', (tester) async {
    final app = await pumpApp(tester, _rpc());
    final dash = app.harness(DashboardPageHarness.kind);
    for (final (label, value) in [
      ('Найменування', 'ТОВ «Приклад Трейд»'),
      ('ЄДРПОУ / РНОКПП', '12345678'),
      ('ІПН', '123456789012'),
      ('Платник ПДВ', 'Так'),
      ('Система оподаткування', 'Загальна'),
      ('ДПІ', 'ГУ ДПС у м. Києві'),
      ('Керівник', 'Іваненко Іван Іванович'),
      ('Головний бухгалтер', 'О. Петренко'),
    ]) {
      expect(dash.orgCard, showsText(label), reason: label);
      expect(dash.orgCard, showsText(value), reason: value);
    }
    for (final hidden in ['Адреса', 'Телефон', 'Код за КВЕД (основний)']) {
      expect(dash.orgCard, hidesText(hidden), reason: hidden);
    }
    await dash.orgAllButton.tap();
    expect(app.location, '/catalogs/organization/$orgId');
  });

  testWidgets('«Усі (N) →» of the unposted documents opens the journal of '
      'the period with drafts', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(
        docList: (p) => (p['from'] == null) != (p['to'] == null)
            ? {'items': <Object?>[], 'total': 0}
            : {
                'items': [
                  for (var i = 1; i <= 8; i++)
                    _draft('d$i', 'РН-00000$i', '2026-03-0$i'),
                ],
                'total': 15,
              },
      ),
    );
    expect(app.screen, showsText('Непроведені документи (15)'));
    final all = app.harness(DashboardPageHarness.kind).unpostedAllButton;
    expect(all.label, 'Усі (15) →');
    await all.ensureVisible();
    await all.tap();
    expect(
      app.location,
      '/documents?status=draft&from=2026-03-01&to=2026-03-31',
    );
  });

  testWidgets('drafts outside the working period are counted and open in '
      'the journal', (tester) async {
    final rpc = _rpc(
      docList: (p) {
        if (p['from'] == null && p['to'] != null) {
          return {
            'items': [_draft('b1', 'РН-000003', '2025-11-03')],
            'total': 2,
          };
        }
        if (p['to'] == null && p['from'] != null) {
          return {
            'items': [_draft('a1', 'НТ-000001', '2026-10-30')],
            'total': 3,
          };
        }
        return {'items': <Object?>[], 'total': 0};
      },
    );
    final app = await pumpApp(
      tester,
      rpc,
      store: const {'session.period': '2025-12'},
    );
    final calls = rpc.paramsOf('doc.list');
    expect(
      calls,
      containsAll([
        {
          'org': orgId,
          'to': '2025-11-30',
          'status': 'DRAFT',
          'limit': 1,
          'offset': 0,
          'ascending': true,
        },
        {
          'org': orgId,
          'from': '2026-01-01',
          'status': 'DRAFT',
          'limit': 1,
          'offset': 0,
          'ascending': false,
        },
      ]),
    );
    // Drafts on both sides: one link per side, each with exactly the days
    // it counts (one range from the earliest to the latest would also
    // list the drafts of the working period).
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.periodCard, showsText('5 чернеток: '));
    expect(dash.periodCard, showsText('2 раніше →'));
    expect(dash.periodCard, showsText('3 пізніше →'));
    await dash.outsideDraftsBefore.ensureVisible();
    await dash.outsideDraftsBefore.tap();
    expect(
      app.location,
      '/documents?status=draft&from=2025-11-03&to=2025-11-30',
    );
    app.router.go('/');
    await tester.pumpAndSettle();
    await dash.outsideDraftsAfter.tap();
    expect(
      app.location,
      '/documents?status=draft&from=2026-01-01&to=2026-10-30',
    );
  });

  testWidgets('drafts only before the working period: the link ends the day '
      'before the period, so the drafts of the period are not listed', (
    tester,
  ) async {
    // Demo 2025, working period «Грудень 2025», 11 drafts from
    // 02.01.2025 before it and РП-000011 of 02.12.2025 inside it.
    final rpc = _rpc(
      docList: (p) {
        if (p['from'] == null && p['to'] != null) {
          return {
            'items': [_draft('b1', 'РН-000001', '2025-01-02')],
            'total': 11,
          };
        }
        if (p['from'] != null && p['to'] != null) {
          return {
            'items': [_draft('p1', 'РП-000011', '2025-12-02')],
            'total': 1,
          };
        }
        return {'items': <Object?>[], 'total': 0};
      },
    );
    final app = await pumpApp(
      tester,
      rpc,
      store: const {'session.period': '2025-12'},
    );
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.periodCard, showsText('11 чернеток →'));
    await dash.outsideDrafts.tap();
    expect(
      app.location,
      '/documents?status=draft&from=2025-01-02&to=2025-11-30',
    );
    // The journal asks for exactly that range.
    expect(rpc.paramsOf('doc.list').last, containsPair('to', '2025-11-30'));
  });

  testWidgets('a working period locked to its end: the date of new documents '
      'and the one-time hint', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(lockDate: '2025-12-31'),
      store: const {'session.period': '2025-12'},
    );
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.newDateLine, showsText('20.03.2026 (поза робочим періодом)'));
    expect(
      app.screen,
      showsText(
        'Робочий період «Грудень 2025» закрито (дата заборони змін '
        '31.12.2025). Нові документи матимуть дату 20.03.2026 — щоб бачити '
        'їх у журналах, перейдіть до «Березень 2026».',
      ),
    );
    expect(dash.closedHintSwitchButton.label, 'Перейти до березня 2026');
    await dash.closedHintSwitchButton.tap();
    expect(app.store.getString(StoreKeys.period), '2026-03');
    expect(app.store.getString('ui.pref.hint.demoClosedYear'), 'true');
    expect(dash.closedHint, isNotShown);
    expect(dash.periodCard, showsText('Березень 2026'));

    // Back to the closed month: the hint is not shown again.
    final previous = app.shell.buttonWithTooltip('Попередній місяць');
    await previous.tap();
    await previous.tap();
    await previous.tap();
    expect(dash.periodCard, showsText('Грудень 2025'));
    expect(dash.closedHint, isNotShown);
  });

  testWidgets('a demo base names its closed year; «Зрозуміло» hides the hint '
      'for good', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(
        lockDate: '2025-12-31',
        bases: {
          'bases': [
            {
              'id': 'demo-1',
              'name': 'Демо: Приклад Трейд',
              'template': 'demo_trade',
              'templateYear': 2025,
            },
          ],
        },
      ),
      // The database this client opened last (the server has no current
      // database).
      store: {
        'session.period': '2025-12',
        AuthStoreKeys.lastBase(testServer): 'demo-1',
      },
    );
    expect(
      app.screen,
      showsText(
        'Демо-рік 2025 закрито. Нові документи матимуть дату 20.03.2026 — '
        'щоб бачити їх у журналах, перейдіть до «Березень 2026».',
      ),
    );
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.closedHintDismissButton.label, 'Зрозуміло');
    await dash.closedHintDismissButton.tap();
    expect(dash.closedHint, isNotShown);
    expect(app.store.getString(StoreKeys.period), '2025-12');
    expect(app.store.getString('ui.pref.hint.demoClosedYear'), 'true');
  });

  testWidgets('a demo of the current year closed for some '
      'months is not «Демо-рік закрито»', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(
        lockDate: '2026-02-28',
        bases: {
          'bases': [
            {
              'id': 'demo-1',
              'name': 'Демо: Приклад Софт',
              'template': 'demo_it_diia',
              'templateYear': 2026,
            },
          ],
        },
      ),
      store: {
        'session.period': '2026-02',
        AuthStoreKeys.lastBase(testServer): 'demo-1',
      },
    );
    expect(
      app.screen,
      showsText(
        'Робочий період «Лютий 2026» закрито (дата заборони змін '
        '28.02.2026). Нові документи матимуть дату 20.03.2026 — щоб бачити '
        'їх у журналах, перейдіть до «Березень 2026».',
      ),
    );
    expect(app.screen, hidesTextContaining('Демо-рік'));
  });

  testWidgets('an open working period: no hint, new documents get today', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc(lockDate: null));
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.closedHint, isNotShown);
    expect(dash.newDateLine, showsText('20.03.2026'));
  });
}
