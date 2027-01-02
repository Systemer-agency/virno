import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/dashboard/dashboard_data.dart';
import 'package:oblik/shell/routes.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/fixtures_auth.dart';
import '../../../support/test_app.dart';
import '../../closing/closing_fixtures.dart';
import 'dashboard_page_harness.dart';

const _nb = ' ';

/// The March `report.keyBalance.list` as the server computes it (figures chosen
/// by hand): the balances expanded by the analytics (681 has «Альфа» 3 000,00
/// Кт + «Бета» 1 200,00 Кт and «Гама» 150,00 Дт, so its credit is 4 200,00, not
/// the net 4 050,00), the money of 30 + 31 (1 500,50 + 120 000,00) and the
/// balance of 00 (the opening balances were entered balanced, so there is no
/// warning).
JsonMap _keyBalances({String money = '121500.50', String opening = '0.00'}) => {
  'date': '2026-03-31',
  'accounts': [
    {'account': '30', 'debit': '1500.50', 'credit': '0.00'},
    {'account': '31', 'debit': '120000.00', 'credit': '0.00'},
    {'account': '36', 'debit': '48200.00', 'credit': '0.00'},
    {'account': '63', 'debit': '0.00', 'credit': '35750.25'},
    {'account': '681', 'debit': '150.00', 'credit': '4200.00'},
    {'account': '371', 'debit': '2500.00', 'credit': '0.00'},
  ],
  'money': money,
  'opening': opening,
};

JsonMap _draft(String id, String number, String date, String total) => {
  'id': id,
  'type': 'trade.sales_invoice',
  'typeLabel': 'Реалізація товарів і послуг',
  'number': number,
  'date': date,
  'status': 'DRAFT',
  'deletionMark': false,
  'total': total,
  r'counterparty$': 'ТОВ «Альфа»',
  'comment': '',
};

FakeRpc _rpc() {
  final rpc = closingRpc()
    ..on(
      'doc.list',
      (p) => _outsideQuery(p)
          ? {'items': <Object?>[], 'total': 0}
          : {
              'items': [
                _draft(invoiceId, 'РН-000031', '2026-03-12', '1200.00'),
                _draft(draftId, 'РН-000032', '2026-03-18', '480.00'),
              ],
              'total': 12,
            },
    )
    ..onValue('period.lock.get', {'org': orgId, 'lockDate': '2026-02-28'})
    ..onValue('vat.deadline.list', [
      {
        'docId': invoiceId,
        'number': 'ПН-0012',
        'deadline': '2026-03-31',
        'status': 'NOT_SUBMITTED',
      },
      {
        'docId': paymentId,
        'number': 'ПН-0005',
        'deadline': '2026-03-15',
        'status': 'REGISTERED',
      },
      {
        'docId': draftId,
        'number': 'ПН-0007',
        'deadline': '2026-03-15',
        'status': 'NOT_SUBMITTED',
      },
      {
        'docId': alphaId,
        'number': 'ПН-0010',
        'deadline': '2026-03-22',
        'status': 'SUSPENDED',
      },
    ])
    ..onValue('doc.get', invoiceJson());
  rpc.on('report.keyBalance.list', (_) => _keyBalances());
  return rpc;
}

/// `doc.list` of the drafts before or after the working period (one side
/// of the dates only).
bool _outsideQuery(JsonMap p) => (p['from'] == null) != (p['to'] == null);

/// The `doc.list` of the unposted documents of the working period.
JsonMap _unpostedParams(FakeRpc rpc) =>
    rpc.paramsOf('doc.list').lastWhere((p) => !_outsideQuery(p));

