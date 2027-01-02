import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/features/fop/fop_api.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/features/fop/fop_page/fop_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_sections.dart';
import '../../../support/permits.dart';
import '../../../support/test_app.dart';
import 'fop_page_harness.dart';

/// A legal entity on the single tax: the server shows it the menu of a
/// legal entity with «Панель платника єдиного податку» (`fop.singleTaxPanelScreen`)
/// as its panel.
FakeRpc _legalSingleTax() {
  final menu = [
    for (final s in recordedSections('trade'))
      {
        ...s,
        'groups': [
          for (final g in asJsonList(s['groups'], 'groups'))
            {
              ...asJsonMap(g),
              'items': [
                for (final i in asJsonList(asJsonMap(g)['items'], 'items'))
                  {
                    ...asJsonMap(i),
                    if (asJsonMap(i)['code'] == 'fop.singleTaxPanelScreen')
                      'visible': true,
                  },
              ],
            },
        ],
      },
  ];
  return _rpc(kind: 'LEGAL')
    ..on('meta.sections', (p) => p['all'] == true ? menu : visibleOnly(menu));
}

/// ФОП 3 групи 5 %: дохід 6 200 000,00 з ліміту 1167 МЗП (ПКУ пп. 3 п. 291.4).
FakeRpc _rpc({
  bool exceeded = false,
  int group = 3,
  bool? employees,
  String kind = 'FOP',
  String? platformNote,
}) {
  final rpc = standardRpc();
  rpc.on('catalog.list', (p) {
    if (p['type'] == 'organization') {
      return page([
        {
          'id': org2Id,
          'code': '0002',
          'name': kind == 'FOP' ? 'ФОП Тестова О. І.' : 'ТОВ «Тест»',
          'isGroup': false,
          'deletionMark': false,
          'data': {
            'kind': kind,
            'edrpou': kind == 'FOP' ? '1234567890' : '12345678',
            'taxSystem': 'SINGLE_$group',
            'vatPayer': false,
            'hasEmployees': ?employees,
          },
        },
      ]);
    }
    return page(const []);
  });
  rpc
    ..on(
      'fop.status.get',
      (p) => {
        'date': p['date'],
        'payer': true,
        'system': 'SINGLE',
        'group': group,
        'rate': 'WITHOUT_VAT',
        'vatPayer': false,
        'label': 'платник єдиного податку 3 групи, ставка 5 %',
        'validFrom': '2026-01-01',
        'document': 'doc-status',
        'limit': {
          'group': 3,
          'limit': '9336000.00',
          'income': exceeded ? '9400000.00' : '6200000.00',
          'remaining': exceeded ? '0.00' : '3136000.00',
          'share': exceeded ? '100.69' : '66.41',
          if (exceeded) 'exceededOn': '2026-03-12',
          if (exceeded) 'transitionOn': '2026-04-01',
          'platformIncomeNote': ?platformNote,
        },
      },
    )
    ..onValue('fop.calendar.get', [
      {
        'due': '2026-02-19',
        'kind': 'single_tax',
        'label': 'Єдиний податок 3 групи',
        'period': 'IV квартал 2025',
        'tax': 'single_tax_fop',
        'accrued': '15000.00',
        'paid': '15000.00',
        'balance': '0.00',
        'status': 'PAID',
      },
      {
        'due': '2026-05-11',
        'kind': 'declaration',
        'label': 'Декларація платника єдиного податку',
        'period': 'I квартал 2026',
        'tax': '',
        'accrued': '0',
        'paid': '0',
        'balance': '0',
        'status': 'DUE',
      },
      {
        'due': '2026-04-20',
        'kind': 'esv',
        'label': 'ЄСВ за себе',
        'period': 'I квартал 2026',
        'tax': 'esv_self',
        'accrued': '5707.02',
        'paid': '0.00',
        'balance': '5707.02',
        'status': 'DUE',
      },
      // A quarter not closed yet (nothing accrued, nothing paid) reads
      // «очікується», not «сплачено».
      {
        'due': '2027-02-19',
        'kind': 'single_tax',
        'label': 'Єдиний податок 3 групи',
        'period': '2026 рік',
        'tax': 'single_tax_fop',
        'accrued': '0.00',
        'paid': '0.00',
        'balance': '0.00',
        'status': 'PENDING',
      },
    ]);
  return rpc;
}

