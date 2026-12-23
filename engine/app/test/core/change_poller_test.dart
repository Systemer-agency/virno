// Polling of `changes.since` and `presence.set` against a fake server: the
// cursor and the generation of each database, a reset as the change «*», the
// intervals in the foreground and in the background, the pause after errors and
// the signal «сервер міг змінитися», 1007, presence.
import 'dart:ui' show AppLifecycleState;

import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/notification.dart';
import 'package:oblik/core/rpc/change_poller.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../support/fake_change_feed.dart';
import '../support/fake_rpc.dart';

const _network = RpcException(
  code: RpcErrorCode.network,
  message: 'Немає з\'єднання з сервером',
);

class _Client {
  _Client({this._token = 'base-a.secret'}) {
    feed.install(rpc);
    poller = ChangePoller(rpc: rpc, tokenOf: () => _token);
    poller.changes.listen(changes.add);
    poller.presence.listen(presence.add);
    poller.serverChanges.listen(signals.add);
    poller.statusChanges.listen(statuses.add);
  }

  final rpc = FakeRpc();
  final feed = FakeChangeFeed();
  late final ChangePoller poller;
  String? _token;
  final changes = <ChangeNotification>[];
  final presence = <PresenceNotice>[];
  final signals = <ServerChange>[];
  final statuses = <LiveStatus>[];

  set token(String? value) {
    _token = value;
    poller.sessionChanged();
  }

  List<JsonMap> get polls => rpc.paramsOf('changes.since');
  List<JsonMap> get presenceSent => rpc.paramsOf('presence.set');
}

/// The seconds (from [from]) at which the client polled during [seconds].
List<int> _pollTimes(FakeAsync async, _Client c, int seconds) {
  final times = <int>[];
  for (var s = 1; s <= seconds; s++) {
    final before = c.polls.length;
    async.elapse(const Duration(seconds: 1));
    if (c.polls.length > before) times.add(s);
  }
  return times;
}

