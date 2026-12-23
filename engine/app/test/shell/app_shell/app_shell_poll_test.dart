// The client follows the database by polling `changes.since` instead of using a
// WebSocket: a change by another user reloads the list on the screen, a reset
// drops the caches, a window in the background polls less often, and the client
// waits longer and longer for a server it could not reach. The server's first
// response then signals «сервер міг змінитися»: the metadata and the requests
// that failed are read again.
import 'package:flutter/widgets.dart' show AppLifecycleState;
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/widgets.dart' show SizedBox;
import 'package:oblik/core/api/artifacts.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/providers.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/storage/artifact_store.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_change_feed.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

const _network = RpcException(
  code: RpcErrorCode.network,
  message: 'Немає з\'єднання з сервером',
);

JsonMap _row(String id, String number) => {
  'id': id,
  'type': 'trade.sales_invoice',
  'typeLabel': 'Реалізація товарів і послуг',
  'number': number,
  'date': '2026-03-15',
  'status': 'POSTED',
  'deletionMark': false,
  'total': '1440.00',
  r'counterparty$': 'ТОВ «Альфа»',
  'comment': '',
};

/// The journal lists [rows] (the test adds to it).
FakeRpc _rpc(List<JsonMap> rows) =>
    standardRpc()..on('doc.list', (_) => {'items': rows, 'total': rows.length});

/// The seconds during [seconds] at which the client polled.
Future<List<int>> _pollTimes(
  WidgetTester tester,
  FakeRpc rpc,
  int seconds,
) async {
  final times = <int>[];
  for (var s = 1; s <= seconds; s++) {
    final before = rpc.count('changes.since');
    await tester.pump(const Duration(seconds: 1));
    if (rpc.count('changes.since') > before) times.add(s);
  }
  return times;
}

