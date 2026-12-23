// Checks presence and other users' changes: Анна is signed in, Олег works in
// the same database, and his presence and changes arrive with the poll
// (`changes.since`).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/change_poller.dart';
import 'package:oblik/core/rpc/page_exit.dart';
import 'package:oblik/shell/routes.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/fixtures_auth.dart';
import '../../support/test_app.dart';
import 'users_page/users_page_harness.dart';

/// The page of the web client, which the test closes and shows again; every
/// watcher is notified (both the poller and «Нещодавні» watch it).
class _FakePage implements PageExitSource {
  final _exits = <void Function()>[];
  final _backs = <void Function()>[];

  void exit() {
    for (final f in [..._exits]) {
      f();
    }
  }

  void back() {
    for (final f in [..._backs]) {
      f();
    }
  }

  @override
  void Function() watch({
    required void Function() onExit,
    required void Function() onReturn,
  }) {
    _exits.add(onExit);
    _backs.add(onReturn);
    return () {
      _exits.remove(onExit);
      _backs.remove(onReturn);
    };
  }
}

const _anna = 'sess-$annaId';
const _oleg = 'sess-$olegId';

Map<String, String> _store({bool notify = true}) => {
  'session.period': '2026-03',
  'auth.lastBase': baseId,
  'auth.token.$baseId': '$baseId.secret-$annaId',
  if (!notify) 'ui.notifyOthers': 'false',
};

FakeRpc _rpc() {
  var version = 3;
  return withAuth(
      standardRpc()
        ..onValue('ui.prefs.get', const <String, Object?>{})
        ..on('ui.prefs.set', (_) => null)
        ..on('doc.get', (_) => {...invoiceJson(), 'version': version})
        ..onValue('catalog.get', counterparties.first)
        ..onValue('session.list', [
          {
            'id': _anna,
            'user': {'id': annaId, 'name': 'Анна Коваль'},
            'since': '2026-10-30T08:00:00Z',
            'lastSeenAt': '2026-10-30T09:00:00Z',
            'peer': 'local',
            'agent': 'Chrome',
            'self': true,
            'editing': <JsonMap>[],
          },
          {
            'id': _oleg,
            'user': {'id': olegId, 'name': 'Олег Петренко'},
            'since': '2026-10-30T08:10:00Z',
            'lastSeenAt': '2026-10-30T09:01:00Z',
            'peer': '192.168.1.15',
            'agent': 'Firefox',
            'editing': [
              {
                'object': 'document:$invoiceId',
                'label': 'Реалізація товарів і послуг РН-000012 від 15.03.2026',
                'mode': 'edit',
              },
            ],
          },
        ]),
      signedIn: annaId,
    )
    // Every doc.get after a change returns a newer version.
    ..on('test.bump', (_) => version++);
}

List<JsonMap> _users(List<(String, String, String)> users) => [
  for (final (session, name, mode) in users)
    {'sessionId': session, 'name': name, 'mode': mode},
];

JsonMap _changed(String entity, String id, String action, String session) => {
  'entity': entity,
  'id': id,
  'action': action,
  'by': {
    'userId': session == _oleg ? olegId : annaId,
    'name': session == _oleg ? 'Олег Петренко' : 'Анна Коваль',
    'sessionId': session,
  },
};

