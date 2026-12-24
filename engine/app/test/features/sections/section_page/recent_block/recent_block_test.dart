// Checks the «Нещодавні» block of a section's workplace: «Мої» holds the
// documents the user opened, read through `doc.list {ids}`; «Усі» shows
// «Останні в розділі»; a phone shows exactly five cards, and a finger swiping
// over them scrolls the page.
import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart' show AppLifecycleState;
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/page_exit.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui_prefs.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/features/sections/recent_documents.dart';
import 'package:oblik/features/sections/section_page/recent_block/recent_block.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/fixtures_auth.dart';
import '../../../../support/fixtures_workspace.dart';
import '../../../../support/test_app.dart';
import '../section_page_harness.dart';

String _id(int i) =>
    '0192f000-0000-7000-8000-${(0xd00 + i).toRadixString(16).padLeft(12, '0')}';

/// [count] invoices of the section, the newest first (as the journal).
List<JsonMap> _docs(int count) => [
  for (var i = count - 1; i >= 0; i--)
    {
      'id': _id(i),
      'type': 'trade.sales_invoice',
      'typeLabel': 'Реалізація товарів і послуг',
      'number': 'РН-${(100 + i).toString().padLeft(6, '0')}',
      'date': '2026-03-${(1 + i % 28).toString().padLeft(2, '0')}',
      'status': 'POSTED',
      'total': '1200.00',
      r'counterparty$': 'ТОВ «Бета-Опт»',
    },
];

JsonMap _visit(String id, String at, {String type = 'trade.sales_invoice'}) => {
  'id': id,
  'type': type,
  'at': at,
};

/// A server with [docs] in the «Продаж» section and [stored] as the user's
/// `recentDocuments`; `doc.list {ids}` returns the documents it has among the
/// ids, in the order of the journal.
FakeRpc _rpc({List<JsonMap>? docs, List<JsonMap>? stored}) {
  final all = docs ?? _docs(8);
  var base = stored;
  final rpc = standardRpc()
    ..on(
      'ui.prefs.get',
      (p) => {
        'values': {UiPrefKeys.recentDocuments: ?base},
      },
    )
    ..on('ui.prefs.set', (p) {
      final values = asJsonMap(p['values']);
      base = [
        for (final v in asJsonList(values[UiPrefKeys.recentDocuments]))
          asJsonMap(v),
      ];
      return {'values': values};
    })
    ..on('doc.list', (p) {
      final ids = p['ids'];
      if (ids is! List) return page(all);
      return page([
        for (final d in all)
          if (ids.contains(d['id'])) d,
      ]);
    });
  fakeWorkspace(rpc);
  fakeSignals(rpc, const {});
  return rpc;
}

Future<(TestApp, RecentBlockHarness)> _open(
  WidgetTester tester,
  FakeRpc rpc, {
  Size window = const Size(1440, 900),
  List<Override> overrides = const [],
  Map<String, String> store = const {'session.period': '2026-03'},
}) async {
  final app = await pumpApp(
    tester,
    rpc,
    location: '/section/sales',
    window: window,
    overrides: overrides,
    store: store,
  );
  return (app, app.harness(SectionPageHarness.kind).recentBlock);
}

/// The writes of `recentDocuments` (a form writes its own layout too).
List<JsonMap> _writes(FakeRpc rpc) => [
  for (final p in rpc.paramsOf('ui.prefs.set'))
    if (asJsonMap(p['values']).containsKey(UiPrefKeys.recentDocuments)) p,
];

/// The page of the web client; every watcher is notified (both the poller and
/// «Нещодавні» watch it).
class _FakePage implements PageExitSource {
  final _exits = <void Function()>[];

  @override
  void Function() watch({
    required void Function() onExit,
    required void Function() onReturn,
  }) {
    _exits.add(onExit);
    return () => _exits.remove(onExit);
  }

  void exit() {
    for (final f in [..._exits]) {
      f();
    }
  }
}