void main() {
  test('the first poll learns the cursor; the next ones bring the changes', () {
    fakeAsync((async) {
      final c = _Client();
      c.feed.push({'entity': 'DOCUMENT', 'id': 'old', 'action': 'POSTED'});
      c.poller.start();
      async.flushMicrotasks();
      expect(c.polls.single, isEmpty);
      expect(c.changes, isEmpty, reason: 'what was before is not a change');
      expect(c.poller.status, LiveStatus.connected);

      c.feed.pushAll([
        {
          'entity': 'DOCUMENT',
          'id': 'd1',
          'action': 'POSTED',
          'by': {'userId': 'u2', 'name': 'Олег Петренко', 'sessionId': 's2'},
        },
        {'entity': 'CATALOG', 'id': 'c1', 'action': 'SAVED'},
      ]);
      async.elapse(ChangePoller.activeInterval);
      expect(c.polls.last, {'generation': 'gen-1', 'cursor': 101});
      expect(
        [for (final n in c.changes) '${n.entity} ${n.id} ${n.action}'],
        ['DOCUMENT d1 POSTED', 'CATALOG c1 SAVED'],
      );
      expect(c.changes.first.by?.sessionId, 's2');
      expect(c.changes.first.by?.name, 'Олег Петренко');

      // Nothing new, so nothing is reported.
      async.elapse(ChangePoller.activeInterval);
      expect(c.polls.last['cursor'], 103);
      expect(c.changes, hasLength(2));
      c.poller.dispose();
    });
  });

  test('a reset becomes one change «*»: another generation, an expired '
      'cursor', () {
    fakeAsync((async) {
      final c = _Client()..poller.start();
      async.flushMicrotasks();
      c.feed.push({'entity': 'DOCUMENT', 'id': 'd1', 'action': 'POSTED'});
      c.feed.newGeneration();
      async.elapse(ChangePoller.activeInterval);
      expect(c.changes.single.entity, '*');
      expect(c.changes.single.action, 'GENERATION');
      expect(c.polls.last['generation'], 'gen-1');

      // The client continues with the new generation and cursor.
      async.elapse(ChangePoller.activeInterval);
      expect(c.polls.last['generation'], 'gen-2');
      expect(c.changes, hasLength(1));

      c.feed.expireCursor();
      async.elapse(ChangePoller.activeInterval);
      expect([for (final n in c.changes) n.action], ['GENERATION', 'RESET']);
      c.poller.dispose();
    });
  });

  test('every 3 s in front, every 30 s in the background, never when the '
      'OS put the app away; back in front at once', () {
    fakeAsync((async) {
      final c = _Client()..poller.start();
      async.flushMicrotasks();
      expect(_pollTimes(async, c, 9), [3, 6, 9]);

      c.poller.pace = PollPace.background;
      expect(_pollTimes(async, c, 63), [30, 60]);

      c.poller.pace = PollPace.stopped;
      expect(_pollTimes(async, c, 120), isEmpty);

      c.poller.pace = PollPace.active;
      async.flushMicrotasks();
      expect(c.polls, hasLength(7), reason: 'back in front: at once');
      expect(_pollTimes(async, c, 3), [3]);
      c.poller.dispose();
    });
  });

  test('the pace follows the lifecycle: the web slows down, a native client '
      'stops', () {
    expect(pollPaceOf(null, web: true), PollPace.active);
    expect(pollPaceOf(AppLifecycleState.resumed, web: false), PollPace.active);
    for (final web in [true, false]) {
      expect(
        pollPaceOf(AppLifecycleState.inactive, web: web),
        PollPace.background,
      );
      expect(
        pollPaceOf(AppLifecycleState.detached, web: web),
        PollPace.stopped,
      );
    }
    expect(pollPaceOf(AppLifecycleState.hidden, web: true), PollPace.hidden);
    expect(pollPaceOf(AppLifecycleState.paused, web: true), PollPace.hidden);
    expect(pollPaceOf(AppLifecycleState.hidden, web: false), PollPace.stopped);
    expect(pollPaceOf(AppLifecycleState.paused, web: false), PollPace.stopped);
  });

  test('after errors the pause doubles up to 30 s; the first answer after '
      'them is the signal «сервер міг змінитися»', () {
    expect(
      [
        for (var f = 0; f <= 6; f++)
          ChangePoller.delayFor(PollPace.active, f).inSeconds,
      ],
      [3, 3, 6, 12, 24, 30, 30],
    );
    expect(ChangePoller.delayFor(PollPace.background, 3).inSeconds, 30);

    fakeAsync((async) {
      final c = _Client()..poller.start();
      async.flushMicrotasks();
      expect(c.signals, isEmpty);

      c.feed.failure = _network;
      final times = _pollTimes(async, c, 3 + 3 + 6 + 12 + 24 + 30 + 30);
      // The poll at 3 s fails; then 3, 6, 12, 24, 30, 30 s between polls.
      expect(times, [3, 6, 12, 24, 48, 78, 108]);
      expect(c.poller.status, LiveStatus.disconnected);
      expect(c.poller.failedAttempts, 7);
      expect(c.signals, isEmpty);

      c.feed.failure = null;
      async.elapse(const Duration(seconds: 30));
      expect(c.poller.status, LiveStatus.connected);
      expect(c.signals.single.reason, ServerChangeReason.reconnected);
      expect(c.statuses, [
        LiveStatus.connected,
        LiveStatus.disconnected,
        LiveStatus.connected,
      ]);
      // And the interval is 3 s again.
      expect(_pollTimes(async, c, 6), [3, 6]);
      expect(c.signals, hasLength(1));
      c.poller.dispose();
    });
  });

  test('another build is the signal and the next build of the poll', () {
    fakeAsync((async) {
      final c = _Client();
      final builds = <String>[];
      c.poller.builds.listen(builds.add);
      c.poller.start();
      async.flushMicrotasks();
      expect(c.poller.build, '0.13.0 test-build');
      expect(builds, ['0.13.0 test-build']);
      expect(c.signals, isEmpty, reason: 'the first build is the reference');

      async.elapse(ChangePoller.activeInterval);
      expect(c.signals, isEmpty);

      c.feed.build = '0.14.0 next';
      async.elapse(ChangePoller.activeInterval);
      expect(c.signals.single.reason, ServerChangeReason.build);
      expect(c.signals.single.build, '0.14.0 next');
      expect(builds, ['0.13.0 test-build', '0.14.0 next']);
      c.poller.dispose();
    });
  });

  test('1007 stops the poll until another session', () {
    fakeAsync((async) {
      final c = _Client()..poller.start();
      async.flushMicrotasks();
      c.feed.failure = const RpcException(
        code: RpcErrorCode.auth,
        message: 'Сеанс завершено',
      );
      async.elapse(ChangePoller.activeInterval);
      final polls = c.polls.length;
      expect(c.poller.status, LiveStatus.connected);
      expect(_pollTimes(async, c, 60), isEmpty);

      c.feed.failure = null;
      c.token = 'base-a.another';
      async.flushMicrotasks();
      expect(c.polls, hasLength(polls + 1));
      expect(_pollTimes(async, c, 3), [3]);
      c.poller.dispose();
    });
  });

  // A rejection does not end the session: the poll goes on, more slowly, and
  // recovers when the right is granted.
  test('1007 FORBIDDEN does not stop the poll', () {
    fakeAsync((async) {
      final c = _Client()..poller.start();
      async.flushMicrotasks();
      c.feed.failure = const RpcException(
        code: RpcErrorCode.auth,
        message: 'Немає права',
        data: {'kind': 'FORBIDDEN', 'reason': 'NO_PERMISSION'},
      );
      async.elapse(ChangePoller.activeInterval);
      expect(c.poller.status, LiveStatus.connected);
      expect(_pollTimes(async, c, 60), isNotEmpty);

      c.feed.failure = null;
      async.elapse(ChangePoller.maxRetryDelay);
      expect(c.poller.failedAttempts, 0);
      expect(c.poller.status, LiveStatus.connected);
      expect(_pollTimes(async, c, 3), [3]);
      c.poller.dispose();
    });
  });

  test('the cursor and the generation are kept per base', () {
    fakeAsync((async) {
      final c = _Client()..poller.start();
      async.flushMicrotasks();
      c.feed.push({'entity': 'DOCUMENT', 'id': 'a1', 'action': 'POSTED'});
      async.elapse(ChangePoller.activeInterval);
      expect(c.polls.last['cursor'], 100);
      expect(c.changes.single.id, 'a1');

      // Another database: its first poll goes without a cursor.
      c.token = 'base-b.secret';
      async.flushMicrotasks();
      expect(c.polls.last, isEmpty);
      c.feed.push({'entity': 'DOCUMENT', 'id': 'b1', 'action': 'POSTED'});
      async.elapse(ChangePoller.activeInterval);
      expect(c.polls.last['cursor'], 101);
      expect(c.changes.last.id, 'b1');
      async.elapse(ChangePoller.activeInterval);
      expect(c.polls.last['cursor'], 102);

      // Back in the first database, with its own cursor.
      c.token = 'base-a.secret';
      async.flushMicrotasks();
      expect(c.polls.last['cursor'], 101);
      c.poller.dispose();
    });
  });

  test('presence.set when the open object changes and every 30 s; the open '
      'objects are watched', () {
    fakeAsync((async) {
      final c = _Client()..poller.start();
      async.flushMicrotasks();
      c.poller.setPresence('document:d1');
      c.poller.watch(['document:d1']);
      async.flushMicrotasks();
      expect(c.presenceSent, [
        {'object': 'document:d1', 'mode': 'view'},
      ]);
      // A newly watched object is polled immediately.
      expect(c.polls.last['watch'], ['document:d1']);

      // The same presence is not reported twice.
      c.poller.setPresence('document:d1');
      async.flushMicrotasks();
      expect(c.presenceSent, hasLength(1));

      c.poller.setPresence('document:d1', editing: true);
      async.flushMicrotasks();
      expect(c.presenceSent.last, {'object': 'document:d1', 'mode': 'edit'});

      async.elapse(ChangePoller.presenceInterval);
      expect(c.presenceSent, hasLength(3), reason: 'the heartbeat');
      async.elapse(ChangePoller.presenceInterval);
      expect(c.presenceSent, hasLength(4));

      // Nothing open: reported once, with no heartbeat.
      c.poller.setPresence(null);
      async.flushMicrotasks();
      expect(c.presenceSent.last, {'mode': 'view'});
      async.elapse(ChangePoller.presenceInterval * 3);
      expect(c.presenceSent, hasLength(5));

      // A native client reports nothing while in the background.
      c.poller
        ..setPresence('catalog:c1')
        ..pace = PollPace.stopped;
      async.flushMicrotasks();
      final told = c.presenceSent.length;
      async.elapse(ChangePoller.presenceInterval * 3);
      expect(c.presenceSent, hasLength(told));
      c.poller.pace = PollPace.active;
      async.flushMicrotasks();
      expect(c.presenceSent, hasLength(told + 1));
      c.poller.dispose();
    });
  });

  test('a hidden tab of the browser polls slower and sends no heartbeat of '
      'the presence; shown again, it tells it at once', () {
    fakeAsync((async) {
      final c = _Client()..poller.start();
      async.flushMicrotasks();
      c.poller.setPresence('document:d1');
      async.flushMicrotasks();
      expect(c.presenceSent, hasLength(1));
      c.poller.pace = PollPace.hidden;
      async.flushMicrotasks();
      final polls = c.polls.length;
      async.elapse(ChangePoller.presenceInterval * 6);
      expect(c.presenceSent, hasLength(1), reason: 'no heartbeat while hidden');
      expect(c.polls.length, polls + 2, reason: 'the poll goes on every 30 s');
      c.poller.pace = PollPace.active;
      async.flushMicrotasks();
      expect(c.presenceSent, hasLength(2), reason: 'shown again: at once');
      async.elapse(ChangePoller.presenceInterval);
      expect(c.presenceSent, hasLength(3), reason: 'the heartbeat again');
      c.poller.dispose();
    });
  });

  test('without a session there is no presence', () {
    fakeAsync((async) {
      final c = _Client(token: null)..poller.start();
      c.poller.setPresence('document:d1');
      async.flushMicrotasks();
      expect(c.presenceSent, isEmpty);
      expect(c.polls, isNotEmpty, reason: 'a base without login is polled');
      c.poller.dispose();
    });
  });

  test('watch: the newest 20 distinct objects', () {
    fakeAsync((async) {
      final c = _Client()..poller.start();
      async.flushMicrotasks();
      c.poller.watch([
        for (var i = 0; i < 25; i++) 'document:d$i',
        'document:d3',
      ]);
      expect(c.poller.watched, hasLength(ChangePoller.maxWatched));
      expect(c.poller.watched.last, 'document:d3');
      expect(c.poller.watched.first, 'document:d6');
      c.poller.dispose();
    });
  });

  test('who else has a watched object open: told when it changes, cleared '
      'when nobody is left or the object is closed', () {
    fakeAsync((async) {
      final c = _Client()..poller.start();
      c.feed.onChange = c.poller.pollNow;
      async.flushMicrotasks();
      c.poller.watch(['document:d1']);
      async.flushMicrotasks();
      expect(c.presence, isEmpty, reason: 'nobody: nothing to clear');

      final oleg = {'sessionId': 's2', 'name': 'Олег Петренко', 'mode': 'view'};
      c.feed.setPresence('document:d1', [oleg]);
      async.flushMicrotasks();
      expect(c.presence.single.users.single.name, 'Олег Петренко');

      async.elapse(ChangePoller.activeInterval * 3);
      expect(c.presence, hasLength(1), reason: 'the same: not told again');

      c.feed.setPresence('document:d1', [
        {...oleg, 'mode': 'edit'},
      ]);
      async.flushMicrotasks();
      expect(c.presence.last.users.single.editing, isTrue);

      c.feed.setPresence('document:d1', []);
      async.flushMicrotasks();
      expect(c.presence.last.users, isEmpty);

      c.feed.setPresence('document:d1', [oleg]);
      async.flushMicrotasks();
      c.poller.watch(const []);
      async.elapse(ChangePoller.activeInterval);
      expect(c.presence.last.object, 'document:d1');
      expect(c.presence.last.users, isEmpty, reason: 'closed: forgotten');
      c.poller.dispose();
    });
  });
}