void main() {
  testWidgets('the document form tells who else has it open', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      store: _store(),
    );
    expect(rpc.paramsOf('presence.set').last, {
      'object': 'document:$invoiceId',
      'mode': 'view',
    });
    // Only Анна herself is present, so there is nothing to show.
    app.feed.setPresence(
      'document:$invoiceId',
      _users([(_anna, 'Анна Коваль', 'view')]),
    );
    await tester.pumpAndSettle();
    final presence = PresenceHarness(tester);
    expect(presence.others, isNotShown);

    app.feed.setPresence(
      'document:$invoiceId',
      _users([
        (_anna, 'Анна Коваль', 'view'),
        (_oleg, 'Олег Петренко', 'view'),
      ]),
    );
    await tester.pumpAndSettle();
    expect(app.screen, showsText('Також відкрито: Олег Петренко'));
    expect(presence.others.message, 'Також відкрито: Олег Петренко');

    app.feed.setPresence(
      'document:$invoiceId',
      _users([
        (_anna, 'Анна Коваль', 'view'),
        (_oleg, 'Олег Петренко', 'edit'),
      ]),
    );
    await tester.pumpAndSettle();
    expect(app.screen, showsText('Також відкрито: Олег Петренко (редагує)'));

    // Анна starts editing too: the warning, «Зрозуміло» hides it
    await app.documentForm.comment.enterText('Нове');
    expect(rpc.paramsOf('presence.set').last['mode'], 'edit');
    expect(
      app.screen,
      showsTextContaining(
        'Олег Петренко теж редагує цей документ. Хто запише другим',
      ),
    );
    expect(
      presence.conflict.message,
      contains('Олег Петренко теж редагує цей документ. Хто запише другим'),
    );
    await presence.conflictOkButton.tap();
    expect(presence.conflict, isNotShown);
    expect(app.screen, showsText('Також відкрито: Олег Петренко (редагує)'));
    expect(presence.others.message, 'Також відкрито: Олег Петренко (редагує)');
  });

  testWidgets('leaving the form clears the presence', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      store: _store(),
    );
    expect(rpc.paramsOf('presence.set').last['object'], 'document:$invoiceId');
    app.router.go(AppRoutes.dashboard);
    await tester.pumpAndSettle();
    expect(rpc.paramsOf('presence.set').last, {'mode': 'view'});
  });

  testWidgets('a closed page tells the server at once that the window has '
      'nothing open; back from the cache it claims the form again', (
    tester,
  ) async {
    // A browser closed without a logout must not stay in «Також відкрито»;
    // otherwise the user's own closed browser would be named there until the
    // server's TTL expires.
    final page = _FakePage();
    final rpc = _rpc();
    await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      store: _store(),
      overrides: [pageExitProvider.overrideWithValue(page)],
    );
    expect(rpc.paramsOf('presence.set').last['object'], 'document:$invoiceId');
    expect(rpc.exitCalls, isEmpty);

    page.exit();
    // The last word of the page outlives it (`keepalive`): it reports that
    // nothing is open (the opened document goes into «Нещодавні» with the same
    // last request).
    expect(
      rpc.exitCalls
          .where((c) => c.method == 'presence.set')
          .map((c) => '${c.method} ${c.params}'),
      ['presence.set {}'],
    );
    // And the heartbeat stops: the page is gone.
    final told = rpc.count('presence.set');
    await tester.pump(const Duration(seconds: 45));
    expect(rpc.count('presence.set'), told);

    page.back();
    await tester.pump();
    expect(rpc.paramsOf('presence.set').last, {
      'object': 'document:$invoiceId',
      'mode': 'view',
    });
    await tester.pump(ChangePoller.presenceInterval);
    expect(rpc.count('presence.set'), told + 2, reason: 'the heartbeat again');
  });

  testWidgets('another window of the same user is named only while the '
      'server sees it live', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      store: _store(),
    );
    final presence = PresenceHarness(tester);
    // Анна's other browser has the same document open.
    app.feed.setPresence(
      'document:$invoiceId',
      _users([
        (_anna, 'Анна Коваль', 'view'),
        ('sess-anna-2', 'Анна Коваль', 'view'),
      ]),
    );
    await tester.pumpAndSettle();
    expect(presence.others.message, 'Також відкрито: Анна Коваль');

    // That browser was closed, so the server no longer lists it.
    app.feed.setPresence(
      'document:$invoiceId',
      _users([(_anna, 'Анна Коваль', 'view')]),
    );
    await tester.pumpAndSettle();
    expect(presence.others, isNotShown);
  });

  testWidgets('Олег posts the document Анна views — the form reloads '
      'and a snack bar says so', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      store: _store(),
    );
    final before = rpc.count('doc.get');
    await rpc.call('test.bump');
    app.feed.push(_changed('DOCUMENT', invoiceId, 'POSTED', _oleg));
    await tester.pumpAndSettle();
    expect(rpc.count('doc.get'), greaterThan(before));
    expect(
      app.screen,
      showsText(
        'Олег Петренко провів(-ла) «Реалізація товарів і послуг РН-000012 '
        'від 15.03.2026». Форму оновлено',
      ),
    );
  });

  testWidgets('own changes and the setting off — no snack bar', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      store: _store(notify: false),
    );
    await rpc.call('test.bump');
    app.feed.push(_changed('DOCUMENT', invoiceId, 'POSTED', _oleg));
    await tester.pumpAndSettle();
    expect(app.screen, hidesTextContaining('провів(-ла)'));
  });

  testWidgets('the catalog card offers «Оновити»', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/catalogs/counterparty/$alphaId',
      store: _store(),
    );
    expect(rpc.paramsOf('presence.set').last['object'], 'catalog:$alphaId');
    // Her own change: nothing is shown.
    app.feed.push(_changed('CATALOG', alphaId, 'SAVED', _anna));
    await tester.pumpAndSettle();
    expect(app.screen, hidesTextContaining('змінив(-ла)'));

    final before = rpc.count('catalog.get');
    app.feed.push(_changed('CATALOG', alphaId, 'SAVED', _oleg));
    await tester.pumpAndSettle();
    expect(
      app.screen,
      showsText('Олег Петренко змінив(-ла) «Контрагент: ТОВ «Альфа»»'),
    );
    expect(app.screen.snack.actionLabel, 'Оновити');
    await app.screen.snack.tapAction();
    expect(rpc.count('catalog.get'), greaterThan(before));
  });

  testWidgets('the journal: the author column and a snack bar about a '
      'colleague\'s change of a listed document', (tester) async {
    final rpc = _rpc()
      ..onValue('doc.list', {
        'items': [
          {
            'id': invoiceId,
            'type': 'trade.sales_invoice',
            'typeLabel': 'Реалізація товарів і послуг',
            'number': 'РН-000012',
            'date': '2026-03-15',
            'status': 'POSTED',
            'deletionMark': false,
            'total': '1440.00',
            'comment': '',
            // «Автор» is who created it, «Змінив» who changed it last.
            'createdBy': {'id': olegId, 'name': 'Олег Петренко'},
            'createdAt': '2026-03-15T08:00:00Z',
            'updatedBy': {'id': olegId, 'name': 'Олег Петренко'},
            'updatedAt': '2026-03-16T09:30:00Z',
          },
        ],
        'total': 1,
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents',
      store: _store(),
    );
    expect(app.screen, showsText('Автор'));
    expect(app.screen, showsText('Олег Петренко'));
    expect(app.journal.table.columns, contains('Автор'));
    expect(app.journal.table.columnTexts('Автор'), ['Олег Петренко']);
    app.feed.push(_changed('DOCUMENT', invoiceId, 'UNPOSTED', _oleg));
    await tester.pumpAndSettle();
    expect(
      app.screen,
      showsText(
        'Олег Петренко скасував(-ла) проведення «Реалізація товарів і '
        'послуг РН-000012 від 15.03.2026»',
      ),
    );
  });

  testWidgets('«Хто працює» shows what each one has open', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '${AppRoutes.adminUsers}?tab=sessions',
      store: _store(),
    );
    expect(
      app.harness(SessionsViewHarness.kind),
      showsText('редагує Реалізація товарів і послуг РН-000012 від 15.03.2026'),
    );
  });
}