void main() {
  testWidgets('dashboard shows the organization, period, closing, balances, '
      'unposted documents and VAT deadlines', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc);
    final screen = app.screen;
    final dash = app.harness(DashboardPageHarness.kind);

    // Organization overview from catalog metadata.
    final org = dash.orgCard;
    expect(org, showsText('Найменування'));
    expect(org, showsText('ЄДРПОУ / РНОКПП'));
    expect(org, showsText('12345678'));
    expect(org, showsText('Платник ПДВ'));
    expect(org, showsText('Так'));

    // Working period.
    final period = dash.periodCard;
    expect(period, showsText('Поточний період'));
    expect(period, showsText('Березень 2026'));
    expect(period, showsText('Відкритий'));
    expect(period, showsText('1 помилка, 1 попередження, 1 повідомлення'));
    expect(period, showsText('28.02.2026'));
    expect(period, showsText('12'));
    // «Нові документи датуються» and «Дата сервера».
    expect(period, showsText('20.03.2026', times: 2));
    expect(period, showsText('Нові документи датуються'));
    expect(dash.outsideDrafts, isNotShown);
    expect(dash.closedHint, isNotShown);
    expect(rpc.lastParams('period.lock.get'), {'org': orgId});

    // Closing of the year.
    expect(screen, showsText('Закрито 2 з 12 місяців, останній — Лютий 2026'));
    expect(screen, showsText('Потребують уваги: Березень 2026'));
    expect(rpc.lastParams('closing.month.list'), {'org': orgId, 'year': 2026});

    // The key balances come from one `report.keyBalance.list` at the end of
    // March, with the figures as the server gives them.
    expect(screen, showsText('Ключові залишки на 31.03.2026, грн'));
    expect(dash.openingImbalance, isNotShown);
    expect(rpc.paramsOf('report.keyBalance.list'), [
      {'org': orgId, 'date': '2026-03-31', 'ifNoneMatch': '-'},
    ]);
    expect(rpc.count('report.run'), 0);
    // 1 500,50 + 120 000,00 = 121 500,50.
    expect(dash.moneyTile, showsText('121${_nb}500,50'));
    expect(dash.moneyTile, showsText('1${_nb}500,50'));
    expect(dash.moneyTile, showsText('120${_nb}000,00'));
    expect(dash.receivablesTile, showsText('48${_nb}200,00'));
    // Advances received: credit of 681, expanded 3 000,00 + 1 200,00 =
    // 4 200,00 (not the net 4 050,00 and not the credit of 36).
    expect(dash.receivablesTile, showsText('Аванси отримані (681)'));
    expect(dash.receivablesTile, showsText('4${_nb}200,00'));
    expect(dash.payablesTile, showsText('35${_nb}750,25'));
    // Advances issued: debit of 371.
    expect(dash.payablesTile, showsText('Аванси видані (371)'));
    expect(dash.payablesTile, showsText('2${_nb}500,00'));

    // Unposted documents of the period.
    expect(_unpostedParams(rpc), {
      'org': orgId,
      'from': '2026-03-01',
      'to': '2026-03-31',
      'status': 'DRAFT',
      'limit': 8,
      'offset': 0,
    });
    expect(screen, showsText('Непроведені документи (12)'));
    expect(screen, showsText('РН-000031'));
    expect(screen, showsText('1${_nb}200,00'));
    expect(screen, showsText('Усі (12) →'));

    // VAT: registered invoices hidden, earliest deadline first.
    expect(rpc.lastParams('vat.deadline.list'), {
      'org': orgId,
      'from': '2026-02-01',
      'to': '2026-03-31',
    });
    expect(screen, showsText('Очікують реєстрації: 3, з них прострочено: 1'));
    expect(screen, hidesText('ПН-0005'));
    // The rows top to bottom: the earliest deadline first.
    final vat = dash.vatTable;
    final numbers = [
      for (final n in ['ПН-0007', 'ПН-0010', 'ПН-0012'])
        vat.rowWithText(n).rect.top,
    ];
    expect(numbers[0] < numbers[1] && numbers[1] < numbers[2], isTrue);
    // Today is 20.03.2026 (server date).
    expect(screen, showsText('прострочено на 5 дн.'));
    expect(screen, showsText('залишилось 2 дн.'));
    expect(screen, showsText('залишилось 11 дн.'));
    expect(screen, showsText('Зупинено'));
    expect(screen, showsText('Не подано', times: 2));
  });

  testWidgets(
    'no deadlines of the reporting calendar: the dashboard asks '
    'the VAT deadlines, not review.attention.list or regforms.calendar.list',
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(tester, rpc);

      expect(
        app.harness(DashboardPageHarness.kind).periodCard,
        showsText('Березень 2026'),
      );
      expect(rpc.count('vat.deadline.list'), greaterThan(0));
      // «Потребує уваги» of the deadlines lives in «Звітність» and the calendar
      // itself (help «Регламентована звітність», «Обмеження»)
      expect(rpc.count('review.attention.list'), 0);
      expect(rpc.count('regforms.calendar.list'), 0);
    },
  );

  testWidgets('the buttons of the cards have their addresses `action:<key>`: '
      'a script reads and presses them without a screenshot (ui-builders.md '
      '§5.1)', (tester) async {
    final app = await pumpApp(tester, _rpc());
    final dash = app.harness(DashboardPageHarness.kind);
    expect(
      dash.semanticsIds,
      containsAll([
        'action:dash-org-all',
        'action:dash-period-closing',
        'action:dash-closing-open',
        'action:dash-unposted-journal',
        'action:dash-unposted-all',
        'action:dash-vat-open',
        'action:dash-favourites-reports',
      ]),
    );
    // The harness finds a button by its address first.
    expect(dash.unpostedJournalButton.label, 'Журнал документів');
    await dash.unpostedJournalButton.tap();
    expect(app.location, '/documents');
  });

  testWidgets('balances drill down to the trial balance of the account', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc());
    final dash = app.harness(DashboardPageHarness.kind);
    await dash.moneyTile.line('Каса (30)').tap();
    expect(
      app.location,
      '/reports/trial_balance?from=2026-03-01&to=2026-03-31&account=30&run=1',
    );

    await app.shell.openSection('main');
    await dash.receivablesTile.amount.tap();
    expect(
      app.location,
      '/reports/trial_balance?from=2026-03-01&to=2026-03-31&account=36'
      '&detail1=counterparty&run=1',
    );

    await app.shell.openSection('main');
    await dash.receivablesTile.line('Аванси отримані (681)').tap();
    expect(
      app.location,
      '/reports/trial_balance?from=2026-03-01&to=2026-03-31&account=681'
      '&detail1=counterparty&run=1',
    );
  });

  testWidgets('the balances the server refuses: the card says why and '
      'offers «Повторити»; the other cards stay', (tester) async {
    final rpc = _rpc()
      ..onError(
        'report.keyBalance.list',
        const RpcException(
          code: RpcErrorCode.notFound,
          message: 'Організацію не знайдено',
        ),
      );
    final app = await pumpApp(tester, rpc);
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.balancesError, showsText('Організацію не знайдено'));
    expect(dash.unpostedCard, isShown);
    rpc.on('report.keyBalance.list', (_) => _keyBalances());
    await dash.balancesError.retry();
    expect(dash.moneyTile, showsText('121${_nb}500,50'));
  });

  testWidgets('«notModified» keeps the balances as they are; the first change '
      'asks at once, the changes within a second after it make one request', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc);
    final dash = app.harness(DashboardPageHarness.kind);
    expect(rpc.count('report.keyBalance.list'), 1);
    final etag = FakeRpc.etagOf(_keyBalances());

    // The first change, a colleague's or one's own, asks immediately, with the
    // etag of the response shown; the same figures give «not modified», and the
    // card stays as it was.
    app.feed.pushAll([
      {'entity': 'DOCUMENT', 'id': invoiceId, 'action': 'POSTED'},
      {'entity': 'DOCUMENT', 'id': paymentId, 'action': 'POSTED'},
    ]);
    await tester.pump();
    await tester.pump();
    expect(rpc.count('report.keyBalance.list'), 2);
    expect(rpc.lastParams('report.keyBalance.list')['ifNoneMatch'], etag);
    expect(dash.moneyTile, showsText('121${_nb}500,50'));

    // Changes within the second after it are not asked about yet…
    await tester.pump(const Duration(milliseconds: 300));
    app.feed.push({'entity': 'CLOSING', 'id': orgId, 'action': 'UPDATED'});
    await tester.pump(const Duration(milliseconds: 300));
    expect(rpc.count('report.keyBalance.list'), 2);
    // …and are asked about once, when the second ends.
    await tester.pump(const Duration(milliseconds: 500));
    await tester.pumpAndSettle();
    expect(rpc.count('report.keyBalance.list'), 3);

    // After a quiet second, a change that moves the money is asked about
    // immediately, and the card shows the server's new figure.
    await tester.pump(KeyBalancesNotifier.followDelay);
    rpc.on('report.keyBalance.list', (_) => _keyBalances(money: '125500.50'));
    app.feed.push({'entity': 'DOCUMENT', 'id': invoiceId, 'action': 'POSTED'});
    await tester.pump();
    await tester.pumpAndSettle();
    expect(rpc.count('report.keyBalance.list'), 4);
    expect(dash.moneyTile, showsText('125${_nb}500,50'));
    // The window of the last change ends with nothing to ask.
    await tester.pump(KeyBalancesNotifier.followDelay);
    expect(rpc.count('report.keyBalance.list'), 4);
  });

  testWidgets('back on «Робочий стіл» the key balances are asked once more '
      '(conditionally): one\'s own posting shows at once', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc);
    final dash = app.harness(DashboardPageHarness.kind);
    expect(rpc.count('report.keyBalance.list'), 1);
    final etag = FakeRpc.etagOf(_keyBalances());

    // Away to the journal; a document posted there moves the money.
    app.router.go(AppRoutes.documents);
    await tester.pumpAndSettle();
    rpc.on('report.keyBalance.list', (_) => _keyBalances(money: '125500.50'));
    // Coming back does not wait for a poll: it makes one conditional read with
    // the kept etag.
    app.router.go('/');
    await tester.pump();
    await tester.pumpAndSettle();
    expect(rpc.count('report.keyBalance.list'), 2);
    expect(rpc.lastParams('report.keyBalance.list')['ifNoneMatch'], etag);
    expect(dash.moneyTile, showsText('125${_nb}500,50'));
  });

  testWidgets('the party column of the unposted documents is named by their '
      'rows: a payroll draft names an employee', (tester) async {
    // The rule of «Нещодавні» (DocListItem.partyColumnLabel)
    final rpc = _rpc()
      ..on(
        'doc.list',
        (p) => _outsideQuery(p)
            ? {'items': <Object?>[], 'total': 0}
            : {
                'items': [
                  _draft(invoiceId, 'РН-000031', '2026-03-12', '1200.00'),
                  {
                    ..._draft(draftId, 'ВЗ-000004', '2026-03-18', '480.00'),
                    'type': 'payroll.salary_payout',
                    'typeLabel': 'Виплата зарплати',
                    r'counterparty$': null,
                    r'party$': 'Мельник Ольга Сергіївна',
                  },
                ],
                'total': 2,
              },
      );
    final app = await pumpApp(tester, rpc);
    final table = app.harness(DashboardPageHarness.kind).unpostedTable;
    expect(table.columnTexts('Контрагент або працівник'), [
      'ТОВ «Альфа»',
      'Мельник Ольга Сергіївна',
    ]);
  });

  testWidgets('unposted documents and VAT invoices open with Enter', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc());
    final dash = app.harness(DashboardPageHarness.kind);
    await dash.unpostedTable.rowWithText('РН-000031').select();
    await dash.keys.enter();
    expect(app.location, '/documents/$invoiceId');

    app.router.pop();
    await tester.pumpAndSettle();
    await dash.vatTable.rowWithText('ПН-0007').ensureVisible();
    await dash.vatTable.rowWithText('ПН-0007').select();
    await dash.keys.enter();
    expect(app.location, '/documents/$draftId');
  });

  // The unposted documents belong to the signed-in user. Another user in the
  // same window does not see the drafts of the previous one while her own
  // drafts load (`keepForSession`; `AsyncValue` keeps the previous response of
  // a provider that is never disposed).
  testWidgets('«Вийти», another person signs in: the unposted documents of '
      'the previous one are not shown while hers load', (tester) async {
    final rpc = withAuth(_rpc(), signedIn: olegId);
    final app = await pumpApp(
      tester,
      rpc,
      store: {
        'session.period': '2026-03',
        AuthStoreKeys.lastBase(testServer): baseId,
        AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$olegId',
      },
    );
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.unpostedTable, showsText('РН-000031'));

    final hers = Completer<JsonMap>();
    rpc.on(
      'doc.list',
      (p) =>
          _outsideQuery(p) ? {'items': <Object?>[], 'total': 0} : hers.future,
    );
    await app.screen.logOut();
    await app.login.user(annaId).tap();
    await app.login.password.enterText('secret9');
    await app.login.repeat.enterText('secret9');
    // Her drafts are on their way: the card waits for them (an indicator
    // that never settles).
    HarnessSettle.framesOnly();
    await app.login.keys.enter();
    expect(app.location, '/');
    expect(dash.unpostedCard, isShown);
    expect(dash.unpostedCard, isNot(showsText('РН-000031')));
    expect(dash.periodCard, isNot(showsText('12')));

    hers.complete({
      'items': [_draft(draftId, 'РН-000040', '2026-03-19', '90.00')],
      'total': 1,
    });
    HarnessSettle.reset();
    await app.screen.settle();
    expect(dash.unpostedTable, showsText('РН-000040'));
    expect(dash.unpostedTable, isNot(showsText('РН-000031')));
  });

  testWidgets('a month of the strip opens it on the closing page', (
    tester,
  ) async {
    final app = await pumpApp(tester, _rpc());
    await app.harness(DashboardPageHarness.kind).closingMonth('2026-01').tap();
    expect(app.location, '/closing?period=2026-01');
    expect(app.screen, showsText('Січень 2026 — Закритий'));
  });

  testWidgets('organizations that do not pay VAT skip the deadlines', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      store: const {
        'session.period': '2026-03',
        'session.organization': org2Id,
      },
    );
    final dash = app.harness(DashboardPageHarness.kind);
    // No VAT card at all for a non-payer.
    expect(dash.vatCard, isNotShown);
    expect(app.screen, hidesText('Реєстрація податкових накладних'));
    expect(dash.unpostedCard, isShown);
    expect(rpc.count('vat.deadline.list'), 0);
    expect(_unpostedParams(rpc)['org'], org2Id);
  });

  testWidgets('a type that is never posted is no '
      'unposted document', (tester) async {
    final rpc = _rpc()
      ..onValue('meta.documentTypes', [
        ...documentTypes,
        {
          'code': 'trade.customer_invoice',
          'label': 'Рахунок покупцю',
          'labelPlural': 'Рахунки покупцям',
          'module': 'trade',
          'postable': false,
          'fields': <Object?>[],
        },
      ]);
    await pumpApp(tester, rpc);
    final types = _unpostedParams(rpc)['types'] as List<Object?>;
    expect(types, contains('trade.sales_invoice'));
    expect(types, isNot(contains('trade.customer_invoice')));
    // The drafts outside the working period use the same types.
    for (final p in rpc.paramsOf('doc.list').where(_outsideQuery)) {
      expect(p['types'], types);
    }
  });

  testWidgets('empty period: everything posted and registered', (tester) async {
    final rpc = _rpc()
      ..onValue('doc.list', {'items': <Object?>[], 'total': 0})
      ..onValue('vat.deadline.list', <Object?>[])
      ..onValue('period.lock.get', {'org': orgId, 'lockDate': null});
    final app = await pumpApp(tester, rpc);
    final screen = app.screen;
    expect(screen, showsText('Усі документи періоду проведено'));
    expect(screen, showsText('Незареєстрованих податкових накладних немає'));
    expect(screen, showsText('не встановлено'));
    expect(
      app.harness(DashboardPageHarness.kind).unpostedCard,
      showsText('Непроведені документи'),
    );
  });

  testWidgets('Ctrl+Shift+F5 and server notifications refresh the dashboard', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc);
    final before = rpc.count('doc.list');
    // The unposted documents of the period and the drafts before and after
    // it.
    await app.harness(DashboardPageHarness.kind).refreshByKey();
    expect(rpc.count('doc.list'), before + 3);
    // The key balances, twice: at the start and by the key.
    expect(rpc.count('report.keyBalance.list'), 2);

    app.feed.push({'entity': 'DOCUMENT', 'id': invoiceId, 'action': 'POSTED'});
    await tester.pumpAndSettle();
    expect(rpc.count('doc.list'), before + 6);
  });

  testWidgets('a failed panel offers retry without breaking the page', (
    tester,
  ) async {
    final rpc = _rpc()
      ..onError(
        'doc.list',
        const RpcException(
          code: RpcErrorCode.network,
          message: 'Немає зв\'язку',
        ),
      );
    final app = await pumpApp(tester, rpc);
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.unpostedCard, showsText('Немає зв\'язку'));
    expect(
      app.screen,
      showsText('Очікують реєстрації: 3, з них прострочено: 1'),
    );
    rpc.on('doc.list', (_) => {'items': <Object?>[], 'total': 0});
    expect(dash.unpostedError.retryButton.label, 'Повторити');
    await dash.unpostedError.retry();
    expect(app.screen, showsText('Усі документи періоду проведено'));
  });

  testWidgets('favourite reports are listed and open', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      store: const {
        'session.period': '2026-03',
        'reports.favourites': '["account_card","unknown_report"]',
      },
    );
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.favourite('account_card'), isShown);
    expect(dash.favouritesCard, showsText('Картка рахунку'));
    // A code that the server's menu does not have (unknown, or a report the
    // user may not run) is not offered.
    expect(dash.favouritesCard, hidesText('unknown_report'));
    await dash.favourite('account_card').ensureVisible();
    await dash.favourite('account_card').tap();
    expect(app.location, '/reports/account_card');
  });

  testWidgets('no organizations: the first-run cards are shown', (
    tester,
  ) async {
    final rpc = _rpc()..on('catalog.list', (_) => page(const []));
    final app = await pumpApp(tester, rpc);
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.firstRun.step, 'start');
    expect(dash.firstRun.demoCard, isShown);
    // The database was created empty for one's own company, so Enter proceeds
    // with it.
    expect(dash.firstRun.ownCard.hasFocus, isTrue);
    await dash.firstRun.startOwn();
    expect(app.location, '/setup');
  });

  testWidgets('no organization yet, but «Нова організація» was begun and '
      'left: the base opens there, nothing is asked again', (tester) async {
    final rpc = _rpc()
      ..on('catalog.list', (_) => page(const []))
      ..onValue('setup.draft.get', {
        'key': 'new_org',
        'draft': {'version': 3, 'legalForm': 'fop'},
      });
    final app = await pumpApp(tester, rpc);
    expect(app.location, '/setup');
    expect(app.screen.has(DashboardPageHarness.kind), isFalse);
  });

  // «панель без права на свій звіт чи журнал зникає; порожнього місця не
  // лишає». A cashier may only view bank documents, and the server's menu
  // (`meta.sections {all: true}`) has nothing else. So the closing, key
  // balances (`trial_balance`), journal and VAT panels disappear, the
  // organization card does not open the organization, and nothing is asked
  // about them. Drafts are counted only for the viewable types (the server
  // rejects a filter by another type).
  testWidgets('a narrow role: the panels without the right go and their data '
      'are not asked', (tester) async {
    final rpc = _rpc()
      ..onValue('meta.sections', [
        {
          'code': 'main',
          'label': 'Головне',
          'order': 0,
          'groups': [
            {
              'code': 'processors',
              'label': 'Обробки',
              'items': [
                {
                  'kind': 'PROCESSOR',
                  'code': 'main.dashboard',
                  'label': 'Робочий стіл',
                  'route': '/',
                },
              ],
            },
          ],
        },
        {
          'code': 'cash',
          'label': 'Гроші',
          'order': 10,
          'groups': [
            {
              'code': 'documents',
              'label': 'Документи',
              'items': [
                {
                  'kind': 'DOCUMENT',
                  'code': 'cash.bank_receipt',
                  'label': 'Надходження на рахунок',
                  'create': true,
                },
              ],
            },
          ],
        },
      ]);
    final app = await pumpApp(
      tester,
      rpc,
      store: const {
        'session.period': '2026-03',
        'reports.favourites': '["account_card"]',
      },
    );
    final dash = app.harness(DashboardPageHarness.kind);
    expect(dash.periodCard, isShown);
    expect(dash.orgCard, isShown);
    expect(dash.favouritesCard, isShown);
    expect(dash.closingCard, isNotShown);
    expect(dash.balancesCard, isNotShown);
    expect(dash.unpostedCard, isNotShown);
    expect(dash.vatCard, isNotShown);
    expect(dash.orgAllButton, isNotShown);
    expect(dash.periodClosingButton, isNotShown);
    expect(dash.favourite('account_card'), isNotShown);
    expect(rpc.count('closing.month.list'), 0);
    expect(rpc.count('report.keyBalance.list'), 0);
    expect(rpc.count('vat.deadline.list'), 0);
    expect(rpc.paramsOf('doc.list'), isNotEmpty);
    for (final p in rpc.paramsOf('doc.list')) {
      expect(p['types'], ['cash.bank_receipt']);
    }
  });
}