void main() {
  testWidgets('a document another user posted appears in the journal with '
      'the next poll', (tester) async {
    final rows = [_row(invoiceId, 'РН-000012')];
    final rpc = _rpc(rows);
    final app = await pumpApp(tester, rpc, location: '/documents');
    expect(app.journal.table.columnTexts('Внутрішній №'), ['РН-000012']);

    rows.add(_row(paymentId, 'РН-000013'));
    app.feed.push({
      'entity': 'DOCUMENT',
      'id': paymentId,
      'action': 'POSTED',
      'by': {'userId': 'u2', 'name': 'Олег Петренко', 'sessionId': 's2'},
    });
    await app.screen.settle();
    expect(app.journal.table.columnTexts('Внутрішній №'), [
      'РН-000012',
      'РН-000013',
    ]);
  });

  testWidgets('a change waits for the poll: 3 s in front', (tester) async {
    final rows = [_row(invoiceId, 'РН-000012')];
    final rpc = _rpc(rows);
    final app = await pumpApp(tester, rpc, location: '/documents');
    // The change is in the feed, but the client has not asked yet.
    app.feed.onChange = null;
    rows.add(_row(paymentId, 'РН-000013'));
    app.feed.push({'entity': 'DOCUMENT', 'id': paymentId, 'action': 'POSTED'});
    await tester.pump(const Duration(seconds: 1));
    expect(app.journal.table.rowCount, 1);
    await tester.pump(const Duration(seconds: 2));
    await app.screen.settle();
    expect(app.journal.table.rowCount, 2);
  });

  testWidgets('a reset of the base (another generation) drops the caches of '
      'the base and returns to «Головне»; the model of the build stays', (
    tester,
  ) async {
    final rpc = _rpc([_row(invoiceId, 'РН-000012')]);
    final app = await pumpApp(tester, rpc, location: '/documents');
    final model = rpc.count('meta.model');
    final prefs = rpc.count('ui.prefs.get');
    final journal = rpc.count('doc.list');

    app.feed.newGeneration();
    await app.screen.settle();
    expect(app.location, '/');
    expect(rpc.count('ui.prefs.get'), greaterThan(prefs));
    expect(rpc.count('doc.list'), greaterThan(journal));
    expect(rpc.count('meta.model'), model);
  });

  testWidgets('a cursor the feed no longer has drops the caches too, but '
      'the window stays where it is (the base is the same)', (tester) async {
    final rpc = _rpc([_row(invoiceId, 'РН-000012')]);
    final app = await pumpApp(tester, rpc, location: '/documents');
    final prefs = rpc.count('ui.prefs.get');

    app.feed.expireCursor();
    await app.screen.settle();
    expect(rpc.count('ui.prefs.get'), greaterThan(prefs));
    expect(app.location, '/documents');
  });

  testWidgets('a window in the background polls every 30 s; back in front '
      'it asks at once', (tester) async {
    final rpc = _rpc([_row(invoiceId, 'РН-000012')]);
    final app = await pumpApp(tester, rpc, location: '/documents');
    expect(await _pollTimes(tester, rpc, 9), [3, 6, 9]);

    await app.lifecycle(AppLifecycleState.inactive);
    expect(await _pollTimes(tester, rpc, 61), [30, 60]);

    final before = rpc.count('changes.since');
    await app.lifecycle(AppLifecycleState.resumed);
    expect(rpc.count('changes.since'), before + 1);
    expect(await _pollTimes(tester, rpc, 6), [3, 6]);
  });

  testWidgets('a native client hidden by the OS does not poll at all', (
    tester,
  ) async {
    final rpc = _rpc([_row(invoiceId, 'РН-000012')]);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents',
      overrides: [pollStopsWhenHiddenProvider.overrideWithValue(true)],
    );
    await app.lifecycle(AppLifecycleState.hidden);
    expect(await _pollTimes(tester, rpc, 90), isEmpty);
    await app.lifecycle(AppLifecycleState.resumed);
    expect(await _pollTimes(tester, rpc, 3), [3]);
  });

  testWidgets('a hidden tab of the web client still polls, every 30 s', (
    tester,
  ) async {
    final rpc = _rpc([_row(invoiceId, 'РН-000012')]);
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents',
      overrides: [pollStopsWhenHiddenProvider.overrideWithValue(false)],
    );
    await app.lifecycle(AppLifecycleState.hidden);
    expect(await _pollTimes(tester, rpc, 61), [30, 60]);
  });

  testWidgets('the server does not answer: the dot turns red, the pause grows '
      'to 30 s; its first answer reads the failed list again, the metadata '
      'of the same metaHash not', (tester) async {
    final rows = [_row(invoiceId, 'РН-000012')];
    var down = true;
    final rpc = _rpc(rows);
    final list = rpc.handlerOf('doc.list')!;
    rpc.on('doc.list', (p) => down ? throw _network : list(p));
    // The journal opens while the server is not reachable.
    final app = await pumpApp(tester, rpc, location: '/documents');
    app.feed.metaHash = 'mh-1';
    app.feed.poll();
    await app.screen.settle();
    app.feed.failure = _network;
    app.feed.poll();
    await app.screen.settle();
    final dot = app.shell.liveStatus;
    expect(dot.tone, StatusTone.error);
    expect(dot.tooltip, contains('Немає зв\'язку з сервером'));
    final error = app.screen.first(ErrorPanelHarness.kind);
    expect(error, isShown);

    // 3, 6, 12, 24, 30, 30 s between the polls that fail.
    expect(await _pollTimes(tester, rpc, 3 + 6 + 12 + 24 + 30 + 30), [
      3,
      9,
      21,
      45,
      75,
      105,
    ]);

    // It answers again: the first poll is the signal.
    down = false;
    app.feed.failure = null;
    final model = rpc.count('meta.model');
    await tester.pump(const Duration(seconds: 30));
    await app.screen.settle();
    expect(dot.tone, StatusTone.success);
    expect(dot.tooltip, 'Сервер на зв\'язку');
    expect(rpc.count('meta.model'), model);
    expect(error, isNotShown);
    expect(app.journal.table.columnTexts('Внутрішній №'), ['РН-000012']);
  });

  // The metadata is cached by the server's `metaHash`. The metadata of the
  // build is every `meta.*` except `meta.sections` (the menu of the
  // organization, read again on every «сервер міг змінитися»).
  int buildMetaCalls(FakeRpc rpc) => rpc.calls
      .where((c) => c.method.startsWith('meta.') && c.method != 'meta.sections')
      .length;

  testWidgets('a reconnect with the same metaHash reads no metadata at all', (
    tester,
  ) async {
    final rpc = _rpc([_row(invoiceId, 'РН-000012')]);
    final app = await pumpApp(tester, rpc, location: '/documents');
    expect(rpc.count('meta.model'), 1);
    app.feed.metaHash = 'mh-1';
    app.feed.poll();
    await app.screen.settle();
    rpc.clearCalls();

    app.feed.failure = _network;
    app.feed.poll();
    await app.screen.settle();
    app.feed.failure = null;
    await tester.pump(const Duration(seconds: 6));
    await app.screen.settle();
    expect(app.shell.liveStatus.tone, StatusTone.success);
    expect(buildMetaCalls(rpc), 0);
    // What the shell reads again on «сервер міг змінитися» it still does.
    expect(rpc.count('meta.sections'), greaterThan(0));
  });

  testWidgets('another metaHash: the metadata is asked only with '
      'ifNoneMatch, and the same model is «not modified»', (tester) async {
    final rpc = _rpc([_row(invoiceId, 'РН-000012')]);
    final app = await pumpApp(tester, rpc, location: '/documents');
    app.feed.metaHash = 'mh-1';
    app.feed.poll();
    await app.screen.settle();
    final first = rpc.lastParams('meta.model');
    expect(first, {'ifNoneMatch': noEtag});
    // The model as the server has it (without ifNoneMatch: the value).
    final model = await rpc.call('meta.model');
    rpc.clearCalls();

    // Different session rights (or another build of the same model).
    app.feed.newMetaHash('mh-2');
    await app.screen.settle();
    // Every metadata read sends the etag of the cached copy.
    final reads = [
      for (final c in rpc.calls)
        if (c.method.startsWith('meta.') && c.method != 'meta.sections') c,
    ];
    expect(reads.where((c) => c.method == 'meta.model'), hasLength(1));
    for (final c in reads) {
      expect(c.params['ifNoneMatch'], isNot(noEtag), reason: '$c');
    }
    final again = rpc.lastParams('meta.model')['ifNoneMatch'];
    expect(again, isNot(noEtag));
    expect(again, FakeRpc.etagOf(model));
    expect(app.journal.table.columnTexts('Внутрішній №'), ['РН-000012']);
  });

  testWidgets('a new session with the store of the previous one and the same '
      'metaHash reads no metadata; another metaHash — with ifNoneMatch', (
    tester,
  ) async {
    final store = MemoryArtifactStore();
    final rpc = _rpc([_row(invoiceId, 'РН-000012')]);
    final feed = FakeChangeFeed()..metaHash = 'mh-1';
    feed.install(rpc);
    await pumpApp(
      tester,
      rpc,
      location: '/documents',
      overrides: [artifactStoreProvider.overrideWithValue(store)],
    );
    expect(rpc.count('meta.model'), 1);
    expect(await store.metaHash(), 'mh-1');
    final etag = (await store.read('meta.model', ''))!.etag;

    // The window is closed, and another one opens with the same store.
    await tester.pumpWidget(const SizedBox());
    rpc.clearCalls();
    final second = await pumpApp(
      tester,
      rpc,
      location: '/documents',
      overrides: [artifactStoreProvider.overrideWithValue(store)],
    );
    expect(buildMetaCalls(rpc), 0);
    expect(second.journal.table.columnTexts('Внутрішній №'), ['РН-000012']);

    // And a third one after an update of the program: another metaHash.
    await tester.pumpWidget(const SizedBox());
    rpc.clearCalls();
    feed.metaHash = 'mh-2';
    await pumpApp(
      tester,
      rpc,
      location: '/documents',
      overrides: [artifactStoreProvider.overrideWithValue(store)],
    );
    expect(rpc.paramsOf('meta.model'), [
      {'ifNoneMatch': etag},
    ]);
    expect(await store.metaHash(), 'mh-2');
  });
}