const _store = {'session.period': '2026-03', 'session.organization': org2Id};

void main() {
  testWidgets('the panel shows the status, the limit and the next payments', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/fop', store: _store);
    final fop = app.harness(FopPageHarness.kind);
    expect(rpc.lastParams('fop.status.get'), {
      'org': org2Id,
      'date': '2026-03-20',
    });
    expect(rpc.lastParams('fop.calendar.get'), {'org': org2Id, 'year': 2026});
    expect(
      app.screen,
      showsText('Платник єдиного податку 3 групи, ставка 5 %'),
    );
    expect(
      app.screen.countTextMatching(
        RegExp(r'6.200.000,00 з 9.336.000,00 \(66,41 %\)'),
      ),
      1,
    );
    expect(
      fop.limitText.value,
      matches(RegExp(r'6.200.000,00 з 9.336.000,00 \(66,41 %\)')),
    );
    // The next open obligations by due date: ЄСВ before the declaration.
    final texts = fop.nextCard.texts;
    final esv = texts.indexWhere((t) => t.startsWith('ЄСВ за себе'));
    final decl = texts.indexWhere((t) => t.startsWith('Декларація'));
    expect(esv, greaterThanOrEqualTo(0));
    expect(decl, greaterThan(esv));
    // A line shows the balance still to pay and its due date.
    expect(
      texts[esv],
      matches(
        RegExp(
          r'^ЄСВ за себе за I квартал 2026 — сплатити 5.707,02 до 20\.04\.2026$',
        ),
      ),
    );
    expect(
      texts[decl],
      'Декларація платника єдиного податку за I квартал 2026 — подати до '
      '11.05.2026',
    );
    expect(fop.calendar, isShown);
    expect(app.screen, showsText('сплачено', times: null));
    expect(app.screen, showsText('очікується'));
  });

  testWidgets('without «Створення» the status and the manual income entry '
      'are disabled with the reason of the server', (tester) async {
    final noStatus = refusalOf(
      'Створення',
      'для документів «Податковий статус»',
    );
    final noEntry = refusalOf(
      'Створення',
      'для документів «Запис книги доходів»',
    );
    final rpc = _rpc()
      ..on('doc.list', (p) {
        final types = p['types'];
        if (types is List && types.contains('tax_status')) {
          return createRefused(page(const []), noStatus);
        }
        if (types is List && types.contains('fop.income_entry')) {
          return createRefused(page(const []), noEntry);
        }
        return page(const []);
      });
    final app = await pumpApp(tester, rpc, location: '/fop', store: _store);
    final fop = app.harness(FopPageHarness.kind);
    expect(fop.newStatusButton.isEnabled, isFalse);
    expect(fop.newStatusButton.tooltip, noStatus);
    expect(fop.incomeEntryLink.isEnabled, isFalse);
    expect(fop.incomeEntryLink.tooltip, noEntry);
    // A link that only opens something stays enabled.
    expect(fop.incomeBookLink.isEnabled, isTrue);
  });

  testWidgets('an exceeded limit names the date and the transition '
      '(ПКУ п. 293.4, пп. 298.2.3)', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(exceeded: true),
      location: '/fop',
      store: _store,
    );
    final fop = app.harness(FopPageHarness.kind);
    expect(fop.limitExceeded, isShown);
    expect(app.screen, showsTextContaining('Ліміт перевищено 12.03.2026'));
    expect(app.screen, showsTextContaining('з 01.04.2026'));
    expect(fop.limitExceeded.value, contains('Ліміт перевищено 12.03.2026'));
    expect(fop.limitExceeded.value, contains('з 01.04.2026'));
  });

  testWidgets('the limit names the income through digital platforms it does '
      'not count (ПКУ п. 292.17), only when the server says so', (
    tester,
  ) async {
    const note = 'Програма цього доходу не веде й у ліміті не враховує';
    var app = await pumpApp(
      tester,
      _rpc(platformNote: note),
      location: '/fop',
      store: _store,
    );
    expect(app.harness(FopPageHarness.kind).limitPlatformNote.value, note);

    app = await pumpApp(tester, _rpc(), location: '/fop', store: _store);
    expect(app.harness(FopPageHarness.kind).limitPlatformNote, isNotShown);
  });

  // A legal entity on the single tax is not a ФОП. The title is the label of
  // the panel in the server's menu for the organization; the client does not
  // choose it by the organization's kind.
  testWidgets('a legal entity on the single tax has «Панель платника '
      'єдиного податку», a ФОП — «Панель ФОП»: the label of the menu', (
    tester,
  ) async {
    const legal = 'Панель платника єдиного податку: ліміт, податки, строки';
    var app = await pumpApp(
      tester,
      _legalSingleTax(),
      location: '/fop',
      store: _store,
    );
    expect(app.harness(FopPageHarness.kind).title, legal);
    app = await pumpApp(
      tester,
      _legalSingleTax(),
      location: '/',
      store: _store,
    );
    final open = app.harness(FopDashboardCardHarness.kind).openPanel;
    expect(open.label, legal);
    // A desktop has the room for the whole of it.
    expect(open.rect.width, greaterThan(400));
    // The button has an address, so a script finds it without a screenshot.
    expect(app.screen.hasId('action:dashboard-fop-open'), isTrue);

    const fop = 'Панель ФОП: ліміт, податки, строки';
    app = await pumpApp(tester, _rpc(), location: '/fop', store: _store);
    expect(app.harness(FopPageHarness.kind).title, fop);
    app = await pumpApp(tester, _rpc(), location: '/', store: _store);
    expect(app.harness(FopDashboardCardHarness.kind).openPanel.label, fop);
  });

  testWidgets('«Головне» of a single-tax payer links the panel', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/section/main',
      store: _store,
    );
    // The server's menu for a ФОП (test/support/meta/sections_fop.json) is
    // longer than the window, so the test scrolls to the item.
    await app.screen.openSectionIndex();
    final panel = sectionItem(app.screen, 'processor', 'fop.panelScreen');
    expect(panel, showsText('Панель ФОП: ліміт, податки, строки'));
    await panel.ensureVisible();
    await panel.tap();
    expect(app.location, '/fop');
  });

  testWidgets('«Головна» of a single-tax payer shows the limit and the '
      'nearest payments (fop.md §20.2)', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/', store: _store);
    final dashboard = app.harness(FopDashboardCardHarness.kind);
    expect(dashboard.card, isShown);
    expect(
      app.screen.countTextMatching(
        RegExp(r'Ліміт: 6.200.000,00 з 9.336.000,00'),
      ),
      1,
    );
    expect(
      dashboard.limit.value,
      matches(RegExp(r'Ліміт: 6.200.000,00 з 9.336.000,00')),
    );
    // The amount is to pay
    expect(
      app.screen,
      showsTextContaining('ЄСВ за себе за I квартал 2026 — сплатити 5'),
    );
  });

  test('the panel date is the end of the period, but not after today', () {
    expect(
      fopPanelDate(Period(2025, 12), DateTime(2026, 10, 30)),
      '2025-12-31',
    );
    expect(
      fopPanelDate(Period(2026, 10), DateTime(2026, 10, 30)),
      '2026-10-30',
    );
  });

  test('upcoming on the panel date: unpaid past deadlines first, then '
      'payments and declarations by deadline', () {
    FopObligation o(
      String due,
      String status,
      String label, {
      String kind = 'esv',
    }) => FopObligation(
      due: due,
      kind: kind,
      label: label,
      period: '',
      accrued: '1',
      paid: '0',
      balance: '1',
      status: FopObligationStatus.parse(status),
    );
    final list = upcomingObligations([
      o('2026-05-01', 'OVERDUE', 'C'),
      o('2026-01-01', 'PAID', 'paid'),
      o('2026-04-01', 'DUE', 'B'),
      o('2026-02-01', 'OVERDUE', 'A'),
      o('2026-03-01', 'PAST', 'old declaration', kind: 'declaration'),
      o('2026-04-10', 'PAST', 'D', kind: 'declaration'),
      o('2026-06-01', 'DUE', 'E'),
    ], '2026-03-20');
    // The server marks C overdue as of its own date; on 20.03.2026 it is
    // still ahead.
    expect([for (final x in list) x.label], ['A', 'B', 'D']);

    // The list is not cut inside the day of its third item: the single tax and
    // the levy, both on 19.11, are shown, in the server's order.
    final september = upcomingObligations([
      o('2026-10-19', 'OVERDUE', 'ЄСВ'),
      o('2026-11-09', 'DUE', 'Декларація', kind: 'declaration'),
      o('2026-11-19', 'DUE', 'ЄП', kind: 'single_tax'),
      o('2026-11-19', 'DUE', 'ВЗ', kind: 'military_levy'),
      o('2027-01-19', 'DUE', 'ЄСВ IV'),
    ], '2026-09-30');
    expect(
      [for (final x in september) x.label],
      ['ЄСВ', 'Декларація', 'ЄП', 'ВЗ'],
    );
  });

  testWidgets(
    '«Податкова відпустка» only for groups 1–2 without employees (п. 295.5 ПКУ)',
    (tester) async {
      var app = await pumpApp(tester, _rpc(), location: '/fop', store: _store);
      var fop = app.harness(FopPageHarness.kind);
      expect(fop.holidayLink, isNotShown, reason: 'group 3');
      expect(fop.incomeBookLink, isShown);

      app = await pumpApp(
        tester,
        _rpc(group: 2, employees: true),
        location: '/fop',
        store: _store,
      );
      fop = app.harness(FopPageHarness.kind);
      expect(fop.holidayLink, isNotShown, reason: 'group 2 with employees');

      app = await pumpApp(
        tester,
        _rpc(group: 2, employees: false),
        location: '/fop',
        store: _store,
      );
      fop = app.harness(FopPageHarness.kind);
      expect(fop.holidayLink, isShown);
    },
  );

  testWidgets('the cards of the panel share the whole width of the page; on '
      'a narrow one they stack', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/fop', store: _store);
    final fop = app.harness(FopPageHarness.kind);
    final status = fop.statusCard.rect;
    final limit = fop.limitCard.rect;
    final next = fop.nextCard.rect;
    // One row, equal widths, wider than the old fixed 360 px.
    expect(status.top, limit.top);
    expect(limit.top, next.top);
    expect(status.width, closeTo(next.width, 1));
    expect(status.width, greaterThan(360));
    // The row reaches the right edge of the calendar below it.
    expect(next.right, closeTo(fop.calendar.rect.right, 24));

    expect(panelCardWidth(1000, 3), closeTo((1000 - 2 * 16) / 3, 16));
    expect(panelCardWidth(500, 3), closeTo(500, 1));
    // Two fit in a row, and the third takes the whole row below them (a tablet
    // held upright), not half of it.
    expect(panelCardWidth(700, 3), closeTo((700 - DsPage.gap) / 2, 1));
    expect(panelCardWidth(700, 3, index: 2), closeTo(700, 1));
  });

  // On a phone the amounts and the state of the calendar were behind the right
  // edge.
  testWidgets('a phone: the calendar is a card a line — the due date and '
      'what, the balance, the period and the state', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/fop',
      store: _store,
      window: WindowSize.phone,
    );
    final calendar = await app.harness(FopPageHarness.kind).scrollToCalendar();
    expect(calendar.showsCards, isTrue);
    final esv = calendar.card(calendar.rowWithText('ЄСВ за себе').position);
    expect(esv.title, '20.04.2026 · ЄСВ за себе');
    expect(esv.amount.replaceAll(RegExp(r'\s'), ''), '5707,02');
    expect(esv.detail, startsWith('I квартал 2026 · '));
  });

  testWidgets('the desktop: the calendar is a table, its columns in their '
      'order', (tester) async {
    final app = await pumpApp(tester, _rpc(), location: '/fop', store: _store);
    final calendar = app.harness(FopPageHarness.kind).calendarTable;
    expect(calendar.showsCards, isFalse);
    expect(calendar.shownColumns, calendar.columns);
  });
}