void main() {
  setUp(() => RecentVisits.now = () => DateTime.utc(2026, 3, 20, 10, 15));
  tearDown(() => RecentVisits.now = DateTime.now);

  testWidgets('no documents yet: the empty table points to «Створити»; '
      '«Усі документи розділу» opens the journal of the section', (
    tester,
  ) async {
    final (app, recent) = await _open(tester, _rpc(docs: const []));
    expect(recent.title.text, 'Нещодавні');
    expect(recent.caption.text, 'Останні в розділі');
    expect(
      recent.table.emptyText,
      'Документів розділу ще немає. Створіть перший — клавіша 1 або картка в '
      'блоці «Створити».',
    );
    await recent.allDocuments.tap();
    expect(app.location, '/documents?section=sales');
    expect(app.journal.title, 'Документи розділу «Продаж»');
  });

  testWidgets('a section without cards points to the «+» of the index', (
    tester,
  ) async {
    final rpc = standardRpc()..on('doc.list', (p) => page(const []));
    final app = await pumpApp(tester, rpc, location: '/section/purchases');
    final recent = app.harness(SectionPageHarness.kind).recentBlock;
    expect(recent.table.emptyText, contains('кнопкою «+» біля виду документа'));
  });

  testWidgets('a phone without documents points to the floating button '
      '«＋ Створити», not to a block «Створити» it has not', (tester) async {
    final (_, recent) = await _open(
      tester,
      _rpc(docs: const []),
      window: WindowSize.phone,
    );
    expect(
      recent.table.emptyText,
      'Документів розділу ще немає. Створіть перший кнопкою «＋ Створити» '
      'внизу екрана.',
    );
  });

  testWidgets('the column of the party is named by what the rows hold: '
      '«Працівник» for payroll documents, none when nobody is named ('
      '«Зарплата» showed employees under «Контрагент»)', (tester) async {
    JsonMap doc(int i, Map<String, Object> party) => {
      'id': _id(i),
      'type': 'trade.sales_invoice',
      'typeLabel': 'Нарахування зарплати',
      'number': 'НЗ-00000$i',
      'date': '2026-03-0${i + 1}',
      'status': 'POSTED',
      'total': '30000.00',
      ...party,
    };
    final (_, recent) = await _open(
      tester,
      _rpc(
        docs: [
          doc(1, {r'party$': 'Бондаренко Олена Петрівна та ще 2'}),
          doc(0, {r'party$': 'Ковальчук Андрій Іванович'}),
        ],
      ),
    );
    expect(recent.table.columns, contains('Працівник'));
    expect(recent.table.columns, isNot(contains('Контрагент')));
    expect(recent.table.columnTexts('Працівник'), [
      'Бондаренко Олена Петрівна та ще 2',
      'Ковальчук Андрій Іванович',
    ]);
  });

  testWidgets('the columns: date, internal №, operation, sum, party, comment; '
      'the date of creation, the author and who changed it are there to '
      'choose', (tester) async {
    final docs = [
      {
        'id': _id(0),
        'type': 'cash.bank_payment',
        'typeLabel': 'Списання з банківського рахунку',
        'number': 'ПД-000001',
        'date': '2026-03-02',
        'status': 'POSTED',
        'total': '500.00',
        'operation': 'SUPPLIER_PAYMENT',
        r'operation$': 'Оплата постачальнику',
        r'counterparty$': 'ТОВ «Бета-Опт»',
        'comment': 'аванс',
        'createdBy': {'id': 'u1', 'name': 'Іваненко Марія'},
        'createdAt': '2026-03-02T09:15:00Z',
        'updatedBy': {'id': 'u2', 'name': 'Петренко Олег'},
        'updatedAt': '2026-03-03T10:00:00Z',
      },
    ];
    // Wide enough for all of them: a narrower window puts the columns of the
    // card first (`essentialFirst`).
    final (_, recent) = await _open(
      tester,
      _rpc(docs: docs),
      window: const Size(2560, 1440),
    );
    expect(recent.table.shownNames, [
      'Стан',
      'Дата',
      'Внутрішній №',
      // The section has more than one kind of documents.
      'Вид',
      'Вид операції',
      'Сума',
      'Контрагент',
      'Коментар',
    ]);
    expect(recent.table.textAt(0, 'Вид операції'), 'Оплата постачальнику');
    expect(
      recent.table.columnChoices.map((c) => (c.label, c.shown)),
      containsAll([
        ('Дата створення', false),
        ('Автор', false),
        ('Змінив', false),
      ]),
    );
  });

  testWidgets('no comment in any row: no column «Коментар»', (tester) async {
    final (_, recent) = await _open(
      tester,
      _rpc(
        docs: [
          {
            'id': _id(0),
            'type': 'cash.bank_payment',
            'typeLabel': 'Списання з банківського рахунку',
            'number': 'ПД-000001',
            'date': '2026-03-02',
            'status': 'POSTED',
            'total': '500.00',
          },
        ],
      ),
      window: const Size(2560, 1440),
    );
    expect(recent.table.shownNames, contains('Вид'));
    expect(recent.table.shownNames, isNot(contains('Коментар')));
  });

  testWidgets('the author and the date of creation are shown once chosen', (
    tester,
  ) async {
    final rpc = _rpc(
      docs: [
        {
          'id': _id(0),
          'type': 'cash.bank_payment',
          'typeLabel': 'Списання з банківського рахунку',
          'number': 'ПД-000001',
          'date': '2026-03-02',
          'status': 'POSTED',
          'total': '500.00',
          'createdBy': {'id': 'u1', 'name': 'Іваненко Марія'},
          'createdAt': '2026-03-02T09:15:00Z',
        },
      ],
    );
    final get = rpc.handlerOf('ui.prefs.get')!;
    rpc.on('ui.prefs.get', (p) async {
      final r = asJsonMap(await get(p));
      return {
        'values': {
          ...asJsonMap(r['values']),
          UiPrefKeys.columnView(RecentDocumentsTable.defaultColumnsId): {
            'order': ['date', 'number', 'total', 'createdAt', 'author'],
            'hidden': <String>[],
          },
        },
      };
    });
    final (_, recent) = await _open(
      tester,
      rpc,
      window: const Size(2560, 1440),
    );
    expect(recent.table.textAt(0, 'Автор'), 'Іваненко Марія');
    expect(recent.table.textAt(0, 'Дата створення'), startsWith('02.03.2026'));
  });

  testWidgets('a stored choice of columns of «Нещодавні» applies', (
    tester,
  ) async {
    final rpc = _rpc();
    final get = rpc.handlerOf('ui.prefs.get')!;
    rpc.on('ui.prefs.get', (p) async {
      final r = asJsonMap(await get(p));
      return {
        'values': {
          ...asJsonMap(r['values']),
          UiPrefKeys.columnView(RecentDocumentsTable.defaultColumnsId): {
            'order': ['total', 'date', 'number', 'comment'],
            'hidden': ['comment'],
          },
        },
      };
    });
    final (_, recent) = await _open(
      tester,
      rpc,
      window: const Size(2560, 1440),
    );
    // The columns that the choice does not name go after the column that
    // precedes them in the table: «Стан» first, «Контрагент» after «Сума».
    expect(recent.table.shownNames, [
      'Стан',
      'Сума',
      'Контрагент',
      'Дата',
      'Внутрішній №',
      'Вид',
    ]);
    expect(recent.table.shownNames, isNot(contains('Коментар')));
  });

  testWidgets('nothing opened yet: «Усі» — the latest of the section by date '
      'with the hint what «Мої» will hold', (tester) async {
    final (_, recent) = await _open(tester, _rpc());
    expect(recent.mode.labels, ['Мої', 'Усі']);
    expect(recent.mode.selectedLabel, 'Усі');
    expect(recent.caption.text, 'Останні в розділі');
    expect(recent.hint.text, "Тут з'являться документи, які ви відкриватимете");
    expect(recent.table.rowCount, 8);
    expect(recent.table.textAt(0, 'Внутрішній №'), 'РН-000107');
  });

  testWidgets('«Мої» — the documents of the section the person opened, the '
      'newest first, read with ids; a deleted one and one of another '
      'section drop out quietly', (tester) async {
    final rpc = _rpc(
      stored: [
        _visit(_id(3), '2026-03-20T09:00:00Z'),
        // No longer in the database (deleted, no right to it, another
        // organization).
        _visit(_id(42), '2026-03-20T08:30:00Z'),
        _visit(paymentId, '2026-03-20T08:20:00Z', type: 'cash.bank_receipt'),
        _visit(_id(1), '2026-03-19T16:00:00Z'),
      ],
    );
    final (_, recent) = await _open(tester, rpc);
    expect(recent.mode.selectedLabel, 'Мої');
    expect(recent.caption.exists, isFalse);
    expect(recent.hint.exists, isFalse);
    expect(recent.table.columnTexts('Внутрішній №'), [
      'РН-000103',
      'РН-000101',
    ]);
    final asked = rpc.paramsOf('doc.list').firstWhere((p) => p['ids'] != null);
    expect(asked['ids'], [_id(3), _id(42), _id(1)]);
    expect(asked['includeDeleted'], isFalse);
    expect(asked['org'], orgId);

    // «Усі» shows the latest documents of the section; the choice is kept for
    // the section.
    await recent.mode.select('Усі');
    expect(recent.caption.text, 'Останні в розділі');
    expect(recent.table.rowCount, 8);
    await recent.mode.select('Мої');
    expect(recent.table.rowCount, 2);
  });

  testWidgets('every document opened is gone from the base: «Усі», as for '
      'nobody\'s', (tester) async {
    final (_, recent) = await _open(
      tester,
      _rpc(stored: [_visit(_id(42), '2026-03-20T09:00:00Z')]),
    );
    expect(recent.mode.selectedLabel, 'Усі');
    expect(recent.hint.exists, isTrue);
    expect(recent.table.rowCount, 8);
  });

  testWidgets('an opened document goes first at once; the list is written '
      'once in 30 s — ids, types and moments only — joined with what the '
      'base got from another device meanwhile', (tester) async {
    final rpc = _rpc(
      docs: [
        ..._docs(8),
        invoiceJson(status: 'POSTED'),
      ],
      stored: [_visit(_id(1), '2026-03-19T16:00:00Z')],
    )..on('doc.get', (p) => invoiceJson(status: 'POSTED', id: '${p['id']}'));
    final (app, recent) = await _open(tester, rpc);
    expect(recent.table.columnTexts('Внутрішній №'), ['РН-000101']);

    app.router.go('/documents/$invoiceId');
    // The form loads and reports that it was opened (settling could run past
    // the 30 s of the test clock).
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(app.location, '/documents/$invoiceId');
    // Meanwhile another device of the user wrote its own list.
    await rpc.handlerOf('ui.prefs.set')!({
      'values': {
        UiPrefKeys.recentDocuments: [
          _visit(_id(5), '2026-03-20T10:00:00Z'),
          _visit(_id(1), '2026-03-19T16:00:00Z'),
        ],
      },
    });
    expect(_writes(rpc), isEmpty);
    await tester.pump(const Duration(seconds: 28));
    expect(_writes(rpc), isEmpty, reason: 'not before 30 s');
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(rpc.paramsOf('ui.prefs.get').last, {
      'keys': [UiPrefKeys.recentDocuments],
    });
    expect(_writes(rpc), hasLength(1));
    expect(_writes(rpc).single, {
      'values': {
        UiPrefKeys.recentDocuments: [
          _visit(invoiceId, '2026-03-20T10:15:00Z'),
          _visit(_id(5), '2026-03-20T10:00:00Z'),
          _visit(_id(1), '2026-03-19T16:00:00Z'),
        ],
      },
    });

    app.router.go('/section/sales');
    await tester.pumpAndSettle();
    expect(recent.mode.selectedLabel, 'Мої');
    expect(recent.table.columnTexts('Внутрішній №'), [
      'РН-000012',
      'РН-000105',
      'РН-000101',
    ]);
  });

  testWidgets('the app hidden writes what was opened at once; the page that '
      'goes away sends it as its last word', (tester) async {
    final page = _FakePage();
    final rpc = _rpc()
      ..on('doc.get', (p) => invoiceJson(status: 'POSTED', id: '${p['id']}'));
    final (app, _) = await _open(
      tester,
      rpc,
      overrides: [pageExitProvider.overrideWithValue(page)],
    );
    app.router.go('/documents/$invoiceId');
    await tester.pumpAndSettle();
    await app.lifecycle(AppLifecycleState.hidden);
    await tester.pumpAndSettle();
    expect(_writes(rpc), hasLength(1));
    await app.lifecycle(AppLifecycleState.resumed);

    // Nothing is new, so the page leaves without sending anything.
    page.exit();
    expect(rpc.exitCalls, isEmpty);

    app.router.go('/section/sales');
    await tester.pumpAndSettle();
    app.router.go('/documents/${_id(2)}');
    await tester.pumpAndSettle();
    page.exit();
    expect(rpc.exitCalls.map((c) => c.method), ['ui.prefs.set']);
    final sent = asJsonList(
      asJsonMap(
        rpc.exitCalls.single.params['values'],
      )[UiPrefKeys.recentDocuments],
    );
    expect([for (final v in sent) asJsonMap(v)['id']], [_id(2), invoiceId]);
    expect(_writes(rpc), hasLength(1));
  });

  testWidgets('a page that goes away while the write of the hidden app is '
      'on its way still sends the list as its last word', (tester) async {
    // The browser closes a tab: the page is hidden (the write starts: a read,
    // then a write) and then goes away before the server answers. The write it
    // takes down unfinished was the only one.
    final page = _FakePage();
    final rpc = _rpc()
      ..on('doc.get', (p) => invoiceJson(status: 'POSTED', id: '${p['id']}'));
    final (app, _) = await _open(
      tester,
      rpc,
      overrides: [pageExitProvider.overrideWithValue(page)],
    );
    app.router.go('/documents/$invoiceId');
    await tester.pumpAndSettle();
    final answer = Completer<void>();
    final read = rpc.handlerOf('ui.prefs.get')!;
    rpc.on('ui.prefs.get', (p) async {
      await answer.future;
      return read(p);
    });
    await app.lifecycle(AppLifecycleState.hidden);
    page.exit();
    expect(rpc.exitCalls.map((c) => c.method), ['ui.prefs.set']);
    final sent = asJsonList(
      asJsonMap(
        rpc.exitCalls.single.params['values'],
      )[UiPrefKeys.recentDocuments],
    );
    expect([for (final v in sent) asJsonMap(v)['id']], [invoiceId]);
    answer.complete();
    await tester.pumpAndSettle();
  });

  testWidgets('«Вийти» in the first 30 s writes what was opened before the '
      'session ends; the next person does not get the list', (tester) async {
    // What was opened must not be lost on «Вийти», and the preferences still in
    // memory, which belong to the previous user, must not be the next user's
    // list before they are read again.
    final lists = <String, List<JsonMap>>{
      annaId: [_visit(_id(1), '2026-03-19T16:00:00Z')],
      olegId: [],
    };
    String? who = annaId;
    final rpc = withAuth(_rpc(), signedIn: annaId)
      ..on('doc.get', (p) => invoiceJson(status: 'POSTED', id: '${p['id']}'));
    final login = rpc.handlerOf('auth.login')!;
    final logout = rpc.handlerOf('auth.logout')!;
    rpc
      ..on('auth.login', (p) async {
        final session = await login(p);
        who = '${p['userId']}';
        return session;
      })
      ..on('auth.logout', (p) {
        who = null;
        return logout(p);
      })
      ..on(
        'ui.prefs.get',
        (p) => {
          'values': {UiPrefKeys.recentDocuments: ?lists[who]},
        },
      )
      ..on('ui.prefs.set', (p) {
        final values = asJsonMap(p['values']);
        lists[who!] = [
          for (final v in asJsonList(values[UiPrefKeys.recentDocuments]))
            asJsonMap(v),
        ];
        return {'values': values};
      });
    final (app, recent) = await _open(
      tester,
      rpc,
      // The top bar has the user's chip, as in the tests of the users.
      window: const Size(1600, 1000),
      store: {
        'session.period': '2026-03',
        'auth.lastBase': baseId,
        'auth.token.$baseId': '$baseId.secret-$annaId',
      },
    );
    expect(recent.table.columnTexts('Внутрішній №'), ['РН-000101']);
    app.router.go('/documents/$invoiceId');
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    // Goes back to the section, so that the login of the next user does not
    // return to the form (that would count as their own opening).
    app.router.go('/section/sales');
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    expect(_writes(rpc), isEmpty);

    final auth = app.container.read(authProvider.notifier);
    final left = auth.logout();
    await tester.pump();
    await left;
    expect(
      [for (final v in lists[annaId]!) v['id']],
      [invoiceId, _id(1)],
      reason: 'written before the session ended',
    );
    final calls = [for (final c in rpc.calls) c.method];
    expect(
      calls.lastIndexOf('ui.prefs.set'),
      lessThan(calls.lastIndexOf('auth.logout')),
    );

    final entered = auth.login(
      baseId: baseId,
      userId: olegId,
      password: 'secret1',
    );
    await tester.pump();
    await entered;
    await tester.pump();
    expect(
      app.container.read(recentVisitsProvider),
      isEmpty,
      reason: 'Анна\'s list is not Олег\'s',
    );
    await tester.pumpAndSettle();
    expect(app.container.read(recentVisitsProvider), isEmpty);
    expect(lists[olegId], isEmpty);
  });

  testWidgets('«Усі» chosen lasts the session: the next login starts with '
      '«Мої» again', (tester) async {
    final rpc = withAuth(
      _rpc(stored: [_visit(_id(1), '2026-03-19T16:00:00Z')]),
      signedIn: olegId,
    );
    final (app, recent) = await _open(
      tester,
      rpc,
      window: const Size(1600, 1000),
      store: {
        'session.period': '2026-03',
        'auth.lastBase': baseId,
        'auth.token.$baseId': '$baseId.secret-$olegId',
      },
    );
    expect(recent.mode.selectedLabel, 'Мої');
    await recent.mode.select('Усі');
    expect(recent.mode.selectedLabel, 'Усі');

    final auth = app.container.read(authProvider.notifier);
    final left = auth.logout();
    await tester.pump();
    await left;
    final entered = auth.login(
      baseId: baseId,
      userId: olegId,
      password: 'secret1',
    );
    await tester.pump();
    await entered;
    app.router.go('/section/sales');
    await tester.pumpAndSettle();
    expect(recent.mode.selectedLabel, 'Мої');
  });

  testWidgets('the keyboard: Tab comes to «Мої · Усі», «Усі документи '
      'розділу», the table; ↓ and Enter open the document; Shift+Tab back', (
    tester,
  ) async {
    final rpc = _rpc(
      stored: [
        _visit(_id(3), '2026-03-20T09:00:00Z'),
        _visit(_id(1), '2026-03-19T16:00:00Z'),
      ],
    );
    final (app, recent) = await _open(tester, rpc);
    final keys = app.screen.keys;
    await keys.ctrl(LogicalKeyboardKey.keyF);
    // Search → «Створити» → … → «Нещодавні»: a block is one stop.
    for (var i = 0; i < 6 && !recent.mode.hasFocus; i++) {
      await keys.tab();
    }
    expect(recent.mode.hasFocus, isTrue, reason: 'Tab reaches «Мої · Усі»');
    // Tab goes through the title line in order, «Мої», «Усі» (each segment is a
    // focus stop of AppSegmented), «Усі документи розділу», and then the rows.
    await keys.tab();
    expect(recent.mode.hasFocus, isTrue);
    await keys.tab();
    expect(recent.allDocuments.hasFocus, isTrue);
    await keys.tab();
    expect(recent.table.hasFocus, isTrue);
    await keys.shiftTab();
    expect(recent.allDocuments.hasFocus, isTrue);
    await keys.tab();
    await keys.arrowDown();
    await keys.enter();
    expect(app.location, '/documents/${_id(1)}');
  });

  group('a phone', () {
    testWidgets('exactly five cards of their own height — no scroll of '
        'their own, no «Сортувати», no switch «Таблиця / Картки»; '
        '«Усі документи розділу» under them', (tester) async {
      final (_, recent) = await _open(tester, _rpc(), window: WindowSize.phone);
      final table = recent.table;
      expect(table.showsCards, isTrue);
      expect(table.rowCount, DsWorkspace.recentPhoneCards);
      expect(table.layoutToggle.exists, isFalse);
      expect(table.cardsSortButton.exists, isFalse);
      expect(
        table.size.height,
        closeTo(DsWorkspace.recentPhoneCards * RowCard.collapsedHeight, 1),
      );
      expect(
        recent.allDocuments.rect.top,
        greaterThanOrEqualTo(table.rect.bottom),
      );
    });

    testWidgets('a finger on the cards scrolls the page, not the cards', (
      tester,
    ) async {
      final (_, recent) = await _open(tester, _rpc(), window: WindowSize.phone);
      final top = recent.rect.top;
      await recent.swipe(const Offset(0, -150));
      // The page went to its end under the finger.
      expect(recent.rect.top, lessThan(top - 100));
      expect(recent.table.verticalOffset, 0);
    });
  });

  testWidgets('a tablet held upright: the table as high as its rows (at '
      'most ${DsWorkspace.recentBelowRows}), the index right under it; a '
      'finger on the table never scrolls the table', (tester) async {
    final (_, recent) = await _open(
      tester,
      _rpc(docs: _docs(40)),
      window: WindowSize.tablet,
    );
    expect(recent.table.showsCards, isFalse);
    expect(recent.table.rowCount, DsWorkspace.recentBelowRows);
    // All its rows fit in its height.
    expect(recent.table.rowsShown, recent.table.rowCount);
    await recent.swipe(const Offset(0, -200));
    expect(recent.table.verticalOffset, 0);
  });

  test('the header of the party column follows the rows', () {
    DocListItem row({String? counterparty, String? party}) =>
        DocListItem.fromJson({
          'id': _id(0),
          'type': 'trade.sales_invoice',
          r'counterparty$': ?counterparty,
          r'party$': ?party,
        });
    final firm = row(counterparty: 'ТОВ «Бета-Опт»');
    final person = row(party: 'Ковальчук Андрій Іванович');
    final nobody = row();
    expect(DocListItem.partyColumnLabel([firm, nobody]), 'Контрагент');
    expect(DocListItem.partyColumnLabel([person, nobody]), 'Працівник');
    expect(
      DocListItem.partyColumnLabel([firm, person]),
      'Контрагент або працівник',
    );
    expect(DocListItem.partyColumnLabel([nobody]), isNull);
    expect(DocListItem.partyColumnLabel(const []), isNull);
  });

  test('the visits of a section, the newest first, at most 50 kept', () {
    final at = DateTime.utc(2026, 3, 20);
    final many = [
      for (var i = 0; i < 60; i++)
        RecentVisit(
          id: _id(i),
          type: 'trade.sales_invoice',
          at: at.add(Duration(minutes: i)),
        ),
    ];
    final joined = RecentVisits.join(many.sublist(30), many.sublist(0, 40));
    expect(joined, hasLength(RecentVisits.maxEntries));
    expect(joined.first.id, _id(59));
    expect(joined.last.id, _id(10));
    expect(
      recentIdsOf(
        [
          RecentVisit(id: 'a', type: 'cash.bank_receipt', at: at),
          RecentVisit(id: 'b', type: 'trade.sales_invoice', at: at),
        ],
        const ['trade.sales_invoice'],
      ),
      ['b'],
    );
    expect(
      RecentVisit.tryParse({'id': 'x', 'type': 't', 'at': 'вчора'}),
      isNull,
    );
  });
}
